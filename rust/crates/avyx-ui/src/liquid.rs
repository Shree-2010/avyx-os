//! AVYX Liquid, the controls: sliders, switches and progress bars that are made of liquid, and a ripple that spreads from
//! every click.
//!
//! * The slider is a tube. What is filled is liquid: its surface is a wave that sloshes when the value changes and
//!   settles again, and the end of it is a droplet that stretches while it moves and wobbles into place.
//! * The switch is a droplet in a tube: when it moves, the liquid floods the tube from the droplet.
//! * The progress bar is a tube that fills with liquid whose surface keeps moving.
//!
//! Every control is a normal GTK control (input, keyboard, screen reader) that is made invisible by the style sheet, with a
//! drawing layer over it that paints the liquid from the control's own value. The liquid moves with springs (it overshoots
//! and settles), only while something is moving: a control at rest costs nothing. The "Wave" slider of Settings scales
//! the motion; at 0 the controls are drawn still and never animate. Everything here is drawn by the program itself, so it
//! looks the same on every desktop and without a graphics chip.
use avyx_core::config::px;
use avyx_core::liquid as settings;
use gtk::cairo;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::f64::consts::{FRAC_PI_2, TAU};
use std::ops::Deref;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A control together with the container that holds it and the layer that draws its liquid. Put `root` into the layout;
/// the methods of the control itself (`set_value`, `connect_value_changed`, `set_fraction` ...) work on this value.
#[derive(Clone)]
pub struct Liquid<T> {
    pub root: gtk::Overlay,
    inner: T,
}

impl<T> Deref for Liquid<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.inner
    }
}

type Rgb = (f64, f64, f64);

/// The colour of the liquid, from the hue chosen in Settings (the system blue by default).
fn liquid_rgb() -> Rgb {
    settings::rgb(settings::current().hue)
}

fn amplitude() -> f64 {
    settings::current().wave as f64 / 100.0
}

/// How the controls are painted right now: the appearance, the colour of the liquid and how lively it is.
#[derive(Clone, Copy)]
struct Paint {
    light: bool,
    accent: Rgb,
    amp: f64,
}

impl Paint {
    fn now() -> Paint {
        Paint { light: crate::theme::is_light(), accent: liquid_rgb(), amp: amplitude() }
    }
}

// ------------------------------------------------------------------------------------------------ motion

#[derive(Clone, Copy)]
struct Spring {
    x: f64,
    v: f64,
}

impl Spring {
    /// One step of `dt` seconds towards `target` (stiffness `k`, damping `c`). Small sub-steps keep it stable.
    fn step(&mut self, target: f64, dt: f64, k: f64, c: f64) {
        let mut left = dt.clamp(0.0, 0.05);
        while left > 1e-6 {
            let h = left.min(1.0 / 240.0);
            let a = k * (target - self.x) - c * self.v;
            self.v += a * h;
            self.x += self.v * h;
            left -= h;
        }
    }

    fn at_rest(&self, target: f64) -> bool {
        (self.x - target).abs() < 0.0008 && self.v.abs() < 0.01
    }
}

/// What a liquid control looks like right now. Shared by the step function (which moves it) and the drawing function.
struct Look {
    /// Where the droplet is, as a fraction of its travel (a spring: it overshoots and settles).
    pos: Cell<f64>,
    /// How fast it moves, in travels per second.
    vel: Cell<f64>,
    /// How agitated the surface is, 0 (calm) to 1.
    slosh: Cell<f64>,
    /// The running position of the wave.
    phase: Cell<f64>,
    hover: Cell<bool>,
    focus: Cell<bool>,
    /// The value the control has, as a fraction (0 to 1).
    target: Cell<f64>,
}

impl Look {
    fn new(frac: f64) -> Rc<Look> {
        Rc::new(Look { pos: Cell::new(frac), vel: Cell::new(0.0), slosh: Cell::new(0.0), phase: Cell::new(0.0), hover: Cell::new(false), focus: Cell::new(false), target: Cell::new(frac) })
    }

