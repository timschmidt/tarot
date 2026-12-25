#!/usr/bin/env python3
"""The phone at an ear, in a nested Tarot against stand-ins for ModemManager, CallAudio
and SensorProxy on a private bus.

    cargo build --bins --example sensor-probe
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/proximity_replay.py --output DIR

Checked: the proximity sensor is claimed only while a call may come from the earpiece;
something near makes the screen black and deaf, and nothing that was touched meanwhile
happens afterwards; the speaker, the end of the call and a lost sensor each give the
screen back.
"""
import argparse
import json
from pathlib import Path
import time

from PIL import Image

from device_geometry_replay import DEVICES, Session, programs
from modem_fixture import ModemFixture
from notification_replay import Fixture, await_value
from x11_replay_input import X11Input

NUMBER = '+15550109999'


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    device = DEVICES['unihertz-jellystar']
    result = {}

    with ModemFixture() as modem:
        import os
        environment = dict(os.environ, **modem.environment)
        os.environ.update(modem.environment, HOME=str(output), XDG_CONFIG_HOME=str(output/'config'))
        sensor = Fixture(programs()/'examples/sensor-probe', output/'sensor', environment)

        def claims():
            events = [event['event'] for event in sensor.events()]
            return events.count('proximity-claimed'), events.count('proximity-released')

        def colours(session, name):
            path = output/f'{name}.png'
            session.request('capture', path=str(path))
            session.until(lambda s: path.exists() and not s['capture_pending'])
            with Image.open(path) as image:
                return image.convert('RGB').getextrema()

        def tap_status_bar():
            mouse.move(device['width']-20, 12)
            time.sleep(.1)
            mouse.button(True)
            time.sleep(.1)
            mouse.button(False)
            time.sleep(.5)

        try:
            with Session(output/'session.log', device, '--system-services', '--platform-bus',
                         modem.address) as session:
                mouse = X11Input(session.process.pid)
                await_value(mouse.find, bool)
                mouse.focus()
                session.until(lambda s: s['sensors']['has_proximity'])
                sensor.call('set', near=True)
                modem.ring(NUMBER)
                time.sleep(1.5)
                state = session.request('status')
                assert claims() == (0, 0) and not state['ear']['covered'], 'A ringing phone is looked at'

                call = next(iter(modem.calls))
                modem.later(0, lambda: modem.set_state(call, 4))
                session.until(lambda s: s['ear']['covered'])
                assert claims() == (1, 0), claims()
                assert colours(session, 'covered') == ((0, 0), (0, 0), (0, 0))
                tap_status_bar()
                assert not session.request('status')['system_menu_open'], 'A cheek opened the menu'

                sensor.call('set', near=False)
                session.until(lambda s: not s['ear']['covered'])
                time.sleep(.3)
                assert max(high for _, high in colours(session, 'uncovered')) > 100
                assert not session.request('status')['system_menu_open'], 'The touch was kept for later'
                tap_status_bar()
                session.until(lambda s: s['system_menu_open'])
                tap_status_bar()

                sensor.call('set', near=True)
                session.until(lambda s: s['ear']['covered'])
                modem.speaker = True
                session.until(lambda s: not s['ear']['covered'])
                await_value(claims, lambda c: c == (1, 1))
                modem.speaker = False
                session.until(lambda s: s['ear']['covered'])
                sensor.call('release')
                session.until(lambda s: not s['ear']['covered'])
                sensor.call('acquire')
                session.until(lambda s: s['ear']['covered'])
                modem.later(0, lambda: modem.set_state(call, 7))
                session.until(lambda s: not s['ear']['covered'] and not s['ear']['call'])
                await_value(claims, lambda c: c[0] == 3)
                time.sleep(1)
                result['claims'] = claims()
                assert session.request('status')['sensors']['near'] is None
                mouse.close()
        finally:
            sensor.close()
    result['passed'] = True
    (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
    print('PASS: proximity', json.dumps(result))


if __name__ == '__main__':
    main()
