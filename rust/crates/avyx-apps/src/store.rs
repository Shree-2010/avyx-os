//! AVYX Store: apps for Linux, Windows and Android in one graphical window, laid out like an app store.
//!   * The sidebar has Discover, the four platforms (Linux, Windows, Android, Mac), the categories and Installed.
//!   * Linux apps come from the Debian 13 archive (apt, after the administrator password prompt), from Flathub (Flatpak, for
//!     your account) and from AppImage files. Windows programs run in Wine; Android apps run in Waydroid.
//!   * Mac programs cannot run on Linux: that page says so plainly and shows what to use instead.
//! What is installed is read from dpkg and Flatpak when the Store opens. Nothing is installed from anywhere else, and
//! nothing happens until a button is pressed.
use crate::compat::{self, Probe};
use crate::settings::{ui, Ctx};
use crate::{args, button, run};
use avyx_core::auth;
use avyx_core::config::{is_live, px};
use avyx_ui::widgets::{bg, icon, label, logo_tile};
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;

#[derive(Clone, Copy)]
enum Src {
    Apt(&'static [&'static str]),
    Flatpak(&'static str),
}

struct App {
    name: &'static str,
    cat: &'static str,
    desc: &'static str,
    /// icon name in the current icon pack (a coloured letter tile is drawn when the pack has none)
    icon: &'static str,
    /// the program that opens it ("" when it has no window of its own)
    run: &'static str,
    src: Src,
    /// "windows" and "linux": also listed on that platform's page
    tags: &'static [&'static str],
    top: bool,
}

