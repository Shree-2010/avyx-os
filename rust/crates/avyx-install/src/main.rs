//! AVYX OS installer backend (Debian live image). Runs as root.
//!
//! Protocol (stdout, line based):
//!   @@ <percent> <message>     progress
//!   @@ERR <message>            fatal error (exit status 1)
//!   @@DONE                     finished (exit status 0)
//! The configuration is a JSON object on stdin (so the password never shows up in `ps`).
//!
//! Erases the chosen disk, creates GPT + EFI System Partition (UEFI) or an MBR table (legacy BIOS), formats ext4,
//! copies the system image from the live medium, creates the account and installs GRUB.
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

const LOG: &str = "/tmp/avyx-install.log";
const RUN: &str = "/run/avyx";
const TARGET: &str = "/run/avyx/target";
const SRC_MNT: &str = "/run/avyx/source";
const MEDIUM_MNT: &str = "/run/avyx/medium";
const LIVE_LABEL: &str = "AVYX_OS";
const MIN_DISK: u64 = 8 * 1024 * 1024 * 1024;
/// What a desktop that is downloaded during the installation needs on top of the base system (see config/desktops.conf)
const BASE_FOR_DOWNLOADED_DESKTOP: u64 = 9 * 1024 * 1024 * 1024;
/// The desktops of the image itself (installed offline); the others are downloaded from the Debian mirrors.
const ON_IMAGE: &[&str] = &["gnome", "avyx"];
const DESKTOPS_CONF: &str = include_str!("../../../../config/desktops.conf");
const GROUPS: &[&str] = &["sudo", "video", "audio", "input", "render", "plugdev", "netdev", "users", "bluetooth", "cdrom"];

type R<T> = Result<T, String>;

fn say(pct: f64, msg: &str) {
    println!("@@ {} {}", pct as i64, msg);
    let _ = std::io::stdout().flush();
}

fn log(text: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(LOG) {
        let _ = writeln!(f, "{}", text.trim_end());
    }
}

struct Out {
    ok: bool,
    code: i32,
    stdout: String,
    stderr: String,
}

fn run_in(argv: &[&str], input: Option<&str>, env: &[(&str, &str)]) -> R<Out> {
    log(&format!("$ {}", argv.join(" ")));
    let mut c = Command::new(argv[0]);
    c.args(&argv[1..]).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in env {
        c.env(k, v);
    }
    let mut child = c.spawn().map_err(|_| format!("required program is missing: {}", argv[0]))?;
    if let Some(i) = input {
        if let Some(mut si) = child.stdin.take() {
            let _ = si.write_all(i.as_bytes());
        }
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    let out = Out { ok: o.status.success(), code: o.status.code().unwrap_or(-1), stdout: String::from_utf8_lossy(&o.stdout).into_owned(), stderr: String::from_utf8_lossy(&o.stderr).into_owned() };
    log(&out.stdout);
    log(&out.stderr);
    Ok(out)
}

fn run(argv: &[&str]) -> R<Out> {
    let o = run_in(argv, None, &[])?;
    if !o.ok {
        let t = if o.stderr.trim().is_empty() { &o.stdout } else { &o.stderr };
        let t = t.trim();
        let tail: String = t.chars().rev().take(400).collect::<Vec<_>>().into_iter().rev().collect();
        return Err(format!("{} failed ({}): {}", argv[0], o.code, tail));
    }
    Ok(o)
}

fn run_soft(argv: &[&str]) -> Out {
    run_in(argv, None, &[]).unwrap_or(Out { ok: false, code: -1, stdout: String::new(), stderr: String::new() })
}

fn chroot(argv: &[&str]) -> R<Out> {
    let mut v = vec!["chroot", TARGET];
    v.extend_from_slice(argv);
    let o = run_in(&v, None, &[("DEBIAN_FRONTEND", "noninteractive"), ("LC_ALL", "C")])?;
    if !o.ok {
        let t = if o.stderr.trim().is_empty() { &o.stdout } else { &o.stderr };
        return Err(format!("{} failed ({}): {}", argv[0], o.code, t.trim().chars().take(400).collect::<String>()));
    }
    Ok(o)
}

fn chroot_soft(argv: &[&str]) -> bool {
    chroot(argv).is_ok()
}

fn is_uefi() -> bool {
    Path::new("/sys/firmware/efi").is_dir()
}

fn blkid_value(dev: &str, tag: &str) -> R<String> {
    let o = run(&["blkid", "-s", tag, "-o", "value", dev])?;
    let v = o.stdout.trim().to_string();
    if v.is_empty() {
        Err(format!("Could not read {tag} of {dev}"))
    } else {
        Ok(v)
    }
}

fn part_path(disk: &str, n: u32) -> String {
    let p = if disk.chars().last().map(|c| c.is_ascii_digit()).unwrap_or(false) { "p" } else { "" };
    format!("{disk}{p}{n}")
}

// ------------------------------------------------------------------------------------ discovery
fn live_medium_device() -> Option<String> {
    let o = run_soft(&["blkid", "-L", LIVE_LABEL]);
    let d = o.stdout.trim().to_string();
    (o.ok && !d.is_empty()).then_some(d)
}

fn parent_disk(dev: &str) -> String {
    let o = run_soft(&["lsblk", "-ndo", "PKNAME", dev]);
    match o.stdout.lines().next().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(n) if o.ok => format!("/dev/{n}"),
        _ => dev.to_string(),
    }
}

fn truthy(v: &Value) -> bool {
    matches!(v, Value::Bool(true)) || v.as_i64() == Some(1) || v.as_str() == Some("1") || v.as_str() == Some("true")
}

#[derive(Clone)]
struct Disk {
    path: String,
    name: String,
    size: u64,
    model: String,
    removable: bool,
    tran: String,
}

fn list_disks() -> Vec<Disk> {
    let o = run_soft(&["lsblk", "-J", "-b", "-o", "NAME,PATH,SIZE,MODEL,VENDOR,TYPE,RM,RO,TRAN"]);
    if !o.ok {
        return vec![];
    }
    let Ok(v) = serde_json::from_str::<Value>(&o.stdout) else { return vec![] };
    let med = live_medium_device();
    let med_disk = med.as_deref().map(parent_disk);
    let mut out = Vec::new();
    for d in v["blockdevices"].as_array().cloned().unwrap_or_default() {
        let name = d["name"].as_str().unwrap_or("").to_string();
        if d["type"].as_str() != Some("disk") || truthy(&d["ro"]) {
            continue;
        }
        if ["loop", "ram", "zram", "sr", "fd", "nbd"].iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let path = d["path"].as_str().map(|s| s.to_string()).unwrap_or_else(|| format!("/dev/{name}"));
        if Some(&path) == med_disk.as_ref() {
            continue;
        }
        let size = d["size"].as_u64().or_else(|| d["size"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
        if size == 0 {
            continue;
        }
        let model = format!("{} {}", d["vendor"].as_str().unwrap_or("").trim(), d["model"].as_str().unwrap_or("").trim()).trim().to_string();
        out.push(Disk {
            path,
            name,
            size,
            model: if model.is_empty() { "Disk".into() } else { model },
            removable: truthy(&d["rm"]),
            tran: d["tran"].as_str().unwrap_or("").to_string(),
        });
    }
    out
}

fn pick_disk() -> Option<String> {
    list_disks().into_iter().find(|d| d.size >= MIN_DISK).map(|d| d.path)
}

// ------------------------------------------------------------------------------------ desktops
#[derive(Clone)]
#[allow(dead_code)]
struct Desk {
    id: String,
    title: String,
    dm: String,
    session: String,
    dl_mb: u64,
    disk_mb: u64,
    packages: Vec<String>,
    /// Debian suite the packages come from when it is not the release of the image ("forky" for Plasma 6.7); empty otherwise
    suite: String,
}

impl Desk {
    /// Desktops that are not on the image are downloaded (and need the internet and more disk space).
    fn downloaded(&self) -> bool {
        !ON_IMAGE.contains(&self.id.as_str())
    }
}

fn desktops() -> Vec<Desk> {
    DESKTOPS_CONF
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('|').map(|x| x.trim()).collect();
            if f.len() < 7 {
                return None;
            }
            Some(Desk {
                id: f[0].to_string(),
                title: f[1].to_string(),
                dm: f[2].to_string(),
                session: f[3].to_string(),
                dl_mb: f[4].parse().unwrap_or(0),
                disk_mb: f[5].parse().unwrap_or(0),
                packages: if f[6] == "-" { vec![] } else { f[6].split_whitespace().map(|x| x.to_string()).collect() },
                suite: f.get(7).map(|x| x.to_string()).unwrap_or_default(),
            })
        })
        .collect()
}

