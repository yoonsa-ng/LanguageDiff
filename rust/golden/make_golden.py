"""Generate golden JSON fixtures and exported data tables from the Python reference (app/).

Run with the project virtualenv:
    ..\\..\\venv\\Scripts\\python.exe rust\\golden\\make_golden.py
(from repo root: ..\\.venv\\Scripts\\python.exe rust\\golden\\make_golden.py)

Never reads config.json, logs/, phrasebook.json, or testset/.
"""
import json
import struct
import sys
import tempfile
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
RUST = ROOT / "rust"
DATA_OUT = RUST / "data"
FIXTURES_OUT = RUST / "golden" / "fixtures"

sys.path.insert(0, str(ROOT))

from app import bugreport, classify, config, gamelex, langdetect, lobby, phrases, timers, tone, translate  # noqa: E402
from app.dedupe import LineTracker  # noqa: E402
from app.i18n import UI_LANGUAGES  # noqa: E402
from app.i18n_strings import STRINGS  # noqa: E402
from py3langid.langid import _load_identifier  # noqa: E402


def write_json(path: Path, obj):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(obj, indent=2, ensure_ascii=False), encoding="utf-8")


def export_i18n():
    write_json(DATA_OUT / "i18n.json", {"ui_languages": UI_LANGUAGES, "strings": STRINGS})
    print(f"wrote {DATA_OUT / 'i18n.json'}")


def export_langid():
    DATA_OUT.mkdir(parents=True, exist_ok=True)
    ident = _load_identifier(norm_probs=True, langs=langdetect.LATIN_LANGS)
    nb_classes = list(ident.nb_classes)
    assert len(nb_classes) == 13, f"expected 13 classes, got {len(nb_classes)}"
    nb_pc = np.asarray(ident.nb_pc, dtype=np.float32)
    nb_ptc = np.asarray(ident.nb_ptc, dtype=np.float32)
    tk_nextmove = np.asarray(ident.tk_nextmove, dtype=np.uint32)
    tk_row = np.asarray(ident.tk_row, dtype=np.uint32)
    tk_output = np.asarray(ident.tk_output, dtype=np.int32)

    n_classes = len(nb_classes)
    n_features = int(nb_ptc.shape[0])
    assert nb_ptc.shape == (n_features, n_classes)

    out_path = DATA_OUT / "langid_latin.bin"
    with open(out_path, "wb") as f:
        f.write(b"LDLI0001")
        f.write(struct.pack("<5I", n_classes, n_features, len(tk_nextmove), len(tk_row), len(tk_output)))
        for c in nb_classes:
            cb = c.encode("utf-8")
            f.write(struct.pack("<H", len(cb)))
            f.write(cb)
        f.write(nb_pc.tobytes())
        f.write(nb_ptc.tobytes())
        f.write(tk_nextmove.tobytes())
        f.write(tk_row.tobytes())
        f.write(tk_output.tobytes())

    print(f"wrote {out_path} ({out_path.stat().st_size} bytes, {n_classes} classes, {n_features} features)")


