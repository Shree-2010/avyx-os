//! Motion: the small animations of the desktop (windows, menus and the launcher fade, the dock eases). Every animation
//! runs on a glib timer with one step per frame (16 ms) and ends exactly on its last value.
//!
//! Window open/close inside the compositor (scaling, the minimise "genie") is not done here: only the compositor can move
//! a toplevel window. In tests (`AVYX_TEST`) every animation runs six times slower so that the lab can photograph it
//! half way.
use gtk::glib;
use gtk::glib::object::ObjectType;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

thread_local! {
    static NEXT: Cell<u64> = const { Cell::new(0) };
    static LATEST: RefCell<HashMap<usize, u64>> = RefCell::new(HashMap::new());
}

/// Slows down for the lab's photographs.
fn scaled(ms: u64) -> u64 {
    if avyx_core::config::is_test() {
        ms * 6
    } else {
        ms
    }
}

/// Fast at the start, settling at the end (windows and menus appearing).
pub fn ease_out(t: f64) -> f64 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Slow at the start, quick at the end (things leaving).
pub fn ease_in(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t
}

/// Calls `step(t)` with `t` going from 0 to 1 over `ms` milliseconds (the last call has exactly 1.0), then `done`.
pub fn animate(ms: u64, mut step: impl FnMut(f64) + 'static, done: impl FnOnce() + 'static) {
    let ms = scaled(ms).max(1);
    let start = Instant::now();
    let mut done = Some(done);
    glib::timeout_add_local(Duration::from_millis(16), move || {
        let t = (start.elapsed().as_secs_f64() * 1000.0 / ms as f64).min(1.0);
        step(t);
        if t >= 1.0 {
            if let Some(d) = done.take() {
                d();
            }
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}

/// The newest animation of a widget wins: an older one that is still running stops touching it.
fn claim(w: &gtk::Widget) -> u64 {
    let id = NEXT.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    LATEST.with(|m| m.borrow_mut().insert(w.as_ptr() as usize, id));
    id
}

fn is_current(w: &gtk::Widget, id: u64) -> bool {
    LATEST.with(|m| m.borrow().get(&(w.as_ptr() as usize)) == Some(&id))
}

/// Fades a widget (a window, a menu) in from transparent.
pub fn fade_in(w: &impl IsA<gtk::Widget>, ms: u64) {
    let w = w.upcast_ref::<gtk::Widget>().clone();
    let id = claim(&w);
    w.set_opacity(0.0);
    let weak = w.downgrade();
    animate(
        ms,
        move |t| {
            if let Some(w) = weak.upgrade() {
                if is_current(&w, id) {
                    w.set_opacity(ease_out(t));
                }
            }
        },
        || {},
    );
}

/// Fades a widget out from its current opacity, then calls `done` (unless a newer animation took the widget over).
pub fn fade_out(w: &impl IsA<gtk::Widget>, ms: u64, done: impl FnOnce() + 'static) {
    let w = w.upcast_ref::<gtk::Widget>().clone();
    let id = claim(&w);
    let from = w.opacity().clamp(0.0, 1.0);
    let (a, b) = (w.downgrade(), w.downgrade());
    animate(
        ms,
        move |t| {
            if let Some(w) = a.upgrade() {
                if is_current(&w, id) {
                    w.set_opacity(from * (1.0 - ease_in(t)));
                }
            }
        },
        move || {
            if let Some(w) = b.upgrade() {
                if is_current(&w, id) {
                    done();
                }
            }
        },
    );
}