/// Can the Debian mirrors be reached? (checked before the disk is touched, so a missing connection never leaves a half installation)
fn internet_ok() -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let Ok(addrs) = "deb.debian.org:80".to_socket_addrs() else {
        log("internet: deb.debian.org does not resolve");
        return false;
    };
    let ok = addrs.take(4).any(|a| TcpStream::connect_timeout(&a, std::time::Duration::from_secs(8)).is_ok());
    log(&format!("internet: deb.debian.org reachable = {ok}"));
    ok
}

// ------------------------------------------------------------------------------------ validation
struct Cfg {
    disk: String,
    username: String,
    fullname: String,
    password: String,
    hostname: String,
    timezone: String,
    keyboard: String,
    variant: String,
    autologin: bool,
    extra_cmdline: String,
    uefi: bool,
    desktop: Desk,
    /// whole-disk encryption: the root file system lives in a LUKS2 container, /boot stays readable (the firmware and GRUB need it)
    encrypt: bool,
    luks_pass: String,
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

fn ident_ok(t: &str, extra: &str) -> bool {
    !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

fn parse_cfg(v: &Value) -> R<Cfg> {
    let disk = s(v, "disk");
    if !disk.starts_with("/dev/") || !disk[5..].chars().all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c)) || disk.contains("..") {
        return Err("No valid disk was chosen".into());
    }
    let meta = fs::metadata(&disk).map_err(|_| format!("The disk {disk} does not exist"))?;
    use std::os::unix::fs::FileTypeExt;
    if !meta.file_type().is_block_device() {
        return Err(format!("{disk} is not a disk"));
    }
    if !list_disks().iter().any(|d| d.path == disk) {
        return Err(format!("{disk} cannot be used (it is the installation medium, read-only, or not a whole disk)"));
    }
    let mounted = run_soft(&["lsblk", "-nro", "MOUNTPOINTS", &disk]).stdout;
    if mounted.split_whitespace().any(|m| m.starts_with('/')) {
        return Err(format!("{disk} is in use (mounted). Unmount it first."));
    }
    let size: u64 = run_soft(&["blockdev", "--getsize64", &disk]).stdout.trim().parse().unwrap_or(0);
    if size < MIN_DISK {
        return Err(format!("{disk} is too small ({:.1} GB); at least {} GB is needed", size as f64 / 1e9, MIN_DISK >> 30));
    }
    let want = if s(v, "desktop").is_empty() { "gnome".to_string() } else { s(v, "desktop") };
    let desktop = desktops().into_iter().find(|d| d.id == want).ok_or_else(|| format!("Unknown desktop '{want}'"))?;
    if desktop.downloaded() {
        let need = BASE_FOR_DOWNLOADED_DESKTOP + desktop.disk_mb * 1024 * 1024;
        if size < need {
            return Err(format!("{} needs a disk of at least {} GB ({disk} has {:.1} GB). Choose GNOME or the AVYX desktop, or a bigger disk.", desktop.title, need >> 30, size as f64 / 1e9));
        }
    }
    let user = s(v, "username");
    let first_ok = user.chars().next().map(|c| c.is_ascii_lowercase() || c == '_').unwrap_or(false);
    if !first_ok || user.len() > 31 || !user.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
        return Err("The username must start with a letter and use only lowercase letters, digits, - and _".into());
    }
    if ["root", "daemon", "bin", "sys", "sync", "games", "man", "lp", "mail", "news", "uucp", "proxy", "nobody", "systemd-network", "messagebus", "polkitd", "sshd", "avyx"].contains(&user.as_str()) {
        return Err(format!("The username '{user}' is reserved"));
    }
    let password = s(v, "password");
    if password.is_empty() {
        return Err("Choose a password".into());
    }
    let hostname = s(v, "hostname");
    if hostname.is_empty() || hostname.len() > 63 || !ident_ok(&hostname, "-") || hostname.starts_with('-') || hostname.ends_with('-') {
        return Err("The computer name may use letters, digits and - only".into());
    }
    let tz = if s(v, "timezone").is_empty() { "UTC".to_string() } else { s(v, "timezone") };
    if !ident_ok(&tz, "_+/-") || tz.contains("..") {
        return Err("Invalid time zone".into());
    }
    let kb = if s(v, "keyboard").is_empty() { "us".to_string() } else { s(v, "keyboard") };
    let var = s(v, "keyboard_variant");
    if !(2..=8).contains(&kb.len()) || !kb.chars().all(|c| c.is_ascii_lowercase()) || !var.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return Err("Invalid keyboard layout".into());
    }
    let uefi = match v["firmware"].as_str() {
        Some("uefi") => true,
        Some("bios") => false,
        _ => is_uefi(),
    };
    let fullname: String = {
        let f = s(v, "fullname");
        let f: String = f.chars().map(|c| if matches!(c, ':' | ',' | '\n' | '\r') { ' ' } else { c }).collect();
        if f.trim().is_empty() { user.clone() } else { f.trim().to_string() }
    };
    let extra = s(v, "extra_cmdline");
    if !extra.chars().all(|c| c.is_ascii_alphanumeric() || " =,._:/-".contains(c)) {
        return Err("Invalid kernel options".into());
    }
    let encrypt = v["encrypt"].as_bool().unwrap_or(false);
    let luks_pass = s(v, "luks_passphrase");
    if encrypt {
        if luks_pass.chars().count() < 8 {
            return Err("Choose a disk passphrase of at least 8 characters".into());
        }
        if luks_pass.chars().any(|c| c == '\n' || c == '\r' || c == '\0') {
            return Err("The disk passphrase must not contain line breaks".into());
        }
    }
    Ok(Cfg { disk, username: user, fullname, password, hostname, timezone: tz, keyboard: kb, variant: var, autologin: v["autologin"].as_bool().unwrap_or(true), extra_cmdline: extra, uefi, desktop, encrypt, luks_pass })
}

// ------------------------------------------------------------------------------------ steps
/// Name of the opened LUKS container (/dev/mapper/avyxroot); it is also the name in the new system's /etc/crypttab.
const MAPPER: &str = "avyxroot";
/// GPT partition type of a LUKS container (so tools and people can tell what the partition is)
const GPT_LUKS: &str = "CA7D7CCB-63ED-4C53-861C-1742536059CC";

/// What the installer made on the disk.
struct Layout {
    esp: Option<String>,
    /// separate /boot (only when the disk is encrypted: GRUB reads the kernel from it)
    boot: Option<String>,
    /// the partition that holds the LUKS container (encrypted installs only)
    luks: Option<String>,
    /// the device that holds the root file system: a partition, or /dev/mapper/avyxroot when encrypted
    root: String,
}

