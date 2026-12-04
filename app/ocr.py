"""RapidOCR wrapper (PP-OCRv5 det + Latin rec, ONNX Runtime CPU) and line assembly."""
import os
import re
import cv2
import numpy as np

_OCR = {}
# RapidOCR enlarges every image until its short side is DET_MIN px before detecting text. The chat reads were
# tuned (99.4 % on the benchmark) with that extra enlargement, so it stays; a crop of only the bottom rows
# passes det_min to get the same enlargement instead of being blown up to 736 px tall.
DET_MIN = 736


def _no_spinning():
    """ONNX Runtime's worker threads busy-wait between jobs by default, burning CPU the game could use
    (measured: 3.4 -> 2.65 core-seconds per 4K chat read, only 0.05 s slower)."""
    import onnxruntime as ort
    import rapidocr.inference_engine.onnxruntime.main as M
    if getattr(M.SessionOptions, "_lolchat", False):
        return

    class QuietOptions(ort.SessionOptions):
        _lolchat = True

        def __init__(self):
            super().__init__()
            self.add_session_config_entry("session.intra_op.allow_spinning", "0")
            self.add_session_config_entry("session.inter_op.allow_spinning", "0")
    M.SessionOptions = QuietOptions


def get_ocr(threads=None):
    threads = threads or max(2, (os.cpu_count() or 4) // 2)
    if threads not in _OCR:
        _no_spinning()
        from rapidocr import RapidOCR
        from rapidocr.utils.typings import LangRec, ModelType, OCRVersion
        _OCR[threads] = RapidOCR(params={
            "Rec.lang_type": LangRec.LATIN, "Rec.ocr_version": OCRVersion.PPOCRV5, "Rec.model_type": ModelType.MOBILE,
            "Det.ocr_version": OCRVersion.PPOCRV5, "Det.model_type": ModelType.MOBILE,
            "Global.log_level": "error", "EngineConfig.onnxruntime.intra_op_num_threads": threads,
        })
    return _OCR[threads]


# Extra reading models for chat in other scripts (PP-OCRv5 mobile): each one also reads English and digits.
# Only used on fragments the Latin model is unsure about, and only for the scripts turned on in the settings.
EXTRA_LANGS = {"korean": "korean", "cjk": "ch", "cyrillic": "eslav"}
SECOND_READ_BELOW = 0.92      # Latin confidence under which an extra script gets a try
_scripts = []                 # extra scripts turned on (set_scripts)
_REC = {}


def set_scripts(read):
    """read: the settings' languages.read list, e.g. ["latin", "korean"]."""
    _scripts[:] = [k for k in read if k in EXTRA_LANGS]


def get_rec(script, threads=None):
    """Recognizer for an extra script (the model downloads on first use, ~8-17 MB)."""
    threads = threads or 2
    key = (script, threads)
    if key not in _REC:
        _no_spinning()
        from rapidocr import RapidOCR
        from rapidocr.utils.typings import LangRec, ModelType, OCRVersion
        _REC[key] = RapidOCR(params={
            "Rec.lang_type": LangRec(EXTRA_LANGS[script]), "Rec.ocr_version": OCRVersion.PPOCRV5,
            "Rec.model_type": ModelType.MOBILE, "Global.log_level": "error",
            "EngineConfig.onnxruntime.intra_op_num_threads": threads})._load_rec_model()
    return _REC[key]


def _second_read(img, boxes, txts, scores, threads):
    """Read low-confidence fragments again with each extra script's model; keep the most confident reading."""
    from rapidocr.ch_ppocr_rec.typings import TextRecInput
    txts, scores = list(txts), [float(v) for v in scores]

    def short(i):
        """Far fewer characters than the box is wide: glyphs the Latin model couldn't read ("[팀]" -> "[]")."""
        b = np.asarray(boxes[i])
        w, h = np.ptp(b[:, 0]), max(1.0, np.ptp(b[:, 1]))
        return len(re.sub(r"\s", "", txts[i])) < 0.45 * w / (0.6 * h)

    flagged = {i for i in range(len(txts)) if short(i)}
    todo = [i for i, sc in enumerate(scores) if sc < SECOND_READ_BELOW or i in flagged]
    if not todo:
        return txts, scores
    H, W = img.shape[:2]
    crops = []
    for i in todo:
        b = np.asarray(boxes[i])
        x0, y0 = max(0, int(b[:, 0].min()) - 2), max(0, int(b[:, 1].min()) - 2)
        x1, y1 = min(W, int(b[:, 0].max()) + 3), min(H, int(b[:, 1].max()) + 3)
        crops.append(img[y0:y1, x0:x1])
    for script in _scripts:
        r = get_rec(script, threads)(TextRecInput(img=crops))
        for i, t, sc in zip(todo, r.txts, r.scores):
            if not t.strip():
                continue
            longer = len(re.sub(r"\s", "", t)) > 1.5 * len(re.sub(r"\s", "", txts[i]))
            if float(sc) > scores[i] + 0.03 or (i in flagged and longer and float(sc) > 0.6):
                txts[i], scores[i] = t, float(sc)
    return txts, scores


_NON_LATIN = re.compile(r"[가-힣ㄱ-ㅎㅏ-ㅣ぀-ヿ一-鿿Ѐ-ӿ]")
# the end of "Name (Champion):", as the OCR reads it: "(Karthus):", "(Karchus])", "(Karchus)마눈깔..."
_NAME_END = re.compile(r"\([A-Za-z][^()]{1,24}?[)\]]+ ?[:;]?")


def _glyph_w(t):
    """Rough width of text in Latin letters: Korean/CJK letters are about twice as wide."""
    return sum(1.9 if _NON_LATIN.match(c) else 0.5 if c in " .,:;'|!il[]()" else 1.0 for c in t)


WORD_GAP = 0.23        # a gap wider than this x the line spacing is a space between words (Korean, measured on
                       # game chat: word gaps 0.27-0.4, letter gaps mostly <= 0.2; a long word split in two
                       # still reads fine, two words run together lose their space)
MESSAGE_END = 1.5      # a gap wider than this x the line spacing ends the message (map, another window, HUD)


def _ink(strip):
    """Text pixels: bright strokes next to the dark outline the game draws around chat text."""
    v = cv2.cvtColor(strip, cv2.COLOR_BGR2HSV)[..., 2]
    k = max(3, int(strip.shape[0] * 0.12) | 1)
    dark = cv2.dilate((v < 90).astype(np.uint8), np.ones((k, k), np.uint8))
    return (v > 150).astype(np.uint8) & dark


def _words(strip, pitch):
    """Split a message strip into words by the empty columns between them. Stops where the message ends."""
    col = _ink(strip).sum(axis=0) > 0
    words, x, W = [], 0, len(col)
    while x < W:
        if not col[x]:
            x += 1
            continue
        if (words and x - words[-1][1] > MESSAGE_END * pitch) or (not words and x > MESSAGE_END * pitch):
            break
        start, gap = x, 0
        while x < W and gap <= WORD_GAP * pitch:
            gap = gap + 1 if not col[x] else 0
            x += 1
        words.append((start, x - gap))
    return words


_TS_START = re.compile(r"^\[?[\dOoIl|]{1,2}[:.;,]\s?[\dOoIl|]")


def _wrapped_rows(boxes, txts, scores, name_rows, pitch):
    """Rows of a message that wrapped onto the next line, for _strip_read: no timestamp, right under a chat line,
    with Korean (or other non-Latin) text, a doubtful read, or text missing at the start of the line (the
    detector boxed only "신건가요?" of "쳐물말아먹으신건가요?"). They are read from the chat's left edge.
    Returns entries like _strip_read's rows, with no name box."""
    starts = [(boxes[k][:, 0].min(), boxes[k][:, 1].mean(), np.ptp(boxes[k][:, 1]))
              for k in range(len(txts)) if _TS_START.match(txts[k])]
    if not starts:
        return []
    col = float(np.median([x for x, _, _ in starts]))
    h = float(np.median([hh for _, _, hh in starts]))
    p = pitch or 0.85 * h
    line_cy = [cy for x, cy, _ in starts if abs(x - col) < h]
    taken = {j for r in name_rows for j in r[1]} | {r[0] for r in name_rows}
    groups = []
    for j in sorted(range(len(txts)), key=lambda j: boxes[j][:, 1].mean()):
        cy = boxes[j][:, 1].mean()
        if j in taken or any(abs(cy - c) < 0.5 * h for c in line_cy):
            continue
        if groups and abs(groups[-1][1] - cy) < 0.5 * h:
            groups[-1][0].append(j)
        else:
            groups.append(([j], cy))
    out = []
    for js, cy in groups:
        left = min(boxes[j][:, 0].min() for j in js)
        if left < col - h or left > col + 0.6 * W_LINE * h:
            continue                                   # not in the chat column
        above = [c for c in line_cy if 0.6 * p < cy - c < 1.6 * p]
        if not above:
            continue                                   # not right under a chat line
        if left <= col + 1.5 * h and all(scores[j] >= SECOND_READ_BELOW and not _NON_LATIN.search(txts[j])
                                         for j in js):
            continue                                   # a wrapped Latin line, read well
        out.append((None, js, col - 4, "", (cy, h)))
    return out


W_LINE = 40     # widest chat line, in text heights


def _strip_read(img, boxes, txts, scores, threads, pitch=None):
    """Read each chat message word by word with the extra scripts' models.

    The text detector often misses Korean words entirely in the game's font (on a real game: "씨발놈아" and
    "정글러새끼가" got no box at all, so nothing read them). So for every row with a "Name (Champion):" box, the part
    right of it is cut into words at the empty columns between them, each word is read on its own, and the words
    are joined with spaces. (Read as one strip, the Korean model drops the spaces, and the strip has no clear end:
    it ran into the map or into another window.) The words win when they are confident and hold at least as much
    text as the boxes the detector found. pitch: the chat's line spacing in this image's pixels."""
    from rapidocr.ch_ppocr_rec.typings import TextRecInput
    boxes = [np.asarray(b, dtype=float) for b in boxes]
    txts, scores = list(txts), [float(s) for s in scores]
    H, W = img.shape[:2]
    rows = []                       # (name index, message indexes, where the name ends, glued message text)
    for i, t in enumerate(txts):
        t = t.rstrip()
        ends = list(_NAME_END.finditer(t))
        if not ends:
            continue
        b = boxes[i]
        cy, h, right = b[:, 1].mean(), np.ptp(b[:, 1]), b[:, 0].max()
        glued = t[ends[-1].end():].strip()
        if not glued and not re.search(r"(\):|\)\]|\]\))$", t):
            continue                # "(Ahri)" alone is a ping or a kill line; "(Karchus])" lost its colon
        if glued:
            # the message is in the name's box. Latin read well: normal, the parser splits it. Otherwise find
            # where the name ends: estimate from the letters, then move to the widest gap in the ink nearby.
            if not _NON_LATIN.search(glued):
                continue
            left = b[:, 0].min()
            est = left + (right - left) * _glyph_w(t[:ends[-1].end()]) / max(1e-6, _glyph_w(t))
            y0_, y1_ = max(0, int(b[:, 1].min()) - 3), min(H, int(b[:, 1].max()) + 3)
            a_, e_ = int(max(left, est - h)), int(min(right, est + h))
            if e_ - a_ < 4:
                continue
            col = _ink(img[y0_:y1_, a_:e_]).sum(axis=0) > 0
            best_gap, run = (0, int(est - a_)), 0
            for x_, c in enumerate(col):
                run = run + 1 if not c else 0
                if run > best_gap[0]:
                    best_gap = (run, x_ - run + 1)
            right = a_ + best_gap[1] - 1
        msg = [j for j in range(len(txts)) if j != i and abs(boxes[j][:, 1].mean() - cy) < 0.5 * h
               and boxes[j][:, 0].min() >= right - 0.5 * h]
        # a gap after "):" means the detector skipped a word there ("좆같네 ㄹㅇ" -> only "ㄹㅇ" boxed, read "20")
        gap = min((boxes[j][:, 0].min() for j in msg), default=right) - right > 1.2 * h
        latin_ok = msg and not gap and not glued and all(
            scores[j] >= SECOND_READ_BELOW and not _NON_LATIN.search(txts[j]) for j in msg)
        if not latin_ok:
            rows.append((i, msg, right, glued, (cy, h)))
    rows += _wrapped_rows(boxes, txts, scores, rows, pitch)
    if not rows:
        return boxes, txts, scores
    crops, owner, spans, strips = [], [], [], []
    for k, (i, msg, right, glued, (cy, h)) in enumerate(rows):
        p = pitch or 0.85 * h
        x0 = int(right) + 1
        y0, y1 = max(0, int(cy - h / 2) - 3), min(H, int(cy + h / 2) + 3)
        strip = img[y0:y1, x0:W]
        ws = _words(strip, p)
        spans.append((x0 + ws[0][0], y0, x0 + ws[-1][1], y1) if ws else None)
        for a, e in ws:
            crops.append(strip[:, max(0, a - 4):min(strip.shape[1], e + 4)])
            owner.append(k)
        # the whole message in one go, ending a little after the detector's last box: the fallback when the
        # words can't be found (blurry video washes out the dark outline the word split looks for)
        sx1 = int(max(boxes[j][:, 0].max() for j in msg) + 0.8 * h) if msg else int(x0 + 6 * p)
        sx1 = min(W, max(sx1, x0 + int(h)))
        strips.append((x0 - 3, y0, sx1, y1))
    n_words = len(crops)
    crops += [img[y0:y1, x0:x1] for x0, y0, x1, y1 in strips]
    # a line ending at the picture's edge can leave an empty crop: the recogniser can't resize those
    crops = [c if c.size else np.zeros((8, 8) + img.shape[2:], img.dtype) for c in crops]
    best = [("", 0.0)] * len(crops)
    for script in _scripts:
        if not crops:
            break
        r = get_rec(script, threads)(TextRecInput(img=crops))
        for n, (t, sc) in enumerate(zip(r.txts, r.scores)):
            if t.strip() and float(sc) > best[n][1]:
                best[n] = (t.strip(), float(sc))
    drop, add = set(), []
    chars = lambda t_: len(re.sub(r"\s", "", t_))
    for k, ((i, msg, right, glued, _), span) in enumerate(zip(rows, spans)):
        ws = [best[n] for n in range(n_words) if owner[n] == k]
        # specks of map or HUD after the message: unsure, or nothing but a quote mark or a dot
        while ws and (ws[-1][1] < 0.5 or not re.search(r"[^\W_]|[?!]", ws[-1][0])):
            ws.pop()
        ws = [w for w in ws if w[1] >= 0.3]
        t = " ".join(w for w, _ in ws)
        sc = sum(s_ for _, s_ in ws) / len(ws) if ws else 0.0
        st, ssc = best[n_words + k]
        if (sc < 0.6 or span is None or chars(t) < 0.8 * chars(st)) and ssc >= 0.6 and chars(st) > chars(t):
            t, sc, span = st, ssc, strips[k]         # the words missed text the single read has
        old = "".join(re.sub(r"\s", "", txts[j]) for j in msg) + re.sub(r"\s", "", glued)
        if not t or sc < 0.6 or chars(t) < len(old):
            continue
        x0, y0, x1, y1 = span
        drop.update(msg)
        name = txts[i].rstrip() if i is not None else "):"
        if glued or not name.endswith("):"):
            # the name's box ends where the name does, with the colon the parser looks for
            name = name[:list(_NAME_END.finditer(name))[-1].end()]     # "(Karchus])" -> "(Karchus):"
            txts[i] = re.sub(r"[)\]]+ ?[:;]?$", "):", name)
            boxes[i] = boxes[i].copy()
            boxes[i][:, 0] = np.minimum(boxes[i][:, 0], right)
        add.append((np.array([[x0, y0], [x1, y0], [x1, y1], [x0, y1]], dtype=float), t, sc))
    keep = [k for k in range(len(txts)) if k not in drop]
    return ([boxes[k] for k in keep] + [a_[0] for a_ in add], [txts[k] for k in keep] + [a_[1] for a_ in add],
            [scores[k] for k in keep] + [a_[2] for a_ in add])


def preprocess(crop, scale=3, mode="raw"):
    """mode raw: plain cubic upscale. mode iso: keep only bright text strokes (game text is bright with a dark
    outline), paint them on black, which removes busy map backgrounds."""
    up = cv2.resize(crop, None, fx=scale, fy=scale, interpolation=cv2.INTER_CUBIC)
    if mode == "raw":
        return up
    hsv = cv2.cvtColor(up, cv2.COLOR_BGR2HSV)
    v = hsv[..., 2]
    bright = (v > 150).astype(np.uint8)
    dark = cv2.dilate((v < 90).astype(np.uint8), np.ones((2 * int(scale) + 1, 2 * int(scale) + 1), np.uint8))
    m = cv2.dilate(bright & dark, np.ones((3, 3), np.uint8)) & (v > 110)
    out = np.zeros_like(up)
    out[m > 0] = up[m > 0]
    return out


def ocr_fragments(img, scale=1.0, threads=None, det_min=None, pitch=None):
    """Run det+rec; return fragments in the coordinates of the image before upscaling.
    det_min: short side the detector enlarges the image to (default DET_MIN). pitch: the chat's line spacing in
    screen pixels, when known (splits other-script messages into words)."""
    eng = get_ocr(threads)
    det = eng._load_det_model()
    det.limit_type, det.limit_side_len = "min", int(det_min or DET_MIN)
    try:
        # with extra scripts on, keep the Latin model's unreadable fragments (Chinese text reads as ~nothing):
        # they get their second read below, then the usual 0.5 cut applies
        r = eng(img, use_cls=False, text_score=0.0 if _scripts else 0.5)
    finally:
        det.limit_side_len = DET_MIN
    frags = []
    if r.txts:
        boxes, txts, scores = r.boxes, r.txts, r.scores
        if _scripts:
            txts, scores = _second_read(img, boxes, txts, scores, threads)
            boxes, txts, scores = _strip_read(img, boxes, txts, scores, threads,
                                              pitch * scale if pitch else None)
        for box, t, s in zip(boxes, txts, scores):
            if s < 0.5 or not t.strip():
                continue
            b = np.asarray(box, dtype=float) / scale
            frags.append(dict(x=b[:, 0].min(), y=b[:, 1].min(), w=np.ptp(b[:, 0]), h=np.ptp(b[:, 1]),
                              text=t, score=float(s)))
    return frags


def assemble_lines(frags, gap=60):
    """Group fragments into text rows (by vertical centre), left to right."""
    frags = sorted(frags, key=lambda d: d["y"] + d["h"] / 2)
    rows = []
    for d in frags:
        cy = d["y"] + d["h"] / 2
        if rows and abs(rows[-1]["cy"] - cy) < max(3, 0.45 * d["h"]):
            rows[-1]["f"].append(d)
        else:
            rows.append(dict(cy=cy, f=[d]))
    out = []
    for r in rows:
        fs = sorted(r["f"], key=lambda d: d["x"])
        # break a row where a large horizontal gap separates it from unrelated HUD text
        keep = [fs[0]]
        for d in fs[1:]:
            if d["x"] - (keep[-1]["x"] + keep[-1]["w"]) > gap:
                break
            keep.append(d)
        out.append(dict(cy=r["cy"], x=keep[0]["x"], y=min(f["y"] for f in keep), h=max(f["h"] for f in keep),
                        w=keep[-1]["x"] + keep[-1]["w"] - keep[0]["x"],
                        text=" ".join(f["text"] for f in keep), score=min(f["score"] for f in keep)))
    return out
