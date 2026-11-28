"""AVYX Installer: erase a disk and install AVYX OS on it. Only offered in the live session.

The window collects the choices, then runs the privileged backend (avyx.installer.backend, started as
`sudo -n avyx-install --run` with the settings as JSON on stdin) and shows its progress.
"""
import json
import os
import re
import subprocess
import threading

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gio, GLib, Gtk  # noqa: E402

from .. import appkit, apps, config  # noqa: E402
from ..appkit import AppWindow  # noqa: E402
from .settings import btn, group, label, row, switch  # noqa: E402

px = config.px

KEYBOARDS = [("us", "", "English (US)"), ("gb", "", "English (UK)"), ("in", "eng", "English (India)"),
             ("de", "", "German"), ("fr", "", "French"), ("es", "", "Spanish"), ("it", "", "Italian"),
             ("pt", "", "Portuguese"), ("br", "", "Portuguese (Brazil)"), ("ru", "", "Russian"),
             ("tr", "", "Turkish"), ("pl", "", "Polish"), ("nl", "", "Dutch"), ("se", "", "Swedish")]

DEMO_DISKS = {"uefi": True, "disks": [
    {"path": "/dev/nvme0n1", "name": "nvme0n1", "size": 512110190592, "model": "Demo NVMe SSD", "removable": False, "tran": "nvme"},
    {"path": "/dev/sda", "name": "sda", "size": 8004304896, "model": "Demo USB Stick", "removable": True, "tran": "usb"}]}


def gb(n):
    return "%.1f GB" % (n / 1e9)


def timezones():
    zones = ["UTC"]
    root = "/usr/share/zoneinfo"
    for region in ("Africa", "America", "Antarctica", "Arctic", "Asia", "Atlantic", "Australia", "Europe", "Indian", "Pacific"):
        base = os.path.join(root, region)
        for dp, _dn, files in os.walk(base):
            for f in files:
                zones.append(os.path.relpath(os.path.join(dp, f), root))
    zones = sorted(set(zones), key=lambda z: (z != "UTC", z))
    return zones if len(zones) > 5 else ["UTC", "Asia/Kolkata", "Europe/London", "America/New_York"]


def system_timezone(zones):
    for p in ("/etc/timezone",):
        try:
            tz = open(p).read().strip()
            if tz in zones:
                return tz
        except OSError:
            pass
    try:
        tz = os.path.realpath("/etc/localtime").split("/zoneinfo/")[-1]
        if tz in zones:
            return tz
    except OSError:
        pass
    return "UTC"


def entry(placeholder="", password=False, width=22):
    e = Gtk.PasswordEntry() if password else Gtk.Entry()
    if password:
        e.set_show_peek_icon(True)
    e.add_css_class("field")
    e.set_width_chars(width)
    if placeholder and not password:
        e.set_placeholder_text(placeholder)
    return e


def center_page(icon, title, text, extra=None):
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(12), halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER)
    box.set_margin_start(px(40))
    box.set_margin_end(px(40))
    if icon:
        box.append(apps.icon_widget(icon, px(96)))
    t = Gtk.Label(label=title)
    t.add_css_class("inst-title")
    box.append(t)
    s = Gtk.Label(label=text, wrap=True, justify=Gtk.Justification.CENTER, max_width_chars=60)
    s.add_css_class("inst-text")
    box.append(s)
    if extra is not None:
        box.append(extra)
    return box


