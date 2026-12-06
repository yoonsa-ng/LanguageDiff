"""Build the localized champion and item names -> app/data/lexicon.json

Chat in Korean, Chinese, Japanese or Russian names champions and items in that language ("리 신", "盲僧", "존야의
모래시계"); a translation service turns those into words ("Blind Monk", "sand clock") instead of the game's English
names. The app puts the English name in before translating. Names come from Riot Data Dragon (the game's own
localized names); nicknames players use are listed by hand in app/gamelex.py. Spanish and Portuguese get item and
summoner spell names too (Spanish from both the Latin American and the Spain client).

"to" is the other way, for translating INTO that language: {English name: the name that language's client shows}
(the first locale listed), so "Yasuo" in a Korean translation becomes "야스오"."""
import json
import subprocess
from pathlib import Path

DD = "https://ddragon.leagueoflegends.com"
LOCALES = {"ko": ["ko_KR"], "zh": ["zh_CN"], "zh-TW": ["zh_TW"], "ja": ["ja_JP"], "ru": ["ru_RU"],
           # Spanish and Portuguese chat writes item and spell names in the game's own words ("Báculo del Vacío")
           "es": ["es_MX", "es_ES"], "pt": ["pt_BR"]}


def get(u):
    r = subprocess.run(["curl", "-sSf", "--retry", "3", "--max-time", "60", u], capture_output=True)
    if r.returncode:
        raise OSError(f"curl {r.returncode}: {r.stderr.decode(errors='replace').strip()}")
    return json.loads(r.stdout)


def items(ver, loc):
    """{item id: name}: items on Summoner's Rift that can be bought (not the Arena or event ones)."""
    out = {}
    for k, v in get(f"{DD}/cdn/{ver}/data/{loc}/item.json")["data"].items():
        if v.get("maps", {}).get("11") and v.get("gold", {}).get("purchasable") and v.get("name"):
            out[k] = v["name"]
    return out


# game names that are also everyday words or verbs in chat ("prender" = to turn on, "maldad" = evil): left alone
COMMON = {
    "es": {"Aplastar", "Prender", "Curar", "Limpiar", "Teleportar", "Sacrificar", "Arrogancia", "Brillo", "Caníbal",
           "Crueldad", "Daga", "Fervor", "Maldad", "Malignidad", "Pico", "Preferencia", "Recaudadora", "Redención",
           "Soberbia", "Mapamundi"},
    "pt": {"Curar", "Golpear", "Incendiar", "Purificar", "Abatedora", "Adaga", "Crueldade", "Fulgor", "Malevolência",
           "Redenção", "Zelo"},
}
# names the game shows in chat that Data Dragon does not list (the upgraded Teleport)
EXTRA_SPELLS = {"es": {"Teleportación Desatada": "Unleashed Teleport"}, "ko": {"강력 순간이동": "Unleashed Teleport"}}


def spells(ver, loc):
    """{spell id: name}: summoner spells on Summoner's Rift."""
    return {k: v["name"] for k, v in get(f"{DD}/cdn/{ver}/data/{loc}/summoner.json")["data"].items()
            if "CLASSIC" in v.get("modes", []) and v.get("name")}


ver = get(f"{DD}/api/versions.json")[0]
en_champ = {k: v["name"] for k, v in get(f"{DD}/cdn/{ver}/data/en_US/champion.json")["data"].items()}
en_item = items(ver, "en_US")
en_spell = spells(ver, "en_US")
lex = {"version": ver}
for lang, locs in LOCALES.items():
    champ, item, spell, to = {}, {}, {}, {}
    for loc in locs:
        first = loc == locs[0]
        for k, v in get(f"{DD}/cdn/{ver}/data/{loc}/champion.json")["data"].items():
            # Chinese has the champion's title as its name ("盲僧") and its name as its title ("李青"): both are used
            for n in {v["name"], v["title"]} if lang.startswith("zh") else {v["name"]}:
                champ[n] = en_champ[k]
            # zh_CN swaps them: "title" holds the name players write ("亚索", not "疾风剑豪")
            local = v["title"] if lang == "zh" else v["name"]
            if first and local != en_champ[k]:
                to[en_champ[k]] = local
        for k, n in items(ver, loc).items():
            # short item names are often plain words ("악의" Malignance = "malice"): from 3 characters
            if k in en_item and n not in champ and len(n) >= 3:
                item[n] = en_item[k]
            if first and k in en_item and n != en_item[k]:
                to.setdefault(en_item[k], n)
        for k, n in spells(ver, loc).items():
            if k in en_spell and len(n) >= 2:
                spell[n] = en_spell[k]
            if first and k in en_spell and n != en_spell[k]:
                to.setdefault(en_spell[k], n)
    spell.update(EXTRA_SPELLS.get(lang, {}))
    skip = COMMON.get(lang, set())
    lex[lang] = {"champion": {n: e for n, e in champ.items() if n != e and len(n) >= 2},
                 "item": {n: e for n, e in item.items() if n != e and n not in skip},
                 "spell": {n: e for n, e in spell.items() if n != e and n not in skip},
                 "to": to}
    to.update({e: n for n, e in EXTRA_SPELLS.get(lang, {}).items()})
    print(lang, len(lex[lang]["champion"]), "champions", len(lex[lang]["item"]), "items", len(lex[lang]["spell"]), "spells")
p = Path(__file__).resolve().parents[1] / "app" / "data" / "lexicon.json"
p.write_text(json.dumps(lex, ensure_ascii=False, indent=0, sort_keys=True), encoding="utf-8")
print(ver, "->", p, p.stat().st_size // 1024, "KB")
