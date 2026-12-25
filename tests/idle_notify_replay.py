#!/usr/bin/env python3
"""ext-idle-notify-v1 in a nested Tarot, with no idle policy configured.

    cargo build --bins --examples
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/idle_notify_replay.py --output DIR

Checked: idled after the timeout, resumed by a touch, a key and the mouse; a visible idle
inhibitor holds back only the notification that respects it; the same two events and nothing
else under the lock; and that a client that waits costs a still
session no wake-ups.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import time

from device_geometry_replay import DEVICES, Session, programs
from lock_replay import append, events
from notification_replay import await_value
from secluded import seclude
from x11_replay_input import X11Input

TIMEOUT = 1.5


def check_stillness(output, device, environment):
    """A session of its own: the synthetic locker and app ask for their orders all the time."""
    with Session(output/'still.log', device) as tarot:
        def woken():
            """How often the main thread slept in three seconds after it settled."""
            path = Path('/proc')/str(tarot.process.pid)/'status'
            count = lambda: int(re.search(r'^voluntary_ctxt_switches:\s+(\d+)', path.read_text(), re.M)[1])
            time.sleep(TIMEOUT+1)
            before = count()
            time.sleep(3)
            return count()-before

        env = dict(environment, WAYLAND_DISPLAY=tarot.request('status')['wayland_display'])
        with (output/'still-probe.log').open('w') as log:
            probe = subprocess.Popen([programs()/'examples/idle-notify-probe', str(int(TIMEOUT*1000))],
                                     env=env, stdout=log, stderr=subprocess.STDOUT)
            try:
                times = woken()
            finally:
                probe.terminate()
                probe.wait(timeout=5)
        assert (output/'still-probe.log').read_text().count('idled') == 2
        assert times <= 3, times


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    clients_env = seclude(output)
    examples = programs()/'examples'
    device = DEVICES['unihertz-jellystar']
    results, clients, logs = {}, [], []
    orders, locker, report = output/'orders.jsonl', output/'locker.jsonl', output/'app.jsonl'
    locker_orders = output/'locker-orders.jsonl'
    orders.write_text('')
    locker_orders.write_text('')
    arguments = ['--lock-client', examples/'lock-probe', '--lock-probe-unlocked-start']
    for part in ('--role', 'locker', '--report', locker, '--commands', locker_orders):
        arguments.append(f'--lock-client-arg={part}')

    check_stillness(output, device, clients_env)
    results['a client that waits wakes nobody'] = True
    with Session(output/'tarot.log', device, *arguments, seconds=120) as tarot:
        x11 = X11Input(tarot.process.pid)
        await_value(x11.find, bool)
        env = dict(clients_env, WAYLAND_DISPLAY=tarot.request('status')['wayland_display'])

        def start(name, *command):
            logs.append((output/f'{name}.log').open('w'))
            clients.append(subprocess.Popen(command, env=env, stdout=logs[-1], stderr=subprocess.STDOUT))

        def heard():
            lines = (output/'probe.log').read_text().splitlines()
            return [(e['kind'], e['event']) for e in map(json.loads, lines)][1:]

        def expect(*wanted, since, seconds=8):
            """Exactly these events, in any order."""
            try:
                found = await_value(lambda: heard()[since:], lambda es: len(es) >= len(wanted), seconds=seconds)
            except AssertionError as error:
                raise AssertionError(wanted, heard()[since:]) from error
            assert sorted(found) == sorted(wanted), (wanted, found)
            return since+len(wanted)

        both = lambda event: (('idle', event), ('input', event))

        def touch():
            tarot.request('touch', phase='down', x=160, y=200)
            tarot.request('touch', phase='up')

        def key():
            x11.focus()
            x11.key('a')

        try:
            assert tarot.request('status')['lock']['idle']['policy'] is None
            start('probe', examples/'idle-notify-probe', str(int(TIMEOUT*1000)))
            await_value(lambda: (output/'probe.log').read_text(), bool)
            seen = expect(*both('idled'), since=0)
            results['idle after the timeout'] = True

            for name, act in (('touch', touch), ('mouse', lambda: x11.move(200, 300)), ('key', key)):
                act()
                seen = expect(*both('resumed'), since=seen, seconds=2)
                began = time.monotonic()
                seen = expect(*both('idled'), since=seen)
                assert time.monotonic()-began > TIMEOUT/2, 'idle at once'
                results[f'{name} resumes'] = True

            # Constant use: no event at all, though the timer has run out several times.
            for _ in range(18):
                touch()
                time.sleep(TIMEOUT/6)
            seen = expect(*both('resumed'), since=seen)
            seen = expect(*both('idled'), since=seen)
            results['constant use is not idle'] = True

            tarot.request('home')
            start('app', examples/'lock-probe', '--role', 'app', '--report', report, '--commands', orders)
            tarot.until(lambda s: isinstance(s['view'], dict) and s['presentation']['windows'])
            append(orders, 'inhibit')
            seen = expect(('idle', 'resumed'), since=seen)
            time.sleep(TIMEOUT*2)
            assert len(heard()) == seen, heard()[seen:]
            touch()
            seen = expect(('input', 'resumed'), since=seen)
            seen = expect(('input', 'idled'), since=seen)
            append(orders, 'uninhibit')
            seen = expect(('idle', 'idled'), since=seen)
            results['a visible inhibitor holds back one of the two'] = True

            append(locker_orders, 'lock')
            tarot.until(lambda s: s['lock']['phase'] == 'Locked')
            time.sleep(TIMEOUT*2)
            seen = len(heard())
            assert heard()[-1][1] == 'idled', heard()
            x11.move(100, 200)
            seen = expect(*both('resumed'), since=seen)
            seen = expect(*both('idled'), since=seen)
            assert {event for _, event in heard()} == {'idled', 'resumed'}
            results['under the lock'] = True
        finally:
            for client in clients:
                client.terminate()
                client.wait(timeout=5)
            for log in logs:
                log.close()
            x11.close()
            (output/'results.json').write_text(json.dumps(results, indent=2)+'\n')
    print('PASS:', ', '.join(results))


if __name__ == '__main__':
    main()
