"""Open windows: the list, the active one, and window control (via the avyx-wm helper and the wlr-foreign-toplevel protocol)."""
import json
import shutil

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib  # noqa: E402

from .. import apps  # noqa: E402


class Toplevels:
    def __init__(self, shell):
        self.shell = shell
        self.windows = {}        # id -> dict(id, app_id, title, active, min, max, full)
        self.recent = []         # ids, most recently activated first
        self.proc = None
        self.stdin = None
        self.ready = False
        self.failures = 0
        self.listeners = []
        self._start()

    # ------------------------------------------------------------------ helper process
    def _start(self):
        exe = shutil.which("avyx-wm")
        if not exe:
            return
        try:
            self.proc = Gio.Subprocess.new([exe], Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDIN_PIPE)
        except GLib.Error as e:
            print("toplevels: cannot start avyx-wm:", e)
            return
        self.stdin = self.proc.get_stdin_pipe()
        self.out = Gio.DataInputStream.new(self.proc.get_stdout_pipe())
        self.proc.wait_async(None, self._exited)
        self._read()

    def _read(self):
        self.out.read_line_async(GLib.PRIORITY_DEFAULT, None, self._on_line)

    def _on_line(self, stream, res):
        try:
            line, _n = stream.read_line_finish_utf8(res)
        except GLib.Error:
            line = None
        if line is None:
            return
        try:
            self._handle(json.loads(line))
        except ValueError:
            print("toplevels: bad line", line[:80])
        self._read()

    def _exited(self, proc, res):
        try:
            proc.wait_finish(res)
        except GLib.Error:
            pass
        self.proc = None
        self.ready = False
        self.windows.clear()
        self.recent.clear()
        self._changed()
        self.failures += 1
        if self.failures < 6:
            GLib.timeout_add_seconds(2 * self.failures, lambda: (self._start(), False)[1])

    def _handle(self, m):
        if m.get("ev") == "ready":
            self.ready = True
            self.failures = 0
            return
        if m.get("ev") == "error":
            print("toplevels:", m.get("msg"))
            return
        wid = m.get("id")
        if wid is None:
            return
        if m.get("closed"):
            self.windows.pop(wid, None)
            if wid in self.recent:
                self.recent.remove(wid)
        else:
            self.windows[wid] = m
            if m.get("active"):
                if wid in self.recent:
                    self.recent.remove(wid)
                self.recent.insert(0, wid)
        self._changed()

    def _changed(self):
        for cb in list(self.listeners):
            try:
                cb()
            except Exception as e:                      # a broken listener must not stop the window list
                print("toplevels listener:", e)

    def _send(self, text):
        if self.stdin is None:
            return False
        try:
            self.stdin.write_all((text + "\n").encode(), None)
            self.stdin.flush()
            return True
        except GLib.Error:
            return False

    # ------------------------------------------------------------------ queries
    def active(self):
        for w in self.windows.values():
            if w.get("active"):
                return w
        return None

    def ordered(self):
        """Windows, most recently used first."""
        seen = [self.windows[i] for i in self.recent if i in self.windows]
        rest = [w for i, w in sorted(self.windows.items()) if i not in self.recent]
        return seen + rest

    def windows_of(self, app):
        ids = apps.wm_ids(app)
        return [w for w in self.ordered() if w.get("app_id", "").lower() in ids]

    def running_app_ids(self):
        out = set()
        for a in list(apps.BUILTIN):
            if self.windows_of(a):
                out.add(a.id)
        return out

    def name_of(self, w):
        return apps.name_for_app_id(w.get("app_id", ""), w.get("title", ""))

    # ------------------------------------------------------------------ actions
    def activate(self, w):
        return self._send("activate %d" % w["id"])

    def close(self, w):
        return self._send("close %d" % w["id"])

    def minimize(self, w):
        return self._send("minimize %d" % w["id"])

    def toggle_maximize(self, w):
        return self._send(("unmaximize %d" if w.get("max") else "maximize %d") % w["id"])

    def focus_app(self, app):
        """Dock click on a running app: bring its windows forward. True when it had a window."""
        ws = self.windows_of(app)
        if not ws:
            return False
        act = [i for i, w in enumerate(ws) if w.get("active")]
        if act and len(ws) > 1:
            target = ws[(act[0] + 1) % len(ws)]          # another window of the same app
        elif act:
            target = ws[0]
            if not target.get("min"):
                return True                                # already in front
        else:
            target = ws[0]
        self.activate(target)
        return True

    def close_app(self, app):
        ws = self.windows_of(app)
        for w in ws:
            self.close(w)
        return bool(ws)
