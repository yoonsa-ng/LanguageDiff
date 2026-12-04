"""Where the game window is on screen, from Windows' window list (the same lookup OBS's window capture uses).
Only asks the window manager for a rectangle: nothing reads, opens or touches the game process."""
import ctypes
import sys
from ctypes import wintypes as W

GAME_CLASS = "RiotWindowClass"
GAME_TITLE = "League of Legends (TM) Client"


def game_open():
    """True while the game window exists, minimised or not (it closes when the game ends)."""
    if sys.platform != "win32":
        return False
    u = ctypes.windll.user32
    u.FindWindowW.restype = W.HWND
    u.FindWindowW.argtypes = [W.LPCWSTR, W.LPCWSTR]
    return bool(u.FindWindowW(GAME_CLASS, None) or u.FindWindowW(None, GAME_TITLE))


def game_rect(mon_left=0, mon_top=0, mon_size=None):
    """(x, y, w, h) of the in-game window in monitor pixels, clipped to the monitor, or None when the game is
    not running or minimised."""
    if sys.platform != "win32":
        return None
    u = ctypes.windll.user32
    u.FindWindowW.restype = W.HWND
    u.FindWindowW.argtypes = [W.LPCWSTR, W.LPCWSTR]
    hwnd = u.FindWindowW(GAME_CLASS, None) or u.FindWindowW(None, GAME_TITLE)
    if not hwnd or u.IsIconic(hwnd) or not u.IsWindowVisible(hwnd):
        return None
    r = W.RECT()
    # DWM's frame bounds are in physical pixels whatever this process's DPI awareness is (mss uses those too)
    if ctypes.windll.dwmapi.DwmGetWindowAttribute(W.HWND(hwnd), 9, ctypes.byref(r), ctypes.sizeof(r)) != 0:
        if not u.GetWindowRect(hwnd, ctypes.byref(r)):
            return None
    x0, y0, x1, y1 = r.left - mon_left, r.top - mon_top, r.right - mon_left, r.bottom - mon_top
    if mon_size:
        x0, y0 = max(0, x0), max(0, y0)
        x1, y1 = min(mon_size[0], x1), min(mon_size[1], y1)
    if x1 - x0 < 200 or y1 - y0 < 200:
        return None
    return (x0, y0, x1 - x0, y1 - y0)
