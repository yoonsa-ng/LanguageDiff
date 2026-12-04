"""Enemy cooldown timers from 'X used Flash' / 'X used R - <Ult>' pings.
Base values only (no ability haste): summoners from Data Dragon (Flash 300). R: the cooldown of the rank the enemy
most likely has at that point of the game (the ping does not say their level, and only screen pixels are read)."""
import json
import time
from pathlib import Path

CD = json.loads((Path(__file__).resolve().parent / "data" / "cooldowns.json").read_text(encoding="utf-8"))
# Ults below this are toggles, form swaps or ammo (Elise, Jayce, Teemo, Corki ...) or have no cooldown
# (Shyvana): a timer would be noise.
MIN_R = 20


# Typical champion level at a game time (minutes), for a laner: level 6 around 6-7 min, 11 around 16, 16 around 28.
# Junglers are close, supports a level or two behind.
LEVEL_AT = ((0, 1), (2, 2), (3.5, 3), (4.5, 4), (5.5, 5), (6.5, 6), (8, 7), (9.5, 8), (11, 9), (13, 10), (15.5, 11),
            (18, 12), (20, 13), (22.5, 14), (25, 15), (28, 16), (31, 17), (35, 18))


def level_at(game_secs):
    """Estimated champion level at this game time."""
    m = game_secs / 60
    return max(lv for t, lv in LEVEL_AT if t <= m) if m >= 0 else 1


def r_rank(champ, level):
    """R rank at a level: ranks at 6/11/16, or 1/6/11/16 when the ult has 4 ranks (Karma)."""
    n = len(CD["champions"][champ]["spells"]["R"].get("ranks") or [0])
    at = (1, 6, 11, 16) if n == 4 else (6, 11, 16)
    return max(1, min(n, sum(level >= lv for lv in at)))


def cooldown_of(champ, spell, overrides=None, game_secs=None, level=None):
    """Base cooldown. R: of the rank at this level, or else the rank expected at game_secs (rank 1 when neither
    is known)."""
    overrides = overrides or {}
    if spell in overrides:
        return float(overrides[spell])
    if spell == "R":
        r = CD["champions"][champ]["spells"]["R"]
        ranks = r.get("ranks") or [r["cooldown"]]
        if level is None and game_secs is not None:
            level = level_at(game_secs)
        rank = r_rank(champ, level) if level is not None else 1
        return float(ranks[rank - 1])
    return float(CD["summoners"][spell])


class Timers:
    def __init__(self, spells=None, overrides=None, flash_secs=2.0, clock=time.monotonic):
        self.spells = set(spells) if spells else None   # None = all summoners + R
        self.overrides = overrides or {}
        self.flash_secs = flash_secs
        self.clock = clock
        self.active = {}      # (champ, spell) -> end time
        self.rank = {}        # (champ, "R") -> (the ult rank the timer used, whether the level was seen)
        self.finished = {}    # (champ, spell) -> time it hit zero (for the brief highlight)

    def start(self, champ, spell, game_ts=None, now_game=None, level=None):
        """Start a timer; ignored while the same champion+spell is already timing (duplicate pings).
        If the ping's chat timestamp and the current game time are known, the elapsed part is subtracted.
        level: the enemy's level when known (the Tab scoreboard); else R uses the level typical at that time."""
        if self.spells is not None and spell not in self.spells:
            return False
        key = (champ, spell)
        now = self.clock()
        if key in self.active and self.active[key] > now:
            return False
        when = game_ts if game_ts is not None else now_game
        dur = cooldown_of(champ, spell, self.overrides, when, level)
        if spell == "R" and cooldown_of(champ, spell, self.overrides) < MIN_R:
            return False
        if spell == "R" and spell not in self.overrides:
            if level is not None:
                self.rank[key] = (r_rank(champ, level), True)
            else:
                self.rank[key] = (r_rank(champ, level_at(when)) if when is not None else 1, False)
        if game_ts is not None and now_game is not None:
            dur -= min(30, max(0, now_game - game_ts))     # at most 30 s: a misread timestamp can't eat the timer
        self.active[key] = now + dur
        self.finished.pop(key, None)
        return True

    def view(self):
        """[(champ, spell, label, remaining_s, state)] sorted by soonest; state 'run' or 'done' (highlight)."""
        now = self.clock()
        out = []
        for key, end in list(self.active.items()):
            rem = end - now
            if rem <= 0:
                del self.active[key]
                self.finished[key] = now
                continue
            out.append((key[0], key[1], rem, "run"))
        for key, t in list(self.finished.items()):
            if now - t > self.flash_secs:
                del self.finished[key]
            else:
                out.append((key[0], key[1], 0.0, "done"))
        out.sort(key=lambda r: r[2])
        return [(c, s, spell_label(c, s, *self.rank.get((c, s), (None, True))), r, st) for c, s, r, st in out]


def spell_label(champ, spell, rank=None, seen=True):
    """'R2 (Demacian Justice)'; 'R2? (...)' when the rank is a guess from the game time, not a level seen."""
    if spell == "R":
        return f"R{rank or ''}{'' if seen or not rank else '?'} ({CD['champions'][champ]['spells']['R']['name']})"
    return spell


def fmt(secs):
    s = int(round(secs))
    return f"{s // 60}:{s % 60:02d}"
