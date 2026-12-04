"""Chat in the League client: champ select, the party lobby and the post-game lobby.

Before and after a game the chat is in the client window (bottom left), not in the game. Same rules as the in-game
reader: the client window's rectangle comes from Windows' window list, the text from screen pixels, nothing
touches the client. Read only while the client is the active window and no game is open.

Lines are "Name: message"; a long message wraps onto lines without a name. Lines without "Name:" that don't
continue a message are the client's own ("X joined the lobby") and are skipped."""
import ctypes
import re
import sys
from ctypes import wintypes as W

import cv2

from .ocr import ocr_fragments

CLIENT_CLASS = "RCLIENT"
CLIENT_TITLE = "League of Legends"
# the chat panel, as a part of the client window (x0, y0, x1, y1): bottom left, under the team list, above the
# typing box (measured on champ select at 1920x1080)
CHAT = (0.012, 0.675, 0.27, 0.925)
_LINE = re.compile(r"^\s*([^:：]{2,30}?)\s*[:：]\s*(.+)$")
# the client's own lines ("Yeipi #BHM joined the lobby"); a few stray letters allowed ("joined t the lobby")
_SYSTEM = re.compile(r"\b(?:joined|left)\b[^:]{0,12}\b(?:lobby|party|room)\b|"
                     r"\bse\s+(?:ha\s+)?uni[oó]\b|\b(?:sali[oó]|abandon[oó])\b[^:]{0,15}\b(?:sala|grupo|lobby)\b|"
                     r"has (?:joined|left)|was kicked|is now the|assigned|"
                     r"pick your champion|ban a champion|choose your loadout|lock in|declare your", re.I)
# our own overlay's text, if it is ever in the picture (a capture tool that ignores the exclusion)
_OURS = re.compile(r"\[\s*Lobby\s*\]|LoL chat|LanguageDiff|reading the client", re.I)


def client_rect(mon_left=0, mon_top=0, mon_size=None):
    """(x, y, w, h) of the League client window in monitor pixels while it is the active window, else None."""
    if sys.platform != "win32":
        return None
    u = ctypes.windll.user32
    u.FindWindowW.restype = W.HWND
    u.FindWindowW.argtypes = [W.LPCWSTR, W.LPCWSTR]
    u.GetForegroundWindow.restype = W.HWND
    hwnd = u.FindWindowW(CLIENT_CLASS, None) or u.FindWindowW(None, CLIENT_TITLE)
    if not hwnd or u.IsIconic(hwnd) or not u.IsWindowVisible(hwnd) or u.GetForegroundWindow() != hwnd:
        return None
    r = W.RECT()
    if ctypes.windll.dwmapi.DwmGetWindowAttribute(W.HWND(hwnd), 9, ctypes.byref(r), ctypes.sizeof(r)) != 0:
        if not u.GetWindowRect(hwnd, ctypes.byref(r)):
            return None
    x0, y0, x1, y1 = r.left - mon_left, r.top - mon_top, r.right - mon_left, r.bottom - mon_top
    if mon_size:
        x0, y0 = max(0, x0), max(0, y0)
        x1, y1 = min(mon_size[0], x1), min(mon_size[1], y1)
    if x1 - x0 < 400 or y1 - y0 < 300:
        return None
    return (x0, y0, x1 - x0, y1 - y0)


def chat_rect(client):
    """The chat lines' rectangle (x, y, w, h) on the monitor for a client window rectangle."""
    x, y, w, h = client
    return (x + int(w * CHAT[0]), y + int(h * CHAT[1]), int(w * (CHAT[2] - CHAT[0])), int(h * (CHAT[3] - CHAT[1])))


