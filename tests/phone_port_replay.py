#!/usr/bin/env python3
"""Acceptance of an installed Tarot on any supported phone.

Run as root on the phone while a `tarot-session --diagnostics` login is locked.
Input comes from temporary uinput devices, and unlocking goes through the real
lock screen and PAM. The account password is read once from a hidden prompt, or
from standard input when there is no terminal, and is never stored. The session
is left unlocked on its home screen; nothing on the phone is reconfigured.
"""
import argparse
import datetime
import fcntl
import getpass
import json
import os
from pathlib import Path
import pwd
import struct
import subprocess
import sys
import time

from notification_replay import await_value
from phone_gesture_replay import Touchscreen, request
from phone_touch_keyboard import Keyboard, Keys

KEY_POWER = 116


class PowerKey:
    def __init__(self):
        self.fd = os.open('/dev/uinput', os.O_WRONLY | os.O_NONBLOCK)
        def iow(number, size):
            return (1 << 30) | (size << 16) | (ord('U') << 8) | number
        fcntl.ioctl(self.fd, iow(100, 4), 1)
        fcntl.ioctl(self.fd, iow(101, 4), KEY_POWER)
        fcntl.ioctl(self.fd, iow(3, 92), struct.pack('@HHHH80sI', 6, 1, 3, 1, b'Tarot port replay power key', 0))
        fcntl.ioctl(self.fd, 0x5501)
        time.sleep(.8)

    def press(self):
        for value in (1, 0):
            os.write(self.fd, struct.pack('@llHHi', 0, 0, 1, KEY_POWER, value))
            os.write(self.fd, struct.pack('@llHHi', 0, 0, 0, 0, 0))
            time.sleep(.12)

    def close(self):
        fcntl.ioctl(self.fd, 0x5502)
        os.close(self.fd)


