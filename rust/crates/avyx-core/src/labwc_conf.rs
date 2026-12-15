//! The compositor configuration the session actually uses: a copy of the system configuration in the user's runtime
//! directory with the pointer settings chosen in Settings (touchpad / mouse) written into it. Regenerating it and
//! sending SIGHUP to labwc applies a change at once.
use crate::config::{runtime_dir, settings};
use std::fs;
use std::path::{Path, PathBuf};

pub const SYSTEM_DIR: &str = "/usr/share/avyx/labwc";
/// The AVYX compositor build (labwc with the glass material), when the image has it.
pub const GLASS_BINARY: &str = "/opt/avyx/compositor/bin/labwc";
/// The session writes "glass" or "stock" here to say which compositor it started.
pub const COMPOSITOR_FILE: &str = "/run/avyx/compositor";

/// True when the running compositor is the AVYX build with the glass material.
pub fn glass_active() -> bool {
    fs::read_to_string(COMPOSITOR_FILE).map(|t| t.trim() == "glass").unwrap_or(false)
}

/// The blur settings also decide how far around a glass surface the compositor redraws the picture behind it (2^(passes+1)
/// x radius, here 24 px). The refraction at the rim reads up to about 14 px from the edge; with a smaller redraw margin
/// (it was 4 px) the rim sampled pixels that still held the previous picture, including the window's own coloured buttons,
/// and showed a faint copy of them. No blur pass runs for the liquid glass, so the larger values cost nothing to draw.
///
/// Extra sections for the AVYX compositor: the glass is clear (no blur: the AVYX build copies the backdrop as it is;
/// one blur pass stays configured only because the compositor draws no material without it) and the colours of the
/// backdrop are left alone. The AVYX refraction shader replaces the stock material.
fn glass_block() -> &'static str {
    "<blur><passes>2</passes><radius>3</radius><noise>0</noise><brightness>1.0</brightness><contrast>1.0</contrast><saturation>1.0</saturation></blur>\n  \
     <liquid><refraction>2.2</refraction><saturation>1.0</saturation><highlight>0.6</highlight></liquid>\n  \
     <shaders><liquid>avyx-liquid.frag</liquid></shaders>\n"
}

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

/// Builds the runtime configuration for the running compositor and returns the directory for `labwc -C`.
pub fn generate() -> PathBuf {
    generate_for(glass_active())
}

/// Builds the runtime configuration (with the glass sections when `glass` is set). Falls back to the system directory
/// if anything goes wrong, so the desktop always starts.
pub fn generate_for(glass: bool) -> PathBuf {
    let sys = PathBuf::from(SYSTEM_DIR);
    let dst = runtime_dir().join("avyx-labwc");
    let build = || -> std::io::Result<()> {
        copy_dir(&sys, &dst)?;
        let rc = dst.join("rc.xml");
        let mut text = fs::read_to_string(&rc)?;
        // the window frame follows Light and Dark (two themes: AVYX and AVYX-Dark)
        if crate::appearance::resolve() == crate::appearance::Appearance::Dark {
            text = text.replace("<name>AVYX</name>", "<name>AVYX-Dark</name>");
        }
        if let (Some(a), Some(b)) = (text.find("<libinput>"), text.find("</libinput>")) {
            text = format!("{}{}{}", &text[..a], libinput_block(), &text[b + "</libinput>".len()..]);
        }
        if glass {
            if let Some(end) = text.rfind("</labwc_config>") {
                text.insert_str(end, glass_block());
            }
        }
        fs::write(&rc, text)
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
