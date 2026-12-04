"""Spanish -> English translation of typed chat.

Default backend: Argos Translate (local, offline, CPU). Optional: DeepL or Google with API keys from the
config; on any network/API error it falls back to Argos. Lines that are not Spanish (English, "gg",
"xd", champion names) are shown untranslated.

Argos is a small general-purpose model and LATAM gaming chat is hard for it, so the text is normalised
first: ALL-CAPS lowered, stretched letters collapsed ("queeee"), slang/abbreviations expanded, champion
names protected, keyboard-smash and laughter kept out of the model. If the output looks broken (empty,
much shorter than the input, music notes) the original is shown instead.
"""
import json
import threading
import re
import time
from .languages import service_code
from . import gamelex
from .langdetect import detect, base
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

_CD = json.loads((Path(__file__).resolve().parent / "data" / "cooldowns.json").read_text(encoding="utf-8"))
CHAMPS = {c.lower(): c for c in _CD["champions"]}
CHAMPS.update({c.lower().replace("'", "").replace(" ", ""): c for c in _CD["champions"]})
# champion names as the game writes them, longest first ("Lee Sin" before "Lee"): kept untranslated by the
# online services ("con la Senna" is not "with the Seine")
_CHAMP_RX = re.compile(r"(?<![\w'])(" + "|".join(re.escape(c) for c in sorted(set(CHAMPS.values()), key=len, reverse=True))
                       + r")(?![\w'])")


# champion names of two words or with an apostrophe ("lee sin", "kai'sa"), any case
_MULTI_RX = re.compile(r"(?<![\w'])(?:" + "|".join(re.escape(k) for k in sorted((k for k in CHAMPS if re.search(r"[ ']", k)),
                       key=len, reverse=True)) + r")(?![\w'])", re.I)


def _keep_names(text, wrap, esc=True):
    """The text with every champion name put through wrap(name) (the service's "keep this as it is" markup);
    None when there is no champion name (then the text goes as before). esc: the rest is HTML/XML."""
    from html import escape
    if not _CHAMP_RX.search(text):
        return None
    e = (lambda x: escape(x, False)) if esc else (lambda x: x)
    parts = _CHAMP_RX.split(text)             # odd items are the names
    return "".join(wrap(e(x)) if i % 2 else e(x) for i, x in enumerate(parts))


def _unmark(text, open_, close):
    from html import unescape
    return unescape(text.replace(open_, "").replace(close, ""))

# abbreviations / LATAM slang -> standard Spanish (or the LoL English term the model keeps as-is)
SLANG = {
    "q": "que", "xq": "porque", "pq": "porque", "porq": "porque", "pk": "porque", "tmb": "también", "tb": "también",
    "x": "por", "d": "de", "k": "que", "ke": "que", "toy": "estoy", "ta": "está", "tas": "estás", "toi": "estoy",
    "vrg": "verga", "alv": "a la verga", "ntp": "no te preocupes", "nmms": "no mames", "nms": "no mames",
    "wey": "güey", "we": "güey", "bn": "bien", "mñn": "mañana", "msj": "mensaje", "sl": "solo", "pa": "para",
    "dnd": "donde", "aki": "aquí", "aca": "acá", "vamo": "vamos", "vmos": "vamos", "nd": "nada", "aver": "a ver",
    "tmr": "tu madre", "ctm": "concha tu madre", "hdp": "hijo de puta", "ptm": "puta madre", "pto": "puto",
    "pta": "puta", "osea": "o sea", "weon": "huevón", "wn": "huevón", "webada": "tontería", "huevada": "tontería",
    "mnto": "minuto", "min": "minuto", "despuesde": "después de", "compa": "amigo", "porfa": "por favor",
    "xfa": "por favor", "plis": "por favor", "nose": "no sé", "nc": "no sé", "ns": "no sé", "sip": "sí", "nop": "no",
}
# Spanish-ised LoL verbs and role names -> the English term (Argos keeps English words as they are)
LOL_TERMS = {
    "carreando": "carrying", "carrear": "carry", "carreo": "carry", "gankeo": "gankeó", "gankear": "gank",
    "feedeando": "feeding", "feedear": "feed", "feeder": "feeder", "farmear": "farm", "pushear": "push",
    "rushear": "rush", "dodgeo": "me salgo", "dodgear": "salir", "dodgeas": "te sales", "otp": "one-trick", "main": "main", "tiltea": "tilts", "tilteado": "tilted", "supp": "support", "sup": "support",
    "jg": "jungler", "jungla": "jungle", "mid": "mid", "bot": "bot", "top": "top", "adc": "ADC",
    "ff": "surrender", "afk": "AFK", "lag": "lag", "ult": "ultimate", "flash": "Flash",
    # more of LATAM's Spanish-ised game verbs (terms as in the League of Legends Wiki's Terminology page)
    "kitear": "kite", "kiteando": "kiting", "tankear": "tank", "tankeando": "tanking", "pokear": "poke",
    "pokeando": "poking", "baitear": "bait", "baiteando": "baiting", "smitear": "smite", "flashear": "flash",
    "flasheo": "flashed", "farmeo": "farm", "farmeando": "farming", "pusheo": "push", "pusheando": "pushing",
    "roamear": "roam", "roameando": "roaming", "wardear": "ward", "wardeo": "ward", "wardeando": "warding",
    "tradear": "trade", "tradeando": "trading", "stunear": "stun", "feedeo": "feeding", "intear": "feed on purpose",
    "inteando": "feeding on purpose", "inteo": "feeding on purpose", "gankea": "gank", "gankeen": "gank",
    "gankeame": "gank for me", "nashor": "Baron", "inhi": "inhibitor", "ulti": "ultimate", "ulty": "ultimate",
    "tryhardear": "tryhard", "nerfear": "nerf", "nerfearon": "nerfed", "buffear": "buff", "buffearon": "buffed",
    "trolear": "troll", "troleando": "trolling", "troleo": "trolling", "backear": "recall", "bakear": "recall",
    "carrea": "carry", "carreame": "carry me", "rushea": "rush", "suppo": "support", "split": "split push",
    "oneshot": "one-shot", "focusear": "focus", "focuseen": "focus", "dragon": "dragon", "heraldo": "Herald",
}
LAUGH = re.compile(r"^(?:j+[aeiou]+)+j*$|^(?:[aeiou]*j+)+[aeiou]*$|^x+d+$|^a{3,}$|^[jsk]+$|^lo+l$|^(?:ha)+h?$", re.I)