    /// Moves the liquid by `dt` seconds. Returns true while anything is still moving (the caller draws again).
    fn advance(&self, dt: f64, amp: f64) -> bool {
        let target = self.target.get();
        if amp <= 0.0 {
            self.pos.set(target);
            self.vel.set(0.0);
            self.slosh.set(0.0);
            return false;
        }
        let mut s = Spring { x: self.pos.get(), v: self.vel.get() };
        s.step(target, dt, 430.0, 27.0);
        self.pos.set(s.x);
        self.vel.set(s.v);
        // the surface is agitated by the speed of the droplet and calms down by itself
        let calm = self.slosh.get() * (-dt * 2.4).exp();
        let mut slosh = calm.max((s.v.abs() / 1.4).min(1.0));
        if self.hover.get() {
            slosh = slosh.max(0.26);
        }
        self.slosh.set(slosh);
        self.phase.set((self.phase.get() + dt * (2.6 + 9.0 * slosh)) % (TAU * 64.0));
        !s.at_rest(target) || slosh > 0.012 || self.hover.get()
    }
}

/// Starts (or keeps running) the animation of `area`: `step(dt)` is called every frame while it returns true, then the
/// timer stops. The returned function starts it again.
fn driver(area: &gtk::DrawingArea, step: impl Fn(f64) -> bool + 'static) -> Rc<dyn Fn()> {
    let running = Rc::new(Cell::new(false));
    let step = Rc::new(step);
    let weak = area.downgrade();
    Rc::new(move || {
        if running.replace(true) {
            return;
        }
        let (running, step, weak) = (running.clone(), step.clone(), weak.clone());
        let last = Cell::new(Instant::now());
        let _ = glib::timeout_add_local(Duration::from_millis(16), move || {
            let Some(area) = weak.upgrade() else {
                running.set(false);
                return glib::ControlFlow::Break;
            };
            let now = Instant::now();
            let dt = now.duration_since(last.get()).as_secs_f64();
            last.set(now);
            let again = step(dt);
            area.queue_draw();
            if again {
                glib::ControlFlow::Continue
            } else {
                running.set(false);
                glib::ControlFlow::Break
            }
        });
    })
}

// ------------------------------------------------------------------------------------------------ drawing helpers

fn rgba(cr: &cairo::Context, c: Rgb, a: f64) {
    cr.set_source_rgba(c.0, c.1, c.2, a);
}

/// A tube: a rectangle with round ends.
fn capsule(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64) {
    let r = (h / 2.0).min(w / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, FRAC_PI_2);
    cr.arc(x + r, y + r, r, FRAC_PI_2, 3.0 * FRAC_PI_2);
    cr.close_path();
}

/// A gradient from the top to the bottom of a tube.
fn vertical(y0: f64, y1: f64, stops: &[(f64, Rgb, f64)]) -> cairo::LinearGradient {
    let g = cairo::LinearGradient::new(0.0, y0, 0.0, y1);
    for (o, c, a) in stops {
        g.add_color_stop_rgba(*o, c.0, c.1, c.2, *a);
    }
    g
}

/// The stops of the liquid: bright on its surface, the colour in the middle, deeper at the bottom.
fn liquid_stops(c: Rgb) -> [(f64, Rgb, f64); 3] {
    [(0.0, settings::shade(c, 0.46), 1.0), (0.42, settings::shade(c, 0.10), 1.0), (1.0, settings::shade(c, -0.20), 1.0)]
}

/// The tube itself: its colour and a soft shadow on the inside of its top edge. Leaves the tube as the clip.
fn draw_tube(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, light: bool) {
    capsule(cr, x, y, w, h);
    if light {
        rgba(cr, (0.0, 0.0, 0.0), 0.13);
    } else {
        rgba(cr, (1.0, 1.0, 1.0), 0.17);
    }
    let _ = cr.fill_preserve();
    cr.clip();
    let g = vertical(y, y + h, &[(0.0, (0.0, 0.0, 0.0), if light { 0.20 } else { 0.38 }), (0.55, (0.0, 0.0, 0.0), 0.0)]);
    let _ = cr.set_source(&g);
    let _ = cr.paint();
}

/// The height of the liquid's surface at `x`: two waves that run along the tube.
fn surface(x: f64, level: f64, a: f64, wl: f64, phase: f64) -> f64 {
    level + a * ((x / wl) * TAU - phase).sin() + 0.45 * a * ((x / (wl * 0.62)) * TAU + phase * 1.37).sin()
}

