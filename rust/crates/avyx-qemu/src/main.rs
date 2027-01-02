//! avyx-qemu - CI test harness (build tooling, NOT shipped in the ISO).
//!
//!   avyx-qemu boot    --iso X.iso | --disk D.raw --out DIR --mode uefi|bios [--timeout S] [--mem MB] [--smp N] [--cpu M]
//!   avyx-qemu install --iso X.iso --out DIR --mode uefi|bios [--user NAME] [--desktop gnome|avyx|xfce|kde] [--disk-gb N] ...
//!   avyx-qemu sbtest  --esp DIR --out DIR      (an unsigned EFI program must run with plain firmware and be refused under Secure Boot)
//!   avyx-qemu notes   --results DIR --version V --sha COMMIT --run-url URL --iso X.iso --sha256 HEX --out notes.md
//!
//! `boot` starts QEMU (OVMF for UEFI, SeaBIOS for BIOS), takes screenshots over QMP and records the
//! `AVYX_MARK` lines the guest prints on its second serial port. Exit code 0 only if the desktop came up.
//! `install` boots the live ISO with a blank disk, lets the guest install unattended (triggered by the DMI
//! serial "AVYX-CI-INSTALL-<user>"), waits for power-off and then boots ONLY the installed disk.

use serde_json::{json, Map, Value};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

type Res<T> = Result<T, String>;

