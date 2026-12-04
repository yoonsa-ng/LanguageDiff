"""Rebuild whole chat lines from mined OCR fragments (group by frame + row, sort by x)."""
import json, re, sys
from pathlib import Path
from collections import defaultdict


def rebuild(jsonl):
    frames = defaultdict(list)
    for l in open(jsonl, encoding="utf-8"):
        d = json.loads(l)
        frames[(d["video"], d["t"])].append(d)
    for (video, t), frags in frames.items():
        frags.sort(key=lambda d: d["y"] + d["h"] / 2)
        rows = []
        for d in frags:
            cy = d["y"] + d["h"] / 2
            if rows and abs(rows[-1]["cy"] - cy) < max(5, 0.45 * d["h"]):
                rows[-1]["f"].append(d)
            else:
                rows.append({"cy": cy, "f": [d]})
        for r in rows:
            f = sorted(r["f"], key=lambda d: d["x"])
            # stop joining at a big horizontal gap (separate UI text further right)
            line = [f[0]]
            for d in f[1:]:
                prev = line[-1]
                if d["x"] - (prev["x"] + prev["w"]) > 3 * max(prev["h"], 10):
                    break
                line.append(d)
            yield {"video": video, "t": t, "x": line[0]["x"], "y": min(d["y"] for d in line),
                   "h": max(d["h"] for d in line),
                   "text": " ".join(d["text"] for d in line),
                   "score": min(d["score"] for d in line)}


TS = re.compile(r"^\s*\[?(\d{1,2})[:.;,](\d{2})\]?\s+")

if __name__ == "__main__":
    for p in sys.argv[1:]:
        for ln in rebuild(p):
            print(json.dumps(ln, ensure_ascii=False))
