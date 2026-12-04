# Building the Windows app

One-time setup: a slim build venv next to the main one (no torch, so the app stays ~350 MB):

    C:\...\Python312\python.exe -m venv ..\.venv-build
    ..\.venv-build\Scripts\python.exe -m pip install pyinstaller PySide6-Essentials==6.12.1 rapidocr==3.10.0 onnxruntime==1.32.0 opencv-python-headless==5.1.0.95 numpy==2.5.5 mss==10.2.0 rapidfuzz==3.14.7 py3langid==0.4.0 ctranslate2==4.9.1 sacremoses==0.1.1 sentencepiece==0.2.3
    ..\.venv-build\Scripts\python.exe -m pip install --no-deps argostranslate==1.11.0

Build (from the lolchat folder):

    powershell -ExecutionPolicy Bypass -File packaging\build.ps1

Result: `release\LanguageDiff\LanguageDiff.exe` and `release\LanguageDiff.zip` to hand out.

* The build never contains config.json, logs or API keys. The packaged app keeps each user's settings in
  `%APPDATA%\LanguageDiff`.
* Bundled OCR models: detection, Latin, Korean, Chinese+Japanese, Cyrillic (~50 MB).
* Offline translator: the engine (CTranslate2, ~30 MB zipped) is included; its language packs (one per language
  pair, or the all-language M2M-100 model) are downloaded from the Settings window on request (app/offline.py). argostranslate is installed without its
  dependencies: torch/stanza are only for sentence splitting, not needed for one-line chat.
* Left out: video decoding (`--replay` only), Qt UI translations.
* The .exe is not code-signed, so Windows SmartScreen shows "Windows protected your PC" on first start:
  More info → Run anyway.
