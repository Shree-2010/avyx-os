//! Wires the shell together and routes every user action through `invoke()`.
use avyx_core::apps;
use avyx_core::config;
use avyx_ui::catalog::{self, AppEntry};
use avyx_ui::gtk::{self, gio, glib, prelude::*};
use avyx_ui::theme;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::desktop::Desktop;
use crate::widgets::Widgets;
use crate::dock::Dock;
use crate::launcher::Launcher;
use crate::lock::LockScreen;
use crate::notify::Notifications;
use crate::panels::{self, Panels};
use crate::runbox::RunBox;
use crate::pill::Pill;
use crate::toast::Toast;
use crate::topbar::TopBar;
use crate::toplevels::Toplevels;

const CTL_XML: &str = r#"<node><interface name="org.avyx.Shell">
<method name="Invoke"><arg type="s" name="command" direction="in"/></method>
</interface></node>"#;

pub struct Shell {
    app: gtk::Application,
    desktop: Desktop,
    widgets: Widgets,
    topbar: TopBar,
    dock: Dock,
    launcher: Launcher,
    panels: Panels,
    notes: Notifications,
    lock: LockScreen,
    toast: Toast,
    pill: Pill,
    runbox: RunBox,
    wins: Toplevels,
}

thread_local! {
    static SHELL: RefCell<Option<Rc<Shell>>> = const { RefCell::new(None) };
}

fn current() -> Option<Rc<Shell>> {
    SHELL.with(|s| s.borrow().clone())
}

pub fn invoke(cmd: &str) {
    if let Some(s) = current() {
        s.invoke(cmd);
    }
}

pub fn toast(text: &str) {
    if let Some(s) = current() {
        if !s.lock.locked() {
            s.toast.show(text);
        }
    }
}

pub fn is_locked() -> bool {
    current().map(|s| s.lock.locked()).unwrap_or(false)
}

pub fn refresh_status() {
    if let Some(s) = current() {
        s.topbar.w.refresh();
    }
}

/// Start an application: bring its window forward when it is already open, otherwise launch it.
pub fn launch_app(app: &AppEntry, extra: &[String]) {
    let Some(s) = current() else { return };
    if !app.available() {
        s.toast.show(&format!("{} isn't installed in this build yet", app.name));
        return;
    }
    if extra.is_empty() && s.wins.focus_app(&app.wm_ids()) {
        return;
    }
    if !app.launch(extra) {
        s.toast.show(&format!("Could not start {}", app.name));
    }
}

pub fn start(app: &gtk::Application) {
    let (w, _h) = theme::init_screen();
    theme::apply();
    let wins = Toplevels::new();
    // resolution / scale chosen in Settings (sign-in time); on an X11 desktop (Xfce) the display belongs to Xfce
    if !avyx_ui::x11::is_x11() {
        std::thread::spawn(avyx_core::display::apply_saved);
    }
    let desktop = Desktop::new(app);
    let widgets = Widgets::new(app);
    let topbar = TopBar::new(app, w);
    let dock = Dock::new(app, wins.clone());
    let launcher = Launcher::new(app);
    let notes = Notifications::new(app);
    let panels = Panels::new();
    for (name, builder) in [
        ("wifi", panels::wifi as fn(&gtk::Button) -> panels::Panel),
        ("bluetooth", panels::bluetooth),
        ("volume", panels::volume),
        ("brightness", panels::brightness),
        ("battery", panels::battery),
        ("clock", panels::clock),
        ("power", panels::power_menu),
    ] {
        if let Some(b) = topbar.button(name) {
            panels.register(name_static(name), builder(&b));
        }
    }
    if let Some(b) = topbar.button("notifications") {
        panels.register("notifications", panels::notifications(&b, notes.clone()));
    }
    notes.set_dnd(config::settings().lock().unwrap().get_bool("dnd", false));
    let lock = LockScreen::new(app);
    let toast = Toast::new(app);
    let pill = Pill::new(app);
    let runbox = RunBox::new(app);

    let shell = Rc::new(Shell { app: app.clone(), desktop, widgets, topbar, dock, launcher, panels, notes: notes.clone(), lock, toast, pill, runbox, wins: wins.clone() });
    SHELL.with(|s| *s.borrow_mut() = Some(shell.clone()));
    crate::idle::apply();
    // Light or Dark changed (Settings, or Automatic reached 07:00 / 19:00): the wallpaper that goes with it, and redraw the widgets
    let sh = shell.clone();
    avyx_ui::theme::sync_gtk_settings_files();
    avyx_ui::theme::on_appearance_change(move || {
        sh.desktop.reload_wallpaper();
        sh.widgets.apply();
        avyx_ui::theme::sync_gtk_settings_files();
        // the frame of other programs' windows (labwc theme AVYX or AVYX-Dark) follows too
        std::thread::spawn(avyx_core::labwc_conf::apply);
    });

    // keep the top bar's application name, its menus and the bell in step with the windows and notifications
    let sh = shell.clone();
    wins.on_change(move || match sh.wins.active() {
        Some(w) => {
            let id = if w.app_id.is_empty() { "?" } else { w.app_id.as_str() };
            sh.topbar.w.set_active(id, &sh.wins.name_of(&w));
        }
        None => {
            // while a menu of the bar is open the window loses the focus: the bar keeps the application as long as it has
            // a window on the screen
            let cur = sh.topbar.w.current_app();
            let alive = !cur.is_empty() && sh.wins.windows().iter().any(|w| w.app_id == cur && !w.min);
            if !alive {
                sh.topbar.w.set_active("", "Desktop");
            }
        }
    });
    let sh = shell.clone();
    notes.on_change(move || sh.topbar.w.set_notes(sh.notes.history().len(), sh.notes.dnd()));

    export_control_interface(app);
    if should_lock_at_start() {
        let sh = shell.clone();
        glib::idle_add_local_once(move || sh.lock.lock(sh.notes.history().len()));
    }
    // tell the CI / session scripts the shell is up
    glib::timeout_add_local_once(std::time::Duration::from_millis(1500), || {
        let _ = std::fs::create_dir_all("/run/avyx");
        let _ = std::fs::write("/run/avyx/shell-ready", "shell");
        config::spawn(&["avyx-mark", "shell_mapped"]);
    });
}

