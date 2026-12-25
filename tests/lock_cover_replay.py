#!/usr/bin/env python3
"""Tarot's picture while the lock screen starts, the lock cover, the number of waiting
notifications, and the number pad. The password itself is not tested here.
Run through tests/with_xvfb.py: Tarot refuses captures while it is locked, so the pictures
are taken from the test's own X server."""
import argparse
import os
from pathlib import Path
import subprocess
import time

from PIL import Image, ImageGrab

from device_geometry_replay import DEVICES, programs
from shell_session import ShellSession

GOLD, WHITE, GRAY = (0xCD, 0xB9, 0x8B), (0xF0, 0xE9, 0xD4), (178, 189, 176)
SECRET = 'Dinner with Robin at eight'


def locked(status):
    return status['lock']['phase'] == 'Locked' and status['lock']['last_presented_surface'] is True


def look(shell, name, wait=.4):
    """The panel, as somebody in front of the phone sees it."""
    time.sleep(wait)
    device = shell.device
    image = ImageGrab.grab(xdisplay=os.environ['DISPLAY']).convert('RGB')
    left, top = shell.origin
    image = image.crop((left, top, left+device['width'], top+device['height']))
    image.save(shell.folder/f'{name}.png')
    return image


def near(image, color, box=None, slack=40):
    image = image.crop(box) if box else image
    return sum(max(abs(a-b) for a, b in zip(pixel, color)) < slack for pixel in image.getdata())


def wait_for(shell, name, condition, seconds=20):
    deadline = time.monotonic()+seconds
    while True:
        image = look(shell, name)
        if condition(image):
            return image
        assert time.monotonic() < deadline, f'{name} did not appear'


class Locked(ShellSession):
    """Starts locked, through a script so that the locker's start can be held up."""

    def __init__(self, folder, before, device='unihertz-jellystar', *arguments):
        folder.mkdir(parents=True)
        script = folder/'locker'
        script.write_text(f'#!/bin/sh\n{before}\nexec "{programs()/"tarot-lock"}" "$@"\n')
        script.chmod(0o755)
        self.address = f'unix:path={folder/"bus"}'
        self.bus = subprocess.Popen(['dbus-daemon', '--session', '--nofork', '--nopidfile', f'--address={self.address}'],
                                    stdout=subprocess.DEVNULL)
        super().__init__(folder, '--lock-client', str(script), '--verify-lock-blank', '--notifications',
                         '--publish-session-environment', *arguments,
                         device=device, DBUS_SESSION_BUS_ADDRESS=self.address, XDG_STATE_HOME=str(folder/'state'))

    def __enter__(self):
        try:
            super().__enter__()
        except BaseException:
            self.bus.terminate()
            raise
        self.origin = self.mouse.move(0, 0)['expected_root']
        return self

    def __exit__(self, *error):
        super().__exit__(*error)
        self.bus.terminate()
        self.bus.wait()

    def safe(self):
        lock = self.status()['lock']
        assert lock['first_presented_protected'] is True and lock['unprotected_presentations'] == 0, lock
        assert lock['blank_verified'] is not False and lock['fallback_verified'] is not False, lock
        return lock

    def notify(self, times):
        for _ in range(times):
            subprocess.run(['gdbus', 'call', '--session', '--dest', 'org.freedesktop.Notifications', '--object-path',
                            '/org/freedesktop/Notifications', '--method', 'org.freedesktop.Notifications.Notify',
                            'Robin', '0', '', SECRET, SECRET, '[]', '{}', '0'], check=True, stdout=subprocess.DEVNULL)

    def drag(self, start, end):
        x = self.width/2
        self.mouse.move(x*self.scale, start*self.scale)
        self.mouse.button(True)
        for step in range(1, 9):
            self.mouse.move(x*self.scale, (start+(end-start)*step/8)*self.scale)
            time.sleep(.04)


def message(shell):
    width, height = shell.device['width'], shell.device['height']
    return (0, int(height*.6), width, int(height*.75))


def start_up(folder):
    # The first lock screen hangs. The picture comes first, then a word about the wait, then
    # Tarot replaces the locker after its five seconds and says that too.
    marker = folder/'hung'
    with Locked(folder/'start', f'if [ ! -e "{marker}" ]; then touch "{marker}"; exec sleep 30; fi\nsleep 1.5') as shell:
        image = wait_for(shell, 'identity', lambda image: near(image, GOLD) > 150)
        assert near(image, WHITE) > 150, 'The name is missing'
        lock = shell.safe()
        # On a busy computer the five seconds may be over by now.
        assert lock['locker']['recoveries'] or lock['startup_visible'] and lock['phase'] == 'Awaiting', lock
        wait_for(shell, 'waiting', lambda image: near(image, GRAY, message(shell)) > 100)
        shell.until(lambda s: s['lock']['locker']['recoveries'] == 1)
        wait_for(shell, 'again', lambda image: near(image, GOLD) > 150 and near(image, GRAY, message(shell)) > 100)
        shell.until(locked)
        assert not shell.safe()['startup_visible']


def cover(folder, device):
    with Locked(folder/device, '', device) as shell:
        shell.until(locked)
        plain = look(shell, 'cover', wait=1.5)
        shell.notify(1)
        one = wait_for(shell, 'one', lambda image: near(image, (0xEC, 0xF1, 0xE5)) > near(plain, (0xEC, 0xF1, 0xE5))+60)
        shell.notify(2)
        assert look(shell, 'three', wait=1.5).tobytes() != one.tobytes()
        puck = shell.height-126 if shell.height > 540 else shell.height-88
        # Too short: it falls back. Far enough: the password.
        shell.drag(puck, puck-30)
        look(shell, 'lifted')
        shell.mouse.button(False)
        look(shell, 'back')
        shell.drag(puck, puck-90)
        look(shell, 'open')
        shell.mouse.button(False)
        look(shell, 'keyboard', wait=1)
        shell.safe()


def number_pad(folder):
    # The choice of an earlier unlock.
    chosen = folder/'pad/state/tarot-lock'
    with Locked(folder/'pad', f'mkdir -p "{chosen}"; touch "{chosen}/number-pad"') as shell:
        shell.until(locked)
        time.sleep(1.5)
        shell.tap(shell.width/2, shell.height-126)
        empty = look(shell, 'pad', wait=1)
        # Rows of the pad on this panel, as crates/tarot-ui/src/lock_pad.rs places them.
        title = 140-(720-shell.height)*.46
        first = title+85
        step = (shell.height-first-125)/4
        for row, column in [(0, 0), (1, 1), (3, 1)]:
            shell.tap(shell.width/2+(column-1)*104*shell.width/360, first+(row+.5)*step-8.5)
        dots = [int(value*shell.scale) for value in (0, title+28, shell.width, title+40)]
        typed = look(shell, 'pad-typed')
        assert near(typed, (0xD8, 0xE1, 0xD0), dots) > near(empty, (0xD8, 0xE1, 0xD0), dots)+100, 'No dots'
        shell.tap(shell.width/2, first+4*step+28+44)
        look(shell, 'pad-to-keyboard', wait=1)
        shell.safe()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    DEVICES.setdefault('packet', dict(width=360, height=720, scale=1))
    DEVICES.setdefault('wide', dict(width=720, height=360, scale=1))
    start_up(output)
    for device in ('unihertz-jellystar', 'packet', 'wide'):
        cover(output, device)
    number_pad(output)
    print('PASS: start-up picture, lock cover, number of notifications, number pad')


if __name__ == '__main__':
    main()
