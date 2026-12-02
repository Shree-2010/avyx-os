"""AVYX shell: wires the desktop, top bar, dock, launcher and the D-Bus control interface together."""
import os
import shlex
import sys

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
gi.require_version("Gtk4LayerShell", "1.0")
from gi.repository import Gio, GLib, Gtk  # noqa: E402

from .. import apps, config, glass, theme  # noqa: E402

CTL_XML = """<node><interface name="org.avyx.Shell">
<method name="Invoke"><arg type="s" name="command" direction="in"/></method>
</interface></node>"""


class Shell:
    """Owns all shell components. `invoke()` is the single entry point for every user action."""

    def __init__(self, app):
        self.app = app
        config.Screen.init()
        theme.apply()
        theme.apply_icon_theme()
        glass.get()
        from .desktop import Desktop
        from .dock import Dock
        from .launcher import Launcher
        from .popover import PanelManager
        from . import panels as P
        from .spotlight import Spotlight
        from .notifications import Notifications
        from .toast import Toast
        from .lockscreen import LockScreen
        from .topbar import TopBar
        self.ready_written = False
        self.desktop = Desktop(self)
        self.topbar = TopBar(self)
        self.dock = Dock(self)
        self.launcher = Launcher(self)
        self.spotlight = Spotlight(self)
        self.notifications = Notifications(self)
        self.panels = PanelManager(self)            # one independent glass panel per top-bar icon (no Control Center)
        for cls in (P.WifiPanel, P.BluetoothPanel, P.VolumePanel, P.BrightnessPanel, P.BatteryPanel, P.ClockPanel,
                    P.NotificationsPanel, P.PowerPanel):
            self.panels.register(cls.name, cls(self))
        self.notifications.listeners.append(self.topbar.refresh_notes)
        self.toast_win = Toast(self)
        self.lock = LockScreen(self)
        self.extra = {}
        from .toplevels import Toplevels
        self.toplevels = Toplevels(self)
        self.toplevels.listeners.append(self._windows_changed)
        self._windows_changed()
        if self._should_lock_at_start():
            GLib.idle_add(lambda: (self.lock.lock(), False)[1])

    @staticmethod
    def _should_lock_at_start():
        """An installed system that logs the user in automatically starts on the lock screen, so the account password is
        needed at every boot. The live session (no password) and the CI preview are exempt."""
        if config.TEST or os.path.exists("/etc/avyx/live.conf") or not os.path.exists("/etc/avyx/installed"):
            return False
        if os.environ.get("AVYX_NO_LOCK_AT_START") or config.settings.get("lock_at_start", True) is False:
            return False
        try:
            with open("/etc/systemd/system/getty@tty1.service.d/autologin.conf") as f:
                return "--autologin" in f.read()      # no automatic login -> the text login already asked for the password
        except OSError:
            return False

    # ------------------------------------------------------------------ helpers
    def toast(self, text):
        if not self.lock.locked:
            self.toast_win.show(text)

    def running_ids(self):
        return self.toplevels.running_app_ids()

    def _windows_changed(self):
        act = self.toplevels.active()
        self.topbar.set_app_name(self.toplevels.name_of(act) if act else "Desktop")
        self.dock.sync_windows()
        self.dock.area.queue_draw()

    def window_action(self, what):
        """Close / minimize / maximize the window that has focus."""
        w = self.toplevels.active()
        if w is None:
            self.toast("No window is active")
        elif what == "close":
            self.toplevels.close(w)
        elif what == "minimize":
            self.toplevels.minimize(w)
        elif what == "maximize":
            self.toplevels.toggle_maximize(w)

    def launch(self, app, extra=None):
        if app.icon is None:                        # a .desktop application from the system
            if not apps.launch_extra(app):
                self.toast("Could not start %s" % app.name)
            return
        if not app.available():
            self.toast("%s isn't installed in this build yet" % app.name)
            return
        if not extra and self.toplevels.focus_app(app):          # already open: bring it forward instead of starting another
            return
        app.launch(extra)

    def open_path(self, path):
        if path.startswith("~"):
            path = os.path.expanduser(path)
        files = apps.BY_ID["files"]
        if files.available():
            files.launch([path])
        else:
            self.toast("Files isn't installed in this build yet")

    # ------------------------------------------------------------------ command router
    def invoke(self, cmd):
        if not cmd:
            return
        name, _, arg = cmd.partition(":")
        if self.lock.locked and name not in ("lock", "lockpw", "notify", "toast"):
            return                                   # nothing but the password field works while the screen is locked
        if name in ("launcher", "spotlight") and self.panels.current is not None:
            self.panels.close()
        if name == "launcher":
            self.launcher.toggle()
        elif name == "spotlight":
            self.launcher.hide()
            self.spotlight.show(arg) if arg or not self.spotlight.visible() else self.spotlight.hide()
        elif name == "open":
            a = apps.BY_ID.get(arg)
            if a:
                self.launch(a)
        elif name == "quit":
            a = apps.BY_ID.get(arg)
            if a and not self.toplevels.close_app(a) and a.running():
                a.proc.terminate()
        elif name == "path":
            self.open_path(arg)
        elif name == "cmd":
            config.spawn(shlex.split(arg))
        elif name == "settings":
            self.launch(apps.BY_ID["settings"], [arg] if arg else None)
        elif name == "lock":
            self.lock.lock()
        elif name == "lockpw" and config.TEST:
            self.lock.try_password(arg)
        elif name == "logout":
            config.spawn(["labwc", "--exit"])
        elif name == "poweroff":
            config.spawn(["systemctl", "poweroff"])
        elif name == "reboot":
            config.spawn(["systemctl", "reboot"])
        elif name == "installer":
            config.spawn(["avyx-installer"]) or self.toast("The installer isn't available in this build")
        elif name == "about":
            self.launcher.show()
            self.launcher.select("about")
        elif name == "widgets":
            self.desktop.toggle_widgets()
        elif name == "screenshot":
            self.launch(apps.BY_ID["screenshot"])
        elif name == "files":
            self.launch(apps.BY_ID["files"])
        elif name in ("volume-up", "volume-down", "volume-mute"):
            if name == "volume-mute":
                config.spawn(["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
            else:
                config.spawn(["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "5%+" if name == "volume-up" else "5%-"])
        elif name in ("brightness-up", "brightness-down"):
            config.spawn(["avyx-brightness", "+5" if name == "brightness-up" else "-5"])
        elif name == "toast":
            self.toast(arg)
        elif name == "restart":
            self.app.quit()
        elif name == "reload":
            self.reload()
        elif name == "testhover" and config.TEST:
            self.dock.test_hover(int(arg))
        elif name == "panel":
            self.launcher.hide()
            self.panels.toggle(arg, self.topbar.buttons.get(arg))
        elif name == "notify":
            title, _, body = arg.partition("|")
            self.notifications.post("AVYX", "", title, body)
        elif name == "window":
            self.window_action(arg)
        elif name in ("overview", "shortcuts"):
            self.toast("Not available yet")
        else:
            print("shell: unknown command", cmd, file=sys.stderr)

    def reload(self):
        """Re-read settings.json and apply what can change live (wallpaper needs a restart of the shell)."""
        config.settings.__init__()
        self.dock.magnify = bool(config.settings.get("magnify", True)) and self.dock.profile != "basic"
        self.desktop.wcol.set_visible(bool(config.settings.get("widgets", True)))
        if config.wallpaper_path() != getattr(glass.get(), "path", None):
            self.app.quit()          # the session wrapper restarts the shell with the new wallpaper

    # ------------------------------------------------------------------ readiness
    def on_bar_mapped(self):
        GLib.timeout_add(1500, self._write_ready)

    def _write_ready(self):
        if self.ready_written:
            return False
        self.ready_written = True
        try:
            with open("/run/avyx/shell-ready", "w") as f:
                f.write("shell")
        except OSError as e:
            print("cannot write ready marker:", e, file=sys.stderr)
        config.spawn(["avyx-mark", "shell_mapped"])
        return False


class ShellApp(Gtk.Application):
    def __init__(self):
        super().__init__(application_id="org.avyx.Shell")
        self.shell = None

    def do_dbus_register(self, connection, object_path):
        ok = Gtk.Application.do_dbus_register(self, connection, object_path)
        try:
            info = Gio.DBusNodeInfo.new_for_xml(CTL_XML)
            connection.register_object("/org/avyx/ShellCtl", info.interfaces[0], self._method_call, None, None)
        except Exception as e:
            print("shell: could not export control interface:", e, file=sys.stderr)
        return ok

    def _method_call(self, conn, sender, path, iface, method, params, invocation):
        if method == "Invoke":
            cmd = params.unpack()[0]
            GLib.idle_add(lambda: (self.shell and self.shell.invoke(cmd), False)[1])
            invocation.return_value(None)

    def do_activate(self):
        if self.shell is None:
            self.shell = Shell(self)


def main(argv):
    return ShellApp().run(argv)
