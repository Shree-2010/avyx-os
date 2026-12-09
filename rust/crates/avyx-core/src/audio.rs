//! Volume through WirePlumber's wpctl.
use crate::sys;

pub const SINK: &str = "@DEFAULT_AUDIO_SINK@";

/// (volume 0.0..1.5, muted)
pub fn get_volume() -> Option<(f64, bool)> {
    let t = sys::run(&["wpctl", "get-volume", SINK])?;
    let v = t.split_whitespace().nth(1)?.parse::<f64>().ok()?;
    Some((v, t.contains("[MUTED]")))
}

pub fn set_volume(v: f64) {
    let p = format!("{:.2}", v.clamp(0.0, 1.0));
    let _ = sys::run(&["wpctl", "set-volume", "-l", "1.0", SINK, &p]);
}

pub fn set_mute(m: bool) {
    let _ = sys::run(&["wpctl", "set-mute", SINK, if m { "1" } else { "0" }]);
}

/// Output devices: (id, name, is default)
pub fn sinks() -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    let Some(t) = sys::run(&["wpctl", "status"]) else { return out };
    let mut in_sinks = false;
    for l in t.lines() {
        let s = l.trim_matches(|c: char| c == '│' || c == '├' || c == '└' || c == '─' || c == ' ');
        if s.starts_with("Sinks:") {
            in_sinks = true;
            continue;
        }
        if in_sinks {
            if s.is_empty() || s.ends_with(':') {
                break;
            }
            let default = s.starts_with('*');
            let s = s.trim_start_matches('*').trim();
            if let Some((id, rest)) = s.split_once('.') {
                let name = rest.split('[').next().unwrap_or(rest).trim().to_string();
                out.push((id.trim().to_string(), name, default));
            }
        }
    }
    out
}

pub fn set_default_sink(id: &str) {
    let _ = sys::run(&["wpctl", "set-default", id]);
}
