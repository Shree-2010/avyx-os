//! Desktop widgets, in the style of the widgets of a modern desktop: an analogue clock, a battery gauge, a month
//! calendar and (off by default) a small system monitor. They sit on the desktop below the windows and read real data:
//! the time from the system clock, the battery from /sys/class/power_supply, the monitor from /proc. Settings switches
//! each one on or off. The battery gauge only appears on computers that have a battery.
use crate::toast::MarginExt;
use avyx_core::config::{self, px};
use avyx_core::{power, sys};
use avyx_ui::gtk::{self, cairo, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use avyx_ui::widgets::bg;
use std::cell::{Cell, RefCell};
use std::f64::consts::TAU;
use std::rc::Rc;

/// Width of the widget column.
const COLUMN: i32 = 330;
/// Side of the square clock and battery tiles.
const TILE: i32 = 158;

pub struct Widgets {
    win: gtk::Window,
    row: gtk::Box,
    clock: gtk::Box,
    battery: gtk::Box,
    calendar: gtk::Box,
    system: gtk::Box,
    has_battery: Rc<Cell<bool>>,
}

fn tile(class: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, px(6));
    b.add_css_class("widget-card");
    b.add_css_class(class);
    b
}

fn caption(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class("widget-caption");
    l.set_xalign(0.0);
    l
}

/// A caption with its value on the right and a bar below.
fn meter(parent: &gtk::Box, name: &str, class: &str) -> (gtk::Label, gtk::ProgressBar) {
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let n = gtk::Label::new(Some(name));
    n.add_css_class("widget-caption");
    n.set_xalign(0.0);
    n.set_hexpand(true);
    let v = gtk::Label::new(None);
    v.add_css_class("widget-value");
    head.append(&n);
    head.append(&v);
    let bar = gtk::ProgressBar::new();
    bar.add_css_class("mon");
    bar.add_css_class(class);
    parent.append(&head);
    parent.append(&bar);
    (v, bar)
}

/// The city part of the time zone name ("Asia/Kolkata" -> "Kolkata"), for the caption of the clock.
fn city() -> String {
    let id = glib::TimeZone::local().identifier().to_string();
    let name = id.rsplit('/').next().unwrap_or("").replace('_', " ");
    if name.is_empty() || name == "Local" {
        "Local time".into()
    } else {
        name
    }
}

/// Text centred on (x, y) without asking the font for its size: digits are about 0.62 em wide and 0.72 em high.
fn centered_text(cr: &cairo::Context, text: &str, x: f64, y: f64, size: f64) {
    cr.set_font_size(size);
    let w = 0.60 * size * text.chars().count() as f64;
    cr.move_to(x - w / 2.0, y + 0.36 * size);
    let _ = cr.show_text(text);
}

fn draw_clock(cr: &cairo::Context, w: i32, h: i32) {
    let (w, h) = (w as f64, h as f64);
    let r = w.min(h) / 2.0 - 2.0;
    cr.translate(w / 2.0, h / 2.0);
    // ink: dark on a white dial in the light appearance, white on a dark dial in the dark one
    let light = avyx_ui::theme::is_light();
    let ink = if light { 0.0 } else { 1.0 };
    // dial
    cr.arc(0.0, 0.0, r, 0.0, TAU);
    if light {
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.85);
    } else {
        cr.set_source_rgba(0.06, 0.06, 0.08, 0.55);
    }
    let _ = cr.fill_preserve();
    cr.set_source_rgba(ink, ink, ink, 0.22);
    cr.set_line_width(1.2);
    let _ = cr.stroke();
    // minute and hour ticks
    cr.set_line_cap(cairo::LineCap::Round);
    for i in 0..60 {
        let a = i as f64 * TAU / 60.0;
        let hour = i % 5 == 0;
        let (r1, r2) = (r * 0.94, if hour { r * 0.86 } else { r * 0.90 });
        cr.set_line_width(if hour { 2.0 } else { 1.0 });
        cr.set_source_rgba(ink, ink, ink, if hour { 0.85 } else { 0.35 });
        cr.move_to(r1 * a.sin(), -r1 * a.cos());
        cr.line_to(r2 * a.sin(), -r2 * a.cos());
        let _ = cr.stroke();
    }
    // numerals
    cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_source_rgba(ink, ink, ink, 0.92);
    for n in 1..=12 {
        let a = n as f64 * TAU / 12.0;
        centered_text(cr, &n.to_string(), r * 0.70 * a.sin(), -r * 0.70 * a.cos(), r * 0.19);
    }
    let Ok(now) = glib::DateTime::now_local() else { return };
    let (hh, mm, ss) = ((now.hour() % 12) as f64, now.minute() as f64, now.second() as f64);
    let hand = |angle: f64, len: f64, width: f64, tail: f64| {
        cr.set_line_width(width);
        cr.move_to(-tail * angle.sin(), tail * angle.cos());
        cr.line_to(len * angle.sin(), -len * angle.cos());
        let _ = cr.stroke();
    };
    cr.set_source_rgba(ink, ink, ink, 1.0);
    hand((hh + mm / 60.0) * TAU / 12.0, r * 0.48, r * 0.075, r * 0.08);
    hand((mm + ss / 60.0) * TAU / 60.0, r * 0.72, r * 0.05, r * 0.10);
    // second hand and the cap in the middle
    cr.set_source_rgba(1.0, 0.58, 0.0, 1.0);
    hand(ss * TAU / 60.0, r * 0.80, r * 0.022, r * 0.16);
    cr.arc(0.0, 0.0, r * 0.045, 0.0, TAU);
    let _ = cr.fill();
}