class InstallerWindow(AppWindow):
    STEPS = ["welcome", "disk", "account", "review"]

    def __init__(self, app):
        super().__init__(app, "Install AVYX OS", 900, 640)
        t = Gtk.Label(label="Install AVYX OS", xalign=0, hexpand=True)
        t.add_css_class("app-title")
        t.set_margin_start(px(8))
        self.header_append(t)

        self.disk = None
        self.disk_buttons = []
        self.uefi = True
        self.installing = False
        self.proc = None
        self.zones = timezones()

        self.stack = Gtk.Stack(vexpand=True, hexpand=True)
        self.stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.body.append(self.stack)

        foot = Gtk.Box(spacing=px(10))
        foot.add_css_class("inst-foot")
        self.step_lbl = Gtk.Label(label="", xalign=0, hexpand=True)
        self.step_lbl.add_css_class("dim-label")
        self.back = btn("Back", self.on_back)
        self.next = btn("Continue", self.on_next, True)
        foot.append(self.step_lbl)
        foot.append(self.back)
        foot.append(self.next)
        self.foot = foot
        self.body.append(foot)

        self.build_welcome()
        self.build_disk()
        self.build_account()
        self.build_review()
        self.build_install()
        self.build_done()
        self.connect("close-request", self.on_close)
        self.go("welcome")
        self.load_disks()
        demo = os.environ.get("AVYX_INSTALLER_DEMO") if config.TEST else None
        if demo:
            GLib.timeout_add(600, self.run_demo, demo)

    def run_demo(self, page):
        """Preview-only (AVYX_TEST=1): fill in sample answers and jump to a page, for screenshots."""
        if self.disk_buttons:
            self.disk_buttons[0].set_active(True)
        self.e_name.set_text("Aarav Kumar")
        self.e_pw.set_text("study123")
        self.e_pw2.set_text("study123")
        if page in ("install", "done"):
            self.start_install()
        else:
            self.go(page)
        return False

    # ------------------------------------------------------------------ pages
    def add_page(self, name, widget):
        self.stack.add_named(widget, name)

    def build_welcome(self):
        req = label("Needs a 64-bit PC with 2 CPU cores, 4 GB of memory and a disk of at least 25 GB "
                    "(it installs on smaller disks down to 8 GB, but there is little room left for your files).", "inst-note", wrap=True)
        req.set_max_width_chars(70)
        self.add_page("welcome", center_page(
            "avyx-mark", "Install AVYX OS",
            "This sets up AVYX OS on this computer's disk. The disk you choose will be erased completely. "
            "You can keep trying the live system and install later.", req))

    def build_disk(self):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        for m in ("start", "end", "top", "bottom"):
            getattr(box, "set_margin_" + m)(px(28))
        box.append(label("Choose a disk", "set-title"))
        self.fw_lbl = label("", "sub")
        box.append(self.fw_lbl)
        self.disk_list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        self.disk_list.add_css_class("set-group")
        self.disk_list.set_margin_top(px(12))
        sc = Gtk.ScrolledWindow(vexpand=True)
        sc.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        sc.set_child(self.disk_list)
        box.append(sc)
        warn = label("Everything on the selected disk will be erased. This cannot be undone.", "inst-warn", wrap=True)
        box.append(warn)
        self.add_page("disk", box)

    def build_account(self):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        for m in ("start", "end", "top", "bottom"):
            getattr(box, "set_margin_" + m)(px(28))
        box.append(label("Your account", "set-title"))
        self.e_name = entry("Your name")
        self.e_user = entry("username")
        self.e_host = entry("avyx-pc")
        self.e_host.set_text("avyx-pc")
        self.e_pw = entry(password=True)
        self.e_pw2 = entry(password=True)
        self.dd_tz = Gtk.DropDown.new_from_strings(self.zones)
        try:
            self.dd_tz.set_enable_search(True)
        except Exception:
            pass
        self.dd_tz.set_selected(self.zones.index(system_timezone(self.zones)))
        self.dd_kb = Gtk.DropDown.new_from_strings([k[2] for k in KEYBOARDS])
        self.sw_auto = switch(True, lambda v: None)
        self.sw_auto_state = True
        self.sw_auto.connect("notify::active", lambda s, _p: setattr(self, "sw_auto_state", s.get_active()))
        g1 = group(row("Name", self.e_name), row("Username", self.e_user, "Lowercase letters and digits"),
                   row("Computer name", self.e_host), row("Password", self.e_pw), row("Repeat password", self.e_pw2))
        g2 = group(row("Time zone", self.dd_tz), row("Keyboard", self.dd_kb),
                   row("Log in automatically", self.sw_auto, "Skips the login prompt on this computer"))
        inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        inner.append(g1)
        inner.append(g2)
        sc = Gtk.ScrolledWindow(vexpand=True)
        sc.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        sc.set_child(inner)
        box.append(sc)
        self.err = label("", "inst-warn", wrap=True)
        box.append(self.err)
        self._user_touched = False
        self.e_name.connect("changed", self.on_name)
        self.e_user.connect("changed", self.on_user)
        for e in (self.e_host, self.e_pw, self.e_pw2):
            e.connect("changed", lambda *_: self.validate())
        self.add_page("account", box)

    def build_review(self):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        for m in ("start", "end", "top", "bottom"):
            getattr(box, "set_margin_" + m)(px(28))
        box.append(label("Ready to install", "set-title"))
        self.review_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        box.append(self.review_box)
        self.review_warn = label("", "inst-warn", wrap=True)
        box.append(self.review_warn)
        self.add_page("review", box)

    def build_install(self):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(14), halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER)
        box.append(apps.icon_widget("avyx-mark", px(84)))
        t = Gtk.Label(label="Installing AVYX OS")
        t.add_css_class("inst-title")
        box.append(t)
        self.bar = Gtk.ProgressBar()
        self.bar.add_css_class("inst")
        self.bar.set_size_request(px(520), -1)
        box.append(self.bar)
        self.status = Gtk.Label(label="Starting…")
        self.status.add_css_class("inst-text")
        box.append(self.status)
        hint = Gtk.Label(label="Please keep this computer plugged in. This takes a few minutes.")
        hint.add_css_class("dim-label")
        box.append(hint)
        self.add_page("install", box)

    def build_done(self):
        self.done_title = Gtk.Label(label="AVYX OS is installed")
        self.done_title.add_css_class("inst-title")
        self.done_text = Gtk.Label(wrap=True, justify=Gtk.Justification.CENTER, max_width_chars=60, selectable=True)
        self.done_text.add_css_class("inst-text")
        self.done_icon = apps.icon_widget("avyx-mark", px(96))
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(12), halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER)
        box.append(self.done_icon)
        box.append(self.done_title)
        box.append(self.done_text)
        self.done_btns = Gtk.Box(spacing=px(10), halign=Gtk.Align.CENTER)
        self.done_btns.set_margin_top(px(8))
        box.append(self.done_btns)
        self.add_page("done", box)

    # ------------------------------------------------------------------ disks
    def load_disks(self):
        if config.TEST:
            GLib.idle_add(self.populate_disks, DEMO_DISKS)
            return

        def work():
            try:
                p = subprocess.run(["avyx-install", "--list-disks"], capture_output=True, text=True, timeout=20)
                data = json.loads(p.stdout)
            except (OSError, ValueError, subprocess.SubprocessError):
                data = {"uefi": os.path.isdir("/sys/firmware/efi"), "disks": [], "error": True}
            GLib.idle_add(self.populate_disks, data)
        threading.Thread(target=work, daemon=True).start()

    def populate_disks(self, data):
        self.uefi = bool(data.get("uefi"))
        self.fw_lbl.set_label("Boot mode: %s" % ("UEFI" if self.uefi else "Legacy BIOS"))
        child = self.disk_list.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.disk_list.remove(child)
            child = nxt
        disks = data.get("disks", [])
        if not disks:
            msg = "No usable disk was found." if not data.get("error") else "The disks could not be listed."
            r = row(msg, None, "Connect a disk and reopen the installer. The USB stick or DVD you started from is never offered.")
            self.disk_list.append(r)
        first = None
        self.disk_buttons = []
        for d in disks:
            rb = Gtk.CheckButton()
            self.disk_buttons.append(rb)
            if first is None:
                first = rb
            else:
                rb.set_group(first)
            small = d["size"] < 8 * 1000 ** 3
            rb.set_sensitive(not small)
            rb.connect("toggled", self.on_disk_toggled, d)
            sub = "%s · %s%s" % (d["path"], "removable · " if d.get("removable") else "", d.get("tran") or "disk")
            if small:
                sub += " · too small (needs at least 8 GB)"
            elif d["size"] < 25 * 1000 ** 3:
                sub += " · smaller than the recommended 25 GB"
            r = Gtk.Box(spacing=px(14))
            r.add_css_class("set-row")
            r.append(rb)
            r.append(apps.icon_widget("this-pc", px(34)))
            tv = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, hexpand=True, valign=Gtk.Align.CENTER)
            tv.append(label("%s  ·  %s" % (d["model"], gb(d["size"]))))
            tv.append(label(sub, "sub"))
            r.append(tv)
            click = Gtk.GestureClick()
            click.connect("released", lambda *_a, b=rb: b.get_sensitive() and b.set_active(True))
            r.add_controller(click)
            self.disk_list.append(r)
        if len(disks) == 1 and disks[0]["size"] >= 8 * 1000 ** 3 and first is not None:
            first.set_active(True)
        self.refresh_nav()
        return False

    def on_disk_toggled(self, rb, d):
        if rb.get_active():
            self.disk = d
            self.refresh_nav()

    # ------------------------------------------------------------------ account
    def on_name(self, e):
        if not self._user_touched:
            u = re.sub(r"[^a-z0-9_-]", "", e.get_text().lower().split(" ")[0] if e.get_text().strip() else "")
            if u and not re.match(r"[a-z_]", u):
                u = "u" + u
            self._auto = True
            self.e_user.set_text(u[:31])
            self._auto = False
        self.validate()

    def on_user(self, _e):
        if not getattr(self, "_auto", False):
            self._user_touched = True
        self.validate()

    def account_error(self):
        user = self.e_user.get_text()
        host = self.e_host.get_text()
        pw, pw2 = self.e_pw.get_text(), self.e_pw2.get_text()
        if not self.e_name.get_text().strip():
            return "Enter your name"
        if not re.fullmatch(r"[a-z_][a-z0-9_-]{0,30}", user):
            return "The username must start with a letter and use only lowercase letters, digits, - and _"
        if user in ("root", "daemon", "bin", "sys", "sync", "games", "man", "lp", "mail", "news", "uucp", "proxy", "nobody"):
            return "That username is reserved"
        if not re.fullmatch(r"[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?", host):
            return "The computer name may use letters, digits and - only"
        if len(pw) < 4:
            return "The password needs at least 4 characters"
        if pw != pw2:
            return "The passwords do not match"
        return ""

    def validate(self):
        err = self.account_error()
        shown = err if (self.e_pw.get_text() or self.e_pw2.get_text() or self.e_user.get_text()) else ""
        self.err.set_label(shown)
        self.refresh_nav()

    def selected_keyboard(self):
        return KEYBOARDS[self.dd_kb.get_selected()]

    def selected_tz(self):
        return self.zones[self.dd_tz.get_selected()]

    # ------------------------------------------------------------------ navigation
    def current(self):
        return self.stack.get_visible_child_name()

    def go(self, name):
        self.stack.set_visible_child_name(name)
        if name == "review":
            self.fill_review()
        self.refresh_nav()

    def refresh_nav(self):
        cur = self.current()
        in_steps = cur in self.STEPS
        self.foot.set_visible(in_steps)
        if not in_steps:
            return
        i = self.STEPS.index(cur)
        self.step_lbl.set_label("Step %d of %d" % (i + 1, len(self.STEPS)))
        self.back.set_visible(i > 0)
        self.next.set_label("Install AVYX OS" if cur == "review" else "Continue")
        if cur == "review":
            self.next.add_css_class("danger")
            self.next.remove_css_class("primary")
        else:
            self.next.remove_css_class("danger")
            self.next.add_css_class("primary")
        ok = True
        if cur == "disk":
            ok = self.disk is not None
        elif cur == "account":
            ok = not self.account_error()
        self.next.set_sensitive(ok)

    def on_back(self):
        cur = self.current()
        if cur in self.STEPS and self.STEPS.index(cur) > 0:
            self.go(self.STEPS[self.STEPS.index(cur) - 1])

    def on_next(self):
        cur = self.current()
        if cur == "review":
            self.start_install()
        elif cur in self.STEPS:
            self.go(self.STEPS[self.STEPS.index(cur) + 1])

    def fill_review(self):
        child = self.review_box.get_first_child()
        while child is not None:
            nxt = child.get_next_sibling()
            self.review_box.remove(child)
            child = nxt
        d = self.disk or {}
        kb = self.selected_keyboard()
        self.review_box.append(group(
            row("Install on", label("%s  ·  %s  (%s)" % (d.get("model", "?"), gb(d.get("size", 0)), d.get("path", "?")))),
            row("Boot mode", label("UEFI" if self.uefi else "Legacy BIOS")),
            row("Account", label("%s (%s)" % (self.e_name.get_text().strip(), self.e_user.get_text()))),
            row("Computer name", label(self.e_host.get_text())),
            row("Time zone", label(self.selected_tz())),
            row("Keyboard", label(kb[2])),
            row("Automatic login", label("On" if self.sw_auto_state else "Off"))))
        self.review_warn.set_label("The whole disk %s will be erased and AVYX OS installed on it." % d.get("path", ""))

    # ------------------------------------------------------------------ installing
    def start_install(self):
        kb = self.selected_keyboard()
        cfg = {"disk": self.disk["path"], "username": self.e_user.get_text(), "fullname": self.e_name.get_text().strip(),
               "password": self.e_pw.get_text(), "hostname": self.e_host.get_text(), "timezone": self.selected_tz(),
               "keyboard": kb[0], "keyboard_variant": kb[1], "autologin": bool(self.sw_auto_state)}
        self.bar.set_fraction(0.0)
        self.status.set_label("Starting…")
        self.go("install")
        self.installing = True
        argv = ["avyx-install", "--simulate"] if config.TEST else ["sudo", "-n", "avyx-install", "--run"]
        try:
            self.proc = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                         text=True, bufsize=1)
            if not config.TEST:
                self.proc.stdin.write(json.dumps(cfg))
            self.proc.stdin.close()
        except OSError as e:
            self.finished(1, "The installer could not be started: %s" % e, [])
            return
        threading.Thread(target=self.reader, daemon=True).start()

    def reader(self):
        err, tail = None, []
        for line in self.proc.stdout:
            line = line.strip()
            if line.startswith("@@ERR"):
                err = line[5:].strip()
            elif line.startswith("@@DONE"):
                pass
            elif line.startswith("@@ "):
                parts = line[3:].split(" ", 1)
                try:
                    pct = int(parts[0])
                except ValueError:
                    continue
                GLib.idle_add(self.progress, pct, parts[1] if len(parts) > 1 else "")
            elif line:
                tail.append(line)
                tail = tail[-6:]
        rc = self.proc.wait()
        GLib.idle_add(self.finished, rc, err, tail)

    def progress(self, pct, msg):
        self.bar.set_fraction(max(0.0, min(1.0, pct / 100.0)))
        self.status.set_label(msg)
        return False

    def finished(self, rc, err, tail):
        self.installing = False
        for c in list(iter_children(self.done_btns)):
            self.done_btns.remove(c)
        if rc == 0 and not err:
            self.done_title.set_label("AVYX OS is installed")
            self.done_text.set_label("Restart to start your new system. Remove the installation USB stick or DVD when the "
                                     "computer shuts down.")
            self.done_btns.append(btn("Keep trying the live system", self.close))
            self.done_btns.append(btn("Restart now", self.restart, True))
        else:
            self.done_title.set_label("The installation did not finish")
            detail = err or (" ".join(tail) if tail else "Unknown error (exit status %s)." % rc)
            self.done_text.set_label(detail + "\n\nYour disk may be partly written. You can try again, or close the "
                                              "installer and keep using the live system.")
            self.done_btns.append(btn("Close", self.close))
            self.done_btns.append(btn("Try again", lambda: self.go("review"), True))
        self.go("done")
        return False

    def restart(self):
        if not config.TEST:
            config.spawn(["systemctl", "reboot"])

    def on_close(self, *_a):
        return bool(self.installing)   # do not let the window disappear while the disk is being written


def iter_children(w):
    c = w.get_first_child()
    while c is not None:
        yield c
        c = c.get_next_sibling()


class InstallerApp(Gtk.Application):
    def __init__(self):
        super().__init__(application_id="org.avyx.Installer", flags=getattr(Gio.ApplicationFlags, "DEFAULT_FLAGS", Gio.ApplicationFlags.FLAGS_NONE))

    def do_startup(self):
        Gtk.Application.do_startup(self)
        appkit.setup_env()

    def do_activate(self):
        w = self.get_active_window()
        if w:
            w.present()
        else:
            InstallerWindow(self).present()


def main(argv):
    return InstallerApp().run(argv)
