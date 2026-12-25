#!/usr/bin/env python3
"""Days of use in minutes: apps come and go, menus open, the session locks and unlocks,
the screen turns, helpers crash and start again. After each round, what every Tarot
program holds is measured at rest on the home screen; the trend must be flat.

On a computer, with debug binaries, on a private X server and buses:

    cargo build --workspace --bins --examples
    python3 tests/with_xvfb.py --log FILE -- python3 tests/endurance_replay.py --output DIR

On a phone, as root, during a `tarot-session --diagnostics` login that is unlocked and
in portrait, with the account's password on standard input. The phone must be charging
and nobody may touch it. It stays unlocked on its home screen:

    python3 endurance_replay.py --control /run/user/UID/tarot-session-*/control.sock --rounds 100 --output DIR
"""
import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import time

from footprint import processes, sample
from notification_replay import await_value
from phone_gesture_replay import request

PAGES = ('Device', 'Power', 'Wifi', 'Audio', 'Bluetooth')
# Growth in one round that is still taken for noise. A round opens seven apps.
LIMITS = dict(private_kib=60, shared_kib=20, files=.05, threads=.05, textures=.05)
# The first rounds of a program fill its caches.
WARM_UP = 5
# Freed memory goes back to the system now and then, some of it tens of MiB at once. Of so
# many rounds the lowest value counts: what never goes back is a leak.
BLOCK = 10


def trend(runs):
    """Growth a round, over several runs of one program that each begin anew."""
    above = below = 0
    for points in runs:
        points = points[WARM_UP:]
        lowest = [(points[at][0], min(value for _, value in points[at:at+BLOCK]))
                  for at in range(0, len(points)-BLOCK+1, BLOCK)]
        if len(lowest) < 2:
            continue
        x_mean = sum(x for x, _ in lowest)/len(lowest)
        y_mean = sum(y for _, y in lowest)/len(lowest)
        above += sum((x-x_mean)*(y-y_mean) for x, y in lowest)
        below += sum((x-x_mean)**2 for x, _ in lowest)
    return above/below if below else None


class Nested:
    """A session of our own, with a lock client that unlocks on command."""

    def __init__(self, output, seconds):
        from device_geometry_replay import DEVICES, Session, programs
        from modem_fixture import ModemFixture
        import tarot_apps_home
        self.output = output
        tarot_apps_home.prepare(output)
        self.modem = ModemFixture()
        self.modem.__enter__()
        os.environ.update(self.modem.environment)
        self.program = programs()/'tarot-apps'
        self.service = None
        self.start_service()
        self.commands, self.report = output/'locker-commands.jsonl', output/'locker-events.jsonl'
        self.commands.write_text('')
        self.session = Session(output/'session.log', DEVICES['unihertz-jellystar'],
                               '--input-method', programs()/'tarot-keyboard', '--lock-probe-unlocked-start',
                               '--lock-client', programs()/'examples/lock-probe',
                               *('--lock-client-arg='+part for part in (
                                   '--role', 'locker', '--report', str(self.report), '--commands', str(self.commands),
                                   '--exit-after-seconds', str(seconds))), seconds=seconds)
        self.session.__enter__()
        self.control = self.session.control

    def start_service(self):
        self.service = subprocess.Popen([self.program, 'service'], stderr=(self.output/'service.log').open('a'))

    def restart_service(self):
        self.service.kill()
        self.service.wait()
        self.start_service()

    def unlock(self, ask):
        from lock_replay import append, events
        locker = ask('status')['lock']['locker']['pid']
        await_value(lambda: [e for e in events(self.report) if e['event'] == 'ready' and e['pid'] == locker], bool, seconds=10)
        append(self.commands, 'lock')
        await_value(lambda: ask('status')['lock'],
                    lambda lock: lock['phase'] == 'Locked' and lock['last_presented_surface'], seconds=10)
        append(self.commands, 'unlock')

    def others(self):
        return [self.service.pid]

    def close(self):
        self.session.__exit__(None, None, None)
        self.service.terminate()
        self.service.wait()
        self.modem.__exit__(None, None, None)


class Phone:
    """The login that is running, unlocked through its own lock screen."""

    def __init__(self, control, output, password):
        from phone_port_replay import Replay
        self.replay, self.control = Replay(control, output, password), control

    def restart_service(self):
        """The session starts it again by itself."""
        for pid, name in processes(request(self.control, 'status')['pid']).items():
            if name == 'tarot-service':
                os.kill(pid, signal.SIGKILL)

    def unlock(self, _ask):
        self.replay.unlock()

    def others(self):
        return []

    def close(self):
        self.replay.touch.close()
        self.replay.power.close()


