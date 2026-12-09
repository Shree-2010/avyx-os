"""Global top menu bar: brand, application menu, status icons, clock."""
import threading
import time

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk  # noqa: E402

from .. import apps, config, sysinfo  # noqa: E402
from ..gfx import Glyph  # noqa: E402
from ..services import bg, power  # noqa: E402
from .util import KB, LAYER, LEFT, RIGHT, TOP, Menu, layer_window  # noqa: E402

px = config.px

MENUS = {
    "File": [("New Window", "files:new", "Ctrl+N"), ("New Folder", "files:newfolder", "Ctrl+Shift+N"), "-",
             ("Open Home Folder", "path:~", None), ("Open Terminal Here", "open:terminal", None), "-",
             ("Close Window", "window:close", "Ctrl+W")],
    "Edit": [("Undo", None, "Ctrl+Z"), ("Redo", None, "Ctrl+Shift+Z"), "-", ("Cut", None, "Ctrl+X"), ("Copy", None, "Ctrl+C"),
             ("Paste", None, "Ctrl+V"), ("Select All", None, "Ctrl+A")],
    "View": [("As Icons", "files:view-icons", None), ("As List", "files:view-list", None), "-",
             ("Show Hidden Files", "files:hidden", "Ctrl+H"), "-", ("Overview", "overview", "Super+Tab")],
    "Go": [("Home", "path:~", None), ("Desktop", "path:~/Desktop", None), ("Documents", "path:~/Documents", None),
           ("Downloads", "path:~/Downloads", None), ("Pictures", "path:~/Pictures", None), ("Music", "path:~/Music", None),
           ("Videos", "path:~/Videos", None), "-", ("Trash", "path:trash:///", None)],
    "Window": [("Minimize", "window:minimize", None), ("Maximize", "window:maximize", None), ("Close", "window:close", "Ctrl+W"),
               "-", ("Overview", "overview", "Super+Tab")],
    "Help": [("Search", "spotlight", "Super+Space"), ("Keyboard Shortcuts", "shortcuts", None), "-", ("About AVYX OS", "about", None)],
}


