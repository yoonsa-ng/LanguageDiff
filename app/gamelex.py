"""Game words a translation service gets wrong, put in as the English game term before translating.

- Champion and item names in the chat's language ("리 신", "盲僧", "ゾーニャの砂時計"): the game's own localized names
  (data/lexicon.json, from Riot Data Dragon) and the nicknames players use (below). A service would otherwise
  translate them as words: 盲僧 -> "Blind Monk", 존야 -> "Zone".
- Callouts and shorthand: Chinese (666, 寄, 没闪) and the English ones used in every region (ss, oom, mb), so the
  translation says what the player means rather than the literal words. Korean shorthand is in translate.KO_SLANG.

The services keep English words in a message as they are, so "리신 갱 옴" goes out as "Lee Sin 갱 옴"."""
import json
import re
from pathlib import Path

_LEX = json.loads((Path(__file__).resolve().parent / "data" / "lexicon.json").read_text(encoding="utf-8"))

# nicknames, by chat language (the official names come from lexicon.json)
NICK = {
    "ko": {
        # champions
        "리신": "Lee Sin", "미포": "Miss Fortune", "트페": "Twisted Fate", "블츠": "Blitzcrank", "블리츠": "Blitzcrank",
        "이렐": "Irelia", "케틀": "Caitlyn", "야스": "Yasuo", "문도": "Dr. Mundo", "말파": "Malphite",
        "쓰레쉬": "Thresh", "쓰랙": "Thresh", "노틸": "Nautilus", "카직": "Kha'Zix", "판테": "Pantheon",
        "아펠": "Aphelios", "세주": "Sejuani", "르블": "LeBlanc", "신짜오": "Xin Zhao", "짜오": "Xin Zhao",
        "자르반": "Jarvan IV", "잘반": "Jarvan IV", "이즈": "Ezreal", "트린": "Tryndamere", "카타": "Katarina",
        "갈리": "Galio", "그브": "Graves", "탐켄치": "Tahm Kench", "헤카": "Hecarim", "빅토": "Viktor",
        "볼베": "Volibear", "피들": "Fiddlesticks", "모데": "Mordekaiser", "블라디": "Vladimir",
        "드븐": "Draven", "칼리": "Kalista", "아트": "Aatrox", "쉔": "Shen", "마이": "Master Yi", "누누": "Nunu & Willump",
        "렉사이": "Rek'Sai", "벨베스": "Bel'Veth", "케넨": "Kennen", "트런": "Trundle", "제이스": "Jayce",
        "오리": "Orianna", "오리아나": "Orianna", "카시": "Cassiopeia", "애니비": "Anivia", "말자": "Malzahar",
        "마오": "Maokai", "자크": "Zac", "니달": "Nidalee", "세라": "Seraphine", "레나타": "Renata Glasc",
        # items
        "존야": "Zhonya's Hourglass", "수호천사": "Guardian Angel", "무대": "Infinity Edge",
        "라바돈": "Rabadon's Deathcap", "몰왕": "Blade of the Ruined King", "쇼진": "Spear of Shojin",
        "구인수": "Guinsoo's Rageblade", "내셔": "Nashor's Tooth", "루덴": "Luden's Companion", "리치베인": "Lich Bane",
        "가고일": "Gargoyle Stoneplate", "스태틱": "Statikk Shiv", "헤르메스": "Mercurial Scimitar", "밴시": "Banshee's Veil",
        "가엔": "Galeforce", "선혈": "Bloodthirster", "피바라기": "Bloodthirster", "얼심": "Frozen Heart",
        "가시갑옷": "Thornmail", "란두인": "Randuin's Omen", "드락사르": "Duskblade",
    },
    "zh": {
        # champions
        "瞎子": "Lee Sin", "剑圣": "Master Yi", "蛮王": "Tryndamere", "寒冰": "Ashe", "卡牌": "Twisted Fate",
        "发条": "Orianna", "男枪": "Graves", "女枪": "Miss Fortune", "石头人": "Malphite", "机器人": "Blitzcrank",
        "日女": "Leona", "皇子": "Jarvan IV", "狗头": "Nasus", "鳄鱼": "Renekton", "酒桶": "Gragas", "螳螂": "Kha'Zix",
        "猴子": "Wukong", "光辉": "Lux", "小鱼人": "Fizz", "妖姬": "LeBlanc", "刀妹": "Irelia", "快乐风男": "Yasuo",
        "牛头": "Alistar", "德玛": "Garen", "小炮": "Tristana", "大嘴": "Kog'Maw", "狐狸": "Ahri", "奶妈": "Soraka",
        "风女": "Janna", "琴女": "Sona", "豹女": "Nidalee", "蜘蛛": "Elise", "猪妹": "Sejuani", "武器": "Jax",
        "青钢影": "Camille", "剑魔": "Aatrox", "男刀": "Talon", "狼人": "Warwick", "皎月": "Diana", "卡特": "Katarina",
        "轮子妈": "Sivir", "蛇女": "Cassiopeia", "火男": "Brand", "冰鸟": "Anivia", "死歌": "Karthus", "沙皇": "Azir",
        "盲仔": "Lee Sin", "劫": "Zed", "人马": "Hecarim", "天使": "Kayle", "老鼠": "Twitch", "EZ": "Ezreal",
        "璐璐": "Lulu", "布隆": "Braum", "锤石": "Thresh", "婕拉": "Zyra", "维克托": "Viktor", "阿卡丽": "Akali",
        # items
        "中亚": "Zhonya's Hourglass", "中娅": "Zhonya's Hourglass", "金身": "Zhonya's Hourglass",
        "水银": "Mercurial Scimitar", "复活甲": "Guardian Angel", "无尽": "Infinity Edge", "帽子": "Rabadon's Deathcap",
        "破败": "Blade of the Ruined King", "羊刀": "Guinsoo's Rageblade", "电刀": "Statikk Shiv", "巫妖": "Lich Bane",
        "饮血": "Bloodthirster", "冰心": "Frozen Heart", "反甲": "Thornmail", "兰顿": "Randuin's Omen",
        "女妖": "Banshee's Veil", "大天使": "Seraph's Embrace",
    },
}
NICK["zh-TW"] = NICK["zh"]