def build_prepare():
    is_spanish_inputs = [
        "hola equipo",
        "q paso jg",
        "porque no gankeas mid?",
        "queeee haces wey",
        "NO MAMES CARREA",
        "alv este yasuo",
        "tengo miedo de perder",
        "vamos por baron rapido",
        "ayuden en dragon porfa",
        "jajaja xd",
        "jajajajaja",
        "xd",
        "Senna",
        "Lee Sin",
        "gg wp",
        "why u flash bro",
        "help me push mid",
        "vc e muito ruim kkkk",
        "vlw tmj blz",
        "nao sei jogar isso",
        "carreando esta partida",
        "gankeo top al 3",
        "feedeando mucho bot",
        "tilteado por ese supp",
        "corriendo rapido",
        "camina hacia alla",
        "solo queda esperar",
        "no tengo mana",
        "esta muy dificil ganar",
        "mi equipo es malo",
        "mid diff report",
        "tp top ahora",
        "no tengo ulti",
        "a",
    ]
    normalise_inputs = [
        "q paso jg",
        "QUEEEE HACES WEY",
        "NO MAMES CARREA",
        "pta!",
        "ni yo",
        "yo tmb",
        "alv",
        "lee sin gankea mid xfa",
        "con la senna y kai'sa",
        "toy kiteando y wardear",
        "flasheo al 2 y backear",
        "pusheando bot con cait",
        "no tengo ulti ni flash",
        "gankeame top plis",
        "q hago con este supp",
        "tanqueando todo weon",
        "baiteando en dragon y heraldo",
        "dodgeo si me toca teemo",
        "xq no me ayudan",
        "mñn juego rank",
        "porfa wardea nashor",
        "carreame esta partida compa",
        "nose q paso",
        "webada de equipo",
        "aver si ganamos",
        "¡¿VAMOS A GANAR?!",
    ]
    postfix_inputs = [
        ("con Seraphine", "with Seraprine"),
        ("Yasuo es bueno", "Yasoo is good"),
        ("vamos a ganar", "we are going to gain"),
        ("ganamos la partida", "we gained the game"),
        ("ganando facil", "gaining easily"),
        ("ganen equipo", "gains team"),
        ("Lee Sin gankea", "Lee Sin ganks"),
        ("Caitlyn y Senna", "Caitlin and Sena"),
        ("no puedo ganar", "I can't gain"),
        ("Mordekaiser ulti", "Mordkaiser ult"),
        ("sin cambios", "no changes"),
    ]
    jamo_inputs = [
        "EO",
        "o ㄷ 츠 o",
        "ㅈㄱㅊㅇ? ㅇㅈ?",
        "구구",
        "OO",
        "20",
        "주구츠",
        "ㅈㄱㅊㅇ",
        "ㅌㅇ",
        "ㅇㄷㅇ",
        "7 7",
        "ㅅㅂ",
        "hello world",
        "7 L C",
        "ㅂㅅ!",
        "ㅁㅇ?",
    ]
    whole_inputs = ["666", "666!", "666.~", "g", "G", "乙", "おつ!!", "オツw", "hello", "66"]
    entities_inputs = [
        ("리신 갱 옴", "ko"),
        ("존야 사야됨", "ko"),
        ("미스포츈 잘하네", "ko"),
        ("바이 오면 빼자", "ko"),
        ("에코 궁 빠짐", "ko"),
        ("리 신이 미드 온다", "ko"),
        ("盲僧来了", "zh"),
        ("亚索中亚了", "zh-TW"),
        ("ゾーニャの砂時計買った", "ja"),
        ("Ли Син ганкает", "ru"),
        ("Ясуо без флеша", "ru"),
    ]
    general_inputs = [
        ("mid ss", "en"),
        ("mb jg", "es"),
        ("mb jg", "ko"),
        ("Master Yi oom", "en"),
        ("Xin Zhao omw", "en"),
        ("Zhonya's Hourglass rdy", "en"),
        ("j4 ff15", "en"),
        ("botrk on cait", "en"),
        ("solo bolo top", "en"),
        ("hardstuck jgl", "en"),
    ]
    prepare_inputs = [
        ("q paso jg", "es"),
        ("mb equipo, vamos baron", "es"),
        ("lee sin gankea mid", "es"),
        ("서렌 치자 ㅋㅋㅋ", "ko"),
        ("ㅈㄱㅊㅇ ㄹㅇ ㅠㅠ", "ko"),
        ("정글러새끼가 핑을 쳐안보네", "ko"),
        ("씨-벌 눈깔에 좆 박았나", "ko"),
        ("리신 존야 삼", "ko"),
        ("미드 ss ㅂㅂ", "ko"),
        ("노플 노궁 ㄱㄷ", "ko"),
        ("바이 왔어 ㅌㅌ", "ko"),
        ("개쩌네 나이스", "ko"),
        ("盲僧没闪现 666", "zh"),
        ("推荐打野来抓", "zh"),
        ("推塔 别送", "zh"),
        ("寄了 挂机", "zh"),
        ("大龙开团 集合", "zh-TW"),
        ("瞎子没大 控龙", "zh"),
        ("vc e mto ruim vlw tmj", "pt"),
        ("nao da pra carregar krl", "pt"),
        ("gankou top blz", "pt"),
        ("j4 ss ff15", "pt"),
        ("ドラゴン行こう www", "ja"),
        ("ミッドフラなし 草", "ja"),
        ("砂時計買って 8888", "ja"),
        ("サポートがガンク来た", "ja"),
        ("サポありがとう おつ", "ja"),
        ("Ли Син без флеша gg", "ru"),
        ("идём на дракона ff15", "ru"),
        ("oom brb cait", "en"),
        ("merci beaucoup j4", "fr"),
        ("   ", "en"),
        ("ㅋㅋㅋ", "ko"),
        ("www", "ja"),
    ]

    data = {
        "is_spanish": [{"input": s, "out": translate.is_spanish(s)} for s in is_spanish_inputs],
        "normalise": [{"input": s, "out": translate.normalise(s)} for s in normalise_inputs],
        "postfix": [{"src": s, "out_in": o, "out": translate.postfix(s, o)} for s, o in postfix_inputs],
        "jamo_message": [{"input": s, "out": translate.jamo_message(s)} for s in jamo_inputs],
        "gamelex_whole": [{"input": s, "out": gamelex.whole(s)} for s in whole_inputs],
        "gamelex_entities": [{"text": t, "lang": l, "out": gamelex.entities(t, l)} for t, l in entities_inputs],
        "gamelex_general": [{"text": t, "src": s, "out": gamelex.general(t, s)} for t, s in general_inputs],
        "prepare": [
            {"text": t, "src": s, "out": list(translate.prepare(t, s))}
            for t, s in prepare_inputs
        ],
    }
    write_json(FIXTURES_OUT / "prepare.json", data)