/// A droplet: soft shadow, a body that is bright where the light hits it, a shine on top and a rim.
fn draw_drop(cr: &cairo::Context, x: f64, cy: f64, rx: f64, ry: f64, body: Rgb, pearl: bool, light: bool) {
    // the shadow under it
    let _ = cr.save();
    cr.translate(x, cy + ry * 0.78);
    cr.scale(rx * 1.05, ry * 0.5);
    let g = cairo::RadialGradient::new(0.0, 0.0, 0.0, 0.0, 0.0, 1.0);
    let sh = settings::shade(body, -0.6);
    g.add_color_stop_rgba(0.0, sh.0, sh.1, sh.2, if light { 0.34 } else { 0.55 });
    g.add_color_stop_rgba(1.0, sh.0, sh.1, sh.2, 0.0);
    let _ = cr.set_source(&g);
    cr.arc(0.0, 0.0, 1.0, 0.0, TAU);
    let _ = cr.fill();
    let _ = cr.restore();
    // the body
    let _ = cr.save();
    cr.translate(x, cy);
    cr.scale(rx, ry);
    let g = cairo::RadialGradient::new(-0.30, -0.38, 0.05, 0.0, 0.0, 1.06);
    if pearl {
        g.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 1.0);
        g.add_color_stop_rgba(0.55, 0.96, 0.975, 1.0, 1.0);
        let e = settings::shade(body, 0.55);
        g.add_color_stop_rgba(1.0, e.0, e.1, e.2, 1.0);
    } else {
        g.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.98);
        let m = settings::shade(body, 0.60);
        g.add_color_stop_rgba(0.38, m.0, m.1, m.2, 0.97);
        g.add_color_stop_rgba(1.0, body.0, body.1, body.2, 1.0);
    }
    let _ = cr.set_source(&g);
    cr.arc(0.0, 0.0, 1.0, 0.0, TAU);
    let _ = cr.fill_preserve();
    let _ = cr.restore();
    cr.set_line_width(1.0);
    rgba(cr, settings::shade(body, -0.45), if pearl { 0.35 } else { 0.55 });
    let _ = cr.stroke();
    // the shine
    let _ = cr.save();
    cr.translate(x - rx * 0.30, cy - ry * 0.46);
    cr.scale(rx * 0.44, ry * 0.21);
    let g = cairo::RadialGradient::new(0.0, 0.0, 0.0, 0.0, 0.0, 1.0);
    g.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.95);
    g.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
    let _ = cr.set_source(&g);
    cr.arc(0.0, 0.0, 1.0, 0.0, TAU);
    let _ = cr.fill();
    let _ = cr.restore();
}

// ------------------------------------------------------------------------------------------------ slider

fn draw_slider(cr: &cairo::Context, w: i32, h: i32, look: &Look, focus_ring: bool, paint: &Paint) {
    let (w, h) = (w as f64, h as f64);
    let (light, accent, amp) = (paint.light, paint.accent, paint.amp);
    let kd = (px(22) as f64).min(h);
    let r = kd / 2.0;
    let th = (px(12) as f64).min(h);
    let cy = h / 2.0;
    let top = cy - th / 2.0;
    let travel = (w - kd).max(1.0);
    let x = r + look.pos.get().clamp(-0.04, 1.04) * travel;
    let slosh = look.slosh.get();

    // the tube and the liquid in it
    let _ = cr.save();
    draw_tube(cr, 0.0, top, w, th, light);
    let a = th * 0.21 * amp * (0.10 + 0.90 * slosh);
    let level = top + th * 0.15;
    let wl = th * 3.4;
    let phase = look.phase.get();
    cr.new_path();
    cr.move_to(-2.0, top + th + 2.0);
    let mut sx = -2.0;
    while sx < x {
        cr.line_to(sx, surface(sx, level, a, wl, phase));
        sx += 2.0;
    }
    cr.line_to(x, surface(x, level, a, wl, phase));
    cr.line_to(x, top + th + 2.0);
    cr.close_path();
    let g = vertical(top, top + th, &liquid_stops(accent));
    let _ = cr.set_source(&g);
    let _ = cr.fill();
    // the shine along the surface
    cr.new_path();
    cr.move_to(-2.0, surface(-2.0, level, a, wl, phase));
    let mut sx = 0.0;
    while sx < x {
        cr.line_to(sx, surface(sx, level, a, wl, phase));
        sx += 2.0;
    }
    cr.set_line_width(1.2);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.55);
    let _ = cr.stroke();
    let _ = cr.restore();

    // the droplet: it stretches along its way and is squeezed a little across
    let s = (look.vel.get().abs() / 1.6).min(1.0) * amp;
    let rx = r * (1.0 + 0.42 * s);
    let ry = r * (1.0 - 0.15 * s);
    draw_drop(cr, x, cy, rx, ry, accent, false, light);
    if focus_ring {
        cr.set_line_width(2.0);
        rgba(cr, accent, 0.55);
        cr.arc(x, cy, rx + 3.0, 0.0, TAU);
        let _ = cr.stroke();
    }
}

