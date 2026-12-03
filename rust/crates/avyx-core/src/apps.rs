//! Catalogue of the built-in AVYX applications.
use crate::sys;

#[derive(Clone, Debug)]
pub struct App {
    pub id: &'static str,
    pub name: &'static str,
    /// Icon name in the AVYX Aura icon theme.
    pub icon: &'static str,
    pub argv: &'static [&'static str],
    pub generic: &'static str,
    pub keywords: &'static str,
    /// Wayland app ids (lower case) the compositor reports for this application's windows.
    pub wm_ids: &'static [&'static str],
}

impl App {
    pub fn available(&self) -> bool {
        !self.argv.is_empty() && sys::which(self.argv[0]).is_some()
    }
}

pub const BUILTIN: &[App] = &[
    App { id: "browser", name: "Web Browser", icon: "avyx-browser", argv: &["avyx-browser"], generic: "Internet",
          keywords: "brave chrome firefox internet web",
          wm_ids: &["brave-browser", "brave", "brave-browser-stable", "chromium", "firefox"] },
    App { id: "files", name: "Files", icon: "avyx-files", argv: &["avyx-files"], generic: "File Manager",
          keywords: "folder explorer manager", wm_ids: &["org.avyx.files"] },
    App { id: "terminal", name: "Terminal", icon: "avyx-terminal", argv: &["foot"], generic: "Command Line",
          keywords: "console shell bash cli", wm_ids: &["foot"] },
    App { id: "settings", name: "Settings", icon: "avyx-settings", argv: &["avyx-settings"], generic: "Preferences",
          keywords: "preferences configuration wifi display", wm_ids: &["org.avyx.settings"] },
    App { id: "videos", name: "Videos", icon: "avyx-video", argv: &["avyx-media"], generic: "Media Player",
          keywords: "movie player film", wm_ids: &["org.avyx.media"] },
    App { id: "music", name: "Music", icon: "avyx-music", argv: &["avyx-media", "--audio"], generic: "Audio Player",
          keywords: "songs audio player", wm_ids: &["org.avyx.media"] },
    App { id: "photos", name: "Photos", icon: "avyx-photos", argv: &["avyx-photos"], generic: "Image Viewer",
          keywords: "pictures images viewer gallery", wm_ids: &["org.avyx.photos"] },
    App { id: "calculator", name: "Calculator", icon: "avyx-calculator", argv: &["avyx-calculator"], generic: "Calculator",
          keywords: "math", wm_ids: &["org.avyx.calculator"] },
    App { id: "editor", name: "Text Editor", icon: "avyx-notes", argv: &["avyx-editor"], generic: "Text Editor",
          keywords: "notes write code", wm_ids: &["org.avyx.editor"] },
    App { id: "store", name: "AVYX Store", icon: "avyx-store", argv: &["avyx-store"], generic: "Software",
          keywords: "install apps packages", wm_ids: &["org.avyx.store"] },
    App { id: "monitor", name: "System Monitor", icon: "avyx-system-monitor", argv: &["avyx-monitor"], generic: "System Monitor",
          keywords: "cpu memory processes task manager", wm_ids: &["org.avyx.monitor"] },
    App { id: "screenshot", name: "Screenshot", icon: "avyx-camera", argv: &["avyx-screenshot"], generic: "Screenshot",
          keywords: "capture screen", wm_ids: &["org.avyx.screenshot"] },
];

pub fn by_id(id: &str) -> Option<&'static App> {
    BUILTIN.iter().find(|a| a.id == id)
}

/// Ids shown in the dock by default; "|" is the separator before the trash.
pub const DEFAULT_DOCK: &[&str] = &["launcher", "files", "store", "browser", "terminal", "settings", "photos", "videos", "music", "editor"];

/// Name for a window of a program we do not know by id.
pub fn pretty_name(app_id: &str, title: &str) -> String {
    let low = app_id.to_lowercase();
    match low.as_str() {
        "brave-browser" | "brave" | "brave-browser-stable" => return "Brave".into(),
        "mpv" => return "Media Player".into(),
        _ => {}
    }
    for a in BUILTIN {
        if a.wm_ids.contains(&low.as_str()) {
            return a.name.to_string();
        }
    }
    let base = if !app_id.is_empty() { app_id } else if !title.is_empty() { title } else { "Desktop" };
    let last = base.rsplit('.').next().unwrap_or(base).replace('-', " ");
    let mut c = last.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Desktop".into(),
    }
}
