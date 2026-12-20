//! A short message at the bottom of the screen.
use avyx_core::config::px;
use avyx_ui::gtk::{self, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use std::cell::Cell;
use std::rc::Rc;

pub struct Toast {
    win: gtk::Window,
    label: gtk::Label,
    gen: Rc<Cell<u32>>,
}

impl Toast {
    pub fn new(app: &gtk::Application) -> Self {
        let win = layer_window(app, "avyx-toast", Layer::Overlay, &[Edge::Bottom], 0, KeyboardMode::None);
        win.set_margin_bottom_compat(px(120));
        let label = gtk::Label::new(None);
        label.add_css_class("toast");
        win.set_child(Some(&label));
        avyx_ui::glass::attach(&win, &[label.clone().upcast::<gtk::Widget>()], px(99));
        Toast { win, label, gen: Rc::new(Cell::new(0)) }
    }

    pub fn show(&self, text: &str) {
        self.label.set_label(text);
        if !self.win.is_visible() {
            avyx_ui::motion::fade_in(&self.win, 160);
        }
        self.win.present();
        let g = self.gen.get() + 1;
        self.gen.set(g);
        let (win, gen) = (self.win.clone(), self.gen.clone());
        glib::timeout_add_local_once(std::time::Duration::from_millis(2600), move || {
            if gen.get() == g {
                let w = win.clone();
                avyx_ui::motion::fade_out(&win, 220, move || {
                    w.set_visible(false);
                    w.set_opacity(1.0);
                });
            }
        });
    }
}

/// Layer-shell margins live in the `LayerShell` trait; this small trait keeps call sites short.
pub trait MarginExt {
    fn set_margin_bottom_compat(&self, m: i32);
    fn set_margin_top_compat(&self, m: i32);
    fn set_margin_right_compat(&self, m: i32);
}

impl MarginExt for gtk::Window {
    fn set_margin_bottom_compat(&self, m: i32) {
        use avyx_ui::layer::LayerShell;
        if avyx_ui::layer::supported() {
            self.set_margin(Edge::Bottom, m);
        }
    }
    fn set_margin_top_compat(&self, m: i32) {
        use avyx_ui::layer::LayerShell;
        if avyx_ui::layer::supported() {
            self.set_margin(Edge::Top, m);
        }
    }
    fn set_margin_right_compat(&self, m: i32) {
        use avyx_ui::layer::LayerShell;
        if avyx_ui::layer::supported() {
            self.set_margin(Edge::Right, m);
        }
    }
}
