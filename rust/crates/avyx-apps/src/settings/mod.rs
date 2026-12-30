//! AVYX Settings: one window, a sidebar and 20 pages. Every control on every page changes something real (a service,
//! a setting the shell reads, or a system file through sudo); nothing here is decoration.
use crate::{args, run};
use avyx_core::auth;
use avyx_core::config::px;
use avyx_ui::widgets::{bg, label};
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub mod admin_pages;
pub mod icon_pack;
pub mod lock_page;
pub mod net_pages;
pub mod personal_pages;
mod security_pages;
pub mod system_pages;
pub mod ui;

pub struct Ctx {
    pub win: gtk::ApplicationWindow,
    admin: RefCell<Option<(String, Instant)>>,
}

/// Sets `gtk-icon-theme-name` in the user's GTK 3 and GTK 4 settings, keeping every other line of those files.
pub(crate) fn write_gtk_icon_theme(name: &str) {
    for v in ["gtk-3.0", "gtk-4.0"] {
        let dir = avyx_core::config::home().join(".config").join(v);
        let file = dir.join("settings.ini");
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let mut lines: Vec<String> = old.lines().filter(|l| !l.trim_start().starts_with("gtk-icon-theme-name")).map(|l| l.to_string()).collect();
        match lines.iter().position(|l| l.trim() == "[Settings]") {
            Some(i) => lines.insert(i + 1, format!("gtk-icon-theme-name={name}")),
            None => {
                lines.insert(0, "[Settings]".to_string());
                lines.insert(1, format!("gtk-icon-theme-name={name}"));
            }
        }
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&file, lines.join("\n") + "\n");
    }
}

impl Ctx {
    /// A context for another application window that needs the administrator prompt (used by the Store).
    pub fn new(win: &gtk::ApplicationWindow) -> Rc<Ctx> {
        let ctx = Rc::new(Ctx { win: win.clone(), admin: RefCell::new(None) });
        let c = ctx.clone();
        win.connect_close_request(move |_| {
            c.forget_admin();
            glib::Propagation::Proceed
        });
        ctx
    }

    /// Runs `done` with an administrator password: from the short-lived cache, or after asking for it.
    pub fn with_admin(self: &Rc<Self>, why: &str, done: impl FnOnce(String) + 'static) {
        // where sudo asks for no password (the live session) there is nothing to ask
        if auth::sudo_passwordless() {
            done(String::new());
            return;
        }
        let cached = self.admin.borrow().as_ref().filter(|(_, t)| t.elapsed() < Duration::from_secs(300)).map(|(p, _)| p.clone());
        if let Some(p) = cached {
            done(p);
            return;
        }
        let dlg = gtk::Window::builder().transient_for(&self.win).modal(true).title("Administrator password").default_width(px(400)).resizable(false).build();
        dlg.add_css_class("avyx-app");
        dlg.add_css_class("dialog");
        let b = gtk::Box::new(gtk::Orientation::Vertical, px(12));
        b.set_margin_top(px(18));
        b.set_margin_bottom(px(18));
        b.set_margin_start(px(20));
        b.set_margin_end(px(20));
        b.append(&label("Enter your password", "dlg-title"));
        let w = label(why, "set-hint");
        w.set_wrap(true);
        b.append(&w);
        let pw = gtk::PasswordEntry::builder().show_peek_icon(true).build();
        pw.add_css_class("field");
        b.append(&pw);
        let err = label("", "set-bad");
        err.set_xalign(0.0);
        b.append(&err);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        row.set_halign(gtk::Align::End);
        let cancel = crate::button("Cancel", "");
        let ok = crate::button("Allow", "primary");
        row.append(&cancel);
        row.append(&ok);
        b.append(&row);
        dlg.set_child(Some(&b));
        let d = dlg.clone();
        cancel.connect_clicked(move |_| d.close());

        let done: Rc<RefCell<Option<Box<dyn FnOnce(String)>>>> = Rc::new(RefCell::new(Some(Box::new(done))));
        let ctx = self.clone();
        let (d, pw2, err2, done2) = (dlg.clone(), pw.clone(), err.clone(), done.clone());
        let submit = Rc::new(move || {
            let p = pw2.text().to_string();
            err2.set_text("Checking…");
            let (ctx, d, err3, done3, p2) = (ctx.clone(), d.clone(), err2.clone(), done2.clone(), p.clone());
            bg(
                move || auth::sudo_check(&p),
                move |r| match r {
                    Ok(()) => {
                        *ctx.admin.borrow_mut() = Some((p2.clone(), Instant::now()));
                        d.close();
                        if let Some(f) = done3.borrow_mut().take() {
                            f(p2);
                        }
                    }
                    Err(e) => err3.set_text(&e),
                },
            );
        });
        let s1 = submit.clone();
        ok.connect_clicked(move |_| (*s1)());
        let s2 = submit;
        pw.connect_activate(move |_| (*s2)());
        dlg.present();
        pw.grab_focus();
    }