/// A slider made of liquid. It is a `gtk::Scale` (mouse, touch, keyboard, screen reader) whose looks are drawn over it.
pub fn slider(min: f64, max: f64, step: f64, value: f64) -> Liquid<gtk::Scale> {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, min, max, step);
    scale.set_value(value);
    scale.set_draw_value(false);
    scale.add_css_class("liquid-scale");
    let area = gtk::DrawingArea::new();
    area.set_can_target(false);
    area.set_can_focus(false);
    let root = gtk::Overlay::new();
    root.set_child(Some(&scale));
    root.add_overlay(&area);

    let frac_of = |adj: &gtk::Adjustment| -> f64 {
        let span = adj.upper() - adj.lower();
        if span <= 0.0 {
            0.0
        } else {
            ((adj.value() - adj.lower()) / span).clamp(0.0, 1.0)
        }
    };
    let look = Look::new(frac_of(&scale.adjustment()));
    {
        let (look, weak) = (look.clone(), scale.downgrade());
        area.set_draw_func(move |_, cr, w, h| {
            let (focus, usable) = weak.upgrade().map(|s| (s.has_visible_focus(), s.is_sensitive())).unwrap_or((false, true));
            if !usable {
                cr.push_group();
            }
            draw_slider(cr, w, h, &look, focus, &Paint::now());
            if !usable {
                let _ = cr.pop_group_to_source();
                let _ = cr.paint_with_alpha(0.45);
            }
        });
    }
    {
        let area = area.clone();
        scale.connect_sensitive_notify(move |_| area.queue_draw());
    }
    let kick = {
        let (look, weak) = (look.clone(), scale.downgrade());
        driver(&area, move |dt| {
            if let Some(s) = weak.upgrade() {
                look.target.set(frac_of(&s.adjustment()));
            }
            look.advance(dt, amplitude())
        })
    };
    {
        let (look, kick) = (look.clone(), kick.clone());
        scale.connect_value_changed(move |s| {
            look.target.set(frac_of(&s.adjustment()));
            kick();
        });
    }
    let motion = gtk::EventControllerMotion::new();
    {
        let (look, kick) = (look.clone(), kick.clone());
        motion.connect_enter(move |_, _, _| {
            look.hover.set(true);
            kick();
        });
    }
    {
        let (look, kick) = (look.clone(), kick.clone());
        motion.connect_leave(move |_| {
            look.hover.set(false);
            kick();
        });
    }
    scale.add_controller(motion);
    let focus = gtk::EventControllerFocus::new();
    {
        let (look, area) = (look.clone(), area.clone());
        focus.connect_enter(move |_| {
            look.focus.set(true);
            area.queue_draw();
        });
    }
    {
        let (look, area) = (look.clone(), area.clone());
        focus.connect_leave(move |_| {
            look.focus.set(false);
            area.queue_draw();
        });
    }
    scale.add_controller(focus);
    Liquid { root, inner: scale }
}

// ------------------------------------------------------------------------------------------------ switch

fn draw_switch(cr: &cairo::Context, w: i32, h: i32, look: &Look, focus_ring: bool, paint: &Paint) {
    let (w, h) = (w as f64, h as f64);
    let (light, accent, amp) = (paint.light, paint.accent, paint.amp);
    let pad = (h * 0.11).max(2.0);
    let kd = h - 2.0 * pad;
    let r = kd / 2.0;
    let cy = h / 2.0;
    let travel = (w - kd - 2.0 * pad).max(1.0);
    let pos = look.pos.get().clamp(-0.10, 1.10);
    let x = pad + r + pos * travel;
    let phase = look.phase.get();

    // the tube, and the liquid that floods it from the droplet
    let _ = cr.save();
    capsule(cr, 0.0, 0.0, w, h);
    if light {
        rgba(cr, (0.0, 0.0, 0.0), 0.17);
    } else {
        rgba(cr, (1.0, 1.0, 1.0), 0.22);
    }
    let _ = cr.fill_preserve();
    cr.clip();
    let flood = pos.clamp(0.0, 1.0);
    if flood > 0.004 {
        let rad = flood * (w + h) * 0.62;
        let n = 48;
        cr.new_path();
        for i in 0..=n {
            let t = i as f64 / n as f64 * TAU;
            let edge = rad * (1.0 + 0.07 * amp * look.slosh.get().max(0.2) * (5.0 * t + phase * 2.0).sin());
            let (px_, py_) = (x + edge * t.cos(), cy + edge * t.sin());
            if i == 0 {
                cr.move_to(px_, py_);
            } else {
                cr.line_to(px_, py_);
            }
        }
        cr.close_path();
        let g = vertical(0.0, h, &liquid_stops(accent));
        let _ = cr.set_source(&g);
        let _ = cr.fill();
    }
    let g = vertical(0.0, h, &[(0.0, (0.0, 0.0, 0.0), if light { 0.16 } else { 0.30 }), (0.5, (0.0, 0.0, 0.0), 0.0)]);
    let _ = cr.set_source(&g);
    let _ = cr.paint();
    let _ = cr.restore();

    // the droplet (a pearl in the liquid)
    let s = (look.vel.get().abs() / 3.0).min(1.0) * amp;
    let rx = r * (1.0 + 0.55 * s);
    let ry = r * (1.0 - 0.17 * s);
    draw_drop(cr, x, cy, rx, ry, accent, true, light);
    if focus_ring {
        cr.set_line_width(2.0);
        rgba(cr, accent, 0.55);
        capsule(cr, 1.0, 1.0, w - 2.0, h - 2.0);
        let _ = cr.stroke();
    }
}

