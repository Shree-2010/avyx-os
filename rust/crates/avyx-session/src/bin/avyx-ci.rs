//! avyx-ci: runs only inside the CI virtual machine (DMI product serial starts with "AVYX-CI").
//!   avyx-ci boot-marker   prints measured boot milestones and diagnostics on the second serial port
//!   avyx-ci autoinstall   installs unattended when the serial is "AVYX-CI-INSTALL-<user>" and powers off
//! On real hardware the serial never matches, so both do nothing.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

fn serial() -> String {
    fs::read_to_string("/sys/class/dmi/id/product_serial").map(|s| s.trim().to_string()).unwrap_or_default()
}

fn port() -> Option<std::fs::File> {
    OpenOptions::new().write(true).open("/dev/ttyS1").ok()
}

fn m(msg: &str) {
    if let Some(mut f) = port() {
        let _ = writeln!(f, "AVYX_MARK {msg}");
    }
}

fn diag(name: &str, text: &str) {
    if let Some(mut f) = port() {
        let _ = writeln!(f, "AVYX_MARK diag_begin {name}");
        for l in text.chars().take(6000).collect::<String>().lines() {
            let _ = writeln!(f, "AVYX_DIAG {l}");
        }
        let _ = writeln!(f, "AVYX_MARK diag_end {name}");
    }
}

fn sh(cmd: &str) -> String {
    Command::new("sh").arg("-c").arg(cmd).stdin(Stdio::null()).output().map(|o| format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))).unwrap_or_default()
}

fn uptime() -> String {
    fs::read_to_string("/proc/uptime").ok().and_then(|s| s.split_whitespace().next().map(|x| x.to_string())).unwrap_or_default()
}

fn wait_for(pred: impl Fn() -> bool, secs: u32) -> bool {
    for _ in 0..secs {
        if pred() {
            return true;
        }
        sleep(Duration::from_secs(1));
    }
    pred()
}

fn first_user() -> (String, String) {
    for l in fs::read_to_string("/etc/passwd").unwrap_or_default().lines() {
        let f: Vec<&str> = l.split(':').collect();
        if f.len() > 5 && f[2].parse::<u32>().map(|u| (1000..60000).contains(&u)).unwrap_or(false) {
            return (f[0].to_string(), f[5].to_string());
        }
    }
    ("avyx".into(), "/home/avyx".into())
}

/// The desktop this system starts: "avyx", "gnome", "kde" or "xfce". The live session is GNOME (no file); an installed
/// system names its choice in /etc/avyx/desktop.
fn desktop_choice() -> String {
    fs::read_to_string("/etc/avyx/desktop").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "gnome".into())
}

/// (display manager, process that shows the desktop is up) of a desktop other than AVYX's own.
fn desktop_names(de: &str) -> (&'static str, &'static str) {
    match de {
        "kde" => ("sddm", "plasmashell"),
        "xfce" => ("lightdm", "xfce4-session"),
        _ => ("gdm3", "gnome-shell"),
    }
}

/// Start a program inside the signed-in session of `user`, like a click on its icon (AVYX's shell opens it through
/// avyx-ctl; in the other desktops it is started directly with that session's display variables).
fn launch_in_session(user: &str, home: &str, de: &str, avyx_id: &str, argv: &str) {
    let uid = sh(&format!("id -u {user}")).trim().to_string();
    let xdg = match de { "gnome" => "GNOME", "kde" => "KDE", "xfce" => "XFCE", _ => "" };
    let env = format!("XDG_RUNTIME_DIR=/run/user/{uid} DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus XDG_CURRENT_DESKTOP={xdg}");
    if de == "avyx" {
        let _ = sh(&format!("su -s /bin/sh {user} -c \"{env} avyx-ctl open:{avyx_id}\" 2>&1"));
    } else {
        let disp = if de == "xfce" { format!("DISPLAY=:0 XAUTHORITY={home}/.Xauthority") } else { "WAYLAND_DISPLAY=wayland-0".to_string() };
        let _ = sh(&format!("su -s /bin/sh {user} -c \"{env} {disp} setsid -f nohup {argv} >/dev/null 2>&1 </dev/null\" 2>&1"));
    }
}

/// `"lock_at_start": false` in the shell's settings file of `home` (the value is replaced when the key exists, the key is added otherwise).
fn lock_at_start_off(home: &str) -> String {
    let file = format!("{home}/.config/avyx/shell.json");
    let old = fs::read_to_string(&file).unwrap_or_default();
    let body = old.trim();
    let new = if body.is_empty() || body == "{}" {
        "{\n  \"lock_at_start\": false\n}\n".to_string()
    } else if let Some(i) = body.find("\"lock_at_start\"") {
        let after = &body[i..];
        match after.find(':') {
            Some(c) => {
                let value = after[c + 1..].trim_start();
                let skipped = after[c + 1..].len() - value.len();
                let end = value.find(|ch: char| ch == ',' || ch == '}' || ch == '\n').unwrap_or(value.len());
                let head = &body[..i + c + 1 + skipped];
                format!("{head}false{}", &value[end..])
            }
            None => body.to_string(),
        }
    } else {
        body.replacen('{', "{\n  \"lock_at_start\": false,", 1)
    };
    let _ = fs::create_dir_all(format!("{home}/.config/avyx"));
    let _ = fs::write(&file, &new);
    new
}

/// The installed AVYX desktop starts on the lock screen (it signs in by itself, so the password is asked at every start). The lock screen
/// is in the pictures of the first seconds; then the start-up lock is switched off for the test user and the shell restarts (labwc's
/// autostart loop does that), so that what follows runs on the real, unlocked desktop: two applications, then Dark and Light.
fn avyx_unlock_and_tour(user: &str, home: &str) {
    sleep(Duration::from_secs(16));
    let written = lock_at_start_off(home);
    sh(&format!("chown -R {user}: '{home}/.config/avyx'"));
    sh("rm -f /run/avyx/shell-ready; pkill -x avyx-shell");
    let back = wait_for(|| Path::new("/run/avyx/shell-ready").exists(), 60);
    m(&format!("shell_unlocked back={back} uptime={} settings=[{}]", uptime(), written.split_whitespace().collect::<Vec<_>>().join(" ")));
    sleep(Duration::from_secs(17));
    for (id, bin) in [("store", "avyx-store"), ("files", "avyx-files")] {
        launch_in_session(user, home, "avyx", id, bin);
        let up = wait_for(|| sh(&format!("pgrep -x {bin} | head -1")).trim().parse::<u32>().is_ok(), 40);
        sleep(Duration::from_secs(10));
        m(&format!("avyx_tour_{id} running={up}"));
    }
    sleep(Duration::from_secs(6));
    let uid = sh(&format!("id -u {user}")).trim().to_string();
    let env = format!("XDG_RUNTIME_DIR=/run/user/{uid} DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus WAYLAND_DISPLAY=wayland-0");
    for choice in ["dark", "light"] {
        let out = sh(&format!("su -s /bin/sh {user} -c \"{env} HOME={home} avyx-appearance set {choice}\" 2>&1"));
        sleep(Duration::from_secs(18));
        m(&format!("avyx_tour_{choice} [{}]", out.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect::<String>()));
    }
}

