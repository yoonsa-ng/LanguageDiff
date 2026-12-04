"""Enemy champion levels from the Tab scoreboard, for ult timers (the ult cooldown depends on its rank).

Screen pixels only, like the rest of the app. Whenever the scoreboard is open (the player holds Tab), its round
champion portraits are found, and for each one: the level in the badge at its lower right, the team from the
small ult dot at its lower left (dark red on the enemy side), and a small picture of the portrait. A ping like
"Fizz used R" often comes from a teammate while the scoreboard is closed, so the last levels seen are kept, and
the level is carried forward from then by the typical levelling pace.

Which portrait is which champion: the portrait is compared with the champion's Data Dragon icon. Skins and
transformed forms (Kayn) look different, so a portrait only counts when it matches clearly better than the other
enemy portraits; otherwise the caller falls back to the game-time estimate.
"""
import re
from pathlib import Path

import cv2
import numpy as np

from .timers import level_at

_ICONS = np.load(Path(__file__).resolve().parent / "data" / "champ_icons.npz")
_OWNER = [str(n) for n in _ICONS["names"]]        # champion of each portrait (every skin and form)
NAMES = sorted(set(_OWNER))
S = _ICONS["icons"].shape[1]
_yy, _xx = np.mgrid[:S, :S]
# the portrait circle, without the level badge at its lower right
MASK = ((((_xx - S / 2 + .5) ** 2 + (_yy - S / 2 + .5) ** 2) <= (S * 0.45) ** 2)
        & ~((_xx > S * 0.62) & (_yy > S * 0.62)))
MIN_SCORE = 0.85      # a champion matches a portrait this well (picture correlation + HIST_W x colour histogram;
                      # measured: the right champion 0.95-1.2, wrong ones up to 0.93), and the best matching of
MIN_MARGIN = 0.1      # all known champions to all portraits is this much worse without it


def _vec(rgb):
    a = rgb[MASK].astype(np.float32)
    a -= a.mean(axis=0)
    return a / (np.linalg.norm(a) + 1e-6)


def _hist(rgb):
    """Hue/saturation histogram inside the circle: tells apart portraits whose shapes correlate alike."""
    hsv = cv2.cvtColor(np.ascontiguousarray(rgb, dtype=np.uint8), cv2.COLOR_RGB2HSV)
    h = cv2.calcHist([hsv], [0, 1], MASK.astype(np.uint8), [12, 4], [0, 180, 0, 256]).ravel()
    return h / (np.linalg.norm(h) + 1e-6)


def _is_grey(rgb):
    """A dead champion's portrait is shown in grey."""
    sat = cv2.cvtColor(np.ascontiguousarray(rgb, dtype=np.uint8), cv2.COLOR_RGB2HSV)[..., 1][MASK]
    return float(np.median(sat)) < 25          # median: the red respawn timer on it is a small part


HIST_W = 0.5          # weight of the colour histogram next to the picture correlation (colour portraits only)


def _grey(rgb):
    return rgb.astype(np.float32).mean(axis=2, keepdims=True).repeat(3, 2)


_TPL = {}


def _template(champ):
    """All of a champion's portraits (skins, forms), as matrices of normalised vectors: colour and grey."""
    if champ not in _TPL:
        ts = [_ICONS["icons"][i] for i, o in enumerate(_OWNER) if o == champ]
        _TPL[champ] = (np.stack([_vec(t) for t in ts]), np.stack([_vec(_grey(t)) for t in ts]),
                       np.stack([_hist(t) for t in ts]))
    return _TPL[champ]


# where the scoreboard's portraits are, as a part of the game window (x0, y0, x1, y1): measured at 3840x2044
# (portrait columns at 0.28 and 0.545 of the width, rows 0.32-0.60 of the height), with a wide margin
AREA = (0.18, 0.22, 0.66, 0.70)


def area_rect(game):
    """The part of the screen to look at for the scoreboard, for a game window rectangle (x, y, w, h)."""
    x, y, w, h = game
    return (x + int(w * AREA[0]), y + int(h * AREA[1]), int(w * (AREA[2] - AREA[0])), int(h * (AREA[3] - AREA[1])))


