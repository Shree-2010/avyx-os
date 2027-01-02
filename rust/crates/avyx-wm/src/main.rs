//! avyx-wm: window list and window control for the AVYX shell, through the compositor's
//! wlr-foreign-toplevel-management protocol (on X11, Xfce: through the window manager's EWMH hints, see x11.rs).
//! Speaks a tiny line protocol on stdio:
//!   stdout (one JSON object per line):
//!     {"ev":"ready"}
//!     {"id":3,"app_id":"org.avyx.files","title":"Files","active":1,"min":0,"max":0,"full":0}   after every change
//!     {"id":3,"closed":true}
//!     {"ev":"error","msg":"..."}
//!   stdin (one command per line):
//!     activate ID | close ID | minimize ID | unminimize ID | maximize ID | unmaximize ID
mod x11;

use std::collections::HashMap;
use std::io::BufRead;
use std::sync::{Arc, Mutex};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{event_created_child, Connection, Dispatch, QueueHandle};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};

#[derive(Default)]
struct Shared {
    handles: HashMap<i64, ZwlrForeignToplevelHandleV1>,
    seat: Option<wl_seat::WlSeat>,
}

struct Win {
    id: i64,
    handle: ZwlrForeignToplevelHandleV1,
    app_id: String,
    title: String,
    max: bool,
    min: bool,
    active: bool,
    full: bool,
}

struct App {
    mgr: Option<ZwlrForeignToplevelManagerV1>,
    wins: Vec<Win>,
    next_id: i64,
    shared: Arc<Mutex<Shared>>,
}

pub(crate) fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn emit(w: &Win) {
    println!(
        "{{\"id\":{},\"app_id\":{},\"title\":{},\"active\":{},\"min\":{},\"max\":{},\"full\":{}}}",
        w.id,
        json_str(&w.app_id),
        json_str(&w.title),
        w.active as i32,
        w.min as i32,
        w.max as i32,
        w.full as i32
    );
}

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(state: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = event {
            match interface.as_str() {
                "zwlr_foreign_toplevel_manager_v1" => {
                    state.mgr = Some(registry.bind::<ZwlrForeignToplevelManagerV1, _, _>(name, version.min(3), qh, ()));
                }
                "wl_seat" => {
                    let mut sh = state.shared.lock().unwrap();
                    if sh.seat.is_none() {
                        sh.seat = Some(registry.bind::<wl_seat::WlSeat, _, _>(name, version.min(1), qh, ()));
                    }
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for App {
    fn event(state: &mut Self, _: &ZwlrForeignToplevelManagerV1, event: zwlr_foreign_toplevel_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } = event {
            let id = state.next_id;
            state.next_id += 1;
            state.shared.lock().unwrap().handles.insert(id, toplevel.clone());
            state.wins.push(Win { id, handle: toplevel, app_id: String::new(), title: String::new(), max: false, min: false, active: false, full: false });
        }
    }

    event_created_child!(App, ZwlrForeignToplevelManagerV1, [
        0 => (ZwlrForeignToplevelHandleV1, ())
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for App {
    fn event(state: &mut Self, handle: &ZwlrForeignToplevelHandleV1, event: zwlr_foreign_toplevel_handle_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use zwlr_foreign_toplevel_handle_v1::Event;
        let Some(pos) = state.wins.iter().position(|w| w.handle == *handle) else { return };
        match event {
            Event::Title { title } => state.wins[pos].title = title,
            Event::AppId { app_id } => state.wins[pos].app_id = app_id,
            Event::State { state: st } => {
                let w = &mut state.wins[pos];
                w.max = false;
                w.min = false;
                w.active = false;
                w.full = false;
                for c in st.chunks_exact(4) {
                    match u32::from_ne_bytes([c[0], c[1], c[2], c[3]]) {
                        0 => w.max = true,
                        1 => w.min = true,
                        2 => w.active = true,
                        3 => w.full = true,
                        _ => {}
                    }
                }
            }
            Event::Done => emit(&state.wins[pos]),
            Event::Closed => {
                let w = state.wins.remove(pos);
                state.shared.lock().unwrap().handles.remove(&w.id);
                println!("{{\"id\":{},\"closed\":true}}", w.id);
                w.handle.destroy();
            }
            _ => {}
        }
    }
}

fn main() {
    // an X11 desktop (no Wayland compositor around) takes the window list from the window manager's hints
    let set = |k: &str| std::env::var_os(k).map(|v| !v.is_empty()).unwrap_or(false);
    if std::env::args().any(|a| a == "--x11") || (!set("WAYLAND_DISPLAY") && set("DISPLAY")) {
        x11::run();
        return;
    }
    wayland_main();
}

fn wayland_main() {
    let conn = match Connection::connect_to_env() {
        Ok(c) => c,
        Err(e) => {
            println!("{{\"ev\":\"error\",\"msg\":{}}}", json_str(&format!("cannot connect to the compositor: {e}")));
            std::process::exit(1);
        }
    };
    let mut queue = conn.new_event_queue::<App>();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let shared = Arc::new(Mutex::new(Shared::default()));
    let mut app = App { mgr: None, wins: Vec::new(), next_id: 1, shared: shared.clone() };
    for _ in 0..2 {
        if let Err(e) = queue.roundtrip(&mut app) {
            println!("{{\"ev\":\"error\",\"msg\":{}}}", json_str(&format!("wayland: {e}")));
            std::process::exit(1);
        }
    }
    if app.mgr.is_none() {
        println!("{{\"ev\":\"error\",\"msg\":\"the compositor does not offer wlr-foreign-toplevel-management\"}}");
        std::process::exit(1);
    }
    println!("{{\"ev\":\"ready\"}}");

    let conn2 = conn.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let mut it = line.split_whitespace();
            let (Some(cmd), Some(id)) = (it.next(), it.next().and_then(|i| i.parse::<i64>().ok())) else { continue };
            let sh = shared.lock().unwrap();
            let Some(h) = sh.handles.get(&id) else { continue };
            match cmd {
                "activate" => {
                    if let Some(seat) = sh.seat.as_ref() {
                        h.activate(seat);
                    }
                }
                "close" => h.close(),
                "minimize" => h.set_minimized(),
                "unminimize" => h.unset_minimized(),
                "maximize" => h.set_maximized(),
                "unmaximize" => h.unset_maximized(),
                _ => {}
            }
            drop(sh);
            let _ = conn2.flush();
        }
        std::process::exit(0); // the shell closed our stdin: it is gone
    });

    loop {
        if let Err(e) = queue.blocking_dispatch(&mut app) {
            println!("{{\"ev\":\"error\",\"msg\":{}}}", json_str(&format!("wayland: {e}")));
            std::process::exit(1);
        }
    }
}
