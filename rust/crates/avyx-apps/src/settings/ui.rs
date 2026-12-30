//! Building blocks shared by the Settings pages.
use avyx_core::config::px;
use avyx_ui::widgets::label;
use gtk::glib;
use gtk::prelude::*;

pub fn page(title_text: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, px(8));
    b.add_css_class("set-page");
    let t = label(title_text, "set-title");
    b.append(&t);
    b
}

pub fn head(text: &str) -> gtk::Label {
    label(text, "set-head")
}

pub fn card() -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
    b.add_css_class("set-card");
    b
}

pub fn note(text: &str) -> gtk::Label {
    let l = label(text, "set-hint");
    l.set_wrap(true);
    l.set_xalign(0.0);
    l.set_margin_start(px(4));
    l
}

/// One row: name and a small hint on the left, the control on the right.
pub fn row(name: &str, hint: &str, control: Option<&gtk::Widget>) -> gtk::Box {
    let r = gtk::Box::new(gtk::Orientation::Horizontal, px(14));
    r.add_css_class("set-row");
    let left = gtk::Box::new(gtk::Orientation::Vertical, px(2));
    left.set_hexpand(true);
    left.set_valign(gtk::Align::Center);
    let n = label(name, "set-name");
    n.set_wrap(true);
    left.append(&n);
    if !hint.is_empty() {
        let h = label(hint, "set-hint");
        h.set_wrap(true);
        h.set_xalign(0.0);
        left.append(&h);
    }
    r.append(&left);
    if let Some(c) = control {
        c.set_valign(gtk::Align::Center);
        r.append(c);
    }
    r
}

pub fn value_row(name: &str, value: &str) -> gtk::Box {
    let v = label(value, "set-hint");
    v.set_selectable(true);
    v.set_wrap(true);
    v.set_xalign(1.0);
    v.set_max_width_chars(48);
    row(name, "", Some(v.upcast_ref()))
}

/// A row with a switch made of liquid (a droplet that floods its tube).
pub fn switch_row(name: &str, hint: &str, active: bool, on_change: impl Fn(bool) + 'static) -> gtk::Box {
    let sw = avyx_ui::liquid::switch(active);
    sw.connect_state_set(move |_, s| {
        on_change(s);
        glib::Propagation::Proceed
    });
    row(name, hint, Some(sw.root.upcast_ref()))
}

/// A slider made of liquid: its surface is a wave that sloshes when the value changes, its end is a droplet.
pub fn slider(min: f64, max: f64, step: f64, value: f64, on_change: impl Fn(f64) + 'static) -> gtk::Overlay {
    let s = avyx_ui::liquid::slider(min, max, step, value);
    s.set_width_request(px(240));
    s.connect_value_changed(move |s| on_change(s.value()));
    s.root.clone()
}

pub fn dropdown(items: &[&str], selected: u32, on_change: impl Fn(u32) + 'static) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(items);
    d.set_selected(selected);
    d.connect_selected_notify(move |d| on_change(d.selected()));
    d
}

/// A status line that can be coloured: class is "set-ok", "set-warn" or "set-bad".
pub fn status(text: &str, class: &str) -> gtk::Label {
    let l = label(text, class);
    l.set_xalign(1.0);
    l.set_wrap(true);
    l
}

/// A small modal dialog asking for one line of text (or a secret).
pub fn ask(win: &gtk::ApplicationWindow, title: &str, prompt: &str, secret: bool, ok_label: &str, done: impl Fn(String) + 'static) {
    let w = gtk::Window::builder().transient_for(win).modal(true).title(title).default_width(px(400)).resizable(false).build();
    w.add_css_class("avyx-app");
    w.add_css_class("dialog");
    let b = gtk::Box::new(gtk::Orientation::Vertical, px(12));
    b.set_margin_top(px(18));
    b.set_margin_bottom(px(18));
    b.set_margin_start(px(20));
    b.set_margin_end(px(20));
    b.append(&label(title, "dlg-title"));
    if !prompt.is_empty() {
        let p = label(prompt, "set-hint");
        p.set_wrap(true);
        b.append(&p);
    }
    let entry: gtk::Widget = if secret {
        let e = gtk::PasswordEntry::builder().show_peek_icon(true).build();
        e.add_css_class("field");
        e.upcast()
    } else {
        let e = gtk::Entry::new();
        e.add_css_class("field");
        e.upcast()
    };
    b.append(&entry);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
    row.set_halign(gtk::Align::End);
    let cancel = crate::button("Cancel", "");
    let ok = crate::button(ok_label, "primary");
    row.append(&cancel);
    row.append(&ok);
    b.append(&row);
    w.set_child(Some(&b));
    let w1 = w.clone();
    cancel.connect_clicked(move |_| w1.close());
    let text_of = {
        let entry = entry.clone();
        move || -> String { entry.dynamic_cast_ref::<gtk::Editable>().map(|e| e.text().to_string()).unwrap_or_default() }
    };
    let done = std::rc::Rc::new(done);
    let (w2, d2, t2) = (w.clone(), done.clone(), text_of.clone());
    ok.connect_clicked(move |_| {
        (*d2)(t2());
        w2.close();
    });
    if let Some(ed) = entry.dynamic_cast_ref::<gtk::Editable>() {
        let (w3, d3) = (w.clone(), done);
        let t3 = text_of;
        // Enter in the field confirms
        if let Some(e) = entry.dynamic_cast_ref::<gtk::PasswordEntry>() {
            e.connect_activate(move |_| {
                (*d3)(t3());
                w3.close();
            });
        } else if let Some(e) = entry.dynamic_cast_ref::<gtk::Entry>() {
            e.connect_activate(move |_| {
                (*d3)(t3());
                w3.close();
            });
        }
        let _ = ed;
    }
    w.present();
    entry.grab_focus();
}

/// Runs `f` in the background and reports `msg_ok` / the error in a status label.
pub fn report(label: &gtk::Label, r: Result<String, String>, ok_text: &str) {
    match r {
        Ok(_) => {
            label.remove_css_class("set-bad");
            label.add_css_class("set-ok");
            label.set_text(ok_text);
        }
        Err(e) => {
            label.remove_css_class("set-ok");
            label.add_css_class("set-bad");
            label.set_text(&e);
        }
    }
}
