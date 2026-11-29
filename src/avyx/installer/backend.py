"""AVYX OS installer backend. Runs as root (the GUI starts it with sudo; CI starts it from a service).

Protocol (stdout, line based):
    @@ <percent> <message>     progress
    @@ERR <message>            fatal error (exit status 1)
    @@DONE                     finished successfully (exit status 0)
The configuration is a JSON object read from stdin (so the password never appears in `ps`).

What it does: erases the chosen disk, makes either GPT + EFI System Partition (UEFI) or an MBR table
(legacy BIOS), formats ext4, copies the pristine system image from the live medium, creates the user,
and installs a bootloader (GRUB-EFI on UEFI, extlinux on BIOS). The installed system boots the kernel
directly with root=PARTUUID=..., so it needs no initramfs.
"""
import glob
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import time

LOG = "/tmp/avyx-install.log"
RUN = "/run/avyx"
TARGET = RUN + "/target"
SRC_MNT = RUN + "/source"
MEDIUM_MNT = RUN + "/medium"
LIVE_LABEL = "AVYX_LIVE"
MIN_DISK = 6 * 1024 ** 3
GROUPS = ["wheel", "video", "audio", "input", "render", "plugdev", "users"]
CMDLINE = "rw rootwait quiet splash loglevel=3 vt.global_cursor_default=0 console=tty0"


class Fail(Exception):
    pass


def say(pct, msg):
    print("@@ %d %s" % (int(pct), msg), flush=True)


def log(text):
    try:
        with open(LOG, "a") as f:
            f.write(text.rstrip("\n") + "\n")
    except OSError:
        pass


def run(argv, input=None, check=True, timeout=None):
    log("$ " + " ".join(argv))
    try:
        p = subprocess.run(argv, input=input, capture_output=True, text=True, timeout=timeout)
    except FileNotFoundError:
        raise Fail("required program is missing: %s" % argv[0])
    except subprocess.TimeoutExpired:
        raise Fail("%s timed out" % argv[0])
    log(p.stdout)
    log(p.stderr)
    if check and p.returncode != 0:
        raise Fail("%s failed (%d): %s" % (argv[0], p.returncode, (p.stderr or p.stdout).strip()[-400:]))
    return p


def first_existing(names):
    for n in names:
        p = shutil.which(n) or shutil.which(n, path="/sbin:/usr/sbin:/bin:/usr/bin")
        if p:
            return p
    raise Fail("required program is missing: " + " / ".join(names))


# ------------------------------------------------------------------------------------ discovery
def is_uefi():
    return os.path.isdir("/sys/firmware/efi")


def parent_disk(dev):
    """/dev/sdb1 -> /dev/sdb ; /dev/sdb -> /dev/sdb"""
    p = subprocess.run(["lsblk", "-ndo", "PKNAME", dev], capture_output=True, text=True)
    name = p.stdout.strip().splitlines()[0].strip() if p.returncode == 0 and p.stdout.strip() else ""
    return "/dev/" + name if name else dev


def live_medium_device():
    p = subprocess.run(["blkid", "-L", LIVE_LABEL], capture_output=True, text=True)
    dev = p.stdout.strip()
    return dev if p.returncode == 0 and dev else None


def _truthy(v):
    return v is True or v in (1, "1", "true", "True")


def list_disks():
    """Disks the installer may offer: whole, writable, not the live medium."""
    p = subprocess.run(["lsblk", "-J", "-b", "-o", "NAME,PATH,SIZE,MODEL,VENDOR,TYPE,RM,RO,TRAN"],
                       capture_output=True, text=True)
    if p.returncode != 0:
        return []
    try:
        devs = json.loads(p.stdout).get("blockdevices", [])
    except ValueError:
        return []
    med = live_medium_device()
    med_disk = parent_disk(med) if med else None
    out = []
    for d in devs:
        name = d.get("name") or ""
        if d.get("type") != "disk" or _truthy(d.get("ro")):
            continue
        if re.match(r"(loop|ram|zram|sr|fd|nbd)\d*", name):
            continue
        path = d.get("path") or "/dev/" + name
        if path == med_disk:
            continue
        size = int(d.get("size") or 0)
        if size <= 0:
            continue
        model = " ".join(x.strip() for x in ((d.get("vendor") or ""), (d.get("model") or "")) if x and x.strip())
        out.append({"path": path, "name": name, "size": size, "model": model or "Disk",
                    "removable": _truthy(d.get("rm")), "tran": d.get("tran") or ""})
    return out


