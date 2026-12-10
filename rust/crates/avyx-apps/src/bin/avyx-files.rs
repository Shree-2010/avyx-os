//! AVYX Files: browse, open, copy, cut, paste, rename, new folder, move to trash. Symbolic links are never followed
//! when copying or deleting, and every name typed by the user is checked before it reaches the file system.
use avyx_apps::{args, button, header, run};
use avyx_core::config::{home, px};
use avyx_ui::widgets::label;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone)]
struct Entry {
    name: String,
    path: PathBuf,
    is_dir: bool,
    size: u64,
    modified: u64,
}

struct Fm {
    win: gtk::ApplicationWindow,
    list: gtk::ListBox,
    path_entry: gtk::Entry,
    search: gtk::SearchEntry,
    status: gtk::Label,
    back: gtk::Button,
    fwd: gtk::Button,
    cwd: RefCell<PathBuf>,
    hist: RefCell<Vec<PathBuf>>,
    pos: Cell<usize>,
    hidden: Cell<bool>,
    clip: RefCell<(Vec<PathBuf>, bool)>,
    entries: RefCell<Vec<Entry>>,
}

fn human(n: u64) -> String {
    let f = n as f64;
    if f >= 1e9 {
        format!("{:.1} GB", f / 1e9)
    } else if f >= 1e6 {
        format!("{:.1} MB", f / 1e6)
    } else if f >= 1e3 {
        format!("{:.0} KB", f / 1e3)
    } else {
        format!("{n} B")
    }
}

fn ago(secs: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let d = now.saturating_sub(secs);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86399 => format!("{} h ago", d / 3600),
        _ => format!("{} days ago", d / 86400),
    }
}

/// Valid file name typed by the user: no separators, not "." / "..", not empty, no NUL.
fn valid_name(n: &str) -> bool {
    let t = n.trim();
    !t.is_empty() && t != "." && t != ".." && !t.contains('/') && !t.contains('\0') && t.len() <= 255
}

fn unique(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if fs::symlink_metadata(&first).is_err() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for i in 1..1000 {
        let p = dir.join(format!("{stem} ({i}){ext}"));
        if fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    dir.join(format!("{stem}-copy{ext}"))
}

/// Recursive copy; symbolic links are copied as links, never followed.
fn copy_rec(src: &Path, dst: &Path) -> std::io::Result<()> {
    let md = fs::symlink_metadata(src)?;
    if md.file_type().is_symlink() {
        symlink(fs::read_link(src)?, dst)
    } else if md.is_dir() {
        // refuse to copy a folder into itself
        if dst.starts_with(src) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "cannot copy a folder into itself"));
        }
        fs::create_dir(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_rec(&e.path(), &dst.join(e.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dst).map(|_| ())
    }
}

fn remove_rec(p: &Path) -> std::io::Result<()> {
    let md = fs::symlink_metadata(p)?;
    if md.is_dir() {
        fs::remove_dir_all(p)
    } else {
        fs::remove_file(p)
    }
}

fn read_dir(dir: &Path, hidden: bool) -> Result<Vec<Entry>, String> {
    let rd = fs::read_dir(dir).map_err(|e| format!("Cannot open this folder: {e}"))?;
    let mut v = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !hidden && name.starts_with('.') {
            continue;
        }
        let md = match fs::metadata(e.path()) {
            Ok(m) => m,
            Err(_) => match fs::symlink_metadata(e.path()) {
                Ok(m) => m,
                Err(_) => continue,
            },
        };
        let modified = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        v.push(Entry { name, path: e.path(), is_dir: md.is_dir(), size: md.len(), modified });
    }
    v.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(v)
}

fn icon_for(e: &Entry) -> gtk::Image {
    let img = if e.is_dir {
        gtk::Image::from_icon_name("avyx-files")
    } else {
        let (ct, _) = gio::content_type_guess(Some(&e.name), &[]);
        let icon = gio::content_type_get_icon(&ct);
        gtk::Image::from_gicon(&icon)
    };
    img.set_pixel_size(px(26));
    img
}

impl Fm {
    fn selected(&self) -> Vec<Entry> {
        let ents = self.entries.borrow();
        let mut out = Vec::new();
        for row in self.list.selected_rows() {
            if let Ok(i) = row.widget_name().parse::<usize>() {
                if let Some(e) = ents.get(i) {
                    out.push(e.clone());
                }
            }
        }
        out
    }