def read_lines(crop, client_h, threads=None):
    """[(name, message, y)] of the chat lines in a crop of chat_rect(), top to bottom (y in crop pixels)."""
    s = min(2.5, max(1.0, 1.5 * 1080 / client_h))       # client text is ~16 px at 1080: read at ~24 px
    img = cv2.resize(crop, None, fx=s, fy=s, interpolation=cv2.INTER_CUBIC) if s != 1.0 else crop
    frags = ocr_fragments(img, scale=s, threads=threads)  # with the extra scripts the settings read (Korean ...)
    if not frags:
        return []
    # fragments -> rows ("Alamas58" and "(Gromp) : hola" are read apart)
    frags = sorted((f for f in frags if f["score"] >= 0.6), key=lambda f: f["y"] + f["h"] / 2)
    groups = []
    for f in frags:
        cy = f["y"] + f["h"] / 2
        if groups and abs(cy - groups[-1][0]) < 0.5 * f["h"]:
            groups[-1][1].append(f)
        else:
            groups.append([cy, [f]])
    if not groups:
        return []
    left = min(min(f["x"] for f in g) for _, g in groups)
    rows = []
    for cy, g in groups:
        g.sort(key=lambda f: f["x"])
        if g[0]["x"] - left > 0.06 * crop.shape[1]:
            continue                       # chat lines start at the chat's left edge (not other text there)
        rows.append((cy, max(f["h"] for f in g), " ".join(f["text"].strip() for f in g)))
    out, last = [], None          # last: (index in out, y) of the message the row above belongs to
    for cy, h, txt in rows:
        m = _LINE.match(txt)
        if _OURS.search(txt):
            last = None
            continue
        if _SYSTEM.search(txt):
            last = None
        elif m:
            out.append([m.group(1).strip(), m.group(2).strip(" :;："), cy])
            last = (len(out) - 1, cy)
        elif any(txt.startswith(n + " ") and len(n) >= 3 for n, _, _ in out):
            # a new message whose ":" was not read: it starts with the name of someone in this chat
            n = max((n for n, _, _ in out if txt.startswith(n + " ")), key=len)
            rest = txt[len(n):].strip()
            if rest.startswith("("):                   # "(Krug)" after the name
                close = rest.find(")")
                n, rest = n + " " + rest[:close + 1], rest[close + 1:].strip()
            out.append([n, rest.lstrip(" :;").rstrip(" :;"), cy])
            last = (len(out) - 1, cy)
        elif last and cy - last[1] < 1.8 * h:
            out[last[0]][1] += " " + txt               # a long message wrapped onto the next line
            last = (last[0], cy)
        else:
            last = None
    return [(n, msg, y) for n, msg, y in out]


_TAG = re.compile(r"\s*#\s*\S+$")        # a Riot ID's "#tag" (shown in some lines, not others)


def _who(name):
    """A name without what may or may not be read with it: "#tag", "(Krug)" (champ select's stand-in names)."""
    return re.sub(r"\s+", "", re.sub(r"\(.*$", "", _TAG.sub("", name))).lower()


def _same(a, b):
    """Two reads of one chat line (a letter read differently is the same line)."""
    from rapidfuzz import fuzz
    return fuzz.ratio(_who(a[0]), _who(b[0])) >= 70 and fuzz.ratio(a[1], b[1]) >= 85


class LobbyChat:
    """The client's chat lines already shown: each new one is translated once.

    The chat is a list that grows at the bottom (and scrolls off the top), so a new read is matched against
    the last one by position: the lines after the last one already seen are new, even when they repeat an
    earlier message ("d", "d") or start like one ("no hablo mexicano" then "no hablo mexicano putos")."""

    def __init__(self):
        self.prev = []           # the last read's lines, top to bottom: (name, message)
        self.shown = []          # every line shown from this chat (until the game starts)

    @property
    def seen(self):
        return self.prev

    def new(self, lines):
        cur = [(_TAG.sub("", n), m) for n, m, _ in lines]
        if not cur:
            return []
        prev = self.prev
        start = None
        # the last line seen, and the ones above it, at the same place in this read (scrolled up by k)
        for k in range(len(prev)):
            tail = prev[k:]
            if len(tail) > len(cur):
                continue
            hits = [_same(p, c) for p, c in zip(tail, cur)]
            # the bottom line must match; above it a line read differently this time may not
            if hits[-1] and sum(hits) >= max(1, round(0.7 * len(hits))):
                start = len(tail)
                break
        if start is None:
            # nothing in common with the last read (a bad read, another chat, or it scrolled a lot): a line is
            # new unless it was already shown
            fresh = [c for c in cur if not any(_same(p, c) for p in self.shown)]
        else:
            fresh = cur[start:]
        self.prev = cur
        self.shown = (self.shown + fresh)[-300:]
        return fresh