# Chinese callouts -> what they mean in a game (longest first when matched)
ZH_SLANG = {
    "寄了": "it's over (gg)", "寄": "it's over (gg)", "没闪现": "no Flash", "没闪": "no Flash", "没大": "no ult",
    "推塔": "push the tower", "推": "push", "送人头": "feeding", "别送": "stop feeding", "带飞": "carry",
    "挂机": "AFK", "开团": "engage", "集合": "group up", "稳住": "stay calm, hold", "来抓": "come gank",
    "抓": "gank", "反野": "invade the enemy jungle", "控龙": "take dragon", "大龙": "Baron", "小龙": "dragon",
    "先锋": "Rift Herald", "演员": "troll (losing on purpose)", "下饭": "throwing", "卖了": "sold us out",
    "坑": "troll", "菜": "trash", "闪现": "Flash", "大招": "ult", "惩戒": "Smite", "点燃": "Ignite", "传送": "Teleport",
    "秒退": "dodge (leave champ select)", "绝活": "one-trick", "本命": "main champion", "补位": "fill",
    "换位": "swap roles", "换线": "swap lanes",
    "净化": "Cleanse", "虚弱": "Exhaust", "治疗": "Heal", "屏障": "Barrier",
}
# one-character callouts: only on their own, they are parts of ordinary words otherwise (推荐 "recommend")
_ZH_ALONE = {k for k in ZH_SLANG if len(k) == 1}
# shorthand used in every region's chat (English letters)
# English shorthand used in every region's chat; the terms checked against the League of Legends Wiki's
# Terminology page (wiki.leagueoflegends.com/en-us/Terminology), the meanings written here
GENERAL = {"ss": "missing", "mia": "missing", "oom": "out of mana", "mb": "my bad", "ff": "surrender",
           "ff15": "surrender at 15", "ff20": "surrender at 20", "gj": "good job", "wp": "well played",
           "nt": "nice try", "otp": "one-trick", "1trick": "one-trick", "dodge": "dodge", "gg": "gg", "g": "gg", "tp": "Teleport", "ulti": "ult",
           "ks": "kill steal", "brb": "be right back", "omw": "on my way", "otw": "on the way", "glhf": "good luck, have fun",
           "gl": "good luck", "hf": "have fun", "np": "no problem", "rdy": "ready", "cd": "cooldown", "cds": "cooldowns",
           "int": "feed on purpose", "inting": "feeding on purpose", "inter": "player feeding on purpose",
           "kys": "kill yourself", "fb": "first blood", "drag": "dragon", "drake": "dragon", "inhib": "inhibitor",
           "inhibs": "inhibitors", "lvl": "level", "bd": "backdoor", "bm": "bad manners", "aa": "auto attack",
           "op": "overpowered", "ez": "easy", "izi": "easy", "jgl": "jungler", "exh": "Exhaust", "ign": "Ignite",
           "qss": "Quicksilver Sash", "botrk": "Blade of the Ruined King", "bork": "Blade of the Ruined King",
           "zhonya": "Zhonya's Hourglass", "zhonyas": "Zhonya's Hourglass", "1v9": "carry the whole team",
           "solo bolo": "one-on-one fight", "hardstuck": "stuck at this rank", "smurf": "smurf"}