/// The charge ring: a faint full circle, the charge on top of it and the percentage in the middle.
fn draw_battery(cr: &cairo::Context, w: i32, h: i32, percent: u32, charging: bool) {
    let (w, h) = (w as f64, h as f64);
    let r = w.min(h) / 2.0 - 8.0;
    let ring = r * 0.17;
    cr.translate(w / 2.0, h / 2.0);
    cr.set_line_width(ring);
    let ink = if avyx_ui::theme::is_light() { 0.0 } else { 1.0 };
    cr.set_source_rgba(ink, ink, ink, 0.14);
    cr.arc(0.0, 0.0, r - ring / 2.0, 0.0, TAU);
    let _ = cr.stroke();
    let frac = (percent.min(100) as f64) / 100.0;
    if frac > 0.0 {
        cr.set_line_cap(cairo::LineCap::Round);
        if charging || percent > 20 {
            cr.set_source_rgba(0.19, 0.82, 0.35, 1.0);
        } else {
            cr.set_source_rgba(1.0, 0.27, 0.23, 1.0);
        }
        cr.arc(0.0, 0.0, r - ring / 2.0, -TAU / 4.0, -TAU / 4.0 + TAU * frac);
        let _ = cr.stroke();
    }
    cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_source_rgba(ink, ink, ink, 0.92);
    centered_text(cr, &format!("{percent}%"), 0.0, 0.0, r * 0.42);
}

fn days_in_month(y: i32, m: i32) -> i32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

/// The month grid, weeks starting on Sunday. Rebuilt when the date changes.
fn fill_calendar(title: &gtk::Label, grid: &gtk::Grid, now: &glib::DateTime) {
    while let Some(c) = grid.first_child() {
        grid.remove(&c);
    }
    let (y, m, today) = (now.year(), now.month(), now.day_of_month());
    if let Ok(s) = now.format("%B %Y") {
        title.set_label(&s.to_uppercase());
    }
    for (i, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        let l = gtk::Label::new(Some(d));
        l.add_css_class("cal-head");
        grid.attach(&l, i as i32, 0, 1, 1);
    }
    // weekday of the 1st: glib gives Monday = 1 .. Sunday = 7, the grid starts on Sunday
    let first = glib::DateTime::from_local(y, m, 1, 0, 0, 0.0).map(|d| d.day_of_week() % 7).unwrap_or(0);
    let mut col = first;
    let mut row = 1;
    for d in 1..=days_in_month(y, m) {
        let l = gtk::Label::new(Some(&d.to_string()));
        l.add_css_class("cal-day");
        l.set_halign(gtk::Align::Center);
        if d == today {
            l.add_css_class("cal-today");
        } else if col == 0 || col == 6 {
            l.add_css_class("cal-weekend");
        }
        grid.attach(&l, col, row, 1, 1);
        col += 1;
        if col == 7 {
            col = 0;
            row += 1;
        }
    }
}

