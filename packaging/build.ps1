# Builds release\LanguageDiff\LanguageDiff.exe (+ a .zip to hand out). Run from the lolchat folder:
#   powershell -ExecutionPolicy Bypass -File packaging\build.ps1
$ErrorActionPreference = "Stop"
$py = "..\.venv-build\Scripts\python.exe"     # slim venv: see packaging\README.md
# OCR models: RapidOCR downloads them on first use; fetch them into the build venv once so they get bundled
& $py -c "from app import ocr; ocr.get_ocr(2); [ocr.get_rec(s) for s in ocr.EXTRA_LANGS]"
& $py packaging\make_icon.py
& $py -m PyInstaller --noconfirm --clean --distpath release --workpath build packaging\lolchat.spec
Copy-Item packaging\READ_ME_FIRST.txt, LICENSE release\LanguageDiff\
Compress-Archive -Force release\LanguageDiff release\LanguageDiff.zip
