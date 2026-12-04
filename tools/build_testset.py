"""Phase 1: build the labeled test set from mined OCR data.

For every mined game we pick frames where the chat is visible, extract the full-resolution
frame with ffmpeg and auto-label it:
  * chat_rect  - union box of the chat lines OCR found in that frame (+ small margin)
  * lines      - one entry per chat line, top to bottom. Text is the CONSENSUS of every OCR read
                 of that same line across the ~20 s window around the frame (majority vote on
                 normalized text), so single-frame misreads do not become labels.
  * cls        - auto class (player / system / ping_spell / ping) from tools/formats.py
Auto labels are then reviewed by hand (tools/review.py renders crops + labels side by side);
reviewed frames get "reviewed": true.

Usage: python tools/build_testset.py [frames_per_game]
"""
import json, os, re, subprocess, sys
from collections import Counter, defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from lines import rebuild, TS  # noqa
from formats import classify, canon  # noqa

ROOT = Path(__file__).resolve().parents[1] / "testset"
FFMPEG = os.path.expandvars(r"%LOCALAPPDATA%\Microsoft\WinGet\Links\ffmpeg.exe")
PER_GAME = int(sys.argv[1]) if len(sys.argv) > 1 else 3


def key_of(text):
    """identity of a chat line across frames: its timestamp + first letters of the canonical body"""
    m = TS.match(text)
    body = canon(TS.sub("", text))
    return ((m.group(1) + ":" + m.group(2)) if m else "--", re.sub(r"[^a-z]", "", body.lower())[:10])


def main():
    (ROOT / "frames").mkdir(parents=True, exist_ok=True)
    labels = {}
    lp = ROOT / "labels.json"
    if lp.exists():
        labels = json.loads(lp.read_text(encoding="utf-8"))
    for jl in sorted((ROOT / "mined").glob("*.jsonl")):
        rows = [r for r in rebuild(jl) if r["x"] < 160 and r["score"] > 0.6]
        by_t = defaultdict(list)
        for r in rows:
            by_t[r["t"]].append(r)
        votes = defaultdict(Counter)
        for r in rows:
            votes[key_of(r["text"])][canon(r["text"])] += 1
        # candidate frames: >=4 timestamped lines, score by number + variety of classes
        cands = []
        for t, rs in by_t.items():
            rs.sort(key=lambda r: r["y"])
            ts_lines = [r for r in rs if TS.match(r["text"])]
            if len(ts_lines) < 4:
                continue
            classes = {classify(canon(r["text"]))[0] for r in rs}
            cands.append((len(classes) * 10 + len(ts_lines), t))
        cands.sort(reverse=True)
        picked = []
        for _, t in cands:
            if all(abs(t - p) > 60 for p in picked):
                picked.append(t)
            if len(picked) >= PER_GAME:
                break
        video = rows[0]["video"] if rows else None
        for t in picked:
            fid = f"{jl.stem}_{int(t):05d}".replace(" ", "_")
            if fid in labels:
                continue
            png = ROOT / "frames" / f"{fid}.png"
            if not png.exists():
                subprocess.run([FFMPEG, "-v", "error", "-y", "-ss", str(t), "-i", video,
                                "-frames:v", "1", str(png)], check=True)
            rs = sorted(by_t[t], key=lambda r: r["y"])
            lines = []
            for r in rs:
                v = votes[key_of(r["text"])]
                text = v.most_common(1)[0][0] if v else canon(r["text"])
                cls, info = classify(text)
                lines.append({"text": text, "cls": cls, "info": info, "y": r["y"], "x": r["x"], "h": r["h"]})
            xs = [l["x"] for l in lines]
            x0 = max(0, min(xs) - 8)
            y0 = max(0, min(l["y"] for l in lines) - 8)
            y1 = max(l["y"] + l["h"] for l in lines) + 8
            labels[fid] = {"video": video, "t": t, "png": f"frames/{fid}.png",
                           "chat_rect": [x0, y0, 620, y1 - y0], "lines": lines, "reviewed": False}
            print(fid, len(lines), "lines", flush=True)
    lp.write_text(json.dumps(labels, indent=1, ensure_ascii=False), encoding="utf-8")
    print("total frames", len(labels))


if __name__ == "__main__":
    main()
