r"""Where the app keeps its own files. From source: the project folder. As the packaged .exe: %APPDATA%\LanguageDiff,
because the install folder may not be writable and each Windows user needs their own settings and keys."""
import os
import sys
from pathlib import Path

FROZEN = getattr(sys, "frozen", False)
if FROZEN:
    _APPDATA = Path(os.environ.get("APPDATA", Path.home()))
    HOME = _APPDATA / "LanguageDiff"
    _OLD = _APPDATA / "LoLChatTranslator"      # the app's name before it became LanguageDiff
    if _OLD.is_dir() and not HOME.exists():
        try:
            _OLD.rename(HOME)                   # settings, keys and downloaded offline models come along
        except OSError:
            HOME = _OLD                         # in use (the old version still running): keep using it
else:
    HOME = Path(__file__).resolve().parents[1]
HOME.mkdir(parents=True, exist_ok=True)
CONFIG = HOME / "config.json"
LOGS = HOME / "logs"