def pick_disk():
    """Unattended mode: the first eligible disk that is big enough."""
    for d in list_disks():
        if d["size"] >= MIN_DISK:
            return d["path"]
    return None


def part_path(disk, n):
    return "%s%s%d" % (disk, "p" if disk[-1].isdigit() else "", n)


# ------------------------------------------------------------------------------------ validation
def validate(cfg):
    disk = cfg.get("disk") or ""
    if not re.fullmatch(r"/dev/[A-Za-z0-9._/-]+", disk):
        raise Fail("No valid disk was chosen")
    try:
        st = os.stat(disk)
    except OSError:
        raise Fail("The disk %s does not exist" % disk)
    if not stat.S_ISBLK(st.st_mode):
        raise Fail("%s is not a disk" % disk)
    if disk not in [d["path"] for d in list_disks()]:
        raise Fail("%s cannot be used (it is the installation medium, read-only, or not a whole disk)" % disk)
    mounted = subprocess.run(["lsblk", "-nro", "MOUNTPOINTS", disk], capture_output=True, text=True).stdout.split()
    if any(m.startswith("/") for m in mounted):
        raise Fail("%s is in use (mounted). Unmount it first." % disk)
    size = int(subprocess.run(["blockdev", "--getsize64", disk], capture_output=True, text=True).stdout.strip() or 0)
    if size < MIN_DISK:
        raise Fail("%s is too small (%.1f GB); at least 6 GB is needed" % (disk, size / 1e9))

    user = cfg.get("username") or ""
    if not re.fullmatch(r"[a-z_][a-z0-9_-]{0,30}", user):
        raise Fail("The username must start with a letter and use only lowercase letters, digits, - and _")
    if user in ("root", "daemon", "bin", "sys", "sync", "games", "man", "lp", "mail", "news", "uucp", "proxy",
                "nobody", "systemd-network", "messagebus", "polkitd", "sshd"):
        raise Fail("The username '%s' is reserved" % user)
    if not cfg.get("password"):
        raise Fail("Choose a password")
    host = cfg.get("hostname") or ""
    if not re.fullmatch(r"[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?", host):
        raise Fail("The computer name may use letters, digits and - only")
    tz = cfg.get("timezone") or "UTC"
    if not re.fullmatch(r"[A-Za-z0-9_+/-]+", tz) or ".." in tz:
        raise Fail("Invalid time zone")
    kb = cfg.get("keyboard") or "us"
    if not re.fullmatch(r"[a-z]{2,8}", kb) or not re.fullmatch(r"[a-z0-9_]*", cfg.get("keyboard_variant") or ""):
        raise Fail("Invalid keyboard layout")


# ------------------------------------------------------------------------------------ steps
def partition_and_format(disk, uefi):
    say(4, "Preparing the disk")
    run(["wipefs", "-a", "-f", disk])
    script = "label: gpt\n,512M,U\n,,L\n" if uefi else "label: dos\n,,L,*\n"
    run(["sfdisk", "--wipe", "always", "--wipe-partitions", "always", disk], input=script)
    run(["blockdev", "--rereadpt", disk], check=False)
    run(["udevadm", "settle", "--timeout=20"], check=False)
    esp = part_path(disk, 1) if uefi else None
    root = part_path(disk, 2) if uefi else part_path(disk, 1)
    for _ in range(40):
        if os.path.exists(root) and (esp is None or os.path.exists(esp)):
            break
        time.sleep(0.5)
    else:
        raise Fail("The new partitions did not appear")
    say(8, "Formatting")
    if esp:
        run([first_existing(["mkfs.vfat", "mkfs.fat"]), "-F", "32", "-n", "AVYXEFI", esp])
    run([first_existing(["mkfs.ext4", "mke2fs"]), "-t", "ext4", "-F", "-q", "-m", "1", "-L", "AVYX",
         "-O", "^64bit,^metadata_csum", root])
    run(["udevadm", "settle", "--timeout=20"], check=False)
    return esp, root


