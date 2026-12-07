# LanguageDiff for developers

How it works, how to run and build it, and every setting. For what the app is and how to use it, see the
[README](../README.md).

## How it works

Screen pixels only: the app takes screenshots of the monitor with `mss` (as OBS does) and reads them with OCR.
It never reads game memory, never injects anything, never sends keys or clicks, and never touches the League
process. Hotkeys use the standard Windows `RegisterHotKey` API, so no keyboard hook is installed.

1. **Find the chat** (`app/detect.py`): the column of `mm:ss` timestamps, or, at the very start of a game, the
   "Type /help for a list of commands" line. Found again if the chat moves or resizes. Ctrl+Shift+R lets the user
   drag a rectangle around it instead; that is saved per resolution under `calibration` in `config.json` (delete
   the entry to go back to automatic).
2. **Read it** (`app/ocr.py`, `app/pipeline.py`): RapidOCR PP-OCRv5 on the CPU, Latin model always; Korean,
   Chinese + Japanese and Cyrillic models are optional (Settings → Languages) and used only on text the Latin
   model read poorly. Korean words are often skipped by the text detector in the game's font, so with one of
   these on, each message after "Name (Champion):" is also read as one strip (`ocr._strip_read`).
3. **Sort the lines** (`app/classify.py`): player chat, enemy-spell pings, other pings and system lines. Only player
   chat and spell pings are used.
4. **Show each line once** (`app/dedupe.py`): typed chat is shown on its first clean read; a clearly better read
   later replaces it in place (`LineTracker._more_text`).
5. **Translate** (`app/translate.py`), tag the tone (`app/tone.py`), start timers (`app/timers.py`), draw the overlay
   (`app/overlay.py`). `app/engine.py` runs the loop on a background thread.

Before and after a game, the League client's chat (champ select, party, post-game lobby) is read the same way
while the client is the active window (`app/lobby.py`).

The live app runs at below-normal priority on the last 4 logical CPUs (`app/cpu.py`) and OCRs only the newest 6
chat rows on most reads (the whole box every 12 s), so the game keeps the other cores.

## Translation

`translation.backend` is the list of services tried in order; default `["azure", "deepl", "argos"]`.

