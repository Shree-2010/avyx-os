"""The individual top-bar panels. Every one talks to the real service behind its icon (see avyx/services)."""
import time

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk  # noqa: E402

from .. import apps, config  # noqa: E402
from ..gfx import Glyph  # noqa: E402
from ..services import audio, bg, bluetooth, network, power  # noqa: E402
from .popover import (Debounce, Panel, clear, header, icon_button, label, link_button, mini_button, row, section,  # noqa: E402
                      separator, slider)

px = config.px


def _err(lab, text, bad=True):
    lab.set_label(text)
    (lab.add_css_class if bad else lab.remove_css_class)("err")


# ------------------------------------------------------------------------------------------------ Wi-Fi
class WifiPanel(Panel):
    name = "wifi"
    width = 350

    def build(self, box):
        self._upd = False
        self._busy_refresh = False
        self.pw_for = None
        self.busy = None
        self.sw = Gtk.Switch()
        self.sw.connect("notify::active", self._toggled)
        box.append(header("Wi-Fi", self.sw))
        self.status = label("", "pop-status", wrap=True)
        box.append(self.status)
        self.eth = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        box.append(self.eth)
        self.scroll = Gtk.ScrolledWindow()
        self.scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self.scroll.set_max_content_height(px(300))
        self.scroll.set_propagate_natural_height(True)
        self.list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(2))
        self.scroll.set_child(self.list)
        box.append(self.scroll)
        box.append(separator())
        box.append(link_button("Wi-Fi Settings…", lambda: (self.hide(), self.shell.invoke("settings:network"))))

    def on_show(self):
        self.pw_for = None
        self.refresh(False)
        GLib.timeout_add(250, lambda: (self.refresh(True), False)[1])
        self.every(15, lambda: self.refresh(True))

    def refresh(self, rescan):
        if self._busy_refresh:
            return
        self._busy_refresh = True

        def work():
            st = network.status()
            nets = network.scan(rescan) if st.get("wifi_on") else []
            return st, nets
        bg(work, self._apply)

    def _apply(self, res):
        self._busy_refresh = False
        if res is None:
            _err(self.status, "NetworkManager is not responding.")
            return
        st, nets = res
        self._upd = True
        self.sw.set_active(bool(st["wifi_on"]))
        self._upd = False
        self.sw.set_sensitive(bool(st["wifi_hw"]))
        clear(self.eth)
        if st.get("ethernet"):
            self.eth.append(row(Glyph("ethernet", px(18)), "Ethernet", "Connected · " + st["ethernet"]))
        if not st["nmcli"]:
            _err(self.status, "NetworkManager is not installed on this system.")
        elif not st["wifi_hw"]:
            _err(self.status, "No Wi-Fi adapter found.", bad=False)
        elif not st["wifi_on"]:
            _err(self.status, "Wi-Fi is off.", bad=False)
        elif self.busy:
            _err(self.status, "Connecting to %s…" % self.busy, bad=False)
        elif st["ssid"]:
            _err(self.status, "Connected to %s" % st["ssid"], bad=False)
        else:
            _err(self.status, "Not connected · %d network%s in range" % (len(nets), "" if len(nets) == 1 else "s"), bad=False)
        if self.pw_for is None:                      # do not rebuild the list under a password prompt
            self._fill(nets)

    def _fill(self, nets):
        clear(self.list)
        for n in nets[:30]:
            sub = "Connected" if n["active"] else ("Saved" if n["known"] else ("Secured" if n["secure"] else "Open"))
            if n["secure"] and not n["active"] and not n["known"]:
                sub = "Secured"
            trailing = []
            if n["active"]:
                trailing.append(mini_button("Disconnect", self._disconnect))
            icon = Glyph("wifi", px(18), n["signal"] / 100.0)
            if n["active"]:
                icon.add_css_class("accent-glyph")
            self.list.append(row(icon, n["ssid"], "%s · %d%%" % (sub, n["signal"]), None if n["active"] else (lambda n=n: self._join(n)),
                                 trailing, selected=n["active"]))

    def _toggled(self, sw, _p):
        if self._upd:
            return
        on = sw.get_active()
        bg(network.set_radio, lambda ok: GLib.timeout_add(1800, lambda: (self.refresh(True), False)[1]), on)

    def _disconnect(self):
        _err(self.status, "Disconnecting…", bad=False)
        bg(network.disconnect, lambda ok: self.refresh(False))

    def _join(self, n):
        if n["secure"] and not n["known"]:
            self._ask_password(n)
        else:
            self._do_join(n["ssid"], None, n["known"])

    def _ask_password(self, n):
        self.pw_for = n["ssid"]
        clear(self.list)
        self.list.append(row(Glyph("wifi", px(18), n["signal"] / 100.0), n["ssid"], "Enter the network password"))
        r = Gtk.Box(spacing=px(6))
        e = Gtk.Entry()
        e.set_visibility(False)
        e.set_placeholder_text("Password")
        e.set_hexpand(True)
        e.add_css_class("pop-entry")
        r.append(e)
        go = lambda *_: self._submit_pw(n["ssid"], e.get_text())  # noqa: E731
        e.connect("activate", go)
        r.append(mini_button("Join", go, "primary"))
        r.append(mini_button("Cancel", self._cancel_pw))
        self.list.append(r)
        e.grab_focus()

    def _cancel_pw(self):
        self.pw_for = None
        self.refresh(False)

    def _submit_pw(self, ssid, pw):
        if not pw:
            return
        self.pw_for = None
        self._do_join(ssid, pw, False)

    def _do_join(self, ssid, pw, known):
        self.busy = ssid
        _err(self.status, "Connecting to %s…" % ssid, bad=False)

        def done(res):
            self.busy = None
            ok, msg = res if res else (False, "")
            if not ok:
                _err(self.status, "Could not join %s%s" % (ssid, (": " + msg) if msg else "."))
            self.refresh(False)
        bg(network.connect, done, ssid, pw, known)