const fn apt(name: &'static str, cat: &'static str, desc: &'static str, icon: &'static str, run: &'static str, pkgs: &'static [&'static str], top: bool) -> App {
    App { name, cat, desc, icon, run, src: Src::Apt(pkgs), tags: &[], top }
}

const fn flat(name: &'static str, cat: &'static str, desc: &'static str, icon: &'static str, id: &'static str, tags: &'static [&'static str], top: bool) -> App {
    App { name, cat, desc, icon, run: "", src: Src::Flatpak(id), tags, top }
}

const APPS: &[App] = &[
    // Office
    apt("LibreOffice", "Office", "Documents, spreadsheets and presentations. Opens Word, Excel and PowerPoint files", "libreoffice-writer", "libreoffice", &["libreoffice-writer", "libreoffice-calc", "libreoffice-impress"], true),
    apt("Calibre", "Office", "Read, convert and organise e-books", "calibre", "calibre", &["calibre"], false),
    apt("Scribus", "Office", "Page layout for brochures and magazines", "scribus", "scribus", &["scribus"], false),
    apt("GnuCash", "Office", "Personal and small-business accounting", "gnucash", "gnucash", &["gnucash"], false),
    apt("Xournal++", "Office", "Handwritten notes and PDF annotation", "xournalpp", "xournalpp", &["xournalpp"], false),
    flat("Obsidian", "Office", "Notes that link to each other", "obsidian", "md.obsidian.Obsidian", &["linux"], false),
    flat("Joplin", "Office", "Notes with sync, in Markdown", "joplin", "net.cozic.joplin_desktop", &["linux"], false),
    // Internet
    apt("Thunderbird", "Internet", "Email, calendar and contacts", "thunderbird", "thunderbird", &["thunderbird"], true),
    apt("Firefox ESR", "Internet", "A second web browser", "firefox-esr", "firefox-esr", &["firefox-esr"], true),
    apt("Chromium", "Internet", "The open-source browser behind many others", "chromium", "chromium", &["chromium"], false),
    apt("Transmission", "Internet", "BitTorrent downloads", "transmission", "transmission-gtk", &["transmission-gtk"], false),
    apt("FileZilla", "Internet", "FTP and SFTP file transfer", "filezilla", "filezilla", &["filezilla"], false),
    apt("Remmina", "Internet", "Remote desktop: RDP and VNC", "org.remmina.Remmina", "remmina", &["remmina", "remmina-plugin-rdp", "remmina-plugin-vnc"], false),
    flat("Telegram", "Internet", "Fast, secure messaging", "telegram", "org.telegram.desktop", &["linux"], true),
    flat("Signal", "Internet", "Private messaging", "signal-desktop", "org.signal.Signal", &["linux"], false),
    flat("Discord", "Internet", "Voice, video and text chat", "discord", "com.discordapp.Discord", &["linux"], false),
    flat("Slack", "Internet", "Team chat", "slack", "com.slack.Slack", &["linux"], false),
    flat("Zoom", "Internet", "Video meetings", "Zoom", "us.zoom.Zoom", &["linux"], false),
    // Graphics
    apt("GIMP", "Graphics", "Photo editing and painting", "gimp", "gimp", &["gimp"], true),
    apt("Inkscape", "Graphics", "Vector drawing and logos", "inkscape", "inkscape", &["inkscape"], true),
    apt("Krita", "Graphics", "Digital painting", "krita", "krita", &["krita"], false),
    apt("Blender", "Graphics", "3D modelling and animation (needs a capable graphics card)", "blender", "blender", &["blender"], false),
    apt("Darktable", "Graphics", "Develop RAW photos", "darktable", "darktable", &["darktable"], false),
    apt("Shotwell", "Graphics", "Organise and touch up your photos", "shotwell", "shotwell", &["shotwell"], false),
    // Audio & Video
    apt("VLC", "Audio & Video", "Plays almost any audio or video file", "vlc", "vlc", &["vlc"], true),
    apt("Audacity", "Audio & Video", "Record and edit audio", "audacity", "audacity", &["audacity"], false),
    apt("Kdenlive", "Audio & Video", "Video editing", "kdenlive", "kdenlive", &["kdenlive"], false),
    apt("OBS Studio", "Audio & Video", "Screen recording and streaming", "com.obsproject.Studio", "obs", &["obs-studio"], false),
    apt("HandBrake", "Audio & Video", "Convert video files", "fr.handbrake.ghb", "ghb", &["handbrake"], false),
    apt("Rhythmbox", "Audio & Video", "Music player and library", "rhythmbox", "rhythmbox", &["rhythmbox"], false),
    flat("Spotify", "Audio & Video", "Music streaming", "spotify-client", "com.spotify.Client", &["linux"], false),
    // Games
    apt("SuperTuxKart", "Games", "3D kart racing", "supertuxkart", "supertuxkart", &["supertuxkart"], true),
    apt("0 A.D.", "Games", "Ancient-warfare strategy game", "0ad", "0ad", &["0ad"], false),
    apt("Chess", "Games", "Play chess against the computer", "org.gnome.Chess", "gnome-chess", &["gnome-chess"], false),
    apt("Solitaire", "Games", "Eighty card games", "gnome-aisleriot", "sol", &["aisleriot"], false),
    apt("RetroArch", "Games", "Classic game consoles in one app", "retroarch", "retroarch", &["retroarch"], false),
    // Development
    apt("Geany", "Development", "A small, fast code editor", "geany", "geany", &["geany"], false),
    apt("Meld", "Development", "Compare files and folders", "meld", "meld", &["meld"], false),
    apt("Git", "Development", "Version control", "git", "", &["git"], false),
    apt("Build tools", "Development", "C and C++ compilers and make", "applications-development", "", &["build-essential"], false),
    apt("Node.js", "Development", "JavaScript runtime and npm", "nodejs", "", &["nodejs", "npm"], false),
    flat("Visual Studio Code", "Development", "A popular code editor", "visual-studio-code", "com.visualstudio.code", &["linux"], true),
    // Utilities
    apt("KeePassXC", "Utilities", "Password manager", "keepassxc", "keepassxc", &["keepassxc"], false),
    apt("Flameshot", "Utilities", "Screenshots with markup", "flameshot", "flameshot", &["flameshot"], false),
    apt("Timeshift", "Utilities", "System restore points", "timeshift", "", &["timeshift"], false),
    apt("htop", "Utilities", "Process viewer for the terminal", "htop", "", &["htop"], false),
    apt("GParted", "Utilities", "Partition editor", "gparted", "", &["gparted"], false),
    apt("Bleachbit", "Utilities", "Free up disk space", "bleachbit", "bleachbit", &["bleachbit"], false),
    // Appearance
    apt("Papirus icons", "Appearance", "A colourful open-licence icon pack (GPL-3.0). Choose it in Settings, Wallpaper & Appearance", "preferences-desktop-theme", "", &["papirus-icon-theme"], false),
    apt("Breeze icons", "Appearance", "The KDE icon pack (LGPL). Choose it in Settings, Wallpaper & Appearance", "preferences-desktop-theme", "", &["breeze-icon-theme"], false),
    // Other desktops (the same packages as `sudo tasksel`); chosen afterwards from the sign-in screen
    apt("Xfce desktop", "Desktops", "Light and traditional, uses little memory. Download of about 400 MB. Choose it from the gear on the sign-in screen", "logo:xfce|tile-xfce", "", &["task-xfce-desktop"], false),
    apt("KDE Plasma desktop", "Desktops", "Full-featured and highly adjustable. Download of about 900 MB. Choose it from the gear on the sign-in screen", "logo:kde|tile-kde", "", &["task-kde-desktop"], false),
    apt("GNOME desktop (full)", "Desktops", "The complete GNOME desktop with its own apps. Download of about 1 GB", "logo:gnome|tile-gnome", "", &["task-gnome-desktop"], false),
    // Helpers for Windows programs and games
    flat("Bottles", "Windows", "Keep each Windows program in its own bottle", "com.usebottles.bottles", "com.usebottles.bottles", &["windows"], true),
    apt("Lutris", "Windows", "One place for Windows games and game stores", "lutris", "lutris", &["lutris"], false),
    flat("Heroic Games Launcher", "Windows", "Play games you own on other stores", "com.heroicgameslauncher.hgl", "com.heroicgameslauncher.hgl", &["windows"], false),
    flat("Steam", "Games", "Steam for Linux; runs many Windows games through Proton", "steam", "com.valvesoftware.Steam", &["windows", "linux"], true),
    apt("Winetricks", "Windows", "Add fonts and runtimes that some Windows programs need", "wine", "winetricks", &["winetricks"], false),
];

/// (key, name, glyph of the icon pack, colour of the chip)
const CATS: &[(&str, &str, &str, &str)] = &[
    ("Office", "Office", "x-office-document", "chip-blue"),
    ("Internet", "Internet", "internet-web-browser", "chip-cyan"),
    ("Graphics", "Graphics", "applications-graphics", "chip-pink"),
    ("Audio & Video", "Audio & Video", "applications-multimedia", "chip-red"),
    ("Games", "Games", "applications-games", "chip-purple"),
    ("Development", "Development", "applications-development", "chip-gray"),
    ("Utilities", "Utilities", "applications-utilities", "chip-green"),
    ("Appearance", "Appearance", "preferences-desktop-theme", "chip-purple"),
    ("Desktops", "Desktops", "video-display", "chip-blue"),
];

/// Mac programs have no Linux version; the nearest Linux programs, each with what it takes the place of.
const ALTS: &[(&str, &str)] = &[
    ("Pages, Numbers and Keynote", "LibreOffice"),
    ("Mail", "Thunderbird"),
    ("Safari", "Firefox ESR"),
    ("Photoshop and Pixelmator", "GIMP"),
    ("Illustrator and Sketch", "Inkscape"),
    ("Final Cut Pro and iMovie", "Kdenlive"),
    ("QuickTime Player", "VLC"),
    ("Photos", "Shotwell"),
    ("GarageBand and Logic Pro", "Audacity"),
    ("Xcode (for general code)", "Geany"),
    ("Disk Utility", "GParted"),
    ("Time Machine", "Timeshift"),
    ("Keychain passwords", "KeePassXC"),
    ("Messages and FaceTime", "Telegram"),
];

#[derive(Clone, Copy, PartialEq)]
enum St {
    Unknown,
    Absent,
    Present,
    Working(&'static str),
}

struct Pill {
    get: gtk::Button,
    rm: gtk::Button,
}

type Watcher = Box<dyn Fn(&Probe)>;

struct Store {
    ctx: Rc<Ctx>,
    win: gtk::ApplicationWindow,
    stack: gtk::Stack,
    toast: gtk::Label,
    state: RefCell<Vec<St>>,
    pills: RefCell<Vec<Vec<Pill>>>,
    filters: RefCell<Vec<gtk::FlowBox>>,
    busy: Cell<bool>,
    probed: Cell<bool>,
    probe: RefCell<Probe>,
    watchers: RefCell<Vec<Watcher>>,
    side: RefCell<Vec<(String, gtk::Button)>>,
    current: RefCell<String>,
    query: RefCell<String>,
    android_ready: Cell<bool>,
}

/// Packages of the catalogue that dpkg reports as installed.
fn installed_packages() -> Vec<String> {
    let mut cmd = Command::new("dpkg-query");
    cmd.args(["-W", "-f=${Package} ${Status}\n"]);
    for a in APPS {
        if let Src::Apt(pkgs) = a.src {
            for p in pkgs {
                cmd.arg(p);
            }
        }
    }
    // dpkg-query exits with an error when a package is unknown to it; the lines for the others are still printed
    match cmd.output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.ends_with("install ok installed")).filter_map(|l| l.split_whitespace().next()).map(|s| s.to_string()).collect(),
        Err(_) => Vec::new(),
    }
}

fn can_open(a: &App) -> bool {
    matches!(a.src, Src::Flatpak(_)) || !a.run.is_empty()
}

fn idx_of(name: &str) -> Option<usize> {
    APPS.iter().position(|a| a.name == name)
}

/// The icon of an app: from the icon pack when it has one, otherwise a rounded tile with the first letter.
fn app_icon(a: &App, size: i32) -> gtk::Widget {
    // "logo:<file>|<tile class>": one of the logos of /usr/share/avyx/logos on a colour tile
    if let Some(spec) = a.icon.strip_prefix("logo:") {
        let (logo, tile) = spec.split_once('|').unwrap_or((spec, "tile-gray"));
        let t = logo_tile(logo, "", size, tile);
        t.set_valign(gtk::Align::Center);
        return t;
    }
    let has = !a.icon.is_empty() && gtk::gdk::Display::default().map(|d| gtk::IconTheme::for_display(&d).has_icon(a.icon)).unwrap_or(false);
    if has {
        let img = gtk::Image::from_icon_name(a.icon);
        img.set_pixel_size(size);
        img.set_valign(gtk::Align::Center);
        img.upcast()
    } else {
        const TILES: [&str; 8] = ["tile-orange", "tile-pink", "tile-teal", "tile-purple", "tile-red", "tile-green", "tile-indigo", "tile-gray"];
        let h = a.name.bytes().fold(0usize, |x, b| x.wrapping_mul(31).wrapping_add(b as usize));
        let mono: String = a.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        let t = logo_tile("", &mono, size, TILES[h % TILES.len()]);
        t.set_valign(gtk::Align::Center);
        t
    }
}

fn page_col() -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, px(12));
    b.add_css_class("store-page");
    b
}

