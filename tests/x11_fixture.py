#!/usr/bin/env python3
"""Small programs for tests/xwayland_replay.py. Each writes what it sees as JSON lines.

    x11_fixture.py window REPORT     a GTK 3 window that refuses Wayland: menu, dialog, field
    x11_fixture.py wayland REPORT    the same window on Wayland, for comparison
    x11_fixture.py terminal REPORT   inside xterm: the bytes typed and the size of the terminal

`window` reports the place of its controls in the X server's pixels, so that a test can touch them.
"""
import json
import os
import signal
import sys
import termios
import time
import tty


def terminal(record):
    def size(*_):
        columns, lines = os.get_terminal_size()
        record('size', columns=columns, lines=lines)
    signal.signal(signal.SIGWINCH, size)
    old = termios.tcgetattr(0)
    tty.setraw(0)
    try:
        size()
        while data := os.read(0, 64):
            record('bytes', hex=data.hex())
    finally:
        termios.tcsetattr(0, termios.TCSANOW, old)


def window(record, backend='x11'):
    import gi
    gi.require_version('Gtk', '3.0')
    gi.require_version('Gdk', '3.0')
    # Otherwise the import opens a display before a backend can be refused.
    gi.disable_legacy_autoinit()
    from gi.repository import Gdk, GLib
    Gdk.set_allowed_backends(backend)
    GLib.set_prgname('tarot-x11-fixture')
    from gi.repository import Gtk
    assert Gtk.init_check()[0], 'no display'
    Gdk.set_program_class('Tarot-X11-Fixture')
    window = Gtk.Window(title={'x11': 'X11 fixture', 'wayland': 'Wayland fixture'}[backend])
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
    bar = Gtk.MenuBar()
    file, menu = Gtk.MenuItem(label='File'), Gtk.Menu()
    file.set_submenu(menu)
    choose = Gtk.MenuItem(label='Choose me')
    menu.append(Gtk.MenuItem(label='Leave me'))
    menu.append(choose)
    bar.append(file)
    field, button = Gtk.Entry(), Gtk.Button(label='Ask')
    for part in (bar, field, button):
        box.pack_start(part, False, False, 0)
    note = Gtk.Label(label='An X11 program')
    box.pack_end(note, True, True, 0)
    window.add(box)

    def place(widget, name):
        def report(*_):
            inside = widget.get_window()
            if inside is None or not widget.get_mapped():
                return False
            _, x, y = inside.get_origin()
            if name == 'ok':
                # Where the X server puts a dialog is not where Tarot shows it.
                _, left, top = inside.get_toplevel().get_origin()
                x, y = x-left, y-top
            area, scale = widget.get_allocation(), widget.get_scale_factor()
            if widget.get_has_window():
                area.x = area.y = 0
            record('place', name=name, x=(x+area.x+area.width/2)*scale, y=(y+area.y+area.height/2)*scale,
                   width=area.width*scale, height=area.height*scale)
            return False
        widget.connect('map', lambda *_: GLib.timeout_add(250, report))
        widget.connect('size-allocate', lambda *_: GLib.timeout_add(250, report))

    def ask(*_):
        dialog = Gtk.MessageDialog(transient_for=window, modal=True, buttons=Gtk.ButtonsType.OK, text='A question')
        place(dialog.get_widget_for_response(Gtk.ResponseType.OK), 'ok')
        dialog.connect('response', lambda d, answer: (record('answer', value=int(answer)), d.destroy()))
        dialog.show_all()

    def close(*_):
        record('close')
        Gtk.main_quit()

    clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
    clipboard.connect('owner-change', lambda *_: clipboard.request_text(lambda _c, text: record('clipboard', text=text)))
    menu.connect('show', lambda *_: record('menu', open=True))
    menu.connect('hide', lambda *_: record('menu', open=False))
    choose.connect('activate', lambda *_: record('chosen'))
    button.connect('clicked', ask)
    field.connect('changed', lambda *_: record('text', value=field.get_text()))
    window.connect('focus-in-event', lambda *_: record('focus', value=True) or False)
    window.connect('focus-out-event', lambda *_: record('focus', value=False) or False)
    window.connect('key-press-event', lambda *_: record('key') or False)
    window.connect('motion-notify-event', lambda *_: record('motion') or False)
    window.connect('button-press-event', lambda *_: record('button') or False)
    window.add_events(Gdk.EventMask.POINTER_MOTION_MASK | Gdk.EventMask.BUTTON_PRESS_MASK)
    window.connect('configure-event', lambda _w, event: record(
        'size', width=event.width*window.get_scale_factor(), height=event.height*window.get_scale_factor()) or False)
    window.connect('delete-event', close)
    for widget, name in ((file, 'file'), (choose, 'choose'), (field, 'field'), (button, 'ask')):
        place(widget, name)
    record('display', name=type(Gdk.Display.get_default()).__name__, scale=window.get_scale_factor(),
           dpi=Gtk.Settings.get_default().get_property('gtk-xft-dpi')/1024)
    window.show_all()
    field.grab_focus()
    # The test asks for a copy by creating this file; its own clipboard tool may not have the focus.
    asked = sys.argv[2]+'.copy'

    def copy():
        if os.path.exists(asked):
            os.unlink(asked)
            field.select_region(0, -1)
            field.copy_clipboard()
            record('copied')
        return True
    GLib.timeout_add(200, copy)
    Gtk.main()


def main():
    report = open(sys.argv[2], 'a', buffering=1)

    def record(event, **fields):
        report.write(json.dumps(dict(event=event, time=time.monotonic(), **fields))+'\n')
    record('start', pid=os.getpid(), session={key: os.environ.get(key) for key in (
        'DISPLAY', 'WAYLAND_DISPLAY', 'GDK_BACKEND', 'QT_QPA_PLATFORM', 'SDL_VIDEODRIVER')})
    {'window': window, 'terminal': terminal, 'wayland': lambda record: window(record, 'wayland')}[sys.argv[1]](record)


if __name__ == '__main__':
    main()