fn boot_marker() {
    let _ = fs::create_dir_all("/run/avyx");
    let _ = fs::write("/run/avyx-ci", "");
    m(&format!("userspace uptime={}", uptime()));
    m(&format!("rootfs {}", sh("findmnt -no FSTYPE,SOURCE / 2>/dev/null").trim().replace('\n', " ")));
    m(&format!("cmdline {}", fs::read_to_string("/proc/cmdline").unwrap_or_default().trim()));
    m(&format!("kernel {}", fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim()));
    let de = desktop_choice();
    m(&format!("desktop_choice {de} installed={}", Path::new("/etc/avyx/installed").exists()));
    if de == "avyx" {
        wait_for(|| sh("systemctl is-active getty@tty1.service").trim() == "active", 150);
        m(&format!("getty_active uptime={}", uptime()));
        if wait_for(|| Path::new("/run/avyx/shell-ready").exists(), 120) {
            m(&format!("shell_ready uptime={} {}", uptime(), fs::read_to_string("/run/avyx/shell-ready").unwrap_or_default().trim()));
        } else {
            m(&format!("shell_ready_TIMEOUT uptime={}", uptime()));
        }
    } else {
        // GNOME, KDE Plasma or Xfce: the display manager signs the user in; the desktop is up when its own process runs
        let (dm, proc_name) = desktop_names(&de);
        let user_now = first_user().0;
        let up = wait_for(|| sh(&format!("pgrep -u {user_now} -x {proc_name} | head -1")).trim().parse::<u32>().is_ok(), 240);
        m(&format!(
            "desktop_session de={de} dm={dm} dm_active={} process={proc_name} found={up} user={user_now} uptime={}",
            sh(&format!("systemctl is-active {dm}.service")).trim(),
            uptime()
        ));
        if up {
            m(&format!("shell_ready uptime={} de={de} session={}", uptime(), sh(&format!("loginctl show-user {user_now} -p Display -p State 2>&1 | tr '\\n' ' '")).trim()));
        } else {
            diag("desktop_failed", &sh(&format!("systemctl status {dm}.service --no-pager 2>&1 | head -30; journalctl -b -u {dm}.service --no-pager 2>&1 | tail -60; loginctl list-sessions --no-pager 2>&1; ps -eo pid,user,rss,comm --sort=-rss | head -20")));
            m(&format!("shell_ready_TIMEOUT uptime={} de={de}", uptime()));
        }
    }
    m(&format!("gfx_profile {}", fs::read_to_string("/run/avyx/gfx-profile").unwrap_or_default().trim()));
    // the glass compositor: present, starts, has all its libraries; which compositor this session really runs
    {
        let bin = "/opt/avyx/compositor/bin/labwc";
        if Path::new(bin).exists() {
            let ver = sh(&format!("timeout 20 {bin} --version 2>&1 | head -1"));
            let missing = sh(&format!("ldd {bin} 2>&1 | grep -c 'not found'")).trim().to_string();
            m(&format!("glass_compositor present=true version=[{}] missing_libs={}", ver.trim(), missing));
            diag("glass_compositor", &sh(&format!("ldd {bin} 2>&1 | head -40; ls -la /usr/share/avyx/labwc /usr/share/doc/avyx-compositor 2>&1")));
        } else {
            m("glass_compositor present=false");
        }
        m(&format!("compositor_in_use {}", fs::read_to_string("/run/avyx/compositor").unwrap_or_default().trim()));
    }
    sleep(Duration::from_secs(25));
    let mem = sh("free -m");
    let col = |i: usize| mem.lines().find(|l| l.starts_with("Mem:")).and_then(|l| l.split_whitespace().nth(i)).unwrap_or("0").to_string();
    m(&format!("desktop_idle mem_used_mb={} mem_total_mb={} uptime={}", col(2), col(1), uptime()));

    let (user, home) = first_user();
    diag("processes", &sh("loginctl list-sessions --no-legend; echo; ps -eo pid,user,rss,comm --sort=-rss | head -15"));
    diag("labwc_log", &sh("ls -la /run/user/1000 2>&1; echo; tail -40 /run/user/1000/labwc.log 2>&1"));
    diag("shell_log", &sh("tail -60 /run/user/1000/avyx-shell.log 2>&1"));
    diag("drm", &sh("ls /sys/class/drm; for c in /sys/class/drm/card[0-9]; do readlink -f $c/device/driver; done; dmesg | grep -iE 'drm|simpledrm|bochs|fb0|efifb' | tail -15"));
    diag("systemd", &sh("systemd-analyze 2>&1; systemd-analyze blame 2>&1 | head -15; systemctl --failed --no-legend 2>&1"));
    diag("journal_warnings", &sh("journalctl -b -p warning --no-pager 2>&1 | tail -40"));
    if de == "avyx" && Path::new("/etc/avyx/installed").exists() {
        avyx_unlock_and_tour(&user, &home);
    }
    if de == "gnome" {
        // the AVYX top bar extension (menus, widgets, Search pill): is it enabled, did it throw
        let uid = sh(&format!("id -u {user}")).trim().to_string();
        let env = format!("XDG_RUNTIME_DIR=/run/user/{uid} DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus");
        diag("gnome_extension", &sh(&format!(
            "su -s /bin/sh {user} -c \"{env} gnome-extensions list --enabled 2>&1; gnome-extensions info avyx-mac@avyx.os 2>&1\"; journalctl -b --no-pager 2>&1 | grep -E 'JS ERROR|avyx-mac|AVYX top bar' | tail -30"
        )));
    }
    if de == "kde" || de == "xfce" {
        // a desktop that was downloaded during the installation: the session is up; open two AVYX applications so the
        // screenshot shows that they run there too, then finish (the long checks above all run in the other two desktops)
        let (dm, _) = desktop_names(&de);
        m(&format!("desktop_files de={de} default_dm=[{}] graphical_target=[{}]", sh("cat /etc/X11/default-display-manager 2>&1").trim(), sh("systemctl get-default").trim()));
        diag("desktop_packages", &sh(&format!("dpkg-query -W -f='${{Package}}\\n' 2>/dev/null | wc -l; systemctl is-enabled {dm}.service 2>&1; ls /usr/share/xsessions /usr/share/wayland-sessions 2>&1")));
        // the Mac look is applied by the first-run script of the desktop; wait for it, then record what was set
        let marker = format!("{home}/.config/avyx/{}-mac-done", de);
        let applied = wait_for(|| Path::new(&marker).exists(), if de == "kde" { 300 } else { 150 });
        let uid = sh(&format!("id -u {user}")).trim().to_string();
        let env = format!("XDG_RUNTIME_DIR=/run/user/{uid} DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus");
        let probe = if de == "xfce" {
            format!("DISPLAY=:0 XAUTHORITY={home}/.Xauthority xfconf-query -c xsettings -p /Net/ThemeName; DISPLAY=:0 XAUTHORITY={home}/.Xauthority xfconf-query -c xfwm4 -p /general/theme; DISPLAY=:0 XAUTHORITY={home}/.Xauthority xfconf-query -c xsettings -p /Net/IconThemeName; pgrep -a plank | head -1")
        } else {
            "kreadconfig6 --file kdeglobals --group KDE --key LookAndFeelPackage; kreadconfig6 --file kdeglobals --group KDE --key widgetStyle; kreadconfig6 --file kdeglobals --group Icons --key Theme; kreadconfig6 --file kdeglobals --group General --key ColorScheme; kreadconfig6 --file kwinrc --group org.kde.kdecoration2 --key theme; kreadconfig6 --file kcminputrc --group Mouse --key cursorTheme".to_string()
        };
        let got = sh(&format!("su -s /bin/sh {user} -c \"{env} HOME={home} {probe}\" 2>&1")).replace('\n', " | ");
        m(&format!("mac_look de={de} first_run_done={applied} settings=[{}]", got.trim()));
        if de == "kde" {
            // the liquid window motion of the first-run script (Magic Lamp, Wobbly Windows): what KWin reported and what was written to kwinrc
            let motion = sh(&format!("su -s /bin/sh {user} -c \"{env} HOME={home} cat {home}/.config/avyx/kde-liquid-motion; echo -n magiclamp=; kreadconfig6 --file kwinrc --group Plugins --key magiclampEnabled; echo -n wobblywindows=; kreadconfig6 --file kwinrc --group Plugins --key wobblywindowsEnabled; echo -n squash=; kreadconfig6 --file kwinrc --group Plugins --key squashEnabled\" 2>&1")).replace('\n', " ");
            m(&format!("kde_motion [{}]", motion.trim()));
        }
        // the top bar, widgets and dock: what is running / loaded
        sleep(Duration::from_secs(if de == "kde" { 30 } else { 10 }));
        if de == "xfce" {
            // which bar and dock the Xfce desktop really shows: the AVYX shell's (bar window "avyx-topbar") or the classic panel and Plank
            let bar = sh(&format!(
                "export DISPLAY=:0 XAUTHORITY={home}/.Xauthority; if wmctrl -l 2>/dev/null | awk '$NF==\"avyx-topbar\"{{f=1}} END{{exit !f}}'; then echo bar=avyx; else echo bar=none; fi; \
                 if wmctrl -l 2>/dev/null | awk '$NF==\"avyx-dock\"{{f=1}} END{{exit !f}}'; then echo dock=avyx; elif pgrep -x plank >/dev/null; then echo dock=plank; else echo dock=none; fi; \
                 if wmctrl -l 2>/dev/null | awk '$NF==\"avyx-widgets\"{{f=1}} END{{exit !f}}'; then echo widgets=yes; else echo widgets=no; fi; \
                 if pgrep -x xfce4-panel >/dev/null; then echo classic_panel=running; else echo classic_panel=off; fi; \
                 if pgrep -x avyx-shell >/dev/null; then echo shell=running; else echo shell=off; fi"
            ));
            m(&format!("xfce_bar {}", bar.split_whitespace().collect::<Vec<_>>().join(" ")));
            diag("xfce_bar_widgets_dock", &sh(&format!(
                "export DISPLAY=:0 XAUTHORITY={home}/.Xauthority; wmctrl -l 2>&1; echo; pgrep -a 'plank|avyx-shell|xfce4-panel|genmon' 2>&1; echo; /usr/libexec/avyx-xfce-activeapp 2>&1; echo; ls -la {home}/.config/xfce4/panel 2>&1; cat {home}/.config/xfce4/panel/genmon-8.rc 2>&1; tail -25 {home}/.xsession-errors 2>&1 | cut -c1-200; echo; xfconf-query -c xfce4-panel -l 2>&1 | head -40; echo; dpkg -l xfce4-genmon-plugin wmctrl x11-utils 2>&1 | tail -3"
            )));
        } else {
            let uid = sh(&format!("id -u {user}")).trim().to_string();
            diag("kde_tahoe_firstrun", &sh(&format!(
                "cat {home}/.config/avyx/kde-firstrun.log 2>&1; echo; ls /usr/share/avyx/kde-theme 2>&1; cat /usr/share/avyx/kde-theme/status 2>&1; ls {home}/.config/avyx 2>&1; ls {home}/.local/share/plasma/plasmoids 2>&1 | head -30; ls /usr/lib/x86_64-linux-gnu/qt6/plugins/plasma/applets 2>&1 | grep -i tahoe; ls /usr/lib/x86_64-linux-gnu/qt6/plugins/kwin/effects/plugins 2>&1 | head; grep -E '^\\[Plugins\\]|liquidglass|shapecorners|Enabled' {home}/.config/kwinrc 2>&1 | cut -c1-120 | head -20; dpkg-query -W plasma-workspace kwin-wayland 2>&1"
            )));
            diag("kde_applet_errors", &sh(&format!(
                "journalctl _UID={uid} -b --no-pager 2>&1 | grep -aE 'error when loading applet|is not installed|ReferenceError|TypeError' | cut -c1-320 | head -40; echo; grep -aE '^(launchers|macOSDockIcons|hideWidget)=' {home}/.config/plasma-org.kde.plasma.desktop-appletsrc 2>&1 | cut -c1-300; echo; ls {home}/.local/share/plasma/plasmoids 2>&1 | grep -i colorizer; echo; dpkg-query -W -f='${{Package}} ${{Version}}\\n' plasma-pa powerdevil qml6-module-org-kde-bluezqt libsodium26 2>&1 | head; grep -h 'inode/directory' /etc/xdg/mimeapps.list {home}/.config/mimeapps.list 2>&1; ls {home}/.local/share/icons/MacTahoeLiquidKde-Icons/apps/scalable/avyx-files.svg /usr/share/icons/hicolor/scalable/apps/avyx-files.svg 2>&1; ls /usr/share/avyx/kde-theme/runtime-packages.txt 2>&1 && wc -l < /usr/share/avyx/kde-theme/runtime-packages.txt"
            )));
            diag("kde_bar_widgets_dock", &sh(&format!(
                "grep -E 'plugin=|^\\[Containments\\]\\[[0-9]+\\]$' {home}/.config/plasma-org.kde.plasma.desktop-appletsrc 2>&1 | head -60; echo; pgrep -a avyx-shell 2>&1; ls /usr/share/plasma/plasmoids/org.avyx.logo/contents/ui 2>&1; ls /usr/share/plasma/look-and-feel/com.github.vinceliuice.MacTahoe-Light/contents/layouts 2>&1; echo; journalctl _UID={uid} -b --no-pager 2>&1 | grep -iE 'avyx|qml|plasmoid|appletsrc|layout' | tail -30"
            )));
        }
        sleep(Duration::from_secs(8));
        for (id, bin) in [("store", "avyx-store"), ("files", "avyx-files")] {
            launch_in_session(&user, &home, &de, id, bin);
            let up = wait_for(|| sh(&format!("pgrep -x {bin} | head -1")).trim().parse::<u32>().is_ok(), 40);
            sleep(Duration::from_secs(6));
            m(&format!("app_{id} running={up} processes={}", sh(&format!("pgrep -cx {bin}")).trim()));
        }
        if de == "kde" {
            // the file manager of the Tahoe-style theme (the "Finder" of its dock): the screenshot shows it in front, and the dock icon with its running dot
            launch_in_session(&user, &home, &de, "dolphin", "dolphin");
            let up = wait_for(|| sh("pgrep -x dolphin | head -1").trim().parse::<u32>().is_ok(), 40);
            sleep(Duration::from_secs(8));
            m(&format!("app_dolphin running={up} processes={}", sh("pgrep -cx dolphin").trim()));
        }
        sleep(Duration::from_secs(10));
        m("done");
        return;
    }
    diag("accounts", &sh("sudo -n -l -U avyx 2>&1 | head -8; awk -F: '$3>=1000 && $3<60000 {print $1}' /etc/passwd | while read u; do passwd -S \"$u\" 2>&1; done; cat /etc/fstab; findmnt -n /; ls /etc/avyx"));
    diag("apparmor", &sh("systemctl status apparmor.service avyx-apparmor.service --no-pager 2>&1 | head -30; (sudo -n aa-status 2>&1 || aa-status 2>&1) | head -12; ls /etc/apparmor.d | wc -l; ls /sys/kernel/security/apparmor 2>&1 | head -5"));
    diag("login", &sh("systemctl status getty@tty1.service --no-pager 2>&1 | head -14; loginctl list-sessions --no-pager 2>&1; ps -eo pid,user,tty,args | grep -E 'agetty|login|avyx|labwc' | grep -v grep"));
    // measured security posture
    for l in sh("sudo -n avyx-audit --marks 2>&1 || avyx-audit --marks 2>&1").lines() {
        m(l);
    }
    diag("security_audit", &sh("sudo -n avyx-audit 2>&1 || avyx-audit 2>&1"));
    // disk encryption and the signed boot chain, as the running system reports them
    let luks = sh("cryptsetup status avyxroot 2>&1");
    if luks.contains("is active") {
        let g = |k: &str| luks.lines().find_map(|l| l.trim().strip_prefix(k)).and_then(|v| v.trim_start_matches(':').split_whitespace().next().map(|s| s.to_string())).unwrap_or_default();
        m(&format!("luks_status type={} cipher={} keysize={}", g("type"), g("cipher"), g("keysize")));
    }
    diag("boot_chain", &sh("mokutil --sb-state 2>&1; echo; cat /sys/kernel/security/lockdown 2>&1; echo; dmesg 2>&1 | grep -i -E 'secure ?boot|lockdown|efi: ' | head -20; echo; cat /etc/crypttab 2>&1; echo; lsblk -o NAME,TYPE,FSTYPE,SIZE,MOUNTPOINT 2>&1; echo; cryptsetup status avyxroot 2>&1; echo; find /boot/efi/EFI -type f 2>&1 | sort | head -40"));
    // the Aura icon theme: installed, complete, selected
    let svgs = sh("find /usr/share/icons/AVYX-Aura -name '*.svg' | wc -l");
    let idx = Path::new("/usr/share/icons/AVYX-Aura/index.theme").exists();
    m(&format!("icon_theme svg_files={} index_theme={} gtk_default={}", svgs.trim(), idx, sh("grep -h icon-theme-name /etc/gtk-4.0/settings.ini").trim()));
    // wallpapers: the real files, how many are different from each other, the default, and that the pickers of GNOME, KDE and Xfce list every one
    m(&format!("wallpapers {}", sh("cd /usr/share/avyx/wallpapers 2>/dev/null || exit 0; n=0; for f in *.jpg; do [ -L \"$f\" ] || n=$((n+1)); done; d=$(for f in *.jpg; do [ -L \"$f\" ] || sha256sum \"$f\"; done | cut -d' ' -f1 | sort -u | wc -l); echo \"files=$n distinct=$d default=$(readlink default.jpg) gnome_xml=$(grep -c '<wallpaper ' /usr/share/gnome-background-properties/avyx-wallpapers.xml 2>/dev/null) kde_packs=$(ls -d /usr/share/wallpapers/AVYX-* 2>/dev/null | wc -l) xfce_links=$(ls /usr/share/backgrounds/avyx 2>/dev/null | wc -l)\"").trim()));
    // MacTahoe (the author's repository at a pinned commit) is part of the image and is the default pack
    m(&format!(
        "icon_pack_mactahoe svg_files={} apps_svg={} index_theme={} inherits=[{}] light_dark_variants_kept={} apple_logo_start_here_files={} icon_cache={} build=[{}]",
        sh("find -L /usr/share/icons/MacTahoe -name '*.svg' | wc -l").trim(),
        sh("find -L /usr/share/icons/MacTahoe/apps -name '*.svg' | wc -l").trim(),
        Path::new("/usr/share/icons/MacTahoe/index.theme").exists(),
        sh("grep -h '^Inherits=' /usr/share/icons/MacTahoe/index.theme").trim(),
        sh("ls -d /usr/share/icons/MacTahoe-light /usr/share/icons/MacTahoe-dark 2>/dev/null | wc -l").trim(),
        sh("find /usr/share/icons/MacTahoe -name 'start-here*' | wc -l").trim(),
        Path::new("/usr/share/icons/MacTahoe/icon-theme.cache").exists(),
        sh("tr '\\n' ' ' < /usr/share/doc/avyx/MACTAHOE-BUILD.txt").trim(),
    ));
    // Settings -> Lock Screen sets a password through sudo, as the live user, and in the live session sudo asks for none.
    // The same call that Settings makes (avyx_core::auth::sudo_run_input) is run here as the live user (a second run of this
    // program, see `--sudo-input-test`): it sets a password on a throw-away account, and a command that reads its standard
    // input gets exactly the text it was sent (a blank first line is what made chpasswd refuse before).
    {
        let user = sh("id -un 1000 2>/dev/null").trim().to_string();
        let _ = sh("useradd -M -s /usr/sbin/nologin avyxpwtest 2>&1; rm -f /tmp/avyx-input-test");
        let ran = sh(&format!("su -s /bin/sh {user} -c '/usr/bin/avyx-ci --sudo-input-test' 2>&1"));
        let exact = fs::read_to_string("/tmp/avyx-input-test").map(|t| t == "line\n").unwrap_or(false);
        let shadow = sh("grep '^avyxpwtest:' /etc/shadow | cut -d: -f2 | cut -c1-3");
        m(&format!("password_set as={} {} stdin_exact={} hash_prefix=[{}]", user, ran.trim().replace('\n', " "), exact, shadow.trim()));
        let _ = sh("userdel avyxpwtest 2>&1; rm -f /tmp/avyx-input-test");
    }
    // programs from other systems: what is installed is read from the system, and Wine is also run for real
    // (headless, in a throwaway prefix, as the normal user). Nothing here decides whether the boot test passes; the
    // release notes list exactly what was measured.
    {
        let build = fs::read_to_string("/usr/share/doc/avyx/COMPAT-BUILD.txt").unwrap_or_default();
        m(&format!("compat_build {}", build.lines().filter(|l| !l.starts_with("size_kib")).collect::<Vec<_>>().join(" | ")));
        m(&format!("compat_sizes_kib {}", build.lines().filter_map(|l| l.strip_prefix("size_kib ")).map(|l| l.replace(' ', "=")).collect::<Vec<_>>().join(" ")));
        let wine_v = sh("timeout 20 wine --version 2>&1 | head -1");
        m(&format!("compat_wine version=[{}] wine32=[{}]", wine_v.trim(), sh("dpkg-query -W -f='${db:Status-Abbrev} ${Version}' wine32:i386 2>/dev/null").trim()));
        m(&format!(
            "compat_flatpak version=[{}] flathub_file={} system_remotes=[{}]",
            sh("flatpak --version 2>&1 | head -1").trim(),
            Path::new("/etc/flatpak/remotes.d/flathub.flatpakrepo").is_file(),
            sh("flatpak remotes --system --columns=name 2>&1 | tr '\\n' ' '").trim()
        ));
        m(&format!("compat_appimage libfuse2={}", Path::new("/usr/lib/x86_64-linux-gnu/libfuse.so.2").exists()));
        m(&format!(
            "compat_waydroid installed={} version=[{}] unit_enabled=[{}] lxc_units=[{}] kernel_config=[{}] binder_module=[{}] binder_nodes_after_modprobe=[{}]",
            Path::new("/usr/bin/waydroid").exists(),
            sh("timeout 20 waydroid --version 2>&1 | head -1").trim(),
            sh("systemctl is-enabled waydroid-container.service 2>&1 | head -1").trim(),
            sh("systemctl is-enabled lxc.service lxc-net.service 2>&1 | tr '\\n' ' '").trim(),
            sh("grep -hE '^CONFIG_ANDROID_BINDER(FS|_IPC)=' /boot/config-$(uname -r) 2>&1 | tr '\\n' ' '").trim(),
            sh("modinfo -n binder_linux 2>&1 | head -1").trim(),
            sh("modprobe binder_linux 2>&1 | head -1; ls /dev/binder /dev/hwbinder /dev/vndbinder 2>&1 | tr '\\n' ' '").trim()
        ));
        diag("compat_build", &build);
        if !wine_v.trim().is_empty() {
            let script = r#"#!/bin/sh
export HOME="$1" WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml="
case "$2" in
  64)    export WINEPREFIX="$HOME/.avyx-ci-wine64"; exec timeout 90 wine cmd /c ver ;;
  32wow) export WINEPREFIX="$HOME/.avyx-ci-wine64"; exec timeout 30 wine 'C:\windows\syswow64\cmd.exe' /c ver ;;
  32pfx) export WINEPREFIX="$HOME/.avyx-ci-wine32" WINEARCH=win32; exec timeout 60 wine cmd /c ver ;;
