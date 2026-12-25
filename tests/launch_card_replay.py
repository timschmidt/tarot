#!/usr/bin/env python3
"""The card between starting an application and its window: pending, slow, failed, tried
again, and left behind. Run through tests/with_xvfb.py."""
import argparse
from pathlib import Path
import time

from shell_session import ShellSession


def entry(name, command, **keys):
    lines = ''.join(f'{key}={value}\n' for key, value in keys.items())
    return f'[Desktop Entry]\nType=Application\nName={name}\nExec={command}\n{lines}'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    shell = ShellSession(output, apps=('calculator',))
    gate, bad, over = output/'gate', output/'bad', output/'over'
    slow, fails, crash = (output/'bin'/name for name in ('slow', 'fails', 'crash'))
    slow.write_text(f'#!/bin/sh\n[ -e {over} ] && exit 0\nwhile [ ! -e {gate} ]; do sleep .1; done\n'
                    f'[ -e {bad} ] && exit 3\nexec tarot-calculator\n')
    fails.write_text('#!/bin/sh\nexit 3\n')
    crash.write_text('#!/bin/sh\nkill -SEGV $$\n')
    for program in (slow, fails, crash):
        program.chmod(0o755)
    shell.install('org.tarot.Calculator.desktop', entry('Calculator', slow))
    shell.install('fails.desktop', entry('A viewer with a rather long name for pictures', fails))
    shell.install('crash.desktop', entry('Paint', crash))
    shell.install('gone.desktop', entry('Letters', '/nonexistent/letters'))
    middle = shell.width/2

    def feedback(pending):
        return lambda s: s['launch_feedback'] is not None and s['launch_feedback']['pending'] == pending

    def retry():
        """Somewhere on the button, whose place follows the length of the reason."""
        for y in range(330, 440, 12):
            shell.tap(middle, y)
            status = shell.status()
            # No feedback left: the window is there already.
            if not status['launch_feedback'] or status['launch_feedback']['pending'] or status['cards']:
                return
        raise AssertionError('No button to try again')

    with shell:
        shell.until(lambda s: s['application_count'] == 4)
        # From the launcher the card takes over, and the window replaces it.
        shell.request('launcher')
        shell.until(lambda s: s['view'] == 'Launcher')
        shell.request('launch', id='org.tarot.Calculator.desktop')
        shell.until(lambda s: feedback(True)(s) and s['view'] == 'Home')
        shell.capture('pending')
        gate.touch()
        state = shell.until(lambda s: s['cards'] and isinstance(s['view'], dict) and s['launch_feedback'] is None)
        first = state['cards'][0]['id']

        # Elsewhere meanwhile: the window waits among the cards.
        gate.unlink()
        shell.request('home')
        shell.request('launch', id='org.tarot.Calculator.desktop')
        shell.until(feedback(True))
        shell.request('activate', id=first)
        shell.until(lambda s: s['view'] == {'App': first})
        gate.touch()
        state = shell.until(lambda s: len(s['cards']) == 2)
        time.sleep(1)
        state = shell.status()
        assert state['view'] == {'App': first} and state['launch_feedback'] is None, state['view']
        second = next(card['id'] for card in state['cards'] if card['id'] != first)
        shell.request('close', id=second)
        shell.until(lambda s: len(s['cards']) == 1)

        # A program that hands over to its open copy shows that one.
        over.touch()
        shell.request('home')
        shell.request('launch', id='org.tarot.Calculator.desktop')
        shell.until(lambda s: s['view'] == {'App': first} and s['launch_feedback'] is None)
        over.unlink()
        shell.request('close', id=first)
        shell.until(lambda s: not s['cards'])
        shell.request('home')
        # Reasons.
        for name, reason in (('fails', 'It stopped with error 3.'), ('crash', 'It crashed (signal 11).')):
            shell.request('launch', id=f'{name}.desktop')
            state = shell.until(feedback(False))
            assert state['launch_feedback']['message'] == reason, state['launch_feedback']
            shell.capture(name)
        shell.tap(253, 114)
        shell.until(lambda s: s['launch_feedback'] is None)
        shell.request('launch', id='gone.desktop')
        state = shell.until(feedback(False))
        assert state['view'] == 'Home'
        shell.capture('gone')
        shell.request('launcher')
        shell.until(lambda s: s['launch_feedback'] is None)

        # A failure, then another try that works.
        bad.touch()
        shell.request('launch', id='org.tarot.Calculator.desktop')
        shell.until(feedback(False))
        shell.capture('failed')
        bad.unlink()
        retry()
        state = shell.until(lambda s: s['cards'] and s['launch_feedback'] is None)
        shell.request('close', id=state['cards'][0]['id'])
        shell.until(lambda s: not s['cards'])

        # No window for a long time is not a failure yet, and the shell rests again.
        gate.unlink()
        shell.request('home')
        shell.request('launch', id='org.tarot.Calculator.desktop')
        shell.until(feedback(True))
        shell.request('launch', id='org.tarot.Calculator.desktop')
        state = shell.until(feedback(False), seconds=40)
        assert state['launch_feedback']['running'], state['launch_feedback']
        shell.capture('slow')
        time.sleep(1)
        before = shell.status()['render_metrics']['rendered_frames']
        time.sleep(3)
        frames = shell.status()['render_metrics']['rendered_frames']-before
        assert frames <= 2, ('The shell does not rest', frames)
        gate.touch()
        shell.until(lambda s: s['cards'] and isinstance(s['view'], dict) and s['launch_feedback'] is None)
    print('PASS: pending, slow and failed starts, another try, and no window that takes over')


if __name__ == '__main__':
    main()
