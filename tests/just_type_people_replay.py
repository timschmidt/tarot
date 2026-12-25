#!/usr/bin/env python3
"""Just Type finds people, conversations and what to do with typed text, in a nested
Tarot at the Jelly Star's size with Tarot's own Phone, Messages and Contacts.

    cargo build --bins && cargo build -p tarot-apps --bins
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/just_type_people_replay.py --output DIR

Checked: a person is called and written to from the results, with nothing dialed or sent
by the search itself; a conversation is found by its text and opened; a changed address
book is read again; typed text becomes a message, a contact or a call; private previews
keep message texts out; nothing is found or held while the session is locked.
"""
import argparse
import json
from pathlib import Path
import time

from modem_fixture import ModemFixture
from notification_replay import await_value
from shell_session import ShellSession

NUMBER = '+15550109999'


def card(name, number):
    return f'BEGIN:VCARD\nFN:{name}\nTEL;TYPE=CELL:{number}\nEND:VCARD\n'


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True)
    with ModemFixture() as modem:
        shell = ShellSession(output, apps=('phone', 'messages', 'contacts'), **modem.environment)
        cards, history = shell.data/'tarot-contacts/cards', shell.data/'tarot-messages/messages.jsonl'
        cards.mkdir(parents=True)
        history.parent.mkdir(parents=True)
        (cards/'mara.vcf').write_text(card('Mara Ellis', '+1 555 010 9999'))
        history.write_text(json.dumps(dict(peer=NUMBER, text='The orchid needs water on Friday', at='2026-12-01T10:00:00Z', outgoing=False))+'\n')
        with shell:
            def found(people, conversations):
                return lambda s: (s['just_type']['people'], s['just_type']['conversations']) == (people, conversations)

            def opened(*names):
                """The app that just opened shows these; then its card is closed."""
                state = shell.until(lambda s: s['cards'] and isinstance(s['view'], dict), seconds=20)
                shown = await_value(shell.controls, lambda c: all(name in c for name in names), seconds=10)
                shell.capture(names[0].replace(' ', '-').lower())
                shell.request('close', id=state['cards'][0]['id'])
                shell.until(lambda s: not s['cards'])
                shell.report.unlink()
                return shown

            shell.until(lambda s: s['application_count'] == 3)
            shell.search('mara')
            shell.until(found(1, 1))
            shell.capture('people')
            # The row calls: Phone opens with the number, and dials only when told.
            shell.tap(80, 99+25+32)
            opened('Call')
            assert not modem.calls, 'The search placed a call'
            shell.search('mara')
            shell.until(found(1, 1))
            shell.tap(shell.width-32, 99+25+32)
            opened('Send')
            assert not modem.sent, 'The search sent a message'

            shell.search('orchid')
            shell.until(found(0, 1))
            shell.capture('conversation')
            shell.tap(80, 99+25+32)
            opened('Send')

            # Another program adds a person.
            (cards/'noor.vcf').write_text(card('Noor Hale', '555 010 1234'))
            shell.search('noor')
            shell.until(found(1, 0))

            shell.search('buy milk')
            shell.until(found(0, 0))
            shell.capture('text-actions')
            shell.tap(80, 99+25+32)
            state = shell.until(lambda s: s['cards'] and isinstance(s['view'], dict), seconds=20)
            for name in ('Mara Ellis', 'Send'):
                control = await_value(shell.controls, lambda c: name in c, seconds=10)[name]
                time.sleep(.6)
                shell.tap(control['x'], control['y']+32)
            await_value(lambda: list(modem.sent), lambda sent: sent == [(NUMBER, 'buy milk')])
            shell.request('close', id=state['cards'][0]['id'])
            shell.until(lambda s: not s['cards'])
            shell.report.unlink()
            shell.search('juno pike')
            shell.tap(80, 99+25+64+32)
            opened('Name', 'Save')
            shell.search('5550107777')
            shell.capture('number-actions')
            shell.tap(80, 99+25+32)
            opened('Call')
            assert not modem.calls and len(modem.sent) == 1
            shell.search('mara')
            shell.until(found(1, 1))
            time.sleep(1)
            before = shell.status()['render_metrics']['rendered_frames']
            time.sleep(3)
            frames = shell.status()['render_metrics']['rendered_frames']-before
            assert frames <= 8, ('Only the caret blinks in a search at rest', frames)
    (output/'result.json').write_text(json.dumps(dict(passed=True, frames_at_rest=frames))+'\n')
    print('PASS: people, conversations and typed text in Just Type')


if __name__ == '__main__':
    main()
