#!/usr/bin/env python3
"""A plain Qt 6 window with a dialog, for protocols_replay.py. Reports the frames Qt draws."""
import json
import sys

from PyQt6.QtCore import QTimer
from PyQt6.QtWidgets import QApplication, QDialog, QLabel

app = QApplication(['title-bar-client'])
report = open(sys.argv[1], 'a', buffering=1)
window, dialog = QLabel('Plain window'), None


def margins(widget):
    frame = widget.windowHandle().frameMargins()
    return frame.left()+frame.top()+frame.right()+frame.bottom(), frame.top()


def show_dialog():
    global dialog
    dialog = QDialog(window)
    dialog.setWindowTitle('Dialog')
    dialog.resize(180, 100)
    dialog.show()
    QTimer.singleShot(1000, lambda: report.write(json.dumps(dict(window=margins(window), dialog=margins(dialog)))+'\n'))


window.show()
QTimer.singleShot(1000, show_dialog)
app.exec()
