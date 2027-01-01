//! avyx-appearance: Light and Dark on every desktop of AVYX OS (GNOME, KDE Plasma, Xfce and the AVYX Desktop).
//!
//!   avyx-appearance apply            apply the appearance that Settings asks for ("auto", "light" or "dark") to this desktop now
//!   avyx-appearance set auto|light|dark   write the choice (the same one Settings > Wallpaper & Appearance writes) and apply it
//!   avyx-appearance daemon           apply at sign-in, then follow Settings and the clock (Automatic: light 07:00 to 19:00)
//!   avyx-appearance status           print the choice, what it means now, and what this desktop reports (`consistent=yes|no`)
//!
//! What is changed, by desktop:
//!   GNOME     colour scheme, GTK theme, window frame theme, Shell theme (the top bar) and Dock colour (gsettings); the extension
//!             that draws the widgets follows the colour scheme by itself
//!   KDE       colour scheme, Plasma theme, window frame and pointer of the Tahoe pack (the pack's own Dark and Light), `LookAndFeelPackage`
//!   Xfce      GTK theme and window frame theme (xfconf), the Plank theme of the dock
//!   AVYX      the AVYX programs follow by themselves (they read the same choice); only the GTK files below are written here
//! On every desktop: the user's GTK files (`avyx_core::gtkfiles`: programs with their own title bar, Brave's dialogs, Flatpak programs).
//!
//! Everything that is run is written to ~/.cache/avyx/appearance.log. A step that fails does not stop the others.
use avyx_core::appearance::{self, Appearance};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const THEMES: &str = "/usr/share/themes";
const DOCK: &str = "org.gnome.shell.extensions.dash-to-dock";
const PLANK: &str = "net.launchpad.plank.dock.settings:/net/launchpad/plank/docks/dock1/";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Desktop {
    Gnome,
    Kde,
    Xfce,
    Avyx,
    Other,
}

impl Desktop {
    fn detect() -> Desktop {
        let d = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
        let has = |n: &str| d.split(':').any(|x| x == n);
        if has("avyx") {
            Desktop::Avyx
        } else if has("kde") {
            Desktop::Kde
        } else if has("xfce") {
            Desktop::Xfce
        } else if has("gnome") {
            Desktop::Gnome
        } else {
            Desktop::Other
        }
    }

    fn name(self) -> &'static str {
        match self {
            Desktop::Gnome => "gnome",
            Desktop::Kde => "kde",
            Desktop::Xfce => "xfce",
            Desktop::Avyx => "avyx",
            Desktop::Other => "other",
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- log and commands
struct Log {
    file: Option<std::fs::File>,
}

impl Log {
    fn open() -> Log {
        let dir = home().join(".cache/avyx");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("appearance.log");
        if std::fs::metadata(&path).map(|m| m.len() > 128 * 1024).unwrap_or(false) {
            let _ = std::fs::remove_file(&path);
        }
        Log { file: std::fs::OpenOptions::new().create(true).append(true).open(path).ok() }
    }

    fn line(&mut self, text: &str) {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 86400;
        if let Some(f) = self.file.as_mut() {
            let _ = writeln!(f, "{:02}:{:02}:{:02} {}", secs / 3600, secs % 3600 / 60, secs % 60, text);
        }
    }
}

fn home() -> PathBuf {
    avyx_core::config::home()
}

/// Runs a program and waits for it at most `secs` seconds. Returns whether it ended with success and its first line of output.
fn run(secs: u64, prog: &str, args: &[&str]) -> (bool, String) {
    let spawned = Command::new(prog).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(_) => return (false, String::new()),
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() > Duration::from_secs(secs) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return (false, String::new());
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => return (false, String::new()),
        }
    }
    match child.wait_with_output() {
        Ok(o) => (o.status.success(), String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").trim().to_string()),
        Err(_) => (false, String::new()),
    }
}

/// Runs a step of the change and writes what it did to the log.
fn step(log: &mut Log, secs: u64, prog: &str, args: &[&str]) -> bool {
    let (ok, _) = run(secs, prog, args);
    log.line(&format!("{} {}: {}", prog, args.join(" "), if ok { "ok" } else { "failed" }));
    ok
}

// ---------------------------------------------------------------------------------------------------------------- gsettings, xfconf, KDE
/// The value of a gsettings key without its quotes; None when the key (or gsettings) is not there.
fn gget(schema: &str, key: &str) -> Option<String> {
    let (ok, v) = run(10, "gsettings", &["get", schema, key]);
    ok.then(|| v.trim_matches('\'').to_string())
}

/// Sets a gsettings key (`value` in GVariant text, so a string is quoted) when it is there and has another value.
fn gset(log: &mut Log, schema: &str, key: &str, value: &str) {
    match gget(schema, key) {
        Some(now) if now == value.trim_matches('\'') => {}
        Some(_) => {
            step(log, 10, "gsettings", &["set", schema, key, value]);
        }
        None => log.line(&format!("gsettings {schema} {key}: not available here")),
    }
}

fn xget(channel: &str, prop: &str) -> Option<String> {
    let (ok, v) = run(10, "xfconf-query", &["-c", channel, "-p", prop]);
    ok.then_some(v)
}

fn xset(log: &mut Log, channel: &str, prop: &str, value: &str) {
    if xget(channel, prop).as_deref() != Some(value) {
        step(log, 10, "xfconf-query", &["-c", channel, "-p", prop, "-n", "-t", "string", "-s", value]);
    }
}

fn kread(file: &str, group: &str, key: &str) -> String {
    run(10, "kreadconfig6", &["--file", file, "--group", group, "--key", key]).1
}

fn kwrite(log: &mut Log, file: &str, group: &str, key: &str, value: &str) {
    step(log, 10, "kwriteconfig6", &["--file", file, "--group", group, "--key", key, value]);
}

fn variant(dark: bool) -> &'static str {
    if dark {
        "Dark"
    } else {
        "Light"
    }
}