def find_portraits(img, ref_h=None):
    """Scoreboard portraits in a BGR image: [(x, y, r)] in two columns of up to 5 rows, or [] when there is no
    scoreboard (two columns of evenly spaced, equally sized circles side by side).
    ref_h: the game window's height when img is only a part of it (portrait sizes follow the game's height)."""
    H = ref_h or img.shape[0]
    s = 0.5
    g = cv2.medianBlur(cv2.resize(cv2.cvtColor(img, cv2.COLOR_BGR2GRAY), None, fx=s, fy=s,
                                  interpolation=cv2.INTER_AREA), 3)
    c = cv2.HoughCircles(g, cv2.HOUGH_GRADIENT, dp=1, minDist=max(8, int(H * 0.025 * s)), param1=120, param2=35,
                         minRadius=max(6, int(H * 0.012 * s)), maxRadius=int(H * 0.045 * s))
    if c is None:
        return []
    circles = [(x / s, y / s, r / s) for x, y, r in c[0]]
    best = []
    for x0, y0, r0 in circles:
        # circles of about this size in this column
        col = sorted([(x, y, r) for x, y, r in circles if abs(x - x0) < 0.35 * r0 and abs(r - r0) < 0.25 * r0],
                     key=lambda t: t[1])
        if len(col) < 3:
            continue
        gaps = np.diff([y for _, y, _ in col])
        pitch = float(np.min(gaps))
        if not 2.4 * r0 < pitch < 4.0 * r0:
            continue
        steps = gaps / pitch
        if np.any(np.abs(steps - np.round(steps)) > 0.12) or np.round(steps).sum() > 4:
            continue
        # the other team's column: same rows, same size, to the side
        for x1, y1, r1 in circles:
            if abs(x1 - x0) < 6 * r0 or abs(r1 - r0) > 0.25 * r0:
                continue
            col2 = [(x, y, r) for x, y, r in circles if abs(x - x1) < 0.35 * r0 and abs(r - r0) < 0.25 * r0]
            rows2 = [y for _, y, _ in col2]
            if len(col2) < 3 or not all(min(abs((y - col[0][1]) / pitch - k) for k in range(-4, 5)) < 0.15
                                        for y in rows2):
                continue
            ys = sorted({round((y - col[0][1]) / pitch) for y in [y for _, y, _ in col] + rows2})
            if ys[-1] - ys[0] > 4:
                continue
            top = col[0][1] + ys[0] * pitch
            n_rows = 5
            # rows: from the top one seen; 5 in all (fewer if the bottom would be off the image)
            rows = [top + k * pitch for k in range(n_rows) if top + k * pitch + r0 < img.shape[0]]
            xa = float(np.median([x for x, _, _ in col]))
            xb = float(np.median([x for x, _, _ in col2]))
            cand = [(x, y, r0) for x in (xa, xb) for y in rows]
            if len(cand) > len(best):
                best = cand
        if best:
            break
    return [(int(round(x)), int(round(y)), int(round(r))) for x, y, r in best]


def _team(img, x, y, r):
    """'enemy' for the dark red ult dot of the enemy side, 'ally' for blue/green, None if unclear."""
    d = img[int(y + 0.55 * r):int(y + 0.85 * r), int(x - 0.85 * r):int(x - 0.55 * r)]
    if d.size == 0:
        return None
    b, g, rr = d.reshape(-1, 3).mean(axis=0)
    if rr > 35 and rr > 2 * max(b, g) + 10:
        return "enemy"
    if max(b, g) > rr + 30:
        return "ally"
    return None


def _badge(img, x, y, r):
    """The level badge at the portrait's lower right, enlarged for the text recognizer."""
    b = img[int(y + 0.45 * r):int(y + 1.15 * r), int(x + 0.45 * r):int(x + 1.25 * r)]
    if b.size == 0:
        return None
    f = max(1.0, 40.0 / b.shape[0])
    return cv2.copyMakeBorder(cv2.resize(b, None, fx=f, fy=f, interpolation=cv2.INTER_CUBIC), 8, 8, 8, 8,
                              cv2.BORDER_REPLICATE)


def _levels(ocr, badges):
    """Read the badges with the recognizer alone (the shared OCR engine must not be called with detection off:
    the setting sticks and the chat reads then break)."""
    from rapidocr.ch_ppocr_rec.typings import TextRecInput
    rec = ocr._load_rec_model() if getattr(ocr, "text_rec", None) is None else ocr.text_rec   # loads on first use
    res = rec(TextRecInput(img=badges))
    out = []
    for t, sc in zip(res.txts, res.scores):
        t = (t or "").translate(str.maketrans("OoIlSB", "001158"))
        m = re.fullmatch(r"\s*(\d{1,2})\s*", t)
        ok = m and 1 <= int(m.group(1)) <= 18 and float(sc) >= 0.6
        out.append(int(m.group(1)) if ok else None)
    return out


