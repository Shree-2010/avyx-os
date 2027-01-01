//! The user's GTK 3 and GTK 4 settings files (`~/.config/gtk-3.0|4.0/settings.ini` and `gtk.css`), written by AVYX so that programs
//! that read these files (Brave's dialogs, Flatpak programs, GNOME programs on another desktop) follow Light and Dark and draw their
//! window buttons as traffic lights. Free of GTK itself: the AVYX shell, Settings and `avyx-appearance` all call it.

/// The marker that says a `gtk.css` was written by AVYX (a file without it belongs to the person and is never touched).
pub const GTK_CSS_MARK: &str = "/* AVYX window buttons";

/// Traffic-light window buttons for programs that draw their own title bar with GTK 4 / libadwaita (GNOME programs,
/// Flatpak programs): round 12 px dots (the size of a Mac's) (drawn as a gradient, so that they stay round whatever size the program gives the button) in red, yellow and green on the left, a symbol that appears while the pointer is
/// over the group, grey while the window is not in front.
pub const GTK4_BUTTONS_CSS: &str = r#"/* AVYX window buttons (written by AVYX OS; delete this file to get the program's own buttons back) */
windowcontrols button.close, windowcontrols button.minimize, windowcontrols button.maximize,
windowcontrols button.close:hover, windowcontrols button.minimize:hover, windowcontrols button.maximize:hover,
windowcontrols button.close:active, windowcontrols button.minimize:active, windowcontrols button.maximize:active {
  min-width: 12px; min-height: 12px; padding: 0; margin: 0 4px; border: none; border-radius: 0;
  box-shadow: none; background-color: transparent;
}
windowcontrols button.close { background-image: radial-gradient(circle closest-side, #ff5f57 0px, #ff5f57 5.2px, #df443d 5.6px, rgba(0,0,0,0) 6px); }
windowcontrols button.minimize { background-image: radial-gradient(circle closest-side, #febc2e 0px, #febc2e 5.2px, #dea022 5.6px, rgba(0,0,0,0) 6px); }
windowcontrols button.maximize { background-image: radial-gradient(circle closest-side, #28c840 0px, #28c840 5.2px, #1aa92a 5.6px, rgba(0,0,0,0) 6px); }
windowcontrols button image, windowcontrols button:hover image { opacity: 0; color: rgba(0,0,0,0.6); -gtk-icon-size: 8px;
  padding: 0; margin: 0; min-width: 0; min-height: 0; background: none; box-shadow: none; }
windowcontrols:hover button image { opacity: 1; }
window:backdrop windowcontrols button.close, window:backdrop windowcontrols button.minimize, window:backdrop windowcontrols button.maximize { background-image: radial-gradient(circle closest-side, #d4d4d8 0px, #d4d4d8 5.2px, #bdbdc2 5.6px, rgba(0,0,0,0) 6px); }
"#;

/// The same for programs that use GTK 3 (headerbar and title bar buttons).
pub const GTK3_BUTTONS_CSS: &str = r#"/* AVYX window buttons (written by AVYX OS; delete this file to get the program's own buttons back) */
headerbar button.titlebutton, .titlebar button.titlebutton, headerbar button.titlebutton:hover, .titlebar button.titlebutton:hover, headerbar button.titlebutton:active, .titlebar button.titlebutton:active {
  min-width: 12px; min-height: 12px; padding: 0; margin: 0 4px; border: none; border-radius: 0;
  box-shadow: none; background-color: transparent;
}
headerbar button.titlebutton.close, .titlebar button.titlebutton.close { background-image: radial-gradient(circle closest-side, #ff5f57 0px, #ff5f57 5.2px, #df443d 5.6px, rgba(0,0,0,0) 6px); }
headerbar button.titlebutton.minimize, .titlebar button.titlebutton.minimize { background-image: radial-gradient(circle closest-side, #febc2e 0px, #febc2e 5.2px, #dea022 5.6px, rgba(0,0,0,0) 6px); }
headerbar button.titlebutton.maximize, .titlebar button.titlebutton.maximize { background-image: radial-gradient(circle closest-side, #28c840 0px, #28c840 5.2px, #1aa92a 5.6px, rgba(0,0,0,0) 6px); }
headerbar button.titlebutton image, .titlebar button.titlebutton image { opacity: 0; color: rgba(0,0,0,0.6); padding: 0; margin: 0; min-width: 0; min-height: 0; background: none; box-shadow: none; }
headerbar button.titlebutton:hover image, .titlebar button.titlebutton:hover image { opacity: 1; }
headerbar:backdrop button.titlebutton, .titlebar:backdrop button.titlebutton { background-image: radial-gradient(circle closest-side, #d4d4d8 0px, #d4d4d8 5.2px, #bdbdc2 5.6px, rgba(0,0,0,0) 6px); }
"#;

/// Writes the settings that other programs read from the user's GTK 3 and GTK 4 files, keeping every other line:
/// `gtk-application-prefer-dark-theme` (so that Brave's dialogs and Flatpak programs follow Light and Dark),
/// `gtk-decoration-layout` (close, minimise, zoom on the left, as on a Mac) and, when `theme` is given, `gtk-theme-name`
/// (KDE Plasma and Xfce read the theme of GTK programs from here); and the style sheet that draws the window buttons of
/// programs with their own title bar as traffic lights. A `gtk.css` that the person wrote is left alone.
pub fn sync(dark: bool, theme: Option<&str>) {
    let mut want = vec![
        format!("gtk-application-prefer-dark-theme={}", if dark { 1 } else { 0 }),
        "gtk-decoration-layout=close,minimize,maximize:".to_string(),
    ];
    if let Some(t) = theme {
        want.push(format!("gtk-theme-name={t}"));
    }
    for (v, css) in [("gtk-3.0", GTK3_BUTTONS_CSS), ("gtk-4.0", GTK4_BUTTONS_CSS)] {
        let dir = crate::config::home().join(".config").join(v);
        let file = dir.join("settings.ini");
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        if !want.iter().all(|w| old.lines().any(|l| l.trim() == w)) {
            let keys: Vec<&str> = want.iter().map(|w| w.split('=').next().unwrap_or("")).collect();
            let mut lines: Vec<String> = old.lines().filter(|l| !keys.iter().any(|k| l.trim_start().starts_with(k))).map(|l| l.to_string()).collect();
            let at = match lines.iter().position(|l| l.trim() == "[Settings]") {
                Some(i) => i + 1,
                None => {
                    lines.insert(0, "[Settings]".to_string());
                    1
                }
            };
            for (n, w) in want.iter().enumerate() {
                lines.insert(at + n, w.clone());
            }
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(&file, lines.join("\n") + "\n");
        }
        let css_file = dir.join("gtk.css");
        let existing = std::fs::read_to_string(&css_file).unwrap_or_default();
        if (existing.trim().is_empty() || existing.contains(GTK_CSS_MARK)) && existing != css {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(&css_file, css);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_is_in_both_style_sheets() {
        assert!(GTK3_BUTTONS_CSS.contains(GTK_CSS_MARK));
        assert!(GTK4_BUTTONS_CSS.contains(GTK_CSS_MARK));
    }
}
