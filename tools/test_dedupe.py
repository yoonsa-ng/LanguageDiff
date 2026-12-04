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

# one teammate pings two spells of the same enemy in the same second (a real game: Kled's Ignite was lost)
t2 = [0.0]
tr2 = LineTracker(clock=lambda: t2[0])
pings = [L("02:21 BloodKing (Trundle): | Kled used Flash", "ping_spell"), L("02:21 BloodKing (Trundle): Kled used Ignite", "ping_spell"),
         L("02:21 Mo (Lux): Garen used Ignite", "ping_spell")]
got = []
for i in range(4):
    t2[0] = i
    got += [x["text"] for x in tr2.update(pings[:2] if i < 2 else pings)]
assert len(got) == 3 and any("Ignite" in g and "Kled" in g for g in got) and any("Flash" in g for g in got), got
# a misread of the same ping is still one line
t3 = [0.0]
tr3 = LineTracker(clock=lambda: t3[0])
got = []
for i, txt in enumerate(["05:10 A (Ahri): Zed used Flash", "05:10 A (Ahri): Zed used Fiash", "05:10 A (Ahri): Zcd used Flash"]):
    t3[0] = i
    got += [x["text"] for x in tr3.update([L(txt, "ping_spell")])]
assert len(got) == 1, got
print("same-second pings OK")
