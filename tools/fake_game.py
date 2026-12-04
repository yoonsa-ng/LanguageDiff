"""Stand-in for the game when testing live capture: plays a recording in a borderless window at the
bottom-left of the monitor at native pixel size (physical pixels, no DPI scaling).
  python tools/fake_game.py <video> <start_s> <seconds>"""
import os
import sys
os.environ["QT_ENABLE_HIGHDPI_SCALING"] = "0"
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QImage, QPixmap
from PySide6.QtWidgets import QApplication, QLabel
from app.capture import VideoSource

video, start, secs = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
app = QApplication(sys.argv)
src = VideoSource(video, start, fps=8)
W, H = src.size
lab = QLabel(None, Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool)
geo = app.primaryScreen().geometry()
lab.setGeometry(0, geo.height() - H, W, H)


def show():
    f = src.grab()[:, :, ::-1].copy()
    lab.setPixmap(QPixmap.fromImage(QImage(f.data, W, H, 3 * W, QImage.Format_RGB888).copy()))


t = QTimer(interval=125, timeout=show)
t.start()
show()
lab.show()
QTimer.singleShot(int(secs * 1000), app.quit)
app.exec()