class Replay:
    def __init__(self, control, output, password):
        self.control, self.output, self.password = control, output, password
        self.results = {}
        first = request(control, 'status')
        self.pid = first['pid']
        geometry = first['lock']['output']
        assert geometry['orientation'] == 'normal', 'Start in portrait'
        self.panel = geometry['physical_width'], geometry['physical_height']
        self.scale = geometry['scale']
        self.size = tuple(length/self.scale for length in self.panel)
        self.touch = Touchscreen(self.guard, self.panel, self.scale)
        # The lock keyboard has no 28-unit gesture strip below it.
        self.keyboard = Keyboard(lambda x, y: self.tap(x, y+28), *self.size)
        self.power = PowerKey()

    def guard(self):
        assert self.status()['pid'] == self.pid, 'The tested session ended'

    def status(self):
        return request(self.control, 'status')

    def until(self, condition, seconds=15):
        return await_value(self.status, condition, seconds=seconds)

    def tap(self, x, y):
        """A fingertip rolls by about a millimetre; a tap must survive that."""
        self.touch.down(x, y)
        self.touch.move(x+7, y+6)
        self.touch.up()
        time.sleep(.09)

    def overlap(self, points):
        """Type with two thumbs: each lands before the other has lifted."""
        for index, point in enumerate(points):
            self.touch.down(*point, slot=index % 2)
            if index:
                self.touch.up(slot=(index-1) % 2)
        self.touch.up(slot=(len(points)-1) % 2)
        time.sleep(.09)

    def swipe_word(self, keys, word):
        route = [keys.letter(letter) for letter in word]
        self.touch.down(*route[0])
        for start, end in zip(route, route[1:]):
            for step in range(1, 9):
                self.touch.move(*(a+(b-a)*step/8 for a, b in zip(start, end)), delay=.012)
        self.touch.up()

    def swipe(self, start, end, steps=10):
        self.touch.down(*start)
        for step in range(1, steps+1):
            at = step/steps
            self.touch.move(*(a+(b-a)*at for a, b in zip(start, end)), delay=.016)
        self.touch.up()

    def capture(self, name):
        time.sleep(1)
        path = self.output/f'{name}.png'
        self.request('capture', path=str(path))
        status = self.until(lambda s: s['capture_error'] or not s['capture_pending'] and path.exists())
        assert not status['capture_error'], (name, status['capture_error'])

    def request(self, command, **fields):
        return request(self.control, command, **fields)

    def unlock(self):
        """Swipe up, type the password on the lock keyboard and press Enter."""
        width, height = self.size
        self.until(lambda s: s['lock']['phase'] == 'Locked' and s['lock']['last_presented_surface']
                   and not s['lock']['idle']['output_off'])
        time.sleep(1)
        self.swipe((width/2, height-112), (width/2, height-320))
        time.sleep(1.2)
        self.keyboard.page = 0
        self.keyboard.type_ascii(self.password)
        self.keyboard.enter()
        self.until(lambda s: s['lock']['phase'] == 'Unlocked', seconds=20)

    def check(self, name, function):
        started = time.monotonic()
        detail = function()
        self.results[name] = dict(passed=True, seconds=round(time.monotonic()-started, 2), detail=detail)
        print('PASS', name, json.dumps(detail) if detail else '', flush=True)

    def protected_start(self):
        lock = self.status()['lock']
        assert lock['phase'] == 'Locked' and lock['first_presented_protected'], lock
        assert lock['unprotected_presentations'] == 0, lock

    def views(self):
        for command, view in (('home', 'Home'), ('launcher', 'Launcher')):
            self.request(command)
            self.until(lambda s: s['view'] == view)
            self.capture(command)
        self.request('system_menu', open=True)
        self.capture('menu')
        self.request('system_menu', open=False)
        self.request('home')

    def services(self):
        """Every platform adapter found its real service and device."""
        def ready(s):
            return (s['power']['battery']['available'] and s['power']['brightness']['can_set']
                    and s['audio']['available'] and s['audio']['outputs'] and s['bluetooth']['available']
                    and s['network']['available'] and s['feedback']['available'])
        s = self.until(ready, seconds=20)
        return dict(battery_percent=s['power']['battery']['percent'], backlight=s['power']['brightness']['device'],
                    audio_outputs=len(s['audio']['outputs']), audio_inputs=len(s['audio']['inputs']),
                    wifi_radio=s['network']['radio'], wifi_permission=s['network']['control_permission'])

    def gesture_typing(self):
        """Swipe two words into Just type on the shell's own keyboard."""
        width, height = self.size
        self.request('home')
        self.until(lambda s: s['view'] == 'Home')
        self.tap(width/2, 60)
        self.until(lambda s: s['shell_text_focus'])
        time.sleep(1)
        keys = Keys(dict(x=0, y=height-36-240, width=width, height=240))
        for word, wanted in (('hello', 'hello'), ('world', 'hello world')):
            self.swipe_word(keys, word)
            self.until(lambda s: s['launcher_query'] == wanted, seconds=5)
        self.capture('gesture-typing')
        self.tap(*keys.backspace())
        self.until(lambda s: s['launcher_query'] == 'hello ', seconds=5)
        self.overlap([keys.letter(letter) for letter in 'quick'])
        self.until(lambda s: s['launcher_query'] == 'hello quick', seconds=5)
        self.request('home')

    def application(self, app):
        before = {card['id'] for card in self.status()['cards']}
        started = time.monotonic()
        self.request('launch', id=app)
        cards = self.until(lambda s: {c['id'] for c in s['cards']} - before, seconds=30)['cards']
        shown = time.monotonic() - started
        self.capture('application')
        self.request('overview')
        self.until(lambda s: s['view'] == 'Overview')
        self.capture('overview')
        card = next(card for card in cards if card['id'] not in before)
        self.request('close', id=card['id'])
        self.until(lambda s: card['id'] not in {c['id'] for c in s['cards']})
        self.request('home')
        return dict(app=app, seconds_to_card=round(shown, 2))

    def terminal_typing(self, app):
        """Swipe and tap a command in the terminal, and find what it did."""
        home = Path(pwd.getpwuid(self.control.stat().st_uid).pw_dir)
        files = [home/'hello', home/'quick']
        assert not any(file.exists() for file in files), files
        before = {card['id'] for card in self.status()['cards']}
        self.request('launch', id=app)
        shown = self.until(lambda s: s['keyboard_visible'] and {c['id'] for c in s['cards']} - before, seconds=30)
        time.sleep(2)
        rect = shown['keyboard_rect']
        # The terminal's own row of keys is above the ordinary ones.
        keys = Keys(dict(rect, y=rect['y']+48, height=rect['height']-48))
        try:
            self.swipe_word(keys, 'touch')
            self.swipe_word(keys, 'hello')
            self.overlap([keys.letter(letter) for letter in 'quick'])
            self.capture('terminal-typing')
            self.tap(*keys.enter())
            await_value(lambda: [file.exists() for file in files], all, seconds=5)
        finally:
            for file in files:
                file.unlink(missing_ok=True)
        card = next(card for card in self.status()['cards'] if card['id'] not in before)
        self.request('close', id=card['id'])
        self.until(lambda s: card['id'] not in {c['id'] for c in s['cards']})
        self.request('home')
        return dict(typed='touch hello quick')

    def rotation(self):
        for orientation in ('left-up', 'bottom-up', 'right-up', 'normal'):
            self.request('rotate', orientation=orientation)
            self.until(lambda s: s['lock']['output']['orientation'] == orientation
                       and s['lock']['output']['presented_revision'] == s['lock']['output']['revision'])
            if orientation == 'left-up':
                self.capture('landscape')

    def panel_off_and_on(self):
        before = self.status()['lock']['idle']['off_count']
        self.power.press()
        off = self.until(lambda s: s['lock']['idle']['output_off'])
        assert off['lock']['phase'] == 'Locked' and off['lock']['idle']['off_count'] == before+1
        time.sleep(1)
        self.power.press()
        self.until(lambda s: not s['lock']['idle']['output_off'])
        self.unlock()

    def unplugged(self, minutes):
        """Kernels commonly refuse to suspend while USB supplies power."""
        print(f'Unplug USB within {minutes} minutes', flush=True)
        def on_battery():
            # A locked session rightly does not report this through Tarot.
            output = subprocess.check_output(['busctl', 'get-property', 'org.freedesktop.UPower',
                                              '/org/freedesktop/UPower', 'org.freedesktop.UPower', 'OnBattery'])
            return output.split() == [b'b', b'true']
        await_value(on_battery, bool, seconds=minutes*60)
        time.sleep(3)
        # The session locked itself and turned the panel off while waiting.
        lock = self.status()['lock']
        if lock['idle']['output_off']:
            self.power.press()
            self.until(lambda s: not s['lock']['idle']['output_off'])
        if lock['phase'] != 'Unlocked':
            self.unlock()

    def suspend(self, seconds):
        """Real kernel suspend through login1, woken by the RTC."""
        self.request('lock')
        self.until(lambda s: s['lock']['phase'] == 'Locked' and s['lock']['last_presented_surface'])
        ordinary_frames = self.status()['lock']['unprotected_presentations']
        stats = Path('/sys/power/suspend_stats/success')
        before = int(stats.read_text())
        boot, awake = time.clock_gettime(time.CLOCK_BOOTTIME), time.monotonic()
        Path('/sys/class/rtc/rtc0/wakealarm').write_text('0')
        Path('/sys/class/rtc/rtc0/wakealarm').write_text(f'+{seconds}')
        subprocess.run(['loginctl', 'suspend'], check=True)
        await_value(lambda: int(stats.read_text()), lambda count: count > before, seconds=seconds+30)
        slept = (time.clock_gettime(time.CLOCK_BOOTTIME)-boot) - (time.monotonic()-awake)
        lock = self.status()['lock']
        assert lock['phase'] == 'Locked' and lock['unprotected_presentations'] == ordinary_frames, lock
        assert slept > seconds*.6, f'Only slept {slept:.1f} s'
        self.unlock()
        # A display left unpowered or stalled shows only once frames flow again.
        time.sleep(5)
        assert self.status()['lock']['phase'] == 'Unlocked'
        return dict(slept_seconds=round(slept, 1))

    def close(self):
        self.power.close()
        self.touch.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--control', type=Path, help='Default: the only running diagnostic session')
    parser.add_argument('--app', default='foot.desktop')
    parser.add_argument('--suspend-seconds', type=int, default=15, help='0 skips the kernel suspend')
    parser.add_argument('--unplug-minutes', type=int, default=0,
                        help='First wait this long for USB power to be removed; run detached from USB')
    args = parser.parse_args()
    assert os.geteuid() == 0, 'uinput and the RTC alarm need root'
    control = args.control
    if control is None:
        found = list(Path('/run/user').glob('*/tarot-session/control.sock'))
        assert len(found) == 1, ('Expected one diagnostic Tarot session', found)
        control = found[0]
    password = getpass.getpass('Session password: ') if sys.stdin.isatty() else sys.stdin.readline().rstrip('\n')
    args.output.mkdir(parents=True)
    # Tarot itself writes the captures.
    os.chown(args.output, control.stat().st_uid, control.stat().st_gid)
    replay = Replay(control, args.output.resolve(), password)
    passed = False
    try:
        replay.check('protected-start', replay.protected_start)
        replay.check('unlock', replay.unlock)
        replay.check('services', replay.services)
        replay.check('views', replay.views)
        replay.check('gesture-typing', replay.gesture_typing)
        replay.check('application', lambda: replay.application(args.app))
        replay.check('terminal-typing', lambda: replay.terminal_typing('foot.desktop'))
        replay.check('rotation', replay.rotation)
        replay.check('panel-off-and-on', replay.panel_off_and_on)
        if args.suspend_seconds and args.unplug_minutes:
            replay.check('unplugged', lambda: replay.unplugged(args.unplug_minutes))
        if args.suspend_seconds:
            replay.check('suspend', lambda: replay.suspend(args.suspend_seconds))
        final = replay.status()
        assert final['lock']['locker']['recoveries'] == 0, final['lock']
        passed = True
    finally:
        replay.close()
        report = dict(passed=passed, panel=replay.panel, scale=replay.scale, kernel=os.uname().release,
                      finished=datetime.datetime.now(datetime.timezone.utc).isoformat(), results=replay.results)
        (args.output/'result.json').write_text(json.dumps(report, indent=2)+'\n')


if __name__ == '__main__':
    main()
