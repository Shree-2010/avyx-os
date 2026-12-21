//! avyx-vault: encrypted vaults (LUKS2 files) and BitLocker drives from Windows, for Settings > Encryption.
//!
//! A vault is one file (`~/Vaults/NAME.avyxvault`) that is an encrypted disk of its own. Create it, open it with the
//! password, work in the folder `~/Vaults/NAME`, close it: the file is unreadable without the password. The password is
//! read from standard input and never appears on a command line. These commands run as root (Settings calls them
//! through sudo), so everything the user can influence is checked first.
//!
//!   avyx-vault create FILE SIZE_MB USER      password on stdin
//!   avyx-vault open FILE USER                password on stdin; prints the folder the vault is opened in
//!   avyx-vault close NAME USER
//!   avyx-vault list USER                     open vaults, one `name<TAB>folder` per line (no root needed)
//!   avyx-vault bl-open DEVICE USER           unlock a BitLocker partition (password or recovery key on stdin)
//!   avyx-vault bl-close DEVICE USER
//!   avyx-vault bl-list                       BitLocker partitions found, one `device<TAB>size<TAB>label` per line
//!
//! BitLocker volumes can only be opened here, never created: creating them is a Windows feature.
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct User {
    name: String,
    uid: u32,
    gid: u32,
    home: PathBuf,
}

fn die(msg: &str) -> ! {
    eprintln!("avyx-vault: {msg}");
    std::process::exit(1);
}

fn user(name: &str) -> User {
    let ok = !name.is_empty() && name.len() <= 32 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
    if !ok {
        die("invalid user name");
    }
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    for line in passwd.lines() {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() >= 6 && f[0] == name {
            let (uid, gid) = (f[2].parse().unwrap_or(u32::MAX), f[3].parse().unwrap_or(u32::MAX));
            if uid == u32::MAX || gid == u32::MAX || (uid < 1000 && uid != 0) {
                die("not a login user");
            }
            return User { name: name.to_string(), uid, gid, home: PathBuf::from(f[5]) };
        }
    }
    die("unknown user")
}

fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 32 && !n.starts_with('.') && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

/// Runs a command; `input` goes to its standard input exactly as given (no newline is added).
fn run(argv: &[&str], input: &[u8]) -> Result<String, String> {
    let mut child = Command::new(argv[0]).args(&argv[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{}: {e}", argv[0]))?;
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(input);
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if e.is_empty() { format!("{} failed", argv[0]) } else { e })
    }
}

/// The password: the first line of standard input (without the newline).
fn password() -> Vec<u8> {
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let line = line.trim_end_matches(['\n', '\r']).to_string();
    if line.is_empty() {
        die("no password given");
    }
    line.into_bytes()
}

/// The vault file must be a plain file (not a link) inside the user's home folder.
fn vault_path(u: &User, file: &str, must_exist: bool) -> PathBuf {
    let p = PathBuf::from(file);
    if !p.is_absolute() || p.extension().and_then(|e| e.to_str()) != Some("avyxvault") {
        die("a vault is an absolute path ending in .avyxvault");
    }
    let dir = p.parent().unwrap_or(Path::new("/"));
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| die("the folder does not exist"));
    let home = std::fs::canonicalize(&u.home).unwrap_or_else(|_| u.home.clone());
    if !dir.starts_with(&home) {
        die("a vault has to be inside your home folder");
    }
    let full = dir.join(p.file_name().unwrap_or_default());
    match std::fs::symlink_metadata(&full) {
        Ok(m) => {
            if !m.is_file() {
                die("the vault is not a plain file");
            }
            if !must_exist {
                die("a file with this name exists already");
            }
            if m.uid() != u.uid {
                die("the vault does not belong to this user");
            }
        }
        Err(_) => {
            if must_exist {
                die("the vault file does not exist");
            }
        }
    }
    full
}

fn name_of(p: &Path) -> String {
    let n = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
    if !valid_name(&n) {
        die("the vault name may only use letters, digits, '.', '-' and '_'");
    }
    n
}

fn mapper(name: &str) -> String {
    format!("avyxvault-{name}")
}

fn mounted(dev: &str) -> Option<String> {
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    mounts.lines().find_map(|l| {
        let mut f = l.split(' ');
        let (d, m) = (f.next()?, f.next()?);
        (d == dev).then(|| m.replace("\\040", " "))
    })
}