fn scrolled(child: &gtk::Box) -> gtk::ScrolledWindow {
    let sc = gtk::ScrolledWindow::new();
    sc.set_hscrollbar_policy(gtk::PolicyType::Never);
    sc.set_vexpand(true);
    sc.set_hexpand(true);
    sc.set_child(Some(child));
    sc
}

fn flow_box(max: u32) -> gtk::FlowBox {
    let f = gtk::FlowBox::new();
    f.set_selection_mode(gtk::SelectionMode::None);
    f.set_homogeneous(true);
    f.set_min_children_per_line(1);
    f.set_max_children_per_line(max);
    f.set_column_spacing(px(10) as u32);
    f.set_row_spacing(px(6) as u32);
    f.set_valign(gtk::Align::Start);
    f.set_activate_on_single_click(false);
    f
}

fn wrapped(text: &str, class: &str) -> gtk::Label {
    let l = label(text, class);
    l.set_wrap(true);
    l.set_max_width_chars(80);
    l
}

impl Store {
    // ------------------------------------------------------------------ state
    fn is_present(&self, i: usize) -> bool {
        matches!(self.state.borrow().get(i), Some(St::Present) | Some(St::Working("Removing…")))
    }

    fn say(&self, r: Result<(), String>, ok: &str) {
        ui::report(&self.toast, r.map(|_| String::new()), ok);
    }

    fn progress(&self, text: &str) {
        self.toast.remove_css_class("set-bad");
        self.toast.remove_css_class("set-ok");
        self.toast.set_text(text);
    }

    fn paint(&self, i: usize) {
        let st = self.state.borrow()[i];
        let a = &APPS[i];
        for p in self.pills.borrow()[i].iter() {
            match st {
                St::Unknown => {
                    p.get.set_label("…");
                    p.get.set_sensitive(false);
                    p.rm.set_visible(false);
                }
                St::Absent => {
                    p.get.set_label("Get");
                    p.get.set_sensitive(true);
                    p.rm.set_visible(false);
                }
                St::Present => {
                    if can_open(a) {
                        p.get.set_label("Open");
                        p.get.set_sensitive(true);
                    } else {
                        p.get.set_label("Installed");
                        p.get.set_sensitive(false);
                    }
                    p.rm.set_visible(true);
                }
                St::Working(t) => {
                    p.get.set_label(t);
                    p.get.set_sensitive(false);
                    p.rm.set_visible(false);
                }
            }
        }
        for f in self.filters.borrow().iter() {
            f.invalidate_filter();
        }
    }

