//! AVYX Media: opens video and audio in mpv with the AVYX settings. Without file arguments a file chooser is shown
//! first. `--audio` only offers music files.
use avyx_apps::args;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::process::Command;

fn play(files: &[String], audio: bool) {
    let mut c = Command::new("mpv");
    c.args(["--force-window=yes", "--keep-open=yes", "--save-position-on-quit=yes", "--audio-display=embedded-first"]);
    if audio {
        c.arg("--force-window=no");
    }
    c.args(files);
    let _ = c.spawn();
}

fn main() -> glib::ExitCode {
    let a = args();
    let audio = a.iter().any(|x| x == "--audio");
    let files: Vec<String> = a.into_iter().filter(|x| !x.starts_with("--")).collect();
    if !files.is_empty() {
        play(&files, audio);
        return glib::ExitCode::SUCCESS;
    }
    let app = gtk::Application::builder().application_id("org.avyx.media").build();
    app.connect_startup(|_| {
        avyx_ui::theme::init_screen();
        avyx_ui::theme::apply();
    });
    app.connect_activate(move |app| {
        let hold = app.hold();
        let dlg = gtk::FileDialog::new();
        dlg.set_title(if audio { "Choose music" } else { "Choose a video or song" });
        let f = gtk::FileFilter::new();
        f.set_name(Some(if audio { "Music" } else { "Videos and music" }));
        f.add_mime_type("audio/*");
        if !audio {
            f.add_mime_type("video/*");
        }
        let fl = gio::ListStore::new::<gtk::FileFilter>();
        fl.append(&f);
        dlg.set_filters(Some(&fl));
        let app2 = app.clone();
        dlg.open_multiple(None::<&gtk::Window>, gio::Cancellable::NONE, move |r| {
            if let Ok(list) = r {
                let paths: Vec<String> = (0..list.n_items()).filter_map(|i| list.item(i).and_downcast::<gio::File>()).filter_map(|f| f.path()).map(|p| p.to_string_lossy().to_string()).collect();
                if !paths.is_empty() {
                    play(&paths, audio);
                }
            }
            drop(hold);
            app2.quit();
        });
    });
    app.run_with_args::<&str>(&[])
}