def build_langdetect():
    inputs = [
        "정글 차이 ㅋㅋ",
        "왜 이렇게 못해",
        "ジャングル何してるの",
        "ドラゴン行こう",
        "ナイス",
        "打野在干嘛",
        "下路来人",
        "你们太菜了",
        "почему ты не помогаешь",
        "идём на дракона",
        "gg ахахаха",
        "hello world привет",
        "hello world 안녕",
        "hello world 你好",
        "vc e muito ruim",
        "vlw tmj blz",
        "kkkkk nao sei",
        "obrigado mano",
        "que haces amigo",
        "vamos por baron rapido",
        "no tengo flash",
        "merci beaucoup les gars",
        "je vais au top maintenant",
        "warum machst du das immer",
        "ich gehe jetzt nach hause",
        "perche non aiuti mai nessuno",
        "dlaczego nie pomagasz nam",
        "neden yardim etmiyorsun",
        "tai sao ban khong giup",
        "gg",
        "lol",
        "ff 15",
        "why u flash",
        "jg diff",
        "push mid now",
        "help me",
        "hola",
        "obg",
        "k",
        "kkkk",
        "abc 123",
        "Ли Син gg wp bro",
        "Lee Sin 안녕하세요 친구들",
        "666",
        "Senna bot",
    ]
    out = []
    for s in inputs:
        code, sure = langdetect.detect(s)
        out.append({"input": s, "code": code, "sure": bool(sure), "base": langdetect.base(code)})
    write_json(FIXTURES_OUT / "langdetect.json", out)


def build_classify():
    split_ts_inputs = [
        "12:34 [Team] A (Ahri): hola",
        "00:5l [All] B (Zed): gg",
        "00:5 l [Team] C (Lux): mid",
        "1l:04 D (Garen) signals",
        "O2:15 E (Jinx) used Flash",
        "[05:09] F (Thresh): hi",
        "12:65 invalid sec",
        "6:48 PM meeting",
        "10:22 P.M. late",
        "no timestamp here",
        "00:00 Type /help for a list of commands",
        "59:59 end",
        "12:3B test",
        "12:3S test",
        "12:3Z test",
        "12:3O test",
    ]
    canon_inputs = [
        "12:34 [Team] Player1 (Jarvan IM): hola",
        "00:5l [All] (hordehampi321 (Akali) Report mid?",
        "01:22 [Team] Foo (Tahm) Kench): bar",
        "02:10 [All] Bar (Lее Sin)： привет！",
        "03:15 [Team] Baz (Jarvan IV) IM: hi",
        "04:00 Pinger (Garen): is on a killing spree!",
        "05:30 Pinger (Lux): Morgana usea l Flash",
        "06:11 [Teami] Alamas58 (Ahri): vamos !",
        "07:05 [All] Test (linx): hi ?",
        "08:19 Pinger (Janna) is on the way",
        "09:00 Pinger (Nami): thar enemies missing",
        "10:12 Pinger (Zed) signals to be careful",
        "11:00 [Team] X (KaiSa: no flash",
        "12:00 [Team] Y (Braum) ; ok",
        "13:45 [Team] Z (Vayne)a report",
        "14:00 Pinger (Sona) Fiash",
        "15:00 Pinger (Lux) shu[r] down",
        "15:10 Pinger (Lux) shut down",
        "16:00 AII] Mazgs (Ahri): gg",
        "17:00 DAITj Samuray (Yasuo): ff",
        "18:00 [Team] K (Lee Sin) （Test）",
        "19:00 【Team「 X (Lux): ok",
        "20:00 Pinger (Garen) u53d F1ash",
        "21:00 Pinger (Garen) targoted an enemy",
        "22:00 Pinger (Garen) retrest",
    ]
    classify_inputs = [
        "00:10 [Team] Alamas58 (Ahri): hola equipo",
        "00:15 [All] Chino1903 (Varus): jarvan = garbage",
        "00:20 [Party] Friend (Lux): nice",
        "00:25 [Ál] Lluvia (Nami): ; go next please",
        "00:30 AII] Mazgs (Zed): i pero aurelio ...",
        "00:35 DAITj Samuray (Yasuo): il jarvan = garbage",
        "00:40 FJandres (Nami): W - Ready",
        "00:45 lale (Jayce): on the way",
        "00:50 Alamas58 (Ahri): 2327 Gold",
        "00:55 Pinger (Lux): Nasus Essence Reaver",
        "01:00 Pinger (Lux): Heal Ready",
        "01:05 Pinger (Lux): Garen used Flash",
        "01:10 Pinger (Lux): Ahri used R - Spirit Rush",
        "01:15 Pinger (Lux): Sona used B. - Encore",
        "01:20 Pinger (Lux): Shen used Unleashed Teleport (Top Lane Quest)",
        "01:25 Pinger (Lux): Ceición used R Ace in the Hole",
        "01:30 Pinger (Lux): Garen used Demacian Justice",
        "01:35 Pinger (Lux): Vi used Unleashied Smite",
        "01:40 Pinger (Lux) signals that enemies are missing",
        "01:45 Pinger (Lux) is on the way",
        "01:50 Pinger (Lux) purchased Infinity Edge",
        "01:55 Pinger (Lux): Ping is 42 ms",
        "02:00 Pinger (Lux): Alive",
        "02:05 Pinger (Lux): Spawning",
        "02:10 Pinger (Lux): Baron Nashor (in 30s)",
        "02:15 Blue team has slain Baron Nashor!",
        "02:20 Type /help for a list of commands",
        "02:25 [Team] Bad (NotAChamp): hello",
        "NoTs [Team] Player (Ahri): hello",
        "02:30 [Team] Player (Ahri): te :mueras",
        "02:35 [Team] Player (Ahri): haha :v",
        "02:40 Pinger (Lux) has slain Zed",
        "02:45 Pinger (Lux): Not learned yet",
        "02:50 Pinger (Lux): Mana 40%",
        "02:55 Pinger (Lux): Level 6",
        "03:00 Pinger (Lux) wants to push",
        "03:05 Pinger (Lux): Zed used Flash",
        "03:10 Unknown line garbage",
        "03:15 Pinger (Lux): Morgana used R",
        "03:20 [Team] Player (Ahri): Morgana used Flash",
    ]
    roster_steps = [
        "01:00 Pinger (Ahri): Lux used Flash",
        "01:05 Pinger (Ahri): Lax used Ignite",      # only 1 read of Lux so far
        "01:10 Pinger (Ahri): Lux used Ignite",      # now 2 clean reads of Lux
        "01:15 Pinger (Ahri): Lax used Flash",       # Lax -> Lux via roster
        "02:00 Pinger (Ahri): Zaahen used Flash",
        "02:05 Pinger (Ahri): Zaahen used Ignite",
        "02:10 Pinger (Ahri): Zafer used Flash",     # Zafer -> Zaahen via roster
        "10:00 Pinger (Ahri): Zed used Flash",
        "01:00 Pinger (Ahri): Lax used Flash",       # clock jumped back > 300s -> roster cleared
    ]
    roster = classify.Roster()
    roster_out = []
    for line in roster_steps:
        c_line = classify.canon(line)
        roster.observe(c_line)
        cls, info = classify.classify(c_line, roster)
        roster_out.append({
            "raw": line,
            "canon": c_line,
            "roster": sorted(roster.champs()),
            "cls": cls,
            "info": info,
        })

    data = {
        "split_ts": [{"input": s, "out": list(classify.split_ts(s))} for s in split_ts_inputs],
        "canon": [{"input": s, "out": classify.canon(s)} for s in canon_inputs],
        "classify": [
            {"input": s, "cls": c, "info": info, "cls3": classify.cls3(c)}
            for s in classify_inputs
            for c, info in [classify.classify(s)]
        ],
        "roster_sequence": roster_out,
    }
    write_json(FIXTURES_OUT / "classify.json", data)


