//! One independent glass panel per top-bar icon. Every panel shows the real state of its service.
use avyx_core::{audio, bluetooth, net, power};
use avyx_core::config::px;
use avyx_ui::gtk::{self, glib, prelude::*};
use avyx_ui::widgets::{bg, icon, label};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

pub struct Panel {
    pub pop: gtk::Popover,
    pub refresh: Rc<dyn Fn()>,
}

#[derive(Default)]
pub struct Panels {
    map: RefCell<HashMap<&'static str, Panel>>,
}

impl Panels {
    pub fn new() -> Self {
        Panels::default()
    }

    pub fn register(&self, name: &'static str, p: Panel) {
        self.map.borrow_mut().insert(name, p);
    }

    pub fn toggle(&self, name: &str) {
        let map = self.map.borrow();
        for (k, p) in map.iter() {
            if *k != name && p.pop.is_visible() {
                p.pop.popdown();
            }
        }
        if let Some(p) = map.get(name) {
            if p.pop.is_visible() {
                p.pop.popdown();
            } else {
                (p.refresh)();
                p.pop.popup();
            }
        }
    }

    pub fn close(&self) {
        for p in self.map.borrow().values() {
            if p.pop.is_visible() {
                p.pop.popdown();
            }
        }
    }
}

fn base(btn: &gtk::Button, width: i32) -> (gtk::Popover, gtk::Box) {
    let pop = gtk::Popover::new();
    pop.set_parent(btn);
    pop.set_has_arrow(false);
    pop.set_position(gtk::PositionType::Bottom);
    pop.set_halign(gtk::Align::End);
    pop.add_css_class("avyx-pop");
    let col = gtk::Box::new(gtk::Orientation::Vertical, px(8));
    col.set_size_request(px(width), -1);
    pop.set_child(Some(&col));
    avyx_ui::glass::attach_popover(&pop, px(12), px(7));
    (pop, col)
}

fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

fn title_row(title: &str, sw: Option<&gtk::Overlay>) -> gtk::Box {
    let r = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
    let t = label(title, "pop-title");
    t.set_hexpand(true);
    r.append(&t);
    if let Some(s) = sw {
        s.set_valign(gtk::Align::Center);
        r.append(s);
    }
    r
}

fn row_button(icon_name: &str, title: &str, sub: &str) -> (gtk::Button, gtk::Label) {
    let b = gtk::Button::new();
    b.add_css_class("pop-row");
    let r = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
    r.append(&icon(icon_name, px(26)));
    let c = gtk::Box::new(gtk::Orientation::Vertical, 1);
    c.set_hexpand(true);
    c.append(&label(title, "pop-row-title"));
    let s = label(sub, "pop-sub");
    s.set_visible(!sub.is_empty());
    c.append(&s);
    r.append(&c);
    b.set_child(Some(&r));
    (b, s)
}

fn link(text: &str, cmd: &'static str, pop: &gtk::Popover) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.add_css_class("pop-link");
    let p = pop.clone();
    b.connect_clicked(move |_| {
        p.popdown();
        crate::shell::invoke(cmd);
    });
    b
}

/// A slider made of liquid (see `avyx_ui::liquid`); put `.root` into the layout.
fn slider() -> avyx_ui::liquid::Liquid<gtk::Scale> {
    let s = avyx_ui::liquid::slider(0.0, 100.0, 1.0, 0.0);
    s.root.set_hexpand(true);
    s.set_hexpand(true);
    s
}