esac
"#;
            let _ = fs::write("/tmp/avyx-wine-test.sh", script);
            let run = |mode: &str| {
                let t = std::time::Instant::now();
                let out = sh(&format!("su -s /bin/sh {user} -c \"sh /tmp/avyx-wine-test.sh {home} {mode}\" 2>&1 | tail -5"));
                (out.contains("Windows"), t.elapsed().as_secs_f32(), out)
            };
            let (ok64, t64, o64) = run("64");
            let mut o32 = String::new();
            let how32 = if !ok64 {
                "not_tested"
            } else {
                let (ok, _, o) = run("32wow");
                o32.push_str(&o);
                if ok {
                    "wow64_in_one_prefix"
                } else {
                    let (ok2, _, o2) = run("32pfx");
                    o32.push_str(&o2);
                    if ok2 { "separate_32bit_prefix" } else { "FAIL" }
                }
            };
            m(&format!("compat_wine_run 64bit={} seconds={:.0} 32bit={}", if ok64 { "ok" } else { "FAIL" }, t64, how32));
            diag("compat_wine_run", &format!("64-bit:\n{o64}\n32-bit:\n{o32}"));
            let _ = sh(&format!("su -s /bin/sh {user} -c \"WINEPREFIX={home}/.avyx-ci-wine64 wineserver -k; WINEPREFIX={home}/.avyx-ci-wine32 wineserver -k\" 2>&1; rm -rf {home}/.avyx-ci-wine64 {home}/.avyx-ci-wine32"));
        }
    }
    // firewall, encrypted vaults and VeraCrypt: measured by really using them (the release notes list every result).
    {
        let (user_name, user_home) = first_user();
        // -- firewall: a second network namespace is connected to this computer by a virtual cable; what it can reach
        // from outside is what the firewall lets through
        let script = r#"#!/bin/sh
PORT=9999
LP=""
cleanup() { [ -n "$LP" ] && kill "$LP" 2>/dev/null; ip netns del avxt 2>/dev/null; ip link del avxt0 2>/dev/null; }
trap cleanup EXIT
command -v python3 >/dev/null || { echo "setup=SKIPPED(no python3)"; exit 0; }
ip netns add avxt 2>/dev/null || { echo "setup=FAIL(netns)"; exit 0; }
ip link add avxt0 type veth peer name avxt1 || { echo "setup=FAIL(veth)"; exit 0; }
ip link set avxt1 netns avxt
ip addr add 10.77.0.1/24 dev avxt0; ip link set avxt0 up
ip netns exec avxt ip addr add 10.77.0.2/24 dev avxt1
ip netns exec avxt ip link set avxt1 up
ip netns exec avxt ip link set lo up
cat > /tmp/avyx-fw-listener.py <<'PY'
import socket
s = socket.socket()
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("0.0.0.0", 9999))
s.listen(8)
while True:
    c, _ = s.accept()
    c.sendall(b"hello\n")
    c.close()
