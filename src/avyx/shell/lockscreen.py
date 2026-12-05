"""Lock screen: full-screen overlay with the blurred wallpaper, a big clock, the account and a password field.

Scope, stated plainly: this is a layer-shell overlay with exclusive keyboard focus, not a compositor session lock.
It keeps casual access out (a sibling, a classmate). It is not a security boundary against someone who can switch to
a text console, kill the shell or open the machine."""
import os
import pwd
import subprocess
import threading
import time

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

from .. import apps, config, glass  # noqa: E402
from .util import BOTTOM, KB, LAYER, LEFT, RIGHT, TOP, layer_window  # noqa: E402

px = config.px

HELPERS = ("/sbin/unix_chkpwd", "/usr/sbin/unix_chkpwd", "/usr/libexec/unix_chkpwd", "/usr/lib/unix_chkpwd")
TEST_PASSWORD = "avyx"          # only used when AVYX_TEST is set (UI preview in CI)


def account():
    """(login name, display name) of the user running the shell."""
    try:
        pw = pwd.getpwuid(os.getuid())
        full = (pw.pw_gecos or "").split(",")[0].strip()
        return pw.pw_name, (full or pw.pw_name)
    except KeyError:
        return os.environ.get("USER", "user"), os.environ.get("USER", "user")


def helper_path():
    for p in HELPERS:
        if os.access(p, os.X_OK):
            return p
    return None


def check_password(user, password):
    """True / False. None when this system has no way to check a password (the screen then unlocks on Return)."""
    if config.TEST:
        return password == TEST_PASSWORD
    h = helper_path()
    if not h:
        return None
    try:
        # unix_chkpwd (part of PAM's pam_unix) reads the password from stdin, terminated by a NUL byte.
        # `nullok`: an account without a password (the live session) unlocks with an empty field.
        r = subprocess.run([h, user, "nullok"], input=password.encode("utf-8", "replace") + b"\0",
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=20)
    except (OSError, subprocess.SubprocessError):
        return None
    return r.returncode == 0


