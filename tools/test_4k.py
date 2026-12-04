"""Simulate this PC's 7680x2160 monitor: a recording frame upscaled to 4056x2160 and placed in the middle of
a 7680x2160 screen (game window not filling an ultrawide). Checks detection + reading at 4K text size."""
import sys, json, time
from pathlib import Path
import cv2, numpy as np
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from app.detect import detect_chat
from app.pipeline import read_crop
L = json.loads((ROOT / "testset/labels.json").read_text(encoding="utf-8"))
ok = 0
fids = ["League_of_Legends_08-22-2026_22-45-18-0_01652", "League_of_Legends_11-08-2026_8-24-13-0_01496",
        "League_of_Legends_08-11-2025_17-36-55-0_01250"]
for offset in (0, 1812, 3624):
    for fid in fids:
        f = cv2.imread(str(ROOT / "testset" / L[fid]["png"]))
        screen = np.zeros((2160, 7680, 3), np.uint8)
        screen[:, offset:offset + 4056] = cv2.resize(f, (4056, 2160), interpolation=cv2.INTER_CUBIC)
        t = time.time(); r = detect_chat(screen); dt = time.time() - t
        if r is None:
            print("NO DETECT", offset, fid[-30:]); continue
        x, y, w, h = r.rect()
        scale = min(4.0, max(1.0, 33.0 / r.pitch))
        t = time.time(); lines = read_crop(screen[y:y + h, x:x + w], r, x, y, scale=scale); rt = time.time() - t
        good = sum(1 for l in lines if l["cls"] != "other")
        ok += 1
        print(f"offset {offset} {fid[-30:]} x={r.x} bottom={r.bottom} pitch={r.pitch:.1f} detect {dt:.1f}s read {rt:.2f}s "
              f"lines {len(lines)} parsed {good}; last: {lines[-1]['text'] if lines else '-'}")
print("detected", ok, "of", 3 * len(fids))
