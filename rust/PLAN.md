# LanguageDiff Rust Port Plan (`rust/`)

> The port is done: the Python app (`app/*.py`, `lolchat.py`) was removed after 0.5.0 and is in the git history.

This document plans the full port of **LanguageDiff** (reference: Python v0.1.4 in `app/` and `lolchat.py`) to a standalone Rust Cargo workspace under `rust/`. The Python codebase, release scripts, and `app/data/` assets remain untouched.

---

## Non-Negotiable Constraints

1. **Screen pixels only.** Capture via Windows Desktop Duplication / Windows Graphics Capture (or GDI/DXGI monitor grab). Never open a handle to League, never read game memory, never inject, never send keys/clicks. Global hotkeys use `RegisterHotKey` only (no keyboard hooks).
2. **No AI/LLM APIs.** Only DeepL, Azure AI Translator, Google Translate (plain HTTPS, honest `User-Agent`), and offline Argos / M2M-100 CTranslate2 models.
3. **Private keys stay private.** Never read, log, print, commit, or embed `config.json`, `logs/`, `phrasebook.json`, recordings, or `testset/`. Bug reports strip all `key`/`token`/`secret`/`password` fields.
4. **Every config option has a GUI control** in the Settings window, translated into all 6 UI languages (`en`, `ko`, `es`, `pt`, `ja`, `zh`).
5. **Overlay invariants.** Always click-through (except explicit Move Mode), never takes focus/input (`WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT`), excluded from capture (`SetWindowDisplayAffinity` with `WDA_EXCLUDEFROMCAPTURE = 0x11` when `hide_from_capture` is true), and **fixed window size** (only rendered contents change).
6. **CPU friendliness.** Run at `BELOW_NORMAL_PRIORITY_CLASS` (`0x4000`) and pin affinity to the last 4 logical CPUs (when logical CPU count ≥ 8), re-checked every 3 s. ONNX Runtime sessions disable thread spinning (`session.intra_op.allow_spinning = 0`, `session.inter_op.allow_spinning = 0`).

---

## Cargo Workspace & Crate Layout

Splitting the workspace into focused crates keeps pure text logic fast to compile and test headlessly, isolates heavy native/Windows dependencies (`ort`, `windows`, `eframe`, `ct2rs`), and matches the 6 porting phases cleanly.

```text
rust/
├── Cargo.toml                  # Workspace manifest
├── PLAN.md                     # This plan
├── golden/
│   ├── make_golden.py          # Generates JSON golden fixtures from the Python reference
│   └── fixtures/               # Generated JSON fixtures (committed only if synthetic/clean)
├── data/
│   └── i18n.json               # Generated from app/i18n_strings.py (no hand-copying)
└── crates/
    ├── ld-core/                # Phase 1: Pure text, config, data loading, i18n, game logic
    ├── ld-translate/           # Phase 2 (+ Phase 5 feature): Online backends + offline CTranslate2
    ├── ld-vision/              # Phase 3: Screen/video capture, chat detect, PP-OCRv5 (ort), scoreboard, lobby OCR
    ├── ld-win/                 # Phase 4: Win32 overlay (tiny-skia + cosmic-text), calibration, hotkeys, tray, CPU/mutex, gamewin
    ├── ld-ui/                  # Phase 4: egui/eframe Settings, Key Guide, Phrase Recap, Report a Problem windows
    └── ld-app/                 # Phase 4–6: Binary entry point (LanguageDiff.exe), engine loop, CLI (--replay, etc.), logging
```

---

## Python → Rust Module Mapping

