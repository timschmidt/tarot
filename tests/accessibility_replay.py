#!/usr/bin/env python3
"""Tarot used through AT-SPI alone, as a screen reader uses it, with the library Orca uses.

    cargo build --workspace --bins
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/accessibility_replay.py --output DIR

Everything is private: the session bus, the accessibility bus, the settings and the runtime
directory. The lock screen's PAM is a stand-in, compiled here, with one password of its own.

Checked: nothing is started before an assistive program runs, and the watching thread sleeps;
unlocking with the lock screen's own keyboard, with the password in no description; an app from
the Launcher and its controls; a card; a row of the device menu; a notification's action; a
setting; the keyboard in an app; that a locked session shows and does nothing, not even through
objects kept from before; that all is taken away again; and that the loss of either bus is quiet.
"""
import contextlib
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from device_geometry_replay import DEVICES, Session, programs
from notification_replay import await_value

# Not the camera and the radio, which would open this computer's own.
APPS = ('alarms', 'fingerprints', 'messages', 'music', 'phone', 'podcasts', 'remote', 'tags')
PASSWORD, WRONG = 'willow', 'elm'
BODY = 'The usual place at noon'
PAM = r'''
#include <stdlib.h>
#include <string.h>
struct message { int style; const char *text; };
struct response { char *text; int code; };
struct conversation { int (*ask)(int, const struct message **, struct response **, void *); void *data; };
static struct conversation from;
int pam_start(const char *s, const char *u, const struct conversation *c, void **h) { from = *c; *h = &from; return 0; }
int pam_authenticate(void *h, int flags) {
    struct message m = { 1, "Password: " }; const struct message *all[] = { &m }; struct response *r = 0;
    if (from.ask(1, all, &r, from.data) || !r || !r->text) return 19;
    int wrong = strcmp(r->text, "PASSWORD"); free(r->text); free(r); return wrong ? 7 : 0;
}
int pam_acct_mgmt(void *h, int flags) { return 0; }
int pam_end(void *h, int status) { return 0; }
'''.replace('PASSWORD', PASSWORD)
BUS = '''<busconfig><type>session</type><listen>unix:dir={0}</listen><auth>EXTERNAL</auth>
<servicedir>{0}/services</servicedir>
<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy></busconfig>'''


def program(name):
    for folder in ('/usr/libexec', '/usr/lib/at-spi2-core', '/usr/lib'):
        if (Path(folder)/name).exists():
            return Path(folder)/name
    raise SystemExit('at-spi2-core is not installed')