/// Unmounts a folder. A program that looks at a new disk (a file indexer, a desktop's mount helper) can keep it busy for a
/// moment, so this tries again for a few seconds and then detaches it lazily.
fn unmount(dir: &str) {
    for _ in 0..12 {
        if run(&["umount", dir], b"").is_ok() || mounted_at(dir).is_none() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let _ = run(&["umount", "-l", dir], b"");
}

fn mounted_at(dir: &str) -> Option<()> {
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    mounts.lines().any(|l| l.split(' ').nth(1).map(|m| m.replace("\\040", " ") == dir).unwrap_or(false)).then_some(())
}

/// Closes the decrypted device, again for a few seconds if it is still in use, and at last as soon as it is free.
fn close_mapping(map: &str) {
    for _ in 0..12 {
        if run(&["cryptsetup", "close", map], b"").is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let _ = run(&["cryptsetup", "close", "--deferred", map], b"");
}

fn create(file: &str, size_mb: &str, owner: &str) {
    let u = user(owner);
    let pw = password();
    let path = vault_path(&u, file, false);
    let name = name_of(&path);
    let mb: u64 = size_mb.parse().unwrap_or(0);
    if !(32..=65536).contains(&mb) {
        die("the size has to be between 32 MB and 65536 MB");
    }
    let f = path.to_string_lossy().to_string();
    // reserve the space now: a vault that is full of holes would show how much is stored in it
    if run(&["fallocate", "-l", &format!("{mb}M"), &f], b"").is_err() {
        if let Err(e) = run(&["truncate", "-s", &format!("{mb}M"), &f], b"") {
            die(&e);
        }
    }
    let _ = std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600));
    let _ = std::os::unix::fs::chown(&path, Some(u.uid), Some(u.gid));
    let cleanup = |msg: String| {
        let _ = std::fs::remove_file(&path);
        die(&msg)
    };
    if let Err(e) = run(&["cryptsetup", "luksFormat", "--batch-mode", "--type", "luks2", "--pbkdf", "argon2id", "--pbkdf-memory", "262144", "--key-file=-", &f], &pw) {
        cleanup(e);
    }
    let map = mapper(&name);
    if let Err(e) = run(&["cryptsetup", "open", "--key-file=-", &f, &map], &pw) {
        cleanup(e);
    }
    let dev = format!("/dev/mapper/{map}");
    let made = run(&["mkfs.ext4", "-q", "-L", &name, "-m", "0", &dev], b"");
    let tmp = format!("/run/avyx-vault-{name}");
    let mut result = made;
    if result.is_ok() {
        let _ = std::fs::create_dir_all(&tmp);
        result = run(&["mount", "-o", "nosuid,nodev", &dev, &tmp], b"");
        if result.is_ok() {
            let _ = std::os::unix::fs::chown(&tmp, Some(u.uid), Some(u.gid));
            let _ = std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o700));
            unmount(&tmp);
        }
        let _ = std::fs::remove_dir(&tmp);
    }
    close_mapping(&map);
    if let Err(e) = result {
        cleanup(e);
    }
    println!("ok");
}

fn open(file: &str, owner: &str) {
    let u = user(owner);
    let path = vault_path(&u, file, true);
    let name = name_of(&path);
    let map = mapper(&name);
    let dev = format!("/dev/mapper/{map}");
    if let Some(m) = mounted(&dev) {
        if !m.starts_with("/run/avyx-vault-") {
            println!("{m}");
            return;
        }
        // a leftover of the creation step (its temporary mount could not be released at the time): release it, then open the
        // vault the normal way
        unmount(&m);
        let _ = std::fs::remove_dir(&m);
        close_mapping(&map);
    }
    let pw = password();
    let f = path.to_string_lossy().to_string();
    if run(&["cryptsetup", "isLuks", &f], b"").is_err() {
        die("this file is not an encrypted vault");
    }
    if let Err(e) = run(&["cryptsetup", "open", "--key-file=-", &f, &map], &pw) {
        die(if e.contains("No key available") || e.contains("Operation not permitted") || e.contains("passphrase") { "Wrong password" } else { &e });
    }
    let dir = u.home.join("Vaults").join(&name);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::os::unix::fs::chown(u.home.join("Vaults"), Some(u.uid), Some(u.gid));
    let _ = std::os::unix::fs::chown(&dir, Some(u.uid), Some(u.gid));
    let d = dir.to_string_lossy().to_string();
    if let Err(e) = run(&["mount", "-o", "nosuid,nodev", &dev, &d], b"") {
        let _ = run(&["cryptsetup", "close", &map], b"");
        die(&e);
    }
    println!("{d}");
}

fn close(name: &str, owner: &str) {
    let u = user(owner);
    if !valid_name(name) {
        die("invalid vault name");
    }
    let map = mapper(name);
    let dev = format!("/dev/mapper/{map}");
    let Some(m) = mounted(&dev) else { die("this vault is not open") };
    // only the owner closes a vault that is opened in the owner's folder
    if !Path::new(&m).starts_with(&u.home) {
        die("this vault belongs to another user");
    }
    if let Err(e) = run(&["umount", &m], b"") {
        die(&format!("{e} (close the programs that use the vault first)"));
    }
    let _ = std::fs::remove_dir(&m);
    if let Err(e) = run(&["cryptsetup", "close", &map], b"") {
        die(&e);
    }
    println!("ok");
}

