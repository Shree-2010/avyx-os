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
const MIN_DISK: u64 = 6 * 1024 * 1024 * 1024;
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
        return Err(format!("{disk} is too small ({:.1} GB); at least 6 GB is needed", size as f64 / 1e9));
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
    Ok(Cfg { disk, username: user, fullname, password, hostname, timezone: tz, keyboard: kb, variant: var, autologin: v["autologin"].as_bool().unwrap_or(true), extra_cmdline: extra, uefi })
}

// ------------------------------------------------------------------------------------ steps
fn partition_and_format(disk: &str, uefi: bool) -> R<(Option<String>, String)> {
    say(4.0, "Preparing the disk");
    run(&["wipefs", "-a", "-f", disk])?;
    let script = if uefi { "label: gpt\n,512M,U\n,,L\n" } else { "label: dos\n,,L,*\n" };
    let o = run_in(&["sfdisk", "--wipe", "always", "--wipe-partitions", "always", disk], Some(script), &[])?;
    if !o.ok {
        return Err(format!("sfdisk failed: {}", o.stderr.trim()));
    }
    run_soft(&["blockdev", "--rereadpt", disk]);
    run_soft(&["udevadm", "settle", "--timeout=20"]);
    let esp = uefi.then(|| part_path(disk, 1));
    let root = part_path(disk, if uefi { 2 } else { 1 });
    let mut seen = false;
    for _ in 0..40 {
        if Path::new(&root).exists() && esp.as_ref().map(|e| Path::new(e).exists()).unwrap_or(true) {
            seen = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if !seen {
        return Err("The new partitions did not appear".into());
    }
    say(8.0, "Formatting");
    if let Some(e) = &esp {
        run(&["mkfs.vfat", "-F", "32", "-n", "AVYXEFI", e])?;
    }
    run(&["mkfs.ext4", "-F", "-q", "-m", "1", "-L", "AVYX", &root])?;
    run_soft(&["udevadm", "settle", "--timeout=20"]);
    Ok((esp, root))
}

#[derive(Default)]
struct Mounts(Vec<String>);

impl Mounts {
    fn mount(&mut self, args: &[&str], target: &str) -> R<()> {
        fs::create_dir_all(target).map_err(|e| e.to_string())?;
        let mut v = vec!["mount"];
        v.extend_from_slice(args);
        v.push(target);
        run(&v)?;
        self.0.push(target.to_string());
        Ok(())
    }
    fn release(&mut self) {
        for t in self.0.drain(..).rev() {
            if !run_soft(&["umount", &t]).ok {
                run_soft(&["umount", "-l", &t]);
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

fn copy_system(src: &str, dst: &str, from_live_root: bool) -> R<()> {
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
                        say(15.0 + pct as f64 * 0.65, &format!("Copying the system ({pct}%)"));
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

fn configure(cfg: &Cfg, esp: &Option<String>, root: &str) -> R<()> {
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

    // login: automatic (then the lock screen asks for the password) or the normal text login that starts the desktop
    let ddir = "/etc/systemd/system/getty@tty1.service.d";
    if cfg.autologin {
        write(&format!("{ddir}/autologin.conf"), &format!("[Service]\nExecStart=\nExecStart=-/sbin/agetty -o '-f -p -- \\\\u' --noclear --autologin {user} %I $TERM\nType=idle\n"), 0o644)?;
    } else {
        write(&format!("{ddir}/autologin.conf"), "", 0o644)?;
    }
    remove("/etc/avyx/live.conf");
    write("/etc/avyx/installed", &format!("installed {}\n", chrono_like_now()), 0o644)?;
    write("/etc/machine-id", "", 0o644)?;

    let mut fstab = format!("# /etc/fstab: written by the AVYX installer\nUUID={} / ext4 defaults,noatime 0 1\n", blkid_value(root, "UUID")?);
    if let Some(e) = esp {
        fstab.push_str(&format!("UUID={} /boot/efi vfat umask=0077,shortname=winnt 0 2\n", blkid_value(e, "UUID")?));
    }
    write("/etc/fstab", &fstab, 0o644)?;
    Ok(())
}

fn chrono_like_now() -> String {
    run_soft(&["date", "-u", "+%Y-%m-%dT%H:%M:%SZ"]).stdout.trim().to_string()
}

fn install_bootloader(cfg: &Cfg, esp: &Option<String>, m: &mut Mounts) -> R<()> {
    say(88.0, "Installing the boot loader");
    if let Some(e) = esp {
        fs::create_dir_all(format!("{TARGET}/boot/efi")).map_err(|er| er.to_string())?;
        m.mount(&[e], &format!("{TARGET}/boot/efi"))?;
    }
    // the installed system boots from the disk: the live-boot hooks are not needed and would only slow the initramfs
    chroot_soft(&["apt-get", "-y", "purge", "live-boot", "live-boot-initramfs-tools"]);
    let mut grub = String::new();
    grub.push_str("GRUB_DEFAULT=0\nGRUB_TIMEOUT_STYLE=hidden\nGRUB_TIMEOUT=2\nGRUB_DISTRIBUTOR=\"AVYX\"\n");
    // same kernel hardening as the live image (measured on the installed system by avyx-audit)
    const HARDEN: &str = "slab_nomerge init_on_alloc=1 init_on_free=1 page_alloc.shuffle=1 randomize_kstack_offset=on vsyscall=none debugfs=off lockdown=integrity";
    grub.push_str(&format!("GRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash loglevel=3 {HARDEN} {}\"\n", cfg.extra_cmdline));
    grub.push_str("GRUB_CMDLINE_LINUX=\"\"\nGRUB_DISABLE_OS_PROBER=true\nGRUB_GFXPAYLOAD_LINUX=keep\n");
    write("/etc/default/grub", &grub, 0o644)?;
    say(90.0, "Building the initial RAM disk");
    chroot(&["update-initramfs", "-u", "-k", "all"])?;
    say(93.0, "Installing GRUB");
    if cfg.uefi {
        chroot(&["grub-install", "--target=x86_64-efi", "--efi-directory=/boot/efi", "--bootloader-id=AVYX", "--removable", "--no-nvram"])?;
        // also register a boot entry in the firmware when it lets us (not fatal: the removable path above always works)
        chroot_soft(&["grub-install", "--target=x86_64-efi", "--efi-directory=/boot/efi", "--bootloader-id=AVYX"]);
    } else {
        chroot(&["grub-install", "--target=i386-pc", "--recheck", &cfg.disk])?;
    }
    chroot(&["update-grub"])?;
    Ok(())
}

fn install(cfg_json: &Value) -> R<()> {
    // SAFETY: geteuid has no preconditions
    if unsafe { geteuid() } != 0 {
        return Err("The installer must run as root".into());
    }
    say(1.0, "Checking");
    let cfg = parse_cfg(cfg_json)?;
    let mut mounts = Mounts::default();
    let res = (|| -> R<()> {
        fs::create_dir_all(RUN).map_err(|e| e.to_string())?;
        let (esp, root) = partition_and_format(&cfg.disk, cfg.uefi)?;
        say(12.0, "Mounting");
        mounts.mount(&[&root], TARGET)?;
        let (src, from_live) = match find_source(&mut mounts) {
            Some(s) => (s, false),
            None => {
                log("pristine image not found; copying the running system instead");
                ("/".to_string(), true)
            }
        };
        copy_system(&src, TARGET, from_live)?;
        for d in ["proc", "sys", "dev", "run", "tmp", "mnt", "media", "home"] {
            let _ = fs::create_dir_all(format!("{TARGET}/{d}"));
        }
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(format!("{TARGET}/tmp"), fs::Permissions::from_mode(0o1777));
        }
        bind_system(&mut mounts, cfg.uefi)?;
        configure(&cfg, &esp, &root)?;
        install_bootloader(&cfg, &esp, &mut mounts)?;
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
        eprintln!("usage: avyx-install --list-disks | --pick-disk | --simulate | --run  (config JSON on stdin)");
        std::process::exit(2);
    }
}