fn wait_for_paths(paths: &[String], secs: u32) -> bool {
    for _ in 0..secs * 2 {
        if paths.iter().all(|p| Path::new(p).exists()) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    false
}

/// Creates the LUKS2 container (AES-256-XTS, argon2id) on `part` and opens it as /dev/mapper/avyxroot.
/// The passphrase goes in through stdin only: it never appears in an argument list, a log or a file.
fn luks_setup(part: &str, pass: &str) -> R<()> {
    say(9.0, "Encrypting the disk");
    run_soft(&["cryptsetup", "close", MAPPER]); // left over from an earlier attempt in this session
    let f = run_in(
        &[
            "cryptsetup", "luksFormat", "--batch-mode", "--type", "luks2", "--cipher", "aes-xts-plain64", "--key-size", "512", "--hash", "sha256",
            "--pbkdf", "argon2id", "--pbkdf-memory", "262144", "--iter-time", "2000", "--key-file=-", part,
        ],
        Some(pass),
        &[],
    )?;
    if !f.ok {
        let t = if f.stderr.trim().is_empty() { &f.stdout } else { &f.stderr };
        return Err(format!("Could not encrypt the disk (cryptsetup luksFormat {}): {}", f.code, t.trim().chars().take(300).collect::<String>()));
    }
    let o = run_in(&["cryptsetup", "open", "--type", "luks", "--key-file=-", part, MAPPER], Some(pass), &[])?;
    if !o.ok {
        let t = if o.stderr.trim().is_empty() { &o.stdout } else { &o.stderr };
        return Err(format!("Could not open the encrypted disk (cryptsetup open {}): {}", o.code, t.trim().chars().take(300).collect::<String>()));
    }
    run_soft(&["udevadm", "settle", "--timeout=20"]);
    if !wait_for_paths(&[format!("/dev/mapper/{MAPPER}")], 20) {
        return Err("The encrypted disk did not appear".into());
    }
    Ok(())
}

fn partition_and_format(cfg: &Cfg, m: &mut Mounts) -> R<Layout> {
    let (disk, uefi, enc) = (cfg.disk.as_str(), cfg.uefi, cfg.encrypt);
    say(4.0, "Preparing the disk");
    run(&["wipefs", "-a", "-f", disk])?;
    // UEFI: 1 = EFI system partition. Encrypted: then /boot (1 GiB, readable) and the LUKS container; otherwise the root partition.
    let scripts: Vec<String> = match (uefi, enc) {
        (true, false) => vec!["label: gpt\n,512M,U\n,,L\n".to_string()],
        (false, false) => vec!["label: dos\n,,L,*\n".to_string()],
        (true, true) => vec![format!("label: gpt\n,512M,U\n,1G,L\n,,{GPT_LUKS}\n"), "label: gpt\n,512M,U\n,1G,L\n,,L\n".to_string()],
        (false, true) => vec!["label: dos\n,1G,L,*\n,,L\n".to_string()],
    };
    let mut last_err = String::new();
    let mut made = false;
    for script in &scripts {
        let o = run_in(&["sfdisk", "--wipe", "always", "--wipe-partitions", "always", disk], Some(script), &[])?;
        if o.ok {
            made = true;
            break;
        }
        last_err = o.stderr.trim().to_string();
    }
    if !made {
        return Err(format!("sfdisk failed: {last_err}"));
    }
    run_soft(&["blockdev", "--rereadpt", disk]);
    run_soft(&["udevadm", "settle", "--timeout=20"]);
    let n_parts = (uefi as u32) + if enc { 2 } else { 1 };
    let parts: Vec<String> = (1..=n_parts).map(|n| part_path(disk, n)).collect();
    if !wait_for_paths(&parts, 20) {
        return Err("The new partitions did not appear".into());
    }
    let esp = uefi.then(|| parts[0].clone());
    let last = parts[parts.len() - 1].clone();
    let boot = enc.then(|| parts[parts.len() - 2].clone());
    say(8.0, "Formatting");
    if let Some(e) = &esp {
        run(&["mkfs.vfat", "-F", "32", "-n", "AVYXEFI", e])?;
    }
    if let Some(b) = &boot {
        run(&["mkfs.ext4", "-F", "-q", "-m", "0", "-L", "AVYXBOOT", b])?;
    }
    let (root, luks) = if enc {
        luks_setup(&last, &cfg.luks_pass)?;
        m.mapper = Some(MAPPER.to_string());
        (format!("/dev/mapper/{MAPPER}"), Some(last))
    } else {
        (last, None)
    };
    run(&["mkfs.ext4", "-F", "-q", "-m", "1", "-L", "AVYX", &root])?;
    run_soft(&["udevadm", "settle", "--timeout=20"]);
    Ok(Layout { esp, boot, luks, root })
}

#[derive(Default)]
struct Mounts {
    points: Vec<String>,
    /// an opened LUKS container to close after everything is unmounted
    mapper: Option<String>,
}

impl Mounts {
    fn mount(&mut self, args: &[&str], target: &str) -> R<()> {
        fs::create_dir_all(target).map_err(|e| e.to_string())?;
        let mut v = vec!["mount"];
        v.extend_from_slice(args);
        v.push(target);
        run(&v)?;
        self.points.push(target.to_string());
        Ok(())
    }
    fn release(&mut self) {
        for t in self.points.drain(..).rev() {
            if !run_soft(&["umount", &t]).ok {
                run_soft(&["umount", "-l", &t]);
            }
        }
        if let Some(name) = self.mapper.take() {
            for _ in 0..10 {
                run_soft(&["udevadm", "settle", "--timeout=5"]);
                if run_soft(&["cryptsetup", "close", &name]).ok {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(700));
            }
        }
    }
}

/// Directory that holds the pristine system: the squashfs of the live medium, mounted read-only.
fn find_source(m: &mut Mounts) -> Option<String> {
    for d in ["/run/live/rootfs/filesystem.squashfs", "/lib/live/mount/rootfs/filesystem.squashfs"] {
        if Path::new(d).join("usr").is_dir() {
            return Some(d.to_string());
        }
    }
    let mut medium: Option<String> = None;
    for d in ["/run/live/medium", "/lib/live/mount/medium"] {
        if Path::new(d).join("live/filesystem.squashfs").exists() {
            medium = Some(d.to_string());
            break;
        }
    }
    if medium.is_none() {
        if let Some(dev) = live_medium_device() {
            if m.mount(&["-o", "ro", &dev], MEDIUM_MNT).is_ok() {
                medium = Some(MEDIUM_MNT.to_string());
            }
        }
    }
    let img = format!("{}/live/filesystem.squashfs", medium?);
    if m.mount(&["-o", "loop,ro", &img], SRC_MNT).is_ok() && Path::new(SRC_MNT).join("usr").is_dir() {
        return Some(SRC_MNT.to_string());
    }
    None
}

fn copy_system(src: &str, dst: &str, from_live_root: bool, span: f64) -> R<()> {
    say(15.0, "Copying the system");
    let excludes: Vec<String> = if from_live_root {
        ["/proc/*", "/sys/*", "/dev/*", "/run/*", "/tmp/*", "/mnt/*", "/media/*", "/home/*", "/lost+found", "/usr/lib/live"].iter().map(|e| format!("--exclude={e}")).collect()
    } else {
        vec![]
    };
    for flags in ["-aHAX", "-aH"] {
        let mut argv: Vec<String> = vec!["rsync".into(), flags.into(), "--numeric-ids".into(), "--no-inc-recursive".into(), "--info=progress2".into(), "--info=name0".into()];
        argv.extend(excludes.iter().cloned());
        argv.push(format!("{}/", src.trim_end_matches('/')));
        argv.push(format!("{}/", dst.trim_end_matches('/')));
        log(&format!("$ {}", argv.join(" ")));
        let mut child = Command::new(&argv[0]).args(&argv[1..]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|_| "required program is missing: rsync".to_string())?;
        let mut so = child.stdout.take().unwrap();
        let mut tail: Vec<String> = Vec::new();
        let mut buf = Vec::new();
        let mut last = -1i32;
        let mut chunk = [0u8; 4096];
        loop {
            let n = so.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            while let Some(p) = buf.iter().position(|b| *b == b'\r' || *b == b'\n') {
                let line = String::from_utf8_lossy(&buf[..p]).trim().to_string();
                buf.drain(..=p);
                if let Some(pct) = line.split_whitespace().find(|w| w.ends_with('%')).and_then(|w| w.trim_end_matches('%').parse::<i32>().ok()) {
                    if pct != last {
                        last = pct;
                        say(15.0 + pct as f64 * span, &format!("Copying the system ({pct}%)"));
                    }
                } else if !line.is_empty() {
                    tail.push(line);
                    if tail.len() > 12 {
                        tail.remove(0);
                    }
                }
            }
        }
        let mut err = String::new();
        if let Some(mut se) = child.stderr.take() {
            let _ = se.read_to_string(&mut err);
        }
        let rc = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
        log(&tail.join("\n"));
        log(&err);
        if rc == 0 || rc == 24 {
            return Ok(());
        }
        if flags == "-aHAX" && (err.contains("ACL") || err.to_lowercase().contains("xattr")) {
            continue;
        }
        return Err(format!("Copying the system failed (rsync {rc}): {}", err.lines().last().unwrap_or("")));
    }
    Err("Copying the system failed".into())
}

fn write(path: &str, text: &str, mode: u32) -> R<()> {
    use std::os::unix::fs::PermissionsExt;
    let full = format!("{TARGET}{path}");
    if let Some(p) = Path::new(&full).parent() {
        fs::create_dir_all(p).map_err(|e| format!("{path}: {e}"))?;
    }
    if fs::symlink_metadata(&full).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        let _ = fs::remove_file(&full);
    }
    fs::write(&full, text).map_err(|e| format!("{path}: {e}"))?;
    fs::set_permissions(&full, fs::Permissions::from_mode(mode)).map_err(|e| format!("{path}: {e}"))
}

