"""A home folder and a folder of installed apps for a nested Tarot: Tarot's own apps,
started from its launcher as on a phone, away from the developer's files and services."""
import os
from pathlib import Path

from device_geometry_replay import programs

APPS = ('music', 'podcasts', 'phone', 'messages', 'contacts', 'radio', 'remote')


def prepare(folder):
    """Sets this process's environment, which the session and its apps inherit."""
    root, home, share, commands = Path(__file__).resolve().parent.parent, folder/'home', folder/'share', folder/'bin'
    for path in (home, share/'applications', commands):
        path.mkdir(parents=True, exist_ok=True)
    for entry in (root/'packaging/apps').glob('*.desktop'):
        app = entry.name.split('.')[2].lower()
        if app in APPS:
            (share/'applications'/entry.name).write_text(entry.read_text())
            (commands/f'tarot-{app}').symlink_to(programs()/'tarot-apps')
    os.environ.update(HOME=str(home), XDG_CONFIG_HOME=str(home/'.config'), XDG_DATA_HOME=str(home/'.local/share'),
                      XDG_CACHE_HOME=str(home/'.cache'), XDG_STATE_HOME=str(home/'.local/state'),
                      XDG_DATA_DIRS=str(share), PATH=f'{commands}:{os.environ["PATH"]}', PULSE_SERVER='unix:/nonexistent')
