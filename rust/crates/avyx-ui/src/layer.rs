//! wlr-layer-shell windows.
use gtk::prelude::*;
pub use layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

/// Create a window that is a layer-shell surface. `exclusive` is the exclusive zone (0 = none, -1 = ignore others).
pub fn layer_window(app: &gtk::Application, namespace: &str, layer: Layer, anchors: &[Edge], exclusive: i32, kb: KeyboardMode) -> gtk::Window {
    // Not `resizable(false)`: GTK would then ignore the size the compositor gives a surface that is anchored to all four
    // edges and size it from its content (a 16:9 wallpaper became 720 px high on a 16:10 screen and the lock screen left
    // the bottom of the screen, with the dock, uncovered).
    let win = gtk::Window::builder().application(app).decorated(false).build();
    if anchors.len() == 4 {
        if let Some(m) = gtk::gdk::Display::default().and_then(|d| d.monitors().item(0)).and_then(|o| o.downcast::<gtk::gdk::Monitor>().ok()) {
            let g = m.geometry();
            win.set_default_size(g.width(), g.height());
        }
    }
    win.add_css_class("avyx-layer");
    if !supported() {
        // X11 (Xfce) or a compositor without wlr-layer-shell: an ordinary borderless window. Its title is the namespace, so
        // that the session script can find it and ask the window manager to put it on the desktop (below, on every workspace).
        win.set_title(Some(namespace));
        crate::x11::register(&win, namespace, layer, anchors, exclusive, kb);
        return win;
    }
    win.init_layer_shell();
    win.set_namespace(namespace);
    win.set_layer(layer);
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        win.set_anchor(e, anchors.contains(&e));
    }
    win.set_exclusive_zone(exclusive);
    win.set_keyboard_mode(kb);
    win
}

/// True when gtk4-layer-shell could be initialised (needs a compositor with wlr-layer-shell).
pub fn supported() -> bool {
    layer_shell::is_supported()
}

/// The distance of a layer window from an edge of the screen (on X11 the window is moved there).
pub fn margin(win: &gtk::Window, edge: Edge, m: i32) {
    if supported() {
        win.set_margin(edge, m);
    } else {
        crate::x11::set_margin(win, edge, m);
    }
}

/// The exclusive zone of a layer window: the strip of the screen that maximised windows leave free (on X11 a strut).
pub fn exclusive(win: &gtk::Window, zone: i32) {
    if supported() {
        win.set_exclusive_zone(zone);
    } else {
        crate::x11::set_exclusive(win, zone);
    }
}