fn remove(path: &str) {
    let full = format!("{TARGET}{path}");
    if Path::new(&full).is_dir() && !fs::symlink_metadata(&full).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        let _ = fs::remove_dir_all(&full);
    } else {
        let _ = fs::remove_file(&full);
    }
}

fn group_exists(name: &str) -> bool {
    fs::read_to_string(format!("{TARGET}/etc/group")).map(|t| t.lines().any(|l| l.split(':').next() == Some(name))).unwrap_or(false)
}

fn user_exists(name: &str) -> bool {
    fs::read_to_string(format!("{TARGET}/etc/passwd")).map(|t| t.lines().any(|l| l.split(':').next() == Some(name))).unwrap_or(false)
}

fn bind_system(m: &mut Mounts, uefi: bool) -> R<()> {
    for d in ["dev", "proc", "sys", "run"] {
        fs::create_dir_all(format!("{TARGET}/{d}")).map_err(|e| e.to_string())?;
    }
    m.mount(&["--bind", "/dev"], &format!("{TARGET}/dev"))?;
    m.mount(&["-t", "proc", "proc"], &format!("{TARGET}/proc"))?;
    m.mount(&["-t", "sysfs", "sysfs"], &format!("{TARGET}/sys"))?;
    m.mount(&["-t", "tmpfs", "tmpfs"], &format!("{TARGET}/run"))?;
    if uefi && Path::new("/sys/firmware/efi/efivars").is_dir() {
        let _ = m.mount(&["--bind", "/sys/firmware/efi/efivars"], &format!("{TARGET}/sys/firmware/efi/efivars"));
    }
    Ok(())
}

/// Download and install a desktop that is not on the image (Xfce, KDE Plasma) from the Debian mirrors, into the new system.
fn install_desktop(d: &Desk) -> R<()> {
    say(46.0, &format!("Downloading {} (about {} MB)", d.title, d.dl_mb));
    // name resolution inside the new system: the live system's resolver settings (the image's resolv.conf points into
    // /run, which is empty there); the file is put back as it was when the packages are in
    let target_resolv = format!("{TARGET}/etc/resolv.conf");
    let orig_link = fs::read_link(&target_resolv).ok();
    let orig_text = if orig_link.is_none() { fs::read_to_string(&target_resolv).ok() } else { None };
    let live = fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    let live = if live.contains("nameserver") { live } else { "nameserver 9.9.9.9\nnameserver 1.1.1.1\n".to_string() };
    let _ = fs::remove_file(&target_resolv);
    let _ = fs::write(&target_resolv, live);
    // the services of the desktop's packages must not be started inside the installer
    let _ = write("/usr/sbin/policy-rc.d", "#!/bin/sh\nexit 101\n", 0o755);
    let res = install_desktop_packages(d);
    remove("/usr/sbin/policy-rc.d");
    let _ = fs::remove_file(&target_resolv);
    match (orig_link, orig_text) {
        (Some(l), _) => {
            let _ = std::os::unix::fs::symlink(l, &target_resolv);
        }
        (None, Some(t)) => {
            let _ = fs::write(&target_resolv, t);
        }
        _ => {}
    }
    res
}

