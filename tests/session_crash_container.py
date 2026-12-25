#!/usr/bin/env python3
"""What tarot-session does when the shell crashes, with the installed AArch64 packages in
a container, a stand-in login manager and a stand-in shell that crashes on command:

    python3 tests/session_crash_container.py PACKAGES

PACKAGES is the output folder of scripts/build-package.sh. The login must be closed, once,
so that greetd shows its login screen; the shell must not be started again; it must be
asked to start locked; nothing of the login may go on running. That greetd then shows its
login screen is checked on a phone, by phone_installed_session_replay.py --crash.
"""
import argparse
from pathlib import Path
import subprocess
import sys

INSIDE = r'''
set -eu
apk add --quiet --no-cache python3 py3-gobject3 dbus
apk add --quiet --no-cache --virtual tarot-session-bus dbus
ln -s /usr/bin/dbus-daemon /usr/libexec/tarot-dbus-daemon
apk add --quiet --no-cache --allow-untrusted /packages/tarot-0*.apk
adduser -D person
install -d -m 700 -o person -g person /run/user/$(id -u person)
exec python3 -W ignore /test.py --inside
'''

LOGIN = '''<node>
<interface name="org.freedesktop.login1.Manager">
<method name="GetSessionByPID"><arg type="u" direction="in"/><arg type="o" direction="out"/></method></interface>
<interface name="org.freedesktop.login1.Session"><method name="Terminate"/>
<property name="User" type="(uo)" access="read"/><property name="Seat" type="(so)" access="read"/>
<property name="Id" type="s" access="read"/><property name="VTNr" type="u" access="read"/>
<property name="Active" type="b" access="read"/><property name="Remote" type="b" access="read"/>
<property name="Class" type="s" access="read"/><property name="Type" type="s" access="read"/></interface>
</node>'''

# Notes its arguments, starts an app as the shell does, and one that left its group.
SHELL = '''#!/bin/sh
echo "$@" >> /tmp/starts
sleep 1001 &
setsid sleep 1002 &
trap 'echo told >> /tmp/told; exit 0' TERM
echo $$ > /tmp/shell
while :; do sleep .1; done
'''


