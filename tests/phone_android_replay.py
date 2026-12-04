#!/usr/bin/env python3
"""Check Android apps through Lepton on a phone, in a running Tarot session.

Run as root on the phone with the account's password on standard input:

    phone_android_replay.py --apk org.fossify.notes.apk --output DIRECTORY

The app must open with an empty text field, as Fossify Notes does. The test taps
and swipes words into it, closes and reopens it, replaces Android's side of it as
a new image would, and removes it. What was typed must survive until then.
"""
import argparse
import json
import os
from pathlib import Path
import pwd
import subprocess
import sys
import time

from phone_port_replay import Replay
from phone_touch_keyboard import Keys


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
        return dict(seconds_to_window=window, seconds_to_text_field=round(time.monotonic()-start, 1))

    def close(self, package):
        self.replay.request('close', id=self.card(package)['id'])
        name = f'tarot-android-{package}'
        _, seconds = self.wait('the end of the container', lambda: name not in self.containers(), 20)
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
        script = f'mkdir -p {folder}/files && echo kept > {folder}/files/tarot && cat {folder}/files/tarot'
        result = self.run('podman', 'exec', f'tarot-android-{package}', '/system/bin/sh', '-c', script)
        assert result.stdout.strip() == 'kept', (result.stdout, result.stderr)

    def saved(self, package):
        """The app's own files, outside Android, hold what was typed."""
        files = self.home/'.local/share/tarot/android'/package/'private/user'
        contents = b''.join(path.read_bytes() for path in files.rglob('*') if path.is_file())
        assert b'hello world' in contents, f'nothing typed is left in {files}'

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
