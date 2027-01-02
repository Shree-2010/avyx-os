//! Auto-hide for the Dock (a switch in Settings → Dock & Menu Bar). The top bar never hides.
//!
//! A Dock that hides fades out and its window is unmapped, which also gives up its exclusive zone, so windows can use
//! the whole screen. A thin transparent strip (2 px) on the bottom screen edge brings it back when the pointer touches
//! the edge; the Dock hides again after the pointer has been away for a moment, unless a menu or panel of the shell
//! is open. (The layer-shell margin is never changed after the window is created: a margin change needs a commit that
//! a window which is partly off the screen may never make, which kept the first version of this from coming back.)
use avyx_core::config;
use avyx_ui::gtk::{self, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Height of the sensor strip on the screen edge.
const STRIP: i32 = 2;
/// How often the hide timer looks at the pointer.
const TICK_MS: u64 = 120;
/// Ticks without the pointer on the Dock (and without an open menu) before it hides: about 0.8 s.
const IDLE_TICKS: u32 = 7;
/// Ticks the Dock stays up after the shell starts, so the desktop is seen once before it tucks away.
const START_TICKS: u32 = 25;
/// Fade: 8 steps of 16 ms.
const STEPS: u32 = 8;
/// A pointer that was resting on the edge when the strip appeared must not bring the Dock straight back.
const STRIP_SETTLE: Duration = Duration::from_millis(500);

struct Inner {
    win: gtk::Window,
    strip: gtk::Window,
    /// exclusive zone while the Dock is shown and auto-hide is off
    zone: i32,
    enabled: Cell<bool>,
    shown: Cell<bool>,
    inside: Cell<bool>,
    idle: Cell<u32>,
    hold: Cell<u32>,
    mapped_at: Cell<Option<Instant>>,
    anim: RefCell<Option<glib::SourceId>>,
}

#[derive(Clone)]
pub struct AutoHide(Rc<Inner>);

impl AutoHide {
    /// `win` is the Dock, `zone` the exclusive zone it keeps while it does not hide.
    pub fn new(app: &gtk::Application, win: &gtk::Window, zone: i32) -> Self {
        let strip = layer_window(app, "avyx-edge", Layer::Top, &[Edge::Bottom, Edge::Left, Edge::Right], -1, KeyboardMode::None);
        let sensor = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        sensor.set_size_request(1, STRIP);
        sensor.set_hexpand(true);
        if config::is_test() {
            // tests: the strip is drawn (a thin red line) so that the screenshots show where it is
            sensor.add_css_class("edge-sensor-test");
        }
        strip.connect_map(|_| eprintln!("autohide: edge strip mapped"));
        strip.set_default_size(1, STRIP);
        strip.set_child(Some(&sensor));
        strip.add_css_class("edge-strip");
        let inner = Rc::new(Inner {
            win: win.clone(),
            strip,
            zone,
            enabled: Cell::new(false),
            shown: Cell::new(true),
            inside: Cell::new(false),
            idle: Cell::new(0),
            hold: Cell::new(START_TICKS),
            mapped_at: Cell::new(None),
            anim: RefCell::new(None),
        });
        let ah = AutoHide(inner);

        // pointer on the Dock keeps it up
        let m = gtk::EventControllerMotion::new();
        let i = ah.0.clone();
        m.connect_enter(move |_, _, _| i.inside.set(true));
        let i = ah.0.clone();
        m.connect_leave(move |_| i.inside.set(false));
        win.add_controller(m);

        // pointer on the screen edge brings it back
        let m = gtk::EventControllerMotion::new();
        let a = ah.clone();
        m.connect_enter(move |_, _, _| a.edge_touched("enter"));
        let a = ah.clone();
        m.connect_motion(move |_, _, _| a.edge_touched("motion"));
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
            avyx_ui::layer::exclusive(&i.win, 0);
            i.hold.set(START_TICKS.min(10));
        } else {
            i.shown.set(true);
            i.win.set_opacity(1.0);
            avyx_ui::layer::exclusive(&i.win, i.zone);
            if crate::dock::active() {
                i.win.present();
            }
            i.strip.set_visible(false);
        }
    }

    /// Bring the Dock up now and keep it up for `secs` seconds (the `reveal` shell command; also used by the tests).
    pub fn reveal(&self, secs: u32) {
        self.0.hold.set(secs * 1000 / TICK_MS as u32);
        eprintln!("autohide: reveal {secs} s (enabled {}, shown {})", self.0.enabled.get(), self.0.shown.get());
        self.show();
    }

    /// Hide the Dock now (the `conceal` shell command; tests).
    pub fn conceal(&self) {
        if self.0.enabled.get() {
            self.0.hold.set(0);
            self.0.inside.set(false);
            self.hide();
        }
    }

    pub fn is_shown(&self) -> bool {
        self.0.shown.get()
    }

    pub fn is_enabled(&self) -> bool {
        self.0.enabled.get()
    }

    fn edge_touched(&self, what: &str) {
        let i = &self.0;
        let settled = i.mapped_at.get().map(|t| t.elapsed() >= STRIP_SETTLE).unwrap_or(true);
        eprintln!("autohide: pointer on the edge strip ({what}, settled {settled})");
        if settled {
            self.show();
        }
    }

    fn show(&self) {
        let i = &self.0;
        i.idle.set(0);
        if !i.enabled.get() || i.shown.get() {
            return;
        }
        eprintln!("autohide: show");
        self.stop_anim();
        i.shown.set(true);
        i.inside.set(false);
        i.mapped_at.set(None);
        i.strip.set_visible(false);
        i.win.set_opacity(0.0);
        i.win.present();
        self.fade(true);
    }

    fn hide(&self) {
        let i = &self.0;
        if !i.enabled.get() || !i.shown.get() {
            return;
        }
        eprintln!("autohide: hide");
        self.stop_anim();
        i.shown.set(false);
        self.fade(false);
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
            self.hide();
        }
    }

    fn stop_anim(&self) {
        if let Some(id) = self.0.anim.borrow_mut().take() {
            id.remove();
        }
    }

    /// Fade the Dock in or out; after a fade-out the window is unmapped and the edge strip takes over.
    fn fade(&self, show: bool) {
        let step = Rc::new(Cell::new(0u32));
        let me = self.clone();
        let id = glib::timeout_add_local(Duration::from_millis(16), move || {
            let n = step.get() + 1;
            step.set(n);
            let t = (n as f64 / STEPS as f64).min(1.0);
            let i = &me.0;
            i.win.set_opacity(if show { t } else { 1.0 - t });
            if n >= STEPS {
                *i.anim.borrow_mut() = None;
                if show {
                    i.win.set_opacity(1.0);
                } else if i.enabled.get() && !i.shown.get() {
                    i.win.set_visible(false);
                    i.inside.set(false);
                    i.mapped_at.set(Some(Instant::now()));
                    i.strip.present();
                }
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
        *self.0.anim.borrow_mut() = Some(id);
    }
}

/// Settings switch for the Dock. Auto-hide is on by default.
pub fn wanted(key: &str) -> bool {
    // (on an X11 desktop the Dock stays where it is: its window cannot leave and come back the way a layer surface does)
    if std::env::var_os("AVYX_NO_AUTOHIDE").is_some() || avyx_ui::x11::is_x11() {
        return false;
    }
    config::settings().lock().map(|s| s.get_bool(key, true)).unwrap_or(true)
}