/// A switch made of liquid. It is a `gtk::Switch`; the liquid is drawn over it.
pub fn switch(active: bool) -> Liquid<gtk::Switch> {
    let sw = gtk::Switch::new();
    sw.set_active(active);
    sw.add_css_class("liquid-switch");
    let area = gtk::DrawingArea::new();
    area.set_can_target(false);
    area.set_can_focus(false);
    let root = gtk::Overlay::new();
    root.set_child(Some(&sw));
    root.add_overlay(&area);
    let want = |s: &gtk::Switch| if s.is_active() { 1.0 } else { 0.0 };
    let look = Look::new(want(&sw));
    {
        let (look, weak) = (look.clone(), sw.downgrade());
        area.set_draw_func(move |_, cr, w, h| {
            let (focus, usable) = weak.upgrade().map(|s| (s.has_visible_focus(), s.is_sensitive())).unwrap_or((false, true));
            if !usable {
                cr.push_group();
            }
            draw_switch(cr, w, h, &look, focus, &Paint::now());
            if !usable {
                let _ = cr.pop_group_to_source();
                let _ = cr.paint_with_alpha(0.45);
            }
        });
    }
    {
        let area = area.clone();
        sw.connect_sensitive_notify(move |_| area.queue_draw());
    }
    let kick = {
        let (look, weak) = (look.clone(), sw.downgrade());
        driver(&area, move |dt| {
            if let Some(s) = weak.upgrade() {
                look.target.set(if s.is_active() { 1.0 } else { 0.0 });
            }
            // a switch is quick: the droplet crosses in a fifth of a second
            look.advance(dt * 1.25, amplitude())
        })
    };
    {
        let (look, kick) = (look.clone(), kick.clone());
        sw.connect_active_notify(move |s| {
            look.target.set(if s.is_active() { 1.0 } else { 0.0 });
            kick();
        });
    }
    let focus = gtk::EventControllerFocus::new();
    {
        let (look, area) = (look.clone(), area.clone());
        focus.connect_enter(move |_| {
            look.focus.set(true);
            area.queue_draw();
        });
    }
    {
        let (look, area) = (look.clone(), area.clone());
        focus.connect_leave(move |_| {
            look.focus.set(false);
            area.queue_draw();
        });
    }
    sw.add_controller(focus);
    Liquid { root, inner: sw }
}

// ------------------------------------------------------------------------------------------------ progress bar

fn draw_progress(cr: &cairo::Context, w: i32, h: i32, look: &Look, paint: &Paint) {
    let (w, h) = (w as f64, h as f64);
    let (light, accent, amp) = (paint.light, paint.accent, paint.amp);
    let r = h / 2.0;
    let _ = cr.save();
    draw_tube(cr, 0.0, 0.0, w, h, light);
    let frac = look.pos.get().clamp(0.0, 1.0);
    if frac > 0.002 {
        let xe = (frac * w).max(h);
        let a = h * 0.17 * amp;
        let level = h * 0.16;
        let wl = h * 3.6;
        let phase = look.phase.get();
        cr.new_path();
        cr.move_to(-2.0, h + 2.0);
        let mut sx = -2.0;
        while sx < xe - r {
            cr.line_to(sx, surface(sx, level, a, wl, phase));
            sx += 2.0;
        }
        cr.line_to(xe - r, h + 2.0);
        cr.close_path();
        // the end of the liquid is round, like the droplet of a slider
        cr.new_sub_path();
        cr.arc(xe - r, r, r, 0.0, TAU);
        let g = vertical(0.0, h, &liquid_stops(accent));
        let _ = cr.set_source(&g);
        let _ = cr.fill();
        cr.new_path();
        cr.move_to(-2.0, surface(-2.0, level, a, wl, phase));
        let mut sx = 0.0;
        while sx < xe - r {
            cr.line_to(sx, surface(sx, level, a, wl, phase));
            sx += 2.0;
        }
        cr.set_line_width(1.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.5);
        let _ = cr.stroke();
    }
    let _ = cr.restore();
}

