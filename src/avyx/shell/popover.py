"""Top-bar panels: one independent glass popover per status icon (Wi-Fi, Bluetooth, volume, battery, clock, notifications ...).

Each panel is its own layer-shell surface that sits under its icon, fades and slides in, and closes on Escape, when
its icon is clicked again or when anything outside it is clicked (a transparent click-catcher under the panel)."""
import time

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

from .. import config, glass  # noqa: E402
from ..gfx import Glyph  # noqa: E402
from .util import KB, LAYER, LEFT, TOP, layer_window, set_origin  # noqa: E402
from .util import LS  # noqa: E402

px = config.px
BAR_H = 30


def ease_out(t):
    return 1.0 - (1.0 - t) ** 3


def ease_in(t):
    return t ** 2


class PanelManager:
    """Keeps at most one panel open and owns the click-away catcher."""

    def __init__(self, shell):
        self.shell = shell
        self.panels = {}
        self.current = None
        self.catcher = layer_window(shell.app, "avyx-pop-catcher", LAYER.TOP, anchors=(TOP, LS.Edge.BOTTOM, LEFT, LS.Edge.RIGHT),
                                    margins={TOP: px(BAR_H)}, exclusive=-1)
        box = Gtk.Box()
        box.set_hexpand(True)
        box.set_vexpand(True)
        click = Gtk.GestureClick()
        click.set_button(0)
        click.connect("pressed", lambda *_: self.close())
        box.add_controller(click)
        self.catcher.set_child(box)

    def register(self, name, panel):
        self.panels[name] = panel
        panel.manager = self

    def toggle(self, name, anchor=None):
        p = self.panels.get(name)
        if p is None:
            return
        if p.visible:
            p.hide()
        else:
            p.show(anchor)

    def opened(self, panel):
        if self.current is not None and self.current is not panel:
            self.current.hide(immediate=True)
        self.current = panel
        self.catcher.present()

    def closed(self, panel):
        if self.current is panel:
            self.current = None
            self.catcher.set_visible(False)

    def close(self):
        if self.current is not None:
            self.current.hide()


class Panel:
    """Base class. Subclasses set `name` and `width`, build their content in build(box), refresh in on_show()."""
    name = "panel"
    width = 340
    radius = 22

    def __init__(self, shell):
        self.shell = shell
        self.manager = None
        self.visible = False
        self.anchor = None
        self.top = px(BAR_H + 6)
        self.x = 0
        self._anim = None
        self._timer = None
        self.win = layer_window(shell.app, "avyx-pop-" + self.name, LAYER.OVERLAY, anchors=(TOP, LEFT),
                                margins={TOP: self.top, LEFT: 0}, exclusive=-1, keyboard=KB.ON_DEMAND)
        self.body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(10))
        self.body.set_size_request(px(self.width), -1)
        for m in ("start", "end", "top", "bottom"):
            getattr(self.body, "set_margin_" + m)(px(16))
        self.build(self.body)
        ov = Gtk.Overlay()
        self.glass = glass.GlassArea(radius=px(self.radius), tint=(0.075, 0.06, 0.11, 0.70 if config.settings.get("glass", True) else 0.97))
        ov.set_child(self.glass)
        ov.add_overlay(self.body)
        ov.set_measure_overlay(self.body, True)
        self.win.set_child(ov)
        key = Gtk.EventControllerKey()
        key.connect("key-pressed", lambda c, k, kc, st: (self.hide(), True)[1] if k == Gdk.KEY_Escape else False)
        self.win.add_controller(key)
        self.win.set_opacity(0.0)

    # ---- to override
    def build(self, box):
        pass

    def on_show(self):
        pass

    def on_hide(self):
        pass

    # ---- position
    def _place(self, anchor):
        sw = config.Screen.w
        W = px(self.width) + 2 * px(16)
        if anchor is not None:
            self.anchor = anchor
        cx = sw - W / 2 - px(12)
        if self.anchor is not None:
            ok, b = self.anchor.compute_bounds(self.anchor.get_root().get_child())
            if ok:
                cx = b.get_x() + b.get_width() / 2
        self.x = int(max(px(8), min(sw - W - px(8), cx - W / 2)))
        LS.set_margin(self.win, LEFT, self.x)

    def show(self, anchor=None):
        if self.visible:
            return
        self._place(anchor)
        self.visible = True
        if self.manager:
            self.manager.opened(self)
        self.on_show()
        self._set_offset(0.0)
        self.win.present()
        self._animate(True)

    def hide(self, immediate=False):
        if not self.visible:
            return
        self.visible = False
        if self._timer:
            GLib.source_remove(self._timer)
            self._timer = None
        if immediate or config.settings.get("anim", "full") == "off":
            self._finish_hide()
        else:
            self._animate(False)

    def _finish_hide(self):
        self.win.set_visible(False)
        self.win.set_opacity(0.0)
        self.on_hide()
        if self.manager:
            self.manager.closed(self)

    def every(self, seconds, fn):
        """Call fn() every `seconds` while the panel is open (fn returns nothing)."""
        if self._timer:
            GLib.source_remove(self._timer)

        def tick():
            if not self.visible:
                self._timer = None
                return False
            fn()
            return True
        self._timer = GLib.timeout_add_seconds(seconds, tick)

    # ---- animation: fade + 10 px slide, frame-clock driven
    def _set_offset(self, e):
        off = int((1.0 - e) * px(10))
        LS.set_margin(self.win, TOP, self.top - off)
        set_origin(self.win, self.x, self.top - off)
        self.glass.queue_draw()
        self.win.set_opacity(e)

    def _animate(self, showing):
        if self._anim is not None:
            self.win.remove_tick_callback(self._anim)
            self._anim = None
        dur = 0.17 if showing else 0.11
        start = None
        a0 = self.win.get_opacity()
        speed = config.settings.get("anim", "full")
        if speed == "off":
            self._set_offset(1.0 if showing else 0.0)
            if not showing:
                self._finish_hide()
            return

        def tick(win, clock):
            nonlocal start
            now = clock.get_frame_time() / 1e6
            if start is None:
                start = now
            t = min(1.0, (now - start) / dur)
            e = ease_out(t) if showing else 1.0 - ease_in(t)
            if showing:
                e = a0 + (1.0 - a0) * ease_out(t)
            self._set_offset(max(0.0, e))
            if t >= 1.0:
                self._anim = None
                if not showing:
                    self._finish_hide()
                return GLib.SOURCE_REMOVE
            return GLib.SOURCE_CONTINUE
        self._anim = self.win.add_tick_callback(tick)