class Desk:
    """The private directory and session bus, and an assistive program on them."""

    def __init__(self):
        self.folder = Path(tempfile.mkdtemp(prefix='tarot-a11y-'))
        folder = self.folder
        for name in ('services', 'run', 'home', 'pam', 'bin', 'data/applications'):
            (folder/name).mkdir(parents=True, mode=0o700)
        (folder/'services/org.a11y.Bus.service').write_text(f'[D-BUS Service]\nName=org.a11y.Bus\nExec={program("at-spi-bus-launcher")}\n')
        (folder/'bus.conf').write_text(BUS.format(folder))
        (folder/'pam/pam.c').write_text(PAM)
        subprocess.run(['gcc', '-shared', '-fPIC', '-o', folder/'pam/libpam.so.0', folder/'pam/pam.c'], check=True)
        for app in ('calculator', 'contacts'):
            shutil.copy(f'packaging/apps/org.tarot.{app.capitalize()}.desktop', folder/'data/applications')
            (folder/f'bin/tarot-{app}').write_text(f'#!/bin/sh\nexec {programs()}/tarot-apps {app} "$@"\n')
            (folder/f'bin/tarot-{app}').chmod(0o755)
        for name in ('DBUS_SESSION_BUS_ADDRESS', 'AT_SPI_BUS_ADDRESS', 'WAYLAND_DISPLAY'):
            os.environ.pop(name, None)
        # The launcher keeps its switch in GSettings; this one forgets.
        os.environ.update(HOME=str(folder/'home'), XDG_RUNTIME_DIR=str(folder/'run'), GSETTINGS_BACKEND='memory',
                          XDG_CONFIG_HOME=str(folder/'home/.config'), XDG_DATA_HOME=str(folder/'home/.local/share'),
                          XDG_CACHE_HOME=str(folder/'home/.cache'), PULSE_SERVER='unix:/nonexistent',
                          DBUS_SYSTEM_BUS_ADDRESS='unix:path=/nonexistent')
        self.started = []
        self.bus = subprocess.Popen(['dbus-daemon', f'--config-file={folder}/bus.conf', '--print-address=1', '--nofork'],
                                    stdout=subprocess.PIPE, stderr=(folder/'bus.log').open('w'), text=True)
        os.environ['DBUS_SESSION_BUS_ADDRESS'] = self.address = self.bus.stdout.readline().strip()
        import gi
        gi.require_version('Atspi', '2.0')
        from gi.repository import Atspi, Gio, GLib
        self.Atspi, self.Gio, self.GLib = Atspi, Gio, GLib
        flags = Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
        self.session = Gio.DBusConnection.new_for_address_sync(self.address, flags, None, None)
        self.session.set_exit_on_close(False)
        self.answers, self.spoken = [], []
        self.session.signal_subscribe(None, 'org.freedesktop.Notifications', 'ActionInvoked', None, None,
                                      Gio.DBusSignalFlags.NONE, lambda *a: self.answers.append(a[5].unpack()))

    def call(self, name, path, interface, method, arguments=None, start=True):
        flags = self.Gio.DBusCallFlags.NONE if start else self.Gio.DBusCallFlags.NO_AUTO_START
        reply = self.session.call_sync(name, path, interface, method, arguments, None, flags, 5000, None)
        return reply.unpack()

    def owned(self, name):
        return self.call('org.freedesktop.DBus', '/', 'org.freedesktop.DBus', 'NameHasOwner',
                         self.GLib.Variant('(s)', (name,)))[0]

    def accessibility(self):
        """Started here and not by the session bus, which SELinux may keep from it."""
        self.started.append(subprocess.Popen([program('at-spi-bus-launcher')]))
        await_value(lambda: self.owned('org.a11y.Bus'), bool, seconds=30)
        address = self.call('org.a11y.Bus', '/org/a11y/bus', 'org.a11y.Bus', 'GetAddress')[0]
        self.started.append(subprocess.Popen([program('at-spi2-registryd')],
                                             env=dict(os.environ, AT_SPI_BUS_ADDRESS=address)))
        # This bus cannot start it by itself, and a program that asks too early gives up.
        bus = self.Gio.DBusConnection.new_for_address_sync(
            address, self.Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
            | self.Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
        name = self.GLib.Variant('(s)', ('org.a11y.atspi.Registry',))
        await_value(lambda: bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
                                          'NameHasOwner', name, None, 0, 5000, None).unpack()[0], bool, seconds=30)
        bus.close_sync(None)

    def switch(self, on):
        """What Orca does as it starts and ends."""
        value = self.GLib.Variant('(ssv)', ('org.a11y.Status', 'IsEnabled', self.GLib.Variant('b', on)))
        self.call('org.a11y.Bus', '/org/a11y/bus', 'org.freedesktop.DBus.Properties', 'Set', value)

    def listen(self):
        assert self.Atspi.init() == 0
        self.Atspi.set_timeout(10000, 20000)

        def heard(event):
            self.spoken.append(str(event.any_data))
        self.listener = self.Atspi.EventListener.new(heard)
        self.listener.register('object:announcement')

    def notify(self, summary, body, *actions):
        value = self.GLib.Variant('(susssasa{sv}i)', ('Mail', 0, '', summary, body, list(actions), {}, 0))
        return self.call('org.freedesktop.Notifications', '/org/freedesktop/Notifications',
                         'org.freedesktop.Notifications', 'Notify', value)[0]

    def pump(self, seconds=.05):
        end = time.monotonic()+seconds
        while time.monotonic() < end:
            while self.GLib.MainContext.default().iteration(False):
                pass
            time.sleep(.01)

    def close(self):
        for process in (*reversed(self.started), self.bus):
            process.terminate()
            process.wait()
        shutil.rmtree(self.folder, ignore_errors=True)


