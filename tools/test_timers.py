"""Unit test for app/timers.Timers with a fake clock."""
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from app.timers import Timers, fmt

t = [0.0]
T = Timers(clock=lambda: t[0])
assert T.start("Miss Fortune", "Flash")              # 300 s
assert not T.start("Miss Fortune", "Flash")          # duplicate ping while timing -> ignored
assert T.start("Garen", "R")                         # rank-1 R from Data Dragon
assert T.start("Ahri", "Ignite")                     # 180 s
v = T.view()
print([(c, lab, fmt(r)) for c, s, lab, r, st in v])
assert [c for c, *_ in v] == sorted([c for c, *_ in v], key=lambda c: dict((x[0], x[3]) for x in v)[c])  # soonest first
t[0] = 180.5
v = T.view()
assert ("Ahri", "Ignite") not in [(c, s) for c, s, _, _, st in v if st == "run"]
assert any(c == "Ahri" and st == "done" for c, s, _, _, st in v)   # brief highlight at zero
t[0] = 183.0
assert not any(c == "Ahri" for c, *_ in T.view())                  # removed after the highlight
assert T.start("Ahri", "Ignite")                                    # can time again after it ran out
T2 = Timers(clock=lambda: t[0], overrides={"Teleport": 360})
T2.start("Shen", "Teleport")
assert abs(T2.view()[0][3] - 360) < 1e-6
print("timers test OK")
