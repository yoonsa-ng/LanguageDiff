"""Cross-frame de-duplication with multi-read consensus.

The same chat line is OCR'd in every frame for ~10 s, slightly differently each time, and when the chat
fades out the old lines are re-read as garbage. Rules that keep every line on screen exactly once:
 1. identity: a line is its mm:ss timestamp + fuzzy text. A re-read matches a known line if the text is
    similar and the timestamps are close (OCR misreads digits too).
 2. game clock: chat is chronological and a new line always carries the newest timestamp. The tracker
    keeps a game clock (anchored on stable reads, advanced in real time) and only accepts a new line whose
    timestamp is within `window` seconds of it. Faded re-reads of old lines are rejected.
 3. consensus: a new line is held until it has been read in `reads` frames (or `max_wait` updates have
    passed), then the read with the best OCR confidence is emitted. Single bad reads ("q paso" -> "a
    paso") lose to the better one. Lines in `urgent_cls` (enemy spell pings) are emitted at once.
    Lines in `fast_cls` (typed chat) are shown on their first clean read; if one of the next `follow`
    reads is clearly better, it is emitted again with `replaces` = the line's uid (the overlay swaps it).
 4. real repeats: people spam the same ping, which shows up as several identical lines in the *same*
    frame; a repeat is emitted only when one frame holds more near-identical copies than were emitted.
"""
import re
import time
from collections import deque
from rapidfuzz import fuzz

_HANGUL = re.compile(r"[가-힣ㄱ-ㅎㅏ-ㅣ]")


def ts_secs(ts):
    m, s = ts.split(":")
    return int(m) * 60 + int(s)


