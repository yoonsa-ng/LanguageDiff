"""Download item and rune names from Riot Data Dragon -> app/data/names.json.
They let the classifier recognise '<Champion> <Item>' status pings that look like typed chat."""
import json, urllib.request
from pathlib import Path
DD = "https://ddragon.leagueoflegends.com"
def get(u): return json.load(urllib.request.urlopen(u, timeout=60))
ver = json.loads((Path(__file__).resolve().parents[1] / "app/data/cooldowns.json").read_text(encoding="utf-8"))["source"].split()[3]
items = sorted({i["name"] for i in get(f"{DD}/cdn/{ver}/data/en_US/item.json")["data"].values() if i.get("name")})
runes = sorted({r["name"] for tree in get(f"{DD}/cdn/{ver}/data/en_US/runesReforged.json") for slot in tree["slots"] for r in slot["runes"]})
p = Path(__file__).resolve().parents[1] / "app/data/names.json"
p.write_text(json.dumps({"source": f"Riot Data Dragon {ver}", "items": items, "runes": runes}, indent=0, ensure_ascii=False), encoding="utf-8")
print(ver, len(items), "items", len(runes), "runes")
