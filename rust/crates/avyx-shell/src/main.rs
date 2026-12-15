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
    preload_layer_shell();
    let app = gtk::Application::builder().application_id("org.avyx.Shell").flags(gio::ApplicationFlags::empty()).build();
    let started = std::cell::Cell::new(false);
    app.connect_activate(move |app| {
        if started.replace(true) {
            return;
        }
        // keep the process alive: the shell's own windows are layer surfaces that may all be hidden at times
        std::mem::forget(app.hold());
        shell::start(app);
    });
    app.run()
}