    fn say(&self, t: &str) {
        self.status.set_text(t);
    }

    fn refresh(self: &Rc<Self>) {
        let cwd = self.cwd.borrow().clone();
        self.path_entry.set_text(&cwd.to_string_lossy());
        self.win.set_title(Some(&cwd.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "/".into())));
        if let Some(l) = header(&self.win).and_then(|h| h.title_widget()).and_then(|w| w.downcast::<gtk::Label>().ok()) {
            l.set_text(&cwd.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Files".into()));
        }
        // rows only: the context menu is a popover parented to this list, so it is also a child widget. Removing "every
        // child" one by one never ends (GTK refuses to remove the popover as a row, and it stays the first child).
        while let Some(row) = self.list.row_at_index(0) {
            self.list.remove(&row);
        }
        let q = self.search.text().to_lowercase();
        match read_dir(&cwd, self.hidden.get()) {
            Ok(mut v) => {
                if !q.is_empty() {
                    v.retain(|e| e.name.to_lowercase().contains(&q));
                }
                let total = v.len();
                v.truncate(3000);
                for (i, e) in v.iter().enumerate() {
                    let row = gtk::ListBoxRow::new();
                    row.set_widget_name(&i.to_string());
                    let hb = gtk::Box::new(gtk::Orientation::Horizontal, px(12));
                    hb.set_margin_top(px(5));
                    hb.set_margin_bottom(px(5));
                    hb.set_margin_start(px(12));
                    hb.set_margin_end(px(12));
                    hb.append(&icon_for(e));
                    let n = label(&e.name, "");
                    n.set_hexpand(true);
                    n.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                    hb.append(&n);
                    let size = label(&if e.is_dir { String::new() } else { human(e.size) }, "dim-label");
                    size.set_width_chars(9);
                    size.set_xalign(1.0);
                    hb.append(&size);
                    let m = label(&ago(e.modified), "dim-label");
                    m.set_width_chars(12);
                    m.set_xalign(1.0);
                    hb.append(&m);
                    row.set_child(Some(&hb));
                    self.list.append(&row);
                }
                *self.entries.borrow_mut() = v;
                self.say(&if total == 0 { "This folder is empty".to_string() } else { format!("{total} items") });
            }
            Err(e) => {
                self.entries.borrow_mut().clear();
                self.say(&e);
            }
        }
        self.back.set_sensitive(self.pos.get() > 0);
        self.fwd.set_sensitive(self.pos.get() + 1 < self.hist.borrow().len());
    }

    fn go(self: &Rc<Self>, p: PathBuf) {
        let p = fs::canonicalize(&p).unwrap_or(p);
        if !p.is_dir() {
            self.say("That is not a folder");
            return;
        }
        {
            let mut h = self.hist.borrow_mut();
            let pos = self.pos.get();
            h.truncate(pos + 1);
            if h.last() != Some(&p) {
                h.push(p.clone());
            }
            self.pos.set(h.len() - 1);
        }
        *self.cwd.borrow_mut() = p;
        self.search.set_text("");
        self.refresh();
    }

    fn history(self: &Rc<Self>, delta: i32) {
        let h = self.hist.borrow().clone();
        let np = self.pos.get() as i32 + delta;
        if np < 0 || np as usize >= h.len() {
            return;
        }
        self.pos.set(np as usize);
        *self.cwd.borrow_mut() = h[np as usize].clone();
        self.refresh();
    }

    fn up(self: &Rc<Self>) {
        if let Some(p) = self.cwd.borrow().parent().map(|p| p.to_path_buf()) {
            self.go(p);
        }
    }

