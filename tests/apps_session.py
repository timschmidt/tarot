"""One of Tarot's apps in a nested Tarot at the Jelly Star's size, driven by the names
of its controls. Run through tests/with_xvfb.py with the debug binaries built."""
import json
import os
from pathlib import Path
import time

from device_geometry_replay import DEVICES, Session, programs
from notification_replay import await_value
from x11_replay_input import X11Input


class AppSession:
    def __init__(self, folder, app, device='unihertz-jellystar', arguments=(), **environment):
        self.folder = Path(folder).resolve()
        self.home = self.folder/'home'
        self.home.mkdir(parents=True, exist_ok=True)
        self.report = self.folder/'controls.json'
        self.device = DEVICES[device]
        self.app = app
        # Never the developer's speakers or session services, unless a test brings its own.
        os.environ.update(dict(dict(HOME=str(self.home), TAROT_APPS_REPORT=str(self.report),
                                    XDG_CONFIG_HOME=str(self.home/'.config'), XDG_DATA_HOME=str(self.home/'.local/share'),
                                    XDG_CACHE_HOME=str(self.home/'.cache'), PULSE_SERVER='unix:/nonexistent',
                                    DBUS_SESSION_BUS_ADDRESS='unix:path=/nonexistent'), **environment))
        self.session = Session(self.folder/'session.log', self.device, '--input-method', programs()/'tarot-keyboard',
                               '--', programs()/'tarot-apps', app, *arguments, seconds=300)

    def __enter__(self):
        self.session.__enter__()
        self.mouse = X11Input(self.session.process.pid)
        await_value(self.mouse.find, bool)
        self.card = self.session.until(lambda s: s['cards'], seconds=20)['cards'][0]
        await_value(self.controls, bool, seconds=10)
        time.sleep(.6)
        self.settle()
        self.mouse.focus()
        return self

    def __exit__(self, *error):
        self.mouse.close()
        self.session.__exit__(*error)

    def controls(self):
        try:
            return json.loads(self.report.read_text())
        except (OSError, ValueError):
            return []

    def find(self, name):
        return next((control for control in self.controls() if control['name'] == name), None)

    def touch(self, x, y):
        """In the app's own units; its card starts below the status bar."""
        scale = self.device['scale']
        self.mouse.move(x*scale, (y+32)*scale)
        time.sleep(.05)
        self.mouse.button(True)
        time.sleep(.08)
        self.mouse.button(False)
        time.sleep(.25)

    def tap(self, name):
        control = await_value(lambda: self.find(name), bool, seconds=8)
        self.touch(control['x'], control['y'])

    def type(self, text):
        """With the hardware keyboard: digits and small letters."""
        for character in text:
            self.mouse.key(character)
            time.sleep(.06)
        self.settle()

    def settle(self):
        """Until the controls stay where they are, in the app and on the screen: on a busy
        computer the card or the keyboard may still be opening. A touch goes to what is
        shown at that moment, so it would miss what is still moving."""
        def now():
            status = self.session.status()
            return self.controls(), status and status.get('presentation')
        before = now()
        for _ in range(20):
            time.sleep(.4)
            after = now()
            if after == before and after[1]:
                return
            before = after

    def capture(self, name):
        time.sleep(.5)
        path = self.folder/f'{name}.png'
        path.unlink(missing_ok=True)
        self.session.request('capture', path=str(path))
        self.session.until(lambda s: path.exists() and not s['capture_pending'])
        return path
