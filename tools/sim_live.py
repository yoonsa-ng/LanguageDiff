"""Replay a recording through the full live pipeline (detect -> OCR -> classify -> dedupe -> translate ->
timers) at N frames per second, as the live app would see it. Prints what the overlay would show.
  python tools/sim_live.py <video.mp4> <start_s> <dur_s> [fps]"""
import subprocess, sys, time, json
from pathlib import Path
import numpy as np
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from app.detect import detect_chat  # noqa
from app.pipeline import read_chat  # noqa
from app.dedupe import LineTracker  # noqa
from app.translate import Translator  # noqa
from app.timers import Timers, fmt  # noqa

video, start, dur = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
fps = float(sys.argv[4]) if len(sys.argv) > 4 else 1.0
W, H = 2028, 1080
ff = Path.home() / "AppData/Local/Microsoft/WinGet/Links/ffmpeg.exe"
p = subprocess.Popen([str(ff), "-ss", str(start), "-i", video, "-t", str(dur), "-vf", f"fps={fps}", "-f", "rawvideo",
                      "-pix_fmt", "bgr24", "-loglevel", "error", "-"], stdout=subprocess.PIPE)
sim_t = [0.0]
timers = Timers(clock=lambda: sim_t[0])
tracker = LineTracker(clock=lambda: sim_t[0])
tr = Translator()
region = None
emitted = []
read_times = []
i = 0
while True:
    buf = p.stdout.read(W * H * 3)
    if len(buf) < W * H * 3:
        break
    frame = np.frombuffer(buf, np.uint8).reshape(H, W, 3)
    sim_t[0] = i / fps
    vt = start + i / fps
    i += 1
    if region is None:
        region = detect_chat(frame)
        if region is None:
            continue
        tracker.pitch = region.pitch
        print(f"[{vt:7.1f}] chat detected x={region.x} bottom={region.bottom} pitch={region.pitch:.1f}")
    t = time.time()
    lines = read_chat(frame, region)
    read_times.append(time.time() - t)
    for ln in tracker.update(lines):
        rec = dict(vt=round(vt, 1), cls=ln["cls"], text=ln["text"])
        if ln["cls"] == "player":
            out, did = tr.translate(ln["info"]["msg"])
            rec["shown"] = f'{ln["info"]["name"]}: {out}' + ("" if did else "  (en)")
        elif ln["cls"] == "ping_spell":
            started = timers.start(ln["info"]["champ"], ln["info"]["spell"])
            rec["timer"] = "started" if started else "dup-ignored"
        emitted.append(rec)
        print(f"[{vt:7.1f}] {ln['cls']:10s} {ln['text']}" + (f"\n{'':10s}=> {rec['shown']}" if "shown" in rec else "")
              + (f"  [timer {rec['timer']}]" if "timer" in rec else ""), flush=True)
    tv = timers.view()
    if tv and i % 15 == 0:
        print(f"{'':10s}timers: " + " | ".join(f"{c} {lab} {fmt(r)}{'*' if st == 'done' else ''}" for c, _, lab, r, st in tv))
print(json.dumps({"frames": i, "emitted": len(emitted), "read_s_avg": round(sum(read_times) / max(1, len(read_times)), 2)}))
