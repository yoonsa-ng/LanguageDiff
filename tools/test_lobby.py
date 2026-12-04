"""The lobby reader skips the client's own lines ("X #TAG joined the lobby"), also when misread."""
import sys; sys.path.insert(0, ".")
import numpy as np
from app import lobby
rows = ["Krisplayer: 2 de idtas ese top y mid", "Krisplayer: jg", "Lau1212: y bot", "Lau1212: no se te olvide",
        "kelCa98 #7176 joined the lobby", "MaxitoPM #LAN joined the lobby", "Yeipi #BHM joined t the lobby",
        "PazMundialBro #LAN joined t the lobby", "USEC #LAN joined t the lobby", "Pepe #LAN left the lobby",
        "Lau1212: vamos"]
lobby.ocr_fragments = lambda img, scale, threads=None: [
    {"text": r, "x": 5, "y": 30 * i, "w": 300, "h": 20, "score": 0.9} for i, r in enumerate(rows)]
out = lobby.read_lines(np.zeros((400, 500, 3), np.uint8), 1080)
for n, m, _ in out: print(repr(n), repr(m))
assert not any("joined" in m or "left" in m for _, m, _ in out) and len(out) == 5
print("lobby system lines OK")
