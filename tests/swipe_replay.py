#!/usr/bin/env python3
"""Gesture typing end to end: a finger path on Tarot's keyboard becomes words in
a real text-input client, at each supported phone's panel size and scale.

Run it through tests/with_xvfb.py with the debug binaries and examples built.
"""
import argparse
import json
from pathlib import Path
import subprocess
import time

from device_geometry_replay import DEVICES, Session
from notification_replay import await_value
from x11_replay_input import X11Input

ROWS = ('qwertyuiop', 'asdfghjkl', 'zxcvbnm')


class Keys:
    """Key centres of the letters page inside Tarot's reported keyboard rectangle."""

    def __init__(self, rect):
        self.left, self.top, self.width = rect['x']+5, rect['y']+5, rect['width']-10
        self.row = (rect['height']-10-34-12)/4

    def letter(self, letter):
        row = next(index for index, letters in enumerate(ROWS) if letter in letters)
        count, column = len(ROWS[row]), ROWS[row].index(letter)
        side = self.width*.125+4 if row == 2 else 0
        key = (self.width-2*side-4*(count-1))/count
        return self.left+side+key/2+column*(key+4), self.top+34+self.row/2+row*(self.row+4)

    def backspace(self):
        return self.left+self.width*.9375, self.letter('m')[1]

    def offer(self, index, count):
        return self.left+self.width*(index+.5)/count, self.top+15


def run(root, folder, device):
    scale = device['scale']
    report, commands = folder/'probe.jsonl', folder/'commands.jsonl'
    commands.write_text('')
    result = {}
    with Session(root, folder/'compositor.log', device, '--input-method', root/'target/debug/tarot-keyboard') as session:
        display = session.until(lambda s: s['wayland_display'])['wayland_display']
        env = dict(session.env, WAYLAND_DISPLAY=display)
        with (folder/'probe.log').open('w') as log:
            probe = subprocess.Popen([str(root/'target/debug/examples/text-probe'), '--role', 'app', '--report', str(report),
                                      '--commands', str(commands), '--exit-after-seconds', '90'], env=env,
                                     stdout=log, stderr=subprocess.STDOUT)
        mouse = X11Input(session.process.pid)

        def text():
            values = [event.get('text') for event in map(json.loads, report.read_text().splitlines())
                      if event.get('text') is not None]
            return values[-1] if values else None

        def move(point):
            mouse.move(point[0]*scale, point[1]*scale)
            time.sleep(.012)

        def swipe(word, trail=None):
            route = [keys.letter(letter) for letter in word]
            move(route[0])
            mouse.button(True)
            for start, end in zip(route, route[1:]):
                for step in range(1, 9):
                    move(tuple(a+(b-a)*step/8 for a, b in zip(start, end)))
            if trail:
                capture(trail)
            mouse.button(False)
            time.sleep(.5)

        def tap(point):
            move(point)
            mouse.button(True)
            time.sleep(.06)
            mouse.button(False)
            time.sleep(.4)

        def capture(name):
            time.sleep(.3)
            session.request('capture', path=str(folder/f'{name}.png'))
            session.until(lambda s: (folder/f'{name}.png').exists() and not s['capture_pending'])

        def expect(label, wanted):
            result[label] = await_value(text, lambda value: value is not None and value.endswith(wanted), seconds=6)
        try:
            await_value(mouse.find, bool)
            shown = session.until(lambda s: s['keyboard_visible'], seconds=20)
            time.sleep(1)
            mouse.focus()
            keys = Keys(shown['keyboard_rect'])
            start = text() or ''
            swipe('hello', trail='trail')
            expect('first word', start+'hello')
            swipe('world')
            expect('spaced word', start+'hello world')
            capture('suggestions')
            tap(keys.backspace())
            expect('word taken back', start+'hello ')
            swipe('phone')
            expect('another try', start+'hello phone')
            tap(keys.letter('a'))
            expect('next typed letter is spaced', start+'hello phone a')
        finally:
            mouse.close()
            probe.terminate()
            probe.wait(timeout=5)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True)
    results = {}
    for name, device in sorted(DEVICES.items()):
        (out/name).mkdir()
        results[name] = run(Path.cwd(), out/name, device)
        print(f'PASS: {name}: {results[name]}')
    (out/'result.json').write_text(json.dumps(dict(passed=True, results=results), indent=2)+'\n')


if __name__ == '__main__':
    main()
