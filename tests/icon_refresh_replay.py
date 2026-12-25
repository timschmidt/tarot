#!/usr/bin/env python3
"""XPM icons, and icons that are installed, changed and removed while the shell runs.
Run through tests/with_xvfb.py."""
import argparse
from pathlib import Path
import time

from PIL import Image

from shell_session import ShellSession

COLORS = dict(red=(220, 30, 30), green=(30, 180, 60), blue=(40, 70, 220))


def xpm(color):
    red, green, blue = COLORS[color]
    rows = ['.'*16]+['.'+'#'*14+'.']*14+['.'*16]
    lines = ['16 16 2 1', '. c None', f'# c #{red:02x}{green:02x}{blue:02x}', *rows]
    return '/* XPM */\nstatic char *icon[] = {\n'+',\n'.join(f'"{line}"' for line in lines)+'};\n'


def entry(name, icon):
    return f'[Desktop Entry]\nType=Application\nName={name}\nExec=/bin/true\nIcon={icon}\n'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    shell = ShellSession(output)
    icons = shell.data/'icons/hicolor'

    def icon(color, name='painting', size=48):
        folder = icons/f'{size}x{size}/apps'
        folder.mkdir(parents=True, exist_ok=True)
        if color == 'blue':
            Image.new('RGB', (size, size), COLORS[color]).save(folder/f'{name}.png')
        else:
            (folder/f'{name}.xpm').write_text(xpm(color))

    def drawn(color, seconds=15):
        """The colour is on the screen, on an area as large as an icon."""
        deadline = time.monotonic()+seconds
        while True:
            with Image.open(shell.capture('look', wait=.2)) as image:
                pixels = image.convert('RGB').getdata()
            near = sum(max(abs(a-b) for a, b in zip(pixel, COLORS[color])) < 24 for pixel in pixels)
            if near > 1500:
                return
            assert time.monotonic() < deadline, (color, near)

    shell.install('org.example.Painting.desktop', entry('Painting', 'painting'))
    with shell:
        shell.request('launcher')
        shell.until(lambda s: s['view'] == 'Launcher' and s['application_icons']['missing'] == 1)
        # Nothing of the theme's folders exists yet; the index comes last.
        icon('red')
        (icons/'index.theme').write_text('[Icon Theme]\nName=Hicolor\nDirectories=48x48/apps,64x64/apps\n'
                                         '[48x48/apps]\nSize=48\n[64x64/apps]\nSize=64\n')
        drawn('red')
        shell.capture('installed')
        icon('green')
        drawn('green')
        icon('blue', size=64)
        drawn('blue')
        shell.capture('better')
        # Another entry, and the first one with another icon.
        icon('red', name='brush')
        shell.install('org.example.Painting.desktop', entry('Painting', 'brush'))
        shell.install('org.example.Second.desktop', entry('Second', 'painting'))
        drawn('red')
        drawn('blue')
        shell.until(lambda s: s['application_count'] == 2 and s['application_icons']['ready'] == 2)
        shell.capture('two')
        # Removed: the letter comes back, and the shell rests.
        for file in icons.rglob('brush.*'):
            file.unlink()
        shell.until(lambda s: s['application_icons'] == dict(ready=1, missing=1, pending=0, raster_bytes=s['application_icons']['raster_bytes']))
        shell.capture('removed')
        time.sleep(1.5)
        before = shell.status()['render_metrics']['rendered_frames']
        time.sleep(3)
        frames = shell.status()['render_metrics']['rendered_frames']-before
        assert frames <= 2, ('The shell does not rest', frames)
    (output/'look.png').unlink(missing_ok=True)
    print('PASS: XPM icons, and icons that follow what is installed')


if __name__ == '__main__':
    main()