PY
python3 /tmp/avyx-fw-listener.py &
LP=$!
sleep 1
conn() { ip netns exec avxt timeout 4 bash -c 'exec 3<>/dev/tcp/10.77.0.1/9999 && read -t2 -u3 x && [ "$x" = hello ]' >/dev/null 2>&1 && echo open || echo blocked; }
if command -v ping >/dev/null; then png() { ip netns exec avxt ping -c1 -W2 10.77.0.1 >/dev/null 2>&1 && echo answered || echo ignored; }; else png() { echo no_ping_tool; }; fi
settle() { sleep 1; }
R_DEFAULT_TCP=$(conn); R_DEFAULT_PING=$(png)
avyx-firewall allow tcp $PORT lan >/dev/null 2>&1; settle; R_ALLOW=$(conn)
avyx-firewall remove tcp $PORT >/dev/null 2>&1; settle; R_REMOVED=$(conn)
avyx-firewall set stealth off >/dev/null 2>&1; settle; R_STEALTH_OFF=$(png)
avyx-firewall set stealth on >/dev/null 2>&1; settle; R_STEALTH_ON=$(png)
avyx-firewall set enabled off >/dev/null 2>&1; settle; R_DISABLED=$(conn)
avyx-firewall set enabled on >/dev/null 2>&1; settle; R_REENABLED=$(conn)
rm -f /etc/avyx/firewall.conf; avyx-firewall apply >/dev/null 2>&1
ok=PASS
[ "$R_DEFAULT_TCP" = blocked ] && [ "$R_ALLOW" = open ] && [ "$R_REMOVED" = blocked ] && [ "$R_DISABLED" = open ] && [ "$R_REENABLED" = blocked ] || ok=FAIL
if [ "$R_DEFAULT_PING" != no_ping_tool ]; then
  [ "$R_DEFAULT_PING" = ignored ] && [ "$R_STEALTH_OFF" = answered ] && [ "$R_STEALTH_ON" = ignored ] || ok=FAIL
