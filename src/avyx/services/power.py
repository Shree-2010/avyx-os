"""Battery (UPower over D-Bus, sysfs as a fallback), power modes and screen brightness."""
import glob
import os

import gi

from . import run

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib  # noqa: E402

UPOWER = "org.freedesktop.UPower"
DISPLAY_DEVICE = "/org/freedesktop/UPower/devices/DisplayDevice"
STATES = {1: "charging", 2: "discharging", 3: "empty", 4: "full", 5: "charging", 6: "discharging"}
POWERMODE = "/usr/libexec/avyx/powermode"
MODES = (("power-saver", "Power Saver", "Longer battery life, quieter fan"),
         ("balanced", "Balanced", "Good performance with sensible power use"),
         ("performance", "Performance", "Fastest, uses more power"))
_sysbus = None


def _system():
    global _sysbus
    if _sysbus is None:
        kind = Gio.BusType.SESSION if os.environ.get("AVYX_DBUS_TEST") else Gio.BusType.SYSTEM
        _sysbus = Gio.bus_get_sync(kind, None)
    return _sysbus


def battery():
    """{'percent', 'state' (charging|discharging|full|empty|unknown), 'seconds' (to empty/full, 0 = unknown)} or None
    on a machine without a battery."""
    try:
        res = _system().call_sync(UPOWER, DISPLAY_DEVICE, "org.freedesktop.DBus.Properties", "GetAll",
                                  GLib.Variant("(s)", ("org.freedesktop.UPower.Device",)), None, Gio.DBusCallFlags.NONE, 3000, None)
        p = res.unpack()[0]
        if p.get("IsPresent") and p.get("Type", 2) in (2, 0):
            state = STATES.get(p.get("State", 0), "unknown")
            secs = int(p.get("TimeToFull" if state == "charging" else "TimeToEmpty", 0))
            return {"percent": int(round(p.get("Percentage", 0))), "state": state, "seconds": secs, "source": "upower"}
        if p.get("IsPresent") is False:
            return None
    except GLib.Error:
        pass
    for b in sorted(glob.glob("/sys/class/power_supply/BAT*")):         # UPower not running: read the kernel directly
        try:
            cap = int(open(b + "/capacity").read().strip())
            st = open(b + "/status").read().strip().lower()
            state = {"charging": "charging", "discharging": "discharging", "full": "full"}.get(st, "unknown")
            return {"percent": cap, "state": state, "seconds": 0, "source": "sysfs"}
        except (OSError, ValueError):
            continue
    return None


def human_time(seconds):
    if seconds <= 0:
        return ""
    h, m = divmod(int(seconds) // 60, 60)
    return ("%d h %02d min" % (h, m)) if h else ("%d min" % m)


# ------------------------------------------------------------------------------------------ power modes
CPUFREQ = "/sys/devices/system/cpu/cpu0/cpufreq"


def modes_supported():
    """True when the CPU exposes frequency scaling and the privileged helper is installed."""
    return os.path.exists(CPUFREQ + "/scaling_governor") and os.path.exists(POWERMODE)


def current_mode():
    try:
        return open("/var/lib/avyx/power-mode").read().strip() or "balanced"
    except OSError:
        pass
    try:
        gov = open(CPUFREQ + "/scaling_governor").read().strip()
    except OSError:
        return "balanced"
    return {"performance": "performance", "powersave": "balanced"}.get(gov, "balanced")


def set_mode(mode):
    """(ok, message). Goes through pkexec + a polkit action that allows the active local user."""
    rc, out, err = run(["pkexec", POWERMODE, mode], timeout=15)
    return rc == 0, (err or out).strip()


# ------------------------------------------------------------------------------------------ brightness
def backlights():
    out = []
    for d in sorted(glob.glob("/sys/class/backlight/*")):
        try:
            out.append((os.path.basename(d), int(open(d + "/brightness").read()), int(open(d + "/max_brightness").read())))
        except (OSError, ValueError):
            continue
    return out


def brightness():
    """Percent (0-100) of the first backlight, or None when the machine has none (desktop PCs, VMs)."""
    b = backlights()
    if not b or b[0][2] <= 0:
        return None
    return int(round(100.0 * b[0][1] / b[0][2]))


def set_brightness(percent):
    """Set the first backlight through logind (no root needed for the active session). True on success."""
    b = backlights()
    if not b:
        return False
    name, _cur, mx = b[0]
    value = max(max(1, mx // 20), int(percent * mx / 100.0))
    try:
        _system().call_sync("org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session",
                            "SetBrightness", GLib.Variant("(ssu)", ("backlight", name, value)), None, Gio.DBusCallFlags.NONE, 3000, None)
        return True
    except GLib.Error as e:
        print("brightness:", e.message, flush=True)
        return False
