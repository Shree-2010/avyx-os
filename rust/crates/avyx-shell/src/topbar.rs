//! Global top menu bar: AVYX wordmark, application menu, status icons (each with its own panel), clock.
use avyx_core::config::{self, px};
use avyx_core::{audio, bluetooth, net, power};
use avyx_ui::gtk::{self, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer, LayerShell};
use avyx_ui::widgets::{bg, icon, menu_popover, mi};
use std::collections::HashMap;
use std::rc::Rc;

pub struct Widgets {
    app_name: gtk::Label,
    clock: gtk::Label,
    net: gtk::Image,
    vol: gtk::Image,
    bat_icon: gtk::Image,
    bat_label: gtk::Label,
    bell: gtk::Image,
    bell_count: gtk::Label,
    buttons: HashMap<&'static str, gtk::Button>,
}

pub struct TopBar {
    pub win: gtk::Window,
    pub w: Rc<Widgets>,
}

/// Distance from the screen edge to the first/last visible thing in the bar (left logo, right power icon).
const SIDE_INSET: i32 = 16;
/// Horizontal padding inside a status button (see `button.status` in avyx.css); the right margin subtracts it so both ends line up.
const STATUS_PAD: i32 = 9;
/// The wordmark is as tall as the capital letters of the menu text, like a compact menu-bar logo.
const LOGO_H: i32 = 9;

/// The AVYX wordmark at exactly its final size. A Picture keeps the natural size of its image, so the picture is
/// scaled when it is loaded and never left to the layout.
fn brand_widget() -> gtk::Widget {
    let wm = config::data_dir().join("branding/avyx-wordmark.png");
    let (h, w) = (px(LOGO_H), px(LOGO_H) * 420 / 63);
    match gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(&wm, w, h, true) {
        Ok(pb) => {
            let pic = gtk::Picture::for_paintable(&gtk::gdk::Texture::for_pixbuf(&pb));
            pic.set_can_shrink(false);
            pic.set_content_fit(gtk::ContentFit::Fill);
            pic.set_size_request(pb.width(), pb.height());
            pic.set_hexpand(false);
            pic.set_vexpand(false);
            pic.set_halign(gtk::Align::Start);
            pic.set_valign(gtk::Align::Center);
            pic.add_css_class("brand-img");
            pic.upcast()
        }
        Err(_) => {
            let l = gtk::Label::new(Some("AVYX"));
            l.add_css_class("brand-text");
            l.upcast()
        }
    }
}

fn menu_button(text: &str, app: bool) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("avx");
    b.add_css_class("menu");
    if app {
        b.add_css_class("app");
    }
    b.set_child(Some(&gtk::Label::new(Some(text))));
    b
}

fn with_menu(text: &str, items: Vec<Option<avyx_ui::widgets::MenuItem>>) -> gtk::Button {
    let b = menu_button(text, false);
    let m = menu_popover(&b, items, |c| crate::shell::invoke(c));
    let b2 = b.clone();
    m.connect_visible_notify(move |p| {
        if p.is_visible() {
            b2.add_css_class("open");
        } else {
            b2.remove_css_class("open");
        }
    });
    b.connect_clicked(move |_| m.popup());
    b
}

impl TopBar {
    pub fn new(app: &gtk::Application, screen_w: i32) -> Self {
        let win = layer_window(app, "avyx-topbar", Layer::Top, &[Edge::Top, Edge::Left, Edge::Right], 0, KeyboardMode::None);
        win.auto_exclusive_zone_enable();
        win.set_default_size(screen_w, px(30));
        let bar = gtk::CenterBox::new();
        bar.add_css_class("topbar");
        bar.set_size_request(screen_w, px(30));
        win.set_child(Some(&bar));
        avyx_ui::glass::attach(&win, &[], 0);

        // ---- left: wordmark, application name, menus
        let left = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        left.set_valign(gtk::Align::Center);
        left.set_halign(gtk::Align::Start);
        left.set_margin_start(px(SIDE_INSET));
        let brand = brand_widget();
        brand.set_valign(gtk::Align::Center);
        brand.set_margin_end(px(8));
        left.append(&brand);
        let app_btn = menu_button("Desktop", true);
        app_btn.connect_clicked(|_| crate::shell::invoke("launcher"));
        let app_name = app_btn.child().and_downcast::<gtk::Label>().unwrap();
        left.append(&app_btn);
        left.append(&with_menu(
            "File",
            vec![
                mi("Open Home Folder", "path:~", ""),
                mi("Open Terminal", "open:terminal", ""),
                mi("Run…", "run", "Super+R"),
                None,
                mi("Close Window", "window:close", "Alt+F4"),
            ],
        ));
        left.append(&with_menu(
            "Go",
            vec![
                mi("Home", "path:~", ""),
                mi("Desktop", "path:~/Desktop", ""),
                mi("Documents", "path:~/Documents", ""),
                mi("Downloads", "path:~/Downloads", ""),
                mi("Pictures", "path:~/Pictures", ""),
                mi("Music", "path:~/Music", ""),
                mi("Videos", "path:~/Videos", ""),
                None,
                mi("Trash", "path:trash:///", ""),
            ],
        ));
        left.append(&with_menu(
            "Window",
            vec![mi("Minimize", "window:minimize", ""), mi("Maximize", "window:maximize", ""), mi("Close", "window:close", "Alt+F4")],
        ));
        left.append(&with_menu(
            "Help",
            vec![mi("Search Applications", "launcher", "Super"), mi("Keyboard Shortcuts", "shortcuts", ""), None, mi("About AVYX OS", "about", "")],
        ));
        bar.set_start_widget(Some(&left));

        // ---- right: status icons, each opens its own panel
        let right = gtk::Box::new(gtk::Orientation::Horizontal, px(2));
        right.set_valign(gtk::Align::Center);
        right.set_halign(gtk::Align::End);
        right.set_margin_end(px(SIDE_INSET - STATUS_PAD));
        let mut buttons: HashMap<&'static str, gtk::Button> = HashMap::new();
        let mut status_btn = |name: &'static str, child: &gtk::Widget| -> gtk::Button {
            let b = gtk::Button::new();
            b.add_css_class("avx");
            b.add_css_class("status");
            b.set_child(Some(child));
            b.connect_clicked(move |_| crate::shell::invoke(&format!("panel:{name}")));
            buttons.insert(name, b.clone());
            right.append(&b);
            b
        };
        let net_i = icon("network-wireless", px(17));
        let bt_i = icon("network-bluetooth", px(16));
        let vol_i = icon("audio-volume-high", px(17));
        let br_i = icon("avyx-brightness", px(17));
        let bat_i = icon("battery", px(19));
        let bat_label = gtk::Label::new(None);
        let bat_box = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
        bat_box.append(&bat_i);
        bat_box.append(&bat_label);
        let clock = gtk::Label::new(None);
        clock.set_margin_start(px(8));
        clock.set_margin_end(px(8));
        let bell = icon("notification", px(16));
        let bell_count = gtk::Label::new(None);
        bell_count.add_css_class("bell-count");
        let bell_box = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
        bell_box.append(&bell);
        bell_box.append(&bell_count);
        status_btn("wifi", net_i.upcast_ref());
        status_btn("bluetooth", bt_i.upcast_ref());
        status_btn("volume", vol_i.upcast_ref());
        status_btn("brightness", br_i.upcast_ref());
        status_btn("battery", bat_box.upcast_ref());
        status_btn("clock", clock.upcast_ref());
        status_btn("notifications", bell_box.upcast_ref());
        let pw = icon("system-shutdown-symbolic", px(16));
        status_btn("power", pw.upcast_ref());
        buttons["brightness"].set_visible(false); // only on machines with a backlight
        buttons["bluetooth"].set_visible(config::is_test());
        buttons["battery"].set_visible(config::is_test());
        bar.set_end_widget(Some(&right));

