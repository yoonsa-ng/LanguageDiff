"""DRAFT line canonicalizer + classifier (Phase 1, used for auto-labeling only).
The production classifier lives in app/classify.py after the formats are confirmed."""
import json, re
from pathlib import Path
from rapidfuzz import process, fuzz

CD = json.loads((Path(__file__).resolve().parents[1] / "app" / "data" / "cooldowns.json").read_text(encoding="utf-8"))
CHAMPS = sorted(CD["champions"])
SUMMS = sorted(CD["summoners"])

TS = re.compile(r"^\s*\[?(\d{1,2})[:.;,](\d{2})\]?\s+")

# word-level OCR fixes seen in the recordings (English client)
FIX = [
    (r"\bIs on\b", "is on"), (r"\bvas?y\b", "way"), (r"\b(thar|thae|thzt|chat|thac)\b(?= enem)", "that"),
    (r"\bc?n[ae]?m[il1]es\b|\bcncmies\b|\benemics\b|\bcnemies\b", "enemies"), (r"\barc\b", "are"),
    (r"\bonomy\b|\bcnomy\b|\benery\b", "enemy"), (r"\bretr[ec]at\b|\bretrest\b", "retreat"),
    (r"\btarg[eo]?c?ed\b|\btargoted\b", "targeted"), (r"\bultimace\b", "ultimate"), (r"\bsign?ais\b", "signals"),
    (r"\bco be\b", "to be"), (r"\bst[eo]l[eo]n\b|\bsteleri\b", "stolen"), (r"\bshu[ert]\b", "shut"),
]


def fix_champ(name):
    m = process.extractOne(name, CHAMPS, scorer=fuzz.ratio)
    return m[0] if m and m[1] >= 70 else name


def canon(text):
    t = re.sub(r"\s+", " ", text).strip()
    t = re.sub(r"\s*[:;]\s*(?=[a-z])", " ", t) if not re.search(r"\)\s*[:;]", t) else t
    for a, b in FIX:
        t = re.sub(a, b, t)
    # "(Jarvan IM" / "(linx)" -> fuzzy champion name inside the first parentheses
    t = re.sub(r"\(([^()]{2,20}?)\)?(?=[:;,]?\s)", lambda m: "(" + fix_champ(m.group(1).strip()) + ")", t, count=1)
    t = re.sub(r"\)\s*[;,]\s", "): ", t)
    t = re.sub(r"\s+([!.])", r"\1", t)
    return t


# "Pinger (Champ): <Enemy> used Flash" / "...: <Enemy> used R - <Ult name>"  -> starts a timer
PING_SPELL = re.compile(r"^(?P<pinger>.+?) \((?P<pchamp>[^)]+)\):? (?P<champ>[A-Z][\w' .&]+?):? used (?P<spell>R(?: .*)?|[A-Z][\w ]+?)[.!]?$")
# structured (non-typed) ping bodies after "Name (Champ): "
PING_BODY = re.compile(
    r"(^[A-Z][\w' .&]+ (Flash|Ghost|Ignite|Exhaust|Barrier|Heal|Cleanse|Teleport|Unleashed Teleport|Smite|R)( - .*)?$)"
    r"|(\bAlive$)|(Spawning in)|(Respawning in)|(^Wait For\b)|(^[QWER] - )|(Can purchase)|(^Mana \d+%)|(^Ping is \d+ ?ms)"
    r"|( - \d+ charges?$)|(\d+ charges?$)|(Not learned yet)|(Not enough Mana)|(^NO [QWER]$)|(Ready$)|(^signals )"
    r"|(^Smite - )|(Control Ward)|((Conqueror|Electrocute|Lethal Tempo|Phase Rush|Grasp|Aery|Comet|Dark Harvest|Hail of Blades|Fleet Footwork|Press the Attack|Aftershock|Guardian|First Strike|Glacial)$)")
PING_ANY = re.compile(r"^(?P<pinger>.+?) \((?P<pchamp>[^)]+)\) (signals|is on the way|is asking for|has targeted|purchased|is defending|wants to push|[A-Z][a-z]+ Quest Complete)")
SYSTEM = re.compile(
    r"(has slain|has shut down|killing spree|rampage|unstoppable|dominating|godlike|legendary|first blood|has stolen|"
    r"Bounty|Bounties|destroyed|captured|crushed|Baron Nashor|Drake|Dragon|Voidgrubs|Rift Herald|Atakhan|Type /help|fist bump|"
    r"has been slain|executed|Ace|has left|reconnected|disconnected|surrender|Surrender|You must wait|"
    r"double kill|triple kill|quadra kill|penta kill)")
PLAYER = re.compile(r"^(?:\[(?P<scope>All|Team|Party)\]\s*)?(?P<name>[^()]{1,24}?) \((?P<champ>[^)]+)\): (?P<msg>.+)$")


def classify(line):
    """returns (cls, info); cls in player | ping_spell | ping | system | other"""
    t = TS.sub("", line)
    m = PING_SPELL.match(t)
    if m and fix_champ(m["champ"]) in CHAMPS:
        spell = m["spell"].strip()
        spell = "R" if spell.startswith("R") else (process.extractOne(spell, SUMMS, scorer=fuzz.ratio) or [spell])[0]
        return "ping_spell", {"champ": fix_champ(m["champ"]), "spell": spell, "pinger": m["pinger"]}
    if PING_ANY.match(t):
        return "ping", {}
    m = PLAYER.match(t)
    if m:
        msg = m["msg"]
        first = msg.split(" - ")[0]
        if PING_BODY.search(msg) or (fix_champ(first) in CHAMPS and len(msg.split()) <= 5 and msg[0].isupper()):
            return "ping", {}
        return "player", {"name": m["name"], "champ": m["champ"], "msg": msg, "scope": m["scope"]}
    if SYSTEM.search(t):
        return "system", {}
    return "other", {}
