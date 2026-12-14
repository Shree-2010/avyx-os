//! Applications the shell can launch: the built-in AVYX apps plus every installed .desktop application.
use avyx_core::apps::{self, App};
use gtk::gio;
use gtk::prelude::*;

#[derive(Clone)]
pub enum Source {
    Builtin(&'static App),
    Desktop(gio::AppInfo),
}

#[derive(Clone)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub generic: String,
    pub keywords: String,
    pub src: Source,
}

impl AppEntry {
    pub fn builtin(a: &'static App) -> Self {
        AppEntry { id: a.id.to_string(), name: a.name.to_string(), generic: a.generic.to_string(), keywords: a.keywords.to_string(), src: Source::Builtin(a) }
    }

    pub fn desktop(ai: &gio::AppInfo) -> Self {
        let id = ai.id().map(|s| s.to_string()).unwrap_or_else(|| ai.name().to_string());
        let generic = ai
            .downcast_ref::<gio::DesktopAppInfo>()
            .and_then(|d| d.generic_name())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let keywords = ai
            .downcast_ref::<gio::DesktopAppInfo>()
            .map(|d| d.keywords().iter().map(|s| s.to_string()).collect::<Vec<_>>().join(" "))
            .unwrap_or_default();
        AppEntry { id: format!("desktop:{}", id), name: ai.name().to_string(), generic, keywords, src: Source::Desktop(ai.clone()) }
    }

    pub fn available(&self) -> bool {
        match &self.src {
            Source::Builtin(a) => a.available(),
            Source::Desktop(_) => true,
        }
    }

    pub fn image(&self, size: i32) -> gtk::Image {
        let img = match &self.src {
            Source::Builtin(a) => gtk::Image::from_icon_name(&crate::widgets::themed_name(a.icon)),
            Source::Desktop(ai) => match ai.icon() {
                Some(ic) => gtk::Image::from_gicon(&ic),
                None => gtk::Image::from_icon_name("application-x-executable"),
            },
        };
        img.set_pixel_size(size);
        img
    }

    pub fn launch(&self, extra: &[String]) -> bool {
        match &self.src {
            Source::Builtin(a) => {
                let mut v: Vec<String> = a.argv.iter().map(|s| s.to_string()).collect();
                v.extend(extra.iter().cloned());
                avyx_core::config::spawn_vec(&v)
            }
            Source::Desktop(ai) => ai.launch(&[], None::<&gio::AppLaunchContext>).is_ok(),
        }
    }

    /// Wayland app ids (lower case) of this application's windows.
    pub fn wm_ids(&self) -> Vec<String> {
        match &self.src {
            Source::Builtin(a) => a.wm_ids.iter().map(|s| s.to_string()).collect(),
            Source::Desktop(ai) => {
                let mut v = Vec::new();
                if let Some(id) = ai.id() {
                    v.push(id.trim_end_matches(".desktop").to_lowercase());
                }
                if let Some(d) = ai.downcast_ref::<gio::DesktopAppInfo>() {
                    if let Some(w) = d.startup_wm_class() {
                        v.push(w.to_lowercase());
                    }
                }
                v
            }
        }
    }
}

pub fn builtin_entries() -> Vec<AppEntry> {
    apps::BUILTIN.iter().map(AppEntry::builtin).collect()
}

/// Built-in apps (in catalogue order) followed by the other installed applications, sorted by name.
pub fn all_apps() -> Vec<AppEntry> {
    let mut out = builtin_entries();
    let seen: Vec<&str> = apps::BUILTIN.iter().map(|a| a.argv[0]).collect();
    let mut extra: Vec<AppEntry> = Vec::new();
    for ai in gio::AppInfo::all() {
        if !ai.should_show() {
            continue;
        }
        let exe = ai.executable();
        let base = exe.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if seen.contains(&base.as_str()) {
            continue;
        }
        extra.push(AppEntry::desktop(&ai));
    }
    extra.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.extend(extra);
    out
}

pub fn find(id: &str) -> Option<AppEntry> {
    if let Some(a) = apps::by_id(id) {
        return Some(AppEntry::builtin(a));
    }
    let did = id.strip_prefix("desktop:")?;
    gio::DesktopAppInfo::new(did).map(|d| AppEntry::desktop(d.upcast_ref::<gio::AppInfo>()))
}