/// A GTK theme folder of this name (system folder, or the user's own).
fn theme_dir(name: &str) -> Option<PathBuf> {
    [PathBuf::from(THEMES).join(name), home().join(".themes").join(name), home().join(".local/share/themes").join(name)]
        .into_iter()
        .find(|p| p.is_dir())
}

/// A data file or folder of KDE (colour scheme, Plasma theme, window frame, pointer), in the user's or the system's data folder.
fn kde_has(rel: &str) -> bool {
    home().join(".local/share").join(rel).exists() || Path::new("/usr/share").join(rel).exists()
}

// ---------------------------------------------------------------------------------------------------------------- the desktops
fn gnome(dark: bool, log: &mut Log) {
    let v = variant(dark);
    let pack = format!("MacTahoeLiquidKde-{v}");
    let tahoe = format!("MacTahoe-{v}");
    // the same choice the image makes for Light (config/hooks/live/0035-avyx-gnome.hook.chroot): the pack's own GTK theme when it is
    // on the image, else MacTahoe; the Shell theme stays MacTahoe (its top-bar button carries the AVYX wordmark)
    let pack_ok = theme_dir(&pack).map(|d| d.join("gnome-shell/gnome-shell.css").is_file() && d.join("gtk-3.0").is_dir()).unwrap_or(false);
    let gtk = if pack_ok {
        pack
    } else if theme_dir(&tahoe).is_some() {
        tahoe.clone()
    } else if dark {
        "AVYX-Dark".to_string()
    } else {
        "AVYX".to_string()
    };
    let gtk_q = format!("'{gtk}'");
    gset(log, "org.gnome.desktop.interface", "color-scheme", if dark { "'prefer-dark'" } else { "'default'" });
    gset(log, "org.gnome.desktop.interface", "gtk-theme", &gtk_q);
    gset(log, "org.gnome.desktop.wm.preferences", "theme", &gtk_q);
    if theme_dir(&tahoe).map(|d| d.join("gnome-shell/gnome-shell.css").is_file()).unwrap_or(false) {
        gset(log, "org.gnome.shell.extensions.user-theme", "name", &format!("'{tahoe}'"));
    }
    gset(log, DOCK, "background-color", if dark { "'#1c1c1e'" } else { "'#ffffff'" });
    gset(log, DOCK, "background-opacity", if dark { "0.5" } else { "0.38" });
    avyx_core::gtkfiles::sync(dark, None);
}

