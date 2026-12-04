"""Phase 1: inventory Outplayed recordings via ffprobe -> testset/inventory.json"""
import json, subprocess, sys, os
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
ROOT = Path(r"E:\Outplayed\League of Legends")
FFPROBE = os.path.expandvars(r"%LOCALAPPDATA%\Microsoft\WinGet\Links\ffprobe.exe")
def probe(p):
    try:
        out = subprocess.run([FFPROBE,"-v","error","-select_streams","v:0","-show_entries",
            "stream=width,height,avg_frame_rate:format=duration","-of","json",str(p)],
            capture_output=True,text=True,timeout=60).stdout
        j=json.loads(out); s=j["streams"][0]
        return dict(path=str(p),width=s["width"],height=s["height"],fps=s["avg_frame_rate"],
                    duration=float(j["format"].get("duration",0)),size=p.stat().st_size)
    except Exception as e:
        return dict(path=str(p),error=str(e))
files=sorted(ROOT.rglob("*.mp4"))
with ThreadPoolExecutor(8) as ex: rows=list(ex.map(probe,files))
Path(sys.argv[1]).write_text(json.dumps(rows,indent=1))
from collections import Counter
ok=[r for r in rows if "error" not in r]
print("files",len(rows),"ok",len(ok))
print("resolutions",Counter(f'{r["width"]}x{r["height"]}' for r in ok))
d=[r["duration"] for r in ok]; print("duration s: total %.0f min %.0f max %.0f median %.0f"%(sum(d),min(d),max(d),sorted(d)[len(d)//2]))
print("dur buckets",Counter("<60s" if x<60 else "<5m" if x<300 else "<20m" if x<1200 else ">=20m" for x in d))
print("folders",Counter(Path(r["path"]).parent.name for r in rows).most_common(15))
