"""Headless test of manual calibration: simulated drag on the calibration window -> rect in capture pixels
-> chat region found inside it (or trusted as-is when no timestamps are visible)."""
import os, sys, json
os.environ["QT_QPA_PLATFORM"] = "offscreen"
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import cv2, numpy as np
from PySide6.QtCore import QPoint, QRect, Qt
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication
from app.overlay import CalibrationWindow
from app.detect import detect_chat, region_from_rect

app = QApplication(sys.argv)
L = json.loads((ROOT / "testset/labels.json").read_text(encoding="utf-8"))
frame = cv2.imread(str(ROOT / "testset" / L["League_of_Legends_08-22-2026_22-45-18-0_01652"]["png"]))  # 2028x1080
got = []
w = CalibrationWindow(frame, QRect(0, 0, 1014, 540), got.append)   # window at half size (like 200 % DPI)
w.show()
QTest.mousePress(w, Qt.LeftButton, Qt.NoModifier, QPoint(5, 355))
QTest.mouseMove(w, QPoint(200, 430))
QTest.mouseRelease(w, Qt.LeftButton, Qt.NoModifier, QPoint(200, 430))
rect = got[0]
print("calibrated rect (capture pixels):", rect)
assert all(abs(a - b) <= 2 for a, b in zip(rect, (10, 710, 390, 150))), rect
r = detect_chat(frame, search=rect)
print("detected inside rect:", r)
assert r and abs(r.x - 32) <= 3 and abs(r.bottom - 848) <= 12
blank = np.zeros_like(frame)
r2 = detect_chat(blank, search=rect) or region_from_rect(rect, 1080)
print("no text visible -> trusted rect:", r2)
print("calibration test OK")
