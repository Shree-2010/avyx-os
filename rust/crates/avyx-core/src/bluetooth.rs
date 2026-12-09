//! Bluetooth through bluetoothctl (BlueZ).
use crate::sys;

#[derive(Clone, Debug)]
pub struct Device {
    pub mac: String,
    pub name: String,
    pub connected: bool,
    pub paired: bool,
}

pub fn has_hw() -> bool {
    std::fs::read_dir("/sys/class/bluetooth").map(|mut d| d.next().is_some()).unwrap_or(false)
}

pub fn powered() -> Option<bool> {
    let t = sys::run(&["bluetoothctl", "show"])?;
    t.lines().find(|l| l.trim_start().starts_with("Powered:")).map(|l| l.contains("yes"))
}

pub fn set_power(on: bool) -> bool {
    sys::run(&["bluetoothctl", "power", if on { "on" } else { "off" }]).is_some()
}

pub fn devices() -> Vec<Device> {
    let mut out = Vec::new();
    for l in sys::run(&["bluetoothctl", "devices"]).unwrap_or_default().lines() {
        let mut it = l.splitn(3, ' ');
        if it.next() != Some("Device") {
            continue;
        }
        let (Some(mac), Some(name)) = (it.next(), it.next()) else { continue };
        let info = sys::run(&["bluetoothctl", "info", mac]).unwrap_or_default();
        out.push(Device {
            mac: mac.to_string(),
            name: name.to_string(),
            connected: info.lines().any(|l| l.trim() == "Connected: yes"),
            paired: info.lines().any(|l| l.trim() == "Paired: yes"),
        });
    }
    out
}

pub fn connect(mac: &str) -> Result<(), String> {
    sys::run_err(&["bluetoothctl", "connect", mac], 25).map(|_| ())
}

pub fn disconnect(mac: &str) -> bool {
    sys::run(&["bluetoothctl", "disconnect", mac]).is_some()
}

pub fn scan_for(secs: u32) {
    let _ = sys::run_t(&["bluetoothctl", "--timeout", &secs.to_string(), "scan", "on"], secs + 3);
}
