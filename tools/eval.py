"""Evaluate the offline pipeline on the test set.
  python tools/eval.py [--scale 3] [--mode raw|iso] [--out report.json]
Metrics
  detection   : chat region found and its left edge/bottom match the labelled chat rect (all 30 frames)
  line recall : hand-verified GT lines that were read (fuzzy-aligned, similarity >= 60)
  char acc    : 1 - character error rate over aligned lines (whole line incl. timestamp)
  class acc   : 3-class (player / ping_spell / dropped) accuracy over all GT lines; a GT line that was not
                read counts as 'dropped'
  timers      : ping_spell GT lines whose champion+spell were extracted exactly; false timers = predicted
                ping_spell lines with no matching GT ping_spell
  player CER  : character error rate of the message body of GT player lines (what gets translated)
"""
import argparse, json, sys, time
from pathlib import Path
import cv2
from rapidfuzz import fuzz
from rapidfuzz.distance import Levenshtein

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from app.detect import detect_chat  # noqa
from app.pipeline import read_chat  # noqa
from app.classify import classify, canon, cls3  # noqa

ap = argparse.ArgumentParser()
ap.add_argument("--scale", type=float, default=3)
ap.add_argument("--mode", default="raw")
ap.add_argument("--threads", type=int, default=8)
ap.add_argument("--out")
ap.add_argument("--gt", default="gt_manual,gt_player", help="comma-separated GT files in testset/")
ap.add_argument("-v", action="store_true")
ap.add_argument("--reuse", action="store_true", help="reuse cached raw OCR, only re-run canon+classify")
ap.add_argument("--verbose-miss", action="store_true", help="print GT chat lines not read as chat")
a = ap.parse_args()

labels = json.loads((ROOT / "testset/labels.json").read_text(encoding="utf-8"))
gt = {}
for name in a.gt.split(","):
    g = json.loads((ROOT / f"testset/{name}.json").read_text(encoding="utf-8"))
    g.pop("_doc", None)
    gt.update(g)


def merge_wrapped(lines):
    out = []
    for c, t in lines:
        if t.startswith("~ "):
            continue  # standalone line without timestamp (dropped by design)
        if out and not t[:1].isdigit():
            out[-1][1] += " " + t
        else:
            out.append([c, t])
    return out


def align(g, p):
    """Needleman-Wunsch style alignment keeping order. Returns list of (gi, pi)."""
    n, m = len(g), len(p)
    S = [[0.0] * (m + 1) for _ in range(n + 1)]
    for i in range(1, n + 1):
        for j in range(1, m + 1):
            s = fuzz.ratio(g[i - 1], p[j - 1])
            S[i][j] = max(S[i - 1][j], S[i][j - 1], S[i - 1][j - 1] + (s if s >= 60 else -1e9))
    i, j, pairs = n, m, []
    while i and j:
        s = fuzz.ratio(g[i - 1], p[j - 1])
        if s >= 60 and S[i][j] == S[i - 1][j - 1] + s:
            pairs.append((i - 1, j - 1)); i -= 1; j -= 1
        elif S[i][j] == S[i - 1][j]:
            i -= 1
        else:
            j -= 1
    return pairs[::-1]


# ---- detection on all frames
det = {}
t0 = time.time()
det_ok = det_n = 0
for fid, L in labels.items():
    img = cv2.imread(str(ROOT / "testset" / L["png"]))
    r = detect_chat(img, threads=a.threads)
    x, y, w, h = L["chat_rect"]
    ok = r is not None and abs(r.x - (x + 6)) <= 8 and abs(r.bottom - (y + h - 6)) <= 1.2 * r.pitch
    if L["lines"]:  # frames whose chat rect was labelled independently of the detector
        det_ok += ok; det_n += 1
    det[fid] = (img, r)
    if a.v or not ok:
        print("DET", "ok " if ok else "BAD", fid, r and (r.x, r.top, r.bottom, round(r.pitch, 1)), "label", L["chat_rect"])
det_time = (time.time() - t0) / len(labels)

# ---- reading + classification on hand-verified frames
tot = dict(gt=0, matched=0, chars=0, cerr=0, cls_ok=0, ps_gt=0, ps_ok=0, ps_false=0, pl_gt=0, pl_ok=0, pl_chars=0,
           pl_err=0, pl_false=0)
