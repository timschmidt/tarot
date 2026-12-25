#!/usr/bin/env python3
"""Drag and drop between and within real GTK 4 windows in a nested Tarot, by touch and mouse.

    cargo build --bins --examples
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/drag_replay.py --output DIR

Checked: a drop within a window; an item carried to another card over the gesture strip and
the card view; the icon under the finger; and that nothing is dropped, and nothing stays
behind, when the drag ends by release over the card view, Escape, a second finger on the
strip, a cancelled touch, going home, the lock, or the death of either app.
"""
import argparse
import json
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


def settled(status):
    """The front card fills its place, or the card view stands still."""
    if isinstance(status['view'], dict):
        front = [w for w in status['presentation']['windows'] if w['id'] == status['view']['App']]
        return bool(front) and front[0]['rect'] == status['app_area']
    return status['presentation']['overview'] == 1.0


class App:
    environment = None

    def __init__(self, tarot, output, name, *arguments):
        self.tarot, self.name, self.path = tarot, name, output/f'{name}.jsonl'
        self.path.write_text('')
        status = tarot.request('status')
        before = {card['id'] for card in status['cards']}
        env = dict(self.environment, WAYLAND_DISPLAY=status['wayland_display'], GDK_BACKEND='wayland',
                   GSK_RENDERER='cairo')
        self.log = (output/f'{name}.log').open('w')
        self.process = subprocess.Popen([sys.executable, '-W', 'ignore', HERE/'drag_client.py', '--name', name,
                                         '--report', self.path, *arguments],
                                        env=env, stdout=self.log, stderr=subprocess.STDOUT)

        def opened(status):
            return [card['id'] for card in status['cards'] if card['id'] not in before]
        self.card = opened(tarot.until(opened, seconds=30))[0]
        self.wait('size')
        tarot.until(lambda s: s['view'] == {'App': self.card} and settled(s))

    def events(self, kind=None):
        found = [json.loads(line) for line in self.path.read_text().splitlines()]
        return [e for e in found if kind is None or e['event'] == kind]

    def wait(self, kind, seconds=8):
        try:
            return await_value(lambda: self.events(kind), bool, seconds=seconds)[-1]
        except AssertionError:
            raise AssertionError(f'{self.name}: no {kind}', self.events()) from None

    def forget(self):
        self.path.write_text('')

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            self.process.wait(timeout=5)
        self.log.close()


class Hand:
    """Moves as a person does: in small steps, spread over time."""
    at = (0, 0)

    def to(self, x, y, seconds=.25):
        steps = max(4, int(seconds/.016))
        x0, y0 = self.at
        for i in range(1, steps+1):
            self.step(x0+(x-x0)*i/steps, y0+(y-y0)*i/steps)
            time.sleep(.016)
        self.at = (x, y)


class Finger(Hand):
    def __init__(self, tarot):
        self.tarot = tarot

    def down(self, x, y, slot=0):
        self.tarot.request('touch', phase='down', x=x, y=y, slot=slot)
        if slot == 0:
            self.at = (x, y)

    def step(self, x, y):
        self.tarot.request('touch', phase='motion', x=x, y=y)

    def up(self, slot=0):
        self.tarot.request('touch', phase='up', slot=slot)

    def cancel(self):
        self.tarot.request('touch', phase='cancel')


