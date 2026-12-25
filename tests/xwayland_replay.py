#!/usr/bin/env python3
"""X11 programs as ordinary cards, with the real Xwayland and xwayland-satellite.

    cargo build --workspace --bins --examples
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- \\
        python3 tests/xwayland_replay.py --satellite FOLDER --output DIR [--scale 1.5]

Needs Xwayland, xterm and GTK 3 for Python; FOLDER holds the program `xwayland-satellite`.

Checked: nothing runs before the first X11 program; two programs open as cards with their titles and
the names of their desktop entries; a menu, a dialog with its owner, closing; typing with Tarot's
keyboard, which makes the window smaller; the clipboard both ways; a crash of Xwayland and a new
start; the lock, under which X11 programs see no input; the server stops when nothing uses it; and
a session without the packages is unchanged.
"""
import argparse
import json
import os
from pathlib import Path
import signal
import stat
import subprocess
import sys
import time

from device_geometry_replay import Session, programs
from notification_replay import await_value
from phone_touch_keyboard import Keyboard
from x11_replay_input import X11Input

FIXTURE = Path(__file__).with_name('x11_fixture.py').resolve()
STATUS_BAR = 32


def events(path, kind=None):
    if not path.exists():
        return []
    found = [json.loads(line) for line in path.read_text().splitlines(keepends=True) if line.endswith('\n')]
    return [event for event in found if kind in (None, event['event'])]


def last(path, kind, **fields):
    """The newest event of this kind, once it has these values."""
    def newest():
        return next(iter(reversed(events(path, kind))), {})
    return await_value(newest, lambda event: event and all(event[key] == value for key, value in fields.items()), seconds=10)


def children(pid):
    found = []
    for folder in Path('/proc').glob('[0-9]*'):
        try:
            if int((folder/'stat').read_text().rsplit(')', 1)[1].split()[1]) == pid:
                found.append((int(folder.name), (folder/'comm').read_text().strip()))
        except (OSError, IndexError):
            pass
    return found


