"""Reading accuracy per writing system, on chat lines rendered over real chat backgrounds from the recordings.

No footage of Chinese/Japanese/Russian chat exists here, so each line is drawn the way the game draws chat (light
text, dark outline, the client's [All]/[Team] prefix) with a Windows font for that script, at 1080p and 4K text
size, and read back by the same OCR code the app uses. Score = character accuracy (1 - edit distance / length).

    python tools/test_scripts.py
"""
import glob
import random
import sys
import time
from pathlib import Path

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont
from rapidfuzz.distance import Levenshtein

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from app import ocr  # noqa

FONTS = {"latin": "segoeui.ttf", "korean": "malgun.ttf", "cjk_zh": "msyh.ttc", "cjk_ja": "msgothic.ttc",
         "cyrillic": "segoeui.ttf"}
SCRIPT = {"latin": None, "korean": "korean", "cjk_zh": "cjk", "cjk_ja": "cjk", "cyrillic": "cyrillic"}
LINES = {
    "latin": ["[All] Chino1903 (Varus): jarvan = garbage", "[Team] AndreBall (Yasuo): pero te gano bro",
              "[All] Euforia (Yorick): voce e muito ruim kkkk", "[Team] Lumière (Ahri): je vais top",
              "[All] Kaan (Garen): neden ulti atmadin"],
    "korean": ["[All] 꼬등어구이 (Yasuo): 정글 차이 ㅋㅋ", "[Team] 브락브락토스 (Thresh): 용 가자",
               "[All] 사우대장도현준 (Ahri): 왜 이렇게 못해", "[Team] Hide On Bush (Warwick): 탑 갱 간다",
               "[All] 누나99 (Miss Fortune): 미안 내 실수"],
    "cjk_zh": ["[All] 小明 (Yasuo): 打野在干嘛", "[Team] 无敌战神 (Lee Sin): 下路来人", "[All] 快乐风男 (Yasuo): 你们太菜了",
               "[Team] 李白 (Ahri): 小龙刷了", "[All] 老王 (Garen): 投降吧"],
    "cjk_ja": ["[All] たかし (Yasuo): ジャングル何してるの", "[Team] さくら (Lux): ドラゴン行こう", "[All] ゆうき (Zed): ごめんミスった",
               "[Team] 田中 (Ahri): バロン取ろう", "[All] ハル (Jinx): ナイス"],
    "cyrillic": ["[All] Иван (Yasuo): почему ты не помогаешь", "[Team] Саша (Lee Sin): идём на дракона",
                 "[All] Дима (Darius): лес где", "[Team] Олег (Ahri): сдаёмся", "[All] Миша (Jinx): отличная игра"],
}


def backgrounds():
    out = []
    for f in sorted(glob.glob(str(ROOT / "testset/frames/*.png")))[:20]:
        im = cv2.imread(f)
        h, w = im.shape[:2]
        out.append(im[int(h * 0.55):int(h * 0.75), int(w * 0.01):int(w * 0.33)])   # map behind the chat
    return out


def render(bg, text, font_file, px, pitch):
    """One chat line, light text with a dark outline, like the game's chat."""
    h = int(pitch * 1.4)
    canvas = cv2.resize(bg, (max(bg.shape[1], int(px * len(text) * 0.75) + 40), h))
    img = Image.fromarray(canvas[:, :, ::-1])
    d = ImageDraw.Draw(img)
    font = ImageFont.truetype(f"C:/Windows/Fonts/{font_file}", px)
    d.text((8, (h - px) // 2 - 1), text, font=font, fill=(235, 235, 235), stroke_width=max(1, px // 12),
           stroke_fill=(10, 10, 10))
    return np.asarray(img)[:, :, ::-1].copy()


def main():
    random.seed(1)
    bgs = backgrounds()
    print(f"{'script':10s} {'size':>5s} {'Latin model only':>17s} {'with its model':>15s} {'core-s/line':>12s}")
    for name, lines in LINES.items():
        for label, px, pitch in (("1080p", 13, 11), ("4K", 26, 22)):
            scale = min(4.0, max(1.0, 33.0 / pitch))
            res = {}
            for mode in ("latin", "own"):
                ocr.set_scripts([SCRIPT[name]] if mode == "own" and SCRIPT[name] else [])
                acc, cpu = [], 0.0
                for i, text in enumerate(lines):
                    img = render(random.choice(bgs), text, FONTS[name], px, pitch)
                    up = ocr.preprocess(img, scale)
                    c0 = time.process_time()
                    rows = ocr.assemble_lines(ocr.ocr_fragments(up, scale, 2), gap=10 * pitch)
                    cpu += time.process_time() - c0
                    got = max((r["text"] for r in rows), key=len, default="")
                    a, b = text.replace(" ", ""), got.replace(" ", "")
                    acc.append(1 - Levenshtein.distance(a, b) / len(a))
                    if mode == "own" and acc[-1] < 0.9:
                        print(f"     {label} miss: {text}  ->  {got}")
                res[mode] = (np.mean(acc), cpu / len(lines))
            print(f"{name:10s} {label:>5s} {res['latin'][0]:17.0%} {res['own'][0]:15.0%} {res['own'][1]:12.2f}")


if __name__ == "__main__":
    main()
