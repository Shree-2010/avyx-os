//! The menus of the top bar. Like the menu bar of a desktop where the bar belongs to the application in front, the
//! menus change with the active window: the AVYX menu (left of everything) and the bold application menu are always
//! there, the menus after them are the ones of the application.
//!
//! Every item is a shell command (see `Shell::invoke`). `act:<name>` calls an action of the application in front: the
//! AVYX applications export their actions on the session bus under their application id, and the shell activates
//! them there. Only the applications that really export an action (Store, Files, Settings) get items that use it; every
//! other window has the generic menus that work through the window manager.
use avyx_ui::widgets::{mi, MenuItem};

pub type Items = Vec<Option<MenuItem>>;
pub type Menu = (&'static str, Items);

/// Pages of the Settings application, in the order of its sidebar (the Go menu of Settings).
const SETTINGS_PAGES: &[(&str, &str)] = &[
    ("wifi", "Wi-Fi & Network"),
    ("bluetooth", "Bluetooth"),
    ("display", "Display"),
    ("wallpaper", "Wallpaper & Appearance"),
    ("personalization", "Personalization"),
    ("sound", "Sound"),
    ("keyboard", "Keyboard"),
    ("mouse", "Mouse & Touchpad"),
    ("notifications", "Notifications"),
    ("power", "Power & Battery"),
    ("apps", "Applications"),
    ("dock", "Dock & Menu Bar"),
    ("datetime", "Date & Time"),
    ("language", "Language & Region"),
    ("users", "Users & Accounts"),
    ("privacy", "Privacy & Security"),
    ("firewall", "Firewall"),
    ("encryption", "Encryption"),
    ("about", "System Information"),
];

/// True for the applications of AVYX OS itself (their window class starts with org.avyx.).
pub fn is_avyx(app_id: &str) -> bool {
    app_id.to_lowercase().starts_with("org.avyx.")
}

/// The AVYX menu: the menu behind the logo at the left end of the bar.
pub fn avyx_menu() -> Items {
    vec![
        mi("About AVYX OS", "about", ""),
        None,
        mi("System Settings…", "settings", ""),
        mi("App Store…", "open:store", ""),
        None,
        mi("Force Quit…", "open:monitor", ""),
        None,
        mi("Sleep", "suspend", ""),
        mi("Restart…", "reboot", ""),
        mi("Shut Down…", "poweroff", ""),
        None,
        mi("Lock Screen", "lock", "Super+L"),
        mi("Log Out…", "logout", ""),
    ]
}

/// The bold application menu next to the logo. `name` is the display name of the application ("Desktop" when no
/// window has the focus).
pub fn app_menu(app_id: &str, name: &str) -> Items {
    if app_id.is_empty() {
        return vec![mi("About AVYX OS", "about", ""), None, mi("System Settings…", "settings", ""), mi("Run…", "run", "Super+R"), mi("Search Applications", "launcher", "Super")];
    }
    let mut v: Items = Vec::new();
    if is_avyx(app_id) {
        v.push(mi("About AVYX OS", "about", ""));
        v.push(None);
    }
    v.push(mi(&format!("Hide {name}"), "apphide", ""));
    v.push(mi(&format!("Quit {name}"), "appquit", ""));
    v
}

fn close_item() -> Option<MenuItem> {
    mi("Close Window", "window:close", "Alt+F4")
}

fn window_menu() -> Menu {
    ("Window", vec![mi("Minimise", "window:minimize", ""), mi("Zoom", "window:maximize", ""), None, close_item()])
}

fn help_menu() -> Menu {
    ("Help", vec![mi("Search Applications", "launcher", "Super"), mi("Keyboard Shortcuts", "shortcuts", ""), None, mi("About AVYX OS", "about", "")])
}

fn folder_items() -> Items {
    vec![
        mi("Home", "path:~", ""),
        mi("Desktop", "path:~/Desktop", ""),
        mi("Documents", "path:~/Documents", ""),
        mi("Downloads", "path:~/Downloads", ""),
        mi("Pictures", "path:~/Pictures", ""),
        mi("Music", "path:~/Music", ""),
        mi("Videos", "path:~/Videos", ""),
    ]
}

/// The menus after the application menu for the application in front (`app_id` is "" when there is none).
pub fn menus_for(app_id: &str) -> Vec<Menu> {
    match app_id.to_lowercase().as_str() {
        "" => {
            let mut go = folder_items();
            go.push(None);
            go.push(mi("Trash", "path:trash:///", ""));
            vec![
                ("File", vec![mi("Open Home Folder", "path:~", ""), mi("Open Terminal", "open:terminal", ""), mi("Run…", "run", "Super+R")]),
                ("Go", go),
                help_menu(),
            ]
        }
        "org.avyx.store" => vec![
            ("File", vec![mi("Refresh the List", "act:refresh", ""), mi("Open Flathub", "act:flathub", ""), None, close_item()]),
            ("Edit", vec![mi("Find", "act:find", "")]),
            ("View", vec![mi("Show All Applications", "act:show-all", "")]),
            window_menu(),
            help_menu(),
        ],
        "org.avyx.files" => {
            let mut go = vec![mi("Back", "act:back", ""), mi("Forward", "act:forward", ""), mi("Enclosing Folder", "act:go-up", ""), None];
            for (label, name) in [("Home", "go-home"), ("Desktop", "go-desktop"), ("Documents", "go-documents"), ("Downloads", "go-downloads"), ("Pictures", "go-pictures"), ("Music", "go-music"), ("Videos", "go-videos")] {
                go.push(mi(label, &format!("act:{name}"), ""));
            }
            go.push(None);
            go.push(mi("Computer", "act:go-root", ""));
            vec![
                ("File", vec![mi("New Folder", "act:new-folder", ""), mi("Open", "act:open", ""), mi("Rename…", "act:rename", ""), None, mi("Move to Trash", "act:trash", ""), None, close_item()]),
                ("Edit", vec![mi("Copy", "act:copy", ""), mi("Cut", "act:cut", ""), mi("Paste", "act:paste", ""), None, mi("Find", "act:find", "")]),
                ("View", vec![mi("Show Hidden Files", "act:toggle-hidden", ""), mi("Refresh", "act:refresh", "")]),
                ("Go", go),
                window_menu(),
                help_menu(),
            ]
        }
        "org.avyx.settings" => {
            let go: Items = SETTINGS_PAGES.iter().map(|(id, title)| mi(title, &format!("act:go-{id}"), "")).collect();
            vec![("File", vec![close_item()]), ("Go", go), window_menu(), help_menu()]
        }
        _ => vec![("File", vec![close_item()]), window_menu(), help_menu()],
    }
}
