#!/usr/bin/env python3
"""Real GTK 4 windows that cannot be as small as a card, in a nested Tarot.

    cargo build --bins --examples
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/minimum_size_replay.py --output DIR

Checked, for a wide and a tall minimum: the window gets the shape of the card at the larger
size, all of it is visible, touches arrive where they land, and a menu at the edge opens
within the card and can be used. A window of a fixed size keeps it, on a filled card.
"""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import time

from PIL import Image

from device_geometry_replay import DEVICES, Session
from notification_replay import await_value
from secluded import seclude

HERE = Path(__file__).parent
SCALE = 1.5
COLOURS = dict(topleft='#ff0000', topright='#00ff00', bottomleft='#0000ff', bottomright='#ffff00', item='#ff00ff')


def place(image, colour, tolerance=40):
    """The box around all pixels of about this colour, in the shell's units."""
    wanted = tuple(int(colour[i:i+2], 16) for i in (1, 3, 5))
    pixels = image.load()
    found = [(x, y) for y in range(image.height) for x in range(image.width)
             if all(abs(a-b) <= tolerance for a, b in zip(pixels[x, y], wanted))]
    assert len(found) > 50, f'{colour} is not to be seen'
    xs, ys = zip(*found)
    return min(xs)/SCALE, min(ys)/SCALE, (max(xs)+1)/SCALE, (max(ys)+1)/SCALE


def middle(box):
    return (box[0]+box[2])/2, (box[1]+box[3])/2


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    environment = seclude(output)
    device = DEVICES['unihertz-jellystar']
    results = {}
    with Session(output/'tarot.log', device, seconds=200) as tarot:
        area = tarot.request('status')['app_area']

        def capture(name):
            path = output/f'{name}.png'
            tarot.request('capture', path=str(path))
            tarot.until(lambda s: path.exists() and not s['capture_pending'])
            with Image.open(path) as image:
                return image.convert('RGB')

        def check(name, minimum, size, fixed=False):
            path = output/f'{name}.jsonl'
            path.write_text('')
            events = lambda kind: [e for e in map(json.loads, path.read_text().splitlines()) if e['event'] == kind]

            def wait(kind, count):
                try:
                    return await_value(lambda: events(kind), lambda es: len(es) >= count, seconds=8)[-1]
                except AssertionError:
                    raise AssertionError(f'no {kind}', path.read_text()) from None

            def tap(point):
                tarot.request('touch', phase='down', x=point[0], y=point[1])
                time.sleep(.08)
                tarot.request('touch', phase='up')

            log = (output/f'{name}.log').open('w')
            client = subprocess.Popen(
                [sys.executable, '-W', 'ignore', HERE/'minimum_size_client.py', '--report', path,
                 '--colours', json.dumps(COLOURS), '--width', str(minimum[0]), '--height', str(minimum[1]), *(['--fixed'] if fixed else [])],
                env=dict(environment, WAYLAND_DISPLAY=tarot.request('status')['wayland_display'],
                         GDK_BACKEND='wayland', GSK_RENDERER='cairo'), stdout=log, stderr=subprocess.STDOUT)
            try:
                tarot.until(lambda s: s['presentation']['windows'] and s['presentation']['windows'][-1]['rect'] == area
                            and isinstance(s['view'], dict), seconds=30)
                await_value(lambda: events('size'), lambda es: es and (es[-1]['width'], es[-1]['height']) == size, seconds=8)
                time.sleep(.4)
                image = capture(name)
                factor = min(area['width']/size[0], area['height']/size[1])
                left = area['x']+(area['width']-size[0]*factor)/2
                top = area['y']+(area['height']-size[1]*factor)/2
                corners = dict(topleft=(left, top), topright=(left+size[0]*factor, top),
                               bottomleft=(left, top+size[1]*factor),
                               bottomright=(left+size[0]*factor, top+size[1]*factor))
                for count, (corner, at) in enumerate(corners.items(), 1):
                    box = place(image, COLOURS[corner])
                    seen = (box[0 if 'left' in corner else 2], box[1 if 'top' in corner else 3])
                    assert abs(seen[0]-at[0]) < 2 and abs(seen[1]-at[1]) < 2, (corner, seen, at)
                    point = middle(box)
                    tap(point)
                    assert wait('clicked', count)['name'] == corner
                    pressed = events('pressed')[-1]
                    expected = (point[0]-left)/factor, (point[1]-top)/factor
                    assert abs(pressed['x']-expected[0]) < 2 and abs(pressed['y']-expected[1]) < 2, (pressed, expected)
                # What the window leaves free of its card is black, not the wallpaper.
                if left > area['x']+2:
                    assert image.getpixel((int((area['x']+left)/2*SCALE), int(300*SCALE))) == (0, 0, 0)
                if top > area['y']+2:
                    assert image.getpixel((int(160*SCALE), int((area['y']+top)/2*SCALE))) == (0, 0, 0)

                width = size[0]*factor
                tap((left+width-20*factor, top+size[1]*factor/2))
                wait('menu', 1)
                time.sleep(.6)
                box = place(capture(f'{name}-menu'), COLOURS['item'])
                assert box[0] >= area['x'] and box[2] <= area['x']+area['width'], box
                # Uncut: as wide as it asked to be.
                assert abs((box[2]-box[0])-60*factor) < 3, (box, factor)
                tap(middle(box))
                assert wait('clicked', 5)['name'] == 'item'
                results[name] = dict(size=size, factor=factor)
            finally:
                client.terminate()
                client.wait(timeout=5)
                log.close()
            tarot.until(lambda s: not s['cards'])

        try:
            check('small', (100, 100), (320, 502))
            check('wide', (480, 100), (480, 753))
            check('tall', (100, 753), (480, 753))
            check('fixed', (600, 300), (600, 300), fixed=True)
            check('fixed-small', (200, 250), (200, 250), fixed=True)
        finally:
            (output/'results.json').write_text(json.dumps(results, indent=2)+'\n')
    print('PASS:', ', '.join(results))


if __name__ == '__main__':
    main()
