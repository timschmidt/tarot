#!/usr/bin/env python3
"""Tarot at each supported phone's real panel size and scale, nested on a host.

For every device the real locker must be presented at full size in all four
orientations, which requires its buffer to match the output's exact scale. The
shell's main views are then captured, and each capture must be painted to every
edge. Run it through tests/with_xvfb.py; it needs the debug binaries.
"""
import argparse
import json
import math
import os
from pathlib import Path
import subprocess
import tempfile
import time

from PIL import Image

from notification_replay import await_value
from phone_gesture_replay import request

DEVICES = {
    'pinephone-pro': dict(width=720, height=1440, scale=2),
    'unihertz-jellystar': dict(width=480, height=854, scale=1.5),
}
ORIENTATIONS = ('normal', 'left-up', 'bottom-up', 'right-up')
VIEWS = (('home', 'Home'), ('launcher', 'Launcher'), ('overview', 'Overview'))
PAGES = ('Device', 'Power', 'Wifi', 'Audio', 'Bluetooth')


def programs():
    """The built binaries; TAROT_PROGRAMS selects another build, such as a sanitized one."""
    return Path(os.environ.get('TAROT_PROGRAMS', 'target/debug')).resolve()


class Session:
    """One nested compositor with a private control socket."""

    def __init__(self, log, device, *arguments, seconds=120):
        self.runtime = tempfile.TemporaryDirectory(prefix='tarot-geometry-')
        directory = Path(self.runtime.name)
        self.control = directory/'control.sock'
        env = dict(os.environ, WINIT_UNIX_BACKEND='x11', XDG_SESSION_TYPE='x11',
                   LIBGL_ALWAYS_SOFTWARE='1',
                   __EGL_VENDOR_LIBRARY_FILENAMES='/usr/share/glvnd/egl_vendor.d/50_mesa.json')
        env.pop('WAYLAND_DISPLAY', None)
        env.pop('WAYLAND_SOCKET', None)
        self.env = env
        command = [programs()/'tarot', '--width', device['width'], '--height', device['height'],
                   '--scale', device['scale'], '--config-file', directory/'settings.toml',
                   '--control-socket', self.control, '--exit-after-ms', seconds*1000, *arguments]
        self.log = log.open('w')
        self.process = subprocess.Popen([str(part) for part in command], env=env,
                                        stdout=self.log, stderr=subprocess.STDOUT)

    def __enter__(self):
        await_value(lambda: self.control.exists() or self.process.poll() is not None, bool, seconds=15)
        assert self.process.poll() is None, 'The compositor exited during startup'
        return self

    def __exit__(self, *_):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        self.log.close()
        self.runtime.cleanup()

    def request(self, command, **fields):
        return request(self.control, command, **fields)

    def status(self):
        """None when the shell does not answer in two seconds, as on a very busy computer."""
        try:
            return self.request('status')
        except AssertionError as error:
            if 'timed out' not in str(error):
                raise
            return None

    def until(self, condition, seconds=15):
        return await_value(self.status, lambda status: status and condition(status), seconds=seconds)


def check_geometry(output, device):
    assert (output['physical_width'], output['physical_height']) == (device['width'], device['height']), output
    assert output['scale'] == device['scale'], output


def check_lock(folder, device, orientation):
    def presented(status):
        lock = status['lock']
        return (lock['phase'] == 'Locked' and lock['last_presented_surface'] is True
                and lock['output']['presented_revision'] == lock['output']['revision'])
    with Session(folder/f'lock-{orientation}.log', device, '--verify-lock-blank',
                 '--orientation', orientation, '--lock-client', programs()/'tarot-lock') as session:
        lock = session.until(presented)['lock']
        check_geometry(lock['output'], device)
        assert lock['output']['orientation'] == orientation, lock['output']
        assert lock['unprotected_presentations'] == 0, lock
        assert lock['blank_verified'] is True, lock


def load(path):
    """The capture, or None while the compositor is still writing it."""
    try:
        with Image.open(path) as image:
            return image.convert('RGBA')
    except (OSError, ValueError):
        return None


def check_capture(path, pixels, device):
    """Every edge row and column is opaque shell content."""
    assert pixels.size == (device['width'], device['height']), (path, pixels.size)
    width, height = pixels.size
    for name, box in (('top', (0, 0, width, 1)), ('bottom', (0, height-1, width, height)),
                      ('left', (0, 0, 1, height)), ('right', (width-1, 0, width, height))):
        assert pixels.crop(box).getchannel('A').getextrema() == (255, 255), (path, name)
    # A row lost to rounding would repeat or drop out against its neighbour.
    last, above = (list(pixels.crop((0, y, width, y+1)).getdata()) for y in (height-1, height-2))
    difference = sum(math.dist(a[:3], b[:3]) for a, b in zip(last, above))/width
    assert difference < 48, (path, 'bottom edge', difference)


def capture_shell(folder, device, app):
    with Session(folder/'shell.log', device, *(['--', *app] if app else [])) as session:
        check_geometry(session.until(lambda s: s.get('output') or s['lock'])['lock']['output'], device)

        def capture(name):
            time.sleep(.8)
            path = folder/f'{name}.png'
            session.request('capture', path=str(path))
            check_capture(path, await_value(lambda: load(path), lambda image: image is not None, seconds=10), device)
        if app:
            session.until(lambda s: s['cards'], seconds=20)
            time.sleep(1.5)
            capture('app')
        # Card view closes at once when there is no card.
        for command, view in VIEWS if app else VIEWS[:2]:
            session.request(command)
            session.until(lambda s: s['view'] == view)
            capture(command)
        session.request('system_menu', open=True)
        for page in PAGES:
            session.request('system_page', page=page)
            capture(f'menu-{page.lower()}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--device', choices=sorted(DEVICES), action='append')
    parser.add_argument('app', nargs='*', help='Native client to show as a card, after --')
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True)
    for name in args.device or sorted(DEVICES):
        folder = out/name
        folder.mkdir()
        for orientation in ORIENTATIONS:
            check_lock(folder, DEVICES[name], orientation)
        capture_shell(folder, DEVICES[name], args.app)
        print(f'PASS: {name}: locker in {len(ORIENTATIONS)} orientations; shell captured')
    (out/'result.json').write_text(json.dumps(dict(passed=True, devices=args.device or sorted(DEVICES)))+'\n')


if __name__ == '__main__':
    main()
