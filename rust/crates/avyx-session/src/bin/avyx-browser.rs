//! avyx-browser: starts Brave with the flags AVYX wants (native Wayland, sandbox on) and, the first time, with the system
//! title bar (so that its window has the same red, yellow and green buttons as every other window instead of its own).
use std::os::unix::process::CommandExt;
use std::process::Command;

/// Brave draws its own title bar and buttons ("custom chrome frame") unless the profile says otherwise. On a profile that
/// does not exist yet this writes the setting that makes it use the window frame of the system; a profile that exists is
/// not touched (the person may have chosen differently in Brave's Appearance settings).
fn seed_system_title_bar() {
    let dir = avyx_core::config::home().join(".config/BraveSoftware/Brave-Browser/Default");
    let file = dir.join("Preferences");
    if file.exists() {
        return;
    }
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(&file, "{\"browser\":{\"custom_chrome_frame\":false}}\n");
    }
}

fn main() {
    let exe = ["brave-browser", "brave-browser-stable", "brave"].iter().find(|n| avyx_core::sys::which(n).is_some()).copied();
    let Some(exe) = exe else {
        eprintln!("avyx-browser: Brave is not installed");
        std::process::exit(127);
    };
    seed_system_title_bar();
    let err = Command::new(exe)
        .args(["--ozone-platform=wayland", "--enable-features=UseOzonePlatform", "--password-store=basic"])
        .args(std::env::args().skip(1))
        .exec();
    eprintln!("avyx-browser: cannot start {exe}: {err}");
    std::process::exit(1);
}
