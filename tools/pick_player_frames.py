"""Pick frames rich in typed chat from mined games not yet in the hand-verified set and extract them."""
import sys, glob, json, collections, subprocess
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT)); sys.path.insert(0, str(ROOT / "tools"))
from lines import rebuild
from app.classify import canon, classify
FF = str(Path.home() / "AppData/Local/Microsoft/WinGet/Links/ffmpeg.exe")
gt = json.loads((ROOT / "testset/gt_manual.json").read_text(encoding="utf-8"))
have = {k.rsplit("_", 1)[0].replace("_", " ") for k in gt}
games = sys.argv[1:]
labels = json.loads((ROOT / "testset/labels.json").read_text(encoding="utf-8"))
for g in games:
    f = ROOT / "testset/mined" / f"{g}.jsonl"
    per_t = collections.defaultdict(list)
    vid = None
    for ln in rebuild(str(f)):
        vid = ln["video"]
        c, i = classify(canon(ln["text"]))
        per_t[ln["t"]].append((c, i.get("scope")))
    best = sorted(per_t, key=lambda t: -sum(bool(c == "player" and s) for c, s in per_t[t]))
    picks = []
    for t in best:
        if all(abs(t - p) > 90 for p in picks):
            picks.append(t)
        if len(picks) == 2:
            break
    for t in picks:
        fid = f"{g.replace(' ', '_')}_{int(t):05d}"
        png = ROOT / "testset/frames" / f"{fid}.png"
        subprocess.run([FF, "-y", "-loglevel", "error", "-ss", str(t), "-i", vid, "-frames:v", "1", str(png)], check=True)
        labels[fid] = dict(video=vid, t=t, png=f"frames/{fid}.png", chat_rect=None, lines=[], reviewed=False)
        print(fid, sum(c == "player" for c, _ in per_t[t]))
(ROOT / "testset/labels.json").write_text(json.dumps(labels, indent=1, ensure_ascii=False), encoding="utf-8")