class Endurance:
    def __init__(self, place):
        self.place, self.control = place, place.control
        self.slowest = (0, '')
        listed = self.request('applications')['applications']
        self.apps = [app['id'] for app in listed if any(
            app['id'].startswith(f'org.tarot.{name}') and 'Service' not in app['id']
            for name in ('Music', 'Podcasts', 'Phone', 'Messages', 'Contacts', 'Radio', 'Remote'))]
        assert self.apps, listed
        self.pid = self.request('status')['pid']

    def request(self, command, **fields):
        """The answer comes from the shell's own loop: a slow one is a shell that stood still."""
        started = time.monotonic()
        # A busy computer may take longer than the two seconds the shell gives itself;
        # what only reads can be asked again.
        while True:
            try:
                answer = request(self.control, command, **fields)
                break
            except AssertionError as error:
                late = 'timed out' in str(error) and time.monotonic()-started < 15
                if not late or command not in ('status', 'applications'):
                    raise
        self.slowest = max(self.slowest, (time.monotonic()-started, command))
        return answer

    def until(self, condition, seconds=20):
        return await_value(lambda: self.request('status'), condition, seconds=seconds)

    def app(self, name):
        before = {card['id'] for card in self.request('status')['cards']}
        self.request('launch', id=name)
        cards = self.until(lambda s: {card['id'] for card in s['cards']}-before)['cards']
        card = next(card['id'] for card in cards if card['id'] not in before)
        time.sleep(.5)
        self.request('overview')
        time.sleep(.3)
        self.request('activate', id=card)
        time.sleep(.3)
        self.request('close', id=card)
        self.until(lambda s: all(shown['id'] != card for shown in s['cards']))

    def menus(self):
        self.request('system_menu', open=True)
        for page in PAGES:
            self.request('system_page', page=page)
            time.sleep(.15)
        self.request('system_menu', open=False)
        self.request('notifications', open=True)
        time.sleep(.3)
        self.request('notifications', open=False)
        self.request('launcher')
        time.sleep(.4)
        self.request('home')

    def turn(self):
        for orientation in ('left-up', 'normal'):
            self.request('rotate', orientation=orientation)
            self.until(lambda s: s['output']['orientation'] == orientation
                       and s['output']['presented_revision'] == s['output']['revision'])

    def lock(self):
        self.request('lock')
        self.until(lambda s: s['lock']['phase'] in ('Awaiting', 'Locked'))
        self.place.unlock(self.request)
        self.until(lambda s: s['lock']['phase'] == 'Unlocked')

    def crash(self):
        """The keyboard and the phone service end without warning."""
        old = self.request('status')['input_method']['pid']
        os.kill(old, signal.SIGKILL)
        self.until(lambda s: s['input_method']['pid'] not in (None, old))
        self.place.restart_service()

    def measure(self):
        self.request('home')
        time.sleep(1.2)
        status = self.request('status')
        assert status['pid'] == self.pid and not status['cards'], 'The session ended'
        found = {}
        for pid, name in processes(self.pid, self.place.others()).items():
            held = sample(pid)
            # A new locker for each lock; it has no trend.
            if held and name not in ('tarot-lock', 'lock-probe'):
                found[f'{name}:{pid}'] = held
        found[f'tarot:{self.pid}']['textures'] = status['render_metrics']['textures']
        return found


def judge(samples):
    """Trends by program and measure, and those above their limits."""
    programs = {}
    for number, held in enumerate(samples):
        for key, values in held.items():
            for measure in LIMITS:
                if measure in values:
                    runs = programs.setdefault(key.split(':')[0], {}).setdefault(measure, {})
                    runs.setdefault(key, []).append((number, values[measure]))
    trends = {name: {measure: slope for measure, runs in measures.items() if (slope := trend(runs.values())) is not None}
              for name, measures in programs.items()}
    grown = [f'{name} {measure} {slope:+.2f} a round' for name, measures in trends.items()
             for measure, slope in measures.items() if slope > LIMITS[measure]]
    return {name: {measure: round(slope, 3) for measure, slope in measures.items()} for name, measures in trends.items()}, grown


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--rounds', type=int, default=100)
    parser.add_argument('--minutes', type=float, default=0, help='Go on for at least this long')
    parser.add_argument('--crash-every', type=int, default=20, help='Rounds between crashes of the helpers')
    parser.add_argument('--control', type=Path, help='A phone session that is already running')
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(mode=0o700, parents=True)
    if args.control:
        place = Phone(args.control, output, sys.stdin.readline().rstrip('\n'))
    else:
        place = Nested(output, seconds=int(args.rounds*60+args.minutes*60+600))
    started, samples = time.monotonic(), []
    try:
        test = Endurance(place)
        while len(samples) < args.rounds or time.monotonic()-started < args.minutes*60:
            for app in test.apps:
                test.app(app)
            test.menus()
            test.turn()
            test.lock()
            if len(samples) % args.crash_every == args.crash_every-1:
                test.crash()
            samples.append(test.measure())
            with (output/'samples.jsonl').open('a') as file:
                file.write(json.dumps(samples[-1])+'\n')
            shell = samples[-1][f'tarot:{test.pid}']
            print(f'{len(samples)}: {round(time.monotonic()-started)} s, shell {shell}, '
                  f'slowest answer {test.slowest[0]:.2f} s to {test.slowest[1]}', flush=True)
            test.slowest = (0, '')
    finally:
        place.close()
    trends, grown = judge(samples)
    (output/'result.json').write_text(json.dumps(dict(
        rounds=len(samples), apps_opened=len(samples)*len(test.apps), seconds=round(time.monotonic()-started),
        trends=trends, first=samples[0], last=samples[-1], grown=grown), indent=2)+'\n')
    print(json.dumps(trends, indent=2))
    assert not grown, grown
    print(f'PASS: {len(samples)} rounds, {len(samples)*len(test.apps)} apps opened, nothing grows')


if __name__ == '__main__':
    main()
