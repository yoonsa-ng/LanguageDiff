"""LoL chat translator + enemy cooldown timers (screen-capture overlay).

    python lolchat.py                      live: captures the monitor (run League in borderless mode)
    python lolchat.py --replay FILE.mp4 --start 1440    test: plays a recording through the same pipeline

Hotkeys and settings: config.json (created on first run). Debug log: logs/debug.log.
"""
import argparse
import signal
import sys
import time
from pathlib import Path

from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QFontMetrics
from PySide6.QtWidgets import QApplication

from app import config
from app.i18n import set_language, t
from app.capture import ScreenSource, VideoSource
from app.engine import Engine
from app.hotkeys import Hotkeys
from app.overlay import Bridge, Overlay, CalibrationWindow
from app.tray import Tray


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--replay", help="recording to play instead of capturing the screen (testing)")
    ap.add_argument("--start", type=float, default=0.0)
    ap.add_argument("--quit-after", type=float, default=0, help="seconds (testing)")
    ap.add_argument("--snapshot", help="folder: save an overlay image every 2 s (testing)")
    a = ap.parse_args()

    if not a.replay:
        # one copy at a time: a second one would draw a second overlay and lose the hotkeys to the first
        import ctypes
        global _instance_mutex
        _instance_mutex = ctypes.windll.kernel32.CreateMutexW(None, False, "Local\\lolchat-overlay")
        if ctypes.windll.kernel32.GetLastError() == 183:   # ERROR_ALREADY_EXISTS
            set_language(config.load()["app"].get("ui_language", "auto"))
            ctypes.windll.user32.MessageBoxW(None, t("LanguageDiff is already running: look for its icon "
                                                     "in the tray (bottom right)."), "LanguageDiff", 0x40)
            return
        # below-normal priority: Windows always gives League the CPU first, the OCR only uses what is left
        k32 = ctypes.windll.kernel32
        k32.GetCurrentProcess.restype = ctypes.c_void_p          # a 64-bit pseudo-handle, not a C int
        k32.SetPriorityClass.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        if not k32.SetPriorityClass(k32.GetCurrentProcess(), 0x4000):   # BELOW_NORMAL_PRIORITY_CLASS
            print("could not lower the process priority")
        from app import cpu
        if not cpu.limit():
            print("could not limit the CPUs used")
        cpu.keep_limited()

    cfg = config.load()
    set_language(cfg["app"].get("ui_language", "auto"))
    app = QApplication(sys.argv)
    app.setQuitOnLastWindowClosed(False)
    from app import fonts
    fonts.load()                          # Korean text in Pretendard (bundled)
    from app.tray import make_icon
    app.setWindowIcon(make_icon())        # the settings window and the taskbar show the logo
    screen = app.screens()[min(cfg["capture"]["monitor"], len(app.screens())) - 1]
    sg = screen.geometry()
    ocfg = cfg["overlay"]
    if ocfg["x"] is None:   # default: left edge, bottom just above the middle of the screen (clear of the chat)
        ocfg["x"], ocfg["y"] = sg.x() + int(sg.width() * 0.015), sg.y() + int(sg.height() * 0.55)

    src = VideoSource(a.replay, a.start) if a.replay else ScreenSource(cfg["capture"]["monitor"])
    bridge = Bridge()
    engine = Engine(cfg, src, on_line=bridge.line.emit, on_status=bridge.status.emit, on_region=bridge.region.emit,
                    on_game_end=bridge.game_end.emit, on_game_state=bridge.game_state.emit,
                    on_recap=bridge.recap.emit)
    def overlay_moved(x, y):
        config.save(cfg)                     # the position survives restarts (config.json)
        w_ = windows.get("settings")
        if w_ is not None:
            w_.overlay_moved(x, y)           # keep the open window in step (it would save stale values)
    windows = {}
    overlay = Overlay(cfg, engine.timers, on_moved=overlay_moved)
    bridge.line.connect(overlay.add_line)

    from app import offline
    from app.version import VERSION
    engine.log.info("LanguageDiff %s, app language %s, offline engine %s, offline model %s", VERSION,
                    cfg["app"].get("ui_language"), offline.libraries_ok(), sorted(offline.installed_packs()))

    # unexpected errors go to the log, so a bug report shows them
    def log_crash(exc_type, exc, tb):
        engine.log.error("unexpected error", exc_info=(exc_type, exc, tb))
    sys.excepthook = log_crash
    import threading
    threading.excepthook = lambda x: log_crash(x.exc_type, x.exc_value, x.exc_traceback)
    bridge.status.connect(overlay.set_status)
    bridge.game_end.connect(overlay.game_over)
    bridge.game_state.connect(overlay.set_in_game)

    last_region = {}

    def follow_chat(r):
        # until the user drags the overlay, keep it just above (or under) the game's chat box
        # (capture pixels -> Qt units)
        last_region["r"] = r
        o = cfg["overlay"]
        if o.get("auto_position", True) and not a.replay:
            dpr = screen.devicePixelRatio()
            if getattr(r, "lobby", False):
                # the League client's chat: under the client window, lined up with its chat panel, so it never
                # covers the chat (you can see it, and the app reads it). No room under it: above the client,
                # else beside it; only a client filling the screen leaves nothing but its chat panel.
                cx, cy, cw, ch = (v / dpr for v in r.client)
                x0, y0 = sg.x() + r.x / dpr, sg.y() + cy
                room = 6 * QFontMetrics(overlay.font).height()
                avail = screen.availableGeometry()
                if avail.bottom() - (y0 + ch) >= room:
                    overlay.place(x0, y0 + ch + 4, anchor="top")
                    where = "under"
                elif y0 - avail.top() >= room:
                    overlay.place(x0, y0 - 4, anchor="bottom")
                    where = "above"
                elif avail.right() - (sg.x() + cx + cw) >= o["width"]:
                    overlay.place(sg.x() + cx + cw + 4, sg.y() + (r.bottom) / dpr, anchor="bottom")
                    where = "beside"
                else:
                    overlay.place(x0, sg.y() + r.top / dpr, anchor="top")
                    where = "over"
                engine.log.info("overlay %s the client at %d,%d (screen %s, scale %.2f), visible %s", where,
                                overlay.x(), overlay.y(), sg.getRect(), dpr, overlay.isVisible())
            elif o.get("auto_side", "above") == "below":
                # leave room under the last chat line for the game's typing box (it is about 2 lines tall, a line
                # below the chat): start under it
                overlay.place(sg.x() + r.x / dpr, sg.y() + (r.bottom + 4.2 * r.pitch) / dpr, anchor="top")
            else:
                _, top, _, _ = r.rect()
                overlay.place(sg.x() + r.x / dpr, sg.y() + (top - 0.5 * r.pitch) / dpr)
    bridge.region.connect(follow_chat)
    calib = {}

    def calibrate():
        frame = src.grab()

        def done(rect):
            calib.pop("w", None)
            if rect:
                engine.recalibrate(rect)
                overlay.set_status("looking for chat")
        w = CalibrationWindow(frame, sg, done)
        calib["w"] = w
        w.show()
        w.activateWindow()

    hk = {}

    def register_hotkeys():
        if hk.get("h"):
            hk["h"].stop()
        hk["h"] = Hotkeys(cfg["hotkeys"], bridge.hotkey.emit)
        for f in hk["h"].failed:
            engine.log.warning("hotkey not registered: %s", f)
            print("WARNING hotkey not registered:", f)
        return hk["h"].failed

    def toggle_overlay():
        tray.set_overlay_shown(overlay.toggle_visible())

    def toggle_pause():
        engine.toggle_pause()
        tray.set_paused(engine.paused)

    last_status = {"s": "starting"}

    def report_problem():
        from app.report_ui import ReportWindow
        w = windows.get("report")
        if w is not None and w.isVisible():
            w.raise_()
            w.activateWindow()
            return
        w = ReportWindow(cfg, engine.log)
        windows["report"] = w
        w.show()
        w.raise_()
        w.activateWindow()

    def save_settings(new):
        # the overlay may have been moved while the window was open: keep its live position
        for k in ("x", "y", "anchor"):
            new["overlay"][k] = cfg["overlay"].get(k)
        new["calibration"] = cfg["calibration"]
        hotkeys_changed = new["hotkeys"] != cfg["hotkeys"]
        ui_changed = new["app"].get("ui_language") != cfg["app"].get("ui_language")
        for k in list(cfg):
            cfg[k] = new[k]
        config.save(cfg)
        engine.apply_settings(cfg)
        overlay.apply_settings(cfg)
        if "r" in last_region:      # a new position choice applies at once
            follow_chat(last_region["r"])
        if hotkeys_changed:
            failed = register_hotkeys()
            if failed:
                tray.showMessage("LanguageDiff", t("Some hotkeys could not be set:") + "\n" + "\n".join(failed))
        if ui_changed or hotkeys_changed:
            set_language(cfg["app"].get("ui_language", "auto"))
            tray.rebuild(cfg["hotkeys"])
            tray.set_status(last_status["s"])
        if ui_changed:      # rebuild the window in the new language (after this click has finished)
            QTimer.singleShot(0, lambda: open_settings(rebuild=True))

    def open_settings(first_run=False, rebuild=False):
        from app.settings_ui import SettingsWindow
        w = windows.get("settings")
        if w is not None and w.isVisible() and not rebuild:
            w.showNormal()
            w.raise_()
            w.activateWindow()
            return
        if w is not None and rebuild:
            w.quietly = True
            w.close()
        w = SettingsWindow(cfg, save_settings, first_run=first_run, on_move_overlay=overlay.toggle_move_mode,
                           phrases=engine.phrases,
                           on_mark_chat=calibrate, on_report=report_problem, on_quit=app.quit)
        w.set_status(last_status["s"])
        windows["settings"] = w
        w.show()
        w.raise_()
        w.activateWindow()

    def show_recap(recap=None, after_game=False):
        from app.recap_ui import RecapWindow
        if recap is None and engine.phrases is not None:
            recap = engine.phrases.last()          # from the tray: the last one (also from an earlier session)
        old = windows.get("recap")
        if old is not None:
            try:
                old.close()
            except RuntimeError:
                pass                               # already closed and deleted
        ws = windows.get("settings")
        if ws is not None:
            try:
                ws.show_recap(recap)           # the Recap tab shows the new one too
            except RuntimeError:
                pass
        # after a game (not from the tray): on top, so the client coming back to the front doesn't cover it
        w = RecapWindow(recap, on_known=engine.phrases.set_known if engine.phrases is not None else None,
                        on_top=after_game)
        windows["recap"] = w
        w.show()
    bridge.recap.connect(lambda r: show_recap(r, after_game=True))

    def recap_off_top(state):
        if state is True and windows.get("recap") is not None:
            try:
                windows["recap"].not_on_top()          # a new game: nothing over it
            except RuntimeError:
                pass                                   # already closed and deleted
    bridge.game_state.connect(recap_off_top)

    actions = dict(settings=open_settings, recap=lambda: show_recap(), toggle_overlay=toggle_overlay, pause=toggle_pause,
                   move=overlay.toggle_move_mode, mark_chat=calibrate, redetect=lambda: engine.recalibrate(),
                   report=report_problem, quit=app.quit)
    tray = Tray(actions, cfg["hotkeys"])
    tray.show()
    bridge.status.connect(tray.set_status)

    def remember_status(s_):
        last_status["s"] = s_
        w_ = windows.get("settings")
        if w_ is not None:
            w_.set_status(s_)
    bridge.status.connect(remember_status)

    def on_hotkey(name):
        {"toggle_overlay": toggle_overlay, "pause": toggle_pause, "recalibrate": calibrate,
         "move_mode": overlay.toggle_move_mode, "redetect": engine.recalibrate, "quit": app.quit}.get(
            name, lambda: None)()
    bridge.hotkey.connect(on_hotkey)
    register_hotkeys()

    overlay.show()
    engine.start()
    if not a.replay:   # the window is the app: minimise it while playing, close it to quit
        QTimer.singleShot(300, lambda: open_settings(first_run=not cfg["app"].get("setup_done")))
    print("running. hotkeys:", ", ".join(f"{k}={v}" for k, v in cfg["hotkeys"].items()))

    if a.snapshot:
        Path(a.snapshot).mkdir(parents=True, exist_ok=True)
        snap = QTimer(interval=2000)
        snap.timeout.connect(lambda: overlay.grab().save(str(Path(a.snapshot) / f"overlay_{int(time.time())}.png")))
        snap.start()
    if a.quit_after:
        QTimer.singleShot(int(a.quit_after * 1000), app.quit)
    signal.signal(signal.SIGINT, lambda *_: app.quit())
    keepalive = QTimer(interval=300, timeout=lambda: None)   # lets Ctrl+C reach Python
    keepalive.start()
    rc = app.exec()
    engine.stop()
    if hk.get("h"):
        hk["h"].stop()
    tray.hide()
    config.save(cfg)
    s = engine.stats
    print(f"frames={s['frames']} ocr={s['ocr']} avg_ocr={s['ocr_s'] / max(1, s['ocr']):.2f}s")
    return rc


if __name__ == "__main__":
    sys.exit(main())
