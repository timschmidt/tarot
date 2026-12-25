"""A private desktop for the portal replays: two D-Bus daemons, a stand-in for logind and
the real xdg-desktop-portal of this computer. Nothing of the user's own session is used."""
import os
from pathlib import Path
import select
import subprocess
import threading

import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib

ROOT = Path(__file__).resolve().parent.parent
DESKTOP, OBJECT = 'org.freedesktop.portal.Desktop', '/org/freedesktop/portal/desktop'
PORTAL = 'org.freedesktop.portal.'
LIBEXEC = Path('/usr/libexec')
CONFIG = '''<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><auth>EXTERNAL</auth>{services}
<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy></busconfig>'''
LOGIN = '''<node><interface name="org.freedesktop.login1.Manager"><method name="Inhibit">
<arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
<arg type="h" direction="out"/></method></interface></node>'''


def connect(address):
    flags = Gio.DBusConnectionFlags
    return Gio.DBusConnection.new_for_address_sync(address, flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION)


class Desk:
    def __init__(self, folder):
        self.folder, self.children, self.logs = folder, [], []
        self.home, self.runtime = folder/'home', folder/'run'
        for path in (self.home, self.runtime):
            path.mkdir(mode=0o700, parents=True, exist_ok=True)
        services = folder/'services'
        services.mkdir()
        for name, program in (('org.freedesktop.impl.portal.PermissionStore', 'xdg-permission-store'),
                              ('org.freedesktop.portal.Documents', 'xdg-document-portal')):
            (services/f'{name}.service').write_text(f'[D-BUS Service]\nName={name}\nExec={LIBEXEC/program}\n')
        self.environment = dict(HOME=str(self.home), XDG_RUNTIME_DIR=str(self.runtime), XDG_CONFIG_HOME=str(self.home/'.config'),
                                XDG_DATA_HOME=str(self.home/'.local/share'), XDG_CACHE_HOME=str(self.home/'.cache'),
                                XDG_STATE_HOME=str(self.home/'.local/state'), XDG_CURRENT_DESKTOP='Tarot',
                                XDG_DATA_DIRS=str(folder/'share'), PULSE_SERVER='unix:/nonexistent', GSETTINGS_BACKEND='memory',
                                GTK_A11Y='none', GSETTINGS_SCHEMA_DIR='/usr/share/glib-2.0/schemas')
        for name in ('WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'DBUS_STARTER_ADDRESS', 'GTK_USE_PORTAL'):
            os.environ.pop(name, None)
        os.environ.update(self.environment)
        self.bus = self.daemon('session', f'<servicedir>{services}</servicedir>')
        self.system = self.daemon('system', '')
        os.environ.update(DBUS_SESSION_BUS_ADDRESS=self.bus, DBUS_SYSTEM_BUS_ADDRESS=self.system)
        self.inhibitors = {}
        threading.Thread(target=self.logind, daemon=True).start()

    def start(self, name, *command, **options):
        log = (self.folder/f'{name}.log').open('a')
        self.logs.append(log)
        child = subprocess.Popen([str(part) for part in command], stderr=log, **dict(dict(stdout=log), **options))
        self.children.append(child)
        return child

    def daemon(self, name, services):
        config = self.folder/f'{name}.conf'
        config.write_text(CONFIG.format(services=services))
        child = self.start(name, 'dbus-daemon', f'--config-file={config}', '--print-address', '--nofork',
                           stdout=subprocess.PIPE, text=True)
        return child.stdout.readline().strip()

    def frontend(self):
        """The real xdg-desktop-portal with the files that Tarot installs."""
        env = dict(os.environ, XDG_DESKTOP_PORTAL_DIR=str(ROOT/'packaging/portal'))
        return self.start('frontend', LIBEXEC/'xdg-desktop-portal', '--verbose', env=env)

    def logind(self):
        context = GLib.MainContext.new()
        context.push_thread_default()
        bus = connect(self.system)

        def call(_bus, _sender, _path, _interface, _method, parameters, invocation):
            read, write = os.pipe()
            files = Gio.UnixFDList.new()
            files.append(write)
            os.close(write)
            self.inhibitors[read] = parameters.unpack()
            invocation.return_value_with_unix_fd_list(GLib.Variant('(h)', (0,)), files)

        node = Gio.DBusNodeInfo.new_for_xml(LOGIN)
        bus.register_object('/org/freedesktop/login1', node.interfaces[0], call, None, None)
        bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'RequestName',
                      GLib.Variant('(su)', ('org.freedesktop.login1', 4)), None, 0, -1, None)
        GLib.MainLoop.new(context, False).run()

    def held(self):
        """The inhibitors whose holder still has them."""
        poll = select.poll()
        for fd in self.inhibitors:
            poll.register(fd, 0)
        released = {fd for fd, _ in poll.poll(0)}
        return [what for fd, what in self.inhibitors.items() if fd not in released]

    def close(self):
        for child in reversed(self.children):
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
        for log in self.logs:
            log.close()
        subprocess.run(['fusermount3', '-u', '-q', '-z', str(self.runtime/'doc')], check=False, stderr=subprocess.DEVNULL)


class Client:
    """One program that asks the portal, known to it as `app`."""

    def __init__(self, address, app=None):
        self.context = GLib.MainContext.new()
        self.bus = connect(address)
        self.count = 0
        if app:
            self.call('org.freedesktop.host.portal.Registry', 'Register', GLib.Variant('(sa{sv})', (app, {})))

    def call(self, interface, method, parameters, name=DESKTOP, path=OBJECT):
        return self.bus.call_sync(name, path, interface, method, parameters, None, 0, 20000, None)

    def ask(self, interface, method, kind, *arguments, **options):
        """Send a request. The result is filled in when the person has answered."""
        self.count += 1
        token = f'replay{self.count}'
        sender = self.bus.get_unique_name()[1:].replace('.', '_')
        request = Request(self, f'{OBJECT}/request/{sender}/{token}')
        options['handle_token'] = GLib.Variant('s', token)
        self.call(PORTAL+interface, method, GLib.Variant(f'({kind}a{{sv}})', (*arguments, options)))
        return request

    def subscribe(self, interface, signal, path, heard):
        """Signals arrive in `turn`, for this client alone."""
        self.context.push_thread_default()
        self.bus.signal_subscribe(DESKTOP, interface, signal, path, None, 0, lambda *signal: heard(signal[5].unpack()))
        self.context.pop_thread_default()

    def turn(self):
        while self.context.iteration(False):
            pass

    def close(self):
        self.bus.close_sync(None)


class Request:
    def __init__(self, client, path):
        self.client, self.path, self.result = client, path, None
        client.subscribe('org.freedesktop.portal.Request', 'Response', path, self.heard)

    def heard(self, result):
        self.result = result

    def answer(self):
        self.client.turn()
        return self.result

    def close(self):
        self.client.call('org.freedesktop.portal.Request', 'Close', None, path=self.path)
