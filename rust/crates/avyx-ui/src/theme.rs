//! The AVYX dark glass theme: CSS (scaled to the screen) and the icon theme.
use avyx_core::config::{px, scale_for, set_scale};
use gtk::gdk;
use gtk::prelude::*;

const CSS: &str = include_str!("avyx.css");
pub const ICON_THEME: &str = "AVYX-Aura";
/// The icon pack that is selected until the person chooses another one: MacTahoe (vinceliuice, GPL-3.0) is part of the
/// system image; AVYX Aura is the fallback and the source of the icons of AVYX's own applications.
pub const DEFAULT_PACK: &str = "MacTahoe";

use avyx_core::appearance::{self, Appearance};
use std::cell::{Cell, RefCell};

/// The colours of one appearance. Every `$name` in the stylesheet is replaced by the value listed here.
const LIGHT: &[(&str, &str)] = &[
    ("fg", "rgba(0,0,0,0.86)"),
    ("fg2", "rgba(0,0,0,0.55)"),
    ("fg3", "rgba(0,0,0,0.32)"),
    ("hair", "rgba(0,0,0,0.10)"),
    ("hair2", "rgba(0,0,0,0.17)"),
    ("fill1", "rgba(0,0,0,0.045)"),
    ("fill2", "rgba(0,0,0,0.08)"),
    ("fill3", "rgba(0,0,0,0.13)"),
    ("accent", "#007aff"),
    ("accent2", "#2b8dff"),
    ("asoft", "rgba(0,122,255,0.16)"),
    ("onacc", "#ffffff"),
    ("red", "#ff3b30"),
    ("green", "#34c759"),
    ("win", "rgba(246,246,248,0.66)"),
    ("side", "rgba(236,236,241,0.46)"),
    ("group", "rgba(255,255,255,0.55)"),
    ("field", "rgba(255,255,255,0.62)"),
    ("btn", "rgba(255,255,255,0.72)"),
    ("btn2", "rgba(255,255,255,0.48)"),
    ("btnbd", "rgba(0,0,0,0.14)"),
    ("btnsh", "rgba(0,0,0,0.10)"),
    ("sw", "rgba(0,0,0,0.17)"),
    ("trough", "rgba(0,0,0,0.14)"),
    ("selside", "rgba(0,0,0,0.10)"),
    ("bar", "rgba(255,255,255,0.55)"),
    ("dock", "rgba(255,255,255,0.42)"),
    ("dockbd", "rgba(255,255,255,0.65)"),
    ("menu", "rgba(248,248,250,0.66)"),
    ("card", "rgba(255,255,255,0.58)"),
    ("glassbd", "rgba(255,255,255,0.70)"),
    ("glassln", "rgba(0,0,0,0.10)"),
    ("hi", "rgba(255,255,255,0.60)"),
    ("gshadow", "rgba(0,0,0,0.18)"),
    ("wshadow", "rgba(0,0,0,0.28)"),
    ("scrim", "rgba(255,255,255,0.38)"),
    ("logo", "invert(1)"),
];

