"""Spotlight-style search: apps, files in your home folder, settings pages, quick calculator and a web search fallback."""
import os
import threading
import urllib.parse

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

from .. import apps, config, glass  # noqa: E402
from ..gfx import Glyph  # noqa: E402
from .util import KB, LAYER, TOP, layer_window, set_origin  # noqa: E402

px = config.px

SETTINGS = [("Wi-Fi & Network", "settings:network", "wifi network internet"), ("Display", "settings:display", "screen resolution monitor"),
            ("Sound", "settings:sound", "volume audio speaker microphone"), ("Appearance", "settings:appearance", "theme wallpaper dock"),
            ("Location & Weather", "settings:location", "city weather"), ("Power & Battery", "settings:power", "battery sleep"),
            ("About this computer", "settings:about", "version system info")]
SKIP_DIRS = {"node_modules", "__pycache__", "site-packages", "venv"}
MAX_INDEX = 30000


def score(query, text):
    """0 = no match; bigger is better. Prefix and word-start matches rank above plain substring matches."""
    t = text.lower()
    if t == query:
        return 100
    if t.startswith(query):
        return 80
    if any(w.startswith(query) for w in t.replace("-", " ").replace("_", " ").replace(".", " ").split()):
        return 60
    if query in t:
        return 40
    return 0


