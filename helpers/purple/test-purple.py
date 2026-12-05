#!/usr/bin/env python3
"""tarot-purple against a stand-in IRC server: connect, receive, send. Runs anywhere the
helper is built; scripts/test-purple.sh runs it in an Alpine container."""
import json, os, select, socket, subprocess, sys, tempfile, threading, time

server = socket.socket(); server.bind(('127.0.0.1', 0)); server.listen(1)
port = server.getsockname()[1]
heard = []

def irc():
    connection, _ = server.accept()
    stream = connection.makefile('rwb', buffering=0)
    nick = None
    while True:
        line = stream.readline().decode(errors='replace').strip()
        if not line:
            break
        heard.append(line)
        if line.startswith('NICK '):
            nick = line.split()[1]
        if line.startswith('USER '):
            stream.write(f':irc.test 001 {nick} :Welcome\r\n:irc.test 376 {nick} :End of MOTD\r\n'.encode())
            time.sleep(.5)
            stream.write(f':jun!jun@test PRIVMSG {nick} :Shall we walk?\r\n'.encode())
        if line.startswith('PING'):
            stream.write(('PONG ' + line[5:] + '\r\n').encode())

threading.Thread(target=irc, daemon=True).start()
folder = tempfile.mkdtemp()
helper = subprocess.Popen([sys.argv[1], folder], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

def ask(**question):
    helper.stdin.write(json.dumps(question) + '\n'); helper.stdin.flush()

def until(kind, seconds=20, **fields):
    end = time.time() + seconds
    while time.time() < end:
        if select.select([helper.stdout], [], [], .5)[0]:
            event = json.loads(helper.stdout.readline())
            if event['event'] == kind and all(event.get(key) == value for key, value in fields.items()):
                return event
    raise AssertionError(f'no {kind} {fields}')

until('accounts')
ask(ask='protocols')
protocols = {protocol['id'] for protocol in until('protocols')['protocols']}
assert 'prpl-irc' in protocols and 'prpl-jabber' in protocols, protocols
user = 'ann@127.0.0.1'
ask(ask='add', protocol='prpl-irc', user=user, password='', options={'port': port, 'ssl': False})
until('account', state='connected')
message = until('message')
assert message['from'] == 'jun' and message['text'] == 'Shall we walk?', message
ask(ask='send', protocol='prpl-irc', user=user, to='jun', text='Yes <now>')
until('sent', to='jun')
time.sleep(1)
assert any(line == 'PRIVMSG jun :Yes <now>' for line in heard), heard
ask(ask='remove', protocol='prpl-irc', user=user)
assert until('accounts')['accounts'] == []
helper.stdin.close(); helper.wait(timeout=10)
print('PASS: protocols, an account connects, a message in, a message out, the account removed')
