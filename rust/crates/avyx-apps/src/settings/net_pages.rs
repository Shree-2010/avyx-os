//! Wi-Fi & Network and Bluetooth pages.
use super::{ui, Ctx};
use avyx_core::{bluetooth, net};
use avyx_ui::widgets::bg;
use gtk::prelude::*;
use std::rc::Rc;

pub fn wifi(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Wi-Fi & Network");
    p.append(&ui::head("This computer"));
    let status_card = ui::card();
    let status = ui::status("Checking…", "");
    status_card.append(&ui::row("Connection", "", Some(status.upcast_ref())));
    p.append(&status_card);
    {
        let status = status.clone();
        bg(
            || (net::available(), net::kind(), net::active_name()),
            move |(avail, kind, name)| {
                if !avail {
                    status.set_text("NetworkManager is not running");
                    status.add_css_class("set-bad");
                    return;
                }
                let how = match kind {
                    net::Kind::Wifi => "Wi-Fi",
                    net::Kind::Ethernet => "Cable",
                    net::Kind::None => "",
                };
                match name {
                    Some(n) if !how.is_empty() => {
                        status.set_text(&format!("Connected: {n} ({how})"));
                        status.add_css_class("set-ok");
                    }
                    _ => status.set_text("Not connected"),
                }
            },
        );
    }

    if !net::has_wifi_hw() {
        p.append(&ui::note("No Wi-Fi adapter was found in this computer."));
        return scrolled(p);
    }

    p.append(&ui::head("Wi-Fi"));
    let msg = ui::status("", "");
    let list = ui::card();
    let refresh: Rc<std::cell::RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(std::cell::RefCell::new(None));

    let sw_card = ui::card();
    let r2 = refresh.clone();
    sw_card.append(&ui::switch_row("Wi-Fi", "Turn the wireless radio on or off", net::wifi_enabled().unwrap_or(true), move |on| {
        let r3 = r2.clone();
        bg(
            move || net::set_wifi(on),
            move |_| {
                if let Some(f) = r3.borrow().as_ref() {
                    f();
                }
            },
        );
    }));
    p.append(&sw_card);

    p.append(&ui::head("Networks nearby"));
    p.append(&list);
    p.append(&msg);

    let refresh_fn: Rc<dyn Fn()> = {
        let (list, msg, ctx) = (list.clone(), msg.clone(), ctx.clone());
        Rc::new(move || {
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            list.append(&ui::row("Looking for networks…", "", None));
            let (list, msg, ctx) = (list.clone(), msg.clone(), ctx.clone());
            bg(
                || net::scan(true),
                move |aps| {
                    while let Some(c) = list.first_child() {
                        list.remove(&c);
                    }
                    if aps.is_empty() {
                        list.append(&ui::row("No networks found", "Move closer to the router, or check that Wi-Fi is on.", None));
                        return;
                    }
                    for ap in aps {
                        let hint = format!("{}%  ·  {}{}", ap.signal, if ap.secure { "secured" } else { "open" }, if ap.active { "  ·  connected" } else { "" });
                        let b = crate::button(if ap.active { "Disconnect" } else { "Connect" }, if ap.active { "" } else { "primary" });
                        let (ctx, msg, ssid, secure, active) = (ctx.clone(), msg.clone(), ap.ssid.clone(), ap.secure, ap.active);
                        b.connect_clicked(move |_| {
                            if active {
                                let msg = msg.clone();
                                bg(net::disconnect_wifi, move |ok| ui::report(&msg, if ok { Ok(String::new()) } else { Err("Could not disconnect".into()) }, "Disconnected"));
                                return;
                            }
                            let go = {
                                let (msg, ssid) = (msg.clone(), ssid.clone());
                                move |pw: Option<String>| {
                                    msg.set_text(&format!("Connecting to {ssid}…"));
                                    let (msg, ssid2) = (msg.clone(), ssid.clone());
                                    bg(move || net::connect(&ssid2, pw.as_deref()), {
                                        let ssid = ssid.clone();
                                        move |r: Result<(), String>| ui::report(&msg, r.map(|_| String::new()), &format!("Connected to {ssid}"))
                                    });
                                }
                            };
                            if secure && !net::known_connection(&ssid) {
                                ui::ask(&ctx.win, &ssid, "Enter the Wi-Fi password.", true, "Connect", move |pw| go(Some(pw)));
                            } else {
                                go(None);
                            }
                        });
                        list.append(&ui::row(&ap.ssid, &hint, Some(b.upcast_ref())));
                    }
                },
            );
        })
    };
    *refresh.borrow_mut() = Some(refresh_fn.clone());
    let rescan = crate::button("Scan again", "");
    let rf = refresh_fn.clone();
    rescan.connect_clicked(move |_| rf());
    rescan.set_halign(gtk::Align::Start);
    p.append(&rescan);
    refresh_fn();
    scrolled(p)
}