class Spotlight:
    def __init__(self, shell):
        self.shell = shell
        self.armed = False
        self.was_active = False
        self.sel = 0
        self.items = []          # (title, subtitle, icon_widget_factory, command)
        self.rows = []
        self.files = None        # filled by a background walk of $HOME
        self.indexing = False
        self.W = px(640)
        top = px(150)
        self.win = layer_window(shell.app, "avyx-spotlight", LAYER.OVERLAY, anchors=(TOP,), margins={TOP: top},
                                exclusive=-1, keyboard=KB.ON_DEMAND)
        set_origin(self.win, (config.Screen.w - self.W) // 2, top)
        outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(10))
        outer.set_size_request(self.W, -1)
        for m in ("start", "end", "top", "bottom"):
            getattr(outer, "set_margin_" + m)(px(16))
        sf = Gtk.Box(spacing=px(12))
        sf.add_css_class("search-field")
        sf.append(Glyph("search", px(24)))
        self.entry = Gtk.Entry()
        self.entry.set_placeholder_text("Search apps, files, settings or do a quick calculation")
        self.entry.set_hexpand(True)
        self.entry.set_has_frame(False)
        self.entry.add_css_class("spot-entry")
        self.entry.connect("changed", lambda _e: self._fill())
        self.entry.connect("activate", lambda _e: self._run(self.sel))
        sf.append(self.entry)
        outer.append(sf)
        self.list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=px(2))
        outer.append(self.list)
        self.hint = Gtk.Label(label="Up/Down to choose   Enter to open   Esc to close", xalign=0)
        self.hint.add_css_class("spot-sub")
        self.hint.set_margin_start(px(8))
        outer.append(self.hint)
        self.win.set_child(glass.glass_box(outer, radius=px(26), tint=(0.075, 0.06, 0.11, 0.66)))
        key = Gtk.EventControllerKey()
        key.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
        key.connect("key-pressed", self._key)
        self.win.add_controller(key)
        self.win.connect("notify::is-active", self._active_changed)

    # ------------------------------------------------------------------ index of files
    def _index(self):
        if self.files is not None or self.indexing:
            return
        self.indexing = True

        def work():
            found = []
            home = os.path.expanduser("~")
            base_depth = home.rstrip("/").count("/")
            for dp, dn, fn in os.walk(home):
                dn[:] = [d for d in dn if not d.startswith(".") and d not in SKIP_DIRS and dp.count("/") - base_depth < 4]
                for f in fn:
                    if not f.startswith("."):
                        found.append(os.path.join(dp, f))
                for d in dn:
                    found.append(os.path.join(dp, d))
                if len(found) > MAX_INDEX:
                    break
            self.files = found
            self.indexing = False
            GLib.idle_add(lambda: (self._fill() if self.win.get_visible() else None, False)[1])
        threading.Thread(target=work, daemon=True).start()

    # ------------------------------------------------------------------ results
    def _all_apps(self):
        extra = apps.installed_extra()
        return list(apps.BUILTIN) + extra

    def _results(self, q):
        out = []
        ql = q.lower()
        if not ql:
            for a in [apps.BY_ID[i] for i in ("browser", "files", "terminal", "settings", "calculator") if i in apps.BY_ID]:
                out.append((a.name, "Application", lambda a=a: apps.app_icon_widget(a, px(34)), ("app", a)))
            return out
        # quick calculator
        if any(c.isdigit() for c in q) and all(c in "0123456789+-*/%(). x×÷" for c in q):
            try:
                from ..programs.calculator import evaluate, fmt
                v = evaluate(q.replace("x", "*").replace("×", "*").replace("÷", "/"))
                out.append(("= " + fmt(v), "Calculator   %s" % q.strip(), lambda: apps.icon_widget("avyx-calculator", px(34)), ("copy", fmt(v))))
            except (ValueError, SyntaxError, ZeroDivisionError, RecursionError, OverflowError):
                pass
        ranked = []
        for a in self._all_apps():
            s = max(score(ql, a.name), score(ql, a.keywords) // 2 if a.keywords else 0, score(ql, a.generic) // 2 if a.generic else 0)
            if s:
                ranked.append((s, a))
        for s, a in sorted(ranked, key=lambda x: -x[0])[:5]:
            out.append((a.name, "Application", lambda a=a: apps.app_icon_widget(a, px(34)), ("app", a)))
        for name, cmd, kw in SETTINGS:
            if max(score(ql, name), score(ql, kw) // 2) and len(out) < 9:
                out.append((name, "Settings", lambda: apps.icon_widget("avyx-settings", px(34)), ("cmd", cmd)))
        if self.files is not None:
            home = os.path.expanduser("~")
            hits = []
            for p in self.files:
                s = score(ql, os.path.basename(p))
                if s:
                    hits.append((s, p))
                if len(hits) > 400:
                    break
            for s, p in sorted(hits, key=lambda x: (-x[0], len(x[1])))[:5]:
                isdir = os.path.isdir(p)
                icon = "folder" if isdir else "file"
                out.append((os.path.basename(p), "%s   %s" % ("Folder" if isdir else "File", os.path.dirname(p).replace(home, "~", 1)),
                            lambda icon=icon: apps.icon_widget(icon, px(34)), ("path", p)))
        elif self.indexing:
            pass
        out.append(("Search the web for “%s”" % q, "Web", lambda: apps.icon_widget("avyx-browser", px(34)),
                    ("web", "https://duckduckgo.com/?q=" + urllib.parse.quote(q))))
        return out[:9]

    def _fill(self):
        c = self.list.get_first_child()
        while c is not None:
            n = c.get_next_sibling()
            self.list.remove(c)
            c = n
        self.items = self._results(self.entry.get_text().strip())
        self.rows = []
        self.sel = 0
        for i, (title, sub, icon, act) in enumerate(self.items):
            b = Gtk.Button()
            b.add_css_class("spot-row")
            row = Gtk.Box(spacing=px(14))
            row.append(icon())
            tv = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, hexpand=True, valign=Gtk.Align.CENTER)
            t = Gtk.Label(label=title, xalign=0)
            t.add_css_class("spot-title")
            t.set_ellipsize(3)
            s = Gtk.Label(label=sub, xalign=0)
            s.add_css_class("spot-sub")
            s.set_ellipsize(3)
            tv.append(t)
            tv.append(s)
            row.append(tv)
            b.set_child(row)
            b.connect("clicked", lambda _b, i=i: self._run(i))
            self.list.append(b)
            self.rows.append(b)
        self._mark()

    def _mark(self):
        for i, b in enumerate(self.rows):
            (b.add_css_class if i == self.sel else b.remove_css_class)("sel")

    def _run(self, i):
        if not (0 <= i < len(self.items)):
            return
        kind, arg = self.items[i][3]
        self.hide()
        if kind == "app":
            self.shell.launch(arg)
        elif kind == "cmd":
            self.shell.invoke(arg)
        elif kind == "path":
            if os.path.isdir(arg):
                self.shell.open_path(arg)
            else:
                config.spawn(["xdg-open", arg]) or self.shell.open_path(os.path.dirname(arg))
        elif kind == "web":
            config.spawn(["avyx-browser", arg])
        elif kind == "copy":
            config.spawn(["wl-copy", arg])
            self.shell.toast("Copied %s" % arg)

    # ------------------------------------------------------------------ behaviour
    def _key(self, ctl, keyval, keycode, state):
        if keyval == Gdk.KEY_Escape:
            self.hide()
            return True
        if keyval in (Gdk.KEY_Down, Gdk.KEY_Tab):
            self.sel = min(self.sel + 1, len(self.rows) - 1)
            self._mark()
            return True
        if keyval in (Gdk.KEY_Up, Gdk.KEY_ISO_Left_Tab):
            self.sel = max(self.sel - 1, 0)
            self._mark()
            return True
        return False

    def _active_changed(self, win, _p):
        if win.is_active():
            self.was_active = True
        elif self.was_active and self.armed:
            self.hide()

    def visible(self):
        return self.win.get_visible()

    def show(self, text=""):
        self.was_active = False
        self.armed = False
        self.entry.set_text(text)
        self._index()
        self._fill()
        self.win.present()
        self.entry.grab_focus()
        self.entry.set_position(-1)
        GLib.timeout_add(600, self._arm)

    def _arm(self):
        self.armed = True
        return False

    def hide(self):
        self.win.set_visible(False)
        self.armed = False

    def toggle(self):
        self.hide() if self.visible() else self.show()
