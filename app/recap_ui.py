"""The after-game phrase recap: a few cards with the words and phrases of the last game's foreign chat."""
from html import escape

from PySide6.QtCore import Qt
from PySide6.QtWidgets import (QCheckBox, QFrame, QGridLayout, QHBoxLayout, QLabel, QPushButton, QScrollArea,
                               QVBoxLayout, QWidget)

CARD_W = 430            # a column of cards per this many pixels of width

from .i18n import t
from .phrases import MASTERED

LANG = {"ko": "Korean", "zh": "Chinese", "es": "Spanish", "pt": "Portuguese", "en": "English", "ja": "Japanese",
        "ru": "Russian", "fr": "French", "de": "German", "tr": "Turkish", "pl": "Polish", "it": "Italian",
        "vi": "Vietnamese"}


def key_of(c):
    """The phrasebook key of a card (recaps saved before cards carried their key: worked out)."""
    return c.get("key") or (f"{c['lang']}:w:{c['term']}" if c.get("kind") == "word" else f"{c['lang']}:{c['term']}")


def _card(c, on_known=None):
    f = QFrame()
    f.setFrameShape(QFrame.StyledPanel)
    v = QVBoxLayout(f)
    lang = LANG.get(c["lang"], c["lang"].upper())
    head = f"<span style='font-size:17pt; font-weight:600'>{escape(c['term'])}</span>"
    if c.get("reading"):
        head += f"&nbsp;&nbsp;<span style='font-size:11pt; color:palette(mid)'>{escape(c['reading'])}</span>"
    head += f"&nbsp;&nbsp;<span style='color:palette(mid)'>· {escape(t(lang))}</span>"
    rows = [head]
    if c.get("literal"):
        rows.append(f"<b>{escape(t('Word by word:'))}</b> {escape(c['literal'])}")
    if c.get("meaning"):
        rows.append(f"<b>{escape(t('Meaning:'))}</b> {escape(c['meaning'])}")
    if c.get("note"):
        rows.append(f"<i>{escape(c['note'])}</i>")
    if c.get("example"):
        ex = f"“{escape(c['example'])}”"
        if c.get("example_tr") and c["example_tr"] != c["example"]:
            ex += f" → “{escape(c['example_tr'])}”"
        rows.append(f"<b>{escape(t('In your game:'))}</b> {ex}")
    seen = t("Mastered: it leaves the recap now") if c.get("mastered") else \
        t("Seen {n} of {total} times", n=c["seen"], total=MASTERED)
    rows.append(f"<span style='color:palette(mid)'>{escape(seen)}</span>")
    lab = QLabel("<br>".join(rows))
    lab.setTextFormat(Qt.RichText)
    lab.setWordWrap(True)
    lab.setTextInteractionFlags(Qt.TextSelectableByMouse)
    v.addWidget(lab)
    if on_known:
        cb = QCheckBox(t("I know this: don't show it again"))
        cb.toggled.connect(lambda on: on and on_known(c))
        v.addWidget(cb)
    return f


