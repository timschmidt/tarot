#!/usr/bin/env python3
"""How evenly the cards move under a finger on a phone.

Run as root on the phone while a `tarot-session --diagnostics` login is unlocked. Three
cards are open; a simulated finger drags them to and fro for a minute. The shell counts
its own frames: in time, or one, two or more frames late. The plan allows one in a hundred.
"""
import argparse
import json
from pathlib import Path
import time

from phone_gesture_replay import Touchscreen, request
from notification_replay import await_value


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--control', type=Path, default=Path('/run/user/1000/tarot-session/control.sock'))
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--app', default='foot.desktop')
    parser.add_argument('--cards', type=int, default=3)
    parser.add_argument('--seconds', type=float, default=60)
    parser.add_argument('--late-percent', type=float, default=1)
    args = parser.parse_args()
    args.output.mkdir(mode=0o700, parents=True)
    status = lambda: request(args.control, 'status')
    until = lambda condition: await_value(status, condition, seconds=20)
    first = status()
    assert first['lock']['phase'] == 'Unlocked' and not first['cards'], 'Unlock the phone and close its cards'
    geometry = first['lock']['output']
    panel, scale = (geometry['physical_width'], geometry['physical_height']), geometry['scale']
    width, height = (length/scale for length in panel)
    touch = Touchscreen(lambda: None, panel, scale)
    try:
        for count in range(1, args.cards+1):
            request(args.control, 'launch', id=args.app)
            until(lambda s: len(s['cards']) == count)
            time.sleep(1)
        request(args.control, 'overview')
        until(lambda s: s['view'] == 'Overview' and s['presentation']['overview'] == 1)
        time.sleep(1)
        before = status()['render_metrics']
        started, strokes, y = time.monotonic(), [], height*.45
        while time.monotonic()-started < args.seconds:
            # One stroke: to both sides and back at an even speed, so that every frame has
            # something new to show, then let go.
            touch.down(width*.5, y)
            begun = time.monotonic()
            while (at := (time.monotonic()-begun)/.7) < 1:
                touch.move(width*(.5+.33*(abs((4*at+3) % 4-2)-1)), y, delay=.008)
            touch.up()
            strokes.append((round(begun, 4), round(time.monotonic(), 4)))
            time.sleep(.25)
        after = status()['render_metrics']
        s = status()
        assert len(s['cards']) == args.cards and s['view'] == 'Overview', 'The strokes did something else'
    finally:
        for card in status()['cards']:
            request(args.control, 'close', id=card['id'])
        until(lambda s: not s['cards'])
        request(args.control, 'home')
        touch.close()
    paces = [new-old for new, old in zip(after['paces'], before['paces'])]
    frames = after['rendered_frames']-before['rendered_frames']
    result = dict(strokes=len(strokes), frames=frames, paces=paces,
                  late_percent=round(100*sum(paces[1:])/max(sum(paces), 1), 2),
                  draw_ms=round((after['cpu_total_us']-before['cpu_total_us'])/max(frames, 1)/1000, 2),
                  before=before, after=after, touched=strokes)
    (args.output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
    print(json.dumps({name: value for name, value in result.items() if name not in ('before', 'after', 'touched')}))
    assert result['late_percent'] <= args.late_percent, f"{result['late_percent']} % of the frames were late"
    print('PASS: the cards follow the finger')


if __name__ == '__main__':
    main()
