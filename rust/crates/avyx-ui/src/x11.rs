//! What wlr-layer-shell does on the AVYX Desktop, for an X11 desktop (Xfce): the windows of the shell (top bar, capsule,
//! dock, desktop widgets, notifications, launcher) are ordinary GTK windows there, and this module puts them where a
//! layer surface would be: anchored to the edges of the screen with margins, above or below the other windows, with an
//! exclusive zone that the window manager keeps free of maximised windows (a strut), and without a title bar, a taskbar
//! entry or the keyboard focus unless the window asks for it.
//!
//! It is driven by the same arguments as `layer_window` (anchors, exclusive zone, keyboard mode) and by `margin` and
//! `exclusive`; the window manager hints are set before the window is shown (type, strut) and after (state), and the
//! position is recomputed whenever the window changes its size.
use crate::layer::{Edge, KeyboardMode, Layer};
use gtk::gdk;
use gtk::glib;
use gtk::glib::object::ObjectType;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::raw::{c_ulong, c_void};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask, PropMode, Window};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

extern "C" {
    // exported by libgtk-4 (GDK's X11 backend)
    fn gdk_x11_surface_get_xid(surface: *mut c_void) -> c_ulong;
}

/// Everything a layer surface is described by. Edges are in the order top, right, bottom, left.
#[derive(Clone, Debug)]
struct Spec {
    ns: String,
    /// 0 background, 1 bottom, 2 top, 3 overlay
    layer: u8,
    anchors: [bool; 4],
    margins: [i32; 4],
    exclusive: i32,
    keyboard: bool,
    /// the rectangle the window was last moved to (x, y, width, height), so that a repeated request is not sent again
    placed: (i32, i32, i32, i32),
}

thread_local! {
    static SPECS: RefCell<HashMap<usize, Spec>> = RefCell::new(HashMap::new());
    static CONN: RefCell<Option<(RustConnection, Window)>> = const { RefCell::new(None) };
}

fn slot(e: Edge) -> usize {
    match e {
        Edge::Top => 0,
        Edge::Right => 1,
        Edge::Bottom => 2,
        _ => 3,
    }
}

fn key(w: &gtk::Window) -> usize {
    w.as_ptr() as usize
}

fn spec_of(w: &gtk::Window) -> Option<Spec> {
    SPECS.with(|s| s.borrow().get(&key(w)).cloned())
}

/// True when GTK runs on an X11 display (Xfce), false on Wayland.
pub fn is_x11() -> bool {
    gdk::Display::default().map(|d| d.type_().name().starts_with("GdkX11")).unwrap_or(false)
}

fn with_conn<R>(f: impl FnOnce(&RustConnection, Window) -> R) -> Option<R> {
    CONN.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            let (conn, screen) = RustConnection::connect(None).ok()?;
            let root = conn.setup().roots[screen].root;
            *c = Some((conn, root));
        }
        let (conn, root) = c.as_ref()?;
        Some(f(conn, *root))
    })
}

fn atom(c: &RustConnection, name: &str) -> Atom {
    c.intern_atom(false, name.as_bytes()).ok().and_then(|x| x.reply().ok()).map(|r| r.atom).unwrap_or(0)
}

fn xid_of(surface: &gdk::Surface) -> u32 {
    if !is_x11() {
        return 0;
    }
    (unsafe { gdk_x11_surface_get_xid(surface.as_ptr() as *mut c_void) }) as u32
}

/// The monitor of a surface: position and size in device pixels, and its scale factor.
fn monitor_of(surface: &gdk::Surface) -> Option<(i32, i32, i32, i32, i32)> {
    let display = surface.display();
    let mon = display.monitor_at_surface(surface).or_else(|| display.monitors().item(0).and_then(|o| o.downcast::<gdk::Monitor>().ok()))?;
    let scale = mon.scale_factor().max(1);
    let g = mon.geometry();
    Some((g.x() * scale, g.y() * scale, g.width() * scale, g.height() * scale, scale))
}

fn anchored(s: &Spec) -> usize {
    s.anchors.iter().filter(|a| **a).count()
}

/// The edge an exclusive zone belongs to: the one edge the window is anchored to, or the edge it spans when it is anchored
/// to that edge and both edges next to it (a bar). Anything else has no zone.
fn zone_edge(s: &Spec) -> Option<usize> {
    let [t, r, b, l] = s.anchors;
    match anchored(s) {
        1 => s.anchors.iter().position(|a| *a),
        3 if t && l && r => Some(0),
        3 if b && l && r => Some(2),
        3 if l && t && b => Some(3),
        3 if r && t && b => Some(1),
        _ => None,
    }
}

