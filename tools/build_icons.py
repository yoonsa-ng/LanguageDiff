"""Build the champion portrait templates -> app/data/champ_icons.npz

The Tab scoreboard shows round champion portraits, not names; the app matches them to find whose level is whose.
The portraits are the game's own HUD icons, for every skin and every form (Kayn's Shadow Assassin and Rhaast,
Elise's spider ...): assets/characters/<champion>/hud/*_circle*.png, mirrored by Community Dragon
(raw.communitydragon.org, game files of the live patch). Champion names and ids come from Riot Data Dragon.
Each template is stored small (S x S): enough to tell champions apart, small enough to ship."""
import io
import json
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image

DD = "https://ddragon.leagueoflegends.com"
CD = "https://raw.communitydragon.org"
S = 32


def get(u):
    """Fetch with curl (Community Dragon refuses Python's own HTTP client)."""
    r = subprocess.run(["curl", "-sSf", "--retry", "3", "--max-time", "60", u], capture_output=True)
    if r.returncode:
        raise OSError(f"curl {r.returncode}: {r.stderr.decode(errors='replace').strip()}")
    return r.stdout


def small(png):
    """A round RGBA portrait -> S x S RGB on black (the transparent corners are outside the matching mask)."""
    im = Image.open(io.BytesIO(png)).convert("RGBA")
    bg = Image.new("RGBA", im.size, (0, 0, 0, 255))
    return np.asarray(Image.alpha_composite(bg, im).convert("RGB").resize((S, S), Image.LANCZOS), dtype=np.uint8)


def portraits(champ):
    name, cid = champ
    folder = f"game/assets/characters/{cid.lower()}/hud/"
    try:
        files = [e["name"] for e in json.loads(get(f"{CD}/json/latest/{folder}"))
                 if e["name"].endswith(".png") and "_circle" in e["name"]]
    except Exception as e:
        return name, [], f"no listing ({e})"
    out = []
    for f in files:
        try:
            out.append((f, small(get(f"{CD}/latest/{folder}{f}"))))
        except Exception as e:
            print("  skip", name, f, e)
    return name, out, ""


ver = json.loads(get(f"{DD}/api/versions.json"))[0]
champs = [(c["name"], c["id"]) for c in json.loads(get(f"{DD}/cdn/{ver}/data/en_US/champion.json"))["data"].values()]
names, files, imgs, missing = [], [], [], []
with ThreadPoolExecutor(4) as pool:        # a few at a time: a one-off build, not a crawler
    for name, got, err in pool.map(portraits, champs):
        if not got:
            missing.append((name, err))
        for f, im in got:
            names.append(name)
            files.append(f)
            imgs.append(im)
# champions without HUD portraits there: the Data Dragon square icon (base skin only)
for name, cid in champs:
    if name in {m for m, _ in missing}:
        sq = Image.open(io.BytesIO(get(f"{DD}/cdn/{ver}/img/champion/{cid}.png"))).convert("RGB")
        names.append(name)
        files.append(f"ddragon:{cid}.png")
        imgs.append(np.asarray(sq.resize((S, S), Image.LANCZOS), dtype=np.uint8))
p = Path(__file__).resolve().parents[1] / "app" / "data" / "champ_icons.npz"
np.savez_compressed(p, names=np.array(names), files=np.array(files), icons=np.stack(imgs), version=ver)
print(ver, len(champs), "champions,", len(names), "portraits ->", p, p.stat().st_size // 1024, "KB")
print("no HUD portraits (square icon used):", missing)