class Replay:
    def __init__(self, out, device, satellite):
        self.out, self.device = out, device
        self.scale = device['scale']
        self.width, self.height = device['width']/self.scale, device['height']/self.scale
        home = out/'home'
        entries = home/'.local/share/applications'
        entries.mkdir(parents=True)
        self.window, self.terminal, self.wayland = (out/f'{name}.jsonl' for name in ('window', 'terminal', 'wayland'))
        python = f'{sys.executable} {FIXTURE}'
        for name, title, command, extra in (
                ('org.tarot.X11Fixture', 'X11 fixture', f'{python} window {self.window}', 'StartupWMClass=Tarot-X11-Fixture\n'),
                ('org.tarot.WaylandFixture', 'Wayland fixture', f'{python} wayland {self.wayland}', ''),
                ('xterm', 'XTerm', f'xterm -e {python} terminal {self.terminal}', '')):
            (entries/f'{name}.desktop').write_text(
                f'[Desktop Entry]\nType=Application\nName={title}\nExec={command}\n{extra}')
        os.environ.update(HOME=str(home), XDG_DATA_HOME=str(home/'.local/share'), XDG_CONFIG_HOME=str(home/'.config'),
                          XDG_CACHE_HOME=str(home/'.cache'), DBUS_SESSION_BUS_ADDRESS='unix:path=/nonexistent',
                          PULSE_SERVER='unix:/nonexistent', NO_AT_BRIDGE='1', GSETTINGS_BACKEND='memory')
        path = os.environ['PATH']
        if satellite:
            os.environ['PATH'] = f'{satellite}:{path}'
        self.locker = out/'locker-commands.jsonl'
        self.locker.write_text('')
        lock = ['--lock-probe-unlocked-start', '--lock-client', programs()/'examples/lock-probe', '--verify-lock-blank']
        for argument in ('--role', 'locker', '--report', out/'locker.jsonl', '--commands', self.locker):
            lock.append(f'--lock-client-arg={argument}')
        self.session = Session(out/'session.log', device, '--xwayland', '--input-method', programs()/'tarot-keyboard',
                               *lock, seconds=300)
        os.environ['PATH'] = path

    def __enter__(self):
        self.session.__enter__()
        self.mouse = X11Input(self.session.process.pid)
        await_value(self.mouse.find, bool)
        self.until(lambda status: status['application_count'])
        return self

    def __exit__(self, *error):
        self.mouse.close()
        # Leaving in order removes the display's files from /tmp, which SIGTERM does not.
        try:
            self.session.request('exit')
            self.session.process.wait(timeout=8)
        except (OSError, AssertionError, subprocess.TimeoutExpired):
            pass
        self.session.__exit__(*error)

    def until(self, condition, seconds=15):
        for _ in range(3):
            try:
                return self.session.until(condition, seconds)
            except AssertionError as error:
                # A busy computer, mostly while the session starts.
                if 'timed out' not in str(error):
                    raise
        raise SystemExit('Tarot does not answer')

    def click(self, x, y):
        """In panel pixels."""
        self.mouse.move(x, y)
        time.sleep(.06)
        self.mouse.button(True)
        time.sleep(.08)
        self.mouse.button(False)
        time.sleep(.2)

    def touch(self, x, y):
        self.click(x*self.scale, y*self.scale)

    def control(self, report, name):
        """A control of the program, whose window starts below the status bar."""
        def newest():
            return next((e for e in reversed(events(report, 'place')) if e['name'] == name), None)
        place = await_value(newest, bool, seconds=10)
        time.sleep(.4)
        place = newest()
        self.click(place['x'], place['y']+round(STATUS_BAR*self.scale))
        return place

    def capture(self, name):
        time.sleep(.6)
        path = self.out/f'{name}.png'
        self.session.request('capture', path=str(path))
        self.until(lambda s: path.exists() and not s['capture_pending'] and not s['capture_error'])

    def open(self, name, cards):
        self.session.request('launch', id=f'{name}.desktop')
        return self.until(lambda s: len(s['cards']) == cards, seconds=25)

    def keyboard_button(self):
        self.touch(self.width-31, self.height-18)

    def geometry(self, status, card):
        return next(g for g in status['native_geometry'] if g['id'] == card)['geometry']


def check_cards(run):
    """Nothing runs until the first program connects; both open as cards of their applications."""
    before = run.until(lambda s: s['xwayland']['display'])['xwayland']
    assert before['pid'] is None and before['starts'] == 0, before
    number = before['display'][1:]
    run.socket, run.lock = Path(f'/tmp/.X11-unix/X{number}'), Path(f'/tmp/.X{number}-lock')
    mode = run.socket.stat().st_mode
    assert stat.S_ISSOCK(mode) and stat.S_IMODE(mode) == 0o600, oct(mode)
    status = run.open('org.tarot.X11Fixture', 1)
    card = run.until(lambda s: s['cards'][0]['app_id'] == 'org.tarot.X11Fixture')['cards'][0]
    assert card['title'] == 'X11 fixture', card
    assert events(run.window, 'start')[0]['session'] == {
        'DISPLAY': before['display'], 'WAYLAND_DISPLAY': status['wayland_display'], 'GDK_BACKEND': 'wayland,x11',
        'QT_QPA_PLATFORM': 'wayland;xcb', 'SDL_VIDEODRIVER': 'wayland,x11'}
    display = last(run.window, 'display')
    assert display['name'] == 'X11Display', display
    # The window fills the card's area at the panel's own pixels, without a title bar of its own.
    status = run.until(lambda s: run.geometry(s, card['id'])['width'] == int(run.width))
    geometry, area = run.geometry(status, card['id']), status['app_area']
    assert (geometry['x'], geometry['y']) == (0, 0) and geometry['height'] == int(area['height']), (geometry, area)
    size = await_value(lambda: events(run.window, 'size')[-1], lambda e: abs(e['width']-run.device['width']) <= run.scale)
    assert abs(size['height']-geometry['height']*run.scale) <= run.scale, (size, geometry)
    run.window_card = card['id']
    run.capture('1-window')
    return dict(display=display, size=size, geometry=geometry)


