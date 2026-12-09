//! Open windows: the list, the active one and window control, through the `avyx-wm` helper
//! (wlr-foreign-toplevel-management).
use avyx_ui::gtk::glib;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::rc::Rc;

#[derive(Clone, Debug, Default)]
pub struct Win {
    pub id: i64,
    pub app_id: String,
    pub title: String,
    pub active: bool,
    pub min: bool,
    pub max: bool,
    pub full: bool,
}

#[derive(Default)]
struct State {
    wins: BTreeMap<i64, Win>,
    recent: Vec<i64>,
    stdin: Option<ChildStdin>,
    ready: bool,
    listeners: Vec<Rc<dyn Fn()>>,
}

#[derive(Clone)]
pub struct Toplevels {
    st: Rc<RefCell<State>>,
}

impl Toplevels {
    pub fn new() -> Self {
        let t = Toplevels { st: Rc::new(RefCell::new(State::default())) };
        t.start();
        t
    }

    pub fn on_change(&self, f: impl Fn() + 'static) {
        self.st.borrow_mut().listeners.push(Rc::new(f));
    }

    fn start(&self) {
        let Some(exe) = avyx_core::sys::which("avyx-wm") else { return };
        let mut child: Child = match Command::new(exe).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("toplevels: cannot start avyx-wm: {e}");
                return;
            }
        };
        self.st.borrow_mut().stdin = child.stdin.take();
        let out = child.stdout.take().unwrap();
        let (tx, rx) = async_channel::unbounded::<Value>();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if tx.send_blocking(v).is_err() {
                        break;
                    }
                }
            }
            let _ = child.wait();
        });
        let me = self.clone();
        glib::spawn_future_local(async move {
            while let Ok(v) = rx.recv().await {
                me.handle(&v);
            }
        });
    }

    fn handle(&self, v: &Value) {
        {
            let mut st = self.st.borrow_mut();
            if let Some(ev) = v.get("ev").and_then(|e| e.as_str()) {
                if ev == "ready" {
                    st.ready = true;
                }
                return;
            }
            let Some(id) = v.get("id").and_then(|i| i.as_i64()) else { return };
            if v.get("closed").and_then(|c| c.as_bool()).unwrap_or(false) {
                st.wins.remove(&id);
                st.recent.retain(|r| *r != id);
            } else {
                let flag = |k: &str| v.get(k).and_then(|x| x.as_i64()).unwrap_or(0) != 0;
                let w = Win {
                    id,
                    app_id: v.get("app_id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    title: v.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    active: flag("active"),
                    min: flag("min"),
                    max: flag("max"),
                    full: flag("full"),
                };
                if w.active {
                    st.recent.retain(|r| *r != id);
                    st.recent.insert(0, id);
                }
                st.wins.insert(id, w);
            }
        }
        let ls: Vec<Rc<dyn Fn()>> = self.st.borrow().listeners.clone();
        for l in ls {
            l();
        }
    }

    pub fn windows(&self) -> Vec<Win> {
        self.st.borrow().wins.values().cloned().collect()
    }

    pub fn active(&self) -> Option<Win> {
        self.st.borrow().wins.values().find(|w| w.active).cloned()
    }

    /// Windows of an application (by its Wayland app ids), most recently used first.
    pub fn of_app(&self, ids: &[String]) -> Vec<Win> {
        let st = self.st.borrow();
        let mut v: Vec<Win> = st.wins.values().filter(|w| ids.contains(&w.app_id.to_lowercase())).cloned().collect();
        v.sort_by_key(|w| st.recent.iter().position(|r| *r == w.id).unwrap_or(usize::MAX));
        v
    }

    fn send(&self, cmd: &str, id: i64) {
        if let Some(si) = self.st.borrow_mut().stdin.as_mut() {
            let _ = writeln!(si, "{cmd} {id}");
            let _ = si.flush();
        }
    }

    pub fn activate(&self, id: i64) {
        self.send("activate", id);
    }
    pub fn close(&self, id: i64) {
        self.send("close", id);
    }
    pub fn minimize(&self, id: i64) {
        self.send("minimize", id);
    }
    pub fn toggle_maximize(&self, w: &Win) {
        self.send(if w.max { "unmaximize" } else { "maximize" }, w.id);
    }

    /// Bring an application's most recent window forward (un-minimising it); false when it has no window.
    pub fn focus_app(&self, ids: &[String]) -> bool {
        let Some(w) = self.of_app(ids).into_iter().next() else { return false };
        if w.min {
            self.send("unminimize", w.id);
        }
        self.activate(w.id);
        true
    }

    pub fn close_app(&self, ids: &[String]) -> bool {
        let ws = self.of_app(ids);
        for w in &ws {
            self.close(w.id);
        }
        !ws.is_empty()
    }

    pub fn name_of(&self, w: &Win) -> String {
        avyx_core::apps::pretty_name(&w.app_id, &w.title)
    }
}
