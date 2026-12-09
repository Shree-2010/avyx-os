//! AVYX OS installer (graphical front end). It collects the choices and then runs the privileged backend
//! `avyx-install --run` (configuration as JSON on stdin, progress lines on stdout). Nothing is written to any disk
//! before the final confirmation page.
use avyx_apps::{button, run};
use avyx_core::config::{data_dir, px};
use avyx_ui::widgets::{bg, label};
use gtk::glib;
use gtk::prelude::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::rc::Rc;

const KEYBOARDS: &[(&str, &str)] = &[
    ("English (US)", "us"),
    ("English (UK)", "gb"),
    ("English (India)", "in"),
    ("German", "de"),
    ("French", "fr"),
    ("Spanish", "es"),
    ("Italian", "it"),
    ("Portuguese (Brazil)", "br"),
    ("Portuguese", "pt"),
    ("Russian", "ru"),
    ("Turkish", "tr"),
    ("Polish", "pl"),
    ("Swedish", "se"),
    ("Japanese", "jp"),
    ("Arabic", "ara"),
];

const STEPS: &[&str] = &["welcome", "disk", "account", "review", "progress", "done", "failed"];

#[derive(Clone)]
struct DiskInfo {
    path: String,
    title: String,
    size: u64,
}

enum Msg {
    Progress(f64, String),
    Done,
    Failed(String),
}

struct Wiz {
    win: gtk::ApplicationWindow,
    stack: gtk::Stack,
    back: gtk::Button,
    next: gtk::Button,
    step: Cell<usize>,
    uefi: Cell<bool>,
    disks: RefCell<Vec<(gtk::CheckButton, DiskInfo)>>,
    disk_box: gtk::Box,
    disk_note: gtk::Label,
    fullname: gtk::Entry,
    username: gtk::Entry,
    pass: gtk::PasswordEntry,
    pass2: gtk::PasswordEntry,
    host: gtk::Entry,
    tz: gtk::Entry,
    kb: gtk::DropDown,
    auto: gtk::Switch,
    error: gtk::Label,
    review: gtk::Label,
    bar: gtk::ProgressBar,
    status: gtk::Label,
    fail_text: gtk::Label,
}

fn human(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 1000.0 {
        format!("{:.1} TB", gb / 1000.0)
    } else {
        format!("{:.0} GB", gb)
    }
}

fn title_block(title: &str, sub: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, px(4));
    let t = label(title, "dlg-title");
    t.set_markup(&format!("<span size='x-large' weight='bold'>{}</span>", glib::markup_escape_text(title)));
    b.append(&t);
    let s = label(sub, "dim-label");
    s.set_wrap(true);
    b.append(&s);
    b
}

fn field(caption: &str, w: &impl IsA<gtk::Widget>) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, px(4));
    b.append(&label(caption, "dim-label"));
    b.append(w);
    b
}

fn entry(placeholder: &str, text: &str) -> gtk::Entry {
    let e = gtk::Entry::builder().placeholder_text(placeholder).text(text).build();
    e.add_css_class("field");
    e
}

fn page_box() -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, px(14));
    b.set_margin_top(px(8));
    b.set_margin_bottom(px(8));
    b.set_margin_start(px(40));
    b.set_margin_end(px(40));
    b
}

fn read_first(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd).args(args).stdin(Stdio::null()).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

impl Wiz {
    fn show(self: &Rc<Self>, step: usize) {
        self.step.set(step);
        self.stack.set_visible_child_name(STEPS[step]);
        self.error.set_text("");
        self.back.set_visible(step == 1 || step == 2 || step == 3);
        self.next.set_visible(step <= 3);
        self.next.set_label(match step {
            0 => "Continue",
            3 => "Erase disk and install",
            _ => "Continue",
        });
        if step == 3 {
            self.next.remove_css_class("primary");
            self.next.add_css_class("danger");
        } else {
            self.next.remove_css_class("danger");
            self.next.add_css_class("primary");
        }
        if step == 3 {
            self.review.set_markup(&self.review_text());
        }
    }

    fn selected_disk(&self) -> Option<DiskInfo> {
        self.disks.borrow().iter().find(|(c, _)| c.is_active()).map(|(_, d)| d.clone())
    }

    fn tz_text(&self) -> String {
        self.tz.text().trim().to_string()
    }

