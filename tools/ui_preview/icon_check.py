"""Run inside the UI-preview session: is the AVYX Aura theme selected, and does GTK resolve and load its icons?"""
import glob
import os
import sys

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gtk  # noqa: E402

from avyx import theme  # noqa: E402

Gtk.init()
theme.apply_icon_theme()
disp = Gdk.Display.get_default()
it = Gtk.IconTheme.get_for_display(disp)
sel = Gtk.Settings.get_default().get_property("gtk-icon-theme-name")
root = os.path.join(os.environ["AVYX_ICON_PATH"], "AVYX-Aura")
names = sorted(os.path.basename(p)[:-4] for p in glob.glob(root + "/scalable/*/*.svg"))
missing, wrong, unloadable = [], [], []
for n in names:
    if not it.has_icon(n):
        missing.append(n)
        continue
    p = it.lookup_icon(n, None, 64, 1, Gtk.TextDirection.NONE, 0)
    f = p.get_file().get_path() if p.get_file() else ""
    if "AVYX-Aura" not in f:
        wrong.append("%s -> %s" % (n, f))
    if p.get_intrinsic_width() <= 0:
        unloadable.append(n)
print("selected theme:", sel)
print("theme icons: %d, found by GTK: %d, missing: %s" % (len(names), len(names) - len(missing), missing or "none"))
print("resolved outside AVYX-Aura: %s" % (wrong or "none"))
print("failed to load: %s" % (unloadable or "none"))
excluded = [n for n in ("avyx-finder", "avyx-photos") if os.path.exists(root + "/scalable/apps/%s.svg" % n)]
print("excluded icons present in theme: %s" % (excluded or "none"))
ok = sel == "AVYX-Aura" and not missing and not wrong and not unloadable and not excluded
print("RESULT:", "PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
