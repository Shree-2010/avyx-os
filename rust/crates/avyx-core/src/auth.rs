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

/// Runs a command as root through sudo with the user's password (read from stdin, never put on a command line).
pub fn sudo_run(password: &str, argv: &[&str]) -> Result<String, String> {
    sudo_run_input(password, argv, "")
}

/// True when sudo lets this user run commands without any password (the live session of the ISO is set up that way).
/// Cached credentials are ignored (`-k`), so this is true only when no password is needed at all.
pub fn sudo_passwordless() -> bool {
    use std::process::{Command, Stdio};
    Command::new("sudo").args(["-n", "-k", "true"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// Like [`sudo_run`], and the command reads `input` on its standard input (sudo itself reads only the first line, the
/// password, so the rest reaches the command). Used for `chpasswd` and for writing root-owned files without putting
/// secrets or contents on a command line, where `ps` would show them.
///
/// Where sudo asks for no password (the live session) it reads no password line either, so the password line would
/// have reached the command as a blank first line of its input: that is tried first, without it. Only when sudo says
/// that it needs a password is the password sent.
pub fn sudo_run_input(password: &str, argv: &[&str], input: &str) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let run = |with_password: bool| -> Result<(bool, String, String), String> {
        let mut c = Command::new("sudo");
        if with_password {
            c.args(["-S", "-p", "", "--"]);
        } else {
            c.args(["-n", "--"]);
        }
        let mut child = c.args(argv).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("cannot run sudo: {e}"))?;
        if let Some(mut si) = child.stdin.take() {
            if with_password {
                let _ = si.write_all(password.as_bytes());
                let _ = si.write_all(b"\n");
            }
            let _ = si.write_all(input.as_bytes());
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        Ok((out.status.success(), String::from_utf8_lossy(&out.stdout).to_string(), String::from_utf8_lossy(&out.stderr).to_string()))
    };
    let (ok, stdout, stderr) = run(false)?;
    if ok {
        return Ok(stdout);
    }
    if !(stderr.contains("password is required") || stderr.contains("a terminal is required")) {
        return Err(stderr.trim().to_string());
    }
    let (ok, stdout, stderr) = run(true)?;
    if ok {
        Ok(stdout)
    } else if stderr.contains("incorrect password") || stderr.contains("Sorry, try again") {
        Err("Wrong password".into())
    } else {
        Err(stderr.trim().to_string())
    }
}

/// True when `password` is accepted by sudo for this user (the user must be an administrator).
pub fn sudo_check(password: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("sudo").args(["-k", "-S", "-p", "", "-v"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(password.as_bytes());
        let _ = si.write_all(b"\n");
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let e = String::from_utf8_lossy(&out.stderr);
        if e.contains("not in the sudoers") || e.contains("may not run sudo") {
            Err("This account is not an administrator".into())
        } else {
            Err("Wrong password".into())
        }
    }
}
