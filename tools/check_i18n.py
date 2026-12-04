"""Checks app/i18n_strings.py covers every t("...") text in the app, with the same {placeholders}.

    python tools/check_i18n.py
"""
import ast, glob, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
def strings():
    out=[]
    for f in ["lolchat.py"]+glob.glob("app/*.py"):
        tree=ast.parse(open(f,encoding="utf-8").read())
        for n in ast.walk(tree):
            if isinstance(n,ast.Call) and getattr(n.func,"id",None)=="t" and n.args and isinstance(n.args[0],ast.Constant):
                out.append(n.args[0].value)
    from app import languages, settings_ui
    out+= [r[0] for r in languages.TARGETS.values()] + [r[0] for r in languages.READ.values()] + list(settings_ui.HOTKEY_LABELS.values())
    out+= ["2 per second (faster to show messages)","1 per second (lighter)","1 every 2 seconds (lightest)"]
    out+= ["starting","paused","running","waiting for the game","looking for chat","chat found","watching chat","reading the client's chat","Shotcall","Question","Flame","Tilted"]
    from app import settings_ui as su
    import inspect, re as _re
    # the Extras checkboxes' labels are passed to t() in a loop
    out+= _re.findall(r'\("(?:lobby_chat|tone_badges|tilt_radar)",\s*"([^"]+)"\)',
                      inspect.getsource(su.SettingsWindow._translation_tab))
    seen=[]
    for s in out:
        if s not in seen: seen.append(s)
    return seen
def _unused():
    for s in strings(): print(repr(s))


if __name__ == "__main__":
    import re
    from app import i18n_strings as m
    need = strings()
    missing = [s for s in need if s not in m._KEYS]
    unused = [s for s in m._KEYS if s not in need]
    ph = lambda s: sorted(re.findall(r"\{\w+\}", s))
    bad = [(c, k) for c, d in m.STRINGS.items() for k, v in d.items() if ph(k) != ph(v)]
    for name, lst in (("missing", missing), ("unused", unused), ("placeholder mismatch", bad)):
        for x in lst:
            print(name, x)
    print("ok" if not (missing or bad) else "problems found")
