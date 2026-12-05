//! avyx-audit: measures the security posture of the running system. Prints a report, or with --marks one
//! `key=value` summary line per area (used by CI so the release notes show measured values, not claims).
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;

fn read(p: &str) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn run(argv: &[&str]) -> Option<String> {
    let o = Command::new(argv[0]).args(&argv[1..]).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

struct Report {
    marks: bool,
    lines: Vec<String>,
}

impl Report {
    fn line(&mut self, s: String) {
        if !self.marks {
            println!("{s}");
        }
        self.lines.push(s);
    }
    fn mark(&self, key: &str, val: &str) {
        if self.marks {
            println!("security_{key} {val}");
        }
    }
}

/// (sysctl file, expected: minimum value, or exact when `exact`)
const SYSCTLS: &[(&str, i64, bool)] = &[
    ("kernel/kptr_restrict", 2, false),
    ("kernel/dmesg_restrict", 1, true),
    ("kernel/unprivileged_bpf_disabled", 1, false),
    ("net/core/bpf_jit_harden", 2, true),
    ("kernel/yama/ptrace_scope", 1, false),
    ("kernel/kexec_load_disabled", 1, true),
    ("kernel/randomize_va_space", 2, true),
    ("kernel/perf_event_paranoid", 3, false),
    ("kernel/sysrq", 0, true),
    ("fs/protected_symlinks", 1, true),
    ("fs/protected_hardlinks", 1, true),
    ("fs/protected_fifos", 2, true),
    ("fs/protected_regular", 2, true),
    ("fs/suid_dumpable", 0, true),
    ("vm/mmap_min_addr", 65536, false),
    ("net/ipv4/conf/all/rp_filter", 1, false),
    ("net/ipv4/conf/all/accept_redirects", 0, true),
    ("net/ipv4/conf/all/accept_source_route", 0, true),
    ("net/ipv4/conf/all/send_redirects", 0, true),
    ("net/ipv4/tcp_syncookies", 1, true),
    ("net/ipv6/conf/all/accept_redirects", 0, true),
    ("dev/tty/ldisc_autoload", 0, true),
];

const CMDLINE_FLAGS: &[&str] = &["slab_nomerge", "init_on_alloc=1", "init_on_free=1", "page_alloc.shuffle=1", "randomize_kstack_offset=on", "vsyscall=none", "debugfs=off"];

fn audit_sysctl(r: &mut Report) {
    let (mut pass, mut fail) = (0, 0);
    let mut bad = Vec::new();
    for (k, want, exact) in SYSCTLS {
        let got = read(&format!("/proc/sys/{k}")).and_then(|v| v.parse::<i64>().ok());
        let ok = match got {
            Some(g) => if *exact { g == *want } else { g >= *want },
            None => false,
        };
        if ok {
            pass += 1;
        } else {
            fail += 1;
            bad.push(format!("{} (is {}, want {}{})", k.replace('/', "."), got.map(|g| g.to_string()).unwrap_or("missing".into()), if *exact { "" } else { ">=" }, want));
        }
        r.line(format!("sysctl {:<42} {:>8}  {}", k.replace('/', "."), got.map(|g| g.to_string()).unwrap_or("-".into()), if ok { "ok" } else { "WEAK" }));
    }
    r.mark("sysctl", &format!("pass={pass} fail={fail}{}", if bad.is_empty() { String::new() } else { format!(" weak=[{}]", bad.join("; ")) }));
}

fn audit_cmdline(r: &mut Report) {
    let cmd = read("/proc/cmdline").unwrap_or_default();
    let words: BTreeSet<&str> = cmd.split_whitespace().collect();
    let missing: Vec<&&str> = CMDLINE_FLAGS.iter().filter(|f| !words.contains(**f)).collect();
    r.line(format!("kernel command line hardening flags missing: {}", if missing.is_empty() { "none".into() } else { missing.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(" ") }));
    r.mark("cmdline", &format!("present={} missing={}", CMDLINE_FLAGS.len() - missing.len(), missing.len()));
}

fn audit_firewall(r: &mut Report) {
    match run(&["nft", "list", "ruleset"]) {
        Some(t) => {
            let drop_in = t.lines().any(|l| l.contains("hook input") && l.contains("policy drop"));
            let drop_fw = t.lines().any(|l| l.contains("hook forward") && l.contains("policy drop"));
            r.line(format!("firewall: input policy drop={drop_in}, forward policy drop={drop_fw}"));
            r.mark("firewall", &format!("input_drop={drop_in} forward_drop={drop_fw}"));
        }
        None => {
            r.line("firewall: cannot read the nftables rules (needs root)".into());
            r.mark("firewall", "unreadable");
        }
    }
}

fn audit_listeners(r: &mut Report) {
    let mut open = Vec::new();
    if let Some(t) = run(&["ss", "-H", "-lntu"]) {
        for l in t.lines() {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 5 {
                continue;
            }
            let local = f[4];
            if local.starts_with("127.") || local.starts_with("[::1]") || local.starts_with("::1") {
                continue;
            }
            open.push(format!("{} {}", f[0], local));
        }
    }
    r.line(format!("listening on the network (not loopback): {}", if open.is_empty() { "nothing".into() } else { open.join(", ") }));
    r.mark("listeners", &format!("count={} [{}]", open.len(), open.join("; ")));
}

fn walk_suid(dir: &Path, depth: u32, out: &mut Vec<String>) {
    if depth > 6 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(md) = fs::symlink_metadata(e.path()) else { continue };
        if md.file_type().is_symlink() {
            continue;
        }
        if md.is_dir() {
            walk_suid(&e.path(), depth + 1, out);
        } else if md.is_file() && md.mode() & 0o6000 != 0 {
            out.push(e.path().to_string_lossy().into_owned());
        }
    }
}