# ------------------------------------------------------------------------------------------ widget helpers
def label(text="", css=None, xalign=0.0, wrap=False, ellipsize=False):
    lab = Gtk.Label(label=text, xalign=xalign)
    if css:
        lab.add_css_class(css)
    if wrap:
        lab.set_wrap(True)
        lab.set_max_width_chars(34)
    if ellipsize:
        lab.set_ellipsize(3)
    return lab


def header(title, switch=None):
    row = Gtk.Box(spacing=px(10))
    row.append(label(title, "pop-title"))
    row.get_first_child().set_hexpand(True)
    if switch is not None:
        switch.set_valign(Gtk.Align.CENTER)
        row.append(switch)
    return row


def section(text):
    lab = label(text.upper(), "pop-sec")
    lab.set_margin_top(px(4))
    return lab


def separator():
    s = Gtk.Box()
    s.add_css_class("pop-sep")
    return s


def link_button(text, cb):
    b = Gtk.Button(label=text)
    b.add_css_class("pop-link")
    b.connect("clicked", lambda *_: cb())
    return b


def mini_button(text, cb, kind=None):
    b = Gtk.Button(label=text)
    b.add_css_class("pop-mini")
    if kind:
        b.add_css_class(kind)
    b.set_valign(Gtk.Align.CENTER)
    b.connect("clicked", lambda *_: cb())
    return b


def icon_button(glyph, tip, cb, size=16):
    b = Gtk.Button()
    b.add_css_class("pop-mini")
    b.set_child(Glyph(glyph, px(size)))
    b.set_tooltip_text(tip)
    b.set_valign(Gtk.Align.CENTER)
    b.connect("clicked", lambda *_: cb())
    return b


def row(icon, title, sub=None, on_click=None, trailing=(), selected=False):
    """One list row: a flat button (icon + two lines of text) with optional trailing widgets next to it."""
    outer = Gtk.Box(spacing=px(6))
    b = Gtk.Button()
    b.add_css_class("pop-row")
    if selected:
        b.add_css_class("sel")
    b.set_hexpand(True)
    inner = Gtk.Box(spacing=px(11))
    if icon is not None:
        inner.append(icon)
    col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, valign=Gtk.Align.CENTER, hexpand=True)
    col.append(label(title, "pop-row-title", ellipsize=True))
    if sub:
        col.append(label(sub, "pop-sub", ellipsize=True))
    inner.append(col)
    b.set_child(inner)
    if on_click is not None:
        b.connect("clicked", lambda *_: on_click())
    else:
        b.set_can_focus(False)
        b.add_css_class("static")
    outer.append(b)
    for w in trailing:
        outer.append(w)
    return outer


def clear(box):
    c = box.get_first_child()
    while c is not None:
        n = c.get_next_sibling()
        box.remove(c)
        c = n


def slider(glyph_name, on_change):
    """(row, scale, glyph): a glyph followed by a 0-100 slider."""
    r = Gtk.Box(spacing=px(10))
    g = Glyph(glyph_name, px(18))
    r.append(g)
    sc = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
    sc.add_css_class("cc")
    sc.set_hexpand(True)
    sc.set_draw_value(False)
    sc.connect("value-changed", on_change)
    r.append(sc)
    return r, sc, g


class Debounce:
    """Run fn(arg) at most once every `ms` milliseconds with the latest argument (slider drags)."""

    def __init__(self, fn, ms=70):
        self.fn, self.ms, self.arg, self.src = fn, ms, None, None

    def __call__(self, arg):
        self.arg = arg
        if self.src is None:
            self.src = GLib.timeout_add(self.ms, self._fire)

    def _fire(self):
        self.src = None
        self.fn(self.arg)
        return False


def now():
    return time.time()
