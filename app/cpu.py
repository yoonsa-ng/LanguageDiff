"""Keep the app on the last few logical CPUs, so the game always has the other cores to itself.
Something during startup (seen once the OCR engine runs) puts the process back on all CPUs, so
keep_limited() checks every few seconds and sets it again."""
import ctypes
import os
import sys
import threading
import time

N_CPUS = 4   # 2 cores with SMT


def _mask():
    n = os.cpu_count() or 4
    return ((1 << N_CPUS) - 1) << (n - N_CPUS) if n >= 8 else 0


def limit():
    """Returns True if the process is (now) on the wanted CPUs, or there is nothing to limit."""
    want = _mask()
    if not want or sys.platform != "win32":
        return True
    k32 = ctypes.windll.kernel32
    k32.GetCurrentProcess.restype = ctypes.c_void_p
    k32.GetProcessAffinityMask.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_size_t),
                                           ctypes.POINTER(ctypes.c_size_t)]
    k32.SetProcessAffinityMask.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
    h = k32.GetCurrentProcess()
    cur, sysm = ctypes.c_size_t(), ctypes.c_size_t()
    if k32.GetProcessAffinityMask(h, ctypes.byref(cur), ctypes.byref(sysm)) and cur.value == want:
        return True
    return bool(k32.SetProcessAffinityMask(h, want & (sysm.value or want)))


def keep_limited(every=3.0):
    def run():
        while True:
            time.sleep(every)
            try:
                limit()
            except Exception:
                pass
    threading.Thread(target=run, name="lolchat-cpu", daemon=True).start()