const DARK: &[(&str, &str)] = &[
    ("fg", "rgba(255,255,255,0.92)"),
    ("fg2", "rgba(255,255,255,0.60)"),
    ("fg3", "rgba(255,255,255,0.34)"),
    ("hair", "rgba(255,255,255,0.10)"),
    ("hair2", "rgba(255,255,255,0.17)"),
    ("fill1", "rgba(255,255,255,0.06)"),
    ("fill2", "rgba(255,255,255,0.11)"),
    ("fill3", "rgba(255,255,255,0.18)"),
    ("accent", "#0a84ff"),
    ("accent2", "#3b9bff"),
    ("asoft", "rgba(10,132,255,0.30)"),
    ("onacc", "#ffffff"),
    ("red", "#ff453a"),
    ("green", "#30d158"),
    ("win", "rgba(30,30,32,0.68)"),
    ("side", "rgba(255,255,255,0.05)"),
    ("group", "rgba(255,255,255,0.10)"),
    ("field", "rgba(255,255,255,0.08)"),
    ("btn", "rgba(255,255,255,0.15)"),
    ("btn2", "rgba(255,255,255,0.22)"),
    ("btnbd", "rgba(255,255,255,0.06)"),
    ("btnsh", "rgba(0,0,0,0.25)"),
    ("sw", "rgba(255,255,255,0.24)"),
    ("trough", "rgba(255,255,255,0.20)"),
    ("selside", "rgba(255,255,255,0.14)"),
    ("bar", "rgba(24,24,28,0.42)"),
    ("dock", "rgba(34,34,38,0.46)"),
    ("dockbd", "rgba(255,255,255,0.20)"),
    ("menu", "rgba(40,40,44,0.64)"),
    ("card", "rgba(38,38,42,0.55)"),
    ("glassbd", "rgba(255,255,255,0.16)"),
    ("glassln", "rgba(0,0,0,0.35)"),
    ("hi", "rgba(255,255,255,0.14)"),
    ("gshadow", "rgba(0,0,0,0.40)"),
    ("wshadow", "rgba(0,0,0,0.55)"),
    ("scrim", "rgba(0,0,0,0.34)"),
    ("logo", "none"),
];

thread_local! {
    static CURRENT: Cell<Appearance> = const { Cell::new(Appearance::Dark) };
    static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static ON_CHANGE: RefCell<Vec<Box<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
}

/// The appearance the stylesheet was last built for.
pub fn current() -> Appearance {
    CURRENT.with(|c| c.get())
}

pub fn is_light() -> bool {
    current() == Appearance::Light
}

/// Calls `f` whenever the appearance changes (Settings, or Automatic reaching 07:00 or 19:00).
pub fn on_appearance_change(f: impl Fn() + 'static) {
    ON_CHANGE.with(|v| v.borrow_mut().push(Box::new(f)));
}

/// Replace every `@N@` marker by N scaled to this screen, and every `$name` by its colour in the current appearance.
pub fn scaled_css() -> String {
    let mut out = String::with_capacity(CSS.len() + 256);
    let mut rest = CSS;
    while let Some(i) = rest.find('@') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('@').and_then(|j| after[..j].parse::<i32>().ok().map(|n| (j, n))) {
            Some((j, n)) => {
                out.push_str(&px(n).to_string());
                rest = &after[j + 1..];
            }
            None => {
                out.push('@');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    paint(&out, if is_light() { LIGHT } else { DARK })
}

/// Fills in the colour names (longest first, so that `$fg2` is not read as `$fg` followed by a 2).
fn paint(css: &str, palette: &[(&str, &str)]) -> String {
    let mut names: Vec<&(&str, &str)> = palette.iter().collect();
    names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
    let mut out = css.to_string();
    for (n, v) in names {
        out = out.replace(&format!("${n}"), v);
    }
    out
}

/// Geometry of the first monitor; also sets the UI scale.
pub fn init_screen() -> (i32, i32) {
    let (mut w, mut h) = (1536, 1024);
    if let Some(d) = gdk::Display::default() {
        let mons = d.monitors();
        if let Some(m) = mons.item(0).and_then(|o| o.downcast::<gdk::Monitor>().ok()) {
            let g = m.geometry();
            w = g.width();
            h = g.height();
        }
    }
    set_scale(scale_for(w, h));
    (w, h)
}

pub fn apply() {
    let Some(display) = gdk::Display::default() else { return };
    CURRENT.with(|c| c.set(appearance::resolve()));
    let p = gtk::CssProvider::new();
    p.load_from_string(&scaled_css());
    gtk::style_context_add_provider_for_display(&display, &p, gtk::STYLE_PROVIDER_PRIORITY_USER);
    PROVIDER.with(|cell| *cell.borrow_mut() = Some(p));
    apply_icon_theme();
    // every program watches for a change of appearance: the Settings page, or Automatic reaching 07:00 / 19:00
    gtk::glib::timeout_add_seconds_local(2, || {
        refresh();
        gtk::glib::ControlFlow::Continue
    });
}

/// Rebuilds the stylesheet when the appearance changed since it was built.
pub fn refresh() {
    let now = appearance::resolve();
    if now == current() {
        return;
    }
    CURRENT.with(|c| c.set(now));
    PROVIDER.with(|cell| {
        if let Some(p) = cell.borrow().as_ref() {
            p.load_from_string(&scaled_css());
        }
    });
    apply_icon_theme();
    ON_CHANGE.with(|v| {
        for f in v.borrow().iter() {
            f();
        }
    });
}

/// Names of the icon themes installed on this system: folders with an `index.theme` that lists icon directories.
/// The AVYX Aura pack comes first, the rest is sorted by name.
pub fn installed_icon_themes() -> Vec<String> {
    let home = avyx_core::config::home();
    let dirs = [std::path::PathBuf::from("/usr/share/icons"), std::path::PathBuf::from("/usr/local/share/icons"), home.join(".local/share/icons"), home.join(".icons")];
    let mut v: Vec<String> = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if matches!(name.as_str(), "hicolor" | "default" | "locolor") || v.contains(&name) {
                continue;
            }
            // cursor-only themes have an index.theme without icon directories
            let ok = std::fs::read_to_string(e.path().join("index.theme")).map(|t| t.lines().any(|l| l.trim_start().starts_with("Directories="))).unwrap_or(false);
            if ok {
                v.push(name);
            }
        }
    }
    let rank = |n: &str| if n == DEFAULT_PACK { 0 } else if n == ICON_THEME { 1 } else { 2 };
    v.sort_by(|a, b| (rank(a), a.to_lowercase()).cmp(&(rank(b), b.to_lowercase())));
    v
}

