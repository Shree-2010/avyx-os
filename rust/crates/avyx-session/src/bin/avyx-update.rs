//! avyx-update: installs Debian security updates (run daily by avyx-update.timer on installed systems).
use std::process::{Command, Stdio};

fn run(argv: &[&str]) -> bool {
    println!("avyx-update: {}", argv.join(" "));
    Command::new(argv[0]).args(&argv[1..]).env("DEBIAN_FRONTEND", "noninteractive").stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

fn main() {
    if std::path::Path::new("/etc/avyx/live.conf").exists() {
        println!("avyx-update: live session, nothing to do");
        return;
    }
    let online = Command::new("nmcli").args(["-t", "-f", "STATE", "general"]).output().map(|o| String::from_utf8_lossy(&o.stdout).contains("connected")).unwrap_or(false);
    if !online {
        println!("avyx-update: no network connection, will try again later");
        return;
    }
    if !run(&["apt-get", "-q", "update"]) {
        std::process::exit(1);
    }
    // only the security suite, existing configuration files are kept
    let ok = run(&["apt-get", "-y", "-q", "-t", "trixie-security", "-o", "Dpkg::Options::=--force-confold", "upgrade"]);
    std::process::exit(if ok { 0 } else { 1 });
}
