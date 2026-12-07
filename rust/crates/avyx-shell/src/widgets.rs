//! Desktop widgets: a clock and a small system monitor, shown on the desktop below the windows. Both read real data
//! (the clock from the system time, the monitor from /proc). Settings switches each one on or off.
use crate::toast::MarginExt;
use avyx_core::config::{self, px};
use avyx_core::sys;
use avyx_ui::gtk::{self, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use std::cell::Cell;
use std::rc::Rc;

pub struct Widgets {
    win: gtk::Window,
    clock: gtk::Box,
    system: gtk::Box,
}

fn card() -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, px(6));
    b.add_css_class("widget-card");
    b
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

impl Widgets {
    pub fn new(app: &gtk::Application) -> Self {
        let win = layer_window(app, "avyx-widgets", Layer::Bottom, &[Edge::Top, Edge::Right], -1, KeyboardMode::None);
        win.set_margin_top_compat(px(54));
        win.set_margin_right_compat(px(26));
        win.add_css_class("widgets");
        let col = gtk::Box::new(gtk::Orientation::Vertical, px(14));
        col.set_halign(gtk::Align::End);
        col.set_valign(gtk::Align::Start);

        // ---- clock
        let clock = card();
        let time = gtk::Label::new(None);
        time.add_css_class("widget-time");
        time.set_xalign(0.0);
        let date = gtk::Label::new(None);
        date.add_css_class("widget-date");
        date.set_xalign(0.0);
        clock.append(&time);
        clock.append(&date);
        let update_clock: Rc<dyn Fn()> = {
            let (time, date) = (time.clone(), date.clone());
            Rc::new(move || {
                if let Ok(now) = glib::DateTime::now_local() {
                    let h24 = config::settings().lock().unwrap().get_bool("clock24", false);
                    if let Ok(s) = now.format(if h24 { "%H:%M" } else { "%-I:%M" }) {
                        time.set_label(&s);
                    }
                    if let Ok(s) = now.format("%A, %-d %B") {
                        date.set_label(&s);
                    }
                }
            })
        };
        update_clock();

        // ---- system monitor
        let system = card();
        let title = gtk::Label::new(Some("SYSTEM"));
        title.add_css_class("widget-caption");
        title.set_xalign(0.0);
        system.append(&title);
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

        col.append(&clock);
        col.append(&system);
        win.set_child(Some(&col));
        avyx_ui::glass::attach(&win, &[clock.clone().upcast::<gtk::Widget>(), system.clone().upcast::<gtk::Widget>()], px(22));

        // timers stop by themselves when the window is gone; hidden widgets are not refreshed
        let (weak, uc, c2) = (win.downgrade(), update_clock, clock.clone());
        glib::timeout_add_seconds_local(5, move || match weak.upgrade() {
            Some(_) => {
                if c2.is_visible() {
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

        let w = Widgets { win, clock, system };
        w.apply();
        w
    }

    /// Shows or hides each widget according to the settings (the settings file has been re-read before this is called).
    pub fn apply(&self) {
        let (c, s) = {
            let st = config::settings().lock().unwrap();
            (st.get_bool("widget_clock", true), st.get_bool("widget_system", true))
        };
        self.clock.set_visible(c);
        self.system.set_visible(s);
        if c || s {
            self.win.present();
        } else {
            self.win.set_visible(false);
        }
    }
}
