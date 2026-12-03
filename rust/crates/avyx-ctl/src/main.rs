//! avyx-ctl: send a command to the running AVYX shell (keyboard shortcuts, scripts).
//! Usage: avyx-ctl launcher | run | lock | open:files | panel:wifi | notify:Title|Body ...
use gtk::{gio, glib, prelude::*};

fn main() {
    let cmd = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    if cmd.is_empty() {
        eprintln!("usage: avyx-ctl COMMAND   (for example: launcher, run, lock, open:files)");
        std::process::exit(2);
    }
    let conn = match gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("avyx-ctl: no session bus: {e}");
            std::process::exit(1);
        }
    };
    let r = conn.call_sync(
        Some("org.avyx.Shell"),
        "/org/avyx/ShellCtl",
        "org.avyx.Shell",
        "Invoke",
        Some(&(cmd,).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        3000,
        gio::Cancellable::NONE,
    );
    if let Err(e) = r {
        let _: &glib::Error = &e;
        eprintln!("avyx-ctl: the AVYX shell is not running ({e})");
        std::process::exit(1);
    }
}