EN = set("""the an is are was were be been you your yours i me my we our they them it its it's this that to of and
or but not yes yeah yea ya go going gank help ward why what how where who when come on just im i'm dont don't can
can't cant please pls plz lets let's with for from have has had do does did will would should could get got push
back report all team play he she his her him only one two now here there time nice good bad well need want us so
too very much stop again more fight sorry thanks thanks thx ty mb die dead kill killed dive lane jungle support
bro man like fr lit god gud great useless trash garbage wtf fk fkn fuck shit sht dog easy diff believe lose win
won lost game end troll ez gg ggez ggs wp noob player players enemy enemies ally allies never ever
always again sure ok okay lol lmao omg idk tho though because cause yo hey hello hi bye guys guy ur u r im ill
should've wont won't isnt isn't doesnt doesn't didnt didn't any some""".split())
ES = set("""el la los las un una unos unas es son que de del en y o pero si sí yo tu tú mi mis me te se nos le les
lo por para con sin como cuando donde qué cómo ya vamos va ven aqui aquí ahi ahí alla allá esta está estoy estas
estás eres soy somos fue era muy mas más bien mal todo toda todos todas nada nadie porque pues entonces ese esa
eso este esto hay tiene tengo tienen hace hacer hice puedo puede pueden quiero quiere quieres dale vamo vos sos
boludo güey wey pendejo pendejos culero mierda puta puto verga chingada chingado jajaja jaja gracias favor ayuda
ayer hoy siempre nunca otra otro otros vez veces solo sólo así asi aun aún tambien también ni nunca cada mucho
mucha poco menos mejor peor ganar gana ganen gano ganamos perder perdemos jugar juega jugaste juegan jugando
matar mata mato mates muerto muerta llegaba llega llegue llego sabe saben sabes quien quién quiere ayuda torre
basura malo mala buen bueno buena hablen habla hablo español verdad mente tuya tuyo suyo suya ves veo ver dice
dije decir sirve sirven pasa paso pasó porque qué cual cuál odio amor poder poderes entenderias entender
significa toca culpa nuestro nuestra equipo nosotros ustedes ellos ella él dios santo amigo hermano bro men
cierra hocico boca pelas tranqui tranquilo comentarios toxico tóxico tenganlo tomalo quieras destruida estaba
después despues antes ahora luego rapido rápido lento compa wey ps osea pa jala jalan maestria maestría sacas
imbeciles imbéciles bola madre maddre hola holaa buenas buenos saludos putos putas rata ratas ojala ojalá mueras
muere muérete vida perro perra manco mancos inutil inútil pinche cabron cabrón carajo joder coño pelotudo gil
forro culo chupa chupala mamon mamón cagada cagaste cagaron vengan ayuden ayudame ayúdame voy vas van cuidado
falta che weon huevon huevón""".split())
# a lone swear word is an exclamation ("pta!" = "damn!"), not an insult aimed at someone
EXCLAIM = {"ni yo": "yo tampoco", "yo tmb": "yo también", "pta": "puta madre", "puta": "puta madre", "ptm": "puta madre", "verga": "a la verga",
           "mierda": "mierda", "carajo": "carajo", "chale": "chale"}
ES_SUFFIX = re.compile(r"(?:ando|iendo|ción|cion|amos|emos|imos|aste|iste|aron|ieron|ado|ido|ada|ida|ito|ita|"
                       r"illo|illa|mente|ería|eria|aba|aban|ía|ían|ar|er|ir)$")


def _words(text):
    return re.findall(r"[a-záéíóúñü']+", text.lower())


def is_spanish(text):
    """True only with positive Spanish evidence outweighing English evidence."""
    words = [w for w in _words(text) if w not in CHAMPS and not LAUGH.match(w)]
    if not words:
        return False
    es = en = 0
    for w in words:
        w2 = re.sub(r"(.)\1{2,}", r"\1", w)
        if w2 in ES:
            es += 1
        elif w2 in EN:
            en += 1
        elif w2 in SLANG or w2 in ("carreando", "gankeo", "feedeando", "tilteado"):
            es += 1
        elif re.search(r"[áéíóúñ¿¡]", w2) or (len(w2) >= 5 and ES_SUFFIX.search(w2)):
            es += 0.6 if len(w2) < 6 else 1
    return es > en and es >= 1


def is_english(text):
    return not is_spanish(text)


def normalise(text):
    """Prepare a chat message for the MT model."""
    t = text.strip()
    letters = [c for c in t if c.isalpha()]
    if letters and sum(c.isupper() for c in letters) / len(letters) > 0.7:
        t = t.lower()                                       # ALL CAPS confuses the model
    t = re.sub(r"([a-záéíóúñ])\1{2,}", r"\1", t, flags=re.I)  # queeee -> que
    if t.lower().strip(" .!?¡¿") in EXCLAIM:                # short phrases ("ni yo": "me neither", not "nor me")
        return EXCLAIM[t.lower().strip(" .!?¡¿")]
    if re.sub(r"[^\w]", "", t.lower()) in EXCLAIM:
        return EXCLAIM[re.sub(r"[^\w]", "", t.lower())]

    t = _MULTI_RX.sub(lambda m: CHAMPS[m.group(0).lower()], t)     # "lee sin" -> "Lee Sin"
    def sub(m):
        w = m.group(0)
        lw = w.lower()
        if lw in CHAMPS:
            return CHAMPS[lw]                                # protect champion names: "senna" -> "Senna"
        return SLANG.get(lw) or LOL_TERMS.get(lw) or w
    return re.sub(r"[A-Za-zÁÉÍÓÚáéíóúñÑü']+", sub, t)


