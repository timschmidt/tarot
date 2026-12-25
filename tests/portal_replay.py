#!/usr/bin/env python3
"""Portals in a nested Tarot: the real xdg-desktop-portal of this computer, tarot-portal and
Tarot's own file chooser, on private D-Bus daemons and in a home folder of the test.

    cargo build --workspace --bins && cargo build --example lock-probe
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/portal_replay.py --output DIR

Checked: settings are read and follow the chosen theme and text size; pictures of the screen are allowed, denied, withdrawn and refused
while locked or while a password is asked for; the two keys take one; files are opened and
saved; an app is chosen; the screen and sleep are held off only as long as asked; notifications
arrive; only xdg-desktop-portal is served; and nothing runs once all is settled.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import time
from urllib.parse import unquote, urlparse

from PIL import Image, ImageChops
from gi.repository import GLib

from device_geometry_replay import DEVICES, Session, programs
from hardware_replay import PrivateInput
from lock_replay import append, events
from notification_replay import await_value
from portal_desk import DESKTOP, OBJECT, PORTAL, Client, Desk

APP = 'org.example.Notes'
BACKEND = 'org.freedesktop.impl.portal.desktop.tarot'
DENIED, ALLOWED, REFUSED = 1, 0, 2
POWER, VOLUME_DOWN = 124, 122
# The buttons of the picture question, in the shell's units on the Jelly Star.
YES, NO = (160, 298), (160, 351)


def settings(client):
    def read(key):
        value = client.call(PORTAL+'Settings', 'ReadOne', GLib.Variant('(ss)', ('org.freedesktop.appearance', key)))
        return value.unpack()[0]
    assert read('color-scheme') == 1 and read('contrast') == 0
    accent = read('accent-color')
    assert len(accent) == 3 and all(0 <= part <= 1 for part in accent), accent
    return accent


class Replay:
    def __init__(self, folder, flatpak=None):
        self.folder, self.flatpak = folder, flatpak
        self.desk = Desk(folder/'desk')
        self.device = DEVICES['unihertz-jellystar']
        self.report, self.commands = folder/'locker.jsonl', folder/'locker.commands'
        self.commands.write_text('')
        self.controls = folder/'controls.json'
        self.install()
        os.environ.update(TAROT_PORTAL_DIALOG=str(programs()/'tarot-apps'), TAROT_APPS_REPORT=str(self.controls))
        locker = [f'--lock-client-arg={part}' for part in ('--role', 'locker', '--report', self.report, '--commands', self.commands)]
        self.session = Session(folder/'tarot.log', self.device, '--publish-session-environment', '--notifications',
                               '--system-services', '--platform-bus', self.desk.system, '--hardware-keys',
                               '--idle-lock-ms', 3600000, '--lock-client', programs()/'examples/lock-probe', *locker,
                               '--input-method', programs()/'tarot-keyboard', '--portal', programs()/'tarot-portal', seconds=600)

    def install(self):
        """Three apps: the one that asks, and two that open links by writing them down."""
        apps = self.desk.folder/'share/applications'
        apps.mkdir(parents=True)
        (apps/f'{APP}.desktop').write_text('[Desktop Entry]\nType=Application\nName=Notes\nExec=true\n')
        if self.flatpak:
            exported = Path('/var/lib/flatpak/exports/share/applications')/f'{self.flatpak}.desktop'
            shutil.copy(exported, apps)
        for name in ('Reader', 'Browser'):
            (apps/f'org.example.{name}.desktop').write_text(
                f'[Desktop Entry]\nType=Application\nName={name}\nMimeType=x-scheme-handler/https;\n'
                f'Exec=sh -c "echo %u > {self.folder}/opened-{name}"\n')
        (apps/'mimeinfo.cache').write_text('[MIME Cache]\nx-scheme-handler/https=org.example.Reader.desktop;org.example.Browser.desktop;\n')
        documents = self.desk.home/'Documents'
        (documents/'Letters').mkdir(parents=True)
        Image.new('RGB', (300, 200), (200, 80, 60)).save(documents/'Red.png')
        Image.new('RGB', (200, 300), (60, 80, 200)).save(documents/'Blue with a rather long name for one line.png')
        (documents/'List.txt').write_text('milk\n')
        for name in ('Downloads', 'Pictures'):
            (self.desk.home/name).mkdir()

    def __enter__(self):
        self.input = None
        try:
            return self.begin()
        except BaseException:
            # Python does not call __exit__ then, and the bus daemons would stay.
            self.close(*sys.exc_info())
            raise

    def begin(self):
        self.session.__enter__()
        self.input = PrivateInput(self.session.process.pid, self.desk.children[0], os.environ['DISPLAY'])
        await_value(self.input.find, bool)
        self.input.move(160, 400)
        self.frontend = self.desk.frontend()
        self.client = Client(self.desk.bus)
        dbus = lambda name: self.client.call('org.freedesktop.DBus', 'NameHasOwner', GLib.Variant('(s)', (name,)),
                                             name='org.freedesktop.DBus', path='/org/freedesktop/DBus').unpack()[0]
        await_value(lambda: dbus(DESKTOP) and dbus(BACKEND), bool, seconds=30)
        self.client.close()
        self.client = Client(self.desk.bus, APP)
        return self

    def __exit__(self, *error):
        if error[0] is not None:
            # What it looked like when it went wrong.
            try:
                (self.folder/'failed.json').write_text(json.dumps(self.tell('status'), indent=1))
                self.capture('failed')
            except (AssertionError, OSError, ValueError):
                pass
        self.close(*error)

    def close(self, *error):
        try:
            if self.input:
                self.input.close()
            self.session.__exit__(*error)
        finally:
            self.desk.close()

    # The shell

    def tell(self, command, **fields):
        """On a busy computer an answer may take longer than the control socket waits."""
        for _ in range(5):
            try:
                return self.session.request(command, **fields)
            except AssertionError as error:
                if 'timed out' not in str(error):
                    raise
        raise AssertionError('Tarot does not answer')

    def until(self, condition, seconds=20):
        return await_value(lambda: self.tell('status'), condition, seconds=seconds)

    def lock_ready(self):
        """The stand-in for the lock screen locks when it is told to."""
        lock = self.until(lambda s: s['lock']['locker']['pid'])['lock']
        await_value(lambda: events(self.report), lambda all: any(
            event['event'] == 'ready' and event['pid'] == lock['locker']['pid'] for event in all))
        append(self.commands, 'lock')
        return self.until(lambda s: s['lock']['phase'] == 'Locked')

    def unlock(self):
        append(self.commands, 'unlock')
        return self.until(lambda s: s['lock']['phase'] == 'Unlocked' and 'portal' in s)

    def touch(self, at):
        scale = self.device['scale']
        self.input.move(at[0]*scale, at[1]*scale)
        time.sleep(.1)
        self.input.button(True)
        time.sleep(.1)
        self.input.button(False)
        time.sleep(.3)

    def capture(self, name):
        time.sleep(.8)
        path = self.folder/f'{name}.png'
        self.tell('capture', path=str(path))
        self.until(lambda s: path.exists() and not s['capture_pending'])
        return path

    def question(self):
        self.until(lambda s: s['system_menu_open'] and s['system_page'] == 'Question')
        # A tap that comes too early is ignored.
        time.sleep(1.5)

    def closed(self):
        return self.until(lambda s: not s['system_menu_open'] and s['portal']['asked'] is None)

    # The dialog

    def control(self, name):
        def found():
            try:
                return next((c for c in json.loads(self.controls.read_text()) if c['name'].strip() == name), None)
            except (OSError, ValueError):
                return None
        return await_value(found, bool, seconds=15)

    def tap(self, name):
        control = self.control(name)
        self.touch((control['x'], control['y']+32))

    def dialog(self):
        self.until(lambda s: any(card['app_id'] == 'org.tarot.Dialog' for card in s['cards']), seconds=30)
        self.until(lambda s: any(s['view'] == {'App': card['id']} and card['app_id'] == 'org.tarot.Dialog' for card in s['cards']))
        # Its card opens with a movement, and the first frames do not have the last layout.
        time.sleep(1)
        return self.tell('status')

    # Asking

    def answered(self, request, seconds=20):
        return await_value(request.answer, lambda result: result is not None, seconds=seconds)

    def screenshot(self):
        return self.client.ask('Screenshot', 'Screenshot', 's', '')

    def pictures(self):
        return sorted((self.desk.home/'Pictures/Screenshots').glob('*'))


def same(first, second):
    """Whether two pictures show the same, apart from the clock."""
    first, second = (Image.open(path).convert('RGB') for path in (first, second))
    if first.size != second.size:
        return False
    below = (0, 60, *first.size)
    return ImageChops.difference(first.crop(below), second.crop(below)).getbbox() is None


def locked_first(replay):
    """A session begins locked: nothing is asked and nothing is shown."""
    replay.lock_ready()
    assert replay.answered(replay.screenshot())[0] == REFUSED
    assert replay.answered(replay.client.ask('FileChooser', 'OpenFile', 'ss', '', 'Open'))[0] == REFUSED
    status = replay.unlock()
    assert status['cards'] == [] and not status['system_menu_open'], status['cards']


def strangers(replay):
    """No program but xdg-desktop-portal is served, whatever it says."""
    stranger = Client(replay.desk.bus)
    try:
        stranger.call('org.freedesktop.impl.portal.Screenshot', 'Screenshot',
                      GLib.Variant('(ossa{sv})', (OBJECT+'/request/a/b', APP, '', {})), name=BACKEND)
        raise AssertionError('A stranger was served')
    except GLib.Error as error:
        assert 'AccessDenied' in error.message, error.message
    stranger.close()
    answer = replay.tell('status')
    assert answer['portal']['asked'] is None and not answer['system_menu_open']


def pictures(replay):
    before = replay.capture('app')
    request = replay.screenshot()
    replay.question()
    replay.capture('question-picture')
    replay.touch(YES)
    code, results = replay.answered(request)
    assert code == ALLOWED, code
    path = Path(unquote(urlparse(results['uri']).path))
    assert [path] == replay.pictures(), (path, replay.pictures())
    assert path.stat().st_mode & 0o777 == 0o600
    # Neither the question nor anything else is over the app.
    assert same(path, before), 'The picture does not show what the person saw'
    replay.closed()

    request = replay.screenshot()
    replay.question()
    replay.touch(NO)
    assert replay.answered(request)[0] == DENIED
    replay.closed()
    assert replay.answered(replay.screenshot())[0] == REFUSED, 'An app may nag'
    time.sleep(5)

    # Going anywhere else is a no.
    request = replay.screenshot()
    replay.question()
    replay.tell('home')
    assert replay.answered(request)[0] == DENIED
    replay.closed()
    time.sleep(5)
    replay.tell('activate', id=replay.card)

    # The app gives up.
    request = replay.screenshot()
    replay.question()
    request.close()
    replay.closed()

    # A lock comes between the question and its answer.
    request = replay.screenshot()
    replay.question()
    replay.tell('lock')
    assert replay.answered(request)[0] == REFUSED
    replay.lock_ready()
    assert replay.answered(replay.screenshot())[0] == REFUSED
    status = replay.unlock()
    assert not status['system_menu_open'], 'A question outlived the lock'
    assert replay.pictures() == [path]


def keys(replay):
    """Power and volume down together, in either order; power alone still locks."""
    def chord(first, second):
        old = replay.pictures()
        replay.input.key(first, True)
        time.sleep(.03)
        replay.input.key(second, True)
        time.sleep(.2)
        replay.input.key(second, False)
        replay.input.key(first, False)
        new = await_value(replay.pictures, lambda now: len(now) > len(old), seconds=10)
        return next(path for path in new if path not in old)
    replay.until(lambda s: not s['notifications']['banner'], seconds=30)
    before = replay.capture('keys-before')
    assert same(chord(POWER, VOLUME_DOWN), before)
    status = replay.until(lambda s: s['notifications']['items'])
    assert status['lock']['phase'] == 'Unlocked' and status['volume_feedback'] is None
    replay.capture('keys-told')
    replay.until(lambda s: not s['notifications']['banner'], seconds=30)

    # The picture is upright when the phone is turned.
    replay.tell('rotate', orientation='left-up')
    replay.until(lambda s: s['output']['orientation'] == 'left-up')
    raw = Image.open(replay.capture('turned-before'))
    turned = chord(VOLUME_DOWN, POWER)
    upright = replay.folder/'turned-expected.png'
    raw.transpose(Image.Transpose.ROTATE_270).save(upright)
    Image.open(turned).save(replay.folder/'turned.png')
    assert same(turned, upright), 'The picture is not upright'
    replay.tell('rotate', orientation='normal')
    replay.until(lambda s: s['output']['orientation'] == 'normal' and not s['notifications']['banner'], seconds=30)

    replay.input.tap(POWER)
    replay.until(lambda s: s['lock']['phase'] != 'Unlocked')
    replay.lock_ready()
    old = replay.pictures()
    replay.input.key(VOLUME_DOWN, True)
    replay.input.key(POWER, True)
    time.sleep(.3)
    replay.input.key(POWER, False)
    replay.input.key(VOLUME_DOWN, False)
    time.sleep(1)
    replay.unlock()
    assert replay.pictures() == old, 'A picture was taken of the lock screen'


def passwords(replay):
    """No picture while a password field is typed into, for nobody."""
    old = replay.pictures()
    replay.app.send_signal(signal.SIGUSR1)
    replay.until(lambda s: s['keyboard_visible'])
    time.sleep(.5)
    assert replay.answered(replay.screenshot())[0] == REFUSED
    count = len(replay.tell('status')['notifications']['items'])
    replay.input.key(POWER, True)
    replay.input.key(VOLUME_DOWN, True)
    replay.input.key(VOLUME_DOWN, False)
    replay.input.key(POWER, False)
    replay.until(lambda s: len(s['notifications']['items']) > count)
    replay.capture('password-refused')
    assert replay.pictures() == old
    replay.app.send_signal(signal.SIGUSR2)
    replay.until(lambda s: not s['keyboard_visible'])


def files(replay):
    documents = replay.desk.home/'Documents'
    folder = GLib.Variant('ay', bytes(documents)+b'\0')
    kinds = [('Pictures', [(1, 'image/png')]), ('Everything', [(0, '*')])]
    link = lambda results: [Path(unquote(urlparse(uri).path)) for uri in results['uris']]

    request = replay.client.ask('FileChooser', 'OpenFile', 'ss', '', 'Attach a picture',
                                filters=GLib.Variant('a(sa(us))', kinds), current_folder=folder)
    status = replay.dialog()
    cards = {card['id']: card for card in status['cards']}
    dialog = next(card for card in cards.values() if card['app_id'] == 'org.tarot.Dialog')
    assert dialog['stack'] == cards[replay.card]['stack'], 'The dialog is not with its app'
    replay.control('Red.png')
    assert not any(c['name'] == 'List.txt' for c in json.loads(replay.controls.read_text()))
    replay.capture('files-open')
    replay.tap('Red.png')
    code, results = replay.answered(request)
    assert code == ALLOWED and link(results) == [documents/'Red.png'], results
    assert results['current_filter'][0] == 'Pictures', results
    replay.until(lambda s: s['view'] == {'App': replay.card} and len(s['cards']) == len(cards)-1)

    # Several, after the kind was changed.
    request = replay.client.ask('FileChooser', 'OpenFile', 'ss', '', 'Attach', multiple=GLib.Variant('b', True),
                                accept_label=GLib.Variant('s', '_Attach'), filters=GLib.Variant('a(sa(us))', kinds),
                                current_folder=folder)
    replay.dialog()
    replay.tap('Show')
    replay.tap('Everything')
    replay.tap('List.txt')
    replay.tap('Red.png')
    replay.capture('files-several')
    replay.tap('Attach (2)')
    code, results = replay.answered(request)
    assert code == ALLOWED and link(results) == [documents/'List.txt', documents/'Red.png'], results

    # A folder, with a question of the app's own.
    choices = [('sub', 'Folders inside too', [], 'false')]
    request = replay.client.ask('FileChooser', 'OpenFile', 'ss', '', 'Sync a folder', directory=GLib.Variant('b', True),
                                choices=GLib.Variant('a(ssa(ss)s)', choices), current_folder=folder)
    replay.dialog()
    replay.tap('Folders inside too')
    replay.tap('Letters')
    replay.capture('files-folder')
    replay.tap('Choose')
    code, results = replay.answered(request)
    assert code == ALLOWED and link(results) == [documents/'Letters'] and results['choices'] == [('sub', 'true')], results

    # Saving over a file asks first; a new name does not.
    def save(name):
        request = replay.client.ask('FileChooser', 'SaveFile', 'ss', '', 'Save the list', current_folder=folder,
                                    current_name=GLib.Variant('s', name))
        replay.dialog()
        replay.control('List.txt')
        return request
    request = save('List.txt')
    replay.capture('files-save')
    replay.tap('Save')
    replay.control('Replace')
    replay.capture('files-replace')
    replay.tap('Replace')
    code, results = replay.answered(request)
    assert code == ALLOWED and link(results) == [documents/'List.txt'], results
    request = save('New list.txt')
    replay.tap('Save')
    assert link(replay.answered(request)[1]) == [documents/'New list.txt']

    # Closing the dialog is a no, and an app that gives up closes it.
    request = save('Never.txt')
    replay.tap('Cancel')
    assert replay.answered(request)[0] == DENIED
    request = replay.client.ask('FileChooser', 'OpenFile', 'ss', '', '')
    replay.dialog()
    request.close()
    replay.until(lambda s: len(s['cards']) == 1)

    # The places, where no folder is given for the first time.
    (replay.desk.home/'.local/share/tarot-dialog/folder').unlink()
    request = replay.client.ask('FileChooser', 'OpenFile', 'ss', '', 'Open')
    replay.dialog()
    replay.control('Downloads')
    replay.capture('files-places')
    replay.tap('Downloads')
    replay.capture('files-empty')
    replay.tap('Cancel')
    assert replay.answered(request)[0] == DENIED


def apps(replay):
    request = replay.client.ask('OpenURI', 'OpenURI', 'ss', '', 'https://example.org/page', ask=GLib.Variant('b', True))
    replay.question()
    replay.capture('question-app')
    replay.touch((160, 180))
    assert replay.answered(request)[0] == ALLOWED
    opened = await_value(lambda: list(replay.folder.glob('opened-*')), bool)
    assert opened[0].read_text().strip() == 'https://example.org/page'
    replay.closed()


def holding(replay):
    reason = GLib.Variant('s', 'Copying')
    lit = replay.client.ask('Inhibit', 'Inhibit', 'su', '', 8, reason=reason)
    replay.until(lambda s: s['portal']['idle_apps'] == [APP] and s['lock']['idle']['policy']['inhibited'])
    # Only while the person looks at the app.
    replay.tell('home')
    replay.until(lambda s: not s['lock']['idle']['policy']['inhibited'])
    replay.tell('activate', id=replay.card)
    replay.until(lambda s: s['lock']['idle']['policy']['inhibited'])
    lit.close()
    replay.until(lambda s: s['portal']['idle_apps'] == [] and not s['lock']['idle']['policy']['inhibited'])
    other = Client(replay.desk.bus, APP)
    held = lambda: [what for what in replay.desk.held() if what[1] == 'Notes']
    other.ask('Inhibit', 'Inhibit', 'su', '', 4, reason=reason)
    await_value(held, lambda all: all == [('sleep', 'Notes', 'Copying', 'block')])
    # A program that is gone holds nothing.
    other.close()
    await_value(held, lambda all: all == [])


def notifications(replay):
    called = []
    replay.client.subscribe(PORTAL+'Notification', 'ActionInvoked', OBJECT, called.append)
    told = {'title': GLib.Variant('s', 'Milk'), 'body': GLib.Variant('s', 'is out'), 'default-action': GLib.Variant('s', 'show'),
            'default-action-target': GLib.Variant('s', 'milk')}
    add = lambda: replay.client.call(PORTAL+'Notification', 'AddNotification', GLib.Variant('(sa{sv})', ('one', told)))
    others = {item['source'] for item in replay.tell('status')['notifications']['items']}
    mine = lambda s: [item for item in s['notifications']['items'] if item['source'] not in others]
    add()
    first = mine(replay.until(mine))
    add()
    again = mine(replay.until(lambda s: mine(s) and mine(s)[0]['revision'] != first[0]['revision']))
    assert len(again) == 1 and again[0]['id'] == first[0]['id'], again
    replay.tell('notification_action', action={'Invoke': dict(id=again[0]['id'], revision=again[0]['revision'], key='default')})
    await_value(lambda: replay.client.turn() or called, bool)
    assert called[0][:2] == ('one', 'show') and called[0][2][0] == 'milk', called
    add()
    replay.until(lambda s: [item for item in mine(s) if item['live']])
    replay.client.call(PORTAL+'Notification', 'RemoveNotification', GLib.Variant('(s)', ('one',)))
    replay.until(lambda s: not [item for item in mine(s) if item['live']])


def access(replay):
    """What the frontend asks by itself, here for the camera."""
    request = replay.client.ask('Camera', 'AccessCamera', '')
    replay.question()
    replay.capture('question-access')
    replay.tell('home')
    assert replay.answered(request)[0] == DENIED
    replay.closed()
    replay.tell('activate', id=replay.card)


def flatpak(replay, app):
    """A real Flatpak app of this computer, with nothing of its own but its sandbox."""
    tests, wayland = Path(__file__).parent, replay.tell('status')['wayland_display']
    out = replay.folder/'sandbox.out'
    child = replay.desk.start(
        'sandbox', 'flatpak', 'run', '--command=python3', '--socket=wayland', f'--filesystem={tests}:ro',
        '--env=PYTHONDONTWRITEBYTECODE=1', '--env=GSK_RENDERER=cairo', f'--env=HOST_HOME={replay.desk.home}/Documents',
        app, tests/'portal_sandbox.py', stdin=subprocess.PIPE, stdout=out.open('w'), text=True,
        env=dict(os.environ, WAYLAND_DISPLAY=wayland))

    def told(what):
        def last():
            lines = [json.loads(line) for line in out.read_text().splitlines()]
            return next((line for line in reversed(lines) if line['what'] == what), None)
        return await_value(last, bool, seconds=60)

    def ask(what):
        child.stdin.write(what+'\n')
        child.stdin.flush()
    assert told('window')['sandbox'] is True
    replay.until(lambda s: any(card['app_id'] == app for card in s['cards']))
    ask('settings')
    answer = told('settings')
    assert answer['result'] == 1 and answer['home'] is None, answer

    old = replay.pictures()
    ask('screenshot')
    replay.question()
    replay.capture('flatpak-question')
    replay.touch(YES)
    answer = told('screenshot')
    assert answer['code'] == ALLOWED and len(replay.pictures()) == len(old)+1, answer
    assert answer['files'][0]['size'] == max(replay.pictures(), key=lambda path: path.stat().st_mtime).stat().st_size, answer
    replay.closed()

    ask('open')
    replay.dialog()
    replay.tap('Documents')
    replay.capture('flatpak-open')
    replay.tap('Red.png')
    answer = told('open')
    red = replay.desk.home/'Documents/Red.png'
    assert answer['code'] == ALLOWED and answer['files'][0]['size'] == red.stat().st_size, answer
    assert '/doc/' in answer['files'][0]['path'], 'Not given through the document portal'
    ask('save')
    replay.dialog()
    replay.tap('Save')
    assert told('save')['code'] == ALLOWED
    assert (replay.desk.home/'Documents/From the sandbox.txt').read_text() == 'saved'
    ask('camera')
    replay.question()
    replay.capture('flatpak-camera')
    replay.tell('home')
    assert told('camera')['code'] == DENIED
    child.stdin.close()
    replay.until(lambda s: not any(card['app_id'] == app for card in s['cards']))


def crash(replay):
    """The program starts again, and a question does not outlive it."""
    replay.screenshot()
    replay.question()
    old = replay.tell('status')['portal']['pid']
    os.kill(old, signal.SIGKILL)
    replay.until(lambda s: s['portal']['pid'] not in (None, old))
    replay.closed()

    def served():
        try:
            return settings(replay.client)
        except (AssertionError, GLib.Error):
            return None
    await_value(served, bool)


def look(replay):
    """Another theme and text size reach the apps, and those that listen are told."""
    def read(namespace, key):
        value = replay.client.call(PORTAL+'Settings', 'ReadOne', GLib.Variant('(ss)', (namespace, key)))
        return value.unpack()[0]
    heard = []
    replay.client.subscribe(PORTAL+'Settings', 'SettingChanged', None, lambda signal: heard.append(signal[:2]))
    size, accent = ('org.gnome.desktop.interface', 'text-scaling-factor'), ('org.freedesktop.appearance', 'accent-color')
    before = read(*accent)
    assert read(*size) == 1
    replay.tell('appearance', settings=dict(theme='gold', text_scale=1.15))
    await_value(lambda: read(*size), lambda now: now == 1.15)
    assert read(*accent) != before
    await_value(lambda: (replay.client.turn(), set(heard))[1], lambda now: now == {size, accent})
    replay.tell('appearance', settings=dict(theme='nocturne', text_scale=1))
    await_value(lambda: read(*accent), lambda now: now == before)


def settled(replay):
    replay.tell('home')
    replay.until(lambda s: not s['notifications']['banner'], seconds=30)
    time.sleep(2)
    pid = replay.tell('status')['portal']['pid']
    # The services that the private system bus lacks are looked for again and again, and each
    # time Tarot draws a frame; so this looks at the portal program alone.
    def woken():
        return {task.name: [line for line in (task/'status').read_text().splitlines() if 'ctxt_switches' in line]
                for task in Path(f'/proc/{pid}/task').iterdir()}
    before = woken()
    time.sleep(5)
    after = woken()
    assert after == before, f'The portal program still runs: {before} {after}'


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--only', nargs='+', help='Only these steps, by name')
    parser.add_argument('--flatpak', metavar='APP', help='Also run a client in the sandbox of this installed app, '
                        'one on org.gnome.Platform')
    arguments = parser.parse_args()
    output = arguments.output.resolve()
    output.mkdir(parents=True)
    done = []
    with Replay(output, arguments.flatpak) as replay:
        locked_first(replay)
        done.append('locked_first')
        settings(replay.client)
        done.append('settings')
        wayland = replay.tell('status')['wayland_display']
        replay.app = replay.desk.start('app', 'python3', Path(__file__).with_name('portal_app.py'), APP,
                                       env=dict(os.environ, WAYLAND_DISPLAY=wayland, GDK_BACKEND='wayland', GSK_RENDERER='cairo', GTK_IM_MODULE='wayland'))
        replay.card = replay.until(lambda s: s['cards'], seconds=30)['cards'][0]['id']
        for step in (strangers, pictures, keys, passwords, files, apps, holding, notifications, access, look, crash, settled):
            if arguments.only and step.__name__ not in arguments.only:
                continue
            step(replay)
            done.append(step.__name__)
            print('ok', step.__name__, flush=True)
        if arguments.flatpak:
            flatpak(replay, arguments.flatpak)
            done.append('flatpak')
        assert replay.tell('status')['lock']['first_presented_protected']
    (output/'result.json').write_text(json.dumps(dict(passed=True, checked=done))+'\n')
    print('PASS: portals:', ', '.join(done))


if __name__ == '__main__':
    main()