// ------------------------------------------------------------------------------------------------ Wi-Fi
pub fn wifi(btn: &gtk::Button) -> Panel {
    let (pop, col) = base(btn, 330);
    let sw = avyx_ui::liquid::switch(false);
    col.append(&title_row("Wi-Fi", Some(&sw.root)));
    let status = label("", "pop-status");
    col.append(&status);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&list));
    scroll.set_min_content_height(px(40));
    scroll.set_max_content_height(px(280));
    scroll.set_propagate_natural_height(true);
    col.append(&scroll);
    let pw_box = gtk::Box::new(gtk::Orientation::Vertical, px(6));
    let pw_title = label("", "pop-sub");
    let pw = gtk::PasswordEntry::new();
    pw.set_show_peek_icon(true);
    pw.add_css_class("pop-entry");
    let pw_go = gtk::Button::with_label("Connect");
    pw_go.add_css_class("pop-mini");
    pw_go.add_css_class("primary");
    pw_go.set_halign(gtk::Align::End);
    pw_box.append(&pw_title);
    pw_box.append(&pw);
    pw_box.append(&pw_go);
    pw_box.set_visible(false);
    col.append(&pw_box);
    col.append(&link("Wi-Fi Settings…", "settings:wifi", &pop));

    let updating = Rc::new(Cell::new(false));
    let pending: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    // connect to a network and report the result
    let connect: Rc<dyn Fn(String, Option<String>)> = {
        let status = status.clone();
        Rc::new(move |ssid: String, pass: Option<String>| {
            status.remove_css_class("err");
            status.set_label(&format!("Connecting to {ssid}…"));
            let st = status.clone();
            bg(move || net::connect(&ssid, pass.as_deref()).map(|_| ssid), move |r| {
                match r {
                    Ok(s) => st.set_label(&format!("Connected to {s}")),
                    Err(e) => {
                        st.add_css_class("err");
                        st.set_label(&if e.is_empty() { "Could not connect".to_string() } else { e });
                    }
                }
                crate::shell::refresh_status();
            });
        })
    };

    let refresh: Rc<dyn Fn()> = {
        let (list, status, sw, updating, pending, pw_box, pw_title, connect) =
            (list.clone(), status.clone(), sw.clone(), updating.clone(), pending.clone(), pw_box.clone(), pw_title.clone(), connect.clone());
        Rc::new(move || {
            let (list, status, sw, updating, pending, pw_box, pw_title, connect) =
                (list.clone(), status.clone(), sw.clone(), updating.clone(), pending.clone(), pw_box.clone(), pw_title.clone(), connect.clone());
            bg(
                || {
                    if !net::available() {
                        return (None, vec![], net::Kind::None);
                    }
                    let on = net::wifi_enabled();
                    let aps = if on == Some(true) { net::scan(false) } else { vec![] };
                    (on, aps, net::kind())
                },
                move |(on, aps, kind)| {
                    status.remove_css_class("err");
                    clear(&list);
                    updating.set(true);
                    sw.set_active(on == Some(true));
                    updating.set(false);
                    sw.set_sensitive(on.is_some());
                    match (on, kind) {
                        (None, _) => {
                            status.set_label(if net::available() { "No Wi-Fi adapter found" } else { "Network service not running" });
                        }
                        (Some(false), _) => status.set_label("Wi-Fi is off"),
                        (Some(true), net::Kind::Wifi) => status.set_label(&format!("Connected to {}", net::active_name().unwrap_or_default())),
                        (Some(true), net::Kind::Ethernet) => status.set_label("Connected by cable"),
                        (Some(true), net::Kind::None) => status.set_label(if aps.is_empty() { "No networks found" } else { "Not connected" }),
                    }
                    for ap in aps {
                        let sub = if ap.active { "Connected".to_string() } else if ap.secure { "Secured".to_string() } else { "Open".to_string() };
                        let (b, _) = row_button("network-wireless", &ap.ssid, &sub);
                        if ap.active {
                            b.add_css_class("sel");
                        }
                        let (pending, pw_box, pw_title, connect, ssid, secure, active) =
                            (pending.clone(), pw_box.clone(), pw_title.clone(), connect.clone(), ap.ssid.clone(), ap.secure, ap.active);
                        b.connect_clicked(move |_| {
                            if active {
                                return;
                            }
                            if secure && !net::known_connection(&ssid) {
                                *pending.borrow_mut() = Some(ssid.clone());
                                pw_title.set_label(&format!("Password for {ssid}"));
                                pw_box.set_visible(true);
                            } else {
                                pw_box.set_visible(false);
                                connect(ssid.clone(), None);
                            }
                        });
                        list.append(&b);
                    }
                },
            );
        })
    };

    {
        let (pending, pw2, connect, pw_box) = (pending.clone(), pw.clone(), connect.clone(), pw_box.clone());
        pw_go.connect_clicked(move |_| {
            if let Some(ssid) = pending.borrow_mut().take() {
                let p = pw2.text().to_string();
                pw2.set_text("");
                pw_box.set_visible(false);
                connect(ssid, Some(p));
            }
        });
        let go = pw_go.clone();
        pw.connect_activate(move |_| go.emit_clicked());
    }
    {
        let (updating, refresh) = (updating.clone(), refresh.clone());
        sw.connect_state_set(move |s, state| {
            if !updating.get() {
                let r = refresh.clone();
                let _ = s;
                bg(move || net::set_wifi(state), move |_| {
                    let r2 = r.clone();
                    glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || r2());
                    crate::shell::refresh_status();
                });
            }
            glib::Propagation::Proceed
        });
    }
    Panel { pop, refresh }
}

