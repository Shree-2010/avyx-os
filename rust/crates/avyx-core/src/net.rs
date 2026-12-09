//! Networking through NetworkManager (nmcli).
use crate::sys;

#[derive(Clone, Debug, PartialEq)]
pub struct Ap {
    pub ssid: String,
    pub signal: u32,
    pub secure: bool,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Wifi,
    Ethernet,
    None,
}

/// Split an `nmcli -t` line on unescaped colons.
pub fn split_terse(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut esc = false;
    for c in line.chars() {
        if esc {
            out.last_mut().unwrap().push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == ':' {
            out.push(String::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
    }
    out
}

pub fn available() -> bool {
    sys::which("nmcli").is_some()
}

pub fn kind() -> Kind {
    let Some(t) = sys::run(&["nmcli", "-t", "-f", "TYPE,STATE", "device"]) else { return Kind::None };
    let mut k = Kind::None;
    for l in t.lines() {
        let f = split_terse(l);
        if f.len() >= 2 && f[1] == "connected" {
            match f[0].as_str() {
                "wifi" => return Kind::Wifi,
                "ethernet" => k = Kind::Ethernet,
                _ => {}
            }
        }
    }
    k
}

pub fn has_wifi_hw() -> bool {
    sys::run(&["nmcli", "-t", "-f", "TYPE", "device"]).map(|t| t.lines().any(|l| l.trim() == "wifi")).unwrap_or(false)
}

pub fn wifi_enabled() -> Option<bool> {
    sys::run(&["nmcli", "radio", "wifi"]).map(|s| s.trim() == "enabled")
}

pub fn set_wifi(on: bool) -> bool {
    sys::run(&["nmcli", "radio", "wifi", if on { "on" } else { "off" }]).is_some()
}

pub fn scan(rescan: bool) -> Vec<Ap> {
    let mut args = vec!["nmcli", "-t", "-f", "ACTIVE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list"];
    if rescan {
        args.extend(["--rescan", "yes"]);
    }
    let mut out: Vec<Ap> = Vec::new();
    for l in sys::run_t(&args, 15).unwrap_or_default().lines() {
        let f = split_terse(l);
        if f.len() < 4 || f[1].is_empty() {
            continue;
        }
        let ap = Ap { ssid: f[1].clone(), signal: f[2].parse().unwrap_or(0), secure: !f[3].is_empty() && f[3] != "--", active: f[0] == "yes" };
        if let Some(e) = out.iter_mut().find(|a| a.ssid == ap.ssid) {
            if ap.signal > e.signal || ap.active {
                *e = ap;
            }
        } else {
            out.push(ap);
        }
    }
    out.sort_by(|a, b| b.active.cmp(&a.active).then(b.signal.cmp(&a.signal)));
    out
}

pub fn connect(ssid: &str, password: Option<&str>) -> Result<(), String> {
    let mut args = vec!["nmcli", "dev", "wifi", "connect", ssid];
    if let Some(p) = password {
        args.extend(["password", p]);
    }
    sys::run_err(&args, 40).map(|_| ())
}

pub fn disconnect_wifi() -> bool {
    sys::run(&["nmcli", "dev", "disconnect", "wlan0"]).is_some()
}

/// Name of the active connection, if any.
pub fn active_name() -> Option<String> {
    let t = sys::run(&["nmcli", "-t", "-f", "NAME,TYPE", "connection", "show", "--active"])?;
    t.lines().map(split_terse).find(|f| f.len() >= 2 && f[1] != "loopback").map(|f| f[0].clone())
}

pub fn known_connection(ssid: &str) -> bool {
    sys::run(&["nmcli", "-t", "-f", "NAME", "connection", "show"]).map(|t| t.lines().any(|l| split_terse(l)[0] == ssid)).unwrap_or(false)
}
