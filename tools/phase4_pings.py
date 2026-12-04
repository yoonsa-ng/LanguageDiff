"""Phase 4: run every "used" line OCR'd in the mined games through the real parser (canon + classify),
in time order per game with the per-game enemy Roster, like the live app.
Reads of the same chat line (same game, same chat timestamp, similar text) are grouped into one event and
split by spell (two pings can share a second: "Lux used Flash", "Lux used R - Final Spark"). The event's
reference champion is the majority of its reads; every read is scored against it.
  python tools/phase4_pings.py [--no-roster]  -> testset/eval/phase4_pings.json + summary on stdout"""
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "tools"))
from rapidfuzz import fuzz  # noqa: E402
from app.classify import canon, classify, split_ts, Roster  # noqa: E402
from lines import rebuild  # noqa: E402

USEDISH = re.compile(r"\bu[s5a][se3cod]{0,2}[d0oa]\b|\bused\b", re.I)
USE_ROSTER = "--no-roster" not in sys.argv

games = sorted((ROOT / "testset/mined").glob("*.jsonl"))
reads, false_timers = [], []
for g in games:
    roster = Roster() if USE_ROSTER else None
    frames = defaultdict(list)
    for ln in rebuild(g):
        frames[ln["t"]].append(ln)
    for t in sorted(frames):
        texts = [(ln["text"], canon(ln["text"])) for ln in frames[t]]
        if roster:
            for _, c in texts:
                roster.observe(c)
        for raw, c in texts:
            cls, info = classify(c, roster)
            if not USEDISH.search(raw):
                if cls == "ping_spell":
                    false_timers.append(raw)
                continue
            ts, body = split_ts(c)
            reads.append({"game": g.stem, "t": t, "raw": raw, "canon": c, "ts": ts, "body": body, "cls": cls,
                          "parse": (info["champ"], info["spell"]) if cls == "ping_spell" else None})

# group: same game + chat timestamp + similar text, then split by spell
by_game_ts = defaultdict(list)
for r in reads:
    by_game_ts[(r["game"], r["ts"])].append(r)
events = []
for (game, ts), rs in by_game_ts.items():
    groups = []
    for r in sorted(rs, key=lambda r: r["t"]):
        for gr in groups:
            if ts and fuzz.ratio(gr[0]["body"], r["body"]) >= 70 and abs(gr[-1]["t"] - r["t"]) < 30:
                gr.append(r)
                break
        else:
            groups.append([r])
    for gr in groups:
        spells = Counter(r["parse"][1] for r in gr if r["parse"])
        if len(spells) <= 1:
            events.append(gr)
            continue
        main = spells.most_common(1)[0][0]
        for sp in spells:
            events.append([r for r in gr if (r["parse"] and r["parse"][1] == sp) or (not r["parse"] and sp == main)])

summary = Counter()
rows = []
for ev in events:
    votes = Counter(r["parse"] for r in ev)
    parsed = [p for p in votes.elements() if p]
    ref = Counter(parsed).most_common(1)[0][0] if parsed else None
    summary["events_timer" if ref else "events_no_timer"] += 1
    for r in ev:
        summary["reads"] += 1
        if ref is None:
            summary["reads_no_timer"] += 1
        elif r["parse"] == ref:
            summary["read_ok"] += 1
        elif r["parse"] is None:
            summary["read_missed"] += 1
        elif r["parse"][0] != ref[0]:
            summary["read_wrong_champ"] += 1
        else:
            summary["read_wrong_spell"] += 1
    rows.append({"game": ev[0]["game"], "ts": ev[0]["ts"], "ref": ref, "n": len(ev),
                 "votes": {str(k): v for k, v in votes.items()},
                 "examples": sorted({r["canon"] for r in ev})[:4]})

out = ROOT / "testset/eval" / ("phase4_pings.json" if USE_ROSTER else "phase4_pings_noroster.json")
out.write_text(json.dumps({"summary": summary, "false_timers": false_timers, "events": rows},
                          ensure_ascii=False, indent=1), encoding="utf-8")
timed = summary["read_ok"] + summary["read_wrong_champ"] + summary["read_wrong_spell"]
print(len(games), "games; roster", USE_ROSTER, dict(summary))
print(f"reads in timer events: {timed + summary['read_missed']}; timer started by {timed} "
      f"({timed / max(1, timed + summary['read_missed']):.1%}); champion agrees with its event in "
      f"{summary['read_ok'] / max(1, timed):.1%}")
print("false timers from lines without 'used':", len(false_timers), false_timers[:10])
# what the app does: an enemy-spell ping starts its timer on the first read that parses
first = Counter()
for ev in events:
    parsed = [r["parse"] for r in sorted(ev, key=lambda r: r["t"]) if r["parse"]]
    if parsed:
        ref = Counter(parsed).most_common(1)[0][0]
        first["right" if parsed[0] == ref else "wrong_champ"] += 1
print(f"first timer of each event names the event's champion: {first['right']}/{sum(first.values())}")
ok = [e for e in rows if e["ref"]]
print("timer events:", len(ok), "| with any disagreeing read:", sum(1 for e in ok if len(e["votes"]) > 1))
print("spells:", Counter(e["ref"][1] for e in ok).most_common())
