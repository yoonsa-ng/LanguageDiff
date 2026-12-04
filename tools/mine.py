"""Phase 1 miner: scan recordings (keyframes only), OCR the chat area when it changes,
write every OCR'd line to testset/mined/<game>.jsonl.

Usage: python tools/mine.py <video> [<video> ...]
"""
import json, os, subprocess, sys, time
from pathlib import Path
import numpy as np, cv2

FFMPEG = os.path.expandvars(r"%LOCALAPPDATA%\Microsoft\WinGet\Links\ffmpeg.exe")
OUT = Path(__file__).resolve().parents[1] / "testset" / "mined"
# generous search window in 2028x1080 recordings: left part of the screen above the HUD
X0, Y0, W, H = 0, 250, 900, 760
STEP = int(os.environ.get("STEP", "3"))  # use every Nth keyframe (keyframes are 1/s)


def make_ocr(threads=2):
    from rapidocr import RapidOCR
    from rapidocr.utils.typings import LangRec, OCRVersion, ModelType
    return RapidOCR(params={
        "Rec.lang_type": LangRec.LATIN, "Rec.ocr_version": OCRVersion.PPOCRV5,
        "Rec.model_type": ModelType.MOBILE, "Det.ocr_version": OCRVersion.PPOCRV5,
        "Det.model_type": ModelType.MOBILE, "Global.log_level": "error",
        "EngineConfig.onnxruntime.intra_op_num_threads": threads,
    })


def text_mask(img):
    """Pixels that look like LoL chat glyphs: bright, and with a dark pixel within 2px (drop shadow)."""
    b, g, r = img[..., 0].astype(np.int16), img[..., 1].astype(np.int16), img[..., 2].astype(np.int16)
    mx = np.maximum(np.maximum(b, g), r)
    bright = mx > 170
    dark = (mx < 70).astype(np.uint8)
    near_dark = cv2.dilate(dark, np.ones((5, 5), np.uint8)) > 0
    return (bright & near_dark).astype(np.uint8)


def candidate_rows(mask):
    """y-ranges of rows whose text-mask density looks like a chat line starting near the left edge."""
    left = mask[:, :500]
    prof = left.sum(1)
    rows = prof > 12
    return rows


def frames(video):
    cmd = [FFMPEG, "-skip_frame", "nokey", "-i", video, "-fps_mode", "passthrough", "-loglevel", "info",
           "-vf", f"crop={W}:{H}:{X0}:{Y0},showinfo", "-f", "rawvideo", "-pix_fmt", "bgr24", "-"]
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=W * H * 3 * 4)
    import threading, re, queue
    times = queue.Queue()

    def rd():
        for line in p.stderr:
            m = re.search(rb"pts_time:([\d.]+)", line)
            if m:
                times.put(float(m.group(1)))
    threading.Thread(target=rd, daemon=True).start()
    n = W * H * 3
    while True:
        buf = p.stdout.read(n)
        if len(buf) < n:
            break
        try:
            t = times.get(timeout=5)
        except Exception:
            t = -1
        yield t, np.frombuffer(buf, np.uint8).reshape(H, W, 3)
    p.wait()


def mine(video, ocr):
    name = Path(video).stem
    OUT.mkdir(parents=True, exist_ok=True)
    out = OUT / f"{name}.jsonl"
    if out.exists():
        return
    last_mask = None
    n_frames = n_ocr = 0
    t0 = time.time()
    with open(str(out) + ".part", "w", encoding="utf-8") as f:
        for t, img in frames(video):
            n_frames += 1
            if n_frames % STEP:
                continue
            m = text_mask(img)
            rows = candidate_rows(m)
            if rows.sum() < 20:         # < ~two lines of text
                last_mask = None
                continue
            ys = np.where(rows)[0]
            if last_mask is not None:
                diff = np.logical_xor(m, last_mask).sum()
                if diff < 0.08 * max(m.sum(), 1):
                    continue
            last_mask = m
            y_top, y_bot = max(0, ys.min() - 20), min(H, ys.max() + 20)
            crop = img[y_top:y_bot, :700]
            up = cv2.resize(crop, None, fx=2, fy=2, interpolation=cv2.INTER_CUBIC)
            r = ocr(up, use_cls=False)
            n_ocr += 1
            if r.txts:
                for box, txt, sc in zip(r.boxes, r.txts, r.scores):
                    bx = (np.array(box) / 2 + [X0, Y0 + y_top]).round().astype(int)
                    f.write(json.dumps({"video": video, "t": t, "text": txt, "score": round(float(sc), 3),
                                        "x": int(bx[:, 0].min()), "y": int(bx[:, 1].min()),
                                        "w": int(np.ptp(bx[:, 0])), "h": int(np.ptp(bx[:, 1]))},
                                       ensure_ascii=False) + "\n")
    os.replace(str(out) + ".part", out)
    print(f"{name}: frames={n_frames} ocr={n_ocr} {time.time()-t0:.0f}s", flush=True)


if __name__ == "__main__":
    ocr = make_ocr(int(os.environ.get("OCR_THREADS", "2")))
    for v in sys.argv[1:]:
        mine(v, ocr)
