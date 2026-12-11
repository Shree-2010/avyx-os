//! Auto-hide for the top bar and the dock (two separate switches in Settings → Dock & Menu bar).
//!
//! A bar that hides slides off its screen edge by moving its layer-shell margin and gives up its exclusive zone, so
//! windows can use the whole screen. A thin transparent strip (2 px) on the screen edge brings it back when the
//! pointer touches the edge. The bar hides again after the pointer has been away for a moment, unless a menu or panel
//! of the shell is open.
use avyx_core::config;
use avyx_ui::gtk::{self, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// Height of the sensor strip on the screen edge.
const STRIP: i32 = 2;
/// How often the hide timer looks at the pointer.
const TICK_MS: u64 = 120;
/// Ticks without the pointer on the bar (and without an open menu) before it hides: about 0.8 s.
const IDLE_TICKS: u32 = 7;
/// Ticks the bars stay up after the shell starts, so the desktop is seen once before they tuck away.
const START_TICKS: u32 = 25;
/// Slide animation: 11 steps of 16 ms, ease-out.
const STEPS: u32 = 11;

struct Inner {
    win: gtk::Window,
    strip: gtk::Window,
    edge: Edge,
    /// layer-shell margin while the bar is shown
    base: i32,
    /// exclusive zone while the bar is shown and auto-hide is off
    zone: Box<dyn Fn(&gtk::Window) -> i32>,
    enabled: Cell<bool>,
    shown: Cell<bool>,
    /// how far the bar has slid out of the screen, in px (0 = shown)
    off: Cell<i32>,
    inside: Cell<bool>,
    idle: Cell<u32>,
    hold: Cell<u32>,
    anim: RefCell<Option<glib::SourceId>>,
}

#[derive(Clone)]
pub struct AutoHide(Rc<Inner>);

impl AutoHide {
    /// `win` is the bar, `edge` the screen edge it sits on, `base` its margin from that edge, `zone` the exclusive zone
    /// it keeps while it does not hide.
    pub fn new(app: &gtk::Application, win: &gtk::Window, edge: Edge, base: i32, zone: impl Fn(&gtk::Window) -> i32 + 'static) -> Self {
        let strip = layer_window(app, "avyx-edge", Layer::Top, &[edge, Edge::Left, Edge::Right], -1, KeyboardMode::None);
        let sensor = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        sensor.set_size_request(1, STRIP);
        strip.set_default_size(1, STRIP);
        strip.set_child(Some(&sensor));
        strip.add_css_class("edge-strip");
        let inner = Rc::new(Inner {
            win: win.clone(),
            strip,
            edge,
            base,
            zone: Box::new(zone),
            enabled: Cell::new(false),
            shown: Cell::new(true),
            off: Cell::new(0),
            inside: Cell::new(false),
            idle: Cell::new(0),
            hold: Cell::new(START_TICKS),
            anim: RefCell::new(None),
        });
        let ah = AutoHide(inner);

        // pointer on the bar keeps it up
        let m = gtk::EventControllerMotion::new();
        let i = ah.0.clone();
        m.connect_enter(move |_, _, _| i.inside.set(true));
        let i = ah.0.clone();
        m.connect_leave(move |_| i.inside.set(false));
        win.add_controller(m);

        // pointer on the screen edge brings it back
        let m = gtk::EventControllerMotion::new();
        let a = ah.clone();
        m.connect_enter(move |_, _, _| a.show());
        let a = ah.clone();
        m.connect_motion(move |_, _, _| a.show());
        ah.0.strip.add_controller(m);

        let weak = Rc::downgrade(&ah.0);
        glib::timeout_add_local(Duration::from_millis(TICK_MS), move || match weak.upgrade() {
            Some(i) => {
                AutoHide(i).tick();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        ah
    }

    /// Switch auto-hide on or off (called with the saved setting at start and after every settings change).
    pub fn set_enabled(&self, on: bool) {
        let i = &self.0;
        if i.enabled.get() == on {
            return;
        }
        i.enabled.set(on);
        self.stop_anim();
        if on {
            i.win.set_exclusive_zone(0);
            i.hold.set(START_TICKS.min(10));
        } else {
            i.off.set(0);
            i.shown.set(true);
            i.win.set_margin(i.edge, i.base);
            i.win.set_exclusive_zone((i.zone)(&i.win));
            i.strip.set_visible(false);
        }
    }

    /// Bring the bar up now and keep it up for `secs` seconds (the `reveal` shell command; also used by the tests).
    pub fn reveal(&self, secs: u32) {
        self.0.hold.set(secs * 1000 / TICK_MS as u32);
        eprintln!("autohide[{}]: reveal {secs} s (enabled {}, shown {})", self.name(), self.0.enabled.get(), self.0.shown.get());
        self.show();
    }

    /// Hide the bar now (the `conceal` shell command; tests).
    pub fn conceal(&self) {
        if self.0.enabled.get() {
            self.0.hold.set(0);
            self.0.inside.set(false);
            self.slide(false);
        }
    }

    fn name(&self) -> &'static str {
        if matches!(self.0.edge, Edge::Top) { "top" } else { "bottom" }
    }

    pub fn is_shown(&self) -> bool {
        self.0.shown.get()
    }

    pub fn is_enabled(&self) -> bool {
        self.0.enabled.get()
    }

    fn show(&self) {
        let i = &self.0;
        i.idle.set(0);
        if i.enabled.get() && !i.shown.get() {
            self.slide(true);
        }
    }

    fn tick(&self) {
        let i = &self.0;
        if !i.enabled.get() || !i.shown.get() {
            return;
        }
        if i.hold.get() > 0 {
            i.hold.set(i.hold.get() - 1);
            i.idle.set(0);
            return;
        }
        if i.inside.get() || avyx_ui::glass::popovers_open() || crate::shell::is_locked() {
            i.idle.set(0);
            return;
        }
        i.idle.set(i.idle.get() + 1);
        if i.idle.get() >= IDLE_TICKS {
            self.slide(false);
        }
    }

    fn stop_anim(&self) {
        if let Some(id) = self.0.anim.borrow_mut().take() {
            id.remove();
        }
    }

    /// Distance the bar slides out. One pixel row stays on the screen on purpose: the compositor only sends frame
    /// callbacks to surfaces that are visible on an output, and a bar that is entirely off the screen would stop
    /// redrawing and never come back (the edge strip, which is 2 px high, covers that row).
    fn span(&self) -> i32 {
        let i = &self.0;
        i.base + i.win.height().max(i.win.default_size().1).max(2) - 1
    }

    fn slide(&self, show: bool) {
        let i = self.0.clone();
        if i.shown.get() == show && i.anim.borrow().is_none() {
            return;
        }
        self.stop_anim();
        eprintln!("autohide[{}]: {} (off {} of {})", self.name(), if show { "show" } else { "hide" }, i.off.get(), self.span());
        i.shown.set(show);
        if show {
            i.strip.set_visible(false);
        }
        let span = self.span();
        let from = i.off.get();
        let to = if show { 0 } else { span };
        if from == to {
            self.finish(show);
            return;
        }
        let step = Rc::new(Cell::new(0u32));
        let me = self.clone();
        let id = glib::timeout_add_local(Duration::from_millis(16), move || {
            let n = step.get() + 1;
            step.set(n);
            let t = (n as f64 / STEPS as f64).min(1.0);
            let e = 1.0 - (1.0 - t).powi(3);
            let v = from + ((to - from) as f64 * e).round() as i32;
            let i = &me.0;
            i.off.set(v);
            i.win.set_margin(i.edge, i.base - v);
            if n >= STEPS {
                *i.anim.borrow_mut() = None;
                me.finish(show);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
        *i.anim.borrow_mut() = Some(id);
    }

    fn finish(&self, show: bool) {
        let i = &self.0;
        i.off.set(if show { 0 } else { self.span() });
        i.win.set_margin(i.edge, i.base - i.off.get());
        if !show && i.enabled.get() {
            i.strip.present();
        }
    }
}

/// Settings switch for each bar. Auto-hide is on by default for both.
pub fn wanted(key: &str) -> bool {
    if std::env::var_os("AVYX_NO_AUTOHIDE").is_some() {
        return false;
    }
    config::settings().lock().map(|s| s.get_bool(key, true)).unwrap_or(true)
}