class Item:
    """One thing a screen reader finds, as it was when it was read."""

    def __init__(self, desk, thing, depth):
        self.thing, self.depth = thing, depth
        self.role, self.name = thing.get_role_name(), thing.get_name() or ''
        self.description = thing.get_description() or ''
        self.states = {state.value_nick for state in thing.get_state_set().get_states()}
        self.actions = thing.get_n_actions() if 'Action' in thing.get_interfaces() else 0
        self.text = self.value = None
        if 'Text' in thing.get_interfaces():
            self.text = desk.Atspi.Text.get_text(thing, 0, -1)
        if 'Value' in thing.get_interfaces():
            self.value = thing.get_current_value()

    def __repr__(self):
        extra = ' '.join(filter(None, (f'({self.description})' if self.description else '',
                                       f'"{self.text}"' if self.text else '', 'press' if self.actions else '',
                                       'on' if self.states & {'checked', 'pressed'} else '')))
        return f'{"  "*self.depth}{self.role}: {self.name} {extra}'.rstrip()


class Reader:
    def __init__(self, desk, record):
        self.desk, self.record = desk, record

    def applications(self):
        desktop = self.desk.Atspi.get_desktop(0)
        desktop.clear_cache()
        return [app for app in (desktop.get_child_at_index(n) for n in range(desktop.get_child_count())) if app]

    def everything(self):
        """All windows by name, each with what is in it."""
        self.desk.pump(.02)
        windows = {}

        def walk(thing, depth, found):
            found.append(Item(self.desk, thing, depth))
            for index in range(thing.get_child_count()):
                child = thing.get_child_at_index(index)
                if child:
                    walk(child, depth+1, found)
        for app in self.applications():
            try:
                app.clear_cache()
                for index in range(app.get_child_count()):
                    window = app.get_child_at_index(index)
                    if window:
                        found = []
                        walk(window, 0, found)
                        windows[window.get_name()] = found
            except self.desk.GLib.Error:
                pass  # It went away while it was read.
        return windows

    def window(self, name):
        return self.everything().get(name, [])

    def wait(self, window, name, seconds=60):
        """The control with this name, or for which this holds."""
        test = name if callable(name) else lambda item: item.name == name
        deadline, found = time.monotonic()+seconds, []
        while time.monotonic() < deadline:
            found = self.window(window)
            for item in found:
                if test(item):
                    return item
        raise AssertionError(f'{window} has no {name}:\n' + '\n'.join(map(repr, found)))

    def press(self, window, name, seconds=60):
        item = self.wait(window, lambda i: i.name == name and i.actions and 'sensitive' in i.states, seconds)
        assert self.desk.Atspi.Action.do_action(item.thing, 0)
        self.desk.pump(.25)
        return item

    def keep(self, label):
        """For the record, and to check that no control is nameless."""
        windows = self.everything()
        with (self.record/'trees.txt').open('a') as file:
            for name, found in windows.items():
                file.write(f'==== {label}: {name}\n' + '\n'.join(map(repr, found)) + '\n')
        for name, found in windows.items():
            for item in found:
                assert item.name or not item.actions, (label, name, item, [repr(i) for i in found])
        return windows


def threads(pid):
    found = {}
    for task in Path(f'/proc/{pid}/task').iterdir():
        # An idle worker may end between the list and the look.
        with contextlib.suppress(FileNotFoundError, ProcessLookupError):
            found[task.name] = (task/'comm').read_text().strip()
    return found