fn install_desktop_packages(d: &Desk) -> R<()> {
    use std::io::{BufRead, BufReader};
    let env = [("DEBIAN_FRONTEND", "noninteractive"), ("LC_ALL", "C")];
    // a Debian source in the new system (the image has one; written only if it is missing)
    let mut has_debian = false;
    let mut files = vec![format!("{TARGET}/etc/apt/sources.list")];
    if let Ok(rd) = fs::read_dir(format!("{TARGET}/etc/apt/sources.list.d")) {
        files.extend(rd.filter_map(|e| e.ok()).map(|e| e.path().to_string_lossy().into_owned()));
    }
    for f in files {
        if fs::read_to_string(&f).map(|t| t.lines().any(|l| !l.trim_start().starts_with('#') && l.contains("debian.org/debian"))).unwrap_or(false) {
            has_debian = true;
        }
    }
    if !has_debian {
        log("no Debian source in the new system: writing one");
        write(
            "/etc/apt/sources.list.d/debian.sources",
            "Types: deb\nURIs: http://deb.debian.org/debian\nSuites: trixie trixie-updates\nComponents: main contrib non-free-firmware\nSigned-By: /usr/share/keyrings/debian-archive-keyring.gpg\n\nTypes: deb\nURIs: http://deb.debian.org/debian-security\nSuites: trixie-security\nComponents: main contrib non-free-firmware\nSigned-By: /usr/share/keyrings/debian-archive-keyring.gpg\n",
            0o644,
        )?;
    }
    if !d.suite.is_empty() {
        // Packages from another Debian suite (Plasma 6.7 is in Debian testing, "forky"; Debian 13 has 6.3). The suite is added with a low
        // pin priority, so nothing else of the system moves to it: only the packages of this desktop and what they need (-t below).
        log(&format!("adding the Debian suite {} for the packages of {}", d.suite, d.title));
        write(
            &format!("/etc/apt/sources.list.d/avyx-{}.sources", d.suite),
            &format!("Types: deb\nURIs: http://deb.debian.org/debian\nSuites: {}\nComponents: main\nSigned-By: /usr/share/keyrings/debian-archive-keyring.gpg\n", d.suite),
            0o644,
        )?;
        write(
            &format!("/etc/apt/preferences.d/avyx-{}.pref", d.suite),
            &format!("Package: *\nPin: release n={}\nPin-Priority: 100\n", d.suite),
            0o644,
        )?;
        // With the newer glibc of that suite, the generic driver selection of Debian 13's initramfs-tools finds no storage driver at all
        // (measured in a container: 442 files instead of 1297, no AHCI, no virtio, no NVMe) and the installed system could not find its
        // disk. So the drivers are named explicitly, before anything is installed (the package triggers rebuild the initramfs too).
        if chroot_soft(&["/usr/libexec/avyx-initramfs-storage"]) {
            log("the storage drivers are named for the initramfs");
        } else {
            log("could not name the storage drivers for the initramfs");
        }
    }
    let mut updated = false;
    for _ in 0..2 {
        let o = run_in(&["chroot", TARGET, "apt-get", "-o", "Acquire::Retries=3", "-o", "Acquire::http::Timeout=30", "update"], None, &env)?;
        if o.ok {
            updated = true;
            break;
        }
    }
    if !updated {
        return Err(format!("The package lists of {} could not be downloaded. Check the internet connection and try again.", d.title));
    }
    say(48.0, &format!("Downloading {} (0%)", d.title));
    // Progress comes on file descriptor 3 (a pipe that this program reads); the output of apt and of the maintainer scripts goes to a
    // file. Scripts that write to a closed or broken standard output fail ("echo: I/O error", seen with bamfdaemon, a dependency of
    // the Xfce dock), so standard output must be an ordinary file.
    let outlog = "/tmp/avyx-apt.out";
    let mut argv: Vec<String> = ["sh", "-c", "exec \"$@\" 3>&1 >>/tmp/avyx-apt.out", "sh", "chroot", TARGET, "apt-get", "-y", "--no-install-recommends", "-o", "APT::Status-Fd=3", "-o", "Acquire::Retries=3", "-o", "Acquire::http::Timeout=30", "-o", "Dpkg::Options::=--force-confold", "-o", "Dpkg::Options::=--force-confdef", "install"]
        .iter()
        .map(|x| x.to_string())
        .collect();
    if !d.suite.is_empty() {
        // after "install" the packages follow; -t must come before the command word
        let at = argv.iter().position(|x| x == "install").unwrap_or(argv.len());
        argv.insert(at, d.suite.clone());
        argv.insert(at, "-t".to_string());
    }
    argv.extend(d.packages.iter().cloned());
    log(&format!("$ {}", argv.join(" ")));
    let errlog = "/tmp/avyx-apt.err";
    let errf = OpenOptions::new().create(true).write(true).truncate(true).open(errlog).map_err(|e| e.to_string())?;
    let _ = fs::write(outlog, "");
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::from(errf));
    for (k, v) in env {
        c.env(k, v);
    }
    let mut child = c.spawn().map_err(|_| "required program is missing: sh".to_string())?;
    let (mut last_dl, mut last_pm) = (-1i32, -1i32);
    if let Some(so) = child.stdout.take() {
        // read raw lines: a line that is not valid UTF-8 must not end the loop, or apt's pipe is closed and the maintainer scripts
        // that write to it fail ("echo: I/O error", seen with bamfdaemon)
        let mut rd = BufReader::new(so);
        let mut raw: Vec<u8> = Vec::new();
        loop {
            raw.clear();
            match rd.read_until(b'\n', &mut raw) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
            let line = String::from_utf8_lossy(&raw).trim_end_matches(|c| c == '\n' || c == '\r').to_string();
            let mut f = line.splitn(4, ':');
            let kind = f.next().unwrap_or("");
            let _name = f.next();
            let pct = f.next().and_then(|x| x.trim().parse::<f64>().ok());
            if let Some(pct) = pct {
                let p = pct as i32;
                if kind == "dlstatus" && p != last_dl {
                    last_dl = p;
                    say(48.0 + pct * 0.12, &format!("Downloading {} ({p}%)", d.title));
                } else if kind == "pmstatus" && p != last_pm {
                    last_pm = p;
                    say(60.0 + pct * 0.20, &format!("Installing {} ({p}%)", d.title));
                }
            } else {
                log(&line);
            }
        }
        let _ = std::io::copy(&mut rd, &mut std::io::sink());
    }
    let mut ok = child.wait().map(|s| s.success()).unwrap_or(false);
    log(&String::from_utf8_lossy(&fs::read(outlog).unwrap_or_default()));
    if !ok {
        // one more try: finish configuring what was unpacked and fix what is broken (output is collected, not streamed)
        log("the installation of the desktop stopped: running dpkg --configure -a and apt-get -f install");
        let r1 = run_in(&["chroot", TARGET, "dpkg", "--configure", "-a", "--force-confold"], None, &env);
        let r2 = run_in(&["chroot", TARGET, "apt-get", "-y", "-f", "--no-install-recommends", "-o", "Dpkg::Options::=--force-confold", "-o", "Dpkg::Options::=--force-confdef", "install"], None, &env);
        ok = r1.map(|o| o.ok).unwrap_or(false) && r2.map(|o| o.ok).unwrap_or(false);
        if !ok && d.packages.iter().any(|p| p == "plank") {
            // last resort: a working desktop without the Plank dock is better than none
            log("still failing: removing the Plank dock and finishing the rest");
            let _ = run_in(&["chroot", TARGET, "dpkg", "--purge", "--force-all", "plank", "libplank1", "bamfdaemon"], None, &env);
            let _ = run_in(&["chroot", TARGET, "dpkg", "--configure", "-a", "--force-confold"], None, &env);
            let r3 = run_in(&["chroot", TARGET, "apt-get", "-y", "-f", "--no-install-recommends", "-o", "Dpkg::Options::=--force-confold", "-o", "Dpkg::Options::=--force-confdef", "install"], None, &env);
            ok = r3.map(|o| o.ok).unwrap_or(false);
        }
    }
    if !ok {
        let err = fs::read_to_string(errlog).unwrap_or_default();
        log(&err);
        let last = err.lines().rev().find(|l| l.starts_with("E:")).unwrap_or("").to_string();
        return Err(format!("Installing {} failed. {}", d.title, last));
    }
    if d.id == "kde" {
        tahoe_runtime(&d.suite);
    }
    chroot_soft(&["apt-get", "clean"]);
    say(80.0, &format!("{} is installed", d.title));
    Ok(())
}

/// The Tahoe-style KDE theme bundle that the image build staged (see tools/tahoe/stage.sh); "status" says "ok" only when it is complete.
const TAHOE: &str = "/usr/share/avyx/kde-theme";

fn tahoe_ready() -> bool {
    fs::read_to_string(format!("{TARGET}{TAHOE}/status")).map(|t| t.trim() == "ok").unwrap_or(false)
        && Path::new(&format!("{TARGET}{TAHOE}/system.tar.xz")).exists()
        && Path::new(&format!("{TARGET}{TAHOE}/home.tar.xz")).exists()
}

/// KDE: the compiled parts of the theme (KWin effects, widget plugins, Qt style, QML modules) go into the new system, after the
/// Plasma packages (they were built against the same Plasma and Qt). Returns whether the bundle was used.
fn tahoe_system() -> bool {
    if !tahoe_ready() {
        log("no Tahoe theme bundle on this image: KDE keeps the MacTahoe look-and-feel of the image");
        return false;
    }
    say(81.0, "Installing the Tahoe-style theme");
    let archive = format!("{TARGET}{TAHOE}/system.tar.xz");
    let o = run_soft(&["tar", "-C", TARGET, "-xJf", &archive]);
    if !o.ok {
        log("the Tahoe theme's system files could not be unpacked; KDE keeps the MacTahoe look-and-feel of the image");
    }
    o.ok
}