def check_menu(run):
    run.control(run.window, 'file')
    last(run.window, 'menu', open=True)
    run.capture('2-menu')
    run.control(run.window, 'choose')
    last(run.window, 'chosen')
    last(run.window, 'menu', open=False)


def check_dialog(run):
    run.control(run.window, 'ask')
    status = run.until(lambda s: len(s['native_windows']) == 2 and all(w['mapped'] for w in s['native_windows']))
    assert len(status['cards']) == 1, status['cards']
    dialog = status['native_windows'][-1]
    assert dialog['parent'] == run.window_card, dialog
    run.capture('3-dialog')
    place = next(e for e in reversed(events(run.window, 'place')) if e['name'] == 'ok')
    # The program knows only its own coordinates; Tarot centres the dialog.
    visual = run.geometry(run.session.request('status'), dialog['id'])
    area = status['app_area']
    left = area['x']+(area['width']-visual['width'])/2
    top = area['y']+(area['height']-visual['height'])/2
    run.click(left*run.scale+place['x'], top*run.scale+place['y'])
    last(run.window, 'answer', value=-5)
    run.until(lambda s: len(s['native_windows']) == 1)


def check_typing(run):
    full = events(run.window, 'size')[-1]['height']
    run.control(run.window, 'field')
    run.keyboard_button()
    status = run.until(lambda s: s['keyboard_visible'])
    assert not status['keyboard_overlay'] and status['keyboard_rect']['height'] > 240, status['keyboard_rect']
    wanted = status['app_area']['height']*run.scale
    small = await_value(lambda: events(run.window, 'size')[-1], lambda e: e['height'] < full-200*run.scale, seconds=10)
    assert abs(small['height']-wanted) <= run.scale, (small, wanted)
    run.capture('4-keyboard')
    keys = Keyboard(run.touch, run.width, run.height)
    keys.type_ascii('Hi, x11')
    # Letters that no US keyboard has.
    keys.type_ascii('1')
    keys.backspace()
    keys.tap(69.2, 609)
    last(run.window, 'text', value='Hi, x11é')
    run.capture('5-typed')
    run.keyboard_button()
    run.until(lambda s: not s['keyboard_visible'])
    await_value(lambda: events(run.window, 'size')[-1]['height'], lambda height: height == full, seconds=10)
    return dict(full=full, small=small['height'])


def check_terminal(run):
    run.open('xterm', 2)
    status = run.until(lambda s: any(c['app_id'] == 'xterm' for c in s['cards']))
    run.terminal_card = next(c['id'] for c in status['cards'] if c['app_id'] == 'xterm')
    assert status['view'] == {'App': run.terminal_card}, status['view']
    before = await_value(lambda: events(run.terminal, 'size'), bool, seconds=10)[-1]
    run.keyboard_button()
    run.until(lambda s: s['keyboard_visible'] and s['keyboard_owner'] == run.terminal_card)
    await_value(lambda: events(run.terminal, 'size')[-1]['lines'], lambda lines: lines < before['lines'], seconds=10)
    keys = Keyboard(run.touch, run.width, run.height)
    keys.type_ascii('ls')
    keys.enter()
    rect = run.session.request('status')['keyboard_rect']
    controls = rect['y']+5+20
    width = run.width-10
    run.touch(5+width/14, controls)       # Ctrl
    keys.type_ascii('c')
    run.touch(5+width*5/14, controls)     # Tab
    run.touch(5+width*9/14, controls)     # Up
    typed = await_value(lambda: ''.join(e['hex'] for e in events(run.terminal, 'bytes')), lambda text: len(text) >= 16, seconds=8)
    assert bytes.fromhex(typed) in (b'ls\r\x03\t\x1b[A', b'ls\r\x03\t\x1bOA'), bytes.fromhex(typed)
    run.capture('6-terminal')
    run.keyboard_button()
    run.until(lambda s: not s['keyboard_visible'])
    run.session.request('overview')
    run.capture('7-cards')