    fn open_entry(self: &Rc<Self>, e: &Entry) {
        if e.is_dir {
            self.go(e.path.clone());
            return;
        }
        let uri = gio::File::for_path(&e.path).uri();
        if gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>).is_err() {
            self.say(&format!("No application is set up to open {}", e.name));
        }
    }

    fn open_selected(self: &Rc<Self>) {
        for e in self.selected() {
            self.open_entry(&e);
        }
    }

    fn copy_sel(&self, cut: bool) {
        let s: Vec<PathBuf> = self.selected().into_iter().map(|e| e.path).collect();
        if s.is_empty() {
            return;
        }
        self.say(&format!("{} {} item(s)", if cut { "Cut" } else { "Copied" }, s.len()));
        *self.clip.borrow_mut() = (s, cut);
    }

    fn paste(self: &Rc<Self>) {
        let (srcs, cut) = self.clip.borrow().clone();
        if srcs.is_empty() {
            return;
        }
        let dir = self.cwd.borrow().clone();
        let mut failed = 0;
        for s in &srcs {
            let Some(name) = s.file_name().map(|n| n.to_string_lossy().to_string()) else { continue };
            let dst = unique(&dir, &name);
            let r = if cut {
                fs::rename(s, &dst).or_else(|_| copy_rec(s, &dst).and_then(|_| remove_rec(s)))
            } else {
                copy_rec(s, &dst)
            };
            if r.is_err() {
                failed += 1;
            }
        }
        if cut {
            self.clip.borrow_mut().0.clear();
        }
        self.refresh();
        if failed > 0 {
            self.say(&format!("{failed} item(s) could not be pasted"));
        }
    }

    fn trash(self: &Rc<Self>) {
        let sel = self.selected();
        let mut failed = 0;
        for e in &sel {
            if gio::File::for_path(&e.path).trash(gio::Cancellable::NONE).is_err() {
                failed += 1;
            }
        }
        self.refresh();
        if failed > 0 {
            self.say(&format!("{failed} item(s) could not be moved to the trash"));
        } else if !sel.is_empty() {
            self.say(&format!("Moved {} item(s) to the trash", sel.len()));
        }
    }

    fn new_folder(self: &Rc<Self>) {
        let dir = self.cwd.borrow().clone();
        let p = unique(&dir, "New Folder");
        match fs::create_dir(&p) {
            Ok(()) => {
                self.refresh();
                self.say("Created a new folder");
            }
            Err(e) => self.say(&format!("Cannot create a folder here: {e}")),
        }
    }

    fn rename(self: &Rc<Self>) {
        let sel = self.selected();
        let Some(e) = sel.first().cloned() else { return };
        let fm = self.clone();
        ask_text(&self.win, "Rename", &e.name, "Rename", move |new| {
            let new = new.trim().to_string();
            if !valid_name(&new) {
                fm.say("That name is not allowed");
                return;
            }
            let dst = e.path.with_file_name(&new);
            if dst.exists() {
                fm.say("An item with that name already exists");
                return;
            }
            match fs::rename(&e.path, &dst) {
                Ok(()) => fm.refresh(),
                Err(err) => fm.say(&format!("Cannot rename: {err}")),
            }
        });
    }
}

/// A small modal dialog with one text field.
fn ask_text(parent: &gtk::ApplicationWindow, title: &str, initial: &str, ok: &str, done: impl Fn(String) + 'static) {
    let w = gtk::Window::builder().transient_for(parent).modal(true).title(title).default_width(px(380)).resizable(false).build();
    w.add_css_class("avyx-app");
    w.add_css_class("dialog");
    let b = gtk::Box::new(gtk::Orientation::Vertical, px(12));
    b.set_margin_top(px(18));
    b.set_margin_bottom(px(18));
    b.set_margin_start(px(18));
    b.set_margin_end(px(18));
    b.append(&label(title, "dlg-title"));
    let e = gtk::Entry::new();
    e.add_css_class("field");
    e.set_text(initial);
    e.select_region(0, initial.rfind('.').map(|i| i as i32).unwrap_or(-1));
    b.append(&e);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
    row.set_halign(gtk::Align::End);
    let cancel = button("Cancel", "");
    let okb = button(ok, "primary");
    row.append(&cancel);
    row.append(&okb);
    b.append(&row);
    w.set_child(Some(&b));
    let w1 = w.clone();
    cancel.connect_clicked(move |_| w1.close());
    let done = Rc::new(done);
    let (w2, e2, d2) = (w.clone(), e.clone(), done.clone());
    okb.connect_clicked(move |_| {
        (*d2)(e2.text().to_string());
        w2.close();
    });
    let (w3, d3) = (w.clone(), done);
    e.connect_activate(move |en| {
        (*d3)(en.text().to_string());
        w3.close();
    });
    w.present();
    e.grab_focus();
}