        let w = Rc::new(Widgets { app_name, clock, net: net_i, vol: vol_i, bat_icon: bat_i, bat_label, bell, bell_count, buttons });
        w.tick();
        let w2 = w.clone();
        glib::timeout_add_seconds_local(1, move || {
            w2.tick();
            glib::ControlFlow::Continue
        });
        let w3 = w.clone();
        glib::timeout_add_seconds_local(5, move || {
            w3.refresh();
            glib::ControlFlow::Continue
        });
        w.refresh();
        win.present();
        TopBar { win, w }
    }

    pub fn button(&self, name: &str) -> Option<gtk::Button> {
        self.w.buttons.get(name).cloned()
    }
}

impl Widgets {
    pub fn set_app_name(&self, name: &str) {
        self.app_name.set_label(name);
    }

    fn tick(&self) {
        if let Ok(now) = glib::DateTime::now_local() {
            let fmt = if config::settings().lock().unwrap().get_bool("clock24", false) { "%a, %b %-d   %H:%M" } else { "%a, %b %-d   %-I:%M %p" };
            if let Ok(s) = now.format(fmt) {
                if self.clock.label() != s.as_str() {
                    self.clock.set_label(&s);
                }
            }
        }
    }

    /// Re-read the state of the services in the background and update the icons.
    pub fn refresh(self: &Rc<Self>) {
        let me = self.clone();
        bg(
            || (net::kind(), net::wifi_enabled(), power::battery(), power::brightness(), audio::get_volume(), bluetooth::has_hw()),
            move |(kind, wifi_on, bat, bright, vol, bt_hw)| {
                me.net.set_icon_name(Some(match (kind, wifi_on) {
                    (net::Kind::Ethernet, _) => "network-wired-symbolic",
                    (net::Kind::Wifi, _) => "network-wireless",
                    (_, Some(false)) => "network-wireless-disabled-symbolic",
                    _ => "network-wireless-offline-symbolic",
                }));
                if let Some(b) = me.buttons.get("bluetooth") {
                    b.set_visible(bt_hw || config::is_test());
                }
                if let Some(b) = me.buttons.get("brightness") {
                    b.set_visible(bright.is_some());
                }
                if let Some(b) = me.buttons.get("battery") {
                    b.set_visible(bat.is_some() || config::is_test());
                }
                match bat {
                    Some(b) => {
                        me.bat_label.set_label(&format!("{}%", b.percent));
                        if b.charging {
                            me.bat_icon.add_css_class("accent-glyph");
                        } else {
                            me.bat_icon.remove_css_class("accent-glyph");
                        }
                    }
                    None => me.bat_label.set_label(""),
                }
                if let Some((v, m)) = vol {
                    me.vol.set_icon_name(Some(if m || v <= 0.001 { "audio-volume-muted" } else { "audio-volume-high" }));
                }
            },
        );
    }

    pub fn set_notes(&self, count: usize, dnd: bool) {
        self.bell.set_icon_name(Some(if dnd { "weather-clear-night-symbolic" } else { "notification" }));
        let show = count > 0 && !dnd;
        self.bell_count.set_label(&if show { count.to_string() } else { String::new() });
        self.bell_count.set_visible(show);
    }
}