def _L(text, cls="player", score=0.95, y=None, info=None):
    d = {"text": text, "ts": text[:5], "cls": cls, "score": score}
    if y is not None:
        d["y"] = y
    if info is not None:
        d["info"] = info
    return d


def _run_tracker_seq(kwargs, frames):
    t = [0.0]
    tr = LineTracker(clock=lambda: t[0], **kwargs)
    steps = []
    for now, lines in frames:
        t[0] = now
        res = tr.update(lines)
        steps.append({"t": now, "in": lines, "out": res})
    return steps


def build_dedupe():
    seq1 = [
        (0.0, [_L("10:00 [Team] A (Ahri): hola"), _L("10:01 B (Zed) is on the way", "ping")]),
        (1.0, [_L("10:00 [Team] A (Ahri): hola"), _L("10:01 B (Zed) is on the way", "ping")]),
        (2.0, [_L("10:00 [Team] A (Ahri): hola"), _L("10:01 B (Zed) is on the way", "ping"), _L("10:02 [Team] A (Ahri): q paso", score=0.7)]),
        (3.0, [_L("10:00 [Team] A (Ahri): hola"), _L("10:01 B (Zed) is on the way", "ping"), _L("10:02 [Team] A (Ahri): q paso", score=0.97),
               _L("10:03 C (Lux): Garen used Flash", "ping_spell"), _L("10:03 C (Lux): Garen used Flash", "ping_spell")]),
        (4.0, [_L("10:00 [Team] A (Ahri): hola"), _L("10:01 B (Zed) is on the way", "ping"), _L("10:02 [Team] A (Ahri): a paso", score=0.8),
               _L("10:03 C (Lux): Garen used Flash", "ping_spell"), _L("10:03 C (Lux): Garen used Flash", "ping_spell")]),
        (45.0, [_L("10:00 [Team] A (Ahri): hoia", score=0.5)]),
    ]
    pings2 = [
        _L("02:21 BloodKing (Trundle): | Kled used Flash", "ping_spell"),
        _L("02:21 BloodKing (Trundle): Kled used Ignite", "ping_spell"),
        _L("02:21 Mo (Lux): Garen used Ignite", "ping_spell"),
    ]
    seq2 = [(float(i), pings2[:2] if i < 2 else pings2) for i in range(4)]
    seq3 = [
        (0.0, [_L("05:10 A (Ahri): Zed used Flash", "ping_spell")]),
        (1.0, [_L("05:10 A (Ahri): Zed used Fiash", "ping_spell")]),
        (2.0, [_L("05:10 A (Ahri): Zcd used Flash", "ping_spell")]),
    ]
    # Fast-emit + follow + _more_text + Korean upgrade + scroll tracking
    seq4 = [
        (0.0, [
            _L("12:00 [Team] Foo (Ahri): h", "player", 0.72, y=100, info={"name": "Foo", "champ": "Ahri", "msg": "h"}),
            _L("12:01 [Team] Bar (Lux):", "other", 0.85, y=112),
            _L("12:02 [Team] Kim (Zed): 0)2oljel7] 2", "player", 0.65, y=124, info={"name": "Kim", "champ": "Zed", "msg": "0)2oljel7] 2"}),
        ]),
        (0.5, [
            _L("12:00 [Team] Foo (Ahri): hola amigos", "player", 0.90, y=89, info={"name": "Foo", "champ": "Ahri", "msg": "hola amigos"}),
            _L("12:01 [Team] Bar (Lux): vamos baron", "player", 0.92, y=101, info={"name": "Bar", "champ": "Lux", "msg": "vamos baron"}),
            _L("12:02 [Team] Kim (Zed): 정글 차이", "player", 0.88, y=113, info={"name": "Kim", "champ": "Zed", "msg": "정글 차이"}),
        ]),
        (1.0, [
            # better follow read for Foo? score +0.06, similar msg, ratio < 97
            _L("12:00 [Team] Foo (Ahri): hola amigo", "player", 0.97, y=89, info={"name": "Foo", "champ": "Ahri", "msg": "hola amigo"}),
            # shorter read should be rejected
            _L("12:01 [Team] Bar (Lux): vamos", "player", 0.99, y=101, info={"name": "Bar", "champ": "Lux", "msg": "vamos"}),
            # merged next-line timestamp rejected
            _L("12:01 [Team] Bar (Lux): vamos baron 12:02 Kim", "player", 0.95, y=101, info={"name": "Bar", "champ": "Lux", "msg": "vamos baron 12:02 Kim"}),
        ]),
        (1.5, [
            # _more_text extending Foo by absorbing Bar's message should be rejected
            _L("12:00 [Team] Foo (Ahri): hola amigo vamos baron", "player", 0.95, y=89, info={"name": "Foo", "champ": "Ahri", "msg": "hola amigo vamos baron"}),
        ]),
    ]

    data = {
        "seq1_default": {"fast_cls": [], "steps": _run_tracker_seq({}, seq1)},
        "seq2_same_second_pings": {"fast_cls": [], "steps": _run_tracker_seq({}, seq2)},
        "seq3_misread_ping": {"fast_cls": [], "steps": _run_tracker_seq({}, seq3)},
        "seq4_fast_and_fixes": {"fast_cls": ["player"], "steps": _run_tracker_seq({"fast_cls": ("player",)}, seq4)},
    }
    write_json(FIXTURES_OUT / "dedupe.json", data)


