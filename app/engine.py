"""Background engine: capture -> (auto)detect chat -> OCR -> classify -> dedupe -> translate / timers.
Runs in its own thread and hands results to the overlay through callbacks."""
import logging
import logging.handlers
import threading
import time
from pathlib import Path

import cv2
import numpy as np

cv2.setNumThreads(2)   # OpenCV would otherwise spread every resize over all 16 CPU threads

from .detect import ChatRegion, detect_chat, region_from_rect, game_search_box
from .gamewin import game_rect, game_open
from .capture import ScreenSource
from .pipeline import read_crop
from .dedupe import ts_secs
from .scoreboard import Scoreboard, area_rect, read_scoreboard
from .ocr import get_ocr
from .ocr import DET_MIN, set_scripts
from .dedupe import LineTracker
from .translate import Translator
from .timers import Timers
from .classify import Roster
from .lobby import LobbyChat, chat_rect, client_rect, read_lines
from .phrases import PhraseBook
from .langdetect import base
from . import tone

from .paths import LOGS as LOG_DIR
BOTTOM_LINES = 6     # rows OCR'd on a routine read
FULL_EVERY = 30.0    # s between reads of the whole chat box


def make_logger(enabled):
    log = logging.getLogger("lolchat")
    log.setLevel(logging.DEBUG if enabled else logging.INFO)
    if not log.handlers:
        LOG_DIR.mkdir(exist_ok=True)
        h = logging.handlers.RotatingFileHandler(LOG_DIR / "debug.log", maxBytes=5_000_000, backupCount=3,
                                                 encoding="utf-8")
        h.setFormatter(logging.Formatter("%(asctime)s %(levelname)s %(message)s"))
        log.addHandler(h)
    return log


def text_mask(img):
    """Game text = bright pixels next to their dark outline."""
    v = img.max(axis=2)
    bright = (v > 170).astype(np.uint8)
    dark = cv2.dilate((v < 70).astype(np.uint8), np.ones((5, 5), np.uint8))
    return bright & dark


