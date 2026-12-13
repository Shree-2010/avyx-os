//! Full-screen application launcher (Super key): glass grid, search, keyboard navigation, most used first.
use crate::ask::{self, Ask};
use avyx_core::config::{self, px};
use avyx_ui::catalog::{self, AppEntry};
use avyx_ui::gtk::{self, gio, glib, prelude::*};
use avyx_ui::layer::{layer_window, Edge, KeyboardMode, Layer};
use std::cell::RefCell;
use std::rc::Rc;

struct Inner {
    win: gtk::Window,
    search: gtk::SearchEntry,
    flow: gtk::FlowBox,
    apps: RefCell<Vec<AppEntry>>,
    query: RefCell<String>,
    scroll: gtk::ScrolledWindow,
    answer: gtk::Box,
    answer_icon: gtk::Image,
    answer_title: gtk::Label,
    answer_sub: gtk::Label,
    ask: RefCell<Ask>,
}

#[derive(Clone)]
pub struct Launcher(Rc<Inner>);

thread_local! {
    static OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the launcher is on screen.
pub fn is_open() -> bool {
    OPEN.with(|o| o.get())
}

fn use_counts() -> serde_json::Map<String, serde_json::Value> {
    config::settings().lock().unwrap().get("app_counts").and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn count_use(id: &str) {
    let mut m = use_counts();
    let n = m.get(id).and_then(|v| v.as_i64()).unwrap_or(0) + 1;
    m.insert(id.to_string(), serde_json::Value::from(n));
    config::settings().lock().unwrap().set("app_counts", serde_json::Value::Object(m));
}

impl Launcher {
    pub fn new(app: &gtk::Application) -> Self {
        let win = layer_window(app, "avyx-launcher", Layer::Overlay, &[Edge::Top, Edge::Bottom, Edge::Left, Edge::Right], -1, KeyboardMode::Exclusive);
        win.add_css_class("launcher-bg");
        let root = gtk::Box::new(gtk::Orientation::Vertical, px(18));
        root.set_halign(gtk::Align::Center);
        root.set_margin_top(px(70));
        root.set_margin_bottom(px(60));

        let field = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
        field.add_css_class("search-field");
        field.set_halign(gtk::Align::Center);
        field.set_size_request(px(520), -1);
        let search = gtk::SearchEntry::new();
        search.set_hexpand(true);
        search.set_placeholder_text(Some("Search or Ask"));
        field.append(&search);
        root.append(&field);

        // the answer line: a sum worked out, a command to run, or a web search for what was typed
        let answer = gtk::Box::new(gtk::Orientation::Horizontal, px(12));
        answer.add_css_class("ask-row");
        answer.set_halign(gtk::Align::Center);
        answer.set_size_request(px(520), -1);
        answer.set_visible(false);
        let answer_icon = avyx_ui::widgets::icon("system-search", px(22));
        let texts = gtk::Box::new(gtk::Orientation::Vertical, px(2));
        texts.set_hexpand(true);
        let answer_title = avyx_ui::widgets::label("", "ask-title");
        answer_title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let answer_sub = avyx_ui::widgets::label("", "ask-sub");
        texts.append(&answer_title);
        texts.append(&answer_sub);
        answer.append(&answer_icon);
        answer.append(&texts);
        root.append(&answer);

        let flow = gtk::FlowBox::new();
        flow.set_selection_mode(gtk::SelectionMode::Single);
        flow.set_homogeneous(true);
        flow.set_min_children_per_line(3);
        flow.set_max_children_per_line(8);
        flow.set_column_spacing(px(6) as u32);
        flow.set_row_spacing(px(6) as u32);
        flow.set_activate_on_single_click(true);
        flow.set_valign(gtk::Align::Start);
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_child(Some(&flow));
        scroll.set_vexpand(true);
        scroll.set_size_request(px(900), -1);
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        root.append(&scroll);
        root.add_css_class("launcher-panel");
        win.set_child(Some(&root));
        // like Launchpad: the icons sit straight on a tinted screen, no panel around them

        let l = Launcher(Rc::new(Inner { win, search, flow, apps: RefCell::new(Vec::new()), query: RefCell::new(String::new()), scroll, answer: answer.clone(), answer_icon, answer_title, answer_sub, ask: RefCell::new(Ask::None) }));
        l.reload();

        // search
        let me = l.clone();
        l.0.search.connect_search_changed(move |s| {
            *me.0.query.borrow_mut() = s.text().to_string().to_lowercase();
            me.0.flow.invalidate_filter();
            me.select_first_visible();
            me.update_answer(s.text().as_str());
        });
        l.0.win.connect_map(|_| OPEN.with(|o| o.set(true)));
        l.0.win.connect_unmap(|_| OPEN.with(|o| o.set(false)));
        let me = l.clone();
        l.0.flow.set_filter_func(move |child| {
            let q = me.0.query.borrow();
            if q.is_empty() {
                return true;
            }
            let apps = me.0.apps.borrow();
            match apps.get(child.index() as usize) {
                Some(a) => a.name.to_lowercase().contains(q.as_str()) || a.generic.to_lowercase().contains(q.as_str()) || a.keywords.to_lowercase().contains(q.as_str()),
                None => false,
            }
        });
        let me = l.clone();
        l.0.flow.connect_child_activated(move |_, child| me.launch_index(child.index() as usize));
        let me = l.clone();
        l.0.search.connect_activate(move |_| {
            // a sum or a command (">") wins over applications; a web search only when no application matches
            if me.run_answer() {
                return;
            }
            if let Some(c) = me.0.flow.selected_children().first() {
                me.launch_index(c.index() as usize);
            }
        });
        let me = l.clone();
        let tap = gtk::GestureClick::new();
        tap.connect_released(move |_, _, _, _| {
            me.run_answer();
        });
        answer.add_controller(tap);

        // keys: Escape closes; arrows move the selection; typing goes to the search field
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = l.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            use gtk::gdk::Key;
            match key {
                Key::Escape => {
                    me.hide();
                    glib::Propagation::Stop
                }
                Key::Down | Key::Up | Key::Left | Key::Right => {
                    me.move_selection(key);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        l.0.win.add_controller(keys);
        // a click on the empty glass closes the launcher
        let click = gtk::GestureClick::new();
        let me = l.clone();
        click.connect_released(move |g, _, x, y| {
            let w = g.widget();
            if let Some(w) = w {
                if let Some(picked) = w.pick(x, y, gtk::PickFlags::DEFAULT) {
                    if picked == w || picked.css_classes().iter().any(|c| c == "launcher-bg") {
                        me.hide();
                    }
                }
            }
        });
        l.0.win.add_controller(click);
        let me = l.clone();
        gio::AppInfoMonitor::get().connect_changed(move |_| me.reload());
        l
    }

    /// Re-read the installed applications; most used first, then alphabetical.
    pub fn reload(&self) {
        let mut apps: Vec<AppEntry> = catalog::all_apps().into_iter().filter(|a| a.available()).collect();
        let counts = use_counts();
        apps.sort_by(|a, b| {
            let ca = counts.get(&a.id).and_then(|v| v.as_i64()).unwrap_or(0);
            let cb = counts.get(&b.id).and_then(|v| v.as_i64()).unwrap_or(0);
            cb.cmp(&ca).then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        while let Some(c) = self.0.flow.first_child() {
            self.0.flow.remove(&c);
        }
        for a in &apps {
            let tile = gtk::Box::new(gtk::Orientation::Vertical, px(6));
            tile.add_css_class("app-tile");
            tile.append(&a.image(px(64)));
            let l = gtk::Label::new(Some(&a.name));
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            l.set_max_width_chars(14);
            l.add_css_class("tile-name");
            tile.append(&l);
            self.0.flow.append(&tile);
        }
        *self.0.apps.borrow_mut() = apps;
    }

    /// Shows the answer line for what is typed (a sum, a command or a web search) or hides it.
    fn update_answer(&self, raw: &str) {
        let q = raw.trim().to_lowercase();
        let any_app = q.is_empty() || self.0.apps.borrow().iter().any(|a| a.name.to_lowercase().contains(&q) || a.generic.to_lowercase().contains(&q) || a.keywords.to_lowercase().contains(&q));
        let a = ask::classify(raw, any_app);
        match &a {
            Ask::None => self.0.answer.set_visible(false),
            Ask::Calc(r) => {
                self.0.answer_icon.set_icon_name(Some("accessories-calculator"));
                self.0.answer_title.set_label(&format!("= {r}"));
                self.0.answer_sub.set_label("Press Return to copy the result");
                self.0.answer.set_visible(true);
            }
            Ask::Run(c) => {
                self.0.answer_icon.set_icon_name(Some("utilities-terminal"));
                self.0.answer_title.set_label(&format!("Run “{c}”"));
                self.0.answer_sub.set_label("Press Return to run this command");
                self.0.answer.set_visible(true);
            }
            Ask::Web(t) => {
                self.0.answer_icon.set_icon_name(Some("system-search"));
                self.0.answer_title.set_label(&format!("Search the web for “{t}”"));
                self.0.answer_sub.set_label("Press Return to open the search in your browser");
                self.0.answer.set_visible(true);
            }
        }
        *self.0.ask.borrow_mut() = a;
    }

    /// Carries out the answer line. Returns false when there is none.
    fn run_answer(&self) -> bool {
        let a = self.0.ask.borrow().clone();
        match a {
            Ask::None => false,
            Ask::Calc(r) => {
                if let Some(d) = gtk::gdk::Display::default() {
                    d.clipboard().set_text(&r);
                }
                self.hide();
                crate::shell::invoke(&format!("toast:Copied {r}"));
                true
            }
            Ask::Run(c) => {
                match glib::shell_parse_argv(c.as_str()) {
                    Ok(argv) => {
                        let v: Vec<String> = argv.iter().map(|s| s.to_string_lossy().into_owned()).collect();
                        self.hide();
                        if !config::spawn_vec(&v) {
                            crate::shell::invoke(&format!("toast:Cannot start {}", v[0]));
                        }
                    }
                    Err(_) => self.0.answer_sub.set_label("That command is not valid"),
                }
                true
            }
            Ask::Web(t) => {
                self.hide();
                config::spawn(&["xdg-open", &ask::web_url(&t)]);
                true
            }
        }
    }

    fn launch_index(&self, i: usize) {
        let a = self.0.apps.borrow().get(i).cloned();
        if let Some(a) = a {
            self.hide();
            count_use(&a.id);
            crate::shell::launch_app(&a, &[]);
        }
    }

    fn visible_indices(&self) -> Vec<i32> {
        let mut v = Vec::new();
        let mut c = self.0.flow.first_child();
        while let Some(w) = c {
            if let Some(fc) = w.downcast_ref::<gtk::FlowBoxChild>() {
                if fc.is_child_visible() && w.is_mapped() {
                    v.push(fc.index());
                } else if fc.is_child_visible() {
                    v.push(fc.index());
                }
            }
            c = w.next_sibling();
        }
        v
    }

    fn select_first_visible(&self) {
        let q = self.0.query.borrow().clone();
        let apps = self.0.apps.borrow();
        let idx = apps.iter().position(|a| q.is_empty() || a.name.to_lowercase().contains(&q) || a.generic.to_lowercase().contains(&q) || a.keywords.to_lowercase().contains(&q));
        drop(apps);
        if let Some(i) = idx {
            if let Some(c) = self.0.flow.child_at_index(i as i32) {
                self.0.flow.select_child(&c);
            }
        } else {
            self.0.flow.unselect_all();
        }
    }

    fn move_selection(&self, key: gtk::gdk::Key) {
        use gtk::gdk::Key;
        let vis = self.visible_indices();
        if vis.is_empty() {
            return;
        }
        let cur = self.0.flow.selected_children().first().map(|c| c.index());
        let pos = cur.and_then(|c| vis.iter().position(|v| *v == c)).unwrap_or(0) as i32;
        let per_line = ((self.0.scroll.width().max(px(900))) / px(112)).clamp(3, 8);
        let next = match key {
            Key::Left => pos - 1,
            Key::Right => pos + 1,
            Key::Up => pos - per_line,
            _ => pos + per_line,
        }
        .clamp(0, vis.len() as i32 - 1);
        if let Some(c) = self.0.flow.child_at_index(vis[next as usize]) {
            self.0.flow.select_child(&c);
            c.grab_focus();
            self.0.search.grab_focus();
        }
    }

    pub fn visible(&self) -> bool {
        self.0.win.is_visible()
    }

    pub fn show(&self) {
        self.0.search.set_text("");
        self.0.answer.set_visible(false);
        *self.0.ask.borrow_mut() = Ask::None;
        *self.0.query.borrow_mut() = String::new();
        self.0.flow.invalidate_filter();
        avyx_ui::motion::fade_in(&self.0.win, 170);
        self.0.win.present();
        self.0.search.grab_focus();
        self.select_first_visible();
    }

    /// Opens the launcher with `text` already typed into the search field (tests).
    pub fn show_with(&self, text: &str) {
        self.show();
        self.0.search.set_text(text);
        self.0.search.set_position(-1);
    }

    pub fn hide(&self) {
        if !self.0.win.is_visible() {
            return;
        }
        let w = self.0.win.clone();
        avyx_ui::motion::fade_out(&self.0.win, 130, move || {
            w.set_visible(false);
            w.set_opacity(1.0);
        });
    }

    pub fn toggle(&self) {
        if self.visible() {
            self.hide();
        } else {
            self.show();
        }
    }
}
