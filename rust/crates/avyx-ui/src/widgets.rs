//! Small widget helpers shared by the shell and the apps.
use gtk::prelude::*;

/// Icon file of the AVYX Aura pack by icon name (the AVYX-specific names such as `avyx-launcher` exist only there).
fn aura_file(name: &str) -> Option<std::path::PathBuf> {
    for sub in ["apps", "places", "status", "devices", "actions"] {
        let p = std::path::Path::new("/usr/share/icons/AVYX-Aura/scalable").join(sub).join(format!("{name}.svg"));
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// An icon from the current icon pack. If another pack was chosen in Settings and it has no icon of this name, the
/// AVYX Aura icon is used instead of a "missing image" symbol.
/// The standard icon name that a pack other than AVYX Aura draws for one of AVYX's own application names (the AVYX names
/// exist only in Aura). The launcher icon is left out on purpose (the pack's Start icon is a logo).
fn standard_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "avyx-files" | "avyx-finder" => "system-file-manager",
        "avyx-store" => "system-software-install",
        "avyx-settings" => "preferences-system",
        "avyx-terminal" => "utilities-terminal",
        "avyx-browser" => "internet-web-browser",
        "avyx-calculator" => "accessories-calculator",
        "avyx-calendar" => "office-calendar",
        "avyx-camera" => "camera-photo",
        "avyx-mail" => "internet-mail",
        "avyx-music" => "multimedia-audio-player",
        "avyx-video" => "multimedia-video-player",
        "avyx-notes" => "accessories-text-editor",
        "avyx-photos" => "image-x-generic",
        "avyx-system-monitor" => "utilities-system-monitor",
        "avyx-trash" => "user-trash",
        _ => return None,
    })
}

/// The icon name to ask the current pack for: an AVYX application name becomes the standard name when another pack than
/// AVYX Aura is in use and draws that standard icon.
pub fn themed_name(name: &str) -> String {
    if let (Some(display), Some(settings)) = (gtk::gdk::Display::default(), gtk::Settings::default()) {
        let pack = settings.gtk_icon_theme_name().map(|s| s.to_string()).unwrap_or_default();
        if pack != crate::theme::ICON_THEME {
            if let Some(alias) = standard_name(name) {
                if gtk::IconTheme::for_display(&display).has_icon(alias) {
                    return alias.to_string();
                }
            }
        }
    }
    name.to_string()
}

pub fn icon(name: &str, size: i32) -> gtk::Image {
    let themed = themed_name(name);
    let name = themed.as_str();
    let i = gtk::Image::from_icon_name(name);
    let known = gtk::gdk::Display::default().map(|d| gtk::IconTheme::for_display(&d).has_icon(name)).unwrap_or(true);
    if !known {
        if let Some(p) = aura_file(name) {
            i.set_from_file(Some(p));
        }
    }
    i.set_pixel_size(size);
    i
}

pub fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    if !class.is_empty() {
        l.add_css_class(class);
    }
    l.set_xalign(0.0);
    l
}

/// Run `work` on a thread and deliver its result on the GTK main loop.
pub fn bg<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + 'static) {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = tx.send_blocking(work());
    });
    gtk::glib::spawn_future_local(async move {
        if let Ok(v) = rx.recv().await {
            done(v);
        }
    });
}

pub struct MenuItem {
    pub label: String,
    pub cmd: Option<String>,
    pub key: Option<String>,
}

pub fn mi(label: &str, cmd: &str, key: &str) -> Option<MenuItem> {
    Some(MenuItem { label: label.into(), cmd: if cmd.is_empty() { None } else { Some(cmd.into()) }, key: if key.is_empty() { None } else { Some(key.into()) } })
}

/// A glass popover menu. `None` entries are separators. `on_cmd` receives the command of the clicked item.
pub fn menu_popover(parent: &impl IsA<gtk::Widget>, items: Vec<Option<MenuItem>>, on_cmd: impl Fn(&str) + 'static) -> gtk::Popover {
    let pop = gtk::Popover::new();
    pop.set_parent(parent);
    pop.set_has_arrow(false);
    pop.set_position(gtk::PositionType::Bottom);
    pop.set_halign(gtk::Align::Start);
    pop.add_css_class("avyx-pop");
    let on_cmd = std::rc::Rc::new(on_cmd);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 0);
    for it in items {
        match it {
            None => {
                let s = gtk::Separator::new(gtk::Orientation::Horizontal);
                s.add_css_class("mi");
                col.append(&s);
            }
            Some(m) => {
                let b = gtk::Button::new();
                b.add_css_class("mi");
                let row = gtk::Box::new(gtk::Orientation::Horizontal, avyx_core::config::px(24));
                let l = gtk::Label::new(Some(&m.label));
                l.set_xalign(0.0);
                l.set_hexpand(true);
                row.append(&l);
                if let Some(k) = &m.key {
                    let kl = gtk::Label::new(Some(k));
                    kl.add_css_class("key");
                    row.append(&kl);
                }
                b.set_child(Some(&row));
                let cmd = m.cmd.clone();
                let pop2 = pop.clone();
                let cb = on_cmd.clone();
                b.connect_clicked(move |_| {
                    pop2.popdown();
                    if let Some(c) = &cmd {
                        cb(c);
                    }
                });
                col.append(&b);
            }
        }
    }
    pop.set_child(Some(&col));
    // glass behind the menu: the popover's content plus its 6 px padding and 1 px border
    crate::glass::attach_popover(&pop, avyx_core::config::px(12), avyx_core::config::px(7));
    pop
}

/// The folder of the platform and desktop logos (small white and dark glyphs; see /usr/share/doc/avyx/NOTICE-LOGOS.txt).
pub fn logo_file(name: &str, white: bool) -> Option<std::path::PathBuf> {
    let p = std::path::PathBuf::from(format!("/usr/share/avyx/logos/{name}-{}.svg", if white { "white" } else { "dark" }));
    p.exists().then_some(p)
}

/// A rounded colour tile (`class` picks the colour, see avyx.css: tile-windows, tile-linux, tile-android, tile-mac,
/// tile-gnome, ...) with a white logo in the middle. With no logo file the monogram text is drawn instead.
pub fn logo_tile(logo: &str, mono: &str, tile: i32, class: &str) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
    b.add_css_class("logo-tile");
    b.add_css_class(class);
    b.set_size_request(tile, tile);
    b.set_halign(gtk::Align::Start);
    match (!logo.is_empty()).then(|| logo_file(logo, true)).flatten() {
        Some(p) => {
            let img = gtk::Image::new();
            img.set_from_file(Some(p));
            img.set_pixel_size(tile * 52 / 100);
            img.set_halign(gtk::Align::Center);
            img.set_valign(gtk::Align::Center);
            img.set_hexpand(true);
            img.set_vexpand(true);
            b.append(&img);
        }
        None => {
            let l = gtk::Label::new(Some(mono));
            l.add_css_class("logo-mono");
            l.set_halign(gtk::Align::Center);
            l.set_valign(gtk::Align::Center);
            l.set_hexpand(true);
            l.set_vexpand(true);
            b.append(&l);
        }
    }
    b.upcast()
}