# ------------------------------------------------------------------------------------------------ Bluetooth
class BluetoothPanel(Panel):
    name = "bluetooth"
    width = 350

    def build(self, box):
        self._upd = False
        self._busy_refresh = False
        self.busy = None
        self.sw = Gtk.Switch()
        self.sw.connect("notify::active", self._toggled)
        box.append(header("Bluetooth", self.sw))
        self.status = label("", "pop-status", wrap=True)
        box.append(self.status)
        self.scroll = Gtk.ScrolledWindow()
        self.scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self.scroll.set_max_content_height(px(320))
        self.scroll.set_propagate_natural_height(True)
        self.list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(2))
        self.scroll.set_child(self.list)
        box.append(self.scroll)
        box.append(separator())
        box.append(link_button("Bluetooth Settings…", lambda: (self.hide(), self.shell.invoke("settings:bluetooth"))))

    def on_show(self):
        self.refresh()
        bg(self._scan_start, lambda _r: None)
        self.every(3, self.refresh)

    def on_hide(self):
        bg(bluetooth.stop_discovery)

    @staticmethod
    def _scan_start():
        if bluetooth.available():
            bluetooth.start_discovery()

    def refresh(self):
        if self._busy_refresh:
            return
        self._busy_refresh = True

        def work():
            if not bluetooth.available():
                return None
            return bluetooth.powered(), bluetooth.devices()
        bg(work, self._apply)

    def _apply(self, res):
        self._busy_refresh = False
        if not getattr(self, "_agent_done", False) and res is not None:
            self._agent_done = True
            GLib.idle_add(lambda: (bluetooth.register_agent(), False)[1])
        self._upd = True
        self.sw.set_active(bool(res and res[0]))
        self._upd = False
        self.sw.set_sensitive(res is not None)
        clear(self.list)
        if res is None:
            _err(self.status, "No Bluetooth adapter found.", bad=False)
            return
        on, devs = res
        if not on:
            _err(self.status, "Bluetooth is off.", bad=False)
            return
        mine = [d for d in devs if d["paired"]]
        nearby = [d for d in devs if not d["paired"]]
        connected = [d for d in devs if d["connected"]]
        _err(self.status, ("Connected to %s" % connected[0]["name"]) if connected else "Not connected · searching for devices…", bad=False)
        if mine:
            self.list.append(section("My devices"))
            for d in mine:
                self.list.append(self._dev_row(d))
        if nearby:
            self.list.append(section("Nearby devices"))
            for d in nearby[:12]:
                self.list.append(self._dev_row(d))

    def _dev_row(self, d):
        busy = self.busy == d["path"]
        sub = "Connecting…" if busy else ("Connected" if d["connected"] else ("Paired" if d["paired"] else "Tap to pair"))
        icon = Glyph("bluetooth", px(17))
        if d["connected"]:
            icon.add_css_class("accent-glyph")
        trailing = [mini_button("Disconnect" if d["connected"] else ("Connect" if d["paired"] else "Pair"),
                                (lambda d=d: self._toggle_dev(d)))]
        if d["paired"]:
            trailing.append(icon_button("cross", "Forget this device", lambda d=d: self._forget(d), 13))
        return row(icon, d["name"], sub, lambda d=d: self._toggle_dev(d), trailing, selected=d["connected"])

    def _toggled(self, sw, _p):
        if self._upd:
            return
        bg(bluetooth.set_powered, lambda ok: GLib.timeout_add(900, lambda: (self.refresh(), False)[1]), sw.get_active())

    def _toggle_dev(self, d):
        self.busy = d["path"]
        self.refresh()

        def done(res):
            self.busy = None
            ok, msg = res if res else (False, "")
            if not ok:
                _err(self.status, "Could not %s %s%s" % ("disconnect" if d["connected"] else "connect to", d["name"], (": " + msg) if msg else "."))
            self.refresh()
        bg(bluetooth.disconnect if d["connected"] else bluetooth.connect, done, d["path"])

    def _forget(self, d):
        bg(bluetooth.remove, lambda ok: self.refresh(), d["path"])


