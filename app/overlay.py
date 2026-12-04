"""PySide6 overlay: always on top, click-through, semi-transparent. Newest chat line at the bottom, enemy
cooldown timers above it. Move mode (hotkey) turns click-through off so the overlay can be dragged."""
import ctypes
import time

from .i18n import t
from PySide6.QtCore import Qt, QTimer, QRect, QPoint, Signal, QObject
from PySide6.QtGui import QColor, QFont, QFontMetrics, QPainter, QPen, QImage, QPixmap, QGuiApplication
from PySide6.QtWidgets import QWidget

from .timers import fmt

GWL_EXSTYLE = -20
WS_EX_TRANSPARENT, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE = 0x20, 0x80000, 0x80, 0x08000000

SCOPE_COL = {"All": QColor(255, 140, 90), "Team": QColor(110, 180, 255), "Party": QColor(170, 140, 255),
             "Lobby": QColor(200, 170, 100)}
# badges after the name: what the message is for, and a player who is tilting
BADGE_COL = {"Shotcall": QColor(70, 190, 230), "Question": QColor(230, 190, 60), "Flame": QColor(230, 80, 60),
             "Tilted": QColor(190, 70, 220)}


def _badges(d):
    out = []
    if d.get("tilted"):
        out.append("Tilted")
    if d.get("tone"):
        out.append(d["tone"])
    return out


class Bridge(QObject):
    """Carries engine callbacks (worker thread) into the Qt UI thread."""
    line = Signal(dict)
    status = Signal(str)
    hotkey = Signal(str)
    region = Signal(object)
    game_end = Signal()
    game_state = Signal(object)    # True (game), False (none), "lobby" (the client's chat is read), "lobby_over"
    recap = Signal(object)         # the phrase recap of the game that just ended


def _ts_secs(ts):
    try:
        m, s_ = ts.split(":")
        return int(m) * 60 + int(s_)
    except ValueError:
        return 0