/// KDE: the compiled parts and the widgets of the theme need libraries and QML modules that the KDE package set does not bring. The image
/// build lists them (tools/tahoe/stage.sh, runtime-packages.txt). Only what is missing in the new system is installed, from the suite of
/// Plasma; a failure is logged and does not stop the installation (the base system is complete without them).
fn tahoe_runtime(suite: &str) {
    if !tahoe_ready() || !Path::new(&format!("{TARGET}{TAHOE}/runtime-packages.txt")).exists() {
        return;
    }
    let script = format!(
        "while read -r p; do [ -n \"$p\" ] || continue; [ \"$(dpkg-query -W -f='${{db:Status-Status}}' \"$p\" 2>/dev/null)\" = installed ] || echo \"$p\"; done < {TAHOE}/runtime-packages.txt"
    );
    let o = match chroot(&["sh", "-c", &script]) {
        Ok(o) => o,
        Err(_) => return,
    };
    let missing: Vec<&str> = o.stdout.lines().map(|l| l.trim()).filter(|l| ident_ok(l, "+-.")).collect();
    if missing.is_empty() {
        log("the Tahoe theme's runtime packages are all present");
        return;
    }
    log(&format!("the Tahoe theme needs {} more packages: {}", missing.len(), missing.join(" ")));
    let mut argv: Vec<&str> = vec![
        "apt-get", "-y", "--no-install-recommends", "-o", "Dpkg::Options::=--force-confold", "-o", "Dpkg::Options::=--force-confdef", "-o",
        "Acquire::Retries=3", "-o", "Acquire::http::Timeout=30",
    ];
    if !suite.is_empty() {
        argv.push("-t");
        argv.push(suite);
    }
    argv.push("install");
    argv.extend(missing.iter().copied());
    if chroot_soft(&argv) {
        log("the Tahoe theme's runtime packages are installed");
    } else {
        log("the Tahoe theme's runtime packages could not all be installed (continuing)");
    }
}

/// KDE: the theme's settings, widgets, icons and cursors go into the new user's home (paths of the build user are rewritten); the
/// first sign-in then builds the menu bar and the dock with the theme's layout script.
fn tahoe_home(user: &str) {
    if !tahoe_ready() || !ident_ok(user, "-_") {
        return;
    }
    let home = format!("/home/{user}");
    let archive = format!("{TARGET}{TAHOE}/home.tar.xz");
    let o = run_soft(&["tar", "-C", &format!("{TARGET}{home}"), "-xJf", &archive]);
    if !o.ok {
        log("the Tahoe theme's files could not be unpacked into the home directory");
        return;
    }
    chroot_soft(&["sh", "-c", &format!("grep -rIl '/home/tester' '{home}' | xargs -r sed -i 's#/home/tester#{home}#g'")]);
    let _ = fs::create_dir_all(format!("{TARGET}{home}/.config/avyx"));
    let _ = fs::write(format!("{TARGET}{home}/.config/avyx/tahoe-staged"), "staged by the AVYX installer\n");
    chroot_soft(&["chown", "-R", &format!("{user}:{user}"), &home]);
    log("the Tahoe-style theme is in place for the new user");
}

/// Which desktop starts, and how the user gets in (automatic sign-in or the sign-in screen).
fn configure_desktop(cfg: &Cfg) -> R<()> {
    let (user, d) = (&cfg.username, &cfg.desktop);
    let ddir = "/etc/systemd/system/getty@tty1.service.d";
    let key = |text: &str, k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
    // GNOME (its sign-in screen stays on the system whatever is chosen; it is switched off when another desktop is chosen)
    let live_acc = fs::read_to_string(format!("{TARGET}/var/lib/AccountsService/users/avyx")).unwrap_or_default();
    let gnome_session = key(&live_acc, "Session=").unwrap_or_else(|| "gnome".to_string());
    remove("/var/lib/AccountsService/users/avyx");
    remove("/etc/xdg/autostart/avyx-live-welcome.desktop");
    write(
        "/etc/gdm3/daemon.conf",
        &format!(
            "[daemon]\nAutomaticLoginEnable={}\nAutomaticLogin={}\nWaylandEnable=true\n\n[security]\n\n[xdmcp]\n\n[chooser]\n\n[debug]\n",
            cfg.autologin && d.id == "gnome",
            user
        ),
        0o644,
    )?;
    write(&format!("/var/lib/AccountsService/users/{user}"), &format!("[User]\nSession={gnome_session}\nSystemAccount=false\n"), 0o600)?;
    let dm_unit = |dm: &str| -> Option<String> {
        ["/usr/lib/systemd/system", "/lib/systemd/system"].iter().map(|b| format!("{b}/{dm}.service")).find(|p| Path::new(&format!("{TARGET}{p}")).exists())
    };
    match d.id.as_str() {
        "avyx" => {
            // AVYX's own desktop starts from the first console (profile.d script); no display manager
            if cfg.autologin {
                write(&format!("{ddir}/autologin.conf"), &format!("[Service]\nExecStart=\nExecStart=-/sbin/agetty -o '-f -p -- \\\\u' --noclear --autologin {user} %I $TERM\nType=idle\n"), 0o644)?;
            } else {
                write(&format!("{ddir}/autologin.conf"), "", 0o644)?;
            }
            chroot_soft(&["systemctl", "disable", "gdm3.service"]);
            remove("/etc/systemd/system/display-manager.service");
            chroot_soft(&["systemctl", "set-default", "multi-user.target"]);
        }
        id => {
            write(&format!("{ddir}/autologin.conf"), "", 0o644)?;
            chroot_soft(&["systemctl", "set-default", "graphical.target"]);
            if d.dm != "gdm3" {
                chroot_soft(&["systemctl", "disable", "gdm3.service"]);
                chroot_soft(&["systemctl", "enable", &format!("{}.service", d.dm)]);
                let want = format!("{}.service", d.dm);
                let link = format!("{TARGET}/etc/systemd/system/display-manager.service");
                let ok = fs::read_link(&link).map(|l| l.to_string_lossy().ends_with(&want)).unwrap_or(false);
                if !ok {
                    if let Some(unit) = dm_unit(&d.dm) {
                        remove("/etc/systemd/system/display-manager.service");
                        let _ = std::os::unix::fs::symlink(unit, &link);
                    }
                }
                let bin = ["/usr/sbin", "/usr/bin"].iter().map(|b| format!("{b}/{}", d.dm)).find(|p| Path::new(&format!("{TARGET}{p}")).exists());
                if let Some(b) = bin {
                    write("/etc/X11/default-display-manager", &format!("{b}\n"), 0o644)?;
                }
            }
            match id {
                "kde" => {
                    let sess = ["/usr/share/wayland-sessions/plasma.desktop", "/usr/share/xsessions/plasma.desktop", "/usr/share/xsessions/plasmax11.desktop"]
                        .iter()
                        .find(|p| Path::new(&format!("{TARGET}{p}")).exists())
                        .map(|p| p.rsplit('/').next().unwrap_or("plasma.desktop").to_string());
                    let mut conf = String::new();
                    if cfg.autologin {
                        conf.push_str(&format!("[Autologin]\nUser={user}\n"));
                        if let Some(s) = sess {
                            conf.push_str(&format!("Session={s}\n"));
                        }
                    }
                    write("/etc/sddm.conf.d/avyx.conf", &conf, 0o644)?;
                }
                "xfce" => {
                    let mut conf = String::from("[Seat:*]\nuser-session=xfce\n");
                    if cfg.autologin {
                        conf.push_str(&format!("autologin-user={user}\nautologin-user-timeout=0\nautologin-session=xfce\n"));
                    }
                    write("/etc/lightdm/lightdm.conf.d/50-avyx.conf", &conf, 0o644)?;
                }
                _ => {}
            }
        }
    }
    write("/etc/avyx/desktop", &format!("{}\n", d.id), 0o644)?;
    Ok(())
}

