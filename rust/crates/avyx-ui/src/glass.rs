//! AVYX Glass, shell side: asks the compositor to draw its glass material (a clear lens that bends the backdrop along
//! its rim, no blur) behind a window's panels.
//!
//! The material is produced by the compositor, because only the compositor can see what is behind a surface. It is
//! offered through the `singularity-blur-unstable-v1` protocol of the AVYX compositor build; the stock compositor does
//! not have it, and then everything here does nothing and the panels keep their transparent CSS look.
//!
//! The compositor uses the alpha of the surface as the mask of the material and the region given here as its shape.
use gtk::glib::object::ObjectType;
use gtk::prelude::*;
use std::cell::RefCell;
use std::os::raw::c_void;
use std::rc::Rc;
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};

#[allow(non_upper_case_globals, non_camel_case_types, dead_code, unused_imports, clippy::all)]
mod proto {
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/singularity-blur-unstable-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/singularity-blur-unstable-v1.xml");
}
use proto::zsingularity_blur_manager_v1::ZsingularityBlurManagerV1;
use proto::zsingularity_blur_v1::{Mode, ZsingularityBlurV1};

extern "C" {
    // exported by libgtk-4 (GDK's Wayland backend)
    fn gdk_wayland_display_get_wl_display(display: *mut c_void) -> *mut c_void;
    fn gdk_wayland_surface_get_wl_surface(surface: *mut c_void) -> *mut c_void;
}

/// Blur strength asked for. The compositor configuration keeps the blur passes at the minimum, so this is only the
/// amount of the (almost invisible) softening that the compositor's material pipeline needs to run at all.
const STRENGTH: u32 = 100;