def blkid(dev, tag):
    out = run(["blkid", "-s", tag, "-o", "value", dev]).stdout.strip()
    if not out:
        raise Fail("Could not read %s of %s" % (tag, dev))
    return out


class Mounts:
    def __init__(self):
        self.stack = []

    def mount(self, args, target):
        os.makedirs(target, exist_ok=True)
        run(["mount"] + args + [target])
        self.stack.append(target)

    def release(self):
        for t in reversed(self.stack):
            if run(["umount", t], check=False).returncode != 0:
                run(["umount", "-l", t], check=False)
        self.stack = []


def find_source(mounts):
    """Return (directory holding the pristine system, medium mount point or None)."""
    dev = live_medium_device()
    medium = None
    if dev:
        p = subprocess.run(["findmnt", "-rn", "-o", "TARGET", "-S", dev], capture_output=True, text=True)
        cand = p.stdout.split()
        if cand:
            medium = cand[0]
        else:
            try:
                mounts.mount(["-o", "ro", dev], MEDIUM_MNT)
                medium = MEDIUM_MNT
            except Fail:
                medium = None
    if medium:
        img = os.path.join(medium, "rootfs.img")
        if os.path.exists(img):
            try:
                mounts.mount(["-o", "loop,ro", img], SRC_MNT)
                if os.path.isdir(SRC_MNT + "/usr"):
                    return SRC_MNT, medium
            except Fail as e:
                log("loop mount of rootfs.img failed: %s" % e)
    return None, medium


LIVE_EXCLUDES = ["/proc/*", "/sys/*", "/dev/*", "/run/*", "/tmp/*", "/mnt/*", "/media/*", "/ovl", "/ovl/*",
                 "/home/*", "/var/volatile/*", "/lost+found"]


