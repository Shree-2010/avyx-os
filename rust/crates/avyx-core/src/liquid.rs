//! AVYX Liquid, the settings: the colour of the liquid (a hue in degrees), how lively it moves (the wave, 0 to 100) and
//! whether a click sends a ripple across the window. Every program reads them fresh from the settings file (at most once
//! a second), so a change made in Settings reaches the open windows, the desktop and the other desktops' GTK programs.
//! `AVYX_LIQUID_HUE`, `AVYX_LIQUID_WAVE` and `AVYX_LIQUID_RIPPLES` override the file (tests).
use std::cell::RefCell;
use std::time::{Duration, Instant};

/// The blue of the system accent (#007aff). While the hue is this one, the exact system blue is used.
pub const DEFAULT_HUE: i32 = 211;
pub const DEFAULT_WAVE: i32 = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Liquid {
    /// The colour of the liquid, 0 to 359 degrees.
    pub hue: i32,
    /// How lively it moves, 0 (perfectly still) to 100.
    pub wave: i32,
    /// A ripple spreads from every click.
    pub ripples: bool,
}

impl Default for Liquid {
    fn default() -> Self {
        Liquid { hue: DEFAULT_HUE, wave: DEFAULT_WAVE, ripples: true }
    }
}

fn env_i32(name: &str) -> Option<i32> {
    std::env::var(name).ok().and_then(|v| v.trim().parse::<i32>().ok())
}

/// Reads the settings file now.
pub fn read() -> Liquid {
    let mut l = Liquid::default();
    let path = crate::config::cfg_dir().join("shell.json");
    if let Some(v) = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
        if let Some(h) = v.get("liquid_hue").and_then(|x| x.as_i64()) {
            l.hue = h as i32;
        }
        if let Some(w) = v.get("liquid_wave").and_then(|x| x.as_i64()) {
            l.wave = w as i32;
        }
        if let Some(r) = v.get("liquid_ripples").and_then(|x| x.as_bool()) {
            l.ripples = r;
        }
    }
    if let Some(h) = env_i32("AVYX_LIQUID_HUE") {
        l.hue = h;
    }
    if let Some(w) = env_i32("AVYX_LIQUID_WAVE") {
        l.wave = w;
    }
    if let Some(r) = env_i32("AVYX_LIQUID_RIPPLES") {
        l.ripples = r != 0;
    }
    l.hue = l.hue.rem_euclid(360);
    l.wave = l.wave.clamp(0, 100);
    l
}

thread_local! {
    static CACHE: RefCell<Option<(Instant, Liquid)>> = const { RefCell::new(None) };
}

/// The liquid settings in use now (the settings file is read again when the last read is more than a second old).
pub fn current() -> Liquid {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((at, l)) = *c {
            if at.elapsed() < Duration::from_secs(1) {
                return l;
            }
        }
        let l = read();
        *c = Some((Instant::now(), l));
        l
    })
}

/// HSL (hue in degrees, saturation and lightness 0 to 1) as red, green, blue (each 0 to 1).
pub fn hsl(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    (r + m, g + m, b + m)
}

/// The colour of the liquid as red, green, blue (each 0 to 1): the system blue for the default hue.
pub fn rgb(hue: i32) -> (f64, f64, f64) {
    if hue == DEFAULT_HUE {
        return (0.0, 122.0 / 255.0, 1.0);
    }
    hsl(hue as f64, 1.0, 0.52)
}

/// `#rrggbb` of a colour given as red, green, blue (each 0 to 1).
pub fn hex(c: (f64, f64, f64)) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c.0), b(c.1), b(c.2))
}

/// `rgba(r,g,b,a)` of a colour given as red, green, blue (each 0 to 1).
pub fn rgba(c: (f64, f64, f64), alpha: f64) -> String {
    let b = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("rgba({},{},{},{:.2})", b(c.0), b(c.1), b(c.2), alpha)
}

/// Mixes a colour towards white (`amount` above 0) or towards black (below 0).
pub fn shade(c: (f64, f64, f64), amount: f64) -> (f64, f64, f64) {
    let (t, k) = if amount >= 0.0 { (1.0, amount) } else { (0.0, -amount) };
    (c.0 + (t - c.0) * k, c.1 + (t - c.1) * k, c.2 + (t - c.2) * k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_hue_is_the_system_blue() {
        assert_eq!(hex(rgb(DEFAULT_HUE)), "#007aff");
    }

    #[test]
    fn hues_make_the_expected_colours() {
        assert_eq!(hex(hsl(0.0, 1.0, 0.5)), "#ff0000");
        assert_eq!(hex(hsl(120.0, 1.0, 0.5)), "#00ff00");
        assert_eq!(hex(hsl(240.0, 1.0, 0.5)), "#0000ff");
        assert_eq!(hex(shade((0.0, 0.0, 0.0), 0.5)), "#808080");
        assert_eq!(rgba((1.0, 0.0, 0.0), 0.5), "rgba(255,0,0,0.50)");
    }

    #[test]
    fn values_are_kept_in_range() {
        let l = read();
        assert!((0..360).contains(&l.hue));
        assert!((0..=100).contains(&l.wave));
    }
}