    fn kb_code(&self) -> &'static str {
        KEYBOARDS.get(self.kb.selected() as usize).map(|k| k.1).unwrap_or("us")
    }

    fn review_text(&self) -> String {
        let e = |s: &str| glib::markup_escape_text(s).to_string();
        let disk = self.selected_disk().map(|d| format!("{} ({}) - {}", d.title, human(d.size), d.path)).unwrap_or_default();
        format!(
            "<b>Disk:</b> {}\n<b>Boot mode:</b> {}\n<b>Name:</b> {}   <b>User:</b> {}\n<b>Computer name:</b> {}\n<b>Time zone:</b> {}   <b>Keyboard:</b> {}\n<b>Sign-in:</b> {}\n\n<span foreground='#ff8a7a' weight='bold'>Everything on this disk will be erased. This cannot be undone.</span>",
            e(&disk),
            if self.uefi.get() { "UEFI" } else { "Legacy BIOS" },
            e(self.fullname.text().trim()),
            e(self.username.text().trim()),
            e(self.host.text().trim()),
            e(&self.tz_text()),
            e(KEYBOARDS.get(self.kb.selected() as usize).map(|k| k.0).unwrap_or("")),
            if self.auto.is_active() { "automatic, the lock screen asks for your password at every start" } else { "ask for the password at the login prompt" },
        )
    }

    fn fail(&self, msg: &str) {
        self.error.set_text(msg);
    }

    fn validate_account(&self) -> Result<(), String> {
        let user = self.username.text().to_string();
        let first_ok = user.chars().next().map(|c| c.is_ascii_lowercase() || c == '_').unwrap_or(false);
        if !first_ok || user.len() > 31 || !user.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
            return Err("The username must start with a letter and use only lowercase letters, digits, - and _.".into());
        }
        if ["root", "avyx", "daemon", "bin", "sys", "nobody", "sync", "games", "man", "lp", "mail", "news"].contains(&user.as_str()) {
            return Err(format!("The username '{user}' is reserved."));
        }
        let host = self.host.text().to_string();
        if host.is_empty() || host.len() > 63 || host.starts_with('-') || host.ends_with('-') || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err("The computer name may use letters, digits and - only.".into());
        }
        let p1 = self.pass.text().to_string();
        let p2 = self.pass2.text().to_string();
        if p1.chars().count() < 8 {
            return Err("Choose a password with at least 8 characters.".into());
        }
        if p1 != p2 {
            return Err("The two passwords are not the same.".into());
        }
        if p1.to_lowercase().contains(&user) {
            return Err("The password must not contain the username.".into());
        }
        let tz = self.tz_text();
        if tz.is_empty() || tz.contains("..") || !std::path::Path::new(&format!("/usr/share/zoneinfo/{tz}")).is_file() {
            return Err("Enter a time zone like Asia/Kolkata or Europe/Berlin.".into());
        }
        Ok(())
    }

    fn config_json(&self) -> Value {
        let full = self.fullname.text().trim().to_string();
        json!({
            "disk": self.selected_disk().map(|d| d.path).unwrap_or_default(),
            "username": self.username.text().to_string(),
            "fullname": if full.is_empty() { self.username.text().to_string() } else { full },
            "password": self.pass.text().to_string(),
            "hostname": self.host.text().to_string(),
            "timezone": self.tz_text(),
            "keyboard": self.kb_code(),
            "autologin": self.auto.is_active(),
            "firmware": if self.uefi.get() { "uefi" } else { "bios" },
        })
    }

    fn load_disks(self: &Rc<Self>) {
        self.disk_note.set_text("Looking for disks…");
        let me = self.clone();
        bg(
            || read_first("avyx-install", &["--list-disks"]),
            move |out| {
                while let Some(c) = me.disk_box.first_child() {
                    me.disk_box.remove(&c);
                }
                me.disks.borrow_mut().clear();
                let v: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
                me.uefi.set(v["uefi"].as_bool().unwrap_or(false));
                let mut first: Option<gtk::CheckButton> = None;
                let mut n = 0;
                for d in v["disks"].as_array().cloned().unwrap_or_default() {
                    let size = d["size"].as_u64().unwrap_or(0);
                    if size < 6 * 1024 * 1024 * 1024 {
                        continue;
                    }
                    let model = d["model"].as_str().unwrap_or("Disk").to_string();
                    let path = d["path"].as_str().unwrap_or("").to_string();
                    let kind = if d["removable"].as_bool().unwrap_or(false) { "removable" } else { d["tran"].as_str().unwrap_or("internal") };
                    let title = format!("{model}");
                    let cb = gtk::CheckButton::with_label(&format!("{}   {}   {}  ({})", title, human(size), path, kind));
                    if let Some(f) = &first {
                        cb.set_group(Some(f));
                    } else {
                        first = Some(cb.clone());
                    }
                    cb.add_css_class("disk-choice");
                    me.disk_box.append(&cb);
                    me.disks.borrow_mut().push((cb, DiskInfo { path, title, size }));
                    n += 1;
                }
                if n == 0 {
                    me.disk_note.set_text("No suitable disk found. A disk needs at least 6 GB, and the USB stick or DVD you started from is never offered.");
                } else {
                    me.disk_note.set_text("Choose the disk AVYX OS will be installed on. The whole disk is erased.");
                }
            },
        );
    }

    fn next_clicked(self: &Rc<Self>) {
        match self.step.get() {
            0 => {
                self.show(1);
                self.load_disks();
            }
            1 => {
                if self.selected_disk().is_none() {
                    self.fail("Choose a disk first.");
                } else {
                    self.show(2);
                }
            }
            2 => match self.validate_account() {
                Ok(()) => self.show(3),
                Err(e) => self.fail(&e),
            },
            3 => self.start_install(),
            _ => {}
        }
    }

    fn back_clicked(self: &Rc<Self>) {
        let s = self.step.get();
        if s > 0 && s <= 3 {
            self.show(s - 1);
        }
    }

    fn start_install(self: &Rc<Self>) {
        self.show(4);
        self.win.set_deletable(false);
        self.status.set_text("Starting…");
        let cfg = self.config_json().to_string();
        let (tx, rx) = async_channel::unbounded::<Msg>();
        std::thread::spawn(move || {
            let child = Command::new("sudo").args(["-n", "avyx-install", "--run"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
            let mut child = match child {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send_blocking(Msg::Failed(format!("Could not start the installer: {e}")));
                    return;
                }
            };
            if let Some(mut si) = child.stdin.take() {
                let _ = si.write_all(cfg.as_bytes());
            }
            let mut finished = false;
            if let Some(out) = child.stdout.take() {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if let Some(rest) = line.strip_prefix("@@ERR") {
                        let _ = tx.send_blocking(Msg::Failed(rest.trim().to_string()));
                        finished = true;
                    } else if line.starts_with("@@DONE") {
                        let _ = tx.send_blocking(Msg::Done);
                        finished = true;
                    } else if let Some(rest) = line.strip_prefix("@@ ") {
                        let mut it = rest.splitn(2, ' ');
                        let pct: f64 = it.next().and_then(|p| p.parse().ok()).unwrap_or(0.0);
                        let _ = tx.send_blocking(Msg::Progress(pct, it.next().unwrap_or("").to_string()));
                    }
                }
            }
            let st = child.wait();
            if !finished {
                let _ = tx.send_blocking(Msg::Failed(format!("The installer stopped unexpectedly ({:?}). The log is /tmp/avyx-install.log.", st.ok().and_then(|s| s.code()))));
            }
        });
        let me = self.clone();
        glib::spawn_future_local(async move {
            while let Ok(m) = rx.recv().await {
                match m {
                    Msg::Progress(p, t) => {
                        me.bar.set_fraction((p / 100.0).clamp(0.0, 1.0));
                        me.bar.set_text(Some(&format!("{}%", p as i64)));
                        me.status.set_text(&t);
                    }
                    Msg::Done => {
                        me.win.set_deletable(true);
                        me.stack.set_visible_child_name("done");
                        me.step.set(5);
                        break;
                    }
                    Msg::Failed(e) => {
                        me.win.set_deletable(true);
                        me.fail_text.set_text(&e);
                        me.stack.set_visible_child_name("failed");
                        me.step.set(6);
                        break;
                    }
                }
            }
        });
    }
}

