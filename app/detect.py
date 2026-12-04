"""Chat region auto-detection.

Every chat line starts with a white mm:ss timestamp at one fixed left x. We OCR the lower-left part of
the screen once, keep fragments that read as timestamps, and look for a vertical column of them with a
regular line pitch. That column gives the chat's left edge, bottom, line pitch and (from the pitch) the
text scale. No coordinates are hard-coded beyond "chat lives in the lower-left 42% x 70% of the screen".
"""
import re
from dataclasses import dataclass, asdict
import cv2
import numpy as np
from .ocr import ocr_fragments

# "00:5l": a 1 read as l at 4K. Not a clock time ("6:48 PM" in a chat app or Discord window).
# Not a ratio, score or percentage either ("4.17:1 KDA" on a stats web page).
TS = re.compile(r"^\[?[\dOoIl|]{1,2}[:.;,]\s?[\dOoIl|SZB]\s?[\dOoIl|SZB](?!\s?[AaPp]\.?\s?[Mm]\b)"
                r"(?![\d%]|\s?[:.,/]\s?\d)")
SEARCH = (0.0, 0.28, 0.42, 0.985)  # x0, y0, x1, y1 as fractions of the screen


@dataclass
class ChatRegion:
    x: int          # left edge of the timestamp column
    top: int        # top of the topmost line seen so far
    bottom: int     # bottom of the newest (lowest) line
    pitch: float    # line spacing in px
    width: int      # crop width
    guessed: bool = False   # placed from the "Type /help" line only: confirm it once timestamps show up

    def rect(self, max_lines=14):
        """Crop rectangle (x, y, w, h). The chat grows upward from a fixed bottom, so the crop always
        reaches max_lines up even if fewer lines were visible when it was detected."""
        top = int(min(self.top, self.bottom - max_lines * self.pitch))
        # one extra line below: the newest line may be a system line without a timestamp
        return (max(0, self.x - 6), max(0, top), self.width, int(self.bottom - top + 1.2 * self.pitch))

    def to_dict(self):
        return asdict(self)


def find_column(ts, min_pitch=7, max_pitch=60):
    """ts: list of (x, cy, h). Return the best column (list of entries) or None.
    min/max_pitch: allowed line spacing in px."""
    best = None
    for x0, _, _ in ts:
        col = sorted([t for t in ts if abs(t[0] - x0) <= max(5, 0.4 * t[2])], key=lambda t: t[1])
        if len(col) < 3:
            continue
        d = np.diff([c[1] for c in col])
        d = d[d > 4]
        if len(d) < 2:
            continue
        pitch = float(np.median(d))
        if not min_pitch <= pitch <= max_pitch:
            continue
        # keep the longest chain whose gaps are whole multiples of the pitch (lines may be missed by OCR)
        chain = [col[0]]
        for c in col[1:]:
            g = (c[1] - chain[-1][1]) / pitch
            if abs(g - round(g)) < 0.3 and 1 <= round(g) <= 3:
                chain.append(c)
            elif len(chain) < 3:
                chain = [c]
            else:
                break
        if len(chain) >= 3 and (best is None or len(chain) > len(best[0])):
            best = (chain, pitch)
    return best


# "Type /help for a list of commands": the first thing in the chat when a game starts, before any timestamps.
# Small orange text, so the OCR garbles it ("Tvae /heln for a list of coammands"): matched loosely.
HELP_TEXT = "type /help for a list of commands"


def is_help(text):
    from rapidfuzz import fuzz
    t = text.lower().strip()
    return len(t) >= 18 and fuzz.ratio(t, HELP_TEXT) >= 72
PITCH_PER_HEIGHT = 0.83      # line spacing / height of an OCR text box (measured on 1080p recordings)