fn parse_args(argv: &[String]) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let mut i = 0;
    while i < argv.len() {
        if let Some(k) = argv[i].strip_prefix("--") {
            if i + 1 < argv.len() {
                m.insert(k.to_string(), argv[i + 1].clone());
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    m
}

/// The firmware code and a variable store to copy. With `secure` the build that enforces Secure Boot, with Microsoft's keys already enrolled
/// (what shim, signed by Microsoft, is checked against on a real PC).
fn find_ovmf(secure: bool) -> Res<(String, String)> {
    let plain = [
        ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
        ("/usr/share/OVMF/OVMF_CODE.fd", "/usr/share/OVMF/OVMF_VARS.fd"),
        ("/usr/share/edk2/ovmf/OVMF_CODE.fd", "/usr/share/edk2/ovmf/OVMF_VARS.fd"),
        ("/usr/share/qemu/OVMF_CODE.fd", "/usr/share/qemu/OVMF_VARS.fd"),
    ];
    let signed = [
        ("/usr/share/OVMF/OVMF_CODE_4M.secboot.fd", "/usr/share/OVMF/OVMF_VARS_4M.ms.fd"),
        ("/usr/share/OVMF/OVMF_CODE_4M.ms.fd", "/usr/share/OVMF/OVMF_VARS_4M.ms.fd"),
        ("/usr/share/OVMF/OVMF_CODE.secboot.fd", "/usr/share/OVMF/OVMF_VARS.ms.fd"),
        ("/usr/share/OVMF/OVMF_CODE.ms.fd", "/usr/share/OVMF/OVMF_VARS.ms.fd"),
        ("/usr/share/edk2/ovmf/OVMF_CODE.secboot.fd", "/usr/share/edk2/ovmf/OVMF_VARS.secboot.fd"),
    ];
    let list: &[(&str, &str)] = if secure { &signed } else { &plain };
    for &(c, v) in list {
        if Path::new(c).exists() && Path::new(v).exists() {
            return Ok((c.to_string(), v.to_string()));
        }
    }
    Err(if secure { "OVMF firmware with Secure Boot (OVMF_CODE_4M.secboot.fd and OVMF_VARS_4M.ms.fd) not found".into() } else { "OVMF firmware not found".into() })
}

fn kvm_usable() -> bool {
    OpenOptions::new().read(true).write(true).open("/dev/kvm").is_ok()
}

// ---------------------------------------------------------------- QMP

struct Qmp {
    w: UnixStream,
    r: BufReader<UnixStream>,
}

impl Qmp {
    fn connect(path: &Path, wait: Duration) -> Res<Qmp> {
        let end = Instant::now() + wait;
        let mut last = String::new();
        loop {
            match UnixStream::connect(path) {
                Ok(s) => {
                    let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
                    let _ = s.set_write_timeout(Some(Duration::from_secs(30)));
                    let r = BufReader::new(s.try_clone().map_err(|e| e.to_string())?);
                    let mut q = Qmp { w: s, r };
                    let mut greeting = String::new();
                    q.r.read_line(&mut greeting).map_err(|e| e.to_string())?;
                    q.cmd("qmp_capabilities", json!({}))?;
                    return Ok(q);
                }
                Err(e) => {
                    last = e.to_string();
                    if Instant::now() > end {
                        return Err(format!("QMP socket never appeared: {last}"));
                    }
                    sleep(Duration::from_millis(500));
                }
            }
        }
    }

    /// Sends one command. Err when the socket is gone (e.g. the guest already powered off) - callers decide what that means.
    fn cmd(&mut self, name: &str, args: Value) -> Res<Value> {
        let req = json!({"execute": name, "arguments": args});
        writeln!(self.w, "{req}").map_err(|e| format!("QMP write: {e}"))?;
        self.w.flush().map_err(|e| format!("QMP flush: {e}"))?;
        loop {
            let mut line = String::new();
            let n = self.r.read_line(&mut line).map_err(|e| format!("QMP read: {e}"))?;
            if n == 0 {
                return Err("QMP closed".into());
            }
            let v: Value = serde_json::from_str(&line).map_err(|e| format!("QMP json: {e}"))?;
            if v.get("return").is_some() || v.get("error").is_some() {
                return Ok(v);
            }
            // asynchronous events are skipped
        }
    }
}

// ---------------------------------------------------------------- guest marks

/// Returns (name, whole mark text starting at AVYX_MARK) for a serial line.
fn parse_mark(line: &str) -> Option<(String, String)> {
    let i = line.find("AVYX_MARK")?;
    let text = line[i..].trim();
    let rest = text["AVYX_MARK".len()..].trim_start();
    if rest.is_empty() {
        return None;
    }
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let name = rest[..end].trim_end_matches(':').to_string();
    if name.is_empty() {
        return None;
    }
    Some((name, text.to_string()))
}

/// Reads whole new lines appended to `path` since byte offset `*seen`.
fn read_new_lines(path: &Path, seen: &mut u64) -> Vec<String> {
    let Ok(mut f) = File::open(path) else { return vec![] };
    if f.seek(SeekFrom::Start(*seen)).is_err() {
        return vec![];
    }
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() {
        return vec![];
    }
    let Some(last_nl) = buf.iter().rposition(|b| *b == b'\n') else { return vec![] };
    *seen += (last_nl + 1) as u64;
    String::from_utf8_lossy(&buf[..=last_nl]).lines().map(|s| s.to_string()).collect()
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn num_after(s: &str, key: &str) -> Option<u64> {
    let i = s.find(key)? + key.len();
    let digits: String = s[i..].chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

// ---------------------------------------------------------------- QEMU

struct VmSpec<'a> {
    mode: &'a str,
    mem: u32,
    smp: u32,
    cpu: &'a str,
    serial: &'a Path,
    marks: &'a Path,
    sock: &'a Path,
    smbios_serial: String,
    kvm: bool,
    /// UEFI firmware that enforces Secure Boot (needs SMM in the machine)
    secure: bool,
    /// when set, the first serial port is a socket the harness can type into (the log file is still written)
    ser_sock: Option<&'a Path>,
}

fn base_cmd(v: &VmSpec) -> Vec<String> {
    let s = |x: &str| x.to_string();
    let mut c = vec![
        s("qemu-system-x86_64"), s("-machine"), s(if v.secure { "q35,smm=on" } else { "q35" }),
        s("-accel"), s(if v.kvm { "kvm" } else { "tcg,thread=multi" }),
        s("-cpu"), s(v.cpu), s("-smp"), v.smp.to_string(), s("-m"), v.mem.to_string(),
        s("-display"), s("none"), s("-vga"), s("std"),
    ];
    if v.secure {
        c.extend([s("-global"), s("driver=cfi.pflash01,property=secure,value=on"), s("-global"), s("ICH9-LPC.disable_s3=1")]);
    }
    match v.ser_sock {
        Some(sock) => c.extend([
            s("-chardev"),
            format!("socket,id=ser0,path={},server=on,wait=off,logfile={}", sock.display(), v.serial.display()),
            s("-serial"),
            s("chardev:ser0"),
        ]),
        None => c.extend([s("-serial"), format!("file:{}", v.serial.display())]),
    }
    c.extend([
        s("-serial"), format!("file:{}", v.marks.display()),
        s("-smbios"), format!("type=1,serial={},family=AVYX-CI", v.smbios_serial),
        s("-qmp"), format!("unix:{},server=on,wait=off", v.sock.display()),
        s("-no-reboot"), s("-nic"), s("user,model=e1000"), s("-device"), s("virtio-rng-pci"),
    ]);
    c
}

fn add_uefi(cmd: &mut Vec<String>, out: &Path, tag: &str, secure: bool) -> Res<()> {
    let (code, vars) = find_ovmf(secure)?;
    println!("firmware: {code} + {vars} (Secure Boot enforced: {secure})");
    let copy = out.join(format!("OVMF_VARS-{tag}.fd"));
    fs::copy(&vars, &copy).map_err(|e| format!("copy OVMF vars: {e}"))?;
    cmd.push("-drive".into());
    cmd.push(format!("if=pflash,format=raw,unit=0,readonly=on,file={code}"));
    cmd.push("-drive".into());
    cmd.push(format!("if=pflash,format=raw,unit=1,file={}", copy.display()));
    Ok(())
}

fn spawn_qemu(cmd: &[String], log: &Path) -> Res<Child> {
    println!("QEMU: {}", cmd.join(" "));
    let l = File::create(log).map_err(|e| e.to_string())?;
    let l2 = l.try_clone().map_err(|e| e.to_string())?;
    Command::new(&cmd[0]).args(&cmd[1..]).stdin(Stdio::null()).stdout(l).stderr(l2).spawn().map_err(|e| format!("cannot start qemu: {e}"))
}

fn stop_qemu(qmp: &mut Option<Qmp>, child: &mut Child) {
    if let Some(q) = qmp.as_mut() {
        let _ = q.cmd("quit", json!({}));
    }
    for _ in 0..30 {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        sleep(Duration::from_millis(500));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn hash_bytes(b: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

/// Takes a PNG screenshot over QMP; a screenshot identical to the previous one is dropped. Never fails the test:
/// when QEMU is already gone (guest powered off) there is simply nothing to capture.
fn screenshot(qmp: &mut Qmp, dir: &Path, prefix: &str, elapsed: f64, last_hash: &mut Option<u64>, shots: &mut Vec<String>) {
    let png = dir.join(format!("{prefix}-{:04}s.png", elapsed as u64));
    let Ok(r) = qmp.cmd("screendump", json!({"filename": png.to_string_lossy(), "format": "png"})) else { return };
    if r.get("error").is_some() {
        return;
    }
    if let Ok(bytes) = fs::read(&png) {
        let h = hash_bytes(&bytes);
        if Some(h) == *last_hash {
            let _ = fs::remove_file(&png);
        } else {
            *last_hash = Some(h);
            if let Some(n) = png.file_name() {
                shots.push(n.to_string_lossy().to_string());
            }
        }
    }
}

// ---------------------------------------------------------------- boot

struct BootOpts {
    iso: Option<String>,
    disk: Option<String>,
    /// a directory the guest sees as a FAT disk (QEMU's virtual FAT): starts an EFI program that is on no ISO or disk image
    esp_dir: Option<String>,
    out: PathBuf,
    mode: String,
    timeout: u64,
    mem: u32,
    smp: u32,
    cpu: String,
    /// UEFI firmware that enforces Secure Boot (Microsoft's keys enrolled)
    secure: bool,
    /// typed (followed by Enter) at every disk-unlock prompt the guest's initramfs shows on its first serial port
    luks_pass: Option<String>,
    /// the passphrase typed is a wrong one: the test passes only if the system does NOT start
    luks_wrong: bool,
    /// stop as soon as the guest prints this mark
    stop_mark: Option<String>,
}

struct BootOutcome {
    desktop: bool,
    reached_userspace: bool,
    marks: Vec<(String, f64, String)>,
    typed: usize,
    reason: String,
}

/// Types a passphrase on the guest's serial console each time the console shows "unlock disk" (the prompt of the initramfs). QEMU keeps writing the
/// log file by itself; this thread reads the same bytes from the socket (the guest would stall on a full socket if nobody read) and answers prompts.
struct Typist {
    stop: Arc<AtomicBool>,
    typed: Arc<AtomicUsize>,
    last_ms: Arc<AtomicU64>,
    th: Option<JoinHandle<()>>,
}

impl Typist {
    fn start(sock: PathBuf, pass: String, max: usize, t0: Instant) -> Typist {
        let stop = Arc::new(AtomicBool::new(false));
        let typed = Arc::new(AtomicUsize::new(0));
        let last_ms = Arc::new(AtomicU64::new(0));
        let (st, ty, la) = (stop.clone(), typed.clone(), last_ms.clone());
        let th = std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(120);
            let mut conn = None;
            while conn.is_none() && !st.load(Ordering::Relaxed) && Instant::now() < until {
                match UnixStream::connect(&sock) {
                    Ok(s) => conn = Some(s),
                    Err(_) => sleep(Duration::from_millis(300)),
                }
            }
            let Some(mut s) = conn else { return };
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            let mut acc = String::new();
            let mut buf = [0u8; 4096];
            let mut handled = 0usize;
            while !st.load(Ordering::Relaxed) {
                match s.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        acc.push_str(&String::from_utf8_lossy(&buf[..n]));
                        while let Some(i) = acc.find("unlock disk") {
                            acc.drain(..i + "unlock disk".len());
                            if handled < max {
                                sleep(Duration::from_millis(1500)); // the prompt is still being drawn; the console reads input once it is done
                                let _ = s.write_all(format!("{pass}\r").as_bytes());
                                let _ = s.flush();
                                handled += 1;
                                ty.store(handled, Ordering::Relaxed);
                                la.store(t0.elapsed().as_millis() as u64, Ordering::Relaxed);
                            }
                        }
                        if acc.len() > 65536 {
                            let keep: Vec<char> = acc.chars().rev().take(4096).collect();
                            acc = keep.into_iter().rev().collect();
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => continue,
                    Err(_) => break,
                }
            }
        });
        Typist { stop, typed, last_ms, th: Some(th) }
    }

    fn finish(&mut self) -> usize {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.th.take() {
            let _ = h.join();
        }
        self.typed.load(Ordering::Relaxed)
    }
}

fn boot(o: &BootOpts) -> Res<bool> {
    boot_full(o).map(|r| r.desktop)
}

fn boot_full(o: &BootOpts) -> Res<BootOutcome> {
    if o.iso.is_none() && o.disk.is_none() && o.esp_dir.is_none() {
        return Err("need --iso or --disk".into());
    }
    let mode = o.mode.as_str();
    let out = &o.out;
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let shots_dir = out.join(format!("shots-{mode}"));
    fs::create_dir_all(&shots_dir).map_err(|e| e.to_string())?;
    let serial = out.join(format!("serial-{mode}.log"));
    let marks_log = out.join(format!("marks-{mode}.log"));
    let sock = out.join(format!("qmp-{mode}.sock"));
    let ser_sock = out.join(format!("serial-{mode}.sock"));
    for p in [&serial, &marks_log, &sock, &ser_sock] {
        let _ = fs::remove_file(p);
    }
    let kvm = kvm_usable();
    let mut cmd = base_cmd(&VmSpec {
        mode,
        mem: o.mem,
        smp: o.smp,
        cpu: &o.cpu,
        serial: &serial,
        marks: &marks_log,
        sock: &sock,
        smbios_serial: "AVYX-CI".into(),
        kvm,
        secure: o.secure && mode == "uefi",
        ser_sock: if o.luks_pass.is_some() { Some(&ser_sock) } else { None },
    });
    let hd = match (&o.disk, &o.esp_dir) {
        (Some(d), _) => Some(format!("file={d},if=none,id=hd0,format=raw")),
        (None, Some(dir)) => Some(format!("file=fat:rw:{dir},if=none,id=hd0,format=raw")),
        _ => None,
    };
    if let Some(hd) = hd {
        for a in ["-drive".to_string(), hd, "-device".to_string(), "ahci,id=ahci".to_string(), "-device".to_string(), "ide-hd,drive=hd0,bus=ahci.0".to_string(), "-boot".to_string(), "order=c".to_string()] {
            cmd.push(a);
        }
    } else if let Some(i) = &o.iso {
        for a in ["-cdrom", i.as_str(), "-boot", "order=d"] {
            cmd.push(a.to_string());
        }
    }
    if mode == "uefi" {
        add_uefi(&mut cmd, out, mode, o.secure)?;
    }

    let t0 = Instant::now();
    let mut child = spawn_qemu(&cmd, &out.join(format!("qemu-{mode}.log")))?;
    let mut qmp = match Qmp::connect(&sock, Duration::from_secs(60)) {
        Ok(q) => Some(q),
        Err(e) => {
            let _ = child.kill();
            return Err(e);
        }
    };
    let mut typist = o.luks_pass.as_ref().map(|p| Typist::start(ser_sock.clone(), p.clone(), 3, t0));

    let mut marks: Vec<(String, f64, String)> = Vec::new();
    let has = |marks: &Vec<(String, f64, String)>, n: &str| marks.iter().any(|m| m.0 == n);
    let mut seen = 0u64;
    let mut last_shot = -999.0f64;
    let mut last_hash = None;
    let mut shots: Vec<String> = Vec::new();
    let mut done_at: Option<f64> = None;
    let mut reason = String::from("timeout");

    loop {
        sleep(Duration::from_millis(500));
        let el = t0.elapsed().as_secs_f64();
        if let Ok(Some(st)) = child.try_wait() {
            reason = format!("qemu exited ({})", st.code().unwrap_or(-1));
            break;
        }
        if el > o.timeout as f64 {
            break;
        }
        for line in read_new_lines(&marks_log, &mut seen) {
            if let Some((name, text)) = parse_mark(&line) {
                if !has(&marks, &name) {
                    marks.push((name, round1(el), text.clone()));
                }
                println!("[{el:7.1}s] {text}");
            }
        }
        let interval = if el < 14.0 { 1.0 } else if el < 90.0 { 3.0 } else { 15.0 }; // 1 s early on, to catch the boot splash
        if el - last_shot >= interval {
            if let Some(q) = qmp.as_mut() {
                screenshot(q, &shots_dir, mode, el, &mut last_hash, &mut shots);
            }
            last_shot = el;
        }
        if let Some(sm) = &o.stop_mark {
            if has(&marks, sm) {
                reason = format!("mark {sm}");
                break;
            }
        }
        if o.luks_wrong {
            if has(&marks, "userspace") {
                reason = "the system started although the passphrase was wrong".into();
                break;
            }
            if let Some(t) = &typist {
                let n = t.typed.load(Ordering::Relaxed);
                let last = t.last_ms.load(Ordering::Relaxed) as f64 / 1000.0;
                if n >= 3 && el - last > 45.0 {
                    reason = "three wrong passphrases typed and the system did not start".into();
                    break;
                }
            }
        }
        if has(&marks, "done") && done_at.is_none() {
            done_at = Some(el);
        }
        if has(&marks, "shell_ready_TIMEOUT") && done_at.is_none() {
            done_at = Some(el + 40.0); // let the diagnostics arrive
        }
        if let Some(d) = done_at {
            if el - d > 8.0 {
                reason = "marker done".into();
                break;
            }
        }
    }
    if let Some(q) = qmp.as_mut() {
        screenshot(q, &shots_dir, mode, t0.elapsed().as_secs_f64(), &mut last_hash, &mut shots);
    }
    stop_qemu(&mut qmp, &mut child);
    let typed = typist.as_mut().map(|t| t.finish()).unwrap_or(0);

    let desktop = has(&marks, "shell_ready");
    let line_of = |n: &str| marks.iter().find(|m| m.0 == n).map(|m| m.2.clone()).unwrap_or_default();
    let idle = line_of("desktop_idle");
    let mut mm = Map::new();
    for (n, w, l) in &marks {
        mm.insert(n.clone(), json!({"wall_s": w, "line": l}));
    }
    let tail: String = {
        let s = fs::read_to_string(&serial).unwrap_or_default();
        let v: Vec<char> = s.chars().rev().take(1500).collect();
        v.into_iter().rev().collect()
    };
    let result = json!({
        "mode": mode,
        "accel": if kvm { "kvm" } else { "tcg (software emulation, timings are NOT representative)" },
        "cpu_model": o.cpu,
        "vcpus": o.smp,
        "ram_mb": o.mem,
        "graphics": "QEMU std VGA, no 3D (software rendering in the guest)",
        "gfx_profile": line_of("gfx_profile"),
        "secure_boot_firmware": o.secure && mode == "uefi",
        "luks_prompts_answered": typed,
        "reason_stopped": reason,
        "reached_userspace": has(&marks, "userspace"),
        "reached_desktop": desktop,
        "marks": Value::Object(mm),
        "idle_ram_used_mb": num_after(&idle, "mem_used_mb="),
        "screenshots": shots,
        "serial_tail": tail,
        "wall_seconds_total": round1(t0.elapsed().as_secs_f64()),
    });
    let pretty = serde_json::to_string_pretty(&result).unwrap_or_default();
    fs::write(out.join(format!("result-{mode}.json")), &pretty).map_err(|e| e.to_string())?;
    let mut summary = result.clone();
    if let Some(m) = summary.as_object_mut() {
        m.remove("marks");
        m.remove("serial_tail");
    }
    println!("{}", serde_json::to_string_pretty(&summary).unwrap_or_default());
    Ok(BootOutcome { desktop, reached_userspace: has(&marks, "userspace"), marks, typed, reason })
}

// ---------------------------------------------------------------- install

fn install(a: &HashMap<String, String>) -> Res<bool> {
    let get = |k: &str, d: &str| a.get(k).cloned().unwrap_or_else(|| d.to_string());
    let iso = a.get("iso").cloned().ok_or("need --iso")?;
    let mode = get("mode", "bios");
    let user = get("user", "student");
    let desktop = get("desktop", "gnome"); // what the installer is told to install: gnome, avyx, xfce or kde
    let mem: u32 = get("mem", "4096").parse().map_err(|_| "bad --mem")?;
    let smp: u32 = get("smp", "2").parse().map_err(|_| "bad --smp")?;
    let cpu = get("cpu", "SandyBridge");
    let disk_gb: u64 = get("disk-gb", "10").parse().map_err(|_| "bad --disk-gb")?;
    let inst_timeout: f64 = get("install-timeout", "1500").parse().map_err(|_| "bad --install-timeout")?;
    let boot_timeout: u64 = get("boot-timeout", "600").parse().map_err(|_| "bad --boot-timeout")?;
    let encrypt = get("encrypt", "0") == "1"; // install with whole-disk encryption
    let secure = get("secure-boot", "0") == "1" && mode == "uefi"; // UEFI firmware that enforces Secure Boot, for the installer and the installed system
    let luks_pass = get("luks-pass", "avyx-ci-luks-pass"); // the test machine's disk passphrase (a public constant, the guest agent uses the same)
    let out = PathBuf::from(get("out", "out")).join(&mode);
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;

    let disk = out.join("disk.raw");
    File::create(&disk).and_then(|f| f.set_len(disk_gb * 1024 * 1024 * 1024)).map_err(|e| format!("create disk: {e}"))?;
    let serial = out.join(format!("install-serial-{mode}.log"));
    let marks_log = out.join(format!("install-marks-{mode}.log"));
    let sock = out.join(format!("install-qmp-{mode}.sock"));
    let shots_dir = out.join(format!("install-shots-{mode}"));
    fs::create_dir_all(&shots_dir).map_err(|e| e.to_string())?;
    let progress = out.join(format!("install-progress-{mode}.log"));
    for p in [&serial, &marks_log, &sock, &progress] {
        let _ = fs::remove_file(p);
    }
    let kvm = kvm_usable();
    let mut cmd = base_cmd(&VmSpec {
        mode: &mode,
        mem,
        smp,
        cpu: &cpu,
        serial: &serial,
        marks: &marks_log,
        sock: &sock,
        smbios_serial: format!("AVYX-CI-INSTALL-{user}@{desktop}{}", if encrypt { "+luks" } else { "" }),
        kvm,
        secure,
        ser_sock: None,
    });
    for x in [
        "-drive".to_string(), format!("file={},if=none,id=target,format=raw", disk.display()),
        "-device".to_string(), "virtio-blk-pci,drive=target".to_string(),
        "-cdrom".to_string(), iso, "-boot".to_string(), "order=d".to_string(),
    ] {
        cmd.push(x);
    }
    if mode == "uefi" {
        add_uefi(&mut cmd, &out, &format!("install-{mode}"), secure)?;
    }
    let t0 = Instant::now();
    let mut child = spawn_qemu(&cmd, &out.join(format!("install-qemu-{mode}.log")))?;
    let mut qmp = match Qmp::connect(&sock, Duration::from_secs(60)) {
        Ok(q) => Some(q),
        Err(e) => {
            let _ = child.kill();
            return Err(e);
        }
    };

    let mut marks: Vec<(String, f64, String)> = Vec::new();
    let mut seen = 0u64;
    let mut last_shot = -999.0f64;
    let mut reason = String::from("timeout");
    loop {
        sleep(Duration::from_secs(1));
        let el = t0.elapsed().as_secs_f64();
        if let Ok(Some(_)) = child.try_wait() {
            reason = "guest powered off".into();
            break;
        }
        if el > inst_timeout {
            break;
        }
        for line in read_new_lines(&marks_log, &mut seen) {
            if let Some((name, text)) = parse_mark(&line) {
                if !name.starts_with("install") {
                    continue;
                }
                if !marks.iter().any(|m| m.0 == name) {
                    marks.push((name, round1(el), text.clone()));
                }
                println!("[{el:7.1}s] {text}");
                if let Ok(mut pf) = OpenOptions::new().create(true).append(true).open(&progress) {
                    let _ = writeln!(pf, "[{el:7.1}s] {text}");
                }
            }
        }
        if el - last_shot >= 20.0 {
            if let Some(q) = qmp.as_mut() {
                // the guest may power off between the check above and this call: a failed screenshot is not a failed install
                let _ = q.cmd("screendump", json!({"filename": shots_dir.join(format!("install-{:04}s.png", el as u64)).to_string_lossy(), "format": "png"}));
            }
            last_shot = el;
        }
    }
    stop_qemu(&mut qmp, &mut child);
    let has = |n: &str| marks.iter().any(|m| m.0 == n);
    let ok = has("install_done") && !has("install_failed");

    let mut result = Map::new();
    result.insert("mode".into(), json!(mode));
    result.insert("user".into(), json!(user));
    result.insert("desktop".into(), json!(desktop));
    result.insert("encrypted".into(), json!(encrypt));
    result.insert("secure_boot_firmware".into(), json!(secure));
    result.insert("install_ok".into(), json!(ok));
    result.insert("reason".into(), json!(reason));
    result.insert("wall_seconds".into(), json!(round1(t0.elapsed().as_secs_f64())));
    result.insert("accel".into(), json!(if kvm { "kvm" } else { "tcg" }));
    let mut im = Map::new();
    for (n, _, l) in &marks {
        if n != "install_log" && n != "install_logfile" {
            im.insert(n.clone(), json!(l));
        }
    }
    result.insert("install_marks".into(), Value::Object(im));

    let mut boot_ok = false;
    if ok {
        let disk_s = disk.to_string_lossy().to_string();
        if encrypt {
            // 1. the raw disk, looked at from outside the guest
            result.insert("luks_disk_evidence".into(), luks_disk_evidence(&disk));
            // 2. a wrong passphrase must not start the system (three wrong ones typed at the prompt)
            let w = boot_full(&BootOpts {
                iso: None,
                disk: Some(disk_s.clone()),
                esp_dir: None,
                out: out.join("installed-boot-wrong-passphrase"),
                mode: mode.clone(),
                timeout: 420,
                mem,
                smp,
                cpu: cpu.clone(),
                secure,
                luks_pass: Some("wrong-passphrase-1234".into()),
                luks_wrong: true,
                stop_mark: None,
            });
            match w {
                Ok(b) => {
                    result.insert("wrong_passphrase_prompts_answered".into(), json!(b.typed));
                    result.insert("wrong_passphrase_system_started".into(), json!(b.reached_userspace));
                    result.insert("wrong_passphrase_reason".into(), json!(b.reason));
                    result.insert("wrong_passphrase_rejected".into(), json!(b.typed >= 3 && !b.reached_userspace));
                }
                Err(e) => {
                    eprintln!("wrong-passphrase boot test error: {e}");
                    result.insert("wrong_passphrase_error".into(), json!(e));
                }
            }
        }
        // 3. the installed system, started alone from the disk (typing the right passphrase at the prompt when the disk is encrypted)
        let r = boot_full(&BootOpts {
            iso: None,
            disk: Some(disk_s),
            esp_dir: None,
            out: out.join("installed-boot"),
            mode: mode.clone(),
            timeout: boot_timeout,
            mem,
            smp,
            cpu: cpu.clone(),
            secure,
            luks_pass: if encrypt { Some(luks_pass.clone()) } else { None },
            luks_wrong: false,
            stop_mark: None,
        });
        match r {
            Ok(b) => {
                boot_ok = b.desktop;
                if encrypt {
                    result.insert("installed_boot_prompts_answered".into(), json!(b.typed));
                }
            }
            Err(e) => {
                eprintln!("installed-system boot test error: {e}");
                result.insert("installed_system_boot_error".into(), json!(e));
            }
        }
    }
    result.insert("installed_system_reached_desktop".into(), json!(boot_ok));
    let _ = fs::remove_file(&disk);
    let pretty = serde_json::to_string_pretty(&Value::Object(result)).unwrap_or_default();
    fs::write(out.join(format!("install-result-{mode}.json")), &pretty).map_err(|e| e.to_string())?;
    println!("{pretty}");
    Ok(ok && boot_ok)
}

/// Counts how often each needle occurs in `len` bytes of the file starting at `start` (matches that span two read blocks are found too).
fn count_in_range(f: &mut File, start: u64, len: u64, needles: &[&[u8]]) -> Vec<usize> {
    let mut hits = vec![0usize; needles.len()];
    let maxn = needles.iter().map(|n| n.len()).max().unwrap_or(1);
    let block = 8usize << 20;
    let mut pos = 0u64;
    let mut carry: Vec<u8> = Vec::new();
    while pos < len {
        let n = block.min((len - pos) as usize);
        let mut buf = vec![0u8; n];
        if f.seek(SeekFrom::Start(start + pos)).is_err() || f.read_exact(&mut buf).is_err() {
            break;
        }
        let carry_len = carry.len();
        let mut data = std::mem::take(&mut carry);
        data.extend_from_slice(&buf);
        for (i, nd) in needles.iter().enumerate() {
            if nd.is_empty() || data.len() < nd.len() {
                continue;
            }
            // a match entirely inside the carried bytes was counted in the previous block
            hits[i] += data.windows(nd.len()).enumerate().filter(|(k, w)| *w == *nd && *k + nd.len() > carry_len).count();
        }
        carry = data[data.len().saturating_sub(maxn.saturating_sub(1))..].to_vec();
        pos += n as u64;
    }
    hits
}

/// The raw disk image as seen from outside the guest, checked by the harness itself: the last partition starts with a LUKS2 header, carries no ext4
/// file system, and none of the names of an ordinary Linux root file system appear in its first 256 MiB. The readable /boot partition (the one
/// before it) is scanned the same way as the control: there the scan must find the kernel's file name.
fn luks_disk_evidence(disk: &Path) -> Value {
    let mut r = Map::new();
    let fail = |mut r: Map<String, Value>, why: &str| {
        r.insert("error".into(), json!(why));
        r.insert("verdict_ok".into(), json!(false));
        Value::Object(r)
    };
    let Ok(sf) = Command::new("sfdisk").arg("-J").arg(disk).output() else { return fail(r, "sfdisk is not available") };
    let js: Value = serde_json::from_slice(&sf.stdout).unwrap_or(Value::Null);
    let parts = js["partitiontable"]["partitions"].as_array().cloned().unwrap_or_default();
    r.insert("partitions".into(), json!(parts.len()));
    r.insert("partition_table".into(), json!(js["partitiontable"]["label"].as_str().unwrap_or("?")));
    if parts.len() < 2 {
        return fail(r, "the disk has fewer than two partitions");
    }
    let span = |i: usize| (parts[i]["start"].as_u64().unwrap_or(0) * 512, parts[i]["size"].as_u64().unwrap_or(0) * 512);
    let (lstart, lsize) = span(parts.len() - 1);
    let (bstart, bsize) = span(parts.len() - 2);
    let Ok(mut f) = File::open(disk) else { return fail(r, "cannot open the disk image") };
    let mut read_at = |off: u64, n: usize| -> Vec<u8> {
        let mut b = vec![0u8; n];
        if f.seek(SeekFrom::Start(off)).is_err() || f.read_exact(&mut b).is_err() {
            b.clear();
        }
        b
    };
    let head = read_at(lstart, 8);
    let luks_magic = head.len() == 8 && head[..6] == *b"LUKS\xba\xbe";
    let luks_version = if head.len() == 8 { u16::from_be_bytes([head[6], head[7]]) } else { 0 };
    let ext4_in_luks = read_at(lstart + 1080, 2) == [0x53, 0xef];
    let ext4_in_boot = read_at(bstart + 1080, 2) == [0x53, 0xef];
    r.insert("luks_header_magic".into(), json!(luks_magic));
    r.insert("luks_version".into(), json!(luks_version));
    r.insert("ext4_magic_in_last_partition".into(), json!(ext4_in_luks));
    r.insert("ext4_magic_in_boot_partition".into(), json!(ext4_in_boot));
    let needles: [&[u8]; 4] = [b"vmlinuz", b"systemd", b"/usr/lib", b"lost+found"];
    let names = ["vmlinuz", "systemd", "usr_lib", "lost_found"];
    let scan = lsize.min(256 << 20);
    let in_luks = count_in_range(&mut f, lstart, scan, &needles);
    let in_boot = count_in_range(&mut f, bstart, bsize.min(512 << 20), &needles);
    let mut ml = Map::new();
    let mut mb = Map::new();
    for (i, n) in names.iter().enumerate() {
        ml.insert((*n).into(), json!(in_luks[i]));
        mb.insert((*n).into(), json!(in_boot[i]));
    }
    r.insert("plaintext_names_in_last_partition_first_256mib".into(), Value::Object(ml));
    r.insert("plaintext_names_in_boot_partition_control".into(), Value::Object(mb));
    let none_in_luks = in_luks.iter().sum::<usize>() == 0;
    let control_ok = in_boot[0] > 0; // the readable /boot partition does contain the kernel's file name: the scan works
    r.insert("verdict_ok".into(), json!(luks_magic && luks_version == 2 && !ext4_in_luks && ext4_in_boot && none_in_luks && control_ok));
    Value::Object(r)
}

/// Secure Boot really enforces: the same unsigned EFI program (given as a directory with EFI/BOOT/BOOTX64.EFI that prints the mark
/// `unsigned_loader_ran` on the second serial port) is started twice, with the plain firmware (it must run: the test program works) and with the
/// Secure Boot firmware (it must be refused).
fn sbtest(a: &HashMap<String, String>) -> Res<bool> {
    let esp = a.get("esp").cloned().ok_or("need --esp DIR (with EFI/BOOT/BOOTX64.EFI, not signed)")?;
    let out = PathBuf::from(a.get("out").cloned().ok_or("need --out")?);
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut ran = [false; 2];
    for (i, (name, secure)) in [("secure-boot-off", false), ("secure-boot-on", true)].into_iter().enumerate() {
        let r = boot_full(&BootOpts {
            iso: None,
            disk: None,
            esp_dir: Some(esp.clone()),
            out: out.join(name),
            mode: "uefi".into(),
            timeout: 90,
            mem: 1024,
            smp: 1,
            cpu: "SandyBridge".into(),
            secure,
            luks_pass: None,
            luks_wrong: false,
            stop_mark: Some("unsigned_loader_ran".into()),
        });
        match r {
            Ok(b) => ran[i] = b.marks.iter().any(|m| m.0 == "unsigned_loader_ran"),
            Err(e) => eprintln!("unsigned-loader test ({name}): {e}"),
        }
    }
    let refused = ran[0] && !ran[1];
    let v = json!({
        "unsigned_loader_started_with_secure_boot_off": ran[0],
        "unsigned_loader_started_with_secure_boot_on": ran[1],
        "refused_by_secure_boot": refused,
    });
    let pretty = serde_json::to_string_pretty(&v).unwrap_or_default();
    fs::write(out.join("unsigned-loader.json"), &pretty).map_err(|e| e.to_string())?;
    println!("{pretty}");
    Ok(refused)
}

// ------------------------------------------------------------------------------------------------ release notes

fn jload(p: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(p).ok()?).ok()
}

/// The text a guest mark printed, without the `AVYX_MARK name` prefix.
fn mark_val(v: &Value, name: &str) -> Option<String> {
    let l = v.get("marks")?.get(name)?.get("line")?.as_str()?;
    Some(l.strip_prefix(&format!("AVYX_MARK {name}")).unwrap_or(l).trim().to_string())
}

fn kv(s: &str, key: &str) -> Option<String> {
    s.split_whitespace().find_map(|t| t.strip_prefix(&format!("{key}=")).map(|x| x.to_string()))
}

/// `avyx-qemu notes --results DIR --version V --sha COMMIT --run-url URL --iso FILE --sha256 HEX --out FILE`
/// Writes release notes from the MEASURED test results only and prints `verdict=verified` or `verdict=failed`.
fn notes(a: &HashMap<String, String>) -> Res<bool> {
    let g = |k: &str| a.get(k).cloned().ok_or(format!("need --{k}"));
    let res = PathBuf::from(g("results")?);
    let (version, sha, run_url, sha256) = (g("version")?, g("sha")?, g("run-url")?, g("sha256")?);
    let repo = a.get("repo").cloned().unwrap_or_else(|| "Shree-2010/avyx-os".into());
    let size = fs::metadata(g("iso")?).map(|m| m.len()).unwrap_or(0);

    let mut checks: Vec<(String, bool, String)> = Vec::new();
    let mut mode_rows = String::new();
    let mut sec = String::new();
    let mut apps = String::new();
    for mode in ["uefi", "bios"] {
        let up = if mode == "uefi" { "UEFI" } else { "BIOS" };
        match jload(&res.join(format!("test/result-{mode}.json"))) {
            None => checks.push((format!("Live boot, {up}"), false, "no result was produced".into())),
            Some(v) => {
                let ok = v["reached_desktop"].as_bool().unwrap_or(false);
                let idle = v["idle_ram_used_mb"].as_u64();
                // the time the desktop session was ready (the idle mark comes 25 s later, after the RAM settles, and is not a boot time)
                let t = mark_val(&v, "shell_ready").and_then(|l| kv(&l, "uptime"));
                let started: Vec<(String, bool)> = v["marks"].as_object().into_iter().flatten().filter(|(k, _)| k.starts_with("app_")).map(|(k, val)| (k.trim_start_matches("app_").to_string(), val["line"].as_str().unwrap_or("").contains("running=true"))).collect();
                if !started.is_empty() {
                    let all = started.iter().all(|a| a.1);
                    checks.push((
                        format!("Applications start from the shell, {up}"),
                        all,
                        started.iter().map(|(n, ok)| format!("{n}: {}", if *ok { "running" } else { "NOT running" })).collect::<Vec<_>>().join(", "),
                    ));
                }
                checks.push((format!("Live boot, {up}"), ok, if ok { "desktop reached".into() } else { format!("stopped: {}", v["reason_stopped"].as_str().unwrap_or("unknown")) }));
                mode_rows.push_str(&format!(
                    "| {up} | {} | {} | {} MB | {} |\n",
                    if ok { "yes" } else { "**NO**" },
                    t.map(|t| format!("{t} s")).unwrap_or_else(|| "n/a".into()),
                    idle.map(|x| x.to_string()).unwrap_or_else(|| "n/a".into()),
                    v["cpu_model"].as_str().unwrap_or("?"),
                ));
                if let Some(gc) = mark_val(&v, "glass_compositor") {
                    if gc.contains("present=true") {
                        let missing = kv(&gc, "missing_libs").unwrap_or_default();
                        let runs = gc.contains("version=[") && !gc.contains("version=[]");
                        checks.push((
                            format!("Liquid compositor binary starts and has all its libraries, {up}"),
                            runs && missing == "0",
                            gc.clone(),
                        ));
                    }
                }
                if let Some(w) = mark_val(&v, "wallpapers") {
                    let n = kv(&w, "files").and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
                    let same = |k: &str| kv(&w, k).and_then(|x| x.parse::<u32>().ok()) == Some(n);
                    checks.push((
                        format!("Wallpapers: every file is a different picture and every desktop's picker lists all of them, {up}"),
                        n >= 3 && same("distinct") && same("gnome_xml") && same("kde_packs") && same("xfce_links"),
                        w.clone(),
                    ));
                }
                if mode == "uefi" {
                    for (k, val) in v["marks"].as_object().into_iter().flatten() {
                        let line = val["line"].as_str().unwrap_or("");
                        let line = line.strip_prefix(&format!("AVYX_MARK {k}")).unwrap_or(line).trim();
                        if let Some(name) = k.strip_prefix("security_") {
                            sec.push_str(&format!("- {name}: `{line}`{}\n", if name == "apparmor" && line.contains("profiles=0") { "  **WARNING: no profiles are loaded, so AppArmor protects nothing**" } else { "" }));
                        } else if k == "brave_headless" && line.contains("FAIL") {
                            apps.push_str("- brave_headless: the windowless `--dump-dom` test did not finish in its time limit on the 2-vCPU test VM. The real check is `brave_gui` below, which starts the normal window.\n");
                        } else if k == "glass_compositor" && line.contains("present=false") {
                            apps.push_str("- glass_compositor: **not included in this image** (its build failed); the desktop runs on the stock Debian labwc without the refraction material.\n");
                        } else if k == "compositor_in_use" {
                            apps.push_str(&format!("- compositor_in_use: `{line}` (the liquid compositor is only started on real GPU drivers; this VM has none, so the stock compositor ran here)\n"));
                        } else if k == "compat_wine_run" && line.contains("FAIL") {
                            apps.push_str(&format!("- {k}: **{line}** — Wine did not run a Windows console program in the test VM (details in the evidence branch).\n"));
                        } else if (k == "fw_netns" || k == "enc_vault") && !line.contains("result=PASS") {
                            apps.push_str(&format!("- {k}: **{line}** — this check did not pass in the test VM (details in the evidence branch).\n"));
                        } else if k == "enc_veracrypt_run" && (line.contains("FAIL") || line.contains("FOUND")) {
                            apps.push_str(&format!("- {k}: **{line}** — the VeraCrypt create/mount round trip did not complete in the test VM.\n"));
                        } else if k.starts_with("compat_") || k.starts_with("fw_") || k.starts_with("enc_") || k.starts_with("brave") || matches!(k.as_str(), "python_packages" | "icon_theme" | "icon_pack_mactahoe" | "password_set" | "mpv_version" | "kernel" | "glass_compositor" | "wallpapers" | "wifi_stack") {
                            apps.push_str(&format!("- {k}: `{line}`\n"));
                        }
                    }
                }
            }
        }
        match jload(&res.join(format!("install/{mode}/install-result-{mode}.json"))) {
            None => checks.push((format!("Install to a blank disk, {up}"), false, "no result was produced".into())),
            Some(v) => {
                let ok = v["install_ok"].as_bool().unwrap_or(false);
                let boot = v["installed_system_reached_desktop"].as_bool().unwrap_or(false);
                checks.push((
                    format!("Install to a blank disk, {up}, then boot the installed disk"),
                    ok && boot,
                    format!("install {} ({:.0} s), installed system {}", if ok { "finished" } else { "FAILED" }, v["wall_seconds"].as_f64().unwrap_or(0.0), if boot { "reached the desktop" } else { "did NOT reach the desktop" }),
                ));
            }
        }
    }
    // Secure Boot: the live ISO started by firmware that enforces it (Microsoft's keys enrolled, as on a PC)
    let sb_title = "Secure Boot enforced by the firmware: the live ISO starts (UEFI test firmware with Microsoft keys)";
    match jload(&res.join("secureboot/result-uefi.json")) {
        None => checks.push((sb_title.into(), false, "no result was produced".into())),
        Some(v) => {
            let desktop = v["reached_desktop"].as_bool().unwrap_or(false);
            let sb = mark_val(&v, "security_secureboot").unwrap_or_default();
            let lock = mark_val(&v, "security_lockdown").unwrap_or_default();
            checks.push((
                sb_title.into(),
                desktop && sb.starts_with("enabled"),
                format!("desktop {}; the guest reads Secure Boot: {}; kernel lockdown: {}", if desktop { "reached" } else { "NOT reached" }, if sb.is_empty() { "no report" } else { sb.as_str() }, if lock.is_empty() { "no report" } else { lock.as_str() }),
            ));
        }
    }
    let un_title = "Secure Boot refuses a program that is not signed (the same program does run with Secure Boot off)";
    match jload(&res.join("secureboot-unsigned/unsigned-loader.json")) {
        None => checks.push((un_title.into(), false, "no result was produced".into())),
        Some(v) => {
            let off = v["unsigned_loader_started_with_secure_boot_off"].as_bool().unwrap_or(false);
            let on = v["unsigned_loader_started_with_secure_boot_on"].as_bool().unwrap_or(false);
            checks.push((un_title.into(), v["refused_by_secure_boot"].as_bool().unwrap_or(false), format!("Secure Boot off: {}; Secure Boot on: {}", if off { "started" } else { "did NOT start (the test program is broken)" }, if on { "STARTED (not enforced)" } else { "refused" })));
        }
    }
    let enc_title = "Install with whole-disk encryption under Secure Boot, then start the installed disk by typing the passphrase (UEFI)";
    match jload(&res.join("install-encrypted/uefi/install-result-uefi.json")) {
        None => {
            checks.push((enc_title.into(), false, "no result was produced".into()));
            checks.push(("Encrypted disk seen from outside the VM: LUKS2 header, no ext4, no readable file names".into(), false, "no result was produced".into()));
            checks.push(("Encrypted disk: three wrong passphrases do not start the system".into(), false, "no result was produced".into()));
        }
        Some(v) => {
            let ok = v["install_ok"].as_bool().unwrap_or(false);
            let boot = v["installed_system_reached_desktop"].as_bool().unwrap_or(false);
            let ib = jload(&res.join("install-encrypted/uefi/installed-boot/result-uefi.json"));
            let mk = |n: &str| ib.as_ref().and_then(|b| mark_val(b, n)).unwrap_or_default();
            let (luks, sb, root) = (mk("luks_status"), mk("security_secureboot"), mk("security_disk_encryption"));
            checks.push((
                enc_title.into(),
                ok && boot && root.starts_with("root_on_luks") && sb.starts_with("enabled"),
                format!(
                    "install {}; installed system {}; passphrase prompts answered: {}; the guest reports root on LUKS: {}, {}; Secure Boot: {}",
                    if ok { "finished" } else { "FAILED" },
                    if boot { "reached the desktop" } else { "did NOT reach the desktop" },
                    v["installed_boot_prompts_answered"].as_u64().unwrap_or(0),
                    if root.is_empty() { "no report" } else { root.as_str() },
                    if luks.is_empty() { "no cryptsetup report".to_string() } else { luks.clone() },
                    if sb.is_empty() { "no report" } else { sb.as_str() },
                ),
            ));
            let ev = &v["luks_disk_evidence"];
            checks.push((
                "Encrypted disk seen from outside the VM: LUKS2 header, no ext4, no readable file names".into(),
                ev["verdict_ok"].as_bool().unwrap_or(false),
                format!(
                    "LUKS magic {}, version {}, ext4 magic on that partition {}; file names of a Linux system found in its first 256 MiB: {}; the same scan finds the kernel name on the readable /boot partition: {}",
                    ev["luks_header_magic"], ev["luks_version"], ev["ext4_magic_in_last_partition"],
                    ev["plaintext_names_in_last_partition_first_256mib"],
                    ev["plaintext_names_in_boot_partition_control"]["vmlinuz"],
                ),
            ));
            checks.push((
                "Encrypted disk: three wrong passphrases do not start the system".into(),
                v["wrong_passphrase_rejected"].as_bool().unwrap_or(false),
                format!("prompts answered with a wrong passphrase: {}; system started: {}; {}", v["wrong_passphrase_prompts_answered"], v["wrong_passphrase_system_started"], v["wrong_passphrase_reason"].as_str().unwrap_or("")),
            ));
        }
    }
    // The compiled programs (tools/elf-check.sh reads the properties from the built files): position independent, full RELRO, non-executable stack, no symbols;
    // the glass compositor (a C program) must also have the stack protector. Stable Rust has no stack protector, so it is not asked of the Rust programs.
    let elf_title = "Compiled programs are hardened: position independent, full RELRO, non-executable stack, no symbols (the AVYX programs and the liquid compositor, measured on the built files)";
    let elf_rep = fs::read_to_string(res.join("elf-hardening.report")).ok();
    let comp_rep = fs::read_to_string(res.join("elf-hardening-compositor.report")).ok();
    match &elf_rep {
        None => checks.push((elf_title.into(), false, "no result was produced".into())),
        Some(rep) => {
            let last = rep.lines().rev().find(|l| l.starts_with("total=")).unwrap_or("");
            let num = |k: &str| kv(last, k).and_then(|x| x.parse::<u32>().ok());
            let (n, ok, failing) = (num("total").unwrap_or(0), num("ok").unwrap_or(0), num("failing").unwrap_or(u32::MAX));
            let comp_ok = comp_rep.as_ref().map(|c| c.lines().any(|l| l == "total=1 ok=1 failing=0"));
            checks.push((
                elf_title.into(),
                n >= 15 && failing == 0 && comp_ok != Some(false),
                format!(
                    "{ok} of {n} AVYX programs have every property; liquid compositor: {}",
                    match comp_ok { Some(true) => "hardened, with stack protector", Some(false) => "NOT hardened", None => "not in this image" }
                ),
            ));
        }
    }
    let scan_title = "No key, token or password in the files AVYX added to the image or that the build generated (secret scan of the finished image)";
    match fs::read_to_string(res.join("secret-scan-image.txt")) {
        Err(_) => checks.push((scan_title.into(), false, "no result was produced".into())),
        Ok(t) => {
            let clean = t.lines().any(|l| l == "RESULT=clean");
            let counts = t.lines().find(|l| l.starts_with("files in the image")).unwrap_or("").to_string();
            let found: Vec<&str> = t.lines().filter(|l| l.contains("characters)") || l.starts_with("sensitive file name") || l.starts_with("etc/machine-id")).take(5).collect();
            checks.push((scan_title.into(), clean, if clean { counts } else { format!("FOUND (only the first four characters are shown): {}", found.join(" | ")) }));
        }
    }
    checks.push(("ISO size at most 1.98 GB".into(), size > 0 && size <= 1_980_000_000, format!("{:.3} GB ({:.0} MiB)", size as f64 / 1e9, size as f64 / 1048576.0)));
    // the desktops the installer offers: each installed to a blank disk (UEFI) and the installed disk booted. GNOME is
    // part of the checks above (KDE Plasma is the choice the installer offers first); the others are listed here (Xfce and KDE Plasma are downloaded
    // from the Debian mirrors during the installation, so they depend on the network of the test machine)
    let mut desk_rows = String::new();
    for (de, title) in [("gnome", "GNOME (on the ISO, the desktop of the live session)"), ("avyx", "AVYX Desktop (on the ISO)"), ("xfce", "Xfce (downloaded while installing)"), ("kde", "KDE Plasma (the default choice; downloaded while installing)")] {
        let dir = if de == "gnome" { "install".to_string() } else { format!("install-desktop-{de}") };
        match jload(&res.join(format!("{dir}/uefi/install-result-uefi.json"))) {
            None => desk_rows.push_str(&format!("| {title} | not run | | |\n")),
            Some(v) => {
                let ok = v["install_ok"].as_bool().unwrap_or(false);
                let boot = v["installed_system_reached_desktop"].as_bool().unwrap_or(false);
                let ib = jload(&res.join(format!("{dir}/uefi/installed-boot/result-uefi.json")));
                let sess = ib.as_ref().and_then(|b| mark_val(b, "desktop_session"));
                let mut sess = sess.unwrap_or_else(|| if de == "avyx" { "AVYX desktop (own session)".into() } else { "no desktop_session mark".into() });
                if de == "avyx" {
                    // the installed AVYX desktop starts locked; the test switches the start-up lock off for its user and restarts the shell, then opens two applications and shows Dark and Light
                    let g = |n: &str| ib.as_ref().and_then(|b| mark_val(b, n)).unwrap_or_else(|| "no report".into());
                    sess.push_str(&format!(
                        "`<br>unlocked for the test: `{}`<br>Store: `{}`, Files: `{}`, Dark: `{}`, Light: `{}",
                        g("shell_unlocked"),
                        g("avyx_tour_store"),
                        g("avyx_tour_files"),
                        g("avyx_tour_dark"),
                        g("avyx_tour_light")
                    ));
                }
                if de == "xfce" {
                    // the AVYX shell is the bar, widgets and dock of Xfce; the classic panel and Plank only when it cannot start
                    let bar = ib.as_ref().and_then(|b| mark_val(b, "xfce_bar")).unwrap_or_else(|| "no report".into());
                    sess.push_str(&format!("`<br>top bar, dock, widgets: `{bar}"));
                }
                if de == "kde" {
                    // the genie-style minimise and jelly-style window move: whether KWin loaded them in the test VM (the look is not judged by the tests)
                    let motion = ib.as_ref().and_then(|b| mark_val(b, "kde_motion")).unwrap_or_else(|| "no report".into());
                    sess.push_str(&format!("`<br>liquid window motion (KWin): `{motion}"));
                }
                desk_rows.push_str(&format!(
                    "| {title} | {} ({:.0} s) | {} | `{}` |\n",
                    if ok { "installed" } else { "**FAILED**" },
                    v["wall_seconds"].as_f64().unwrap_or(0.0),
                    if boot { "yes" } else { "**NO**" },
                    sess
                ));
            }
        }
    }
    let verified = checks.iter().all(|c| c.1);

    let mut o = String::new();
    o.push_str(&format!("# AVYX OS {version}\n\n"));
    if verified {
        o.push_str("**Automated tests: all passed** (in QEMU, see \"Not verified\" below).\n\n");
    } else {
        o.push_str("**UNVERIFIED BUILD: at least one automated test FAILED. Do not treat this ISO as working.**\n\n");
    }
    o.push_str(&format!("- Commit: `{sha}`\n- Build and tests: {run_url}\n- Evidence (screenshots, logs): https://github.com/{repo}/tree/ci-debian\n- SHA-256 of the ISO: `{sha256}`\n- ISO size: {:.0} MiB\n\n", size as f64 / 1048576.0));
    o.push_str("## Test results (this build)\n\n| Test | Result | Detail |\n|---|---|---|\n");
    for (n, ok, d) in &checks {
        o.push_str(&format!("| {n} | {} | {d} |\n", if *ok { "PASS" } else { "**FAIL**" }));
    }
    o.push_str(&format!("\n## Desktop choices in the installer (UEFI, installed to a blank disk, then booted)\n\n| Desktop | Install | Installed disk reaches the desktop | Session |\n|---|---|---|---|\n{desk_rows}\nThe live session is GNOME. Later the desktop can be changed with `sudo apt update && sudo tasksel`. Xfce and KDE Plasma need an internet connection while installing and are not part of the pass/fail verdict above, because they depend on the network of the machine that ran the test.\n"));
    o.push_str("\n## Measured in the test virtual machine (2 vCPU, 4 GB, no GPU)\n\n| Firmware | Desktop reached | Kernel start to desktop session ready | RAM used at idle (25 s later) | Virtual CPU |\n|---|---|---|---|---|\n");
    o.push_str(&mode_rows);
    o.push_str("\nBoot time counts from the start of the kernel; firmware and boot-menu time are not included. The test machine is not an old Intel i3 laptop.\n");
    if !apps.is_empty() {
        o.push_str(&format!("\n## Applications and image contents\n\n{apps}"));
    }
    if !sec.is_empty() {
        o.push_str(&format!("\n## Security, measured on the running live system\n\n{sec}\nThese are measurements of settings, not a guarantee. No operating system is unhackable.\n"));
    }
    if let Some(rep) = &elf_rep {
        let files: Vec<&str> = rep.lines().filter(|l| l.starts_with("file=")).collect();
        let count = |k: &str, v: &str| files.iter().filter(|l| kv(l, k).as_deref() == Some(v)).count();
        let paths: u32 = files.iter().filter_map(|l| kv(l, "paths")).filter_map(|x| x.parse::<u32>().ok()).sum();
        let n = files.len();
        o.push_str(&format!(
            "\n## Security, measured on the built files\n\n- AVYX programs (Rust): {n}; position independent: {}; full RELRO: {}; non-executable stack: {}; without symbols: {}; stack protector: {} (stable Rust does not offer one); Intel CET markers: {}\n- strings that look like a folder of a development or build machine (/home/..., /root/..., /work/...) found in those programs: {paths}. This counts every such string, so it can include folders of the installed system that a program names on purpose; it is a count, not a pass/fail check, and the Rust programs are built with the build machine's own folder names replaced\n",
            count("pie", "yes"), count("relro", "full"), count("nx", "yes"), count("stripped", "yes"), count("canary", "yes"), count("cet", "yes"),
        ));
        if let Some(c) = comp_rep.as_ref().and_then(|c| c.lines().find(|l| l.starts_with("file=")).map(|l| l.to_string())) {
            o.push_str(&format!("- liquid compositor (C): position independent: {}; full RELRO: {}; non-executable stack: {}; without symbols: {}; stack protector: {}; checked libc calls imported: {}; Intel CET markers: {}\n",
                kv(&c, "pie").unwrap_or_default(), kv(&c, "relro").unwrap_or_default(), kv(&c, "nx").unwrap_or_default(), kv(&c, "stripped").unwrap_or_default(), kv(&c, "canary").unwrap_or_default(), kv(&c, "fortify").unwrap_or_default(), kv(&c, "cet").unwrap_or_default()));
        }
        if let Ok(sys) = fs::read_to_string(res.join("elf-system.report")) {
            let sf: Vec<&str> = sys.lines().filter(|l| l.starts_with("file=")).collect();
            let c = |k: &str, v: &str| sf.iter().filter(|l| kv(l, k).as_deref() == Some(v)).count();
            o.push_str(&format!(
                "- programs of the Debian packages in /usr/bin and /usr/sbin (built by Debian with its own settings, not changed by AVYX): {}; with position independence, full RELRO, non-executable stack and no symbols: {}; with only partial RELRO: {}; not position independent: {}\n",
                sf.len(), c("ok", "yes"), c("relro", "partial"), c("pie", "no"),
            ));
        }
        o.push_str("- Secret scan of the finished image (files AVYX added and files the build generated; files that Debian packages own come from the Debian archive and are only counted): see the table above\n\nThese make the programs harder to exploit and keep the build machine out of them. They do not make anything unhackable, and they do not hide the programs: AVYX's own code is open source (MIT licence), its source is public and anyone can read it, so there is nothing secret in it to protect. Programs of the Debian packages are as hardened as Debian builds them, which the line above measures.\n");
    }
    o.push_str("\n## Not verified\n\n- Booting on real hardware (any real laptop, including old Intel i3 models)\n- Secure Boot on real PCs: it was tested only with QEMU's OVMF test firmware that has Microsoft's keys enrolled. A real PC's firmware can differ (older keys, custom keys, vendor quirks). The initial RAM disk is neither signed nor measured (no TPM is used)\n- Wi-Fi, Bluetooth, sound, camera, touchpad gestures, brightness keys, suspend and battery on real devices. For Wi-Fi only the software stack is tried, with a virtual radio (see `wifi_stack` above); a real chip, its driver and its firmware are not\n- GPU acceleration, and AVYX Liquid (the refraction on the dock, top bar and widgets) on real GPUs: the liquid compositor starts only on real GPU drivers, the test machine has none and runs the stock compositor. The refraction was verified separately in a headless software-GL lab (evidence: branch `ci-glass`), not in this ISO test\n- Programs from other systems: only the tools' presence and a Windows console program under Wine were tested here. Real Windows installers and games, installing apps from Flathub (only a metadata request to Flathub is tried, see `compat_flathub_metadata` above) and Android apps (Waydroid needs a real GPU, kernel support and an Android image downloaded at set-up) were not run. macOS programs cannot run on Linux and are not supported\n- Encryption and the firewall: the firewall and the vault were exercised in the test VM only (network namespace, a 32 MB vault); unlocking a real BitLocker drive was not tested (no BitLocker volume can be made on Linux). The installer's whole-disk encryption (LUKS2) was tested in the VM only: how long the unlock takes on a slow old disk and CPU was not measured, and the kernel and initial RAM disk on the readable /boot partition are not protected against someone who can touch the machine\n- The dock hides and reappears (auto-hide; the top bar never hides), the per-application menus and the desktop widgets: checked in the headless lab with screenshots, not on real hardware\n- Light, Dark and Automatic appearance (Automatic: light from 07:00 to 19:00 by the computer's clock) and the macOS-style look (flat panes, grouped Settings, blue accent): screenshots of both appearances were checked in the headless lab, not on real hardware; the look follows macOS conventions with original artwork, it is not a copy of macOS\n- Search or Ask (the capsule under the menu bar, the launcher's sums, `>` commands and web-search line): drawn and checked in the headless lab with screenshots; the web search needs a network and a browser and was not run, and the microphone button (switches the microphone on or off, no voice assistant, no AI) was not tried with a real microphone\n- Translucent windows and motion: windows, sidebars, cards and menus are translucent AVYX Glass surfaces, and windows, menus, the launcher, toasts and notifications fade in and out, the dock icons ease while the pointer moves and controls fade between their states; this was photographed in the headless lab (the launcher half faded in and out), not on real hardware. Opening and closing windows inside the compositor (scaling, the minimise \"genie\"), switching between desktops and other compositor animations are not done (the KDE Plasma desktop is the exception: its own window motion, see the next point)\n- KDE Plasma window motion, Magic Lamp (minimising) and Wobbly Windows: the first start of the KDE session asks KWin to load these two effects and keeps them only when KWin reports them loaded and is still running afterwards. They need OpenGL compositing and the test machine has no 3D graphics, so the KDE row above shows them as not loaded and they are left off there; they were not seen working in this test and are meant for computers with a real GPU\n- The MacTahoe icon pack (by vinceliuice, GPL-3.0) is the default icon pack: the build fetches the author\u{2019}s repository at one pinned commit and runs the author\u{2019}s own installer, and nothing in it was drawn or edited by AVYX (the two variants that repeat the main one and the icon `start-here`, which is the Apple logo, are not kept). It contains recreations of Apple\u{2019}s own application icons, which are Apple\u{2019}s trademarks; AVYX OS is not affiliated with Apple, and the pack is included because the project owner asked for it exactly as published. The icons that the pack does not draw (AVYX\u{2019}s own applications) come from AVYX Aura. What the booted image contains is listed in the `icon_pack_mactahoe` line above; how it looks in the desktop was checked in the headless lab, not on real hardware\n- The image is trimmed for size: no AMD Radeon GPU firmware, no MediaTek or Wi-Fi 6/7 (Atheros ath11k/ath12k) firmware and none for server network cards (AMD graphics run unaccelerated; those Wi-Fi chips do not work), only English translations, no man pages\n- Security beyond the measurements above: no system can be promised unhackable, and AVYX cannot be made impossible to reverse engineer because its source is public. The image carries no keys or tokens (scanned), but a key that someone types into a program lives in that program\u{2019}s memory and files; protect it with the encrypted disk option and a strong login password. Updates to Debian packages after this build are not covered\n- Anything not listed in the table above\n");
    o.push_str("\n## Licences\n\nThe AVYX programs are written in Rust and released under the MIT licence (the file LICENSE in this repository); their source is in this repository. The system is built from Debian 13 packages, each with its licence in `/usr/share/doc/<package>/copyright`. The source of every Debian package is available from Debian; for any GPL component you can also ask for it in an issue of this repository.\n");
    fs::write(g("out")?, o).map_err(|e| e.to_string())?;
    println!("verdict={}", if verified { "verified" } else { "failed" });
    Ok(true)
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let Some(sub) = argv.first().cloned() else {
        eprintln!("usage: avyx-qemu boot|install|sbtest|notes ...");
        return ExitCode::from(2);
    };
    let a = parse_args(&argv[1..]);
    let get = |k: &str, d: &str| a.get(k).cloned().unwrap_or_else(|| d.to_string());
    let res = match sub.as_str() {
        "boot" => (|| -> Res<bool> {
            boot(&BootOpts {
                iso: a.get("iso").cloned(),
                disk: a.get("disk").cloned(),
                out: PathBuf::from(a.get("out").cloned().ok_or("need --out")?),
                mode: get("mode", "uefi"),
                timeout: get("timeout", "1500").parse().map_err(|_| "bad --timeout")?,
                mem: get("mem", "4096").parse().map_err(|_| "bad --mem")?,
                smp: get("smp", "2").parse().map_err(|_| "bad --smp")?,
                cpu: get("cpu", "SandyBridge"),
                esp_dir: a.get("esp-dir").cloned(),
                secure: get("secure-boot", "0") == "1",
                luks_pass: a.get("luks-pass").cloned(),
                luks_wrong: get("luks-wrong", "0") == "1",
                stop_mark: a.get("stop-mark").cloned(),
            })
        })(),
        "install" => install(&a),
        "sbtest" => sbtest(&a),
        "notes" => notes(&a),
        _ => Err(format!("unknown subcommand {sub}")),
    };
    match res {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("avyx-qemu: {e}");
            ExitCode::FAILURE
        }
    }
}
