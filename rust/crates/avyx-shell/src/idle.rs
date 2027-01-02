//! Locks the screen by itself after the computer was not used for the time chosen in Settings → Lock Screen (and before it
//! goes to sleep). The waiting is done by `swayidle`, which asks the compositor to say when there was no keyboard or mouse
//! input for that long (the ext-idle-notify protocol) and then runs `avyx-ctl lock`.
use avyx_core::config::settings;
use std::cell::RefCell;
use std::process::{Child, Command, Stdio};

thread_local! {
    static CHILD: RefCell<Option<Child>> = const { RefCell::new(None) };
}

/// Starts, restarts or stops the idle timer to match the setting `lock_after` (seconds, 0 = never). Called when the shell
/// starts and whenever the settings are reloaded.
pub fn apply() {
    if avyx_ui::x11::is_x11() {
        return; // (Xfce has its own screen saver and power manager)
    }
    let secs = settings().lock().unwrap().get_i64("lock_after", 0).clamp(0, 86_400);
    CHILD.with(|c| {
        if let Some(mut old) = c.borrow_mut().take() {
            let _ = old.kill();
            let _ = old.wait();
        }
    });
    if secs <= 0 || avyx_core::sys::which("swayidle").is_none() {
        return;
    }
    let t = secs.to_string();
    use std::os::unix::process::CommandExt;
    let child = Command::new("swayidle")
        .args(["-w", "timeout", &t, "avyx-ctl lock", "before-sleep", "avyx-ctl lock"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    match child {
        Ok(ch) => CHILD.with(|c| *c.borrow_mut() = Some(ch)),
        Err(e) => eprintln!("shell: idle lock: cannot start swayidle: {e}"),
    }
}
