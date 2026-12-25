#!/usr/bin/env python3
"""A real Qt application's menu bar in Tarot's application menu: KDE's appmenu protocol and
com.canonical.dbusmenu. Run through tests/with_xvfb.py."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time

from notification_replay import await_value
from shell_session import ROOT, ShellSession

RELAY = '''
import os, socket, sys, threading
listener = socket.socket(socket.AF_UNIX); listener.bind(sys.argv[1]); listener.listen()
def pump(a, b):
    while data := a.recv(65536): b.sendall(data)
    b.shutdown(socket.SHUT_WR)
while True:
    client, _ = listener.accept()
    bus = socket.socket(socket.AF_UNIX); bus.connect(sys.argv[2])
    for pair in ((client, bus), (bus, client)): threading.Thread(target=pump, args=pair, daemon=True).start()
'''


class QtApplication:
    def __init__(self, shell, name, **environment):
        self.report = shell.folder/f'{name}.jsonl'
        env = dict(shell.session.env, WAYLAND_DISPLAY=shell.status()['wayland_display'], QT_QPA_PLATFORM='wayland',
                   XDG_SESSION_TYPE='wayland', XDG_CURRENT_DESKTOP='Tarot', **environment)
        env.pop('DISPLAY', None)
        self.log = (shell.folder/f'{name}.log').open('w')
        self.process = subprocess.Popen([sys.executable, ROOT/'tests/qt_menu_fixture.py', self.report], env=env,
                                        stdin=subprocess.PIPE, text=True, stdout=self.log, stderr=subprocess.STDOUT)

    def events(self, kind=None):
        rows = [json.loads(line) for line in self.report.read_text().splitlines()] if self.report.exists() else []
        return [row for row in rows if kind in (None, row['event'])]

    def tell(self, command):
        self.process.stdin.write(command+'\n')
        self.process.stdin.flush()

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            self.process.wait(timeout=5)
        self.log.close()


def rows(nodes):
    """The menu as nested (label, enabled, checked, children); a group is a list."""
    result = []
    for node in nodes:
        kind = node['kind']
        if kind == 'Action':
            result.append((node['label'], node['enabled'], node['checked']))
        elif 'Submenu' in kind:
            result.append((node['label'], node['enabled'], rows(kind['Submenu'])))
        else:
            result.append(rows(kind['Section']))
    return result


def available(state):
    return state['app_menu']['status'] == 'Available'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    daemon = subprocess.Popen(['dbus-daemon', f'--config-file={ROOT}/tests/native_menu_session.conf', '--nofork',
                               '--print-address=1'], stdout=subprocess.PIPE, text=True)
    relay = None
    try:
        address = daemon.stdout.readline().strip()
        shell = ShellSession(output, '--publish-session-environment', '--qt-menus', DBUS_SESSION_BUS_ADDRESS=address)
        with shell:
            app = QtApplication(shell, 'application')
            state = shell.until(lambda s: available(s) and 'letter.txt' in json.dumps(s['app_menu']), seconds=30)
            shown = app.events('shown')[0]
            assert shown['native'] and not shown['in_window'], ('The menu bar is still in the window', shown)
            assert rows(state['app_menu']['nodes']) == [
                ('File', True, [[('Open', True, False), ('Save', False, False)],
                                [('Recent', True, [('letter.txt', True, False)])],
                                [('Close document', True, False)]]),
                ('View', True, [('Grid', True, False), ('Small', True, True), ('Large', True, False)]),
                ('Help', True, [('About', True, False)]),
            ], rows(state['app_menu']['nodes'])

            def menu(*labels, capture=None):
                """Opens the application menu, and then these rows in turn, by where they are drawn."""
                shell.tap(40, 16)
                shell.until(lambda s: s['system_menu_open'] and not s['top_menu']['motion']['moving'])
                for at, label in enumerate(labels):
                    if capture:
                        shell.capture(f'{capture}-{at}')
                    choose(label)

            def choose(label):
                from dialog_button import locate
                image = shell.capture('look')
                found = locate(image, label.split()[0], vertical=(0, 1), scale=2)
                shell.tap(found['point'][0]/shell.scale, found['point'][1]/shell.scale)
                time.sleep(.4)

            menu('File', 'Open', capture='file')
            await_value(lambda: app.events('action'), lambda e: [x['name'] for x in e] == ['Open'])
            shell.until(lambda s: not s['system_menu_open'])
            menu('View', 'Grid', capture='view')
            await_value(lambda: app.events('action'), lambda e: len(e) == 2 and e[1] == dict(event='action', name='Grid', checked=True))
            shell.until(lambda s: available(s) and rows(s['app_menu']['nodes'])[1][2][0] == ('Grid', True, True))
            shell.until(lambda s: not s['system_menu_open'])
            menu('View')
            shell.capture('view-checked')
            shell.tap(40, 16)
            shell.until(lambda s: not s['system_menu_open'])
            app.tell('enable')
            app.tell('rename')
            shell.until(lambda s: available(s) and rows(s['app_menu']['nodes'])[0][2][0] == [('Open file', True, False), ('Save', True, False)])
            # A dialog that opens inside the choice does not count as a lost application.
            menu('Help', 'About')
            await_value(lambda: app.events('about closed'), bool, seconds=10)
            shell.until(available)
            # Too many rows are refused, and Tarot's own rows stay.
            app.tell('huge')
            shell.until(lambda s: s['app_menu']['status'] == 'Unavailable', seconds=20)
            shell.tap(40, 16)
            shell.until(lambda s: s['system_menu_open'])
            shell.capture('unavailable')
            shell.tap(40, 16)
            app.close()
            shell.until(lambda s: not s['cards'] and s['app_menu']['status'] == 'Absent')

            # The same application with its bus connection held by another process is not believed.
            bus = address.split('path=')[1].split(',')[0]
            other = output/'relay.sock'
            relay = subprocess.Popen([sys.executable, '-c', RELAY, str(other), bus])
            await_value(other.exists, bool)
            foreign = QtApplication(shell, 'foreign', DBUS_SESSION_BUS_ADDRESS=f'unix:path={other}')
            state = shell.until(lambda s: s['cards'] and s['app_menu']['status'] not in ('Absent', 'Loading'), seconds=30)
            assert state['app_menu']['status'] == 'Unavailable' and not state['app_menu']['nodes'], state['app_menu']
            foreign.close()
    finally:
        for process in (relay, daemon):
            if process:
                process.terminate()
                process.wait()
    (output/'look.png').unlink(missing_ok=True)
    print('PASS: a Qt menu bar in the application menu, live changes, and no menu from another process')


if __name__ == '__main__':
    main()
