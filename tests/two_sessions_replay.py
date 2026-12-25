#!/usr/bin/env python3
"""Two nested sessions of one user on one message bus, each with its own app.

    cargo build --bins --examples
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/two_sessions_replay.py --output DIR

The first keeps the notifications and the bus's environment. The second does not wake up to
ask for them, and gets them when the first ends. The lock of one does not touch the other,
and the end of one leaves the other's app running.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time

from device_geometry_replay import DEVICES, Session, programs
from notification_replay import await_value
from protocols_replay import HERE, Client
from secluded import seclude


def sleeps(process):
    """How often the two notification threads went to sleep."""
    for task in Path(f'/proc/{process.pid}/task').iterdir():
        if (task/'comm').read_text().strip().startswith(('tarot-notif', 'notification')):
            for line in (task/'status').read_text().splitlines():
                if line.startswith('voluntary_ctxt_switches'):
                    yield task.name, int(line.split()[1])


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    environment = seclude(output)
    results, clients = {}, []

    # A service that the bus starts writes down which session it would show itself in.
    started = output/'started'
    script = output/'service.sh'
    script.write_text(f'#!/bin/sh\necho "$WAYLAND_DISPLAY" > "{started}.new"\nmv "{started}.new" "{started}"\nexit 1\n')
    script.chmod(0o755)
    services = output/'services'
    services.mkdir()
    (services/'test.tarot.Where.service').write_text(f'[D-BUS Service]\nName=test.tarot.Where\nExec={script}\n')
    configuration = output/'bus.conf'
    configuration.write_text((HERE/'native_menu_session.conf').read_text().replace(
        '<listen>', f'<servicedir>{services}</servicedir>\n  <listen>'))
    bus = subprocess.Popen(['dbus-daemon', f'--config-file={configuration}', '--nofork', '--print-address'],
                           stdout=subprocess.PIPE, text=True)
    environment['DBUS_SESSION_BUS_ADDRESS'] = os.environ['DBUS_SESSION_BUS_ADDRESS'] = bus.stdout.readline().strip()

    def started_in():
        started.unlink(missing_ok=True)
        # The script fails, so the call fails; only the start matters.
        subprocess.run(['gdbus', 'call', '--session', '--timeout', '5', '--dest', 'org.freedesktop.DBus',
                        '--object-path', '/org/freedesktop/DBus',
                        '--method', 'org.freedesktop.DBus.StartServiceByName', 'test.tarot.Where', '0'],
                       capture_output=True, timeout=10)
        return await_value(lambda: started.read_text().strip() if started.exists() else '', bool)

    def session(name):
        orders = output/f'{name}-locker-orders.jsonl'
        orders.write_text('')
        arguments = ['--notifications', '--publish-session-environment',
                     '--lock-client', programs()/'examples/lock-probe', '--lock-probe-unlocked-start']
        for part in ('--role', 'locker', '--report', output/f'{name}-locker.jsonl', '--commands', orders):
            arguments.append(f'--lock-client-arg={part}')
        return Session(output/f'{name}.log', DEVICES['unihertz-jellystar'], *arguments, seconds=200), orders

    def notifies(tarot, available):
        tarot.until(lambda s: s['notifications']['available'] is available
                    and (available or s['notifications']['error']))

    try:
        one, orders = session('one')
        with one:
            notifies(one, True)
            two, _ = session('two')
            with two:
                notifies(two, False)
                first, second = (s.request('status')['wayland_display'] for s in (one, two))
                assert first != second
                assert started_in() == first
                time.sleep(2)  # They still hear of the call above.
                before = dict(sleeps(two.process))
                assert len(before) == 2, before
                time.sleep(9)
                assert dict(sleeps(two.process)) == before, (before, dict(sleeps(two.process)))
                notifies(one, True)
                results['the first keeps notifications, the second waits asleep'] = True

                for tarot, name in ((one, 'first'), (two, 'second')):
                    clients.append(Client(tarot, output, environment, name))
                    tarot.until(lambda s: [c['title'] for c in s['cards']] == [name])
                results['each app in its own session'] = True

                with orders.open('a') as file:
                    file.write('{"action": "lock"}\n')
                one.until(lambda s: s['lock']['phase'] == 'Locked')
                status = two.request('status')
                assert status['lock']['phase'] == 'Unlocked' and len(status['cards']) == 1, status['lock']
                count = len(clients[1].events('tap'))
                two.request('touch', phase='down', x=160, y=280)
                time.sleep(.05)
                two.request('touch', phase='up')
                clients[1].wait('tap', count+1)
                results['one locks alone'] = True

                one.process.terminate()
                one.process.wait(timeout=5)
                notifies(two, True)
                assert started_in() == second
                assert clients[1].process.poll() is None and len(two.request('status')['cards']) == 1
                results['the second takes over when the first ends'] = True
    finally:
        for client in clients:
            client.close()
        bus.terminate()
        bus.wait(timeout=5)
        (output/'results.json').write_text(json.dumps(results, indent=2)+'\n')
    print('PASS:', ', '.join(results))


if __name__ == '__main__':
    main()
