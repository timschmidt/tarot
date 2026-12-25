#!/usr/bin/env python3
"""Helpers that crash start again, soon at first and then ever later, and stop trying
in the end; and the phone service ends with its login. The lock screen's own crashes are
in lock_policy_replay.py and locker_session_replay.py.

    cargo build --workspace --bins
    python3 tests/with_xvfb.py --log FILE -- python3 tests/supervision_replay.py --output DIR
"""
import argparse
import os
from pathlib import Path
import signal
import subprocess
import threading
import time

import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib

from device_geometry_replay import DEVICES, Session, programs
from notification_replay import await_value

LOGIN = '''<node><interface name="org.freedesktop.login1.Manager">
<method name="GetSession"><arg type="s" direction="in"/><arg type="o" direction="out"/></method>
<signal name="SessionRemoved"><arg type="s"/><arg type="o"/></signal>
</interface></node>'''


class Bus:
    """A private bus, on which sessions c1 and c2 are logged in."""

    def __init__(self):
        self.daemon = subprocess.Popen(['dbus-daemon', '--session', '--print-address', '--nofork'],
                                       stdout=subprocess.PIPE, text=True)
        self.address = self.daemon.stdout.readline().strip()
        self.context, ready = GLib.MainContext.new(), threading.Event()
        threading.Thread(target=self.serve, args=(ready,), daemon=True).start()
        assert ready.wait(10)

    def serve(self, ready):
        self.context.push_thread_default()
        self.bus = Gio.DBusConnection.new_for_address_sync(
            self.address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION)
        self.bus.set_exit_on_close(False)
        self.bus.register_object('/org/freedesktop/login1', Gio.DBusNodeInfo.new_for_xml(LOGIN).interfaces[0],
                                 self.method, None, None)
        self.bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'RequestName',
                           GLib.Variant('(su)', ('org.freedesktop.login1', 4)), None, 0, -1, None)
        ready.set()
        GLib.MainLoop.new(self.context, False).run()

    def method(self, _bus, _sender, _path, _interface, _method, parameters, invocation):
        name = parameters.unpack()[0]
        if name in ('c1', 'c2'):
            invocation.return_value(GLib.Variant('(o)', ('/org/freedesktop/login1/session/'+name,)))
        else:
            invocation.return_dbus_error('org.freedesktop.login1.NoSuchSession', name)

    def removed(self, name):
        self.bus.emit_signal(None, '/org/freedesktop/login1', 'org.freedesktop.login1.Manager', 'SessionRemoved',
                             GLib.Variant('(so)', (name, '/org/freedesktop/login1/session/'+name)))

    def close(self):
        self.daemon.kill()
        self.daemon.wait()


def service(output, bus, login='c1', **more):
    environment = dict(os.environ, DBUS_SESSION_BUS_ADDRESS=bus.address, DBUS_SYSTEM_BUS_ADDRESS=bus.address,
                       TAROT_MODEM_BUS=bus.address, XDG_SESSION_ID=login, HOME=str(output),
                       XDG_DATA_HOME=str(output/'data'), XDG_CACHE_HOME=str(output/'cache'), **more)
    log = output/f'service-{time.monotonic_ns()}.log'
    process = subprocess.Popen([programs()/'tarot-apps', 'service'], env=environment, stderr=log.open('w'))
    time.sleep(2.5)
    return process, log


def ends_with_its_login(output):
    login, desktop = Bus(), Bus()
    # Both are found under one address here, so the session bus stands for either.
    process, log = service(output, login)
    assert process.poll() is None, log.read_text()
    login.removed('c2')
    time.sleep(1)
    assert process.poll() is None, 'Another login ended, not this one'
    login.removed('c1')
    assert process.wait(timeout=5) == 0
    assert 'the session has ended' in log.read_text()

    process, log = service(output, login, login='c9')
    assert process.wait(timeout=5) == 0, 'The login was over already'

    process, log = service(output, desktop)
    assert process.poll() is None, log.read_text()
    desktop.close()
    assert process.wait(timeout=5) == 0
    assert 'bus is gone' in log.read_text()
    login.close()


def chat_helper(output):
    """Fails each time: a few tries, further and further apart, and then rest."""
    starts, helper = output/'starts', output/'failing-helper'
    helper.write_text(f'#!/bin/sh\ndate +%s.%N >> {starts}\nexit 1\n')
    helper.chmod(0o755)
    bus = Bus()
    process, _ = service(output, bus, TAROT_PURPLE=str(helper))
    try:
        time.sleep(12)
        times = [float(line) for line in starts.read_text().split()]
        assert len(times) == 6, times
        waits = [later-earlier for earlier, later in zip(times, times[1:])]
        assert all(later > earlier*1.4 for earlier, later in zip(waits, waits[1:])), waits
        assert process.poll() is None
    finally:
        process.kill()
        process.wait()
        bus.close()


def keyboard(output):
    """Killed again and again: replaced five times, then left, and the shell goes on."""
    with Session(output/'keyboard.log', DEVICES['unihertz-jellystar'], '--input-method', programs()/'tarot-keyboard',
                 seconds=120) as session:
        waits = []
        for _ in range(5):
            status = session.until(lambda s: s['input_method']['pid'])['input_method']
            os.kill(status['pid'], signal.SIGKILL)
            killed = time.monotonic()
            session.until(lambda s: s['input_method']['pid'] not in (None, status['pid']))
            waits.append(time.monotonic()-killed)
        assert waits[-1] > 3.5 and waits[-1] > waits[0]*4, waits
        last = session.request('status')['input_method']['pid']
        os.kill(last, signal.SIGKILL)
        given_up = session.until(lambda s: s['input_method']['consecutive_failures'] == 6)['input_method']
        assert not given_up['restart_pending'] and given_up['error'], given_up
        session.request('launcher')
        session.until(lambda s: s['view'] == 'Launcher')


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(mode=0o700, parents=True)
    for check in (ends_with_its_login, chat_helper, keyboard):
        check(output)
        print('PASS', check.__name__.replace('_', ' '), flush=True)


if __name__ == '__main__':
    main()
