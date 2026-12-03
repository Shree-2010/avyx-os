//! Lock screen: large clock and date, the user and a password field. Nothing else works while it is shown.
use avyx_core::config::{self, px};
use avyx_ui::gtk::{self, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use avyx_ui::widgets::bg;
use std::cell::Cell;
use std::rc::Rc;

struct Inner {
    win: gtk::Window,
    time: gtk::Label,
    date: gtk::Label,
    entry: gtk::PasswordEntry,
    msg: gtk::Label,
    notes: gtk::Label,
    user: String,
    locked: Cell<bool>,
    busy: Cell<bool>,
}

#[derive(Clone)]
pub struct LockScreen(Rc<Inner>);

impl LockScreen {
    pub fn new(app: &gtk::Application) -> Self {
        let win = layer_window(app, "avyx-lock", Layer::Overlay, &[Edge::Top, Edge::Bottom, Edge::Left, Edge::Right], -1, KeyboardMode::Exclusive);
        win.add_css_class("avyx-lock");
        let user = avyx_core::auth::current_user();
        let full = avyx_core::auth::full_name(&user);

        let overlay = gtk::Overlay::new();
        if let Some(p) = config::wallpaper_path() {
            let pic = gtk::Picture::for_filename(p);
            pic.set_content_fit(gtk::ContentFit::Cover);
            pic.set_can_shrink(true);
            overlay.set_child(Some(&pic));
        }
        let shade = gtk::Box::new(gtk::Orientation::Vertical, 0);
        shade.add_css_class("lock-shade");
        shade.set_can_target(false);
        overlay.add_overlay(&shade);

        let top = gtk::Box::new(gtk::Orientation::Vertical, px(2));
        top.set_halign(gtk::Align::Center);
        top.set_valign(gtk::Align::Start);
        top.set_margin_top(px(90));
        let date = gtk::Label::new(None);
        date.add_css_class("lock-date");
        let time = gtk::Label::new(None);
        time.add_css_class("lock-time");
        let notes = gtk::Label::new(None);
        notes.add_css_class("lock-notes");
        top.append(&date);
        top.append(&time);
        top.append(&notes);
        overlay.add_overlay(&top);

        let bottom = gtk::Box::new(gtk::Orientation::Vertical, px(10));
        bottom.set_halign(gtk::Align::Center);
        bottom.set_valign(gtk::Align::End);
        bottom.set_margin_bottom(px(110));
        let avatar = gtk::Label::new(Some(&full.chars().next().unwrap_or('A').to_uppercase().to_string()));
        avatar.add_css_class("lock-avatar");
        avatar.set_size_request(px(72), px(72));
        avatar.set_halign(gtk::Align::Center);
        let name = gtk::Label::new(Some(&full));
        name.add_css_class("lock-user");
        let entry = gtk::PasswordEntry::new();
        entry.add_css_class("lock-entry");
        entry.set_size_request(px(260), -1);
        entry.set_show_peek_icon(true);
        entry.set_placeholder_text(Some("Enter password"));
        let msg = gtk::Label::new(None);
        msg.add_css_class("lock-msg");
        bottom.append(&avatar);
        bottom.append(&name);
        bottom.append(&entry);
        bottom.append(&msg);
        overlay.add_overlay(&bottom);
        win.set_child(Some(&overlay));

        let l = LockScreen(Rc::new(Inner { win, time, date, entry, msg, notes, user, locked: Cell::new(false), busy: Cell::new(false) }));
        let me = l.clone();
        l.0.entry.connect_activate(move |e| {
            let pw = e.text().to_string();
            me.try_password(&pw);
        });
        let me = l.clone();
        glib::timeout_add_seconds_local(1, move || {
            if me.0.locked.get() {
                me.tick();
            }
            glib::ControlFlow::Continue
        });
        l
    }

    fn tick(&self) {
        if let Ok(now) = glib::DateTime::now_local() {
            let h24 = config::settings().lock().unwrap().get_bool("clock24", false);
            if let Ok(s) = now.format(if h24 { "%H:%M" } else { "%-I:%M" }) {
                self.0.time.set_label(&s);
            }
            if let Ok(s) = now.format("%A, %-d %B") {
                self.0.date.set_label(&s);
            }
        }
    }

    pub fn locked(&self) -> bool {
        self.0.locked.get()
    }

    pub fn lock(&self, pending_notes: usize) {
        if self.0.locked.get() {
            return;
        }
        self.0.locked.set(true);
        self.0.entry.set_text("");
        self.0.msg.set_label("");
        self.0.notes.set_label(&match pending_notes {
            0 => String::new(),
            1 => "1 notification".to_string(),
            n => format!("{n} notifications"),
        });
        self.tick();
        self.0.win.present();
        self.0.entry.grab_focus();
    }

    pub fn try_password(&self, pw: &str) {
        if !self.0.locked.get() || self.0.busy.get() {
            return;
        }
        self.0.busy.set(true);
        self.0.msg.set_label("");
        let (user, pw) = (self.0.user.clone(), pw.to_string());
        let me = self.clone();
        bg(move || avyx_core::auth::check_password(&user, &pw), move |ok| {
            me.0.busy.set(false);
            if ok {
                me.0.locked.set(false);
                me.0.entry.set_text("");
                me.0.win.set_visible(false);
            } else {
                me.0.entry.set_text("");
                me.0.msg.set_label("Wrong password. Try again.");
                me.0.entry.grab_focus();
            }
        });
    }
}