fn audit_suid(r: &mut Report) {
    let mut v = Vec::new();
    for d in ["/usr", "/bin", "/sbin", "/opt", "/etc", "/var", "/home"] {
        walk_suid(Path::new(d), 0, &mut v);
    }
    v.sort();
    for f in &v {
        r.line(format!("setuid/setgid: {f}"));
    }
    r.mark("suid", &format!("count={}", v.len()));
}

fn audit_accounts(r: &mut Report) {
    let passwd = read("/etc/passwd").unwrap_or_default();
    let users: Vec<&str> = passwd.lines().filter_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() > 2 && f[2].parse::<u32>().map(|u| (1000..60000).contains(&u)).unwrap_or(false)).then_some(f[0])
    }).collect();
    let mut empty = Vec::new();
    if let Some(sh) = read("/etc/shadow") {
        for l in sh.lines() {
            let f: Vec<&str> = l.split(':').collect();
            if f.len() > 1 && users.contains(&f[0]) && f[1].is_empty() {
                empty.push(f[0].to_string());
            }
        }
    }
    let live = Path::new("/etc/avyx/live.conf").exists();
    let root_locked = read("/etc/shadow").map(|s| s.lines().any(|l| l.starts_with("root:") && (l.split(':').nth(1).map(|p| p.starts_with('!') || p.starts_with('*')).unwrap_or(false)))).unwrap_or(false);
    r.line(format!("accounts: users={:?} empty-password={:?} root-locked={} live-session={}", users, empty, root_locked, live));
    r.mark("accounts", &format!("users={} empty_password={} root_locked={} live={}", users.len(), empty.len(), root_locked, live));
}

fn audit_platform(r: &mut Report) {
    let aa = read("/sys/module/apparmor/parameters/enabled").unwrap_or("N".into());
    // the profile list is readable by root only: say so instead of reporting 0 when a normal user runs the check
    let profiles = read("/sys/kernel/security/apparmor/profiles").map(|t| t.lines().count().to_string()).unwrap_or_else(|| "unreadable_without_root".into());
    r.mark("apparmor", &format!("enabled={aa} profiles={profiles}"));
    r.line(format!("AppArmor enabled={aa}, profiles loaded={profiles}"));
    let lockdown = read("/sys/kernel/security/lockdown").unwrap_or("unavailable".into());
    r.mark("lockdown", &lockdown.replace(' ', "_"));
    r.line(format!("kernel lockdown: {lockdown}"));
    let mut sb = "unknown".to_string();
    if let Ok(rd) = fs::read_dir("/sys/firmware/efi/efivars") {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("SecureBoot-") {
                if let Ok(b) = fs::read(e.path()) {
                    sb = if b.last() == Some(&1) { "enabled".into() } else { "disabled".into() };
                }
            }
        }
    } else {
        sb = "not-uefi".into();
    }
    r.mark("secureboot", &sb);
    r.line(format!("Secure Boot: {sb}"));
    let mut vulnerable = Vec::new();
    if let Ok(rd) = fs::read_dir("/sys/devices/system/cpu/vulnerabilities") {
        for e in rd.flatten() {
            if let Some(t) = read(&e.path().to_string_lossy()) {
                if t.starts_with("Vulnerable") {
                    vulnerable.push(e.file_name().to_string_lossy().into_owned());
                }
            }
        }
    }
    r.mark("cpu_vulns", &format!("unmitigated={} [{}]", vulnerable.len(), vulnerable.join(",")));
    let enc = run(&["lsblk", "-rno", "TYPE,MOUNTPOINT"]).map(|t| t.lines().any(|l| l.starts_with("crypt") && l.contains(" /"))).unwrap_or(false);
    r.mark("disk_encryption", if enc { "root_on_luks" } else { "none" });
    r.line(format!("root file system encrypted (LUKS): {enc}"));
    let sshd = run(&["systemctl", "is-active", "ssh"]).map(|s| s.trim() == "active").unwrap_or(false);
    r.mark("sshd", if sshd { "active" } else { "not_running" });
}

fn main() {
    let marks = std::env::args().any(|a| a == "--marks");
    let mut r = Report { marks, lines: Vec::new() };
    audit_sysctl(&mut r);
    audit_cmdline(&mut r);
    audit_firewall(&mut r);
    audit_listeners(&mut r);
    audit_accounts(&mut r);
    audit_platform(&mut r);
    audit_suid(&mut r);
}