def build_tone():
    tag_cases = [
        ("you are an idiot", None),
        ("you are so bad uninstall", None),
        ("jungle diff", None),
        ("noob team ff", None),
        ("fuck off", None),
        ("ez", None),
        ("0 iq", None),
        ("wtf are you doing", None),
        ("nice job", "ㅅㅂ"),
        ("what", "병신아"),
        ("good", "傻逼"),
        ("you play bad", "manco de mierda"),
        ("bad", "lixo fdp"),
        ("why", "сука блять"),
        ("sbs is a clan", "sbs is a clan"),
        ("sb", "sb"),
        ("group mid?", None),
        ("why did you flash?", None),
        ("Where is their jungler", None),
        ("Can we do baron", None),
        ("뭐해?", "뭐해?"),
        ("왜 안와", "왜 안와"),
        ("打野呢吗", "打野呢吗"),
        ("que haces", "qué haces"),
        ("onde voce esta", "onde você está"),
        ("group mid now", None),
        ("let's take baron", None),
        ("no flash on lux", None),
        ("play safe", None),
        ("don't fight", None),
        ("omw bot", None),
        ("thanks for the help", None),
        ("ty for coming", None),
        ("thank you very much for ganking", None),
        ("thanks", None),
        ("gg wp", None),
        ("hello everyone", None),
        ("", None),
        ("   ", None),
        ("wait for me", None),
        ("push top tower asap", None),
    ]
    radar_steps = [
        ("Alice", "hello", None, 10.0),
        ("Alice", "you idiot", None, 20.0),
        ("Alice", "moron", None, 50.0),
        ("Alice", "trash", None, 80.0),          # 3 flames within 120s -> tilted
        ("Alice", "nice", None, 200.0),          # last flame at 80 -> 200-80=120 <= 180 -> still tilted
        ("Alice", "nice", None, 261.0),          # 261-80=181 > 180 -> no longer tilted
        ("Bob", "noob", None, 10.0),
        ("Bob", "WHY ARE YOU SO DUMB?!?!", "WHY ARE YOU SO DUMB?!?!", 35.0),  # 2 within 40s, second worse -> tilted
        ("Carl", "idiot moron trash garbage clown", None, 10.0),  # sum >= 5 -> tilted immediately
        ("Dave", "noob", None, 10.0),
        ("Dave", "trash", None, 60.0),           # > 40s apart, only 2 -> not tilted
    ]
    radar = tone.TiltRadar()
    radar_out = []
    for name, text, orig, now in radar_steps:
        tilted = radar.add(name, text, orig, now=now)
        radar_out.append({"name": name, "text": text, "original": orig, "now": now, "tilted": bool(tilted)})

    data = {
        "tag": [{"text": t, "original": o, "out": tone.tag(t, o)} for t, o in tag_cases],
        "tilt_radar": radar_out,
    }
    write_json(FIXTURES_OUT / "tone.json", data)