def postfix(src, out):
    """Repair what the general-purpose model gets wrong in game chat."""
    from rapidfuzz import fuzz
    # champion names mangled by the model ("Seraphine" -> "Seraprine", "Yasuo" -> "Yasoo")
    for ch in {CHAMPS[w.lower()] for w in re.findall(r"[A-Za-z']+", src) if w.lower() in CHAMPS}:
        if ch not in out:
            toks = re.findall(r"[A-Za-z']+", out)
            best = max(toks, key=lambda t: fuzz.ratio(t.lower(), ch.lower()), default=None)
            if best and fuzz.ratio(best.lower(), ch.lower()) >= 60:
                out = re.sub(rf"\b{re.escape(best)}\b", ch, out, count=1)
    # ganar = to win (a game), not "to gain"
    if re.search(r"\bgan(?:ar|en|es|e|o|ó|amos|aste|aron|ando)\b", src, re.I):
        out = re.sub(r"\bgain(s|ed|ing)?\b", lambda m: "win" + {"s": "s", "ed": "", "ing": "ning"}.get(m.group(1) or "", ""),
                     out)
    return out




# Korean chat slang and LoL shorthand -> English game terms, put in before translating (online and offline).
# Translators know none of it ("ㅈㄱㅊㅇ", "개찌는" -> "Dog-Biter"); with the terms in English they do fine.
# Longest match first; a key matches only at the start of a word unless it is in KO_SUFFIX.
KO_SLANG = {
    # jamo shorthand (initial consonants of the words)
    "ㅈㅈ": "gg", "ㄱㄱ": "let's go", "ㄱㄱㄱ": "let's go", "ㅇㅇ": "yes", "ㄴㄴ": "no", "ㅇㅋ": "ok", "ㅇㅋㅇㅋ": "ok ok",
    "ㅈㅅ": "sorry", "ㅁㅇ": "sorry", "ㅁㅇㅁㅇ": "sorry sorry", "ㄳ": "thanks", "ㄱㅅ": "thanks", "ㄱㅅㄱㅅ": "thanks",
    "ㅅㄱ": "good work", "ㅅㄱㅇ": "good work", "ㄱㄷ": "wait", "ㄱㄷㄱㄷ": "wait wait", "ㅊㅋ": "congrats",
    "ㅎㅇ": "hi", "ㅂㅇ": "bye", "ㅂㅂ": "bye", "노플": "no Flash", "노점멸": "no Flash", "노궁": "no ult", "노텔": "no Teleport", "플없": "no Flash", "궁없": "no ult", "ㄱㅊ": "it's fine", "ㄱㅊㄱㅊ": "it's fine", "ㄴㅇㅅ": "nice",
    "ㄷㄷ": "wow", "ㄷㄷㄷ": "wow", "ㅇㅈ": "agreed", "ㄹㅇ": "for real", "ㅁㄹ": "dunno", "ㅈㅂ": "please",
    "ㄴㄱ": "who", "ㅇㄷ": "where", "ㅇㄴ": "oh no", "ㅁㅊ": "crazy", "ㅁㅊㄴ": "lunatic", "ㄲㅈ": "get lost",
    "ㅆㅂ": "fuck", "ㅅㅂ": "fuck", "씨ㅂ": "fuck", "ㅆㅂㄹ": "fucker", "ㅅㅂㄹ": "fucker", "ㅂㅅ": "idiot",
    "ㅄ": "idiot", "ㅈㄴ": "fucking", "ㅈㄹ": "bullshit", "ㅈ같네": "fucked up", "ㅈ같다": "fucked up",
    "ㅈㅁ": "fucked", "ㄷㅊ": "shut up", "ㅌㅌ": "run", "ㄱㅁ": "come on", "ㅃㄹ": "hurry",
    "ㅈㄱ": "jungle", "ㅈㄱㄹ": "jungler", "ㅁㄷ": "mid", "ㅂㅌ": "bot", "ㅅㅍ": "support",
    "ㅈㄱㅊㅇ": "jungle diff", "ㅈㄱㅊ": "jungle diff", "ㅁㄷㅊㅇ": "mid diff", "ㅁㄷㅊ": "mid diff",
    "ㅌㅊㅇ": "top diff", "ㅌㅊ": "top diff", "ㅇㄷㅊㅇ": "ADC diff", "ㅇㄷㅊ": "ADC diff",
    "ㅅㅍㅊㅇ": "support diff", "ㅅㅍㅊ": "support diff", "ㅂㅌㅊㅇ": "bot diff", "ㅂㅌㅊ": "bot diff",
    "ㅍㅊㅇ": "support diff", "ㄱㅊㅇ": "gap diff",
    # phrases the translators get wrong ("눈깔에 좆 박았나" = "are you blind", not "hit in the eye")
    "눈깔에 좆 박았나": "are you fucking blind", "눈깔에좆박았나": "are you fucking blind",
    "눈깔에 좇 박았나": "are you fucking blind", "눈깔에좇박았나": "are you fucking blind",
    "눈깔에좆박았노": "are you fucking blind", "눈깔에좇박았노": "are you fucking blind",
    "눈깔 삐었냐": "are you blind", "눈깔 삐었나": "are you blind", "눈 없냐": "are you blind",
    "핑을 안보네": "ignores the pings", "핑을 안 보네": "ignores the pings", "핑 안보네": "ignores the pings",
    "핑을 안봐": "doesn't look at the pings", "핑을 안 봐": "doesn't look at the pings",
    "핑 안봐": "doesn't look at the pings", "핑 좀 봐": "look at the pings", "핑 봐": "look at the pings",
    "갱 좀": "gank please", "갱 와": "come gank", "갱와": "come gank", "갱 안와": "doesn't come gank",
    "갱은 안와": "doesn't come gank", "갱도 안와": "doesn't even come gank", "갱도 안 오냐": "won't even come gank",
    "씹네": "ignores me", "씹냐": "are you ignoring me", "씹지 마": "don't ignore me", "씹지마": "don't ignore me",
    "말을 먹어": "ignores what I say", "말을 먹네": "ignores what I say", "말을 씹어": "ignores what I say",
    "말을 씹네": "ignores what I say", "말 씹네": "ignores what I say", "말 씹냐": "are you ignoring me",
    # diffs and roles
    "정글 차이": "jungle diff", "정글차이": "jungle diff", "정차": "jungle diff", "탑 차이": "top diff",
    "탑차이": "top diff", "미드 차이": "mid diff", "미드차이": "mid diff", "원딜 차이": "ADC diff",
    "원딜차이": "ADC diff", "서폿 차이": "support diff", "서폿차이": "support diff", "바텀 차이": "bot diff",
    "바텀차이": "bot diff", "봇 차이": "bot diff", "봇차이": "bot diff", "실력 차이": "skill diff",
    "실력차이": "skill diff", "차이": "diff", "정글러": "jungler", "정근러": "jungler", "정글": "jungle", "원딜": "ADC", "서폿": "support",
    "바텀": "bot lane", "봇": "bot lane", "탑": "top lane", "미드": "mid lane", "라인": "lane",
    # swearing (keep the meaning: translators soften or mistranslate it)
    "씨발놈아": "motherfucker", "씨발놈": "motherfucker", "씨발": "fuck", "시발": "fuck", "씨바": "fuck", "씨벌": "fuck", "씨팔": "fuck",
    "시바": "fuck", "십알": "fuck",
    "개씨발": "fucking", "개새끼": "son of a bitch", "새끼야": "you bastard", "새끼": "bastard", "병신": "idiot",
    "븅신": "idiot", "존나": "fucking", "졸라": "fucking", "좆같네": "fucked up", "좆같다": "fucked up",
    "좆같은": "fucking", "좇같네": "fucked up", "좆밥": "noob", "좆": "dick", "좇": "dick", "눈깔": "eyes",
    "꺼져": "get lost", "닥쳐": "shut up", "미친놈": "lunatic", "미친": "crazy", "또라이": "psycho",
    "패드립": "insulting your mom", "엠창": "on my mother's life", "노답": "hopeless", "에바": "too much",
    "개못하네": "so bad", "개못함": "so bad", "개못해": "so bad",
    # praise
    "개찌는": "insanely good", "개쩌는": "insanely good", "개쩐다": "insane", "개쩌네": "insane",
    "개잘하네": "so good", "쩐다": "amazing", "쩌네": "amazing", "쩔어": "amazing", "나이스": "nice",
    "굿굿": "good good", "캐리": "carry", "하드캐리": "hard carry", "갓": "god-tier",
    # game words
    "서렌 치자": "let's surrender", "서렌치자": "let's surrender", "서렌": "surrender", "항복": "surrender",
    "미아": "missing", "점멸": "Flash", "플래시": "Flash", "텔": "Teleport", "점화": "Ignite", "탈진": "Exhaust",
    "정화": "Cleanse", "유체화": "Ghost", "방어막": "Barrier", "강타": "Smite", "궁": "ult", "쿨": "cooldown",
    "스펠": "summoner spells", "한타": "teamfight", "갱": "gank", "와드": "ward", "핑와": "control ward",
    "제어와드": "control ward", "핑": "ping", "용": "dragon", "드래곤": "dragon", "바론": "Baron",
    "전령": "Herald", "유충": "Voidgrubs", "억제기": "inhibitor", "억제": "inhibitor", "포탑": "tower",
    "타워": "tower", "백도어": "backdoor", "다이브": "dive", "로밍": "roam", "킬각": "kill chance",
    "딜": "damage", "던짐": "throwing", "던지네": "is throwing", "트롤": "troll",
    "탈주": "left the game", "닷지": "dodge", "닷지해": "dodge", "닷지함": "I am dodging", "원챔": "one-trick", "원챔임": "I am a one-trick", "장인": "main (one-trick)", "모스트": "best champion", "주챔": "main champion", "픽": "pick", "밴": "ban", "스왑": "swap", "라인 스왑": "lane swap", "닷지각": "going to dodge", "템": "items", "레벨": "level", "렙": "level",
    "씨에스": "CS", "귀환": "recall", "부쉬": "bush", "풀숲": "bush",
    # terms checked against Namu Wiki's "리그 오브 레전드/용어" and ".../용어/은어" pages (the meanings are our own;
    # the wiki's text is CC BY-NC-SA, nothing is copied). Left out: words that are also everyday Korean ("심해":
    # "it's bad", "세탁", "혜지" a name) and one-syllable ones that sit inside other words ("핵" in "핵심")
    "딜교": "trade", "딜교환": "trade", "막타": "last hit", "디나이": "deny", "카정": "counter-jungle",
    "인베": "invade", "인베이드": "invade", "스플릿": "split push", "이니시": "engage", "이니시에이팅": "engage",
    "카이팅": "kiting", "포킹": "poke", "프리징": "freeze the wave", "페체": "facecheck", "페이스체크": "facecheck",
    "스펠체크": "summoner spell check", "리쉬": "leash", "리시": "leash", "커버": "cover", "합류": "join the fight",
    "솔킬": "solo kill", "갱승": "beat the gank", "꼴픽": "troll pick", "배달": "feeding", "버스 태워줘": "carry me",
    "버스 태워": "carry me", "버스": "carry", "탑승": "getting carried", "억까": "unfair blame",
    "인성질": "bad manners", "정치질": "blaming teammates", "지박령": "someone who never leaves lane", "추노": "chasing too far",
    "원코": "one combo", "잘라먹기": "pick-off", "치감": "anti-heal items", "죽밀라": "push the wave even if you die",
    "대포멸시": "missed the cannon minion", "평타싸개": "useless ADC", "와드싸개": "useless support",
    "탑신병자": "psycho top laner", "숟가락": "taking credit", "빨대": "leech", "입롤": "all talk, no skill",
    "즐겜": "playing for fun", "즐겜러": "casual player", "다인큐": "premade group", "왕귀": "late-game scaling",
    "날먹": "free ride", "쇼부": "all-in fight", "브실골": "low elo", "천상계": "high elo", "미드 모여": "group mid",
    "미드모여": "group mid", "피딩": "feeding", "패작": "griefing", "잠수": "AFK", "리폿": "report", "신고": "report",
}
# these attach to the word before them ("정글러새끼가" = "jungler bastard")
KO_SUFFIX = {"새끼", "새끼야"}
# "쳐" in front of a verb only makes it rude ("핑을 쳐안보네" = "doesn't even look at pings")
_KO_CHYEO = re.compile(r"(?<![가-힣])쳐(?=[가-힣])")
_KO_RX = re.compile("(?<![가-힣a-zA-Z])(" + "|".join(sorted(map(re.escape, KO_SLANG), key=len, reverse=True))
                    + ")(?![ㄱ-ㅎ])")