class Engine:
    def __init__(self, cfg, source, on_line=None, on_status=None, on_region=None, on_game_end=None, on_game_state=None,
                 on_recap=None):
        self.cfg = cfg
        self.src = source
        self.on_line = on_line or (lambda d: None)
        self.on_status = on_status or (lambda s: None)
        self.on_region = on_region or (lambda r: None)
        self.on_game_end = on_game_end or (lambda: None)   # the overlay clears timers (and messages)
        self.on_recap = on_recap or (lambda r: None)       # the phrases of the game that just ended
        self.on_game_state = on_game_state or (lambda open_: None)   # the overlay shows only in a game
        self._game_state = None  # last reported: game window open or not
        self.log = make_logger(cfg.get("debug_log", True))
        self.translator = Translator.from_config(cfg)
        set_scripts(cfg.get("languages", {}).get("read", ["latin"]))
        tcfg = cfg["timers"]
        spells = None if tcfg.get("spells", "all") == "all" else tcfg["spells"]
        self.roster = Roster()   # enemy champions seen in this game
        self.scoreboard = Scoreboard()   # enemy levels last seen on the Tab scoreboard
        self.timers = Timers(spells=spells, overrides=tcfg.get("overrides", {}))
        # typed chat is shown on its first clean read and corrected in place if a better read follows
        self.tracker = LineTracker(fast_cls=("player",))
        self.region = None
        self.paused = False
        self.running = False
        self._redetect = threading.Event()
        self._prev_mask = None
        self._blind = 0          # frames with visible text but no readable chat line
        self._confirmed = False  # real chat lines were read in the current region
        self._no_game = False    # the last search found no game window
        self._faded = False      # the last read found no chat lines (chat faded out)
        self._game_seen = False  # the game window was open: its closing ends the game
        self._game_gone = None   # when the game window was first missing
        self.stats = dict(frames=0, ocr=0, ocr_s=0.0)
        self.perf = self._perf_zero()          # the last 30 s, written to the log as PERF while in a game
        self._perf_at = time.monotonic()
        self.radar = tone.TiltRadar()   # players whose messages keep getting angrier
        try:
            self.phrases = PhraseBook()     # the foreign words and phrases of this game, for the recap after it
        except Exception:
            self.phrases = None
        self.lobby = LobbyChat()   # the client's chat (champ select ...) lines already shown
        self._lobby_prev = None    # the client chat's last picture: read again only when it changed
        self._lobby_rect = None
        self._lobby_seen = None    # when the client's chat was last read (the overlay shows meanwhile)
        self._lobby_shown = False  # the overlay is up for the client's chat (someone has written)
        self._lobby_empty = None   # since when the client's chat panel has had no lines

    # ---- control (called from the UI thread)
    def start(self):
        self.running = True
        threading.Thread(target=self._loop, name="lolchat-engine", daemon=True).start()

    def stop(self):
        self.running = False

    def apply_settings(self, cfg):
        """New settings from the settings window (cfg = the live config, already updated)."""
        self.cfg = cfg
        self.translator = Translator.from_config(cfg)
        set_scripts(cfg.get("languages", {}).get("read", ["latin"]))
        if not cfg["timers"].get("enabled", True):
            self.timers.active.clear()
        self.log.info("settings applied: target=%s services=%s fps=%s", cfg["languages"]["target"],
                      cfg["translation"]["backend"], cfg["capture"].get("fps"))

    def toggle_pause(self):
        self.paused = not self.paused
        self.on_status("paused" if self.paused else "running")
        self.log.info("pause=%s", self.paused)

    def recalibrate(self, rect=None):
        """rect=None: auto-detect again. rect=(x, y, w, h): manual calibration, saved per resolution."""
        if rect is not None:
            self.cfg["calibration"][self._res_key()] = list(map(int, rect))
            from . import config
            config.save(self.cfg)
        self.region = None
        self._redetect.set()

    def _threads(self):
        return int(self.cfg["capture"].get("ocr_threads", 2))

    def _res_key(self):
        return f"{self.src.size[0]}x{self.src.size[1]}"

    # ---- worker
    def _confirm_guess(self):
        """The chat was placed from the "Type /help" line: once real lines with timestamps show up, measure it
        properly (around the current place) and keep that."""
        x, y, w, h = self.region.rect()
        W, H = self.src.size
        bx0, by0, bx1, by1 = max(0, x - w // 4), max(0, y - h // 2), min(W, x + w), min(H, y + h + h // 2)
        frame = np.zeros((H, W, 3), np.uint8)
        frame[by0:by1, bx0:bx1] = self.src.grab((bx0, by0, bx1 - bx0, by1 - by0))
        r = detect_chat(frame, search=(bx0, by0, bx1 - bx0, by1 - by0), threads=self._threads(), use_help=False)
        if r is None:
            return
        r.width = max(r.width, self.region.width) if abs(r.pitch - self.region.pitch) < 0.2 * r.pitch else r.width
        self.region = r
        self.tracker.pitch = r.pitch
        self._prev_mask = None
        self.log.info("chat region confirmed by timestamps %s", r.to_dict())
        self.on_region(r)

    def _detect(self, near=False):
        """Find the chat box. near=True only looks around the current box: grabbing and searching the whole
        7680x2160 screen costs ~90 ms and up to 15 CPU core-seconds."""
        manual = self.cfg["calibration"].get(self._res_key())
        if near and self.region is not None and not manual:
            x, y, w, h = self.region.rect()
            W, H = self.src.size
            bx0, by0, bx1, by1 = max(0, x - w // 2), max(0, y - h), min(W, x + w + w // 2), min(H, y + 2 * h)
            frame = np.zeros((H, W, 3), np.uint8)
            frame[by0:by1, bx0:bx1] = self.src.grab((bx0, by0, bx1 - bx0, by1 - by0))
            r = detect_chat(frame, search=(bx0, by0, bx1 - bx0, by1 - by0), threads=self._threads())
            if r is not None:
                r.width = self.region.width     # the search box widens it; keep the measured chat width
        elif not manual and isinstance(self.src, ScreenSource):
            # live: only the chat corner of the game window, grabbed on its own (not the whole 7680x2160 screen)
            W, H = self.src.size
            game = game_rect(self.src.left, self.src.top, (W, H))
            if game is None:
                self._no_game = True
                if not getattr(self, "_said_no_game", False):
                    self._said_no_game = True
                    self.log.info("game window not open: waiting for it")
                    self.on_status("waiting for the game")
                return None
            if getattr(self, "_said_no_game", False):
                self._said_no_game = False
                self.log.info("game window at %s", game)
                self.on_status("looking for chat")
            bx, by, bw, bh = game_search_box(game)
            frame = np.zeros((H, W, 3), np.uint8)
            frame[by:by + bh, bx:bx + bw] = self.src.grab((bx, by, bw, bh))
            r = detect_chat(frame, threads=self._threads(), game=game)
        else:
            frame = self.src.grab()
            r = detect_chat(frame, search=manual, threads=self._threads()) if manual else detect_chat(frame, threads=self._threads())
        if r is None and manual:
            r = region_from_rect(manual, self.src.size[1])   # no timestamps visible yet: trust the rectangle
        if r is not None:
            self.region = r
            self.tracker.pitch = r.pitch
            self._prev_mask = None
            self._blind = 0
            if not near:
                self._confirmed = False      # a new place (or a forced re-detect): prove it again
            self.log.info("chat region %s (%s)", r.to_dict(),
                          "manual" if manual else "from the /help line" if r.guessed else "auto")
            self.on_region(r)
            self.on_status("chat found")
        return r

    def _loop(self):
        next_detect = 0.0
        detect_wait = 2.0
        next_warm = 0.0
        self.on_status("looking for chat")
        next_game_check = 0.0
        next_confirm = 0.0
        next_board = 0.0
        next_lobby = 0.0
        while self.running:
            t0 = time.monotonic()
            if t0 >= next_game_check and isinstance(self.src, ScreenSource):
                next_game_check = t0 + 2.0
                self._check_game_end(t0)
            period = 1.0 / max(0.2, float(self.cfg["capture"].get("fps", 2)))   # can change in the settings
            if t0 >= next_warm:       # keep the translation connection open so a message doesn't wait for TLS
                next_warm = t0 + 40
                threading.Thread(target=self.translator.keep_warm, daemon=True).start()
            try:
                if self.paused:
                    time.sleep(0.2)
                    continue
                forced = self._redetect.is_set()
                if self.region is None or forced:
                    self._redetect.clear()
                    if forced or t0 >= next_detect:
                        if forced:
                            detect_wait = 2.0
                        self._no_game = False
                        if self._detect() is None:
                            if self._no_game:
                                # game not open: looking for its window costs nothing, check again in 2 s
                                next_detect = time.monotonic() + 2.0
                                detect_wait = 2.0
                            else:
                                # chat not visible yet (loading screen): an OCR search is the heaviest thing the
                                # app does, so wait longer each time, up to 15 s
                                next_detect = time.monotonic() + detect_wait
                                detect_wait = min(15.0, detect_wait * 1.5)
                        else:
                            detect_wait = 2.0
                    if self.region is None:
                        if (self._no_game and isinstance(self.src, ScreenSource) and t0 >= next_lobby
                                and self.cfg["translation"].get("lobby_chat", True)):
                            next_lobby = t0 + 1.0
                            self._lobby_step(t0)
                        time.sleep(0.3)
                        continue
                if self.region.guessed and t0 >= next_confirm:
                    next_confirm = t0 + 4.0
                    self._confirm_guess()
                self._step()
                self._perf_log(t0)
                if self._confirmed and t0 >= next_board and self.cfg["timers"].get("scoreboard_levels", True):
                    next_board = t0 + 1.0
                    self._read_scoreboard()
            except Exception:
                self.log.exception("engine step failed")
                time.sleep(1)
            time.sleep(max(0.0, period - (time.monotonic() - t0)))

    @staticmethod
    def _perf_zero():
        return dict(reads=0, ocr=0, full=0, ocr_s=0.0, ocr_max=0.0, tr=0, tr_s=0.0, tr_max=0.0)

    def _perf_log(self, now):
        """Every 30 s in a game: how much the app did, to match against frame drops in the game."""
        self.perf["reads"] += 1
        span = now - self._perf_at
        if span < 30:
            return
        p = self.perf
        if p["ocr"] or p["tr"]:
            self.log.info("PERF %.0fs: %d reads, OCR %d times (%d whole box) %.1fs = %.0f%% of the time, "
                          "longest %.0f ms; %d translations, avg %.0f ms, longest %.0f ms",
                          span, p["reads"], p["ocr"], p["full"], p["ocr_s"], 100 * p["ocr_s"] / span,
                          1000 * p["ocr_max"], p["tr"], 1000 * p["tr_s"] / max(1, p["tr"]), 1000 * p["tr_max"])
        self.perf, self._perf_at = self._perf_zero(), now

    def _annotate(self, d, again=False):
        """Tone badge and the tilt radar for a chat line (again: a better read of a line already
        counted)."""
        tc = self.cfg["translation"]
        english = base(self.translator.target) == "en"
        text = d["text"] if english else d["original"]           # the word lists are English (+ the originals)
        kind = tone.tag(text, d["original"])
        if kind == tone.SHOTCALL and (d.get("scope") or "").lower() == "all":
            kind = None          # all chat is read by the enemies too: no one calls plays there
        if tc.get("tone_badges", True):
            d["tone"] = kind
        if tc.get("tilt_radar", True) and d.get("name"):
            d["tilted"] = (self.radar.tilted(d["name"]) if again
                           else self.radar.add(d["name"], text, d["original"]))
            if d["tilted"] and not again and kind == tone.FLAME:
                self.log.info("TILT %s", d["name"])

    def _lobby_step(self, now):
        """No game open: translate the League client's chat (champ select, party, post-game lobby) while the
        client is the active window."""
        W, H = self.src.size
        client = client_rect(self.src.left, self.src.top, (W, H))
        if client is None:
            if self._lobby_seen is not None and now - self._lobby_seen > 3:
                self._lobby_seen = None
                self._lobby_prev = None
                if self._lobby_shown:
                    self._lobby_shown = False
                    self.on_game_state(False)      # the client is in the background: hide the overlay again
            return
        rect = chat_rect(client)
        crop = self.src.grab(rect)
        small = cv2.resize(cv2.cvtColor(crop, cv2.COLOR_BGR2GRAY), None, fx=0.25, fy=0.25,
                           interpolation=cv2.INTER_AREA).astype(np.int16)
        self._lobby_seen = now
        if (rect, client) != self._lobby_rect:
            self._lobby_rect = (rect, client)
            x, y, w, h = rect
            r = ChatRegion(x=x, top=y, bottom=y + h, pitch=h / 14, width=w)
            r.lobby = True            # the overlay goes under the client window (not over the chat it reads)
            r.client = client
            self.on_region(r)
        prev = self._lobby_prev
        if prev is not None and prev.shape == small.shape and float(np.abs(small - prev).mean()) < 1.5:
            return                                 # nothing new in the chat
        self._lobby_prev = small
        lines = read_lines(crop, client[3], self._threads())
        fresh = self.lobby.new(lines)
        # the overlay shows only while the client shows chat lines (champ select, lobby), not on its home screen,
        # store or profile. Two empty reads in a row (one may be a screen in the middle of changing): the lobby
        # is over, its lines leave the overlay
        if lines:
            self._lobby_empty = None
        elif self._lobby_empty is None:
            self._lobby_empty = now                # since when the chat panel shows nothing
        if not lines and self._lobby_shown:
            self._lobby_prev = None            # read again next time, even if the picture stays the same
        if lines and not self._lobby_shown:
            self._lobby_shown = True
            self.on_game_state("lobby")
        elif self._lobby_shown and self._lobby_empty is not None and now - self._lobby_empty >= 8:
            # gone for 8 s (not a screen changing): the lobby is over. The lines read stay remembered until the
            # game starts, so if the same chat comes back they are not shown again
            self._lobby_shown = False
            self.log.info("client chat gone: lobby over")
            self.on_game_state("lobby_over")
        for name, msg in fresh:
            out, did = self.translator.translate(msg)
            self.log.info("LOBBY %s: %s => %s (%s)", name, msg, out, self.translator.used or "untranslated")
            if self.translator.last_error:
                self.log.warning("translation backend: %s", self.translator.last_error)
                self.translator.last_error = None
            d = dict(kind="chat", ts=None, name=name, champ=None, scope="Lobby", original=msg, text=out,
                     translated=did, backend=self.translator.used, uid=None, replaces=None)
            self._annotate(d)
            self._learn(d)
            self.on_line(d)

    def _learn(self, d):
        """Remember the words of a foreign message (just translated) for the recap after the game."""
        lang = self.translator.lang
        if (self.phrases is None or not lang or base(lang) == base(self.translator.target)
                or not self.cfg["translation"].get("phrase_recap", True)):
            return
        try:
            self.phrases.add(d["original"], d["text"], lang, d["translated"])
        except Exception:
            self.log.exception("phrase recap")

    def _make_recap(self):
        if self.phrases is None or not self.cfg["translation"].get("phrase_recap", True):
            return
        try:
            recap = self.phrases.finish(lambda w, lang: self.translator.word(w, lang))
        except Exception:
            self.log.exception("phrase recap")
            return
        if recap:
            self.log.info("RECAP %s", ", ".join(c["term"] for c in recap["cards"]))
            self.on_recap(recap)

    def _read_scoreboard(self):
        """The Tab scoreboard is open: remember the enemies' levels (ult timers use the rank they mean)."""
        W, H = self.src.size
        game = game_rect(self.src.left, self.src.top, (W, H)) if isinstance(self.src, ScreenSource) else None
        if game is None:
            game = (0, 0, W, H)         # a recording: the frame is the game
        # only the middle of the game window, where its portraits are: copying a big part of an 8K screen every
        # second costs CPU and can make the game stutter
        entries = read_scoreboard(self.src.grab(area_rect(game)), get_ocr(self._threads()), ref_h=game[3])
        if not entries:
            return
        now = self.tracker.game_now()
        before = [e["level"] for e in self.scoreboard.seen if e["team"] == "enemy"]
        self.scoreboard.update(entries, now)
        levels = [e["level"] for e in self.scoreboard.seen if e["team"] == "enemy"]
        if levels != before:
            self.log.info("scoreboard: enemy levels %s", levels)

    def _check_game_end(self, now):
        """The game window (minimised or not) has been gone for a few seconds: the game is over. Start the next
        one fresh: find the chat again, forget this game's enemy champions and lines, tell the overlay."""
        open_ = game_open()
        if open_ != self._game_state:
            self._game_state = open_
            self.log.info("game window %s", "open" if open_ else "closed")
            self.on_game_state(open_)
        if open_:
            self._game_seen, self._game_gone = True, None
            self.lobby, self._lobby_seen, self._lobby_prev, self._lobby_rect = LobbyChat(), None, None, None
            self._lobby_shown = False
            return
        if not self._game_seen:
            return
        if self._game_gone is None:
            self._game_gone = now
            return
        if now - self._game_gone < 4.0:
            return
        self._game_seen, self._game_gone = False, None
        self.log.info("game window closed: game over")
        self.region = None
        self._confirmed = False
        self._prev_mask = None
        self._blind = 0
        self.roster = Roster()
        self.scoreboard = Scoreboard()
        self.radar = tone.TiltRadar()
        self.tracker = LineTracker(fast_cls=("player",))
        self.on_game_end()
        self._make_recap()

    def _step(self):
        r = self.region
        x, y, w, h = r.rect()
        W, H = self.src.size
        w, h = min(w, W - x), min(h, H - y)
        crop = self.src.grab((x, y, w, h))
        self.stats["frames"] += 1
        mask = text_mask(crop)
        n = int(mask.sum())
        if n < 30:                       # chat faded out / hidden: nothing to read
            self._prev_mask = None
            return
        # Did the chat text change since the last frame? The map moving behind the translucent chat changes
        # many mask pixels, but not the row-by-row text profile; a new line shifts every row. Measured on a
        # recording: OCR on 54 instead of 179 of 185 unchanged frames, 0 of 23 new lines missed.
        prof = mask.sum(axis=1).astype(np.float32)
        changed = True
        prev, prev_prof = self._prev_mask, getattr(self, "_prev_prof", None)
        if prev is not None and prev.shape == mask.shape and prof.std() > 0 and prev_prof.std() > 0:
            xor = int((mask ^ prev).sum()) / n
            corr = float(np.corrcoef(prof, prev_prof)[0, 1])
            changed = xor > 0.2 and corr < 0.97
        self._prev_mask, self._prev_prof = mask, prof
        t = time.monotonic()
        # same text as before: skip OCR (it is what costs CPU). A safety re-read every 4 s while chat is up;
        # none while the chat has faded out (only map/HUD text left), a new line then changes the picture anyway
        quiet = self._confirmed and self._faded
        if not changed and not self.tracker.has_pending() and (quiet or t - getattr(self, "_last_ocr", 0) < 4):
            return
        self._last_ocr = t
        # New lines always appear at the bottom, so most reads only OCR the newest BOTTOM_LINES rows (~40% of
        # the work). The whole box is read every FULL_EVERY s, and right away when every bottom line was new
        # (a burst of messages may have pushed some past the cut).
        full = t - getattr(self, "_last_full", 0) >= FULL_EVERY or getattr(self, "_burst", False)
        cut = 0 if full else max(0, int(r.bottom - y - (BOTTOM_LINES + 0.3) * r.pitch))
        if cut == 0:
            self._last_full = t
        # upscale so lines end up ~33 px tall for OCR (3x at 1080p, 1.5x at 2160p)
        scale = min(4.0, max(1.0, 33.0 / r.pitch))
        added = self.tracker.added
        # the detector enlarges the whole box to a 736 px short side; give the bottom rows the same enlargement
        det_min = None
        if cut:
            det_min = (h - cut) * scale * max(1.0, DET_MIN / (h * scale))
        lines = read_crop(crop[cut:], r, x, y + cut, scale=scale, threads=self._threads(),
                          roster=self.roster, det_min=det_min)
        self.stats["ocr"] += 1
        self.stats["ocr_s"] += time.monotonic() - t
        took = time.monotonic() - t
        self.perf["ocr"] += 1
        self.perf["full"] += cut == 0
        self.perf["ocr_s"] += took
        self.perf["ocr_max"] = max(self.perf["ocr_max"], took)
        for ln in lines:
            self.log.debug("OCR raw=%r -> %s | %s", ln["raw"], ln["cls"], ln["text"])
        # a frame only counts as chat if some line is a real chat line, not just something with a time on it
        # (another app's message times picked up while the game wasn't on screen yet)
        self._faded = not any(ln.get("ts") and ln["cls"] != "other" for ln in lines)
        if self._faded:
            self._blind += 1
            # Once real chat lines were read here, this is the chat box: no lines now just means the chat faded
            # out (text from the map stays). Searching again was a full-screen grab plus ~30 s of OCR every
            # 1-2 minutes in game. If the game window really moves: the re-detect hotkey.
            if self._confirmed:
                return
            if self._blind >= 15:        # text there but no chat lines for a while: chat moved or resized
                self._blind = 0
                # look around the current box first; the whole screen only after 3 misses in a row
                # (the game window really moved). Either way the old region stays if nothing is found.
                fails = getattr(self, "_near_fails", 0)
                near = fails < 3
                self.log.info("no chat lines in 15 frames with text: re-detecting (%s)", "near" if near else "full")
                found = self._detect(near=near) is not None
                self._near_fails = 0 if (found or not near) else fails + 1
            return
        self._blind = 0
        if not self._confirmed:
            self._confirmed = True
            self.log.info("chat confirmed: real chat lines read in this region")
        for ln in self.tracker.update(lines):
            self._emit(ln)
        n_ts = sum(1 for ln in lines if ln.get("ts"))
        self._burst = cut > 0 and n_ts >= BOTTOM_LINES - 1 and self.tracker.added - added >= n_ts - 1

    def _emit(self, ln):
        cls, info = ln["cls"], ln["info"]
        if cls == "player":
            t_tr = time.monotonic()
            out, did = self.translator.translate(info["msg"])
            t_tr = time.monotonic() - t_tr
            self.perf["tr"] += 1
            self.perf["tr_s"] += t_tr
            self.perf["tr_max"] = max(self.perf["tr_max"], t_tr)
            d = dict(kind="chat", ts=ln["ts"], name=info["name"], champ=info["champ"], scope=info["scope"],
                     original=info["msg"], text=out, translated=did, backend=self.translator.used,
                     uid=ln.get("uid"), replaces=ln.get("replaces"))
            self._annotate(d, again=ln.get("replaces") is not None)
            if ln.get("replaces") is None:
                self._learn(d)
            self.log.info("%s %s [%s] %s: %s => %s (%s)%s", "FIX " if ln.get("replaces") else "SHOW", ln["ts"],
                          info["scope"], info["name"], info["msg"], d["text"], self.translator.used or "untranslated",
                          "".join(f" [{b}]" for b in (d.get("tone"), "Tilted" if d.get("tilted") else None) if b))
            if self.translator.last_error:
                self.log.warning("translation backend: %s", self.translator.last_error)
                self.translator.last_error = None
            self.on_line(d)
        elif cls == "ping_spell":
            if not self.cfg["timers"].get("enabled", True):
                return
            # the ping's game time: how long ago it was used, and (no level seen) which ult rank is likely
            game_ts = ts_secs(ln["ts"]) if ln.get("ts") else None
            now_game = self.tracker.game_now()
            level, how = None, ""
            if info["spell"] == "R":
                level, how = self.scoreboard.level_of(info["champ"], game_ts if game_ts is not None else now_game,
                                                      others=self.roster.champs())
            started = self.timers.start(info["champ"], info["spell"], game_ts=game_ts, now_game=now_game, level=level)
            if info["spell"] == "R":
                self.log.info("ult level %s: %s", info["champ"], f"{level} ({how})" if level else f"estimated ({how})")
            self.log.info("TIMER %s %s %s (%s)", ln["ts"], info["champ"], info["spell"],
                          "started" if started else "already running, ignored")
        else:
            self.log.info("DROP  %s %-6s %s", ln["ts"], cls, ln["text"])
