//! avyx-browser: starts Brave with the flags AVYX wants (native Wayland, sandbox on).
use std::os::unix::process::CommandExt;
use std::process::Command;

fn main() {
    let exe = ["brave-browser", "brave-browser-stable", "brave"].iter().find(|n| avyx_core::sys::which(n).is_some()).copied();
    let Some(exe) = exe else {
        eprintln!("avyx-browser: Brave is not installed");
        std::process::exit(127);
    };
    let err = Command::new(exe)
        .args(["--ozone-platform=wayland", "--enable-features=UseOzonePlatform", "--password-store=basic"])
        .args(std::env::args().skip(1))
        .exec();
    eprintln!("avyx-browser: cannot start {exe}: {err}");
    std::process::exit(1);
}