fi
echo "result=$ok default_tcp=$R_DEFAULT_TCP default_ping=$R_DEFAULT_PING allow_lan_tcp=$R_ALLOW removed_tcp=$R_REMOVED stealth_off_ping=$R_STEALTH_OFF stealth_on_ping=$R_STEALTH_ON firewall_off_tcp=$R_DISABLED firewall_on_again_tcp=$R_REENABLED"
"#;
        let _ = fs::write("/tmp/avyx-fw-test.sh", script);
        m(&format!("fw_status {}", sh("avyx-firewall status 2>&1 | tr '\\n' ' '").trim()));
        m(&format!(
            "fw_loaded input_policy_drop={} forward_policy_drop={}",
            sh("nft list chain inet avyx_filter input 2>&1").contains("policy drop"),
            sh("nft list chain inet avyx_filter forward 2>&1").contains("policy drop")
        ));
        let out = sh("timeout 150 sh /tmp/avyx-fw-test.sh 2>&1 | tail -4");
        let line = out.lines().rev().find(|l| l.starts_with("result=") || l.starts_with("setup=")).unwrap_or("result=NO_OUTPUT").to_string();
        m(&format!("fw_netns {line}"));
        diag("fw_netns", &out);
        m(&format!("fw_after_test {}", sh("avyx-firewall status 2>&1 | tr '\\n' ' '").trim()));

        // -- vaults: create, open, write as the normal user, close, check the file holds no plain text, wrong password,
        // open again and read back
        let script = r#"#!/bin/sh
