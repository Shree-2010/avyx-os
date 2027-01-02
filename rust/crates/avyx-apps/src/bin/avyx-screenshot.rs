//! AVYX Screenshot: whole screen or a selected area (grim + slurp; on the Xfce desktop, which runs on X11, the screenshot tool of Xfce),
//! optional delay. The picture is saved to ~/Pictures/Screenshots and copied to the clipboard.
//! `avyx-screenshot --screen` / `--area` capture immediately.
use avyx_apps::{args, button, run};
use avyx_core::config::{home, px};
use avyx_ui::widgets::{bg, label};
use gtk::glib;
use gtk::prelude::*;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;

fn stamp() -> String {
    let o = Command::new("date").arg("+%Y-%m-%d_%H-%M-%S").output().ok();
    o.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "now".into())
}

/// True on the Xfce desktop (X11): there is no Wayland compositor to ask, so grim and slurp cannot work.
fn on_x11() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").map_or(true, |v| v.is_empty()) && std::env::var_os("DISPLAY").map_or(false, |v| !v.is_empty())
}

/// The picture on X11: the screenshot tool of Xfce takes it (for an area it lets the person draw the rectangle).
fn capture_x11(area: bool, delay: u64) -> Result<PathBuf, String> {
    if delay > 0 {
        std::thread::sleep(std::time::Duration::from_secs(delay));
    }
    let dir = home().join("Pictures/Screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    let file = dir.join(format!("Screenshot_{}.png", stamp()));
    let st = Command::new("xfce4-screenshooter")
        .arg(if area { "-r" } else { "-f" })
        .arg("-s")
        .arg(&file)
        .status()
        .map_err(|_| "xfce4-screenshooter is not installed".to_string())?;
    if !st.success() || !file.exists() {
        return Err(if area { "Selection cancelled".into() } else { "The screenshot was not taken".into() });
    }
    // clipboard (best effort)
    let _ = Command::new("xclip").args(["-selection", "clipboard", "-t", "image/png", "-i"]).arg(&file).status();
    Ok(file)
}

/// Takes the picture; returns the saved file or an error text.
fn capture(area: bool, delay: u64) -> Result<PathBuf, String> {
    if on_x11() {
        return capture_x11(area, delay);
    }
    let geometry = if area {
        let o = Command::new("slurp").output().map_err(|_| "slurp is not installed".to_string())?;
        if !o.status.success() {
            return Err("Selection cancelled".into());
        }
        Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
    } else {
        None
    };
    if delay > 0 {
        std::thread::sleep(std::time::Duration::from_secs(delay));
    }
    let dir = home().join("Pictures/Screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    let file = dir.join(format!("Screenshot_{}.png", stamp()));
    let mut c = Command::new("grim");
    if let Some(g) = &geometry {
        c.arg("-g").arg(g);
    }
    let st = c.arg(&file).status().map_err(|_| "grim is not installed".to_string())?;
    if !st.success() {
        return Err("The compositor refused the screenshot".into());
    }
    // clipboard (best effort)
    if let Ok(bytes) = std::fs::read(&file) {
        if let Ok(mut child) = Command::new("wl-copy").args(["--type", "image/png"]).stdin(Stdio::piped()).spawn() {
            if let Some(mut si) = child.stdin.take() {
                let _ = si.write_all(&bytes);
            }
            let _ = child.wait();
        }
    }
    Ok(file)
}

fn notify(text: &str) {
    let _ = Command::new("avyx-ctl").arg(format!("toast:{text}")).status();
}

fn main() -> glib::ExitCode {
    // immediate modes (used by the keyboard shortcut): no window at all
    let a = args();
    if a.iter().any(|x| x == "--screen" || x == "--area") {
        let area = a.iter().any(|x| x == "--area");
        match capture(area, 0) {
            Ok(p) => notify(&format!("Screenshot saved to {}", p.display())),
            Err(e) => notify(&e),
        }
        return glib::ExitCode::SUCCESS;
    }
    run("org.avyx.screenshot", "Screenshot", 420, 250, |win| {
        let root = gtk::Box::new(gtk::Orientation::Vertical, px(12));
        root.set_margin_top(px(18));
        root.set_margin_bottom(px(18));
        root.set_margin_start(px(22));
        root.set_margin_end(px(22));
        root.append(&label("Capture", "dlg-title"));
        let delay = gtk::DropDown::from_strings(&["No delay", "3 seconds", "5 seconds", "10 seconds"]);
        root.append(&delay);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        let full = button("Whole screen", "primary");
        let area = button("Select an area", "");
        row.append(&full);
        row.append(&area);
        root.append(&row);
        let status = label("Pictures go to Pictures/Screenshots and the clipboard.", "dim-label");
        status.set_wrap(true);
        root.append(&status);
        let status = Rc::new(status);
        for (b, is_area) in [(full, false), (area, true)] {
            let (win, status, delay) = (win.clone(), status.clone(), delay.clone());
            b.connect_clicked(move |_| {
                let secs = [0u64, 3, 5, 10][delay.selected().min(3) as usize];
                // hide this window so it is not in the picture
                win.set_visible(false);
                let (win2, status2) = (win.clone(), status.clone());
                bg(
                    move || {
                        std::thread::sleep(std::time::Duration::from_millis(400));
                        capture(is_area, secs)
                    },
                    move |r| {
                        win2.set_visible(true);
                        match r {
                            Ok(p) => status2.set_text(&format!("Saved {} (also copied)", p.display())),
                            Err(e) => status2.set_text(&e),
                        }
                    },
                );
            });
        }
        root.upcast()
    })
}
