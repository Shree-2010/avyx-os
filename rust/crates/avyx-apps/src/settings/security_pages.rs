//! Firewall and Encryption pages. Both only show and change what the system really has: the firewall page talks to
//! `avyx-firewall` (nftables), the encryption page to `avyx-vault` (LUKS2 vaults, BitLocker drives) and to VeraCrypt.
//! Changes need the administrator password; passwords for vaults are sent to the helper on its standard input and never
//! appear on a command line.
use super::{ui, Ctx};
use avyx_core::config::{px, spawn};
use avyx_core::{auth, sys};
use avyx_ui::widgets::{bg, label};
use gtk::prelude::*;
use std::rc::Rc;

// ------------------------------------------------------------------------------------------------ Firewall

#[derive(Default, Clone)]
struct FwState {
    enabled: bool,
    stealth: bool,
    log: bool,
    /// (protocol, port, this network only)
    allow: Vec<(String, u16, bool)>,
    service: String,
}

fn read_firewall() -> FwState {
    let mut st = FwState::default();
    let text = sys::run(&["avyx-firewall", "status"]).unwrap_or_default();
    for l in text.lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        match k {
            "enabled" => st.enabled = v == "on",
            "stealth" => st.stealth = v == "on",
            "log" => st.log = v == "on",
            "allow" => {
                for r in v.split(',').filter(|r| !r.is_empty()) {
                    let f: Vec<&str> = r.split(':').collect();
                    if let (Some(p), Some(Ok(n))) = (f.first(), f.get(1).map(|n| n.parse::<u16>())) {
                        st.allow.push((p.to_string(), n, f.get(2) != Some(&"any")));
                    }
                }
            }
            _ => {}
        }
    }
    st.service = sys::run(&["systemctl", "is-active", "nftables"]).map(|s| s.trim().to_string()).unwrap_or_else(|| "unknown".into());
    st
}

struct FwPage {
    ctx: Rc<Ctx>,
    body: gtk::Box,
    status: gtk::Label,
}

impl FwPage {
    fn refresh(self: &Rc<Self>) {
        let me = self.clone();
        bg(read_firewall, move |st| me.render(st));
    }

    /// Runs `avyx-firewall <args>` as root, shows the result and reloads the page.
    fn change(self: &Rc<Self>, args: &[&str], ok_text: &str) {
        let mut argv: Vec<String> = vec!["avyx-firewall".into()];
        argv.extend(args.iter().map(|s| s.to_string()));
        let (me, ok) = (self.clone(), ok_text.to_string());
        self.ctx.admin_run("Changing the firewall needs your password.", argv, move |r| {
            ui::report(&me.status, r, &ok);
            me.refresh();
        });
    }

    fn render(self: &Rc<Self>, st: FwState) {
        while let Some(c) = self.body.first_child() {
            self.body.remove(&c);
        }
        let c = ui::card();
        let (text, class) = if st.enabled { ("On: nothing can start a connection to this computer unless you allow it below", "set-ok") } else { ("Off: this computer accepts every connection", "set-warn") };
        let l = label(text, class);
        l.set_xalign(1.0);
        l.set_wrap(true);
        c.append(&ui::row("Firewall", "", Some(l.upcast_ref())));
        let me = self.clone();
        c.append(&ui::switch_row("Use the firewall", "Rules are loaded when the computer starts. Replies to connections you started are always let in.", st.enabled, move |v| {
            me.change(&["set", "enabled", if v { "on" } else { "off" }], if v { "The firewall is on" } else { "The firewall is off" })
        }));
        let me = self.clone();
        c.append(&ui::switch_row("Stealth mode", "Do not answer ping. Other computers on the network get no sign that this one is there.", st.stealth, move |v| {
            me.change(&["set", "stealth", if v { "on" } else { "off" }], if v { "Ping is ignored" } else { "Ping is answered" })
        }));
        let me = self.clone();
        c.append(&ui::switch_row("Log blocked connections", "Writes at most 5 lines a second to the system log (journalctl -k, look for avyx-fw).", st.log, move |v| {
            me.change(&["set", "log", if v { "on" } else { "off" }], if v { "Blocked connections are logged" } else { "Blocked connections are not logged" })
        }));
        self.body.append(&ui::head("Protection"));
        self.body.append(&c);

        self.body.append(&ui::head("Services that may be reached from outside"));
        let c = ui::card();
        if st.allow.is_empty() {
            c.append(&ui::note("None. Nothing outside can open a connection to this computer. Allow a service only if you run a server here (file sharing, remote login, a web server)."));
        }
        for (proto, port, lan) in &st.allow {
            let rm = crate::button("Remove", "");
            let (me, p, n) = (self.clone(), proto.clone(), port.to_string());
            rm.connect_clicked(move |_| me.change(&["remove", &p, &n], "The service is no longer allowed"));
            let hint = if *lan { "Only computers on this local network" } else { "Any computer, including the internet" };
            c.append(&ui::row(&format!("{} port {}", proto.to_uppercase(), port), hint, Some(rm.upcast_ref())));
        }
        // adding a service
        let proto = ui::dropdown(&["TCP", "UDP"], 0, |_| {});
        let port = gtk::Entry::new();
        port.set_placeholder_text(Some("Port"));
        port.set_max_length(5);
        port.set_width_chars(7);
        port.add_css_class("field");
        let scope = ui::dropdown(&["This network only", "Any computer"], 0, |_| {});
        let add = crate::button("Allow", "primary");
        {
            let (me, proto, port, scope) = (self.clone(), proto.clone(), port.clone(), scope.clone());
            add.connect_clicked(move |_| {
                let n: u16 = match port.text().trim().parse() {
                    Ok(n) if n >= 1 => n,
                    _ => {
                        ui::report(&me.status, Err("Type a port number from 1 to 65535".into()), "");
                        return;
                    }
                };
                let p = if proto.selected() == 1 { "udp" } else { "tcp" };
                let s = if scope.selected() == 1 { "any" } else { "lan" };
                me.change(&["allow", p, &n.to_string(), s], "The service is allowed");
            });
        }
        let ctl = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
        ctl.append(&proto);
        ctl.append(&port);
        ctl.append(&scope);
        ctl.append(&add);
        c.append(&ui::row("Allow a service", "New connections to an allowed service are limited to 40 a second.", Some(ctl.upcast_ref())));
        self.body.append(&c);
        if self.status.parent().is_some() {
            self.status.unparent();
        }
        self.body.append(&ui::row("", "", Some(self.status.upcast_ref())));
        self.body.append(&ui::note(&format!(
            "Rules service: {}. This is a firewall for this computer: it stops connections that other computers start. It does not restrict what programs on this computer send out, and it cannot protect a program you ask to do something harmful.",
            st.service
        )));
    }
}