// ------------------------------------------------------------------------------------------------ Bluetooth
pub fn bluetooth(btn: &gtk::Button) -> Panel {
    let (pop, col) = base(btn, 330);
    let sw = avyx_ui::liquid::switch(false);
    col.append(&title_row("Bluetooth", Some(&sw.root)));
    let status = label("", "pop-status");
    col.append(&status);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
    col.append(&list);
    let scan = gtk::Button::with_label("Look for devices");
    scan.add_css_class("pop-link");
    col.append(&scan);
    col.append(&link("Bluetooth Settings…", "settings:bluetooth", &pop));
    let updating = Rc::new(Cell::new(false));

    let refresh: Rc<dyn Fn()> = {
        let (list, status, sw, updating) = (list.clone(), status.clone(), sw.clone(), updating.clone());
        Rc::new(move || {
            let (list, status, sw, updating) = (list.clone(), status.clone(), sw.clone(), updating.clone());
            bg(
                || {
                    if !bluetooth::has_hw() {
                        return (None, vec![]);
                    }
                    let p = bluetooth::powered();
                    (p, if p == Some(true) { bluetooth::devices() } else { vec![] })
                },
                move |(powered, devs)| {
                    clear(&list);
                    updating.set(true);
                    sw.set_active(powered == Some(true));
                    updating.set(false);
                    sw.set_sensitive(powered.is_some());
                    status.set_label(match powered {
                        None => "No Bluetooth adapter found",
                        Some(false) => "Bluetooth is off",
                        Some(true) if devs.is_empty() => "No devices yet. Choose “Look for devices”.",
                        Some(true) => "Devices",
                    });
                    for d in devs {
                        let sub = if d.connected { "Connected" } else if d.paired { "Paired" } else { "Not connected" };
                        let (b, _) = row_button("network-bluetooth", &d.name, sub);
                        if d.connected {
                            b.add_css_class("sel");
                        }
                        let (mac, connected, st) = (d.mac.clone(), d.connected, status.clone());
                        b.connect_clicked(move |_| {
                            st.set_label(if connected { "Disconnecting…" } else { "Connecting…" });
                            let (mac, st) = (mac.clone(), st.clone());
                            bg(
                                move || if connected { bluetooth::disconnect(&mac); Ok(()) } else { bluetooth::connect(&mac) },
                                move |r| match r {
                                    Ok(()) => st.set_label("Done"),
                                    Err(e) => st.set_label(&format!("Could not connect: {}", e.lines().last().unwrap_or(""))),
                                },
                            );
                        });
                        list.append(&b);
                    }
                },
            );
        })
    };
    {
        let (updating, refresh) = (updating.clone(), refresh.clone());
        sw.connect_state_set(move |_, state| {
            if !updating.get() {
                let r = refresh.clone();
                bg(move || bluetooth::set_power(state), move |_| r());
            }
            glib::Propagation::Proceed
        });
    }
    {
        let (refresh, status) = (refresh.clone(), status.clone());
        scan.connect_clicked(move |_| {
            status.set_label("Looking for devices…");
            let r = refresh.clone();
            bg(|| bluetooth::scan_for(8), move |_| r());
        });
    }
    Panel { pop, refresh }
}

