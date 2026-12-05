#!/usr/bin/env python3
"""Chat accounts end to end, on a phone in a diagnostics session.

A stand-in IRC server on the phone greets the account and sends it a message. The
phone service, through tarot-purple, must write it down; Messages must show the
account and the conversation, and a word swiped on the keyboard must reach the
server. The person's own messages are put back afterwards.

    echo PASSWORD | python3 phone_chat_replay.py --output /run/tests/chat
"""
import argparse, os, socket, subprocess, sys, threading, time
from pathlib import Path
import phone_apps_replay
from phone_port_replay import Replay
from phone_touch_keyboard import Keys
from notification_replay import await_value

USER = 'ann@127.0.0.1'


def stand_in_irc(heard):
    server = socket.socket()
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(('127.0.0.1', 6667))
    server.listen(1)

    def serve():
        connection, _ = server.accept()
        stream = connection.makefile('rwb', buffering=0)
        nick = None
        while line := stream.readline().decode(errors='replace').strip():
            heard.append(line)
            if line.startswith('NICK '):
                nick = line.split()[1]
            if line.startswith('USER '):
                stream.write(f':irc.test 001 {nick} :Welcome\r\n:irc.test 376 {nick} :End\r\n'.encode())
                time.sleep(1)
                stream.write(f':jun!jun@test PRIVMSG {nick} :Shall we walk?\r\n'.encode())
            if line.startswith('PING'):
                stream.write(('PONG ' + line[5:] + '\r\n').encode())
    threading.Thread(target=serve, daemon=True).start()


def main():
    parser = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    parser.add_argument('--output', type=Path, required=True)
    output = parser.parse_args().output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    found = list(Path('/run/user').glob('*/tarot-session/control.sock'))
    replay = Replay(found[0], output, sys.stdin.readline().strip())
    if replay.status()['lock']['idle']['output_off']:
        replay.power.press()
        replay.until(lambda s: not s['lock']['idle']['output_off'])
    if replay.status()['lock']['phase'] != 'Unlocked':
        replay.unlock()
    apps = phone_apps_replay.Apps(replay, output)
    os.chown(output, apps.user.pw_uid, apps.user.pw_gid)
    journal = apps.home/'.local/share/tarot-messages/messages.jsonl'
    kept = journal.read_bytes() if journal.exists() else None
    heard = []
    stand_in_irc(heard)
    service = None
    if subprocess.run(['pgrep', '-f', 'tarot-apps service'], capture_output=True).returncode:
        service = subprocess.Popen(['/usr/bin/tarot-apps', 'service'], env=apps.environment, cwd=apps.home,
                                   user=apps.user.pw_uid, group=apps.user.pw_gid, extra_groups=apps.groups,
                                   stdout=subprocess.DEVNULL, stderr=(output/'service.log').open('w'))

    def chat(method, *words):
        return apps.run('dbus-send', '--session', '--print-reply', '--type=method_call',
                        '--dest=org.tarot.PhoneService', '/org/tarot/Chat', f'org.tarot.Chat.{method}',
                        *[f'string:{word}' for word in words])

    def control(name):
        return lambda controls: any(c['name'] == name for c in controls)
    try:
        await_value(lambda: chat('Protocols').stdout, lambda out: 'prpl-irc' in out, seconds=15)
        assert chat('Add', 'prpl-irc', USER, '').returncode == 0
        await_value(lambda: chat('Accounts').stdout, lambda out: '"connected"' in out, seconds=20)
        await_value(lambda: journal.exists() and journal.read_text(),
                    lambda text: text and 'Shall we walk?' in text, seconds=15)
        apps.start('messages')
        await_value(apps.controls, control('jun'))
        replay.capture('chat-list')
        apps.tap('Chat accounts')
        await_value(apps.controls, control(USER))
        time.sleep(2)
        replay.capture('chat-accounts')
        apps.tap('Back')
        apps.tap('jun')
        time.sleep(1)
        area = apps.area
        replay.tap(area['x'] + 120, area['y'] + area['height'] - 30)
        shown = replay.until(lambda s: s['keyboard_visible'], seconds=10)
        time.sleep(1)
        apps.area = shown['app_area']
        replay.swipe_word(Keys(shown['keyboard_rect']), 'hello')
        time.sleep(1)
        apps.tap('Send')
        await_value(lambda: list(heard), lambda lines: 'PRIVMSG jun :hello' in lines, seconds=10)
        await_value(journal.read_text, lambda text: '"text":"hello"' in text, seconds=5)
        time.sleep(1)
        replay.capture('chat-thread')
        apps.stop()
        print('PASS: an IRC account connects; a message in is kept and shown; a swiped word goes out')
    finally:
        chat('Remove', 'prpl-irc', USER)
        if kept is None:
            journal.unlink(missing_ok=True)
        else:
            journal.write_bytes(kept)
        if service:
            service.terminate()
        replay.close()


if __name__ == '__main__':
    main()
