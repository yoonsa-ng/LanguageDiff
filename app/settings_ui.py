"""Settings window: languages, translation services, overlay look, timers, hotkeys, performance.
Opens from the tray icon, and by itself on first run. Save writes config.json and applies the changes
without restarting."""
import copy
import threading

from PySide6.QtCore import Qt, Signal
from PySide6.QtGui import QKeySequence
from PySide6.QtWidgets import (QAbstractItemView, QCheckBox, QComboBox, QDialog, QFormLayout, QFrame,
                               QGroupBox, QHBoxLayout, QKeySequenceEdit, QLabel, QLineEdit, QListWidget,
                               QListWidgetItem, QMessageBox, QProgressBar, QPushButton, QSlider, QSpinBox,
                               QScrollArea, QTabWidget, QVBoxLayout, QWidget)

from . import languages
from .hotkeys import parse as parse_hotkey
from .i18n import UI_LANGUAGES, t

HOTKEY_LABELS = {
    "toggle_overlay": "Show / hide the overlay",
    "pause": "Pause / resume reading chat",
    "move_mode": "Move the overlay (press again to lock)",
    "recalibrate": "Mark the chat box by hand",
    "quit": "Quit the app",
}
SERVICES = {"deepl": "DeepL", "azure": "Microsoft Azure Translator", "google": "Google Cloud Translation"}
TIMESTAMPS = "Esc → Interface → Chat → Show timestamps"


def _note(text):
    lab = QLabel(text)
    lab.setWordWrap(True)
    lab.setStyleSheet("color: palette(mid);")
    return lab


def _hotkey_to_seq(s):
    return QKeySequence("+".join(p.capitalize() if len(p) > 1 else p.upper() for p in s.split("+")))


def _seq_to_hotkey(seq):
    txt = seq.toString(QKeySequence.PortableText)
    if not txt:
        return ""
    return txt.split(",")[0].strip().lower().replace("meta", "win")


def _scrolling(page):
    """A tab's page in a scroll area: the window can be shorter than its longest tab."""
    sa = QScrollArea()
    sa.setWidgetResizable(True)
    sa.setFrameShape(QFrame.NoFrame)
    sa.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
    sa.setWidget(page)
    return sa


