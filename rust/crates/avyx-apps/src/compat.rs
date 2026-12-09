//! Programs from other systems, shown at the top of the AVYX Store:
//!   Windows programs  — Wine (Debian archive)
//!   Linux programs    — Flatpak with the Flathub remote, and AppImage files
//!   Android apps      — Waydroid (an Android container; needs kernel support and a real graphics chip)
//!   Mac programs      — not possible: macOS programs cannot run on Linux, so the Store says so and offers nothing.
//! The status next to each row is read from the system when the Store opens; a button is only enabled when what it
//! needs is present. Nothing here downloads or starts anything until the user presses a button.
use crate::settings::{ui, Ctx};
use crate::button;
use avyx_core::auth;
use avyx_core::config::px;
use avyx_ui::widgets::bg;
use gtk::prelude::*;
use gtk::{gio, glib};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;

const FLATHUB_FILE: &str = "/etc/flatpak/remotes.d/flathub.flatpakrepo";

/// What is installed and what the kernel offers, read once off the interface thread.
#[derive(Default, Clone)]
struct Probe {
    wine: Option<String>,
    flatpak: Option<String>,
    flathub_file: bool,
    waydroid: bool,
    waydroid_ready: bool,
    binder: bool,
}

fn first_line(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if !o.status.success() {
        return None;
    }
    String::from_utf8_lossy(&o.stdout).lines().next().map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
}

fn probe() -> Probe {
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let kernel = kernel.trim();
    // Android's binder: built into the kernel (binderfs is listed in /proc/filesystems) or a loadable module
    let binder = std::fs::read_to_string("/proc/filesystems").map(|t| t.lines().any(|l| l.contains("binder"))).unwrap_or(false)
        || Path::new("/sys/module/binder_linux").exists()
        || std::fs::read_dir(format!("/lib/modules/{kernel}/kernel/drivers/android")).map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("binder"))).unwrap_or(false);
    Probe {
        wine: first_line("wine", &["--version"]),
        flatpak: first_line("flatpak", &["--version"]),
        flathub_file: Path::new(FLATHUB_FILE).is_file(),
        waydroid: Path::new("/usr/bin/waydroid").is_file(),
        waydroid_ready: Path::new("/var/lib/waydroid/waydroid.cfg").is_file(),
        binder,
    }
}

fn tail(s: &str, n: usize) -> String {
    let v: Vec<char> = s.trim().chars().collect();
    let start = v.len().saturating_sub(n);
    v[start..].iter().collect()
}

/// Starts a program and does not wait for it; a thread reaps it when it ends.
fn spawn_detached(mut cmd: Command) -> Result<(), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("could not start it: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// A file chooser for one kind of file (by suffix, any capitalisation) with an "All files" fallback.
fn choose(win: &gtk::ApplicationWindow, title: &str, kind: &str, suffixes: &[&str], done: impl Fn(PathBuf) + 'static) {
    let dlg = gtk::FileDialog::new();
    dlg.set_title(title);
    let f = gtk::FileFilter::new();
    f.set_name(Some(kind));
    for s in suffixes {
        f.add_suffix(s);
    }
    let all = gtk::FileFilter::new();
    all.set_name(Some("All files"));
    all.add_pattern("*");
    let fl = gio::ListStore::new::<gtk::FileFilter>();
    fl.append(&f);
    fl.append(&all);
    dlg.set_filters(Some(&fl));
    dlg.open(Some(win), gio::Cancellable::NONE, move |r| {
        if let Some(p) = r.ok().and_then(|f| f.path()) {
            done(p);
        }
    });
}

/// A Flathub application ID such as `org.videolan.VLC`: reverse-DNS, no spaces, nothing that could be read as an option.
fn valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id.contains('.')
        && !id.starts_with(['-', '.'])
        && !id.ends_with('.')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

fn flatpak_install(id: &str) -> Result<String, String> {
    // the Flathub repository file ships with the system, so adding the remote for this user needs no network
    let add = Command::new("flatpak")
        .args(["remote-add", "--user", "--if-not-exists", "flathub", FLATHUB_FILE])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("flatpak is not available: {e}"))?;
    if !add.status.success() {
        return Err(format!("Could not add Flathub: {}", tail(&String::from_utf8_lossy(&add.stderr), 240)));
    }
    let o = Command::new("flatpak")
        .args(["install", "--user", "-y", "--noninteractive", "flathub", id])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("flatpak is not available: {e}"))?;
    if o.status.success() {
        Ok(String::new())
    } else {
        Err(format!("Could not install {id}: {}", tail(&String::from_utf8_lossy(&o.stderr), 260)))
    }
}