| Backend | Keys | Free tier |
|---|---|---|
| Azure AI Translator | `azure_key`, `azure_region` (the resource's Location/Region, e.g. `eastus`; empty for a Global resource) | F0: 2M characters a month |
| DeepL | `deepl_api_key` (free keys end in `:fx`) | 1M characters, once |
| Google | `google_api_key` | paid |
| Argos (offline) | none: language packs picked in Settings → Translation | unlimited |

- A backend without a key is skipped. If one leaves a message untranslated (`porque`, `va yone`), the next one
  is tried. A bad key or used-up quota turns that backend off until restart; a network error or rate limit is
  retried after 60 s.
- Keys can also come from the environment: `DEEPL_API_KEY`, `AZURE_TRANSLATOR_KEY`, `AZURE_TRANSLATOR_REGION`,
  `GOOGLE_API_KEY`.
- Before translating, game slang and shorthand become what they mean: LATAM Spanish slang, Korean (`KO_SLANG`),
  Chinese callouts (666, 寄, 没闪), Brazilian shorthand (vc, vlw, blz: `PT_SLANG`), and every region's English
  shorthand (ss, oom, ks, int) and champion short names (cait, morde, j4: `CHAMP_SHORT`) (`app/gamelex.py`).
  The English terms were checked against the League of Legends Wiki's
  [Terminology](https://wiki.leagueoflegends.com/en-us/Terminology) page; the meanings are our own (the wiki is
  CC BY-SA, so nothing is copied from it). Short names that are also everyday Spanish or Portuguese words
  (mal, dar, sera, mundo, leo) are left out. Korean terms were checked against Namu Wiki's LoL terminology and
  slang pages, Japanese ones (`JA_SLANG`: ドラ, フラなし, 砂時計, 乙, www) against esports.net's Japanese glossary;
  in both cases the meanings are our own.
  Champion and item names in Korean, Chinese, Japanese and Russian, the game's own localized names
  (`app/data/lexicon.json`, from Data Dragon by `tools/build_lexicon.py`) and common nicknames (리신, 존야, 瞎子),
  become the English names ("盲僧" is Lee Sin, not "Blind Monk").
- Champion names are kept as they are by the online services (Azure's dynamic dictionary, DeepL's ignored
  tags): "con la senna" is "with Senna", not "with the Seine".
- Spanish into a language other than English goes through English (the slang handling is tuned for that).
- Offline (`app/offline.py`): an Argos pack for the exact pair, else the all-language M2M-100 418M (MIT,
  CTranslate2 int8 copy pinned on Hugging Face, checked by SHA-256), which is also the only route for Korean.
  Output that looks stuck or unchanged is dropped and the original is shown instead.
- Only typed player chat not already in the target language is sent online.

## Tone badges, tilt radar, phrase recap

- `app/tone.py`: keyword rules give each message Shotcall, Question or Flame (no Shotcall in all chat); a player
  with 3 flaming messages in 2 minutes, or 2 within 40 s the second worse, is Tilted for 3 minutes.
- `app/phrases.py`: words and phrases from the foreign chat, with hand-written notes for Korean, Chinese, Spanish,
  Portuguese and English (`app/data/phrase_notes.json`) plus the slang dictionaries. After each game up to 5 cards;
  a phrase leaves once seen 10 times or marked known. Stored in `%APPDATA%\LanguageDiff\phrasebook.json`.

## Enemy cooldown timers

- A teammate's "X used Flash" ping starts `Champion — Spell — m:ss`; a second ping for a running timer is ignored.
  A blurry name is matched against enemy champions already read cleanly (`Lax` → Lux).
- Base values, no haste: Flash 300 s, Smite 90 s, other summoners from Data Dragon.
- Ultimates use the enemy's ult rank. Holding Tab lets the app read every enemy's level from the scoreboard
  portraits (matched to `app/data/champ_icons.npz`, built by `tools/build_icons.py`); without that, the rank is
  estimated from game time and shown with `?` (`R2?`). Ults under 20 s (toggles, form swaps) get no timer.
- Data: `app/data/cooldowns.json`, `app/data/names.json` (Riot Data Dragon; rebuild after a patch with
  `tools/build_cooldowns.py` and `tools/build_names.py`).
- `timers.overrides` (e.g. `{"Teleport": 360}`) and `timers.spells` (e.g. `["Flash", "R"]`).

## Run from source

```
python -m venv .venv
.venv\Scripts\pip install -r requirements.txt
.venv\Scripts\pythonw.exe lolchat.py
```

`lolchat.py --replay <video> --start <s>` runs the real overlay on a recording.

## Build

- `packaging/build.ps1` builds `release\LanguageDiff\` and `release\LanguageDiff.zip` with PyInstaller from a slim
  venv (see `packaging/README.md`). The build never contains `config.json`, logs or keys.
- `LanguageDiff.exe` in the main folder is a small launcher (`launcher/Launcher.cs`): it downloads the release zip
  once, checks its SHA-256, unpacks it into `%LOCALAPPDATA%\LanguageDiff\app` and starts it. Rebuild it for each
  release with `launcher\build_launcher.ps1 -Tag <version> -Zip <the uploaded zip>`; it uses the C# compiler that
  comes with Windows.
- The version is `VERSION` in `app/version.py`.

## Settings (`config.json`)

Everything is in the settings window; the file is `%APPDATA%\LanguageDiff\config.json` for the packaged app.

| Key | Meaning |
|---|---|
| `capture.monitor`, `capture.fps`, `capture.ocr_threads` | Which monitor, reads per second (2), OCR threads (2) |
| `overlay.width`, `max_lines`, `opacity`, `font_size`, `line_seconds` | Overlay look; lines fade after `line_seconds` (0: never) |
| `overlay.hide_from_capture` | Keep the overlay out of screenshots and recordings (also stops the app reading its own text) |
| `overlay.only_in_game`, `clear_after_game` | Hide the overlay without a game; empty it after one |
| `translation.show_original`, `lobby_chat`, `tone_badges`, `tilt_radar`, `phrase_recap` | The features above |
| `timers.scoreboard_levels` | Read enemy levels from the Tab scoreboard |
| `hotkeys.*` | e.g. `"ctrl+shift+o"`, `"alt+f9"` |
| `debug_log` | Log every OCR'd line (off: only what was shown) |

The log is `%APPDATA%\LanguageDiff\logs\debug.log` (5 MB × 4): OCR lines and their class, what was shown
(`SHOW`, corrected `FIX`) with the backend used, timers, dropped lines, chat detection, translation errors.
A hotkey another program already uses is logged as a warning there.

App texts: `app/i18n_strings.py` (English, Korean, Spanish, Portuguese, Japanese, Chinese);
`python tools/check_i18n.py` lists any text missing a translation.

Report a problem sends the description, Windows/screen info and, if the user agrees, the newest log and the
settings with every key removed to `REPORT_URL` in `app/version.py`: a Cloudflare Worker in `report_relay/`
(setup in `report_relay/README.md`).

## Tests

- `tools/test_dedupe.py`, `tools/test_timers.py`, `tools/test_calibration.py`, `tools/test_lobby.py`, `tools/test_4k.py` (a 7680×2160
  screen), `tools/test_scripts.py` (Korean, Chinese, Japanese, Cyrillic reading).
- `tools/eval.py`: accuracy on hand-verified chat lines from recorded games (detection, OCR, classes, timers).
  The recordings are not in the repository (they are full of other players' names and chat).
- `tools/sim_live.py <video> <start> <seconds>`: a recording through the whole pipeline.

## README pictures

Made-up, friendly chat only, with no real player names and no keys in view.

- Overlay: `LD_PICS_IN=<lines.json> LD_PICS_OUT=<out.png> cargo test --release -p ld-win --test overlay_snapshot
  readme_overlay_picture -- --ignored` (lines with `ts`, `name`, `champ`, `scope`, `orig`, `text`; translate them
  first with the `bench_services` test). Timer box: `LD_SNAP_TIMERS=<out.png>`, test `timer_box_snapshot`.
- Window: run a copy of the app with its own `config.json` (fake keys). `LD_SETTINGS_TAB=translation` opens a tab,
  `LD_DEMO_SUMMARY=<file>` shows that text as the last game's chat summary, and `LD_DEMO_RECAP=1` opens the last
  game's recap. `LD_BOOK=<phrasebook.json>` with the ignored test `readme_phrase_book` makes a phrase book to show.

## Fonts

Latin text is Segoe UI (Windows). Korean is drawn in [Pretendard](https://github.com/orioncactus/pretendard)
v1.3.9 (Regular, SemiBold, Bold), bundled in `app/data/fonts` under the SIL Open Font License 1.1
(`app/data/fonts/OFL-Pretendard.txt`); `app/fonts.py` registers it at start.
