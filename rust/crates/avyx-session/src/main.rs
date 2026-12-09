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
    // for tests on machines without a known GPU (CI runs the real session on a software OpenGL device)
    match std::env::var("AVYX_GFX_OVERRIDE").as_deref() {
        Ok("full") => gfx = "full",
        Ok("basic") => gfx = "basic",
        _ => {}
    }
    gfx
}

/// Copies the environment of `from` (set and removed variables) to `to`.
fn copy_env(from: &Command, to: &mut Command) {
    for (k, v) in from.get_envs() {
        match v {
            Some(v) => {
                to.env(k, v);
            }
            None => {
                to.env_remove(k);
            }
        }
    }
}

/// The AVYX compositor build (glass material) is only tried on real GPU drivers, where OpenGL is available; virtual and
/// unknown GPUs keep the stock compositor with its software path. Can be switched off with `avyx.glass=off` on the
/// kernel command line, `AVYX_GLASS=0` or the `glass` setting.
fn glass_candidate(gfx: &str) -> bool {
    if gfx != "full" || !Path::new(avyx_core::labwc_conf::GLASS_BINARY).is_file() {
        return false;
    }
    if std::env::var("AVYX_GLASS").map(|v| v == "0").unwrap_or(false) {
        return false;
    }
    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    if cmdline.split_whitespace().any(|w| w == "avyx.glass=off") {
        return false;
    }
    avyx_core::config::settings().lock().map(|s| s.get_bool("glass", true)).unwrap_or(true)
}

fn main() {
    let mut cmd = Command::new("labwc");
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
    // applications installed with Flatpak (for the system and for this user) appear in the launcher and the dock; the
    // per-user folder is created now so the desktop watches it from the start and a new app shows up without a restart
    {
        let home = std::env::var("HOME").unwrap_or_default();
        let user_exports = format!("{home}/.local/share/flatpak/exports/share");
        let _ = fs::create_dir_all(format!("{user_exports}/applications"));
        if std::env::var_os("XDG_DATA_DIRS").is_none() {
            cmd.env("XDG_DATA_DIRS", format!("{user_exports}:/var/lib/flatpak/exports/share:/usr/local/share:/usr/share"));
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
    let has_bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() || Path::new(&format!("{rt}/bus")).exists();

    // 1. the AVYX compositor with the glass material (real GPU drivers only). It has to stay up for a few seconds;
    //    if it cannot start (no OpenGL ES, missing library, crash) the session falls back to the stock compositor.
    if glass_candidate(gfx) {
        let _ = fs::write(avyx_core::labwc_conf::COMPOSITOR_FILE, "glass");
        let conf = avyx_core::labwc_conf::generate_for(true);
        let bin = avyx_core::labwc_conf::GLASS_BINARY;
        let mut c = if has_bus {
            let mut c = Command::new(bin);
            c.arg("-C").arg(&conf);
            c
        } else {
            let mut c = Command::new("dbus-run-session");
            c.arg("--").arg(bin).arg("-C").arg(&conf);
            c
        };
        copy_env(&cmd, &mut c);
        c.env("AVYX_COMPOSITOR", "glass");
        if let Some(f) = File::create(format!("{rt}/labwc-glass.log")).ok() {
            if let Ok(f2) = f.try_clone() {
                c.stdout(f).stderr(f2);
            }
        }
        mark("session_starting", &format!("gfx={gfx} compositor=glass"));
        match c.spawn() {
            Ok(mut child) => {
                let mut early = None;
                for _ in 0..32 {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    if let Ok(Some(st)) = child.try_wait() {
                        early = Some(st);
                        break;
                    }
                }
                match early {
                    None => {
                        // it is the session now: stay as its parent and leave when it does
                        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(0);
                        std::process::exit(code);
                    }
                    Some(st) => {
                        eprintln!("avyx-session: the glass compositor stopped at start ({st}), using the stock compositor");
                        mark("glass_failed", &format!("{st}"));
                    }
                }
            }
            Err(e) => {
                eprintln!("avyx-session: cannot start the glass compositor: {e}");
                mark("glass_failed", "spawn");
            }
        }
    }

    // 2. the stock compositor
    let _ = fs::write(avyx_core::labwc_conf::COMPOSITOR_FILE, "stock");
    let conf_dir = avyx_core::labwc_conf::generate_for(false);
    cmd.arg("-C").arg(&conf_dir);
    mark("session_starting", &format!("gfx={gfx} compositor=stock"));
    let log = File::create(format!("{rt}/labwc.log")).ok();
    if let Some(f) = log {
        if let Ok(f2) = f.try_clone() {
            cmd.stdout(f).stderr(f2);
        }
    }
    let err = if has_bus {
        cmd.exec()
    } else {
        let mut c = Command::new("dbus-run-session");
        c.arg("--").arg("labwc").arg("-C").arg(&conf_dir);
        copy_env(&cmd, &mut c);
        c.exec()
    };
    eprintln!("avyx-session: cannot start the compositor: {err}");
    std::process::exit(1);
}