fn side_button(fm: &Rc<Fm>, text: &str, icon: &str, path: PathBuf) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("side");
    let hb = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
    let img = gtk::Image::from_icon_name(icon);
    img.set_pixel_size(px(20));
    hb.append(&img);
    hb.append(&gtk::Label::new(Some(text)));
    b.set_child(Some(&hb));
    let f = fm.clone();
    b.connect_clicked(move |_| f.go(path.clone()));
    b
}

fn main() -> glib::ExitCode {
    run("org.avyx.files", "Files", 980, 640, |win| {
        let fm = Rc::new(Fm {
            win: win.clone(),
            list: gtk::ListBox::new(),
            path_entry: gtk::Entry::new(),
            search: gtk::SearchEntry::new(),
            status: gtk::Label::new(None),
            back: button("‹", "tool"),
            fwd: button("›", "tool"),
            cwd: RefCell::new(home()),
            hist: RefCell::new(Vec::new()),
            pos: Cell::new(0),
            hidden: Cell::new(false),
            clip: RefCell::new((Vec::new(), false)),
            entries: RefCell::new(Vec::new()),
        });
        fm.list.set_selection_mode(gtk::SelectionMode::Multiple);
        fm.list.set_activate_on_single_click(false);
        fm.path_entry.add_css_class("field");
        fm.path_entry.set_hexpand(true);
        fm.search.add_css_class("field");
        fm.search.set_placeholder_text(Some("Search this folder"));
        fm.status.add_css_class("status-bar");
        fm.status.set_xalign(0.0);
        let up = button("↑", "tool");
        let tg = gtk::ToggleButton::with_label("Hidden files");
        tg.add_css_class("btn");
        // actions of the menu bar at the top of the screen (the shell calls them over D-Bus)
        {
            type Act = fn(&Rc<Fm>);
            let acts: [(&str, Act); 14] = [
                ("new-folder", |f| f.new_folder()),
                ("open", |f| f.open_selected()),
                ("rename", |f| f.rename()),
                ("copy", |f| f.copy_sel(false)),
                ("cut", |f| f.copy_sel(true)),
                ("paste", |f| f.paste()),
                ("trash", |f| f.trash()),
                ("refresh", |f| f.refresh()),
                ("back", |f| f.history(-1)),
                ("forward", |f| f.history(1)),
                ("go-up", |f| f.up()),
                ("go-home", |f| f.go(home())),
                ("go-root", |f| f.go(PathBuf::from("/"))),
                ("find", |f| {
                    f.search.grab_focus();
                }),
            ];
            for (name, act) in acts {
                let f = fm.clone();
                avyx_apps::add_action(win, name, move || act(&f));
            }
            for d in ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"] {
                let f = fm.clone();
                avyx_apps::add_action(win, &format!("go-{}", d.to_lowercase()), move || f.go(home().join(d)));
            }
            let t = tg.clone();
            avyx_apps::add_action(win, "toggle-hidden", move || t.set_active(!t.is_active()));
        }

        if let Some(h) = header(win) {
            h.pack_start(&fm.back);
            h.pack_start(&fm.fwd);
            h.pack_start(&up);
            let nf = button("New folder", "");
            h.pack_end(&nf);
            h.pack_end(&tg);
            let f = fm.clone();
            nf.connect_clicked(move |_| f.new_folder());
            let f = fm.clone();
            tg.connect_toggled(move |t| {
                f.hidden.set(t.is_active());
                f.refresh();
            });
        }
        let f = fm.clone();
        fm.back.connect_clicked(move |_| f.history(-1));
        let f = fm.clone();
        fm.fwd.connect_clicked(move |_| f.history(1));
        let f = fm.clone();
        up.connect_clicked(move |_| f.up());
        let f = fm.clone();
        fm.path_entry.connect_activate(move |e| f.go(PathBuf::from(e.text().to_string())));
        let f = fm.clone();
        fm.search.connect_search_changed(move |_| f.refresh());
        let f = fm.clone();
        fm.list.connect_row_activated(move |_, row| {
            let i: usize = row.widget_name().parse().unwrap_or(usize::MAX);
            let e = f.entries.borrow().get(i).cloned();
            if let Some(e) = e {
                f.open_entry(&e);
            }
        });
        let f = fm.clone();
        fm.list.connect_selected_rows_changed(move |l| {
            let n = l.selected_rows().len();
            if n > 0 {
                f.say(&format!("{n} selected"));
            }
        });

        // sidebar
        let side = gtk::Box::new(gtk::Orientation::Vertical, px(2));
        side.add_css_class("files-side");
        side.set_width_request(px(190));
        side.append(&label("PLACES", "side-head"));
        let h = home();
        side.append(&side_button(&fm, "Home", "avyx-files", h.clone()));
        for (n, d) in [("Desktop", "Desktop"), ("Documents", "Documents"), ("Downloads", "Downloads"), ("Pictures", "Pictures"), ("Music", "Music"), ("Videos", "Videos")] {
            let p = h.join(d);
            if p.is_dir() {
                side.append(&side_button(&fm, n, "avyx-files", p));
            }
        }
        side.append(&label("COMPUTER", "side-head"));
        side.append(&side_button(&fm, "Root folder", "avyx-files", PathBuf::from("/")));
        if Path::new("/media").is_dir() {
            side.append(&side_button(&fm, "Drives", "avyx-files", PathBuf::from("/media")));
        }

        let top = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        top.set_margin_top(px(10));
        top.set_margin_bottom(px(8));
        top.set_margin_start(px(12));
        top.set_margin_end(px(12));
        top.append(&fm.path_entry);
        fm.search.set_width_request(px(220));
        top.append(&fm.search);
        let sc = gtk::ScrolledWindow::new();
        sc.set_vexpand(true);
        sc.set_child(Some(&fm.list));
        let main = gtk::Box::new(gtk::Orientation::Vertical, 0);
        main.set_hexpand(true);
        main.append(&top);
        main.append(&sc);
        main.append(&fm.status);
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.append(&side);
        root.append(&main);

        // context menu
        let pop = gtk::Popover::new();
        pop.set_parent(&fm.list);
        pop.set_has_arrow(false);
        pop.add_css_class("menu");
        let pb = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let items: [(&str, fn(&Rc<Fm>)); 8] = [
            ("Open", |f| f.open_selected()),
            ("Rename…", |f| f.rename()),
            ("Copy", |f| f.copy_sel(false)),
            ("Cut", |f| f.copy_sel(true)),
            ("Paste", |f| f.paste()),
            ("New folder", |f| f.new_folder()),
            ("Move to trash", |f| f.trash()),
            ("Refresh", |f| f.refresh()),
        ];
        for (t, act) in items {
            let b = gtk::Button::with_label(t);
            b.add_css_class("side");
            let (f, p2) = (fm.clone(), pop.clone());
            b.connect_clicked(move |_| {
                p2.popdown();
                act(&f);
            });
            pb.append(&b);
        }
        pop.set_child(Some(&pb));
        let click = gtk::GestureClick::new();
        click.set_button(3);
        let (p3, l3) = (pop.clone(), fm.list.clone());
        click.connect_pressed(move |_, _, x, y| {
            if let Some(row) = l3.row_at_y(y as i32) {
                if !row.is_selected() {
                    l3.unselect_all();
                    l3.select_row(Some(&row));
                }
            }
            p3.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            p3.popup();
        });
        fm.list.add_controller(click);

        // keyboard
        let kc = gtk::EventControllerKey::new();
        let f = fm.clone();
        kc.connect_key_pressed(move |_, key, _, st| {
            use gtk::gdk::{Key, ModifierType};
            let ctrl = st.contains(ModifierType::CONTROL_MASK);
            let alt = st.contains(ModifierType::ALT_MASK);
            if f.path_entry.has_focus() || f.search.has_focus() {
                return glib::Propagation::Proceed;
            }
            match key {
                Key::Delete => f.trash(),
                Key::F2 => f.rename(),
                Key::F5 => f.refresh(),
                Key::BackSpace => f.up(),
                Key::Left if alt => f.history(-1),
                Key::Right if alt => f.history(1),
                Key::c | Key::C if ctrl => f.copy_sel(false),
                Key::x | Key::X if ctrl => f.copy_sel(true),
                Key::v | Key::V if ctrl => f.paste(),
                Key::h | Key::H if ctrl => {
                    f.hidden.set(!f.hidden.get());
                    f.refresh();
                }
                Key::l | Key::L if ctrl => {
                    f.path_entry.grab_focus();
                }
                Key::f | Key::F if ctrl => {
                    f.search.grab_focus();
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        win.add_controller(kc);

        let start = args().first().map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(home);
        fm.go(start);
        root.upcast()
    })
}
