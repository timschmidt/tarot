"""Runs inside a real Flatpak for portal_replay.py --flatpak: shows a window and asks the
portals as any app would. One line of JSON is written for each answer."""
import json
import os
import signal
import sys

import gi
gi.require_version('Gdk', '4.0')
gi.require_version('Gtk', '4.0')
from gi.repository import Gdk, GLib, Gtk
from portal_desk import PORTAL, Client


def tell(what, **fields):
    print(json.dumps(dict(what=what, **fields)), flush=True)


def inside(uri):
    """Where the sandbox has a file. The runtime folder of the test is not /run/user/UID, the
    only place where Flatpak shows the documents under the path that they have outside."""
    path = GLib.filename_from_uri(uri)[0]
    before, documents, rest = path.partition('/run/doc/')
    return '/run/flatpak/doc/'+rest if documents else path


def shown(uri):
    with open(inside(uri), 'rb') as file:
        return dict(path=inside(uri), size=len(file.read()))


def step(client, name):
    if name == 'settings':
        value = client.call(PORTAL+'Settings', 'ReadOne', GLib.Variant('(ss)', ('org.freedesktop.appearance', 'color-scheme')))
        return tell(name, result=value.unpack()[0], home=os.listdir(os.environ['HOST_HOME']) if os.path.isdir(os.environ['HOST_HOME']) else None)
    if name == 'screenshot':
        request = client.ask('Screenshot', 'Screenshot', 's', '')
    elif name == 'open':
        request = client.ask('FileChooser', 'OpenFile', 'ss', '', 'Open')
    elif name == 'save':
        request = client.ask('FileChooser', 'SaveFile', 'ss', '', 'Save', current_name=GLib.Variant('s', 'From the sandbox.txt'))
    elif name == 'camera':
        request = client.ask('Camera', 'AccessCamera', '')
    while request.answer() is None:
        GLib.usleep(50000)
    code, results = request.result
    if name == 'save' and code == 0:
        with open(inside(results['uris'][0]), 'w') as file:
            file.write('saved')
    uris = [results['uri']] if 'uri' in results else results.get('uris', [])
    tell(name, code=code, files=[shown(uri) for uri in uris])


def activate(app):
    window = Gtk.ApplicationWindow(application=app, title='Sandboxed')
    window.set_child(Gtk.Label(label='In a sandbox'))
    window.present()
    tell('window', sandbox=os.path.exists('/.flatpak-info'), display=type(Gdk.Display.get_default()).__name__)
    client = Client(os.environ['DBUS_SESSION_BUS_ADDRESS'])

    def told(*_):
        line = sys.stdin.readline().strip()
        if not line:
            app.quit()
            return False
        step(client, line)
        return True
    GLib.io_add_watch(sys.stdin.fileno(), GLib.PRIORITY_DEFAULT, GLib.IO_IN | GLib.IO_HUP, told)


signal.signal(signal.SIGTERM, signal.SIG_DFL)
app = Gtk.Application(application_id=os.environ['FLATPAK_ID'], flags=0)
app.connect('activate', activate)
app.run([])