class SettingsWindow(QDialog):
    """on_save(new_cfg) is called with the edited copy; the caller applies and stores it."""
    _tested = Signal(str, str)        # (service, message) from a test thread
    _dl_progress = Signal(int, int)   # offline pack download: (done, total) MB
    _dl_step = Signal(str)            # which pack is downloading
    _dl_done = Signal(str)            # "" = ok, else the error

    def __init__(self, cfg, on_save, first_run=False, on_move_overlay=None, on_mark_chat=None, on_report=None, on_quit=None,
                 phrases=None):
        super().__init__(None, Qt.Window)
        self.phrases = phrases          # the phrase book (recap tab): the last recap, and the phrases known
        self.setWindowTitle(t("LanguageDiff — Settings"))
        self.resize(640, 760)          # the tabs scroll when they are longer than this
        self.cfg = copy.deepcopy(cfg)
        self.on_save = on_save
        self.on_move_overlay = on_move_overlay
        self.on_mark_chat = on_mark_chat
        self.on_quit = on_quit
        self.quietly = False      # True: close without quitting (window rebuilt after a language change)
        self._dl_cancel = False
        self.setMinimumWidth(600)
        lay = QVBoxLayout(self)
        self.status = QLabel()
        self.status.setStyleSheet("font-weight: bold;")
        lay.addWidget(self.status)
        if first_run:
            hello = QLabel(t("<b>Welcome!</b> This app reads League of Legends chat from your screen, translates "
                             "it, and shows enemy cooldown timers from pings. It only looks at screen pixels: "
                             "nothing touches the game. Run League in <b>borderless</b> mode and turn on <b>chat "
                             "timestamps</b> (in game: {path}).<br><br>Pick your language and add a free "
                             "translation key, then press Save. You can come back here from the tray icon at "
                             "any time.", path=TIMESTAMPS))
            hello.setWordWrap(True)
            lay.addWidget(hello)
        tabs = QTabWidget()
        for page, name in ((self._languages_tab(), "Languages"), (self._translation_tab(), "Translation"),
                           (self._overlay_tab(), "Overlay"), (self._timers_tab(), "Timers"),
                           (self._hotkeys_tab(), "Hotkeys"), (self._performance_tab(), "Performance")):
            tabs.addTab(_scrolling(page), t(name))
        self.recap_page = tabs.addTab(self._recap_tab(), t("Recap"))      # its cards scroll on their own
        tabs.currentChanged.connect(lambda i: i == self.recap_page and self.show_recap())
        lay.addWidget(tabs)
        self.error = QLabel()
        self.error.setStyleSheet("color: #d9534f;")
        self.error.setWordWrap(True)
        lay.addWidget(self.error)
        bottom = QHBoxLayout()
        if on_report:
            rb = QPushButton(t("Report a problem…"))
            rb.clicked.connect(on_report)
            bottom.addWidget(rb)
        bottom.addStretch(1)
        self.saved = QLabel()
        bottom.addWidget(self.saved)
        sb = QPushButton(t("Save"))
        sb.setDefault(True)
        sb.clicked.connect(self._save)
        bottom.addWidget(sb)
        qb = QPushButton(t("Quit (closes the overlay)"))
        qb.clicked.connect(self.close)
        bottom.addWidget(qb)
        lay.addLayout(bottom)
        lay.addWidget(_note(t("Minimise this window while you play. Closing it quits the app and removes the "
                              "overlay. The tray icon (bottom right) brings it back.")))
        self._tested.connect(self._show_test)
        self._dl_progress.connect(self._on_dl_progress)
        self._dl_done.connect(self._on_dl_done)
        self._dl_step.connect(self._on_dl_step)

    # ---- tabs
    def _languages_tab(self):
        w = QWidget()
        f = QFormLayout(w)
        self.ui_lang = QComboBox()
        self.ui_lang.addItem(t("Same as Windows"), "auto")
        for code, name in UI_LANGUAGES.items():
            self.ui_lang.addItem(name, code)
        self.ui_lang.setCurrentIndex(max(0, self.ui_lang.findData(self.cfg["app"].get("ui_language", "auto"))))
        f.addRow(t("App language:"), self.ui_lang)
        self.target = QComboBox()
        for code, row in languages.TARGETS.items():
            self.target.addItem(t(row[0]), code)
        self.target.setCurrentIndex(max(0, self.target.findData(self.cfg["languages"]["target"])))
        f.addRow(t("Translate chat into:"), self.target)
        f.addRow(_note(t("Messages already in this language are shown as they are.")))
        box = QGroupBox(t("Chat languages to read"))
        bl = QVBoxLayout(box)
        self.read = {}
        for key, (label, ready) in languages.READ.items():
            cb = QCheckBox(t(label) if ready else t(label) + " " + t("(coming soon)"))
            cb.setChecked(key in self.cfg["languages"]["read"] or key == "latin")
            cb.setEnabled(ready and key != "latin")       # Latin is always on
            self.read[key] = cb
            bl.addWidget(cb)
        bl.addWidget(_note(t("Each extra script adds a little reading work, so only tick what you see in your "
                             "games. Chat timestamps must be on in League ({path}): the app finds chat lines by "
                             "them. Cooldown timers need an English game client.", path=TIMESTAMPS)))
        f.addRow(box)
        return w

    def _translation_tab(self):
        w = QWidget()
        v = QVBoxLayout(w)
        tc = self.cfg["translation"]
        order = tc["backend"] if isinstance(tc["backend"], list) else [tc["backend"]]
        v.addWidget(_note(t("Online services translate much better than the offline one. Free plans: DeepL API "
                            "Free gives a one-time 1,000,000 characters; Azure Translator F0 gives 2,000,000 "
                            "characters every month.")))
        # order of the online services: checkable, drag or use the arrows
        g = QGroupBox(t("Online services, tried from the top"))
        gh = QHBoxLayout()
        self.services = QListWidget()
        self.services.setDragDropMode(QAbstractItemView.InternalMove)
        self.services.setMaximumHeight(72)
        names = [n for n in order if n in SERVICES] + [n for n in ("azure", "deepl") if n not in order]
        for n in names:
            it = QListWidgetItem(SERVICES[n])
            it.setData(Qt.UserRole, n)
            it.setFlags(it.flags() | Qt.ItemIsUserCheckable)
            it.setCheckState(Qt.Checked if n in order else Qt.Unchecked)
            self.services.addItem(it)
        gh.addWidget(self.services, 1)
        arrows = QVBoxLayout()
        for txt, d in (("▲", -1), ("▼", 1)):
            b = QPushButton(txt)
            b.setFixedWidth(36)
            b.setToolTip(t("Move up") if d < 0 else t("Move down"))
            b.clicked.connect(lambda _=False, d=d: self._move_service(d))
            arrows.addWidget(b)
        arrows.addStretch(1)
        gh.addLayout(arrows)
        # each service's key, in the same box
        go = QVBoxLayout(g)
        go.addLayout(gh)
        gf = QFormLayout()
        self.azure_key = self._secret(tc.get("azure_key", ""))
        from .azure_regions import RegionBox
        self.azure_region = RegionBox(tc.get("azure_region", ""))
        self.azure_msg = QLabel()
        self.azure_msg.setWordWrap(True)
        row = QHBoxLayout()
        row.addWidget(self.azure_key[0], 1)
        row.addWidget(self._test_button("azure"))
        gf.addRow("Azure " + t("Key:"), row)
        gf.addRow("Azure " + t("Region:"), self.azure_region)
        gf.addRow("", self.azure_msg)
        self.deepl_key = self._secret(tc.get("deepl_api_key", ""))
        self.deepl_msg = QLabel()
        self.deepl_msg.setWordWrap(True)
        row = QHBoxLayout()
        row.addWidget(self.deepl_key[0], 1)
        row.addWidget(self._test_button("deepl"))
        gf.addRow("DeepL " + t("Key:"), row)
        gf.addRow("", self.deepl_msg)
        go.addLayout(gf)
        self._key_form = gf
        gf.setRowVisible(self.deepl_msg, False)      # a test's result shows here once there is one
        gf.setRowVisible(self.azure_msg, False)
        go.addWidget(_note(t("If the first service fails, runs out of free characters or leaves a message "
                             "untranslated, the next one takes over. Untick a service to stop using it.")))
        # free keys: each opens a step-by-step guide
        for service, text in (("azure", t("How to get a free Azure key (2,000,000 characters every month), step by "
                                          "step")),
                              ("deepl", t("How to get a free DeepL key (1,000,000 characters once), step by step"))):
            link = QLabel(f"<a href='{service}'>{text}</a>")
            link.setTextFormat(Qt.RichText)
            link.setTextInteractionFlags(Qt.LinksAccessibleByMouse)
            link.linkActivated.connect(self._key_guide)
            go.addWidget(link)
        v.addWidget(g)
        # offline
        g = QGroupBox(t("Offline translator"))
        gv = QVBoxLayout(g)
        self.use_argos = QCheckBox(t("Use offline language packs when the online services fail (lower quality)"))
        self.use_argos.setChecked("argos" in order)
        gv.addWidget(self.use_argos)
        gv.addWidget(_note(t("The all-language model translates any chat language straight into the language "
                             "chosen above. Packs for single languages are a little better for some. Tick what "
                             "you want, then press Apply.")))
        self.packs = QListWidget()
        self.packs.setMinimumHeight(150)
        self.packs.setWordWrap(True)
        self.packs.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self._want = {}          # pack id -> ticked, for changes not applied yet
        self.packs.itemChanged.connect(self._pack_ticked)
        gv.addWidget(self.packs)
        row = QHBoxLayout()
        self.offline_msg = QLabel()
        self.offline_msg.setWordWrap(True)
        self.offline_btn = QPushButton(t("Apply…"))
        self.offline_btn.clicked.connect(self._offline_clicked)
        row.addWidget(self.offline_msg, 1)
        row.addWidget(self.offline_btn)
        gv.addLayout(row)
        self.offline_bar = QProgressBar()
        self.offline_bar.hide()
        gv.addWidget(self.offline_bar)
        v.addWidget(g)
        self._last_target = self.target.currentData()
        self._offline_state()
        self.target.currentIndexChanged.connect(self._target_changed)
        self.show_original = QCheckBox(t("Show the original message under each translation"))
        self.show_original.setChecked(tc.get("show_original", True))
        v.addWidget(self.show_original)
        extra = QGroupBox(t("Extras"))
        ev = QVBoxLayout(extra)
        self.extras = {}
        for key, label in (
                ("lobby_chat", "Translate the client's chat too (champ select, party and post-game lobby)"),
                ("tone_badges", "Show a badge for what each message is for: Shotcall, Question or Flame"),
                ("tilt_radar", "Mark players whose messages keep getting angrier as Tilted")):
            cb = QCheckBox(t(label))
            cb.setChecked(tc.get(key, True))
            ev.addWidget(cb)
            self.extras[key] = cb
        v.addWidget(extra)
        v.addStretch(1)
        return w

    def _overlay_tab(self):
        w = QWidget()
        f = QFormLayout(w)
        o = self.cfg["overlay"]
        self.font_size = self._spin(8, 28, o["font_size"], " pt")
        self.max_lines = self._spin(2, 30, o["max_lines"], " " + t("lines"))
        self.width_spin = self._spin(250, 1600, o["width"], " px", 10)
        self.line_seconds = self._spin(0, 600, o.get("line_seconds", 0) or 0, " s", 5)
        self.line_seconds.setSpecialValueText(t("never (newer messages push old ones out)"))
        self.opacity = QSlider(Qt.Horizontal)
        self.opacity.setRange(0, 100)
        self.opacity.setValue(int(round(o["opacity"] * 100)))
        self.opacity_val = QLabel()
        self.opacity.valueChanged.connect(lambda val: self.opacity_val.setText(f"{val}%"))
        self.opacity_val.setText(f"{self.opacity.value()}%")
        row = QHBoxLayout()
        row.addWidget(self.opacity)
        row.addWidget(self.opacity_val)
        f.addRow(t("Text size:"), self.font_size)
        f.addRow(t("Messages shown:"), self.max_lines)
        f.addRow(t("Width:"), self.width_spin)
        f.addRow(t("Background darkness:"), row)
        f.addRow(t("Messages disappear after:"), self.line_seconds)
        self.only_in_game = QCheckBox(t("Only show the overlay while a game is open"))
        self.only_in_game.setChecked(o.get("only_in_game", True))
        f.addRow(self.only_in_game)
        self.clear_after_game = QCheckBox(t("Clear all messages when the game ends"))
        self.clear_after_game.setChecked(o.get("clear_after_game", True))
        f.addRow(self.clear_after_game)
        self.position = QComboBox()
        self.position.addItem(t("Above the game's chat box (automatic)"), "above")
        self.position.addItem(t("Under the game's chat box (automatic)"), "below")
        self.position.addItem(t("Where I drag it"), "manual")
        self._show_position(o)
        f.addRow(t("Overlay position:"), self.position)
        self.hide_capture = QCheckBox(t("Hide the overlay from screenshots and recordings"))
        self.hide_capture.setChecked(o.get("hide_from_capture", True))
        f.addRow(self.hide_capture)
        btns = QHBoxLayout()
        if self.on_move_overlay:
            b = QPushButton(t("Move the overlay…"))
            b.clicked.connect(self.on_move_overlay)
            btns.addWidget(b)
        if self.on_mark_chat:
            b = QPushButton(t("Mark the chat box by hand…"))
            b.clicked.connect(self.on_mark_chat)
            btns.addWidget(b)
        btns.addStretch(1)
        f.addRow(btns)
        f.addRow(_note(t("Moving: drag the overlay, then press the move hotkey (or this button) again to lock "
                         "it.")))
        return w

    def _timers_tab(self):
        w = QWidget()
        v = QVBoxLayout(w)
        tm = self.cfg["timers"]
        self.timers_on = QCheckBox(t("Show enemy cooldown timers"))
        self.timers_on.setChecked(tm.get("enabled", True))
        v.addWidget(self.timers_on)
        v.addWidget(_note(t("When a teammate pings an enemy summoner spell or ultimate (\"Ahri used Flash\"), "
                            "a countdown appears above the chat. Uses base cooldowns (no ability haste). "
                            "Works with the English game client for now.")))
        self.board_levels = QCheckBox(t("Read enemy levels from the Tab scoreboard (for ultimate cooldowns)"))
        self.board_levels.setChecked(tm.get("scoreboard_levels", True))
        v.addWidget(self.board_levels)
        v.addWidget(_note(t("While you hold Tab, the app reads the enemies' levels so ultimate timers use the "
                            "right rank. Only the middle of the game window is read.")))
        v.addStretch(1)
        return w

    def _hotkeys_tab(self):
        w = QWidget()
        f = QFormLayout(w)
        warn = QLabel(t("<b>Hotkeys don't work while League is the active window</b>: the game keeps the "
                        "keyboard to itself. Alt+Tab out of the game first (or use the tray icon)."))
        warn.setWordWrap(True)
        f.addRow(warn)
        self.hk = {}
        for name, label in HOTKEY_LABELS.items():
            e = QKeySequenceEdit(_hotkey_to_seq(self.cfg["hotkeys"].get(name, "")))
            e.setMaximumSequenceLength(1)
            self.hk[name] = e
            f.addRow(t(label) + ":", e)
        f.addRow(_note(t("Click a box and press the new key combination. Use Ctrl/Alt/Shift plus a key that "
                         "League doesn't use.")))
        return w

    def _recap_tab(self):
        """The last game's phrases to learn (the same cards as the window after a game) and the ones known."""
        from .recap_ui import RecapView
        w = QWidget()
        v = QVBoxLayout(w)
        cb = QCheckBox(t("After each game, show the words and phrases to learn from its chat"))
        cb.setChecked(self.cfg["translation"].get("phrase_recap", True))
        self.extras["phrase_recap"] = cb                     # saved with the other translation options
        v.addWidget(cb)
        self.recap_view = RecapView(None, self._mark_known if self.phrases is not None else None)
        v.addWidget(self.recap_view, 1)
        g = QGroupBox(t("Words and phrases you know"))
        gv = QVBoxLayout(g)
        gv.addWidget(_note(t("They don't come up in recaps. Pick one and press \"Show it again\" to learn it again.")))
        self.known_list = QListWidget()
        self.known_list.setMaximumHeight(110)
        gv.addWidget(self.known_list)
        again = QPushButton(t("Show it again"))
        again.clicked.connect(self._unknow)
        row = QHBoxLayout()
        row.addStretch(1)
        row.addWidget(again)
        gv.addLayout(row)
        v.addWidget(g)
        self.show_recap()
        return w

    def show_recap(self, recap=None):
        """Show the last recap (or this one, just made) and the list of known phrases."""
        if self.phrases is None:
            return
        self.recap_view.set_recap(recap or self.phrases.last())
        self._fill_known()

    def _fill_known(self):
        self.known_list.clear()
        for key, term in sorted(self.phrases.known(), key=lambda kt: kt[1].lower()):
            it = QListWidgetItem(term)
            it.setData(Qt.UserRole, key)
            self.known_list.addItem(it)

    def _mark_known(self, key, known):
        self.phrases.set_known(key, known)
        self._fill_known()

    def _unknow(self):
        it = self.known_list.currentItem()
        if it is not None:
            self.phrases.set_known(it.data(Qt.UserRole), False)
            self.show_recap()

    def _performance_tab(self):
        w = QWidget()
        f = QFormLayout(w)
        c = self.cfg["capture"]
        self.fps = QComboBox()
        for label, val in (("2 per second (faster to show messages)", 2), ("1 per second (lighter)", 1),
                           ("1 every 2 seconds (lightest)", 0.5)):
            self.fps.addItem(t(label), val)
        self.fps.setCurrentIndex(max(0, self.fps.findData(c.get("fps", 2))))
        self.threads = self._spin(1, 8, c.get("ocr_threads", 2), " " + t("threads"))
        f.addRow(t("Chat checks:"), self.fps)
        f.addRow(t("Reading uses:"), self.threads)
        f.addRow(_note(t("The app runs at low priority on 2 CPU cores so the game always comes first. "
                         "Lower these only if you notice slowdowns.")))
        return w

    # ---- helpers
    def _spin(self, lo, hi, val, suffix="", step=1):
        s = QSpinBox()
        s.setRange(lo, hi)
        s.setSingleStep(step)
        s.setValue(int(val))
        s.setSuffix(suffix)
        return s

    def _secret(self, value):
        e = QLineEdit(value)
        e.setEchoMode(QLineEdit.Password)
        show = QCheckBox(t("show"))
        show.toggled.connect(lambda on: e.setEchoMode(QLineEdit.Normal if on else QLineEdit.Password))
        box = QWidget()
        h = QHBoxLayout(box)
        h.setContentsMargins(0, 0, 0, 0)
        h.addWidget(e, 1)
        h.addWidget(show)
        return box, e

    def _move_service(self, d):
        r = self.services.currentRow()
        if r < 0 or not 0 <= r + d < self.services.count():
            return
        it = self.services.takeItem(r)
        self.services.insertItem(r + d, it)
        self.services.setCurrentRow(r + d)

    def _test_button(self, service):
        b = QPushButton(t("Test"))
        b.clicked.connect(lambda: self._test(service))
        return b

    def _test(self, service):
        """Checks the key with a request that uses (almost) no characters; runs in a thread."""
        from .translate import Translator
        lab = self.deepl_msg if service == "deepl" else self.azure_msg
        lab.setText(t("testing…"))
        self._key_form.setRowVisible(lab, True)

        def run():
            tr = Translator([service], deepl_key=self.deepl_key[1].text().strip(),
                            azure_key=self.azure_key[1].text().strip(),
                            azure_region=self.azure_region.region())
            try:
                if service == "deepl":
                    if not tr.deepl_key:
                        raise ValueError(t("no key entered"))
                    used, limit = tr.deepl_usage()
                    msg = t("✔ works — {used} of {limit} characters used", used=f"{used:,}", limit=f"{limit:,}")
                else:
                    if not tr.azure_key:
                        raise ValueError(t("no key entered"))
                    out = tr._azure("hola", "es", "en")
                    msg = t("✔ works") + f" — \"hola\" → \"{out}\""
            except Exception as e:
                code = getattr(e, "code", None)
                msg = {401: t("✘ key not accepted"), 403: t("✘ key not accepted (or wrong region)"),
                       456: t("✘ free characters used up")}.get(code, f"✘ {e}")
            self._tested.emit(service, msg)
        threading.Thread(target=run, daemon=True).start()

    def _key_guide(self, service):
        """The step-by-step window for getting a free key; the key it is given goes into the box above."""
        from .key_guide import KeyGuide
        def use(key, region=None):
            (self.azure_key if service == "azure" else self.deepl_key)[1].setText(key)
            if service == "azure" and region is not None:
                self.azure_region.set_region(region)
            self._test(service)
        g = KeyGuide(service, use, self)
        g.show()

    def _show_test(self, service, msg):
        lab = self.deepl_msg if service == "deepl" else self.azure_msg
        lab.setText(msg)
        self._key_form.setRowVisible(lab, bool(msg))

    # ---- offline language packs
    @staticmethod
    def _pack_lang(code):
        """Argos code -> a name for the list ('pb' is Brazilian Portuguese, 'zt' Traditional Chinese)."""
        from .languages import target_name
        return t(target_name({"pb": "pt", "zh": "zh-Hans", "zt": "zh-Hant"}.get(code, code)))

    def _offline_state(self):
        """Fill the list for the language chosen above: the all-language model, then the packs that translate
        straight into that language, then packs on disk that it doesn't use (so they can be removed)."""
        from . import offline
        self.packs.blockSignals(True)
        self.packs.clear()
        if not offline.libraries_ok():
            self.packs.hide()
            self.offline_btn.hide()
            self.offline_msg.setText(t("Not available in this version."))
            self.use_argos.setChecked(False)
            self.use_argos.setEnabled(False)
            self.packs.blockSignals(False)
            return
        have = offline.installed_packs()
        target = self.target.currentData()
        own = target.split("-")[0].lower()
        useful = [p for p in offline.packs_into(target) if offline.PACKS[p][0] != own]
        unused = [p for p in offline.PACKS if p in have and p not in useful]
        for pid in [offline.M2M] + useful + unused:
            if pid == offline.M2M:
                text = f"{t('All languages, direct (M2M-100)')}   ·   {offline.M2M_MB} MB   ·   " + \
                       t("recommended: covers Korean and every language without its own pack")
            else:
                f, to = offline.PACKS[pid][:2]
                text = f"{self._pack_lang(f) if f != 'en' else t('English')} → " \
                       f"{self._pack_lang(to) if to != 'en' else t('English')}   ·   {offline.size_mb(pid)} MB"
                if pid in unused:
                    text += "   ·   " + t("not used with the language chosen above")
                elif f in offline.PREFER_M2M:
                    text += "   ·   " + t("the all-language model translates this better")
            if pid in have:
                text += "   ·   " + t("installed")
            it = QListWidgetItem(text)
            it.setData(Qt.UserRole, pid)
            it.setFlags(it.flags() | Qt.ItemIsUserCheckable)
            it.setCheckState(Qt.Checked if self._want.get(pid, pid in have) else Qt.Unchecked)
            if pid in have and not offline.is_ours(pid):
                it.setFlags(it.flags() & ~Qt.ItemIsEnabled)
                it.setToolTip(t("Installed by another program: left in place."))
            self.packs.addItem(it)
        self.packs.blockSignals(False)
        self.use_argos.setEnabled(bool(have))
        if not have:
            self.use_argos.setChecked(False)
        self._offline_pending()

    def _pack_ticked(self, it):
        self._want[it.data(Qt.UserRole)] = it.checkState() == Qt.Checked
        self._offline_pending()

    def _target_changed(self, _i):
        """New overlay language: the packs follow it (once the user presses Apply). Each chat language that had
        a pack gets the pack straight into the new language, or the all-language model if there is none."""
        from . import offline
        old, new = self._last_target, self.target.currentData()
        self._last_target = new
        have = offline.installed_packs()
        self._target_hint = None
        if not (have or self.use_argos.isChecked()):        # only for people who use the offline packs
            self._offline_state()
            return
        into_new = set(offline.packs_into(new))
        own = new.split("-")[0].lower()
        for pid in list(offline.PACKS):
            ticked = self._want.get(pid, pid in have)
            if not ticked or pid in into_new:
                continue
            if offline.is_ours(pid) or pid not in have:
                self._want[pid] = False                    # doesn't translate into the new language
            src = offline.PACKS[pid][0]
            if src == own:
                continue
            nxt = offline.direct_pack(src, new)
            if nxt and src not in offline.PREFER_M2M:
                self._want[nxt] = True
            elif offline.m2m_code(src) and offline.m2m_code(new):
                self._want[offline.M2M] = True
        if not have and not any(self._want.values()):
            self._want[offline.M2M] = True                  # offline ticked but nothing downloaded yet
        self._target_hint = self._pack_lang(offline.pack_target(new)) if new != "en" else t("English")
        self._offline_state()

    def _offline_changes(self):
        from . import offline
        have = offline.installed_packs()
        add, drop = [], []
        for i in range(self.packs.count()):
            it = self.packs.item(i)
            pid, on = it.data(Qt.UserRole), it.checkState() == Qt.Checked
            if on and pid not in have:
                add.append(pid)
            elif not on and pid in have and offline.is_ours(pid):
                drop.append(pid)
        return add, drop

    def _offline_pending(self):
        from . import offline
        if self.offline_bar.isVisible():
            return
        add, drop = self._offline_changes()
        n = len(offline.installed_packs())
        parts = [t("Installed packs: {n}", n=n)]
        if add:
            parts.append(t("{mb} MB to download", mb=sum(offline.size_mb(p) for p in add)))
        if drop:
            parts.append(t("{n} to remove", n=len(drop)))
        if (add or drop) and getattr(self, "_target_hint", None):
            parts.append(t("Press Apply to get what {lang} needs", lang=self._target_hint))
        self.offline_msg.setText(".  ".join(parts))
        self.offline_btn.setText(t("Apply…"))
        self.offline_btn.setEnabled(bool(add or drop))

    def _offline_clicked(self):
        from . import offline
        if self.offline_bar.isVisible():            # downloading: the button cancels
            self._dl_cancel = True
            return
        add, drop = self._offline_changes()
        if add:
            mb = sum(offline.size_mb(p) for p in add)
            ok = QMessageBox.question(
                self, t("Download offline language packs?"),
                t("This downloads about {mb} MB of free translation models (Argos Translate packs from "
                  "argos-net.com, and Meta's M2M-100 from huggingface.co) and keeps them in your user "
                  "folder.\n\nThey only help when the online services are down or out of characters, and "
                  "translate worse than they do. The app keeps working while they download.\n\nDownload "
                  "now?", mb=mb))
            if ok != QMessageBox.Yes:
                return
        for pid in drop:
            offline.remove(pid)
            self._want.pop(pid, None)
        self._target_hint = None
        if not add:
            self._offline_state()
            return
        self._dl_cancel = False
        self._dl_added = bool(add)
        self.offline_bar.setRange(0, 0)
        self.offline_bar.show()
        self.offline_btn.setText(t("Cancel"))
        self.offline_btn.setEnabled(True)
        self.packs.setEnabled(False)
        names = {p: self.packs.item(i).text().split("   ·   ")[0]
                 for i in range(self.packs.count()) for p in [self.packs.item(i).data(Qt.UserRole)]}

        def run():
            try:
                for i, pid in enumerate(add, 1):
                    self._dl_step.emit(t("Downloading {name} ({i} of {n})…", name=names.get(pid, pid), i=i,
                                         n=len(add)))
                    offline.download(pid, lambda d, tot: self._dl_progress.emit(d >> 20, tot >> 20),
                                     cancelled=lambda: self._dl_cancel)
                self._dl_done.emit("")
            except Exception as e:
                self._dl_done.emit(str(e) or e.__class__.__name__)
        threading.Thread(target=run, daemon=True).start()

    def _on_dl_step(self, text):
        self.offline_msg.setText(text)
        self.offline_bar.setRange(0, 0)

    def _on_dl_progress(self, done_mb, total_mb):
        if total_mb:
            self.offline_bar.setRange(0, total_mb)
            self.offline_bar.setValue(done_mb)
            self.offline_bar.setFormat(f"{done_mb} / {total_mb} MB")

    def _on_dl_done(self, err):
        self.offline_bar.hide()
        self.packs.setEnabled(True)
        if not err:
            self._want.clear()
            self._target_hint = None
        self._offline_state()
        if not err:
            self.use_argos.setChecked(True)
        elif err != "cancelled":
            self.offline_msg.setText(t("Download failed: {err}", err=err))

    # ---- save
    def _collect(self):
        """The edited settings, or None (with the reason shown) when something is invalid."""
        c = copy.deepcopy(self.cfg)
        hotkeys = {}
        for name, e in self.hk.items():
            combo = _seq_to_hotkey(e.keySequence())
            if not combo:
                continue
            try:
                parse_hotkey(combo)
            except ValueError as err:
                self.error.setText(t("Hotkey for “{name}”: {err}", name=t(HOTKEY_LABELS[name]), err=err))
                return None
            if combo in hotkeys.values():
                self.error.setText(t("{combo} is used for two actions.", combo=combo))
                return None
            hotkeys[name] = combo
        c["hotkeys"].update(hotkeys)
        c["app"]["ui_language"] = self.ui_lang.currentData()
        c["languages"]["target"] = self.target.currentData()
        c["languages"]["read"] = [k for k, cb in self.read.items() if cb.isChecked()]
        tc = c["translation"]
        tc["backend"] = [self.services.item(i).data(Qt.UserRole) for i in range(self.services.count())
                         if self.services.item(i).checkState() == Qt.Checked]
        if self.use_argos.isChecked():
            tc["backend"].append("argos")
        tc["deepl_api_key"] = self.deepl_key[1].text().strip()
        tc["azure_key"] = self.azure_key[1].text().strip()
        tc["azure_region"] = self.azure_region.region()
        tc["show_original"] = self.show_original.isChecked()
        for key, cb in self.extras.items():
            tc[key] = cb.isChecked()
        o = c["overlay"]
        o.update(font_size=self.font_size.value(), max_lines=self.max_lines.value(), width=self.width_spin.value(),
                 opacity=self.opacity.value() / 100, line_seconds=self.line_seconds.value(),
                 auto_position=self.position.currentData() != "manual",
                 auto_side=self.position.currentData() if self.position.currentData() != "manual"
                 else o.get("auto_side", "above"),
                 hide_from_capture=self.hide_capture.isChecked(),
                 clear_after_game=self.clear_after_game.isChecked(), only_in_game=self.only_in_game.isChecked())
        c["timers"]["enabled"] = self.timers_on.isChecked()
        c["timers"]["scoreboard_levels"] = self.board_levels.isChecked()
        c["capture"]["fps"] = self.fps.currentData()
        c["capture"]["ocr_threads"] = self.threads.value()
        c["app"]["setup_done"] = True
        self.error.setText("")
        return c

    def _save(self):
        c = self._collect()
        if c is None:
            return False
        self.cfg = copy.deepcopy(c)
        self.on_save(c)
        self.saved.setText(t("Saved ✔"))
        if self.packs.isVisible() and not self.offline_bar.isVisible() and any(self._offline_changes()):
            from PySide6.QtCore import QTimer
            QTimer.singleShot(0, self._offline_clicked)     # pack changes not applied yet: offer them now
        from PySide6.QtCore import QTimer
        QTimer.singleShot(2500, lambda: self.saved.setText(""))
        return True

    def overlay_moved(self, x, y):
        """The user dragged the overlay while this window is open: it no longer follows the chat box."""
        o = self.cfg["overlay"]
        o["x"], o["y"], o["anchor"], o["auto_position"] = x, y, "bottom", False
        self._show_position(o)

    def _show_position(self, o):
        mode = o.get("auto_side", "above") if o.get("auto_position", True) else "manual"
        self.position.setCurrentIndex(max(0, self.position.findData(mode)))

    def set_status(self, text):
        self.status.setText(t("Status: {s}", s=t(text)))

    def keyPressEvent(self, e):
        if e.key() == Qt.Key_Escape:      # Esc minimises instead of closing (closing quits the app)
            self.showMinimized()
            return
        super().keyPressEvent(e)

    def closeEvent(self, e):
        if self.quietly:
            self._dl_cancel = True
            return super().closeEvent(e)
        c = self._collect()
        if c is not None and c != self.cfg:
            ans = QMessageBox.question(self, t("Quit"), t("Save your changes before quitting?"),
                                       QMessageBox.Save | QMessageBox.Discard | QMessageBox.Cancel)
            if ans == QMessageBox.Cancel or (ans == QMessageBox.Save and not self._save()):
                e.ignore()
                return
        self._dl_cancel = True
        super().closeEvent(e)
        if self.on_quit:
            self.on_quit()
