"""Fonts: Segoe UI for Latin text, Pretendard (bundled, SIL Open Font License: app/data/fonts) for Korean.

Qt picks the first family in the list that has a character, so Latin letters stay in Segoe UI and Hangul is
drawn in Pretendard instead of Windows' fallback (Malgun Gothic). Call load() once after the QApplication."""
from pathlib import Path

from PySide6.QtGui import QFont, QFontDatabase

FONTS = Path(__file__).resolve().parent / "data" / "fonts"
FAMILIES = ["Segoe UI"]


def load():
    """Register the bundled Pretendard files and make the pair the app's default font."""
    from PySide6.QtWidgets import QApplication
    for f in sorted(FONTS.glob("Pretendard-*.otf")):
        fams = QFontDatabase.applicationFontFamilies(QFontDatabase.addApplicationFont(str(f)))
        for fam in fams:
            if fam not in FAMILIES:
                FAMILIES.append(fam)
    app = QApplication.instance()
    if app is not None:
        base = app.font()
        base.setFamilies(FAMILIES)
        app.setFont(base)


def font(size, weight=QFont.Normal):
    f = QFont()
    f.setFamilies(FAMILIES)
    f.setPointSize(size)
    f.setWeight(weight)
    return f