def copy_system(src, dst, from_live_root):
    say(15, "Copying the system")
    excludes = ["--exclude=" + e for e in LIVE_EXCLUDES] if from_live_root else []
    for flags in (["-aHAX"], ["-aH"]):
        argv = (["rsync"] + flags + ["--numeric-ids", "--no-inc-recursive", "--info=progress2", "--info=name0"]
                + excludes + [src.rstrip("/") + "/", dst.rstrip("/") + "/"])
        log("$ " + " ".join(argv))
        try:
            p = subprocess.Popen(argv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        except FileNotFoundError:
            raise Fail("required program is missing: rsync")
        tail, buf, last = [], b"", -1
        while True:
            chunk = os.read(p.stdout.fileno(), 4096)
            if not chunk:
                break
            buf += chunk
            parts = re.split(rb"[\r\n]", buf)
            buf = parts.pop()
            for line in parts:
                s = line.decode("utf-8", "replace").strip()
                m = re.search(r"\s(\d{1,3})%", s)
                if m:
                    pct = int(m.group(1))
                    if pct != last:
                        last = pct
                        say(15 + pct * 0.70, "Copying the system (%d%%)" % pct)
                elif s:
                    tail.append(s)
                    tail = tail[-12:]
        rc = p.wait()
        log("\n".join(tail))
        if rc in (0, 24):
            return
        if flags == ["-aHAX"] and any("ACL" in t or "xattr" in t.lower() for t in tail):
            continue
        raise Fail("Copying the system failed (rsync %d): %s" % (rc, " ".join(tail[-3:])))


def chroot(*argv, input=None, check=True):
    return run(["chroot", TARGET] + list(argv), input=input, check=check)


def write(path, text, mode=0o644):
    full = TARGET + path
    os.makedirs(os.path.dirname(full), exist_ok=True)
    if os.path.islink(full):
        os.unlink(full)
    with open(full, "w") as f:
        f.write(text)
    os.chmod(full, mode)


def remove(path):
    full = TARGET + path
    try:
        if os.path.isdir(full) and not os.path.islink(full):
            shutil.rmtree(full)
        else:
            os.unlink(full)
    except FileNotFoundError:
        pass


def group_exists(name):
    try:
        with open(TARGET + "/etc/group") as f:
            return any(line.split(":")[0] == name for line in f)
    except OSError:
        return False


def set_password(user, password):
    """chpasswd (PAM) first; if that is not usable in the chroot, hash it ourselves and use usermod -p."""
    p = chroot("chpasswd", input="%s:%s\n" % (user, password), check=False)
    if p.returncode == 0:
        return
    log("chpasswd failed (%s); falling back" % (p.stderr or p.stdout).strip()[-200:])
    hashed = None
    try:
        import crypt   # removed in Python 3.13, present in the image's Python 3.12
        hashed = crypt.crypt(password, crypt.mksalt(crypt.METHOD_SHA512))
    except Exception:  # noqa: BLE001
        pass
    if not hashed:
        bb = shutil.which("busybox")
        if bb:
            q = subprocess.run([bb, "mkpasswd", "-m", "sha512", password], capture_output=True, text=True)
            if q.returncode == 0 and q.stdout.strip().startswith("$"):
                hashed = q.stdout.strip()
    if not hashed:
        raise Fail("Could not set the password: %s" % (p.stderr.strip() or "no hashing tool available"))
    chroot("usermod", "-p", hashed, user)


def configure(cfg, esp, root):
    say(86, "Setting up your account")
    user, host = cfg["username"], cfg["hostname"]
    full = re.sub(r"[:,\n\r]", " ", cfg.get("fullname") or user).strip()

    # the live user "avyx" only exists for the live session
    if os.path.exists(TARGET + "/etc/passwd") and re.search(r"^avyx:", open(TARGET + "/etc/passwd").read(), re.M):
        if chroot("userdel", "-r", "avyx", check=False).returncode != 0:
            for fn in ("passwd", "shadow", "group", "gshadow"):
                p = TARGET + "/etc/" + fn
                if os.path.exists(p):
                    lines = [ln for ln in open(p).read().splitlines(True) if not ln.startswith("avyx:")]
                    open(p, "w").write("".join(lines))
        remove("/home/avyx")
    groups = [g for g in GROUPS if group_exists(g)]
    chroot("useradd", "-m", "-s", "/bin/bash", "-c", full, "-G", ",".join(groups), user)
    set_password(user, cfg["password"])
    chroot("usermod", "-p", "*", "root", check=False)          # root login stays disabled; use sudo

    write("/etc/hostname", host + "\n")
    hosts = "127.0.0.1\tlocalhost\n127.0.1.1\t%s\n::1\t\tlocalhost ip6-localhost ip6-loopback\n" % host
    write("/etc/hosts", hosts)

    tz = cfg.get("timezone") or "UTC"
    if os.path.exists(TARGET + "/usr/share/zoneinfo/" + tz):
        remove("/etc/localtime")
        os.symlink("/usr/share/zoneinfo/" + tz, TARGET + "/etc/localtime")
        write("/etc/timezone", tz + "\n")

    kb = cfg.get("keyboard") or "us"
    var = cfg.get("keyboard_variant") or ""
    write("/etc/default/keyboard", 'XKBLAYOUT="%s"\nXKBVARIANT="%s"\n' % (kb, var))

    # sudo for the administrator group; the live session's password-less rule is removed
    write("/etc/sudoers.d/10-avyx-wheel", "%wheel ALL=(ALL:ALL) ALL\n", 0o440)
    remove("/etc/sudoers.d/90-avyx-live")
    sud = TARGET + "/etc/sudoers"
    if os.path.exists(sud) and "includedir" not in open(sud).read():
        with open(sud, "a") as f:
            f.write("\n#includedir /etc/sudoers.d\n")

    # login: automatic, or the normal text login (which then starts the desktop)
    ddir = "/etc/systemd/system/getty@tty1.service.d"
    if cfg.get("autologin", True):
        # "-f" is required: the installed account has a password, and without it login(1) would ask for it on tty1
        # (the live image gets away without because its user has an empty password).
        write(ddir + "/autologin.conf",
              "[Service]\nExecStart=\nExecStart=-/sbin/agetty -o '-f -p -- \\\\u' --noclear --autologin %s %%I $TERM\nType=idle\n" % user)
    else:
        write(ddir + "/autologin.conf", "")

    remove("/etc/avyx/live.conf")
    write("/etc/avyx/installed", "installed %s\n" % time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))
    write("/etc/machine-id", "")

    # fstab: keep the image's own entries (tmpfs, volatile), replace the root entry
    keep = []
    try:
        for ln in open(TARGET + "/etc/fstab").read().splitlines():
            f = ln.split()
            if f and not ln.lstrip().startswith("#") and (f[0] == "/dev/root" or (len(f) > 1 and f[1] in ("/", "/boot/efi"))):
                continue
            keep.append(ln)
    except OSError:
        keep = ["proc /proc proc defaults 0 0", "tmpfs /var/volatile tmpfs defaults 0 0"]
    lines = ["UUID=%s / ext4 defaults,noatime 0 1" % blkid(root, "UUID")]
    if esp:
        lines.append("UUID=%s /boot/efi vfat umask=0077,shortname=winnt 0 2" % blkid(esp, "UUID"))
    write("/etc/fstab", "\n".join(lines + keep).rstrip("\n") + "\n")


