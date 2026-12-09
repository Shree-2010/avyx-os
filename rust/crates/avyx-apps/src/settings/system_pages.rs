//! Display, Sound, Keyboard, Mouse & Touchpad and Power pages.
use super::{ui, Ctx};
use avyx_core::config::settings;
use avyx_core::{audio, display, labwc_conf, power, sys};
use avyx_ui::widgets::bg;
use gtk::prelude::*;
use serde_json::json;
use std::rc::Rc;

fn save<T: Into<serde_json::Value>>(key: &str, v: T) {
    settings().lock().unwrap().set(key, v.into());
}

pub fn display(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Display");
    if let Some(b) = power::brightness() {
        p.append(&ui::head("Brightness"));
        let c = ui::card();
        let s = ui::slider(5.0, 100.0, 1.0, b as f64, |v| {
            power::set_brightness(v as u32);
        });
        c.append(&ui::row("Screen brightness", "", Some(s.upcast_ref())));
        p.append(&c);
    }

    p.append(&ui::head("Interface size"));
    let c = ui::card();
    let cur = settings().lock().unwrap().get_i64("ui_scale", 100);
    let s = ui::slider(70.0, 150.0, 5.0, cur as f64, |v| save("ui_scale", v as i64));
    c.append(&ui::row("Size of text and controls", "Percent of the automatic size. Applies to the desktop the next time you sign in, and to each app the next time it starts.", Some(s.upcast_ref())));
    p.append(&c);

    p.append(&ui::head("Screens"));
    let holder = gtk::Box::new(gtk::Orientation::Vertical, 8);
    p.append(&holder);
    holder.append(&ui::note("Looking for screens…"));
    bg(display::outputs, move |outs| {
        while let Some(c) = holder.first_child() {
            holder.remove(&c);
        }
        if outs.is_empty() {
            holder.append(&ui::note("The screen settings are not available (wlr-randr found no screen)."));
            return;
        }
        for o in outs {
            let card = ui::card();
            let name = o.name.clone();
            // resolution: highest refresh rate per size, sorted large to small
            let mut modes: Vec<display::Mode> = Vec::new();
            for m in &o.modes {
                match modes.iter_mut().find(|x| x.w == m.w && x.h == m.h) {
                    Some(x) => {
                        if m.hz > x.hz || m.current {
                            let cur = x.current || m.current;
                            *x = m.clone();
                            x.current = cur;
                        }
                    }
                    None => modes.push(m.clone()),
                }
            }
            modes.sort_by(|a, b| (b.w * b.h).cmp(&(a.w * a.h)));
            let labels: Vec<String> = modes.iter().map(|m| m.label()).collect();
            let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
            let sel = modes.iter().position(|m| m.current).unwrap_or(0) as u32;
            let (n2, m2) = (name.clone(), modes.clone());
            let dd = ui::dropdown(&refs, sel, move |i| {
                if let Some(m) = m2.get(i as usize) {
                    display::set_mode(&n2, m);
                    display::save(&n2, Some(m), None);
                }
            });
            card.append(&ui::row(&format!("{} — resolution", name), "Changes at once. Keep a size the screen is made for for the sharpest picture.", Some(dd.upcast_ref())));
            let scales = [1.0, 1.25, 1.5, 2.0];
            let ssel = scales.iter().position(|s| (*s - o.scale).abs() < 0.01).unwrap_or(0) as u32;
            let n3 = name.clone();
            let sd = ui::dropdown(&["100%", "125%", "150%", "200%"], ssel, move |i| {
                let s = scales[(i as usize).min(3)];
                display::set_scale(&n3, s);
                display::save(&n3, None, Some(s));
            });
            card.append(&ui::row(&format!("{} — scale", name), "Makes everything on this screen larger.", Some(sd.upcast_ref())));
            holder.append(&card);
        }
    });
    p.upcast()
}

pub fn sound(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Sound");
    if audio::get_volume().is_none() {
        p.append(&ui::note("The sound system (PipeWire) is not running, or no sound device was found."));
        return p.upcast();
    }
    let (vol, muted) = audio::get_volume().unwrap_or((0.5, false));
    p.append(&ui::head("Output"));
    let c = ui::card();
    let s = ui::slider(0.0, 100.0, 1.0, vol * 100.0, |v| audio::set_volume(v / 100.0));
    c.append(&ui::row("Volume", "", Some(s.upcast_ref())));
    c.append(&ui::switch_row("Mute", "", muted, audio::set_mute));
    let sinks = audio::sinks();
    if sinks.len() > 1 {
        let names: Vec<String> = sinks.iter().map(|s| s.1.clone()).collect();
        let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        let sel = sinks.iter().position(|s| s.2).unwrap_or(0) as u32;
        let ids: Vec<String> = sinks.iter().map(|s| s.0.clone()).collect();
        let d = ui::dropdown(&refs, sel, move |i| {
            if let Some(id) = ids.get(i as usize) {
                audio::set_default_sink(id);
            }
        });
        c.append(&ui::row("Play sound through", "", Some(d.upcast_ref())));
    }
    p.append(&c);

    p.append(&ui::head("Input"));
    let c = ui::card();
    let src = "@DEFAULT_AUDIO_SOURCE@";
    let cur = sys::run(&["wpctl", "get-volume", src]).and_then(|t| t.split_whitespace().nth(1).and_then(|x| x.parse::<f64>().ok())).unwrap_or(0.5);
    let s = ui::slider(0.0, 100.0, 1.0, cur * 100.0, move |v| {
        let _ = sys::run(&["wpctl", "set-volume", src, &format!("{:.2}", v / 100.0)]);
    });
    c.append(&ui::row("Microphone volume", "", Some(s.upcast_ref())));
    p.append(&c);
    p.upcast()
}

