//! Paths, persistent settings and the shared UI scale.
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

pub const ACCENT_HEX: &str = "#0a84ff";
pub const VERSION: &str = "27A1";

pub fn data_dir() -> PathBuf {
    std::env::var_os("AVYX_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/usr/share/avyx"))
}

pub fn is_test() -> bool {
    std::env::var_os("AVYX_TEST").is_some()
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

pub fn cfg_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config"));
    base.join("avyx")
}

pub fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// Graphics profile chosen by the session script: full | basic.
pub fn profile() -> String {
    if let Ok(p) = std::env::var("AVYX_GFX") {
        if !p.is_empty() {
            return p;
        }
    }
    std::fs::read_to_string("/run/avyx/gfx-profile").map(|s| s.trim().to_string()).unwrap_or_else(|_| "full".into())
}

/// The live session (running from the ISO) as opposed to an installed system.
pub fn is_live() -> bool {
    std::path::Path::new("/etc/avyx/live.conf").exists()
}

pub fn is_installed() -> bool {
    std::path::Path::new("/etc/avyx/installed").exists()
}

static SCALE_MILLI: AtomicU32 = AtomicU32::new(1000);

pub fn set_scale(s: f64) {
    SCALE_MILLI.store((s * 1000.0).round() as u32, Ordering::Relaxed);
}

pub fn scale() -> f64 {
    SCALE_MILLI.load(Ordering::Relaxed) as f64 / 1000.0
}

/// Scale a design pixel value (reference design is 1536x1024) to this screen.
pub fn px(n: i32) -> i32 {
    ((n as f64 * scale()).round() as i32).max(1)
}

/// Scale factor for a screen of w x h pixels.
pub fn scale_for(w: i32, h: i32) -> f64 {
    let auto = ((w as f64 / 1536.0).min(h as f64 / 1024.0) * 1.04).clamp(0.78, 1.35);
    // "Interface size" in Settings (percent of the automatic size)
    let user = settings().lock().map(|s| s.get_i64("ui_scale", 100)).unwrap_or(100).clamp(70, 150) as f64 / 100.0;
    (auto * user).clamp(0.6, 1.8)
}

pub fn wallpaper_path() -> Option<PathBuf> {
    if let Some(p) = settings().lock().unwrap().get_str("wallpaper") {
        let p = PathBuf::from(p);
        if p.exists() {
            return Some(p);
        }
    }
    // no wallpaper chosen: the dusk scene in the dark appearance, the daylight scene in the light one
    if crate::appearance::resolve() == crate::appearance::Appearance::Light {
        let p = data_dir().join("wallpapers/daylight.jpg");
        if p.exists() {
            return Some(p);
        }
    }
    let p = data_dir().join("wallpapers/default.jpg");
    p.exists().then_some(p)
}

pub struct Settings {
    path: PathBuf,
    data: Map<String, Value>,
}

impl Settings {
    fn load() -> Self {
        let path = cfg_dir().join("shell.json");
        let data = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        Settings { path, data }
    }
    pub fn reload(&mut self) {
        *self = Settings::load();
    }
    pub fn get(&self, k: &str) -> Option<&Value> {
        self.data.get(k)
    }
    pub fn get_str(&self, k: &str) -> Option<String> {
        self.data.get(k).and_then(|v| v.as_str()).map(|s| s.to_string())
    }
    pub fn get_bool(&self, k: &str, default: bool) -> bool {
        self.data.get(k).and_then(|v| v.as_bool()).unwrap_or(default)
    }
    pub fn get_i64(&self, k: &str, default: i64) -> i64 {
        self.data.get(k).and_then(|v| v.as_i64()).unwrap_or(default)
    }
    pub fn get_list(&self, k: &str) -> Option<Vec<String>> {
        self.data
            .get(k)
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
    }
    pub fn remove(&mut self, k: &str) {
        if self.data.remove(k).is_some() {
            self.set_raw_save();
        }
    }
    fn set_raw_save(&self) {
        let _ = std::fs::create_dir_all(self.path.parent().unwrap());
        let tmp = self.path.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(&Value::Object(self.data.clone())).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }
    pub fn set(&mut self, k: &str, v: Value) {
        self.data.insert(k.to_string(), v);
        let _ = std::fs::create_dir_all(self.path.parent().unwrap());
        let tmp = self.path.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(&Value::Object(self.data.clone())).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }
}

pub fn settings() -> &'static Mutex<Settings> {
    static S: OnceLock<Mutex<Settings>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Settings::load()))
}

/// Start a program detached from the caller; the child is reaped in the background. Returns false when it cannot start.
pub fn spawn(argv: &[&str]) -> bool {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    if argv.is_empty() {
        return false;
    }
    match Command::new(argv[0])
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
    {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}

pub fn spawn_vec(argv: &[String]) -> bool {
    let v: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
    spawn(&v)
}
