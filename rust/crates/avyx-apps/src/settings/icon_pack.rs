//! The MacTahoe icon pack by vinceliuice (GPL-3.0). The system image already contains it (the build fetches the author's
//! repository at one pinned commit and runs the author's installer, see `tools/fetch-mactahoe.sh`); this module does the
//! same on a running system, for a person who removed the pack and wants it back.
//!
//! The pack is the author's own work, taken as it is: one pinned commit is fetched, it is checked that exactly that commit
//! arrived, and the author's own `install.sh` runs. AVYX changes only: the two variants that repeat the main one are not
//! kept, the pack falls back to AVYX Aura for icons it does not draw, and the icon that is the Apple logo is not kept.
//!
//! The pack contains recreations of Apple's own application icons; those are Apple's trademarks and AVYX is not
//! affiliated with Apple.
use std::path::Path;
use std::process::{Command, Stdio};

pub const NAME: &str = "MacTahoe";
const REPO: &str = "https://github.com/vinceliuice/MacTahoe-icon-theme.git";
/// The version that was looked at: the download is refused when it is anything else.
const COMMIT: &str = "839848b9a8a38a92a6936e30c4abe35cc6f2546d";

fn tail(s: &[u8]) -> String {
    let t = String::from_utf8_lossy(s);
    let v: Vec<char> = t.trim().chars().collect();
    v[v.len().saturating_sub(300)..].iter().collect()
}

fn run(cmd: &mut Command, what: &str) -> Result<Vec<u8>, String> {
    let out = cmd.stdin(Stdio::null()).output().map_err(|e| format!("{what}: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!("{what} did not work: {}", tail(&out.stderr)))
    }
}

/// Downloads the pack and installs it for this user into `icons_dir` (normally `~/.local/share/icons`).
pub fn install_mactahoe(icons_dir: &Path) -> Result<(), String> {
    let work = avyx_core::config::home().join(".cache").join(format!("avyx-iconpack-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("could not make a working folder: {e}"))?;
    let r = install_in(&work, icons_dir);
    let _ = std::fs::remove_dir_all(&work);
    r
}

fn install_in(work: &Path, icons_dir: &Path) -> Result<(), String> {
    run(Command::new("git").arg("init").arg("-q").arg(work), "starting the download")?;
    run(Command::new("git").arg("-C").arg(work).args(["fetch", "-q", "--depth", "1", REPO, COMMIT]), "the download (is there a network connection?)")?;
    run(Command::new("git").arg("-C").arg(work).args(["checkout", "-q", "FETCH_HEAD"]), "unpacking the download")?;
    let head = run(Command::new("git").arg("-C").arg(work).args(["rev-parse", "HEAD"]), "checking the download")?;
    if String::from_utf8_lossy(&head).trim() != COMMIT {
        return Err("the download is not the version that AVYX expects, so it was not installed".to_string());
    }
    std::fs::create_dir_all(icons_dir).map_err(|e| format!("could not make {}: {e}", icons_dir.display()))?;
    // The author's installer ends by asking gtk-update-icon-cache, which a system may not have; the pack is complete by
    // then, so only a missing result counts as a failure.
    let _ = Command::new("bash").arg(work.join("install.sh")).arg("-d").arg(icons_dir).args(["-n", NAME]).current_dir(work).stdin(Stdio::null()).output();
    let dir = icons_dir.join(NAME);
    if !dir.join("index.theme").exists() || !dir.join("apps").exists() {
        return Err("the author's installer did not finish".to_string());
    }
    // the Apple logo is not kept (AVYX shows its own logo there)
    let _ = Command::new("find").arg(&dir).args(["-name", "start-here*", "-delete"]).stdin(Stdio::null()).output();
    // only the main variant is kept (the light and dark variants are copies that repeat 40 MB)
    for v in ["-light", "-dark"] {
        let _ = std::fs::remove_dir_all(icons_dir.join(format!("{NAME}{v}")));
    }
    // icons that the pack does not have (AVYX's own applications) come from AVYX Aura
    if let Ok(s) = std::fs::read_to_string(dir.join("index.theme")) {
        let patched: Vec<String> = s.lines().map(|l| if l.starts_with("Inherits=") { "Inherits=AVYX-Aura,hicolor".to_string() } else { l.to_string() }).collect();
        let _ = std::fs::write(dir.join("index.theme"), patched.join("\n") + "\n");
    }
    let _ = Command::new("gtk-update-icon-cache").arg("-f").arg("-t").arg(&dir).stdin(Stdio::null()).output();
    Ok(())
}
