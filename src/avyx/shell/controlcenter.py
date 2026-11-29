"""Control Center: Wi-Fi, Bluetooth, volume, brightness and quick actions. Opens from the top-bar status icons."""
import glob
import subprocess
import threading

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

from .. import apps, config, glass, sysinfo  # noqa: E402
from ..gfx import Glyph  # noqa: E402
from .util import KB, LAYER, RIGHT, TOP, layer_window, set_origin  # noqa: E402

px = config.px


def run(argv, timeout=4):
    try:
        p = subprocess.run(argv, capture_output=True, text=True, timeout=timeout)
        return p.returncode, p.stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return 127, ""


def backlight():
    """(path, max) of the first backlight device, or None."""
    for d in sorted(glob.glob("/sys/class/backlight/*")):
        try:
            return d, int(open(d + "/max_brightness").read())
        except (OSError, ValueError):
            continue
    return None


class Tile(Gtk.Button):
    def __init__(self, glyph, title):
        super().__init__()
        self.add_css_class("cc-tile")
        row = Gtk.Box(spacing=px(10))
        self.glyph = Glyph(glyph, px(22))
        row.append(self.glyph)
        tv = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER, hexpand=True)
        self.title = Gtk.Label(label=title, xalign=0)
        self.sub = Gtk.Label(label="", xalign=0)
        self.sub.add_css_class("cc-sub")
        self.sub.set_ellipsize(3)
        tv.append(self.title)
        tv.append(self.sub)
        row.append(tv)
        self.set_child(row)

    def set_state(self, on, sub):
        (self.add_css_class if on else self.remove_css_class)("on")
        self.sub.set_label(sub)


