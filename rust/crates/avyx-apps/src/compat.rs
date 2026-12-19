//! Helpers for programs from other systems; the pages that show them are in `store.rs`:
//!   Windows programs  — Wine (Debian archive)
//!   Linux programs    — Flatpak with the Flathub remote, and AppImage files
//!   Android apps      — Waydroid (an Android container; needs kernel support and a real graphics chip)
//!   Mac programs      — not possible: macOS programs cannot run on Linux, so the Store says so and shows Linux alternatives.
//! What is installed is read from the system when the Store opens; a button is only enabled when what it needs is
//! present. Nothing here downloads or starts anything until the user presses a button.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use gtk::gio;
use gtk::prelude::*;

pub(crate) const FLATHUB_FILE: &str = "/etc/flatpak/remotes.d/flathub.flatpakrepo";

/// What is installed and what the kernel offers, read once off the interface thread.
#[derive(Default, Clone)]
pub(crate) struct Probe {
    pub(crate) wine: Option<String>,
    pub(crate) flatpak: Option<String>,
    pub(crate) flathub_file: bool,
    pub(crate) waydroid: bool,
    pub(crate) waydroid_ready: bool,
    pub(crate) binder: bool,
}

pub(crate) fn first_line(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if !o.status.success() {
        return None;
    }
    String::from_utf8_lossy(&o.stdout).lines().next().map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
}

pub(crate) fn probe() -> Probe {
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let kernel = kernel.trim();
    // Android's binder: built into the kernel (binderfs is listed in /proc/filesystems) or a loadable module
    let binder = std::fs::read_to_string("/proc/filesystems").map(|t| t.lines().any(|l| l.contains("binder"))).unwrap_or(false)
        || Path::new("/sys/module/binder_linux").exists()
        || std::fs::read_dir(format!("/lib/modules/{kernel}/kernel/drivers/android")).map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("binder"))).unwrap_or(false);
    Probe {
        wine: first_line("wine", &["--version"]),
        flatpak: first_line("flatpak", &["--version"]),
        flathub_file: Path::new(FLATHUB_FILE).is_file(),
        waydroid: Path::new("/usr/bin/waydroid").is_file(),
        waydroid_ready: Path::new("/var/lib/waydroid/waydroid.cfg").is_file(),
        binder,
    }
}

pub(crate) fn tail(s: &str, n: usize) -> String {
    let v: Vec<char> = s.trim().chars().collect();
    let start = v.len().saturating_sub(n);
    v[start..].iter().collect()
}

/// Starts a program and does not wait for it; a thread reaps it when it ends.
pub(crate) fn spawn_detached(mut cmd: Command) -> Result<(), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("could not start it: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// A file chooser for one kind of file (by suffix, any capitalisation) with an "All files" fallback.
pub(crate) fn choose(win: &gtk::ApplicationWindow, title: &str, kind: &str, suffixes: &[&str], done: impl Fn(PathBuf) + 'static) {
    let dlg = gtk::FileDialog::new();
    dlg.set_title(title);
    let f = gtk::FileFilter::new();
    f.set_name(Some(kind));
    for s in suffixes {
        f.add_suffix(s);
    }
    let all = gtk::FileFilter::new();
    all.set_name(Some("All files"));
    all.add_pattern("*");
    let fl = gio::ListStore::new::<gtk::FileFilter>();
    fl.append(&f);
    fl.append(&all);
    dlg.set_filters(Some(&fl));
    dlg.open(Some(win), gio::Cancellable::NONE, move |r| {
        if let Some(p) = r.ok().and_then(|f| f.path()) {
            done(p);
        }
    });
}

/// A Flathub application ID such as `org.videolan.VLC`: reverse-DNS, no spaces, nothing that could be read as an option.
pub(crate) fn valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id.contains('.')
        && !id.starts_with(['-', '.'])
        && !id.ends_with('.')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

pub(crate) fn flatpak_install(id: &str) -> Result<String, String> {
    // the Flathub repository file ships with the system, so adding the remote for this user needs no network
    let add = Command::new("flatpak")
        .args(["remote-add", "--user", "--if-not-exists", "flathub", FLATHUB_FILE])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("flatpak is not available: {e}"))?;
    if !add.status.success() {
        return Err(format!("Could not add Flathub: {}", tail(&String::from_utf8_lossy(&add.stderr), 240)));
    }
    let o = Command::new("flatpak")
        .args(["install", "--user", "-y", "--noninteractive", "flathub", id])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("flatpak is not available: {e}"))?;
    if o.status.success() {
        Ok(String::new())
    } else {
        Err(format!("Could not install {id}: {}", tail(&String::from_utf8_lossy(&o.stderr), 260)))
    }
}

pub(crate) fn run_appimage(p: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut perm = std::fs::metadata(p).map_err(|e| e.to_string())?.permissions();
    perm.set_mode(perm.mode() | 0o100);
    std::fs::set_permissions(p, perm).map_err(|e| format!("could not make it runnable: {e}"))?;
    let mut c = Command::new(p);
    // extract-and-run needs no FUSE, so it works on every AppImage runtime
    c.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    if let Some(d) = p.parent() {
        c.current_dir(d);
    }
    spawn_detached(c)
}

/// Application IDs of the Flatpak programs installed for this user or for the whole system.
pub(crate) fn flatpak_installed() -> Vec<String> {
    let o = Command::new("flatpak").args(["list", "--app", "--columns=application"]).stdin(Stdio::null()).stderr(Stdio::null()).output();
    match o {
        Ok(o) => String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect(),
        Err(_) => Vec::new(),
    }
}

pub(crate) fn flatpak_remove(id: &str) -> Result<String, String> {
    let o = Command::new("flatpak").args(["uninstall", "--user", "-y", "--noninteractive", id]).stdin(Stdio::null()).output().map_err(|e| format!("flatpak is not available: {e}"))?;
    if o.status.success() {
        Ok(String::new())
    } else {
        Err(format!("Could not remove {id}: {}", tail(&String::from_utf8_lossy(&o.stderr), 260)))
    }
}