| Python Module | Rust Crate & Module | Key Dependencies & Implementation Notes |
|---|---|---|
| `app/version.py` | `ld-core::version` | Constants: `APP_NAME`, `APP_ID`, `VERSION = "0.1.4"`, `SUPPORT`, `REPORT_URL` |
| `app/paths.py` | `ld-core::paths` | `dirs` (`%APPDATA%\LanguageDiff` when packaged, repo root in dev); migrates legacy `LoLChatTranslator` dir; resolves `app/data/` |
| `app/config.py` | `ld-core::config` | `serde`, `serde_json`; deep-merge with `DEFAULTS`, `setup_done` migration, env-var key overrides (`DEEPL_API_KEY`, `AZURE_TRANSLATOR_KEY`, `AZURE_TRANSLATOR_REGION`, `GOOGLE_API_KEY`) |
| `app/languages.py` | `ld-core::languages` | `TARGETS` (14 languages + per-service codes), `READ` scripts (`latin`, `korean`, `cjk`, `cyrillic`) |
| `app/i18n.py`, `app/i18n_strings.py` | `ld-core::i18n` | Loads `rust/data/i18n.json` (exported from `app/i18n_strings.py`), `GetUserDefaultUILanguage` for `"auto"`, `{name}` placeholder formatting |
| `app/gamelex.py` | `ld-core::gamelex` | Reads `app/data/lexicon.json`; `fancy-regex` for look-behinds (`_ja_edge`, `_KO_PARTICLE`, `_ZH_ALONE_RX`, `_GEN_RX`, `_KEEP_RX`) |
| `app/langdetect.py` | `ld-core::langdetect` | Script regexes + `_PT_MARK`/`_PT_LAUGH` + `is_spanish` + **exact `py3langid` Naive Bayes classifier** (loads the ~4 MB `langid` NB model restricted to `LATIN_LANGS` for 100% golden-test parity) |
| `app/classify.py` | `ld-core::classify` | Reads `app/data/cooldowns.json` & `names.json`; `fancy-regex` for `TS`, `FIX`, `strip_stray`, etc.; `rapidfuzz` crate for `fuzz::ratio` / `partial_ratio`; `Roster` |
| `app/dedupe.py` | `ld-core::dedupe` | `LineTracker` with injectable monotonic clock, `rapidfuzz`, `_more_text`, `_other_ping`, scroll shift tracking, `fast_cls`/`urgent_cls`/`follow`/`max_fixes` |
| `app/tone.py` | `ld-core::tone` | `fancy-regex` for look-behinds (`(?<![\w'])`) and backreference (`(\w)\1{4,}` in `_heat`); `tag()` + `TiltRadar` |
| `app/timers.py` | `ld-core::timers` | Reads `app/data/cooldowns.json`; `level_at`, `r_rank`, `cooldown_of`, `Timers`, `spell_label`, `fmt` |
| `app/phrases.py` | `ld-core::phrases` | Reads `app/data/phrase_notes.json` + slang/nick dicts; `romanise_ko`, `PhraseBook`, `phrasebook.json` atomic save with copy fallback |
| `app/lobby.py` (logic) | `ld-core::lobby` | Row grouping, `_LINE`/`_SYSTEM`/`_OURS`, wrapped continuation joining, `LobbyChat` diffing (`rapidfuzz`) — testable headlessly on saved OCR fragments |
| `app/translate.py` (text) | `ld-core::prepare` | `is_spanish`, `normalise`, `postfix`, `KO_SLANG`, `jamo_message`, `ko_normalise`, `prepare`, `_looks_broken`, `_same` |
| `app/translate.py` (HTTP) | `ld-translate::online` | `ureq` (with persistent connection pooling / keep-alive), `serde_json`, `quick-xml`/escaping for DeepL `<x>` and Azure `<mstrans:dictionary>`, `User-Agent: LanguageDiff/1.0`, error backoff (`401/403/456` → off for session, other → 60 s), `keep_warm`, `deepl_usage` |
| `app/offline.py` | `ld-translate::offline` | Phase 5 (behind Cargo feature `offline`): `ct2rs` (CTranslate2) + SentencePiece/BPE tokenizer, pack metadata (`PACKS`, `M2M_FILES` with SHA-256 verification), `route()`, `download()` with progress/cancel, `remove()` |
| `app/capture.py` | `ld-vision::capture` | `ScreenSource` (DXGI Desktop Duplication via `windows` crate with GDI `BitBlt` fallback for monitor rects) + `VideoSource` (`ffmpeg`/`ffprobe` raw `bgr24` pipe for `--replay`) |
| `app/ocr.py` | `ld-vision::ocr` | `ort` (ONNX Runtime CPU, no spinning) + PP-OCRv5 Mobile ONNX models (det + Latin/Korean/CJK/Cyrillic rec + char dicts), DBNet box unclipping (`imageproc`/`geo`), `_second_read`, `_strip_read`, `preprocess`, `assemble_lines` |
| `app/detect.py` | `ld-vision::detect` | `ChatRegion`, tiled `_timestamps`, `_clock_time`, `find_column`, `is_help`, `_from_help`, `detect_chat`, `region_from_rect` |
| `app/pipeline.py` | `ld-vision::pipeline` | `text_color`, `same_color`, `read_chat`, `read_crop`, `_lines` |
| `app/scoreboard.py` | `ld-vision::scoreboard` | `ndarray` + `ndarray-npy` reading `app/data/champ_icons.npz`, Hough circles (`find_portraits`), `_team`, `_badge`, `_levels`, `_assign` bitmask DP, `Scoreboard` |
| `app/lobby.py` (Win32+OCR) | `ld-vision::lobby_win` | `client_rect` (`FindWindowW` on `RCLIENT` + `GetForegroundWindow` + `DwmGetWindowAttribute`), `chat_rect`, `read_lines` |
| `app/gamewin.py` | `ld-win::gamewin` | `game_open()`, `game_rect()` (`FindWindowW` on `RiotWindowClass`, `DwmGetWindowAttribute` frame bounds) |
| `app/cpu.py` | `ld-win::cpu` | `SetPriorityClass(BELOW_NORMAL_PRIORITY_CLASS)`, `SetProcessAffinityMask` to last 4 logical CPUs + background keeper thread |
| `app/hotkeys.py` | `ld-win::hotkeys` | `parse()`, dedicated Win32 message-loop thread with `RegisterHotKey`/`UnregisterHotKey` + `WM_HOTKEY` channel |
| `app/tray.py` | `ld-win::tray` | `tray-icon` + `muda`, loads `app/data/logo_ui.png` (greyscale when paused), live status & dynamic rebuild on language/hotkey change |
| `app/fonts.py` | `ld-win::fonts` | Loads `app/data/fonts/Pretendard-{Regular,SemiBold,Bold}.otf` + Windows `Segoe UI` into `cosmic-text` (`FontSystem`) and `egui` font definitions |
| `app/overlay.py` | `ld-win::overlay` | Native Win32 layered window (`UpdateLayeredWindow`), fixed height/width, `SetWindowDisplayAffinity`, `tiny-skia` + `cosmic-text` rendering (chat lines, original text, scope colors, tone/tilted badges, timers, move mode drag) + `CalibrationWindow` (full-screen screenshot drag-to-select) |
| `app/azure_regions.py` | `ld-ui::azure_regions` | Same region list & display labels |
| `app/settings_ui.py` | `ld-ui::settings` | `eframe`/`egui` tabbed settings window with every config option, live status bar, first-run banner, Recap tab, offline pack download UI, hotkey editor, all 6 UI languages |
| `app/key_guide.py` | `ld-ui::key_guide` | Step-by-step Azure & DeepL setup guide showing `app/data/guide/{azure_1,azure_2,deepl_1}.png` |
| `app/recap_ui.py` | `ld-ui::recap` | Post-game phrase recap cards ("I know this" toggle, spare card promotion, optional always-on-top until next game) |
| `app/bugreport.py`, `app/report_ui.py` | `ld-ui::report` + `ld-core::bugreport` | Strips all secret keys, zips `info.txt` + cleaned settings + newest `debug.log` (capped at 4 MB for send), saves to Desktop or POSTs JSON+base64 to `REPORT_URL` via `ureq` |
| `app/engine.py`, `lolchat.py` | `ld-app` | Single-instance mutex (`Local\lolchat-overlay`), CLI args (`--replay`, `--start`, `--quit-after`, `--snapshot`), rotating logger (`debug.log`, 5 MB × 4), background engine thread + `crossbeam-channel` to UI/overlay |

