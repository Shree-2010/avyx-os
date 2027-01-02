//! AVYX shell: desktop, top bar, dock, launcher, panels, notifications and lock screen in one process.
mod ask;
mod autohide;
mod desktop;
mod dock;
mod idle;
mod launcher;
mod menus;
mod lock;
mod notify;
mod panels;
mod pill;
mod runbox;
mod shell;
mod toast;
mod topbar;
mod toplevels;
mod widgets;

use avyx_ui::gtk::{self, gio, glib, prelude::*};
use std::os::unix::process::CommandExt;

/// gtk4-layer-shell has to be loaded before libwayland-client: re-run ourselves once with it preloaded.
fn preload_layer_shell() {
    if std::env::var_os("AVYX_PRELOADED").is_some() {
        return;
    }
    for d in ["/usr/lib/x86_64-linux-gnu", "/usr/lib", "/usr/lib64", "/usr/local/lib", "/usr/local/lib/x86_64-linux-gnu"] {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        let mut hits: Vec<_> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with("libgtk4-layer-shell.so")).unwrap_or(false))
            .collect();
        hits.sort();
        if let Some(h) = hits.first() {
            let old = std::env::var("LD_PRELOAD").unwrap_or_default();
            std::env::set_var("LD_PRELOAD", format!("{} {}", h.display(), old).trim());
            std::env::set_var("AVYX_PRELOADED", "1");
            if let Ok(exe) = std::env::current_exe() {
                let err = std::process::Command::new(exe).args(std::env::args_os().skip(1)).exec();
                eprintln!("avyx-shell: cannot re-run with the layer-shell library preloaded: {err}");
            }
            return;
        }
    }
}

fn main() -> glib::ExitCode {
    // `avyx-shell --widgets`: only the desktop widgets (clock and calendar) of the AVYX Desktop, for other desktops. On a Wayland
    // compositor with layer-shell (KDE Plasma) they are a layer surface; on X11 (Xfce) an ordinary window that the session script
    // puts on the desktop layer with wmctrl. (`--widgets-x11` is the older name.)
    let widgets_only = std::env::args().any(|a| a == "--widgets" || a == "--widgets-x11");
    // on an X11 desktop (Xfce: no Wayland display) there is no layer shell to load; the windows are placed by avyx_ui::x11
    let on_x11 = std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some();
    if !on_x11 && (!widgets_only || std::env::var_os("WAYLAND_DISPLAY").is_some()) {
        preload_layer_shell();
    }
    let id = if widgets_only { "org.avyx.Widgets" } else { "org.avyx.Shell" };
    let app = gtk::Application::builder().application_id(id).flags(gio::ApplicationFlags::empty()).build();
    let started = std::cell::Cell::new(false);
    app.connect_activate(move |app| {
        if started.replace(true) {
            return;
        }
        // keep the process alive: the shell's own windows are layer surfaces that may all be hidden at times
        std::mem::forget(app.hold());
        if widgets_only {
            avyx_ui::theme::init_screen();
            avyx_ui::theme::apply();
            std::mem::forget(widgets::Widgets::new(app));
        } else {
            shell::start(app);
        }
    });
    if widgets_only {
        // GApplication would reject the option it does not know
        return app.run_with_args(&["avyx-shell"]);
    }
    app.run()
}