fn pack_exists(name: &str) -> bool {
    let home = avyx_core::config::home();
    [std::path::PathBuf::from("/usr/share/icons"), std::path::PathBuf::from("/usr/local/share/icons"), home.join(".local/share/icons"), home.join(".icons")]
        .iter()
        .any(|d| d.join(name).join("index.theme").exists())
}

/// The icon theme chosen in Settings; MacTahoe while none is chosen (or the chosen one is gone); AVYX Aura when MacTahoe
/// is not installed either.
pub fn current_icon_theme() -> String {
    let chosen = avyx_core::config::settings().lock().unwrap().get_str("icon_theme");
    match chosen {
        Some(t) if t == ICON_THEME || pack_exists(&t) => t,
        _ if pack_exists(DEFAULT_PACK) => DEFAULT_PACK.to_string(),
        _ => ICON_THEME.to_string(),
    }
}

/// Writes `gtk-application-prefer-dark-theme` into the user's GTK 3 and GTK 4 settings, keeping every other line, so that
/// programs that are not AVYX programs (Brave's dialogs, Flatpak apps) follow Light and Dark too. The shell calls this at
/// start and whenever the appearance changes.
pub fn sync_gtk_settings_files() {
    let want = format!("gtk-application-prefer-dark-theme={}", if is_light() { 0 } else { 1 });
    for v in ["gtk-3.0", "gtk-4.0"] {
        let dir = avyx_core::config::home().join(".config").join(v);
        let file = dir.join("settings.ini");
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        if old.lines().any(|l| l.trim() == want) {
            continue;
        }
        let mut lines: Vec<String> = old.lines().filter(|l| !l.trim_start().starts_with("gtk-application-prefer-dark-theme")).map(|l| l.to_string()).collect();
        match lines.iter().position(|l| l.trim() == "[Settings]") {
            Some(i) => lines.insert(i + 1, want.clone()),
            None => {
                lines.insert(0, "[Settings]".to_string());
                lines.insert(1, want.clone());
            }
        }
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&file, lines.join("\n") + "\n");
    }
}

pub fn apply_icon_theme() {
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_icon_theme_name(Some(&current_icon_theme()));
        s.set_gtk_application_prefer_dark_theme(!is_light());
        s.set_gtk_font_name(Some("Inter 10"));
    }
}
