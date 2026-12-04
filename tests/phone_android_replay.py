#!/usr/bin/env python3
"""Check Android apps through Lepton on a phone, in a running Tarot session.

Run as root on the phone with the account's password on standard input:

    phone_android_replay.py --apk check.apk --output DIRECTORY

The app is android/device/check, which is built beside the Android image. It shows
a text field and records what happens to it. The test types and swipes words, uses
the app as a user would, closes and reopens it, replaces Android's side of it as a
new image would, and removes it. What was typed must survive until then.
"""
import argparse
import array
import json
import math
import os
from pathlib import Path
import pwd
import subprocess
import sys
import time

from phone_port_replay import Replay
from phone_touch_keyboard import Keys


TYPED = 'tarot hello world'


class Android:
    def __init__(self, replay, account):
        self.replay = replay
        self.user = pwd.getpwnam(account)
        self.home = Path(self.user.pw_dir)
        pid = replay.status()['pid']
        variables = Path(f'/proc/{pid}/environ').read_bytes().split(b'\0')
        self.environment = dict(os.fsdecode(entry).split('=', 1) for entry in variables if b'=' in entry)
        self.environment['WAYLAND_DISPLAY'] = replay.status()['wayland_display']

    def run(self, *command):
        """Run a command as the session's user."""
        return subprocess.run(command, env=self.environment, cwd=self.home, text=True, capture_output=True,
                              user=self.user.pw_uid, group=self.user.pw_gid,
                              extra_groups=os.getgrouplist(self.user.pw_name, self.user.pw_gid))

    def tool(self, *arguments):
        result = self.run('tarot-android', *arguments)
        assert result.returncode == 0, (arguments, result.stderr)
        return result.stdout

    def inside(self, package, script):
        result = self.run('podman', 'exec', f'tarot-android-{package}', '/system/bin/sh', '-c', script)
        assert result.returncode == 0, (script, result.stdout, result.stderr)
        return result.stdout.strip()

    def tell(self, package, **switches):
        extras = ' '.join(f'--ez {name} {str(value).lower()}' for name, value in switches.items())
        self.inside(package, f'am start -n {package}/.MainActivity {extras}')

    def file(self, package, name):
        path = self.home/'.local/share/tarot/android'/package/'private/user/files'/name
        return path.read_text() if path.exists() else ''

    def state(self, package):
        return json.loads(self.file(package, 'state.json') or '{}')

    def containers(self):
        return self.run('podman', 'ps', '--format', '{{.Names}}').stdout.split()

    def card(self, package):
        app_id = f'android.{package}'
        return next((card for card in self.replay.status()['cards'] if card['app_id'] == app_id), None)

    def wait(self, what, condition, seconds):
        start = time.monotonic()
        while not (value := condition()):
            assert time.monotonic()-start < seconds, f'{what} took longer than {seconds} s'
            time.sleep(.1)
        return value, round(time.monotonic()-start, 1)

    def open(self, package, label, seconds):
        """Open from the launcher; the keyboard appears for the app's text field."""
        # A touch on the empty home screen, so that the session does not lock itself.
        self.replay.request('home')
        self.replay.until(lambda s: s['view'] == 'Home')
        width, height = self.replay.size
        self.replay.tap(width/2, height/2)
        start = time.monotonic()
        self.replay.request('launch', id=f'android.{package}.desktop')
        card, window = self.wait('the window', lambda: self.card(package), seconds)
        assert card['title'] == label, card
        self.wait('the text field', lambda: self.replay.status()['keyboard_visible'], seconds)
        # One of Android's units is one of Tarot's, whichever part of Android was first.
        density = self.inside(package, 'wm density')
        assert density == f'Physical density: {round(160*self.replay.scale)}', density
        return dict(seconds_to_window=window, seconds_to_text_field=round(time.monotonic()-start, 1))

    def close(self, package):
        self.replay.request('close', id=self.card(package)['id'])
        name = f'tarot-android-{package}'
        _, seconds = self.wait('the end of the container', lambda: name not in self.containers(), 20)
        # After four seconds the app is ended without having seen its home screen.
        assert seconds < 4, f'{seconds} s: the app did not end by itself'
        return dict(seconds=seconds)

    def type(self):
        keys = Keys(self.replay.status()['keyboard_rect'])
        for letter in 'tarot':
            self.replay.tap(*keys.letter(letter))
            time.sleep(.1)
        for word in ('hello', 'world'):
            route = [keys.letter(letter) for letter in word]
            self.replay.touch.down(*route[0])
            for start, end in zip(route, route[1:]):
                for step in range(1, 9):
                    point = (a+(b-a)*step/8 for a, b in zip(start, end))
                    self.replay.touch.move(*point, delay=.012)
            self.replay.touch.up()
            time.sleep(1)

    def shared_storage(self, package):
        """The app can use its own folder in the shared storage."""
        folder = f'/storage/emulated/0/Android/data/{package}'
        kept = self.inside(package, f'mkdir -p {folder}/files && echo kept > {folder}/files/tarot && '
                                    f'cat {folder}/files/tarot')
        assert kept == 'kept', kept

    def wake_lock(self, package, label):
        """The phone may not sleep exactly while the app holds a wake lock."""
        def held():
            output = subprocess.check_output(['busctl', '--json=short', 'call', 'org.freedesktop.login1',
                                              '/org/freedesktop/login1', 'org.freedesktop.login1.Manager',
                                              'ListInhibitors'], text=True)
            return [entry for entry in json.loads(output)['data'][0] if entry[1] == label]
        assert not held()
        self.tell(package, awake=True)
        (lock, *others), _ = self.wait('the sleep lock', held, 10)
        assert lock[0] == 'sleep:idle' and lock[3] == 'block' and not others, (lock, others)
        self.tell(package, awake=False)
        self.wait('the end of the sleep lock', lambda: not held(), 10)

    def sound(self, package):
        """The app's 440 Hz tone reaches the phone's output."""
        rate = 16000
        def strength(frequency):
            command = ('timeout', '2', 'parec', '--latency-msec=50', '--raw', '--format=s16le', f'--rate={rate}',
                       '--channels=1', '--device=@DEFAULT_MONITOR@')
            raw = subprocess.run(command, env=self.environment, capture_output=True, user=self.user.pw_uid,
                                 group=self.user.pw_gid).stdout
            samples = array.array('h', raw[:len(raw)//2*2])[-rate//2:]
            if len(samples) < rate//2:
                return 0  # An output that nothing uses is suspended.
            total = sum(sample*sample for sample in samples) or 1
            parts = [sum(sample*wave(2*math.pi*frequency*i/rate) for i, sample in enumerate(samples))
                     for wave in (math.sin, math.cos)]
            return 2*sum(part*part for part in parts)/(len(samples)*total)
        assert strength(440) < .1, 'something else is playing'
        self.tell(package, tone=True)
        time.sleep(2)
        share = strength(440)
        self.tell(package, tone=False)
        assert share > .9, f'only {share:.2f} of the sound is the tone'
        return dict(share_of_the_tone=round(share, 3))

    def back(self, package):
        """A swipe to the left on Tarot's bottom strip is Android's Back."""
        width, height = self.replay.size
        def swipe():
            self.replay.touch.down(width*.7, height-12)
            for step in range(1, 9):
                self.replay.touch.move(width*(.7-.05*step), height-12, delay=.015)
            self.replay.touch.up()
        assert self.replay.status()['keyboard_visible']
        swipe()  # As on any Android phone, the first one closes the keyboard.
        self.wait('the end of the keyboard', lambda: not self.replay.status()['keyboard_visible'], 5)
        assert self.state(package)['backs'] == 0
        swipe()
        self.wait('Back', lambda: self.state(package)['backs'] == 1, 5)

    def rotation(self, package):
        """The app fills the window in both orientations and keeps its text."""
        upright = self.state(package)
        text = self.file(package, 'text')
        self.replay.request('rotate', orientation='left-up')
        # Android starts the activity again, which knows its size only once it is laid out.
        wide = lambda: (now := self.state(package)).get('width', 0) > 1.4*upright['width'] and now
        turned, seconds = self.wait('the turned app', wide, 15)
        time.sleep(1)
        self.replay.capture('android-landscape')
        self.replay.request('rotate', orientation='normal')
        self.wait('the upright app', lambda: self.state(package).get('width') == upright['width'], 15)
        assert self.file(package, 'text') == text
        return dict(seconds=seconds, width=turned['width'], height=turned['height'])

    def stays_on(self, package):
        """Android does not go to sleep while the app is in front and untouched."""
        for _ in range(4):
            time.sleep(20)
            self.replay.tap(self.replay.size[0]/2, 8)  # Tarot's own bar keeps Tarot awake.
        assert 'mWakefulness=Awake' in self.inside(package, 'dumpsys power')

    def saved(self, package):
        """The app's own files, outside Android, hold what was typed."""
        text = self.file(package, 'text')
        assert text.strip() == TYPED, repr(text)

    def replace_image(self, package):
        """Make Android's side of the app look like another image's."""
        (self.home/'.local/share/tarot/android'/package/'image').write_text('an earlier image')


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--apk', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--account', default='nura')
    arguments = parser.parse_args()
    password = sys.stdin.readline().rstrip('\n')
    arguments.output.mkdir(mode=0o755, exist_ok=True)
    arguments.output.chmod(0o777)
    control = next(Path('/run/user').glob('*/tarot-session/control.sock'))
    replay = Replay(control, arguments.output.resolve(), password)
    results = {}

    def check(name, action, *values):
        detail = action(*values)
        results[name] = detail
        print('PASS', name, '' if detail is None else json.dumps(detail), flush=True)
        return detail

    try:
        if replay.status()['lock']['idle']['output_off']:
            replay.power.press()
            replay.until(lambda s: not s['lock']['idle']['output_off'])
            time.sleep(1)
        if replay.status()['lock']['phase'] != 'Unlocked':
            replay.unlock()
        android = Android(replay, arguments.account)
        info = json.loads(android.tool('info', str(arguments.apk)))
        package, label = info['package'], info['label']
        assert package not in android.tool('list'), f'{package} is installed; remove it first'
        check('install', lambda: android.tool('install', str(arguments.apk)) and None)
        entry = android.home/f'.local/share/applications/android.{package}.desktop'
        android.wait('the launcher entry', entry.exists, 5)
        time.sleep(2)
        check('first-start', android.open, package, label, 60)
        check('type', android.type)
        check('shared-storage', android.shared_storage, package)
        replay.capture('android-typing')
        check('wake-lock', android.wake_lock, package, label)
        check('sound', android.sound, package)
        check('back', android.back, package)
        check('rotation', android.rotation, package)
        check('stays-on', android.stays_on, package)
        check('close', android.close, package)
        check('saved', android.saved, package)
        check('second-start', android.open, package, label, 60)
        replay.capture('android-reopened')
        check('close-again', android.close, package)
        check('still-saved', android.saved, package)
        android.replace_image(package)
        check('after-a-new-image', android.open, package, label, 180)
        replay.capture('android-new-image')
        check('close-last', android.close, package)
        check('saved-across-images', android.saved, package)
        check('remove', lambda: android.tool('remove', package) and None)
        assert not entry.exists() and package not in android.tool('list')
        (arguments.output/'android-result.json').write_text(json.dumps(results, indent=2)+'\n')
    finally:
        replay.close()


if __name__ == '__main__':
    main()