def find_kernel(medium):
    """A real (non-symlink) kernel file: the versioned one in the image, else the one on the medium."""
    cands = [c for c in sorted(glob.glob(TARGET + "/boot/bzImage-*"), reverse=True) if os.path.isfile(c) and not os.path.islink(c)]
    plain = TARGET + "/boot/bzImage"
    if os.path.isfile(plain) and not os.path.islink(plain):
        cands.append(plain)
    if medium:
        cands.append(os.path.join(medium, "bzImage"))
    for c in cands:
        if os.path.isfile(c):
            return c
    raise Fail("No kernel image was found in the system to install")


GRUB_PLAIN_HEADER = "set default=0\nset timeout=3\n\n"
GRUB_THEME_FILES = ("avyx-theme.txt", "avyx-bg.png", "avyx-sel_c.png", "avyx-regular.pf2", "avyx-semibold.pf2")


def grub_theme_header(medium, efi_dir):
    """The branded AVYX boot menu of the live ISO for the installed system: the theme files are copied next to
    BOOTX64.EFI and the header of the ISO's grub.cfg (everything before its first menuentry) is reused, so the live
    and the installed menus share one definition. Falls back to a plain menu when the ISO does not carry them."""
    try:
        src = medium + "/EFI/BOOT"
        names = {n.lower(): n for n in os.listdir(src)}
        if not all(f in names for f in GRUB_THEME_FILES) or "grub.cfg" not in names:
            return GRUB_PLAIN_HEADER
        with open(os.path.join(src, names["grub.cfg"])) as f:
            head = f.read().split("menuentry", 1)[0]
        if "avyx-theme.txt" not in head:
            return GRUB_PLAIN_HEADER
        for f in GRUB_THEME_FILES:
            shutil.copy2(os.path.join(src, names[f]), os.path.join(efi_dir, f))
        return head.rstrip() + "\n\n"
    except (OSError, TypeError):
        return GRUB_PLAIN_HEADER


