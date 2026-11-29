"""Desktop notifications: implements org.freedesktop.Notifications, shows glass pop-ups at the top right and keeps a history."""
import os
import time

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gio, GLib, Gtk  # noqa: E402

from .. import apps, config, glass  # noqa: E402
from .util import LAYER, RIGHT, TOP, layer_window, set_origin  # noqa: E402

px = config.px

NAME = "org.freedesktop.Notifications"
PATH = "/org/freedesktop/Notifications"
XML = """
<node>
  <interface name="org.freedesktop.Notifications">
    <method name="GetCapabilities"><arg direction="out" name="capabilities" type="as"/></method>
    <method name="Notify">
      <arg direction="in" name="app_name" type="s"/><arg direction="in" name="replaces_id" type="u"/>
      <arg direction="in" name="app_icon" type="s"/><arg direction="in" name="summary" type="s"/>
      <arg direction="in" name="body" type="s"/><arg direction="in" name="actions" type="as"/>
      <arg direction="in" name="hints" type="a{sv}"/><arg direction="in" name="expire_timeout" type="i"/>
      <arg direction="out" name="id" type="u"/>
    </method>
    <method name="CloseNotification"><arg direction="in" name="id" type="u"/></method>
    <method name="GetServerInformation">
      <arg direction="out" name="name" type="s"/><arg direction="out" name="vendor" type="s"/>
      <arg direction="out" name="version" type="s"/><arg direction="out" name="spec_version" type="s"/>
    </method>
    <signal name="NotificationClosed"><arg name="id" type="u"/><arg name="reason" type="u"/></signal>
    <signal name="ActionInvoked"><arg name="id" type="u"/><arg name="action_key" type="s"/></signal>
  </interface>
</node>
"""
SLOTS = 3
CARD_W, CARD_H, GAP = 360, 88, 10
HISTORY_MAX = 30


class Note:
    def __init__(self, nid, app, icon, summary, body, actions, urgency, timeout):
        self.id, self.app, self.icon, self.summary, self.body = nid, app, icon, summary, body
        self.actions, self.urgency, self.timeout = actions, urgency, timeout
        self.time = time.time()


def plain(text):
    """Notification bodies may carry a little markup; show it as plain text."""
    out, skip = [], False
    for ch in text:
        if ch == "<":
            skip = True
        elif ch == ">" and skip:
            skip = False
        elif not skip:
            out.append(ch)
    return "".join(out).replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", '"')


def icon_widget_for(icon, app, size):
    """Icon from the notification: an AVYX icon, a theme icon name, an image file path; else the app's icon or a bell."""
    if icon and os.path.isabs(icon) and os.path.exists(icon):
        pic = Gtk.Picture.new_for_filename(icon)
        pic.set_size_request(size, size)
        pic.set_content_fit(Gtk.ContentFit.CONTAIN)
        return pic
    for name in (icon, (app or "").lower().replace(" ", "-")):
        if name and os.path.exists(config.icon_path(name)):
            return apps.icon_widget(name, size)
    if icon:
        img = Gtk.Image.new_from_icon_name(icon)
        img.set_pixel_size(size)
        return img
    return apps.icon_widget("avyx-mark", size)


class Popup:
    """One slot of the pop-up stack. Fixed size so the glass background can be pre-cropped."""

    def __init__(self, shell, index):
        self.shell, self.index, self.note, self.src = shell, index, None, None
        top = px(40) + index * px(CARD_H + GAP)
        right = px(12)
        self.win = layer_window(shell.app, "avyx-notify-%d" % index, LAYER.OVERLAY, anchors=(TOP, RIGHT),
                                margins={TOP: top, RIGHT: right}, exclusive=-1)
        set_origin(self.win, config.Screen.w - px(CARD_W) - right, top)
        self.holder = Gtk.Box()
        self.holder.set_size_request(px(CARD_W), px(CARD_H))
        self.win.set_child(glass.glass_box(self.holder, radius=px(18), tint=(0.075, 0.06, 0.11, 0.70)))
        click = Gtk.GestureClick()
        click.set_button(0)
        click.connect("pressed", self._clicked)
        self.win.get_child().add_controller(click)

    def show(self, note):
        self.note = note
        row = Gtk.Box(spacing=px(12))
        for m in ("start", "end", "top", "bottom"):
            getattr(row, "set_margin_" + m)(px(14))
        row.append(icon_widget_for(note.icon, note.app, px(40)))
        col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(2), hexpand=True, valign=Gtk.Align.CENTER)
        head = Gtk.Box(spacing=px(6))
        app = Gtk.Label(label=note.app or "Notification", xalign=0, hexpand=True)
        app.add_css_class("notif-app")
        app.set_ellipsize(3)
        head.append(app)
        col.append(head)
        title = Gtk.Label(label=plain(note.summary), xalign=0)
        title.add_css_class("notif-title")
        title.set_ellipsize(3)
        col.append(title)
        if note.body:
            body = Gtk.Label(label=plain(note.body), xalign=0, wrap=True, lines=2)
            body.add_css_class("notif-body")
            body.set_ellipsize(3)
            body.set_max_width_chars(40)
            col.append(body)
        row.append(col)
        child = self.holder.get_first_child()
        if child is not None:
            self.holder.remove(child)
        self.holder.append(row)
        self.win.present()
        if self.src:
            GLib.source_remove(self.src)
            self.src = None
        timeout = note.timeout
        if note.urgency >= 2 and timeout < 0:
            timeout = 0                                    # critical: stays until clicked
        if timeout < 0:
            timeout = 6000
        if timeout > 0:
            self.src = GLib.timeout_add(timeout, self._expired)

    def _expired(self):
        self.src = None
        self.shell.notifications.close(self.note.id, 1)
        return False

    def _clicked(self, gesture, n, x, y):
        if self.note is None:
            return
        button = gesture.get_current_button()
        nid = self.note.id
        if button == 1 and "default" in self.note.actions:
            self.shell.notifications.invoke(nid, "default")
        self.shell.notifications.close(nid, 2)

    def hide(self):
        self.win.set_visible(False)
        self.note = None
        if self.src:
            GLib.source_remove(self.src)
            self.src = None


