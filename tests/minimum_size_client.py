#!/usr/bin/env python3
"""A GTK 4 window that cannot be small, for minimum_size_replay.py. Reports as JSON lines.

A coloured button in each corner, a wide middle, and a menu near the right edge whose only
item is bright.
"""
import argparse
import json

import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gdk, GLib, Gtk

parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
parser.add_argument('--report', required=True)
parser.add_argument('--width', type=int, required=True)
parser.add_argument('--height', type=int, required=True)
parser.add_argument('--fixed', action='store_true', help='Not resizable at all')
parser.add_argument('--colours', type=json.loads, required=True)
options = parser.parse_args()
report = open(options.report, 'a', buffering=1)


def say(event, **fields):
    report.write(json.dumps(dict(event=event, **fields))+'\n')


def button(name):
    made = Gtk.Button(name=name)
    made.set_size_request(60, 40)
    made.connect('clicked', lambda _: say('clicked', name=name))
    return made


def activate(app):
    css = Gtk.CssProvider()
    css.load_from_string('window { background: #808080; border-radius: 0 } button { border-radius: 0; min-height: 0; padding: 0; border: 0 }' + ''.join(
        f'#{name} {{ background: {colour}; }}' for name, colour in options.colours.items()))
    Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, 800)
    window = Gtk.ApplicationWindow(application=app, title='Wide', resizable=not options.fixed)
    window.set_titlebar(Gtk.Box(visible=False))
    column = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    column.set_size_request(options.width, options.height)
    for edge in ('top', 'bottom'):
        row = Gtk.CenterBox()
        row.set_start_widget(button(edge+'left'))
        row.set_end_widget(button(edge+'right'))
        if edge == 'bottom':
            popover = Gtk.Popover(child=button('item'), autohide=True)
            menu = Gtk.MenuButton(label='Menu', popover=popover, halign=Gtk.Align.END, valign=Gtk.Align.CENTER, vexpand=True)
            popover.connect('map', lambda _: say('menu'))
            column.append(menu)
        column.append(row)
    window.set_child(column)
    tap = Gtk.GestureClick(propagation_phase=Gtk.PropagationPhase.CAPTURE)
    tap.connect('pressed', lambda _g, _n, x, y: say('pressed', x=x, y=y))
    column.add_controller(tap)
    window.present()

    last = []

    def size():
        now = [column.get_width(), column.get_height()]
        if now != last:
            last[:] = now
            say('size', width=now[0], height=now[1])
        return True
    GLib.timeout_add(100, size)


app = Gtk.Application(application_id='org.tarot.Wide')
app.connect('activate', activate)
app.run([])