class RecapView(QWidget):
    """The recap's cards, with "I know this" on each: a card marked known makes room for the game's next phrase.
    Used by the window that opens after a game and by the Recap tab of the settings.
    on_known(key, known): a phrase marked known (or, undone, not)."""

    def __init__(self, recap=None, on_known=None):
        super().__init__()
        self.on_known = on_known
        self.undo = []                     # cards marked known here, the last one last
        v = QVBoxLayout(self)
        v.setContentsMargins(0, 0, 0, 0)
        self.intro = QLabel()
        self.intro.setWordWrap(True)
        v.addWidget(self.intro)
        self.scroll = QScrollArea()
        self.scroll.setWidgetResizable(True)
        self.scroll.setFrameShape(QFrame.NoFrame)
        v.addWidget(self.scroll, 1)
        row = QHBoxLayout()
        self.known_lab = QLabel()
        self.known_lab.setWordWrap(True)
        row.addWidget(self.known_lab, 1)
        self.undo_btn = QPushButton(t("Undo"))
        self.undo_btn.clicked.connect(self._undo)
        row.addWidget(self.undo_btn)
        v.addLayout(row)
        self.set_recap(recap)

    def set_recap(self, recap):
        self.recap = recap or {}
        self.undo = []
        self._fill()

    def _fill(self):
        """The cards not marked known: the first few of the game's, the spares moving up as cards go."""
        cards = [c for c in self.recap.get("cards") or [] if not c.get("known")]
        cards = cards[:self.recap.get("show", 5)]
        if cards:
            text = t("The words and phrases your teammates and opponents used most, to learn a little of their "
                     "language. Each one leaves the recap once you have seen it {n} times.", n=MASTERED)
            if self.recap.get("when"):
                text = f"<b>{escape(self.recap['when'])}</b> · " + escape(text)
            self.intro.setText(text)
        else:
            self.intro.setText(t("No foreign phrases were seen in the last game."))
        self._cards = [_card(c, self._known if self.on_known else None) for c in cards]
        self._cols = None
        self._lay_out()
        self.known_lab.setText(t("You know: {words}", words=", ".join(c["term"] for c in self.undo))
                               if self.undo else "")
        self.undo_btn.setVisible(bool(self.undo))

    def _columns(self):
        return max(1, min(len(self._cards) or 1, self.scroll.viewport().width() // CARD_W))

    def _lay_out(self):
        """The cards in as many columns as the width allows (a wide window: side by side)."""
        cols = self._columns()
        if cols == self._cols and self.scroll.widget() is not None:
            return
        self._cols = cols
        body = QWidget()
        bv = QVBoxLayout(body)
        grid = QGridLayout()
        grid.setAlignment(Qt.AlignTop)
        for i, f in enumerate(self._cards):
            grid.addWidget(f, i // cols, i % cols, Qt.AlignTop)
        for c in range(cols):
            grid.setColumnStretch(c, 1)
        bv.addLayout(grid)
        if self.recap.get("retired"):
            done = QLabel(t("Mastered: {words}", words=", ".join(self.recap["retired"])))
            done.setWordWrap(True)
            bv.addWidget(done)
        bv.addStretch(1)
        old = self.scroll.takeWidget()
        if old is not None:
            old.deleteLater()
        self.scroll.setWidget(body)

    def resizeEvent(self, e):
        super().resizeEvent(e)
        if getattr(self, "_cards", None) is not None:
            self._lay_out()

    def _known(self, c):
        c["known"] = True
        self.undo.append(c)
        self.on_known(key_of(c), True)
        self._fill()

    def _undo(self):
        if self.undo:
            c = self.undo.pop()
            c["known"] = False
            self.on_known(key_of(c), False)
            self._fill()


class RecapWindow(QWidget):
    """The recap, opened after each game (and from the tray). After a game it stays on top: the League client
    comes to the front a moment after the game closes and would cover it. It never takes the keyboard."""

    def __init__(self, recap, on_known=None, on_top=False):
        super().__init__(None, Qt.Window | (Qt.WindowStaysOnTopHint if on_top else Qt.Widget))
        self.setWindowTitle(t("Last game's phrases"))
        self.setAttribute(Qt.WA_ShowWithoutActivating)      # it does not take the keyboard from the client
        self.setAttribute(Qt.WA_DeleteOnClose)
        self.resize(560, 700)
        v = QVBoxLayout(self)
        self.view = RecapView(recap, on_known)
        v.addWidget(self.view, 1)
        row = QHBoxLayout()
        row.addStretch(1)
        close = QPushButton(t("Close"))
        close.clicked.connect(self.close)
        row.addWidget(close)
        v.addLayout(row)

    def not_on_top(self):
        """A new game started: no window may sit over the game."""
        if self.windowFlags() & Qt.WindowStaysOnTopHint:
            self.setWindowFlag(Qt.WindowStaysOnTopHint, False)
            self.show()                    # changing the flags hides the window (still without taking focus)
            self.lower()