def _timestamps(frame, box, scale, threads, helps=None):
    """OCR box=(x0, y0, x1, y1) in tiles (the detector model works best on images ~1500 px wide).
    helps: a list to collect "Type /help" lines into, as (x, cy, h)."""
    x0, y0, x1, y1 = box
    tile = int(1500 / scale)
    ts = []
    xs = list(range(x0, max(x0 + 1, x1 - tile // 6), int(tile * 0.85)))
    for tx in xs:
        sub = frame[y0:y1, tx:min(x1, tx + tile)]
        if sub.shape[1] < 40:
            continue
        reg = cv2.resize(sub, None, fx=scale, fy=scale, interpolation=cv2.INTER_AREA if scale < 1 else cv2.INTER_CUBIC)
        frags = ocr_fragments(reg, scale, threads)
        for d in frags:
            if helps is not None and is_help(d["text"]):
                helps.append((d["x"] + tx, d["y"] + y0 + d["h"] / 2, d["h"]))
            if TS.match(d["text"].strip()) and not _clock_time(d, frags):
                t = (d["x"] + tx, d["y"] + y0 + d["h"] / 2, d["h"])
                if not any(abs(t[0] - u[0]) < 0.6 * t[2] and abs(t[1] - u[1]) < 0.5 * t[2] for u in ts):  # overlap
                    ts.append(t)
    return ts


AMPM = re.compile(r"^[AaPp](?:\.?\s?[Mm])?\.?$|^[AaPp]\.?\s?[Mm]\b")   # "PM", "p.m.", or "P" cut by a tile edge


def _clock_time(d, frags):
    """'6:48' followed on the same row by 'PM': a clock in another window (chat app, Discord), not LoL chat."""
    if AMPM.match(re.sub(r"^\S+\s*", "", d["text"].strip())):
        return True
    right, cy = d["x"] + d["w"], d["y"] + d["h"] / 2
    return any(AMPM.match(o["text"].strip()) and abs(o["y"] + o["h"] / 2 - cy) < 0.5 * d["h"]
               and -0.2 * d["h"] <= o["x"] - right <= 1.5 * d["h"] for o in frags if o is not d)


def pitch_range(screen_h):
    """Chat line spacing is ~11 px per 1080 px of game height (24 px measured at 2160p). The game window can be
    smaller than the screen, never taller; 1.5x covers a larger chat scale. A column of numbers spaced much
    wider is a web page or another app."""
    return 7, 1.5 * 11.5 * screen_h / 1080


def game_search_box(game):
    """The part of the game window (x, y, w, h) the chat can be in, as (x, y, w, h)."""
    gx, gy, gw, gh = game
    x0, y0, x1, y1 = (int(gx + gw * SEARCH[0]), int(gy + gh * SEARCH[1]),
                      int(gx + gw * SEARCH[2]), int(gy + gh * SEARCH[3]))
    return (x0, y0, x1 - x0, y1 - y0)


def _from_help(helps, ts, screen_h, width_cap):
    """No column of timestamps yet (a game just started): place the chat from the "Type /help" line. Its left
    edge is the chat's; the chat grows upward from a fixed bottom, so the lowest line at that edge (the help line
    itself, or a first message below it) is the bottom."""
    if not helps:
        return None
    x, cy, h = max(helps, key=lambda t: t[1])
    lo, hi = pitch_range(screen_h)
    # the help line's box is tight (small orange text): err on the large side, at least the usual spacing for
    # this screen height; a crop a bit too tall or wide costs little, one too small cuts lines
    pitch = min(hi, max(lo, PITCH_PER_HEIGHT * h, 11.0 * screen_h / 1080))
    below = [t[1] for t in ts if abs(t[0] - x) <= max(5, 0.6 * h) and cy < t[1] < cy + 4 * pitch]
    bottom = max([cy] + below)
    return ChatRegion(x=int(round(x)), top=int(cy - pitch / 2), bottom=int(bottom + pitch / 2), pitch=pitch,
                      width=int(width_cap), guessed=True)


def detect_chat(frame, scale=None, threads=None, search=None, game=None, use_help=True):
    """search: optional (x, y, w, h) to look in (manual calibration). game: the game window's (x, y, w, h): look
    only in its lower-left, at the text size of its height. Default: the lower-left of the screen, then the
    whole lower part (the game window may not fill a very wide monitor)."""
    H, W = frame.shape[:2]
    if game:
        bx, by, bw, bh = game_search_box(game)
        boxes = [(bx, by, bx + bw, by + bh)]
        H = game[3]          # the text scale and line spacing follow the game window's height
    elif search:
        boxes = [(max(0, search[0] - 10), max(0, search[1] - 10),
                  min(W, search[0] + search[2] + 10), min(H, search[1] + search[3] + 10))]
    else:
        boxes = [(int(W * SEARCH[0]), int(H * SEARCH[1]), int(W * SEARCH[2]), int(H * SEARCH[3]))]
        if W / H > 2.0:   # ultrawide: the game may be a window anywhere on it
            boxes.append((int(W * SEARCH[2]) - 200, int(H * SEARCH[1]), W, int(H * SEARCH[3])))
    # text scale: chat glyphs are ~9-13 px at 1080p and grow with the game's height; try the screen-height guess
    # first, then the 1080p one (a smaller game window on a big monitor)
    scales = [scale] if scale else [round(1.5 * 1080 / H, 2)] if game else sorted({round(1.5 * 1080 / H, 2), 1.5}, key=lambda s: abs(s - 1.5 * 1080 / H))
    found = None
    helps, all_ts = [], []
    for box in boxes:
        for s in scales:
            ts = _timestamps(frame, box, s, threads, helps)
            all_ts += ts
            found = find_column(ts, *pitch_range(H))
            if found:
                break
        if found:
            break
    if not found:
        if not use_help:
            return None
        r = _from_help(helps, all_ts, H, (game[2] if game else W) * 0.4)
        if r is not None and search:
            r.width = max(r.width, search[0] + search[2] - r.x + 6)
        return r
    chain, pitch = found
    x = int(round(np.median([c[0] for c in chain])))
    top = int(chain[0][1] - pitch / 2)
    bottom = int(chain[-1][1] + pitch / 2)
    width = int(min((game[2] if game else W) * 0.4, pitch * 56))
    if search:
        width = max(width, search[0] + search[2] - x + 6)
    return ChatRegion(x=x, top=top, bottom=bottom, pitch=pitch, width=width)


def region_from_rect(rect, screen_h):
    """Manual calibration fallback when no timestamps are visible yet: trust the user's rectangle."""
    x, y, w, h = rect
    pitch = 11.0 * screen_h / 1080
    return ChatRegion(x=x + 4, top=y, bottom=y + h - int(1.2 * pitch), pitch=pitch, width=w)