fn configure(cfg: &Cfg, lay: &Layout) -> R<()> {
    say(82.0, "Setting up your account");
    let (user, host) = (&cfg.username, &cfg.hostname);

    // the live user only exists for the live session
    if user_exists("avyx") {
        if !chroot_soft(&["userdel", "-r", "-f", "avyx"]) {
            for f in ["passwd", "shadow", "group", "gshadow"] {
                let p = format!("{TARGET}/etc/{f}");
                if let Ok(t) = fs::read_to_string(&p) {
                    let kept: String = t.lines().filter(|l| !l.starts_with("avyx:")).map(|l| format!("{l}\n")).collect();
                    let _ = fs::write(&p, kept);
                }
            }
        }
        remove("/home/avyx");
    }
    let groups: Vec<&str> = GROUPS.iter().copied().filter(|g| group_exists(g)).collect();
    chroot(&["useradd", "-m", "-s", "/bin/bash", "-c", &cfg.fullname, "-G", &groups.join(","), user])?;
    let o = run_in(&["chroot", TARGET, "chpasswd"], Some(&format!("{user}:{}\n", cfg.password)), &[])?;
    if !o.ok {
        return Err(format!("Could not set the password: {}", o.stderr.trim()));
    }
    chroot_soft(&["usermod", "-p", "*", "root"]); // root login stays disabled; use sudo
    if cfg.desktop.id == "kde" {
        tahoe_home(user);
    }

    write("/etc/hostname", &format!("{host}\n"), 0o644)?;
    write("/etc/hosts", &format!("127.0.0.1\tlocalhost\n127.0.1.1\t{host}\n::1\t\tlocalhost ip6-localhost ip6-loopback\n"), 0o644)?;
    let tzfile = format!("{TARGET}/usr/share/zoneinfo/{}", cfg.timezone);
    if Path::new(&tzfile).exists() {
        remove("/etc/localtime");
        let _ = std::os::unix::fs::symlink(format!("/usr/share/zoneinfo/{}", cfg.timezone), format!("{TARGET}/etc/localtime"));
        write("/etc/timezone", &format!("{}\n", cfg.timezone), 0o644)?;
    }
    write("/etc/default/keyboard", &format!("XKBMODEL=\"pc105\"\nXKBLAYOUT=\"{}\"\nXKBVARIANT=\"{}\"\nXKBOPTIONS=\"\"\nBACKSPACE=\"guess\"\n", cfg.keyboard, cfg.variant), 0o644)?;

    // the live session's password-less sudo rule goes away; the administrator group (sudo) needs the password
    remove("/etc/sudoers.d/90-avyx-live");
    remove("/etc/sudoers.d/live");

    // which desktop starts and how the user gets in (automatic sign-in or the sign-in screen)
    configure_desktop(cfg)?;
    remove("/etc/avyx/live.conf");
    write("/etc/avyx/installed", &format!("installed {}\n", chrono_like_now()), 0o644)?;
    write("/etc/machine-id", "", 0o644)?;

    let mut fstab = format!("# /etc/fstab: written by the AVYX installer\nUUID={} / ext4 defaults,noatime 0 1\n", blkid_value(&lay.root, "UUID")?);
    if let Some(b) = &lay.boot {
        fstab.push_str(&format!("UUID={} /boot ext4 defaults,noatime 0 2\n", blkid_value(b, "UUID")?));
    }
    if let Some(e) = &lay.esp {
        fstab.push_str(&format!("UUID={} /boot/efi vfat umask=0077,shortname=winnt 0 2\n", blkid_value(e, "UUID")?));
    }
    write("/etc/fstab", &fstab, 0o644)?;
    if let Some(l) = &lay.luks {
        // the initramfs unlocks the root container: the entry is marked `initramfs` so the hook includes it however it detects the root device,
        // and CRYPTSETUP=y keeps cryptsetup and the crypto modules in every initramfs of this system
        let uuid = blkid_value(l, "UUID")?;
        write("/etc/crypttab", &format!("# written by the AVYX installer; the root file system is unlocked in the initramfs\n{MAPPER} UUID={uuid} none luks,initramfs\n"), 0o644)?;
        write("/etc/cryptsetup-initramfs/conf-hook", "CRYPTSETUP=y\n", 0o644)?;
    }
    Ok(())
}

fn chrono_like_now() -> String {
    run_soft(&["date", "-u", "+%Y-%m-%dT%H:%M:%SZ"]).stdout.trim().to_string()
}

/// UEFI with Secure Boot: the firmware starts shim (signed by Microsoft), shim starts the signed GRUB and GRUB starts the signed
/// kernel (all three come from Debian's signed packages on this image). This puts the signed files where the firmware and the signed GRUB
/// look for them, whatever `grub-install` did: the removable path (EFI/BOOT), the named entry (EFI/AVYX) and /EFI/debian, where the signed GRUB
/// takes its configuration from. The fallback program fbx64.efi and its .CSV file are not kept: at the first start they would rewrite the boot
/// entries and reset the machine.
fn signed_boot_chain() -> R<()> {
    let efi = format!("{TARGET}/boot/efi/EFI");
    let shim = format!("{TARGET}/usr/lib/shim/shimx64.efi.signed");
    let grub = format!("{TARGET}/usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed");
    let mm = format!("{TARGET}/usr/lib/shim/mmx64.efi.signed");
    if !Path::new(&shim).is_file() || !Path::new(&grub).is_file() {
        log("the signed shim or GRUB is not installed on this image: the installed system will start with Secure Boot off only");
        return Ok(());
    }
    // the stub configuration grub-install wrote: it finds the real /boot/grub/grub.cfg by the file system UUID
    let stub = ["AVYX", "BOOT", "debian"].iter().map(|d| format!("{efi}/{d}/grub.cfg")).find(|p| Path::new(p).is_file()).and_then(|p| fs::read(p).ok());
    let Some(stub) = stub else {
        return Err("grub-install did not write its configuration file into the EFI system partition".into());
    };
    let copy = |from: &str, to: &str| -> R<()> {
        fs::copy(from, to).map(|_| ()).map_err(|e| format!("copy {from} to {to}: {e}"))
    };
    for (dir, loader) in [("BOOT", "BOOTX64.EFI"), ("AVYX", "shimx64.efi")] {
        let d = format!("{efi}/{dir}");
        fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        copy(&shim, &format!("{d}/{loader}"))?;
        copy(&grub, &format!("{d}/grubx64.efi"))?;
        if Path::new(&mm).is_file() {
            copy(&mm, &format!("{d}/mmx64.efi"))?;
        }
        let _ = fs::remove_file(format!("{d}/fbx64.efi"));
        let _ = fs::remove_file(format!("{d}/BOOTX64.CSV"));
    }
    for dir in ["BOOT", "AVYX", "debian"] {
        let d = format!("{efi}/{dir}");
        fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        fs::write(format!("{d}/grub.cfg"), &stub).map_err(|e| format!("{d}/grub.cfg: {e}"))?;
        let _ = fs::remove_file(format!("{d}/BOOTX64.CSV"));
    }
    let _ = fs::remove_file(format!("{efi}/debian/fbx64.efi"));
    log("signed boot chain installed: shim, signed GRUB (EFI/BOOT, EFI/AVYX), configuration stub in EFI/BOOT, EFI/AVYX and EFI/debian");
    Ok(())
}

