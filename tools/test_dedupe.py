"""Unit test for app/dedupe.LineTracker on synthetic frame sequences (fake clock)."""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from app.dedupe import LineTracker

t = [0.0]
tr = LineTracker(clock=lambda: t[0])
def L(text, cls="player", score=0.95):
    return dict(text=text, ts=text[:5], cls=cls, score=score)
frames = [
    [L("10:00 [Team] A (Ahri): hola"), L("10:01 B (Zed) is on the way", "ping")],
    [L("10:00 [Team] A (Ahri): hola"), L("10:01 B (Zed) is on the way", "ping")],
    [L("10:00 [Team] A (Ahri): hola"), L("10:01 B (Zed) is on the way", "ping"), L("10:02 [Team] A (Ahri): q paso", score=0.7)],
    [L("10:00 [Team] A (Ahri): hola"), L("10:01 B (Zed) is on the way", "ping"), L("10:02 [Team] A (Ahri): q paso", score=0.97),
     L("10:03 C (Lux): Garen used Flash", "ping_spell"), L("10:03 C (Lux): Garen used Flash", "ping_spell")],
    [L("10:00 [Team] A (Ahri): hola"), L("10:01 B (Zed) is on the way", "ping"), L("10:02 [Team] A (Ahri): a paso", score=0.8),
     L("10:03 C (Lux): Garen used Flash", "ping_spell"), L("10:03 C (Lux): Garen used Flash", "ping_spell")],
    # chat fading: garbage re-reads of old lines much later
    [L("10:00 [Team] A (Ahri): hoia", score=0.5)],
]
shown = []
for i, f in enumerate(frames):
    t[0] = i + (40 if i == 5 else 0)
    shown += [x["text"] for x in tr.update(f)]
for s in shown:
    print(s)
expect = ["10:00 [Team] A (Ahri): hola", "10:01 B (Zed) is on the way", "10:03 C (Lux): Garen used Flash",
          "10:03 C (Lux): Garen used Flash", "10:02 [Team] A (Ahri): q paso"]
assert sorted(shown) == sorted(expect), shown
print("dedupe test OK:", len(shown), "lines shown from", sum(map(len, frames)), "reads")