/// The zones that other windows keep free: top, right, bottom, left.
fn zones_except(own: usize) -> [i32; 4] {
    let mut z = [0; 4];
    SPECS.with(|s| {
        for (k, sp) in s.borrow().iter() {
            if *k == own || sp.exclusive <= 0 {
                continue;
            }
            if let Some(e) = zone_edge(sp) {
                z[e] += sp.exclusive;
            }
        }
    });
    z
}

/// 0 = leave the window type alone, 1 = dock, 2 = notification
fn window_type(s: &Spec) -> u8 {
    match s.layer {
        2 => 1,
        3 if !s.keyboard && anchored(s) < 4 => 2,
        _ => 0,
    }
}

/// Called by `layer_window` for a window that cannot be a layer surface.
pub fn register(win: &gtk::Window, ns: &str, layer: Layer, anchors: &[Edge], exclusive: i32, kb: KeyboardMode) {
    let mut a = [false; 4];
    for e in anchors {
        a[slot(*e)] = true;
    }
    let layer = match layer {
        Layer::Background => 0,
        Layer::Bottom => 1,
        Layer::Top => 2,
        _ => 3,
    };
    let spec = Spec { ns: ns.to_string(), layer, anchors: a, margins: [0; 4], exclusive, keyboard: !matches!(kb, KeyboardMode::None), placed: (i32::MIN, 0, 0, 0) };
    let fullscreen = anchored(&spec) == 4;
    SPECS.with(|s| s.borrow_mut().insert(key(win), spec));
    let k = key(win);
    win.connect_destroy(move |_| {
        SPECS.with(|s| s.borrow_mut().remove(&k));
    });
    if fullscreen {
        // a window on all four edges (the launcher) covers the screen
        win.connect_map(|w| w.fullscreen());
    }
    win.connect_realize(|w| {
        set_hints(w);
        if let Some(surface) = w.surface() {
            let weak = w.downgrade();
            surface.connect_layout(move |_, _, _| {
                if let Some(w) = weak.upgrade() {
                    place(&w);
                }
            });
        }
    });
    win.connect_map(|w| {
        set_hints(w);
        place(w);
        let weak = w.downgrade();
        glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            if let Some(w) = weak.upgrade() {
                send_state(&w);
                place(&w);
            }
        });
    });
}

/// `set_margin` of layer-shell: the distance from an edge of the screen.
pub fn set_margin(win: &gtk::Window, edge: Edge, m: i32) {
    SPECS.with(|s| {
        if let Some(sp) = s.borrow_mut().get_mut(&key(win)) {
            sp.margins[slot(edge)] = m;
            sp.placed = (i32::MIN, 0, 0, 0);
        }
    });
    place(win);
}

/// `set_exclusive_zone` of layer-shell.
pub fn set_exclusive(win: &gtk::Window, zone: i32) {
    SPECS.with(|s| {
        if let Some(sp) = s.borrow_mut().get_mut(&key(win)) {
            sp.exclusive = zone;
            sp.placed = (i32::MIN, 0, 0, 0);
        }
    });
    set_hints(win);
    place(win);
}

/// The type and the strut of a window, as properties that the window manager reads when it maps the window.
fn set_hints(w: &gtk::Window) {
    let Some(spec) = spec_of(w) else { return };
    let Some(surface) = w.surface() else { return };
    let xid = xid_of(&surface);
    if xid == 0 {
        return;
    }
    let Some((_, _, sw, sh, _)) = monitor_of(&surface) else { return };
    with_conn(|c, _| {
        let ty = match window_type(&spec) {
            1 => "_NET_WM_WINDOW_TYPE_DOCK",
            2 => "_NET_WM_WINDOW_TYPE_NOTIFICATION",
            _ => "",
        };
        if !ty.is_empty() {
            let (p, t) = (atom(c, "_NET_WM_WINDOW_TYPE"), atom(c, ty));
            let _ = c.change_property32(PropMode::REPLACE, xid, p, AtomEnum::ATOM, &[t]);
        }
        let z = spec.exclusive.max(0) as u32;
        let (p, q) = (atom(c, "_NET_WM_STRUT_PARTIAL"), atom(c, "_NET_WM_STRUT"));
        let (w_end, h_end) = ((sw - 1).max(0) as u32, (sh - 1).max(0) as u32);
        let strut: [u32; 12] = match zone_edge(&spec) {
            Some(0) if z > 0 => [0, 0, z, 0, 0, 0, 0, 0, 0, w_end, 0, 0],
            Some(1) if z > 0 => [0, z, 0, 0, 0, 0, 0, h_end, 0, 0, 0, 0],
            Some(2) if z > 0 => [0, 0, 0, z, 0, 0, 0, 0, 0, 0, 0, w_end],
            Some(3) if z > 0 => [z, 0, 0, 0, 0, h_end, 0, 0, 0, 0, 0, 0],
            _ => [0; 12],
        };
        if strut.iter().any(|v| *v != 0) || spec.exclusive >= 0 && window_type(&spec) == 1 {
            let _ = c.change_property32(PropMode::REPLACE, xid, p, AtomEnum::CARDINAL, &strut);
            let _ = c.change_property32(PropMode::REPLACE, xid, q, AtomEnum::CARDINAL, &strut[..4]);
        }
        let _ = c.flush();
    });
}

