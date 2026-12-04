"""Global hotkeys via the Win32 RegisterHotKey API: Windows tells us when the combination is pressed.
No keyboard hook, no input reading of other programs, nothing sent to the game."""
import ctypes
import ctypes.wintypes as wt
import threading

MOD = {"alt": 0x1, "ctrl": 0x2, "control": 0x2, "shift": 0x4, "win": 0x8}
MOD_NOREPEAT = 0x4000
WM_HOTKEY, WM_QUIT = 0x0312, 0x0012
VK = {**{f"f{i}": 0x6F + i for i in range(1, 25)}, "space": 0x20, "home": 0x24, "end": 0x23, "insert": 0x2D,
      "delete": 0x2E, "pageup": 0x21, "pagedown": 0x22, "pause": 0x13, "scrolllock": 0x91,
      "`": 0xC0, "-": 0xBD, "=": 0xBB, "[": 0xDB, "]": 0xDD, ";": 0xBA, "'": 0xDE, ",": 0xBC, ".": 0xBE, "/": 0xBF}


def parse(combo):
    mods, key = 0, None
    for part in combo.lower().replace(" ", "").split("+"):
        if part in MOD:
            mods |= MOD[part]
        elif len(part) == 1 and part.isalnum():
            key = ord(part.upper())
        elif part in VK:
            key = VK[part]
        else:
            raise ValueError(f"unknown key '{part}' in hotkey '{combo}'")
    if key is None:
        raise ValueError(f"hotkey '{combo}' has no key")
    return mods | MOD_NOREPEAT, key


class Hotkeys:
    """hotkeys = {name: "ctrl+shift+o"}; callback(name) is called from the hotkey thread."""

    def __init__(self, hotkeys, callback):
        self.hotkeys = hotkeys
        self.callback = callback
        self.failed = []
        self._tid = None
        self._ready = threading.Event()
        threading.Thread(target=self._run, name="lolchat-hotkeys", daemon=True).start()
        self._ready.wait(2)

    def _run(self):
        user32 = ctypes.windll.user32
        kernel32 = ctypes.windll.kernel32
        self._tid = kernel32.GetCurrentThreadId()
        ids = {}
        for i, (name, combo) in enumerate(self.hotkeys.items(), start=1):
            try:
                mods, vk = parse(combo)
            except ValueError as e:
                self.failed.append(str(e))
                continue
            if user32.RegisterHotKey(None, i, mods, vk):
                ids[i] = name
            else:
                self.failed.append(f"{combo} ({name}) is already used by another program")
        self._ready.set()
        msg = wt.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            if msg.message == WM_HOTKEY and msg.wParam in ids:
                try:
                    self.callback(ids[msg.wParam])
                except Exception:
                    pass
        for i in ids:
            user32.UnregisterHotKey(None, i)

    def stop(self):
        if self._tid:
            ctypes.windll.user32.PostThreadMessageW(self._tid, WM_QUIT, 0, 0)
