#!/usr/bin/env python3
"""Airplane mode in a nested Tarot, against stand-ins for NetworkManager, BlueZ and
ModemManager on a private bus. No radio of this computer is touched.

    cargo build --bins
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/airplane_replay.py --output DIR

Checked: all radios go off, and only those that were on come back; a radio that does not
obey is named; airplane mode outlasts a restart, after which the radios are on again and
must go off again.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import threading
import time

import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib

from device_geometry_replay import DEVICES, Session
from notification_replay import await_value
from x11_replay_input import X11Input

NM, BLUEZ, MM = 'org.freedesktop.NetworkManager', 'org.bluez', 'org.freedesktop.ModemManager1'
XML = '''<node>
<interface name="org.freedesktop.DBus.ObjectManager"><method name="GetManagedObjects"><arg type="a{oa{sa{sv}}}" direction="out"/></method></interface>
<interface name="org.freedesktop.NetworkManager">
 <property name="WirelessEnabled" type="b" access="readwrite"/><property name="WwanEnabled" type="b" access="readwrite"/></interface>
<interface name="org.bluez.Adapter1"><property name="Powered" type="b" access="readwrite"/></interface>
<interface name="org.freedesktop.ModemManager1.Modem">
 <method name="Enable"><arg type="b" direction="in"/></method><method name="SetPowerState"><arg type="u" direction="in"/></method>
 <property name="State" type="i" access="read"/><property name="PowerState" type="u" access="read"/></interface>
</node>'''


class Radios:
    def __init__(self):
        self.wifi, self.wwan, self.bluetooth, self.modem, self.stubborn = True, True, False, True, False
        self.daemon = subprocess.Popen(['dbus-daemon', '--session', '--print-address', '--nofork'], stdout=subprocess.PIPE, text=True)
        self.address = self.daemon.stdout.readline().strip()
        self.context, ready = GLib.MainContext.new(), threading.Event()
        threading.Thread(target=self.serve, args=(ready,), daemon=True).start()
        assert ready.wait(10)

    def serve(self, ready):
        self.context.push_thread_default()
        self.bus = Gio.DBusConnection.new_for_address_sync(
            self.address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION)
        node = Gio.DBusNodeInfo.new_for_xml(XML)
        objects = 'org.freedesktop.DBus.ObjectManager'
        for path, name in (('/org/freedesktop/NetworkManager', NM), ('/', objects), ('/org/bluez/hci0', BLUEZ+'.Adapter1'),
                           ('/org/freedesktop/ModemManager1', objects), ('/org/freedesktop/ModemManager1/Modem/7', MM+'.Modem')):
            self.bus.register_object(path, node.lookup_interface(name), self.method, self.get, self.set)
        for name in (NM, BLUEZ, MM):
            self.bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'RequestName',
                               GLib.Variant('(su)', (name, 4)), None, 0, -1, None)
        self.loop = GLib.MainLoop.new(self.context, False)
        ready.set()
        self.loop.run()

    def get(self, _bus, _sender, _path, _interface, name):
        return {'WirelessEnabled': GLib.Variant('b', self.wifi), 'WwanEnabled': GLib.Variant('b', self.wwan),
                'Powered': GLib.Variant('b', self.bluetooth), 'State': GLib.Variant('i', 8 if self.modem else 3),
                'PowerState': GLib.Variant('u', 3 if self.modem else 2)}[name]

    def set(self, _bus, _sender, _path, _interface, name, value):
        setattr(self, {'WirelessEnabled': 'wifi', 'WwanEnabled': 'wwan', 'Powered': 'bluetooth'}[name], value.unpack())
        return True

    def method(self, _bus, _sender, path, _interface, method, parameters, invocation):
        if method == 'GetManagedObjects':
            found = ({'/org/bluez/hci0': {BLUEZ+'.Adapter1': {'Powered': self.get(*[None]*4, 'Powered')}}} if path == '/' else
                     {'/org/freedesktop/ModemManager1/Modem/7': {MM+'.Modem': {key: self.get(*[None]*4, key) for key in ('State', 'PowerState')}}})
            invocation.return_value(GLib.Variant('(a{oa{sa{sv}}})', (found,)))
            return
        value = parameters.unpack()[0]
        if self.stubborn:
            invocation.return_dbus_error(MM+'.Error.Core.Unsupported', 'Not supported')
            return
        if method == 'Enable' and value:
            self.modem = True
        elif method == 'SetPowerState' and value == 2:
            self.modem = False
        invocation.return_value(None)

    def on(self):
        return self.wifi, self.bluetooth, self.modem


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    device = DEVICES['unihertz-jellystar']
    radios = Radios()
    record = output/'state/tarot/airplane-mode.json'
    os.environ.update(HOME=str(output), XDG_STATE_HOME=str(output/'state'), DBUS_SESSION_BUS_ADDRESS=radios.address)

    def settled(on, trouble=None):
        return lambda s: s['airplane'] == dict(available=True, on=on, pending=None, trouble=trouble)

    def session(name):
        return Session(output/f'{name}.log', device, '--system-services', '--platform-bus', radios.address)

    try:
        with session('first') as tarot:
            mouse = X11Input(tarot.process.pid)
            await_value(mouse.find, bool)
            mouse.focus()

            def capture(name):
                time.sleep(.6)
                path = output/f'{name}.png'
                tarot.request('capture', path=str(path))
                tarot.until(lambda s: path.exists() and not s['capture_pending'])

            def press():
                """Airplane mode is the fourth row of the device menu."""
                if not tarot.request('status')['system_menu_open']:
                    mouse.move(device['width']-20, 12)
                    mouse.button(True)
                    time.sleep(.08)
                    mouse.button(False)
                    tarot.until(lambda s: s['system_menu_open'])
                    time.sleep(.5)
                for _ in range(4 if tarot.request('status')['top_menu']['selected'] is None else 0):
                    mouse.key('Down')
                    time.sleep(.05)
                mouse.key('Return')

            tarot.until(settled(False))
            assert radios.on() == (True, False, True)
            press()
            tarot.until(settled(True))
            assert radios.on() == (False, False, False) and not radios.wwan and record.exists()
            assert tarot.request('status')['system_menu_open'], 'The menu stays to show the result'
            capture('on')
            press()
            tarot.until(settled(False))
            assert radios.on() == (True, False, True) and radios.wwan and not record.exists()
            # A modem that was off stays off, and mobile data stays allowed.
            radios.modem = False
            press()
            tarot.until(settled(True))
            press()
            tarot.until(settled(False))
            assert radios.on() == (True, False, False) and radios.wwan
            radios.modem = True
            radios.stubborn = True
            press()
            tarot.until(settled(True, 'Mobile network still on'), seconds=20)
            capture('trouble')
            radios.stubborn = False
            press()
            tarot.until(settled(True), seconds=20)
            assert radios.on() == (False, False, False)
            mouse.close()
        # The phone starts again, and its radios with it.
        radios.wifi = radios.bluetooth = radios.modem = True
        with session('second') as tarot:
            tarot.until(settled(True))
            assert radios.on() == (False, False, False)
    finally:
        radios.daemon.terminate()
        radios.daemon.wait()
    (output/'result.json').write_text(json.dumps({'passed': True})+'\n')
    print('PASS: airplane mode')


if __name__ == '__main__':
    main()
