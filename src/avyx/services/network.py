"""Wi-Fi and Ethernet through NetworkManager (nmcli). All functions block; call them from a worker thread."""
import re
import shutil

from . import run


def available():
    return shutil.which("nmcli") is not None


def _split(line):
    """Split a terse (-t) nmcli line on ':' that is not escaped with a backslash, and unescape the fields."""
    out, cur, i = [], [], 0
    while i < len(line):
        c = line[i]
        if c == "\\" and i + 1 < len(line):
            cur.append(line[i + 1])
            i += 2
            continue
        if c == ":":
            out.append("".join(cur))
            cur = []
        else:
            cur.append(c)
        i += 1
    out.append("".join(cur))
    return out


def devices():
    """[{device, type, state, connection}] for every NetworkManager-managed interface."""
    rc, out, _ = run(["nmcli", "-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"])
    res = []
    if rc != 0:
        return res
    for ln in out.splitlines():
        p = _split(ln)
        if len(p) >= 4:
            res.append({"device": p[0], "type": p[1], "state": p[2], "connection": p[3]})
    return res


def wifi_device():
    for d in devices():
        if d["type"] == "wifi":
            return d
    return None


def has_wifi():
    return wifi_device() is not None


def radio_enabled():
    rc, out, _ = run(["nmcli", "radio", "wifi"])
    return rc == 0 and out.strip() == "enabled"


def set_radio(on):
    return run(["nmcli", "radio", "wifi", "on" if on else "off"])[0] == 0


def ethernet():
    """The connected Ethernet device (dict) or None."""
    for d in devices():
        if d["type"] == "ethernet" and d["state"].startswith("connected"):
            return d
    return None


def known_wifi():
    """Names of the saved Wi-Fi connections."""
    rc, out, _ = run(["nmcli", "-t", "-f", "NAME,TYPE", "connection", "show"])
    names = set()
    if rc == 0:
        for ln in out.splitlines():
            p = _split(ln)
            if len(p) >= 2 and p[1] in ("802-11-wireless", "wifi"):
                names.add(p[0])
    return names


def scan(rescan=True):
    """Visible networks, strongest first: [{ssid, signal, secure, active, known}]. The active one comes first."""
    rc, out, _ = run(["nmcli", "-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "device", "wifi", "list",
                      "--rescan", "yes" if rescan else "no"], timeout=25)
    if rc != 0:
        return []
    known = known_wifi()
    best = {}
    for ln in out.splitlines():
        p = _split(ln)
        if len(p) < 4 or not p[1]:
            continue
        try:
            sig = int(p[2])
        except ValueError:
            sig = 0
        net = {"ssid": p[1], "signal": sig, "secure": p[3] not in ("", "--"), "active": p[0].strip() == "*", "known": p[1] in known}
        old = best.get(p[1])
        if old is None or net["active"] or (not old["active"] and sig > old["signal"]):
            best[p[1]] = net
    return sorted(best.values(), key=lambda n: (not n["active"], -n["signal"], n["ssid"].lower()))


def connect(ssid, password=None, known=False):
    """(ok, message). A saved network is joined with its stored secret, a new one with `password` (None = open)."""
    if known and not password:
        rc, out, err = run(["nmcli", "-w", "30", "connection", "up", "id", ssid], timeout=40)
    else:
        argv = ["nmcli", "-w", "30", "device", "wifi", "connect", ssid]
        if password:
            argv += ["password", password]
        rc, out, err = run(argv, timeout=40)
    msg = (err or out).strip().splitlines()
    return rc == 0, (msg[-1] if msg else "")


def disconnect():
    d = wifi_device()
    if not d:
        return False
    return run(["nmcli", "device", "disconnect", d["device"]], timeout=15)[0] == 0


def forget(ssid):
    return run(["nmcli", "connection", "delete", "id", ssid])[0] == 0


def status():
    """Everything the top bar needs in one call."""
    st = {"nmcli": available(), "wifi_hw": False, "wifi_on": False, "ssid": "", "state": "", "signal": 0, "ethernet": ""}
    if not st["nmcli"]:
        return st
    d = wifi_device()
    st["wifi_hw"] = d is not None
    st["wifi_on"] = radio_enabled() if d else False
    if d:
        st["state"] = d["state"]
        if d["state"].startswith("connected"):
            st["ssid"] = d["connection"]
    e = ethernet()
    if e:
        st["ethernet"] = e["connection"] or e["device"]
    return st


def ip_info(device):
    rc, out, _ = run(["nmcli", "-t", "-f", "IP4.ADDRESS,IP4.GATEWAY,IP4.DNS", "device", "show", device])
    info = {}
    for ln in out.splitlines():
        k, _, v = ln.partition(":")
        k = re.sub(r"\[\d+\]$", "", k)
        if v and k not in info:
            info[k] = v
    return info
