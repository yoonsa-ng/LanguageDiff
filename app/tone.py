"""What a chat message is for, as a small badge next to it, and which players are tilting.

- tag(): Shotcall (a call to act: "group mid", "baron?", "no flash"), Question, or Flame (insults, blame, tilt).
  Read from the English translation (or the message itself when it is English) and, for the languages players
  flame in most, from the original words too ("ㅅㅂ", "傻逼", "manco").
- Tilt: a player whose messages turn negative faster and harder (several flames close together, getting worse)
  gets a [Tilted] badge for a few minutes, so you know not to engage or count on them for risky plays.

Keyword rules, no AI service: quick, free, private, and right most of the time on game chat."""
import re
import time

SHOTCALL, QUESTION, FLAME = "Shotcall", "Question", "Flame"

# English (translations and English chat). Whole words.
_FLAME_EN = r"""idiot|idiots|stupid|dumb|dumbass|moron|retard\w*|trash|garbage|useless|noob|noobs|nob|braindead|
    brain ?dead|clown|clowns|dog|dogshit|bot (?:player|tier)|worst|pathetic|loser|losers|shit\w*|fuck\w*|f+u+c*k+|
    wtf|stfu|kys|kill yourself|uninstall|report(?:ed)?|inting|int+ing|int+er|feeder|feeding|throwing|thrower|
    griefing|troll(?:ing)?|cancer|toxic|disgusting|hopeless|pig|monkey|bitch\w*|bastard|asshole|cunt|whore|
    son of a|your (?:mother|mom|mum)|mother ?fucker|motherfucker|piece of shit|lunatic|so bad|are you blind|
    learn to play|l2p|go die|hope you die|die in real life|hate you|mf|jungle diff|mid diff|top diff|bot diff|adc diff|support diff|diff|ez|ezz+|
    get lost|shut up|fuck off|hand ?cam|0 iq|zero iq|no brain"""
# words players flame with, in the chat's own language
_FLAME_SRC = r"""ㅅㅂ|ㅆㅂ|시발|씨발|씨벌|시벌|싸발|ㅂㅅ|병신|븅신|ㅄ|새끼|섀끼|ㅅㄲ|개새|존나|졸라|ㅈㄴ|미친|ㅁㅊ|꺼져|ㄲㅈ|
    닥쳐|ㄷㅊ|느금|니애미|니엄마|애미|애비|패드립|좆|ㅈ같|트롤|던지|던짐|
    傻逼|傻b|煞笔|沙比|sb|废物|垃圾|你妈|尼玛|nmsl|孤儿|演员|下饭|弱智|脑残|滚|菜狗|坑货|送死|
    puta|puto|mierda|manco|mancos|inutil|inútil|basura|malo|malisimo|pendejo|imbecil|imbécil|idiota|estupido|
    estúpido|tonto|ctm|csm|hdp|ptm|conchetumare|qlo|culiao|weon|weón|verga|cagada|cagaste|reportar|
    lixo|ruim|burro|merda|caralho|porra|fdp|
    сука|блять|бля|нуб|дебил|идиот|урод|мусор|тупой|даун|днище|рак|кретин"""
_CALL_EN = r"""go|let'?s|lets|group|grp|push|back|recall|reset|baron|nash|drag|dragon|drake|soul|herald|grubs?|
    void|elder|tower|turret|inhib|nexus|end|fight|engage|disengage|dont fight|don'?t fight|wait|ward|wards|
    sweep|split|splitpush|come|help|gank|focus|kill|take|def|defend|protect|peel|care|careful|watch out|
    no flash|no ult|no tp|missing|mia|ss|ult|tp|don'?t die|invade|contest|rotate|follow|all in|dive|retreat|run|
    bait|stop|play safe|surrender|ff|vote|open|camp|swap|lane swap|buff|scuttle|crab|vision|now|asap|hurry|ready|on my way|omw|coming|cooldown|summs|flash"""
_Q_START = r"""where|what|why|who|when|how|which|can|could|should|shall|will|would|does|did|is|are|am|was|
    were|have|has|any|anyone"""

