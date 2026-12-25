#!/usr/bin/env python3
"""A settled Tarot costs next to nothing, and what moves stops moving.

At rest, on the home screen, with an app open, and locked with the real lock screen:
every Tarot program must stay below 1 % of a core and wake up less than once a second,
and the shell must draw nothing but the clock. Then each movement of the shell is timed:
how many frames, how many of them late, how long one takes to draw.

    cargo build --workspace --bins --examples
    python3 tests/with_xvfb.py --log FILE -- python3 tests/performance_replay.py --output DIR

How late frames are says something about this computer as well, and with debug binaries
and drawing in software little about a phone. So it is reported, and only fails with
--late-percent. On a phone, as root, in an unlocked `tarot-session --diagnostics` login:

    python3 performance_replay.py --control SOCKET --late-percent 5 --output DIR
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time

from footprint import activity, processes
from notification_replay import await_value
from phone_gesture_replay import request

CPU_PERCENT = 1.0
# A program that only looks now and then stays far below this; a loop does not.
WAKEUPS_PER_SECOND = 1.0
MOVEMENTS = (('launcher', {}), ('home', {}), ('system_menu', dict(open=True)), ('system_menu', dict(open=False)),
             ('notifications', dict(open=True)), ('notifications', dict(open=False)), ('overview', {}), ('home', {}))


def rest(control, seconds, extra=()):
    """Everything Tarot runs, over a time in which nothing happens."""
    time.sleep(8)
    first = request(control, 'status')
    frames = first.get('render_metrics', {}).get('rendered_frames')
    result = activity(processes(first['pid'], extra), seconds)
    # Locked, the session tells nothing about what it draws.
    if frames is not None:
        result['frames'] = request(control, 'status')['render_metrics']['rendered_frames']-frames
    return result


def settle(control):
    """The metrics once two readings in a row are the same."""
    last = None
    for _ in range(60):
        metrics = request(control, 'status')['render_metrics']
        if last and metrics['rendered_frames'] == last['rendered_frames']:
            return metrics
        last = metrics
        time.sleep(.25)
    raise AssertionError('The shell never stops drawing')


def movement(control, command, fields):
    before = settle(control)
    request(control, command, **fields)
    time.sleep(.3)
    after = settle(control)
    frames = after['rendered_frames']-before['rendered_frames']
    paces = [new-old for new, old in zip(after['paces'], before['paces'])]
    return dict(movement=' '.join([command, *map(str, fields.values())]), frames=frames, paces=paces,
                draw_ms=round((after['cpu_total_us']-before['cpu_total_us'])/max(frames, 1)/1000, 2))


def nested(output, result, seconds):
    from device_geometry_replay import DEVICES, Session, programs
    from modem_fixture import ModemFixture
    import tarot_apps_home
    tarot_apps_home.prepare(output)
    device = DEVICES['unihertz-jellystar']
    with ModemFixture() as modem:
        os.environ.update(modem.environment)
        service = subprocess.Popen([programs()/'tarot-apps', 'service'], stderr=(output/'service.log').open('w'))
        try:
            with Session(output/'open.log', device, '--input-method', programs()/'tarot-keyboard',
                         seconds=seconds*3+300) as session:
                result['home'] = rest(session.control, seconds, [service.pid])
                music = next(app['id'] for app in session.request('applications')['applications']
                             if app['id'].startswith('org.tarot.Music'))
                session.request('launch', id=music)
                session.until(lambda s: s['cards'])
                result['app open'] = rest(session.control, seconds, [service.pid])
                result['movements'] = [movement(session.control, *each) for each in MOVEMENTS]
            with Session(output/'locked.log', device, '--input-method', programs()/'tarot-keyboard',
                         '--lock-client', programs()/'tarot-lock', seconds=seconds+120) as session:
                session.until(lambda s: s['lock']['phase'] == 'Locked' and s['lock']['last_presented_surface'])
                result['locked'] = rest(session.control, seconds, [service.pid])
        finally:
            service.terminate()
            service.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--seconds', type=int, help='How long to measure each state at rest: '
                        '120, or 60 on a phone, which would lock itself')
    parser.add_argument('--late-percent', type=float, help='Fail when more frames than this are late')
    parser.add_argument('--control', type=Path, help='A phone session that is already running')
    args = parser.parse_args()
    # The service looks at the modem once a minute. A window of one minute has that in it once or twice.
    args.seconds = args.seconds or (60 if args.control else 120)
    output = args.output.resolve()
    output.mkdir(mode=0o700, parents=True)
    result = {}
    try:
        if args.control:
            result['home'] = rest(args.control, args.seconds)
            result['movements'] = [movement(args.control, *each) for each in MOVEMENTS]
        else:
            nested(output, result, args.seconds)
    finally:
        (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
    print(json.dumps(result, indent=2))
    states = {name: state for name, state in result.items() if name != 'movements'}
    busy = [f'{state}: {name} {use["cpu_percent"]} %' for state, programs in states.items()
            for name, use in programs.items() if name != 'frames' and use['cpu_percent'] >= CPU_PERCENT]
    busy += [f'{state}: {name} wakes up {use["wakeups_per_second"]} times a second' for state, programs in states.items()
             for name, use in programs.items() if name != 'frames' and use['wakeups_per_second'] >= WAKEUPS_PER_SECOND]
    assert not busy, busy
    # The clock changes once a minute.
    allowed = args.seconds//60+2
    assert all(state.get('frames', 0) <= allowed for state in states.values()), 'The shell draws while nothing happens'
    counted = [sum(moved['paces'][at] for moved in result['movements']) for at in range(4)]
    late = 100*sum(counted[1:])/max(sum(counted), 1)
    print(f'{late:.1f} % of {sum(counted)} frames were late')
    assert args.late_percent is None or late <= args.late_percent
    print('PASS: at rest nothing is drawn, no program takes 1 % of a core and none keeps waking up')


if __name__ == '__main__':
    main()