# champions' short names in every region's chat (the wiki's list, without the ones that are also everyday words
# in Spanish or Portuguese: "mal", "dar", "sera", "mundo", "leo", "lee", "mao" ...)
CHAMP_SHORT = {"aniv": "Anivia", "blitz": "Blitzcrank", "cait": "Caitlyn", "cass": "Cassiopeia", "cassio": "Cassiopeia",
               "cho": "Cho'Gath", "eve": "Evelynn", "fid": "Fiddlesticks", "fiddle": "Fiddlesticks", "grag": "Gragas",
               "hec": "Hecarim", "heca": "Hecarim", "heim": "Heimerdinger", "heimer": "Heimerdinger", "irel": "Irelia",
               "j4": "Jarvan IV", "jarv": "Jarvan IV", "karth": "Karthus", "kass": "Kassadin", "kat": "Katarina",
               "kha": "Kha'Zix", "kog": "Kog'Maw", "liss": "Lissandra", "malph": "Malphite", "malp": "Malphite",
               "malz": "Malzahar", "mf": "Miss Fortune", "mord": "Mordekaiser", "morde": "Mordekaiser",
               "morg": "Morgana", "naut": "Nautilus", "nauti": "Nautilus", "noc": "Nocturne", "noct": "Nocturne",
               "nid": "Nidalee", "nida": "Nidalee", "ori": "Orianna", "pant": "Pantheon", "panth": "Pantheon",
               "raka": "Soraka", "renek": "Renekton", "rengo": "Rengar", "sej": "Sejuani", "seju": "Sejuani",
               "shyv": "Shyvana", "siv": "Sivir", "skar": "Skarner", "tris": "Tristana", "trist": "Tristana",
               "tryn": "Tryndamere", "trynd": "Tryndamere", "trynda": "Tryndamere", "veig": "Veigar", "vik": "Viktor",
               "vlad": "Vladimir", "voli": "Volibear", "wu": "Wukong", "wuk": "Wukong", "monkeyking": "Wukong",
               "ww": "Warwick", "xin": "Xin Zhao", "xz": "Xin Zhao", "xer": "Xerath", "yas": "Yasuo", "yasou": "Yasuo",
               "yi": "Master Yi", "yor": "Yorick", "zil": "Zilean", "mumu": "Amumu", "teeto": "Teemo",
               "lb": "LeBlanc", "gp": "Gangplank", "asol": "Aurelion Sol", "tk": "Tahm Kench", "kaisa": "Kai'Sa",
               "velkoz": "Vel'Koz", "reksai": "Rek'Sai", "khazix": "Kha'Zix", "kogmaw": "Kog'Maw"}
