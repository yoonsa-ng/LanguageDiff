"""Chat line canonicaliser + classifier, built from the formats mined from the user's own recordings
(English client). Classes:
  player      typed chat  ([Team]/[All] Name (Champ): message)        -> translate
  ping_spell  "Pinger (Champ): <Enemy> used Flash | used R - <Ult>"   -> start a timer
  ping        any other generated ping (status, item, ward, signals)  -> drop
  system      kills, objectives, game messages                       -> drop
  other       unrecognised (OCR garbage, HUD text)                    -> drop
"""
import json
import re
from pathlib import Path
from rapidfuzz import process, fuzz

DATA = Path(__file__).resolve().parent / "data"
CD = json.loads((DATA / "cooldowns.json").read_text(encoding="utf-8"))
NAMES = json.loads((DATA / "names.json").read_text(encoding="utf-8"))
CHAMPS = sorted(CD["champions"])
SUMMS = sorted(CD["summoners"])
ULTS = {c: v["spells"]["R"]["name"] for c, v in CD["champions"].items()}
ITEMS = NAMES["items"]
RUNES = NAMES["runes"]
STATUS_WORDS = sorted(set(ITEMS + RUNES + SUMMS + ["Unleashed Teleport", "Hexflash", "R", "Q", "W", "E", "Alive",
                                                     "Stealth Ward", "Control Ward", "Farsight Alteration", "Oracle Lens"]))

# mm:ss; at 4K the OCR often reads a "1" as "l" or splits it off: "00:5l", "00:5 l", "1l:04", "O2:15"
_D = r"[\dOoIl|SZB]"
TS = re.compile(r"^\s*\[?([\dOoIl|]{1,2})\s?[:.;,]\s?(" + _D + r")\s?(" + _D + r")(?=[\s\]\[]|$)"
                r"(?!\s?[AaPp]\.?\s?[Mm]\b)\]?\s*")   # not a clock time: "6:48 PM"
_DIGIT = str.maketrans("OoIl|SZB", "00111528")

# word-level OCR fixes seen in the recordings
FIX = [
    (r"\bIs on\b", "is on"), (r"\bvas?y\b", "way"), (r"\b(thar|thae|thzt|chat|thac)\b(?= enem)", "that"),
    (r"\bc?n[ae]?m[il1]es\b|\bcncmies\b|\benemics\b|\bcnemies\b", "enemies"), (r"\barc\b(?= missing)", "are"),
    (r"\bonomy\b|\bcnomy\b|\benery\b", "enemy"), (r"\bretr[ec]at\b|\bretrest\b", "retreat"),
    (r"\btarg[eo]?c?ed\b|\btargoted\b", "targeted"), (r"\bultimace\b", "ultimate"), (r"\bsign?ais\b", "signals"),
    (r"\bco be\b", "to be"), (r"\bst[eo]l[eo]n\b|\bsteleri\b", "stolen"), (r"\bshu[ert]\b(?= down)", "shut"),
    (r"\bu[s5][e3]d\b", "used"), (r"\bFl[a4]sh\b|\bFiash\b|\bF1ash\b", "Flash"),
    (r"^[\[(|]?(T[a-z3]{2}m|Tearn|T[a-z]a?rn)[\])|]?(?=\s)", "[Team]"), (r"^[\[(|]?(A[l1I|T]{2}|AII|AIl|AlI|A[il1I.|n]{1,3})[\])|T]?(?=\s)", "[All]"),
]


def fuzzy(name, choices, cutoff=70):
    m = process.extractOne(name, choices, scorer=fuzz.ratio)
    return m[0] if m and m[1] >= cutoff else None


def fix_champ(name):
    return fuzzy(name.strip(), CHAMPS) or name.strip()


def split_ts(text):
    m = TS.match(text)
    if not m:
        return None, text.strip()
    mm, ss = m[1].translate(_DIGIT), (m[2] + m[3]).translate(_DIGIT)
    if int(ss) > 59:
        return None, text.strip()
    return f"{int(mm):02d}:{ss}", text[m.end():].strip()


