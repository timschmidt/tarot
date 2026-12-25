"""Keep a nested session away from the person whose computer runs the test.

A stray tap in the shell must not start one of their applications, and test clients must not
talk on their session bus.
"""
import os


def seclude(output):
    """Changes this process's environment, for the compositor. Returns one for test clients."""
    empty = output/'no-applications'
    empty.mkdir()
    os.environ['DBUS_SESSION_BUS_ADDRESS'] = 'disabled:'
    clients = dict(os.environ, GSETTINGS_BACKEND='memory', GTK_A11Y='none', GTK_USE_PORTAL='0')
    for name in ('DISPLAY', 'WAYLAND_SOCKET'):
        clients.pop(name, None)
    os.environ.update(XDG_DATA_HOME=str(empty), XDG_DATA_DIRS=str(empty))
    return clients