    /// Runs a command as root (after asking for the password if needed) and reports the result on the UI thread.
    pub fn admin_run(self: &Rc<Self>, why: &str, argv: Vec<String>, done: impl Fn(Result<String, String>) + 'static) {
        self.admin_run_input(why, argv, String::new(), done);
    }

    /// Like `admin_run`; the command reads `input` on its standard input.
    pub fn admin_run_input(self: &Rc<Self>, why: &str, argv: Vec<String>, input: String, done: impl Fn(Result<String, String>) + 'static) {
        let done = Rc::new(done);
        self.with_admin(why, move |pw| {
            bg(
                move || {
                    let v: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
                    auth::sudo_run_input(&pw, &v, &input)
                },
                move |r| (*done)(r),
            );
        });
    }

    /// Forgets the cached administrator password (after it was changed).
    pub fn forget_admin(&self) {
        if let Some((mut p, _)) = self.admin.borrow_mut().take() {
            p.clear();
        }
    }
}

type Builder = fn(&Rc<Ctx>) -> gtk::Widget;

const PAGES: &[(&str, &str, Builder)] = &[
    ("wifi", "Wi-Fi & Network", net_pages::wifi as Builder),
    ("bluetooth", "Bluetooth", net_pages::bluetooth as Builder),
    ("display", "Display", system_pages::display as Builder),
    ("wallpaper", "Wallpaper & Appearance", personal_pages::wallpaper as Builder),
    ("liquid", "Liquid", personal_pages::liquid as Builder),
    ("personalization", "Personalization", personal_pages::personalization as Builder),
    ("sound", "Sound", system_pages::sound as Builder),
    ("keyboard", "Keyboard", system_pages::keyboard as Builder),
    ("mouse", "Mouse & Touchpad", system_pages::mouse as Builder),
    ("notifications", "Notifications", personal_pages::notifications as Builder),
    ("power", "Power & Battery", system_pages::power as Builder),
    ("apps", "Applications", personal_pages::applications as Builder),
    ("dock", "Dock & Menu Bar", personal_pages::dock as Builder),
    ("datetime", "Date & Time", admin_pages::datetime as Builder),
    ("language", "Language & Region", admin_pages::language as Builder),
    ("users", "Users & Accounts", admin_pages::users as Builder),
    ("lock", "Lock Screen", lock_page::lock as Builder),
    ("privacy", "Privacy & Security", admin_pages::privacy as Builder),
    ("firewall", "Firewall", security_pages::firewall as Builder),
    ("encryption", "Encryption", security_pages::encryption as Builder),
    ("about", "System Information", admin_pages::about as Builder),
];

/// The small coloured square in front of each page in the sidebar: a symbolic icon and its tint class.
fn chip_for(id: &str) -> (&'static str, &'static str) {
    match id {
        "wifi" => ("network-wireless-symbolic", "chip-blue"),
        "bluetooth" => ("bluetooth-symbolic", "chip-blue"),
        "display" => ("video-display-symbolic", "chip-blue"),
        "wallpaper" => ("preferences-desktop-wallpaper-symbolic", "chip-cyan"),
        "liquid" => ("weather-showers-symbolic", "chip-blue"),
        "personalization" => ("starred-symbolic", "chip-purple"),
        "sound" => ("audio-volume-high-symbolic", "chip-pink"),
        "keyboard" => ("input-keyboard-symbolic", "chip-gray"),
        "mouse" => ("input-mouse-symbolic", "chip-gray"),
        "notifications" => ("preferences-system-notifications-symbolic", "chip-red"),
        "power" => ("battery-full-symbolic", "chip-green"),
        "apps" => ("view-app-grid-symbolic", "chip-blue"),
        "dock" => ("view-grid-symbolic", "chip-gray"),
        "datetime" => ("preferences-system-time-symbolic", "chip-blue"),
        "language" => ("preferences-desktop-locale-symbolic", "chip-blue"),
        "users" => ("system-users-symbolic", "chip-blue"),
        "lock" => ("system-lock-screen-symbolic", "chip-blue"),
        "privacy" => ("preferences-system-privacy-symbolic", "chip-blue"),
        "firewall" => ("security-high-symbolic", "chip-red"),
        "encryption" => ("channel-secure-symbolic", "chip-gray"),
        _ => ("dialog-information-symbolic", "chip-gray"),
    }
}