    fn paint_all(&self) {
        for i in 0..APPS.len() {
            self.paint(i);
        }
    }

    /// Install (`installing`) or remove one app.
    fn change(self: &Rc<Self>, i: usize, installing: bool) {
        let a = &APPS[i];
        if self.busy.get() {
            self.say(Err("Another install or removal is still running".into()), "");
            return;
        }
        let working = if installing { "Installing…" } else { "Removing…" };
        match a.src {
            Src::Apt(pkgs) => {
                let mut argv: Vec<String> = vec!["env".into(), "DEBIAN_FRONTEND=noninteractive".into(), "sh".into(), "-c".into()];
                argv.push(if installing { "apt-get update -qq && apt-get install -y --no-install-recommends \"$@\"" } else { "apt-get remove -y \"$@\"" }.into());
                argv.push("sh".into());
                argv.extend(pkgs.iter().map(|p| p.to_string()));
                let why = format!("{} {} needs your password.", if installing { "Installing" } else { "Removing" }, a.name);
                let me = self.clone();
                self.ctx.with_admin(&why, move |pw| {
                    me.begin(i, working);
                    let me2 = me.clone();
                    bg(
                        move || {
                            let v: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
                            auth::sudo_run(&pw, &v)
                        },
                        move |r| me2.finished(i, installing, r.map(|_| ())),
                    );
                });
            }
            Src::Flatpak(id) => {
                if self.probe.borrow().flatpak.is_none() {
                    self.say(Err("Flatpak is not installed on this system".into()), "");
                    return;
                }
                self.begin(i, working);
                let me = self.clone();
                bg(move || if installing { compat::flatpak_install(id) } else { compat::flatpak_remove(id) }, move |r| me.finished(i, installing, r.map(|_| ())));
            }
        }
    }

    fn begin(&self, i: usize, working: &'static str) {
        self.busy.set(true);
        self.state.borrow_mut()[i] = St::Working(working);
        self.progress(&format!("{} {}… this needs the network and can take a few minutes.", if working == "Installing…" { "Installing" } else { "Removing" }, APPS[i].name));
        self.paint(i);
    }

    fn finished(&self, i: usize, installing: bool, r: Result<(), String>) {
        self.busy.set(false);
        let a = &APPS[i];
        match r {
            Ok(()) => {
                self.state.borrow_mut()[i] = if installing { St::Present } else { St::Absent };
                self.say(Ok(()), &format!("{} {}.", a.name, if installing { "is installed" } else { "was removed" }));
            }
            Err(e) => {
                self.state.borrow_mut()[i] = if installing { St::Absent } else { St::Present };
                self.say(Err(format!("Could not {} {}: {}", if installing { "install" } else { "remove" }, a.name, compat::tail(&e, 300))), "");
            }
        }
        self.paint(i);
    }

    fn open(&self, i: usize) {
        let a = &APPS[i];
        let mut c = match a.src {
            Src::Flatpak(id) => {
                let mut c = Command::new("flatpak");
                c.args(["run", id]);
                c
            }
            Src::Apt(_) => Command::new(a.run),
        };
        c.env("APPIMAGE_EXTRACT_AND_RUN", "1");
        match compat::spawn_detached(c) {
            Ok(()) => self.say(Ok(()), &format!("Opening {}…", a.name)),
            Err(e) => self.say(Err(e), ""),
        }
    }

    /// What is installed (dpkg and Flatpak) and what the system offers (Wine, Flatpak, Waydroid), read off the interface thread.
    fn recheck(self: &Rc<Self>) {
        let me = self.clone();
        bg(
            || (installed_packages(), compat::flatpak_installed(), compat::probe()),
            move |(pk, fp, pr)| {
                for (i, a) in APPS.iter().enumerate() {
                    let on = match a.src {
                        Src::Apt(pkgs) => pkgs.iter().all(|p| pk.iter().any(|h| h == p)),
                        Src::Flatpak(id) => fp.iter().any(|h| h == id),
                    };
                    let mut st = me.state.borrow_mut();
                    if !matches!(st[i], St::Working(_)) {
                        st[i] = if on { St::Present } else { St::Absent };
                    }
                }
                me.paint_all();
                me.android_ready.set(pr.waydroid_ready);
                *me.probe.borrow_mut() = pr.clone();
                me.probed.set(true);
                for w in me.watchers.borrow().iter() {
                    w(&pr);
                }
            },
        );
    }

    fn watch_probe(&self, f: impl Fn(&Probe) + 'static) {
        if self.probed.get() {
            f(&self.probe.borrow());
        }
        self.watchers.borrow_mut().push(Box::new(f));
    }

    // ------------------------------------------------------------------ pieces
    /// One app: icon, name, a line of text and the blue Get / Open button (with a small Remove link when it is installed).
    fn tile(self: &Rc<Self>, i: usize, hint: &str) -> gtk::Widget {
        let a = &APPS[i];
        let row = gtk::Box::new(gtk::Orientation::Horizontal, px(12));
        row.add_css_class("app-tile");
        row.append(&app_icon(a, px(54)));
        let col = gtk::Box::new(gtk::Orientation::Vertical, px(2));
        col.set_hexpand(true);
        col.set_valign(gtk::Align::Center);
        let n = label(a.name, "app-name");
        n.set_ellipsize(gtk::pango::EllipsizeMode::End);
        col.append(&n);
        let s = label(if hint.is_empty() { a.desc } else { hint }, "app-sub");
        s.set_wrap(true);
        s.set_lines(2);
        s.set_ellipsize(gtk::pango::EllipsizeMode::End);
        s.set_max_width_chars(30);
        col.append(&s);
        row.append(&col);
        let act = gtk::Box::new(gtk::Orientation::Vertical, px(2));
        act.set_valign(gtk::Align::Center);
        let get = gtk::Button::with_label("…");
        get.add_css_class("get-pill");
        get.set_sensitive(false);
        let rm = gtk::Button::with_label("Remove");
        rm.add_css_class("rm-link");
        rm.set_visible(false);
        act.append(&get);
        act.append(&rm);
        row.append(&act);
        {
            let me = self.clone();
            get.connect_clicked(move |_| {
                let st = me.state.borrow()[i];
                match st {
                    St::Absent => me.change(i, true),
                    St::Present => me.open(i),
                    _ => {}
                }
            });
            let me = self.clone();
            rm.connect_clicked(move |_| me.change(i, false));
        }
        self.pills.borrow_mut()[i].push(Pill { get, rm });
        self.paint(i);
        row.upcast()
    }