def stirred(pid, seconds=4):
    """The threads that woke in that time, but for the main one and its renderer, which may
    draw a new minute."""
    def counts():
        found = {}
        for task in Path(f'/proc/{pid}/task').iterdir():
            with contextlib.suppress(FileNotFoundError, ProcessLookupError):
                switches = (task/'status').read_text().split('voluntary_ctxt_switches:')[1].split()[0]
                found[task.name] = ((task/'comm').read_text().strip(), int(switches))
        return found
    before = counts()
    time.sleep(seconds)
    return [name for thread, (name, count) in counts().items()
            if thread != str(pid) and not name.startswith('llvmpipe') and before.get(thread) != (name, count)]


def asleep(name, pid, tries=5):
    """Work just begun may still be ending, such as reading icons; a thread that wakes by the
    clock wakes every time."""
    seen = []
    for _ in range(tries):
        seen.append(stirred(pid))
        if not seen[-1]:
            return
    raise AssertionError(f'{name} does not settle: {seen}')


def private(windows, words):
    said = json.dumps([[item.name, item.description, item.text] for found in windows.values() for item in found])
    return [word for word in words if word in said]


class Patient(Session):
    """The first frame in software can take longer than the control socket waits."""

    def request(self, command, **fields):
        for attempt in range(10):
            try:
                return super().request(command, **fields)
            except (AssertionError, TimeoutError) as error:
                if command != 'status' or 'timed out' not in str(error) or attempt == 9:
                    raise

    def until(self, condition, seconds=60):
        return super().until(condition, seconds)


def closed(windows):
    """Beside the lock screen, a window is not there or says only that it is locked."""
    for name, found in windows.items():
        assert name == 'Lock screen' or [item.name for item in found] == [name, 'Locked'], (name, found)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    out = parser.parse_args().output.resolve()
    out.mkdir(parents=True)
    desk = Desk()
    passed = []

    def done(what):
        passed.append(what)
        print('PASS:', what, flush=True)
    os.environ.update(LD_LIBRARY_PATH=str(desk.folder/'pam'), XDG_DATA_DIRS=str(desk.folder/'data'),
                      PATH=f'{desk.folder}/bin:' + os.environ['PATH'])
    session = Patient(out/'session.log', DEVICES['unihertz-jellystar'], '--lock-client', programs()/'tarot-lock',
                      '--input-method', programs()/'tarot-keyboard', '--publish-session-environment', '--notifications',
                      seconds=1500)
    for name in ('LD_LIBRARY_PATH', 'XDG_DATA_DIRS'):
        os.environ.pop(name)
    try:
        with session:
            run(desk, session, out, done)
    finally:
        desk.close()
    (out/'result.json').write_text(json.dumps(dict(passed=True, checks=passed), indent=2)+'\n')