# Cyrillic letters that look like Latin ones: the Russian reading model reads "(Lee Sin)" as "(Lее Sin)" with a
# Cyrillic е. The [All]/[Team] tag and the champion name are always Latin in an English client.
_HOMO = str.maketrans("АВЕКМНОРСТХаеорсухіјѕԁԛԝІЈЅУчпт", "ABEKMHOPCTXaeopcyxijsdqwIJSYunm")


def _latinise(t):
    t = re.sub(r"^\s*\[[^\]]{1,8}\]", lambda m: m.group(0).translate(_HOMO), t)
    return re.sub(r"\(([^()]{2,22})\)", lambda m: "(" + m.group(1).translate(_HOMO) + ")", t, count=1)


def canon(text):
    """Normalise one OCR'd line (timestamp removed by caller or kept: both work)."""
    ts, t = split_ts(re.sub(r"\s+", " ", text))
    t = t.replace("（", "(").replace("）", ")").replace("：", ":").replace("【", "(").replace("「", "[")
    if re.search(r"[Ѐ-ӿ]", t):
        t = _latinise(t)
    for a, b in FIX:
        t = re.sub(a, b, t)
    # champion inside the first parentheses: "(Jarvan IM)" "(linx)" "(Tahm Kench)"; also a missing ")"
    m = re.search(r"\(([^()]{2,22})\)", t)
    if m:
        t = t[:m.start()] + "(" + fix_champ(m.group(1)) + ")" + t[m.end():]
    else:
        m = re.search(r"\(([^()\s:;]{2,20})(?=[:;,]?\s)", t)
        if m:
            t = t[:m.start()] + "(" + fix_champ(m.group(1)) + ")" + t[m.end():]
    # "(Tahm) Kench)" -> "(Tahm Kench)"
    t = re.sub(r"\(([A-Z][\w']+)\) ([A-Z][\w']+)\)", r"(\1 \2)", t, count=1)
    # stray 1-2 glyphs OCR'd from the gap after the champion: "(Jarvan IV) IM signals", "(Jarvan IV) M: hi"
    t = re.sub(r"\)\s+(?:[iIl|]|IM|M)(?=\s*:|\s+(?:is|has|signals|purchased|wants)\b)", ")", t, count=1)
    t = re.sub(r"\)\s*[;,.]\s", "): ", t, count=1)
    # OCR sometimes adds a colon after "(Champ)" on generated lines: "(Garen): is on a killing spree!"
    t = re.sub(r"\)\s*[:;]\s*(?=" + VERBS + ")", ") ", t, count=1)
    t = re.sub(r"\)\s*:\s*", "): ", t, count=1)
    # "<Enemy> usea l Flash" -> "<Enemy> used Flash"
    t = USED.sub(" used ", t)
    # typed chat always has "): " after the champion; OCR may lose the colon: "[All] P4IOMINO (Akali) Report mid?"
    if t.startswith(("[Team]", "[All]", "[Party]")):
        t = re.sub(r"^(\[\w+\]\s*)[(\[]", r"\1", t)  # "[All] (hordehampi321" -> name without the stray "("
        if not re.search(r"\)\s*:", t):
            t = re.sub(r"\)[^\s:]?\s", "): ", t, count=1)  # "(Jarvan IV)a report" / "(Akali) Report"
    t = re.sub(r"(?<![:\s])\s+([!.?,])(?=\s|$)", r"\1", t)
    return (ts + " " + t) if ts else t


VERBS = (r"(?:is on |is asking|is defending|is going|has (?:slain|shut|crushed|drawn|targeted|stolen|destroyed|marked)|"
         r"signals |purchased |wants to |is (?:dominating|unstoppable|legendary|godlike|on a)|I?is on a )")
# "Lux used", "Lux- used", "JIrnx-used", "Lillis used) B - ...": whitespace or a stray mark before "used"
USED = re.compile(r"(?:\s*[-–.,:;)\]]\s*|\s+)(?:used|usea|usod|uscd|uaed|usd|usec|ussd|useo)\b\s?[!.,:;|)\]]?\s+"
                  r"(?:[a-z1|]\s+(?=[A-Z]))?")
