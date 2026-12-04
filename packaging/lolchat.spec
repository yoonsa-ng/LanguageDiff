# PyInstaller spec: one-folder build of LanguageDiff. Build with packaging/build.ps1 (slim venv, no torch).
# Never bundles config.json or logs: each user's settings and API keys live in %APPDATA%\LanguageDiff.
from pathlib import Path
from PyInstaller.utils.hooks import collect_data_files, collect_dynamic_libs, collect_submodules
import rapidocr
import re

# name and version for the .exe's Windows file properties, from app/version.py
_v = (Path(SPECPATH).parent / "app" / "version.py").read_text(encoding="utf-8")
APP_NAME = re.search(r'APP_NAME = "(.+?)"', _v)[1]
VERSION = re.search(r'VERSION = "(.+?)"', _v)[1]
_nums = tuple(int(x) for x in VERSION.split(".")) + (0,) * (4 - len(VERSION.split(".")))
VERSION_FILE = Path(SPECPATH) / "version_info.txt"
VERSION_FILE.write_text(f"""VSVersionInfo(
  ffi=FixedFileInfo(filevers={_nums}, prodvers={_nums}),
  kids=[StringFileInfo([StringTable('040904B0', [
    StringStruct('ProductName', '{APP_NAME}'), StringStruct('FileDescription', '{APP_NAME}'),
    StringStruct('ProductVersion', '{VERSION}'), StringStruct('FileVersion', '{VERSION}'),
    StringStruct('OriginalFilename', 'LanguageDiff.exe')])]),
    VarFileInfo([VarStruct('Translation', [1033, 1200])])])
""", encoding="utf-8")

ROOT = Path(SPECPATH).parent
RO = Path(rapidocr.__file__).parent
MODELS = ["ch_PP-OCRv5_det_mobile.onnx", "latin_PP-OCRv5_rec_mobile.onnx", "korean_PP-OCRv5_rec_mobile.onnx",
          "ch_PP-OCRv5_rec_mobile.onnx", "eslav_PP-OCRv5_rec_mobile.onnx", "ch_ppocr_mobile_v2.0_cls_mobile.onnx"]

datas = [(str(ROOT / "app" / "data"), "app/data")]
datas += [d for d in collect_data_files("rapidocr") if "models" not in Path(d[0]).parts]
datas += [(str(RO / "models" / m), "rapidocr/models") for m in MODELS]
datas += collect_data_files("py3langid")
# offline translator engine (its 285 MB model is downloaded in the app on request)
datas += collect_data_files("sacremoses")
binaries = collect_dynamic_libs("ctranslate2")

a = Analysis(
    [str(ROOT / "lolchat.py")],
    pathex=[str(ROOT)],
    datas=datas,
    binaries=binaries,
    hiddenimports=collect_submodules("rapidocr") + ["py3langid.langid", "ctranslate2", "sacremoses", "sentencepiece",
                                                     "argostranslate.tokenizer", "argostranslate.apply_bpe"],
    excludes=["torch", "argostranslate.translate", "argostranslate.package", "stanza", "spacy", "matplotlib", "tkinter", "IPython", "pandas",
              "scipy", "PySide6.QtWebEngineCore", "PySide6.QtQml", "PySide6.QtQuick", "PySide6.Qt3DCore"],
)
# not used live: video decoding (only for --replay test runs), software OpenGL, Qt's own UI translations
DROP = ("opencv_videoio_ffmpeg", "opengl32sw", "PySide6/translations", "PySide6\translations")
a.binaries = [b for b in a.binaries if not any(d in b[0] for d in DROP)]
a.datas = [d for d in a.datas if not (any(x in d[0] for x in DROP) or d[0].endswith(".qm"))]
pyz = PYZ(a.pure)
exe = EXE(pyz, a.scripts, [], exclude_binaries=True, name="LanguageDiff", console=False,
          icon=str(ROOT / "packaging" / "icon.ico"), version=str(VERSION_FILE), upx=False)
coll = COLLECT(exe, a.binaries, a.datas, name="LanguageDiff", upx=False)