fn name_static(n: &str) -> &'static str {
    match n {
        "wifi" => "wifi",
        "bluetooth" => "bluetooth",
        "volume" => "volume",
        "brightness" => "brightness",
        "battery" => "battery",
        "clock" => "clock",
        "power" => "power",
        _ => "notifications",
    }
}

/// An installed system that logs in automatically starts on the lock screen, so the password is asked at every boot.
fn should_lock_at_start() -> bool {
    if avyx_ui::x11::is_x11() {
        return false; // (the display manager of Xfce asks for the password)
    }
    if config::is_test() || config::is_live() || !config::is_installed() {
        return false;
    }
    if std::env::var_os("AVYX_NO_LOCK_AT_START").is_some() || !config::settings().lock().unwrap().get_bool("lock_at_start", true) {
        return false;
    }
    std::fs::read_to_string("/etc/systemd/system/getty@tty1.service.d/autologin.conf").map(|t| t.contains("--autologin")).unwrap_or(false)
}

fn export_control_interface(app: &gtk::Application) {
    let Some(conn) = app.dbus_connection() else {
        eprintln!("shell: no session bus connection, avyx-ctl will not work");
        return;
    };
    let Ok(info) = gio::DBusNodeInfo::for_xml(CTL_XML) else { return };
    let Some(iface) = info.lookup_interface("org.avyx.Shell") else { return };
    let r = conn
        .register_object("/org/avyx/ShellCtl", &iface)
        .method_call(|_c, _sender, _path, _iface, method, params, inv| {
            if method == "Invoke" {
                if let Some((cmd,)) = params.get::<(String,)>() {
                    glib::idle_add_local_once(move || invoke(&cmd));
                }
                inv.return_value(None);
            } else {
                inv.return_gerror(glib::Error::new(gio::IOErrorEnum::NotSupported, "unknown method"));
            }
        })
        .build();
    if let Err(e) = r {
        eprintln!("shell: could not export the control interface: {e}");
    }
}