PING_SPELL = re.compile(
    r"^(?P<pinger>.+?) ?\((?P<pchamp>[^)]+)\)\S{0,2} (?P<champ>\S.*?):? used (?P<spell>R\b.*?|[A-ZÀ-Ý]\S{0,2}\s*[-–=]\s.*?|[A-Z][\w ]+?)[.!]?"
    r"(?: ?\(.*)?$")   # "... used Unleashed Teleport (Top Lane Quest ...": text after the spell is dropped
B_FOR_R = re.compile(r" used [BP8]\.?\s*[-–]\s*| used [BP8]\.\s+")   # "used B. - Encore": the R was misread
PING_BODY = re.compile(
    r"(\bAl[il1]ve$)|([Ss]pawning\b)|([Rr]es?p\w{2,5}ing\b)|(\(in \d+s?\)?$)|(True Damage)|(\b\d+s - \d+)|(^Wait\W*[Ff]or\b)|(^[QWER] ?- )|(Can purchase)|(^(Mana|Health|Energy) \d+ ?%)"
    r"|(^Ping is \d+ ?ms)|(\d+ charges?$)|(Not learned yet)|(Not enough (Mana|Energy))|(^NO [QWER]$)|( - Ready$)|(^Ready$)"
    r"|(^signals )|(^Smite - )|( - \d+s\b)|(^Level \d+)|(^\d+ ?[Gg]old)|(Quest Complete)"
    r"|(^(?:[A-Z][\w']+ ){1,3}[-–]? ?Ready$)")   # "Heal Ready" (the " - " of "Heal - Ready" lost)
PING_ANY = re.compile(
    r"^(?P<pinger>.+?) \((?P<pchamp>[^)]+)\) (signals|is on the way|is on his way|is asking for|has targeted|purchased|"
    r"is defending|wants to push|wants to fist bump|[A-Z][a-z]+ Quest Complete|is going to|has marked|pinged)")
SYSTEM = re.compile(
    r"(has slain|has shut down|killing spree|rampage|unstoppable|dominating|godlike|legendary|first blood|has stolen|"
    r"Bounty|Bounties|destroyed|captured|crushed|Baron Nashor|Drake|Dragon|Voidgrubs|Rift Herald|Atakhan|Type /help|"
    r"fist bump|has been slain|executed|\bAce\b|has left|reconnected|disconnected|surrender|Surrender|You must wait|"
    r"double kill|triple kill|quadra kill|penta kill|Welcome to|minions have spawned|has spawned|is on fire|"
    r"Your team|The enemy team|Victory|Defeat|has been muted|chat is disabled|/mute|/ignore)")
PLAYER = re.compile(
    r"^(?:\[(?P<scope>All|Team|Party)\]\s*)?(?P<name>[^()]{1,24}?) ?\((?P<champ>[^)]+)\): ?(?P<msg>.+)$")   # CJK reads often drop the spaces


# a [All]/[Team] tag read without its brackets: "DAITj Samuray", "AII] Mazgs" (the whole first word is the tag)
_TAG_WORD = re.compile(r"^[\[(|D]?(?:A[lIi1|T]{1,2}|Á[lIi1]{0,2}|T[ea]{1,2}[mrn]{1,2}i?)[\])jl|1]?\s+\S")


def _broken_scope(name):
    """A [Team]/[All]/[Party] tag the OCR misread, at the start of the name: (scope or None, the name alone)."""
    if "[" not in name:
        tag, _, rest = name.partition("]" if "]" in name else " ")    # "AII] Mazgs", "DAITj Samuray"
        tag = tag.strip("[]()|Dj1").lower()
        return ("Team" if tag.startswith("t") else "All"), rest.strip()
    m = re.match(r"^[^\[\]]{0,3}\[+\s*([^\]\s]*)[\]\s|]*\s*(.*)$", name)
    if not m:
        return None, name.strip("[] ")
    tag, rest = m.group(1).lower(), m.group(2).strip("[] ")
    scope = ("Team" if tag[:1] in ("t",) or "eam" in tag else "All" if re.match(r"^[aá]", tag)
             else "Party" if tag[:1] == "p" else None)
    return scope, rest or name


