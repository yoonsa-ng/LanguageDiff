"""Re-OCR each test frame's chat area at several scales and keep, per line, the read that best
fits a known template (falls back to highest confidence). Produces draft labels for manual review.
Usage: python tools/relabel.py"""
import json, sys
from pathlib import Path
import cv2, numpy as np
sys.path.insert(0, str(Path(__file__).parent))
from mine import make_ocr  # noqa
from formats import canon, classify, TS  # noqa

ROOT = Path(__file__).resolve().parents[1] / "testset"
labels = json.loads((ROOT / "labels.json").read_text(encoding="utf-8"))
ocr = make_ocr(8)


def read_lines(crop, scale):
    up = cv2.resize(crop, None, fx=scale, fy=scale, interpolation=cv2.INTER_CUBIC)
    r = ocr(up, use_cls=False)
    frags = []
    for box, t, s in zip(r.boxes if r.txts else [], r.txts or [], r.scores or []):
        b = np.array(box) / scale
        frags.append(dict(x=b[:, 0].min(), y=b[:, 1].min(), w=np.ptp(b[:, 0]), h=np.ptp(b[:, 1]), text=t, score=s))
    frags.sort(key=lambda d: d["y"] + d["h"] / 2)
    rows = []
    for d in frags:
        cy = d["y"] + d["h"] / 2
        if rows and abs(rows[-1][0] - cy) < max(4, 0.45 * d["h"]):
            rows[-1][1].append(d)
        else:
            rows.append([cy, [d]])
    out = []
    for cy, fs in rows:
        fs.sort(key=lambda d: d["x"])
        out.append(dict(cy=cy, x=fs[0]["x"], y=min(f["y"] for f in fs), h=max(f["h"] for f in fs),
                        w=fs[-1]["x"] + fs[-1]["w"] - fs[0]["x"],
                        text=" ".join(f["text"] for f in fs), score=min(f["score"] for f in fs)))
    return out


def fit(text):
    c, _ = classify(canon(text))
    return (c != "other") + (TS.match(text) is not None)


for fid, L in labels.items():
    if L.get("reviewed"):
        continue
    img = cv2.imread(str(ROOT / L["png"]))
    x, y, w, h = L["chat_rect"]
    x0, y0 = max(0, x - 10), max(0, y - 30)
    crop = img[y0:y + h + 10, x0:x0 + 760]
    variants = [read_lines(crop, s) for s in (2, 3, 4)]
    base = max(variants, key=len)
    lines = []
    for row in base:
        cands = [row]
        for v in variants:
            for r2 in v:
                if abs(r2["cy"] - row["cy"]) < 5 and r2 is not row:
                    cands.append(r2)
        best = max(cands, key=lambda r: (fit(r["text"]), r["score"]))
        if best["x"] > 200 or best["score"] < 0.5:
            continue
        text = canon(best["text"])
        cls, info = classify(text)
        lines.append(dict(text=text, cls=cls, info=info, x=int(best["x"] + x0), y=int(best["y"] + y0),
                          w=int(best["w"]), h=int(best["h"])))
    if lines:
        L["lines"] = lines
        L["chat_rect"] = [min(l["x"] for l in lines) - 6, min(l["y"] for l in lines) - 6,
                          max(l["x"] + l["w"] for l in lines) - min(l["x"] for l in lines) + 12,
                          max(l["y"] + l["h"] for l in lines) - min(l["y"] for l in lines) + 12]
    print(fid, len(lines), flush=True)
(ROOT / "labels.json").write_text(json.dumps(labels, indent=1, ensure_ascii=False), encoding="utf-8")
