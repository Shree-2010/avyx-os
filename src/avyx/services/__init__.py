"""System services used by the shell and by Settings (NetworkManager, BlueZ, WirePlumber, UPower, ...).

Every function here talks to the real service. They block (they spawn a program or make a D-Bus call), so call
them through `bg()` / `run_async()` from the GTK main loop.
"""
import subprocess
import threading

from gi.repository import GLib


def run(argv, timeout=8, stdin=None):
    """(returncode, stdout, stderr); returncode 127 when the program is missing, 124 on timeout."""
    try:
        p = subprocess.run(argv, capture_output=True, text=True, timeout=timeout, input=stdin)
        return p.returncode, p.stdout, p.stderr
    except FileNotFoundError:
        return 127, "", "%s: not found" % argv[0]
    except subprocess.TimeoutExpired:
        return 124, "", "timed out"
    except OSError as e:
        return 126, "", str(e)


def bg(fn, cb=None, *args):
    """Run fn(*args) in a thread; cb(result) is called on the GTK main loop (errors become cb(None))."""
    def work():
        try:
            res = fn(*args)
        except Exception as e:                      # a failing service must never take the shell down
            print("service error in %s: %r" % (getattr(fn, "__name__", fn), e), flush=True)
            res = None
        if cb is not None:
            GLib.idle_add(lambda: (cb(res), False)[1])
    threading.Thread(target=work, daemon=True).start()


def run_async(argv, cb, timeout=25):
    """Run a command in a thread; cb(returncode, stdout, stderr) on the main loop."""
    def work():
        res = run(argv, timeout)
        GLib.idle_add(lambda: (cb(*res), False)[1])
    threading.Thread(target=work, daemon=True).start()