# ------------------------------------------------------------------------------------------------ Volume
class VolumePanel(Panel):
    name = "volume"
    width = 350

    def build(self, box):
        self._upd = False
        self.shown = None
        head = Gtk.Box(spacing=px(10))
        t = label("Sound", "pop-title")
        t.set_hexpand(True)
        head.append(t)
        self.mute_btn = icon_button("volume", "Mute or unmute", self._toggle_mute, 18)
        head.append(self.mute_btn)
        box.append(head)
        self.status = label("", "pop-sub", wrap=True)
        box.append(self.status)
        self.out_row, self.out_scale, self.out_glyph = slider("volume", self._out_changed)
        box.append(self.out_row)
        self.out_deb = Debounce(self._apply_out)
        box.append(section("Output"))
        self.outs = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(2))
        box.append(self.outs)
        self.in_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(8))
        self.in_box.append(section("Input"))
        self.in_row, self.in_scale, _g = slider("mic", self._in_changed)
        self.in_deb = Debounce(self._apply_in)
        self.in_box.append(self.in_row)
        self.ins = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(2))
        self.in_box.append(self.ins)
        box.append(self.in_box)
        box.append(separator())
        box.append(link_button("Sound Settings…", lambda: (self.hide(), self.shell.invoke("settings:sound"))))

    def on_show(self):
        self.refresh()
        self.every(4, self.refresh)

    def refresh(self):
        bg(audio.status, self._apply)

    def _apply(self, st):
        if st is None:
            return
        self._upd = True
        sinks, sources = st["sinks"], st["sources"]
        default = next((s for s in sinks if s["default"]), sinks[0] if sinks else None)
        if not audio.available():
            _err(self.status, "The audio server (WirePlumber) isn't installed.")
        elif default is None:
            _err(self.status, "No audio output device found.", bad=False)
        else:
            _err(self.status, default["name"], bad=False)
        self.out_row.set_sensitive(default is not None)
        self.mute_btn.set_sensitive(default is not None)
        if default is not None:
            muted = default["muted"]
            self.out_scale.set_value(0 if muted else (default["volume"] or 0) * 100)
            self.mute_btn.get_child().set_glyph("volume-mute" if muted else "volume")
            self.out_glyph.set_glyph("volume-mute" if muted else "volume")
        clear(self.outs)
        for s in sinks:
            self.outs.append(row(Glyph("check" if s["default"] else "volume", px(16)), s["name"], None,
                                 None if s["default"] else (lambda s=s: self._pick(s["id"])), selected=s["default"]))
        clear(self.ins)
        self.in_box.set_visible(bool(sources))
        src = next((s for s in sources if s["default"]), sources[0] if sources else None)
        if src is not None:
            self.in_scale.set_value(0 if src["muted"] else (src["volume"] or 0) * 100)
        if len(sources) > 1:
            for s in sources:
                self.ins.append(row(Glyph("check" if s["default"] else "mic", px(16)), s["name"], None,
                                    None if s["default"] else (lambda s=s: self._pick(s["id"])), selected=s["default"]))
        self._upd = False
        top = getattr(self.shell, "topbar", None)
        if top is not None:
            top.refresh_status()

    def _pick(self, node_id):
        bg(audio.set_default, lambda ok: self.refresh(), node_id)

    def _toggle_mute(self):
        bg(audio.toggle_mute, lambda ok: self.refresh())

    def _out_changed(self, sc):
        if not self._upd:
            self.out_deb(sc.get_value())

    def _apply_out(self, v):
        def work():
            audio.set_mute(False)
            audio.set_volume(v / 100.0)
        bg(work, lambda _r: self.shell.topbar.refresh_status())

    def _in_changed(self, sc):
        if not self._upd:
            self.in_deb(sc.get_value())

    def _apply_in(self, v):
        def work():
            audio.set_mute(False, audio.SOURCE)
            audio.set_volume(v / 100.0, audio.SOURCE)
        bg(work)