def check_clipboard(run):
    status = run.open('org.tarot.WaylandFixture', 3)
    run.wayland_card = status['view']['App']
    assert last(run.wayland, 'display')['name'] == 'GdkWaylandDisplay'
    run.session.request('activate', id=run.window_card)
    last(run.window, 'focus', value=True)
    Path(f'{run.window}.copy').write_text('')
    last(run.window, 'copied')
    run.session.request('activate', id=run.wayland_card)
    last(run.wayland, 'clipboard', text='Hi, x11é')
    # And back: only the focused program may offer something new. Its field has the focus.
    run.mouse.key('w')
    last(run.wayland, 'text', value='w')
    Path(f'{run.wayland}.copy').write_text('')
    last(run.wayland, 'copied')
    run.session.request('activate', id=run.window_card)
    last(run.window, 'clipboard', text='w')


def check_close(run):
    run.session.request('close', id=run.window_card)
    last(run.window, 'close')
    run.until(lambda s: all(card['id'] != run.window_card for card in s['cards']))


def check_crash(run):
    """The Wayland program stays; X11 programs go, and a new one starts a new server."""
    status = run.session.request('status')
    satellite = status['xwayland']['pid']
    server = next(pid for pid, name in children(satellite) if name == 'Xwayland')
    os.kill(server, signal.SIGKILL)
    status = run.until(lambda s: [c['id'] for c in s['cards']] == [run.wayland_card] and s['xwayland']['pid'] is None)
    assert status['xwayland']['failures'] == 1, status['xwayland']
    assert not Path(f'/proc/{satellite}').exists()
    status = run.open('org.tarot.X11Fixture', 2)
    assert status['xwayland']['starts'] == 2 and status['xwayland']['pid'], status['xwayland']
    run.window_card = status['view']['App']
    run.control(run.window, 'field')
    run.mouse.key('x')
    last(run.window, 'text', value='x')


def check_lock(run):
    def locker(action):
        with run.locker.open('a') as file:
            file.write(json.dumps({'action': action})+'\n')
    place = events(run.window, 'place')[-1]
    locker('lock')
    lock = run.until(lambda s: s['lock']['phase'] == 'Locked' and s['lock']['blank_verified']
                     and s['lock']['last_presented_surface'])['lock']
    last(run.window, 'focus', value=False)
    before = len(events(run.window))
    for x in (place['x'], place['x']+20):
        run.click(x, place['y']+round(STATUS_BAR*run.scale))
    run.mouse.key('q')
    try:
        run.session.request('launch', id='xterm.desktop')
        raise SystemExit('A program was launched under the lock')
    except AssertionError as error:
        assert 'locked' in str(error)
    # A program that starts by itself meanwhile, as a service may.
    second = run.out/'second.jsonl'
    environment = dict(os.environ, DISPLAY=':'+run.socket.name[1:], GDK_BACKEND='x11')
    program = subprocess.Popen([sys.executable, FIXTURE, 'window', second], env=environment)
    try:
        last(second, 'display')
        time.sleep(1.5)
        # Only the offer of the clipboard may differ, and it must not be readable.
        news = [e for e in events(run.window)[before:] if e['event'] not in ('clipboard', 'place', 'size')]
        assert not news, news
        assert not events(second, 'key') and not events(second, 'button') and not events(second, 'motion')
        assert all(not e['text'] for e in events(second, 'clipboard')), events(second, 'clipboard')
        assert not any(e['value'] for e in events(second, 'focus')), events(second, 'focus')
        # No frame but the locker's since the lock, whatever the X11 programs drew.
        after = run.session.request('status')['lock']
        assert after['phase'] == 'Locked' and after['last_presented_surface'], after
        assert after['unprotected_presentations'] == lock['unprotected_presentations'], (lock, after)
        locker('unlock')
        status = run.until(lambda s: s['lock']['phase'] == 'Unlocked' and len(s['cards']) == 3)
        run.session.request('activate', id=run.window_card)
        last(run.window, 'focus', value=True)
        run.capture('8-unlocked')
    finally:
        program.terminate()
        program.wait()
    run.until(lambda s: len(s['cards']) == 2)
    return dict(cards=len(status['cards']))


