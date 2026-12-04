"""Build app/data/ping_locales.json from League's own language files, so cooldown timers work on every client language.

Usage: python tools/build_ping_locales.py <folder with Global.<locale>.wad.client files>
The game files themselves stay local; only the few strings below go into the app:
  - the "X used Flash" ping line in each language (and the "X used R - Ult" form)
  - champion, summoner spell and ult names in each language, mapped to their English names
Needs: pip install zstandard xxhash (xxhash is not used; keys are matched by value against the English file)."""
import json, os, re, struct, sys, zlib
from collections import Counter
from pathlib import Path
import zstandard

ROOT = Path(__file__).resolve().parents[1]
# string keys of the ping lines (same in every language file)
USED = "80999870181"
USED_SLOT = "261364280368"


def wad_entries(d):
    assert d[:2] == b"RW", "not a WAD file"
    if d[2] != 3:
        raise SystemExit(f"WAD version {d[2]} not handled")
    count = struct.unpack_from("<I", d, 268)[0]
    for i in range(count):
        yield struct.unpack_from("<QIIIB", d, 272 + 32 * i)


def read_entry(d, e):
    _, o, cs, us, t = e
    raw, t = d[o:o + cs], t & 15
    if t == 0:
        return raw
    if t == 1:
        return zlib.decompress(raw, 31)
    if t in (3, 4):
        return zstandard.ZstdDecompressor().decompress(raw, max_output_size=us)
    return None


def rst(data):
    ver, p = data[3], 4
    if ver == 2 and data[p]:
        p += 5 + struct.unpack_from("<I", data, p + 1)[0]
    elif ver == 2:
        p += 1
    bits = {2: 40, 3: 40, 4: 39, 5: 38}[ver]
    cnt = struct.unpack_from("<I", data, p)[0]
    p += 4
    ents = struct.unpack_from(f"<{cnt}Q", data, p)
    p += 8 * cnt + (1 if ver < 5 else 0)
    mask, out = (1 << bits) - 1, {}
    for v in ents:
        o = p + (v >> bits)
        out[str(v & mask)] = data[o:data.index(b"\0", o)].decode("utf-8", "replace")
    return out


def strings(path):
    d = open(path, "rb").read()
    out = {}
    for e in wad_entries(d):
        try:
            b = read_entry(d, e)
        except Exception:
            continue
        if b and b[:3] == b"RST":
            out.update(rst(b))
    return out


def main(folder):
    tables = {}
    for f in sorted(os.listdir(folder)):
        m = re.match(r"Global\.(\w+)\.wad\.client$", f)
        if m:
            tables[m.group(1)] = strings(os.path.join(folder, f))
    en = tables.pop("en_US")
    cd = json.loads((ROOT / "app" / "data" / "cooldowns.json").read_text(encoding="utf-8"))
    english = set(cd["summoners"]) | set(cd["champions"])
    english |= {c["spells"]["R"]["name"] for c in cd["champions"].values()}
    keys = {}
    for k, v in en.items():
        if v in english:
            keys.setdefault(v, []).append(k)
    out = {"source": "League of Legends client string tables", "locales": {}}
    for loc, t in tables.items():
        names = {}
        for eng, ks in keys.items():
            got = Counter(t[k] for k in ks if k in t and t[k].strip())
            if got:
                local = got.most_common(1)[0][0].strip()
                if local != eng:
                    names[local] = eng
        out["locales"][loc] = {"used": t[USED], "used_slot": t[USED_SLOT], "names": names}
        print(loc, len(names), "names |", t[USED])
    p = ROOT / "app" / "data" / "ping_locales.json"
    p.write_text(json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8", newline="\n")
    print("wrote", p)


if __name__ == "__main__":
    main(sys.argv[1])
