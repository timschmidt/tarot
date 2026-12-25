#!/usr/bin/env python3
"""tarot-report against a home full of private things: none of them may be in the report,
and what helps to find a fault must be. Networks and Bluetooth devices come from
stand-ins on a private bus; this computer's own services are not asked.

    cargo build --bins
    python3 tests/report_test.py --output DIR
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import threading

import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib

NM, BLUEZ = 'org.freedesktop.NetworkManager', 'org.bluez'
XML = '''<node>
<interface name="org.freedesktop.DBus.ObjectManager"><method name="GetManagedObjects"><arg type="a{oa{sa{sv}}}" direction="out"/></method></interface>
<interface name="org.freedesktop.NetworkManager"><method name="GetDevices"><arg type="ao" direction="out"/></method></interface>
<interface name="org.freedesktop.NetworkManager.Settings"><method name="ListConnections"><arg type="ao" direction="out"/></method></interface>
<interface name="org.freedesktop.NetworkManager.Settings.Connection"><method name="GetSettings"><arg type="a{sa{sv}}" direction="out"/></method></interface>
<interface name="org.freedesktop.NetworkManager.Device.Wireless"><method name="GetAllAccessPoints"><arg type="ao" direction="out"/></method></interface>
<interface name="org.freedesktop.NetworkManager.AccessPoint"><property name="Ssid" type="ay" access="read"/></interface>
</node>'''

# Everything here must not be found in the report, in any case.
SAVED, NEAR, HEADPHONES = 'Villa Kunterbunt', 'Nachbarnetz', 'Pippis Ohren'
PERSON, NUMBER, MAIL = 'Annika Settergren', '+46 8 555 0143', 'annika@example.org'
TEXT, STRANGER, ACCOUNT = 'Wir treffen uns am Hafen', '+4915550123456', 'xmpp-konto-pippi'
PRIVATE = [SAVED, NEAR, HEADPHONES, PERSON, 'Annika', 'Settergren', NUMBER, NUMBER.replace(' ', ''), MAIL, TEXT, STRANGER,
           ACCOUNT, 'Hafen', 'org.example.Tagebuch', 'Geheimes', 'geheim.example', '6ba7b810-9dad-11d1-80b4-00c04fd430c8',
           'AA:BB:CC:00:11:22', 'AA_BB_CC_00_11_22', '192.168.7.31', 'fe80::1c2a:ff:fe00:1', '356938035643809', 'Unbekanntes Netz']

LOG = f'''{{"device":{{"codename":"test"}},"event":"session-start","scale":1.5,"session":{{"id":"c1","uid":1000}}}}
2026-12-24T21:30:00.000001Z  INFO tarot: Tarot Wayland session ready socket="wayland-1"
2026-12-24T21:30:01.000000Z  WARN tarot::network: joining {SAVED} failed error=Timeout for {NEAR.upper()}
2026-12-24T21:30:01.100000Z  WARN tarot::network: joining 'Unbekanntes Netz' failed
2026-12-24T21:30:02.000000Z  WARN tarot::bluetooth: {HEADPHONES} is gone path=/org/bluez/hci0/dev_AA_BB_CC_00_11_22
2026-12-24T21:30:02.500000Z  WARN tarot::bluetooth: AA:BB:CC:00:11:22 does not answer
2026-12-24T21:30:03.000000Z  WARN tarot::notifications: from {PERSON}: {TEXT}
2026-12-24T21:30:04.000000Z  INFO tarot::network: address 192.168.7.31 and fe80::1c2a:ff:fe00:1 for 6ba7b810-9dad-11d1-80b4-00c04fd430c8
2026-12-24T21:30:05.000000Z ERROR tarot::drm: page flip failed code=22
Phone service: no answer from {NUMBER.replace(' ', '')}, then {STRANGER}, modem 356938035643809
Browser: opening https://geheim.example/Geheimes for {MAIL}
{TEXT}
thread 'main' panicked at src/state.rs:12:5:
called `Result::unwrap()` on an `Err` value: {TEXT}
{{"code":null,"event":"compositor-exit","signal":11}}
'''


class Services:
    def __init__(self):
        self.daemon = subprocess.Popen(['dbus-daemon', '--session', '--print-address', '--nofork'], stdout=subprocess.PIPE, text=True)
        self.address = self.daemon.stdout.readline().strip()
        self.context, ready = GLib.MainContext.new(), threading.Event()
        threading.Thread(target=self.serve, args=(ready,), daemon=True).start()
        assert ready.wait(10)

    def serve(self, ready):
        self.context.push_thread_default()
        bus = Gio.DBusConnection.new_for_address_sync(
            self.address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION)
        node, root = Gio.DBusNodeInfo.new_for_xml(XML), '/org/freedesktop/NetworkManager'
        for path, name in (('/', 'org.freedesktop.DBus.ObjectManager'), (root, NM), (root+'/Settings', NM+'.Settings'),
                           (root+'/Settings/1', NM+'.Settings.Connection'), (root+'/Devices/1', NM+'.Device.Wireless'),
                           (root+'/AccessPoint/1', NM+'.AccessPoint')):
            bus.register_object(path, node.lookup_interface(name), self.method, self.get, None)
        for name in (NM, BLUEZ):
            bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'RequestName',
                          GLib.Variant('(su)', (name, 4)), None, 0, -1, None)
        ready.set()
        GLib.MainLoop.new(self.context, False).run()

    def get(self, *_):
        return GLib.Variant('ay', NEAR.encode())

    def method(self, _bus, _sender, _path, _interface, method, _parameters, invocation):
        root, text = '/org/freedesktop/NetworkManager', lambda value: GLib.Variant('s', value)
        invocation.return_value({
            'GetDevices': lambda: GLib.Variant('(ao)', ([root+'/Devices/1'],)),
            'ListConnections': lambda: GLib.Variant('(ao)', ([root+'/Settings/1'],)),
            'GetAllAccessPoints': lambda: GLib.Variant('(ao)', ([root+'/AccessPoint/1'],)),
            'GetSettings': lambda: GLib.Variant('(a{sa{sv}})', ({'connection': {'id': text(SAVED)}},)),
            'GetManagedObjects': lambda: GLib.Variant('(a{oa{sa{sv}}})', (
                {'/org/bluez/hci0/dev_AA_BB_CC_00_11_22': {BLUEZ+'.Device1': {'Alias': text(HEADPHONES)}}},)),
        }[method]())


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    root = Path(__file__).resolve().parent.parent
    program = Path(os.environ.get('TAROT_PROGRAMS', root/'target/debug'))/'tarot-report'
    home = output/'Villekulla'
    settings = (root/'tests/settings/v7.toml').read_text().replace('org.example.Mail', 'org.example.Tagebuch')
    write(home/'.config/tarot/settings.toml', settings.replace('"Work"', '"Geheimes"'))
    write(home/'.local/share/tarot-contacts/cards/1.vcf',
          f'BEGIN:VCARD\r\nVERSION:3.0\r\nFN:{PERSON}\r\nTEL:{NUMBER}\r\nEMAIL:{MAIL}\r\nEND:VCARD\r\n')
    write(home/'.local/share/tarot-messages/messages.jsonl', json.dumps(
        dict(peer=STRANGER, service='xmpp', account=ACCOUNT, text=TEXT, at='2026-12-24T20:00:00Z', outgoing=False))+'\n')
    write(home/'.local/state/tarot/sessions/session-1-1.log', LOG)
    services = Services()
    try:
        environment = dict(PATH=os.environ['PATH'], HOME=str(home), DBUS_SYSTEM_BUS_ADDRESS=services.address,
                           DBUS_SESSION_BUS_ADDRESS='unix:path=/nonexistent')
        report = output/'report.txt'
        subprocess.run([program, report], env=environment, check=True, timeout=30, stdout=subprocess.DEVNULL)
        text = report.read_text()
        found = [word for word in PRIVATE + [str(home), 'Villekulla'] if word.lower() in text.lower()]
        assert not found, f'Private: {found}'
        assert stat.S_IMODE(report.stat().st_mode) == 0o600
        for wanted in ('== Versions', '\nkernel ', 'notifications.dnd = true', 'launcher.pages = a list of 2', 'MemAvailable:',
                       'storage home', NM+' runs', 'org.neard is not there', 'no session bus', 'code=22', 'joining (private) failed',
                       'panicked at src/state.rs:12:5', 'event compositor-exit signal=11', '3 lines of other programs'):
            assert wanted in text, f'Missing: {wanted}\n{text}'
        # An existing file is never replaced; without a name the report goes to the home folder.
        assert subprocess.run([program, report], env=environment, stderr=subprocess.DEVNULL).returncode != 0
        assert report.read_text() == text
        named = subprocess.run([program], env=environment, check=True, capture_output=True, text=True).stdout.strip()
        assert Path(named).parent == home and Path(named).exists()
    finally:
        services.daemon.terminate()
        services.daemon.wait()
    shutil.rmtree(home)
    print('PASS: the report helps, and nothing private is in it')


if __name__ == '__main__':
    main()
