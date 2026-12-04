"""Makes the app's icons from the two logo images in assets/:
    packaging/icon.ico     the .exe: the detailed artwork at 64-256 px, the simple one at 16-48 px
    app/data/logo_ui.png   256 px, the simple logo: window, taskbar and tray

    python packaging/make_icon.py assets/logo_artwork.webp assets/logo_small.webp

The detailed artwork is a rounded square on white: the white around it becomes transparent. The simple one is
clear at small sizes; the dark grey margin around its frame is cut off."""
import sys
from pathlib import Path

import cv2
import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[1]

src = np.asarray(Image.open(sys.argv[1]).convert("RGB"))
H, W = src.shape[:2]
# the white outside the frame: filled from each corner (pixels close to white, connected to it)
outside = np.zeros((H + 2, W + 2), np.uint8)
for x, y in ((0, 0), (W - 1, 0), (0, H - 1), (W - 1, H - 1)):
    cv2.floodFill(src.copy(), outside, (x, y), 0, (40, 40, 40), (40, 40, 40),
                  cv2.FLOODFILL_MASK_ONLY | cv2.FLOODFILL_FIXED_RANGE | 4 | (1 << 8))
alpha = cv2.GaussianBlur(np.where(outside[1:-1, 1:-1] > 0, 0, 255).astype(np.uint8), (5, 5), 0)
big = Image.fromarray(np.dstack([src, alpha]), "RGBA")

simple = Image.open(sys.argv[2]).convert("RGBA")
m = round(simple.width * 57 / 1600)                     # the grey margin outside the frame
simple = simple.crop((m, m, simple.width - m, simple.height - m))
simple.resize((256, 256), Image.LANCZOS).save(ROOT / "app" / "data" / "logo_ui.png")

sizes = {s: (big if s >= 64 else simple).resize((s, s), Image.LANCZOS)
         for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)}
sizes[256].save(ROOT / "packaging" / "icon.ico", format="ICO", sizes=[(s, s) for s in sizes],
                append_images=[sizes[s] for s in sizes if s != 256])
print("icon.ico and logo_ui.png written")
