"""Download Riot Data Dragon and bundle base cooldowns -> app/data/cooldowns.json
Every ability: rank-1 value of the spell's `cooldown` array; R also keeps every rank ("ranks": R1, R2, R3).
Summoner spells use their base cooldown (Flash = 300)."""
import json, urllib.request
from pathlib import Path
DD = "https://ddragon.leagueoflegends.com"
def get(u): return json.load(urllib.request.urlopen(u, timeout=60))
ver = get(f"{DD}/api/versions.json")[0]
champs = get(f"{DD}/cdn/{ver}/data/en_US/championFull.json")["data"]
summs = get(f"{DD}/cdn/{ver}/data/en_US/summoner.json")["data"]
out = {"source": f"Riot Data Dragon {ver} (en_US)", "note": "base rank-1 cooldowns, no ability haste/runes",
       "summoners": {}, "champions": {}}
for s in summs.values():
    if "CLASSIC" in s.get("modes", []):
        out["summoners"][s["name"]] = s["cooldown"][0]
out["summoners"]["Flash"] = 300
out["summoners"]["Smite"] = 90   # DD lists 15 s between charges; a used charge comes back after 90 s
# Data Dragon errors (checked against Meraki Analytics; DD is newer, so it wins wherever it has a real value)
R_FIX = {"Tahm Kench": (120, 100, 80)}
for c in champs.values():
    spells = {}
    for key, sp in zip("QWER", c["spells"]):
        spells[key] = {"name": sp["name"], "cooldown": sp["cooldown"][0]}
        if key == "R":
            spells[key]["ranks"] = list(sp["cooldown"][:sp.get("maxrank", 3)])
    if c["name"] in R_FIX:
        spells["R"]["cooldown"] = R_FIX[c["name"]][0]
        spells["R"]["ranks"] = list(R_FIX[c["name"]])
    out["champions"][c["name"]] = {"id": c["id"], "spells": spells}
p = Path(__file__).resolve().parents[1] / "app" / "data" / "cooldowns.json"
p.write_text(json.dumps(out, indent=1, ensure_ascii=False), encoding="utf-8")
print(ver, len(out["champions"]), "champions;", out["summoners"])
print("Sylas R", out["champions"]["Sylas"]["spells"]["R"], "| Jinx R", out["champions"]["Jinx"]["spells"]["R"])
print("R with other than 3 ranks:", {n: c["spells"]["R"]["ranks"] for n, c in out["champions"].items()
                                     if len(c["spells"]["R"]["ranks"]) != 3})