fn welcome_page(w: &Rc<Wiz>) -> gtk::Box {
    let _ = w;
    let b = gtk::Box::new(gtk::Orientation::Vertical, px(10));
    b.set_valign(gtk::Align::Center);
    b.set_halign(gtk::Align::Center);
    let logo = data_dir().join("branding/avyx-wordmark.png");
    if logo.exists() {
        let pic = gtk::Picture::for_filename(&logo);
        pic.set_can_shrink(true);
        pic.set_content_fit(gtk::ContentFit::Contain);
        pic.set_size_request(px(220), px(70));
        b.append(&pic);
    } else {
        let t = gtk::Label::new(None);
        t.set_markup("<span size='xx-large' weight='bold' letter_spacing='6000'>AVYX</span>");
        b.append(&t);
    }
    let t = gtk::Label::new(None);
    t.set_markup("<span size='x-large'>Welcome</span>");
    b.append(&t);
    let s = label("This will install AVYX OS on your computer. It takes a few minutes. You can also keep trying it from the USB stick without changing anything.", "dim-label");
    s.set_wrap(true);
    s.set_max_width_chars(52);
    s.set_justify(gtk::Justification::Center);
    s.set_xalign(0.5);
    b.append(&s);
    let b2 = button("Try AVYX OS without installing", "");
    b2.set_halign(gtk::Align::Center);
    b2.set_margin_top(px(10));
    let win = w.win.clone();
    b2.connect_clicked(move |_| win.close());
    b.append(&b2);
    b
}

