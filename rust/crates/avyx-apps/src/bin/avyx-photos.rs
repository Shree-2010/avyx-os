//! AVYX Photos: view pictures of a folder. Left/Right = previous/next, + / - zoom, 0 = fit to window, F11 = full screen.
use avyx_apps::{args, button, header, run};
use avyx_core::config::{home, px};
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "svg", "webp", "ico"];

struct Ph {
    win: gtk::ApplicationWindow,
    pic: gtk::Picture,
    info: gtk::Label,
    files: RefCell<Vec<PathBuf>>,
    idx: Cell<usize>,
    zoom: Cell<f64>, // 0 = fit
    dims: Cell<(i32, i32)>,
}

fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| EXTS.contains(&e.to_lowercase().as_str())).unwrap_or(false)
}

fn folder_images(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && is_image(p)).collect()).unwrap_or_default();
    v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
    v
}

impl Ph {
    fn apply_zoom(&self) {
        let z = self.zoom.get();
        let (w, h) = self.dims.get();
        if z <= 0.0 || w == 0 {
            self.pic.set_can_shrink(true);
            self.pic.set_size_request(-1, -1);
        } else {
            self.pic.set_can_shrink(false);
            self.pic.set_size_request((w as f64 * z) as i32, (h as f64 * z) as i32);
        }
    }

    fn show(&self) {
        let files = self.files.borrow();
        let Some(p) = files.get(self.idx.get()) else {
            self.info.set_text("No pictures here. Use Open to choose one.");
            self.pic.set_paintable(None::<&gdk::Paintable>);
            return;
        };
        match gdk::Texture::from_filename(p) {
            Ok(t) => {
                self.dims.set((t.width(), t.height()));
                self.pic.set_paintable(Some(&t));
                self.zoom.set(0.0);
                self.apply_zoom();
                let size = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                self.info.set_text(&format!("{name}   {}×{}   {:.1} MB   ({} of {})", t.width(), t.height(), size as f64 / 1e6, self.idx.get() + 1, files.len()));
                self.win.set_title(Some(&name));
                if let Some(l) = header(&self.win).and_then(|h| h.title_widget()).and_then(|w| w.downcast::<gtk::Label>().ok()) {
                    l.set_text(&name);
                }
            }
            Err(e) => {
                self.pic.set_paintable(None::<&gdk::Paintable>);
                self.info.set_text(&format!("Cannot show {}: {e}", p.display()));
            }
        }
    }

    fn step(&self, d: i32) {
        let n = self.files.borrow().len() as i32;
        if n == 0 {
            return;
        }
        self.idx.set(((self.idx.get() as i32 + d).rem_euclid(n)) as usize);
        self.show();
    }

    fn zoom_by(&self, f: f64) {
        let cur = if self.zoom.get() <= 0.0 { 1.0 } else { self.zoom.get() };
        self.zoom.set((cur * f).clamp(0.05, 16.0));
        self.apply_zoom();
    }

    fn load_path(&self, p: &Path) {
        let dir = if p.is_dir() { p.to_path_buf() } else { p.parent().map(|d| d.to_path_buf()).unwrap_or_else(home) };
        let files = folder_images(&dir);
        let idx = files.iter().position(|f| f == p).unwrap_or(0);
        *self.files.borrow_mut() = files;
        self.idx.set(idx);
        self.show();
    }
}

fn main() -> glib::ExitCode {
    run("org.avyx.photos", "Photos", 940, 660, |win| {
        let ph = Rc::new(Ph {
            win: win.clone(),
            pic: gtk::Picture::new(),
            info: gtk::Label::new(None),
            files: RefCell::new(Vec::new()),
            idx: Cell::new(0),
            zoom: Cell::new(0.0),
            dims: Cell::new((0, 0)),
        });
        ph.pic.set_content_fit(gtk::ContentFit::Contain);
        ph.pic.set_can_shrink(true);
        ph.info.add_css_class("status-bar");
        ph.info.set_xalign(0.0);

        if let Some(h) = header(win) {
            let prev = button("‹", "tool");
            let next = button("›", "tool");
            let open = button("Open", "");
            h.pack_start(&prev);
            h.pack_start(&next);
            h.pack_end(&open);
            let p = ph.clone();
            prev.connect_clicked(move |_| p.step(-1));
            let p = ph.clone();
            next.connect_clicked(move |_| p.step(1));
            let p = ph.clone();
            open.connect_clicked(move |_| {
                let dlg = gtk::FileDialog::new();
                dlg.set_title("Open a picture");
                let f = gtk::FileFilter::new();
                f.set_name(Some("Pictures"));
                f.add_mime_type("image/*");
                let fl = gtk::gio::ListStore::new::<gtk::FileFilter>();
                fl.append(&f);
                dlg.set_filters(Some(&fl));
                let p2 = p.clone();
                dlg.open(Some(&p.win), gtk::gio::Cancellable::NONE, move |r| {
                    if let Some(path) = r.ok().and_then(|f| f.path()) {
                        p2.load_path(&path);
                    }
                });
            });
        }

        let kc = gtk::EventControllerKey::new();
        let p = ph.clone();
        kc.connect_key_pressed(move |_, key, _, _| {
            use gtk::gdk::Key;
            match key {
                Key::Left | Key::Page_Up => p.step(-1),
                Key::Right | Key::Page_Down | Key::space => p.step(1),
                Key::plus | Key::equal | Key::KP_Add => p.zoom_by(1.25),
                Key::minus | Key::KP_Subtract => p.zoom_by(0.8),
                Key::_0 => {
                    p.zoom.set(0.0);
                    p.apply_zoom();
                }
                Key::F11 => {
                    if p.win.is_fullscreen() {
                        p.win.unfullscreen();
                    } else {
                        p.win.fullscreen();
                    }
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        win.add_controller(kc);

        let sc = gtk::ScrolledWindow::new();
        sc.set_vexpand(true);
        sc.set_child(Some(&ph.pic));
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_margin_top(px(0));
        root.append(&sc);
        root.append(&ph.info);

        match args().first() {
            Some(a) => ph.load_path(Path::new(a)),
            None => ph.load_path(&home().join("Pictures")),
        }
        root.upcast()
    })
}
