//! Screen resolution and scale through wlr-randr (the compositor's wlr-output-management protocol). The choice is kept in
//! the settings file and re-applied at every sign-in.
use crate::config::settings;
use crate::sys;
use serde_json::{json, Map, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    pub w: u32,
    pub h: u32,
    pub hz: f64,
    pub current: bool,
    pub preferred: bool,
}

impl Mode {
    pub fn label(&self) -> String {
        format!("{} × {}  ({:.0} Hz)", self.w, self.h, self.hz)
    }
    pub fn arg(&self) -> String {
        format!("{}x{}@{:.6}", self.w, self.h, self.hz)
    }
}

#[derive(Clone, Debug)]
pub struct Output {
    pub name: String,
    pub enabled: bool,
    pub scale: f64,
    pub modes: Vec<Mode>,
}

pub fn parse(text: &str) -> Vec<Output> {
    let mut outs: Vec<Output> = Vec::new();
    for l in text.lines() {
        if l.is_empty() {
            continue;
        }
        if !l.starts_with(' ') {
            let name = l.split_whitespace().next().unwrap_or("").to_string();
            outs.push(Output { name, enabled: true, scale: 1.0, modes: vec![] });
            continue;
        }
        let Some(o) = outs.last_mut() else { continue };
        let t = l.trim();
        if let Some(v) = t.strip_prefix("Enabled:") {
            o.enabled = v.trim() == "yes";
        } else if let Some(v) = t.strip_prefix("Scale:") {
            o.scale = v.trim().parse().unwrap_or(1.0);
        } else if t.contains(" px, ") && t.contains(" Hz") {
            // "1280x800 px, 59.910000 Hz (preferred, current)"
            let (res, rest) = t.split_once(" px, ").unwrap_or((t, ""));
            let (w, h) = res.split_once('x').unwrap_or(("0", "0"));
            let hz = rest.split_whitespace().next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
            o.modes.push(Mode { w: w.parse().unwrap_or(0), h: h.parse().unwrap_or(0), hz, current: rest.contains("current"), preferred: rest.contains("preferred") });
        }
    }
    outs
}

pub fn outputs() -> Vec<Output> {
    sys::run(&["wlr-randr"]).map(|t| parse(&t)).unwrap_or_default()
}

pub fn set_mode(name: &str, m: &Mode) -> bool {
    sys::run(&["wlr-randr", "--output", name, "--mode", &m.arg()]).is_some()
}

pub fn set_scale(name: &str, scale: f64) -> bool {
    sys::run(&["wlr-randr", "--output", name, "--scale", &format!("{scale:.2}")]).is_some()
}

/// Remembers the choice for the next sign-in.
pub fn save(name: &str, mode: Option<&Mode>, scale: Option<f64>) {
    let mut st = settings().lock().unwrap();
    let mut all: Map<String, Value> = st.get("display").and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let mut e: Map<String, Value> = all.get(name).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    if let Some(m) = mode {
        e.insert("mode".into(), json!(m.arg()));
    }
    if let Some(s) = scale {
        e.insert("scale".into(), json!(s));
    }
    all.insert(name.to_string(), Value::Object(e));
    st.set("display", Value::Object(all));
}

/// Applies what was saved (called by the shell at start).
pub fn apply_saved() {
    let saved = settings().lock().unwrap().get("display").and_then(|v| v.as_object().cloned()).unwrap_or_default();
    for (name, v) in saved {
        if let Some(m) = v.get("mode").and_then(|x| x.as_str()) {
            let _ = sys::run(&["wlr-randr", "--output", &name, "--mode", m]);
        }
        if let Some(s) = v.get("scale").and_then(|x| x.as_f64()) {
            let _ = sys::run(&["wlr-randr", "--output", &name, "--scale", &format!("{s:.2}")]);
        }
    }
}