# ------------------------------------------------------------------------------------------------ Battery & power mode
class BatteryPanel(Panel):
    name = "battery"
    width = 340

    def build(self, box):
        self.pct = label("--", "pop-big")
        self.state = label("", "pop-status")
        top = Gtk.Box(spacing=px(12))
        col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        col.append(self.pct)
        col.append(self.state)
        top.append(col)
        box.append(top)
        self.bar = Gtk.ProgressBar()
        self.bar.add_css_class("mon")
        self.bar.add_css_class("cpu")
        box.append(self.bar)
        box.append(section("Power mode"))
        self.modes = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(2))
        box.append(self.modes)
        self.note = label("", "pop-sub", wrap=True)
        box.append(self.note)
        box.append(separator())
        box.append(link_button("Battery Settings…", lambda: (self.hide(), self.shell.invoke("settings:power"))))

    def on_show(self):
        self.refresh()
        self.every(10, self.refresh)

    def refresh(self):
        bg(lambda: (power.battery(), power.current_mode(), power.modes_supported()), self._apply)

    def _apply(self, res):
        if res is None:
            return
        b, mode, supported = res
        if b is None:
            self.pct.set_label("No battery")
            self.pct.remove_css_class("pop-big")
            self.pct.add_css_class("pop-title")
            self.state.set_label("This computer runs on mains power.")
            self.bar.set_visible(False)
        else:
            self.bar.set_visible(True)
            self.pct.remove_css_class("pop-title")
            self.pct.add_css_class("pop-big")
            self.pct.set_label("%d%%" % b["percent"])
            t = power.human_time(b["seconds"])
            txt = {"charging": "Charging" + (" · %s until full" % t if t else ""), "discharging": "On battery" + (" · %s remaining" % t if t else ""),
                   "full": "Fully charged", "empty": "Empty", "unknown": "Plugged in"}[b["state"]]
            self.state.set_label(txt)
            self.bar.set_fraction(b["percent"] / 100.0)
        clear(self.modes)
        if not supported:
            self.note.set_label("Power modes need CPU frequency control, which this computer (or virtual machine) does not offer.")
            self.note.set_visible(True)
            return
        self.note.set_visible(False)
        for mid, name, desc in power.MODES:
            self.modes.append(row(Glyph("check" if mid == mode else "battery", px(16)), name, desc,
                                  None if mid == mode else (lambda m=mid: self._set_mode(m)), selected=mid == mode))

    def _set_mode(self, m):
        def done(res):
            ok, msg = res if res else (False, "")
            if not ok:
                self.note.set_label("Could not change the power mode: %s" % (msg or "permission denied"))
                self.note.set_visible(True)
            self.refresh()
        bg(power.set_mode, done, m)


