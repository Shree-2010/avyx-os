//! AVYX Store. The catalogue is a short, curated list of packages from the Debian 13 archive. Installing and removing
//! run `apt-get` through sudo after the administrator password prompt; the package manager needs the network, and
//! nothing is installed from anywhere else. Whether a package is installed is read from dpkg when the Store opens.
use crate::settings::{ui, Ctx};
use crate::{button, run};
use avyx_core::auth;
use avyx_core::config::{is_live, px};
use avyx_ui::widgets::bg;
use gtk::glib;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

struct Item {
    name: &'static str,
    cat: &'static str,
    desc: &'static str,
    pkgs: &'static [&'static str],
}

const ITEMS: &[Item] = &[
    Item { name: "LibreOffice", cat: "Office", desc: "Documents, spreadsheets and presentations", pkgs: &["libreoffice-writer", "libreoffice-calc", "libreoffice-impress"] },
    Item { name: "Thunderbird", cat: "Internet", desc: "Email, calendar and contacts", pkgs: &["thunderbird"] },
    Item { name: "Firefox ESR", cat: "Internet", desc: "A second web browser", pkgs: &["firefox-esr"] },
    Item { name: "Transmission", cat: "Internet", desc: "BitTorrent downloads", pkgs: &["transmission-gtk"] },
    Item { name: "FileZilla", cat: "Internet", desc: "FTP and SFTP file transfer", pkgs: &["filezilla"] },
    Item { name: "GIMP", cat: "Graphics", desc: "Photo editing and painting", pkgs: &["gimp"] },
    Item { name: "Inkscape", cat: "Graphics", desc: "Vector drawing and logos", pkgs: &["inkscape"] },
    Item { name: "Krita", cat: "Graphics", desc: "Digital painting", pkgs: &["krita"] },
    Item { name: "Blender", cat: "Graphics", desc: "3D modelling and animation (needs a capable graphics card)", pkgs: &["blender"] },
    Item { name: "VLC", cat: "Audio & Video", desc: "Plays almost any audio or video file", pkgs: &["vlc"] },
    Item { name: "Audacity", cat: "Audio & Video", desc: "Record and edit audio", pkgs: &["audacity"] },
    Item { name: "Kdenlive", cat: "Audio & Video", desc: "Video editing", pkgs: &["kdenlive"] },
    Item { name: "OBS Studio", cat: "Audio & Video", desc: "Screen recording and streaming", pkgs: &["obs-studio"] },
    Item { name: "HandBrake", cat: "Audio & Video", desc: "Convert video files", pkgs: &["handbrake"] },
    Item { name: "Geany", cat: "Development", desc: "A small, fast code editor", pkgs: &["geany"] },
    Item { name: "Git", cat: "Development", desc: "Version control", pkgs: &["git"] },
    Item { name: "Build tools", cat: "Development", desc: "C and C++ compilers and make", pkgs: &["build-essential"] },
    Item { name: "Papirus icons", cat: "Appearance", desc: "A colourful open-licence icon pack (GPL-3.0). Choose it in Settings, Wallpaper & Appearance", pkgs: &["papirus-icon-theme"] },
    Item { name: "Breeze icons", cat: "Appearance", desc: "The KDE icon pack (LGPL). Choose it in Settings, Wallpaper & Appearance", pkgs: &["breeze-icon-theme"] },
    Item { name: "htop", cat: "Utilities", desc: "Process viewer for the terminal", pkgs: &["htop"] },
    Item { name: "GParted", cat: "Utilities", desc: "Partition editor", pkgs: &["gparted"] },
    Item { name: "Bleachbit", cat: "Utilities", desc: "Free up disk space", pkgs: &["bleachbit"] },
];

/// Names of the catalogue packages that dpkg reports as installed.
fn installed_packages() -> Vec<String> {
    let mut cmd = std::process::Command::new("dpkg-query");
    cmd.args(["-W", "-f=${Package} ${Status}\n"]);
    for it in ITEMS {
        for p in it.pkgs {
            cmd.arg(p);
        }
    }
    // dpkg-query exits with an error when a package is unknown to it; the lines for the others are still printed
    match cmd.output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.ends_with("install ok installed")).filter_map(|l| l.split_whitespace().next()).map(|s| s.to_string()).collect(),
        Err(_) => Vec::new(),
    }
}

fn tail(s: &str, n: usize) -> String {
    let v: Vec<char> = s.trim().chars().collect();
    let start = v.len().saturating_sub(n);
    v[start..].iter().collect()
}

pub fn main() -> glib::ExitCode {
    run("org.avyx.store", "AVYX Store", 760, 640, build)
}

fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let ctx = Ctx::new(win);
    let root = gtk::Box::new(gtk::Orientation::Vertical, px(10));
    root.set_margin_top(px(14));
    root.set_margin_bottom(px(14));
    root.set_margin_start(px(18));
    root.set_margin_end(px(18));

    let search = gtk::SearchEntry::new();
    search.add_css_class("field");
    search.set_placeholder_text(Some("Search applications"));
    root.append(&search);
    let status = ui::status("Checking what is installed…", "set-hint");
    status.set_xalign(0.0);
    root.append(&status);
    if is_live() {
        root.append(&ui::note("This is the live session: applications you install here use memory and disappear when the computer is shut down. Install AVYX OS to keep them."));
    }

    let card = ui::card();
    let state: Rc<Vec<Cell<bool>>> = Rc::new(ITEMS.iter().map(|_| Cell::new(false)).collect());
    let busy: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let mut buttons: Vec<gtk::Button> = Vec::new();
    let mut rows: Vec<(gtk::Widget, String)> = Vec::new();
    for (i, it) in ITEMS.iter().enumerate() {
        let b = button("…", "");
        b.set_sensitive(false);
        let (ctx, state, busy, status, b2) = (ctx.clone(), state.clone(), busy.clone(), status.clone(), b.clone());
        b.connect_clicked(move |_| {
            if busy.get() {
                ui::report(&status, Err("Another install or removal is still running".into()), "");
                return;
            }
            let installing = !state[i].get();
            let it = &ITEMS[i];
            let mut argv: Vec<String> = vec!["env".into(), "DEBIAN_FRONTEND=noninteractive".into(), "sh".into(), "-c".into()];
            if installing {
                argv.push("apt-get update -qq && apt-get install -y --no-install-recommends \"$@\"".into());
            } else {
                argv.push("apt-get remove -y \"$@\"".into());
            }
            argv.push("sh".into());
            argv.extend(it.pkgs.iter().map(|p| p.to_string()));
            let why = format!("{} {} needs your password.", if installing { "Installing" } else { "Removing" }, it.name);
            let (state, busy, status, b3) = (state.clone(), busy.clone(), status.clone(), b2.clone());
            ctx.with_admin(&why, move |pw| {
                busy.set(true);
                b3.set_sensitive(false);
                b3.set_label(if installing { "Installing…" } else { "Removing…" });
                status.set_text(&format!("{} {}… this can take a few minutes.", if installing { "Installing" } else { "Removing" }, ITEMS[i].name));
                bg(
                    move || {
                        let v: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
                        auth::sudo_run(&pw, &v)
                    },
                    move |r| {
                        busy.set(false);
                        b3.set_sensitive(true);
                        match r {
                            Ok(_) => {
                                state[i].set(installing);
                                status.set_text(&format!("{} {}.", ITEMS[i].name, if installing { "is installed" } else { "was removed" }));
                            }
                            Err(e) => {
                                status.set_text(&format!("Could not {} {}: {}", if installing { "install" } else { "remove" }, ITEMS[i].name, tail(&e, 300)));
                            }
                        }
                        b3.set_label(if state[i].get() { "Remove" } else { "Install" });
                    },
                );
            });
        });
        let row = ui::row(it.name, &format!("{} — {}", it.cat, it.desc), Some(b.upcast_ref()));
        rows.push((row.clone().upcast(), format!("{} {} {}", it.name, it.cat, it.desc).to_lowercase()));
        card.append(&row);
        buttons.push(b);
    }
    let sc = gtk::ScrolledWindow::new();
    sc.set_vexpand(true);
    // inside the scrolled area: programs from other systems first, then the Debian applications
    let inner = gtk::Box::new(gtk::Orientation::Vertical, px(14));
    inner.append(&crate::compat::section(&ctx));
    inner.append(&ui::head("Applications from the Debian archive"));
    inner.append(&card);
    sc.set_child(Some(&inner));
    root.append(&sc);

    {
        let rows = rows;
        search.connect_search_changed(move |s| {
            let q = s.text().to_lowercase();
            for (w, hay) in &rows {
                w.set_visible(q.is_empty() || hay.contains(q.as_str()));
            }
        });
    }

    // what is installed, read from dpkg off the interface thread (also the Refresh item of the menu bar)
    let recheck: Rc<dyn Fn()> = {
        let (state, status, buttons) = (state.clone(), status.clone(), Rc::new(buttons));
        Rc::new(move || {
            let (state, status, buttons) = (state.clone(), status.clone(), buttons.clone());
            bg(installed_packages, move |have| {
                for (i, it) in ITEMS.iter().enumerate() {
                    let on = it.pkgs.iter().all(|p| have.iter().any(|h| h == p));
                    state[i].set(on);
                    buttons[i].set_label(if on { "Remove" } else { "Install" });
                    buttons[i].set_sensitive(true);
                }
                let n = ITEMS.iter().enumerate().filter(|(i, _)| state[*i].get()).count();
                status.set_text(&format!("{} of {} listed applications are installed. Installing needs a network connection.", n, ITEMS.len()));
            });
        })
    };
    recheck();
    // actions of the menu bar at the top of the screen (the shell calls them over D-Bus)
    {
        let r = recheck.clone();
        crate::add_action(win, "refresh", move || r());
        let s = search.clone();
        crate::add_action(win, "find", move || {
            s.grab_focus();
        });
        let s = search.clone();
        crate::add_action(win, "show-all", move || s.set_text(""));
        crate::add_action(win, "flathub", || {
            avyx_core::config::spawn(&["xdg-open", "https://flathub.org"]);
        });
    }
    root.upcast()
}