/// The window state (above or below the others, on every workspace, not in the taskbar), asked of the window manager.
fn send_state(w: &gtk::Window) {
    let Some(spec) = spec_of(w) else { return };
    let Some(surface) = w.surface() else { return };
    let xid = xid_of(&surface);
    if xid == 0 {
        return;
    }
    with_conn(|c, root| {
        let state = atom(c, "_NET_WM_STATE");
        let layer = if spec.layer <= 1 { "_NET_WM_STATE_BELOW" } else { "_NET_WM_STATE_ABOVE" };
        let mut flags = vec![layer, "_NET_WM_STATE_STICKY", "_NET_WM_STATE_SKIP_TASKBAR", "_NET_WM_STATE_SKIP_PAGER"];
        if anchored(&spec) == 4 {
            flags.remove(0);
        }
        for pair in flags.chunks(2) {
            let a1 = atom(c, pair[0]);
            let a2 = pair.get(1).map(|n| atom(c, n)).unwrap_or(0);
            let ev = ClientMessageEvent::new(32, xid, state, [1, a1, a2, 1, 0]);
            let _ = c.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
        }
        let _ = c.flush();
    });
}

/// Put the window where its anchors, margins and the zones of the other windows say.
fn place(w: &gtk::Window) {
    let Some(spec) = spec_of(w) else { return };
    if anchored(&spec) == 4 {
        return;
    }
    let Some(surface) = w.surface() else { return };
    let xid = xid_of(&surface);
    if xid == 0 {
        return;
    }
    let Some((mx, my, mw, mh, scale)) = monitor_of(&surface) else { return };
    let (width, height) = (surface.width() * scale, surface.height() * scale);
    if width <= 1 || height <= 1 {
        return;
    }
    // exclusive zone 0: the free area (the zones of the bar and the dock are kept free); -1 or a zone of its own: the whole screen
    let [zt, zr, zb, zl] = if spec.exclusive == 0 { zones_except(key(w)) } else { [0; 4] };
    let (ax, ay, aw, ah) = (mx + zl * scale, my + zt * scale, mw - (zl + zr) * scale, mh - (zt + zb) * scale);
    let [t, r, b, l] = spec.anchors;
    let [mt, mr, mb, ml] = [spec.margins[0] * scale, spec.margins[1] * scale, spec.margins[2] * scale, spec.margins[3] * scale];
    let (nx, nw) = if l && r {
        (ax + ml, aw - ml - mr)
    } else if l {
        (ax + ml, width)
    } else if r {
        (ax + aw - width - mr, width)
    } else {
        (ax + (aw - width) / 2 + (ml - mr) / 2, width)
    };
    let (ny, nh) = if t && b {
        (ay + mt, ah - mt - mb)
    } else if t {
        (ay + mt, height)
    } else if b {
        (ay + ah - height - mb, height)
    } else {
        (ay + (ah - height) / 2 + (mt - mb) / 2, height)
    };
    if spec.placed == (nx, ny, nw, nh) {
        return;
    }
    SPECS.with(|s| {
        if let Some(sp) = s.borrow_mut().get_mut(&key(w)) {
            sp.placed = (nx, ny, nw, nh);
        }
    });
    let mut aux = ConfigureWindowAux::new().x(nx).y(ny);
    if l && r && nw != width && nw > 0 {
        aux = aux.width(nw as u32);
    }
    if t && b && nh != height && nh > 0 {
        aux = aux.height(nh as u32);
    }
    with_conn(|c, _| {
        let _ = c.configure_window(xid, &aux);
        let _ = c.flush();
    });
    if std::env::var_os("AVYX_X11_DEBUG").is_some() {
        eprintln!("avyx-x11: {} -> {nx},{ny} {nw}x{nh} (was {width}x{height}, margins {:?}, exclusive {})", spec.ns, spec.margins, spec.exclusive);
    }
}
