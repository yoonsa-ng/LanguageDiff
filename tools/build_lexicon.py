"""Build the localized champion and item names -> app/data/lexicon.json

Chat in Korean, Chinese, Japanese or Russian names champions and items in that language ("리 신", "盲僧", "존야의
모래시계"); a translation service turns those into words ("Blind Monk", "sand clock") instead of the game's English
names. The app puts the English name in before translating. Names come from Riot Data Dragon (the game's own
localized names); nicknames players use are listed by hand in app/gamelex.py."""
import json
import subprocess
from pathlib import Path

DD = "https://ddragon.leagueoflegends.com"
LOCALES = {"ko": "ko_KR", "zh": "zh_CN", "zh-TW": "zh_TW", "ja": "ja_JP", "ru": "ru_RU"}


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


ver = get(f"{DD}/api/versions.json")[0]
en_champ = {k: v["name"] for k, v in get(f"{DD}/cdn/{ver}/data/en_US/champion.json")["data"].items()}
en_item = items(ver, "en_US")
lex = {"version": ver}
for lang, loc in LOCALES.items():
    champ, item = {}, {}
    for k, v in get(f"{DD}/cdn/{ver}/data/{loc}/champion.json")["data"].items():
        # Chinese has the champion's title as its name ("盲僧") and its name as its title ("李青"): both are used
        for n in {v["name"], v["title"]} if lang.startswith("zh") else {v["name"]}:
            champ[n] = en_champ[k]
    for k, n in items(ver, loc).items():
        # short item names are often plain words ("악의" Malignance = "malice"): from 3 characters
        if k in en_item and n not in champ and len(n) >= 3:
            item[n] = en_item[k]
    lex[lang] = {"champion": {n: e for n, e in champ.items() if n != e and len(n) >= 2},
                 "item": {n: e for n, e in item.items() if n != e}}
    print(lang, len(lex[lang]["champion"]), "champions", len(lex[lang]["item"]), "items")
p = Path(__file__).resolve().parents[1] / "app" / "data" / "lexicon.json"
p.write_text(json.dumps(lex, ensure_ascii=False, indent=0, sort_keys=True), encoding="utf-8")
print(ver, "->", p, p.stat().st_size // 1024, "KB")