GENERAL.update(CHAMP_SHORT)
# Brazilian chat shorthand -> Portuguese (the services read "você", not "vc")
PT_SLANG = {"vc": "você", "vcs": "vocês", "q": "que", "tbm": "também", "tb": "também", "mt": "muito", "mto": "muito",
            "pq": "porque", "pfv": "por favor", "pfvr": "por favor", "vlw": "valeu", "tmj": "tamo junto",
            "blz": "beleza", "msm": "mesmo", "cmg": "comigo", "ctz": "certeza", "dnv": "de novo", "td": "tudo",
            "hj": "hoje", "agr": "agora", "ngm": "ninguém", "sla": "sei lá", "pdc": "pode crer", "fdp": "filho da puta",
            "pqp": "puta que pariu", "krl": "caralho", "slk": "você é louco", "mlk": "moleque", "nd": "nada",
            "gankar": "gank", "gankou": "ganked", "farmar": "farm", "feedar": "feed", "feedando": "feeding",
            "intar": "feed on purpose", "intando": "feeding on purpose", "pushar": "push", "carregar": "carry",
            "tiltado": "tilted", "nerfar": "nerf", "bufar": "buff", "trollar": "troll", "trollando": "trolling",
            "dropar": "drop", "jungle": "jungle", "jg": "jungler", "sup": "support", "adc": "ADC", "ult": "ultimate"}
# the meaning of a whole message in any language
WHOLE = [(re.compile(r"^6{3,}[!.~]*$"), "well played"), (re.compile(r"^g$", re.I), "gg"),
         (re.compile(r"^(?:乙|おつ|ｵﾂ|オツ)[。!！wｗ]*$"), "good game")]    # Japanese "乙" alone reads as Chinese

_HAN = re.compile(r"[一-鿿]")
_CJK_OR_KO = re.compile(r"[一-鿿぀-ヿ가-힣ㄱ-ㅎ]")
_KO_PARTICLE = set("은는이가을를에의도로으와과랑한좀만")
# Korean champion names that are ordinary words in chat (바이 "bye", 에코 "echo", 애니 "anime", 세트 "set")
_KO_SKIP = {"바이", "에코", "애니", "세트", "오른", "자야", "나르"}   # 나르는 "carrying"


def _names(lang):
    if lang not in _LEX:
        return {}
    d = dict(_LEX[lang]["item"])
    d.update(_LEX[lang]["champion"])
    if lang == "ko":
        # written without the space too ("리신", "미스포츈")
        d.update({k.replace(" ", ""): v for k, v in list(d.items()) if " " in k})
        for k in _KO_SKIP:
            d.pop(k, None)
    if lang == "ja":
        d.update({k.replace("・", ""): v for k, v in list(d.items()) if "・" in k})
    d.update(NICK.get(lang, {}))
    return d


def _alt(keys):
    return "|".join(sorted(map(re.escape, keys), key=len, reverse=True))


_RX = {}


def _rx(lang):
    if lang not in _RX:
        names = _names(lang)
        if not names:
            _RX[lang] = None
        elif lang == "ko":
            # whole words: nothing Korean before; after it the end, a non-Korean character or a particle
            _RX[lang] = (re.compile(r"(?<![가-힣])(" + _alt(names) + r")(?![가-힣])|(?<![가-힣])(" + _alt(names)
                                    + r")(?=[" + "".join(_KO_PARTICLE) + "])"), names)
        elif lang == "ru":
            _RX[lang] = (re.compile(r"(?<![\w])(" + _alt(names) + r")(?![\w])", re.I), names)
        else:
            # Chinese and Japanese are written without spaces: names are matched anywhere
            _RX[lang] = (re.compile("(" + _alt(names) + ")"), names)
    return _RX[lang]


def _spaced(m, term):
    """The English term, set apart from the text around it by spaces where that is written in a script without
    spaces (盲僧来了 -> "Lee Sin 来了"), except before a Korean particle."""
    s, a, b = m.string, m.start(), m.end()
    before = " " if a and not s[a - 1].isspace() else ""
    after = " " if b < len(s) and not s[b].isspace() and s[b] not in _KO_PARTICLE and s[b] not in ".,!?" else ""
    return before + term + after