pub const KEYBOARDS: &[(&str, &str)] = &[
    ("English (US)", "us"),
    ("English (UK)", "gb"),
    ("English (India)", "in"),
    ("German", "de"),
    ("French", "fr"),
    ("Spanish", "es"),
    ("Italian", "it"),
    ("Portuguese (Brazil)", "br"),
    ("Portuguese", "pt"),
    ("Russian", "ru"),
    ("Turkish", "tr"),
    ("Polish", "pl"),
    ("Swedish", "se"),
    ("Japanese", "jp"),
    ("Arabic", "ara"),
];

fn current_layout() -> String {
    if let Some(l) = settings().lock().unwrap().get_str("kb_layout") {
        return l;
    }
    std::fs::read_to_string("/etc/default/keyboard")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("XKBLAYOUT=").map(|v| v.trim().trim_matches('"').to_string())))
        .unwrap_or_else(|| "us".into())
}

pub fn keyboard(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Keyboard");
    p.append(&ui::head("Layout"));
    let c = ui::card();
    let cur = current_layout();
    let sel = KEYBOARDS.iter().position(|k| k.1 == cur).unwrap_or(0) as u32;
    let names: Vec<&str> = KEYBOARDS.iter().map(|k| k.0).collect();
    let d = ui::dropdown(&names, sel, |i| {
        if let Some(k) = KEYBOARDS.get(i as usize) {
            save("kb_layout", k.1);
        }
    });
    c.append(&ui::row("Keyboard layout", "Applies the next time you sign in.", Some(d.upcast_ref())));
    p.append(&c);

    p.append(&ui::head("Shortcuts"));
    let c = ui::card();
    for (k, what) in [
        ("Super", "Open the application launcher"),
        ("Super + Space  or  Super + A", "Open the application launcher"),
        ("Super + E", "Files"),
        ("Super + R", "Run a command"),
        ("Super + T  or  Super + Enter", "Terminal"),
        ("Super + ,", "Settings"),
        ("Super + L", "Lock the screen"),
        ("Alt + Tab", "Switch between windows"),
        ("Alt + F4  or  Super + Q", "Close the window"),
        ("Super + ↑", "Maximise or restore the window"),
        ("Super + ← / →", "Snap the window to the left or right half"),
        ("Print", "Screenshot of the whole screen"),
        ("Super + Shift + S", "Screenshot of an area"),
    ] {
        c.append(&ui::value_row(what, k));
    }
    p.append(&c);
    p.upcast()
}

pub fn mouse(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Mouse & Touchpad");
    let apply = || {
        bg(labwc_conf::apply, |_| {});
    };
    let get = |k: &str, d: bool| settings().lock().unwrap().get_bool(k, d);
    let geti = |k: &str, d: i64| settings().lock().unwrap().get_i64(k, d);

    p.append(&ui::head("Touchpad"));
    let c = ui::card();
    c.append(&ui::switch_row("Tap to click", "", get("touchpad_tap", true), move |on| {
        save("touchpad_tap", on);
        apply();
    }));
    c.append(&ui::switch_row("Natural scrolling", "Content follows your fingers", get("touchpad_natural", true), move |on| {
        save("touchpad_natural", on);
        apply();
    }));
    let s = ui::slider(-10.0, 10.0, 1.0, geti("touchpad_speed", 2) as f64, move |v| {
        save("touchpad_speed", v as i64);
        apply();
    });
    c.append(&ui::row("Pointer speed", "", Some(s.upcast_ref())));
    p.append(&c);

    p.append(&ui::head("Mouse"));
    let c = ui::card();
    c.append(&ui::switch_row("Natural scrolling", "", get("mouse_natural", false), move |on| {
        save("mouse_natural", on);
        apply();
    }));
    c.append(&ui::switch_row("Left-handed", "Swap the left and right buttons", get("mouse_left_handed", false), move |on| {
        save("mouse_left_handed", on);
        apply();
    }));
    let s = ui::slider(-10.0, 10.0, 1.0, geti("mouse_speed", 0) as f64, move |v| {
        save("mouse_speed", v as i64);
        apply();
    });
    c.append(&ui::row("Pointer speed", "", Some(s.upcast_ref())));
    p.append(&c);
    let _ = json!(null);
    p.upcast()
}

pub fn power(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Power & Battery");
    p.append(&ui::head("Battery"));
    let c = ui::card();
    match power::battery() {
        Some(b) => {
            c.append(&ui::value_row("Charge", &format!("{}%  ({})", b.percent, b.status)));
            if let Some(ac) = power::on_ac() {
                c.append(&ui::value_row("Power source", if ac { "Mains adapter" } else { "Battery" }));
            }
        }
        None => c.append(&ui::value_row("Battery", "No battery (desktop computer)")),
    }
    p.append(&c);

    p.append(&ui::head("Power"));
    let c = ui::card();
    for (name, cmd, class) in [("Sleep", "suspend", ""), ("Restart", "reboot", ""), ("Shut down", "poweroff", "danger")] {
        let b = crate::button(name, class);
        b.connect_clicked(move |_| {
            avyx_core::config::spawn(&["avyx-ctl", cmd]);
        });
        c.append(&ui::row(name, "", Some(b.upcast_ref())));
    }
    p.append(&c);
    p.append(&ui::note("Automatic sleep and screen-off timers are not available in this version."));
    p.upcast()
}