fn disk_page(w: &Rc<Wiz>) -> gtk::Box {
    let b = page_box();
    b.append(&title_block("Where should AVYX OS go?", ""));
    w.disk_note.set_wrap(true);
    w.disk_note.set_xalign(0.0);
    w.disk_note.add_css_class("dim-label");
    b.append(&w.disk_note);
    let sc = gtk::ScrolledWindow::new();
    sc.set_vexpand(true);
    sc.set_child(Some(&w.disk_box));
    b.append(&sc);
    let warn = label("Installing erases the whole disk you choose.", "dim-label");
    b.append(&warn);
    b
}

fn account_page(w: &Rc<Wiz>) -> gtk::Box {
    let b = page_box();
    b.append(&title_block("Create your account", "You will use this name and password to unlock your computer."));
    let g = gtk::Grid::new();
    g.set_column_spacing(px(14) as u32);
    g.set_row_spacing(px(10) as u32);
    g.set_column_homogeneous(true);
    g.attach(&field("Your name", &w.fullname), 0, 0, 1, 1);
    g.attach(&field("Username", &w.username), 1, 0, 1, 1);
    g.attach(&field("Password (8+ characters)", &w.pass), 0, 1, 1, 1);
    g.attach(&field("Repeat password", &w.pass2), 1, 1, 1, 1);
    g.attach(&field("Computer name", &w.host), 0, 2, 1, 1);
    g.attach(&field("Time zone", &w.tz), 1, 2, 1, 1);
    g.attach(&field("Keyboard", &w.kb), 0, 3, 1, 1);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
    row.set_valign(gtk::Align::End);
    row.append(&w.auto);
    let l = label("Sign in automatically (the lock screen still asks for your password)", "dim-label");
    l.set_wrap(true);
    l.set_hexpand(true);
    row.append(&l);
    g.attach(&row, 1, 3, 1, 1);
    b.append(&g);
    b
}

fn review_page(w: &Rc<Wiz>) -> gtk::Box {
    let b = page_box();
    b.append(&title_block("Ready to install", "Check everything. Nothing has been changed yet."));
    w.review.set_xalign(0.0);
    w.review.set_wrap(true);
    w.review.set_selectable(false);
    b.append(&w.review);
    b
}

fn progress_page(w: &Rc<Wiz>) -> gtk::Box {
    let b = page_box();
    b.set_valign(gtk::Align::Center);
    b.append(&title_block("Installing AVYX OS", "Please keep the computer plugged in. Do not remove the USB stick."));
    w.bar.set_show_text(true);
    w.bar.set_margin_top(px(16));
    b.append(&w.bar);
    w.status.set_xalign(0.0);
    w.status.add_css_class("dim-label");
    b.append(&w.status);
    b
}

fn done_page(w: &Rc<Wiz>) -> gtk::Box {
    let b = page_box();
    b.set_valign(gtk::Align::Center);
    b.append(&title_block("AVYX OS is installed", "Restart, remove the USB stick when the screen goes dark, and sign in with your new account."));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
    row.set_margin_top(px(14));
    let r = button("Restart now", "primary");
    r.connect_clicked(|_| {
        let ok = Command::new("sudo").args(["-n", "systemctl", "reboot"]).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            let _ = Command::new("systemctl").arg("reboot").status();
        }
    });
    row.append(&r);
    let k = button("Keep using the live system", "");
    let win = w.win.clone();
    k.connect_clicked(move |_| win.close());
    row.append(&k);
    b.append(&row);
    b
}