def syslinux_theme_header(medium, bdir, syslinux_file):
    """Same for the BIOS menu: reuse the style lines of the ISO's isolinux.cfg (everything before its first LABEL)
    with vesamenu.c32 and the splash image. Returns "" when the ISO does not carry them."""
    try:
        iso = medium + "/isolinux"
        cfgp = os.path.join(iso, "isolinux.cfg")
        splash = os.path.join(iso, "splash.png")
        vesa = syslinux_file("vesamenu.c32")
        if not (os.path.exists(cfgp) and os.path.exists(splash) and vesa):
            return ""
        with open(cfgp) as f:
            text = f.read()
        head = re.split(r"^LABEL\b", text, maxsplit=1, flags=re.M | re.I)[0]
        if "vesamenu.c32" not in head or "splash.png" not in head:
            return ""
        for src in (vesa, splash):
            shutil.copy2(src, bdir + "/" + os.path.basename(src))
        for name in ("libcom32.c32", "libutil.c32"):
            f = syslinux_file(name)
            if f:
                shutil.copy2(f, bdir + "/" + name)
        return head.rstrip() + "\n"
    except (OSError, TypeError):
        return ""


def install_bootloader(cfg, disk, esp, root, medium, mounts):
    say(90, "Installing the bootloader")
    kernel = find_kernel(medium)
    dst = TARGET + "/boot/bzImage"
    if not (os.path.exists(dst) and not os.path.islink(dst) and os.path.samefile(kernel, dst)):
        if os.path.islink(dst) or os.path.exists(dst):
            os.unlink(dst)
        shutil.copy2(kernel, dst)
    partuuid = blkid(root, "PARTUUID")
    rootuuid = blkid(root, "UUID")
    extra = (cfg.get("extra_cmdline") or "").strip()
    base = "root=PARTUUID=%s %s %s" % (partuuid, CMDLINE, extra)
    base = base.strip()

    if esp:
        mounts.mount([esp], TARGET + "/boot/efi")
        efi_dir = TARGET + "/boot/efi/EFI/BOOT"
        os.makedirs(efi_dir, exist_ok=True)
        cands = []
        if medium:
            cands += glob.glob(medium + "/EFI/BOOT/[Bb][Oo][Oo][Tt][Xx]64.[Ee][Ff][Ii]")
        cands += glob.glob(TARGET + "/boot/EFI/BOOT/*.efi") + glob.glob(TARGET + "/boot/EFI/BOOT/*.EFI")
        if not cands:
            raise Fail("No UEFI boot loader was found in the system image")
        shutil.copy2(cands[0], efi_dir + "/BOOTX64.EFI")
        header = grub_theme_header(medium, efi_dir)
        cfgtxt = (header +
                  "menuentry 'AVYX OS' {\n"
                  "    search --no-floppy --fs-uuid --set=root %s\n"
                  "    linux /boot/bzImage %s\n}\n\n"
                  "menuentry 'AVYX OS (safe graphics)' {\n"
                  "    search --no-floppy --fs-uuid --set=root %s\n"
                  "    linux /boot/bzImage %s avyx.gfx=basic\n}\n") % (rootuuid, base, rootuuid, base)
        with open(efi_dir + "/grub.cfg", "w") as f:
            f.write(cfgtxt)
        if shutil.which("efibootmgr") and os.path.isdir("/sys/firmware/efi/efivars"):
            run(["efibootmgr", "-c", "-d", disk, "-p", "1", "-L", "AVYX OS", "-l", "\\EFI\\BOOT\\BOOTX64.EFI"], check=False)
    else:
        bdir = TARGET + "/boot/extlinux"
        os.makedirs(bdir, exist_ok=True)
        sysdirs = [TARGET + "/usr/share/syslinux", "/usr/share/syslinux", "/usr/lib/syslinux/modules/bios",
                   "/usr/lib/syslinux"]
        if medium:
            sysdirs += [medium + "/isolinux", medium]     # the live ISO carries ldlinux.c32 and the menu modules

        def syslinux_file(name):
            for d in sysdirs:
                if os.path.exists(os.path.join(d, name)):
                    return os.path.join(d, name)
            return None
        mbr = syslinux_file("mbr.bin")
        ldl = syslinux_file("ldlinux.c32")
        if not mbr or not ldl:
            raise Fail("The BIOS boot loader files (syslinux) are missing from the system image")
        for name in ("ldlinux.c32", "libcom32.c32", "libutil.c32", "menu.c32"):
            f = syslinux_file(name)
            if f:
                shutil.copy2(f, bdir + "/" + name)
        have_menu = all(os.path.exists(bdir + "/" + n) for n in ("menu.c32", "libcom32.c32", "libutil.c32"))
        txt = syslinux_theme_header(medium, bdir, syslinux_file)
        if not txt:
            txt = "PROMPT 0\nTIMEOUT 30\nDEFAULT avyx\n"
            if have_menu:
                txt += "UI menu.c32\nMENU TITLE AVYX OS\n"
        txt += ("\nLABEL avyx\n  MENU LABEL AVYX OS\n  LINUX /boot/bzImage\n  APPEND %s\n"
                "\nLABEL avyx-safe\n  MENU LABEL AVYX OS - safe graphics\n  LINUX /boot/bzImage\n  APPEND %s avyx.gfx=basic\n") % (base, base)
        with open(bdir + "/extlinux.conf", "w") as f:
            f.write(txt)
        run([first_existing(["extlinux"]), "--install", bdir])
        with open(mbr, "rb") as f:
            mbr_data = f.read(440)
        with open(disk, "r+b") as d:
            d.write(mbr_data)
            d.flush()
            os.fsync(d.fileno())