# ------------------------------------------------------------------------------------------------ Date & time
class ClockPanel(Panel):
    name = "clock"
    width = 330

    def build(self, box):
        self.time = label("", "pop-big")
        self.date = label("", "pop-status")
        box.append(self.time)
        box.append(self.date)
        self.cal = Gtk.Calendar()
        self.cal.add_css_class("pop-cal")
        box.append(self.cal)
        box.append(separator())
        box.append(link_button("Date & Time Settings…", lambda: (self.hide(), self.shell.invoke("settings:datetime"))))

    def _tick(self):
        if config.settings.get("clock24"):
            self.time.set_label(time.strftime("%H:%M:%S"))
        else:
            self.time.set_label(time.strftime("%-I:%M:%S %p"))
        self.date.set_label(time.strftime("%A, %B %-d, %Y"))

    def on_show(self):
        self.cal.select_day(GLib.DateTime.new_now_local())
        self._tick()
        self.every(1, self._tick)


# ------------------------------------------------------------------------------------------------ Notifications
def ago(ts):
    d = max(0, int(time.time() - ts))
    if d < 60:
        return "now"
    if d < 3600:
        return "%d min ago" % (d // 60)
    if d < 86400:
        return "%d h ago" % (d // 3600)
    return time.strftime("%b %-d", time.localtime(ts))


class NotificationsPanel(Panel):
    name = "notifications"
    width = 380

    def build(self, box):
        self.sw = Gtk.Switch()
        self._upd = False
        self.sw.connect("notify::active", self._dnd)
        head = Gtk.Box(spacing=px(10))
        t = label("Notifications", "pop-title")
        t.set_hexpand(True)
        head.append(t)
        box.append(head)
        bar = Gtk.Box(spacing=px(8))
        bar.append(label("Do Not Disturb", "pop-status"))
        bar.get_first_child().set_hexpand(True)
        self.sw.set_valign(Gtk.Align.CENTER)
        bar.append(self.sw)
        self.clear_btn = mini_button("Clear All", lambda: self.shell.notifications.clear())
        bar.append(self.clear_btn)
        box.append(bar)
        self.scroll = Gtk.ScrolledWindow()
        self.scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self.scroll.set_max_content_height(px(360))
        self.scroll.set_propagate_natural_height(True)
        self.list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(4))
        self.scroll.set_child(self.list)
        box.append(self.scroll)
        box.append(separator())
        box.append(link_button("Notification Settings…", lambda: (self.hide(), self.shell.invoke("settings:notifications"))))
        self.shell.notifications.listeners.append(self._changed)

    def on_show(self):
        self._changed()
        self.every(30, self._changed)

    def _changed(self):
        n = self.shell.notifications
        self._upd = True
        self.sw.set_active(n.dnd)
        self._upd = False
        if not self.visible:
            return
        clear(self.list)
        notes = n.history
        self.clear_btn.set_sensitive(bool(notes))
        if not notes:
            e = label("No notifications", "pop-sub", xalign=0.5)
            e.set_margin_top(px(18))
            e.set_margin_bottom(px(18))
            self.list.append(e)
        from .notifications import icon_widget_for, plain
        for note in notes:
            card = Gtk.Box(spacing=px(10))
            card.add_css_class("note-card")
            card.append(icon_widget_for(note.icon, note.app, px(30)))
            col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, hexpand=True, valign=Gtk.Align.CENTER)
            col.append(label("%s · %s" % (note.app or "Notification", ago(note.time)), "notif-app", ellipsize=True))
            col.append(label(plain(note.summary), "notif-title", ellipsize=True))
            if note.body:
                col.append(label(plain(note.body), "notif-body", ellipsize=True))
            card.append(col)
            x = icon_button("cross", "Dismiss", lambda i=note.id: n.close(i, 2), 12)
            x.set_valign(Gtk.Align.CENTER)
            card.append(x)
            self.list.append(card)

    def _dnd(self, sw, _p):
        if not self._upd:
            self.shell.notifications.set_dnd(sw.get_active())
            top = getattr(self.shell, "topbar", None)
            if top is not None:
                top.refresh_notes()