def build_timers():
    level_cases = [0, 60, 120, 210, 390, 660, 930, 1200, 1680, 2100, 2400]
    r_rank_cases = [
        {"champ": c, "level": lv, "rank": timers.r_rank(c, lv)}
        for c in ("Garen", "Ahri", "Karma", "Lux")
        for lv in (1, 5, 6, 10, 11, 15, 16, 18)
    ]
    cooldown_cases = [
        {"champ": "Miss Fortune", "spell": "Flash", "overrides": None, "game_secs": None, "level": None},
        {"champ": "Shen", "spell": "Teleport", "overrides": {"Teleport": 360}, "game_secs": None, "level": None},
        {"champ": "Garen", "spell": "R", "overrides": None, "game_secs": None, "level": None},
        {"champ": "Garen", "spell": "R", "overrides": None, "game_secs": 700, "level": None},
        {"champ": "Garen", "spell": "R", "overrides": None, "game_secs": 700, "level": 11},
        {"champ": "Karma", "spell": "R", "overrides": None, "game_secs": None, "level": 11},
    ]
    for c in cooldown_cases:
        c["out"] = timers.cooldown_of(c["champ"], c["spell"], c["overrides"], c["game_secs"], c["level"])

    label_cases = [
        {"champ": "Garen", "spell": "R", "rank": 2, "seen": True, "out": timers.spell_label("Garen", "R", 2, True)},
        {"champ": "Garen", "spell": "R", "rank": 2, "seen": False, "out": timers.spell_label("Garen", "R", 2, False)},
        {"champ": "Garen", "spell": "R", "rank": None, "seen": True, "out": timers.spell_label("Garen", "R", None, True)},
        {"champ": "Garen", "spell": "Flash", "rank": None, "seen": True, "out": timers.spell_label("Garen", "Flash")},
    ]
    fmt_cases = [{"secs": s, "out": timers.fmt(s)} for s in (0.0, 0.4, 5.0, 59.6, 60.0, 90.0, 299.9, 300.0)]

    # Timeline matching test_timers.py + extra features
    t = [0.0]
    T = timers.Timers(clock=lambda: t[0])
    def _view(tm):
        return [
            {"champ": c, "spell": s, "label": lab, "rem": round(r, 6), "state": st}
            for c, s, lab, r, st in tm.view()
        ]

    timeline = []
    timeline.append({"t": 0.0, "op": "start", "args": ["Miss Fortune", "Flash", None, None, None], "ret": T.start("Miss Fortune", "Flash")})
    timeline.append({"t": 0.0, "op": "start", "args": ["Miss Fortune", "Flash", None, None, None], "ret": T.start("Miss Fortune", "Flash")})
    timeline.append({"t": 0.0, "op": "start", "args": ["Garen", "R", None, None, None], "ret": T.start("Garen", "R")})
    timeline.append({"t": 0.0, "op": "start", "args": ["Ahri", "Ignite", None, None, None], "ret": T.start("Ahri", "Ignite")})
    timeline.append({"t": 0.0, "op": "start", "args": ["Elise", "R", None, None, None], "ret": T.start("Elise", "R")})
    timeline.append({"t": 0.0, "op": "start", "args": ["Lux", "R", 900.0, 910.0, None], "ret": T.start("Lux", "R", game_ts=900.0, now_game=910.0)})
    timeline.append({"t": 0.0, "op": "start", "args": ["Zed", "Flash", 800.0, 910.0, None], "ret": T.start("Zed", "Flash", game_ts=800.0, now_game=910.0)})
    timeline.append({"t": 0.0, "op": "start", "args": ["Darius", "R", 900.0, 900.0, 11], "ret": T.start("Darius", "R", game_ts=900.0, now_game=900.0, level=11)})
    timeline.append({"t": 0.0, "op": "view", "view": _view(T)})
    t[0] = 180.5
    timeline.append({"t": 180.5, "op": "view", "view": _view(T)})
    t[0] = 183.0
    timeline.append({"t": 183.0, "op": "view", "view": _view(T)})
    timeline.append({"t": 183.0, "op": "start", "args": ["Ahri", "Ignite", None, None, None], "ret": T.start("Ahri", "Ignite")})

    # Filtered spells + overrides
    t2 = [100.0]
    T2 = timers.Timers(spells=["Flash", "R"], overrides={"Teleport": 360}, clock=lambda: t2[0])
    filtered_timeline = [
        {"t": 100.0, "op": "start", "args": ["Shen", "Teleport", None, None, None], "ret": T2.start("Shen", "Teleport")},
        {"t": 100.0, "op": "start", "args": ["Shen", "Flash", None, None, None], "ret": T2.start("Shen", "Flash")},
        {"t": 100.0, "op": "view", "view": _view(T2)},
    ]

    data = {
        "level_at": [{"game_secs": g, "level": timers.level_at(g)} for g in level_cases],
        "r_rank": r_rank_cases,
        "cooldown_of": cooldown_cases,
        "spell_label": label_cases,
        "fmt": fmt_cases,
        "timeline": timeline,
        "filtered_timeline": filtered_timeline,
    }
    write_json(FIXTURES_OUT / "timers.json", data)


