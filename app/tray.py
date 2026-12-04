"""System tray icon: the app's only window besides the overlay. Right-click (or left-click) for the menu."""
from PySide6.QtCore import Qt
from pathlib import Path

from PySide6.QtGui import QAction, QIcon, QImage, QPixmap
from PySide6.QtWidgets import QMenu, QSystemTrayIcon

DATA = Path(__file__).resolve().parent / "data"


def make_icon(paused=False):
    """The flat logo (app/data/logo_ui.png: clear at taskbar, title bar and tray sizes; the .exe keeps the
    detailed artwork); grey while paused."""
    path = str(DATA / "logo_ui.png")
    img = QImage(path)
    if paused:
        img = img.convertToFormat(QImage.Format_Grayscale8).convertToFormat(QImage.Format_ARGB32)
        img.setAlphaChannel(QImage(path).convertToFormat(QImage.Format_Alpha8))
    icon = QIcon()
    for size in (16, 20, 24, 32, 40, 48, 64, 128, 256):
        icon.addPixmap(QPixmap.fromImage(img.scaled(size, size, Qt.KeepAspectRatio, Qt.SmoothTransformation)))
    return icon


class Tray(QSystemTrayIcon):
    """actions: dict of callbacks: settings, recap, toggle_overlay, pause, move, mark_chat, redetect, report, quit."""

    def __init__(self, actions, hotkeys):
        super().__init__(make_icon())
        self.actions = actions
        self._status = "starting"
        self.setToolTip("LanguageDiff")
        self.rebuild(hotkeys)
        self.activated.connect(self._clicked)

    def rebuild(self, hotkeys):
        """(Re)creates the menu: after a change of app language or hotkeys."""
        from .i18n import t
        shown = getattr(self, "show_act", None)
        paused = getattr(self, "pause_act", None)
        m = QMenu()
        self.status = m.addAction("")
        self.status.setEnabled(False)
        m.addSeparator()
        self._add(m, t("Open LanguageDiff"), "settings")
        self._add(m, t("Last game's phrases"), "recap")
        m.addSeparator()
        self.show_act = self._add(m, t("Show overlay"), "toggle_overlay", hotkeys.get("toggle_overlay"), checkable=True)
        self.show_act.setChecked(shown.isChecked() if shown else True)
        self.pause_act = self._add(m, t("Pause reading"), "pause", hotkeys.get("pause"), checkable=True)
        self.pause_act.setChecked(paused.isChecked() if paused else False)
        self._add(m, t("Move overlay"), "move", hotkeys.get("move_mode"))
        self._add(m, t("Find the chat box again"), "redetect")
        self._add(m, t("Mark the chat box by hand…"), "mark_chat", hotkeys.get("recalibrate"))
        m.addSeparator()
        self._add(m, t("Report a problem…"), "report")
        self._add(m, t("Quit (closes the overlay)"), "quit", hotkeys.get("quit"))
        self.menu = m              # keep a reference: Qt does not own a context menu
        self.setContextMenu(m)
        self.set_status(self._status)

    def _add(self, menu, text, key, hotkey=None, checkable=False):
        a = QAction(text + (f"	{hotkey.title()}" if hotkey else ""), menu)
        a.setCheckable(checkable)
        a.triggered.connect(lambda *_: self.actions[key]())
        menu.addAction(a)
        return a

    def _clicked(self, reason):
        if reason in (QSystemTrayIcon.Trigger, QSystemTrayIcon.DoubleClick):
            self.actions["settings"]()

    def set_status(self, text):
        from .i18n import t
        self._status = text
        s = t(text)
        self.status.setText(s[:1].upper() + s[1:])
        self.setToolTip(f"LanguageDiff — {s}")

    def set_paused(self, paused):
        self.pause_act.setChecked(paused)
        self.setIcon(make_icon(paused))

    def set_overlay_shown(self, shown):
        self.show_act.setChecked(shown)
