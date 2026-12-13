//! org.freedesktop.Notifications server: pop-ups at the top right and a history for the bell panel.
use avyx_core::config::px;
use avyx_ui::gtk::{self, gio, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use crate::toast::MarginExt;

const XML: &str = r#"<node><interface name="org.freedesktop.Notifications">
<method name="GetCapabilities"><arg type="as" direction="out"/></method>
<method name="Notify">
  <arg type="s" name="app_name" direction="in"/><arg type="u" name="replaces_id" direction="in"/>
  <arg type="s" name="app_icon" direction="in"/><arg type="s" name="summary" direction="in"/>
  <arg type="s" name="body" direction="in"/><arg type="as" name="actions" direction="in"/>
  <arg type="a{sv}" name="hints" direction="in"/><arg type="i" name="expire_timeout" direction="in"/>
  <arg type="u" direction="out"/></method>
<method name="CloseNotification"><arg type="u" name="id" direction="in"/></method>
<method name="GetServerInformation"><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
<signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal>
</interface></node>"#;

#[derive(Clone, Debug)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub icon: String,
    pub title: String,
    pub body: String,
    pub time: i64,
}

struct Inner {
    win: gtk::Window,
    col: gtk::Box,
    history: RefCell<Vec<Note>>,
    dnd: Cell<bool>,
    next: Cell<u32>,
    listeners: RefCell<Vec<Rc<dyn Fn()>>>,
}

#[derive(Clone)]
pub struct Notifications(Rc<Inner>);

fn strip_markup(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"")
}

impl Notifications {
    pub fn new(app: &gtk::Application) -> Self {
        let win = layer_window(app, "avyx-notifications", Layer::Overlay, &[Edge::Top, Edge::Right], 0, KeyboardMode::None);
        win.set_margin_top_compat(px(40));
        win.set_margin_right_compat(px(12));
        let col = gtk::Box::new(gtk::Orientation::Vertical, px(8));
        col.set_size_request(px(340), -1);
        win.set_child(Some(&col));
        avyx_ui::glass::attach(&win, &[col.clone().upcast::<gtk::Widget>()], px(14));
        let n = Notifications(Rc::new(Inner {
            win,
            col,
            history: RefCell::new(Vec::new()),
            dnd: Cell::new(false),
            next: Cell::new(1),
            listeners: RefCell::new(Vec::new()),
        }));
        n.start_dbus();
        n
    }

    pub fn on_change(&self, f: impl Fn() + 'static) {
        self.0.listeners.borrow_mut().push(Rc::new(f));
    }

    fn changed(&self) {
        let ls: Vec<Rc<dyn Fn()>> = self.0.listeners.borrow().clone();
        for l in ls {
            l();
        }
    }

    pub fn history(&self) -> Vec<Note> {
        self.0.history.borrow().clone()
    }

    pub fn dnd(&self) -> bool {
        self.0.dnd.get()
    }

    pub fn set_dnd(&self, on: bool) {
        self.0.dnd.set(on);
        self.changed();
    }

    pub fn clear(&self) {
        self.0.history.borrow_mut().clear();
        self.changed();
    }

    pub fn remove(&self, id: u32) {
        self.0.history.borrow_mut().retain(|n| n.id != id);
        self.changed();
    }

    pub fn post(&self, app: &str, icon: &str, title: &str, body: &str, replaces: u32) -> u32 {
        let id = if replaces != 0 {
            replaces
        } else {
            let i = self.0.next.get();
            self.0.next.set(i + 1);
            i
        };
        let note = Note {
            id,
            app: app.to_string(),
            icon: icon.to_string(),
            title: strip_markup(title),
            body: strip_markup(body),
            time: glib::real_time() / 1_000_000,
        };
        {
            let mut h = self.0.history.borrow_mut();
            h.retain(|n| n.id != id);
            h.insert(0, note.clone());
            h.truncate(50);
        }
        if !self.0.dnd.get() && !crate::shell::is_locked() {
            self.popup(&note);
        }
        self.changed();
        id
    }

