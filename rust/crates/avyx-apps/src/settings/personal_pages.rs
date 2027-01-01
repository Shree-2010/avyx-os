//! Wallpaper & Appearance, Personalization, Notifications, Applications and Dock pages.
use super::{ui, Ctx};
use avyx_core::apps;
use avyx_core::config::{data_dir, px, settings, spawn, wallpaper_path};
use avyx_ui::widgets::label;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn reload_shell() {
    spawn(&["avyx-ctl", "reload"]);
}

pub fn set_bool(key: &str, v: bool) {
    settings().lock().unwrap().set(key, serde_json::json!(v));
    reload_shell();
}

/// A number setting that every program reads fresh from the file (the liquid colour and wave), so no reload is asked for.
fn set_int(key: &str, v: i64) {
    settings().lock().unwrap().set(key, serde_json::json!(v));
}

fn is_picture(p: &std::path::Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| matches!(e.to_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp")).unwrap_or(false)
}

/// Light, Dark and Automatic as three thumbnails (Automatic: light from 07:00 to 19:00). Every desktop follows the choice (`avyx-appearance`).
fn appearance_picker() -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, px(14));
    row.set_margin_top(px(2));
    row.set_margin_bottom(px(6));
    let current = avyx_core::appearance::choice();
    let picks: Rc<RefCell<Vec<(&'static str, gtk::Button)>>> = Rc::new(RefCell::new(Vec::new()));
    for (id, name) in [("light", "Light"), ("dark", "Dark"), ("auto", "Automatic")] {
        let b = gtk::Button::new();
        b.add_css_class("appearance-pick");
        if id == current {
            b.add_css_class("sel");
        }
        let col = gtk::Box::new(gtk::Orientation::Vertical, px(6));
        let thumb = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        thumb.add_css_class("appearance-thumb");
        thumb.add_css_class(id);
        col.append(&thumb);
        let l = label(name, "");
        l.set_xalign(0.5);
        col.append(&l);
        b.set_child(Some(&col));
        let picks2 = picks.clone();
        b.connect_clicked(move |_| {
            settings().lock().unwrap().set("appearance", serde_json::json!(id));
            for (pid, pb) in picks2.borrow().iter() {
                if *pid == id {
                    pb.add_css_class("sel");
                } else {
                    pb.remove_css_class("sel");
                }
            }
            // GNOME, KDE Plasma and Xfce follow too (the AVYX programs and the AVYX Desktop read the setting themselves)
            spawn(&["avyx-appearance", "apply"]);
            reload_shell();
        });
        row.append(&b);
        picks.borrow_mut().push((id, b));
    }
    row.upcast()
}

