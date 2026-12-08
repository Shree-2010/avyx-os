//! Run dialog (Super+R): type a command, press Enter.
use avyx_core::config::px;
use avyx_ui::gtk::{self, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};

pub struct RunBox {
    win: gtk::Window,
    entry: gtk::Entry,
    msg: gtk::Label,
}

impl RunBox {
    pub fn new(app: &gtk::Application) -> Self {
        let win = layer_window(app, "avyx-run", Layer::Overlay, &[], 0, KeyboardMode::OnDemand);
        let card = gtk::Box::new(gtk::Orientation::Vertical, px(10));
        card.add_css_class("run-card");
        card.append(&avyx_ui::widgets::label("Run", "pop-title"));
        card.append(&avyx_ui::widgets::label("Type the name of a program or a command.", "pop-sub"));
        let entry = gtk::Entry::new();
        entry.add_css_class("pop-entry");
        entry.set_width_chars(44);
        card.append(&entry);
        let msg = avyx_ui::widgets::label("", "pop-sub");
        msg.add_css_class("err");
        card.append(&msg);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
        row.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label("Cancel");
        cancel.add_css_class("pop-mini");
        let ok = gtk::Button::with_label("Run");
        ok.add_css_class("pop-mini");
        ok.add_css_class("primary");
        row.append(&cancel);
        row.append(&ok);
        card.append(&row);
        win.set_child(Some(&card));
        avyx_ui::glass::attach(&win, &[card.clone().upcast::<gtk::Widget>()], px(16));

        let rb = RunBox { win: win.clone(), entry: entry.clone(), msg: msg.clone() };
        let (w1, e1, m1) = (win.clone(), entry.clone(), msg.clone());
        let run = move || {
            let text = e1.text().to_string();
            if text.trim().is_empty() {
                return;
            }
            match glib::shell_parse_argv(text.trim()) {
                Ok(argv) => {
                    let v: Vec<String> = argv.iter().map(|s| s.to_string_lossy().into_owned()).collect();
                    if avyx_core::config::spawn_vec(&v) {
                        w1.set_visible(false);
                    } else {
                        m1.set_label(&format!("Cannot start “{}”", v[0]));
                    }
                }
                Err(_) => m1.set_label("That command is not valid"),
            }
        };
        let r1 = run.clone();
        entry.connect_activate(move |_| r1());
        ok.connect_clicked(move |_| run());
        let w2 = win.clone();
        cancel.connect_clicked(move |_| w2.set_visible(false));
        let keys = gtk::EventControllerKey::new();
        let w3 = win.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                w3.set_visible(false);
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        win.add_controller(keys);
        rb
    }

    pub fn toggle(&self) {
        if self.win.is_visible() {
            self.win.set_visible(false);
        } else {
            self.entry.set_text("");
            self.msg.set_label("");
            self.win.present();
            self.entry.grab_focus();
        }
    }
}