pub fn firewall(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Firewall");
    let body = gtk::Box::new(gtk::Orientation::Vertical, px(8));
    p.append(&body);
    let page = Rc::new(FwPage { ctx: ctx.clone(), body, status: ui::status("", "") });
    page.refresh();
    p.upcast()
}

// ------------------------------------------------------------------------------------------------ Encryption

struct Vault {
    name: String,
    file: String,
    bytes: u64,
    /// folder it is opened in, when it is open
    open_at: Option<String>,
}

struct Drive {
    dev: String,
    size: String,
    label: String,
    open_at: Option<String>,
}

#[derive(Default)]
struct EncData {
    user: String,
    vaults: Vec<Vault>,
    drives: Vec<Drive>,
    veracrypt: bool,
    root_encrypted: bool,
}

fn human(b: u64) -> String {
    if b >= 1 << 30 {
        format!("{:.1} GB", b as f64 / (1u64 << 30) as f64)
    } else {
        format!("{} MB", b >> 20)
    }
}

fn gather_encryption() -> EncData {
    let user = auth::current_user();
    let mut d = EncData { user: user.clone(), veracrypt: sys::which("veracrypt").is_some(), ..Default::default() };
    let open: Vec<(String, String)> = sys::run(&["avyx-vault", "list", &user])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t').map(|(a, b)| (a.to_string(), b.to_string())))
        .collect();
    if let Ok(home) = std::env::var("HOME") {
        let dir = std::path::Path::new(&home).join("Vaults");
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("avyxvault") && p.is_file() {
                    let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                    let bytes = e.metadata().map(|m| m.len()).unwrap_or(0);
                    let open_at = open.iter().find(|(n, _)| *n == name).map(|(_, m)| m.clone());
                    d.vaults.push(Vault { name, file: p.to_string_lossy().to_string(), bytes, open_at });
                }
            }
        }
    }
    d.vaults.sort_by(|a, b| a.name.cmp(&b.name));
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    for l in sys::run(&["avyx-vault", "bl-list"]).unwrap_or_default().lines() {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() >= 2 {
            let map = format!("/dev/mapper/avyxbl-{}", f[0].trim_start_matches("/dev/"));
            let open_at = mounts.lines().find_map(|m| {
                let mut it = m.split(' ');
                let (dev, at) = (it.next()?, it.next()?);
                (dev == map).then(|| at.to_string())
            });
            d.drives.push(Drive { dev: f[0].to_string(), size: f[1].to_string(), label: f.get(2).copied().unwrap_or("").to_string(), open_at });
        }
    }
    let src = sys::run(&["findmnt", "-n", "-o", "SOURCE", "/"]).unwrap_or_default();
    let src = src.trim();
    d.root_encrypted = src.starts_with("/dev/mapper/") && sys::run(&["lsblk", "-rno", "TYPE", src]).map(|t| t.lines().any(|l| l == "crypt")).unwrap_or(false);
    d
}