/// A progress bar made of liquid. It is a `gtk::ProgressBar` (`set_fraction` works on the returned value); the surface of
/// the liquid keeps moving while the bar is on screen.
pub fn progress() -> Liquid<gtk::ProgressBar> {
    let bar = gtk::ProgressBar::new();
    bar.add_css_class("liquid-progress");
    bar.set_hexpand(true);
    let area = gtk::DrawingArea::new();
    area.set_can_target(false);
    area.set_can_focus(false);
    // the liquid is drawn under the bar, so the text of the bar ("42%") stays readable on top of it
    let root = gtk::Overlay::new();
    root.set_child(Some(&area));
    root.add_overlay(&bar);
    root.set_measure_overlay(&bar, true);
    let look = Look::new(bar.fraction());
    {
        let look = look.clone();
        area.set_draw_func(move |_, cr, w, h| draw_progress(cr, w, h, &look, &Paint::now()));
    }
    let kick = {
        let (look, weak) = (look.clone(), bar.downgrade());
        driver(&area, move |dt| {
            let Some(b) = weak.upgrade() else { return false };
            look.target.set(b.fraction().clamp(0.0, 1.0));
            // the fraction follows its value with a spring; the surface runs on while the bar is shown
            let amp = amplitude();
            let mut s = Spring { x: look.pos.get(), v: look.vel.get() };
            if amp <= 0.0 {
                s = Spring { x: look.target.get(), v: 0.0 };
            } else {
                s.step(look.target.get(), dt, 90.0, 15.0);
                look.phase.set((look.phase.get() + dt * 3.2) % (TAU * 64.0));
            }
            look.pos.set(s.x);
            look.vel.set(s.v);
            b.is_mapped() && (amp > 0.0 && b.fraction() < 1.0 || !s.at_rest(look.target.get()))
        })
    };
    {
        let kick = kick.clone();
        bar.connect_fraction_notify(move |_| kick());
    }
    {
        let kick = kick.clone();
        bar.connect_map(move |_| kick());
    }
    Liquid { root, inner: bar }
}

// ------------------------------------------------------------------------------------------------ ripples

struct Ripple {
    x: f64,
    y: f64,
    born: Instant,
}

const RIPPLE_SECONDS: f64 = 0.75;

/// The ripples of the clicks: each is `(x, y, seconds since the click)`. A ring that spreads and fades, a faint wash inside
/// it, and a second ring that follows.
fn draw_ripples(cr: &cairo::Context, w: i32, h: i32, drops: &[(f64, f64, f64)], accent: Rgb) {
    let reach = (px(70) as f64).min(w.min(h) as f64);
    for &(x, y, age) in drops {
        let t = (age / RIPPLE_SECONDS).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let a = (1.0 - t) * (1.0 - t);
        cr.set_line_width(2.0);
        rgba(cr, accent, 0.40 * a);
        cr.new_path();
        cr.arc(x, y, reach * ease, 0.0, TAU);
        let _ = cr.stroke_preserve();
        rgba(cr, accent, 0.10 * a);
        let _ = cr.fill();
        if t > 0.18 {
            let t2 = ((t - 0.18) / 0.82).clamp(0.0, 1.0);
            cr.set_line_width(1.4);
            rgba(cr, accent, 0.22 * (1.0 - t2) * (1.0 - t2));
            cr.new_path();
            cr.arc(x, y, reach * 0.82 * (1.0 - (1.0 - t2).powi(3)), 0.0, TAU);
            let _ = cr.stroke();
        }
    }
}