// ------------------------------------------------------------------------------------------------ Volume
pub fn volume(btn: &gtk::Button) -> Panel {
    let (pop, col) = base(btn, 320);
    col.append(&title_row("Sound", None));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
    let mute = gtk::Button::new();
    mute.add_css_class("pop-mini");
    let mute_icon = icon("audio-volume-high", px(22));
    mute.set_child(Some(&mute_icon));
    let scale = slider();
    row.append(&mute);
    row.append(&scale.root);
    col.append(&row);
    let status = label("", "pop-status");
    col.append(&status);
    col.append(&label("OUTPUT", "pop-sec"));
    let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
    col.append(&list);
    col.append(&link("Sound Settings…", "settings:sound", &pop));
    let updating = Rc::new(Cell::new(false));
    let muted = Rc::new(Cell::new(false));

    let refresh: Rc<dyn Fn()> = {
        let (list, scale, mute_icon, status, updating, muted) = (list.clone(), scale.clone(), mute_icon.clone(), status.clone(), updating.clone(), muted.clone());
        Rc::new(move || {
            let (list, scale, mute_icon, status, updating, muted) = (list.clone(), scale.clone(), mute_icon.clone(), status.clone(), updating.clone(), muted.clone());
            bg(|| (audio::get_volume(), audio::sinks()), move |(vol, sinks)| {
                clear(&list);
                match vol {
                    None => {
                        status.set_label("No sound service found");
                        scale.set_sensitive(false);
                    }
                    Some((v, m)) => {
                        scale.set_sensitive(true);
                        updating.set(true);
                        scale.set_value(v * 100.0);
                        updating.set(false);
                        muted.set(m);
                        mute_icon.set_icon_name(Some(if m || v <= 0.001 { "audio-volume-muted" } else { "audio-volume-high" }));
                        status.set_label(&format!("{}%{}", (v * 100.0).round() as i32, if m { "  ·  muted" } else { "" }));
                    }
                }
                for (id, name, def) in sinks {
                    let (b, _) = row_button("avyx-volume", &name, if def { "Default output" } else { "" });
                    if def {
                        b.add_css_class("sel");
                    }
                    b.connect_clicked(move |_| {
                        let id = id.clone();
                        std::thread::spawn(move || audio::set_default_sink(&id));
                    });
                    list.append(&b);
                }
            });
        })
    };
    {
        let (updating, status, mute_icon) = (updating.clone(), status.clone(), mute_icon.clone());
        scale.connect_value_changed(move |s| {
            if updating.get() {
                return;
            }
            let v = s.value() / 100.0;
            status.set_label(&format!("{}%", s.value().round() as i32));
            mute_icon.set_icon_name(Some(if v <= 0.001 { "audio-volume-muted" } else { "audio-volume-high" }));
            std::thread::spawn(move || audio::set_volume(v));
        });
    }
    {
        let (muted, refresh) = (muted.clone(), refresh.clone());
        mute.connect_clicked(move |_| {
            let m = !muted.get();
            let r = refresh.clone();
            bg(move || audio::set_mute(m), move |_| {
                r();
                crate::shell::refresh_status();
            });
        });
    }
    Panel { pop, refresh }
}

// ------------------------------------------------------------------------------------------------ Brightness
pub fn brightness(btn: &gtk::Button) -> Panel {
    let (pop, col) = base(btn, 300);
    col.append(&title_row("Display", None));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
    row.append(&icon("avyx-brightness", px(22)));
    let scale = slider();
    row.append(&scale.root);
    col.append(&row);
    let status = label("", "pop-status");
    col.append(&status);
    col.append(&link("Display Settings…", "settings:display", &pop));
    let updating = Rc::new(Cell::new(false));
    let refresh: Rc<dyn Fn()> = {
        let (scale, status, updating) = (scale.clone(), status.clone(), updating.clone());
        Rc::new(move || {
            let (scale, status, updating) = (scale.clone(), status.clone(), updating.clone());
            bg(power::brightness, move |b| match b {
                Some(v) => {
                    updating.set(true);
                    scale.set_value(v as f64);
                    updating.set(false);
                    status.set_label(&format!("{v}%"));
                }
                None => {
                    scale.set_sensitive(false);
                    status.set_label("This screen has no brightness control");
                }
            });
        })
    };
    {
        let (updating, status) = (updating.clone(), status.clone());
        scale.connect_value_changed(move |s| {
            if updating.get() {
                return;
            }
            let v = s.value().round() as u32;
            status.set_label(&format!("{v}%"));
            std::thread::spawn(move || {
                power::set_brightness(v);
            });
        });
    }
    Panel { pop, refresh }
}

// ------------------------------------------------------------------------------------------------ Battery
pub fn battery(btn: &gtk::Button) -> Panel {
    let (pop, col) = base(btn, 280);
    col.append(&title_row("Battery", None));
    let big = label("", "pop-big");
    col.append(&big);
    let state = label("", "pop-status");
    col.append(&state);
    let src = label("", "pop-sub");
    col.append(&src);
    col.append(&link("Power Settings…", "settings:power", &pop));
    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        let (big, state, src) = (big.clone(), state.clone(), src.clone());
        bg(|| (power::battery(), power::on_ac()), move |(b, ac)| {
            match b {
                Some(b) => {
                    big.set_label(&format!("{}%", b.percent));
                    state.set_label(match b.status.as_str() {
                        "Charging" => "Charging",
                        "Full" => "Fully charged",
                        "Discharging" => "On battery",
                        _ => "Not charging",
                    });
                }
                None => {
                    big.set_label("—");
                    state.set_label("No battery found");
                }
            }
            src.set_label(match ac {
                Some(true) => "Power source: plugged in",
                Some(false) => "Power source: battery",
                None => "",
            });
        });
    });
    Panel { pop, refresh }
}