/// Battery state for the gauge. `AVYX_FAKE_BATTERY=73` or `73,charging` stands in for a battery in the automated
/// tests (only when AVYX_TEST is set); real systems always read the real one.
fn read_battery() -> Option<(u32, bool, String)> {
    if config::is_test() {
        if let Ok(v) = std::env::var("AVYX_FAKE_BATTERY") {
            let mut it = v.split(',');
            let pct: u32 = it.next().and_then(|p| p.trim().parse().ok())?;
            let ch = it.next().map(|c| c.trim() == "charging").unwrap_or(false);
            return Some((pct.min(100), ch, if ch { "Charging".into() } else { "Discharging".into() }));
        }
    }
    power::battery().map(|b| (b.percent, b.charging, b.status))
}

fn battery_caption(status: &str, percent: u32) -> &'static str {
    match status {
        "Charging" => "Charging",
        "Full" => "Fully charged",
        _ if percent <= 20 => "Low battery",
        _ => "On battery",
    }
}

impl Widgets {
    pub fn new(app: &gtk::Application) -> Self {
        let win = layer_window(app, "avyx-widgets", Layer::Bottom, &[Edge::Top, Edge::Right], -1, KeyboardMode::None);
        win.set_margin_top_compat(px(54));
        win.set_margin_right_compat(px(26));
        win.add_css_class("widgets");
        let col = gtk::Box::new(gtk::Orientation::Vertical, px(14));
        col.set_halign(gtk::Align::End);
        col.set_valign(gtk::Align::Start);
        col.set_size_request(px(COLUMN), -1);

        // ---- clock
        let clock = tile("widget-tile");
        clock.set_hexpand(true);
        clock.append(&caption(&city().to_uppercase()));
        let dial = gtk::DrawingArea::new();
        dial.set_content_width(px(TILE - 44));
        dial.set_content_height(px(TILE - 44));
        dial.set_halign(gtk::Align::Center);
        dial.set_vexpand(true);
        dial.set_draw_func(|_, cr, w, h| draw_clock(cr, w, h));
        clock.append(&dial);

        // ---- battery
        let battery = tile("widget-tile");
        battery.set_hexpand(true);
        battery.append(&caption("BATTERY"));
        let ring = gtk::DrawingArea::new();
        ring.set_content_width(px(TILE - 56));
        ring.set_content_height(px(TILE - 56));
        ring.set_halign(gtk::Align::Center);
        ring.set_vexpand(true);
        let charge: Rc<RefCell<(u32, bool)>> = Rc::new(RefCell::new((0, false)));
        {
            let charge = charge.clone();
            ring.set_draw_func(move |_, cr, w, h| {
                let (p, c) = *charge.borrow();
                draw_battery(cr, w, h, p, c);
            });
        }
        let state = gtk::Label::new(None);
        state.add_css_class("widget-date");
        state.set_xalign(0.5);
        battery.append(&ring);
        battery.append(&state);
        battery.set_visible(false);

        let row = gtk::Box::new(gtk::Orientation::Horizontal, px(14));
        row.set_homogeneous(true);
        row.set_size_request(px(COLUMN), px(TILE));
        row.append(&clock);
        row.append(&battery);

        // ---- calendar
        let calendar = tile("widget-wide");
        let month = gtk::Label::new(None);
        month.add_css_class("cal-month");
        month.set_xalign(0.0);
        let grid = gtk::Grid::new();
        grid.set_column_homogeneous(true);
        grid.set_row_spacing(px(2) as u32);
        calendar.append(&month);
        calendar.append(&grid);
        let shown: Rc<Cell<(i32, i32, i32)>> = Rc::new(Cell::new((0, 0, 0)));
        let update_calendar: Rc<dyn Fn()> = {
            let (month, grid, shown) = (month.clone(), grid.clone(), shown.clone());
            Rc::new(move || {
                if let Ok(now) = glib::DateTime::now_local() {
                    let key = (now.year(), now.month(), now.day_of_month());
                    if shown.get() != key {
                        shown.set(key);
                        fill_calendar(&month, &grid, &now);
                    }
                }
            })
        };
        update_calendar();

        // ---- system monitor
        let system = tile("widget-wide");
        system.append(&caption("SYSTEM"));
        let (cpu_v, cpu_b) = meter(&system, "Processor", "cpu");
        let (mem_v, mem_b) = meter(&system, "Memory", "mem");
        let up = gtk::Label::new(None);
        up.add_css_class("widget-date");
        up.set_xalign(0.0);
        system.append(&up);
        let prev = Rc::new(Cell::new(sys::cpu_sample()));
        let update_system: Rc<dyn Fn()> = {
            let prev = prev.clone();
            Rc::new(move || {
                let (busy, total) = sys::cpu_sample();
                let (pb, pt) = prev.get();
                prev.set((busy, total));
                let pct = if total > pt { ((busy.saturating_sub(pb)) as f64 / (total - pt) as f64 * 100.0).clamp(0.0, 100.0) } else { 0.0 };
                cpu_v.set_label(&format!("{:.0}%", pct));
                cpu_b.set_fraction(pct / 100.0);
                let (tot, avail) = sys::memory_mb();
                let used = tot.saturating_sub(avail);
                mem_v.set_label(&format!("{used} / {tot} MB"));
                mem_b.set_fraction(if tot > 0 { used as f64 / tot as f64 } else { 0.0 });
                let s = sys::uptime_secs();
                up.set_label(&format!("Running for {}", if s >= 3600 { format!("{} h {} min", s / 3600, s % 3600 / 60) } else { format!("{} min", s / 60) }));
            })
        };
        update_system();

        col.append(&row);
        col.append(&calendar);
        col.append(&system);
        win.set_child(Some(&col));
        let targets: Vec<gtk::Widget> = vec![clock.clone().upcast(), battery.clone().upcast(), calendar.clone().upcast(), system.clone().upcast()];
        avyx_ui::glass::attach(&win, &targets, px(22));

        // timers stop by themselves when the window is gone; hidden widgets are not refreshed
        let (weak, d2, c2) = (win.downgrade(), dial.clone(), clock.clone());
        glib::timeout_add_seconds_local(1, move || match weak.upgrade() {
            Some(_) => {
                if c2.is_visible() {
                    d2.queue_draw();
                }
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        let (weak, uc, cal2) = (win.downgrade(), update_calendar, calendar.clone());
        glib::timeout_add_seconds_local(30, move || match weak.upgrade() {
            Some(_) => {
                if cal2.is_visible() {
                    uc();
                }
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        let (weak, us, s2) = (win.downgrade(), update_system, system.clone());
        glib::timeout_add_seconds_local(2, move || match weak.upgrade() {
            Some(_) => {
                if s2.is_visible() {
                    us();
                }
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });

        let has_battery = Rc::new(Cell::new(false));
        let w = Widgets { win, row, clock, battery, calendar, system, has_battery };
        // the battery is read in the background (sysfs can be slow on old machines), now and every 20 seconds
        let refresh: Rc<dyn Fn()> = {
            let (ring, state, charge, has) = (ring.clone(), state.clone(), charge.clone(), w.has_battery.clone());
            let (battery, win) = (w.battery.clone(), w.win.clone());
            let row = w.row.clone();
            Rc::new(move || {
                let (ring, state, charge, has) = (ring.clone(), state.clone(), charge.clone(), has.clone());
                let (battery, win, row) = (battery.clone(), win.clone(), row.clone());
                bg(read_battery, move |b| match b {
                    Some((pct, charging, status)) => {
                        *charge.borrow_mut() = (pct, charging);
                        state.set_label(battery_caption(&status, pct));
                        ring.queue_draw();
                        has.set(true);
                        if config::settings().lock().unwrap().get_bool("widget_battery", true) {
                            battery.set_visible(true);
                            row.set_visible(true);
                            win.present();
                        }
                    }
                    None => {
                        has.set(false);
                        battery.set_visible(false);
                    }
                });
            })
        };
        refresh();
        let (weak, rf) = (w.win.downgrade(), refresh);
        glib::timeout_add_seconds_local(20, move || match weak.upgrade() {
            Some(_) => {
                rf();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        w.apply();
        w
    }

    /// Shows or hides each widget according to the settings (the settings file has been re-read before this is called).
    pub fn apply(&self) {
        let (c, b, cal, s) = {
            let st = config::settings().lock().unwrap();
            (st.get_bool("widget_clock", true), st.get_bool("widget_battery", true), st.get_bool("widget_calendar", true), st.get_bool("widget_system", false))
        };
        let b = b && self.has_battery.get();
        self.clock.set_visible(c);
        self.battery.set_visible(b);
        self.row.set_visible(c || b);
        self.calendar.set_visible(cal);
        self.system.set_visible(s);
        if c || b || cal || s {
            self.win.present();
        } else {
            self.win.set_visible(false);
        }
    }
}
