"""'Report a problem': zips the logs, the settings with every API key removed, and basic PC info onto the
Desktop, so the user can send one file with their bug report."""
import copy
import ctypes
import json
import platform
import time
import zipfile
from pathlib import Path

from .paths import LOGS, FROZEN
from .version import APP_ID, APP_NAME, VERSION

SECRET_WORDS = ("key", "token", "secret", "password")


def _clean(cfg):
    c = copy.deepcopy(cfg)

    def walk(d):
        for k, v in d.items():
            if isinstance(v, dict):
                walk(v)
            elif any(w in k.lower() for w in SECRET_WORDS) and v:
                d[k] = "(removed)"
    walk(c)
    return c


def _desktop():
    buf = ctypes.create_unicode_buffer(260)
    if ctypes.windll.shell32.SHGetFolderPathW(None, 0x0010, None, 0, buf) == 0 and buf.value:   # CSIDL_DESKTOPDIRECTORY
        return Path(buf.value)
    return Path.home() / "Desktop"


def _info():
    u = ctypes.windll.user32
    lines = [f"{APP_NAME} {VERSION} ({'app' if FROZEN else 'source'})",
             f"Windows: {platform.platform()}",
             f"CPU: {platform.processor()}",
             f"Screens: virtual desktop {u.GetSystemMetrics(78)}x{u.GetSystemMetrics(79)}, "
             f"main {u.GetSystemMetrics(0)}x{u.GetSystemMetrics(1)}",
             f"Created: {time.strftime('%Y-%m-%d %H:%M:%S')}"]
    try:
        from .gamewin import game_rect
        lines.append(f"League window: {game_rect(0, 0, (u.GetSystemMetrics(0), u.GetSystemMetrics(1))) or 'not open'}")
    except Exception as e:
        lines.append(f"League window: ? ({e})")
    return "\n".join(lines) + "\n"


SEND_LOG_BYTES = 4 * 1024 * 1024      # newest part of the log sent with a report (zips to ~10 %)


def _zip_bytes(cfg, include_log, log_limit=None):
    import io
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("info.txt", _info())
        if include_log:
            z.writestr("settings (keys removed).json", json.dumps(_clean(cfg), indent=2, ensure_ascii=False))
            logs = sorted(LOGS.glob("*.log*")) if LOGS.exists() else []
            if log_limit:            # sending: only the newest log, its last few MB
                logs = [f for f in logs if f.name == "debug.log"]
            for f in logs:
                data = f.read_bytes()
                if log_limit and len(data) > log_limit:
                    data = data[-log_limit:]
                z.writestr(f"logs/{f.name}", data)
    return buf.getvalue()


def file_name():
    return f"{APP_ID}-{VERSION}-report-{time.strftime('%Y%m%d-%H%M%S')}.zip"


def make(cfg):
    """Saves the full report (all logs) on the Desktop; returns its path."""
    out = _desktop() / file_name()
    out.write_bytes(_zip_bytes(cfg, include_log=True))
    return out


def send(cfg, message, contact="", include_log=True, timeout=60):
    """Posts the report to the relay (report_relay/, a Cloudflare Worker that emails it to the developer).
    Raises with a short reason on failure."""
    import base64
    import urllib.error
    import urllib.request
    from .i18n import current
    from .version import REPORT_URL
    body = {"app": APP_NAME, "version": VERSION, "ui_language": current(), "message": message.strip(),
            "contact": contact.strip() or None}
    # always attached: info.txt (app version, Windows, screen); the log and settings only if the user agrees
    body["attachment"] = {"filename": file_name(),
                          "data": base64.b64encode(_zip_bytes(cfg, include_log, SEND_LOG_BYTES)).decode()}
    req = urllib.request.Request(REPORT_URL, data=json.dumps(body).encode(), method="POST",
                                 headers={"Content-Type": "application/json",
                                          "User-Agent": f"{APP_ID}/{VERSION}"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            res = json.loads(r.read() or b"{}")
    except urllib.error.HTTPError as e:
        try:
            res = json.loads(e.read() or b"{}")
        except Exception:
            res = {}
        raise RuntimeError(res.get("error") or f"HTTP {e.code}") from None
    except urllib.error.URLError as e:
        raise RuntimeError(str(e.reason)) from None
    if not res.get("ok"):
        raise RuntimeError(res.get("error") or "unexpected reply")


def show_in_explorer(path):
    import subprocess
    subprocess.Popen(["explorer", "/select,", str(path)])