class LockScreen:
    def __init__(self, shell):
        self.shell = shell
        self.locked = False
        self.win = None
        self.user, self.display_name = account()
        self._tick_src = None
        self._busy = False
        self._probe_id = 0
        self._default_hint = "Enter your password"

    # ------------------------------------------------------------------ window
    def _build(self):
        sw, sh = config.Screen.w, config.Screen.h
        win = layer_window(self.shell.app, "avyx-lock", LAYER.OVERLAY, anchors=(TOP, BOTTOM, LEFT, RIGHT),
                           exclusive=-1, keyboard=KB.EXCLUSIVE)
        win.set_default_size(sw, sh)
        win.add_css_class("avyx-lock")
        root = Gtk.Overlay()
        root.set_size_request(sw, sh)
        bg = Gtk.Picture.new_for_paintable(Gdk.Texture.new_for_pixbuf(glass.get().blurred))
        bg.set_content_fit(Gtk.ContentFit.COVER)
        bg.set_can_shrink(True)
        root.set_child(bg)
        scrim = Gtk.Box()
        scrim.add_css_class("lock-scrim")
        root.add_overlay(scrim)

        col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, halign=Gtk.Align.CENTER, valign=Gtk.Align.START)
        col.set_margin_top(int(sh * 0.12))
        self.time_lbl = Gtk.Label()
        self.time_lbl.add_css_class("lock-time")
        self.date_lbl = Gtk.Label()
        self.date_lbl.add_css_class("lock-date")
        col.append(self.time_lbl)
        col.append(self.date_lbl)

        gap = Gtk.Box()
        gap.set_size_request(1, int(sh * 0.10))
        col.append(gap)

        avatar = Gtk.Label(label=(self.display_name[:1] or "?").upper())
        avatar.add_css_class("lock-avatar")
        avatar.set_halign(Gtk.Align.CENTER)
        col.append(avatar)
        name = Gtk.Label(label=self.display_name)
        name.add_css_class("lock-name")
        col.append(name)

        self.field = Gtk.Box(spacing=px(6), halign=Gtk.Align.CENTER)
        self.field.add_css_class("lock-field")
        self.field.set_size_request(px(300), -1)
        self.entry = Gtk.Entry()
        self.entry.set_visibility(False)
        self.entry.set_input_purpose(Gtk.InputPurpose.PASSWORD)
        self.entry.set_placeholder_text("Password")
        self.entry.set_hexpand(True)
        self.entry.set_max_length(256)
        self.entry.connect("activate", self._submit)
        self.field.append(self.entry)
        go = Gtk.Button(label="→")
        go.add_css_class("lock-go")
        go.connect("clicked", self._submit)
        self.field.append(go)
        self._set_shift(0)
        col.append(self.field)

        self.hint = Gtk.Label(label="")
        self.hint.add_css_class("lock-hint")
        col.append(self.hint)
        root.add_overlay(col)

        bottom = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, halign=Gtk.Align.CENTER, valign=Gtk.Align.END, spacing=px(14))
        bottom.set_margin_bottom(px(34))
        wm = apps.texture("avyx-wordmark", px(92) * 2)   # lock screen: a little larger than in the top bar, sharp on HiDPI
        if wm is not None:
            pic = Gtk.Picture.new_for_paintable(wm)
            pic.set_can_shrink(True)
            pic.set_content_fit(Gtk.ContentFit.CONTAIN)
            pic.set_size_request(px(92), px(14))
            pic.set_opacity(0.55)
            bottom.append(pic)
        row = Gtk.Box(spacing=px(10), halign=Gtk.Align.CENTER)
        for label, cmd in (("Restart", "reboot"), ("Shut Down", "poweroff")):
            b = Gtk.Button(label=label)
            b.add_css_class("lock-power")
            b.connect("clicked", lambda _b, c=cmd: self.shell.invoke(c))
            row.append(b)
        bottom.append(row)
        root.add_overlay(bottom)

        keys = Gtk.EventControllerKey()
        keys.connect("key-pressed", self._key)
        win.add_controller(keys)
        win.set_child(root)
        self.win = win

    def _key(self, _ctl, keyval, _code, _state):
        if keyval == Gdk.KEY_Escape:
            self.entry.set_text("")
            self._set_hint(self._default_hint, error=False)
            return True
        return False

    # ------------------------------------------------------------------ state
    def lock(self):
        if self.locked:
            return
        for name in ("launcher", "spotlight", "panels"):
            comp = getattr(self.shell, name, None)
            if comp is not None and (hasattr(comp, "hide") or hasattr(comp, "close")):
                try:
                    (comp.hide if hasattr(comp, "hide") else comp.close)()
                except Exception:
                    pass
        if self.win is None:
            self._build()
        self.locked = True
        self._busy = False
        self.entry.set_text("")
        self._default_hint = "Enter your password"
        self._set_hint(self._default_hint, error=False)
        self._tick_clock()
        self.win.present()
        GLib.idle_add(self.entry.grab_focus)
        self._tick_src = GLib.timeout_add(1000, self._tick_clock)
        self._probe_id += 1
        threading.Thread(target=self._probe, args=(self._probe_id,), daemon=True).start()

    def _probe(self, probe_id):
        """An account without a password (the live session) unlocks with Return: say so instead of asking for one."""
        ok = check_password(self.user, "")
        GLib.idle_add(self._probed, probe_id, ok)

    def _probed(self, probe_id, empty_ok):
        if probe_id == self._probe_id and self.locked:
            if empty_ok is None:
                self._default_hint = "Press Return to unlock (no password check available on this system)"
            elif empty_ok:
                self._default_hint = "This account has no password. Press Return to unlock"
            self._set_hint(self._default_hint, error=False)
        return False

    def unlock(self):
        self.locked = False
        if self._tick_src:
            GLib.source_remove(self._tick_src)
            self._tick_src = None
        self.entry.set_text("")
        self.win.set_visible(False)

    def _tick_clock(self):
        if config.settings.get("clock24"):
            self.time_lbl.set_label(time.strftime("%H:%M"))
        else:
            self.time_lbl.set_label(time.strftime("%-I:%M"))
        self.date_lbl.set_label(time.strftime("%A, %B %-d"))
        return True

    def _set_hint(self, text, error):
        self.hint.set_label(text)
        if error:
            self.hint.add_css_class("err")
        else:
            self.hint.remove_css_class("err")

    def _set_shift(self, dx):
        # the margins stay positive: the field sits 24 px from either side and is nudged by moving the difference
        self.field.set_margin_start(px(24) + int(dx))
        self.field.set_margin_end(px(24) - int(dx))

    def _shake(self):
        steps = iter((14, -14, 10, -10, 6, -6, 0))

        def tick():
            try:
                self._set_shift(px(next(steps)))
            except StopIteration:
                return False
            return True
        GLib.timeout_add(32, tick)

    # ------------------------------------------------------------------ authentication
    def _submit(self, *_):
        self.try_password(self.entry.get_text())

    def try_password(self, password):
        if not self.locked or self._busy:
            return
        self._busy = True
        self._set_hint("Checking…", error=False)

        def work():
            ok = check_password(self.user, password)
            GLib.idle_add(self._result, ok)
        threading.Thread(target=work, daemon=True).start()

    def _result(self, ok):
        self._busy = False
        if ok is None or ok:
            self.unlock()
            if ok is None:
                self.shell.toast("No password check is available on this system, unlocked")
        else:
            self.entry.set_text("")
            self._set_hint("Wrong password. Try again.", error=True)
            self._shake()
            self.entry.grab_focus()
        return False
