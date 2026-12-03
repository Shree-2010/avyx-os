//! Small helpers around external programs and /proc, /sys.
use std::process::{Command, Stdio};

/// Run a program (with a 6 second limit) and return its stdout when it succeeded.
pub fn run(argv: &[&str]) -> Option<String> {
    run_t(argv, 6)
}

pub fn run_t(argv: &[&str], secs: u32) -> Option<String> {
    let out = Command::new("timeout")
        .arg(secs.to_string())
        .args(argv)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        None
    }
}

/// Like `run` but also returns stderr text on failure.
pub fn run_err(argv: &[&str], secs: u32) -> Result<String, String> {
    let out = Command::new("timeout")
        .arg(secs.to_string())
        .args(argv)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let o = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(o)
    } else {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if e.is_empty() { o.trim().to_string() } else { e })
    }
}

pub fn which(name: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

pub fn read_trim(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

pub fn hostname() -> String {
    read_trim("/etc/hostname").unwrap_or_else(|| "avyx".into())
}

pub fn kernel() -> String {
    read_trim("/proc/sys/kernel/osrelease").unwrap_or_default()
}

/// (total, available) memory in MiB.
pub fn memory_mb() -> (u64, u64) {
    let mut total = 0;
    let mut avail = 0;
    if let Ok(t) = std::fs::read_to_string("/proc/meminfo") {
        for l in t.lines() {
            let mut it = l.split_whitespace();
            match (it.next(), it.next()) {
                (Some("MemTotal:"), Some(v)) => total = v.parse::<u64>().unwrap_or(0) / 1024,
                (Some("MemAvailable:"), Some(v)) => avail = v.parse::<u64>().unwrap_or(0) / 1024,
                _ => {}
            }
        }
    }
    (total, avail)
}

pub fn cpu_model() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|t| t.lines().find(|l| l.starts_with("model name")).map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string()))
        .unwrap_or_else(|| "Unknown CPU".into())
}

pub fn cpu_count() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

pub fn os_pretty() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| {
            t.lines()
                .find(|l| l.starts_with("PRETTY_NAME="))
                .map(|l| l["PRETTY_NAME=".len()..].trim_matches('"').to_string())
        })
        .unwrap_or_else(|| format!("AVYX OS {}", crate::config::VERSION))
}

pub fn uptime_secs() -> u64 {
    read_trim("/proc/uptime").and_then(|s| s.split('.').next().map(|x| x.parse().unwrap_or(0))).unwrap_or(0)
}

/// CPU busy percentage between two samples of /proc/stat: (busy, total).
pub fn cpu_sample() -> (u64, u64) {
    let t = std::fs::read_to_string("/proc/stat").unwrap_or_default();
    let l = t.lines().next().unwrap_or("");
    let v: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    if v.len() < 5 {
        return (0, 0);
    }
    let idle = v[3] + v.get(4).copied().unwrap_or(0);
    let total: u64 = v.iter().sum();
    (total - idle, total)
}
