#!/usr/bin/env python3
"""A GTK 4 window that does what it is told, for protocols_replay.py.

Orders are JSON lines in a file, reports are JSON lines in another one.
"""
import argparse
import json

import gi
gi.require_version('Gtk', '4.0')
gi.require_version('Gdk', '4.0')
gi.require_version('GdkWayland', '4.0')
from gi.repository import Gdk, GdkWayland, Gio, GLib, Gtk  # noqa: F401 (GdkWayland adds methods)

parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
parser.add_argument('--name', required=True)
parser.add_argument('--report', required=True)
parser.add_argument('--orders', required=True)
parser.add_argument('--parent', help='The exported handle of another app\'s window')
options = parser.parse_args()
report = open(options.report, 'a', buffering=1)
orders = open(options.orders)


def say(event, **fields):
    report.write(json.dumps(dict(event=event, **fields))+'\n')


class Client:
    def __init__(self, app):
        self.window = Gtk.ApplicationWindow(application=app, title=options.name)
        self.label = Gtk.Label(label=options.name)
        self.window.set_child(self.label)
        tap = Gtk.GestureClick(button=0)
        tap.connect('pressed', self.tapped)
        self.label.add_controller(tap)
        self.on_tap = None
        if options.parent:
            self.window.set_default_size(200, 120)
            self.window.realize()
            say('transient', accepted=self.window.get_surface().set_transient_for_exported(options.parent))
        self.window.connect('notify::is-active', lambda *_: say('active', active=self.window.is_active()))
        self.window.present()
        GLib.timeout_add(20, self.obey)
        say('ready')

    def token(self):
        context = Gdk.Display.get_default().get_app_launch_context()
        info = Gio.AppInfo.create_from_commandline('true', options.name, Gio.AppInfoCreateFlags.NONE)
        return context.get_startup_notify_id(info, [])

    def tapped(self, gesture, _count, _x, _y):
        if gesture.get_current_button() == 2:
            Gdk.Display.get_default().get_primary_clipboard().read_text_async(None, self.pasted)
        elif self.on_tap == 'token':
            say('token', token=self.token())
        else:
            say('tap')

    def pasted(self, clipboard, result):
        try:
            say('pasted', text=clipboard.read_text_finish(result))
        except GLib.Error as error:
            say('pasted', text=None, error=error.message)

    def obey(self):
        for line in orders.readlines():
            order = json.loads(line)
            do = order['do']
            if do == 'on-tap':
                self.on_tap = order['what']
            elif do == 'token':
                say('token', token=self.token())
            elif do == 'present':
                self.window.set_startup_id(order['token'])
                self.window.present()
            elif do == 'export':
                self.window.get_surface().export_handle(lambda _surface, handle, *_: say('exported', handle=handle))
            elif do == 'select':
                Gdk.Display.get_default().get_primary_clipboard().set(order['text'])
            elif do == 'notify':
                self.notify(order['summary'])
            say('done', do=do)
        return True

    def notify(self, summary):
        """As a program that knows nothing of its toolkit's help: token first, then action."""
        bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        name, path = 'org.freedesktop.Notifications', '/org/freedesktop/Notifications'
        tokens = {}

        def heard(_bus, _sender, _path, _interface, signal, body):
            ident, value = body.unpack()
            if signal == 'ActivationToken':
                tokens[ident] = value
            elif signal == 'ActionInvoked':
                say('invoked', token=tokens.get(ident))
                self.window.set_startup_id(tokens.get(ident, ''))
                self.window.present()
        bus.signal_subscribe(name, name, None, path, None, Gio.DBusSignalFlags.NONE, heard)
        ident = bus.call_sync(name, path, name, 'Notify', GLib.Variant(
            '(susssasa{sv}i)', (options.name, 0, '', summary, '', ['default', 'Open'], {}, 0)),
            None, Gio.DBusCallFlags.NONE, 5000, None).unpack()[0]
        say('notified', id=ident)


app = Gtk.Application(application_id=f'org.tarot.Protocols.{options.name}', flags=Gio.ApplicationFlags.NON_UNIQUE)
app.connect('activate', lambda app: setattr(app, 'client', Client(app)))
app.run([])