/// Lets a ripple spread from every click inside the window, over its content. The content of the window moves into an
/// overlay; clicks go on to it unchanged.
pub fn ripples(win: &impl IsA<gtk::Window>) {
    let win = win.upcast_ref::<gtk::Window>();
    let Some(content) = win.child() else { return };
    win.set_child(None::<&gtk::Widget>);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&content));
    let area = gtk::DrawingArea::new();
    area.set_can_target(false);
    area.set_can_focus(false);
    overlay.add_overlay(&area);
    win.set_child(Some(&overlay));

    let drops: Rc<RefCell<Vec<Ripple>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let drops = drops.clone();
        area.set_draw_func(move |_, cr, w, h| {
            let ages: Vec<(f64, f64, f64)> = drops.borrow().iter().map(|d| (d.x, d.y, d.born.elapsed().as_secs_f64())).collect();
            draw_ripples(cr, w, h, &ages, liquid_rgb());
        });
    }
    let kick = {
        let drops = drops.clone();
        driver(&area, move |_| {
            let mut v = drops.borrow_mut();
            v.retain(|d| d.born.elapsed().as_secs_f64() < RIPPLE_SECONDS);
            !v.is_empty()
        })
    };
    let click = gtk::GestureClick::new();
    // the capture phase sees the click first and never claims it: the control under the pointer still gets it
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    click.connect_pressed(move |_, _, x, y| {
        let l = settings::current();
        if !l.ripples || l.wave == 0 {
            return;
        }
        let mut v = drops.borrow_mut();
        if v.len() > 6 {
            v.remove(0);
        }
        v.push(Ripple { x, y, born: Instant::now() });
        drop(v);
        kick();
    });
    overlay.add_controller(click);
}

// ------------------------------------------------------------------------------------------------ the picture lab

/// Plays the liquid forward: `Look` after `seconds` of a spring towards `target` (small steps, like the frames of a screen).
fn played(from: f64, target: f64, seconds: f64, amp: f64) -> Look {
    let look = Look { pos: Cell::new(from), vel: Cell::new(0.0), slosh: Cell::new(0.0), phase: Cell::new(0.6), hover: Cell::new(false), focus: Cell::new(false), target: Cell::new(target) };
    let steps = (seconds * 240.0).round() as i32;
    for _ in 0..steps {
        look.advance(1.0 / 240.0, amp);
    }
    look
}