per_cls = {}
read_t = []
cache_path = ROOT / f"testset/eval/raw_s{a.scale:g}_{a.mode}_{a.gt.replace(',', '+')}.json"
cache = json.loads(cache_path.read_text(encoding="utf-8")) if a.reuse and cache_path.exists() else {}
new_cache = {}
for fid, glines in gt.items():
    img, r = det[fid]
    glines = merge_wrapped(glines)
    tot["gt"] += len(glines)
    if fid in cache:  # re-classify cached raw OCR (fast iteration on the classifier)
        pred = []
        for raw in cache[fid]:
            txt = canon(raw)
            c, info = classify(txt)
            pred.append(dict(raw=raw, text=txt, cls=c, info=info))
    elif r is None:
        pred = []
    else:
        t = time.time()
        pred = read_chat(img, r, scale=a.scale, mode=a.mode, threads=a.threads)
        read_t.append(time.time() - t)
    new_cache[fid] = [p["raw"] for p in pred]
    pairs = dict(align([t for _, t in glines], [p["text"] for p in pred]))
    used = set(pairs.values())
    for gi, (gc, gtext) in enumerate(glines):
        g3 = cls3(gc)
        pc = per_cls.setdefault(g3, [0, 0])
        pc[0] += 1
        p = pred[pairs[gi]] if gi in pairs else None
        p3 = cls3(p["cls"]) if p else "dropped"
        if p:
            tot["matched"] += 1
            tot["chars"] += len(gtext)
            tot["cerr"] += Levenshtein.distance(gtext, p["text"])
        ok = p3 == g3
        if a.verbose_miss and g3 == "player" and not ok: print("MISS", fid, repr(gtext), "->", p and (p["cls"], p["text"]))
        tot["cls_ok"] += ok
        pc[1] += ok
        if g3 == "ping_spell":
            tot["ps_gt"] += 1
            gi_ = classify(canon(gtext))[1]
            hit = p and p["cls"] == "ping_spell" and p["info"]["champ"] == gi_["champ"] and p["info"]["spell"] == gi_["spell"]
            tot["ps_ok"] += bool(hit)
        if g3 == "player":
            tot["pl_gt"] += 1
            gm = classify(canon(gtext))[1].get("msg", "")
            pm = p["info"].get("msg", "") if p and p["cls"] == "player" else ""
            tot["pl_ok"] += p3 == "player"
            tot["pl_chars"] += len(gm)
            tot["pl_err"] += Levenshtein.distance(gm, pm)
        if a.v and (not ok or (p and fuzz.ratio(gtext, p["text"]) < 90)):
            print(f"  {gc:10s}->{p3:10s} GT  {gtext}\n{'':24s}OCR {p['text'] if p else '-'}")
    for j, p in enumerate(pred):
        if j in used:
            continue
        if p["cls"] == "ping_spell":
            tot["ps_false"] += 1
        if p["cls"] == "player":
            tot["pl_false"] += 1
        if a.v and p["cls"] in ("player", "ping_spell"):
            print(f"  EXTRA {p['cls']}: {p['text']}")
    # a matched GT non-ping_spell line predicted as ping_spell is also a false timer
    for gi, pi in pairs.items():
        if cls3(glines[gi][0]) != "ping_spell" and pred[pi]["cls"] == "ping_spell":
            tot["ps_false"] += 1
        if cls3(glines[gi][0]) != "player" and pred[pi]["cls"] == "player":
            tot["pl_false"] += 1

res = {
    "config": vars(a),
    "detection": f"{det_ok}/{det_n}",
    "detect_s_per_frame": round(det_time, 2),
    "read_s_per_frame": round(sum(read_t) / max(1, len(read_t)), 2),
    "line_recall": round(tot["matched"] / tot["gt"], 3),
    "char_acc": round(1 - tot["cerr"] / max(1, tot["chars"]), 3),
    "class_acc_3": round(tot["cls_ok"] / tot["gt"], 3),
    "per_class_acc": {k: f"{v[1]}/{v[0]}" for k, v in per_cls.items()},
    "timers_correct": f"{tot['ps_ok']}/{tot['ps_gt']}",
    "false_timers": tot["ps_false"],
    "player_found": f"{tot['pl_ok']}/{tot['pl_gt']}",
    "player_msg_char_acc": round(1 - tot["pl_err"] / max(1, tot["pl_chars"]), 3),
    "false_player_lines": tot["pl_false"],
    "gt_lines": tot["gt"],
}
cache_path.parent.mkdir(exist_ok=True)
cache_path.write_text(json.dumps(new_cache, ensure_ascii=False, indent=0), encoding="utf-8")
print(json.dumps(res, indent=1))
if a.out:
    Path(a.out).write_text(json.dumps(res, indent=1), encoding="utf-8")