struct EncPage {
    ctx: Rc<Ctx>,
    body: gtk::Box,
    status: gtk::Label,
}

impl EncPage {
    fn refresh(self: &Rc<Self>) {
        let me = self.clone();
        bg(gather_encryption, move |d| me.render(d));
    }

    /// Runs a helper command as root with `input` on its standard input (the password) and reloads the page after it.
    fn helper(self: &Rc<Self>, why: &str, args: Vec<String>, input: String, ok_text: &str, after: impl Fn(&str) + 'static) {
        let mut argv: Vec<String> = vec!["avyx-vault".into()];
        argv.extend(args);
        let (me, ok) = (self.clone(), ok_text.to_string());
        self.ctx.admin_run_input(why, argv, input, move |r| {
            if let Ok(out) = &r {
                after(out.trim());
            }
            ui::report(&me.status, r, &ok);
            me.refresh();
        });
    }

    fn render(self: &Rc<Self>, d: EncData) {
        while let Some(c) = self.body.first_child() {
            self.body.remove(&c);
        }
        let user = d.user.clone();

        // ---- this computer's disk
        self.body.append(&ui::head("This computer's disk"));
        let c = ui::card();
        let (t, class) = if d.root_encrypted { ("Encrypted (LUKS)", "set-ok") } else { ("Not encrypted", "set-warn") };
        let l = label(t, class);
        c.append(&ui::row("System disk", "", Some(l.upcast_ref())));
        self.body.append(&c);
        if !d.root_encrypted {
            self.body.append(&ui::note("The installer of this version does not offer to encrypt the whole disk. Keep private files in a vault, a VeraCrypt volume or on a BitLocker drive, as below."));
        }

        // ---- vaults
        self.body.append(&ui::head("Encrypted vaults"));
        let c = ui::card();
        if d.vaults.is_empty() {
            c.append(&ui::note("No vaults yet. A vault is one file in the Vaults folder of your home folder. It is an encrypted disk of its own (LUKS2, AES-256): without the password the file is unreadable."));
        }
        for v in &d.vaults {
            let (name, file) = (v.name.clone(), v.file.clone());
            let btn = crate::button(if v.open_at.is_some() { "Close" } else { "Open…" }, "");
            let hint = match &v.open_at {
                Some(at) => format!("Open in {at}"),
                None => format!("Closed, {}", human(v.bytes)),
            };
            if v.open_at.is_some() {
                let (me, user, name) = (self.clone(), user.clone(), name.clone());
                btn.connect_clicked(move |_| me.helper("Closing a vault needs your password.", vec!["close".into(), name.clone(), user.clone()], String::new(), "The vault is closed", |_| {}));
            } else {
                let (me, user, name2) = (self.clone(), user.clone(), name.clone());
                btn.connect_clicked(move |_| {
                    let (me, user, file, name3) = (me.clone(), user.clone(), file.clone(), name2.clone());
                    ui::ask(&me.ctx.win.clone(), "Open vault", &format!("Password of the vault {name3}"), true, "Open", move |pw| {
                        me.helper("Opening a vault needs your password.", vec!["open".into(), file.clone(), user.clone()], format!("{pw}\n"), "The vault is open", |folder| {
                            if !folder.is_empty() {
                                spawn(&["xdg-open", folder]);
                            }
                        });
                    });
                });
            }
            c.append(&ui::row(&name, &hint, Some(btn.upcast_ref())));
        }
        // creating one
        let name = gtk::Entry::new();
        name.set_placeholder_text(Some("Name"));
        name.set_max_length(32);
        name.set_width_chars(14);
        name.add_css_class("field");
        let size = ui::dropdown(&["64 MB", "256 MB", "1 GB", "4 GB"], 1, |_| {});
        let make = crate::button("Create…", "primary");
        {
            let (me, name, size, user) = (self.clone(), name.clone(), size.clone(), user.clone());
            make.connect_clicked(move |_| {
                let n = name.text().trim().to_string();
                let ok = !n.is_empty() && !n.starts_with('.') && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
                if !ok {
                    ui::report(&me.status, Err("The name may use letters, digits, '.', '-' and '_'".into()), "");
                    return;
                }
                let mb = ["64", "256", "1024", "4096"][size.selected().min(3) as usize].to_string();
                let Ok(home) = std::env::var("HOME") else { return };
                let _ = std::fs::create_dir_all(format!("{home}/Vaults"));
                let file = format!("{home}/Vaults/{n}.avyxvault");
                let (me, user) = (me.clone(), user.clone());
                let win = me.ctx.win.clone();
                ui::ask(&win, "New vault", "Choose a password. Nobody, including this computer, can recover the files if it is lost.", true, "Next", move |pw1| {
                    if pw1.chars().count() < 8 {
                        ui::report(&me.status, Err("Use at least 8 characters".into()), "");
                        return;
                    }
                    let (me, user, file, mb) = (me.clone(), user.clone(), file.clone(), mb.clone());
                    let win = me.ctx.win.clone();
                    ui::ask(&win, "New vault", "Type the password again.", true, "Create", move |pw2| {
                        if pw1 != pw2 {
                            ui::report(&me.status, Err("The two passwords are not the same".into()), "");
                            return;
                        }
                        ui::report(&me.status, Ok(String::new()), "Creating the vault. This takes a moment…");
                        me.helper("Creating a vault needs your password.", vec!["create".into(), file.clone(), mb.clone(), user.clone()], format!("{pw1}\n"), "The vault was created. Open it to use it.", |_| {});
                    });
                });
            });
        }
        let ctl = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
        ctl.append(&name);
        ctl.append(&size);
        ctl.append(&make);
        c.append(&ui::row("New vault", "Created in your Vaults folder. Opened, it appears there as a normal folder.", Some(ctl.upcast_ref())));
        self.body.append(&c);

        // ---- VeraCrypt
        self.body.append(&ui::head("VeraCrypt"));
        let c = ui::card();
        if d.veracrypt {
            let open = crate::button("Open VeraCrypt", "");
            open.connect_clicked(|_| {
                spawn(&["veracrypt"]);
            });
            c.append(&ui::row("VeraCrypt", "Encrypted volumes and containers that also open on Windows and macOS. Made by the VeraCrypt project, installed from its signed release.", Some(open.upcast_ref())));
        } else {
            let l = label("Not installed in this image", "set-warn");
            c.append(&ui::row("VeraCrypt", "The download or its signature check failed when this image was built (see /usr/share/doc/avyx/VERACRYPT-BUILD.txt). Vaults above and BitLocker drives below still work.", Some(l.upcast_ref())));
        }
        self.body.append(&c);

        // ---- BitLocker
        self.body.append(&ui::head("BitLocker drives from Windows"));
        let c = ui::card();
        if d.drives.is_empty() {
            c.append(&ui::note("No BitLocker drive found. Plug the drive in and press Rescan."));
        }
        for dr in &d.drives {
            let title = if dr.label.is_empty() { format!("{} ({})", dr.dev, dr.size) } else { format!("{} ({}, {})", dr.label, dr.dev, dr.size) };
            let btn = crate::button(if dr.open_at.is_some() { "Lock" } else { "Unlock…" }, "");
            let dev = dr.dev.clone();
            let hint = match &dr.open_at {
                Some(at) => format!("Unlocked in {at}"),
                None => "Locked. Needs the password or the 48-digit recovery key.".to_string(),
            };
            if dr.open_at.is_some() {
                let (me, user) = (self.clone(), user.clone());
                btn.connect_clicked(move |_| me.helper("Locking the drive needs your password.", vec!["bl-close".into(), dev.clone(), user.clone()], String::new(), "The drive is locked", |_| {}));
            } else {
                let (me, user) = (self.clone(), user.clone());
                btn.connect_clicked(move |_| {
                    let (me, user, dev) = (me.clone(), user.clone(), dev.clone());
                    let win = me.ctx.win.clone();
                    ui::ask(&win, "Unlock BitLocker drive", &format!("Password or recovery key of {dev}"), true, "Unlock", move |pw| {
                        me.helper("Unlocking a drive needs your password.", vec!["bl-open".into(), dev.clone(), user.clone()], format!("{pw}\n"), "The drive is unlocked", |folder| {
                            if !folder.is_empty() {
                                spawn(&["xdg-open", folder]);
                            }
                        });
                    });
                });
            }
            c.append(&ui::row(&title, &hint, Some(btn.upcast_ref())));
        }
        let rescan = crate::button("Rescan", "");
        {
            let me = self.clone();
            rescan.connect_clicked(move |_| me.refresh());
        }
        c.append(&ui::row("Look for drives", "", Some(rescan.upcast_ref())));
        self.body.append(&c);
        self.body.append(&ui::note("BitLocker is a Windows feature: AVYX OS can unlock and use a drive that Windows encrypted, but it cannot create BitLocker drives. For a drive that works on Windows, macOS and here, use VeraCrypt."));
        if self.status.parent().is_some() {
            self.status.unparent();
        }
        self.body.append(&ui::row("", "", Some(self.status.upcast_ref())));
    }
}

pub fn encryption(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Encryption");
    let body = gtk::Box::new(gtk::Orientation::Vertical, px(8));
    p.append(&body);
    let page = Rc::new(EncPage { ctx: ctx.clone(), body, status: ui::status("", "") });
    page.refresh();
    p.upcast()
}