def entities(text, lang):
    """Champion and item names in the chat's language -> the English game names."""
    r = _rx("zh" if lang in ("zh", "zh-CN") else lang)
    if r is None:
        return text
    rx, names = r
    if lang == "ru":
        low = {k.lower(): v for k, v in names.items()}
        return rx.sub(lambda m: low.get(m.group(0).lower(), m.group(0)), text)
    return rx.sub(lambda m: _spaced(m, names[m.group(1) or m.group(2)] if lang == "ko" else names[m.group(1)]), text)


_ZH_RX = re.compile("(" + _alt(k for k in ZH_SLANG if k not in _ZH_ALONE) + ")")
_ZH_ALONE_RX = re.compile(r"(?<![一-鿿])(" + _alt(_ZH_ALONE) + r")(?![一-鿿])")
_GEN_RX = re.compile(r"(?<![A-Za-z0-9])(" + _alt(GENERAL) + r")(?![A-Za-z0-9])", re.I)


def zh_normalise(text):
    """Chinese chat -> text with callouts, champion and item names in English."""
    t = re.sub(r"(?<![0-9])6{3,}(?![0-9])", " well played ", text)
    t = entities(t, "zh")
    t = _ZH_ALONE_RX.sub(lambda m: _spaced(m, ZH_SLANG[m.group(1)]), t)
    t = _ZH_RX.sub(lambda m: _spaced(m, ZH_SLANG[m.group(1)]), t)
    t = general(t, "zh")
    return re.sub(r"\s{2,}", " ", t).strip()


# Japanese chat: short forms, item and champion nicknames (checked against esports.net's Japanese LoL glossary,
# the meanings our own) and net slang. Animal and everyday-word nicknames (犬 Warwick, 猿 Wukong, 涙, 時計) are
# left out: in chat they are more often the plain word, or an insult.
JA_SLANG = {"ドラ": "dragon", "フラ": "Flash", "フラッシュなし": "no Flash", "フラなし": "no Flash", "イグ": "Ignite",
            "テレポ": "Teleport", "クレ": "Cleanse", "サレ": "surrender", "サレンダー": "surrender", "サポ": "support",
            "ジャグ": "jungler", "ジャングラー": "jungler", "インヒビ": "inhibitor", "インヒ": "inhibitor",
            "スカトル": "Scuttle Crab", "ヘラルド": "Rift Herald", "赤バフ": "red buff", "青バフ": "blue buff",
            "ピンク": "control ward", "ピンクワード": "control ward", "ミア": "missing", "ウルト": "ult",
            "ウルトなし": "no ult", "集合": "group up", "ガンク": "gank", "ロームして": "roam", "ファーム": "farm",
            "重症": "Grievous Wounds", "砂時計": "Zhonya's Hourglass", "王剣": "Blade of the Ruined King",
            "黒斧": "Black Cleaver", "血剣": "Bloodthirster", "重傷剣": "Executioner's Calling",
            "青鎌": "Essence Reaper", "サッシュ": "Quicksilver Sash", "足袋": "Plated Steelcaps",
            "ガンプラ": "Gangplank", "ジェイフォー": "Jarvan IV", "毒ハゲ": "Singed", "青ハゲ": "Ryze",
            "かかし": "Fiddlesticks", "フィドル": "Fiddlesticks", "Q太郎": "Aatrox",
            "乙": "good game", "おつ": "good game", "おつかれ": "good game", "お疲れ": "good game",
            "お疲れ様": "good game", "お疲れ様でした": "good game", "ドンマイ": "don't worry about it",
            "ないす": "nice", "ナイス": "nice", "すまん": "sorry", "ごめん": "sorry", "ksk": "damn"}
_JA_KANA = "ぁ-んァ-ヺー一-龯"
_KATA, _HIRA, _KANJI = "ァ-ヺー", "ぁ-ん", "一-龯"