class Mouse(Hand):
    def __init__(self, x11, scale):
        self.x11, self.scale = x11, scale

    def down(self, x, y):
        self.step(x, y)
        time.sleep(.05)
        self.x11.button(True)
        self.at = (x, y)

    def step(self, x, y):
        self.x11.move(x*self.scale, y*self.scale)

    def up(self):
        self.x11.button(False)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    App.environment = seclude(output)
    device = DEVICES['unihertz-jellystar']
    results, apps = {}, []
    locker, orders = output/'locker.jsonl', output/'locker-orders.jsonl'
    orders.write_text('')
    arguments = ['--lock-client', programs()/'examples/lock-probe', '--lock-probe-unlocked-start']
    for part in ('--role', 'locker', '--report', locker, '--commands', orders):
        arguments.append(f'--lock-client-arg={part}')
    with Session(output/'tarot.log', device, *arguments, seconds=400) as tarot:
        x11 = X11Input(tarot.process.pid)
        await_value(x11.find, bool)
        x11.focus()

        def capture(name):
            path = output/f'{name}.png'
            tarot.request('capture', path=str(path))
            tarot.until(lambda s: path.exists() and not s['capture_pending'])

        def app(name, *arguments):
            apps.append(App(tarot, output, name, *arguments))
            return apps[-1]

        def show(one):
            tarot.request('activate', id=one.card)
            tarot.until(lambda s: s['view'] == {'App': one.card} and settled(s))
            time.sleep(.2)
            for each in apps:
                each.forget()

        def tap_works(one):
            show(one)
            finger.down(160, bottom)
            time.sleep(.05)
            finger.up()
            one.wait('tap')

        def nothing_left(source, *others):
            """The source heard a cancellation and nobody got a drop."""
            source.wait('cancel')
            tarot.until(lambda s: s['drag'] is None)
            time.sleep(.2)
            for one in (source, *others):
                assert not one.events('drop'), (one.name, one.events())

        def carry(hand, one):
            """From the first card in the deck's last place to the first one."""
            hand.to(200, strip)
            tarot.until(lambda s: s['view'] == 'Overview' and settled(s), seconds=3)
            assert tarot.request('status')['drag'], 'The item is still held'
            hand.to(6, 260)
            tarot.until(lambda s: s['selected'] == one.card, seconds=3)

        def let_in(hand, one):
            hand.to(160, 300)
            tarot.until(lambda s: s['view'] == {'App': one.card} and settled(s), seconds=3)
            hand.to(160, bottom)
            one.wait('motion')

        try:
            green = app('Green')
            blue = app('Blue')
            finger, mouse = Finger(tarot), Mouse(x11, device['scale'])
            hands = (('touch', finger), ('mouse', mouse))
            area = tarot.request('status')['app_area']
            top, bottom = area['y']+area['height']*.25, area['y']+area['height']*.75
            strip = 569-10

            def begin(hand=finger):
                show(blue)
                hand.down(160, top)
                hand.to(160, bottom)
                blue.wait('enter')

            for kind, hand in hands:
                begin(hand)
                drag = tarot.until(lambda s: s['drag'] and s['drag']['over_app'])['drag']
                assert drag['touch'] == (kind == 'touch') and drag['icon'], drag
                capture(f'within-{kind}')
                hand.up()
                drop = blue.wait('drop')
                # The place is told where the finger is, in its own coordinates.
                assert drop['value'] == 'text from Blue' and abs(drop['x']-160) < 3, drop
                assert abs(drop['y']-area['height']*.25) < 3, drop
                assert blue.wait('end') == dict(event='end', delete=False)
                assert not blue.events('cancel') and tarot.request('status')['drag'] is None
                tap_works(blue)
                results[f'{kind} within a window'] = True

                begin(hand)
                # Crossing the strip without resting changes nothing.
                hand.to(200, strip, .1)
                hand.to(160, bottom, .1)
                assert tarot.request('status')['view'] == {'App': blue.card}
                carry(hand, green)
                capture(f'card-view-{kind}')
                let_in(hand, green)
                capture(f'other-card-{kind}')
                hand.up()
                assert green.wait('drop')['value'] == 'text from Blue'
                blue.wait('end')
                assert not blue.events('cancel') and not blue.events('drop')
                tap_works(green)
                results[f'{kind} to another card'] = True

            begin()
            finger.to(200, strip)
            tarot.until(lambda s: s['view'] == 'Overview' and settled(s), seconds=3)
            finger.to(160, 520, .1)
            finger.up()
            nothing_left(blue, green)
            assert tarot.request('status')['view'] == 'Overview'
            results['released over the card view'] = True

            begin()
            finger.cancel()
            nothing_left(blue)
            tap_works(blue)
            results['touch cancelled'] = True

            begin()
            finger.down(60, strip, slot=1)
            nothing_left(blue)
            finger.up()
            finger.up(slot=1)
            tap_works(blue)
            results['second finger on the strip'] = True

            begin()
            finger.down(60, 200, slot=1)
            finger.up(slot=1)
            assert tarot.request('status')['drag'], 'Another finger in the app does not end the drag'
            finger.up()
            assert blue.wait('drop')['value'] == 'text from Blue'
            results['second finger in the app'] = True

            for kind, hand in hands:
                begin(hand)
                x11.key('Escape')
                nothing_left(blue)
                hand.up()
                tap_works(blue)
                begin(hand)
                tarot.request('home')
                nothing_left(blue)
                hand.up()
                tap_works(blue)
                results[f'{kind}: Escape and home'] = True

            brief = app('Brief', '--die-on-drag')
            brief.forget()
            finger.down(160, top)
            finger.to(160, bottom)
            brief.wait('begin')
            brief.process.wait(timeout=5)
            tarot.until(lambda s: s['drag'] is None and len(s['cards']) == 2)
            finger.up()
            tap_works(blue)
            results['the source app died'] = True

            begin()
            carry(finger, green)
            let_in(finger, green)
            green.process.send_signal(signal.SIGKILL)
            green.process.wait()
            nothing_left(blue)
            finger.up()
            tap_works(blue)
            results['the target app died'] = True

            begin()
            tarot.request('lock')
            blue.wait('cancel')
            assert not blue.events('drop')
            assert tarot.request('status')['lock']['phase'] != 'Unlocked'
            results['lock'] = True
        finally:
            for one in apps:
                one.close()
            x11.close()
            (output/'results.json').write_text(json.dumps(results, indent=2)+'\n')
    print('PASS:', ', '.join(results))


if __name__ == '__main__':
    main()
