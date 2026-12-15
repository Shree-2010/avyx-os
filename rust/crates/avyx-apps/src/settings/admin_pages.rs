//! Date & Time, Language & Region, Users & Accounts, Privacy & Security and System Information pages.
//! Everything shown here is read from the running system when the page opens; nothing is a fixed text pretending to be a measurement.
use super::personal_pages::set_bool;
use super::{ui, Ctx};
use avyx_core::config::{self, settings, spawn, VERSION};
use avyx_core::{auth, sys};
use avyx_ui::widgets::{bg, label};
use gtk::glib;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

fn timedatectl(prop: &str) -> String {
    sys::run(&["timedatectl", "show", "-p", prop, "--value"]).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn stamp() -> String {
    glib::DateTime::now_local().ok().and_then(|d| d.format("%A %e %B %Y, %H:%M:%S").ok()).map(|s| s.to_string()).unwrap_or_default()
}

/// A modal window with read-only monospace text (used for the security report).
fn show_text(win: &gtk::ApplicationWindow, title: &str, text: &str) {
    let w = gtk::Window::builder().transient_for(win).modal(true).title(title).default_width(crate::px(720)).default_height(crate::px(520)).build();
    w.add_css_class("avyx-app");
    w.add_css_class("dialog");
    let tv = gtk::TextView::new();
    tv.set_editable(false);
    tv.set_cursor_visible(false);
    tv.set_monospace(true);
    tv.set_wrap_mode(gtk::WrapMode::WordChar);
    tv.set_left_margin(crate::px(14));
    tv.set_right_margin(crate::px(14));
    tv.set_top_margin(crate::px(12));
    tv.buffer().set_text(text);
    let sc = gtk::ScrolledWindow::new();
    sc.set_child(Some(&tv));
    sc.set_vexpand(true);
    let close = crate::button("Close", "primary");
    close.set_halign(gtk::Align::End);
    close.set_margin_top(crate::px(8));
    close.set_margin_bottom(crate::px(12));
    close.set_margin_end(crate::px(14));
    let w2 = w.clone();
    close.connect_clicked(move |_| w2.close());
    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
    b.append(&sc);
    b.append(&close);
    w.set_child(Some(&b));
    w.present();
}

// ------------------------------------------------------------------------------------------------ Date & Time

fn zone_display(region: &str, zone: &str) -> String {
    match zone.strip_prefix(region).and_then(|r| r.strip_prefix('/')) {
        Some(rest) => rest.replace('_', " "),
        None => zone.to_string(),
    }
}

pub fn datetime(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Date & Time");
    p.append(&ui::head("Now"));
    let c = ui::card();
    let now = label(&stamp(), "set-hint");
    now.set_xalign(1.0);
    let weak = now.downgrade();
    glib::timeout_add_seconds_local(1, move || match weak.upgrade() {
        Some(l) => {
            l.set_text(&stamp());
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    });
    c.append(&ui::row("Date and time", "", Some(now.upcast_ref())));
    let h24 = settings().lock().unwrap().get_bool("clock24", false);
    c.append(&ui::switch_row("24-hour clock", "In the top bar and on the lock screen.", h24, |v| set_bool("clock24", v)));
    p.append(&c);

    // ---- time zone: region first, then place
    p.append(&ui::head("Time zone"));
    let c = ui::card();
    let zones: Vec<String> = sys::run(&["timedatectl", "list-timezones"]).map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()).unwrap_or_default();
    let cur = timedatectl("Timezone");
    if zones.is_empty() {
        c.append(&ui::value_row("Time zone", if cur.is_empty() { "not available on this system" } else { &cur }));
    } else {
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        for z in &zones {
            let region = z.split_once('/').map(|(r, _)| r.to_string()).unwrap_or_else(|| "Other".to_string());
            match groups.iter_mut().find(|g| g.0 == region) {
                Some(g) => g.1.push(z.clone()),
                None => groups.push((region, vec![z.clone()])),
            }
        }
        let gi = groups.iter().position(|g| g.1.contains(&cur)).unwrap_or(0);
        let zi = groups.get(gi).and_then(|g| g.1.iter().position(|z| *z == cur)).unwrap_or(0);
        let groups = Rc::new(groups);
        let names_of = |gi: usize| -> Vec<String> { groups.get(gi).map(|(r, zs)| zs.iter().map(|z| zone_display(r, z)).collect()).unwrap_or_default() };
        let first = names_of(gi);
        let first_refs: Vec<&str> = first.iter().map(|s| s.as_str()).collect();
        let city = ui::dropdown(&first_refs, zi as u32, |_| {});
        let region_names: Vec<&str> = groups.iter().map(|g| g.0.as_str()).collect();
        let region = {
            let (g, city) = (groups.clone(), city.clone());
            ui::dropdown(&region_names, gi as u32, move |i| {
                if let Some((r, zs)) = g.get(i as usize) {
                    let n: Vec<String> = zs.iter().map(|z| zone_display(r, z)).collect();
                    let refs: Vec<&str> = n.iter().map(|s| s.as_str()).collect();
                    city.set_model(Some(&gtk::StringList::new(&refs)));
                }
            })
        };
        let status = ui::status("", "set-hint");
        let apply = crate::button("Apply", "primary");
        {
            let (g, region, city, ctx, status) = (groups.clone(), region.clone(), city.clone(), ctx.clone(), status.clone());
            apply.connect_clicked(move |_| {
                let Some((_, zs)) = g.get(region.selected() as usize) else { return };
                let Some(z) = zs.get(city.selected() as usize).cloned() else { return };
                let st = status.clone();
                let ok = format!("Time zone set to {z}");
                ctx.admin_run("Changing the time zone needs your password.", vec!["timedatectl".into(), "set-timezone".into(), z], move |r| ui::report(&st, r, &ok));
            });
        }
        let ctl = gtk::Box::new(gtk::Orientation::Horizontal, crate::px(8));
        ctl.append(&region);
        ctl.append(&city);
        ctl.append(&apply);
        c.append(&ui::row("Time zone", &format!("Now: {cur}"), Some(ctl.upcast_ref())));
        c.append(&ui::row("", "", Some(status.upcast_ref())));
    }
    p.append(&c);

    // ---- automatic time
    p.append(&ui::head("Automatic time"));
    let c = ui::card();
    if timedatectl("CanNTP") == "yes" {
        let on = timedatectl("NTP") == "yes";
        let state = Rc::new(Cell::new(on));
        let val = label(if on { "On" } else { "Off" }, "set-hint");
        let btn = crate::button(if on { "Turn off" } else { "Turn on" }, "");
        let status = ui::status("", "set-hint");
        {
            let (ctx, state, val, btn2, status) = (ctx.clone(), state.clone(), val.clone(), btn.clone(), status.clone());
            btn.connect_clicked(move |_| {
                let want = !state.get();
                let (state, val, btn3, status) = (state.clone(), val.clone(), btn2.clone(), status.clone());
                ctx.admin_run(
                    "Changing automatic time needs your password.",
                    vec!["timedatectl".into(), "set-ntp".into(), if want { "true" } else { "false" }.into()],
                    move |r| {
                        if r.is_ok() {
                            state.set(want);
                            val.set_text(if want { "On" } else { "Off" });
                            btn3.set_label(if want { "Turn off" } else { "Turn on" });
                        }
                        ui::report(&status, r, if want { "The clock is set from the network" } else { "The clock is no longer set from the network" });
                    },
                );
            });
        }
        let ctl = gtk::Box::new(gtk::Orientation::Horizontal, crate::px(10));
        ctl.append(&val);
        ctl.append(&btn);
        c.append(&ui::row("Set the clock from the network", "Uses the network time service (NTP) when the computer is online.", Some(ctl.upcast_ref())));
        c.append(&ui::row("", "", Some(status.upcast_ref())));
    } else {
        c.append(&ui::value_row("Set the clock from the network", "not available (no time service installed)"));
    }
    p.append(&c);
    p.upcast()
}

// ------------------------------------------------------------------------------------------------ Language & Region

fn language_name(locale: &str) -> String {
    let code = locale.split(['_', '.', '@']).next().unwrap_or("");
    let name = match code {
        "en" => "English",
        "hi" => "Hindi",
        "ta" => "Tamil",
        "te" => "Telugu",
        "bn" => "Bengali",
        "mr" => "Marathi",
        "gu" => "Gujarati",
        "de" => "German",
        "fr" => "French",
        "es" => "Spanish",
        "pt" => "Portuguese",
        "it" => "Italian",
        "nl" => "Dutch",
        "ru" => "Russian",
        "ja" => "Japanese",
        "zh" => "Chinese",
        "ko" => "Korean",
        "ar" => "Arabic",
        _ => "",
    };
    if name.is_empty() {
        locale.to_string()
    } else {
        format!("{name}  ({locale})")
    }
}

pub fn language(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Language & Region");
    let configured = sys::run(&["localectl", "status"])
        .and_then(|t| t.lines().find_map(|l| l.split_once("LANG=").map(|(_, v)| v.split_whitespace().next().unwrap_or("").to_string())))
        .unwrap_or_default();
    let session = std::env::var("LANG").unwrap_or_default();
    p.append(&ui::head("Language"));
    let c = ui::card();
    c.append(&ui::value_row("This session", if session.is_empty() { "not set" } else { &session }));
    let mut locales: Vec<String> = sys::run(&["locale", "-a"])
        .map(|t| t.lines().map(|l| l.trim().to_string()).filter(|l| (l.to_lowercase().contains("utf8") || l.to_lowercase().contains("utf-8")) && !l.starts_with("C.") && !l.starts_with("POSIX")).collect())
        .unwrap_or_default();
    locales.sort();
    locales.dedup();
    if locales.is_empty() {
        c.append(&ui::value_row("Installed languages", "only the basic (C) locale is installed"));
    } else {
        let names: Vec<String> = locales.iter().map(|l| language_name(l)).collect();
        let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        let norm = |s: &str| s.to_lowercase().replace("utf-8", "utf8");
        let idx = locales.iter().position(|l| norm(l) == norm(&configured)).unwrap_or(0) as u32;
        let d = ui::dropdown(&refs, idx, |_| {});
        let status = ui::status("", "set-hint");
        let apply = crate::button("Apply", "primary");
        {
            let (ctx, d, locales, status) = (ctx.clone(), d.clone(), locales.clone(), status.clone());
            apply.connect_clicked(move |_| {
                let Some(l) = locales.get(d.selected() as usize).cloned() else { return };
                let st = status.clone();
                let ok = format!("Language set to {l}. It applies from the next sign-in.");
                ctx.admin_run("Changing the system language needs your password.", vec!["localectl".into(), "set-locale".into(), format!("LANG={l}")], move |r| ui::report(&st, r, &ok));
            });
        }
        let ctl = gtk::Box::new(gtk::Orientation::Horizontal, crate::px(8));
        ctl.append(&d);
        ctl.append(&apply);
        c.append(&ui::row("System language", "Only languages installed on this computer are listed.", Some(ctl.upcast_ref())));
        c.append(&ui::row("", "", Some(status.upcast_ref())));
    }
    p.append(&c);
    p.append(&ui::note("The AVYX apps are written in English in this version. The language changes the date and number formats and the language of programs that include translations."));
    p.append(&ui::head("Region"));
    let c = ui::card();
    c.append(&ui::value_row("Time zone", &timedatectl("Timezone")));
    p.append(&c);
    p.append(&ui::note("Change the time zone under Date & Time and the keyboard layout under Keyboard."));
    p.upcast()
}

// ------------------------------------------------------------------------------------------------ Users & Accounts

const AUTOLOGIN_DIR: &str = "/etc/systemd/system/getty@tty1.service.d";
const AUTOLOGIN_FILE: &str = "/etc/systemd/system/getty@tty1.service.d/autologin.conf";

fn valid_user(u: &str) -> bool {
    !u.is_empty() && u.len() <= 32 && u.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Asks for the new password twice and sets it for `user` (the administrator prompt comes first where sudo wants one; in
/// the live session, where there is no password yet, nothing is asked first). `done` runs after it was changed.
pub fn change_password(ctx: &Rc<Ctx>, user: &str, status: &gtk::Label, done: Rc<dyn Fn()>) {
    let (ctx2, user2, status2) = (ctx.clone(), user.to_string(), status.clone());
    ctx.with_admin("Enter your current password to change it.", move |_cur| {
        let (ctx3, user3, status3, done3) = (ctx2.clone(), user2.clone(), status2.clone(), done.clone());
        ui::ask(&ctx2.win, "New password", "Use at least 8 characters.", true, "Next", move |first| {
            let (ctx4, user4, status4, first2, done4) = (ctx3.clone(), user3.clone(), status3.clone(), first.clone(), done3.clone());
            ui::ask(&ctx3.win, "Confirm new password", "Type the new password again.", true, "Set password", move |second| {
                if first2 != second {
                    ui::report(&status4, Err("The two passwords are not the same".into()), "");
                    return;
                }
                if first2.chars().count() < 8 || first2.contains(['\n', '\0']) {
                    ui::report(&status4, Err("Use at least 8 characters".into()), "");
                    return;
                }
                let (ctx5, st, done5) = (ctx4.clone(), status4.clone(), done4.clone());
                ctx4.admin_run_input("Changing the password needs your password.", vec!["chpasswd".into()], format!("{}:{}\n", user4, first2), move |r| {
                    let ok = r.is_ok();
                    if ok {
                        ctx5.forget_admin();
                    }
                    ui::report(&st, r, "Password set");
                    if ok {
                        (*done5)();
                    }
                });
            });
        });
    });
}

pub fn users(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Users & Accounts");
    let user = auth::current_user();
    let live = config::is_live();
    let groups = sys::run(&["id", "-nG"]).unwrap_or_default();
    let admin = groups.split_whitespace().any(|g| g == "sudo");

    p.append(&ui::head("Your account"));
    let c = ui::card();
    c.append(&ui::value_row("Account name", &user));
    c.append(&ui::value_row("Account type", if admin { "Administrator" } else { "Standard" }));
    let name_val = label(&auth::full_name(&user), "set-hint");
    name_val.set_xalign(1.0);
    let change_name = crate::button("Change…", "");
    let ctl = gtk::Box::new(gtk::Orientation::Horizontal, crate::px(10));
    ctl.append(&name_val);
    ctl.append(&change_name);
    c.append(&ui::row("Full name", "", Some(ctl.upcast_ref())));
    let status = ui::status("", "set-hint");
    {
        let (ctx, user, name_val, status) = (ctx.clone(), user.clone(), name_val.clone(), status.clone());
        change_name.connect_clicked(move |_| {
            let (ctx2, user2, name_val2, status2) = (ctx.clone(), user.clone(), name_val.clone(), status.clone());
            ui::ask(&ctx.win, "Full name", "The name shown on the lock screen and in the Users list.", false, "Save", move |n| {
                let n = n.trim().to_string();
                if n.is_empty() || n.len() > 60 || n.contains([':', ',', '\n']) {
                    ui::report(&status2, Err("Use 1 to 60 characters, without commas or colons".into()), "");
                    return;
                }
                let (nv, st, n2) = (name_val2.clone(), status2.clone(), n.clone());
                ctx2.admin_run("Changing the name needs your password.", vec!["usermod".into(), "-c".into(), n.clone(), user2.clone()], move |r| {
                    if r.is_ok() {
                        nv.set_text(&n2);
                    }
                    ui::report(&st, r, "Name changed");
                });
            });
        });
    }

    // password: the administrator prompt checks the current password, then the new one is asked twice
    let change_pw = crate::button("Change…", "");
    {
        let (ctx, user, status) = (ctx.clone(), user.clone(), status.clone());
        change_pw.connect_clicked(move |_| change_password(&ctx, &user, &status, Rc::new(|| {})));
    }
    c.append(&ui::row("Password", "", Some(change_pw.upcast_ref())));
    c.append(&ui::row("", "", Some(status.upcast_ref())));
    p.append(&c);

    p.append(&ui::head("Signing in"));
    let c = ui::card();
    if live {
        c.append(&ui::value_row("Automatic sign-in", "always on in the live session"));
        p.append(&c);
        p.append(&ui::note("This is the live session. The account, its password and every change disappear when the computer is shut down. Install AVYX OS to keep them."));
    } else if !valid_user(&user) {
        c.append(&ui::value_row("Automatic sign-in", "not available for this account name"));
        p.append(&c);
    } else {
        let on = std::path::Path::new(AUTOLOGIN_FILE).exists();
        let state = Rc::new(Cell::new(on));
        let val = label(if on { "On" } else { "Off" }, "set-hint");
        let btn = crate::button(if on { "Turn off" } else { "Turn on" }, "");
        let st = ui::status("", "set-hint");
        {
            let (ctx, state, val, btn2, st, user) = (ctx.clone(), state.clone(), val.clone(), btn.clone(), st.clone(), user.clone());
            btn.connect_clicked(move |_| {
                let want = !state.get();
                let (state, val, btn3, st) = (state.clone(), val.clone(), btn2.clone(), st.clone());
                let done = move |r: Result<String, String>| {
                    if r.is_ok() {
                        state.set(want);
                        val.set_text(if want { "On" } else { "Off" });
                        btn3.set_label(if want { "Turn off" } else { "Turn on" });
                    }
                    ui::report(&st, r, if want { "Automatic sign-in is on from the next restart" } else { "Automatic sign-in is off from the next restart" });
                };
                if want {
                    let conf = format!("[Service]\nExecStart=\nExecStart=-/sbin/agetty -o '-f -p -- \\\\u' --noclear --autologin {user} %I $TERM\nType=idle\n");
                    ctx.admin_run_input(
                        "Turning on automatic sign-in needs your password.",
                        vec!["sh".into(), "-c".into(), "mkdir -p \"$1\" && cat > \"$2\"".into(), "sh".into(), AUTOLOGIN_DIR.into(), AUTOLOGIN_FILE.into()],
                        conf,
                        done,
                    );
                } else {
                    ctx.admin_run("Turning off automatic sign-in needs your password.", vec!["rm".into(), "-f".into(), AUTOLOGIN_FILE.into()], done);
                }
            });
        }
        let ctl = gtk::Box::new(gtk::Orientation::Horizontal, crate::px(10));
        ctl.append(&val);
        ctl.append(&btn);
        c.append(&ui::row("Sign in automatically", "Anyone who starts the computer gets this account without typing a password. The lock screen still asks for it.", Some(ctl.upcast_ref())));
        c.append(&ui::row("", "", Some(st.upcast_ref())));
        p.append(&c);
    }
    p.upcast()
}

// ------------------------------------------------------------------------------------------------ Privacy & Security

fn gather_security() -> Vec<(String, String, bool)> {
    let mut v: Vec<(String, String, bool)> = Vec::new();
    let active = |unit: &str| sys::run(&["systemctl", "is-active", unit]).map(|s| s.trim() == "active").unwrap_or(false);
    let fw = active("nftables");
    v.push(("Firewall".into(), if fw { "On — incoming connections are blocked unless they answer your own".into() } else { "Not running".into() }, fw));
    let aa = sys::read_trim("/sys/module/apparmor/parameters/enabled").map(|s| s == "Y").unwrap_or(false);
    v.push(("Application confinement (AppArmor)".into(), if aa { "On".into() } else { "Off".into() }, aa));
    let lock = sys::read_trim("/sys/kernel/security/lockdown").unwrap_or_default();
    let mode = lock.split('[').nth(1).and_then(|s| s.split(']').next()).unwrap_or("unavailable").to_string();
    let lok = mode != "none" && mode != "unavailable";
    v.push(("Kernel lockdown".into(), mode, lok));
    // Secure Boot: the fifth byte of the firmware variable
    let sb = std::fs::read_dir("/sys/firmware/efi/efivars").ok().and_then(|rd| rd.flatten().find(|e| e.file_name().to_string_lossy().starts_with("SecureBoot-"))).and_then(|e| std::fs::read(e.path()).ok()).and_then(|b| b.get(4).copied());
    let (sbt, sbok) = match sb {
        Some(1) => ("On", true),
        Some(_) => ("Off", false),
        None => ("Not available (the computer starts in BIOS mode)", false),
    };
    v.push(("Secure Boot".into(), sbt.into(), sbok));
    let upd = sys::run(&["systemctl", "is-enabled", "avyx-update.timer"]).map(|s| s.trim() == "enabled").unwrap_or(false);
    v.push(("Daily security updates".into(), if upd { "On".into() } else { "Off".into() }, upd));
    let crypt = sys::run(&["lsblk", "-rno", "TYPE"]).map(|s| s.lines().any(|l| l.trim() == "crypt")).unwrap_or(false);
    v.push(("Disk encryption".into(), if crypt { "On".into() } else { "Not set up on this system".into() }, crypt));
    if let Some(t) = sys::run(&["ss", "-H", "-lntu"]) {
        let n = t.lines().filter(|l| !l.trim().is_empty()).count();
        v.push(("Programs waiting for connections".into(), if n == 0 { "None".into() } else { format!("{n} listening sockets") }, n == 0));
    }
    v
}

pub fn privacy(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Privacy & Security");
    p.append(&ui::head("Screen"));
    let c = ui::card();
    let lock = crate::button("Lock now", "");
    lock.connect_clicked(|_| {
        spawn(&["avyx-ctl", "lock"]);
    });
    c.append(&ui::row("Lock the screen", "Keyboard shortcut: Super+L. The lock screen keeps people away from your open windows; it does not encrypt the disk.", Some(lock.upcast_ref())));
    p.append(&c);

    p.append(&ui::head("This computer, measured now"));
    let holder = ui::card();
    holder.append(&ui::note("Checking…"));
    p.append(&holder);
    bg(gather_security, move |rows| {
        while let Some(c) = holder.first_child() {
            holder.remove(&c);
        }
        for (name, value, good) in rows {
            let l = label(&value, if good { "set-ok" } else { "set-warn" });
            l.set_xalign(1.0);
            l.set_wrap(true);
            holder.append(&ui::row(&name, "", Some(l.upcast_ref())));
        }
    });

    p.append(&ui::head("Security check"));
    let c = ui::card();
    let run = crate::button("Run security check", "");
    let ctx2 = ctx.clone();
    run.connect_clicked({
        let run = run.clone();
        move |b| {
            b.set_sensitive(false);
            b.set_label("Checking…");
            let (ctx3, run2) = (ctx2.clone(), run.clone());
            bg(
                || sys::run_err(&["avyx-audit"], 90),
                move |r| {
                    run2.set_sensitive(true);
                    run2.set_label("Run security check");
                    match r {
                        Ok(t) => show_text(&ctx3.win, "Security check", &t),
                        Err(e) => show_text(&ctx3.win, "Security check", &format!("The check could not run:\n{e}")),
                    }
                },
            );
        }
    });
    c.append(&ui::row("Check this computer", "Reads the kernel settings, firewall, file permissions and services and lists what is and is not in place.", Some(run.upcast_ref())));
    p.append(&c);
    p.append(&ui::note("AVYX OS is hardened, but no computer is unhackable: keep the system updated, use a strong password and do not run software you do not trust."));
    p.upcast()
}

// ------------------------------------------------------------------------------------------------ System Information

fn gpu_name() -> String {
    let Some(t) = sys::run(&["lspci", "-mm"]) else { return "unknown".into() };
    let names: Vec<String> = t
        .lines()
        .filter(|l| l.contains("VGA") || l.contains("3D controller") || l.contains("Display controller"))
        .map(|l| {
            let q: Vec<&str> = l.split('"').collect();
            match (q.get(3), q.get(5)) {
                (Some(v), Some(d)) => format!("{v} {d}"),
                _ => l.to_string(),
            }
        })
        .collect();
    if names.is_empty() {
        "none detected".into()
    } else {
        names.join(", ")
    }
}

fn root_disk() -> String {
    sys::run(&["df", "-h", "--output=size,used,avail", "/"])
        .and_then(|t| t.lines().nth(1).map(|l| l.split_whitespace().map(|s| s.to_string()).collect::<Vec<_>>()))
        .filter(|f| f.len() == 3)
        .map(|f| format!("{} total, {} used, {} free", f[0], f[1], f[2]))
        .unwrap_or_else(|| "unknown".into())
}

fn uptime_text(s: u64) -> String {
    let (d, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    if d > 0 {
        format!("{d} d {h} h {m} min")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
}

pub fn about(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("System Information");
    p.append(&ui::head("AVYX OS"));
    let c = ui::card();
    c.append(&ui::value_row("Name", "AVYX OS — BUILD BEYOND LIMITS"));
    c.append(&ui::value_row("Version", VERSION));
    let deb = sys::read_trim("/etc/debian_version").unwrap_or_default();
    c.append(&ui::value_row("Built on", &format!("Debian GNU/Linux {deb}")));
    c.append(&ui::value_row("Kernel", &format!("Linux {}", sys::kernel())));
    c.append(&ui::value_row("Session", if config::is_live() { "Live session — nothing is saved when you shut down" } else { "Installed system" }));
    p.append(&c);

    p.append(&ui::head("This computer"));
    let c = ui::card();
    let host_val = label(&sys::hostname(), "set-hint");
    host_val.set_xalign(1.0);
    let rename = crate::button("Rename…", "");
    let status = ui::status("", "set-hint");
    {
        let (ctx, host_val, status) = (ctx.clone(), host_val.clone(), status.clone());
        rename.connect_clicked(move |_| {
            let (ctx2, hv, st) = (ctx.clone(), host_val.clone(), status.clone());
            ui::ask(&ctx.win, "Computer name", "Letters, digits and hyphens, up to 63 characters.", false, "Rename", move |n| {
                let n = n.trim().to_lowercase();
                let ok = !n.is_empty() && n.len() <= 63 && !n.starts_with('-') && !n.ends_with('-') && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
                if !ok {
                    ui::report(&st, Err("Use letters, digits and hyphens only".into()), "");
                    return;
                }
                let (hv2, st2, n2) = (hv.clone(), st.clone(), n.clone());
                ctx2.admin_run("Renaming the computer needs your password.", vec!["hostnamectl".into(), "set-hostname".into(), n], move |r| {
                    if r.is_ok() {
                        hv2.set_text(&n2);
                    }
                    ui::report(&st2, r, "Renamed. Programs that are already open keep the old name until they restart.");
                });
            });
        });
    }
    let ctl = gtk::Box::new(gtk::Orientation::Horizontal, crate::px(10));
    ctl.append(&host_val);
    ctl.append(&rename);
    c.append(&ui::row("Computer name", "", Some(ctl.upcast_ref())));
    c.append(&ui::row("", "", Some(status.upcast_ref())));
    c.append(&ui::value_row("Processor", &format!("{} ({} threads)", sys::cpu_model(), sys::cpu_count())));
    let (total, avail) = sys::memory_mb();
    c.append(&ui::value_row("Memory", &format!("{total} MiB, {avail} MiB available")));
    c.append(&ui::value_row("Graphics", &gpu_name()));
    c.append(&ui::value_row("System disk", &root_disk()));
    c.append(&ui::value_row("Start-up mode", if std::path::Path::new("/sys/firmware/efi").exists() { "UEFI" } else { "BIOS (legacy)" }));
    c.append(&ui::value_row("Running for", &uptime_text(sys::uptime_secs())));
    p.append(&c);

    p.append(&ui::head("Licences"));
    let c = ui::card();
    let open = crate::button("Open", "");
    open.connect_clicked(|_| {
        spawn(&["avyx-ctl", "path:/usr/share/doc"]);
    });
    c.append(&ui::row("Licences of the installed software", "Each package keeps its licence in /usr/share/doc/<package>/copyright.", Some(open.upcast_ref())));
    p.append(&c);
    p.append(&ui::note("The AVYX programs are free software written in Rust; their source code is at https://github.com/Shree-2010/avyx-os. The source code of the Debian packages in this system is available from Debian."));
    p.upcast()
}