struct State;

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WlCompositor, ()> for State {
    fn event(_: &mut Self, _: &WlCompositor, _: <WlCompositor as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WlRegion, ()> for State {
    fn event(_: &mut Self, _: &WlRegion, _: <WlRegion as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZsingularityBlurManagerV1, ()> for State {
    fn event(_: &mut Self, _: &ZsingularityBlurManagerV1, _: <ZsingularityBlurManagerV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZsingularityBlurV1, ()> for State {
    fn event(_: &mut Self, _: &ZsingularityBlurV1, _: <ZsingularityBlurV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

struct Glass {
    conn: Connection,
    qh: QueueHandle<State>,
    _queue: EventQueue<State>,
    compositor: WlCompositor,
    manager: ZsingularityBlurManagerV1,
}

thread_local! {
    // None: not tried yet. Some(None): the compositor has no glass protocol (or glass is switched off).
    static GLASS: RefCell<Option<Option<Rc<Glass>>>> = const { RefCell::new(None) };
}

fn enabled() -> bool {
    if std::env::var("AVYX_GLASS").map(|v| v == "0").unwrap_or(false) {
        return false;
    }
    avyx_core::config::settings().lock().map(|s| s.get_bool("glass", true)).unwrap_or(true)
}

fn connect() -> Option<Glass> {
    if !enabled() {
        return None;
    }
    let display = gtk::gdk::Display::default()?;
    if !display.type_().name().starts_with("GdkWayland") {
        return None;
    }
    // Our own connection object on the display GDK already has open; it uses its own event queue.
    let ptr = unsafe { gdk_wayland_display_get_wl_display(display.as_ptr() as *mut c_void) };
    if ptr.is_null() {
        return None;
    }
    let backend = unsafe { Backend::from_foreign_display(ptr.cast()) };
    let conn = Connection::from_backend(backend);
    let (globals, queue) = registry_queue_init::<State>(&conn).ok()?;
    let qh = queue.handle();
    let manager: ZsingularityBlurManagerV1 = globals.bind(&qh, 5..=5, ()).ok()?;
    let compositor: WlCompositor = globals.bind(&qh, 1..=6, ()).ok()?;
    Some(Glass { conn, qh, _queue: queue, compositor, manager })
}

fn glass() -> Option<Rc<Glass>> {
    GLASS.with(|g| {
        let mut g = g.borrow_mut();
        if g.is_none() {
            *g = Some(connect().map(Rc::new));
        }
        g.as_ref().and_then(|x| x.clone())
    })
}

/// True when the compositor offers the glass material to this shell.
pub fn available() -> bool {
    glass().is_some()
}

/// Asks the compositor for the glass material behind `win`.
///
/// `targets` are the widgets of the window that are drawn as glass panels (their bounds are the shape of the material;
/// an empty list means the whole window) and `radius` is their corner radius in pixels. Safe to call whatever the
/// compositor is: without the protocol nothing happens.
pub fn attach(win: &gtk::Window, targets: &[gtk::Widget], radius: i32) {
    attach_native(win.upcast_ref(), targets, radius, 0);
}

/// The same for a popover (menus and the top bar panels): the glass covers the popover's content plus its padding.
pub fn attach_popover(pop: &gtk::Popover, radius: i32, pad: i32) {
    track_popover(pop);
    if let Some(child) = pop.child() {
        attach_native(pop.upcast_ref(), &[child], radius, pad);
    }
}

thread_local! {
    static OPEN_POPOVERS: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

/// True while any menu or panel made with `attach_popover` is open. The auto-hiding bars stay up while this is true.
pub fn popovers_open() -> bool {
    OPEN_POPOVERS.with(|c| c.get() > 0)
}

fn track_popover(pop: &gtk::Popover) {
    pop.connect_map(|p| {
        OPEN_POPOVERS.with(|c| c.set(c.get() + 1));
        crate::motion::fade_in(p, 140);
    });
    pop.connect_unmap(|_| OPEN_POPOVERS.with(|c| c.set((c.get() - 1).max(0))));
}

fn attach_native(win: &gtk::Widget, targets: &[gtk::Widget], radius: i32, pad: i32) {
    if glass().is_none() {
        return;
    }
    let blur: Rc<RefCell<Option<ZsingularityBlurV1>>> = Rc::new(RefCell::new(None));
    let targets: Rc<Vec<gtk::Widget>> = Rc::new(targets.to_vec());
    {
        let (blur, targets) = (blur.clone(), targets.clone());
        win.connect_map(move |w| start(w, &targets, radius, pad, &blur));
    }
    {
        let blur = blur.clone();
        win.connect_unmap(move |_| {
            if let (Some(b), Some(g)) = (blur.borrow_mut().take(), glass()) {
                b.destroy();
                let _ = g.conn.flush();
            }
        });
    }
    if win.is_mapped() {
        start(win, &targets, radius, pad, &blur);
    }
}

fn native_surface(win: &gtk::Widget) -> Option<gtk::gdk::Surface> {
    win.downcast_ref::<gtk::Native>().and_then(|n| n.surface())
}

fn start(win: &gtk::Widget, targets: &Rc<Vec<gtk::Widget>>, radius: i32, pad: i32, cell: &Rc<RefCell<Option<ZsingularityBlurV1>>>) {
    let Some(g) = glass() else { return };
    let Some(surface) = native_surface(win) else { return };
    if !surface.type_().name().starts_with("GdkWayland") {
        return;
    }
    let ptr = unsafe { gdk_wayland_surface_get_wl_surface(surface.as_ptr() as *mut c_void) };
    if ptr.is_null() {
        return;
    }
    let Ok(id) = (unsafe { ObjectId::from_ptr(WlSurface::interface(), ptr.cast()) }) else { return };
    let Ok(wl_surface) = WlSurface::from_id(&g.conn, id) else { return };
    if let Some(old) = cell.borrow_mut().take() {
        old.destroy();
    }
    let blur = g.manager.get_blur(&wl_surface, &g.qh, ());
    blur.set_mode(Mode::Liquid);
    blur.set_strength(STRENGTH);
    blur.set_corner_radius(radius.max(0) as u32);
    *cell.borrow_mut() = Some(blur);
    update(win, targets, pad, cell);
    // the shape follows the panels when the window changes size (dock items, magnification, widgets)
    let (w, t, c) = (win.clone(), targets.clone(), cell.clone());
    surface.connect_layout(move |_, _, _| {
        let (w, t, c) = (w.clone(), t.clone(), c.clone());
        gtk::glib::idle_add_local_once(move || update(&w, &t, pad, &c));
    });
    win.queue_draw();
}

fn update(win: &gtk::Widget, targets: &Rc<Vec<gtk::Widget>>, pad: i32, cell: &Rc<RefCell<Option<ZsingularityBlurV1>>>) {
    let Some(g) = glass() else { return };
    let guard = cell.borrow();
    let Some(blur) = guard.as_ref() else { return };
    // widget coordinates -> surface coordinates (a window or popover with a shadow has its content inset)
    let (tx, ty) = win.downcast_ref::<gtk::Native>().map(|n| n.surface_transform()).unwrap_or((0.0, 0.0));
    if targets.is_empty() {
        blur.set_region(None);
    } else {
        let region = g.compositor.create_region(&g.qh, ());
        let mut any = false;
        for t in targets.iter() {
            if let Some(r) = t.compute_bounds(win) {
                if r.width() >= 1.0 && r.height() >= 1.0 {
                    let x = (r.x() as f64 + tx).floor() as i32 - pad;
                    let y = (r.y() as f64 + ty).floor() as i32 - pad;
                    region.add(x.max(0), y.max(0), r.width().ceil() as i32 + 2 * pad, r.height().ceil() as i32 + 2 * pad);
                    any = true;
                }
            }
        }
        if any {
            blur.set_region(Some(&region));
        }
        region.destroy();
    }
    blur.commit();
    let _ = g.conn.flush();
}