fn kde(dark: bool, log: &mut Log) {
    let v = variant(dark);
    let scheme = format!("MacTahoeLiquidKde{v}");
    let plasma = format!("MacTahoeLiquidKde-{v}");
    let cursor = if dark { "MacTahoeLiquidKde-Dark" } else { "MacTahoeLiquidKde" };
    let lnf = format!("org.kde.mac-tahoe-liquid-kde.{}", v.to_lowercase());
    if kde_has(&format!("color-schemes/{scheme}.colors")) {
        // the pieces of the pack's own Light and Dark. Its icon theme is left alone: only the one in use is on the image.
        if kread("kdeglobals", "General", "ColorScheme") != scheme {
            step(log, 60, "plasma-apply-colorscheme", &[scheme.as_str()]);
        }
        if kde_has(&format!("plasma/desktoptheme/{plasma}")) && kread("plasmarc", "Theme", "name") != plasma {
            step(log, 60, "plasma-apply-desktoptheme", &[plasma.as_str()]);
        }
        if kde_has(&format!("icons/{cursor}")) && kread("kcminputrc", "Mouse", "cursorTheme") != cursor {
            step(log, 60, "plasma-apply-cursortheme", &[cursor]);
        }
        let frame = format!("__aurorae__svg__{plasma}");
        if kde_has(&format!("aurorae/themes/{plasma}")) && kread("kwinrc", "org.kde.kdecoration2", "theme") != frame {
            kwrite(log, "kwinrc", "org.kde.kdecoration2", "library", "org.kde.kwin.aurorae");
            kwrite(log, "kwinrc", "org.kde.kdecoration2", "theme", &frame);
            step(log, 20, "dbus-send", &["--session", "--dest=org.kde.KWin", "/KWin", "org.kde.KWin.reconfigure"]);
        }
        if kde_has(&format!("plasma/look-and-feel/{lnf}")) && kread("kdeglobals", "KDE", "LookAndFeelPackage") != lnf {
            kwrite(log, "kdeglobals", "KDE", "LookAndFeelPackage", &lnf);
        }
    } else {
        // the Tahoe pack is not in this home: KDE's own Light and Dark
        let own = format!("Breeze{}", if dark { "Dark" } else { "Light" });
        if kread("kdeglobals", "General", "ColorScheme") != own {
            step(log, 60, "plasma-apply-colorscheme", &[own.as_str()]);
        }
    }
    let gtk = [plasma.as_str(), if dark { "MacTahoe-Dark" } else { "MacTahoe-Light" }].into_iter().find(|t| theme_dir(t).is_some());
    avyx_core::gtkfiles::sync(dark, gtk);
}

fn xfce(dark: bool, log: &mut Log) {
    let v = variant(dark);
    let pack = format!("MacTahoeLiquidKde-{v}");
    let tahoe = format!("MacTahoe-{v}");
    let theme = if theme_dir(&pack).map(|d| d.join("xfwm4").is_dir()).unwrap_or(false) { pack } else { tahoe.clone() };
    xset(log, "xsettings", "/Net/ThemeName", &theme);
    xset(log, "xfwm4", "/general/theme", &theme);
    let plank_has = |t: &str| Path::new("/usr/share/plank/themes").join(t).is_dir() || home().join(".local/share/plank/themes").join(t).is_dir();
    if let Some(p) = [theme.clone(), tahoe].into_iter().find(|t| plank_has(t.as_str())) {
        gset(log, PLANK, "theme", &format!("'{p}'"));
    }
    avyx_core::gtkfiles::sync(dark, Some(&theme));
}

fn apply(dark: bool, desk: Desktop, log: &mut Log) {
    log.line(&format!("applying {} on {}", variant(dark), desk.name()));
    match desk {
        Desktop::Gnome => gnome(dark, log),
        Desktop::Kde => kde(dark, log),
        Desktop::Xfce => xfce(dark, log),
        // the AVYX programs and the shell follow the choice by themselves
        Desktop::Avyx | Desktop::Other => avyx_core::gtkfiles::sync(dark, None),
    }
    let state = home().join(".cache/avyx/appearance-applied");
    let _ = std::fs::create_dir_all(state.parent().unwrap_or(Path::new("/")));
    let _ = std::fs::write(state, variant(dark));
}

