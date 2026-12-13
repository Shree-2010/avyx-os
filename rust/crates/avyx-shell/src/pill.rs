//! The AVYX Pill: a glass capsule at the top centre, just under the menu bar.
//!
//! At rest it reads "Search or Ask": a click opens the launcher, where applications are searched, sums are worked
//! out and commands are run. The small microphone button switches the microphone on and off (the system has no voice
//! assistant). For a moment after a quick action (volume, brightness, microphone) the capsule shows that action and
//! then goes back to its resting state.
use crate::toast::MarginExt;
use avyx_core::config::px;
use avyx_ui::gtk::{self, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use avyx_ui::widgets::icon;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone)]
pub struct Pill {
    win: gtk::Window,
    root: gtk::Box,
    stack: gtk::Stack,
    icon: gtk::Image,
    text: gtk::Label,
    bar: gtk::ProgressBar,
    mic: gtk::Button,
    gen: Rc<Cell<u32>>,
    /// whether the capsule is on screen at the moment (it steps aside for menus, panels and the launcher)
    shown: Rc<Cell<bool>>,
}

/// Whether the resting capsule is wanted (Settings, Dock & Menu Bar). On by default.
pub fn wanted() -> bool {
    std::env::var("AVYX_NO_PILL").is_err() && avyx_core::config::settings().lock().map(|s| s.get_bool("ask_pill", true)).unwrap_or(true)
}

impl Pill {
    pub fn new(app: &gtk::Application) -> Self {
        let win = layer_window(app, "avyx-pill", Layer::Top, &[Edge::Top], 0, KeyboardMode::None);
        win.set_margin_top_compat(px(6));
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("avyx-pill");
        root.set_halign(gtk::Align::Center);

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(160);
        stack.set_hhomogeneous(false);
        stack.set_hexpand(true);

        // resting state: magnifier, "Search or Ask", microphone
        let idle = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
        idle.add_css_class("pill-idle");
        let find = icon("system-search-symbolic", px(14));
        find.add_css_class("pill-find");
        let hint = gtk::Label::new(Some("Search or Ask"));
        hint.set_xalign(0.0);
        hint.set_hexpand(true);
        hint.add_css_class("pill-hint");
        idle.append(&find);
        idle.append(&hint);
        let mic = gtk::Button::new();
        mic.set_child(Some(&icon("audio-input-microphone-symbolic", px(14))));
        mic.add_css_class("pill-mic");
        mic.set_has_frame(false);
        mic.set_focusable(false);
        mic.set_tooltip_text(Some("Microphone on or off"));
        idle.append(&mic);
        stack.add_named(&idle, Some("idle"));

        // a quick action: icon, text and level
        let info = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        info.add_css_class("pill-info");
        info.set_halign(gtk::Align::Center);
        let ic = icon("audio-volume-high-symbolic", px(16));
        let text = gtk::Label::new(None);
        let bar = gtk::ProgressBar::new();
        bar.add_css_class("pill-bar");
        bar.set_valign(gtk::Align::Center);
        bar.set_size_request(px(110), -1);
        info.append(&ic);
        info.append(&text);
        info.append(&bar);
        stack.add_named(&info, Some("info"));
        stack.set_visible_child_name("idle");
        root.append(&stack);
        win.set_child(Some(&root));
        avyx_ui::glass::attach(&win, &[root.clone().upcast::<gtk::Widget>()], px(99));

        let pill = Pill { win, root, stack, icon: ic, text, bar, mic: mic.clone(), gen: Rc::new(Cell::new(0)), shown: Rc::new(Cell::new(false)) };

        // a click anywhere on the resting capsule opens the launcher (the microphone button has its own action)
        let click = gtk::GestureClick::new();
        click.connect_released(|_, _, _, _| crate::shell::invoke("launcher"));
        idle.add_controller(click);
        mic.connect_clicked(|_| crate::shell::invoke("mic"));
        pill.apply_wanted();
        // the capsule steps aside while a menu, a panel or the launcher is open, so that it never covers them
        let p2 = pill.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(150), move || {
            if p2.stack.visible_child_name().as_deref() == Some("info") {
                return glib::ControlFlow::Continue;
            }
            let want = wanted() && !avyx_ui::glass::popovers_open() && !crate::launcher::is_open();
            if want != p2.shown.get() {
                p2.shown.set(want);
                if want {
                    p2.root.remove_css_class("pill-out");
                    p2.win.present();
                } else {
                    p2.win.set_visible(false);
                }
            }
            glib::ControlFlow::Continue
        });
        pill
    }

    /// Shows or hides the resting capsule according to the setting.
    pub fn apply_wanted(&self) {
        if wanted() {
            self.stack.set_visible_child_name("idle");
            self.root.remove_css_class("pill-out");
            self.shown.set(true);
            self.win.present();
        } else {
            self.shown.set(false);
            self.win.set_visible(false);
        }
    }

    /// Shows the capsule with an icon, a text and, when given, a level bar (0.0 to 1.0).
    pub fn show(&self, icon_name: &str, text: &str, level: Option<f64>) {
        self.icon.set_icon_name(Some(icon_name));
        self.text.set_label(text);
        match level {
            Some(l) => {
                self.bar.set_visible(true);
                self.bar.set_fraction(l.clamp(0.0, 1.0));
            }
            None => self.bar.set_visible(false),
        }
        self.root.remove_css_class("pill-out");
        self.stack.set_visible_child_name("info");
        self.shown.set(true);
        self.win.present();
        let g = self.gen.get() + 1;
        self.gen.set(g);
        let me = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
            if me.gen.get() != g {
                return;
            }
            me.stack.set_visible_child_name("idle");
            if !wanted() {
                me.root.add_css_class("pill-out");
                let me2 = me.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                    if me2.gen.get() == g {
                        me2.shown.set(false);
                        me2.win.set_visible(false);
                    }
                });
            }
        });
    }

    /// The microphone button shows the state it will switch to when it is pressed: lit while the microphone is muted.
    pub fn set_mic_muted(&self, muted: bool) {
        if muted {
            self.mic.add_css_class("muted");
        } else {
            self.mic.remove_css_class("muted");
        }
    }
}

/// The default sound output volume as a fraction and whether it is muted, read from WirePlumber.
pub fn read_volume() -> Option<(f64, bool)> {
    let out = avyx_core::sys::run(&["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"])?;
    let v: f64 = out.split_whitespace().nth(1)?.parse().ok()?;
    Some((v, out.contains("MUTED")))
}

/// Whether the default microphone is muted, read from WirePlumber (None when there is no microphone).
pub fn read_mic_muted() -> Option<bool> {
    let out = avyx_core::sys::run(&["wpctl", "get-volume", "@DEFAULT_AUDIO_SOURCE@"])?;
    out.split_whitespace().nth(1)?.parse::<f64>().ok()?;
    Some(out.contains("MUTED"))
}