class LineTracker:
    def __init__(self, sim=75, memory=400, window=15, reads=2, max_wait=2, urgent_cls=("ping_spell",),
                 clock=time.monotonic, pitch=11.0, fast_cls=(), follow=2):
        self.sim = sim
        self.pitch = pitch
        self.window = window
        self.reads = reads
        self.max_wait = max_wait
        self.urgent = set(urgent_cls)
        self.fast = set(fast_cls)
        self.follow = follow
        self._uid = 0
        self.clock = clock
        self.seen = deque(maxlen=memory)   # dict(ts, sec, body, n, reads[], emitted, age)
        self.anchor = None                 # (game_secs, wall_time)
        self.prev_ts = set()
        self.frame_no = 0
        self.shift = 0.0
        self.added = 0                     # lines first seen, ever (the engine uses it to spot bursts)

    @staticmethod
    def _body(text):
        return text[6:] if text[:5].count(":") == 1 and text[:2].isdigit() else text

    max_fixes = 3        # later reads that may still replace a shown line (see _more_text)

    def _more_text(self, new, old):
        """A later read found text the shown one missed, while the line is still on screen: the message was
        empty (the detector skipped words it could not see, common with Korean) or is now clearly longer."""
        if new["cls"] not in self.fast or new.get("score", 1.0) < 0.6:
            return False
        nmsg = (new.get("info") or {}).get("msg", "")
        if re.search(r"\d{1,2}:\d", nmsg):
            return False                      # ran into the next line ("... 01: Fäst ...")
        if old["cls"] != new["cls"]:
            # the message was empty: same "Name (Champion):" start, now with text
            return old["cls"] == "other" and fuzz.ratio(self._body(old["text"]).split(":")[0],
                                                        self._body(new["text"]).split(":")[0]) >= 80
        omsg = (old.get("info") or {}).get("msg", "")
        # a Korean message first read by the Latin model on a blurry frame ("0)2oljel7] 2", the name garbled too),
        # now read as Korean: same champion, the name only roughly the same
        hangul = len(_HANGUL.findall(nmsg))
        ni, oi = new.get("info") or {}, old.get("info") or {}
        if (hangul >= 2 and hangul >= 0.5 * len("".join(nmsg.split())) and not _HANGUL.search(omsg)
                and new.get("score", 1.0) >= 0.75 and ni.get("champ") == oi.get("champ")
                and self._name_ratio(new, old) >= 40):
            return True
        if not self._same_name(new, old):
            return False
        n, o = len("".join(nmsg.split())), len("".join(omsg.split()))
        if not (n >= 1.3 * o + 2 and n <= 2 * o + 8 and fuzz.partial_ratio(omsg, nmsg) >= 55):
            return False
        # the extra text is another shown line's message: the next line was read as a wrapped part of this one
        # (its "00:34 Name:" start not read while the chat scrolled)
        squash = "".join(nmsg.split())
        for e in self.seen:
            other = e.get("shown")
            if not e["emitted"] or other is None or other is old:
                continue
            m = "".join(((other.get("info") or {}).get("msg", "")).split())
            if len(m) >= 4 and fuzz.partial_ratio(m, squash) >= 70 and fuzz.partial_ratio(m, "".join(omsg.split())) < 60:
                return False
        return True

    @staticmethod
    def _similar_msg(a, b):
        """A re-read of the same message, not a garbled one ("촛간네20" -> "è 2 o")."""
        ma, mb = (a.get("info") or {}).get("msg", ""), (b.get("info") or {}).get("msg", "")
        return not ma or not mb or fuzz.ratio(ma, mb) >= 45

    @staticmethod
    def _name_ratio(a, b):
        na, nb = (a.get("info") or {}).get("name", ""), (b.get("info") or {}).get("name", "")
        return 100 if not na or not nb else fuzz.ratio(na, nb)

    @staticmethod
    def _same_name(a, b):
        na, nb = (a.get("info") or {}).get("name", ""), (b.get("info") or {}).get("name", "")
        return not na or not nb or fuzz.ratio(na, nb) >= 80

    @staticmethod
    def _shorter(new, old):
        """The new read lost text ("ㅈㄱ 츠 o" -> "ㅈㄱ"): a surer read of part of the line is not a better one."""
        n = len("".join(((new.get("info") or {}).get("msg", "")).split()))
        o = len("".join(((old.get("info") or {}).get("msg", "")).split()))
        return n < 0.8 * o

    @staticmethod
    def _same_msg(a, b):
        """Two line bodies with (nearly) the same message after "Name (Champion):"."""
        ma, mb = a.partition("): ")[2].strip(), b.partition("): ")[2].strip()
        if not ma or not mb:
            return not ma and not mb and fuzz.ratio(a, b) >= 90
        return fuzz.ratio(ma, mb) >= 70

    _USED = re.compile(r"([^\s:|][^:|]*?)\s+used\s+(.+?)\W*$")

    @classmethod
    def _other_ping(cls, a, b):
        """Two spell pings about a different champion or spell ("Kled used Flash", "Kled used Ignite": one
        teammate often pings both in the same second). The rest of the line is the same, so it reads ~85%
        alike, but these are two lines, never a re-read of one."""
        ma, mb = cls._USED.search(a), cls._USED.search(b)
        if not ma or not mb:
            return False
        champ = lambda m: m.group(1).split()[-1].lower()
        return (fuzz.ratio(ma.group(2).lower(), mb.group(2).lower()) < 60
                or fuzz.ratio(champ(ma), champ(mb)) < 50)

    def has_pending(self):
        return any(not e["emitted"] for e in self.seen)

    def game_now(self):
        if self.anchor is None:
            return None
        return self.anchor[0] + (self.clock() - self.anchor[1])

    def _find(self, sec, body, used=(), y=None):
        best, best_r = None, 0
        for e in self.seen:
            if id(e) in used or self._other_ping(e["body"], body):
                continue
            d = abs(e["sec"] - sec)
            r = fuzz.ratio(e["body"], body)
            # same timestamp on the same screen row (chat did not scroll): the same line even if the OCR read
            # differs a lot (hard-to-read text on a busy background). Seen in one of the last few reads: a frame
            # in between may have misread it too badly to match (blurry Korean)
            gap_f = self.frame_no - e["frame"]
            same_row = (y is not None and e.get("y") is not None and 1 <= gap_f <= 4
                        and abs(e["y"] + (self.shift if gap_f == 1 else 0) - y) < 0.6 * self.pitch)
            # a different timestamp (misread digit) only for the same message: on short messages the shared
            # "[Team] Name (Champion): " part alone scores 85 ("미드는 개씨발못하네" matched "탑도 존나못하네")
            other_ts = d > 0 and not self._same_msg(e["body"], body)
            if ((d == 0 and (r >= self.sim or (same_row and r >= 35)))
                    or (not other_ts and ((d <= 10 and r >= 85) or r >= 95))) and r + 100 * same_row > best_r:
                best, best_r = e, r + 100 * same_row
        return best, (best_r - 100 if best_r > 100 else best_r)

    def update(self, lines):
        """lines: classified lines of one frame (top->bottom). Returns the lines to show now."""
        now = self.clock()
        self.frame_no += 1
        secs = [ts_secs(ln["ts"]) for ln in lines if ln.get("ts")]
        stable = [s for s in secs if s in self.prev_ts]
        self.prev_ts = set(secs)
        if stable:
            newest = max(stable)
            g = self.game_now()
            if g is None or newest > g + 2 or newest < g - 120:
                self.anchor = (newest, now)   # first anchor, clock behind, or a new game / replay
        g = self.game_now()

        # how far the chat scrolled since the last frame, from lines that read (almost) the same in both
        self.shift = 0.0
        dys = []
        for ln in lines:
            if ln.get("ts") and ln.get("y") is not None:
                for e in self.seen:
                    if (e["frame"] == self.frame_no - 1 and e.get("y") is not None and e["ts"] == ln["ts"]
                            and fuzz.ratio(e["body"], self._body(ln["text"])) >= 85):
                        dys.append(ln["y"] - e["y"])
                        break
        if dys:
            dys.sort()
            self.shift = float(dys[len(dys) // 2])

        out, used = [], set()   # each known line can be claimed by one read per frame
        for ln in lines:
            if not ln.get("ts"):
                continue
            sec, body = ts_secs(ln["ts"]), self._body(ln["text"])
            y = ln.get("y")
            e, r = self._find(sec, body, used, y)
            if e is None:
                # all matching lines are already claimed in this frame -> this is a real repeat if it reads the
                # same as one of them (people spam pings); otherwise a new line
                twin, tr_ = self._find(sec, body)
                if twin is not None and tr_ < 90:
                    continue  # a noisy variant of a line already read in this frame
            if e is not None:
                used.add(id(e))
                e["y"], e["frame"] = y, self.frame_no
                if not e["emitted"]:
                    e["reads"].append(ln)
                    continue
                shown = e["shown"]
                better = False
                if e.get("follow", 0) > 0:
                    e["follow"] -= 1
                    better = (ln["cls"] == shown["cls"] and ln.get("score", 0) > shown.get("score", 1) + 0.02
                              and fuzz.ratio(ln["text"], shown["text"]) < 97 and self._same_name(ln, shown)
                              and self._similar_msg(ln, shown) and not self._shorter(ln, shown))
                if not better and e.get("fixes", 0) < self.max_fixes and self._more_text(ln, shown):
                    better = True
                    e["fixes"] = e.get("fixes", 0) + 1
                if better:
                    e["shown"], e["body"] = ln, self._body(ln["text"])
                    out.append(dict(ln, replaces=e["uid"], uid=e["uid"]))   # a clearly better read
                continue
            if g is not None and not (g - self.window <= sec <= g + 5):
                continue  # an old line re-read (fading chat) or a misread timestamp
            e = dict(ts=ln["ts"], sec=sec, body=body, reads=[ln], emitted=False, age=0, y=y, frame=self.frame_no)
            self.seen.append(e)
            self.added += 1
            used.add(id(e))
        # release held lines that have enough reads, are urgent, or waited long enough
        for e in self.seen:
            if e["emitted"]:
                continue
            e["age"] += 1
            fast = any(x["cls"] in self.fast for x in e["reads"])
            if (len(e["reads"]) >= self.reads or e["age"] > self.max_wait or fast
                    or any(x["cls"] in self.urgent for x in e["reads"])):
                # prefer a read that parses (player/ping/system) over an unparseable one, then OCR confidence
                best = max(e["reads"], key=lambda x: (x["cls"] in self.urgent, x["cls"] in self.fast,
                                                      x["cls"] != "other", x.get("score", 1.0)))
                self._uid += 1
                e["emitted"], e["body"], e["uid"], e["shown"] = True, self._body(best["text"]), self._uid, best
                e["follow"] = self.follow if best["cls"] in self.fast and len(e["reads"]) < self.reads else 0
                out.append(dict(best, uid=self._uid))
        return out
