//! The same window list and window control as the Wayland side, for an X11 desktop (Xfce): the windows come from the
//! EWMH properties of the window manager (`_NET_CLIENT_LIST`, `_NET_ACTIVE_WINDOW`, `_NET_WM_STATE` ...) and are reported
//! on stdout in the same line protocol; commands arrive on stdin and go to the window manager as EWMH client messages.
//!
//! Only windows of applications are reported: panels, docks, the desktop, notifications, menus, windows that ask to be left
//! out of task lists, and the windows of the AVYX shell itself are not.
use crate::json_str;
use std::collections::HashMap;
use std::io::BufRead;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _, EventMask,
    Window,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

struct Atoms {
    client_list: Atom,
    active: Atom,
    net_wm_name: Atom,
    utf8: Atom,
    wm_state: Atom,
    hidden: Atom,
    max_h: Atom,
    max_v: Atom,
    fullscreen: Atom,
    skip_taskbar: Atom,
    wtype: Atom,
    close: Atom,
    change_state: Atom,
    skipped_types: Vec<Atom>,
}

fn atom(conn: &RustConnection, name: &str) -> Atom {
    conn.intern_atom(false, name.as_bytes())
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.atom)
        .unwrap_or(0)
}

impl Atoms {
    fn new(conn: &RustConnection) -> Atoms {
        let skipped_types = [
            "_NET_WM_WINDOW_TYPE_DOCK",
            "_NET_WM_WINDOW_TYPE_DESKTOP",
            "_NET_WM_WINDOW_TYPE_SPLASH",
            "_NET_WM_WINDOW_TYPE_NOTIFICATION",
            "_NET_WM_WINDOW_TYPE_TOOLTIP",
            "_NET_WM_WINDOW_TYPE_POPUP_MENU",
            "_NET_WM_WINDOW_TYPE_DROPDOWN_MENU",
            "_NET_WM_WINDOW_TYPE_COMBO",
            "_NET_WM_WINDOW_TYPE_DND",
        ]
        .iter()
        .map(|n| atom(conn, n))
        .collect();
        Atoms {
            client_list: atom(conn, "_NET_CLIENT_LIST"),
            active: atom(conn, "_NET_ACTIVE_WINDOW"),
            net_wm_name: atom(conn, "_NET_WM_NAME"),
            utf8: atom(conn, "UTF8_STRING"),
            wm_state: atom(conn, "_NET_WM_STATE"),
            hidden: atom(conn, "_NET_WM_STATE_HIDDEN"),
            max_h: atom(conn, "_NET_WM_STATE_MAXIMIZED_HORZ"),
            max_v: atom(conn, "_NET_WM_STATE_MAXIMIZED_VERT"),
            fullscreen: atom(conn, "_NET_WM_STATE_FULLSCREEN"),
            skip_taskbar: atom(conn, "_NET_WM_STATE_SKIP_TASKBAR"),
            wtype: atom(conn, "_NET_WM_WINDOW_TYPE"),
            close: atom(conn, "_NET_CLOSE_WINDOW"),
            change_state: atom(conn, "WM_CHANGE_STATE"),
            skipped_types,
        }
    }
}

#[derive(Clone, PartialEq, Default)]
struct Info {
    app_id: String,
    title: String,
    min: bool,
    max: bool,
    full: bool,
}

fn words(conn: &RustConnection, w: Window, prop: Atom, ty: impl Into<Atom>) -> Vec<u32> {
    conn.get_property(false, w, prop, ty, 0, 256)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|v| v.collect()))
        .unwrap_or_default()
}

fn text(conn: &RustConnection, w: Window, prop: Atom, ty: impl Into<Atom>) -> Vec<u8> {
    conn.get_property(false, w, prop, ty, 0, 256)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.value)
        .unwrap_or_default()
}