U="$1"; H="$2"
F="$H/Vaults/citest.avyxvault"; PW='correct horse battery staple'
install -d -o "$U" -m 700 "$H/Vaults"
c=$(printf '%s\n' "$PW" | timeout 180 avyx-vault create "$F" 32 "$U" 2>&1); [ -f "$F" ] && CREATE=ok || CREATE="FAIL($c)"
o=$(printf '%s\n' "$PW" | timeout 120 avyx-vault open "$F" "$U" 2>&1); [ "$o" = "$H/Vaults/citest" ] && OPEN=ok || OPEN="FAIL($o)"
su -s /bin/sh "$U" -c "echo vault-secret-123 > '$H/Vaults/citest/hello.txt'" 2>&1 && WRITE=ok || WRITE=FAIL
LIST=$(avyx-vault list "$U" | cut -f1 | tr '\n' ',')
cl=$(avyx-vault close citest "$U" 2>&1); [ "$cl" = ok ] && CLOSE=ok || CLOSE="FAIL($cl)"
grep -a -c vault-secret-123 "$F" | grep -q '^0$' && PLAIN=none || PLAIN=FOUND
bad=$(printf '%s\n' 'wrong password' | timeout 120 avyx-vault open "$F" "$U" 2>&1); case "$bad" in *"Wrong password"*) WRONG=rejected;; *) WRONG="ACCEPTED_OR_ERROR($bad)";; esac
o2=$(printf '%s\n' "$PW" | timeout 120 avyx-vault open "$F" "$U" 2>&1)
[ "$(cat "$H/Vaults/citest/hello.txt" 2>/dev/null)" = vault-secret-123 ] && REREAD=ok || REREAD="FAIL($o2)"
avyx-vault close citest "$U" >/dev/null 2>&1
rm -f "$F"; rmdir "$H/Vaults/citest" 2>/dev/null
ok=PASS; [ "$CREATE" = ok ] && [ "$OPEN" = ok ] && [ "$WRITE" = ok ] && [ "$CLOSE" = ok ] && [ "$PLAIN" = none ] && [ "$WRONG" = rejected ] && [ "$REREAD" = ok ] || ok=FAIL
echo "result=$ok create=$CREATE open=$OPEN user_write=$WRITE listed_while_open=[$LIST] close=$CLOSE plaintext_in_file=$PLAIN wrong_password=$WRONG reopen_and_read=$REREAD"
"#;
        let _ = fs::write("/tmp/avyx-vault-test.sh", script);
        let out = sh(&format!("sh /tmp/avyx-vault-test.sh '{user_name}' '{user_home}' 2>&1 | tail -6"));
        let line = out.lines().rev().find(|l| l.starts_with("result=")).unwrap_or("result=NO_OUTPUT").to_string();
        m(&format!("enc_vault {line}"));
        diag("enc_vault", &out);
        m(&format!("enc_bitlocker cryptsetup=[{}] bitlk_support=[{}]", sh("cryptsetup --version 2>&1").trim(), sh("cryptsetup --help 2>&1 | grep -ci bitlk").trim()));

        // -- VeraCrypt: installed from the signed release; create, mount, write and dismount a small volume
        let vbuild = fs::read_to_string("/usr/share/doc/avyx/VERACRYPT-BUILD.txt").unwrap_or_default();
        m(&format!("enc_veracrypt_build {}", vbuild.lines().filter(|l| !l.starts_with("size_kib")).collect::<Vec<_>>().join(" | ")));
        let vcv = sh("timeout 20 veracrypt --text --version 2>&1 | head -1");
        m(&format!("enc_veracrypt version=[{}] gui_launcher={}", vcv.trim(), Path::new("/usr/share/applications/veracrypt.desktop").exists()));
        if !vcv.trim().is_empty() && vcv.contains("VeraCrypt") {
            let script = r#"#!/bin/sh
VC=/tmp/avyx-vc-test.vc; MP=/tmp/avyx-vc-mount
mkdir -p $MP
c=$(timeout 150 veracrypt --text --create $VC --size 8M --password 'Vera-Test-Pass-1' --volume-type normal --encryption AES --hash sha-512 --filesystem ext4 --pim 0 --keyfiles "" --random-source /dev/urandom --non-interactive 2>&1 </dev/null | tail -3); [ -f $VC ] && CREATE=ok || CREATE="FAIL($c)"
mo=$(timeout 90 veracrypt --text --mount $VC $MP --password 'Vera-Test-Pass-1' --pim 0 --keyfiles "" --protect-hidden no --non-interactive 2>&1 </dev/null | tail -3)
echo vera-secret > $MP/t.txt 2>/dev/null && [ "$(cat $MP/t.txt 2>/dev/null)" = vera-secret ] && MOUNT=ok || MOUNT="FAIL($mo)"
timeout 60 veracrypt --text --dismount $MP --non-interactive >/dev/null 2>&1
grep -a -c vera-secret $VC | grep -q '^0$' && PLAIN=none || PLAIN=FOUND
rm -f $VC; rmdir $MP 2>/dev/null
echo "create=$CREATE mount_write_read=$MOUNT plaintext_in_file=$PLAIN"
"#;
            let _ = fs::write("/tmp/avyx-vc-test.sh", script);
            let out = sh("sh /tmp/avyx-vc-test.sh 2>&1 | tail -4");
            m(&format!("enc_veracrypt_run {}", out.lines().last().unwrap_or("NO_OUTPUT").trim()));
            diag("enc_veracrypt_run", &out);
        }
    }
    // the AVYX applications, started through the shell like from the dock and left open so the screenshots show them
    {
        for (id, bin) in [("settings", "avyx-settings"), ("store", "avyx-store"), ("files", "avyx-files")] {
            launch_in_session(&user, &home, &de, id, bin);
            let up = wait_for(|| sh(&format!("pgrep -x {bin} | head -1")).trim().parse::<u32>().is_ok(), 25);
            sleep(Duration::from_secs(8));
            let still = sh(&format!("pgrep -cx {bin}")).trim().to_string();
            m(&format!("app_{id} running={up} processes={still}"));
        }
    }
    // browser
    if Path::new("/opt/brave.com/brave/brave").exists() || Path::new("/usr/bin/brave-browser").exists() {
        let ver = sh("timeout 40 brave-browser --version 2>&1 | head -2");
        m(&format!("brave_version {}", ver.trim().replace('\n', " ")));
        // 1) headless page load; 2) the same without the sandbox (diagnosis only: tells whether the sandbox is what hangs);
        // 3) the real thing: launched through the AVYX shell on the Wayland desktop, so the final screenshot shows its window
        let _ = fs::write("/tmp/avyx-brave.html", "<!doctype html><title>t</title><p id=a>brave-ok</p>");
        let _ = sh("chmod 644 /tmp/avyx-brave.html");
        let base = "--headless=new --no-first-run --disable-gpu --disable-dev-shm-usage --disable-background-networking --disable-component-update --disable-sync --no-pings --disable-extensions --enable-logging=stderr --v=0";
        let mut winner = String::new();
        let mut all = String::new();
        for (name, extra) in [("sandboxed", ""), ("no_sandbox_diagnostic", "--no-sandbox")] {
            let t0 = std::time::Instant::now();
            let run = format!(
                "rm -rf /tmp/brave-ci-{name}; su -s /bin/sh {user} -c \"HOME={home} timeout 30 brave-browser {base} {extra} --user-data-dir=/tmp/brave-ci-{name} --dump-dom file:///tmp/avyx-brave.html\" 2>&1 | tail -12"
            );
            let out = sh(&run);
            let ok = out.contains("brave-ok");
            all.push_str(&format!("--- variant {name}: {} in {:.1}s\n{out}\n", if ok { "ok" } else { "fail" }, t0.elapsed().as_secs_f32()));
            if ok && winner.is_empty() {
                winner = name.to_string();
            }
        }
        diag("brave_headless", &all);
        m(&if winner.is_empty() { "brave_headless FAIL".to_string() } else { format!("brave_headless ok variant={winner}") });
        // real desktop launch through the shell (what a user does from the dock)
        let uid = sh(&format!("id -u {user}")).trim().to_string();
        let t0 = std::time::Instant::now();
        launch_in_session(&user, &home, &de, "browser", "brave-browser --password-store=basic");
        let up = wait_for(|| sh("pgrep -f /opt/brave.com/brave/brave | head -1").trim().parse::<u32>().is_ok(), 45);
        if up {
            sleep(Duration::from_secs(25)); // let the first window paint (software rendering is slow)
        }
        let procs = sh("pgrep -fc /opt/brave.com/brave/brave").trim().to_string();
        let toplevels = sh(&format!("tail -30 /run/user/{uid}/avyx-shell.log 2>&1"));
        diag("brave_gui", &format!("processes={procs}\n{toplevels}"));
        m(&format!("brave_gui running={up} processes={procs} after={:.0}s", t0.elapsed().as_secs_f32()));
    }
    if Path::new("/usr/bin/mpv").exists() {
        m(&format!("mpv_version {}", sh("timeout 20 mpv --version 2>&1 | head -1").trim()));
    }
    // installed packages only (a plain `dpkg-query -W` glob also lists names that are merely known, not installed)
    let py: Vec<String> = sh("dpkg-query -W -f='${db:Status-Abbrev} ${Package}\\n' 'python3*' 'libpython3*' 2>/dev/null")
        .lines()
        .filter_map(|l| l.strip_prefix("ii ").map(|s| s.trim().to_string()))
        .collect();
    m(&format!("python_packages count={} [{}]", py.len(), py.join(" ")));
    // Networking software, tried as far as a virtual machine allows (these marks do not decide whether the boot test passes):
    // the Flathub repository answers a metadata request over the VM's network (the signature of the repository is checked by Flatpak),
    // and the Wi-Fi stack (kernel wireless layer, NetworkManager, wpa_supplicant) sees and manages a virtual radio (mac80211_hwsim).
    m(&format!(
        "compat_flathub_metadata {}",
        sh("timeout 45 flatpak remote-info --system flathub org.gnome.Calculator 2>&1 | head -5 | sed 's/^ *//' | tr '\\n' '|'").trim()
    ));
    let hw_err = sh("modprobe mac80211_hwsim radios=1 2>&1 | head -2 | tr '\\n' ' '");
    let hw_loaded = sh("lsmod | grep -c '^mac80211_hwsim'").trim() == "1";
    if hw_loaded {
        sleep(Duration::from_secs(5)); // NetworkManager notices the new device
    }
    m(&format!(
        "wifi_stack hwsim_module={} devices=[{}] wpa_supplicant=[{}] scan=[{}] error=[{}]",
        if hw_loaded { "loaded" } else { "NOT_LOADED" },
        sh("nmcli -t -f DEVICE,TYPE,STATE device status 2>&1 | grep ':wifi:' | tr '\\n' ' '").trim(),
        sh("systemctl is-active wpa_supplicant 2>&1 | head -1").trim(),
        sh("timeout 25 nmcli -t -f SSID device wifi list --rescan yes 2>&1 | head -3 | tr '\\n' ' '").trim(),
        hw_err.trim()
    ));
    m("done");
}