pub fn main() -> glib::ExitCode {
    run("org.avyx.settings", "Settings", 1000, 680, |win| {
        let ctx = Rc::new(Ctx { win: win.clone(), admin: RefCell::new(None) });
        // forget the cached password when the window closes
        let c = ctx.clone();
        win.connect_close_request(move |_| {
            if let Some((mut p, _)) = c.admin.borrow_mut().take() {
                p.clear();
            }
            glib::Propagation::Proceed
        });

        let content = gtk::ScrolledWindow::new();
        content.set_hexpand(true);
        content.set_vexpand(true);
        let side = gtk::Box::new(gtk::Orientation::Vertical, px(2));
        side.add_css_class("files-side");
        side.add_css_class("settings-side");
        side.set_width_request(px(230));
        let buttons: Rc<RefCell<Vec<(String, gtk::Button)>>> = Rc::new(RefCell::new(Vec::new()));

        let show: Rc<dyn Fn(&str)> = {
            let (ctx, content, buttons) = (ctx.clone(), content.clone(), buttons.clone());
            Rc::new(move |id: &str| {
                for (bid, b) in buttons.borrow().iter() {
                    if bid == id {
                        b.add_css_class("sel");
                    } else {
                        b.remove_css_class("sel");
                    }
                }
                if let Some((_, _, build)) = PAGES.iter().find(|p| p.0 == id) {
                    content.set_child(Some(&build(&ctx)));
                    content.vadjustment().set_value(0.0);
                }
            })
        };

        for (i, (id, name, _)) in PAGES.iter().enumerate() {
            if i == 0 {
                side.append(&label("NETWORK", "side-head"));
            } else if i == 2 {
                side.append(&label("DEVICES & LOOK", "side-head"));
            } else if i == 10 {
                side.append(&label("SYSTEM", "side-head"));
            }
            let b = gtk::Button::new();
            b.add_css_class("side");
            let row = gtk::Box::new(gtk::Orientation::Horizontal, px(9));
            row.set_halign(gtk::Align::Fill);
            row.set_hexpand(true);
            let (glyph, tint) = chip_for(id);
            let chip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            chip.add_css_class("side-chip");
            chip.add_css_class(tint);
            chip.set_halign(gtk::Align::Center);
            chip.set_valign(gtk::Align::Center);
            let g = avyx_ui::widgets::icon(glyph, px(14));
            g.set_halign(gtk::Align::Center);
            g.set_hexpand(false);
            chip.set_hexpand(false);
            chip.append(&g);
            row.append(&chip);
            let l = gtk::Label::new(Some(name));
            l.set_xalign(0.0);
            l.set_hexpand(true);
            l.set_halign(gtk::Align::Fill);
            row.append(&l);
            b.set_child(Some(&row));
            let (show, id2) = (show.clone(), id.to_string());
            b.connect_clicked(move |_| (*show)(&id2));
            side.append(&b);
            buttons.borrow_mut().push((id.to_string(), b));
        }
        let side_scroll = gtk::ScrolledWindow::new();
        // the sidebar keeps its own width; the page gets the rest (an expanding child would otherwise split the width in two)
        side.set_hexpand(false);
        side_scroll.set_hexpand(false);
        side_scroll.set_child(Some(&side));
        side_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
        side_scroll.add_css_class("files-side");

        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.append(&side_scroll);
        root.append(&content);

        let start = args().first().cloned().filter(|a| PAGES.iter().any(|p| p.0 == a.as_str())).unwrap_or_else(|| "wifi".to_string());
        (*show)(&start);
        // the menu bar at the top of the screen lists the pages (Go menu) and calls these actions
        for (id, _, _) in PAGES {
            let (show, id) = (show.clone(), id.to_string());
            crate::add_action(win, &format!("go-{id}"), move || (*show)(&id));
        }
        root.upcast()
    })
}