---

## Key Technical Risks & Mitigations

1. **Regex look-behinds & backreferences (`fancy-regex`).**
   - Python's `re` supports look-behind (`(?<![A-Za-z0-9])`, `(?<![가-힣])`, `_ja_edge`, `(?<![\w'])`) and backreferences (`(\w)\1{4,}`, `([a-záéíóúñ])\1{2,}`). Rust's `regex` crate does not.
   - **Mitigation:** Use `fancy-regex` for every pattern containing look-around or backreferences, and `regex` for plain patterns. Verify 100% behavioral match against the golden fixtures.
2. **Language detection parity (`py3langid`).**
   - `app/langdetect.py` uses `py3langid`'s Naive Bayes classifier restricted to `LATIN_LANGS` with probability thresholds `0.9` and `0.6`. A different detector (`whatlang`/`lingua`) would produce different `(lang, sure)` outputs on short game chat.
   - **Mitigation:** Implement the small (~150-line) `langid` Naive Bayes scorer in `ld-core::langdetect` reading the exact model parameters (or extract the `LATIN_LANGS`-pruned model table from `py3langid` into `rust/data/`), ensuring identical decisions and probabilities.
3. **RapidOCR PP-OCRv5 preprocessing & postprocessing.**
   - Exact OCR accuracy (99.4% on the Python benchmark) depends on matching RapidOCR's DBNet resize (`DET_MIN = 736`), ImageNet normalization, binary threshold + `pyclipper`/polygon unclipping, and CTC greedy decoding with the exact PP-OCRv5 character dictionaries.
   - **Mitigation:** Reuse the exact `.onnx` files and character dictionaries from RapidOCR's cache/package (bundled in the release zip for Latin+det, downloaded on demand for Korean/CJK/Cyrillic just like Python), and validate against Python on `tools/test_scripts.py`, `tools/test_4k.py`, and `tools/eval.py`.
4. **CTranslate2 (`ct2rs`) on Windows.**
   - Building `ct2rs` on Windows requires CMake + a C++ compiler (MSVC) and links the CTranslate2 C++ library (or prebuilt DLL).
   - **Mitigation:** Isolate offline translation behind a Cargo feature (`offline`) in `ld-translate` and implement it in **Phase 5**, after the full online app is working and tested.
5. **Toolchain prerequisite.**
   - Currently `rustc` / `cargo` are not installed on `PATH` (or in `%USERPROFILE%\.cargo\bin`). Before compiling Phase 1, the Rust toolchain (`rustup`, `x86_64-pc-windows-msvc`, and Visual Studio C++ Build Tools) must be installed.

---

## Phased Execution Plan

### Step 0 — Golden Test Harness (`rust/golden/make_golden.py`)
Before writing Rust code, create `rust/golden/make_golden.py` using the Python reference modules and test cases from `tools/test_dedupe.py`, `tools/test_timers.py`, `tools/test_lobby.py`, `tools/test_calibration.py`, `tools/test_4k.py`, and `tools/test_scripts.py`. It generates JSON fixtures under `rust/golden/fixtures/` covering:
- `prepare()` & `normalise()` & `postfix()` & `jamo_message()` across `es`, `ko`, `zh`, `ja`, `pt`, `ru`, `en`, `fr`, etc.
- `langdetect.detect()` across all scripts and edge cases (PT shorthand, Spanish slang, French/German, gaming English).
- `classify.canon()`, `classify.classify()`, `classify.Roster` sequences.
- `dedupe.LineTracker` multi-frame sequences (consensus, fast emit, in-place `_more_text` fixes, Korean upgrades, spam repeats, fading clock window).
- `tone.tag()` and `tone.TiltRadar` timelines.
- `timers.Timers`, `cooldown_of`, `level_at`, `r_rank`, `spell_label`, `fmt`.
- `phrases.PhraseBook` (`romanise_ko`, `add`, `finish`, `set_known`, mastery retirement, spare cards).
- `lobby.read_lines` (from saved OCR fragment lists) and `lobby.LobbyChat.new()` scroll-diffing sequences.
- `config.load` / `_merge` and `bugreport._clean` (verifying every secret key is stripped).
- Also export `app/i18n_strings.py` → `rust/data/i18n.json`.

### Phase 1 — Text & Game Logic (`ld-core`)
- Implement `version`, `paths`, `config`, `languages`, `i18n`, `gamelex`, `langdetect`, `prepare`, `classify`, `dedupe`, `tone`, `timers`, `phrases`, `lobby`, `bugreport` (key-stripping & zip creation).
- **Verification:** `cargo test -p ld-core` passes 100% of the golden fixtures from Step 0.

### Phase 2 — Online Translation Backends (`ld-translate`)
- Implement `Translator` with Azure AI Translator, DeepL (free `:fx` and pro), and Google Translate over `ureq` with keep-alive, honest `User-Agent`, champion-name protection markup (`<mstrans:dictionary>`, `<x>`), Spanish-via-English pivot for non-English targets, `SAME` detection, untranslated fallback, and exact HTTP error backoff (`401`/`403`/`456` → session disable; network/429/5xx → 60 s).
- **Verification:** Integration tests against a local mocked HTTP server (no real keys) verifying request payloads, headers, fallback order, error cooldowns, `keep_warm`, and `deepl_usage`.

### Phase 3 — Screen Capture, Detection, OCR & Scoreboard (`ld-vision`)
- Implement `ScreenSource` (DXGI/GDI) + `VideoSource` (`ffmpeg`/`ffprobe`), PP-OCRv5 `ort` engine (det + Latin + optional Korean/CJK/Cyrillic + `_second_read` + `_strip_read`), `detect_chat`, `pipeline::read_crop`, `scoreboard` (`champ_icons.npz` + Hough circles + `_assign` DP), and `lobby_win`.
- **Verification:** Run Rust OCR/detection on the same test images/recordings as `tools/test_scripts.py`, `tools/test_4k.py`, `tools/test_calibration.py`, and `tools/eval.py` (local only, never committed). Measure frame time and CPU usage vs Python.

### Phase 4 — Overlay, System Integration & Full GUI (`ld-win`, `ld-ui`, `ld-app`)
- Implement `ld-win`: Win32 layered click-through `Overlay` (`UpdateLayeredWindow`, `SetWindowDisplayAffinity`, fixed size, `tiny-skia` + `cosmic-text` with Segoe UI + Pretendard), `CalibrationWindow`, `Hotkeys` (`RegisterHotKey`), `Tray` (`tray-icon` + `muda`), `cpu` (priority + last-4-CPU affinity), `gamewin`.
- Implement `ld-ui`: `eframe`/`egui` Settings window (every config option with GUI control in all 6 languages), Key Guide (with `app/data/guide/*.png`), Recap window, and Report a Problem dialog.
- Implement `ld-app`: `Engine` background loop, single-instance mutex, rotating `debug.log`, `--replay` / `--start` / `--quit-after` / `--snapshot`.
- **Verification:** Live `--replay` smoke test, hotkey/tray/overlay/calibration checks, i18n completeness check across all 6 languages, CPU & frame time comparison vs Python.

### Phase 5 — Offline Translation (`ld-translate::offline`)
- Integrate `ct2rs` + SentencePiece/BPE tokenizers for Argos packs and M2M-100 418M (with SHA-256 verification and download/remove UI wired into Settings → Translation).
- If Windows native build friction with `ct2rs` is high, keep it cleanly behind `--features offline` and document the exact CMake/DLL setup.
- **Verification:** Offline translation tests on downloaded packs + M2M-100, verifying `route()`, `_looks_broken()`, and fallback behavior.

### Phase 6 — Packaging & Launcher
- Build release binary (`cargo build --release`) and bundle into `rust/release/LanguageDiff/` + `LanguageDiff.zip` containing `LanguageDiff.exe`, ONNX Runtime DLL, PP-OCRv5 det + Latin ONNX models, `app/data/` (fonts, guide, icons, JSONs), and `i18n.json` — **no Python**, smaller than the current ~185 MB zip, and zero keys/logs.
- Verify `launcher/Launcher.cs` works with the packaged zip layout (`LanguageDiff\LanguageDiff.exe`).
- **Verification:** Fresh-machine/clean-folder launch test, zip size & contents audit (confirming no `config.json`, logs, or keys), final CPU and frame-time benchmark vs Python v0.1.4.