# thanks are not calls: "thanks for the help" has "help" in it, "ty for coming" has "coming"
_THANKS_RX = re.compile(r"\b(?:thank you|thanks?|thx|tyvm|ty)\b(?:\s+(?:so|very)\s+much)?"
                        r"(?:\s+for\s+(?:the|your|ur|that)?\s*\w+(?:ing)?)?|\bfor\s+(?:the|your|ur)\s+help\b", re.I)


def _join(words):
    """A word list written over several lines -> regex alternatives (phrases keep their spaces)."""
    return re.sub(r"\s*\n\s*", "", words.strip())


_FLAME_EN_RX = re.compile(r"(?<![\w'])(?:" + _join(_FLAME_EN) + r")(?![\w'])", re.I)
_FLAME_SRC_RX = re.compile("(?:" + _join(_FLAME_SRC) + ")", re.I)
_CALL_RX = re.compile(r"(?<![\w'])(?:" + _join(_CALL_EN) + r")(?![\w'])", re.I)
_Q_RX = re.compile(r"^\s*(?:" + _join(_Q_START) + r")\b", re.I)
_Q_SRC_RX = re.compile(r"[?？]|(?:냐|니|나요|까|까요|죠|임\?|음\?|吗|呢|么|吧[?？]|qué|que onda|dónde|donde|por ?qué|cuándo|"
                       r"cómo|quién|onde|por que|quando|como|quem)\s*[?？]?\s*$", re.I)
# Latin words of the source-language list are matched as whole words (a "sb" inside "sbs" is not a flame)
_WORDY = re.compile(r"^[a-zA-Z]+$")


def _flames(text, original):
    """How many flaming words a message has (its English text and its original)."""
    n = max(len(_FLAME_EN_RX.findall(text or "")), len(_FLAME_EN_RX.findall(original or "")))
    for m in _FLAME_SRC_RX.finditer(original or ""):
        w, a, b = m.group(0), m.start(), m.end()
        if _WORDY.match(w) and ((a and original[a - 1].isalnum()) or (b < len(original) and original[b].isalnum())):
            continue
        n += 1
    return n


def _heat(text, original):
    """Extra signs of anger: shouting in capitals, !!!, ????, letters typed over and over."""
    src = original or text or ""
    letters = [c for c in src if c.isalpha() and c.isascii()]
    caps = len(letters) >= 8 and sum(c.isupper() for c in letters) / len(letters) > 0.7
    return int(caps) + int(bool(re.search(r"[!?！？]{3,}", src))) + int(bool(re.search(r"(\w)\1{4,}", src)))


def tag(text, original=None):
    """FLAME, QUESTION, SHOTCALL or None for one message. text: its English translation (or the message)."""
    t = (text or "").strip()
    if not t:
        return None
    if _flames(t, original):
        return FLAME
    if t.rstrip().endswith(("?", "？")) or _Q_RX.match(t) or (original and _Q_SRC_RX.search(original)):
        return QUESTION
    if _CALL_RX.search(_THANKS_RX.sub(" ", t)):
        return SHOTCALL
    return None


class TiltRadar:
    """Each player's recent negativity. Tilted: in the last 2 minutes at least 3 flaming messages, or 2 within
    40 s, the second worse; it stays on for 3 minutes after their last flame."""

    WINDOW, HOLD = 120.0, 180.0

    def __init__(self):
        self.log = {}           # name -> [(time, score)]
        self.since = {}         # name -> time they were found tilted

    def add(self, name, text, original=None, now=None):
        """Record a message; True if the player is tilted now."""
        now = time.monotonic() if now is None else now
        f = _flames(text, original)
        score = (f + _heat(text, original)) if f else 0
        h = [(t, s) for t, s in self.log.get(name, []) if now - t < self.WINDOW] + [(now, score)]
        self.log[name] = h[-20:]
        flames = [(t, s) for t, s in h if s > 0]
        worse = len(flames) >= 2 and now - flames[-2][0] < 40 and flames[-1][1] > flames[-2][1]
        if len(flames) >= 3 or worse or sum(s for _, s in flames) >= 5:
            self.since[name] = now
        return self.tilted(name, now)

    def tilted(self, name, now=None):
        now = time.monotonic() if now is None else now
        last_flame = max((t for t, s in self.log.get(name, []) if s > 0), default=None)
        if name not in self.since or last_flame is None:
            return False
        if now - last_flame > self.HOLD:
            del self.since[name]
            return False
        return True
