"""Translate every Spanish typed-chat message of the hand-verified test set with each backend, side by side.
  python tools/compare_translation.py  -> testset/eval/translations_compare.md
Uses the DeepL and Azure keys from config.json / DEEPL_API_KEY (about 2-3k characters per run)."""
import json, sys
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from app import config  # noqa
from app.classify import classify, canon  # noqa
from app.translate import Translator, is_spanish, normalise  # noqa

cfg = config.load()
argos = Translator("argos")
deepl = Translator.from_config(cfg)
msgs = []
for n in ("gt_manual", "gt_player"):
    d = json.loads((ROOT / f"testset/{n}.json").read_text(encoding="utf-8")); d.pop("_doc")
    for v in d.values():
        lines = []
        for c, t in v:
            if t.startswith("~ "):
                continue
            if lines and not t[:1].isdigit():
                lines[-1][1] += " " + t
            else:
                lines.append([c, t])
        msgs += [classify(canon(t))[1]["msg"] for c, t in lines if c == "player"]
msgs = sorted({m for m in msgs if is_spanish(m)})
rows = ["| Spanish | Argos (offline) | DeepL raw | DeepL normalised | Azure normalised |", "|---|---|---|---|---|"]
for m in msgs:
    a = argos.translate(m)[0]
    raw = deepl._deepl(m)
    nor = deepl._deepl(normalise(m))
    az = deepl._azure(normalise(m)) if deepl.azure_key else ""
    rows.append(f"| {m} | {a} | {raw} | {nor} | {az} |")
    print(m, "|", nor, "|", az, flush=True)
(ROOT / "testset/eval/translations_compare.md").write_text("\n".join(rows) + "\n", encoding="utf-8")
print(len(msgs), "messages; DeepL usage", deepl.deepl_usage())