_KO_SUFFIX_RX = re.compile("(?<=[가-힣])(" + "|".join(sorted(map(re.escape, KO_SUFFIX), key=len, reverse=True)) + ")")
_KO_LAUGH = re.compile(r"^[ㅋㅎ]{2,}[.!?~]*$")
_KO_CRY = re.compile(r"^[ㅠㅜ]{2,}[.!?~]*$")

# Messages typed as bare consonants ("ㅈㄱㅊㅇ") read badly: the model wants whole syllables, so it adds a vowel
# ("ㅈ" -> "즈"/"주") or reads a look-alike letter ("ㄱ" -> "7", "ㅇ" -> "o"). Undo that, then keep it only if it
# is (nearly) a known shorthand.
_JAMO = "ㄱㄲㄳㄴㄵㄶㄷㄸㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅃㅄㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ"
_CHO = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ"
_LOOKALIKE = {"7": "ㄱ", "L": "ㄴ", "C": "ㄷ", "c": "ㄷ", "E": "ㅌ", "2": "ㄹ", "己": "ㄹ", "口": "ㅁ", "ㅁ": "ㅁ",
              "H": "ㅂ", "^": "ㅅ", "人": "ㅅ", "A": "ㅅ", "O": "ㅇ", "o": "ㅇ", "0": "ㅇ", "°": "ㅇ", "α": "ㅇ",
              "ス": "ㅈ", "大": "ㅊ", "□": "ㅁ", "ロ": "ㅁ", "Ã": "ㅊ", "Â": "ㅊ", "Å": "ㅊ", "À": "ㅊ", "Á": "ㅊ", "×": "ㅊ", "x": "ㅊ", "X": "ㅊ", "ヨ": "ㅋ", "ㅡ": ""}
