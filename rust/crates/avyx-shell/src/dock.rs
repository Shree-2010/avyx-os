//! The dock: pinned applications, running applications, magnification, drag to reorder, right-click menu.
use avyx_core::apps::DEFAULT_DOCK;
use avyx_core::config::{self, px};
use avyx_ui::catalog::{self, AppEntry};
use avyx_ui::gtk::{self, gdk, gio, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use avyx_ui::widgets::{icon, menu_popover, mi};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::autohide::{self, AutoHide};
use crate::toplevels::Toplevels;

const BASE: i32 = 58;
const MAXI: i32 = 86;

struct Item {
    id: String,
    entry: Option<AppEntry>,
    pinned: bool,
    running: bool,
    img: gtk::Image,
    btn: gtk::Button,
}

struct Inner {
    row: gtk::Box,
    items: RefCell<Vec<Item>>,
    apps: RefCell<Vec<AppEntry>>,
    tl: Toplevels,
    magnify: Cell<bool>,
    sig: RefCell<String>,
    /// icon sizes the pointer asks for; the icons move toward them a little every frame
    target: RefCell<Vec<i32>>,
    easing: Cell<bool>,
}

#[derive(Clone)]
pub struct Dock {
    pub win: gtk::Window,
    pub hide: AutoHide,
    inner: Rc<Inner>,
}

/// The pinned applications, the launcher first and exactly once (a saved list from an older version may repeat it).
fn pinned_ids() -> Vec<String> {
    let saved = config::settings().lock().unwrap().get_list("dock_pinned").unwrap_or_else(|| DEFAULT_DOCK.iter().map(|s| s.to_string()).collect());
    let mut v = vec!["launcher".to_string()];
    for id in saved {
        if !v.contains(&id) {
            v.push(id);
        }
    }
    v
}

fn save_pinned(v: &[String]) {
    let arr = serde_json::Value::Array(v.iter().map(|s| serde_json::Value::String(s.clone())).collect());
    config::settings().lock().unwrap().set("dock_pinned", arr);
}

/// False on an X11 desktop (Xfce) unless the session asks for this dock (AVYX_X11_DOCK=1): Plank is the dock there otherwise.
pub fn active() -> bool {
    !avyx_ui::x11::is_x11() || std::env::var_os("AVYX_X11_DOCK").map(|v| v != "0").unwrap_or(false)
}

impl Dock {
    pub fn new(app: &gtk::Application, tl: Toplevels) -> Self {
        let win = layer_window(app, "avyx-dock", Layer::Top, &[Edge::Bottom], 0, KeyboardMode::None);
        let slot = px(MAXI) + px(18);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.set_height_request(slot);
        row.set_valign(gtk::Align::End);
        row.set_margin_start(px(14));
        row.set_margin_end(px(14));
        let plate = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        plate.add_css_class("dock-plate");
        plate.set_valign(gtk::Align::End);
        plate.set_can_target(false);
        plate.set_height_request(px(BASE) + px(22));
        // the plate lies BEHIND the icons: as an overlay on top of them its translucent paint veiled every icon (milky in Light,
        // dim in Dark), which made the Dock look dull. The row still decides the size of the window.
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&plate));
        overlay.add_overlay(&row);
        overlay.set_measure_overlay(&row, true);
        overlay.set_clip_overlay(&row, false);
        // the gap under the plate is part of the window (not a layer-shell margin): a pointer resting on the very edge of
        // the screen is then still "on the Dock" and keeps it up after it was brought back with the edge
        overlay.set_margin_bottom(px(8));
        win.set_child(Some(&overlay));
        avyx_ui::glass::attach(&win, &[plate.clone().upcast::<gtk::Widget>()], px(24));
        // the dock keeps its place when maximised windows are laid out
        avyx_ui::layer::exclusive(&win, px(BASE) + px(22) + px(8));

        let profile_basic = config::profile() == "basic";
        let inner = Rc::new(Inner {
            row,
            items: RefCell::new(Vec::new()),
            apps: RefCell::new(catalog::all_apps()),
            tl,
            magnify: Cell::new(config::settings().lock().unwrap().get_bool("magnify", true) && !profile_basic),
            sig: RefCell::new(String::new()),
            target: RefCell::new(Vec::new()),
            easing: Cell::new(false),
        });
        let hide = AutoHide::new(app, &win, px(BASE) + px(22) + px(8));
        let dock = Dock { win, hide, inner };
        dock.rebuild();

        let d = dock.clone();
        dock.inner.tl.on_change(move || d.sync());
        let d = dock.clone();
        gio::AppInfoMonitor::get().connect_changed(move |_| {
            *d.inner.apps.borrow_mut() = catalog::all_apps();
            d.rebuild();
        });

        // magnification follows the pointer
        let motion = gtk::EventControllerMotion::new();
        let d = dock.clone();
        motion.connect_motion(move |_, x, _| d.magnify_at(Some(x)));
        let d = dock.clone();
        motion.connect_leave(move |_| d.magnify_at(None));
        dock.inner.row.add_controller(motion);
        dock.hide.set_enabled(autohide::wanted("dock_autohide"));
        if active() {
            dock.win.present();
        }
        dock
    }

    fn resolve_window_app(&self, app_id: &str) -> Option<AppEntry> {
        let low = app_id.to_lowercase();
        self.inner.apps.borrow().iter().find(|a| a.wm_ids().contains(&low)).cloned()
    }

    /// Ids of the applications that have windows open, in order of first appearance.
    fn running_ids(&self) -> Vec<(String, Option<AppEntry>)> {
        let mut out: Vec<(String, Option<AppEntry>)> = Vec::new();
        for w in self.inner.tl.windows() {
            if w.app_id.is_empty() {
                continue;
            }
            let (id, entry) = match self.resolve_window_app(&w.app_id) {
                Some(e) => (e.id.clone(), Some(e)),
                None => (format!("win:{}", w.app_id.to_lowercase()), None),
            };
            if !out.iter().any(|(i, _)| *i == id) {
                out.push((id, entry));
            }
        }
        out
    }

    fn is_running(&self, entry: &AppEntry) -> bool {
        !self.inner.tl.of_app(&entry.wm_ids()).is_empty()
    }

    /// Re-read pinned apps and windows and rebuild the row.
    pub fn rebuild(&self) {
        let row = &self.inner.row;
        while let Some(c) = row.first_child() {
            row.remove(&c);
        }
        let pinned = pinned_ids();
        let mut items: Vec<Item> = Vec::new();
        let running = self.running_ids();
        let mut ids: Vec<(String, bool)> = pinned.iter().map(|p| (p.clone(), true)).collect();
        for (id, _) in &running {
            if !pinned.contains(id) {
                ids.push((id.clone(), false));
            }
        }
        for (id, is_pinned) in ids {
            let entry = if id == "launcher" || id == "trash" { None } else { catalog::find(&id).or_else(|| running.iter().find(|(i, _)| *i == id).and_then(|(_, e)| e.clone())) };
            if id != "launcher" && id != "trash" && entry.is_none() && !id.starts_with("win:") {
                continue; // pinned program that is not installed any more
            }
            let size = px(BASE);
            let img = match (&entry, id.as_str()) {
                (_, "launcher") => icon("avyx-launcher", size),
                (Some(e), _) => e.image(size),
                _ => icon("application-x-executable", size),
            };
            let is_run = entry.as_ref().map(|e| self.is_running(e)).unwrap_or(id.starts_with("win:"));
            let btn = self.make_button(&id, &img, entry.as_ref(), is_pinned, is_run);
            items.push(Item { id, entry, pinned: is_pinned, running: is_run, img, btn });
        }
        for it in &items {
            row.append(&it.btn);
        }
        let sep = gtk::Separator::new(gtk::Orientation::Vertical);
        sep.add_css_class("dock-sep");
        sep.set_valign(gtk::Align::End);
        sep.set_height_request(px(BASE));
        row.append(&sep);
        let timg = icon("avyx-trash", px(BASE));
        let tb = self.make_button("trash", &timg, None, false, false);
        row.append(&tb);
        items.push(Item { id: "trash".into(), entry: None, pinned: false, running: false, img: timg, btn: tb });
        *self.inner.items.borrow_mut() = items;
        let sig = self.signature();
        *self.inner.sig.borrow_mut() = sig;
    }

    fn signature(&self) -> String {
        let apps = self.inner.apps.borrow();
        let mut s = String::new();
        for id in pinned_ids() {
            let run = apps.iter().find(|a| a.id == id).map(|e| self.is_running(e)).unwrap_or(false);
            s.push_str(&format!("{id}:{run};"));
        }
        drop(apps);
        for (id, _) in self.running_ids() {
            s.push_str(&format!("r{id};"));
        }
        s
    }

    /// Window list changed: rebuild only when the set of running applications changed.
    fn sync(&self) {
        if *self.inner.sig.borrow() != self.signature() {
            self.rebuild();
        }
    }

    fn make_button(&self, id: &str, img: &gtk::Image, entry: Option<&AppEntry>, pinned: bool, running: bool) -> gtk::Button {
        let btn = gtk::Button::new();
        btn.add_css_class("dock-item");
        btn.set_valign(gtk::Align::End);
        let col = gtk::Box::new(gtk::Orientation::Vertical, px(2));
        col.set_valign(gtk::Align::End);
        img.set_valign(gtk::Align::End);
        img.add_css_class("dock-icon");
        col.append(img);
        let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        dot.add_css_class("dock-dot");
        dot.set_halign(gtk::Align::Center);
        dot.set_opacity(if running { 1.0 } else { 0.0 });
        col.append(&dot);
        btn.set_child(Some(&col));
        let name = match (id, entry) {
            ("launcher", _) => "Applications".to_string(),
            ("trash", _) => "Trash".to_string(),
            (_, Some(e)) => e.name.clone(),
            _ => avyx_core::apps::pretty_name(id.trim_start_matches("win:"), ""),
        };
        btn.set_tooltip_text(Some(&name));

        let (d, id1, e1) = (self.clone(), id.to_string(), entry.cloned());
        btn.connect_clicked(move |_| d.activate_item(&id1, e1.as_ref()));

        // right-click menu
        let right = gtk::GestureClick::new();
        right.set_button(3);
        let (d, id2, e2, b2) = (self.clone(), id.to_string(), entry.cloned(), btn.clone());
        right.connect_pressed(move |_, _, _, _| d.context_menu(&b2, &id2, e2.as_ref(), pinned));
        btn.add_controller(right);

        // drag to reorder / pin
        if id != "launcher" && id != "trash" {
            let ds = gtk::DragSource::new();
            ds.set_actions(gdk::DragAction::MOVE);
            let idc = id.to_string();
            ds.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&idc.to_value())));
            btn.add_controller(ds);
        }
        if id != "trash" {
            let dt = gtk::DropTarget::new(String::static_type(), gdk::DragAction::MOVE);
            let (d, target) = (self.clone(), id.to_string());
            dt.connect_drop(move |_, value, _, _| match value.get::<String>() {
                Ok(src) => {
                    let (d, target) = (d.clone(), target.clone());
                    glib::idle_add_local_once(move || d.move_before(&src, &target));
                    true
                }
                Err(_) => false,
            });
            btn.add_controller(dt);
        }
        btn
    }

    fn move_before(&self, src: &str, target: &str) {
        if src == target || src == "launcher" {
            return;
        }
        let mut v = pinned_ids();
        v.retain(|x| x != src);
        let pos = v.iter().position(|x| x == target).unwrap_or(v.len());
        v.insert(pos.max(1), src.to_string()); // the launcher always stays first
        save_pinned(&v);
        self.rebuild();
    }

    fn activate_item(&self, id: &str, entry: Option<&AppEntry>) {
        match id {
            "launcher" => crate::shell::invoke("launcher"),
            "trash" => crate::shell::invoke("path:trash:///"),
            _ => {
                if let Some(e) = entry {
                    if !self.is_running(e) {
                        self.bounce(id);
                    }
                    crate::shell::launch_app(e, &[]);
                } else if let Some(w) = self.inner.tl.windows().into_iter().find(|w| format!("win:{}", w.app_id.to_lowercase()) == id) {
                    self.inner.tl.activate(w.id);
                }
            }
        }
    }

    /// The icon hops three times, each hop lower than the last, while an application starts. The dock row has a fixed
    /// height that is larger than the icons, so the hop never changes the size of the dock window.
    fn bounce(&self, id: &str) {
        let Some(col) = self.inner.items.borrow().iter().find(|i| i.id == id).and_then(|i| i.btn.child()) else { return };
        let amp = px(18) as f64;
        let start = std::time::Instant::now();
        let weak = col.downgrade();
        glib::timeout_add_local(std::time::Duration::from_millis(16), move || {
            let Some(col) = weak.upgrade() else { return glib::ControlFlow::Break };
            let t = start.elapsed().as_secs_f64() / 1.1;
            if t >= 1.0 {
                col.set_margin_bottom(0);
                return glib::ControlFlow::Break;
            }
            let hop = (t * 3.0 * std::f64::consts::PI).sin().abs() * (1.0 - t);
            col.set_margin_bottom((amp * hop).round() as i32);
            glib::ControlFlow::Continue
        });
    }

    fn context_menu(&self, btn: &gtk::Button, id: &str, entry: Option<&AppEntry>, pinned: bool) {
        let mut items = Vec::new();
        match id {
            "launcher" => items.push(mi("Open Applications", "open-launcher", "")),
            "trash" => {
                items.push(mi("Open Trash", "open-trash", ""));
            }
            _ => {
                let running = entry.map(|e| self.is_running(e)).unwrap_or(true);
                items.push(mi(if running { "Open New Window" } else { "Open" }, "open", ""));
                if running {
                    items.push(mi("Show Windows", "show", ""));
                    items.push(mi("Quit", "quit", ""));
                }
                items.push(None);
                items.push(mi(if pinned { "Remove from Dock" } else { "Keep in Dock" }, if pinned { "unpin" } else { "pin" }, ""));
            }
        }
        let (d, idc, e) = (self.clone(), id.to_string(), entry.cloned());
        let pop = menu_popover(btn, items, move |cmd| d.menu_cmd(cmd, &idc, e.as_ref()));
        pop.set_position(gtk::PositionType::Top);
        pop.set_halign(gtk::Align::Center);
        pop.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    }

    fn menu_cmd(&self, cmd: &str, id: &str, entry: Option<&AppEntry>) {
        match cmd {
            "open-launcher" => crate::shell::invoke("launcher"),
            "open-trash" => crate::shell::invoke("path:trash:///"),
            "open" => {
                if let Some(e) = entry {
                    if !e.launch(&[]) {
                        crate::shell::toast(&format!("Could not start {}", e.name));
                    }
                }
            }
            "show" => {
                if let Some(e) = entry {
                    self.inner.tl.focus_app(&e.wm_ids());
                }
            }
            "quit" => {
                if let Some(e) = entry {
                    self.inner.tl.close_app(&e.wm_ids());
                }
            }
            "pin" => {
                let mut v = pinned_ids();
                if !v.iter().any(|x| x == id) {
                    v.push(id.to_string());
                }
                save_pinned(&v);
                self.rebuild();
            }
            "unpin" => {
                let mut v = pinned_ids();
                v.retain(|x| x != id);
                save_pinned(&v);
                self.rebuild();
            }
            _ => {}
        }
    }

    fn magnify_at(&self, x: Option<f64>) {
        let on = self.inner.magnify.get();
        let targets: Vec<i32> = self
            .inner
            .items
            .borrow()
            .iter()
            .map(|it| match (x, on) {
                (Some(px_x), true) => match it.btn.compute_bounds(&self.inner.row) {
                    Some(b) => {
                        let c = (b.x() + b.width() / 2.0) as f64;
                        let d = (c - px_x) / px(70) as f64;
                        let k = (-d * d).exp();
                        px(BASE) + ((px(MAXI) - px(BASE)) as f64 * k).round() as i32
                    }
                    None => px(BASE),
                },
                _ => px(BASE),
            })
            .collect();
        *self.inner.target.borrow_mut() = targets;
        if !self.inner.easing.get() {
            self.inner.easing.set(true);
            let d = self.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(16), move || d.ease_step());
        }
    }

    /// One frame of the zoom: every icon covers 40 % of the way to the size the pointer asks for, so the icons swell when
    /// the pointer arrives and settle back when it leaves instead of jumping.
    fn ease_step(&self) -> glib::ControlFlow {
        let items = self.inner.items.borrow();
        let target = self.inner.target.borrow();
        let mut moving = false;
        for (i, it) in items.iter().enumerate() {
            let goal = target.get(i).copied().unwrap_or(px(BASE));
            let cur = it.img.pixel_size();
            if cur == goal {
                continue;
            }
            if cur <= 0 {
                it.img.set_pixel_size(goal);
                continue;
            }
            let diff = goal - cur;
            let step = (diff as f64 * 0.4).round() as i32;
            let step = if step == 0 { diff.signum() } else { step };
            it.img.set_pixel_size(cur + step);
            moving = true;
        }
        if moving {
            glib::ControlFlow::Continue
        } else {
            self.inner.easing.set(false);
            glib::ControlFlow::Break
        }
    }

    pub fn magnify_enabled(&self, on: bool) {
        self.inner.magnify.set(on && config::profile() != "basic");
    }

    /// Position (screen x of the item centre) of an application's dock icon; used for the minimise animation.
    pub fn icon_center(&self, id: &str) -> Option<(f64, f64)> {
        let items = self.inner.items.borrow();
        let it = items.iter().find(|i| i.id == id)?;
        let b = it.btn.compute_bounds(&self.inner.row)?;
        Some(((b.x() + b.width() / 2.0) as f64, (b.y() + b.height() / 2.0) as f64))
    }
}
