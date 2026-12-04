//! AVYX Text Editor: plain text, open / save, line and column, word count, zoom. Files are written to a temporary
//! file next to the target and renamed, so a crash while saving never leaves half a file.
use avyx_apps::{args, button, header, run};
use avyx_core::config::px;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

struct Ed {
    win: gtk::ApplicationWindow,
    view: gtk::TextView,
    status: gtk::Label,
    path: RefCell<Option<PathBuf>>,
    dirty: Cell<bool>,
    zoom: Cell<i32>,
    css: gtk::CssProvider,
}

impl Ed {
    fn buffer(&self) -> gtk::TextBuffer {
        self.view.buffer()
    }

    fn text(&self) -> String {
        let b = self.buffer();
        b.text(&b.start_iter(), &b.end_iter(), false).to_string()
    }

    fn name(&self) -> String {
        self.path.borrow().as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled".into())
    }

    fn update_title(&self) {
        let t = format!("{}{}", if self.dirty.get() { "● " } else { "" }, self.name());
        if let Some(l) = header(&self.win).and_then(|h| h.title_widget()).and_then(|w| w.downcast::<gtk::Label>().ok()) {
            l.set_text(&t);
        }
        self.win.set_title(Some(&t));
    }

    fn update_status(&self) {
        let b = self.buffer();
        let it = b.iter_at_offset(b.cursor_position());
        let txt = self.text();
        let words = txt.split_whitespace().count();
        self.status.set_text(&format!("Line {}, column {}      {} words, {} characters", it.line() + 1, it.line_offset() + 1, words, txt.chars().count()));
    }

    fn set_zoom(&self, z: i32) {
        let z = z.clamp(8, 40);
        self.zoom.set(z);
        self.css.load_from_string(&format!("textview.editor, textview.editor text {{ font-family: 'JetBrains Mono', 'DejaVu Sans Mono', monospace; font-size: {z}pt; }}"));
    }

    fn load(&self, p: &Path) {
        match fs::read(p) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).to_string();
                self.buffer().set_text(&text);
                *self.path.borrow_mut() = Some(p.to_path_buf());
                self.dirty.set(false);
                self.update_title();
                self.update_status();
            }
            Err(e) => self.status.set_text(&format!("Could not open {}: {e}", p.display())),
        }
    }

    fn write_to(&self, p: &Path) -> bool {
        let tmp = p.with_extension(format!("{}.avyx-tmp", p.extension().and_then(|e| e.to_str()).unwrap_or("txt")));
        let res = fs::write(&tmp, self.text()).and_then(|_| fs::rename(&tmp, p));
        match res {
            Ok(()) => {
                *self.path.borrow_mut() = Some(p.to_path_buf());
                self.dirty.set(false);
                self.update_title();
                self.status.set_text(&format!("Saved {}", p.display()));
                true
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                self.status.set_text(&format!("Could not save: {e}"));
                false
            }
        }
    }
}

fn save_as(ed: &Rc<Ed>) {
    let dlg = gtk::FileDialog::new();
    dlg.set_title("Save as");
    dlg.set_initial_name(Some(&ed.name()));
    let ed = ed.clone();
    let win = ed.win.clone();
    dlg.save(Some(&win), gtk::gio::Cancellable::NONE, move |r| {
        if let Ok(f) = r {
            if let Some(p) = f.path() {
                ed.write_to(&p);
            }
        }
    });
}

fn save(ed: &Rc<Ed>) {
    let p = ed.path.borrow().clone();
    match p {
        Some(p) => {
            ed.write_to(&p);
        }
        None => save_as(ed),
    }
}

fn open(ed: &Rc<Ed>) {
    let dlg = gtk::FileDialog::new();
    dlg.set_title("Open");
    let ed = ed.clone();
    let win = ed.win.clone();
    dlg.open(Some(&win), gtk::gio::Cancellable::NONE, move |r| {
        if let Ok(f) = r {
            if let Some(p) = f.path() {
                ed.load(&p);
            }
        }
    });
}

fn main() -> glib::ExitCode {
    run("org.avyx.editor", "Text Editor", 860, 620, |win| {
        let css = gtk::CssProvider::new();
        if let Some(d) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&d, &css, gtk::STYLE_PROVIDER_PRIORITY_USER + 1);
        }
        let view = gtk::TextView::new();
        view.add_css_class("editor");
        view.set_monospace(true);
        view.set_wrap_mode(gtk::WrapMode::WordChar);
        view.set_left_margin(px(14));
        view.set_right_margin(px(14));
        view.set_top_margin(px(10));
        view.set_bottom_margin(px(10));
        let ed = Rc::new(Ed {
            win: win.clone(),
            view,
            status: gtk::Label::new(None),
            path: RefCell::new(None),
            dirty: Cell::new(false),
            zoom: Cell::new(12),
            css,
        });
        ed.set_zoom(12);
        ed.status.add_css_class("status-bar");
        ed.status.set_xalign(0.0);

        if let Some(h) = header(win) {
            let o = button("Open", "");
            let s = button("Save", "primary");
            let n = button("New", "");
            h.pack_start(&n);
            h.pack_start(&o);
            h.pack_start(&s);
            let e = ed.clone();
            o.connect_clicked(move |_| open(&e));
            let e = ed.clone();
            s.connect_clicked(move |_| save(&e));
            let e = ed.clone();
            n.connect_clicked(move |_| {
                e.buffer().set_text("");
                *e.path.borrow_mut() = None;
                e.dirty.set(false);
                e.update_title();
            });
        }

        let e = ed.clone();
        ed.buffer().connect_changed(move |_| {
            e.dirty.set(true);
            e.update_title();
            e.update_status();
        });
        let e = ed.clone();
        ed.buffer().connect_notify_local(Some("cursor-position"), move |_, _| e.update_status());

        // shortcuts
        let kc = gtk::EventControllerKey::new();
        let e = ed.clone();
        kc.connect_key_pressed(move |_, key, _, state| {
            use gtk::gdk::Key;
            if !state.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
                return glib::Propagation::Proceed;
            }
            match key {
                Key::s | Key::S => save(&e),
                Key::o | Key::O => open(&e),
                Key::plus | Key::equal | Key::KP_Add => e.set_zoom(e.zoom.get() + 1),
                Key::minus | Key::KP_Subtract => e.set_zoom(e.zoom.get() - 1),
                Key::_0 => e.set_zoom(12),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        win.add_controller(kc);

        // unsaved changes: ask before closing
        let e = ed.clone();
        win.connect_close_request(move |w| {
            if !e.dirty.get() {
                return glib::Propagation::Proceed;
            }
            let dlg = gtk::AlertDialog::builder().message("Save changes before closing?").detail("Your changes will be lost if you do not save them.").buttons(["Cancel", "Discard", "Save"]).cancel_button(0).default_button(2).build();
            let e2 = e.clone();
            let w2 = w.clone();
            dlg.choose(Some(w), gtk::gio::Cancellable::NONE, move |r| match r {
                Ok(1) => {
                    e2.dirty.set(false);
                    w2.close();
                }
                Ok(2) => {
                    save(&e2);
                    if !e2.dirty.get() {
                        w2.close();
                    }
                }
                _ => {}
            });
            glib::Propagation::Stop
        });

        let sc = gtk::ScrolledWindow::new();
        sc.set_vexpand(true);
        sc.set_child(Some(&ed.view));
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&sc);
        root.append(&ed.status);
        if let Some(p) = args().first() {
            ed.load(Path::new(p));
        }
        ed.update_title();
        ed.update_status();
        root.upcast()
    })
}