_SHORTHAND = sorted((k for k in KO_SLANG if all(c in _JAMO or c == "씨" for c in k)), key=len, reverse=True)


def _as_jamo(tok):
    """'주구츠' -> ('ㅈㄱㅊ', kinds), '°~' -> ('ㅇ', kinds); None if the token has a real syllable or letter in it.
    kinds: which of j (a jamo), l (a look-alike letter), s (a syllable with an invented vowel) were seen."""
    out, kinds = [], set()
    for ch in tok:
        if ch in _JAMO or ch == "씨":
            out.append(ch)
            kinds.add("j")
        elif ch in _LOOKALIKE:
            out.append(_LOOKALIKE[ch])
            kinds.add("l" if ch in "oOx0°2c" else "L")     # L: a letter that hardly appears alone in Latin text
        elif "가" <= ch <= "힣":
            n = ord(ch) - 0xAC00
            lead, vowel, tail = n // 588, (n // 28) % 21, n % 28
            if tail or vowel not in (18, 13, 19, 20):  # ㅡ, ㅜ, ㅢ, ㅣ: the vowel the model invents ("츠", "치")
                return None
            out.append(_CHO[lead])
            kinds.add("s")
        elif ch in "~!?.,":
            continue
        else:
            return None
    return "".join(out), kinds


def _lev1(a, b):
    """Edit distance <= 1."""
    if abs(len(a) - len(b)) > 1:
        return False
    if len(a) == len(b):
        return sum(x != y for x, y in zip(a, b)) <= 1
    if len(a) > len(b):
        a, b = b, a
    return any(a == b[:i] + b[i + 1:] for i in range(len(b)))


def _shorthand(run, min_len=1):
    """The known shorthand run is, or nearly is: one letter missing from a 3-letter one ("ㅌㅇ" = ㅌㅊㅇ), one
    letter off in a longer one ("ㅇㄷㅇ" = ㅇㄷㅊㅇ). None when it is none, or could be several."""
    if run in KO_SLANG and len(run) >= min_len:
        return run
    hits = {k for k in _SHORTHAND if len(k) >= max(3, min_len) and (
        (len(k) == 3 and len(run) == 2 and any(k[:n] + k[n + 1:] == run for n in range(3)))
        or (len(k) >= 4 and len(run) >= 3 and _lev1(k, run)))}
    return hits.pop() if len(hits) == 1 else None