class Notifications:
    def __init__(self, shell):
        self.shell = shell
        self.conn = None
        self.next_id = 1
        self.shown = []          # Note objects currently in a pop-up slot (index == slot)
        self.history = []
        self.dnd = bool(config.settings.get("dnd", False))
        self.listeners = []
        self.slots = [Popup(shell, i) for i in range(SLOTS)]
        self.queue = []
        self.info = Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0]
        self.owner = Gio.bus_own_name(Gio.BusType.SESSION, NAME, Gio.BusNameOwnerFlags.REPLACE | Gio.BusNameOwnerFlags.ALLOW_REPLACEMENT,
                                      self._acquired, None, self._lost)

    # ------------------------------------------------------------------ D-Bus
    def _acquired(self, conn, name):
        self.conn = conn
        conn.register_object(PATH, self.info, self._call, None, None)

    def _lost(self, conn, name):
        print("notifications: could not own", NAME, "(another notification daemon is running?)")

    def _call(self, conn, sender, path, iface, method, params, inv):
        if method == "GetCapabilities":
            inv.return_value(GLib.Variant("(as)", (["body", "actions", "icon-static", "persistence"],)))
        elif method == "GetServerInformation":
            inv.return_value(GLib.Variant("(ssss)", ("AVYX Shell", "AVYX", "1.0", "1.2")))
        elif method == "CloseNotification":
            self.close(params.unpack()[0], 3)
            inv.return_value(None)
        elif method == "Notify":
            app, rid, icon, summary, body, actions, hints, timeout = params.unpack()
            urgency = int(hints.get("urgency", 1)) if isinstance(hints, dict) else 1
            inv.return_value(GLib.Variant("(u)", (self.post(app, icon, summary, body, actions[::2], urgency, timeout, rid),)))
        else:
            inv.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", "No such method " + method)

    def _emit(self, signal, fmt, args):
        if self.conn is not None:
            self.conn.emit_signal(None, PATH, NAME, signal, GLib.Variant(fmt, args))

    # ------------------------------------------------------------------ logic
    def post(self, app, icon, summary, body, actions=(), urgency=1, timeout=-1, replaces=0):
        nid = replaces if replaces and any(n.id == replaces for n in self.history + self.shown) else self.next_id
        if nid == self.next_id:
            self.next_id += 1
        note = Note(nid, app, icon, summary, body, list(actions), urgency, timeout)
        self.history = [n for n in self.history if n.id != nid]
        self.history.insert(0, note)
        del self.history[HISTORY_MAX:]
        locked = getattr(getattr(self.shell, "lock", None), "locked", False)
        if (self.dnd or locked) and urgency < 2:      # no pop-ups over the lock screen or in Do Not Disturb, still in the history
            self._changed()
            return nid
        for i, n in enumerate(self.shown):
            if n.id == nid:
                self.shown[i] = note
                self.slots[i].show(note)
                self._changed()
                return nid
        self.queue.append(note)
        self._pump()
        self._changed()
        return nid

    def _pump(self):
        while self.queue and len(self.shown) < SLOTS:
            note = self.queue.pop(0)
            self.shown.append(note)
            self.slots[len(self.shown) - 1].show(note)

    def close(self, nid, reason=3):
        """reason: 1 expired, 2 dismissed by the user, 3 closed by an application call."""
        self.queue = [n for n in self.queue if n.id != nid]
        idx = next((i for i, n in enumerate(self.shown) if n.id == nid), None)
        if idx is not None:
            self.shown.pop(idx)
            for i, s in enumerate(self.slots):          # slide the remaining cards up
                if i < len(self.shown):
                    s.show(self.shown[i])
                else:
                    s.hide()
            self._pump()
        if reason != 1:
            self.history = [n for n in self.history if n.id != nid]
        self._emit("NotificationClosed", "(uu)", (nid, reason))
        self._changed()

    def invoke(self, nid, action):
        self._emit("ActionInvoked", "(us)", (nid, action))

    def clear(self):
        for n in list(self.shown):
            self.close(n.id, 2)
        self.history.clear()
        self._changed()

    def set_dnd(self, on):
        self.dnd = bool(on)
        config.settings.set("dnd", self.dnd)
        self._changed()

    def _changed(self):
        for cb in list(self.listeners):
            try:
                cb()
            except Exception as e:
                print("notifications listener:", e)
