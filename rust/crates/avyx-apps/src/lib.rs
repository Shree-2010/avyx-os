//! Shared start-up code of the AVYX applications.
use avyx_core::config::px;
use gtk::glib;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

pub mod compat;
pub mod settings;
pub mod store;


/// Starts a GTK application with the AVYX theme and a window with the AVYX header bar (close / minimise / maximise
/// circles on the left). `build` fills the window and returns its content.
pub fn run(app_id: &str, title: &str, width: i32, height: i32, build: impl Fn(&gtk::ApplicationWindow) -> gtk::Widget + 'static) -> glib::ExitCode {
    let app = gtk::Application::builder().application_id(app_id).build();
    app.connect_startup(|_| {
        avyx_ui::theme::init_screen();
        avyx_ui::theme::apply();
    });
    let title = title.to_string();
    app.connect_activate(move |app| {
        if let Some(w) = app.active_window() {
            w.present();
            return;
        }
        let win = gtk::ApplicationWindow::builder().application(app).title(title.as_str()).default_width(px(width)).default_height(px(height)).build();
        win.add_css_class("avyx-app");
        let header = gtk::HeaderBar::new();
        header.add_css_class("app-header");
        // The window buttons are our own small round dots, not GTK's title buttons: GTK sizes those from its theme and
        // let them grow to large pills (about 30 x 35 px) that no stylesheet rule could shrink reliably.
        header.set_show_title_buttons(false);
        header.pack_start(&window_dots(&win));
        let t = gtk::Label::new(Some(title.as_str()));
        t.add_css_class("app-title");
        header.set_title_widget(Some(&t));
        win.set_titlebar(Some(&header));
        let content = build(&win);
        win.set_child(Some(&content));
        // AVYX Glass: the header bar and the content are one glass pane (the compositor bends the backdrop along its rim)
        avyx_ui::glass::attach(win.upcast_ref::<gtk::Window>(), &[header.clone().upcast::<gtk::Widget>(), content.clone()], px(14));
        // windows fade in when they open and out when they close; the window that does not close (an application that asks
        // first) comes back at once
        let closing = Rc::new(Cell::new(false));
        win.connect_close_request(move |w| {
            if closing.get() {
                return glib::Propagation::Proceed;
            }
            closing.set(true);
            let (c, ww) = (closing.clone(), w.clone());
            avyx_ui::motion::fade_out(w, 150, move || {
                ww.close();
                ww.set_opacity(1.0);
                c.set(false);
            });
            glib::Propagation::Stop
        });
        avyx_ui::motion::fade_in(&win, 220);
        win.present();
    });
    // our own arguments (file names) are read by the programs themselves; GTK must not parse them
    app.run_with_args::<&str>(&[])
}

/// An action of this application that the menu bar of the shell can call (`avyx-ctl act:<name>`): the application
/// exports its actions on the session bus under its application id, and the shell activates the one of the active window.
pub fn add_action(win: &gtk::ApplicationWindow, name: &str, f: impl Fn() + 'static) {
    let Some(app) = win.application() else { return };
    let a = gtk::gio::SimpleAction::new(name, None);
    a.connect_activate(move |_, _| f());
    app.add_action(&a);
}

/// Close, minimise and maximise as three 13 px round dots (red, yellow, green) on the left of the header bar.
fn window_dots(win: &gtk::ApplicationWindow) -> gtk::Box {
    let dots = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
    dots.add_css_class("win-dots");
    dots.set_valign(gtk::Align::Center);
    for (class, tip) in [("close", "Close"), ("minimize", "Minimise"), ("maximize", "Maximise")] {
        let b = gtk::Button::new();
        b.add_css_class("win-dot");
        b.add_css_class(class);
        b.set_tooltip_text(Some(tip));
        b.set_valign(gtk::Align::Center);
        b.set_halign(gtk::Align::Center);
        b.set_focusable(false);
        b.set_size_request(px(13), px(13));
        let w = win.clone();
        b.connect_clicked(move |_| match class {
            "close" => w.close(),
            "minimize" => w.minimize(),
            _ => {
                if w.is_maximized() {
                    w.unmaximize()
                } else {
                    w.maximize()
                }
            }
        });
        dots.append(&b);
    }
    dots
}

/// A flat, themed button.
pub fn button(text: &str, class: &str) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.add_css_class("btn");
    if !class.is_empty() {
        b.add_css_class(class);
    }
    b
}

/// Command line arguments after the program name (file names).
pub fn args() -> Vec<String> {
    std::env::args().skip(1).collect()
}

/// The header bar created by [`run`], so an application can add its own tool buttons.
pub fn header(win: &gtk::ApplicationWindow) -> Option<gtk::HeaderBar> {
    win.titlebar().and_then(|w| w.downcast::<gtk::HeaderBar>().ok())
}
