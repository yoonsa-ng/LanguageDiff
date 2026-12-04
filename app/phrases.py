"""Learn the languages your teammates write in: after each game, a short recap of the words, grammar and slang
that came up most, each with how it sounds, what it is made of word by word, what it means, a note on its
grammar or origin, and the sentence from your game it was in (with its translation).

- Notes (app/data/phrase_notes.json) are written by hand: everyday words, grammar patterns and chat slang for
  Korean, Chinese, Spanish, Portuguese and English. No AI service.
- Other words that come up again and again in a game get a card too: the word, its translation (one short
  request to the translation service you already use) and the sentence it was in. In a quiet game, words seen
  once fill the cards left over.
- Mastery: every time a phrase is seen counts, across games (phrasebook.json in the app's folder). After 10 it
  has been learned: it leaves the recap.
"""
import json
import shutil
import re
import threading
import time
from pathlib import Path

from rapidfuzz import fuzz

from .langdetect import base
from .tone import _flames
from .paths import HOME

DATA = Path(__file__).resolve().parent / "data"
BOOK = HOME / "phrasebook.json"
MASTERED = 10           # sightings (across games) after which a phrase is retired from the recap
SHOW = 5                # cards per recap
WORDS = 2               # of them kept for everyday words without a note (when there are some)
SPARE = 8               # more cards kept with a recap: one comes in for each card marked "I know this"
ONCE_LOOKUPS = 12       # at most this many words seen once are looked up to fill a quiet game's recap

# words too common to be worth a card on their own (articles, pronouns, little linking words)
_STOP = {
    "es": """que los las del con por para una uno unos unas como pero mas más muy sus les nos este esta esto
        ese esa eso estos estas hay son está esta estan están fue ser era soy eres tiene tengo tienen hace
        hacer todo toda todos todas otro otra cuando donde quien porque pues bueno sea sin sobre entre hasta
        desde algo ella ellos yo tu tú mi mis te ti él usted ustedes lo le se ya si sí no""",
    "pt": """que os as dos das com por para uma uns umas como mas mais muito seu sua seus nos este esta isso
        esse essa isto tem tenho são está esta estão foi ser era sou ele ela eles elas voce você vc todo toda
        todos quando onde quem porque pois sem sobre entre até desde algo meu minha teu nao não sim aqui""",
    "en": """the and for are but not you your all any can had her was one our out his has him how its let
        who did get got this that with have from they will just what when there their them then than been
        were would could should into some like only also very much more here""",
}
_STOP = {k: set(v.split()) for k, v in _STOP.items()}

# League words, not the language: lanes, roles and shorthand every region writes the same way, and champion names.
# A card for them taught nothing ("mid" came out as Spanish for "from").
_GAME_WORDS = set("""mid bot top adc jg jgl jungle sup supp support ff afk lag ult ulti flash main otp gank ganks
    farm lane team op nerf buff ward wards drag dragon baron nash herald gg wp gj ez ggwp lol xd ok okay noob feed
    feeder int inting tilt carry push tp ignite smite heal exhaust ghost barrier cleanse tower inhib nexus elder
    soul grubs rift report lp elo mmr rank ranked solo duo flex""".split())


def _game_word(w):
    from .gamelex import GENERAL
    from .translate import CHAMPS
    return w in _GAME_WORDS or w in GENERAL or w in CHAMPS
_SPACED = {"zh", "ja"}            # languages written without spaces: notes only, no word cards
_HANGUL = re.compile(r"^[가-힣]{2,}$")
_LATIN_WORD = re.compile(r"[^\W\d_]{3,}", re.U)

# Hangul -> Revised Romanisation, letter by letter (close enough to read aloud; sound changes between
# syllables are not applied)
_INI = "g kk n d tt r m b pp s ss _ j jj ch k t p h".split()
_MED = "a ae ya yae eo e yeo ye o wa wae oe yo u wo we wi yu eu ui i".split()
_FIN = ["", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p", "t", "t",
        "ng", "t", "t", "k", "t", "p", "t"]


def romanise_ko(text):
    return " ".join(_romanise_word(w) for w in text.split())