def check_idle(run):
    """Half a minute after the last X11 program the server is gone; the next one starts it again."""
    satellite = run.session.request('status')['xwayland']['pid']
    server = next(pid for pid, name in children(satellite) if name == 'Xwayland')
    run.session.request('close', id=run.window_card)
    run.until(lambda s: len(s['cards']) == 1)
    began = time.monotonic()
    status = run.until(lambda s: s['xwayland']['pid'] is None, seconds=45)
    waited = time.monotonic()-began
    assert waited > 25 and status['xwayland']['error'] is None and status['xwayland']['failures'] == 0, status['xwayland']
    await_value(lambda: any(Path(f'/proc/{pid}').exists() for pid in (satellite, server)), lambda alive: not alive)
    status = run.open('org.tarot.X11Fixture', 2)
    assert status['xwayland']['starts'] == 3, status['xwayland']
    return dict(seconds=round(waited, 1))


def check_absent(out, device):
    """Without the packages: no display, no socket, and programs are not told of one."""
    folder = out/'absent'
    folder.mkdir()
    bare = folder/'bin'
    bare.mkdir()
    # Everything else stays: GTK starts helpers of its own.
    for source in reversed(os.environ['PATH'].split(':')):
        for program in Path(source).glob('*'):
            if program.name not in ('Xwayland', 'xwayland-satellite'):
                (bare/program.name).unlink(missing_ok=True)
                (bare/program.name).symlink_to(program)
    path = os.environ['PATH']
    os.environ['PATH'] = str(bare)
    try:
        run = Replay(folder, device, None)
    finally:
        os.environ['PATH'] = path
    with run:
        run.open('org.tarot.WaylandFixture', 1)
        status = run.session.request('status')['xwayland']
        assert status['display'] is None and status['starts'] == 0, status
        session = events(run.wayland, 'start')[0]['session']
        assert session['DISPLAY'] is None and session['GDK_BACKEND'] == 'wayland', session


def check_broken(out, device):
    """A server that cannot start is tried ever more seldom, and programs are refused, not left waiting."""
    folder = out/'broken'
    (folder/'bin').mkdir(parents=True)
    satellite = folder/'bin/xwayland-satellite'
    satellite.write_text('#!/bin/sh\nexit 1\n')
    satellite.chmod(0o755)
    with Replay(folder, device, folder/'bin') as run:
        display = run.until(lambda s: s['xwayland']['display'])['xwayland']['display']
        program = subprocess.run([sys.executable, FIXTURE, 'window', folder/'refused.jsonl'], capture_output=True,
                                 env=dict(os.environ, DISPLAY=display, GDK_BACKEND='x11'), timeout=20)
        assert program.returncode != 0
        time.sleep(3)
        status = run.session.request('status')['xwayland']
        assert status['pid'] is None and status['error'] and 3 <= status['starts'] <= 5, status
        run.open('org.tarot.WaylandFixture', 1)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--satellite', type=Path, required=True)
    parser.add_argument('--scale', type=float, default=1.5)
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    device = dict(width=480, height=854, scale=args.scale)
    if args.scale == int(args.scale):
        # The screen of with_xvfb.py is 1200 pixels high.
        device = dict(width=720, height=1180, scale=args.scale)
    record = {'passed': False, 'device': device}
    try:
        with Replay(out, device, args.satellite.resolve()) as run:
            for check in (check_cards, check_menu, check_dialog, check_typing, check_terminal, check_clipboard,
                          check_close, check_crash, check_lock, check_idle):
                name = check.__name__.removeprefix('check_')
                record[name] = check(run) or True
                print('ok:', name, flush=True)
            run.session.request('exit')
            assert run.session.process.wait(timeout=8) == 0
            assert not run.socket.exists() and not run.lock.exists()
        check_absent(out, device)
        check_broken(out, device)
        record['absent'] = record['broken'] = record['passed'] = True
        print('PASS: X11 programs are ordinary cards', out)
    finally:
        (out/'validation.json').write_text(json.dumps(record, indent=2)+'\n')


if __name__ == '__main__':
    main()
