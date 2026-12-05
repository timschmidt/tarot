#!/usr/bin/env python3
"""Phone, Messages and Contacts in a nested Tarot at the Jelly Star's size, against a
stand-in ModemManager and CallAudio on a private bus, with the phone service running.

    cargo build -p tarot-apps --bins && cargo build --bins
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/apps_nested_replay.py --output DIR

Checked: a call out by the keypad, the speaker, hanging up; a call in, answered in the
app; a missed call; the call list; a text in, kept and taken off the SIM; a text out
from an sms: link; an address book card. Pictures of each step are left in DIR.
"""
import argparse
import json
from pathlib import Path
import subprocess
import time

from apps_session import AppSession
from device_geometry_replay import programs
from modem_fixture import ModemFixture
from notification_replay import await_value

NUMBER = '+15550109999'
CARD = 'BEGIN:VCARD\nFN:Mara Ellis\nTEL;TYPE=CELL:+1 555 010 9999\nEMAIL:mara@example.org\nEND:VCARD\n'


def lines(path):
    return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output
    output.mkdir(parents=True)
    data = output/'home/.local/share'
    (data/'tarot-contacts/cards').mkdir(parents=True)
    (data/'tarot-contacts/cards/mara.vcf').write_text(CARD)
    calls, texts = data/'tarot-phone/calls.jsonl', data/'tarot-messages/messages.jsonl'
    with ModemFixture() as modem:
        with AppSession(output, 'phone', **modem.environment) as phone:
            service = subprocess.Popen([programs()/'tarot-apps', 'service'], stderr=(output/'service.log').open('w'))
            try:
                for digit in '5550109999':
                    phone.tap(digit)
                phone.capture('phone-typed')
                phone.tap('Call')
                await_value(lambda: [call['number'] for call in modem.calls.values()], lambda n: n == ['5550109999'])
                modem.answered_by_other_side()
                await_value(lambda: modem.log[-1][1], lambda state: state == 4)
                time.sleep(1.5)
                phone.tap('Speaker')
                await_value(lambda: modem.speaker, bool)
                # The button shows the speaker's state as the call service reports it.
                time.sleep(1)
                phone.capture('phone-talking')
                phone.tap('End call')
                await_value(lambda: modem.log[-1][1], lambda state: state == 7)

                modem.ring(NUMBER)
                phone.tap('Answer')
                await_value(lambda: modem.log[-1][1], lambda state: state == 4)
                time.sleep(1.5)
                phone.capture('phone-answered')
                phone.tap('End call')
                await_value(lambda: modem.log[-1][1], lambda state: state == 7)

                modem.ring(NUMBER)
                ringing = await_value(lambda: [p for p, c in modem.calls.items() if c['state'] == 3], bool)[0]
                time.sleep(1.5)
                modem.later(0, lambda: modem.set_state(ringing, 7))
                entries = await_value(lambda: lines(calls), lambda found: len(found) == 3, seconds=10)
                assert [(e['incoming'], e['missed']) for e in entries] == [(False, False), (True, False), (True, True)], entries
                phone.tap('Recent')
                phone.capture('phone-recent')

                modem.receive(NUMBER, 'Tea at five?')
                await_value(lambda: lines(texts), lambda found: found and found[-1]['text'] == 'Tea at five?')
                await_value(lambda: dict(modem.sms), lambda sms: not sms)
            finally:
                service.terminate()
        with AppSession(output, 'messages', arguments=['sms:+1-555-010-9999?body=On+my+way'], **modem.environment) as messages:
            messages.capture('messages-thread')
            messages.tap('Send')
            await_value(lambda: list(modem.sent), lambda sent: sent == [('+15550109999', 'On my way')])
            await_value(lambda: lines(texts), lambda found: found[-1]['outgoing'] and found[-1]['text'] == 'On my way')
            messages.capture('messages-sent')
        with AppSession(output, 'contacts', **modem.environment) as contacts:
            contacts.tap('Mara Ellis')
            contacts.capture('contacts-person')
    print('PASS: calls out, in and missed; the call list; texts in and out; a contact')


if __name__ == '__main__':
    main()