/// The application id of an X11 window, in the form the Wayland side reports: the class of the window, and for the AVYX
/// programs (`avyx-files` ...) the reverse-domain id that their desktop entries use (`org.avyx.files`).
fn app_id_of(instance: &str, class: &str) -> String {
    for c in [class, instance] {
        if c.to_lowercase().starts_with("org.avyx.") {
            return c.to_lowercase();
        }
    }
    for c in [instance, class] {
        let low = c.to_lowercase();
        if let Some(rest) = low.strip_prefix("avyx-") {
            if !rest.is_empty() && !rest.contains('.') {
                return format!("org.avyx.{rest}");
            }
        }
    }
    if class.is_empty() {
        instance.to_string()
    } else {
        class.to_string()
    }
}

/// Whether the shell itself owns the window (its bar, capsule, widgets ...): those are never listed.
fn is_shell_window(instance: &str, class: &str) -> bool {
    let c = class.to_lowercase();
    let i = instance.to_lowercase();
    c == "org.avyx.shell" || c == "org.avyx.widgets" || i == "avyx-shell" || c == "avyx-shell"
}

/// None when the window is not an application window (or not reported).
fn read_window(conn: &RustConnection, a: &Atoms, w: Window) -> Option<Info> {
    let state = words(conn, w, a.wm_state, AtomEnum::ATOM);
    if state.contains(&a.skip_taskbar) {
        return None;
    }
    let types = words(conn, w, a.wtype, AtomEnum::ATOM);
    if types.iter().any(|t| a.skipped_types.contains(t)) {
        return None;
    }
    let raw = text(conn, w, AtomEnum::WM_CLASS.into(), AtomEnum::STRING);
    let mut parts = raw
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned());
    let instance = parts.next().unwrap_or_default();
    let class = parts.next().unwrap_or_default();
    if is_shell_window(&instance, &class) {
        return None;
    }
    let mut title = String::from_utf8_lossy(&text(conn, w, a.net_wm_name, a.utf8)).into_owned();
    if title.is_empty() {
        title = String::from_utf8_lossy(&text(conn, w, AtomEnum::WM_NAME.into(), AtomEnum::ANY))
            .into_owned();
    }
    Some(Info {
        app_id: app_id_of(&instance, &class),
        title,
        min: state.contains(&a.hidden),
        max: state.contains(&a.max_h) && state.contains(&a.max_v),
        full: state.contains(&a.fullscreen),
    })
}

struct Lists {
    wins: HashMap<Window, Info>,
    /// every window of `_NET_CLIENT_LIST`, also those that are not reported (they get their property changes watched once)
    watched: Vec<Window>,
    active: Window,
    /// what was last written for a window (so that only changes are written again)
    sent: HashMap<Window, (Info, bool)>,
}

fn emit(id: Window, info: &Info, active: bool) {
    println!(
        "{{\"id\":{},\"app_id\":{},\"title\":{},\"active\":{},\"min\":{},\"max\":{},\"full\":{}}}",
        id,
        json_str(&info.app_id),
        json_str(&info.title),
        active as i32,
        info.min as i32,
        info.max as i32,
        info.full as i32
    );
}

/// Write what differs from what was written before: new and changed windows, closed ones.
fn publish(l: &mut Lists) {
    let gone: Vec<Window> = l
        .sent
        .keys()
        .filter(|w| !l.wins.contains_key(*w))
        .copied()
        .collect();
    for w in gone {
        l.sent.remove(&w);
        println!("{{\"id\":{},\"closed\":true}}", w);
    }
    let mut ids: Vec<Window> = l.wins.keys().copied().collect();
    ids.sort_unstable();
    for w in ids {
        let info = l.wins[&w].clone();
        let active = w == l.active;
        if l.sent.get(&w) != Some(&(info.clone(), active)) {
            emit(w, &info, active);
            l.sent.insert(w, (info, active));
        }
    }
}