def read_scoreboard(img, ocr, ref_h=None):
    """[{'team', 'level', 'vec', 'vec_grey'}] for the portraits on an open scoreboard (BGR image), or []."""
    pts = [p for p in find_portraits(img, ref_h) if _badge(img, *p) is not None]
    if len(pts) < 6:
        return []
    levels = _levels(ocr, [_badge(img, *p) for p in pts])
    out = []
    teams = [_team(img, x, y, r) for x, y, r in pts]
    # each column is one team: a portrait whose small team dot was unclear takes its column's team
    for i, (x, _, r) in enumerate(pts):
        if teams[i] is None:
            col = [t for (x2, _, _), t in zip(pts, teams) if abs(x2 - x) < r and t]
            if col and col.count(col[0]) == len(col) and len(col) >= 2:
                teams[i] = col[0]
    for (x, y, r), lv, team in zip(pts, levels, teams):
        k = int(r * 0.85)        # inside the gold ring (measured best: 0.85)
        crop = img[max(0, y - k):y + k, max(0, x - k):x + k]
        if lv is None or team is None or crop.shape[0] < 2 * k or crop.shape[1] < 2 * k:
            continue
        rgb = cv2.resize(cv2.cvtColor(crop, cv2.COLOR_BGR2RGB), (S, S), interpolation=cv2.INTER_AREA)
        out.append(dict(team=team, level=lv, vec=_vec(rgb), vec_grey=_vec(_grey(rgb)), hist=_hist(rgb),
                        grey=_is_grey(rgb)))
    # a real scoreboard: most portraits read, both teams there
    if len(out) < 6 or {"enemy", "ally"} - {o["team"] for o in out}:
        return []
    return out


def _assign(score):
    """Best one-to-one matching of champions (rows) to portraits (columns), a champion may match none (worth
    MIN_SCORE): (total, {row: column})."""
    n, m = score.shape
    memo = {}

    def go(i, used):
        if i == n:
            return 0.0, ()
        if (i, used) not in memo:
            best = go(i + 1, used)
            best = (best[0] + MIN_SCORE, ((i, None),) + best[1])
            for j in range(m):
                if not used >> j & 1 and score[i, j] > MIN_SCORE:
                    t = go(i + 1, used | 1 << j)
                    if t[0] + score[i, j] > best[0]:
                        best = (t[0] + score[i, j], ((i, j),) + t[1])
            memo[i, used] = best
        return memo[i, used]

    total, pairs = go(0, 0)
    return total, dict(pairs)


class Scoreboard:
    """The levels last seen on the scoreboard."""

    def __init__(self):
        self.seen = []          # read_scoreboard() entries (both teams)
        self.at = None          # game time (s) they were seen

    def update(self, entries, game_secs):
        enemies = [e for e in entries if e["team"] == "enemy"]
        if not enemies or game_secs is None:
            return
        if self.seen and len(enemies) < sum(e["team"] == "enemy" for e in self.seen) and game_secs - self.at < 60:
            return              # a partial read (the scoreboard still opening) doesn't replace a full recent one
        self.seen, self.at = list(entries), game_secs

    def _score(self, e, champ):
        t, tg, th = _template(champ)        # the best of all its skins and forms
        if e["grey"]:
            return (1 + HIST_W) * float(np.einsum("knc,nc->k", tg, e["vec_grey"]).max())   # same scale
        return float((np.einsum("knc,nc->k", t, e["vec"]) + HIST_W * (th @ e["hist"])).max())

    def level_of(self, champ, game_secs, others=()):
        """(level now, how) for an enemy champion, or (None, reason). The level seen, carried forward by the
        typical pace since then; None when the portraits don't clearly show which one is this champion.
        others: the other champions known in this game (either team). All of them are matched to the portraits
        together, one portrait each, so a portrait taken by a better-matching champion is not this one's."""
        if not self.seen or champ not in NAMES or game_secs is None:
            return None, "no scoreboard seen"
        champs = [champ] + [o for o in dict.fromkeys(others) if o != champ and o in NAMES][:9]
        score = np.array([[self._score(e, c) for e in self.seen] for c in champs])
        total, pick = _assign(score)
        j = pick.get(0)
        if j is None:
            return None, f"no portrait matches (best {score[0].max():.2f})"
        if self.seen[j]["team"] != "enemy":
            return None, "portrait is on the allied side"
        # how much worse the best matching is in which this champion has another portrait or none
        alt = score.copy()
        alt[0, j] = -1.0
        margin = total - _assign(alt)[0]
        if margin < MIN_MARGIN:
            return None, f"portrait unclear (margin {margin:.2f})"
        lv = self.seen[j]["level"]
        grown = max(0, level_at(game_secs) - level_at(self.at))
        return min(18, lv + grown), f"scoreboard at {int(self.at) // 60}:{int(self.at) % 60:02d} level {lv}"
