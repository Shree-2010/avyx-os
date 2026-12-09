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

pub fn apply_icon_theme() {
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_icon_theme_name(Some(ICON_THEME));
        s.set_gtk_application_prefer_dark_theme(true);
        s.set_gtk_font_name(Some("Inter 10"));
    }
}
