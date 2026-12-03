//! wlr-layer-shell windows.
use gtk::prelude::*;
pub use layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

/// Create a window that is a layer-shell surface. `exclusive` is the exclusive zone (0 = none, -1 = ignore others).
pub fn layer_window(app: &gtk::Application, namespace: &str, layer: Layer, anchors: &[Edge], exclusive: i32, kb: KeyboardMode) -> gtk::Window {
    let win = gtk::Window::builder().application(app).decorated(false).resizable(false).build();
    win.add_css_class("avyx-layer");
    win.init_layer_shell();
    win.set_namespace(Some(namespace));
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
