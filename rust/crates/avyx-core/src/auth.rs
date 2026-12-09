//! Password check for the lock screen through PAM's unix_chkpwd helper (the password never appears in `ps`).
use std::io::Write;
use std::process::{Command, Stdio};

const HELPERS: &[&str] = &["/sbin/unix_chkpwd", "/usr/sbin/unix_chkpwd", "/usr/libexec/unix_chkpwd", "/usr/lib/unix_chkpwd"];

pub fn current_user() -> String {
    std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| std::env::var("LOGNAME").ok())
        .unwrap_or_else(|| {
            crate::sys::run(&["id", "-un"]).map(|s| s.trim().to_string()).unwrap_or_else(|| "avyx".into())
        })
}

/// Display name of the user (GECOS field) or the login name.
pub fn full_name(user: &str) -> String {
    if let Ok(t) = std::fs::read_to_string("/etc/passwd") {
        for l in t.lines() {
            let f: Vec<&str> = l.split(':').collect();
            if f.len() > 4 && f[0] == user {
                let n = f[4].split(',').next().unwrap_or("").trim();
                if !n.is_empty() {
                    return n.to_string();
                }
            }
        }
    }
    user.to_string()
}

pub fn check_password(user: &str, password: &str) -> bool {
    for h in HELPERS {
        if !std::path::Path::new(h).exists() {
            continue;
        }
        let Ok(mut child) = Command::new(h).arg(user).arg("nullok").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
            continue;
        };
        if let Some(mut si) = child.stdin.take() {
            let _ = si.write_all(password.as_bytes());
            let _ = si.write_all(&[0]);
        }
        return child.wait().map(|s| s.success()).unwrap_or(false);
    }
    false
}
