#!/usr/bin/env python3
"""A Qt application with a menu bar. Reports what is chosen; reads changes from its input."""
import json
import os
import sys

from PyQt6.QtCore import QSocketNotifier, QTimer
from PyQt6.QtGui import QAction, QActionGroup
from PyQt6.QtWidgets import QApplication, QLabel, QMainWindow, QMessageBox

report = open(sys.argv[1], 'x', buffering=1)


def emit(event, **fields):
    report.write(json.dumps(dict(event=event, **fields))+'\n')


app = QApplication(['qt-menu-fixture'])
window = QMainWindow()
window.setWindowTitle('Qt menus')
window.setCentralWidget(QLabel('A Qt application'))
bar = window.menuBar()
file = bar.addMenu('&File')


def add(menu, name, **properties):
    action = QAction(name, window)
    for key, value in properties.items():
        getattr(action, key)(value)
    action.triggered.connect(lambda checked: emit('action', name=action.text().replace('&', ''), checked=checked))
    menu.addAction(action)
    return action


opened = add(file, '&Open', setShortcut='Ctrl+O')
saved = add(file, 'Save', setEnabled=False)
add(file, 'Secret', setVisible=False)
file.addSeparator()
recent = file.addMenu('&Recent')
file.addSeparator()
add(file, 'Close document')


def fill():
    """Only once somebody asks, as many applications do."""
    if not recent.actions():
        add(recent, 'letter.txt')


recent.aboutToShow.connect(fill)
view = bar.addMenu('&View')
add(view, 'Grid', setCheckable=True)
group = QActionGroup(window)
for name in ('Small', 'Large'):
    group.addAction(add(view, name, setCheckable=True, setChecked=name == 'Small'))
about = bar.addMenu('&Help').addAction('About')


def show_about():
    """Blocks inside the choice, as a dialog does."""
    emit('about')
    QTimer.singleShot(1500, lambda: app.activeModalWidget() and app.activeModalWidget().close())
    QMessageBox.information(window, 'About', 'Qt menus')
    emit('about closed')


about.triggered.connect(show_about)


def commands():
    for line in os.read(sys.stdin.fileno(), 4096).decode().split() or ['quit']:
        if line == 'enable':
            saved.setEnabled(True)
        elif line == 'rename':
            opened.setText('Open file')
        elif line == 'huge':
            huge = bar.addMenu('Huge')
            for number in range(1100):
                huge.addAction(f'Row {number}')
        else:
            app.quit()


notifier = QSocketNotifier(sys.stdin.fileno(), QSocketNotifier.Type.Read)
notifier.activated.connect(commands)
window.resize(320, 480)
window.show()
QTimer.singleShot(0, lambda: emit('shown', in_window=bar.isVisible() and bar.height() > 0, native=bar.isNativeMenuBar()))
app.exec()
report.close()
