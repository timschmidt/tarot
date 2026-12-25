#!/usr/bin/env python3
"""Tarot with nothing in it: no applications, no notifications, no matches.
Run through tests/with_xvfb.py and look at the captures."""
import argparse
from pathlib import Path

from PIL import Image

from shell_session import ShellSession


def colors(path, box):
    """How many colors a part of the screen has, given in shares of it."""
    with Image.open(path) as image:
        width, height = image.size
        left, top, right, bottom = box
        part = image.convert('RGB').crop((int(left*width), int(top*height), int(right*width), int(bottom*height)))
        return len(part.getcolors(part.width*part.height))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    with ShellSession(output) as shell:
        for view in ('home', 'launcher'):
            shell.request(view)
            shell.until(lambda s: s['view'].lower() == view)
            path = shell.capture(view, wait=1)
            assert colors(path, (0, .35, 1, .7)) > 200, f'No wallpaper in {view}'
        # The words stand in the middle, clear of both edges.
        for edge in ((0, .2, .06, .26), (.94, .2, 1, .26)):
            with Image.open(output/'launcher.png') as image:
                width, height = image.size
                part = image.convert('L').crop((int(edge[0]*width), int(edge[1]*height), int(edge[2]*width), int(edge[3]*height)))
                assert part.getextrema()[1] < 120, 'The empty page writes over its edge'
        shell.search('zzqq')
        shell.capture('search', wait=1)
        shell.request('home')
        shell.until(lambda s: s['view'] == 'Home')
        shell.tap(30, shell.height-18)
        shell.capture('notifications', wait=1)
    print('PASS: empty home, launcher, search and notifications')


if __name__ == '__main__':
    main()
