//! Lock Screen: the account password (also where there is none yet), when the screen locks by itself, and what the lock
//! screen shows. Everything here is read from, and written to, the real thing: the account's password through
//! `chpasswd`, the settings that the shell's lock screen and idle timer read.
use super::personal_pages::set_bool;
use super::{admin_pages, ui, Ctx};
use avyx_core::config::{self, settings, spawn};
use avyx_core::auth;
use avyx_ui::widgets::{bg, label};
use gtk::glib;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// The choices of "Lock after": minutes of inactivity (0 = never).
const AFTER: &[(i64, &str)] = &[(0, "Never"), (60, "1 minute"), (120, "2 minutes"), (300, "5 minutes"), (600, "10 minutes"), (900, "15 minutes"), (1800, "30 minutes")];

fn reload_shell() {
    spawn(&["avyx-ctl", "reload"]);
}

pub fn lock(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Lock Screen");
    let user = auth::current_user();
    let live = config::is_live();

    // ---- password
    p.append(&ui::head("Password"));
    let c = ui::card();
    c.append(&ui::value_row("Account", &user));
    let state = label("Checking…", "set-hint");
    state.set_xalign(1.0);
    let button = crate::button("Set…", "primary");
    let ctl = gtk::Box::new(gtk::Orientation::Horizontal, crate::px(10));
    ctl.append(&state);
    ctl.append(&button);
    c.append(&ui::row("Password", "Asked on the lock screen and for administrator actions.", Some(ctl.upcast_ref())));
    p.append(&c);
    // the result of setting the password (empty until there is one)
    let status = ui::status("", "set-hint");
    p.append(&status);
    let advice = ui::note("");
    advice.set_visible(false);
    p.append(&advice);

    // whether the account has a password is read from the system (a blank password is accepted only when there is none)
    let refresh: Rc<dyn Fn()> = {
        let (user, state, button, advice) = (user.clone(), state.clone(), button.clone(), advice.clone());
        Rc::new(move || {
            let (state, button, advice) = (state.clone(), button.clone(), advice.clone());
            let u = user.clone();
            bg(move || auth::check_password(&u, ""), move |none| {
                if none {
                    state.set_text("No password set");
                    button.set_label("Set…");
                    advice.set_text(if live {
                        "This account has no password, so the lock screen opens when anyone presses Return. A password set here lasts until the computer is shut down: this is the live session. Install AVYX OS to keep it."
                    } else {
                        "This account has no password, so the lock screen opens when anyone presses Return. Set one to keep other people out."
                    });
                    advice.set_visible(true);
                } else {
                    state.set_text("Set");
                    button.set_label("Change…");
                    advice.set_visible(live);
                    if live {
                        advice.set_text("This is the live session: the password lasts until the computer is shut down. Install AVYX OS to keep it.");
                    }
                }
            });
        })
    };
    (*refresh)();
    {
        let (ctx, user, status, refresh) = (ctx.clone(), user.clone(), status.clone(), refresh.clone());
        button.connect_clicked(move |_| admin_pages::change_password(&ctx, &user, &status, refresh.clone()));
    }

    // ---- locking
    p.append(&ui::head("Locking"));
    let c = ui::card();
    let lock_now = crate::button("Lock now", "");
    lock_now.connect_clicked(|_| {
        spawn(&["avyx-ctl", "lock"]);
    });
    c.append(&ui::row("Lock the screen", "Keyboard shortcut: Super+L. The lock screen keeps people away from your open windows; it does not encrypt the disk.", Some(lock_now.upcast_ref())));
    let cur = settings().lock().unwrap().get_i64("lock_after", 0);
    let idx = AFTER.iter().position(|(s, _)| *s == cur).unwrap_or(0) as u32;
    let names: Vec<&str> = AFTER.iter().map(|(_, n)| *n).collect();
    let d = ui::dropdown(&names, idx, |i| {
        if let Some((secs, _)) = AFTER.get(i as usize) {
            settings().lock().unwrap().set("lock_after", serde_json::json!(secs));
            reload_shell();
        }
    });
    c.append(&ui::row("Lock after", "Locks the screen when the computer has not been used for this long, and before it goes to sleep.", Some(d.upcast_ref())));
    if config::is_installed() && !live {
        let on = settings().lock().unwrap().get_bool("lock_at_start", true);
        c.append(&ui::switch_row("Lock at start", "An account that signs in by itself starts on the lock screen, so the password is asked at every start.", on, |v| set_bool("lock_at_start", v)));
    }
    p.append(&c);

    // ---- what the lock screen shows
    p.append(&ui::head("On the lock screen"));
    let c = ui::card();
    let notes_on = settings().lock().unwrap().get_bool("lock_notes", true);
    c.append(&ui::switch_row("Notification count", "Shows how many notifications are waiting under the clock. No notification text is ever shown on the lock screen.", notes_on, |v| set_bool("lock_notes", v)));
    let msg = gtk::Entry::new();
    msg.add_css_class("field");
    msg.set_width_chars(26);
    msg.set_max_length(80);
    msg.set_placeholder_text(Some("For example: owner and phone number"));
    msg.set_text(&settings().lock().unwrap().get_str("lock_message").unwrap_or_default());
    let gen = Rc::new(Cell::new(0u32));
    msg.connect_changed(move |e| {
        let n = gen.get() + 1;
        gen.set(n);
        let (text, g) = (e.text().to_string(), gen.clone());
        // saved when typing has paused
        glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            if g.get() == n {
                settings().lock().unwrap().set("lock_message", serde_json::json!(text.trim()));
                reload_shell();
            }
        });
    });
    c.append(&ui::row("Message", "A line shown under the clock, for example how to reach you if the computer is lost.", Some(msg.upcast_ref())));
    p.append(&c);
    p.upcast()
}
