//! The wallpaper, drawn on the background layer, with the desktop context menu.
use avyx_core::config;
use avyx_ui::gtk::{self, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use avyx_ui::widgets::{menu_popover, mi};

pub struct Desktop {
    pub win: gtk::Window,
    pic: gtk::Picture,
}

impl Desktop {
    pub fn new(app: &gtk::Application) -> Self {
        let win = layer_window(app, "avyx-desktop", Layer::Background, &[Edge::Top, Edge::Bottom, Edge::Left, Edge::Right], -1, KeyboardMode::None);
        win.add_css_class("desktop");
        let pic = match config::wallpaper_path() {
            Some(p) => gtk::Picture::for_filename(p),
            None => gtk::Picture::new(),
        };
        pic.set_content_fit(gtk::ContentFit::Cover);
        pic.set_can_shrink(true);
        pic.set_hexpand(true);
        pic.set_vexpand(true);
        win.set_child(Some(&pic));

        let menu = menu_popover(
            &pic,
            vec![
                mi("Open Files", "open:files", ""),
                mi("Open Terminal", "open:terminal", ""),
                None,
                mi("Change Wallpaper…", "settings:wallpaper", ""),
                mi("Display Settings…", "settings:display", ""),
                None,
                mi("Lock Screen", "lock", "Super+L"),
            ],
            |c| crate::shell::invoke(c),
        );
        menu.set_position(gtk::PositionType::Bottom);
        let click = gtk::GestureClick::new();
        click.set_button(3);
        click.connect_pressed(move |_, _, x, y| {
            menu.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            menu.popup();
        });
        pic.add_controller(click);
        // (on an X11 desktop, Xfce, the wallpaper and the desktop menu belong to xfdesktop)
        if !avyx_ui::x11::is_x11() {
            win.present();
        }
        Desktop { win, pic }
    }

    /// Shows the wallpaper chosen in Settings (the settings file has been re-read before this is called).
    pub fn reload_wallpaper(&self) {
        match config::wallpaper_path() {
            Some(p) => self.pic.set_filename(Some(p)),
            None => self.pic.set_paintable(None::<&gtk::gdk::Paintable>),
        }
    }
}
