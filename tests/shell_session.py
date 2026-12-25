"""The shell itself in a nested Tarot at the Jelly Star's size, with a private home and
only the applications a test installs. Run through tests/with_xvfb.py."""
import json
import os
from pathlib import Path
import time

from device_geometry_replay import DEVICES, Session, programs
from notification_replay import await_value
from x11_replay_input import X11Input

ROOT = Path(__file__).resolve().parent.parent


class ShellSession:
    def __init__(self, folder, *arguments, apps=(), device='unihertz-jellystar', seconds=240, **environment):
        self.folder = Path(folder).resolve()
        self.home = self.folder/'home'
        self.data = self.home/'.local/share'
        self.applications = self.data/'applications'
        self.report = self.folder/'controls.json'
        self.device = DEVICES[device]
        self.scale = self.device['scale']
        self.width = self.device['width']/self.scale
        self.height = self.device['height']/self.scale
        programs_folder = self.folder/'bin'
        for path in (self.applications, self.folder/'empty', programs_folder):
            path.mkdir(parents=True, exist_ok=True)
        # Tarot's own apps, under the names that their desktop entries start.
        for app in apps:
            (programs_folder/f'tarot-{app}').symlink_to(programs()/'tarot-apps')
            entry = f'org.tarot.{app.capitalize()}.desktop'
            (self.applications/entry).write_text((ROOT/'packaging/apps'/entry).read_text())
        os.environ.update(dict(dict(
            HOME=str(self.home), TAROT_APPS_REPORT=str(self.report), PATH=f'{programs_folder}:/usr/bin:/bin',
            XDG_CONFIG_HOME=str(self.home/'.config'), XDG_DATA_HOME=str(self.data), XDG_DATA_DIRS=str(self.folder/'empty'),
            XDG_CACHE_HOME=str(self.home/'.cache'), PULSE_SERVER='unix:/nonexistent',
            DBUS_SESSION_BUS_ADDRESS='unix:path=/nonexistent'), **environment))
        self.session = Session(self.folder/'session.log', self.device, *arguments, seconds=seconds)

    def install(self, name, text):
        path = self.applications/name
        path.write_text(text)
        return path

    def __enter__(self):
        self.session.__enter__()
        self.mouse = X11Input(self.session.process.pid)
        await_value(self.mouse.find, bool)
        self.mouse.move(self.device['width']/2, self.device['height']/2)
        self.mouse.focus()
        return self

    def __exit__(self, *error):
        self.mouse.close()
        self.session.__exit__(*error)

    def request(self, command, **fields):
        # A computer that builds elsewhere at the same time can be too slow for one answer.
        for attempt in range(6):
            try:
                return self.session.request(command, **fields)
            except AssertionError as error:
                if command != 'status' or attempt == 5 or 'timed out' not in str(error):
                    raise

    def status(self):
        return self.request('status')

    def until(self, condition, seconds=15):
        return await_value(self.status, condition, seconds=seconds)

    def tap(self, x, y):
        """In the shell's own units."""
        self.mouse.move(x*self.scale, y*self.scale)
        time.sleep(.06)
        self.mouse.button(True)
        time.sleep(.08)
        self.mouse.button(False)
        time.sleep(.15)

    def type(self, text):
        """Digits, spaces and small letters."""
        for character in text:
            self.mouse.key(character)
            time.sleep(.05)

    def search(self, text):
        """Just Type from Home, with these words."""
        self.request('home')
        self.until(lambda s: s['view'] == 'Home' and not s['just_type']['active'])
        self.type(text)
        return self.until(lambda s: s['launcher_query'] == text)

    def controls(self):
        """What the application in front shows."""
        try:
            return {control['name']: control for control in json.loads(self.report.read_text())}
        except (OSError, ValueError):
            return {}

    def capture(self, name, wait=.5):
        time.sleep(wait)
        path = self.folder/f'{name}.png'
        path.unlink(missing_ok=True)
        self.request('capture', path=str(path))
        self.until(lambda s: path.exists() and not s['capture_pending'])
        return path