def inside():
    import json
    import os
    import pwd
    import signal
    import threading
    import time
    import gi
    gi.require_version('Gio', '2.0')
    from gi.repository import Gio, GLib

    person = pwd.getpwnam('person')
    Path('/etc/dbus-1/system.d').mkdir(parents=True, exist_ok=True)
    Path('/etc/dbus-1/system.d/login.conf').write_text(
        '<busconfig><policy context="default"><allow own="org.freedesktop.login1"/>'
        '<allow send_destination="org.freedesktop.login1"/></policy></busconfig>')
    Path('/run/dbus').mkdir(exist_ok=True)
    subprocess.run(['dbus-daemon', '--system', '--fork'], check=True)
    panel = Path('/sys/class/drm/card0-DSI-1')
    panel.mkdir()
    (panel/'status').write_text('connected\n')
    (panel/'modes').write_text('480x854\n')
    Path('/usr/bin/tarot').write_text(SHELL)
    os.chmod('/tmp', 0o1777)
    ended = []

    def running(pattern):
        return subprocess.run(['pgrep', '-u', 'person', '-f', pattern], capture_output=True, text=True).stdout.split()

    def method(_bus, _sender, _path, _interface, name, _parameters, invocation):
        if name == 'Terminate':
            # As elogind with KillUserProcesses: all that is left of the login.
            ended.append(running('sleep 1001'))
            invocation.return_value(None)
            subprocess.run(['pkill', '-KILL', '-u', 'person'])
        else:
            invocation.return_value(GLib.Variant('(o)', ('/session/c1',)))

    def get(_bus, _sender, _path, _interface, name):
        return dict(User=GLib.Variant('(uo)', (person.pw_uid, '/user')), Seat=GLib.Variant('(so)', ('seat0', '/seat')),
                    Id=GLib.Variant('s', 'c1'), VTNr=GLib.Variant('u', 7), Active=GLib.Variant('b', True),
                    Remote=GLib.Variant('b', False), Class=GLib.Variant('s', 'user'), Type=GLib.Variant('s', 'wayland'))[name]

    ready = threading.Event()

    def serve():
        context = GLib.MainContext.new()
        context.push_thread_default()
        bus = Gio.bus_get_sync(Gio.BusType.SYSTEM)
        manager, session = Gio.DBusNodeInfo.new_for_xml(LOGIN).interfaces
        bus.register_object('/org/freedesktop/login1', manager, method, None, None)
        bus.register_object('/session/c1', session, method, get, None)
        bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'RequestName',
                      GLib.Variant('(su)', ('org.freedesktop.login1', 4)), None, 0, -1, None)
        ready.set()
        GLib.MainLoop.new(context, False).run()

    threading.Thread(target=serve, daemon=True).start()
    assert ready.wait(10)

    def wait(condition, what, seconds=30):
        deadline = time.monotonic()+seconds
        while not condition():
            assert time.monotonic() < deadline, what
            time.sleep(.1)

    def login():
        for name in ('starts', 'told', 'shell'):
            Path('/tmp', name).unlink(missing_ok=True)
        ended.clear()
        process = subprocess.Popen(['/usr/bin/tarot-session', '--audio-service', 'external'], user='person', group='person',
                                   extra_groups=[], cwd=person.pw_dir, stderr=subprocess.PIPE, text=True,
                                   env=dict(PATH='/usr/bin:/bin', HOME=person.pw_dir, XDG_RUNTIME_DIR=f'/run/user/{person.pw_uid}'))
        wait(lambda: Path('/tmp/shell').exists() or process.poll() is not None, 'the shell does not start')
        assert process.poll() is None, process.stderr.read()
        time.sleep(1)
        return process, int(Path('/tmp/shell').read_text())

    for crash in (signal.SIGSEGV, signal.SIGKILL):
        process, shell = login()
        os.kill(shell, crash)
        assert process.wait(timeout=30) != 0
        time.sleep(1)
        starts = Path('/tmp/starts').read_text().splitlines()
        assert len(starts) == 1, 'The shell was started again'
        assert '--lock-client /usr/bin/tarot-lock' in starts[0] and 'unlocked' not in starts[0], starts
        assert ended == [[]], f'Closed {len(ended)} times, with its apps still running: {ended}'
        assert not running('sleep 100'), 'Something of the login goes on'
        log = max(Path(person.pw_dir, '.local/state/tarot/sessions').glob('*.log'), key=lambda path: path.stat().st_mtime)
        events = [json.loads(line) for line in log.read_text().splitlines() if line.startswith('{')]
        assert [event['signal'] for event in events if event['event'] == 'compositor-exit'] == [crash], events
        print(f'PASS: {crash.name}: the login ends, once, with all its programs; no second shell')

    process, shell = login()
    supervisor = next(int(pid) for pid in running('inside-session-bus')
                      if Path(f'/proc/{shell}/stat').read_text().rpartition(')')[2].split()[1] == pid)
    os.kill(supervisor, signal.SIGKILL)
    wait(lambda: Path('/tmp/told').exists(), 'The shell outlives its supervisor')
    print('PASS: without its supervisor the shell ends')


def main():
    if sys.argv[1:] == ['--inside']:
        return inside()
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('packages', type=Path)
    parser.add_argument('--image', default='docker.io/arm64v8/alpine:3.24')
    args = parser.parse_args()
    raise SystemExit(subprocess.run([
        'podman', 'run', '--rm', '--init', '--platform', 'linux/arm64', '--security-opt', 'label=disable',
        '--tmpfs', '/sys/class/drm', '-v', f'{args.packages.resolve()}:/packages:ro', '-v', f'{Path(__file__).resolve()}:/test.py:ro',
        args.image, 'sh', '-c', INSIDE]).returncode)


if __name__ == '__main__':
    main()