def build_phrases():
    rom_inputs = [
        "정글 차이",
        "미드",
        "서렌",
        "안녕",
        "까마귀",
        "화이팅",
        "리신 갱",
        "ㅋㅋㅋ",
        "hello 한국어",
    ]

    def mock_tr(word, lang):
        if word in ("skipme", "zzzz"):
            return word
        return f"tr_{lang}_{word}"

    with tempfile.TemporaryDirectory() as td:
        book_path = Path(td) / "phrasebook.json"
        pb = phrases.PhraseBook(path=book_path)

        # Game 1
        g1_adds = [
            ("정글 차이 ㅋㅋ", "jungle diff lol", "ko", True),
            ("정글 차이 ㄱㄱ", "jungle diff let's go", "ko", True),
            ("왜 이렇게 못해", "why are you so bad", "ko", True),
            ("왜 이렇게 못해?", "why are you so bad?", "ko", True),
            ("왜 이렇게 못해!", "why are you so bad!", "ko", True),
            ("리신 갱 좀", "Lee Sin gank please", "ko", True),
            ("vamos equipo rapido", "let's go team fast", "es", True),
            ("equipo malo rapido", "bad team fast", "es", True),
            ("equipo juega bien", "team plays well", "es", True),
            ("skipme skipme", "skipme skipme", "es", True),
            ("mid bot adc", "mid bot adc", "es", True),
            ("no mames wey", "no way dude", "es", True),
            ("vlw mano tmj", "thanks bro we're together", "pt", True),
            ("没闪现 666", "no Flash well played", "zh", True),
        ]
        for orig, shown, lang, tr_ok in g1_adds:
            pb.add(orig, shown, lang, translated=tr_ok)
        r1 = pb.finish(word_translator=mock_tr, now=1700000000.0)
        first_key = r1["cards"][0]["key"] if r1 and r1["cards"] else None
        if first_key:
            pb.set_known(first_key, True)
        known_after_1 = pb.known()

        # Game 2: push a phrase across MASTERED=10
        g2_adds = [("정글 차이", "jungle diff", "ko", True) for _ in range(9)] + [
            ("q paso amigo", "what's up friend", "es", True),
            ("amigo donde vas", "friend where are you going", "es", True),
            ("amigo ayuda", "friend help", "es", True),
        ]
        for orig, shown, lang, tr_ok in g2_adds:
            pb.add(orig, shown, lang, translated=tr_ok)
        r2 = pb.finish(word_translator=mock_tr, now=1700003600.0)

        # Game 3: empty game -> None
        r3 = pb.finish(word_translator=mock_tr, now=1700007200.0)

        # Undo known
        if first_key:
            pb.set_known(first_key, False)
        known_after_undo = pb.known()

        book_saved = json.loads(book_path.read_text(encoding="utf-8"))

    data = {
        "romanise_ko": [{"input": s, "out": phrases.romanise_ko(s)} for s in rom_inputs],
        "g1_adds": [list(x) for x in g1_adds],
        "g1_recap": r1,
        "first_key": first_key,
        "known_after_1": [list(x) for x in known_after_1],
        "g2_adds": [list(x) for x in g2_adds],
        "g2_recap": r2,
        "g3_recap": r3,
        "known_after_undo": [list(x) for x in known_after_undo],
        "book_saved": book_saved,
    }
    write_json(FIXTURES_OUT / "phrases.json", data)


