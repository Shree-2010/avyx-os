//! Shared start-up code of the AVYX applications.
use avyx_core::config::px;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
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
        // AVYX Liquid: a ripple spreads from every click (the content moves into an overlay that draws it)
        avyx_ui::liquid::ripples(&win);
        // AVYX Liquid: the header bar and the content are one liquid pane (the compositor bends the backdrop along its rim)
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

/// Close, minimise and maximise as three 12 px round dots (a Mac's size, 8 px apart, whatever the interface size) (red, yellow, green) on the left of the header bar, as on a Mac:
/// a symbol (cross, bar, two triangles) shows in all three while the pointer is over the group, and the dots are grey while
/// the window is not the one in front.
fn window_dots(win: &gtk::ApplicationWindow) -> gtk::Box {
    let dots = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    dots.add_css_class("win-dots");
    dots.set_valign(gtk::Align::Center);
    let hover = Rc::new(Cell::new(false));
    let areas: Rc<RefCell<Vec<gtk::DrawingArea>>> = Rc::new(RefCell::new(Vec::new()));
    for (class, tip) in [("close", "Close"), ("minimize", "Minimise"), ("maximize", "Maximise")] {
        let b = gtk::Button::new();
        b.add_css_class("win-dot");
        b.add_css_class(class);
        b.set_tooltip_text(Some(tip));
        b.set_valign(gtk::Align::Center);
        b.set_halign(gtk::Align::Center);
        b.set_focusable(false);
        b.set_size_request(12, 12);
        let da = gtk::DrawingArea::new();
        da.set_content_width(12);
        da.set_content_height(12);
        da.set_can_target(false);
        let (h, w) = (hover.clone(), win.clone());
        da.set_draw_func(move |_, cr, width, _height| {
            if !h.get() {
                return;
            }
            let u = width as f64 / 13.0;
            let (x0, y0) = (0.0_f64, 0.0_f64);
            let p = |x: f64, y: f64| (x0 + x * u, y0 + y * u);
            let rgb = if !w.is_active() {
                (0.56, 0.56, 0.58)
            } else {
                match class {
                    "close" => (0.30, 0.0, 0.01),
                    "minimize" => (0.59, 0.33, 0.0),
                    _ => (0.04, 0.36, 0.09),
                }
            };
            cr.set_source_rgb(rgb.0, rgb.1, rgb.2);
            cr.set_line_width(1.25 * u);
            match class {
                "close" => {
                    let (a, b) = (p(4.2, 4.2), p(8.8, 8.8));
                    let (c, d) = (p(8.8, 4.2), p(4.2, 8.8));
                    cr.move_to(a.0, a.1);
                    cr.line_to(b.0, b.1);
                    cr.move_to(c.0, c.1);
                    cr.line_to(d.0, d.1);
                    let _ = cr.stroke();
                }
                "minimize" => {
                    let (a, b) = (p(3.6, 6.5), p(9.4, 6.5));
                    cr.move_to(a.0, a.1);
                    cr.line_to(b.0, b.1);
                    let _ = cr.stroke();
                }
                _ => {
                    // two triangles: pointing outwards (full size), inwards when the window already fills the screen
                    let tris: [[(f64, f64); 3]; 2] = if w.is_maximized() {
                        [[(7.2, 5.8), (7.2, 3.3), (9.7, 5.8)], [(5.8, 7.2), (5.8, 9.7), (3.3, 7.2)]]
                    } else {
                        [[(9.2, 3.8), (9.2, 7.8), (5.2, 3.8)], [(3.8, 9.2), (3.8, 5.2), (7.8, 9.2)]]
                    };
                    for t in tris {
                        let (a, b, c) = (p(t[0].0, t[0].1), p(t[1].0, t[1].1), p(t[2].0, t[2].1));
                        cr.move_to(a.0, a.1);
                        cr.line_to(b.0, b.1);
                        cr.line_to(c.0, c.1);
                        cr.close_path();
                        let _ = cr.fill();
                    }
                }
            }
        });
        b.set_child(Some(&da));
        areas.borrow_mut().push(da);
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
    let motion = gtk::EventControllerMotion::new();
    let (h, a) = (hover.clone(), areas.clone());
    motion.connect_enter(move |_, _, _| {
        h.set(true);
        for d in a.borrow().iter() {
            d.queue_draw();
        }
    });
    let (h, a) = (hover, areas);
    motion.connect_leave(move |_| {
        h.set(false);
        for d in a.borrow().iter() {
            d.queue_draw();
        }
    });
    dots.add_controller(motion);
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