fn list(owner: &str) {
    let u = user(owner);
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    for l in mounts.lines() {
        let mut f = l.split(' ');
        let (Some(d), Some(m)) = (f.next(), f.next()) else { continue };
        if let Some(name) = d.strip_prefix("/dev/mapper/avyxvault-") {
            let m = m.replace("\\040", " ");
            if Path::new(&m).starts_with(&u.home) {
                println!("{name}\t{m}");
            }
        }
    }
}

fn valid_device(d: &str) -> bool {
    let Some(rest) = d.strip_prefix("/dev/") else { return false };
    !rest.is_empty() && rest.len() <= 20 && rest.chars().all(|c| c.is_ascii_alphanumeric()) && ["sd", "vd", "nvme", "mmcblk", "xvd"].iter().any(|p| rest.starts_with(p))
}

fn bl_map(dev: &str) -> String {
    format!("avyxbl-{}", dev.trim_start_matches("/dev/"))
}

fn bl_open(dev: &str, owner: &str) {
    let u = user(owner);
    if !valid_device(dev) {
        die("not a disk partition");
    }
    if run(&["cryptsetup", "bitlkDump", dev], b"").is_err() {
        die("this partition is not a BitLocker volume");
    }
    let pw = password();
    let map = bl_map(dev);
    let mdev = format!("/dev/mapper/{map}");
    if let Some(m) = mounted(&mdev) {
        println!("{m}");
        return;
    }
    if let Err(e) = run(&["cryptsetup", "open", "--type", "bitlk", "--key-file=-", dev, &map], &pw) {
        die(if e.contains("No key available") || e.contains("passphrase") { "Wrong password or recovery key" } else { &e });
    }
    let dir = PathBuf::from("/media").join(&u.name).join(&map);
    let _ = std::fs::create_dir_all(&dir);
    let d = dir.to_string_lossy().to_string();
    let opts = format!("nosuid,nodev,uid={},gid={}", u.uid, u.gid);
    if let Err(e) = run(&["mount", "-o", &opts, &mdev, &d], b"") {
        let _ = run(&["cryptsetup", "close", &map], b"");
        let _ = std::fs::remove_dir(&dir);
        die(&e);
    }
    println!("{d}");
}

fn bl_close(dev: &str, owner: &str) {
    let u = user(owner);
    if !valid_device(dev) {
        die("not a disk partition");
    }
    let map = bl_map(dev);
    let mdev = format!("/dev/mapper/{map}");
    let Some(m) = mounted(&mdev) else { die("this drive is not open") };
    if !Path::new(&m).starts_with(PathBuf::from("/media").join(&u.name)) {
        die("this drive belongs to another user");
    }
    if let Err(e) = run(&["umount", &m], b"") {
        die(&format!("{e} (close the programs that use the drive first)"));
    }
    let _ = std::fs::remove_dir(&m);
    if let Err(e) = run(&["cryptsetup", "close", &map], b"") {
        die(&e);
    }
    println!("ok");
}

/// BitLocker partitions: lsblk reports their file system as BitLocker.
fn bl_list() {
    let out = run(&["lsblk", "-rno", "PATH,FSTYPE,SIZE,LABEL"], b"").unwrap_or_default();
    for l in out.lines() {
        let f: Vec<&str> = l.split(' ').collect();
        if f.len() >= 3 && f[1] == "BitLocker" && valid_device(f[0]) {
            println!("{}\t{}\t{}", f[0], f[2], f.get(3).copied().unwrap_or("").replace("\\x20", " "));
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let needs_root = !matches!(a.as_slice(), ["list", _] | ["bl-list"]);
    if needs_root && std::fs::metadata("/proc/self").map(|m| m.uid() != 0).unwrap_or(true) {
        die("needs root (Settings starts it through sudo)");
    }
    match a.as_slice() {
        ["create", file, size, owner] => create(file, size, owner),
        ["open", file, owner] => open(file, owner),
        ["close", name, owner] => close(name, owner),
        ["list", owner] => list(owner),
        ["bl-open", dev, owner] => bl_open(dev, owner),
        ["bl-close", dev, owner] => bl_close(dev, owner),
        ["bl-list"] => bl_list(),
        _ => {
            eprintln!("usage: avyx-vault create FILE SIZE_MB USER | open FILE USER | close NAME USER | list USER | bl-open DEV USER | bl-close DEV USER | bl-list");
            std::process::exit(2);
        }
    }
}