def is_status_ping(msg):
    """'<Champion> <item/spell/rune/status>' generated by alt-clicking things (e.g. 'Nasus Essence Reaver')."""
    if PING_BODY.search(msg):
        return True
    words = msg.split(" - ")[0].split()
    for k in (1, 2, 3):  # champion names are 1-3 words
        if len(words) <= k:
            break
        ch = " ".join(words[:k])
        if ch in CHAMPS or (len(ch) >= 4 and fuzzy(ch, CHAMPS, 85)):
            rest = " ".join(words[k:])
            if fuzzy(rest, STATUS_WORDS, 80) or rest.split()[0] in ("R", "Q", "W", "E"):
                return True
    if fuzzy(msg, STATUS_WORDS, 85):
        return True
    return False


def strip_stray(msg):
    """The ':' after the champion is sometimes OCR'd twice, as a glyph at the start of the message:
    '; go next please', 'il jarvan = garbage', 'i pero aurelio ...'."""
    msg = re.sub(r"^(?:[Il|1]\s*)?[;:|,.'`]+\s*(?=\S)", "", msg)   # ": hola", "I : hola"
    msg = re.sub(r"^(?:il|l|\||1)\s+(?=[a-záéíóúñ])", "", msg)
    msg = re.sub(r"(?<=\w) [:;](?=[a-záéíóúñ]{3,})", " ", msg)   # "te :mueras" (keeps emoticons like ":v")
    if msg[:2] in ("i ", "I ", "l "):
        from .translate import is_spanish
        if is_spanish(msg[2:]):
            msg = msg[2:]       # a lone "i" before Spanish is the stray colon, not the English "I"
    return msg


def norm_spell(champ, spell):
    if spell.startswith("R") and (len(spell) == 1 or spell[1] in " -–.,="):
        return "R"
    if ULTS.get(champ) and fuzz.ratio(spell.lower(), ULTS[champ].lower()) >= 70:
        return "R"  # "Garen used Demacian Justice" (the "R - " was lost by OCR)
    s = re.sub(r"^(?:Unl\w*|Primal) ", "", spell)   # upgraded Teleport / Smite ("Unleashied Smite")
    summ = fuzzy(s, SUMMS, 60)
    if summ:
        return summ
    if ULTS.get(champ) and len(spell) >= 6 and fuzz.partial_ratio(spell.lower(), ULTS[champ].lower()) >= 75:
        return "R"  # the "R" misread: "Ri - Subjugate", "R. - Hemoplague", "È - Chum the Waters"
    return spell


ULT_OWNER = {v.lower(): c for c, v in ULTS.items()}


def ult_owner(spell):
    """'R - Ace in the Hole' -> ('Caitlyn', score): the ult name is long and usually read well."""
    name = re.sub(r"^R\s*[-–]?\s*", "", spell).strip(" .!").lower()
    if len(name) < 5:
        return None, 0
    m = process.extractOne(name, list(ULT_OWNER), scorer=fuzz.ratio)
    return (ULT_OWNER[m[0]], m[1]) if m else (None, 0)


class Roster:
    """Enemy champions of the current game, learned from cleanly read '<Champ> used ...' pings.
    A blurry name ('Lax', 'Ahn', 'Zafer') is then matched against them first (Lux, Ahri, Zaahen)."""
    def __init__(self, min_reads=2):
        self.min_reads = min_reads
        self.reads = {}
        self.last_secs = None

    def observe(self, text):
        ts, t = split_ts(text)
        if ts:
            secs = int(ts[:2]) * 60 + int(ts[3:])
            if self.last_secs is not None and secs < self.last_secs - 300:
                self.reads.clear()                  # chat clock went far back: a new game
                self.last_secs = None
            self.last_secs = secs if self.last_secs is None else max(secs, self.last_secs)
        m = PING_SPELL.match(t)
        if m and m["champ"].strip() in CHAMPS and not t.startswith("["):
            self.reads[m["champ"].strip()] = self.reads.get(m["champ"].strip(), 0) + 1

    def champs(self):
        return [c for c, n in self.reads.items() if n >= self.min_reads]


