"""Render review sheets: chat crop (top, 2x) + draft labels (below) so labels can be checked by eye.
Usage: python tools/review.py <out_dir> [ids...]"""
import json, sys
from pathlib import Path
import cv2, numpy as np

ROOT = Path(__file__).resolve().parents[1] / "testset"
COL = {"player": (80, 255, 80), "ping_spell": (60, 60, 255), "ping": (255, 200, 80), "system": (0, 200, 255), "other": (160, 160, 160)}
labels = json.loads((ROOT / "labels.json").read_text(encoding="utf-8"))
out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
for fid in (sys.argv[2:] or list(labels)):
    L = labels[fid]
    img = cv2.imread(str(ROOT / L["png"]))
    x, y, w, h = L["chat_rect"]
    crop = cv2.resize(img[y:y + h, x:x + w], None, fx=2, fy=2, interpolation=cv2.INTER_CUBIC)[:, :1300]
    W = 1300
    panel = np.zeros((crop.shape[0] + 26 * len(L["lines"]) + 20, W, 3), np.uint8)
    panel[:crop.shape[0], :crop.shape[1]] = crop
    for i, ln in enumerate(L["lines"]):
        txt = f'{i:2d} {ln["cls"]:10s} {ln["text"]}'.encode("ascii", "replace").decode()
        cv2.putText(panel, txt, (5, crop.shape[0] + 22 + 26 * i), cv2.FONT_HERSHEY_SIMPLEX, 0.6, COL.get(ln["cls"], (255, 255, 255)), 1)
    cv2.imwrite(str(out / f"{fid}.png"), panel)
print("ok")
