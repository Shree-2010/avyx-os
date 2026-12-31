"""Puts the OLD behaviour of the top bar menus back into an installed copy of the AVYX GNOME extension (for the lab only):
the items are added in a handler of 'open-state-changed', which only runs after the menu opened. GNOME never opens an empty
menu, so with this code no menu opens. Usage: gnome-lab-legacy.py <path of the installed extension.js>"""
import sys

path = sys.argv[1]
s = open(path).read()
a = s.index("            // GNOME never opens a menu that has no items.")
b = s.index("            Main.panel.addToStatusArea(`avyx-${role}`")
legacy = """            b.menu.connect('open-state-changed', (_m, open) => {
                if (open) {
                    b.menu.removeAll();
                    fill(b.menu);
                }
            });
"""
open(path, "w").write(s[:a] + legacy + s[b:])
print("legacy variant installed")
