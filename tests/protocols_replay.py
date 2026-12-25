#!/usr/bin/env python3
"""Activation, windows shared between apps, the primary selection and title bars, with real
GTK 4 and Qt 6 clients in a nested Tarot with its own message bus.

    cargo build --bins --examples
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/protocols_replay.py --output DIR

Checked: an app comes forward with a token from a touch in the app in front, from a
notification and from the launcher; not without a touch, not twice, not when the user went
elsewhere, and not with a token used under the lock. A window of one app becomes a dialog of
another. Text selected in one app is pasted in another with a middle click. Qt draws a title
bar on a dialog and none on a plain window.
"""
import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import time

from device_geometry_replay import DEVICES, Session, programs
from notification_replay import await_value
from secluded import seclude
from x11_replay_input import X11Input

HERE = Path(__file__).parent


class Client:
    def __init__(self, tarot, output, environment, name, *arguments):
        self.name, self.report, self.orders = name, output/f'{name}.jsonl', output/f'{name}-orders.jsonl'
        self.report.write_text('')
        self.orders.write_text('')
        self.log = (output/f'{name}.log').open('w')
        env = dict(environment, WAYLAND_DISPLAY=tarot.request('status')['wayland_display'],
                   GDK_BACKEND='wayland', GSK_RENDERER='cairo')
        self.process = subprocess.Popen(
            [sys.executable, '-W', 'ignore', HERE/'protocols_client.py', '--name', name,
             '--report', self.report, '--orders', self.orders, *arguments],
            env=env, stdout=self.log, stderr=subprocess.STDOUT)
        self.wait('ready', 1, seconds=30)

    def events(self, kind):
        return [e for e in map(json.loads, self.report.read_text().splitlines()) if e['event'] == kind]

    def wait(self, kind, count, seconds=8):
        try:
            return await_value(lambda: self.events(kind), lambda es: len(es) >= count, seconds=seconds)[-1]
        except AssertionError:
            raise AssertionError(f'{self.name}: no {kind}', self.report.read_text()) from None

    def order(self, do, **fields):
        done = len(self.events('done'))
        with self.orders.open('a') as file:
            file.write(json.dumps(dict(do=do, **fields))+'\n')
        self.wait('done', done+1)

    def ask(self, do, answer, **fields):
        count = len(self.events(answer))
        self.order(do, **fields)
        return self.wait(answer, count+1)

    def close(self):
        if self.process.poll() is None:
            self.process.send_signal(signal.SIGTERM)
            self.process.wait(timeout=5)
        self.log.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    environment = seclude(output)
    results, clients = {}, []

    bus = subprocess.Popen(['dbus-daemon', f'--config-file={HERE/"native_menu_session.conf"}', '--nofork',
                            '--print-address'], stdout=subprocess.PIPE, text=True)
    environment['DBUS_SESSION_BUS_ADDRESS'] = os.environ['DBUS_SESSION_BUS_ADDRESS'] = bus.stdout.readline().strip()

    # The only application: it writes down the token it was started with.
    launched = output/'launched'
    script = output/'launched.sh'
    script.write_text(f'#!/bin/sh\necho "$XDG_ACTIVATION_TOKEN $DESKTOP_STARTUP_ID" > "{launched}"\n')
    script.chmod(0o755)
    entries = Path(os.environ['XDG_DATA_HOME'])/'applications'
    entries.mkdir()
    (entries/'zebra.desktop').write_text(f'[Desktop Entry]\nType=Application\nName=Zebra\nExec={script}\n')

    locker, orders = output/'locker.jsonl', output/'locker-orders.jsonl'
    orders.write_text('')
    arguments = ['--notifications', '--publish-session-environment', '--lock-client', programs()/'examples/lock-probe', '--lock-probe-unlocked-start']
    for part in ('--role', 'locker', '--report', locker, '--commands', orders):
        arguments.append(f'--lock-client-arg={part}')
    device = DEVICES['unihertz-jellystar']
    try:
        with Session(output/'tarot.log', device, *arguments, seconds=300) as tarot:
            x11 = X11Input(tarot.process.pid)
            await_value(x11.find, bool)

            def client(name, *extra):
                clients.append(Client(tarot, output, environment, name, *extra))
                return clients[-1]

            def card(one):
                """Its id, or none for a window that is no card."""
                found = [c['id'] for c in tarot.request('status')['cards'] if c['title'] == one.name]
                return found[0] if found else None

            def front(one, seconds=8):
                tarot.until(lambda s: s['view'] == {'App': card(one)}, seconds=seconds)

            def show(one):
                tarot.request('activate', id=card(one))
                front(one)
                tarot.until(lambda s: s['presentation']['windows'] and any(
                    w['id'] == card(one) and w['rect'] == s['app_area'] for w in s['presentation']['windows']))
                time.sleep(.2)

            def stays(view, seconds=.8):
                time.sleep(seconds)
                assert tarot.request('status')['view'] == view, tarot.request('status')['view']

            def tap():
                tarot.request('touch', phase='down', x=160, y=280)
                time.sleep(.05)
                tarot.request('touch', phase='up')

            def token_by_tap(one):
                count = len(one.events('token'))
                show(one)
                tap()
                return one.wait('token', count+1)['token']

            one = client('One')
            tarot.until(lambda s: len(s['cards']) == 1)
            two = client('Two')
            tarot.until(lambda s: len(s['cards']) == 2)
            two.order('on-tap', what='token')

            token = token_by_tap(two)
            one.order('present', token=token)
            front(one)
            results['a touch lets the app in front hand over'] = True

            show(two)
            one.order('present', token=token)
            stays({'App': card(two)})
            results['once'] = True

            # Two is in front but nobody touched it lately, or it is behind and asks for itself.
            show(two)
            time.sleep(5.2)
            one.order('present', token=two.ask('token', 'token')['token'])
            stays({'App': card(two)})
            two.order('present', token=one.ask('token', 'token')['token'])
            one.order('present', token='made-up')
            one.order('present', token='')
            stays({'App': card(two)})
            results['not without a touch'] = True

            token = token_by_tap(two)
            tarot.request('home')
            one.order('present', token=token)
            stays('Home')
            results['not when the user went elsewhere'] = True

            show(two)
            tarot.request('activate', id=card(two))
            notified = one.ask('notify', 'notified', summary='Come here')['id']
            item = tarot.until(lambda s: s['notifications']['items'])['notifications']['items'][0]
            assert item['id'] == notified
            tarot.request('notification_action', action={'Invoke': dict(id=notified, revision=item['revision'], key='default')})
            assert one.wait('invoked', 1)['token']
            front(one)
            results['a notification brings its app forward'] = True

            tarot.request('home')
            x11.move(160, 700)
            x11.focus()
            for key in 'zebra':
                x11.key(key)
                time.sleep(.05)
            tarot.until(lambda s: s['just_type']['query_chars'] == 5)
            time.sleep(.5)
            x11.key('Return')
            words = await_value(lambda: launched.exists() and launched.read_text().split(), bool)
            assert len(words) == 2 and words[0] == words[1], words
            assert not isinstance(tarot.request('status')['view'], dict)
            one.order('present', token=words[0])
            front(one)
            assert tarot.request('status')['launch_feedback'] is None
            results['the launcher lets a running app come forward'] = True

            handle = one.ask('export', 'exported')['handle']
            child = client('Child', '--parent', handle)
            assert child.wait('transient', 1)['accepted']
            windows = tarot.until(lambda s: len(s['native_windows']) == 3)['native_windows']
            assert [w['parent'] for w in windows].count(card(one)) == 1, windows
            assert card(child) is None and tarot.request('status')['view'] == {'App': card(one)}
            path = output/'foreign-dialog.png'
            tarot.request('capture', path=str(path))
            tarot.until(lambda s: path.exists() and not s['capture_pending'])
            clients.remove(child)
            child.close()
            tarot.until(lambda s: len(s['native_windows']) == 2)
            results["a window of one app is a dialog of another"] = True

            show(one)
            one.wait('active', 1)
            one.order('select', text='chosen words')
            show(two)
            x11.move(160*1.5, 280*1.5)
            x11.button(True, 2)
            x11.button(False, 2)
            assert two.wait('pasted', 1)['text'] == 'chosen words'
            results['primary selection'] = True

            frames = output/'frames.jsonl'
            frames.write_text('')
            with (output/'title-bar.log').open('w') as log:
                qt = subprocess.Popen([sys.executable, HERE/'title_bar_client.py', frames], env=dict(
                    environment, WAYLAND_DISPLAY=tarot.request('status')['wayland_display'],
                    QT_QPA_PLATFORM='wayland'), stdout=log, stderr=subprocess.STDOUT)
                try:
                    found = json.loads(await_value(frames.read_text, bool, seconds=20))
                    path = output/'qt-dialog.png'
                    tarot.request('capture', path=str(path))
                    tarot.until(lambda s: path.exists() and not s['capture_pending'])
                finally:
                    qt.terminate()
                    qt.wait(timeout=5)
            assert found['window'][0] == 0 and found['dialog'][1] > 0, found
            results['a title bar only on a dialog'] = True

            token = token_by_tap(two)
            with orders.open('a') as file:
                file.write('{"action": "lock"}\n')
            tarot.until(lambda s: s['lock']['phase'] == 'Locked')
            one.order('present', token=token)
            with orders.open('a') as file:
                file.write('{"action": "unlock"}\n')
            tarot.until(lambda s: s['lock']['phase'] == 'Unlocked')
            stays({'App': card(two)})
            results['not under the lock'] = True
            x11.close()
    finally:
        for one in clients:
            one.close()
        bus.terminate()
        bus.wait(timeout=5)
        (output/'results.json').write_text(json.dumps(results, indent=2)+'\n')
    print('PASS:', ', '.join(results))


if __name__ == '__main__':
    main()