def _ja_edge(term):
    """No spaces in Japanese: a term must not run into more of its own script ("ドラ" is not the start of "ドラゴン",
    "サポ" not of "サポート"). Katakana may come before it ("ミッドフラなし": mid, no Flash)."""
    cls = lambda c: _KATA if "ァ" <= c <= "ヺ" or c == "ー" else _HIRA if "ぁ" <= c <= "ん" else _KANJI if "一" <= c <= "龯" else None
    first, last = cls(term[0]), cls(term[-1])
    if first == _KANJI and len(term) > 1:
        return re.escape(term)        # "砂時計買って": a verb's kanji may follow; these names are not inside words
    before = f"(?<![{first}])" if first in (_HIRA, _KANJI) else ""
    after = f"(?![{last}])" if last else "(?![A-Za-z])"
    return before + re.escape(term) + after


_JA_RX = re.compile("(" + "|".join(_ja_edge(k) for k in sorted(JA_SLANG, key=len, reverse=True)) + ")")
_JA_LAUGH = re.compile(r"(?:(?<=[" + _JA_KANA + r"。！？!?\s])|^)(?:[wｗ]{1,}|草+|大草原)[。!！]*$")
_JA_CLAP = re.compile(r"(?<![0-9])8{3,}(?![0-9])")


def ja_normalise(text):
    """Japanese chat -> (text with game terms and names in English, an emote shown after the translation or "")."""
    t, emote = text.strip(), ""
    if _JA_LAUGH.search(t):
        t, emote = _JA_LAUGH.sub("", t).strip(), "lol"           # "www", "草": laughing, not "grass"
    t = _JA_CLAP.sub(" well played ", t)                          # 8888: clapping (パチパチ)
    t = entities(t, "ja")
    t = _JA_RX.sub(lambda m: _spaced(m, JA_SLANG[m.group(1)]), t)
    t = general(t, "ja")
    return re.sub(r"\s{2,}", " ", t).strip() or (text.strip() if not emote else ""), emote


_PT_RX = None


def pt_normalise(text):
    """Brazilian chat -> plain Portuguese with the game's English terms, then the shared shorthand."""
    global _PT_RX
    if _PT_RX is None:
        _PT_RX = re.compile(r"(?<![\wÀ-ÿ])(" + _alt(PT_SLANG) + r")(?![\wÀ-ÿ])", re.I)
    return general(_PT_RX.sub(lambda m: PT_SLANG[m.group(1).lower()], text), "pt")


_KEEP_RX = None


def _keep_rx():
    """The English champion and item names (and our expansions) that contain a shorthand word: "Xin Zhao",
    "Master Yi", "Zhonya's Hourglass". The shorthand is not expanded inside them ("Master Master Yi")."""
    global _KEEP_RX
    if _KEEP_RX is None:
        names = {v for lang in _LEX if isinstance(_LEX[lang], dict) for kind in ("champion", "item")
                 for v in _LEX[lang].get(kind, {}).values()}
        names |= set(GENERAL.values())
        keys = {k.lower() for k in GENERAL}
        names = [n for n in names if any(w.lower() in keys for w in re.findall(r"[A-Za-z0-9]+", n)) and
                 n.lower() not in keys]
        _KEEP_RX = re.compile(r"(?<![A-Za-z0-9])(" + _alt(names) + r")(?![A-Za-z0-9])", re.I) if names else None
    return _KEEP_RX


def general(text, src):
    """The English shorthand of every region's chat (ss, oom, mb, ff) -> words, in a message in another language
    (or in English going into another language). Spanish chat has its own "mb" (muy bien): left to its handling."""
    skip = {"mb"} if src == "es" else set()
    sub = lambda part: _GEN_RX.sub(lambda m: m.group(0) if m.group(1).lower() in skip
                                   else GENERAL.get(m.group(1).lower(), m.group(0)), part)
    keep = _keep_rx()
    if keep is None:
        return sub(text)
    parts = keep.split(text)                 # odd items: full names, left as they are
    return "".join(x if i % 2 else sub(x) for i, x in enumerate(parts))


def whole(text):
    """The meaning of a whole message that is a callout in any language ("666"), or None."""
    t = text.strip()
    for rx, meaning in WHOLE:
        if rx.match(t):
            return meaning
    return None


def has_cjk(text):
    return bool(_CJK_OR_KO.search(text))