    fn tiles(self: &Rc<Self>, items: &[(usize, String)]) -> gtk::FlowBox {
        let f = flow_box(3);
        for (i, hint) in items {
            f.append(&self.tile(*i, hint));
        }
        f
    }

    fn tiles_of(self: &Rc<Self>, idxs: &[usize]) -> gtk::FlowBox {
        let items: Vec<(usize, String)> = idxs.iter().map(|i| (*i, String::new())).collect();
        self.tiles(&items)
    }

    /// Every app as a tile, filtered by `keep` (the search page and the Installed page).
    fn filtered(self: &Rc<Self>, keep: impl Fn(&Store, usize) -> bool + 'static) -> gtk::FlowBox {
        let f = self.tiles_of(&(0..APPS.len()).collect::<Vec<_>>());
        let me = self.clone();
        f.set_filter_func(move |c| keep(&*me, c.index().max(0) as usize));
        self.filters.borrow_mut().push(f.clone());
        f
    }

    fn hero(self: &Rc<Self>, key: &'static str, class: &str, logo: &str, tile: &str, title: &str, sub: &str) -> gtk::Button {
        let b = gtk::Button::new();
        b.add_css_class("hero");
        b.add_css_class(class);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, px(16));
        row.append(&logo_tile(logo, "", px(64), tile));
        let col = gtk::Box::new(gtk::Orientation::Vertical, px(4));
        col.set_valign(gtk::Align::Center);
        col.set_hexpand(true);
        col.append(&label(title, "hero-title"));
        let s = wrapped(sub, "hero-sub");
        s.set_max_width_chars(34);
        col.append(&s);
        row.append(&col);
        b.set_child(Some(&row));
        let me = self.clone();
        b.connect_clicked(move |_| me.go(key));
        b
    }

    fn header(&self, logo: &str, tile: &str, title: &str, sub: &str) -> (gtk::Box, gtk::Label) {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, px(18));
        row.append(&logo_tile(logo, "", px(84), tile));
        let col = gtk::Box::new(gtk::Orientation::Vertical, px(4));
        col.set_valign(gtk::Align::Center);
        col.append(&label(title, "page-title"));
        let s = wrapped(sub, "page-sub");
        s.set_max_width_chars(64);
        col.append(&s);
        let st = label("Checking…", "page-sub");
        col.append(&st);
        row.append(&col);
        (row, st)
    }

    // ------------------------------------------------------------------ pages
    fn page_discover(self: &Rc<Self>) -> gtk::Box {
        let b = page_col();
        b.append(&label("Discover", "page-title"));
        b.append(&wrapped("Apps for Linux, Windows and Android, all in one place.", "page-sub"));
        let heroes = flow_box(2);
        heroes.append(&self.hero("linux", "h-linux", "linux", "tile-linux", "Linux apps", "Thousands of free apps from Debian, Flathub and AppImage files."));
        heroes.append(&self.hero("windows", "h-windows", "windows", "tile-windows", "Windows apps", "Run many .exe programs with Wine, plus Bottles, Lutris and Steam."));
        heroes.append(&self.hero("android", "h-android", "android", "tile-android", "Android apps", "Run Android apps in a window with Waydroid."));
        heroes.append(&self.hero("mac", "h-mac", "mac", "tile-mac", "Mac apps", "They cannot run here. See what to use instead."));
        b.append(&heroes);
        b.append(&label("Popular apps", "page-head"));
        let top: Vec<usize> = APPS.iter().enumerate().filter(|(_, a)| a.top).map(|(i, _)| i).collect();
        b.append(&self.tiles_of(&top));
        b.append(&label("Make it yours", "page-head"));
        let items: Vec<usize> = APPS.iter().enumerate().filter(|(_, a)| a.cat == "Appearance").map(|(i, _)| i).collect();
        b.append(&self.tiles_of(&items));
        if is_live() {
            b.append(&ui::note("This is the live session: apps you install here use memory and disappear when the computer is shut down. Install AVYX OS to keep them."));
        }
        b
    }

    fn page_cat(self: &Rc<Self>, cat: &str) -> gtk::Box {
        let b = page_col();
        b.append(&label(cat, "page-title"));
        if cat == "Desktops" {
            b.append(&wrapped("Install another desktop next to this one. When it is installed, sign out, press the gear on the sign-in screen and choose it. In a terminal the same thing is: sudo apt update && sudo tasksel", "page-sub"));
        }
        let idxs: Vec<usize> = APPS.iter().enumerate().filter(|(_, a)| a.cat == cat).map(|(i, _)| i).collect();
        b.append(&self.tiles_of(&idxs));
        b
    }

    fn page_search(self: &Rc<Self>) -> gtk::Box {
        let b = page_col();
        b.append(&label("Search results", "page-title"));
        b.append(&self.filtered(|s, i| {
            let q = s.query.borrow().to_lowercase();
            let a = &APPS[i];
            q.is_empty() || format!("{} {} {}", a.name, a.cat, a.desc).to_lowercase().contains(q.as_str())
        }));
        b
    }

    fn page_installed(self: &Rc<Self>) -> gtk::Box {
        let b = page_col();
        b.append(&label("Installed", "page-title"));
        b.append(&wrapped("The apps of this Store that are on your computer. Programs that came with AVYX OS and are not in the Store are not listed here.", "page-sub"));
        b.append(&self.filtered(|s, i| s.is_present(i)));
        b
    }

    fn page_linux(self: &Rc<Self>) -> gtk::Box {
        let b = page_col();
        let (head, st) = self.header("linux", "tile-linux", "Linux apps", "Free apps from the Debian archive (the categories on the left), from Flathub, and AppImage files. Flathub apps install for your account only and run in a sandbox.");
        b.append(&head);
        self.watch_probe(move |p| match (&p.flatpak, p.flathub_file) {
            (Some(v), true) => st.set_text(&format!("{v} with Flathub is ready")),
            (Some(v), false) => st.set_text(&format!("{v} is installed, but the Flathub file is missing")),
            (None, _) => st.set_text("Flatpak is not installed"),
        });
        b.append(&label("Featured from Flathub", "page-head"));
        let idxs: Vec<usize> = APPS.iter().enumerate().filter(|(_, a)| a.tags.contains(&"linux")).map(|(i, _)| i).collect();
        b.append(&self.tiles_of(&idxs));

        b.append(&label("More ways to get Linux apps", "page-head"));
        let card = ui::card();
        // by application ID
        let entry = gtk::Entry::new();
        entry.add_css_class("field");
        entry.set_placeholder_text(Some("App ID, e.g. org.videolan.VLC"));
        entry.set_width_chars(26);
        let inst = button("Install", "");
        {
            let me = self.clone();
            let e2 = entry.clone();
            inst.connect_clicked(move |btn| {
                if me.busy.get() {
                    me.say(Err("Another install is still running".into()), "");
                    return;
                }
                let id = e2.text().trim().to_string();
                if !compat::valid_app_id(&id) {
                    me.say(Err("Type the application ID from its Flathub page, for example org.videolan.VLC".into()), "");
                    return;
                }
                me.busy.set(true);
                btn.set_sensitive(false);
                me.progress(&format!("Installing {id} from Flathub… this needs the network and can take several minutes."));
                let (me2, b2, id2) = (me.clone(), btn.clone(), id.clone());
                bg(move || compat::flatpak_install(&id), move |r| {
                    me2.busy.set(false);
                    b2.set_sensitive(true);
                    me2.say(r.map(|_| ()), &format!("{id2} is installed. It appears in the app list."));
                });
            });
        }
        let ctl = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
        ctl.append(&entry);
        ctl.append(&inst);
        card.append(&ui::row("Install by app ID", "Every Flathub page shows the app ID of its program.", Some(ctl.upcast_ref())));
        let browse = button("Browse Flathub", "");
        browse.connect_clicked(|_| {
            avyx_core::config::spawn(&["xdg-open", "https://flathub.org/apps"]);
        });
        card.append(&ui::row("Find more on Flathub", "Opens flathub.org in the web browser; copy the app ID from the program's page into the box above.", Some(browse.upcast_ref())));
        let ai = button("Run an AppImage…", "");
        {
            let me = self.clone();
            ai.connect_clicked(move |_| {
                let me2 = me.clone();
                compat::choose(&me.win, "Choose an AppImage", "AppImage files", &["appimage"], move |p| match compat::run_appimage(&p) {
                    Ok(()) => me2.say(Ok(()), "Started. Large AppImages unpack first, which takes a moment."),
                    Err(e) => me2.say(Err(e), ""),
                });
            });
        }
        card.append(&ui::row("AppImage files", "Runs a downloaded .AppImage file directly; it is made executable first. It is not sandboxed, so only run files from authors you trust.", Some(ai.upcast_ref())));
        b.append(&card);
        b
    }

    fn page_windows(self: &Rc<Self>) -> gtk::Box {
        let b = page_col();
        let (head, st) = self.header("windows", "tile-windows", "Windows apps", "Many Windows programs (.exe and .msi, 64-bit and 32-bit) run through Wine. They are not the same as native programs: some will not work, especially ones that need anti-cheat or special drivers.");
        b.append(&head);
        let open = button("Open a Windows program…", "primary");
        open.set_sensitive(false);
        open.set_halign(gtk::Align::Start);
        {
            let me = self.clone();
            open.connect_clicked(move |_| {
                let me2 = me.clone();
                compat::choose(&me.win, "Choose a Windows program or installer", "Windows programs", &["exe", "msi", "bat"], move |p| {
                    let mut c = Command::new("wine");
                    c.args(["start", "/unix"]).arg(&p).env("WINEDEBUG", "-all");
                    if let Some(d) = p.parent() {
                        c.current_dir(d);
                    }
                    match compat::spawn_detached(c) {
                        Ok(()) => me2.say(Ok(()), "Started in Wine. The first start sets up a Windows folder and can take a minute; if nothing appears, the program may not work with Wine."),
                        Err(e) => me2.say(Err(e), ""),
                    }
                });
            });
        }
        b.append(&open);
        self.watch_probe(move |p| match &p.wine {
            Some(v) => {
                st.set_text(&format!("{v} is installed"));
                open.set_sensitive(true);
            }
            None => st.set_text("Wine is not installed"),
        });
        b.append(&label("Helpers for Windows programs and games", "page-head"));
        let idxs: Vec<usize> = APPS.iter().enumerate().filter(|(_, a)| a.tags.contains(&"windows")).map(|(i, _)| i).collect();
        b.append(&self.tiles_of(&idxs));
        b.append(&ui::note("The first start of a Windows program creates a Windows folder in your home and may download components once. AVYX OS does not check programs you download, so install only from sources you trust."));
        b
    }

    fn page_android(self: &Rc<Self>) -> gtk::Box {
        let b = page_col();
        let (head, st) = self.header("android", "tile-android", "Android apps", "Android runs in a container (Waydroid) and its apps open in their own windows. It needs a real graphics chip, a kernel with Android support and about 3 GB of free memory. Experimental.");
        b.append(&head);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        let main = button("…", "primary");
        main.set_sensitive(false);
        let apk = button("Install an APK…", "");
        apk.set_sensitive(false);
        row.append(&main);
        row.append(&apk);
        b.append(&row);
        {
            let me = self.clone();
            main.connect_clicked(move |btn| {
                if me.busy.get() {
                    me.say(Err("Another task is still running".into()), "");
                    return;
                }
                let setup = !me.android_ready.get();
                let why = if setup { "Setting up Android needs your password." } else { "Starting Android needs your password." };
                let (me2, b2) = (me.clone(), btn.clone());
                me.ctx.with_admin(why, move |pw| {
                    me2.busy.set(true);
                    b2.set_sensitive(false);
                    me2.progress(if setup { "Setting up Android… it downloads about 1 GB and can take a long time." } else { "Starting Android…" });
                    let (me3, b3) = (me2.clone(), b2.clone());
                    bg(
                        move || {
                            if setup {
                                auth::sudo_run(&pw, &["waydroid", "init"])
                            } else {
                                // Android's binder driver is a module on Debian kernels; load it (its options are in
                                // /etc/modprobe.d/avyx-waydroid.conf), then start the container service
                                let _ = auth::sudo_run(&pw, &["modprobe", "binder_linux"]);
                                auth::sudo_run(&pw, &["systemctl", "start", "waydroid-container"])
                            }
                        },
                        move |r| {
                            me3.busy.set(false);
                            b3.set_sensitive(true);
                            match r {
                                Ok(_) if setup => {
                                    me3.android_ready.set(true);
                                    b3.set_label("Start Android");
                                    me3.say(Ok(()), "Android is set up. Press Start Android.");
                                }
                                Ok(_) => {
                                    // the session runs as this user; the window opens a few seconds after it has started
                                    let mut c = Command::new("waydroid");
                                    c.args(["session", "start"]);
                                    match compat::spawn_detached(c) {
                                        Ok(()) => {
                                            me3.say(Ok(()), "Android is starting; its window opens in a few seconds.");
                                            let me4 = me3.clone();
                                            let _ = glib::timeout_add_seconds_local_once(6, move || {
                                                let mut c = Command::new("waydroid");
                                                c.args(["show-full-ui"]);
                                                if let Err(e) = compat::spawn_detached(c) {
                                                    me4.say(Err(e), "");
                                                }
                                            });
                                        }
                                        Err(e) => me3.say(Err(e), ""),
                                    }
                                }
                                Err(e) => me3.say(Err(format!("{}: {}", if setup { "Android set-up failed" } else { "Android did not start" }, compat::tail(&e, 260))), ""),
                            }
                        },
                    );
                });
            });
            let me = self.clone();
            apk.connect_clicked(move |_| {
                let me2 = me.clone();
                compat::choose(&me.win, "Choose an Android app (APK)", "Android apps", &["apk"], move |p| {
                    if me2.busy.get() {
                        me2.say(Err("Another task is still running".into()), "");
                        return;
                    }
                    me2.busy.set(true);
                    me2.progress("Installing the Android app…");
                    let me3 = me2.clone();
                    bg(
                        move || {
                            let o = Command::new("waydroid").args(["app", "install"]).arg(&p).stdin(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
                            if o.status.success() {
                                Ok(())
                            } else {
                                Err(format!("{} (Android must be running: press Start Android first)", compat::tail(&format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)), 220)))
                            }
                        },
                        move |r: Result<(), String>| {
                            me3.busy.set(false);
                            me3.say(r, "The Android app is installed; find it in Android's app list.");
                        },
                    );
                });
            });
        }
        self.watch_probe(move |p| {
            if !p.waydroid {
                st.set_text("Android support is not installed in this image");
                main.set_label("Unavailable");
                main.set_sensitive(false);
            } else if !p.binder {
                st.set_text("This kernel has no Android support");
                main.set_label("Unavailable");
                main.set_sensitive(false);
            } else if p.waydroid_ready {
                st.set_text("Android is set up");
                main.set_label("Start Android");
                main.set_sensitive(true);
                apk.set_sensitive(true);
            } else {
                st.set_text("Android needs to be set up first");
                main.set_label("Set up Android…");
                main.set_sensitive(true);
            }
        });
        b.append(&label("Where Android apps come from", "page-head"));
        let card = ui::card();
        let fd = button("Open f-droid.org", "");
        fd.connect_clicked(|_| {
            avyx_core::config::spawn(&["xdg-open", "https://f-droid.org"]);
        });
        card.append(&ui::row("F-Droid: free and open-source Android apps", "Download the F-Droid app (an .apk file) from its website, then use Install an APK above. Google Play is not included.", Some(fd.upcast_ref())));
        b.append(&card);
        b.append(&ui::note("The Android system (about 1 GB, without Google apps) is downloaded when you set it up. Some apps need Google services and will not work."));
        b
    }

    fn page_mac(self: &Rc<Self>) -> gtk::Box {
        let b = page_col();
        let (head, st) = self.header("mac", "tile-mac", "Mac apps", "Programs written for macOS cannot run on Linux, and AVYX OS does not contain, download or imitate any Apple software. If a program also exists for Windows, Linux, Android or the web, use that version. Otherwise, here is what people use instead.");
        b.append(&head);
        st.set_text("Not possible on this system");
        b.append(&label("Instead of…", "page-head"));
        let items: Vec<(usize, String)> = ALTS.iter().filter_map(|(instead, name)| idx_of(name).map(|i| (i, format!("Instead of {instead}")))).collect();
        b.append(&self.tiles(&items));
        b
    }

    fn build_page(self: &Rc<Self>, key: &str) -> gtk::Box {
        match key {
            "linux" => self.page_linux(),
            "windows" => self.page_windows(),
            "android" => self.page_android(),
            "mac" => self.page_mac(),
            "installed" => self.page_installed(),
            "search" => self.page_search(),
            k if k.starts_with("cat:") => self.page_cat(&k[4..]),
            _ => self.page_discover(),
        }
    }

    fn go(self: &Rc<Self>, key: &str) {
        if self.stack.child_by_name(key).is_none() {
            let page = self.build_page(key);
            self.stack.add_named(&scrolled(&page), Some(key));
        }
        self.stack.set_visible_child_name(key);
        for (k, b) in self.side.borrow().iter() {
            if k == key {
                b.add_css_class("sel");
            } else {
                b.remove_css_class("sel");
            }
        }
        if key != "search" {
            *self.current.borrow_mut() = key.to_string();
        }
    }
}