impl Shell {
    pub fn invoke(&self, cmd: &str) {
        if cmd.is_empty() {
            return;
        }
        let (name, arg) = cmd.split_once(':').unwrap_or((cmd, ""));
        if self.lock.locked() && !matches!(name, "lock" | "notify" | "toast") {
            return; // nothing but the password field works while the screen is locked
        }
        if matches!(name, "launcher") {
            self.panels.close();
        }
        match name {
            "launcher" | "spotlight" => {
                self.runbox_hide();
                self.launcher.toggle();
            }
            "run" => {
                self.launcher.hide();
                self.runbox.toggle();
            }
            "open" => {
                if let Some(e) = catalog::find(arg) {
                    launch_app(&e, &[]);
                }
            }
            "quit" => {
                if let Some(e) = catalog::find(arg) {
                    self.wins.close_app(&e.wm_ids());
                }
            }
            "path" => self.open_path(arg),
            "cmd" => {
                if let Ok(argv) = glib::shell_parse_argv(arg) {
                    let v: Vec<String> = argv.iter().map(|s| s.to_string_lossy().into_owned()).collect();
                    config::spawn_vec(&v);
                }
            }
            "settings" => {
                if let Some(e) = apps::by_id("settings").map(AppEntry::builtin) {
                    // a Settings window that is open already shows the page through its action (a second start would
                    // only bring the window forward and ignore the page)
                    if !arg.is_empty() && self.wins.focus_app(&e.wm_ids()) {
                        self.call_action("org.avyx.settings", &format!("go-{arg}"));
                        return;
                    }
                    let extra: Vec<String> = if arg.is_empty() { vec![] } else { vec![arg.to_string()] };
                    launch_app(&e, &extra);
                }
            }
            "lock" => {
                self.panels.close();
                if avyx_ui::x11::is_x11() {
                    config::spawn(&["xflock4"]);
                } else {
                    self.lock.lock(self.notes.history().len());
                }
            }
            "logout" => {
                if avyx_ui::x11::is_x11() {
                    config::spawn(&["xfce4-session-logout", "--logout"]);
                } else {
                    config::spawn(&["labwc", "--exit"]);
                }
            }
            "poweroff" => {
                config::spawn(&["systemctl", "poweroff"]);
            }
            "reboot" => {
                config::spawn(&["systemctl", "reboot"]);
            }
            "suspend" => {
                if avyx_ui::x11::is_x11() {
                    config::spawn(&["xflock4"]);
                } else {
                    self.lock.lock(self.notes.history().len());
                }
                config::spawn(&["systemctl", "suspend"]);
            }
            "installer" => {
                if !config::spawn(&["avyx-installer"]) {
                    self.toast.show("The installer isn't available in this build");
                }
            }
            "about" => {
                if !config::spawn(&["avyx-settings", "about"]) {
                    self.toast.show("Settings isn't available in this build");
                }
            }
            "shortcuts" => self.toast.show("Super: applications · Super+E: Files · Super+R: Run · Super+L: lock · Alt+Tab: switch windows · Alt+F4: close"),
            "screenshot" => {
                if let Some(e) = apps::by_id("screenshot").map(AppEntry::builtin) {
                    launch_app(&e, &[]);
                }
            }
            "screenshot-screen" => {
                config::spawn(&["avyx-screenshot", "--screen"]);
            }
            "screenshot-area" => {
                config::spawn(&["avyx-screenshot", "--area"]);
            }
            "volume-up" | "volume-down" | "volume-mute" => {
                match name {
                    "volume-up" => config::spawn(&["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "5%+"]),
                    "volume-down" => config::spawn(&["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "5%-"]),
                    _ => config::spawn(&["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
                };
                // wpctl needs a moment to apply the change; the Pill then shows what the system reports
                let pill = self.pill.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
                    avyx_ui::widgets::bg(crate::pill::read_volume, move |v| match v {
                        Some((vol, true)) => pill.show("audio-volume-muted-symbolic", "Muted", Some(vol.min(1.0))),
                        Some((vol, false)) => pill.show(if vol < 0.34 { "audio-volume-low-symbolic" } else if vol < 0.67 { "audio-volume-medium-symbolic" } else { "audio-volume-high-symbolic" }, &format!("Volume {:.0}%", vol * 100.0), Some(vol.min(1.0))),
                        None => pill.show("dialog-warning-symbolic", "No sound output found", None),
                    });
                });
            }
            "pill" if config::is_test() => match arg {
                // tests: switch the resting capsule on or off, or show a quick action on it
                "off" | "on" => {
                    config::settings().lock().unwrap().set("ask_pill", serde_json::Value::from(arg == "on"));
                    self.pill.apply_wanted();
                }
                "flash" => self.pill.show("audio-volume-high-symbolic", "Volume 60%", Some(0.6)),
                _ => {}
            },
            "ask" if config::is_test() => self.launcher.show_with(arg),
            "mic" => {
                // the microphone button of the Pill: switch the default microphone on or off and say which it is now
                config::spawn(&["wpctl", "set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]);
                let pill = self.pill.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
                    avyx_ui::widgets::bg(crate::pill::read_mic_muted, move |m| match m {
                        Some(true) => {
                            pill.set_mic_muted(true);
                            pill.show("microphone-sensitivity-muted-symbolic", "Microphone off", None)
                        }
                        Some(false) => {
                            pill.set_mic_muted(false);
                            pill.show("audio-input-microphone-symbolic", "Microphone on", None)
                        }
                        None => pill.show("dialog-warning-symbolic", "No microphone found", None),
                    });
                });
            }
            "brightness-up" | "brightness-down" => {
                match avyx_core::power::brightness() {
                    None => self.pill.show("dialog-warning-symbolic", "This screen has no brightness control", None),
                    Some(cur) => {
                        let n = if name == "brightness-up" { (cur + 5).min(100) } else { cur.saturating_sub(5).max(3) };
                        avyx_core::power::set_brightness(n);
                        self.pill.show("display-brightness-symbolic", &format!("Brightness {n}%"), Some(n as f64 / 100.0));
                    }
                }
            }
            "toast" => self.toast.show(arg),
            "notify" => {
                let (t, b) = arg.split_once('|').unwrap_or((arg, ""));
                self.notes.post("AVYX", "", t, b, 0);
            }
            "panel" => {
                self.launcher.hide();
                self.panels.toggle(arg);
            }
            "window" => self.window_action(arg),
            "act" => {
                let app = self.topbar.w.current_app();
                self.call_action(&app, arg);
            }
            "apphide" | "appquit" => {
                let app = self.topbar.w.current_app();
                let ids = vec![app.to_lowercase()];
                let n = if name == "apphide" {
                    let ws = self.wins.of_app(&ids);
                    for w in &ws {
                        self.wins.minimize(w.id);
                    }
                    ws.len()
                } else if self.wins.close_app(&ids) {
                    1
                } else {
                    0
                };
                if n == 0 {
                    self.toast.show(if name == "apphide" { "There is no application to hide" } else { "There is no application to quit" });
                }
            }
            "menu" => {
                // menu:<n> opens a menu of the top bar (0 = AVYX menu, 1 = application menu, ...); used by the tests
                self.topbar.w.close_menus();
                if let Ok(n) = arg.parse::<usize>() {
                    self.panels.close();
                    self.topbar.w.open_menu(n);
                }
            }
            "reload" => {
                config::settings().lock().unwrap().reload();
                avyx_ui::theme::refresh();
                self.dock.magnify_enabled(config::settings().lock().unwrap().get_bool("magnify", true));
                self.notes.set_dnd(config::settings().lock().unwrap().get_bool("dnd", false));
                self.desktop.reload_wallpaper();
                self.widgets.apply();
                avyx_ui::theme::apply_icon_theme();
                self.dock.rebuild();
                self.dock.hide.set_enabled(crate::autohide::wanted("dock_autohide"));
                self.pill.apply_wanted();
                crate::idle::apply();
            }
            "reveal" => {
                // reveal[:seconds] brings the dock up and keeps it there (tests, screenshots)
                let secs = arg.parse().unwrap_or(30);
                self.dock.hide.reveal(secs);
            }
            "conceal" => {
                self.dock.hide.conceal();
            }
            "restart" => self.app.quit(),
            "lockpw" if config::is_test() => self.lock.try_password(arg),
            _ => eprintln!("shell: unknown command {cmd}"),
        }
    }

    /// Calls an action of an application over the session bus: the application exports its actions (`org.gtk.Actions`)
    /// on a bus name and an object path made from its application id.
    fn call_action(&self, app_id: &str, name: &str) {
        let ok_name = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !ok_name || !gio::dbus_is_name(app_id) {
            return;
        }
        let Some(conn) = self.app.dbus_connection() else { return };
        let path = format!("/{}", app_id.replace('.', "/").replace('-', "_"));
        let params = (name.to_string(), Vec::<glib::Variant>::new(), HashMap::<String, glib::Variant>::new()).to_variant();
        let what = format!("{app_id} {name}");
        conn.call(
            Some(app_id),
            &path,
            "org.gtk.Actions",
            "Activate",
            Some(&params),
            None,
            gio::DBusCallFlags::NONE,
            3000,
            gio::Cancellable::NONE,
            move |r| {
                if let Err(e) = r {
                    eprintln!("shell: action {what} failed: {e}");
                }
            },
        );
    }

    fn runbox_hide(&self) {
        // the run box closes itself with Escape; opening the launcher just covers it
    }

    fn open_path(&self, path: &str) {
        let p = if let Some(rest) = path.strip_prefix('~') { format!("{}{}", config::home().display(), rest) } else { path.to_string() };
        match apps::by_id("files").map(AppEntry::builtin) {
            Some(e) if e.available() => launch_app(&e, &[p]),
            _ => {
                self.toast.show("Files isn't installed in this build yet");
            }
        }
    }

    /// Close / minimise / maximise the window that has focus.
    fn window_action(&self, what: &str) {
        let Some(w) = self.wins.active() else {
            self.toast.show("No window is active");
            return;
        };
        match what {
            "close" => self.wins.close(w.id),
            "minimize" => self.wins.minimize(w.id),
            "maximize" => self.wins.toggle_maximize(&w),
            _ => {}
        }
    }
}
