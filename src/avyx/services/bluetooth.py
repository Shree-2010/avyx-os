"""Bluetooth through BlueZ over D-Bus (org.bluez). Blocking calls; use them from a worker thread.

AVYX_DBUS_TEST=1 switches to the session bus (CI runs a BlueZ test double there); the image always uses the system bus."""
import os
import shutil

import gi

from . import run

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib  # noqa: E402

BUS = "org.bluez"
AGENT_PATH = "/org/avyx/BluetoothAgent"
_conn = None
_agent_registered = False
AGENT_XML = """<node><interface name="org.bluez.Agent1">
<method name="Release"/>
<method name="RequestPinCode"><arg type="o" direction="in"/><arg type="s" direction="out"/></method>
<method name="DisplayPinCode"><arg type="o" direction="in"/><arg type="s" direction="in"/></method>
<method name="RequestPasskey"><arg type="o" direction="in"/><arg type="u" direction="out"/></method>
<method name="DisplayPasskey"><arg type="o" direction="in"/><arg type="u" direction="in"/><arg type="q" direction="in"/></method>
<method name="RequestConfirmation"><arg type="o" direction="in"/><arg type="u" direction="in"/></method>
<method name="RequestAuthorization"><arg type="o" direction="in"/></method>
<method name="AuthorizeService"><arg type="o" direction="in"/><arg type="s" direction="in"/></method>
<method name="Cancel"/>
</interface></node>"""


def _bus():
    global _conn
    if _conn is None:
        kind = Gio.BusType.SESSION if os.environ.get("AVYX_DBUS_TEST") else Gio.BusType.SYSTEM
        _conn = Gio.bus_get_sync(kind, None)
    return _conn


def _call(path, iface, method, params=None, timeout=10000):
    return _bus().call_sync(BUS, path, iface, method, params, None, Gio.DBusCallFlags.NONE, timeout, None)


def _objects():
    res = _call("/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", None, 5000)
    return res.unpack()[0]


def available():
    """True when BlueZ is running and has an adapter."""
    try:
        return adapter_path() is not None
    except GLib.Error:
        return False


def adapter_path():
    for path, ifaces in _objects().items():
        if "org.bluez.Adapter1" in ifaces:
            return path
    return None


def _prop(path, iface, name):
    return _call(path, "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", (iface, name))).unpack()[0]


def _set(path, iface, name, variant):
    _call(path, "org.freedesktop.DBus.Properties", "Set", GLib.Variant("(ssv)", (iface, name, variant)))


def powered():
    p = adapter_path()
    return bool(p and _prop(p, "org.bluez.Adapter1", "Powered"))


def set_powered(on):
    p = adapter_path()
    if not p:
        return False
    if on and shutil.which("rfkill"):
        run(["rfkill", "unblock", "bluetooth"])
    _set(p, "org.bluez.Adapter1", "Powered", GLib.Variant("b", bool(on)))
    return True


def start_discovery():
    p = adapter_path()
    if p and powered():
        try:
            _call(p, "org.bluez.Adapter1", "StartDiscovery")
        except GLib.Error:
            pass                                    # already discovering


def stop_discovery():
    p = adapter_path()
    if p:
        try:
            _call(p, "org.bluez.Adapter1", "StopDiscovery")
        except GLib.Error:
            pass


def devices():
    """[{path, address, name, paired, connected, trusted, icon}] sorted: connected, paired, then by name."""
    res = []
    for path, ifaces in _objects().items():
        d = ifaces.get("org.bluez.Device1")
        if not d:
            continue
        name = d.get("Alias") or d.get("Name") or d.get("Address", "")
        res.append({"path": path, "address": d.get("Address", ""), "name": name, "paired": bool(d.get("Paired")),
                    "connected": bool(d.get("Connected")), "trusted": bool(d.get("Trusted")), "icon": d.get("Icon", "")})
    res.sort(key=lambda x: (not x["connected"], not x["paired"], x["name"].lower()))
    return res


def connect(path):
    """(ok, message). Pairs first when the device is new."""
    try:
        if not _prop(path, "org.bluez.Device1", "Paired"):
            _call(path, "org.bluez.Device1", "Pair", None, 60000)
        _set(path, "org.bluez.Device1", "Trusted", GLib.Variant("b", True))
        _call(path, "org.bluez.Device1", "Connect", None, 40000)
        return True, ""
    except GLib.Error as e:
        return False, e.message.split(":")[-1].strip()


def disconnect(path):
    try:
        _call(path, "org.bluez.Device1", "Disconnect", None, 15000)
        return True, ""
    except GLib.Error as e:
        return False, e.message.split(":")[-1].strip()


def remove(path):
    p = adapter_path()
    if not p:
        return False
    try:
        _call(p, "org.bluez.Adapter1", "RemoveDevice", GLib.Variant("(o)", (path,)))
        return True
    except GLib.Error:
        return False


# ------------------------------------------------------------------------------------------ pairing agent
def _agent_call(conn, sender, path, iface, method, params, inv):
    # "Just works" agent: the adapter advertises NoInputNoOutput, so BlueZ never asks for a PIN or a passkey.
    if method == "RequestPinCode":
        inv.return_value(GLib.Variant("(s)", ("0000",)))
    elif method == "RequestPasskey":
        inv.return_value(GLib.Variant("(u)", (0,)))
    else:
        inv.return_value(None)


def register_agent():
    """Register the pairing agent (once per process). Call from the main loop thread."""
    global _agent_registered
    if _agent_registered:
        return True
    try:
        conn = _bus()
        conn.register_object(AGENT_PATH, Gio.DBusNodeInfo.new_for_xml(AGENT_XML).interfaces[0], _agent_call, None, None)
        _call("/org/bluez", "org.bluez.AgentManager1", "RegisterAgent", GLib.Variant("(os)", (AGENT_PATH, "NoInputNoOutput")))
        _call("/org/bluez", "org.bluez.AgentManager1", "RequestDefaultAgent", GLib.Variant("(o)", (AGENT_PATH,)))
        _agent_registered = True
    except GLib.Error as e:
        print("bluetooth: agent not registered:", e.message, flush=True)
    return _agent_registered