def run(desk, session, out, done):
    def locked(status):
        return status['lock']['phase'] == 'Locked' and status['lock']['last_presented_surface'] is True
    status = session.until(locked)
    pids = dict(shell=status['pid'], lock=status['lock']['locker']['pid'])

    # Nobody is listening.
    time.sleep(2)
    log = (desk.folder/'bus.log').read_text()
    assert not desk.owned('org.a11y.Bus') and 'org.a11y.Bus' not in log, log
    for name, pid in pids.items():
        names = list(threads(pid).values())
        assert names.count('tarot-access') == 1, (name, names)
        (out/f'threads-{name}.txt').write_text('\n'.join(names))
    for name, pid in pids.items():
        asleep(name, pid)
    done('asleep, and no accessibility bus started, until an assistive program runs')

    desk.accessibility()
    desk.switch(True)
    desk.listen()
    reader = Reader(desk, out)

    def unlock():
        reader.press('Lock screen', 'Unlock')
        reader.wait('Lock screen', lambda i: i.role == 'password text' and i.name == 'Device password')
        for word, answer in ((WRONG, 'Password not accepted. Try again.'), (PASSWORD, None)):
            for count, letter in enumerate(word, 1):
                reader.press('Lock screen', letter)
                reader.wait('Lock screen', lambda i: i.role == 'password text' and i.description.startswith(f'{count} '))
            windows = reader.keep('typed')
            assert not private(windows, [word]), windows
            assert not any(word in said for said in desk.spoken), desk.spoken
            reader.press('Lock screen', 'Unlock')
            if answer:
                # While it is checked, and for a moment after, the keys are off.
                reader.wait('Lock screen', answer)
                reader.wait('Lock screen', lambda i: i.role == 'password text' and i.description == 'Empty')
                assert session.request('status')['lock']['phase'] == 'Locked'
                reader.wait('Lock screen', lambda i: i.name == 'q' and 'sensitive' in i.states)
        session.until(lambda s: s['lock']['phase'] == 'Unlocked')

    reader.wait('Lock screen', 'Unlock')
    windows = reader.keep('locked')
    closed(windows)
    unlock()
    done('unlocked by the lock screen\'s own controls; the password is in no description')

    # An app from the Launcher, and its controls.
    reader.press('Tarot', 'Quick Launch: Apps')
    session.until(lambda s: s['view'] == 'Launcher')
    reader.keep('launcher')
    reader.press('Tarot', 'Open Calculator')
    session.until(lambda s: len(s['cards']) == 1)
    done('an application from the Launcher')
    for key in ('7', '×', '6', '='):
        reader.press('Calculator', key)
    reader.wait('Calculator', '42')
    reader.keep('calculator')
    old_key = reader.wait('Calculator', '7').thing
    done('a sum in the calculator')

    # The other app, its text field and the keyboard.
    reader.press('Tarot', 'Show cards')
    session.until(lambda s: s['view'] == 'Overview')
    reader.press('Tarot', 'Quick Launch: Apps')
    reader.press('Tarot', 'Open Contacts')
    status = session.until(lambda s: len(s['cards']) == 2)
    field = reader.wait('Contacts', 'Search contacts')
    assert desk.Atspi.Component.grab_focus(field.thing)
    session.until(lambda s: s['keyboard_visible'])
    for key in 'ann':
        reader.press('Keyboard', key)
    reader.wait('Contacts', lambda i: i.name == 'Search contacts' and i.text == 'ann')
    reader.keep('keyboard')
    done('a word typed on Tarot\'s keyboard into an app')

    # Back to the first card.
    reader.press('Tarot', 'Show cards')
    session.until(lambda s: s['view'] == 'Overview')
    reader.keep('cards')
    first = next(card['id'] for card in status['cards'] if 'alculator' in card['title'])
    reader.press('Tarot', 'Open Calculator')
    session.until(lambda s: s['view'] == {'App': first})
    done('a card')

    # Described, but settled: only the clock may draw a frame.
    desk.pump(3)
    drawn = session.request('status')['render_metrics']['rendered_frames']
    asleep('shell', pids['shell'])
    more = session.request('status')['render_metrics']['rendered_frames']-drawn
    assert more <= 2, f'{more} frames while nothing happened'
    done('no frame is drawn and no thread wakes for the description alone')

    # The other apps, each as it opens.
    for app in APPS:
        with (out/f'{app}.log').open('w') as log:
            process = subprocess.Popen([programs()/'tarot-apps', app], stderr=log,
                                       env=dict(os.environ, WAYLAND_DISPLAY=status['wayland_display']))
            reader.wait(app.capitalize(), lambda i: i.role == 'label')
            desk.pump(1)
            reader.keep(app)
            process.terminate()
            process.wait()
    session.until(lambda s: len(s['cards']) == 2)
    session.request('activate', id=first)
    session.until(lambda s: s['view'] == {'App': first})
    done('the other apps open with a name for each of their controls')

    # The device menu and a setting.
    reader.press('Tarot', 'Device menu')
    session.until(lambda s: s['system_menu_open'])
    reader.press('Tarot', 'Sound')
    session.until(lambda s: s['system_page'] == 'Audio')
    reader.press('Tarot', 'Close menu')
    session.until(lambda s: not s['system_menu_open'])
    done('a row of the device menu')

    # A notification: heard, opened and answered.
    desk.spoken.clear()
    number = desk.notify('Lunch?', BODY, 'default', 'Open', 'reply', 'Reply')
    reader.wait('Tarot', 'Mail: Lunch?')
    desk.pump(.5)
    assert any('Mail: Lunch?' in said for said in desk.spoken), desk.spoken
    reader.press('Tarot', 'Notifications, 1 retained')
    reader.press('Tarot', 'Mail: Lunch?')
    reader.keep('notification')
    reader.press('Tarot', 'Reply')
    desk.pump(.5)
    assert desk.answers == [(number, 'reply')], desk.answers
    done('a notification is announced, and its action answers')
    reader.press('Tarot', 'Settings')
    reader.press('Tarot', 'Do not disturb')
    session.until(lambda s: s['notifications']['dnd'])
    reader.wait('Tarot', lambda i: i.name == 'Do not disturb' and 'checked' in i.states)
    reader.press('Tarot', 'Do not disturb')
    session.until(lambda s: not s['notifications']['dnd'])
    done('a setting on and off')

    # Locked again: nothing of the person's, from the first moment.
    kept = desk.notify('Dinner?', BODY, 'default', 'Open', 'reply', 'Reply')
    old = {name: reader.wait('Tarot', name).thing for name in ('Device menu', 'Show cards')}
    words = ['Lunch', 'Dinner', BODY, '42', '7 × 6', 'Open ', 'ann', 'Search contacts', 'Quick Launch', 'Midnight']
    desk.pump(.3)
    desk.spoken.clear()
    session.request('lock')
    for _ in range(12):
        windows = reader.everything()
        if session.request('status')['lock']['phase'] != 'Unlocked':
            again = reader.everything()
            assert not private(again, words), (private(again, words), again)
    session.until(locked)
    windows = reader.keep('locked again')
    closed(windows)
    assert {'Tarot', 'Calculator', 'Contacts'} <= set(windows), windows
    desk.notify('Midnight', BODY, 'default', 'Open')
    desk.pump(1)
    assert not private(reader.everything(), words)
    assert not [said for said in desk.spoken if any(word in said for word in words)], desk.spoken
    # Objects a program kept from before the lock.
    for thing in (old_key, *old.values()):
        try:
            desk.Atspi.Action.do_action(thing, 0)
        except desk.GLib.Error:
            pass
    desk.pump(.5)
    status = session.request('status')
    assert status['lock']['phase'] == 'Locked' and 'view' not in status, status
    unlock()
    status = session.request('status')
    assert not status['system_menu_open'] and status['view'] == {'App': first}, status
    reader.wait('Calculator', '42')
    assert not any(number == kept for number, _ in desk.answers), desk.answers
    reader.keep('unlocked again')
    done('a locked session shows, says and does nothing of the person\'s')

    # The assistive program ends.
    desk.switch(False)
    deadline = time.monotonic()+30
    while reader.everything() and time.monotonic() < deadline:
        pass
    assert not reader.everything()
    done('everything is taken away when the assistive program ends')
    asleep('shell', pids['shell'])

    # And comes back; then the accessibility bus dies, and at last the session bus.
    desk.switch(True)
    reader.press('Tarot', 'Device menu')
    session.until(lambda s: s['system_menu_open'])
    done('and is back with the next one')
    for process in reversed(desk.started):
        process.terminate()
    time.sleep(1)
    assert not desk.owned('org.a11y.Bus')
    session.request('system_menu', open=False)
    session.until(lambda s: not s['system_menu_open'])
    desk.bus.terminate()
    time.sleep(1)
    session.request('overview')
    session.until(lambda s: s['view'] == 'Overview')
    assert 'tarot-access' not in threads(pids['shell']).values()
    log = (out/'session.log').read_text()
    assert 'panicked' not in log, log
    done('the shell goes on without its buses')


if __name__ == '__main__':
    main()
