# LanguageDiff for developers

How it works, how to run and build it, and every setting. For what the app is and how to use it, see the
[README](../README.md).

## How it works

Screen pixels only: the app takes screenshots of the monitor with the Windows GDI (as OBS does) and reads them with OCR.
It never reads game memory, never injects anything, never sends keys or clicks, and never touches the League
process. Hotkeys use the standard Windows `RegisterHotKey` API, so no keyboard hook is installed.

1. **Find the chat** (`rust/crates/ld-vision/src/detect.rs`): the column of `mm:ss` timestamps, or, at the very start of a game, the
   "Type /help for a list of commands" line. Found again if the chat moves or resizes. Ctrl+Shift+R lets the user
   drag a rectangle around it instead; that is saved per resolution under `calibration` in `config.json` (delete
   the entry to go back to automatic).
2. **Read it** (`rust/crates/ld-vision/src/ocr.rs`, `rust/crates/ld-vision/src/pipeline.rs`): RapidOCR PP-OCRv5 on the CPU, Latin model always; Korean,
   Chinese + Japanese and Cyrillic models are optional (Settings → Languages) and used only on text the Latin
   model read poorly. Korean words are often skipped by the text detector in the game's font, so with one of
   these on, each message after "Name (Champion):" is also read as one strip.
3. **Sort the lines** (`rust/crates/ld-core/src/classify.rs`): player chat, enemy-spell pings, other pings and system lines. Only player
   chat and spell pings are used.
4. **Show each line once** (`rust/crates/ld-core/src/dedupe.rs`): typed chat is shown on its first clean read; a clearly better read
   later replaces it in place.
5. **Translate** (`rust/crates/ld-translate/src/online.rs`), tag the tone (`rust/crates/ld-core/src/tone.rs`), start timers (`rust/crates/ld-core/src/timers.rs`), draw the overlay
   (`rust/crates/ld-win/src/overlay.rs`). `rust/crates/ld-app/src/engine.rs` runs the loop on a background thread;
   the settings window is `rust/crates/ld-ui`.

Before and after a game, the League client's chat (champ select, party, post-game lobby) is read the same way
while the client is the active window (`rust/crates/ld-core/src/lobby.rs`).

The live app runs at below-normal priority on the last 4 logical CPUs (`rust/crates/ld-win/src/cpu.rs`) and OCRs only the newest 6
chat rows on most reads (the whole box every 12 s), so the game keeps the other cores.

## Translation

`translation.backend` is the list of services tried in order; default `["google", "azure", "deepl", "argos"]`
(`argos` is the offline translator). An AI translator with the user's own key (`ai_*` settings,
`rust/crates/ld-translate/src/ai.rs`) can be added to the list, and can write the chat summary after a game
(`rust/crates/ld-translate/src/summary.rs`).

