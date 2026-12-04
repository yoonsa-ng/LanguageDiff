"""Frame -> chat lines -> classified lines. Shared by the offline evaluator and the live app."""
import cv2
import numpy as np
from .ocr import preprocess, ocr_fragments, assemble_lines
from .classify import canon, classify, split_ts


def text_color(img, box):
    """(is_white, hue) of the bright text pixels inside box=(x0, y0, x1, y1)."""
    x0, y0, x1, y1 = (max(0, int(v)) for v in box)
    patch = img[y0:y1, x0:x1]
    if patch.size == 0:
        return None
    hsv = cv2.cvtColor(patch, cv2.COLOR_BGR2HSV).reshape(-1, 3)
    px = hsv[hsv[:, 2] > 150]
    if len(px) < 5:
        return None
    return (float(np.median(px[:, 1])) < 70, float(np.median(px[:, 0])))


def same_color(img, box_a, box_b):
    a, b = text_color(img, box_a), text_color(img, box_b)
    if a is None or b is None:
        return True
    if a[0] or b[0]:
        return a[0] == b[0]
    return abs(a[1] - b[1]) < 15


def read_chat(frame, region, scale=3, mode="raw", max_lines=14, threads=None, roster=None):
    """OCR the chat region of a full frame. Returns lines top->bottom, each a dict with
    text (canonical), raw, cls, info, y (screen), ts."""
    x, y, w, h = region.rect(max_lines)
    return read_crop(frame[y:y + h, x:x + w], region, x, y, scale, mode, threads, roster)


def read_crop(crop, region, x, y, scale=3, mode="raw", threads=None, roster=None, det_min=None):
    """Same as read_chat for an already-cut chat crop whose top-left is at screen (x, y).
    roster: optional classify.Roster, updated from these lines and used to match blurry champion names."""
    if crop.size == 0:
        return []
    img = preprocess(crop, scale, mode)
    frags = ocr_fragments(img, scale, threads, det_min, pitch=region.pitch)
    rows = assemble_lines(frags, gap=max(25, 4 * region.pitch))
    return _lines(rows, crop, region, x, y, roster)


def _lines(rows, crop, region, x, y, roster):
    """Text rows of the chat crop -> classified chat lines (wrapped continuations joined)."""
    col = region.x - x
    rows = [r for r in rows if col - 2 * region.pitch <= r["x"] <= col + 2.5 * region.pitch]  # chat column only
    # longest chat line ~ the chat box width; only lines with a timestamp count (stray map or HUD text further
    # right made a wrapped Korean line look too short to have wrapped)
    chat_rows = [r for r in rows if split_ts(r["text"])[0] is not None] or rows
    wrap_w = max((r["x"] + r["w"] for r in chat_rows), default=0)
    out = []
    for r in rows:
        ts, _ = split_ts(r["text"])
        prev = out[-1] if out else None
        if (ts is None and prev and r["cy"] - prev["_cy"] < 1.6 * region.pitch
                and prev["_right"] >= wrap_w - 4 * region.pitch
                and same_color(crop, (prev["_right"] - 4 * region.pitch, prev["y"] - y, prev["_right"], prev["y"] - y + region.pitch),
                               (r["x"], r["y"], r["x"] + r["w"], r["y"] + r["h"]))):
            # wrapped continuation: the line above ran to the right edge of the chat box and the text colour
            # carries on (a standalone orange line like "You initiated a fist bump" is not a continuation)
            prev["raw"] += " " + r["text"]
            prev["_cy"], prev["_right"] = r["cy"], r["x"] + r["w"]
            continue
        out.append(dict(raw=r["text"], score=r["score"], y=int(r["y"] + y), _cy=r["cy"], _right=r["x"] + r["w"]))
    for ln in out:
        ln["text"] = canon(ln["raw"])
        if roster is not None:
            roster.observe(ln["text"])
    for ln in out:
        ln["ts"], _ = split_ts(ln["text"])
        ln["cls"], ln["info"] = classify(ln["text"], roster)
        del ln["_cy"], ln["_right"]
    return out
