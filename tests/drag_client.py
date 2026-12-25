#!/usr/bin/env python3
"""A GTK 4 window with an item to drag and a place to drop, for drag_replay.py.

Writes one JSON line for everything it experiences. The upper half is the item, the lower
half the place.
"""
import argparse
import json
import os

import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gdk, GLib, GObject, Gtk

parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
parser.add_argument('--name', required=True)
parser.add_argument('--report', required=True)
parser.add_argument('--die-on-drag', action='store_true', help='Exit abruptly a moment after a drag starts')
options = parser.parse_args()
report = open(options.report, 'a', buffering=1)


def say(event, **fields):
    report.write(json.dumps(dict(event=event, **fields))+'\n')


def activate(app):
    window = Gtk.ApplicationWindow(application=app, title=options.name)
    window.set_titlebar(Gtk.Box(visible=False))
    column = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, homogeneous=True)
    item = Gtk.Label(label=f'Item of {options.name}')
    place = Gtk.Label(label=f'Drop on {options.name}')
    column.append(item)
    column.append(place)
    window.set_child(column)

    source = Gtk.DragSource(actions=Gdk.DragAction.COPY)
    source.connect('prepare', lambda *_: Gdk.ContentProvider.new_for_value(f'text from {options.name}'))

    def begin(source, _drag):
        say('begin')
        source.set_icon(Gtk.WidgetPaintable.new(place), 40, 20)
        if options.die_on_drag:
            GLib.timeout_add(600, lambda: os._exit(0))

    source.connect('drag-begin', begin)
    source.connect('drag-cancel', lambda _s, _d, reason: say('cancel', reason=reason.value_nick) or False)
    source.connect('drag-end', lambda _s, _d, delete: say('end', delete=delete))
    item.add_controller(source)

    target = Gtk.DropTarget.new(GObject.TYPE_STRING, Gdk.DragAction.COPY)
    target.connect('enter', lambda _t, x, y: (say('enter', x=x, y=y), Gdk.DragAction.COPY)[1])
    target.connect('motion', lambda _t, x, y: (say('motion', x=x, y=y), Gdk.DragAction.COPY)[1])
    target.connect('leave', lambda _t: say('leave'))
    target.connect('drop', lambda _t, value, x, y: (say('drop', value=value, x=x, y=y), True)[1])
    place.add_controller(target)

    tap = Gtk.GestureClick()
    tap.connect('released', lambda _g, _n, x, y: say('tap', x=x, y=y))
    place.add_controller(tap)
    window.present()
    GLib.timeout_add(500, lambda: say('size', width=column.get_width(), height=column.get_height()) or False)


app = Gtk.Application(application_id=f'org.tarot.Drag.{options.name}')
app.connect('activate', activate)
app.run([])
