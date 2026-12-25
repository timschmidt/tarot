#!/usr/bin/env python3
"""A GTK app for portal_replay.py: one plain and one password field. SIGUSR1 focuses the
password field, SIGUSR2 the button, where nothing is typed."""
import signal
import sys

import gi
gi.require_version('Gtk', '4.0')
from gi.repository import GLib, Gtk


def activate(app):
    window = Gtk.ApplicationWindow(application=app, title='Notes')
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12, margin_top=24, margin_start=12, margin_end=12)
    button, password = Gtk.Button(label='Upper left is up'), Gtk.Entry(visibility=False, input_purpose=Gtk.InputPurpose.PASSWORD)
    button.set_halign(Gtk.Align.START)
    for part in (button, Gtk.Entry(placeholder_text='Plain'), password):
        box.append(part)
    window.set_child(box)
    window.present()
    button.grab_focus()
    for number, target in ((signal.SIGUSR1, password), (signal.SIGUSR2, button)):
        GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, number, lambda target: target.grab_focus() or True, target)


app = Gtk.Application(application_id=sys.argv[1], flags=0)
app.connect('activate', activate)
app.run([])