fn failed_page(w: &Rc<Wiz>) -> gtk::Box {
    let b = page_box();
    b.set_valign(gtk::Align::Center);
    b.append(&title_block("The installation did not finish", "Your computer was not changed in a way that stops the USB stick from working. Nothing is hidden here:"));
    w.fail_text.set_wrap(true);
    w.fail_text.set_xalign(0.0);
    w.fail_text.set_selectable(true);
    b.append(&w.fail_text);
    b.append(&label("A detailed log is in /tmp/avyx-install.log", "dim-label"));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
    row.set_margin_top(px(10));
    let a = button("Try again", "primary");
    let ww = w.clone();
    a.connect_clicked(move |_| {
        ww.show(0);
    });
    row.append(&a);
    let c = button("Close", "");
    let win = w.win.clone();
    c.connect_clicked(move |_| win.close());
    row.append(&c);
    b.append(&row);
    b
}

fn main() -> glib::ExitCode {
    run("org.avyx.installer", "Install AVYX OS", 780, 560, |win| {
        let kb_names: Vec<&str> = KEYBOARDS.iter().map(|k| k.0).collect();
        let tz_now = {
            let t = read_first("timedatectl", &["show", "-p", "Timezone", "--value"]);
            if t.is_empty() || t == "n/a" { "UTC".to_string() } else { t }
        };
        let w = Rc::new(Wiz {
            win: win.clone(),
            stack: gtk::Stack::new(),
            back: button("Back", ""),
            next: button("Continue", "primary"),
            step: Cell::new(0),
            uefi: Cell::new(std::path::Path::new("/sys/firmware/efi").exists()),
            disks: RefCell::new(Vec::new()),
            disk_box: gtk::Box::new(gtk::Orientation::Vertical, px(8)),
            disk_note: gtk::Label::new(None),
            fullname: entry("Your name", ""),
            username: entry("lowercase, no spaces", ""),
            pass: gtk::PasswordEntry::builder().show_peek_icon(true).build(),
            pass2: gtk::PasswordEntry::builder().show_peek_icon(true).build(),
            host: entry("computer name", "avyx"),
            tz: entry("Region/City", &tz_now),
            kb: gtk::DropDown::from_strings(&kb_names),
            auto: gtk::Switch::new(),
            error: gtk::Label::new(None),
            review: gtk::Label::new(None),
            bar: gtk::ProgressBar::new(),
            status: gtk::Label::new(None),
            fail_text: gtk::Label::new(None),
        });
        w.auto.set_active(true);
        w.pass.add_css_class("field");
        w.pass2.add_css_class("field");
        w.error.set_xalign(0.0);
        w.error.add_css_class("dim-label");
        w.error.set_markup("");

        w.stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
        w.stack.set_vexpand(true);
        w.stack.add_named(&welcome_page(&w), Some("welcome"));
        w.stack.add_named(&disk_page(&w), Some("disk"));
        w.stack.add_named(&account_page(&w), Some("account"));
        w.stack.add_named(&review_page(&w), Some("review"));
        w.stack.add_named(&progress_page(&w), Some("progress"));
        w.stack.add_named(&done_page(&w), Some("done"));
        w.stack.add_named(&failed_page(&w), Some("failed"));

        let bottom = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        bottom.set_margin_start(px(40));
        bottom.set_margin_end(px(40));
        bottom.set_margin_bottom(px(20));
        w.error.set_hexpand(true);
        w.error.set_wrap(true);
        bottom.append(&w.error);
        bottom.append(&w.back);
        bottom.append(&w.next);

        let ww = w.clone();
        w.back.connect_clicked(move |_| ww.back_clicked());
        let ww = w.clone();
        w.next.connect_clicked(move |_| ww.next_clicked());

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&w.stack);
        root.append(&bottom);
        w.show(0);
        // keep the wizard alive as long as the window exists
        let keep = w.clone();
        win.connect_destroy(move |_| {
            let _ = &keep;
        });
        root.upcast()
    })
}