fn run_appimage(p: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut perm = std::fs::metadata(p).map_err(|e| e.to_string())?.permissions();
    perm.set_mode(perm.mode() | 0o100);
    std::fs::set_permissions(p, perm).map_err(|e| format!("could not make it runnable: {e}"))?;
    let mut c = Command::new(p);
    // extract-and-run needs no FUSE, so it works on every AppImage runtime
    c.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    if let Some(d) = p.parent() {
        c.current_dir(d);
    }
    spawn_detached(c)
}

fn controls(status: &gtk::Label, widgets: &[&gtk::Widget]) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
    b.set_valign(gtk::Align::Center);
    status.set_xalign(1.0);
    status.set_max_width_chars(30);
    status.set_wrap(true);
    b.append(status);
    for w in widgets {
        b.append(*w);
    }
    b.upcast()
}

/// The section: a heading, a short honest note, one row per system and a line that reports what a button did.
pub fn section(ctx: &Rc<Ctx>) -> gtk::Box {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, px(8));
    outer.append(&ui::head("Programs from other systems"));
    outer.append(&ui::note("Windows, Linux and Android programs run through compatibility layers. They are not the same as native programs: some will not work. AVYX OS does not check programs you download, so install only from sources you trust."));
    let result = ui::status("", "set-hint");
    result.set_xalign(0.0);
    let busy: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let card = ui::card();

    // ---- Windows (Wine)
    let wine_st = ui::status("Checking…", "set-hint");
    let wine_btn = button("Open a Windows program…", "");
    wine_btn.set_sensitive(false);
    {
        let (ctx2, result2) = (ctx.clone(), result.clone());
        wine_btn.connect_clicked(move |_| {
            let result3 = result2.clone();
            choose(&ctx2.win, "Choose a Windows program or installer", "Windows programs", &["exe", "msi", "bat"], move |p| {
                let mut c = Command::new("wine");
                c.args(["start", "/unix"]).arg(&p).env("WINEDEBUG", "-all");
                if let Some(d) = p.parent() {
                    c.current_dir(d);
                }
                match spawn_detached(c) {
                    Ok(()) => ui::report(&result3, Ok(String::new()), "Started in Wine. The first start sets up a Windows folder and can take a minute; if nothing appears, the program may not work with Wine."),
                    Err(e) => ui::report(&result3, Err(e), ""),
                }
            });
        });
    }
    card.append(&ui::row(
        "Windows programs (Wine)",
        "Runs many .exe and .msi programs, 64-bit and 32-bit. Programs that need newer graphics features, anti-cheat or special drivers often do not work. The first start creates a Windows folder in your home and may download components once.",
        Some(&controls(&wine_st, &[wine_btn.upcast_ref()])),
    ));

    // ---- Linux: Flathub
    let fp_st = ui::status("Checking…", "set-hint");
    let fp_entry = gtk::Entry::new();
    fp_entry.add_css_class("field");
    fp_entry.set_placeholder_text(Some("App ID, e.g. org.videolan.VLC"));
    fp_entry.set_width_chars(24);
    fp_entry.set_sensitive(false);
    let fp_btn = button("Install", "");
    fp_btn.set_sensitive(false);
    {
        let (result2, busy2, entry2, btn2) = (result.clone(), busy.clone(), fp_entry.clone(), fp_btn.clone());
        fp_btn.connect_clicked(move |_| {
            if busy2.get() {
                ui::report(&result2, Err("Another install is still running".into()), "");
                return;
            }
            let id = entry2.text().trim().to_string();
            if !valid_app_id(&id) {
                ui::report(&result2, Err("Type the application ID from its Flathub page, for example org.videolan.VLC".into()), "");
                return;
            }
            busy2.set(true);
            btn2.set_sensitive(false);
            result2.remove_css_class("set-bad");
            result2.remove_css_class("set-ok");
            result2.set_text(&format!("Installing {id} from Flathub… this needs the network and can take several minutes."));
            let (result3, busy3, btn3, id2) = (result2.clone(), busy2.clone(), btn2.clone(), id.clone());
            bg(move || flatpak_install(&id), move |r| {
                busy3.set(false);
                btn3.set_sensitive(true);
                ui::report(&result3, r, &format!("{id2} is installed. It appears in the launcher."));
            });
        });
    }
    card.append(&ui::row(
        "Linux programs (Flatpak, Flathub)",
        "Thousands of Linux programs that are not in the Debian archive. They run in a sandbox and install for your account only.",
        Some(&controls(&fp_st, &[fp_entry.upcast_ref(), fp_btn.upcast_ref()])),
    ));
    let browse = button("Browse Flathub", "");
    {
        let result2 = result.clone();
        browse.connect_clicked(move |_| {
            let mut c = Command::new("xdg-open");
            c.arg("https://flathub.org/apps");
            if let Err(e) = spawn_detached(c) {
                ui::report(&result2, Err(e), "");
            }
        });
    }
    card.append(&ui::row("Find a Flathub program", "Opens flathub.org in the web browser; copy the application ID from the program's page into the box above.", Some(browse.upcast_ref())));

    // ---- Linux: AppImage
    let ai_btn = button("Run an AppImage…", "");
    {
        let (ctx2, result2) = (ctx.clone(), result.clone());
        ai_btn.connect_clicked(move |_| {
            let result3 = result2.clone();
            choose(&ctx2.win, "Choose an AppImage", "AppImage files", &["appimage"], move |p| match run_appimage(&p) {
                Ok(()) => ui::report(&result3, Ok(String::new()), "Started. Large AppImages unpack first, which takes a moment."),
                Err(e) => ui::report(&result3, Err(e), ""),
            });
        });
    }
    card.append(&ui::row("Linux programs (AppImage)", "Runs a downloaded .AppImage file directly; it is made executable first. It is not sandboxed, so only run files from authors you trust.", Some(ai_btn.upcast_ref())));

    // ---- Android (Waydroid)
    let an_st = ui::status("Checking…", "set-hint");
    let an_btn = button("…", "");
    an_btn.set_sensitive(false);
    let ready: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    {
        let (ctx2, result2, busy2, ready2, btn2) = (ctx.clone(), result.clone(), busy.clone(), ready.clone(), an_btn.clone());
        an_btn.connect_clicked(move |_| {
            if busy2.get() {
                ui::report(&result2, Err("Another task is still running".into()), "");
                return;
            }
            let setup = !ready2.get();
            let why = if setup { "Setting up Android needs your password." } else { "Starting Android needs your password." };
            let (result3, busy3, btn3, ready3) = (result2.clone(), busy2.clone(), btn2.clone(), ready2.clone());
            ctx2.with_admin(why, move |pw| {
                busy3.set(true);
                btn3.set_sensitive(false);
                result3.remove_css_class("set-bad");
                result3.remove_css_class("set-ok");
                result3.set_text(if setup { "Setting up Android… it downloads about 1 GB and can take a long time." } else { "Starting Android…" });
                let (result4, busy4, btn4, ready4) = (result3.clone(), busy3.clone(), btn3.clone(), ready3.clone());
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
                        busy4.set(false);
                        btn4.set_sensitive(true);
                        match r {
                            Ok(_) if setup => {
                                ready4.set(true);
                                btn4.set_label("Start Android");
                                ui::report(&result4, Ok(String::new()), "Android is set up. Press Start Android.");
                            }
                            Ok(_) => {
                                // the session runs as this user; the window opens a few seconds after it has started
                                let mut c = Command::new("waydroid");
                                c.args(["session", "start"]);
                                match spawn_detached(c) {
                                    Ok(()) => {
                                        let result5 = result4.clone();
                                        ui::report(&result4, Ok(String::new()), "Android is starting; its window opens in a few seconds.");
                                        let _ = glib::timeout_add_seconds_local_once(6, move || {
                                            let mut c = Command::new("waydroid");
                                            c.args(["show-full-ui"]);
                                            if let Err(e) = spawn_detached(c) {
                                                ui::report(&result5, Err(e), "");
                                            }
                                        });
                                    }
                                    Err(e) => ui::report(&result4, Err(e), ""),
                                }
                            }
                            Err(e) => ui::report(&result4, Err(format!("{}: {}", if setup { "Android set-up failed" } else { "Android did not start" }, tail(&e, 260))), ""),
                        }
                    },
                );
            });
        });
    }
    card.append(&ui::row(
        "Android apps (Waydroid)",
        "Runs Android in a container. It needs a real graphics chip, a kernel with Android support and about 3 GB of free memory. The Android system (about 1 GB, no Google apps) is downloaded when you set it up. Experimental.",
        Some(&controls(&an_st, &[an_btn.upcast_ref()])),
    ));
    let apk_btn = button("Install an APK…", "");
    apk_btn.set_sensitive(false);
    {
        let (ctx2, result2, busy2) = (ctx.clone(), result.clone(), busy.clone());
        apk_btn.connect_clicked(move |_| {
            let (result3, busy3) = (result2.clone(), busy2.clone());
            choose(&ctx2.win, "Choose an Android app (APK)", "Android apps", &["apk"], move |p| {
                if busy3.get() {
                    ui::report(&result3, Err("Another task is still running".into()), "");
                    return;
                }
                busy3.set(true);
                result3.remove_css_class("set-bad");
                result3.remove_css_class("set-ok");
                result3.set_text("Installing the Android app…");
                let (result4, busy4) = (result3.clone(), busy3.clone());
                bg(
                    move || {
                        let o = Command::new("waydroid").args(["app", "install"]).arg(&p).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
                        if o.status.success() {
                            Ok(String::new())
                        } else {
                            Err(format!("{} (Android must be running: press Start Android first)", tail(&format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)), 220)))
                        }
                    },
                    move |r: Result<String, String>| {
                        busy4.set(false);
                        ui::report(&result4, r, "The Android app is installed; find it in Android's app list.");
                    },
                );
            });
        });
    }
    card.append(&ui::row("Install an Android app", "Installs an .apk file into Android. Android must be running.", Some(apk_btn.upcast_ref())));

    // ---- Mac programs: honest, no control
    card.append(&ui::row(
        "Mac programs (not supported)",
        "macOS programs cannot run on Linux, and AVYX OS does not include, download or imitate Apple software. Use the web, Linux, Windows or Android version of the program instead.",
        None,
    ));

    outer.append(&card);
    outer.append(&result);

    // fill in the status of each row from the system
    {
        let (wine_st, wine_btn, fp_st, fp_entry, fp_btn, an_st, an_btn, apk_btn, ready) = (wine_st, wine_btn, fp_st, fp_entry, fp_btn, an_st, an_btn, apk_btn, ready);
        bg(probe, move |p| {
            match &p.wine {
                Some(v) => {
                    wine_st.set_text(&format!("{v}, installed"));
                    wine_btn.set_sensitive(true);
                }
                None => wine_st.set_text("Not installed"),
            }
            match &p.flatpak {
                Some(v) if p.flathub_file => {
                    fp_st.set_text(&format!("{v}, Flathub ready"));
                    fp_entry.set_sensitive(true);
                    fp_btn.set_sensitive(true);
                }
                Some(v) => fp_st.set_text(&format!("{v}, but the Flathub file is missing")),
                None => fp_st.set_text("Not installed"),
            }
            if !p.waydroid {
                an_st.set_text("Not installed in this image");
                an_btn.set_label("Unavailable");
            } else if !p.binder {
                an_st.set_text("This kernel has no Android support");
                an_btn.set_label("Unavailable");
            } else if p.waydroid_ready {
                ready.set(true);
                an_st.set_text("Ready");
                an_btn.set_label("Start Android");
                an_btn.set_sensitive(true);
                apk_btn.set_sensitive(true);
            } else {
                an_st.set_text("Needs set-up");
                an_btn.set_label("Set up Android…");
                an_btn.set_sensitive(true);
            }
        });
    }
    outer
}