class Overlay(QWidget):
    def __init__(self, cfg, timers, on_moved=None):
        super().__init__(None, Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool
                         | Qt.WindowTransparentForInput | Qt.WindowDoesNotAcceptFocus)
        self.setAttribute(Qt.WA_TranslucentBackground)
        self.setAttribute(Qt.WA_ShowWithoutActivating)
        self.cfg = cfg
        self.ocfg = cfg["overlay"]
        self.timers = timers
        self.on_moved = on_moved or (lambda x, y: None)
        self.lines = []          # dicts from the engine + "t" (arrival time)
        self.status = "starting"
        self.move_mode = False
        self.hidden_by_user = False
        self.in_game = None          # None: not known yet (or a replay) -> shown
        self._drag = None
        self._fonts()
        self._set_geom(60)
        self._tick = QTimer(self, interval=250, timeout=self._refresh)
        self._tick.start()

    def _fonts(self):
        size = self.ocfg["font_size"]
        from .fonts import font                  # Segoe UI, Korean in Pretendard
        self.font = font(size)
        self.small = font(max(8, size - 3))
        self.bold = font(size, QFont.Bold)
        self.badge = font(max(7, size - 4), QFont.Bold)

    def apply_settings(self, cfg):
        """New settings from the settings window (cfg is the live config, already updated)."""
        self.cfg, self.ocfg = cfg, cfg["overlay"]
        self._fonts()
        self.lines = self.lines[-self.ocfg["max_lines"]:]
        self._capture_affinity()
        self._set_geom(self.height())
        self._sig = None
        self._update_visible()
        self._refresh()

    # ---- window styles
    def showEvent(self, e):
        super().showEvent(e)
        self._set_clickthrough(not self.move_mode)
        self._capture_affinity()

    def _capture_affinity(self):
        # hidden: our own text stays out of the screenshots we OCR and out of recordings (Windows 10 2004+)
        hide = self.ocfg.get("hide_from_capture", True)
        ctypes.windll.user32.SetWindowDisplayAffinity(int(self.winId()), 0x11 if hide else 0)

    def _set_clickthrough(self, on):
        hwnd = int(self.winId())
        u = ctypes.windll.user32
        style = u.GetWindowLongW(hwnd, GWL_EXSTYLE) | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
        style = style | WS_EX_TRANSPARENT if on else style & ~WS_EX_TRANSPARENT
        u.SetWindowLongW(hwnd, GWL_EXSTYLE, style)
        self.setWindowFlag(Qt.WindowTransparentForInput, on)
        self.show()
        u.SetWindowLongW(hwnd, GWL_EXSTYLE, style)

    def toggle_move_mode(self):
        self.move_mode = not self.move_mode
        self._set_clickthrough(not self.move_mode)
        if not self.move_mode:
            self._remember_dragged()
            self.on_moved(self.ocfg["x"], self.ocfg["y"])
        self._update_visible()
        self._refresh()

    def place(self, x, y, anchor="bottom"):
        """Put the overlay's bottom-left corner (anchor "bottom": it grows upward) or top-left corner (anchor
        "top": it grows downward) at (x, y), in logical screen coordinates."""
        self.ocfg["x"], self.ocfg["y"], self.ocfg["anchor"] = int(x), int(y), anchor
        self._set_geom(self.height())

    def _set_geom(self, h):
        x, y, w = self.ocfg["x"], self.ocfg["y"], self.ocfg["width"]
        if self.ocfg.get("anchor") == "top":
            top = y
            scr = QGuiApplication.screenAt(QPoint(x + 5, y + 5)) or QGuiApplication.primaryScreen()
            bottom = scr.availableGeometry().bottom() if scr else None
            if bottom is not None and top + h > bottom:      # keep the newest line on screen
                top = max(scr.availableGeometry().top(), bottom - h)
        else:
            top = y - h
        self.setGeometry(x, top, w, h)

    def _remember_dragged(self):
        """The user placed it: remember its bottom-left corner and stop following the chat box."""
        self.ocfg["x"], self.ocfg["y"] = self.x(), self.y() + self.height()
        self.ocfg["anchor"] = "bottom"
        self.ocfg["auto_position"] = False

    def _update_visible(self):
        """Shown unless the user hid it, or (option) no game is open. Always shown while being moved."""
        want = self.move_mode or (not self.hidden_by_user and (
            self.in_game is not False or not self.ocfg.get("only_in_game", True)))
        if want != self.isVisible():
            self.setVisible(want)

    def set_in_game(self, open_):
        if open_ == "lobby_over":              # left champ select / the lobby: its chat is over
            open_ = False
            self.lines = [l for l in self.lines if l.get("scope") != "Lobby"]
            self._refresh()
        if open_ is True and self.in_game != True:
            self.lines = [l for l in self.lines if l.get("scope") != "Lobby"]    # the lobby is over
            self._refresh()
        self.in_game = open_
        self._update_visible()

    def toggle_visible(self):
        self.hidden_by_user = not self.hidden_by_user
        self._update_visible()
        return not self.hidden_by_user

    # ---- data
    def add_line(self, d):
        if d.get("replaces") is not None:
            for i, l in enumerate(self.lines):
                if l.get("uid") == d["replaces"]:
                    d["t"] = l["t"]                  # a better read of a line already shown: swap it in place
                    self.lines[i] = d
                    return                           # drawn by the next tick (at most 250 ms)
        d["t"] = time.monotonic()
        if d.get("replaces") is not None and d.get("ts"):
            # a late, better read of a line that was never shown: put it in time order, not at the bottom
            sec = _ts_secs(d["ts"])
            at = next((i for i, l in enumerate(self.lines) if l.get("ts") and _ts_secs(l["ts"]) > sec),
                      len(self.lines))
            self.lines.insert(at, d)
        else:
            self.lines.append(d)
        self.lines = self.lines[-self.ocfg["max_lines"]:]
        # no redraw here: the 250 ms tick draws all lines that came in since, so a burst of messages costs one
        # redraw (and one resize) of the window over the game instead of one per line

    def game_over(self):
        """The game ended: its enemy timers no longer mean anything; messages go too unless the user keeps them."""
        self.timers.active.clear()
        if self.ocfg.get("clear_after_game", True):
            self.lines = []
        self._refresh()

    def set_status(self, s):
        self.status = s
        self._refresh()

    def _refresh(self):
        now = time.monotonic()
        keep = self.ocfg.get("line_seconds") or 0          # 0 = lines stay until newer ones push them out
        if keep > 0:
            # the client's chat (champ select) is slow: its lines stay for the whole lobby
            self.lines = [l for l in self.lines if now - l["t"] < keep or l.get("scope") == "Lobby"]
        # repaint only when what is shown changed (timer seconds tick, a new line, the status): an idle overlay
        # costs nothing, which matters while it sits on top of the game
        sig = (self.move_mode, self.status, tuple((c, lab, int(rem), st) for c, _sp, lab, rem, st in self.timers.view()),
               tuple((id(l), l.get("text")) for l in self.lines))
        if sig == getattr(self, "_sig", None):
            return
        self._sig = sig
        self._layout()
        self.update()

    # ---- drawing
    def _rows(self):
        rows = []   # (kind, payload)
        if self.status not in ("running", "chat found"):
            rows.append(("status", self.status))
        for c, s, label, rem, st in self.timers.view():
            rows.append(("timer", (c, label, rem, st)))
        if rows and any(k == "timer" for k, _ in rows) and self.lines:
            rows.append(("gap", None))
        show_orig = self.cfg["translation"].get("show_original", True)
        for l in self.lines:
            rows.append(("chat", l))
            if show_orig and l["translated"]:
                rows.append(("orig", l))
        if not rows:
            rows.append(("status", "watching chat"))   # never fully invisible: shows the app is running
        return rows

    def _row_h(self, kind, d=None):
        fm = QFontMetrics(self.small if kind in ("orig", "status") else self.font)
        if kind == "gap":
            return 6
        return (fm.height() + 2) * max(1, len(self._chat_lines(kind, d)) if kind in ("chat", "orig") else 1)

    @staticmethod
    def _split(text, font, first_w, rest_w):
        """Word-wrap text: the first line first_w wide, the others rest_w. Breaks at spaces; a word longer than a
        line (or text without spaces) breaks anywhere."""
        fm = QFontMetrics(font)
        out, w = [], first_w
        text = text.strip()
        while text:
            if fm.horizontalAdvance(text) <= w:
                out.append(text)
                break
            n = 1
            while n < len(text) and fm.horizontalAdvance(text[:n + 1]) <= w:
                n += 1
            cut = text.rfind(" ", 0, n + 1)
            if cut <= 0:
                cut = n
            out.append(text[:cut].rstrip())
            text, w = text[cut:].lstrip(), rest_w
        return out or [""]

    def _chat_lines(self, kind, d):
        """The wrapped lines of a chat row (translation) or orig row (original text) at the overlay's width."""
        W = self.width()
        if kind == "chat":
            x2 = self._head_w(d)
            key = ("c", d.get("text"), W, x2)
            if d.get("_wrap_key") != key:
                d["_wrap_key"], d["_wrap"] = key, self._split(d["text"], self.font, W - 10 - x2, W - 36)
            return d["_wrap"]
        key = ("o", d.get("original"), W)
        if d.get("_owrap_key") != key:
            d["_owrap_key"], d["_owrap"] = key, self._split(d["original"], self.small, W - 36, W - 36)
        return d["_owrap"]

    def _head_w(self, d):
        """Where a chat row's text starts: after "[Scope] Name", its badges and ": "."""
        tag = f"[{d['scope']}] " if d.get("scope") else ""
        w = 10 + QFontMetrics(self.bold).horizontalAdvance(f"{tag}{d['name']}")
        fs = QFontMetrics(self.badge)
        for b in _badges(d):
            w += 4 + fs.horizontalAdvance(t(b)) + 8
        return w + QFontMetrics(self.bold).horizontalAdvance(": ")

    def _wrap(self, text, font, width):
        fm = QFontMetrics(font)
        return fm.elidedText(text, Qt.ElideRight, width)

    def _layout(self):
        rows = self._rows()
        h = sum(self._row_h(k, d) for k, d in rows) + (16 if rows or self.move_mode else 0)
        h = max(h, 40 if self.move_mode else 1)
        if h != self.height() and self._drag is None:
            # the config position is the bottom-left corner (grows upward, newest line stays put),
            # or the top-left corner when placed under the chat box (grows downward)
            self._set_geom(h)

    @staticmethod
    def _text(p, rect, flags, text):
        """Text with a thin dark shadow, readable on a light background."""
        pen = p.pen()
        p.setPen(QColor(0, 0, 0, 200))
        for dx, dy in ((1, 1), (-1, 1), (1, -1), (-1, -1)):
            p.drawText(rect.translated(dx, dy), flags, text)
        p.setPen(pen)
        p.drawText(rect, flags, text)

    def paintEvent(self, e):
        self.paints = getattr(self, "paints", 0) + 1
        rows = self._rows()
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        W = self.width()
        if rows or self.move_mode:
            p.setPen(Qt.NoPen)
            p.setBrush(QColor(12, 14, 20, int(255 * self.ocfg["opacity"])))
            p.drawRoundedRect(self.rect(), 8, 8)
        if self.move_mode:
            p.setPen(QPen(QColor(255, 200, 60), 2, Qt.DashLine))
            p.setBrush(Qt.NoBrush)
            p.drawRoundedRect(self.rect().adjusted(1, 1, -1, -1), 8, 8)
            p.setFont(self.small)
            p.setPen(QColor(255, 200, 60))
            p.drawText(QRect(0, 0, W - 8, 20), Qt.AlignRight | Qt.AlignVCenter, t("drag to move · hotkey again to lock"))
        y = 8
        for kind, d in rows:
            rh = self._row_h(kind, d)
            if kind == "status":
                p.setFont(self.small)
                p.setPen(QColor(180, 180, 190))
                self._text(p, QRect(10, y, W - 20, rh), Qt.AlignVCenter, "LoL chat: " + t(d))
            elif kind == "timer":
                champ, label, rem, st = d
                done = st == "done"
                if done:
                    p.setPen(Qt.NoPen)
                    p.setBrush(QColor(60, 200, 90, 110))
                    p.drawRoundedRect(QRect(6, y, W - 12, rh), 4, 4)
                p.setFont(self.bold)
                p.setPen(QColor(120, 255, 140) if done else QColor(255, 210, 90))
                txt = f"{champ} — {label} — {'READY' if done else fmt(rem)}"
                self._text(p, QRect(10, y, W - 20, rh), Qt.AlignVCenter, self._wrap(txt, self.bold, W - 20))
            elif kind == "chat":
                p.setFont(self.bold)
                tag = f"[{d['scope']}] " if d.get("scope") else ""
                head = f"{tag}{d['name']}"
                fm = QFontMetrics(self.bold)
                lh0 = QFontMetrics(self.font).height() + 2
                col = SCOPE_COL.get(d.get("scope"), QColor(200, 200, 210))
                p.setPen(col)
                self._text(p, QRect(10, y, W - 20, lh0), Qt.AlignVCenter, head)
                x = 10 + fm.horizontalAdvance(head)
                fs = QFontMetrics(self.badge)
                for b in _badges(d):                 # small coloured labels: [Tilted] [Flame] ...
                    bw = fs.horizontalAdvance(t(b)) + 8
                    p.setPen(Qt.NoPen)
                    p.setBrush(BADGE_COL[b])
                    p.drawRoundedRect(QRect(x + 4, y + (lh0 - fs.height()) // 2, bw, fs.height()), 4, 4)
                    p.setFont(self.badge)
                    p.setPen(QColor(255, 255, 255))
                    p.drawText(QRect(x + 4, y, bw, lh0), Qt.AlignCenter, t(b))
                    x += 4 + bw
                p.setFont(self.bold)
                p.setPen(col)
                self._text(p, QRect(x, y, W - 10 - x, lh0), Qt.AlignVCenter, ": ")
                x2 = self._head_w(d)
                p.setFont(self.font)
                p.setPen(QColor(245, 245, 245))
                lh = QFontMetrics(self.font).height() + 2
                for n, part in enumerate(self._chat_lines("chat", d)):
                    x = x2 if n == 0 else 26
                    self._text(p, QRect(x, y + n * lh, W - 10 - x, lh), Qt.AlignVCenter, part)
            elif kind == "orig":
                p.setFont(self.small)
                p.setPen(QColor(150, 150, 160))
                lh = QFontMetrics(self.small).height() + 2
                for n, part in enumerate(self._chat_lines("orig", d)):
                    self._text(p, QRect(26, y + n * lh, W - 36, lh), Qt.AlignVCenter, part)
            y += rh
        p.end()

    # ---- dragging (move mode only)
    def mousePressEvent(self, e):
        if self.move_mode and e.button() == Qt.LeftButton:
            self._drag = e.globalPosition().toPoint() - self.frameGeometry().topLeft()

    def mouseMoveEvent(self, e):
        if self.move_mode and self._drag is not None:
            self.move(e.globalPosition().toPoint() - self._drag)

    def mouseReleaseEvent(self, e):
        if self._drag is None:
            return
        self._drag = None
        # saved straight away (not only when move mode is locked), so a crash or a forced stop keeps it
        self._remember_dragged()
        self.on_moved(self.ocfg["x"], self.ocfg["y"])


class CalibrationWindow(QWidget):
    """Full-screen screenshot; drag a rectangle around the chat box. Enter/release = confirm, Esc = cancel."""

    def __init__(self, frame_bgr, screen_geom, on_done):
        super().__init__(None, Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool)
        h, w = frame_bgr.shape[:2]
        rgb = frame_bgr[:, :, ::-1].copy()
        self.img = QPixmap.fromImage(QImage(rgb.data, w, h, 3 * w, QImage.Format_RGB888).copy())
        self.img_size = (w, h)
        self.on_done = on_done
        self.a = self.b = None
        self.setGeometry(screen_geom)
        self.setCursor(Qt.CrossCursor)

    def keyPressEvent(self, e):
        if e.key() == Qt.Key_Escape:
            self.close()
            self.on_done(None)

    def mousePressEvent(self, e):
        self.a = self.b = e.position().toPoint()
        self.update()

    def mouseMoveEvent(self, e):
        self.b = e.position().toPoint()
        self.update()

    def mouseReleaseEvent(self, e):
        r = QRect(self.a, self.b).normalized()
        sx, sy = self.img_size[0] / self.width(), self.img_size[1] / self.height()
        self.close()
        if r.width() > 20 and r.height() > 20:
            self.on_done((int(r.x() * sx), int(r.y() * sy), int(r.width() * sx), int(r.height() * sy)))
        else:
            self.on_done(None)

    def paintEvent(self, e):
        p = QPainter(self)
        p.drawPixmap(self.rect(), self.img)
        p.fillRect(self.rect(), QColor(0, 0, 0, 120))
        if self.a and self.b:
            r = QRect(self.a, self.b).normalized()
            src = QRect(int(r.x() * self.img_size[0] / self.width()), int(r.y() * self.img_size[1] / self.height()),
                        int(r.width() * self.img_size[0] / self.width()),
                        int(r.height() * self.img_size[1] / self.height()))
            p.drawPixmap(r, self.img, src)
            p.setPen(QPen(QColor(255, 200, 60), 2))
            p.drawRect(r)
        p.setPen(QColor(255, 255, 255))
        from .fonts import font
        p.setFont(font(16, QFont.Bold))
        p.drawText(self.rect().adjusted(0, 40, 0, 0), Qt.AlignHCenter | Qt.AlignTop,
                   t("Drag a rectangle around the chat box (all chat lines).  Esc = cancel"))
        p.end()
