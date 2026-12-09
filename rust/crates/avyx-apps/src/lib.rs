//! Shared start-up code of the AVYX applications.
use avyx_core::config::px;
use gtk::glib;
use gtk::prelude::*;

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
        header.set_show_title_buttons(true);
        header.set_decoration_layout(Some("close,minimize,maximize:"));
        let t = gtk::Label::new(Some(title.as_str()));
        t.add_css_class("app-title");
        header.set_title_widget(Some(&t));
        win.set_titlebar(Some(&header));
        let content = build(&win);
        win.set_child(Some(&content));
        // AVYX Glass: the header bar and the content are one glass pane (the compositor bends the backdrop along its rim)
        avyx_ui::glass::attach(win.upcast_ref::<gtk::Window>(), &[header.clone().upcast::<gtk::Widget>(), content.clone()], px(14));
        win.present();
    });
    // our own arguments (file names) are read by the programs themselves; GTK must not parse them
    app.run_with_args::<&str>(&[])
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
