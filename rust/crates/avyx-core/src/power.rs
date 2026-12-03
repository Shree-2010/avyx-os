//! Battery and display brightness from /sys.
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Battery {
    pub percent: u32,
    pub charging: bool,
    pub status: String,
}

fn supplies(kind: &str) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(rd) = fs::read_dir("/sys/class/power_supply") {
        for e in rd.flatten() {
            let p = e.path();
            if fs::read_to_string(p.join("type")).map(|t| t.trim() == kind).unwrap_or(false) {
                v.push(p);
            }
        }
    }
    v.sort();
    v
}

pub fn battery() -> Option<Battery> {
    let p = supplies("Battery").into_iter().next()?;
    let percent = fs::read_to_string(p.join("capacity")).ok()?.trim().parse().ok()?;
    let status = fs::read_to_string(p.join("status")).unwrap_or_default().trim().to_string();
    Some(Battery { percent, charging: status == "Charging", status })
}

pub fn on_ac() -> Option<bool> {
    let ac = supplies("Mains");
    if ac.is_empty() {
        return None;
    }
    Some(ac.iter().any(|p| fs::read_to_string(p.join("online")).map(|t| t.trim() == "1").unwrap_or(false)))
}

fn backlight() -> Option<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir("/sys/class/backlight").ok()?.flatten().map(|e| e.path()).collect();
    v.sort();
    v.into_iter().next()
}

/// Brightness in percent, when the machine has a backlight.
pub fn brightness() -> Option<u32> {
    let p = backlight()?;
    let cur: f64 = fs::read_to_string(p.join("brightness")).ok()?.trim().parse().ok()?;
    let max: f64 = fs::read_to_string(p.join("max_brightness")).ok()?.trim().parse().ok()?;
    if max <= 0.0 {
        return None;
    }
    Some((cur / max * 100.0).round() as u32)
}

pub fn set_brightness(pct: u32) -> bool {
    let Some(p) = backlight() else { return false };
    let Some(max) = fs::read_to_string(p.join("max_brightness")).ok().and_then(|t| t.trim().parse::<f64>().ok()) else { return false };
    let v = ((pct.clamp(3, 100) as f64 / 100.0) * max).round() as u64;
    fs::write(p.join("brightness"), v.to_string()).is_ok()
}