fn install_bootloader(cfg: &Cfg, lay: &Layout, m: &mut Mounts) -> R<()> {
    say(88.0, "Installing the boot loader");
    if let Some(e) = &lay.esp {
        fs::create_dir_all(format!("{TARGET}/boot/efi")).map_err(|er| er.to_string())?;
        m.mount(&[e], &format!("{TARGET}/boot/efi"))?;
    }
    // the installed system boots from the disk: the live-boot hooks are not needed and would only slow the initramfs
    chroot_soft(&["apt-get", "-y", "purge", "live-boot", "live-boot-initramfs-tools"]);
    let mut grub = String::new();
    grub.push_str("GRUB_DEFAULT=0\nGRUB_TIMEOUT_STYLE=hidden\nGRUB_TIMEOUT=2\nGRUB_DISTRIBUTOR=\"AVYX\"\n");
    // same kernel hardening as the live image (measured on the installed system by avyx-audit)
    const HARDEN: &str = "slab_nomerge init_on_alloc=1 init_on_free=1 page_alloc.shuffle=1 randomize_kstack_offset=on vsyscall=none debugfs=off lockdown=integrity";
    // the passphrase of an encrypted disk is typed at a plain text prompt: the boot splash does not draw one, so an encrypted system starts without it
    let splash = if cfg.encrypt { "" } else { "splash " };
    grub.push_str(&format!("GRUB_CMDLINE_LINUX_DEFAULT=\"quiet {splash}loglevel=3 {HARDEN} {}\"\n", cfg.extra_cmdline));
    grub.push_str("GRUB_CMDLINE_LINUX=\"\"\nGRUB_DISABLE_OS_PROBER=true\nGRUB_GFXPAYLOAD_LINUX=keep\n");
    write("/etc/default/grub", &grub, 0o644)?;
    say(90.0, "Building the initial RAM disk");
    chroot(&["update-initramfs", "-u", "-k", "all"])?;
    // the installed system must find its disk: check that the initramfs carries a storage driver (or has the root driver built in)
    let has_storage = chroot_soft(&["sh", "-c", "lsinitramfs /boot/initrd.img-* | grep -q -E '/(ahci|virtio_blk|nvme|sd_mod|ata_piix)\\.ko'"]);
    log(&format!("initramfs carries storage drivers: {has_storage}"));
    if !has_storage && !cfg.desktop.suite.is_empty() {
        return Err("the initial RAM disk of the new system has no storage driver, so the system would not start".to_string());
    }
    if cfg.encrypt {
        // without the unlock program, the crypto modules and the root entry the new system would stop at "waiting for the root device".
        // (cryptsetup-initramfs of Debian 13 keeps the root entry in cryptroot/crypttab; the older name conf/conf.d/cryptroot is accepted too)
        let has_crypt = chroot_soft(&["sh", "-c", "for f in /boot/initrd.img-*; do l=$(lsinitramfs \"$f\") || exit 1; for k in 'cryptroot/crypttab$|conf/conf.d/cryptroot$' 'sbin/cryptsetup$' 'dm-crypt\\.ko'; do echo \"$l\" | grep -q -E \"$k\" || { echo \"missing in $f: $k\"; exit 1; }; done; done"]);
        log(&format!("initramfs can unlock the encrypted root: {has_crypt}"));
        if !has_crypt {
            return Err("the initial RAM disk of the new system cannot unlock the encrypted disk, so the system would not start".to_string());
        }
    }
    say(93.0, "Installing GRUB");
    if cfg.uefi {
        chroot(&["grub-install", "--target=x86_64-efi", "--efi-directory=/boot/efi", "--bootloader-id=AVYX", "--removable", "--no-nvram"])?;
        // also register a boot entry in the firmware when it lets us (not fatal: the removable path above always works)
        chroot_soft(&["grub-install", "--target=x86_64-efi", "--efi-directory=/boot/efi", "--bootloader-id=AVYX"]);
    } else {
        chroot(&["grub-install", "--target=i386-pc", "--recheck", &cfg.disk])?;
    }
    chroot(&["update-grub"])?;
    if cfg.uefi {
        // not fatal: what grub-install wrote already starts under Secure Boot (the boot lab tests that: evidence on the ci-boot branch), this step only
        // makes sure the signed files and the configuration stub are in every folder that firmware or GRUB look at
        if let Err(e) = signed_boot_chain() {
            log(&format!("signed boot chain step failed ({e}); keeping what grub-install wrote"));
        }
    }
    Ok(())
}

fn install(cfg_json: &Value) -> R<()> {
    // SAFETY: geteuid has no preconditions
    if unsafe { geteuid() } != 0 {
        return Err("The installer must run as root".into());
    }
    say(1.0, "Checking");
    let cfg = parse_cfg(cfg_json)?;
    if cfg.desktop.downloaded() {
        // before anything on the disk is touched
        say(2.0, &format!("Checking the internet connection ({} is downloaded during the installation)", cfg.desktop.title));
        if !internet_ok() {
            return Err(format!(
                "{} is downloaded during the installation, but the internet cannot be reached. Connect to a network and try again, or choose GNOME or the AVYX desktop (they are on this USB stick and need no internet). Nothing was changed on your disk.",
                cfg.desktop.title
            ));
        }
    }
    let mut mounts = Mounts::default();
    let res = (|| -> R<()> {
        fs::create_dir_all(RUN).map_err(|e| e.to_string())?;
        let lay = partition_and_format(&cfg, &mut mounts)?;
        say(12.0, "Mounting");
        mounts.mount(&[&lay.root], TARGET)?;
        if let Some(b) = &lay.boot {
            mounts.mount(&[b], &format!("{TARGET}/boot"))?;
        }
        let (src, from_live) = match find_source(&mut mounts) {
            Some(s) => (s, false),
            None => {
                log("pristine image not found; copying the running system instead");
                ("/".to_string(), true)
            }
        };
        copy_system(&src, TARGET, from_live, if cfg.desktop.downloaded() { 0.30 } else { 0.65 })?;
        for d in ["proc", "sys", "dev", "run", "tmp", "mnt", "media", "home"] {
            let _ = fs::create_dir_all(format!("{TARGET}/{d}"));
        }
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(format!("{TARGET}/tmp"), fs::Permissions::from_mode(0o1777));
        }
        bind_system(&mut mounts, cfg.uefi)?;
        if cfg.desktop.downloaded() {
            install_desktop(&cfg.desktop)?;
            if cfg.desktop.id == "kde" {
                tahoe_system();
            }
        }
        configure(&cfg, &lay)?;
        install_bootloader(&cfg, &lay, &mut mounts)?;
        say(97.0, "Finishing");
        Ok(())
    })();
    run_soft(&["sync"]);
    mounts.release();
    run_soft(&["sync"]);
    res?;
    say(100.0, "Done");
    Ok(())
}

extern "C" {
    fn geteuid() -> u32;
}

fn simulate() {
    for (p, m) in [(1.0, "Checking"), (4.0, "Preparing the disk"), (8.0, "Formatting"), (12.0, "Mounting")] {
        say(p, m);
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    for p in (0..=100).step_by(10) {
        say(15.0 + p as f64 * 0.65, &format!("Copying the system ({p}%)"));
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    for (p, m) in [(82.0, "Setting up your account"), (90.0, "Installing the boot loader"), (97.0, "Finishing"), (100.0, "Done")] {
        say(p, m);
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    if has("--list-disks") {
        let disks: Vec<Value> = list_disks()
            .into_iter()
            .map(|d| json!({"path": d.path, "name": d.name, "size": d.size, "model": d.model, "removable": d.removable, "tran": d.tran}))
            .collect();
        println!("{}", json!({"uefi": is_uefi(), "disks": disks}));
    } else if has("--pick-disk") {
        match pick_disk() {
            Some(d) => println!("{d}"),
            None => {
                println!();
                std::process::exit(1);
            }
        }
    } else if has("--check-net") {
        let ok = internet_ok();
        println!("{}", if ok { "online" } else { "offline" });
        std::process::exit(if ok { 0 } else { 1 });
    } else if has("--simulate") {
        simulate();
        println!("@@DONE");
    } else if has("--run") {
        let mut input = String::new();
        let _ = std::io::stdin().read_to_string(&mut input);
        let cfg: Value = match serde_json::from_str(&input) {
            Ok(v) => v,
            Err(e) => {
                println!("@@ERR Unexpected error: {e}");
                std::process::exit(1);
            }
        };
        match install(&cfg) {
            Ok(()) => println!("@@DONE"),
            Err(e) => {
                log(&format!("FAILED: {e}"));
                println!("@@ERR {e}");
                std::process::exit(1);
            }
        }
    } else {
        eprintln!("usage: avyx-install --list-disks | --pick-disk | --check-net | --simulate | --run  (config JSON on stdin)");
        std::process::exit(2);
    }
}
