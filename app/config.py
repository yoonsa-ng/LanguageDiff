"""Config file (lolchat/config.json). Missing keys fall back to DEFAULTS; the file is created on first run.
API keys can also come from environment variables (DEEPL_API_KEY, AZURE_TRANSLATOR_KEY,
AZURE_TRANSLATOR_REGION, GOOGLE_API_KEY), which win over the file."""
import copy
import json
import os
from pathlib import Path

from .paths import CONFIG as PATH

DEFAULTS = {
    "app": {"setup_done": False,      # False: first run (welcome text in the window)
            "ui_language": "auto"},   # the app's own language: auto (= Windows) or a code in i18n.UI_LANGUAGES
    "languages": {
        "target": "en",               # shown in the overlay; codes in languages.TARGETS
        "read": ["latin"],            # chat scripts to read (languages.READ)
    },
    "translation": {
        # tried in order; a backend without a key is skipped, argos (offline) is always the last resort
        "backend": ["azure", "deepl", "argos"],   # tried in order; also: "google". Azure first: 2M free chars/month
        "deepl_api_key": "",           # free keys end in ":fx"
        "azure_key": "",               # Azure AI Translator (F0 free tier: 2M characters/month)
        "azure_region": "",            # the resource's region, e.g. "eastus" ("global" resources: leave empty)
        "google_api_key": "",
        "show_original": True,         # small dim Spanish line under each translation
        "lobby_chat": True,            # also the League client's chat: champ select, party and post-game lobby
        "tone_badges": True,           # [Shotcall] [Question] [Flame] next to messages
        "tilt_radar": True,            # [Tilted] next to a player whose messages keep getting angrier
        "phrase_recap": True,          # after each game: the foreign words and phrases that came up, to learn
    },
    # x, y = bottom-left corner of the overlay on screen (None = automatic: left side, above the chat)
    "overlay": {"x": None, "y": None, "auto_position": True,
                "auto_side": "above",   # "above" or "below" the game's chat box (when auto_position)
                "anchor": "bottom",     # y is the overlay's bottom edge (grows upward) or "top" (grows downward)
                "width": 520, "max_lines": 8, "opacity": 0.45, "font_size": 13,
                "line_seconds": 25, "hide_from_capture": True,
                "clear_after_game": True,    # empty the overlay when the game window closes
                "only_in_game": True},       # hide the overlay while no game window is open
    "hotkeys": {"toggle_overlay": "ctrl+shift+o", "recalibrate": "ctrl+shift+r", "pause": "ctrl+shift+p",
                "move_mode": "ctrl+shift+l", "quit": "ctrl+shift+q"},
    # overrides e.g. {"Teleport": 360}; scoreboard_levels: read enemy levels from the Tab scoreboard for ult ranks
    "timers": {"enabled": True, "spells": "all", "overrides": {}, "scoreboard_levels": True},
    "capture": {"monitor": 1, "fps": 2, "ocr_threads": 2},
    "calibration": {},                              # "WxH": [x, y, w, h], saved by manual calibration
    "debug_log": True,
}


def _merge(base, over):
    out = copy.deepcopy(base)
    for k, v in (over or {}).items():
        out[k] = _merge(out[k], v) if isinstance(v, dict) and isinstance(out.get(k), dict) else v
    return out


def load(path=PATH):
    user = json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}
    cfg = _merge(DEFAULTS, user)
    if path.exists() and "app" not in user:
        cfg["app"]["setup_done"] = True     # set up before the settings window existed
    if not path.exists():
        save(cfg, path)
    tr = cfg["translation"]
    tr["deepl_api_key"] = os.environ.get("DEEPL_API_KEY", tr["deepl_api_key"]).strip()
    tr["google_api_key"] = os.environ.get("GOOGLE_API_KEY", tr["google_api_key"]).strip()
    tr["azure_key"] = os.environ.get("AZURE_TRANSLATOR_KEY", tr["azure_key"]).strip()
    tr["azure_region"] = os.environ.get("AZURE_TRANSLATOR_REGION", tr["azure_region"]).strip()
    return cfg


def save(cfg, path=PATH):
    path.write_text(json.dumps(cfg, indent=2, ensure_ascii=False), encoding="utf-8")