pub fn bluetooth(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Bluetooth");
    if !bluetooth::has_hw() {
        p.append(&ui::note("No Bluetooth adapter was found in this computer."));
        return scrolled(p);
    }
    let list = ui::card();
    let msg = ui::status("", "");
    let refresh: Rc<std::cell::RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(std::cell::RefCell::new(None));

    let top = ui::card();
    let r2 = refresh.clone();
    top.append(&ui::switch_row("Bluetooth", "Turn the Bluetooth radio on or off", bluetooth::powered().unwrap_or(false), move |on| {
        let r3 = r2.clone();
        bg(
            move || bluetooth::set_power(on),
            move |_| {
                if let Some(f) = r3.borrow().as_ref() {
                    f();
                }
            },
        );
    }));
    p.append(&top);
    p.append(&ui::head("Devices"));
    p.append(&list);
    p.append(&msg);

    let refresh_fn: Rc<dyn Fn()> = {
        let (list, msg) = (list.clone(), msg.clone());
        let refresh = refresh.clone();
        Rc::new(move || {
            let (list, msg, refresh) = (list.clone(), msg.clone(), refresh.clone());
            bg(bluetooth::devices, move |devs| {
                while let Some(c) = list.first_child() {
                    list.remove(&c);
                }
                if devs.is_empty() {
                    list.append(&ui::row("No devices yet", "Put the device in pairing mode and press “Look for devices”.", None));
                }
                for d in devs {
                    let hint = if d.connected { "connected" } else if d.paired { "paired" } else { "not paired" };
                    let b = crate::button(if d.connected { "Disconnect" } else { "Connect" }, if d.connected { "" } else { "primary" });
                    let (mac, conn, msg, refresh) = (d.mac.clone(), d.connected, msg.clone(), refresh.clone());
                    b.connect_clicked(move |_| {
                        msg.set_text("Working…");
                        let (mac, msg, refresh) = (mac.clone(), msg.clone(), refresh.clone());
                        bg(
                            move || if conn { if bluetooth::disconnect(&mac) { Ok(String::new()) } else { Err("Could not disconnect".to_string()) } } else { bluetooth::connect(&mac).map(|_| String::new()) },
                            move |r| {
                                ui::report(&msg, r, "Done");
                                if let Some(f) = refresh.borrow().as_ref() {
                                    f();
                                }
                            },
                        );
                    });
                    list.append(&ui::row(&d.name, hint, Some(b.upcast_ref())));
                }
            });
        })
    };
    *refresh.borrow_mut() = Some(refresh_fn.clone());
    let scan = crate::button("Look for devices", "");
    scan.set_halign(gtk::Align::Start);
    let (rf, msg2) = (refresh_fn.clone(), msg.clone());
    scan.connect_clicked(move |_| {
        msg2.set_text("Looking for devices for 8 seconds…");
        let (rf, msg3) = (rf.clone(), msg2.clone());
        bg(|| bluetooth::scan_for(8), move |_| {
            msg3.set_text("");
            rf();
        });
    });
    p.append(&scan);
    refresh_fn();
    scrolled(p)
}

pub fn scrolled(p: gtk::Box) -> gtk::Widget {
    p.upcast()
}
