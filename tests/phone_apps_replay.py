#!/usr/bin/env python3
"""Tarot's own apps on a phone, with its real sound, infrared and NFC.

Run as root on the phone, in a running `tarot-session --diagnostics` login, with
the account's password on standard input:

    phone_apps_replay.py --output DIRECTORY

Each app runs as the account. Music and Podcasts must make the phone's output carry
their 440 Hz tone, and report it to the desktop; Remote must send to the infrared
transmitter; Tags must switch the NFC reader on and wait for a tag. The phone needs
no network: the podcast feed is served on the phone itself.
"""
import argparse
import array
import functools
import http.server
import json
import math
import os
from pathlib import Path
import pwd
import shutil
import subprocess
import sys
import tempfile
import threading
import time

from phone_port_replay import Replay
from notification_replay import await_value


class Apps:
    def __init__(self, replay, output):
        self.replay, self.output = replay, output
        self.user = pwd.getpwuid(replay.control.stat().st_uid)
        self.home = Path(self.user.pw_dir)
        variables = Path(f'/proc/{replay.pid}/environ').read_bytes().split(b'\0')
        self.environment = dict(os.fsdecode(entry).split('=', 1) for entry in variables if b'=' in entry)
        self.environment['WAYLAND_DISPLAY'] = replay.status()['wayland_display']
        self.report = Path(tempfile.mkdtemp(prefix='tarot-apps-'))/'controls.json'
        shutil.chown(self.report.parent, self.user.pw_uid, self.user.pw_gid)
        self.process = None
        self.results = {}
        # As in the session: the account's groups give it NFC and sound.
        self.groups = os.getgrouplist(self.user.pw_name, self.user.pw_gid)

    def run(self, *command, **options):
        return subprocess.run(command, env=self.environment, cwd=self.home, user=self.user.pw_uid,
                              group=self.user.pw_gid, extra_groups=self.groups, capture_output=True, text=True, **options)

    def start(self, app):
        self.report.unlink(missing_ok=True)
        before = {card['id'] for card in self.replay.status()['cards']}
        environment = dict(self.environment, TAROT_APPS_REPORT=str(self.report))
        self.process = subprocess.Popen(['/usr/bin/tarot-apps', app], env=environment, cwd=self.home,
                                        user=self.user.pw_uid, group=self.user.pw_gid, extra_groups=self.groups,
                                        stdout=subprocess.DEVNULL, stderr=(self.output/f'{app}.log').open('w'))
        status = self.replay.until(lambda s: {c['id'] for c in s['cards']} - before, seconds=20)
        self.card = next(iter({c['id'] for c in status['cards']} - before))
        self.area = status['app_area']
        await_value(self.controls, bool, seconds=10)
        time.sleep(.5)

    def stop(self):
        """Close the card, as a person does, and the app must end by itself."""
        if self.process and self.process.poll() is None:
            self.replay.request('close', id=self.card)
            try:
                self.process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.process.kill()
                raise AssertionError('The app did not end when its card was closed')
        self.process = None
        time.sleep(1)

    def controls(self):
        try:
            return json.loads(self.report.read_text())
        except (OSError, ValueError):
            return []

    def said(self, text, seconds=10):
        return await_value(lambda: [c['name'] for c in self.controls() if c['name'].startswith('said: ')],
                           lambda said: any(text in line for line in said), seconds=seconds)

    def tap(self, name, seconds=10):
        control = await_value(lambda: next((c for c in self.controls() if c['name'] == name), None), bool,
                              seconds=seconds)
        self.replay.tap(self.area['x']+control['x'], self.area['y']+control['y'])
        time.sleep(.3)

    def strength(self, frequency=440, rate=16000):
        """The share of the phone's output that is this tone."""
        command = ('timeout', '2', 'parec', '--latency-msec=50', '--raw', '--format=s16le', f'--rate={rate}',
                   '--channels=1', '--device=@DEFAULT_MONITOR@')
        raw = subprocess.run(command, env=self.environment, capture_output=True, user=self.user.pw_uid,
                             group=self.user.pw_gid).stdout
        samples = array.array('h', raw[:len(raw)//2*2])[-rate//2:]
        if len(samples) < rate//2:
            return 0
        total = sum(sample*sample for sample in samples) or 1
        parts = [sum(sample*wave(2*math.pi*frequency*i/rate) for i, sample in enumerate(samples))
                 for wave in (math.sin, math.cos)]
        return 2*sum(part*part for part in parts)/(len(samples)*total)

    def mpris(self, name, prop):
        result = self.run('dbus-send', '--session', '--print-reply', f'--dest=org.mpris.MediaPlayer2.{name}',
                          '/org/mpris/MediaPlayer2', 'org.freedesktop.DBus.Properties.Get',
                          'string:org.mpris.MediaPlayer2.Player', f'string:{prop}')
        return result.stdout

    def tone(self, path, seconds=120):
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', f'sine=frequency=440:duration={seconds}',
                        '-metadata', 'title=Tone', '-metadata', 'artist=Tarot test', '-metadata', 'album=Tests',
                        '-b:a', '96k', str(path)], check=True)
        shutil.chown(path, self.user.pw_uid, self.user.pw_gid)

    def music(self):
        folder = self.home/'Music/Tarot test'
        assert not folder.exists(), folder
        made = not folder.parent.exists()
        folder.mkdir(parents=True)
        shutil.chown(folder, self.user.pw_uid, self.user.pw_gid)
        try:
            self.tone(folder/'tone.mp3')
            assert self.strength() < .1, 'something else is playing'
            self.start('music')
            self.tap('Tests', seconds=20)
            self.tap('Tone')
            await_value(lambda: self.strength(), lambda share: share > .9, seconds=10)
            assert 'Playing' in self.mpris('Music', 'PlaybackStatus')
            assert 'Tone' in self.mpris('Music', 'Metadata')
            self.replay.capture('music')
            # What Tarot's media controls do.
            self.run('dbus-send', '--session', '--type=method_call', '--dest=org.mpris.MediaPlayer2.Music', '/org/mpris/MediaPlayer2',
                     'org.mpris.MediaPlayer2.Player.Pause')
            await_value(lambda: self.strength(), lambda share: share < .1, seconds=5)
            assert 'Paused' in self.mpris('Music', 'PlaybackStatus')
            return dict(tone_reached_the_output=True)
        finally:
            self.stop()
            shutil.rmtree(folder.parent if made else folder)
            shutil.rmtree(self.home/'.cache/tarot-music', ignore_errors=True)

    def podcasts(self):
        data = self.home/'.local/share/tarot-podcasts'
        assert not data.exists(), data
        site = Path(tempfile.mkdtemp(prefix='tarot-feed-'))
        os.chmod(site, 0o755)
        self.tone(site/'episode.mp3', seconds=600)
        server = http.server.ThreadingHTTPServer(
            ('127.0.0.1', 0), functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(site)))
        port = server.server_port
        threading.Thread(target=server.serve_forever, daemon=True).start()
        (site/'feed.xml').write_text(
            f'<rss><channel><title>Tarot test show</title><item><title>Tone episode</title><guid>tone</guid>'
            f'<enclosure url="http://127.0.0.1:{port}/episode.mp3" type="audio/mpeg"/></item></channel></rss>')
        data.mkdir(parents=True)
        (data/'shows.json').write_text(json.dumps([{'address': f'http://127.0.0.1:{port}/feed.xml', 'title': 'x'}]))
        subprocess.run(['chown', '-R', f'{self.user.pw_uid}:{self.user.pw_gid}', str(self.home/'.local')], check=True)
        downloads = self.home/'Podcasts/Tarot test show'
        try:
            self.start('podcasts')
            self.tap('Tone episode', seconds=20)
            self.tap('Play')
            await_value(lambda: self.strength(), lambda share: share > .9, seconds=15)
            self.replay.capture('podcasts')
            self.tap('Back')
            self.tap('Pause')
            await_value(lambda: self.strength(), lambda share: share < .1, seconds=5)
            # Back on the episode's page.
            self.tap('Download')
            await_value(lambda: list(downloads.glob('*.mp3')), bool, seconds=30)
            self.stop()
            heard = json.loads((data/'shows.json').read_text())[0]['heard']['tone']
            assert heard['position'] > 1 and heard['file'], heard
            return dict(streamed=True, position_kept=round(heard['position'], 1), downloaded=True)
        finally:
            self.stop()
            server.shutdown()
            shutil.rmtree(site)
            shutil.rmtree(data)
            shutil.rmtree(self.home/'.cache/tarot-podcasts', ignore_errors=True)
            shutil.rmtree(downloads.parent, ignore_errors=True)

    def remote(self):
        data = self.home/'.local/share/tarot-remote'
        assert not data.exists(), data
        transmitter = next(Path('/sys/class/lirc').iterdir()).name
        try:
            self.start('remote')
            self.tap('TV', seconds=20)
            self.tap('Akai')
            self.tap('Power')
            time.sleep(1)
            failures = [c['name'] for c in self.controls() if c['name'].startswith('said: ')]
            assert not failures, failures
            self.tap('Yes, it answered')
            for name in ('Vol +', 'Vol +', 'Mute'):
                self.tap(name)
            time.sleep(1)
            failures = [c['name'] for c in self.controls() if c['name'].startswith('said: ')]
            assert not failures, failures
            self.replay.capture('remote')
            return dict(transmitter=transmitter, sent_without_error=4)
        finally:
            self.stop()
            shutil.rmtree(data, ignore_errors=True)

    def neard(self, prop):
        return subprocess.run(['dbus-send', '--system', '--print-reply', '--dest=org.neard', '/org/neard/nfc0',
                               'org.freedesktop.DBus.Properties.Get', 'string:org.neard.Adapter', f'string:{prop}'],
                              capture_output=True, text=True).stdout

    def tags(self):
        try:
            self.start('tags')
            self.said('Hold a tag to the back of the phone', seconds=20)
            assert 'true' in self.neard('Powered') and 'true' in self.neard('Polling')
            self.replay.capture('tags')
        finally:
            self.stop()
        await_value(lambda: self.neard('Powered'), lambda reply: 'false' in reply, seconds=10)
        return dict(reader_on_while_open=True, off_after=True)

    def check(self, name, function):
        started = time.monotonic()
        detail = function()
        self.results[name] = dict(passed=True, seconds=round(time.monotonic()-started, 1), detail=detail)
        print('PASS', name, json.dumps(detail) if detail else '', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--only', nargs='*', default=['music', 'podcasts', 'remote', 'tags'])
    args = parser.parse_args()
    assert os.geteuid() == 0, 'run as root'
    found = list(Path('/run/user').glob('*/tarot-session/control.sock'))
    assert len(found) == 1, found
    password = sys.stdin.readline().rstrip('\n')
    args.output.mkdir(parents=True)
    os.chown(args.output, found[0].stat().st_uid, found[0].stat().st_gid)
    replay = Replay(found[0], args.output.resolve(), password)
    passed, apps = False, None
    try:
        if replay.status()['lock']['idle']['output_off']:
            replay.power.press()
            replay.until(lambda s: not s['lock']['idle']['output_off'])
        if replay.status()['lock']['phase'] != 'Unlocked':
            replay.unlock()
        apps = Apps(replay, args.output)
        for name in args.only:
            apps.check(name, getattr(apps, name))
        passed = True
    finally:
        replay.close()
        (args.output/'result.json').write_text(json.dumps(dict(passed=passed, results=apps and apps.results), indent=2)+'\n')


if __name__ == '__main__':
    main()