def jamo_message(text):
    """A whole message that is misread shorthand ("EO", "o ㄷ 츠 o"), as the shorthand; else None. The language
    detector can't tell these are Korean."""
    words = text.split()
    fixed = _jamo_fix(words)
    keys = [w.rstrip("?!~.,") for w in fixed]
    return " ".join(fixed) if fixed != words and all(k in KO_SLANG for k in keys) else None


def _jamo_fix(words):
    """Rebuild bare-consonant shorthand the OCR misread; other words are left as they are."""
    out, i = [], 0
    while i < len(words):
        j, run, kinds = i, "", set()
        while j < len(words):
            g = _as_jamo(words[j])
            if g is None:
                break
            run += g[0]
            kinds |= g[1]
            j += 1
            if words[j - 1][-1] in "?!~.,":
                break                  # "ㅈㄱㅊㅇ? ㅇㅈ?": a question mark ends one shorthand
        tail = words[j - 1][len(words[j - 1].rstrip("?!~.,")):] if j > i else ""
        # real jamo, or misread ones of both kinds: "구구" (only syllables) stays as it is. Only look-alike
        # letters ("EO" = ㅌㅊㅇ): only for 3+ letter shorthand, so "OO" or "20" stay as they are.
        only_latin = kinds <= {"l", "L"}
        if j > i and run and kinds != {"s"} and kinds != {"l"}:
            hit = _shorthand(run, min_len=3 if only_latin else 1)
            if hit is not None:
                out.append(hit + tail)
                i = j
                continue
        out.append(words[i])
        i += 1
    return out


_HANGUL_RX = re.compile(r"[가-힣ㄱ-ㅎㅏ-ㅣ]")
_KO_PARTICLE = set("은는이가을를에의도로으와과랑한좀만")


def _ko_term(m):
    """The English for a slang match; a space before Korean that follows, unless it is a particle ("ping을")."""
    rest = m.string[m.end():m.end() + 1]
    sep = " " if rest and "가" <= rest <= "힣" and rest not in _KO_PARTICLE else ""
    return KO_SLANG[m.group(1)] + sep


def ko_normalise(text):
    """Korean chat -> (text with slang and game terms in English, an emote shown after the translation or "")."""
    words = text.split()
    laugh = any(_KO_LAUGH.match(w) for w in words)
    cry = any(_KO_CRY.match(w) for w in words)
    words = _jamo_fix([w for w in words if not (_KO_LAUGH.match(w) or _KO_CRY.match(w))])
    core = _KO_CHYEO.sub("", " ".join(words))
    core = re.sub(r"(?<=[가-힣])[-.·_*](?=[가-힣])", "", core)     # "씨-벌": broken up to get past the filter
    core = gamelex.entities(core, "ko")                 # 리신 -> Lee Sin, 존야 -> Zhonya's Hourglass
    core = _KO_SUFFIX_RX.sub(lambda m: " " + KO_SLANG[m.group(1)], core)
    core = _KO_RX.sub(_ko_term, core)
    core = gamelex.general(core, "ko")                  # "미드 ss" -> "미드 missing"
    return core, ("lol" if laugh else "T_T" if cry else "")


def prepare(text, src):
    """A message made ready for a translation service: (text, emote shown after the translation or "").
    Slang and callouts become what they mean, champion and item names the English game names."""
    if src == "es":
        return gamelex.general(normalise(text), "es"), ""
    if src == "ko":
        return ko_normalise(text)
    if src in ("zh", "zh-TW"):
        return gamelex.zh_normalise(text), ""
    if src == "pt":
        return gamelex.pt_normalise(text), ""
    if src == "ja":
        return gamelex.ja_normalise(text)
    if src == "ru":
        return gamelex.general(gamelex.entities(text, src), src), ""
    return gamelex.general(text, src), ""


def _smash(w):
    v = sum(c in "aeiouáéíóú" for c in w.lower())
    return len(w) >= 6 and v / len(w) < 0.25


def _looks_broken(src, out):
    if not out or not re.search(r"\w", out) or "♪" in out or "⁇" in out:
        return True
    words = re.findall(r"\w+", out.lower())
    if len(words) >= 3 and max(words.count(w) for w in words) >= 3 and len(set(words)) <= len(words) / 2:
        return True                                  # "gang gang gang gang": the model is stuck
    return len(out) < 0.4 * len(src) and len(src) > 12


SAME = object()   # a service found the message already in the target language


def _same(a, b):
    """The same text, ignoring case, spaces and punctuation."""
    return re.sub(r"\W", "", a.lower()) == re.sub(r"\W", "", b.lower())


