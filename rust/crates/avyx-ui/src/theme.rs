//! The AVYX dark glass theme: CSS (scaled to the screen) and the icon theme.
use avyx_core::config::{px, scale_for, set_scale};
use gtk::gdk;
use gtk::prelude::*;

const CSS: &str = include_str!("avyx.css");
pub const ICON_THEME: &str = "AVYX-Aura";

/// Replace every `@N@` marker by N scaled to this screen.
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
    let p = gtk::CssProvider::new();
    p.load_from_string(&scaled_css());
    gtk::style_context_add_provider_for_display(&display, &p, gtk::STYLE_PROVIDER_PRIORITY_USER);
    apply_icon_theme();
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
    v.sort_by(|a, b| (a != ICON_THEME, a.to_lowercase()).cmp(&(b != ICON_THEME, b.to_lowercase())));
    v
}

/// The icon theme chosen in Settings, or AVYX Aura when none is chosen or the chosen one is gone.
pub fn current_icon_theme() -> String {
    match avyx_core::config::settings().lock().unwrap().get_str("icon_theme") {
        Some(t) if t != ICON_THEME && installed_icon_themes().contains(&t) => t,
        _ => ICON_THEME.to_string(),
    }
}

pub fn apply_icon_theme() {
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_icon_theme_name(Some(&current_icon_theme()));
        s.set_gtk_application_prefer_dark_theme(true);
        s.set_gtk_font_name(Some("Inter 10"));
    }
}
