//! The compositor configuration the session actually uses: a copy of the system configuration in the user's runtime
//! directory with the pointer settings chosen in Settings (touchpad / mouse) written into it. Regenerating it and
//! sending SIGHUP to labwc applies a change at once.
use crate::config::{runtime_dir, settings};
use std::fs;
use std::path::{Path, PathBuf};

pub const SYSTEM_DIR: &str = "/usr/share/avyx/labwc";

fn yn(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

/// The `<libinput>` block for the current settings.
pub fn libinput_block() -> String {
    let s = settings().lock().unwrap();
    let tp_speed = s.get_i64("touchpad_speed", 2).clamp(-10, 10) as f64 / 10.0;
    let ms_speed = s.get_i64("mouse_speed", 0).clamp(-10, 10) as f64 / 10.0;
    format!(
        "<libinput>\n  <device category=\"touchpad\">\n    <naturalScroll>{}</naturalScroll>\n    <tap>{}</tap>\n    <tapButtonMap>lrm</tapButtonMap>\n    <disableWhileTyping>yes</disableWhileTyping>\n    <pointerSpeed>{:.1}</pointerSpeed>\n  </device>\n  <device category=\"non-touch\">\n    <naturalScroll>{}</naturalScroll>\n    <leftHanded>{}</leftHanded>\n    <pointerSpeed>{:.1}</pointerSpeed>\n  </device>\n</libinput>",
        yn(s.get_bool("touchpad_natural", true)),
        yn(s.get_bool("touchpad_tap", true)),
        tp_speed,
        yn(s.get_bool("mouse_natural", false)),
        yn(s.get_bool("mouse_left_handed", false)),
        ms_speed,
    )
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to)?;
        } else {
            fs::copy(e.path(), &to)?;
        }
    }
    Ok(())
}

/// Builds the runtime configuration and returns the directory for `labwc -C`. Falls back to the system directory if
/// anything goes wrong, so the desktop always starts.
pub fn generate() -> PathBuf {
    let sys = PathBuf::from(SYSTEM_DIR);
    let dst = runtime_dir().join("avyx-labwc");
    let build = || -> std::io::Result<()> {
        copy_dir(&sys, &dst)?;
        let rc = dst.join("rc.xml");
        let text = fs::read_to_string(&rc)?;
        let (Some(a), Some(b)) = (text.find("<libinput>"), text.find("</libinput>")) else {
            return Ok(()); // no block to replace: keep the system file
        };
        let new = format!("{}{}{}", &text[..a], libinput_block(), &text[b + "</libinput>".len()..]);
        fs::write(&rc, new)
    };
    match build() {
        Ok(()) => dst,
        Err(_) => sys,
    }
}

/// Regenerates the configuration and asks the running compositor to reload it.
pub fn apply() {
    settings().lock().unwrap().reload();
    let _ = generate();
    let _ = std::process::Command::new("pkill").args(["-HUP", "-x", "labwc"]).status();
}