/// The name shown for a wallpaper file (the tooltip of its picture in Settings).
fn wallpaper_title(p: &std::path::Path) -> String {
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    match stem.as_str() {
        "avyx" => "AVYX".to_string(),
        "waterfall" => "Waterfall".to_string(),
        "golden-hour" => "Golden Hour".to_string(),
        "daylight-hills" => "Daylight".to_string(),
        other => other
            .split(['-', '_'])
            .map(|w| {
                let mut c = w.chars();
                match c.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// The Liquid page: the look of the AVYX controls (sliders, switches, progress bars and ripples are made of liquid).
pub fn liquid(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Liquid");
    p.append(&ui::head("Liquid"));
    let c = ui::card();
    let (glass_on, ripples_on, wave, hue) = {
        let st = settings().lock().unwrap();
        (
            st.get_bool("glass", true),
            st.get_bool("liquid_ripples", true),
            st.get_i64("liquid_wave", avyx_core::liquid::DEFAULT_WAVE as i64),
            st.get_i64("liquid_hue", avyx_core::liquid::DEFAULT_HUE as i64),
        )
    };
    c.append(&ui::switch_row("AVYX Liquid", "Liquid panels (dock, menus, launcher, windows) that bend what is behind them along their edge. It needs the graphics driver of a real graphics chip, and a slow computer may run smoother with it off. Takes effect at the next sign-in.", glass_on, |v| set_bool("glass", v)));
    c.append(&ui::switch_row("Ripples", "A ripple spreads from every click.", ripples_on, |v| {
        settings().lock().unwrap().set("liquid_ripples", serde_json::json!(v));
    }));
    let s = ui::slider(0.0, 100.0, 5.0, wave as f64, |v| set_int("liquid_wave", v as i64));
    c.append(&ui::row("Wave", "How lively the liquid moves in sliders, switches, progress bars and ripples. At 0 everything keeps still.", Some(s.upcast_ref())));
    let s = ui::slider(0.0, 355.0, 5.0, hue as f64, |v| set_int("liquid_hue", v as i64));
    c.append(&ui::row("Liquid colour", "The colour of the liquid. It is also the accent colour of the AVYX programs.", Some(s.upcast_ref())));
    p.append(&c);

    // a preview: what the controls look like, and a slider to drag to see the surface slosh
    p.append(&ui::head("Preview"));
    let c = ui::card();
    let demo = avyx_ui::liquid::slider(0.0, 100.0, 1.0, 62.0);
    demo.set_width_request(px(240));
    c.append(&ui::row("Slider", "Drag it: the surface sloshes and the droplet stretches.", Some(demo.root.upcast_ref())));
    c.append(&ui::switch_row("Switch", "A droplet; the liquid floods the tube from it.", true, |_| {}));
    let bar = avyx_ui::liquid::progress();
    bar.set_fraction(0.65);
    bar.set_size_request(px(240), px(18));
    c.append(&ui::row("Progress bar", "Liquid whose surface keeps moving.", Some(bar.root.upcast_ref())));
    p.append(&c);
    p.upcast()
}

pub fn wallpaper(ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Wallpaper & Appearance");
    p.append(&ui::head("Appearance"));
    p.append(&appearance_picker());
    p.append(&ui::head("Wallpaper"));
    let dir = data_dir().join("wallpapers");
    // the real files only: `default.jpg` is a link to the wallpaper the image was built with, listing it would show that picture twice
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().filter(|e| !e.file_type().map(|t| t.is_symlink()).unwrap_or(false)).map(|e| e.path()).filter(|p| is_picture(p)).collect())
        .unwrap_or_default();
    // the default first, then the others by name
    let default_real = std::fs::canonicalize(dir.join("default.jpg")).ok();
    files.sort_by_key(|p| (std::fs::canonicalize(p).ok() != default_real, p.clone()));
    let current = wallpaper_path().and_then(|p| std::fs::canonicalize(p).ok());
    let flow = gtk::FlowBox::new();
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_max_children_per_line(4);
    flow.set_column_spacing(px(10) as u32);
    flow.set_row_spacing(px(10) as u32);
    flow.set_homogeneous(true);
    let buttons: Rc<RefCell<Vec<(PathBuf, gtk::Button)>>> = Rc::new(RefCell::new(Vec::new()));

    let choose: Rc<dyn Fn(PathBuf)> = {
        let buttons = buttons.clone();
        Rc::new(move |path: PathBuf| {
            settings().lock().unwrap().set("wallpaper", serde_json::json!(path.to_string_lossy()));
            for (bp, b) in buttons.borrow().iter() {
                if *bp == path {
                    b.add_css_class("sel");
                } else {
                    b.remove_css_class("sel");
                }
            }
            reload_shell();
        })
    };
    let (tw, th) = (px(150), px(94));
    for f in &files {
        let b = gtk::Button::new();
        b.add_css_class("wall-pick");
        b.set_tooltip_text(Some(&wallpaper_title(f)));
        if std::fs::canonicalize(f).ok() == current {
            b.add_css_class("sel");
        }
        // decoded at thumbnail size, so many wallpapers do not cost much memory
        match gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(f, tw * 2, th * 2, true) {
            Ok(pb) => {
                let pic = gtk::Picture::for_paintable(&gtk::gdk::Texture::for_pixbuf(&pb));
                pic.set_content_fit(gtk::ContentFit::Cover);
                pic.set_size_request(tw, th);
                pic.set_can_shrink(true);
                b.set_child(Some(&pic));
            }
            Err(_) => b.set_child(Some(&label(&f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), ""))),
        }
        let (ch, fp) = (choose.clone(), f.clone());
        b.connect_clicked(move |_| ch(fp.clone()));
        flow.append(&b);
        buttons.borrow_mut().push((f.clone(), b));
    }
    p.append(&flow);

    let own = crate::button("Choose your own picture…", "");
    own.set_halign(gtk::Align::Start);
    own.set_margin_top(px(8));
    let (ctx2, ch) = (ctx.clone(), choose.clone());
    own.connect_clicked(move |_| {
        let dlg = gtk::FileDialog::new();
        dlg.set_title("Choose a wallpaper");
        let f = gtk::FileFilter::new();
        f.set_name(Some("Pictures"));
        f.add_mime_type("image/*");
        let fl = gio::ListStore::new::<gtk::FileFilter>();
        fl.append(&f);
        dlg.set_filters(Some(&fl));
        let ch = ch.clone();
        dlg.open(Some(&ctx2.win), gio::Cancellable::NONE, move |r| {
            if let Some(path) = r.ok().and_then(|f| f.path()) {
                ch(path);
            }
        });
    });
    p.append(&own);

    p.append(&ui::head("Icons"));
    let c = ui::card();
    let themes = avyx_ui::theme::installed_icon_themes();
    let names: Vec<&str> = themes.iter().map(|s| s.as_str()).collect();
    let cur = avyx_ui::theme::current_icon_theme();
    let idx = themes.iter().position(|t| *t == cur).unwrap_or(0) as u32;
    let th = themes.clone();
    let d = ui::dropdown(&names, idx, move |i| {
        if let Some(t) = th.get(i as usize) {
            settings().lock().unwrap().set("icon_theme", serde_json::json!(t));
            // programs that start later (and every GTK program of this user) use the chosen pack; the desktop switches now
            super::write_gtk_icon_theme(t);
            reload_shell();
        }
    });
    c.append(&ui::row("Icon pack", "MacTahoe is the default. AVYX Aura is the pack AVYX\u{2019}s own applications are drawn in. More packs (Papirus, Breeze) can be installed from the AVYX Store; a pack you own can be copied into the folder .local/share/icons in your home folder and appears here.", Some(d.upcast_ref())));
    c.append(&mactahoe_row(themes.iter().any(|t| t == super::icon_pack::NAME)));
    p.append(&c);

    p.append(&ui::head("Desktop widgets"));
    let c = ui::card();
    let (wc, wcal, wb, ws) = {
        let st = settings().lock().unwrap();
        (st.get_bool("widget_clock", true), st.get_bool("widget_calendar", true), st.get_bool("widget_battery", true), st.get_bool("widget_system", false))
    };
    c.append(&ui::switch_row("Clock", "An analogue clock with the city of your time zone.", wc, |v| set_bool("widget_clock", v)));
    c.append(&ui::switch_row("Calendar", "The current month with today highlighted.", wcal, |v| set_bool("widget_calendar", v)));
    c.append(&ui::switch_row("Battery", "Charge level of the battery. Only shown on computers that have one.", wb, |v| set_bool("widget_battery", v)));
    c.append(&ui::switch_row("System", "Processor load, memory in use and how long the computer has been running.", ws, |v| set_bool("widget_system", v)));
    p.append(&c);
    p.upcast()
}

/// The row for the MacTahoe icon pack. It is part of the system image ("Installed"); the download is only there for a
/// system from which the pack was removed.
fn mactahoe_row(installed: bool) -> gtk::Box {
    let ctl = gtk::Box::new(gtk::Orientation::Vertical, px(4));
    ctl.set_halign(gtk::Align::End);
    let b = crate::button(if installed { "Installed" } else { "Download" }, "");
    b.set_sensitive(!installed);
    b.set_halign(gtk::Align::End);
    let status = label("", "dim-label");
    status.set_wrap(true);
    status.set_max_width_chars(34);
    status.set_xalign(1.0);
    ctl.append(&b);
    ctl.append(&status);
    let st = status.clone();
    b.connect_clicked(move |b| {
        b.set_sensitive(false);
        b.set_label("Downloading…");
        st.set_text("About 100 MB; this takes a minute or two.");
        let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
        let dir = avyx_core::config::home().join(".local/share/icons");
        std::thread::spawn(move || {
            let _ = tx.send_blocking(super::icon_pack::install_mactahoe(&dir));
        });
        let (b, st) = (b.clone(), st.clone());
        glib::spawn_future_local(async move {
            match rx.recv().await {
                Ok(Ok(())) => {
                    settings().lock().unwrap().set("icon_theme", serde_json::json!(super::icon_pack::NAME));
                    super::write_gtk_icon_theme(super::icon_pack::NAME);
                    b.set_label("Installed");
                    st.set_text("MacTahoe is now your icon pack. Open this page again to see it in the list.");
                    reload_shell();
                }
                Ok(Err(e)) => {
                    b.set_label("Try again");
                    b.set_sensitive(true);
                    st.set_text(&e);
                }
                Err(_) => {
                    b.set_label("Try again");
                    b.set_sensitive(true);
                    st.set_text("The download stopped unexpectedly.");
                }
            }
        });
    });
    ui::row(
        "MacTahoe icon pack (optional download)",
        "A macOS-style icon pack by vinceliuice (GPL-3.0), downloaded from github.com/vinceliuice/MacTahoe-icon-theme and installed for you only. It imitates macOS, including Apple's logo and Apple's own app icons, which are Apple's trademarks; AVYX is not affiliated with Apple and does not include the pack in the system image.",
        Some(ctl.upcast_ref()),
    )
}

pub fn personalization(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Personalization");
    p.append(&ui::head("Lock screen"));
    let c = ui::card();
    let on = settings().lock().unwrap().get_bool("lock_at_start", true);
    c.append(&ui::switch_row("Ask for the password when the desktop starts", "Shows the lock screen right after sign-in. Keep this on when the computer signs in automatically.", on, |v| set_bool("lock_at_start", v)));
    p.append(&c);

    p.append(&ui::head("Reset"));
    let c = ui::card();
    let b = crate::button("Reset", "danger");
    b.connect_clicked(|_| {
        {
            let mut s = settings().lock().unwrap();
            for k in ["wallpaper", "ui_scale", "magnify", "clock24", "lock_at_start", "dnd", "dock_pinned", "dock_autohide", "ask_pill", "appearance", "widget_clock", "widget_calendar", "widget_battery", "widget_system"] {
                s.remove(k);
            }
        }
        reload_shell();
    });
    c.append(&ui::row("Reset personalization", "Wallpaper, dock, clock format, notifications mode and interface size go back to the defaults. Your files and accounts are not touched.", Some(b.upcast_ref())));
    p.append(&c);
    p.upcast()
}

pub fn notifications(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Notifications");
    let c = ui::card();
    let on = settings().lock().unwrap().get_bool("dnd", false);
    c.append(&ui::switch_row("Do Not Disturb", "Notifications are collected in the notification panel but do not pop up.", on, |v| set_bool("dnd", v)));
    p.append(&c);
    p.upcast()
}

fn pretty(ai: &gio::AppInfo) -> String {
    ai.display_name().to_string()
}

pub fn applications(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Applications");
    p.append(&ui::head("Default applications"));
    let c = ui::card();
    let kinds: &[(&str, &[&str])] = &[
        ("Web browser", &["x-scheme-handler/https", "x-scheme-handler/http", "text/html"]),
        ("Folders", &["inode/directory"]),
        ("Text files", &["text/plain", "text/markdown", "application/json"]),
        ("Pictures", &["image/png", "image/jpeg", "image/gif", "image/svg+xml", "image/webp"]),
        ("Videos", &["video/mp4", "video/x-matroska", "video/webm"]),
        ("Music", &["audio/mpeg", "audio/flac", "audio/ogg"]),
    ];
    for (name, mimes) in kinds {
        let apps = gio::AppInfo::recommended_for_type(mimes[0]);
        if apps.is_empty() {
            c.append(&ui::value_row(name, "no application installed"));
            continue;
        }
        let names: Vec<String> = apps.iter().map(pretty).collect();
        let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        let cur = gio::AppInfo::default_for_type(mimes[0], false).and_then(|d| apps.iter().position(|a| a.id() == d.id())).unwrap_or(0) as u32;
        let mimes: Vec<String> = mimes.iter().map(|m| m.to_string()).collect();
        let apps2 = apps.clone();
        let d = ui::dropdown(&refs, cur, move |i| {
            if let Some(app) = apps2.get(i as usize) {
                for m in &mimes {
                    let _ = app.set_as_default_for_type(m);
                }
            }
        });
        c.append(&ui::row(name, "", Some(d.upcast_ref())));
    }
    p.append(&c);

    p.append(&ui::head("Installed"));
    let c = ui::card();
    let all = avyx_ui::catalog::all_apps();
    c.append(&ui::value_row("Applications", &format!("{} installed", all.len())));
    p.append(&c);
    p.append(&ui::note("To add or remove applications, open the Store."));
    p.upcast()
}

pub fn dock(_ctx: &Rc<Ctx>) -> gtk::Widget {
    let p = ui::page("Dock & Menu Bar");
    p.append(&ui::head("Dock"));
    let c = ui::card();
    let on = settings().lock().unwrap().get_bool("magnify", true);
    c.append(&ui::switch_row("Magnify icons under the pointer", "", on, |v| set_bool("magnify", v)));
    let hide_dock = settings().lock().unwrap().get_bool("dock_autohide", true);
    c.append(&ui::switch_row("Hide the Dock automatically", "The Dock fades away when you are not using it. Move the pointer to the bottom edge of the screen to bring it back. The menu bar at the top always stays.", hide_dock, |v| set_bool("dock_autohide", v)));
    p.append(&c);

    p.append(&ui::head("Menu bar"));
    let c = ui::card();
    let pill = settings().lock().unwrap().get_bool("ask_pill", true);
    c.append(&ui::switch_row("Show Search or Ask under the menu bar", "A liquid capsule at the top centre of the screen. Click it to search applications, work out a sum, run a command (start with >) or search the web. Its microphone button switches the microphone on and off; there is no voice assistant.", pill, |v| set_bool("ask_pill", v)));
    p.append(&c);

    p.append(&ui::head("Pinned applications"));
    let holder = ui::card();
    let fill: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let f: Rc<dyn Fn()> = {
        let (holder, fill) = (holder.clone(), fill.clone());
        Rc::new(move || {
            while let Some(c) = holder.first_child() {
                holder.remove(&c);
            }
            let pinned: Vec<String> = settings().lock().unwrap().get_list("dock_pinned").unwrap_or_else(|| apps::DEFAULT_DOCK.iter().map(|s| s.to_string()).collect());
            for id in pinned.iter().filter(|i| i.as_str() != "launcher" && i.as_str() != "|") {
                let name = avyx_ui::catalog::find(id).map(|e| e.name.clone()).unwrap_or_else(|| id.clone());
                let b = crate::button("Unpin", "");
                let (id2, fill, pinned2) = (id.clone(), fill.clone(), pinned.clone());
                b.connect_clicked(move |_| {
                    let v: Vec<serde_json::Value> = pinned2.iter().filter(|x| **x != id2).map(|x| serde_json::json!(x)).collect();
                    settings().lock().unwrap().set("dock_pinned", serde_json::Value::Array(v));
                    reload_shell();
                    if let Some(f) = fill.borrow().as_ref() {
                        f();
                    }
                });
                holder.append(&ui::row(&name, "", Some(b.upcast_ref())));
            }
        })
    };
    *fill.borrow_mut() = Some(f.clone());
    f();
    p.append(&holder);
    p.append(&ui::note("Right-click an icon in the dock to pin it, or drag icons to change their order."));
    let reset = crate::button("Restore the default dock", "");
    reset.set_halign(gtk::Align::Start);
    reset.connect_clicked(move |_| {
        settings().lock().unwrap().remove("dock_pinned");
        reload_shell();
        f();
    });
    p.append(&reset);
    p.upcast()
}