// ------------------------------------------------------------------------------------------------ Clock
pub fn clock(btn: &gtk::Button) -> Panel {
    let (pop, col) = base(btn, 300);
    let time = label("", "pop-big");
    let date = label("", "pop-status");
    col.append(&time);
    col.append(&date);
    let cal = gtk::Calendar::new();
    cal.add_css_class("pop-cal");
    col.append(&cal);
    col.append(&link("Date & Time Settings…", "settings:datetime", &pop));
    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        if let Ok(now) = glib::DateTime::now_local() {
            let fmt = if avyx_core::config::settings().lock().unwrap().get_bool("clock24", false) { "%H:%M" } else { "%-I:%M %p" };
            time.set_label(&now.format(fmt).map(|s| s.to_string()).unwrap_or_default());
            date.set_label(&now.format("%A, %-d %B %Y").map(|s| s.to_string()).unwrap_or_default());
            cal.select_day(&now);
        }
    });
    Panel { pop, refresh }
}

// ------------------------------------------------------------------------------------------------ Notifications
pub fn notifications(btn: &gtk::Button, notes: crate::notify::Notifications) -> Panel {
    let (pop, col) = base(btn, 340);
    let sw = avyx_ui::liquid::switch(false);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
    let t = label("Notifications", "pop-title");
    t.set_hexpand(true);
    head.append(&t);
    head.append(&label("Do Not Disturb", "pop-sub"));
    sw.root.set_valign(gtk::Align::Center);
    head.append(&sw.root);
    col.append(&head);
    let list = gtk::Box::new(gtk::Orientation::Vertical, px(6));
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&list));
    scroll.set_max_content_height(px(380));
    scroll.set_propagate_natural_height(true);
    col.append(&scroll);
    let clear_btn = gtk::Button::with_label("Clear All");
    clear_btn.add_css_class("pop-mini");
    clear_btn.set_halign(gtk::Align::End);
    col.append(&clear_btn);
    let updating = Rc::new(Cell::new(false));
    let refresh: Rc<dyn Fn()> = {
        let (notes, list, sw, clear_btn, updating) = (notes.clone(), list.clone(), sw.clone(), clear_btn.clone(), updating.clone());
        Rc::new(move || {
            clear(&list);
            updating.set(true);
            sw.set_active(notes.dnd());
            updating.set(false);
            let h = notes.history();
            clear_btn.set_visible(!h.is_empty());
            if h.is_empty() {
                list.append(&label("No new notifications", "pop-sub"));
            }
            for n in h {
                let card = gtk::Box::new(gtk::Orientation::Vertical, 2);
                card.add_css_class("note-card");
                card.append(&label(&n.app, "notif-app"));
                let t = label(&n.title, "notif-title");
                t.set_wrap(true);
                card.append(&t);
                if !n.body.is_empty() {
                    let b = label(&n.body, "notif-body");
                    b.set_wrap(true);
                    card.append(&b);
                }
                list.append(&card);
            }
        })
    };
    {
        let (notes, updating) = (notes.clone(), updating.clone());
        sw.connect_state_set(move |_, s| {
            if !updating.get() {
                notes.set_dnd(s);
                avyx_core::config::settings().lock().unwrap().set("dnd", serde_json::json!(s));
            }
            glib::Propagation::Proceed
        });
    }
    {
        let (notes, refresh) = (notes.clone(), refresh.clone());
        clear_btn.connect_clicked(move |_| {
            notes.clear();
            refresh();
        });
    }
    Panel { pop, refresh }
}

// ------------------------------------------------------------------------------------------------ Power
pub fn power_menu(btn: &gtk::Button) -> Panel {
    let (pop, col) = base(btn, 230);
    let user = avyx_core::auth::current_user();
    col.append(&label(&avyx_core::auth::full_name(&user), "pop-title"));
    for (text, cmd) in [("Lock Screen", "lock"), ("Sleep", "suspend"), ("Restart…", "reboot"), ("Shut Down…", "poweroff"), ("Log Out…", "logout")] {
        col.append(&link(text, cmd, &pop));
    }
    if avyx_core::config::is_live() {
        col.append(&link("Install AVYX OS…", "installer", &pop));
    }
    Panel { pop, refresh: Rc::new(|| {}) }
}
