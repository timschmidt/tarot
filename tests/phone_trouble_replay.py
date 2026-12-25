#!/usr/bin/env python3
"""Phone and Messages when things go wrong, in a nested Tarot against the stand-in
ModemManager (tests/modem_fixture.py), with the phone service running.

    cargo build -p tarot-apps --bins && cargo build --bins
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/phone_trouble_replay.py --output DIR

Checked: the SIM's PIN, wrong and then right; the modem's service leaving during a
ring, which must silence it and list the call; a text that stays on the SIM, which
must come in once, also after the service starts again; a text that is refused, kept
as not sent and sent again; how little the service asks and holds while nothing
happens, with a modem and without.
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


def lines(path):
    return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []


def holds(process):
    """Threads and open files of a process."""
    root = Path(f'/proc/{process.pid}')
    return len(list((root/'task').iterdir())), len(list((root/'fd').iterdir()))


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output
    output.mkdir(parents=True)
    data = output/'home/.local/share'
    calls, texts = data/'tarot-phone/calls.jsonl', data/'tarot-messages/messages.jsonl'
    result = {}

    def serve():
        return subprocess.Popen([programs()/'tarot-apps', 'service'], stderr=(output/'service.log').open('a'))

    with ModemFixture(pin='4321') as modem:
        with AppSession(output, 'phone', **modem.environment) as phone:
            service = serve()
            try:
                def enter(pin):
                    phone.tap('PIN')
                    phone.type(pin)
                    phone.tap('Unlock')
                enter('1111')
                await_value(lambda: modem.tries, lambda tries: tries == 2)
                time.sleep(1)
                phone.capture('pin-wrong')
                enter('4321')
                await_value(lambda: modem.pin is None, bool)
                await_value(lambda: phone.find('5'), bool)
                phone.capture('pin-right')

                modem.ring(NUMBER)
                await_value(lambda: [c for c in modem.calls.values() if c['state'] == 3], bool)
                time.sleep(1.5)
                modem.named(False)
                entries = await_value(lambda: lines(calls), bool, seconds=10)
                assert entries[-1]['missed'] and len(entries) == 1, entries
                time.sleep(2)
                before = holds(service)
                time.sleep(20)
                result['without_modem'] = dict(before=before, after=holds(service))
                assert holds(service)[0] <= before[0] and holds(service)[1] <= before[1], result
                modem.named(True)
                await_value(lambda: 'the modem is back' in (output/'service.log').read_text(), bool, seconds=10)

                modem.keeps_texts = True
                modem.receive(NUMBER, 'Only once')
                await_value(lambda: lines(texts), bool)
                time.sleep(4)
                assert len(lines(texts)) == 1, lines(texts)
                service.terminate()
                service.wait()
                service = serve()
                time.sleep(4)
                assert len(lines(texts)) == 1, lines(texts)
                modem.keeps_texts = False
                modem.receive(NUMBER, 'Another')
                await_value(lambda: dict(modem.sms), lambda sms: not sms)
                assert [text['text'] for text in lines(texts)] == ['Only once', 'Another'], lines(texts)
            finally:
                service.terminate()
                service.wait()
        # Only the service now: nobody has an app open for most of the day.
        service = serve()
        try:
            time.sleep(5)
            asked, held = modem.asked, holds(service)
            time.sleep(30)
            result['idle'] = dict(asked_in_30_s=modem.asked-asked, before=held, after=holds(service))
            assert modem.asked == asked and holds(service) == held, result
        finally:
            service.terminate()
            service.wait()
        modem.refuses_texts = True
        with AppSession(output, 'messages', arguments=['sms:+15550109999?body=On+my+way'], **modem.environment) as messages:
            messages.tap('Send')
            await_value(lambda: lines(texts)[-1], lambda text: text['outgoing'] and text['failed'])
            messages.capture('text-refused')
            modem.refuses_texts = False
            messages.tap('Send again')
            await_value(lambda: list(modem.sent), lambda sent: sent == [(NUMBER, 'On my way')])
            out = await_value(lambda: [t for t in lines(texts) if t['outgoing']],
                              lambda found: not found[-1]['failed'] and not found[-1].get('sending'))
            assert len({text['id'] for text in out}) == 1 and [t.get('sending', False) for t in out] == [True, False]*2, out
            messages.capture('text-sent-again')
    (output/'result.json').write_text(json.dumps(result, indent=1))
    print('PASS:', json.dumps(result))


if __name__ == '__main__':
    main()