# ------------------------------------------------------------------------------------------------ Power / session
class PowerPanel(Panel):
    name = "power"
    width = 270

    def build(self, box):
        box.append(label("Session", "pop-title"))
        self.confirm = None
        self._src = None
        self.items = [("lock", "Lock Screen", "lock", False), ("logout", "Log Out…", "logout", True),
                      ("power", "Restart…", "reboot", True), ("power", "Shut Down…", "poweroff", True)]
        if self._can_suspend():
            self.items.insert(1, ("moon", "Sleep", "cmd:systemctl suspend", False))
        self.holder = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(2))
        box.append(self.holder)
        self._build_rows()

    @staticmethod
    def _can_suspend():
        try:
            return "mem" in open("/sys/power/state").read().split()
        except OSError:
            return False

    def _build_rows(self):
        clear(self.holder)
        for glyph, text, cmd, ask in self.items:
            armed = self.confirm == cmd
            self.holder.append(row(Glyph(glyph, px(17)), text.rstrip("…"),
                                   "Click again to confirm" if armed else None, (lambda c=cmd, a=ask: self._go(c, a)), selected=armed))

    def _go(self, cmd, ask):
        if ask and self.confirm != cmd:
            self.confirm = cmd
            self._build_rows()
            if self._src:
                GLib.source_remove(self._src)
            self._src = GLib.timeout_add_seconds(4, self._reset)
            return
        self.hide()
        GLib.timeout_add(200, lambda: (self.shell.invoke(cmd), False)[1])

    def _reset(self):
        self._src = None
        self.confirm = None
        self._build_rows()
        return False

    def on_hide(self):
        self.confirm = None
        self._build_rows()


# ------------------------------------------------------------------------------------------------ Brightness
class BrightnessPanel(Panel):
    name = "brightness"
    width = 320

    def build(self, box):
        self._upd = False
        box.append(label("Display", "pop-title"))
        self.row, self.scale, _g = slider("sun", self._changed)
        box.append(self.row)
        self.deb = Debounce(lambda v: bg(power.set_brightness, None, v))
        self.note = label("", "pop-sub", wrap=True)
        box.append(self.note)
        box.append(separator())
        box.append(link_button("Display Settings…", lambda: (self.hide(), self.shell.invoke("settings:display"))))

    def on_show(self):
        def got(v):
            self._upd = True
            if v is None:
                self.row.set_sensitive(False)
                self.note.set_label("This display has no backlight control.")
            else:
                self.row.set_sensitive(True)
                self.note.set_label("")
                self.scale.set_value(v)
            self._upd = False
        bg(power.brightness, got)

    def _changed(self, sc):
        if not self._upd:
            self.deb(sc.get_value())