fn sheet(cr: &cairo::Context, paint: &Paint) {
    let fg = if paint.light { (0.08, 0.08, 0.10) } else { (0.93, 0.93, 0.95) };
    let text = |cr: &cairo::Context, x: f64, y: f64, size: f64, t: &str| {
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(size);
        rgba(cr, fg, 0.78);
        cr.move_to(x, y);
        let _ = cr.show_text(t);
    };
    let at = |cr: &cairo::Context, x: f64, y: f64| {
        let _ = cr.save();
        cr.translate(x, y);
    };
    let (sw, sh) = (260, 28);

    // column 1: the slider
    text(cr, 24.0, 22.0, 13.0, "Slider at rest: 0, 25, 60, 100 per cent");
    for (i, f) in [0.0, 0.25, 0.6, 1.0].iter().enumerate() {
        at(cr, 24.0, 32.0 + i as f64 * 34.0);
        draw_slider(cr, sw, sh, &played(*f, *f, 0.0, paint.amp), false, paint);
        let _ = cr.restore();
    }
    text(cr, 24.0, 186.0, 13.0, "Under the pointer (the surface is a little restless)");
    at(cr, 24.0, 196.0);
    let hover = played(0.6, 0.6, 0.0, paint.amp);
    hover.hover.set(true);
    for _ in 0..240 {
        hover.advance(1.0 / 240.0, paint.amp);
    }
    draw_slider(cr, sw, sh, &hover, false, paint);
    let _ = cr.restore();
    text(cr, 24.0, 250.0, 13.0, "The value jumps from 12 to 88 per cent");
    for (i, t) in [0.03, 0.06, 0.10, 0.15, 0.22, 0.35, 0.60].iter().enumerate() {
        let y = 260.0 + i as f64 * 34.0;
        at(cr, 24.0, y);
        draw_slider(cr, sw, sh, &played(0.12, 0.88, *t, paint.amp), false, paint);
        let _ = cr.restore();
        text(cr, 296.0, y + 19.0, 11.0, &format!("{} ms", (t * 1000.0).round() as i32));
    }

    // column 2: the switch, the progress bar, the ripples
    text(cr, 380.0, 22.0, 13.0, "Switch: off, on");
    at(cr, 380.0, 32.0);
    draw_switch(cr, 46, 28, &played(0.0, 0.0, 0.0, paint.amp), false, paint);
    let _ = cr.restore();
    at(cr, 450.0, 32.0);
    draw_switch(cr, 46, 28, &played(1.0, 1.0, 0.0, paint.amp), false, paint);
    let _ = cr.restore();
    text(cr, 380.0, 92.0, 13.0, "Turning on: 20, 40, 70, 100, 150, 250 ms");
    for (i, t) in [0.02, 0.04, 0.07, 0.10, 0.15, 0.25].iter().enumerate() {
        at(cr, 380.0 + i as f64 * 62.0, 102.0);
        draw_switch(cr, 46, 28, &played(0.0, 1.0, *t, paint.amp), false, paint);
        let _ = cr.restore();
    }
    text(cr, 380.0, 164.0, 13.0, "Progress bar: 30, 65 and 100 per cent");
    for (i, f) in [0.3, 0.65, 1.0].iter().enumerate() {
        at(cr, 380.0, 174.0 + i as f64 * 36.0);
        let look = played(*f, *f, 0.0, paint.amp);
        look.phase.set(0.4 + i as f64 * 1.7);
        draw_progress(cr, 260, 24, &look, paint);
        let _ = cr.restore();
    }
    text(cr, 380.0, 298.0, 13.0, "Click ripples: 50, 200, 400, 600 ms after the click");
    let _ = cr.save();
    cr.rectangle(380.0, 308.0, 260.0, 100.0);
    cr.clip();
    let drops = [(425.0, 358.0, 0.05), (495.0, 358.0, 0.2), (565.0, 358.0, 0.4), (615.0, 358.0, 0.6)];
    draw_ripples(cr, 1000, 1000, &drops, paint.accent);
    let _ = cr.restore();

    // column 3: the colours
    text(cr, 690.0, 22.0, 13.0, "Liquid colours");
    for (i, hue) in [0, 40, 120, 160, 211, 270, 300].iter().enumerate() {
        let c = Paint { accent: settings::rgb(*hue), ..*paint };
        at(cr, 690.0, 32.0 + i as f64 * 34.0);
        draw_slider(cr, 150, sh, &played(0.6, 0.6, 0.0, paint.amp), false, &c);
        let _ = cr.restore();
    }
    text(cr, 690.0, 286.0, 13.0, "Still (wave 0)");
    let still = Paint { amp: 0.0, ..*paint };
    at(cr, 690.0, 296.0);
    draw_slider(cr, 150, sh, &played(0.6, 0.6, 0.0, 0.0), false, &still);
    let _ = cr.restore();
    at(cr, 690.0, 332.0);
    draw_switch(cr, 46, 28, &played(1.0, 1.0, 0.0, 0.0), false, &still);
    let _ = cr.restore();
}

/// Writes a PNG (RGB, no compression) of the sheet of controls, drawn without a display. `light` and `hue` choose the look
/// (the hue 211 is the system blue), `amp` how lively it is (0 to 1). The CI lab publishes these pictures.
pub fn lab_sheet(path: &str, light: bool, hue: i32, amp: f64) -> Result<(), String> {
    let paint = Paint { light, accent: settings::rgb(hue), amp };
    let (w, h) = (860i32, 520i32);
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).map_err(|e| e.to_string())?;
    {
        let cr = cairo::Context::new(&surface).map_err(|e| e.to_string())?;
        if light {
            cr.set_source_rgb(0.95, 0.95, 0.96);
        } else {
            cr.set_source_rgb(0.12, 0.12, 0.13);
        }
        let _ = cr.paint();
        sheet(&cr, &paint);
    }
    surface.flush();
    let stride = surface.stride() as usize;
    let data = surface.data().map_err(|e| e.to_string())?;
    // the surface holds premultiplied ARGB (bytes B, G, R, A on this machine); the sheet is opaque
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = y * stride + x * 4;
            rgb.extend_from_slice(&[data[i + 2], data[i + 1], data[i]]);
        }
    }
    write_png(path, w as u32, h as u32, &rgb)
}

fn write_png(path: &str, w: u32, h: u32, rgb: &[u8]) -> Result<(), String> {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &x in data {
            a = (a + x as u32) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((w as usize * 3 + 1) * h as usize);
    for row in rgb.chunks(w as usize * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    // zlib with stored (uncompressed) blocks
    let mut z = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65535).peekable();
    while let Some(b) = blocks.next() {
        z.push(if blocks.peek().is_none() { 1 } else { 0 });
        z.extend_from_slice(&(b.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    std::fs::write(path, out).map_err(|e| e.to_string())
}
