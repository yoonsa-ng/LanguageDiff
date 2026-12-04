"""Frame sources. Screen pixels only: `mss` copies what is on the monitor (like OBS/Translumo do); nothing
reads or touches the game process. VideoSource replays a recording through the same code path for testing."""
import subprocess
import threading
import time
from pathlib import Path

import numpy as np


class ScreenSource:
    """Grabs a monitor (or a region of it) with mss. Run the game in borderless windowed mode."""

    def __init__(self, monitor=1):
        import mss
        self._mss_mod = mss
        self.monitor_index = monitor
        self._local = threading.local()     # mss handles are per-thread
        mon = self._sct().monitors[monitor]
        self.left, self.top = mon["left"], mon["top"]
        self.size = (mon["width"], mon["height"])

    def _sct(self):
        if not hasattr(self._local, "sct"):
            self._local.sct = self._mss_mod.mss()
        return self._local.sct

    def grab(self, rect=None):
        """BGR numpy image of the whole monitor, or of rect=(x, y, w, h) in monitor pixels."""
        x, y, w, h = rect or (0, 0, *self.size)
        shot = self._sct().grab({"left": self.left + x, "top": self.top + y, "width": w, "height": h})
        return np.asarray(shot)[:, :, :3]

    def frame_time(self):
        return time.monotonic()


class VideoSource:
    """Replays a recording at real-time speed (decodes in a thread, always serves the newest frame)."""

    def __init__(self, path, start=0.0, fps=4):
        ff = Path.home() / "AppData/Local/Microsoft/WinGet/Links/ffprobe.exe"
        out = subprocess.run([str(ff), "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height",
                              "-of", "csv=p=0", path], capture_output=True, text=True).stdout.strip().split(",")
        self.size = (int(out[0]), int(out[1]))
        self.fps = fps
        self.t0 = time.monotonic()
        self.start = start
        self._frame = None
        self._lock = threading.Lock()
        self.ended = False
        ffm = ff.with_name("ffmpeg.exe")
        self._p = subprocess.Popen([str(ffm), "-re", "-ss", str(start), "-i", path, "-vf", f"fps={fps}", "-f", "rawvideo",
                                    "-pix_fmt", "bgr24", "-loglevel", "error", "-"], stdout=subprocess.PIPE)
        threading.Thread(target=self._pump, daemon=True).start()
        while self._frame is None and not self.ended:
            time.sleep(0.05)

    def _pump(self):
        W, H = self.size
        n = W * H * 3
        while True:
            buf = self._p.stdout.read(n)
            if len(buf) < n:
                self.ended = True
                return
            with self._lock:
                self._frame = np.frombuffer(buf, np.uint8).reshape(H, W, 3)

    def grab(self, rect=None):
        with self._lock:
            f = self._frame
        if rect:
            x, y, w, h = rect
            f = f[y:y + h, x:x + w]
        return f.copy()

    def video_time(self):
        return self.start + (time.monotonic() - self.t0)