fn resync(conn: &RustConnection, a: &Atoms, root: Window, l: &mut Lists) {
    let list = words(conn, root, a.client_list, AtomEnum::WINDOW);
    for w in &list {
        if !l.watched.contains(w) {
            // property changes of the window (title, state) reach us from now on
            let _ = conn.change_window_attributes(
                *w,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            );
            l.watched.push(*w);
        }
    }
    l.watched.retain(|w| list.contains(w));
    l.wins.retain(|w, _| list.contains(w));
    for w in list {
        if let Some(i) = read_window(conn, a, w) {
            l.wins.insert(w, i);
        } else {
            l.wins.remove(&w);
        }
    }
    l.active = words(conn, root, a.active, AtomEnum::WINDOW)
        .first()
        .copied()
        .unwrap_or(0);
    publish(l);
}

fn message(conn: &RustConnection, root: Window, window: Window, ty: Atom, data: [u32; 5]) {
    let ev = ClientMessageEvent::new(32, window, ty, data);
    let _ = conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        ev,
    );
    let _ = conn.flush();
}

/// Commands from the shell run on their own connection, so that the event loop never has to share one.
fn commands() {
    let Ok((conn, screen)) = RustConnection::connect(None) else {
        return;
    };
    let root = conn.setup().roots[screen].root;
    let a = Atoms::new(&conn);
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let mut it = line.split_whitespace();
        let (Some(cmd), Some(id)) = (it.next(), it.next().and_then(|i| i.parse::<u32>().ok()))
        else {
            continue;
        };
        match cmd {
            // source 2 = a pager: the window manager raises the window, takes it off the icon state and gives it the focus
            "activate" | "unminimize" => message(&conn, root, id, a.active, [2, 0, 0, 0, 0]),
            "close" => message(&conn, root, id, a.close, [0, 2, 0, 0, 0]),
            // 3 = IconicState
            "minimize" => message(&conn, root, id, a.change_state, [3, 0, 0, 0, 0]),
            "maximize" => message(&conn, root, id, a.wm_state, [1, a.max_h, a.max_v, 2, 0]),
            "unmaximize" => message(&conn, root, id, a.wm_state, [0, a.max_h, a.max_v, 2, 0]),
            _ => {}
        }
    }
    std::process::exit(0); // the shell closed our stdin: it is gone
}

pub fn run() {
    let (conn, screen) = match RustConnection::connect(None) {
        Ok(c) => c,
        Err(e) => {
            println!(
                "{{\"ev\":\"error\",\"msg\":{}}}",
                json_str(&format!("cannot connect to the X server: {e}"))
            );
            std::process::exit(1);
        }
    };
    let root = conn.setup().roots[screen].root;
    let a = Atoms::new(&conn);
    if a.client_list == 0 || a.active == 0 {
        println!(
            "{{\"ev\":\"error\",\"msg\":\"the X server does not know the window manager hints\"}}"
        );
        std::process::exit(1);
    }
    let _ = conn.change_window_attributes(
        root,
        &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    );
    let _ = conn.flush();
    println!("{{\"ev\":\"ready\"}}");
    std::thread::spawn(commands);

    let mut l = Lists {
        wins: HashMap::new(),
        watched: Vec::new(),
        active: 0,
        sent: HashMap::new(),
    };
    resync(&conn, &a, root, &mut l);
    loop {
        let ev = match conn.wait_for_event() {
            Ok(e) => e,
            Err(e) => {
                println!(
                    "{{\"ev\":\"error\",\"msg\":{}}}",
                    json_str(&format!("x11: {e}"))
                );
                std::process::exit(1);
            }
        };
        if let Event::PropertyNotify(p) = ev {
            if p.window == root {
                if p.atom == a.client_list || p.atom == a.active {
                    resync(&conn, &a, root, &mut l);
                }
            } else if l.watched.contains(&p.window) {
                // a title, a state or a class of one window changed: read that window again
                match read_window(&conn, &a, p.window) {
                    Some(i) => {
                        l.wins.insert(p.window, i);
                    }
                    None => {
                        l.wins.remove(&p.window);
                    }
                }
                publish(&mut l);
            }
        }
    }
}
