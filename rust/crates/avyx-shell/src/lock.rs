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
    /// wrong passwords since the last successful unlock; from the third one the next try is delayed
    fails: Cell<u32>,
    wait_until: Cell<Option<std::time::Instant>>,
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
        bottom.add_css_class("lock-panel");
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

        let l = LockScreen(Rc::new(Inner { win, time, date, entry, msg, notes, user, locked: Cell::new(false), busy: Cell::new(false), fails: Cell::new(0), wait_until: Cell::new(None) }));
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
        // what the person chose to show (Settings → Lock Screen): a line of their own and the number of notifications
        let (message, show_count) = {
            let st = config::settings().lock().unwrap();
            (st.get_str("lock_message").unwrap_or_default().trim().to_string(), st.get_bool("lock_notes", true))
        };
        let count = match (show_count, pending_notes) {
            (false, _) | (_, 0) => String::new(),
            (true, 1) => "1 notification".to_string(),
            (true, n) => format!("{n} notifications"),
        };
        self.0.notes.set_label(&[message, count].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("\n"));
        self.0.entry.set_placeholder_text(Some("Enter password"));
        self.tick();
        self.0.win.present();
        self.0.entry.grab_focus();
        // an account without a password opens on Return: say so, and where to set one
        let (user, me) = (self.0.user.clone(), self.clone());
        bg(move || avyx_core::auth::check_password(&user, ""), move |none| {
            if none && me.0.locked.get() {
                me.0.entry.set_placeholder_text(Some("Press Return to unlock"));
                if me.0.msg.label().is_empty() {
                    me.0.msg.set_label("No password is set. Set one in Settings \u{2192} Lock Screen.");
                }
            }
        });
    }

    pub fn try_password(&self, pw: &str) {
        if !self.0.locked.get() || self.0.busy.get() || self.0.wait_until.get().map(|t| t > std::time::Instant::now()).unwrap_or(false) {
            return;
        }
        self.0.busy.set(true);
        self.0.msg.set_label("");
        let (user, pw) = (self.0.user.clone(), pw.to_string());
        let me = self.clone();
        bg(move || avyx_core::auth::check_password(&user, &pw), move |ok| {
            me.0.busy.set(false);
            if ok {
                me.0.fails.set(0);
                me.0.locked.set(false);
                me.0.entry.set_text("");
                me.0.win.set_visible(false);
            } else {
                me.0.entry.set_text("");
                let fails = me.0.fails.get() + 1;
                me.0.fails.set(fails);
                if fails >= 3 {
                    // 5, 10, 20, 40, then 60 seconds between tries: guessing a password gets slow
                    let secs = (5u64 << (fails - 3).min(4)).min(60);
                    me.0.wait_until.set(Some(std::time::Instant::now() + std::time::Duration::from_secs(secs)));
                    me.0.entry.set_sensitive(false);
                    me.countdown();
                } else {
                    me.0.msg.set_label("Wrong password. Try again.");
                    me.0.entry.grab_focus();
                }
            }
        });
    }

    /// Shows the remaining waiting time and re-enables the password field when it is over.
    fn countdown(&self) {
        let me = self.clone();
        let show = move || -> bool {
            let left = me.0.wait_until.get().map(|t| t.saturating_duration_since(std::time::Instant::now()).as_secs() + 1).unwrap_or(0);
            let over = me.0.wait_until.get().map(|t| t <= std::time::Instant::now()).unwrap_or(true);
            if over {
                me.0.wait_until.set(None);
                me.0.entry.set_sensitive(true);
                me.0.msg.set_label("");
                me.0.entry.grab_focus();
                false
            } else {
                me.0.msg.set_label(&format!("Wrong password. Too many tries: wait {left} s."));
                true
            }
        };
        if show() {
            glib::timeout_add_seconds_local(1, move || if show() { glib::ControlFlow::Continue } else { glib::ControlFlow::Break });
        }
    }
}