def install(cfg):
    if os.geteuid() != 0:
        raise Fail("The installer must run as root")
    say(1, "Checking")
    validate(cfg)
    uefi = is_uefi() if cfg.get("firmware") in (None, "auto") else cfg["firmware"] == "uefi"
    disk = cfg["disk"]
    mounts = Mounts()
    try:
        os.makedirs(RUN, exist_ok=True)
        esp, root = partition_and_format(disk, uefi)
        say(12, "Mounting")
        mounts.mount([root], TARGET)
        src, medium = find_source(mounts)
        from_live_root = False
        if src is None:
            src, from_live_root = "/", True
            log("pristine image not found; copying the running system instead")
        copy_system(src, TARGET, from_live_root)
        for d in ("proc", "sys", "dev", "run", "tmp", "mnt", "media", "home"):
            os.makedirs(TARGET + "/" + d, exist_ok=True)
        os.chmod(TARGET + "/tmp", 0o1777)
        configure(cfg, esp, root)
        install_bootloader(cfg, disk, esp, root, medium, mounts)
        say(97, "Finishing")
        run(["sync"], check=False)
    finally:
        mounts.release()
        run(["sync"], check=False)
    say(100, "Done")


def simulate():
    for pct, msg in ((1, "Checking"), (4, "Preparing the disk"), (8, "Formatting"), (12, "Mounting")):
        say(pct, msg)
        time.sleep(0.4)
    for p in range(0, 101, 10):
        say(15 + p * 0.70, "Copying the system (%d%%)" % p)
        time.sleep(0.5)
    for pct, msg in ((86, "Setting up your account"), (90, "Installing the bootloader"), (97, "Finishing"), (100, "Done")):
        say(pct, msg)
        time.sleep(0.4)


def main(argv):
    if "--list-disks" in argv:
        print(json.dumps({"uefi": is_uefi(), "disks": list_disks()}))
        return 0
    if "--pick-disk" in argv:
        d = pick_disk()
        print(d or "")
        return 0 if d else 1
    if "--simulate" in argv:
        simulate()
        print("@@DONE", flush=True)
        return 0
    if "--run" in argv:
        try:
            cfg = json.loads(sys.stdin.read())
            install(cfg)
        except Fail as e:
            log("FAILED: %s" % e)
            print("@@ERR %s" % e, flush=True)
            return 1
        except Exception as e:  # noqa: BLE001 - report anything to the GUI
            log("CRASH: %r" % (e,))
            print("@@ERR Unexpected error: %s" % e, flush=True)
            return 1
        print("@@DONE", flush=True)
        return 0
    print("usage: avyx-install --list-disks | --pick-disk | --simulate | --run  (config JSON on stdin)", file=sys.stderr)
    return 2