def match_champ(name, roster=None):
    """Champion named in a ping, tolerant of stray glyphs: ': Morgana', 'I : Nasus', '( Lillia', 'Bel\"Veth'."""
    name = name.replace('"', "'").replace("`", "'").strip()
    cands = [name, re.sub(r"^[^A-Za-z]+", "", name)]
    cands.append(re.sub(r"^[A-Za-z]{1,2}\s*[:;]?\s+(?=[A-Z])", "", cands[-1]))
    cands = [c.strip(" .:;-") for c in dict.fromkeys(cands) if c.strip(" .:;-")]
    for c in cands:
        if c in CHAMPS:
            return c, 100
    best, score = None, 0
    pool = roster.champs() if roster else []
    for c in cands:
        for cand in (c, c.replace(" ", "")):
            m = process.extractOne(cand, CHAMPS, scorer=fuzz.ratio)
            if m and m[1] > score:
                best, score = m[0], m[1]
    if pool:
        # an enemy already seen in this game wins unless another champion matches clearly better
        rb, rs = None, 0
        for c in cands:
            m = process.extractOne(c, pool, scorer=fuzz.ratio)
            if m and m[1] > rs:
                rb, rs = m[0], m[1]
        if rs >= 50 and rs >= score - 20:
            return rb, rs
    return (best, score) if score >= 60 else (None, score)


def classify(line, roster=None):
    """returns (cls, info). roster: optional Roster of this game's enemy champions."""
    ts, t = split_ts(line)
    t = B_FOR_R.sub(" used R - ", t)
    m = PING_SPELL.match(t) if not t.startswith("[") else None   # generated pings never have [Team]/[All]
    if m:
        champ, cscore = match_champ(m["champ"], roster)
        raw_spell = m["spell"].strip()
        spell = norm_spell(champ, raw_spell) if champ else None
        owner, oscore = ult_owner(raw_spell)
        if ((spell == "R" or not champ) and owner and owner != champ and cscore < 100
                and (oscore >= 85 or (oscore >= 75 and oscore > cscore))):
            champ, spell = owner, "R"   # 'Ceición used R Ace in the Hole' -> Caitlyn
        if champ and (spell == "R" or spell in SUMMS):
            return "ping_spell", {"champ": champ, "spell": spell, "pinger": m["pinger"], "ts": ts}
    if PING_ANY.match(t):
        return "ping", {}
    m = PLAYER.match(t)
    if m:
        msg = strip_stray(m["msg"].strip())
        if m["scope"] is None and is_status_ping(msg):
            return "ping", {}
        if m["scope"] is None and SYSTEM.search(msg) and len(msg.split()) <= 6:
            return "system", {}
        if m["champ"] not in CHAMPS or ts is None:
            return "other", {}  # "(2e0)", "10:U3": unreadable line, never translate garbage
        if m["scope"] is None and re.match(r"^[A-Z][\w'.]*(?: [\w'.]+){0,2} used \S", msg):
            return "ping", {}   # "<Enemy> used <Spell>" whose names were unreadable: not typed chat
        name, scope = m["name"].strip(), m["scope"]
        if scope is None:
            # typed chat always has [Team]/[All]/[Party] before the name; its brackets survive even a bad read
            # ("[Ál] Lluvia", "[Teami] Alamas58", "2 [Team] Alamas58"). Without one it is a ping the game wrote
            # ("FJandres (Nami): W - Ready", "lale (Jayce): on the way", "Alamas58 (Ahri): 2327 Gold").
            if "[" not in name and "]" not in name and not _TAG_WORD.match(name):
                return "ping", {}
            scope, name = _broken_scope(name)
        return "player", {"name": name, "champ": m["champ"], "msg": msg, "scope": scope, "ts": ts}
    if SYSTEM.search(t):
        return "system", {}
    if re.match(r"^.{1,30} \([^)]+\) ", t):
        return "ping", {}
    return "other", {}


DROP = {"ping", "system", "other"}


def cls3(c):
    return c if c in ("player", "ping_spell") else "dropped"