class Translator:
    """backends: list tried in order, e.g. ["deepl", "azure", "argos"] (a plain string also works).
    Argos (offline) is always the last resort."""

    def __init__(self, backend="argos", deepl_key="", google_key="", azure_key="", azure_region="", target="en"):
        self.backends = [backend] if isinstance(backend, str) else list(backend)
        self.target = target          # languages.TARGETS code
        self.deepl_key = deepl_key
        self.google_key = google_key
        self.azure_key = azure_key
        self.azure_region = azure_region
        self._argos = None
        self.cache = {}
        self._off_until = {}        # backend -> monotonic time until which it is skipped
        self.last_error = None
        self._conns = {}                       # host -> kept-open HTTPS connection
        self._conn_lock = threading.Lock()
        self.used = None
        self.lang = self.detected = None   # the last message's language (ours, then the service's)

    @property
    def backend(self):
        return self.backends[0]

    @classmethod
    def from_config(cls, cfg):
        t = cfg["translation"]
        return cls(t["backend"], t["deepl_api_key"], t["google_api_key"], t.get("azure_key", ""),
                   t.get("azure_region", ""), cfg.get("languages", {}).get("target", "en"))

    @staticmethod
    def argos_available():
        """Offline translator ready: libraries present and at least one language pack downloaded."""
        from . import offline
        return offline.installed()

    def _offline(self, text, src, to):
        """Offline models (app/offline.py), straight from the chat language into `to`: a language pack for that
        exact pair, else the all-language model. None if there is no way or the result looks wrong."""
        out = self._offline_one(text, src, to)
        if out is None and src in ("es", "pt"):
            # short Portuguese chat often passes for Spanish (and back): try the other language
            out = self._offline_one(text, "pt" if src == "es" else "es", to)
        return out

    @staticmethod
    def _offline_one(text, src, to):
        from . import offline
        how = offline.route(src, to)
        if how is None:
            return None
        laugh = ""
        if src == "es" and how != offline.M2M:
            # Spanish packs: slang expansion, laughs kept as they are, champion names repaired
            words = normalise(text).split()
            tail = [w for w in words if _smash(w) or LAUGH.match(re.sub(r"\W", "", w) or "-")]
            core = " ".join(w for w in words if w not in tail)
            laugh = " ".join(tail)
        elif src == "es":
            core = gamelex.general(normalise(text), "es")
        elif src in ("ko", "zh", "ja"):
            core, laugh = prepare(text, src)
            if not gamelex.has_cjk(core):
                # nothing Korean left ("서렌 치자" -> "let's surrender"): it is English now
                if base(to) == "en":
                    return (core + " " + laugh).strip() if core.strip() else None
                src = "en"
                how = offline.route("en", to)
                if how is None:
                    return None
        else:
            core, laugh = prepare(text, src)
        if not core.strip():
            return None
        out = offline.translate_with(how, core, src, to)
        # Korean, Japanese and Chinese are much shorter than other languages: no length check into them
        short = base(to) in ("ko", "ja", "zh")
        if _looks_broken("" if short else core, out) or _same(core, out):
            return None                              # better to show the original than a hallucination
        if src == "es" and base(to) == "en":
            out = postfix(core, out)
        return (out.rstrip() + " " + laugh).strip() if laugh else out

    DEEPL_CONTEXT = ("In-game chat from League of Legends between players from Latin America. Short, informal "
                     "messages with gaming slang, insults and abbreviations (jg = jungler, sup = support, "
                     "ff = surrender, q = que, xq = porque, alv = a la verga, wey = dude). Names of League of "
                     "Legends champions are proper nouns.")

    def _deepl_request(self, path, body=None):
        host = "api-free.deepl.com" if self.deepl_key.endswith(":fx") else "api.deepl.com"
        return self._https(host, f"/v2/{path}", body,
                           {"Authorization": f"DeepL-Auth-Key {self.deepl_key}", "Content-Type": "application/json"})

    def _https(self, host, path, body=None, headers=None, timeout=4):
        """JSON request over a kept-open HTTPS connection: saves the TLS handshake on every message
        (DeepL ~0.55 s -> ~0.2 s). Errors raise urllib.error.HTTPError like urllib does."""
        import http.client
        headers = dict(headers or {}, **{"User-Agent": "LanguageDiff/1.0"})
        data = json.dumps(body).encode() if body is not None else None
        with self._conn_lock:
            for attempt in (0, 1):
                conn = self._conns.get(host)
                if conn is None:
                    conn = self._conns[host] = http.client.HTTPSConnection(host, timeout=timeout)
                try:
                    conn.request("POST" if data is not None else "GET", path, data, headers)
                    r = conn.getresponse()
                    raw = r.read()
                    break
                except (http.client.HTTPException, OSError):
                    conn.close()
                    self._conns.pop(host, None)     # server closed the idle connection: reconnect once
                    if attempt:
                        raise
        if r.status >= 400:
            raise urllib.error.HTTPError(f"https://{host}{path}", r.status, r.reason, r.headers, None)
        return json.loads(raw)

    def _deepl(self, text, src, to):
        code = service_code(to, "deepl")
        if code is None:
            return None
        marked = _keep_names(text, lambda n: self.DEEPL_KEEP[0] + n + self.DEEPL_KEEP[1])
        body = {"text": [marked or text], "target_lang": code}
        if marked:
            body.update(tag_handling="xml", ignore_tags=["x"])
        if src:
            body["source_lang"] = base(src).upper()
        if src == "es":
            body["context"] = self.DEEPL_CONTEXT
        r = self._deepl_request("translate", body)["translations"][0]
        self.detected = base(r.get("detected_source_language", "")).lower() or None
        if not src and base(r.get("detected_source_language", "")) == base(to):
            return SAME
        return _unmark(r["text"], *self.DEEPL_KEEP) if marked else r["text"]

    def keep_warm(self):
        """Open (or keep open) the connection to the first online backend. Free: no characters are used."""
        try:
            for name in self.backends:
                if name == "deepl" and self.deepl_key and time.monotonic() >= self._off_until.get(name, 0):
                    self.deepl_usage()
                    return
                if name == "azure" and self.azure_key and time.monotonic() >= self._off_until.get(name, 0):
                    self._https("api.cognitive.microsofttranslator.com", "/languages?api-version=3.0&scope=dictionary")
                    return
        except Exception:
            pass   # a real problem shows up (and is logged) on the next translation

    def deepl_usage(self):
        """(characters used, limit) this billing period; raises on a bad key."""
        r = self._deepl_request("usage")
        return r["character_count"], r["character_limit"]

    def _google(self, text, src, to):
        code = service_code(to, "google")
        if code is None:
            return None
        q = {"q": text, "target": code, "format": "text", "key": self.google_key}
        if src:
            q["source"] = base(src)
        r = json.load(urllib.request.urlopen("https://translation.googleapis.com/language/translate/v2",
                                             urllib.parse.urlencode(q).encode(), timeout=5))
        r = r["data"]["translations"][0]
        self.detected = base(r.get("detectedSourceLanguage", "")) or None
        if not src and base(r.get("detectedSourceLanguage", "")) == base(to):
            return SAME
        return r["translatedText"]

    def _azure(self, text, src, to):
        """Azure AI Translator (F0 free tier: 2M characters/month)."""
        code = service_code(to, "azure")
        if code is None:
            return None
        # Azure's dynamic dictionary: the name stays and the sentence around it reads naturally (its
        # notranslate tag kept names too, but scrambled word order)
        marked = _keep_names(text, lambda n: f'<mstrans:dictionary translation="{n}">{n}</mstrans:dictionary>',
                             esc=False)
        path = f"/translate?api-version=3.0&to={code}&textType=plain" + (f"&from={base(src)}" if src else "")
        headers = {"Ocp-Apim-Subscription-Key": self.azure_key, "Content-Type": "application/json"}
        if self.azure_region:
            headers["Ocp-Apim-Subscription-Region"] = self.azure_region
        r = self._https("api.cognitive.microsofttranslator.com", path, [{"Text": marked or text}], headers)[0]
        self.detected = base(r.get("detectedLanguage", {}).get("language", "")) or None
        if not src and base(r.get("detectedLanguage", {}).get("language", "")) == base(to):
            return SAME
        return r["translations"][0]["text"]

    DEEPL_KEEP = ("<x>", "</x>")

    def _online(self, name, text, src, to):
        """Translate with one online backend; None if it is not configured or left the text untranslated,
        SAME if the service found the text is already in the target language."""
        if name == "deepl" and self.deepl_key:
            fn = self._deepl
        elif name == "azure" and self.azure_key:
            fn = self._azure
        elif name == "google" and self.google_key:
            fn = self._google
        else:
            return None
        # slang expansion helps the online services too ("q paso jg" -> "what's up, jungler"); measured on DeepL
        prepared, laugh = prepare(text, src)
        if not prepared.strip():
            return None
        if src in ("ko", "zh", "ja") and not gamelex.has_cjk(prepared):
            # all shorthand ("ㅈㄱㅊㅇ" -> "jungle diff", "没闪" -> "no Flash"): already English
            if base(to) == "en":
                return (prepared + " " + laugh).strip()
            src = "en"
        out = fn(prepared, src, to)
        if out is None or out is SAME:
            return out
        if re.sub(r"\W", "", out.lower()) == re.sub(r"\W", "", prepared.lower()):
            return None  # left untranslated (short messages like "porque", "va Yone"): try the next backend
        return (out.rstrip() + " " + laugh).strip() if laugh else out

    def _chain(self, text, src, to, guess=None, offline=True):
        """Try the online backends in order, then the offline language packs.
        guess: the detected language when not sure enough to tell the online services (the offline packs
        need one). Returns the translation, SAME, or None."""
        for name in self.backends:
            if name == "argos" or time.monotonic() < self._off_until.get(name, 0):
                continue
            try:
                out = self._online(name, text, src, to)
            except urllib.error.HTTPError as e:
                # bad key / quota used up (DeepL 403/456, Azure 401/403/429-quota): off for the session;
                # other errors: retry in 60 s
                self.last_error = f"{name} HTTP {e.code}"
                self._off_until[name] = float("inf") if e.code in (401, 403, 456) else time.monotonic() + 60
                continue
            except Exception as e:  # offline, timeout, DNS ...
                self.last_error = f"{name}: {e}"
                self._off_until[name] = time.monotonic() + 60
                continue
            if out is not None:
                self.used = name
                return out
        if "argos" in self.backends and offline:
            try:
                out = self._offline(text, src or guess, to)
            except Exception as e:
                self.last_error = f"offline: {e}"
                out = None
            if out is not None:
                self.used = "argos"
                return out
        return None

    def word(self, text, src):
        """One word from a known language (the phrase recap's cards), or None."""
        key = (text, src, self.target, "word")
        if key not in self.cache:
            out = self._chain(text, src, self.target, offline=True)
            self.cache[key] = None if out is None or out is SAME else out
        return self.cache[key]

    def translate(self, text):
        """returns (shown_text, was_translated)"""
        self.used = None
        self.detected = None
        self.lang = None                                 # the message's language, for the phrase recap
        meaning = gamelex.whole(text)                     # before the length check: "乙" is one character
        if meaning and base(self.target) == "en":
            self.lang = ("ja" if re.search("[乙おつオツｵﾂ]", text) else
                         "zh" if gamelex.has_cjk(text) or text.strip().isdigit() else None)
            return meaning, True                         # "666" -> "well played"
        if sum(c.isalnum() for c in text) < 2:
            return text, False                           # "d", "?", "k": nothing to translate
        if jamo_message(text):
            lang, sure = "ko", True
        else:
            lang, sure = detect(text)
        self.lang = lang if sure or lang in ("ko", "zh", "zh-TW", "ja") else None
        self.detected = None
        if base(lang) == base(self.target):
            return text, False
        key = (text, self.target)
        if key in self.cache:
            return self.cache[key], True
        if lang == "es" and base(self.target) != "en":
            # online: the slang handling is tuned Spanish -> English, so go through English;
            # offline: straight into the target (a Spanish -> Portuguese pack, or the all-language model)
            out = None
            en = self._chain(text, "es", "en", offline=False)
            if en is not None and en is not SAME:
                used = self.used
                out = self._chain(en, "en", self.target, offline=False)
                self.used = f"{used}+{self.used}" if self.used else used
            if (out is None or out is SAME) and "argos" in self.backends:
                try:
                    off = self._offline(text, "es", self.target)
                except Exception as e:
                    self.last_error, off = f"offline: {e}", None
                if off is not None:
                    out, self.used = off, "argos"
        else:
            out = self._chain(text, lang if sure else None, self.target, guess=lang)
        if not self.lang and self.detected and sure is False:
            self.lang = self.detected                    # the service said which language it was
        if out is None or out is SAME:
            return text, False
        self.cache[key] = out
        return out, True