fn autoinstall() {
    let s = serial();
    let Some(rest) = s.strip_prefix("AVYX-CI-INSTALL-") else { return };
    // "<user>", "<user>@<desktop>" (gnome, avyx, xfce, kde), either with "+luks" appended to ask for an encrypted disk
    let (rest, flags) = rest.split_once('+').unwrap_or((rest, ""));
    let (user, desktop) = rest.split_once('@').unwrap_or((rest, "gnome"));
    let _ = fs::create_dir_all("/run/avyx");
    let _ = fs::write("/run/avyx-ci", "");
    m(&format!("install_start user={user} desktop={desktop} firmware={}", if Path::new("/sys/firmware/efi").exists() { "uefi" } else { "bios" }));
    let mut disk = String::new();
    for _ in 0..40 {
        disk = sh("avyx-install --pick-disk 2>/dev/null").trim().to_string();
        if !disk.is_empty() {
            break;
        }
        sleep(Duration::from_secs(1));
    }
    if disk.is_empty() {
        m("install_failed no eligible disk found");
        for l in sh("lsblk").lines() {
            m(&format!("install_log {l}"));
        }
        sleep(Duration::from_secs(2));
        sh("systemctl poweroff");
        return;
    }
    m(&format!("install_disk {disk}"));
    if desktop == "xfce" || desktop == "kde" {
        // those desktops are downloaded: the live system's network comes up a little after the first boot steps
        let mut up = false;
        for n in 0..120 {
            if !sh("getent hosts deb.debian.org 2>/dev/null").trim().is_empty() {
                up = true;
                m(&format!("install_net_up after={n}s"));
                break;
            }
            sleep(Duration::from_secs(1));
        }
        if !up {
            m("install_net_wait gave up after 120 s");
            diag("install_network", &sh("ip -br addr 2>&1; ip route 2>&1; echo; cat /etc/resolv.conf 2>&1; echo; resolvectl status 2>&1 | head -20; echo; nmcli -t general status 2>&1; nmcli -t device 2>&1; echo; ping -c1 -W2 10.0.2.2 2>&1 | tail -2; ping -c1 -W2 1.1.1.1 2>&1 | tail -2; getent hosts deb.debian.org 2>&1; echo; ls -l /etc/resolv.conf 2>&1; systemctl is-active systemd-resolved 2>&1; resolvectl query deb.debian.org 2>&1 | head -5; cat /usr/lib/tmpfiles.d/avyx-resolv.conf 2>&1 | tail -2"));
        }
    }
    let encrypt = flags.split('+').any(|f| f == "luks");
    if encrypt {
        m("install_encrypt requested=true");
    }
    // the passphrase of the test machine's disk: a public constant of the test (the harness types the same text at the unlock prompt)
    let cfg = format!(
        "{{\"disk\":\"{disk}\",\"username\":\"{user}\",\"fullname\":\"CI User\",\"password\":\"avyx-ci-pass\",\"hostname\":\"avyx-ci\",\"timezone\":\"Asia/Kolkata\",\"keyboard\":\"us\",\"autologin\":true,\"desktop\":\"{desktop}\",\"encrypt\":{encrypt},\"luks_passphrase\":\"avyx-ci-luks-pass\",\"extra_cmdline\":\"console=ttyS0,115200\"}}"
    );
    let mut child = Command::new("avyx-install").arg("--run").stdin(Stdio::piped()).stdout(OpenOptions::new().create(true).write(true).truncate(true).open("/run/avyx/install.out").map(Stdio::from).unwrap_or(Stdio::null())).stderr(Stdio::null()).spawn();
    let rc = match child.as_mut() {
        Ok(c) => {
            if let Some(mut si) = c.stdin.take() {
                let _ = si.write_all(cfg.as_bytes());
            }
            let mut sent = 0usize;
            loop {
                let text = fs::read_to_string("/run/avyx/install.out").unwrap_or_default();
                let lines: Vec<&str> = text.lines().collect();
                for l in lines.iter().skip(sent) {
                    m(&format!("install_log {l}"));
                }
                sent = lines.len();
                if let Ok(Some(st)) = c.try_wait() {
                    sleep(Duration::from_secs(1));
                    let text = fs::read_to_string("/run/avyx/install.out").unwrap_or_default();
                    for l in text.lines().skip(sent) {
                        m(&format!("install_log {l}"));
                    }
                    break st.code().unwrap_or(-1);
                }
                sleep(Duration::from_secs(2));
            }
        }
        Err(_) => -1,
    };
    sleep(Duration::from_secs(3));
    if rc == 0 {
        m("install_done");
    } else {
        m(&format!("install_failed rc={rc}"));
        for l in sh("tail -n 80 /tmp/avyx-install.log 2>/dev/null").lines() {
            m(&format!("install_logfile {l}"));
        }
    }
    sh("sync");
    sleep(Duration::from_secs(2));
    sh("systemctl poweroff");
}

fn main() {
    // run as the live user by the boot test: what Settings does to set a password, on a throw-away account
    if std::env::args().nth(1).as_deref() == Some("--sudo-input-test") {
        let set = avyx_core::auth::sudo_run_input("", &["chpasswd"], "avyxpwtest:Correct-Horse-9\n");
        let tee = avyx_core::auth::sudo_run_input("", &["tee", "/tmp/avyx-input-test"], "line\n");
        println!("passwordless_sudo={} chpasswd_ok={} chpasswd_err=[{}] tee_ok={}", avyx_core::auth::sudo_passwordless(), set.is_ok(), set.as_ref().err().map(|e| e.as_str()).unwrap_or(""), tee.is_ok());
        return;
    }
    if !serial().starts_with("AVYX-CI") {
        return;
    }
    match std::env::args().nth(1).as_deref() {
        Some("boot-marker") => boot_marker(),
        Some("autoinstall") => autoinstall(),
        _ => eprintln!("usage: avyx-ci boot-marker | autoinstall"),
    }
}
