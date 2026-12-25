#!/usr/bin/env python3
"""No key of the on-screen keyboard is lost while Firefox enables its text field again.

    cargo build --bins && cargo build -p tarot-keyboard
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/firefox_keys_replay.py --output DIR

Firefox answers a touch in a field that already has the focus by enabling text input again,
some milliseconds later. The replay presses a key in just that time, again and again, with
other delays, and compares what arrived. It uses a new profile in DIR, no network and none
of the owner's settings.
"""
import argparse
import json
from pathlib import Path
import subprocess
import time

from device_geometry_replay import DEVICES, Session, programs
from phone_touch_keyboard import Keyboard
from secluded import seclude

PAGE = '''<!doctype html><meta charset=utf-8><title>-</title>
<style>body{margin:0;background:#ccc}input{display:block;box-sizing:border-box;width:100%;height:120px;font:30px sans-serif}</style>
<input id=a autocomplete=off autocapitalize=none><input id=b autocomplete=off autocapitalize=none>
<script>const show=()=>document.title='='+a.value+'|'+b.value+'=';a.oninput=b.oninput=show;show()</script>'''

PREFERENCES = {
    'network.proxy.type': 1, 'network.proxy.http': '127.0.0.1', 'network.proxy.http_port': 9,
    'network.proxy.ssl': '127.0.0.1', 'network.proxy.ssl_port': 9, 'network.dns.disabled': True,
    'app.update.enabled': False, 'browser.shell.checkDefaultBrowser': False,
    'browser.aboutwelcome.enabled': False, 'browser.startup.homepage_override.mstone': 'ignore',
    'datareporting.policy.dataSubmissionEnabled': False, 'toolkit.telemetry.enabled': False,
    'toolkit.telemetry.reportingpolicy.firstRun': False, 'termsofuse.bypassNotification': True,
    'browser.tabs.warnOnClose': False, 'browser.sessionstore.resume_from_crash': False,
    'signon.rememberSignons': False, 'layout.css.prefers-reduced-motion': True,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--firefox', default='firefox')
    parser.add_argument('--keyboard', type=Path, help='Another build of the keyboard, to compare')
    parser.add_argument('--rounds', type=int, default=40)
    parser.add_argument('--protocol', action='store_true', help="Keep Firefox's protocol trace")
    options = parser.parse_args()
    output = options.output.resolve()
    output.mkdir(parents=True)
    environment = seclude(output)
    profile, home, runtime = output/'profile', output/'home', output/'runtime'
    for folder in (profile, home):
        folder.mkdir()
    page = output/'page.html'
    page.write_text(PAGE)
    (profile/'user.js').write_text(''.join(
        f'user_pref({json.dumps(name)}, {json.dumps(value)});\n' for name, value in PREFERENCES.items()))
    results = dict(rounds=[], lost=0)
    with Session(output/'tarot.log', DEVICES['pinephone-pro'], '--input-method', options.keyboard or programs()/'tarot-keyboard',
                 '--input-method-arg=--metadata', seconds=300) as tarot:
        def touch(phase, x=0, y=0):
            tarot.request('touch', phase=phase, x=x, y=y)

        def tap(x, y, hold=.06):
            touch('down', x, y)
            time.sleep(hold)
            touch('up')

        def value():
            titles = [c['title'] for c in tarot.request('status')['cards']]
            found = [t for t in titles if t.startswith('=') and '|' in t]
            return found[0].split('=')[1].split('|') if found else None

        environment.update(HOME=str(home), WAYLAND_DISPLAY=tarot.request('status')['wayland_display'],
                           MOZ_ENABLE_WAYLAND='1', GDK_BACKEND='wayland', MOZ_CRASHREPORTER_DISABLE='1',
                           LIBGL_ALWAYS_SOFTWARE='1')
        if options.protocol:
            environment['WAYLAND_DEBUG'] = 'client'
        for name in ('XDG_CONFIG_HOME', 'XDG_CACHE_HOME', 'XDG_DATA_HOME', 'XDG_STATE_HOME'):
            environment.pop(name, None)
        with (output/'firefox.log').open('w') as log:
            firefox = subprocess.Popen([options.firefox, '--no-remote', '--profile', profile, '--kiosk', page.as_uri()],
                                       env=environment, stdout=log, stderr=subprocess.STDOUT)
            try:
                tarot.until(lambda _: value() is not None, seconds=60)
                time.sleep(2)
                tap(180, 80)
                tarot.until(lambda s: s['keyboard_visible'], seconds=10)
                time.sleep(1)
                tarot.request('capture', path=str(output/'typing.png'))
                expected = ''
                keys = Keyboard(tap)
                for number in range(options.rounds):
                    letter = 'abcdefghijklmnopqrstuvwxyz'[number % 26]
                    delay = (number % 10)*.005
                    time.sleep(.6)  # Touches in quick succession count as a double tap.
                    tap(180, 80)
                    time.sleep(delay)
                    keys.type_ascii(letter)
                    expected += letter
                    deadline = time.monotonic()+3
                    while time.monotonic() < deadline and value()[0] != expected:
                        time.sleep(.05)
                    found = value()[0]
                    lost = found != expected
                    results['rounds'].append(dict(delay=round(delay, 3), lost=lost))
                    results['lost'] += lost
                    expected = found
            finally:
                firefox.terminate()
                try:
                    firefox.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    firefox.kill()
                    firefox.wait()
                (output/'results.json').write_text(json.dumps(results, indent=1)+'\n')
    assert not results['lost'], f"{results['lost']} of {options.rounds} keys lost"
    print('PASS:', options.rounds, 'keys, none lost')


if __name__ == '__main__':
    main()
