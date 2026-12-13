//! Light or dark appearance. The choice (`appearance` in Settings) is "auto", "light" or "dark"; Automatic follows the
//! clock: light from 07:00 to 19:00, dark otherwise. `AVYX_APPEARANCE=light|dark` overrides everything (tests).
use std::os::raw::{c_char, c_int, c_long};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    Light,
    Dark,
}

#[repr(C)]
struct Tm {
    tm_sec: c_int,
    tm_min: c_int,
    tm_hour: c_int,
    tm_mday: c_int,
    tm_mon: c_int,
    tm_year: c_int,
    tm_wday: c_int,
    tm_yday: c_int,
    tm_isdst: c_int,
    tm_gmtoff: c_long,
    tm_zone: *const c_char,
}

extern "C" {
    fn time(t: *mut i64) -> i64;
    fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
}

/// The hour of the day (0 to 23) in the local time zone.
pub fn local_hour() -> u32 {
    unsafe {
        let t = time(std::ptr::null_mut());
        let mut tm: Tm = std::mem::zeroed();
        if localtime_r(&t, &mut tm).is_null() {
            return 12;
        }
        tm.tm_hour.clamp(0, 23) as u32
    }
}

/// "auto", "light" or "dark", read fresh from the settings file so that every program sees a change made elsewhere.
pub fn choice() -> String {
    if let Ok(v) = std::env::var("AVYX_APPEARANCE") {
        if matches!(v.as_str(), "light" | "dark") {
            return v;
        }
    }
    let path = crate::config::cfg_dir().join("shell.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("appearance").and_then(|a| a.as_str()).map(|s| s.to_string()))
        .filter(|s| matches!(s.as_str(), "light" | "dark" | "auto"))
        .unwrap_or_else(|| "auto".to_string())
}

pub fn resolve_choice(choice: &str, hour: u32) -> Appearance {
    match choice {
        "light" => Appearance::Light,
        "dark" => Appearance::Dark,
        _ => {
            if (7..19).contains(&hour) {
                Appearance::Light
            } else {
                Appearance::Dark
            }
        }
    }
}

/// The appearance in use right now.
pub fn resolve() -> Appearance {
    resolve_choice(&choice(), local_hour())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_follows_the_clock() {
        assert_eq!(resolve_choice("auto", 6), Appearance::Dark);
        assert_eq!(resolve_choice("auto", 7), Appearance::Light);
        assert_eq!(resolve_choice("auto", 18), Appearance::Light);
        assert_eq!(resolve_choice("auto", 19), Appearance::Dark);
        assert_eq!(resolve_choice("light", 23), Appearance::Light);
        assert_eq!(resolve_choice("dark", 12), Appearance::Dark);
    }
}