class ControlCenter:
    def __init__(self, shell):
        self.shell = shell
        self.armed = False
        self.was_active = False
        self.W = px(360)
        right, top = px(12), px(38)
        self.win = layer_window(shell.app, "avyx-cc", LAYER.TOP, anchors=(TOP, RIGHT), margins={TOP: top, RIGHT: right},
                                exclusive=-1, keyboard=KB.ON_DEMAND)
        set_origin(self.win, config.Screen.w - self.W - right, top)
        outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(12))
        outer.set_size_request(self.W, -1)
        for m in ("start", "end", "top", "bottom"):
            getattr(outer, "set_margin_" + m)(px(16))
        title = Gtk.Label(label="Control Center", xalign=0)
        title.add_css_class("cc-title")
        outer.append(title)

        grid = Gtk.Grid(column_spacing=px(10), row_spacing=px(10), column_homogeneous=True)
        self.t_wifi = Tile("wifi", "Wi-Fi")
        self.t_bt = Tile("bluetooth", "Bluetooth")
        self.t_widgets = Tile("grid", "Widgets")
        self.t_shot = Tile("search", "Spotlight")
        grid.attach(self.t_wifi, 0, 0, 1, 1)
        grid.attach(self.t_bt, 1, 0, 1, 1)
        grid.attach(self.t_widgets, 0, 1, 1, 1)
        grid.attach(self.t_shot, 1, 1, 1, 1)
        outer.append(grid)
        self.t_wifi.connect("clicked", lambda *_: self.toggle_wifi())
        self.t_bt.connect("clicked", lambda *_: self.toggle_bt())
        self.t_widgets.connect("clicked", lambda *_: self.toggle_widgets())
        self.t_shot.connect("clicked", lambda *_: (self.hide(), shell.invoke("spotlight")))

        self.vol = self._slider("volume", "Volume", self._vol_changed)
        outer.append(self.vol[0])
        self.bri = self._slider("sun", "Brightness", self._bri_changed)
        outer.append(self.bri[0])

        # ---- notifications
        nh = Gtk.Box(spacing=px(8))
        nt = Gtk.Label(label="Notifications", xalign=0, hexpand=True)
        nt.add_css_class("cc-title")
        nh.append(nt)
        dl = Gtk.Label(label="Do not disturb")
        dl.add_css_class("cc-sub")
        nh.append(dl)
        self.dnd_sw = Gtk.Switch(valign=Gtk.Align.CENTER)
        self.dnd_sw.set_active(shell.notifications.dnd)
        self.dnd_sw.connect("state-set", lambda sw, on: (shell.notifications.set_dnd(on), False)[1])
        nh.append(self.dnd_sw)
        clr = Gtk.Button(label="Clear")
        clr.add_css_class("btn")
        clr.connect("clicked", lambda *_: shell.notifications.clear())
        nh.append(clr)
        outer.append(nh)
        self.nlist = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(6))
        outer.append(self.nlist)
        shell.notifications.listeners.append(self._notes_changed)
        self._notes_changed()

        foot = Gtk.Box(spacing=px(8))
        st = Gtk.Button(label="Settings")
        st.add_css_class("btn")
        st.connect("clicked", lambda *_: (self.hide(), shell.invoke("settings")))
        foot.append(st)
        foot.append(Gtk.Box(hexpand=True))
        for glyph, cmd in (("lock", "lock"), ("power", "poweroff")):
            b = Gtk.Button()
            b.add_css_class("btn")
            b.set_child(Glyph(glyph, px(16)))
            b.connect("clicked", lambda _b, c=cmd: (self.hide(), shell.invoke(c)))
            foot.append(b)
        outer.append(foot)

        self.win.set_child(glass.glass_box(outer, radius=px(26), tint=(0.075, 0.06, 0.11, 0.66)))
        key = Gtk.EventControllerKey()
        key.connect("key-pressed", lambda c, k, kc, st: (self.hide(), True)[1] if k == Gdk.KEY_Escape else False)
        self.win.add_controller(key)
        self.win.connect("notify::is-active", self._active_changed)
        self._busy = False

    def _notes_changed(self):
        c = self.nlist.get_first_child()
        while c is not None:
            n = c.get_next_sibling()
            self.nlist.remove(c)
            c = n
        notes = self.shell.notifications.history[:4]
        if not notes:
            e = Gtk.Label(label="No new notifications", xalign=0)
            e.add_css_class("cc-sub")
            self.nlist.append(e)
        for note in notes:
            b = Gtk.Button()
            b.add_css_class("cc-note")
            col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
            from .notifications import plain
            t = Gtk.Label(label="%s  -  %s" % (note.app or "Notification", plain(note.summary)), xalign=0)
            t.add_css_class("notif-title")
            t.set_ellipsize(3)
            col.append(t)
            if note.body:
                bl = Gtk.Label(label=plain(note.body), xalign=0)
                bl.add_css_class("notif-body")
                bl.set_ellipsize(3)
                col.append(bl)
            b.set_child(col)
            b.connect("clicked", lambda _b, i=note.id: self.shell.notifications.close(i, 2))
            self.nlist.append(b)

    def _slider(self, glyph, name, cb):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(4))
        lab = Gtk.Label(label=name, xalign=0)
        lab.add_css_class("cc-sub")
        row = Gtk.Box(spacing=px(10))
        g = Glyph(glyph, px(18))
        row.append(g)
        sc = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
        sc.add_css_class("cc")
        sc.set_hexpand(True)
        sc.set_draw_value(False)
        sc.connect("value-changed", cb)
        row.append(sc)
        box.append(lab)
        box.append(row)
        return box, sc, g

    # ------------------------------------------------------------------ state
    def refresh(self):
        def work():
            wifi = run(["nmcli", "radio", "wifi"])[1] if sysinfo.has_wifi_hw() or config.TEST else None
            ssid = ""
            if wifi == "enabled":
                code, out = run(["nmcli", "-t", "-f", "NAME,TYPE", "connection", "show", "--active"])
                for ln in out.splitlines():
                    n, _, t = ln.rpartition(":")
                    if t in ("802-11-wireless", "wifi"):
                        ssid = n
                        break
            bt = None
            if sysinfo.has_bluetooth_hw():
                code, out = run(["rfkill", "list", "bluetooth"])
                bt = "blocked" not in out.lower().replace("soft blocked: no", "").replace("hard blocked: no", "") if code == 0 else None
            vol = sysinfo.volume()
            bl = backlight()
            br = None
            if bl:
                try:
                    br = int(open(bl[0] + "/brightness").read()) * 100 // bl[1]
                except (OSError, ValueError):
                    br = None
            GLib.idle_add(self._apply, wifi, ssid, bt, vol, br)
        threading.Thread(target=work, daemon=True).start()

    def _apply(self, wifi, ssid, bt, vol, br):
        self._busy = True
        if config.TEST:
            wifi, ssid, bt, vol, br = "enabled", "AVYX-Home", True, (0.62, False), 70
        if wifi is None:
            self.t_wifi.set_state(False, "No Wi-Fi adapter")
        elif wifi == "enabled":
            self.t_wifi.set_state(True, ssid or "On, not connected")
        else:
            self.t_wifi.set_state(False, "Off")
        if bt is None:
            self.t_bt.set_state(False, "No Bluetooth adapter")
        else:
            self.t_bt.set_state(bt, "On" if bt else "Off")
        self.t_widgets.set_state(bool(config.settings.get("widgets", True)), "Shown" if config.settings.get("widgets", True) else "Hidden")
        self.t_shot.set_state(False, "Super + Space")
        if vol:
            self.vol[1].set_value(0 if vol[1] else vol[0] * 100)
        else:
            self.vol[0].set_sensitive(False)
        if br is None:
            self.bri[0].set_sensitive(False)
            self.bri[1].set_value(0)
        else:
            self.bri[0].set_sensitive(True)
            self.bri[1].set_value(br)
        self._busy = False
        return False

    # ------------------------------------------------------------------ actions
    def toggle_wifi(self):
        want = "off" if "On" in self.t_wifi.sub.get_label() or "connected" in self.t_wifi.sub.get_label() or self.t_wifi.has_css_class("on") else "on"
        threading.Thread(target=lambda: (run(["nmcli", "radio", "wifi", want]), GLib.idle_add(self.refresh)), daemon=True).start()

    def toggle_bt(self):
        want = "block" if self.t_bt.has_css_class("on") else "unblock"
        threading.Thread(target=lambda: (run(["rfkill", want, "bluetooth"]), GLib.timeout_add(600, lambda: (self.refresh(), False)[1])),
                         daemon=True).start()

    def toggle_widgets(self):
        self.shell.invoke("widgets")
        on = self.shell.desktop.wcol.get_visible()
        self.t_widgets.set_state(on, "Shown" if on else "Hidden")

    def _vol_changed(self, sc):
        if self._busy:
            return
        v = sc.get_value() / 100.0
        threading.Thread(target=lambda: sysinfo.set_volume(v), daemon=True).start()

    def _bri_changed(self, sc):
        if self._busy:
            return
        bl = backlight()
        if not bl:
            return
        val = max(bl[1] // 20, int(sc.get_value() * bl[1] / 100))

        def write():
            try:
                with open(bl[0] + "/brightness", "w") as f:
                    f.write(str(val))
            except OSError:
                GLib.idle_add(lambda: (self.shell.toast("Brightness can't be changed on this display"), False)[1])
        threading.Thread(target=write, daemon=True).start()

    # ------------------------------------------------------------------ behaviour
    def _active_changed(self, win, _p):
        if win.is_active():
            self.was_active = True
        elif self.was_active and self.armed:
            self.hide()

    def visible(self):
        return self.win.get_visible()

    def show(self):
        self.was_active = False
        self.armed = False
        self.refresh()
        self.win.present()
        GLib.timeout_add(600, self._arm)

    def _arm(self):
        self.armed = True
        return False

    def hide(self):
        self.win.set_visible(False)
        self.armed = False

    def toggle(self):
        self.hide() if self.visible() else self.show()
