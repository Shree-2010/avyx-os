//! avyx-session: the AVYX desktop session. Sets up the environment, chooses the graphics profile and starts the
//! compositor (labwc), which in turn starts the AVYX shell. Started from the login shell on tty1.
use std::fs::{self, File};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

fn mark(what: &str, extra: &str) {
    let _ = Command::new("avyx-mark").arg(what).arg(extra).status();
}

fn gfx_profile() -> &'static str {
    // Known hardware GPU drivers get OpenGL (Mesa); virtual or unknown GPUs get the safe software path.
    let mut gfx = "basic";
    if let Ok(rd) = fs::read_dir("/sys/class/drm") {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if !(n.starts_with("card") && n[4..].chars().all(|c| c.is_ascii_digit()) && n.len() > 4) {
                continue;
            }
            if let Ok(link) = fs::read_link(e.path().join("device/driver")) {
                let drv = link.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                if ["i915", "xe", "amdgpu", "radeon", "nouveau"].contains(&drv.as_str()) {
                    gfx = "full";
                }
            }
        }
    }
    let cmd = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    if cmd.split_whitespace().any(|w| w == "avyx.gfx=basic") {
        gfx = "basic";
    } else if cmd.split_whitespace().any(|w| w == "avyx.gfx=full") {
        gfx = "full";
    }
    gfx
}

fn main() {
    let conf_dir = avyx_core::labwc_conf::generate();
    let mut cmd = Command::new("labwc");
    cmd.arg("-C").arg(&conf_dir);
    let envs: &[(&str, &str)] = &[
        ("XDG_SESSION_TYPE", "wayland"),
        ("XDG_CURRENT_DESKTOP", "AVYX"),
        ("XDG_SESSION_DESKTOP", "AVYX"),
        ("DESKTOP_SESSION", "avyx"),
        ("GDK_BACKEND", "wayland"),
        ("MOZ_ENABLE_WAYLAND", "1"),
        ("QT_QPA_PLATFORM", "wayland"),
        ("SDL_VIDEODRIVER", "wayland"),
        ("XCURSOR_THEME", "Adwaita"),
        ("XCURSOR_SIZE", "24"),
        ("GTK_THEME", "Adwaita:dark"),
    ];
    for (k, v) in envs {
        if std::env::var_os(k).is_none() {
            cmd.env(k, v);
        }
    }
    // keyboard layout chosen at install time
    if let Ok(t) = fs::read_to_string("/etc/default/keyboard") {
        for l in t.lines() {
            if let Some((k, v)) = l.split_once('=') {
                let v = v.trim().trim_matches('"');
                match k.trim() {
                    "XKBLAYOUT" if !v.is_empty() => {
                        cmd.env("XKB_DEFAULT_LAYOUT", v);
                    }
                    "XKBVARIANT" if !v.is_empty() => {
                        cmd.env("XKB_DEFAULT_VARIANT", v);
                    }
                    _ => {}
                }
            }
        }
    }
    // keyboard layout chosen in Settings (per user) overrides the system one
    {
        let st = avyx_core::config::settings().lock().unwrap();
        if let Some(l) = st.get_str("kb_layout").filter(|l| l.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ',')) {
            cmd.env("XKB_DEFAULT_LAYOUT", l);
            cmd.env_remove("XKB_DEFAULT_VARIANT");
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let _ = fs::create_dir_all(format!("{home}/.cache"));
    let _ = fs::create_dir_all(format!("{home}/.config/avyx"));
    let uid = Command::new("id").arg("-u").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_else(|| "1000".into());
    let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| format!("/run/user/{uid}"));
    cmd.env("XDG_RUNTIME_DIR", &rt);
    let _ = fs::create_dir_all("/run/avyx");

    let gfx = gfx_profile();
    if gfx == "basic" {
        cmd.env("WLR_RENDERER", "pixman").env("WLR_NO_HARDWARE_CURSORS", "1").env("GSK_RENDERER", "cairo");
    }
    cmd.env("AVYX_GFX", gfx);
    let _ = fs::write("/run/avyx/gfx-profile", gfx);

    // never start the compositor while the boot splash still owns the display (it is held for a few seconds)
    if Command::new("plymouth").arg("--ping").status().map(|s| s.success()).unwrap_or(false) {
        let _ = Command::new("timeout").args(["15", "plymouth", "--wait"]).status();
    }
    mark("session_starting", &format!("gfx={gfx}"));

    let log = File::create(format!("{rt}/labwc.log")).ok();
    if let Some(f) = log {
        if let Ok(f2) = f.try_clone() {
            cmd.stdout(f).stderr(f2);
        }
    }
    let has_bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() || Path::new(&format!("{rt}/bus")).exists();
    let err = if has_bus {
        cmd.exec()
    } else {
        let mut c = Command::new("dbus-run-session");
        c.arg("--").arg("labwc").arg("-C").arg(&conf_dir);
        for (k, v) in cmd.get_envs() {
            if let Some(v) = v {
                c.env(k, v);
            }
        }
        c.exec()
    };
    eprintln!("avyx-session: cannot start the compositor: {err}");
    std::process::exit(1);
}
