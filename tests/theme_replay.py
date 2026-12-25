#!/usr/bin/env python3
"""Themes and text size, live in the shell, the keyboard, an app and the locker.

    cargo build --workspace --bins
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/theme_replay.py --output DIR

Checked: every theme changes the open app and the keyboard without a restart; a touch on
the settings page does the same; the choice is saved as other programs read it and is
there after a restart; the locker starts in the theme, or in Nocturne when nobody knows
it; nothing goes on waking up afterwards. Pictures are left in DIR.
"""
import argparse
from collections import Counter
from pathlib import Path
import time
import tomllib

from PIL import Image

from apps_session import AppSession
from device_geometry_replay import DEVICES, Session, programs
from notification_replay import await_value

# An app's page and a key, as crates/tarot-ui/src/theme/roles.rs has them.
NOCTURNE = ((229, 232, 223), (224, 228, 217))
GOLD = ((243, 236, 221), (232, 220, 195))
COLOURS = dict(nocturne=NOCTURNE, heritage=NOCTURNE, vellum=NOCTURNE, gold=GOLD)


def share(path, colour):
    """How much of a picture has a colour, in hundredths."""
    with Image.open(path) as image:
        pixels = Counter(image.convert('RGB').getdata())
    near = sum(count for pixel, count in pixels.items() if all(abs(a-b) <= 2 for a, b in zip(pixel, colour)))
    return 100*near/sum(pixels.values())


def beside_card(path):
    """The mean colour of the wallpaper to the left of the card."""
    with Image.open(path) as image:
        width, height = image.size
        strip = image.convert('RGB').crop((0, height*2//5, width//24, height*3//5))
        return strip.resize((1, 1), Image.Resampling.BOX).getpixel((0, 0))


def mean(path):
    """The mean colour of a whole picture; None while it is still being written."""
    try:
        with Image.open(path) as image:
            return image.convert('RGB').resize((1, 1), Image.Resampling.BOX).getpixel((0, 0))
    except (OSError, SyntaxError):
        return None


def children(pid):
    return [int(child) for child in Path(f'/proc/{pid}/task/{pid}/children').read_text().split()]


def wakeups(pid):
    lines = Path(f'/proc/{pid}/status').read_text().splitlines()
    return sum(int(line.split()[1]) for line in lines if 'ctxt_switches' in line)


def in_look(path, theme):
    page, key = COLOURS[theme]
    found = share(path, page), share(path, key)
    assert found[0] > 4 and found[1] > 8, (path, theme, found)


def choose(app, theme, text):
    app.session.request('appearance', settings=dict(theme=theme, text_scale=text))


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    with AppSession(output, 'contacts') as app:
        settings = Path(app.session.runtime.name)/'settings.toml'
        # After a change everybody is still again. Not with the field below open: its
        # cursor blinks.
        choose(app, 'gold', 1.15)
        time.sleep(3)
        before = {pid: wakeups(pid) for pid in children(app.session.process.pid)}
        time.sleep(4)
        woken = {pid: wakeups(pid)-count for pid, count in before.items()}
        assert len(woken) >= 2 and all(count <= 4 for count in woken.values()), woken

        app.tap('Search contacts')
        time.sleep(1.5)
        pictures = {}
        for theme in ('nocturne', 'heritage', 'vellum', 'gold'):
            choose(app, theme, 1.3 if theme == 'gold' else 1)
            time.sleep(.8)
            pictures[theme] = app.capture(f'app-{theme}')
            in_look(pictures[theme], theme)
        saved = await_value(lambda: tomllib.loads(settings.read_text()), lambda s: s['appearance']['theme'] == 'gold')
        assert saved['appearance'] == dict(theme='gold', text_scale=1.3), saved
        assert app.session.request('status')['appearance'] == saved['appearance']

        # The card view's wallpaper follows too, whether it is showing or behind an app.
        app.session.request('overview')
        app.session.until(lambda s: s['view'] == 'Overview')
        behind = {}
        for theme in ('gold', 'nocturne', 'heritage', 'vellum'):
            choose(app, theme, 1)
            time.sleep(.8)
            behind[theme] = beside_card(app.capture(f'cards-{theme}'))
        for theme, colour in behind.items():
            others = [other for name, other in behind.items() if name != theme]
            assert all(sum(abs(a-b) for a, b in zip(colour, other)) > 24 for other in others), behind
        assert behind['gold'][0] > behind['gold'][2], behind
        app.session.request('activate', id=app.session.request('status')['cards'][0]['id'])
        app.session.until(lambda s: s['view'] != 'Overview')

        # By hand, from the device menu's page: the first theme, then the first size.
        choose(app, 'gold', 1)
        app.session.request('system_menu', open=True)
        app.session.request('system_page', page='Appearance')
        page = app.capture('settings-gold')
        app.touch(90, 130)
        app.session.until(lambda s: s['appearance'] == dict(theme='nocturne', text_scale=1))
        assert app.capture('settings-nocturne').read_bytes() != page.read_bytes()
        app.session.request('system_menu', open=False)
        in_look(app.capture('app-by-hand'), 'nocturne')

    device = DEVICES['unihertz-jellystar']
    begin = 'version = 8\n[appearance]\n'
    for name, theme, expected in (('kept', 'gold', 'gold'), ('unknown', 'aubergine', 'nocturne')):
        locker = output/f'locker-{name}'
        locker.mkdir(mode=0o700)
        with Session(output/f'{name}.log', device, '--verify-lock-blank',
                     '--lock-client', programs()/'tarot-lock', '--lock-client-arg=--capture-dir',
                     f'--lock-client-arg={locker}',
                     settings=begin+f'theme = "{theme}"\ntext_scale = 1.3\n') as session:
            status = session.until(lambda s: s['lock']['phase'] == 'Locked' and s['lock']['last_presented_surface'])
            assert status['lock']['unprotected_presentations'] == 0
            cover = await_value(lambda: next(locker.glob('*-cover.png'), None), bool)
            red, _, blue = await_value(lambda: mean(cover), bool, seconds=15)
            # The theme's wallpaper lies behind the lock: Gold's is warm, Nocturne's is cool.
            warmth = red-blue if expected == 'gold' else blue-red
            assert warmth > 12, (cover, red, blue)
    print('PASS: four themes live in shell, keyboard and app; saved; kept; unknown theme; locker')


if __name__ == '__main__':
    main()
