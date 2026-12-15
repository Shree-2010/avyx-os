#!/usr/bin/env python3
"""A small GTK 4 program that draws its own title bar (client-side decorations), like a GNOME or Flatpak program does.
The lab uses it to see the window buttons that the user's GTK settings and style sheet give such programs."""
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk

def activate(app):
    win = Gtk.ApplicationWindow(application=app, title="Program with its own title bar")
    win.set_default_size(460, 280)
    win.set_titlebar(Gtk.HeaderBar())
    win.set_child(Gtk.Label(label="This window draws its own title bar (client-side decorations)."))
    win.present()

app = Gtk.Application(application_id="org.avyx.labcsd")
app.connect("activate", activate)
app.run([])