def build_lobby():
    # Case 1: exact test_lobby.py fragments
    rows1 = [
        "Krisplayer: 2 de idtas ese top y mid",
        "Krisplayer: jg",
        "Lau1212: y bot",
        "Lau1212: no se te olvide",
        "kelCa98 #7176 joined the lobby",
        "MaxitoPM #LAN joined the lobby",
        "Yeipi #BHM joined t the lobby",
        "PazMundialBro #LAN joined t the lobby",
        "USEC #LAN joined t the lobby",
        "Pepe #LAN left the lobby",
        "Lau1212: vamos",
    ]
    frags1 = [{"text": r, "x": 5.0, "y": float(30 * i), "w": 300.0, "h": 20.0, "score": 0.9} for i, r in enumerate(rows1)]

    # Case 2: multi-fragment rows, wrapped continuation, missing colon, _OURS, right-shifted ignored
    frags2 = [
        {"text": "Alamas58", "x": 10.0, "y": 10.0, "w": 60.0, "h": 18.0, "score": 0.95},
        {"text": "(Gromp) : hola equipo", "x": 74.0, "y": 11.0, "w": 120.0, "h": 18.0, "score": 0.92},
        {"text": "vamos por dragon rapido", "x": 10.0, "y": 34.0, "w": 150.0, "h": 18.0, "score": 0.90},  # wrapped
        {"text": "Random HUD", "x": 100.0, "y": 60.0, "w": 80.0, "h": 18.0, "score": 0.95},  # > 0.06*500 = 30px right of left=10
        {"text": "Alamas58 (Gromp) dale bro", "x": 10.0, "y": 80.0, "w": 160.0, "h": 18.0, "score": 0.90},  # missing colon
        {"text": "[Lobby] LanguageDiff reading the client", "x": 10.0, "y": 105.0, "w": 200.0, "h": 18.0, "score": 0.95},
        {"text": "lowscore: ignored", "x": 10.0, "y": 130.0, "w": 100.0, "h": 18.0, "score": 0.4},
    ]

    def _run_read_lines(frags, crop_w):
        # Mirror lobby.read_lines grouping logic using the actual module by monkeypatching ocr_fragments
        orig = lobby.ocr_fragments
        try:
            lobby.ocr_fragments = lambda img, scale, threads=None: frags
            out = lobby.read_lines(np.zeros((400, crop_w, 3), np.uint8), 1080)
            return [[n, m, y] for n, m, y in out]
        finally:
            lobby.ocr_fragments = orig

    out1 = _run_read_lines(frags1, 500)
    out2 = _run_read_lines(frags2, 500)

    # LobbyChat sequence
    lc = lobby.LobbyChat()
    seq_inputs = [
        [["Alice #NA1", "d", 10.0], ["Bob (Krug)", "hola", 30.0]],
        [["Alice #NA1", "d", 10.0], ["Bob (Krug)", "hola", 30.0], ["Alice #NA1", "d", 50.0]],
        [["Bob", "hola", 10.0], ["Alice", "d", 30.0], ["Alice", "no hablo mexicano", 50.0]],
        [["Alice", "d", 10.0], ["Alice", "no hablo mexicano", 30.0], ["Alice", "no hablo mexicano putos", 50.0]],
        # Completely scrolled / new chat
        [["Carl #EUW", "fresh msg", 10.0], ["Alice", "d", 30.0]],
    ]
    seq_out = []
    for lines in seq_inputs:
        fresh = lc.new([(n, m, y) for n, m, y in lines])
        seq_out.append({"in": lines, "fresh": [list(x) for x in fresh]})

    data = {
        "read_lines_cases": [
            {"name": "test_lobby", "crop_w": 500, "frags": frags1, "out": out1},
            {"name": "multi_frag_and_wrap", "crop_w": 500, "frags": frags2, "out": out2},
        ],
        "lobby_chat_sequence": seq_out,
    }
    write_json(FIXTURES_OUT / "lobby.json", data)


def build_config_and_report():
    import os
    for k in ("DEEPL_API_KEY", "GOOGLE_API_KEY", "AZURE_TRANSLATOR_KEY", "AZURE_TRANSLATOR_REGION"):
        os.environ.pop(k, None)
    merge_cases = []
    with tempfile.TemporaryDirectory() as td:
        p1 = Path(td) / "c1.json"
        p1.write_text(json.dumps({"languages": {"target": "ko"}, "overlay": {"font_size": 16}}), encoding="utf-8")
        c1 = config.load(p1)
        merge_cases.append({"name": "legacy_no_app", "user": json.loads(p1.read_text()), "loaded": c1})

        p2 = Path(td) / "c2.json"
        user2 = {"app": {"setup_done": False, "ui_language": "es"}, "timers": {"overrides": {"Teleport": 360}}}
        p2.write_text(json.dumps(user2), encoding="utf-8")
        c2 = config.load(p2)
        merge_cases.append({"name": "with_app_and_override", "user": user2, "loaded": c2})

    clean_input = {
        "app": {"setup_done": True, "ui_language": "en"},
        "translation": {
            "backend": ["azure", "deepl", "argos"],
            "deepl_api_key": "fake-deepl-key:fx",
            "azure_key": "fake-azure-key",
            "azure_region": "eastus",
            "google_api_key": "",
            "custom_token": "secret-tok",
        },
        "nested": {
            "secret": "top-secret",
            "password": "pw",
            "keep_me": "ok",
        },
    }
    cleaned = bugreport._clean(clean_input)
    data = {
        "defaults": config.DEFAULTS,
        "merge_cases": merge_cases,
        "clean_cases": [{"input": clean_input, "out": cleaned}],
    }
    write_json(FIXTURES_OUT / "config_and_report.json", data)


def main():
    export_i18n()
    export_langid()
    build_prepare()
    build_langdetect()
    build_classify()
    build_dedupe()
    build_tone()
    build_timers()
    build_phrases()
    build_lobby()
    build_config_and_report()
    print("All golden fixtures generated successfully.")


if __name__ == "__main__":
    main()