def _romanise_word(word):
    out = []
    for ch in word:
        c = ord(ch) - 0xAC00
        if 0 <= c < 11172:
            out.append(_INI[c // 588].replace("_", "") + _MED[(c % 588) // 28] + _FIN[c % 28])
        else:
            out.append(ch)
    return "-".join(out) if len(out) > 1 else "".join(out)


def _lang(code):
    b = base(code or "")
    return "zh" if b.startswith("zh") else b


def load_notes(path=DATA / "phrase_notes.json"):
    """{lang: [(entry, compiled regex)]}"""
    raw = json.loads(Path(path).read_text(encoding="utf-8"))
    out = {}
    for lang, entries in raw.items():
        if lang.startswith("_"):
            continue
        rows = []
        for e in entries:
            pat = e.get("match") or re.escape(e["term"])
            if lang not in ("ko", "zh", "ja"):
                pat = r"(?<![\w'])(?:" + pat + r")(?![\w'])"      # Latin letters: whole words
            rows.append((e, re.compile(pat, re.I)))
        out[lang] = rows
    _from_dictionaries(out)
    return out


def _from_dictionaries(out):
    """Slang and champion/item nicknames the translator already knows (app/translate.py, app/gamelex.py) become
    cards too, after the hand-written notes: the meaning without a word-by-word note."""
    from . import gamelex
    from .translate import KO_SLANG
    sources = (("ko", KO_SLANG, "slang"), ("zh", gamelex.ZH_SLANG, "slang"),
               ("ko", gamelex.NICK.get("ko", {}), "nickname"), ("zh", gamelex.NICK.get("zh", {}), "nickname"))
    for lang, table, kind in sources:
        noted = out.setdefault(lang, [])
        known = [rx for e, rx in noted if not e.get("auto")]
        for term in sorted(table, key=len, reverse=True):         # the longest first: "没闪现" before "闪现"
            meaning = table[term]
            if len(term) < 2 or not isinstance(meaning, str) or any(rx.fullmatch(term) for rx in known):
                continue
            if kind == "nickname":
                e = dict(term=term, reading="", literal="", meaning=meaning,
                         note=f"What players call {meaning}: a nickname or a shortened name.", kind=kind)
            else:
                e = dict(term=term, reading="", literal="", meaning=meaning, note="", kind=kind)
            if lang == "ko":
                e["reading"] = romanise_ko(term)
            e["auto"] = True
            noted.append((e, re.compile(re.escape(term), re.I)))


class PhraseBook:
    """Collects the phrases of one game, then makes its recap and remembers how often each was seen."""

    def __init__(self, path=BOOK, notes=None):
        self.path = Path(path)
        self.notes = notes if notes is not None else load_notes()
        self.lock = threading.Lock()
        try:
            self.book = json.loads(self.path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            self.book = {}
        self.book.setdefault("terms", {})
        self.game = {}

    def last(self):
        """The last recap made (kept across restarts), or None."""
        return self.book.get("last")

    def add(self, original, shown, lang, translated=True):
        """A chat message: its original text, the translation shown (or the text again) and its language."""
        lang = _lang(lang)
        if not original or not lang:
            return
        with self.lock:
            spans = []
            for e, rx in self.notes.get(lang, []):
                m = rx.search(original)
                if m and e.get("auto") and any(a < m.end() and m.start() < b for a, b in spans):
                    continue           # inside a phrase already counted ("ㄱㄱ" inside "ㄱㄱㄱ")
                if m:
                    spans.append(m.span())
                    self._count(f"{lang}:{e['term']}", lang, e["term"], original, shown, translated, entry=e)
            if lang in _SPACED:
                return
            for m in (_LATIN_WORD.finditer(original) if lang != "ko" else re.finditer(r"\S+", original)):
                w = m.group(0).strip(".,!?~;:\"'()[]").lower()
                if any(a <= m.start() < b for a, b in spans):
                    continue                                  # part of a phrase with a note
                if lang == "ko":
                    if not _HANGUL.match(w):
                        continue
                elif w in _STOP.get(lang, ()) or len(set(w)) < 2 or _game_word(w):
                    continue
                self._count(f"{lang}:w:{w}", lang, w, original, shown, translated)

    def _count(self, key, lang, term, original, shown, translated, entry=None):
        g = self.game.get(key)
        if g is None:
            g = self.game[key] = dict(lang=lang, term=term, entry=entry, count=0, example=original,
                                      example_tr=shown if translated else None)
        g["count"] += 1
        if translated and not g["example_tr"]:
            g["example"], g["example_tr"] = original, shown

    def finish(self, word_translator=None, now=None):
        """The game is over: its recap (a dict: cards, retired), or None if no foreign chat was seen.
        word_translator(word, lang) -> its translation or None: for words that have no note."""
        with self.lock:
            game, self.game = self.game, {}
        if not game:
            return None
        terms = self.book["terms"]
        ranked, once = [], []
        for key, g in game.items():
            before = terms.get(key, {}).get("seen", 0)
            if before >= MASTERED or terms.get(key, {}).get("known"):
                continue                                       # learned in an earlier game, or marked known
            if g["entry"] is None and g["count"] < 2:
                # seen once: only to fill a quiet game's recap, and not from a flaming message (insults and
                # keyboard-mashed words are what a one-off word from one of those usually is)
                if not _flames(g["example_tr"] or "", g["example"]):
                    once.append((0, key, g, before))
                continue
            score = g["count"] * ((2 if g["entry"].get("auto") else 3) if g["entry"] else 1)
            ranked.append((score, key, g, before))
        ranked.sort(key=lambda r: -r[0])

        # the best phrases with notes, and a couple of the words that came up most, then the best of the rest
        noted = [r for r in ranked if r[2]["entry"]]
        words = [r for r in ranked if not r[2]["entry"]]
        cards, tried = [], set()

        def take(rows, limit):
            for score, key, g, before in rows:
                if len(cards) >= limit:
                    return
                if key in tried:
                    continue
                tried.add(key)
                e = g["entry"]
                if e is None:
                    meaning = word_translator(g["term"], g["lang"]) if word_translator else None
                    m_ = (meaning or "").strip(" .!?").lower()
                    if not m_ or m_ == g["term"].lower() or (g["count"] < 2 and fuzz.ratio(m_, g["term"].lower()) >= 80):
                        continue                # a name, or a word the translator leaves (nearly) as it is
                    e = dict(term=g["term"], reading=romanise_ko(g["term"]) if g["lang"] == "ko" else "",
                             literal="", meaning=meaning.strip(), note="", kind="word")
                seen = before + g["count"]
                cards.append(dict(key=key, lang=g["lang"], term=e["term"], reading=e.get("reading", ""),
                                  literal=e.get("literal", ""), meaning=e.get("meaning", ""),
                                  note=e.get("note", ""), kind=e.get("kind", "word"), count=g["count"],
                                  seen=min(seen, MASTERED), mastered=seen >= MASTERED, example=g["example"],
                                  example_tr=g["example_tr"]))

        take(noted, SHOW - WORDS)
        take(words[:8], len(cards) + WORDS)        # at most a few lookups
        take(noted, SHOW)
        take(words[:12], SHOW)
        # a quiet game (few words came up twice): the words seen once fill what is left, in the order they came
        # up; a word the translator leaves as it is or nearly so (a typo, a name) is skipped
        once = once[:ONCE_LOOKUPS]
        take(once, SHOW)
        shown = {c["key"] for c in cards}
        take(noted, SHOW + SPARE)                  # spares, shown as cards are marked known
        take(words[:16], SHOW + SPARE)
        take(once, SHOW + SPARE)

        retired = []
        for key, g in game.items():
            t = terms.setdefault(key, {"seen": 0, "games": 0})
            was = t["seen"]
            t["seen"] += g["count"]
            t["games"] += 1
            if key in shown:
                t["shown"] = True
            if was < MASTERED <= t["seen"] and (g["entry"] or t.get("shown")):
                retired.append(g["entry"]["term"] if g["entry"] else g["term"])
        recap = dict(cards=cards, show=SHOW, retired=retired[:12],
                     when=time.strftime("%Y-%m-%d %H:%M", time.localtime(now)))
        self.book["last"] = recap
        self.save()
        return recap if cards or retired else None

    def set_known(self, key, known=True):
        """The user knows this phrase (or, undone, doesn't): it is left out of the recaps from now on."""
        with self.lock:
            t = self.book["terms"].setdefault(key, {"seen": 0, "games": 0})
            if known:
                t["known"] = True
            else:
                t.pop("known", None)
            for c in (self.book.get("last") or {}).get("cards", []):
                if c.get("key") == key:
                    c["known"] = known
            self.save()

    def known(self):
        """[(key, term)] of the phrases marked known."""
        return [(k, k.split(":")[-1]) for k, t in self.book["terms"].items() if t.get("known")]

    def save(self):
        try:
            tmp = self.path.with_suffix(".tmp")
            tmp.write_text(json.dumps(self.book, ensure_ascii=False, indent=1), encoding="utf-8")
            try:
                tmp.replace(self.path)
            except OSError:
                # some setups can't rename here (a redirected AppData: "cannot move the file to a different
                # disk drive"): copy it over instead
                shutil.copyfile(tmp, self.path)
                tmp.unlink(missing_ok=True)
        except OSError:
            pass
