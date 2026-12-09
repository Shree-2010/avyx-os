//! Small widget helpers shared by the shell and the apps.
use gtk::prelude::*;

pub fn icon(name: &str, size: i32) -> gtk::Image {
    let i = gtk::Image::from_icon_name(name);
    i.set_pixel_size(size);
    i
}

pub fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    if !class.is_empty() {
        l.add_css_class(class);
    }
    l.set_xalign(0.0);
    l
}

/// Run `work` on a thread and deliver its result on the GTK main loop.
pub fn bg<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + 'static) {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = tx.send_blocking(work());
    });
    gtk::glib::spawn_future_local(async move {
        if let Ok(v) = rx.recv().await {
            done(v);
        }
    });
}

pub struct MenuItem {
    pub label: String,
    pub cmd: Option<String>,
    pub key: Option<String>,
}

pub fn mi(label: &str, cmd: &str, key: &str) -> Option<MenuItem> {
    Some(MenuItem { label: label.into(), cmd: if cmd.is_empty() { None } else { Some(cmd.into()) }, key: if key.is_empty() { None } else { Some(key.into()) } })
}

/// A glass popover menu. `None` entries are separators. `on_cmd` receives the command of the clicked item.
pub fn menu_popover(parent: &impl IsA<gtk::Widget>, items: Vec<Option<MenuItem>>, on_cmd: impl Fn(&str) + 'static) -> gtk::Popover {
    let pop = gtk::Popover::new();
    pop.set_parent(parent);
    pop.set_has_arrow(false);
    pop.set_position(gtk::PositionType::Bottom);
    pop.set_halign(gtk::Align::Start);
    pop.add_css_class("avyx-pop");
    let on_cmd = std::rc::Rc::new(on_cmd);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 0);
    for it in items {
        match it {
            None => {
                let s = gtk::Separator::new(gtk::Orientation::Horizontal);
                s.add_css_class("mi");
                col.append(&s);
            }
            Some(m) => {
                let b = gtk::Button::new();
                b.add_css_class("mi");
                let row = gtk::Box::new(gtk::Orientation::Horizontal, avyx_core::config::px(24));
                let l = gtk::Label::new(Some(&m.label));
                l.set_xalign(0.0);
                l.set_hexpand(true);
                row.append(&l);
                if let Some(k) = &m.key {
                    let kl = gtk::Label::new(Some(k));
                    kl.add_css_class("key");
                    row.append(&kl);
                }
                b.set_child(Some(&row));
                let cmd = m.cmd.clone();
                let pop2 = pop.clone();
                let cb = on_cmd.clone();
                b.connect_clicked(move |_| {
                    pop2.popdown();
                    if let Some(c) = &cmd {
                        cb(c);
                    }
                });
                col.append(&b);
            }
        }
    }
    pop.set_child(Some(&col));
    pop
}