fn last_applied() -> Option<bool> {
    match std::fs::read_to_string(home().join(".cache/avyx/appearance-applied")).ok()?.trim() {
        "Dark" => Some(true),
        "Light" => Some(false),
        _ => None,
    }
}

fn resolved_dark() -> bool {
    appearance::resolve() == Appearance::Dark
}

// ---------------------------------------------------------------------------------------------------------------- daemon and status
/// KDE and Xfce build their Mac look at the first sign-in (a script that ends by writing a marker file): the first look is not changed under it.
fn wait_for_first_run(desk: Desktop, log: &mut Log) {
    let (marker, max) = match desk {
        Desktop::Kde => (home().join(".config/avyx/kde-mac-done"), 20 * 60),
        Desktop::Xfce => (home().join(".config/avyx/xfce-mac-done"), 90),
        _ => return,
    };
    let start = Instant::now();
    while !marker.exists() && start.elapsed() < Duration::from_secs(max) {
        std::thread::sleep(Duration::from_secs(3));
    }
    log.line(&format!("first sign-in set-up {} after {} s", if marker.exists() { "finished" } else { "not finished" }, start.elapsed().as_secs()));
}

fn daemon(desk: Desktop, log: &mut Log) {
    wait_for_first_run(desk, log);
    let mut applied = last_applied();
    loop {
        let dark = resolved_dark();
        if applied != Some(dark) {
            apply(dark, desk, log);
            applied = Some(dark);
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Prints what is set and whether the desktop agrees with the appearance in use. The exit code is 0 when it does.
fn status(desk: Desktop) -> i32 {
    let dark = resolved_dark();
    println!("choice={}", appearance::choice());
    println!("resolved={}", if dark { "dark" } else { "light" });
    println!("desktop={}", desk.name());
    let agrees = match desk {
        Desktop::Gnome => {
            let scheme = gget("org.gnome.desktop.interface", "color-scheme").unwrap_or_default();
            let gtk = gget("org.gnome.desktop.interface", "gtk-theme").unwrap_or_default();
            let shell = gget("org.gnome.shell.extensions.user-theme", "name").unwrap_or_default();
            println!("gnome.color-scheme={scheme}");
            println!("gnome.gtk-theme={gtk}");
            println!("gnome.shell-theme={shell}");
            (scheme == "prefer-dark") == dark && gtk.ends_with("Dark") == dark && (shell.is_empty() || shell.ends_with("Dark") == dark)
        }
        Desktop::Kde => {
            let scheme = kread("kdeglobals", "General", "ColorScheme");
            let plasma = kread("plasmarc", "Theme", "name");
            println!("kde.color-scheme={scheme}");
            println!("kde.plasma-theme={plasma}");
            println!("kde.look-and-feel={}", kread("kdeglobals", "KDE", "LookAndFeelPackage"));
            scheme.ends_with("Dark") == dark && (plasma.is_empty() || plasma.ends_with("Dark") == dark)
        }
        Desktop::Xfce => {
            let gtk = xget("xsettings", "/Net/ThemeName").unwrap_or_default();
            let wm = xget("xfwm4", "/general/theme").unwrap_or_default();
            println!("xfce.gtk-theme={gtk}");
            println!("xfce.window-theme={wm}");
            gtk.ends_with("Dark") == dark && wm.ends_with("Dark") == dark
        }
        Desktop::Avyx | Desktop::Other => true,
    };
    println!("consistent={}", if agrees { "yes" } else { "no" });
    if agrees {
        0
    } else {
        1
    }
}

fn usage() -> ! {
    eprintln!("usage: avyx-appearance apply | set auto|light|dark | daemon | status");
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let desk = Desktop::detect();
    let mut log = Log::open();
    match args.first().map(String::as_str) {
        None | Some("apply") => apply(resolved_dark(), desk, &mut log),
        Some("set") => {
            let choice = match args.get(1).map(String::as_str) {
                Some(c @ ("auto" | "light" | "dark")) => c,
                _ => usage(),
            };
            avyx_core::config::settings().lock().unwrap().set_str("appearance", choice);
            apply(resolved_dark(), desk, &mut log);
        }
        Some("daemon") => daemon(desk, &mut log),
        Some("status") => std::process::exit(status(desk)),
        _ => usage(),
    }
}