pub fn main() -> glib::ExitCode {
    run("org.avyx.store", "AVYX Store", 1020, 700, build)
}

fn side_entry(chip: gtk::Widget, text: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.add_css_class("side");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, px(9));
    row.set_hexpand(true);
    chip.set_valign(gtk::Align::Center);
    row.append(&chip);
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_hexpand(true);
    row.append(&l);
    b.set_child(Some(&row));
    b
}

fn glyph_chip(glyph: &str, tint: &str) -> gtk::Widget {
    let chip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    chip.add_css_class("side-chip");
    chip.add_css_class(tint);
    chip.set_halign(gtk::Align::Center);
    chip.set_hexpand(false);
    let g = icon(glyph, px(14));
    g.set_halign(gtk::Align::Center);
    g.set_hexpand(true);
    chip.append(&g);
    chip.upcast()
}

fn logo_chip(logo: &str, tile: &str) -> gtk::Widget {
    let t = logo_tile(logo, "", px(22), tile);
    t.add_css_class("mini");
    t
}

fn build(win: &gtk::ApplicationWindow) -> gtk::Widget {
    let ctx = Ctx::new(win);
    let store = Rc::new(Store {
        ctx,
        win: win.clone(),
        stack: gtk::Stack::new(),
        toast: label("", "set-hint"),
        state: RefCell::new(vec![St::Unknown; APPS.len()]),
        pills: RefCell::new((0..APPS.len()).map(|_| Vec::new()).collect()),
        filters: RefCell::new(Vec::new()),
        busy: Cell::new(false),
        probed: Cell::new(false),
        probe: RefCell::new(Probe::default()),
        watchers: RefCell::new(Vec::new()),
        side: RefCell::new(Vec::new()),
        current: RefCell::new("discover".to_string()),
        query: RefCell::new(String::new()),
        android_ready: Cell::new(false),
    });
    store.stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    store.stack.set_vexpand(true);
    store.stack.set_hexpand(true);
    store.toast.set_wrap(true);

    // ---- sidebar
    let side = gtk::Box::new(gtk::Orientation::Vertical, px(2));
    let search = gtk::SearchEntry::new();
    search.add_css_class("field");
    search.set_placeholder_text(Some("Search apps"));
    side.append(&search);
    let mut entries: Vec<(String, gtk::Button, Option<&str>)> = Vec::new();
    entries.push(("discover".into(), side_entry(glyph_chip("starred", "chip-blue"), "Discover"), None));
    entries.push(("linux".into(), side_entry(logo_chip("linux", "tile-linux"), "Linux"), Some("PLATFORMS")));
    entries.push(("windows".into(), side_entry(logo_chip("windows", "tile-windows"), "Windows"), None));
    entries.push(("android".into(), side_entry(logo_chip("android", "tile-android"), "Android"), None));
    entries.push(("mac".into(), side_entry(logo_chip("mac", "tile-mac"), "Mac"), None));
    for (i, (key, name, glyph, tint)) in CATS.iter().enumerate() {
        entries.push((format!("cat:{key}"), side_entry(glyph_chip(glyph, tint), name), if i == 0 { Some("CATEGORIES") } else { None }));
    }
    entries.push(("installed".into(), side_entry(glyph_chip("emblem-ok-symbolic", "chip-green"), "Installed"), Some("YOUR APPS")));
    for (key, btn, head) in entries {
        if let Some(h) = head {
            side.append(&label(h, "side-head"));
        } else if key == "discover" {
            btn.set_margin_top(px(8));
        }
        let (s2, k2) = (store.clone(), key.clone());
        btn.connect_clicked(move |_| s2.go(&k2));
        side.append(&btn);
        store.side.borrow_mut().push((key, btn));
    }
    let side_scroll = gtk::ScrolledWindow::new();
    side.set_hexpand(false);
    side_scroll.set_hexpand(false);
    side_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    side_scroll.set_child(Some(&side));
    side_scroll.add_css_class("files-side");
    side_scroll.set_size_request(px(210), -1);

    // ---- content
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&store.stack);
    store.toast.add_css_class("status-bar");
    content.append(&store.toast);
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.append(&side_scroll);
    root.append(&content);

    {
        let s = store.clone();
        search.connect_search_changed(move |e| {
            let q = e.text().to_string();
            *s.query.borrow_mut() = q.clone();
            if q.is_empty() {
                let cur = s.current.borrow().clone();
                s.go(&cur);
            } else {
                s.go("search");
                for f in s.filters.borrow().iter() {
                    f.invalidate_filter();
                }
            }
        });
    }

    let start = args().first().cloned().filter(|a| ["discover", "linux", "windows", "android", "mac", "installed"].contains(&a.as_str())).unwrap_or_else(|| "discover".to_string());
    store.go(&start);
    store.recheck();

    // actions of the menu bar at the top of the screen (the shell calls them over D-Bus)
    {
        let s = store.clone();
        crate::add_action(win, "refresh", move || s.recheck());
        let se = search.clone();
        crate::add_action(win, "find", move || {
            se.grab_focus();
        });
        let (s, se) = (store.clone(), search.clone());
        crate::add_action(win, "show-all", move || {
            se.set_text("");
            s.go("discover");
        });
        crate::add_action(win, "flathub", || {
            avyx_core::config::spawn(&["xdg-open", "https://flathub.org"]);
        });
    }
    root.upcast()
}