class TopBar:
    def __init__(self, shell):
        self.shell = shell
        self.win = layer_window(shell.app, "avyx-topbar", LAYER.TOP, anchors=(TOP, LEFT, RIGHT), exclusive="auto", keyboard=KB.NONE)
        # The layer window is not resizable, so GTK would size it to the natural width of its content and the status
        # icons would end up in the middle of the screen. Ask for the full width of the screen explicitly.
        self.win.set_default_size(config.Screen.w, px(30))
        bar = Gtk.CenterBox()
        bar.add_css_class("topbar")
        bar.set_size_request(config.Screen.w, px(30))
        self.win.set_child(bar)

        # ---- left: brand + menus
        left = Gtk.Box(valign=Gtk.Align.CENTER)
        left.set_margin_start(px(20))
        left.set_hexpand(False)
        left.set_halign(Gtk.Align.START)      # take exactly the natural width: no spare space for GTK to spread between the items
        # the AVYX wordmark (letters of the supplied logo, transparent background) instead of the icon + "AVYX OS" text
        bw, bh = px(56), px(8)         # about the cap height of the 13 px menu text
        tex = apps.texture("avyx-wordmark", bw)
        if tex is not None:
            brand = Gtk.Picture.new_for_paintable(tex)
            brand.set_can_shrink(True)
            brand.set_content_fit(Gtk.ContentFit.CONTAIN)
            brand.set_size_request(bw, bh)
            brand.set_halign(Gtk.Align.START)
            brand.set_hexpand(False)      # a Picture would otherwise take the free space of the row and push the menus away
            brand.set_vexpand(False)
        else:
            brand = Gtk.Label(label="AVYX")
            brand.add_css_class("brand-text")
        brand.set_valign(Gtk.Align.CENTER)
        brand.set_margin_end(px(12))   # + the menu button padding = the same gap as between the menu items
        left.append(brand)
        self.app_btn = self._menu_button("Desktop", None, app=True)
        left.append(self.app_btn)
        for name, items in MENUS.items():
            left.append(self._menu_button(name, items))
        bar.set_start_widget(left)

        # ---- right: status icons, each with its own panel (see popover.py / panels.py)
        right = Gtk.Box(valign=Gtk.Align.CENTER, spacing=px(2))
        right.set_margin_end(px(16))
        right.set_halign(Gtk.Align.END)
        self.buttons = {}
        self.net = Glyph("wifi", px(17))
        self.bt = Glyph("bluetooth", px(16))
        self.vol = Glyph("volume", px(17))
        self.bright = Glyph("sun", px(17))
        self.bat_glyph = Glyph("battery", px(21), 0.87)
        self.bat_label = Gtk.Label(label="")
        self.bat_label.set_margin_start(px(2))
        right.append(self._status_btn("wifi", self.net))
        right.append(self._status_btn("bluetooth", self.bt))
        right.append(self._status_btn("volume", self.vol))
        right.append(self._status_btn("brightness", self.bright))
        bat_box = Gtk.Box(spacing=px(4))
        bat_box.append(self.bat_glyph)
        bat_box.append(self.bat_label)
        right.append(self._status_btn("battery", bat_box))
        self.clock = Gtk.Label()
        self.clock.set_margin_start(px(8))
        self.clock.set_margin_end(px(8))
        right.append(self._status_btn("clock", self.clock))
        self.bell = Glyph("bell", px(16))
        self.bell_count = Gtk.Label(label="")
        self.bell_count.add_css_class("bell-count")
        bell_box = Gtk.Box(spacing=px(4))
        bell_box.append(self.bell)
        bell_box.append(self.bell_count)
        right.append(self._status_btn("notifications", bell_box))
        right.append(self._status_btn("power", Glyph("power", px(16))))
        self.buttons["brightness"].set_visible(False)       # shown only on machines with a backlight
        self.buttons["bluetooth"].set_visible(config.TEST)
        self.buttons["battery"].set_visible(config.TEST)
        bar.set_end_widget(right)

        self.win.connect("map", lambda *_: shell.on_bar_mapped())
        if config.TEST:
            GLib.timeout_add(2500, self._dump_layout, left, right, brand)
        self._last_clock = None
        self.tick()
        GLib.timeout_add(1000, self.tick)
        self.refresh_status()
        GLib.timeout_add_seconds(5, self.refresh_status)
        self.win.present()

    def _dump_layout(self, left, right, brand):
        """CI only: print where every top-bar item ended up (x, width), to check the alignment."""
        def rows(box, name):
            c = box.get_first_child()
            while c is not None:
                ok, bounds = c.compute_bounds(self.win.get_child())
                if ok:
                    label = c.get_child().get_label() if isinstance(c, Gtk.Button) and isinstance(c.get_child(), Gtk.Label) else type(c).__name__
                    print("topbar-layout %s x=%.0f w=%.0f y=%.0f h=%.0f %s" % (name, bounds.get_x(), bounds.get_width(),
                          bounds.get_y(), bounds.get_height(), label), flush=True)
                c = c.get_next_sibling()
        print("topbar-layout screen w=%d bar-allocated w=%d h=%d" % (config.Screen.w, self.win.get_width(), self.win.get_height()), flush=True)
        for nm, bx in (("left-box", left), ("right-box", right)):
            ok, b = bx.compute_bounds(self.win.get_child())
            if ok:
                print("topbar-layout %s x=%.0f w=%.0f" % (nm, b.get_x(), b.get_width()), flush=True)
        try:
            print("topbar-layout brand measure h(-1)=%s h(for=%d)=%s margin_end=%d spacing=%d expand=%s" % (
                brand.measure(Gtk.Orientation.HORIZONTAL, -1)[:2], px(8), brand.measure(Gtk.Orientation.HORIZONTAL, px(8))[:2],
                brand.get_margin_end(), left.get_spacing(), brand.get_hexpand()), flush=True)
            print("topbar-layout app_btn measure=%s margin_start=%d hexpand=%s" % (
                self.app_btn.measure(Gtk.Orientation.HORIZONTAL, -1)[:2], self.app_btn.get_margin_start(), self.app_btn.get_hexpand()), flush=True)
        except Exception as e:
            print("topbar-layout measure error", e, flush=True)
        rows(left, "left")
        rows(right, "right")
        return False

    # ------------------------------------------------------------------ building blocks
    def _menu_button(self, text, items, app=False):
        b = Gtk.Button()
        b.add_css_class("avx")
        b.add_css_class("menu")
        if app:
            b.add_css_class("app")
        b.set_child(Gtk.Label(label=text))
        if items:
            m = Menu(self.shell, b, items)
            b.connect("clicked", lambda *_: m.popup())
            m.pop.connect("notify::visible", lambda p, _x, bb=b: bb.add_css_class("open") if p.get_visible() else bb.remove_css_class("open"))
        else:
            b.connect("clicked", lambda *_: self.shell.invoke("spotlight"))
        return b

    def _status_btn(self, name, child):
        b = Gtk.Button()
        b.add_css_class("avx")
        b.add_css_class("status")
        b.set_child(child)
        b.connect("clicked", lambda *_: self.shell.panels.toggle(name, b))
        self.buttons[name] = b
        return b

    # ------------------------------------------------------------------ state
    def set_app_name(self, name):
        self.app_btn.get_child().set_label(name)

    def tick(self):
        t = time.strftime("%a, %b %-d   %-I:%M %p") if not config.settings.get("clock24") else time.strftime("%a, %b %-d   %H:%M")
        if t != self._last_clock:
            self._last_clock = t
            self.clock.set_label(t)
        return True

    def refresh_status(self):
        kind = sysinfo.network_kind()
        self.net.set_glyph({"wifi": "wifi", "ethernet": "ethernet"}.get(kind, "wifi-off"))
        self.buttons["bluetooth"].set_visible(sysinfo.has_bluetooth_hw() or config.TEST)

        def work():
            return power.battery(), power.brightness(), self._volume()
        bg(work, self._status_ready)
        self.refresh_notes()
        return True

    @staticmethod
    def _volume():
        from ..services import audio
        return audio.get_volume()

    def _status_ready(self, res):
        if res is None:
            return
        bat, bright, vol = res
        if bat is None:
            self.buttons["battery"].set_visible(config.TEST)
            if config.TEST:
                self.bat_label.set_label("")
        else:
            self.buttons["battery"].set_visible(True)
            self.bat_glyph.set_value(bat["percent"] / 100.0)
            self.bat_label.set_label("%d%%" % bat["percent"])
            (self.bat_glyph.add_css_class if bat["state"] == "charging" else self.bat_glyph.remove_css_class)("accent-glyph")
        self.buttons["brightness"].set_visible(bright is not None)
        if vol:
            self.vol.set_glyph("volume-mute" if (vol[1] or vol[0] <= 0.001) else "volume")

    def refresh_notes(self):
        n = getattr(self.shell, "notifications", None)
        if n is None:
            return
        self.bell.set_glyph("moon" if n.dnd else "bell")
        count = len(n.history)
        self.bell_count.set_label(str(count) if count and not n.dnd else "")
        self.bell_count.set_visible(bool(count) and not n.dnd)
