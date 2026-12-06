//! The AVYX Pill: a small dark capsule at the top centre that confirms quick actions (volume, brightness) and fades away.
use crate::toast::MarginExt;
use avyx_core::config::px;
use avyx_ui::gtk::{self, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use avyx_ui::widgets::icon;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone)]
pub struct Pill {
    win: gtk::Window,
    root: gtk::Box,
    icon: gtk::Image,
    text: gtk::Label,
    bar: gtk::ProgressBar,
    gen: Rc<Cell<u32>>,
}

impl Pill {
    pub fn new(app: &gtk::Application) -> Self {
        let win = layer_window(app, "avyx-pill", Layer::Overlay, &[Edge::Top], 0, KeyboardMode::None);
        win.set_margin_top_compat(px(6));
        let root = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        root.add_css_class("avyx-pill");
        let ic = icon("audio-volume-high-symbolic", px(16));
        let text = gtk::Label::new(None);
        let bar = gtk::ProgressBar::new();
        bar.add_css_class("pill-bar");
        bar.set_valign(gtk::Align::Center);
        bar.set_size_request(px(110), -1);
        root.append(&ic);
        root.append(&text);
        root.append(&bar);
        win.set_child(Some(&root));
        Pill { win, root, icon: ic, text, bar, gen: Rc::new(Cell::new(0)) }
    }

    /// Shows the capsule with an icon, a text and, when given, a level bar (0.0 to 1.0).
    pub fn show(&self, icon_name: &str, text: &str, level: Option<f64>) {
        self.icon.set_icon_name(Some(icon_name));
        self.text.set_label(text);
        match level {
            Some(l) => {
                self.bar.set_visible(true);
                self.bar.set_fraction(l.clamp(0.0, 1.0));
            }
            None => self.bar.set_visible(false),
        }
        self.root.remove_css_class("pill-out");
        self.win.present();
        let g = self.gen.get() + 1;
        self.gen.set(g);
        let (win, root, gen) = (self.win.clone(), self.root.clone(), self.gen.clone());
        glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
            if gen.get() != g {
                return;
            }
            root.add_css_class("pill-out");
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                if gen.get() == g {
                    win.set_visible(false);
                }
            });
        });
    }
}

/// The default sound output volume as a fraction and whether it is muted, read from WirePlumber.
pub fn read_volume() -> Option<(f64, bool)> {
    let out = avyx_core::sys::run(&["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"])?;
    let v: f64 = out.split_whitespace().nth(1)?.parse().ok()?;
    Some((v, out.contains("MUTED")))
}
