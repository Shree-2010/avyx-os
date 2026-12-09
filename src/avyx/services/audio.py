"""Sound through PipeWire / WirePlumber (wpctl). Blocking; call from a worker thread."""
import re
import shutil

from . import run

SINK = "@DEFAULT_AUDIO_SINK@"
SOURCE = "@DEFAULT_AUDIO_SOURCE@"
_ITEM = re.compile(r"^\s*(\*)?\s*(\d+)\.\s+(.*?)(?:\s+\[vol:\s*([0-9.]+)(\s+MUTED)?\])?\s*$")


def available():
    return shutil.which("wpctl") is not None


def status():
    """{'sinks': [...], 'sources': [...]} with dicts {id, name, default, volume, muted}; empty lists when there is no audio."""
    res = {"sinks": [], "sources": []}
    rc, out, _ = run(["wpctl", "status"], timeout=5)
    if rc != 0:
        return res
    section = sub = None
    for raw in out.splitlines():
        if raw and not raw[0].isspace() and not raw.startswith(("│", "├", "└")):
            section = raw.strip()
            sub = None
            continue
        if section != "Audio":
            continue
        m = re.match(r"^[\s│]*[├└]─\s+([A-Za-z ]+):\s*$", raw)
        if m:
            sub = m.group(1).strip().lower()
            continue
        if sub not in ("sinks", "sources"):
            continue
        m = _ITEM.match(re.sub(r"[│├└─]", " ", raw))
        if not m:
            continue
        item = {"id": int(m.group(2)), "name": m.group(3).strip(), "default": bool(m.group(1)),
                "volume": float(m.group(4)) if m.group(4) else None, "muted": bool(m.group(5))}
        res["sinks" if sub == "sinks" else "sources"].append(item)
    return res


def get_volume(target=SINK):
    """(level 0..1+, muted) or None."""
    rc, out, _ = run(["wpctl", "get-volume", target], timeout=3)
    m = re.search(r"([0-9.]+)", out)
    if rc != 0 or not m:
        return None
    return float(m.group(1)), "MUTED" in out


def set_volume(level, target=SINK):
    return run(["wpctl", "set-volume", "-l", "1.0", target, "%.2f" % max(0.0, min(1.0, level))], timeout=3)[0] == 0


def set_mute(muted, target=SINK):
    return run(["wpctl", "set-mute", target, "1" if muted else "0"], timeout=3)[0] == 0


def toggle_mute(target=SINK):
    return run(["wpctl", "set-mute", target, "toggle"], timeout=3)[0] == 0


def set_default(node_id):
    return run(["wpctl", "set-default", str(node_id)], timeout=3)[0] == 0