| Backend | Keys | Free tier |
|---|---|---|
| Azure AI Translator | `azure_key`, `azure_region` (the resource's Location/Region, e.g. `eastus`; empty for a Global resource) | F0: 2M characters a month |
| DeepL | `deepl_api_key` (free keys end in `:fx`) | 1M characters, once |
| Google Cloud Translation | `google_api_key` | 500,000 characters a month |
| Offline | none: models picked in Settings → Translation | unlimited |

- A backend without a key is skipped. If one leaves a message untranslated (`porque`, `va yone`), the next one
  is tried. A bad key or used-up quota turns that backend off until restart (Google's 403, which it also gives for
  a short burst over its per-minute limit, only for 5 minutes); a network error or rate limit is retried after 60 s.
- Keys can also come from the environment: `DEEPL_API_KEY`, `AZURE_TRANSLATOR_KEY`, `AZURE_TRANSLATOR_REGION`,
  `GOOGLE_API_KEY`.
- Before translating, game slang and shorthand become what they mean: LATAM Spanish slang, Korean (`KO_SLANG`),
  Chinese callouts (666, 寄, 没闪), Brazilian shorthand (vc, vlw, blz: `PT_SLANG`), and every region's English
  shorthand (ss, oom, ks, int) and champion short names (cait, morde, j4: `CHAMP_SHORT`) (`rust/crates/ld-core/src/gamelex.rs`).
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
- Offline (`rust/crates/ld-translate/src/offline.rs`): an Opus-MT model for the exact pair, else the all-language
  M2M-100 418M (ONNX, pinned on Hugging Face, checked by SHA-256). The models get the line prepared like the
  online services do (slang spelled out); output that looks stuck or unchanged is dropped and the original is
  shown instead.
- Only typed player chat not already in the target language is sent online.

## Teamfight Tactics (early)

- TFT runs in its own Unreal window (class `UnrealWindow`, title "TFT" with spaces after it), found by going
  through the open windows (`rust/crates/ld-win/src/gamewin.rs`). The same window shows its lobby, so a game is
  told by its round tracker (top middle) or shop bar (bottom), each a long straight horizontal edge
  (`detect::tft_in_game_strips`), looked for every 2 s while TFT is in front; 20 s without both ends the game.
- Chat lines are `[All] Name: message` (no champion), stamped with the time of day (`LineTracker::wall_clock`).
  The chat box can be moved, so it is looked for on the whole left side; a wrapped row is joined when it starts
  where the timestamps start and sits about one line down (the typing box sits further). The overlay goes at the
  bottom left, under the trait list.

## Tone badges, tilt radar, phrase recap

- `rust/crates/ld-core/src/tone.rs`: keyword rules give each message Shotcall, Question or Flame (no Shotcall in all chat); a player
  with 3 flaming messages in 2 minutes, or 2 within 40 s the second worse, is Tilted for 3 minutes.
- `rust/crates/ld-core/src/phrases.rs`: words and phrases from the foreign chat, with hand-written notes for Korean, Chinese, Spanish,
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
cd rust
cargo build --release
```

`target\release\LanguageDiff.exe --replay <video> --start <s>` runs the real overlay on a recording.

## Build

- `rust\packaging\build_rust.ps1` builds `rust\release\LanguageDiff\` and the release zip. The build never
  contains `config.json`, logs or keys, and it checks the program for local user paths.
- `LanguageDiff.exe` in the main folder is a small launcher (`launcher/Launcher.cs`): it downloads the release zip
  from GitHub over HTTPS, checks its SHA-256, unpacks it into `%LOCALAPPDATA%\LanguageDiff\app` and starts it.
  Rebuild it for each release with `launcher\build_launcher.ps1 -Tag <version> -Zip <the uploaded zip>`; it uses
  the C# compiler that comes with Windows.
- The version is in `rust/Cargo.toml` and `rust/crates/ld-core/src/version.rs`.

The log is `%APPDATA%\LanguageDiff\logs\debug.log` (5 MB × 4): OCR lines and their class, what was shown
(`SHOW`, corrected `FIX`) with the backend used, timers, dropped lines, chat detection, translation errors.
A hotkey another program already uses is logged as a warning there.

App texts: `rust/data/i18n.json` (Korean, Spanish, Portuguese, Japanese, Chinese; English is the key). Every
text the app shows goes through `t()` or `t_fmt()` in `rust/crates/ld-core/src/i18n.rs`.

The key guides' pictures are in `app/data/guide/<language>/<service>_<step>.png`: the real pages in each of the app's
languages, with red frames drawn on the page before the picture is taken. The buttons named in the guide's text are the
ones in the pictures. To see every guide in every language without opening the app:
`cargo run --release -p ld-ui --example guide -- <folder>`.

Report a problem sends the description, Windows/screen info and, if the user agrees, the newest log and the
settings with every key removed to `REPORT_URL` in `rust/crates/ld-core/src/version.rs`: a Cloudflare Worker in `report_relay/`
(setup in `report_relay/README.md`).

## Tests

- `cargo test --release` in `rust/` (each crate's `tests/` folder): the chat reader, timers, translation rules
  and game words, overlay pictures.
- `LD_TS=<test set folder> cargo test --release -p ld-vision --test eval_testset -- --ignored --nocapture`:
  accuracy of both chat readers on hand-verified chat lines from recorded games. The test set is not in the
  repository (it is full of other players' names and chat).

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
(`app/data/fonts/OFL-Pretendard.txt`); `rust/crates/ld-win/src/fonts.rs` loads it.