    fn popup(&self, n: &Note) {
        let card = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        card.add_css_class("note-card");
        card.add_css_class("note-pop");
        let icon_name = if !n.icon.is_empty() && gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap()).has_icon(&n.icon) { n.icon.clone() } else { "notification".into() };
        card.append(&avyx_ui::widgets::icon(&icon_name, px(34)));
        let txt = gtk::Box::new(gtk::Orientation::Vertical, 2);
        txt.set_hexpand(true);
        txt.append(&avyx_ui::widgets::label(&n.app, "notif-app"));
        let t = avyx_ui::widgets::label(&n.title, "notif-title");
        t.set_wrap(true);
        txt.append(&t);
        if !n.body.is_empty() {
            let b = avyx_ui::widgets::label(&n.body, "notif-body");
            b.set_wrap(true);
            b.set_lines(3);
            b.set_ellipsize(gtk::pango::EllipsizeMode::End);
            txt.append(&b);
        }
        card.append(&txt);
        avyx_ui::motion::fade_in(&card, 260);
        self.0.col.prepend(&card);
        self.0.win.present();
        let click = gtk::GestureClick::new();
        let (col, win, c2) = (self.0.col.clone(), self.0.win.clone(), card.clone());
        click.connect_pressed(move |_, _, _, _| {
            if c2.parent().is_some() {
                col.remove(&c2);
            }
            if col.first_child().is_none() {
                win.set_visible(false);
            }
        });
        card.add_controller(click);
        let (col, win) = (self.0.col.clone(), self.0.win.clone());
        glib::timeout_add_local_once(std::time::Duration::from_secs(6), move || {
            if card.parent().is_some() {
                col.remove(&card);
            }
            if col.first_child().is_none() {
                win.set_visible(false);
            }
        });
    }

    fn start_dbus(&self) {
        let me = self.clone();
        gio::bus_own_name(
            gio::BusType::Session,
            "org.freedesktop.Notifications",
            gio::BusNameOwnerFlags::REPLACE,
            move |conn, _name| {
                let Ok(info) = gio::DBusNodeInfo::for_xml(XML) else { return };
                let Some(iface) = info.lookup_interface("org.freedesktop.Notifications") else { return };
                let me2 = me.clone();
                let reg = conn
                    .register_object("/org/freedesktop/Notifications", &iface)
                    .method_call(move |_c, _sender, _path, _iface, method, params, inv| match method {
                        "GetCapabilities" => inv.return_value(Some(&(vec!["body", "icon-static"],).to_variant())),
                        "GetServerInformation" => inv.return_value(Some(&("AVYX Shell", "AVYX", avyx_core::config::VERSION, "1.2").to_variant())),
                        "CloseNotification" => {
                            if let Some((id,)) = params.get::<(u32,)>() {
                                me2.remove(id);
                            }
                            inv.return_value(None)
                        }
                        "Notify" => match params.get::<(String, u32, String, String, String, Vec<String>, HashMap<String, glib::Variant>, i32)>() {
                            Some((app, replaces, icon, summary, body, _actions, _hints, _timeout)) => {
                                let id = me2.post(&app, &icon, &summary, &body, replaces);
                                inv.return_value(Some(&(id,).to_variant()))
                            }
                            None => inv.return_gerror(glib::Error::new(gio::IOErrorEnum::InvalidArgument, "bad arguments")),
                        },
                        _ => inv.return_gerror(glib::Error::new(gio::IOErrorEnum::NotSupported, "unknown method")),
                    })
                    .build();
                if let Err(e) = reg {
                    eprintln!("notifications: cannot export the interface: {e}");
                }
            },
            |_conn, _name| {},
            |_conn, name| eprintln!("notifications: could not own {name} (another notification daemon is running?)"),
        );
    }
}
