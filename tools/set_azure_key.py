"""Put the Azure Translator key from the clipboard into config.json, then test it.
Usage: copy KEY 1 in the Azure portal (Keys and Endpoint), then run
    ..\\.venv\\Scripts\\python.exe tools\\set_azure_key.py [region]
The key is never printed."""
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from app import config  # noqa: E402
from app.translate import Translator  # noqa: E402

key = subprocess.run(["powershell", "-NoProfile", "-Command", "Get-Clipboard -Raw"],
                     capture_output=True, text=True).stdout.strip()
if not (20 <= len(key) <= 100 and key.isalnum()):
    sys.exit(f"Clipboard doesn't look like an Azure key ({len(key)} chars). Click the copy icon next to KEY 1 first.")

cfg = config.load()
cfg["translation"]["azure_key"] = key
if len(sys.argv) > 1:
    cfg["translation"]["azure_region"] = sys.argv[1]
config.save(cfg)
print(f"Saved azure_key ({len(key)} chars), region = {cfg['translation']['azure_region'] or '(global)'}")

tr = Translator(["azure"], azure_key=key, azure_region=cfg["translation"]["azure_region"])
for s in ["q paso jg", "pero aurelio eres caca te estan carreando", "vamos a dragon"]:
    try:
        print(f"  {s!r} -> {tr._online('azure', s)!r}")
    except Exception as e:
        hint = " (wrong key, or the region doesn't match)" if "401" in str(e) else ""
        sys.exit(f"  {s!r} -> FAILED: {e}{hint}")
print("Azure is working. It's the 2nd backend after DeepL in translation.backend.")
