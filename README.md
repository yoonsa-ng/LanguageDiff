<p align="center"><img src="assets/logo_artwork.webp" alt="LanguageDiff logo" width="256"></p>

# LanguageDiff — League of Legends chat translator + enemy cooldown timers

## Download

**Run `LanguageDiff.exe` in this folder** (next to this README): download this repository (green **Code** button →
**Download ZIP**, then unzip it) or clone it, and double-click `LanguageDiff.exe`. No Python or install needed.

The first time, it downloads the app itself once from this repository's
[Releases](https://github.com/yoonsa-ng/LanguageDiff/releases/latest) (about 180 MB: its own Python, OCR models
and window; too big to keep in the code), checks the file's SHA-256, and unpacks it into
`%LOCALAPPDATA%\LanguageDiff\app`. After that it opens straight away. Its window opens: pick your language, add a
free translation key (the window has a step-by-step guide), and play. (Or take the zip from Releases yourself:
unzip it and run the `LanguageDiff.exe` inside.)

The exe is not code-signed yet, so Windows SmartScreen may warn the first time: **More info → Run anyway**.

**In a game** (player names blurred): League's own chat on the left, and LanguageDiff's overlay just under it
with the Spanish messages in English. Each translation has the original message in small grey text underneath.

<p align="center"><img src="assets/example_game.jpg" alt="A League of Legends game with the LanguageDiff overlay under the chat" width="860"></p>

Closer: chat in several languages shown in English with enemy cooldown timers on top, and the overlay set to
translate into Spanish instead:

<p align="center">
  <img src="assets/example_overlay_en.png" alt="Overlay: chat in several languages translated into English" width="420">
  <img src="assets/example_overlay_es.png" alt="Overlay: chat translated into Spanish" width="420">
</p>

**The app's window:**

<p align="center">
  <img src="assets/screenshot_languages.png" alt="LanguageDiff window: Languages tab" width="420">
  <img src="assets/screenshot_translation.png" alt="LanguageDiff window: Translation tab" width="420">
</p>

## What it does

A small always-on-top overlay for League of Legends. It does two things:
* It reads the in-game chat from the screen and translates players' messages from whatever language they write in
  into the language you choose. Messages already in your language are shown as they are.
* It times enemy Flash, ultimates and other summoner spells when a teammate pings "X used Flash".
* Before and after a game it reads the League client's chat the same way (champ select, party and post-game
  lobby: role-swap requests, dodge threats, one-tricks), while the client is the active window (`app/lobby.py`;
  setting `translation.lobby_chat`).
* Each message gets a small badge for what it is for — Shotcall, Question or Flame — and every message is
  translated in full, flaming included. A player whose messages keep getting angrier gets
  [Tilted] for a few minutes (`app/tone.py`, keyword rules; settings `translation.tone_badges`,
  `tilt_radar`).
* After each game, a recap of up to 5 words and phrases from the foreign chat, to learn the language: how it
  sounds, word by word, what it means, a grammar or origin note, and the sentence from your game with its
  translation. Hand-written notes for Korean, Chinese, Spanish, Portuguese and English (everyday words,
  grammar patterns, chat slang: `app/data/phrase_notes.json`), plus the other words that came up most. A
  phrase leaves the recap once you have seen it 10 times (`%APPDATA%\LanguageDiff\phrasebook.json`). Tray:
  "Last game's phrases" (`app/phrases.py`; setting `translation.phrase_recap`).

**Screen pixels only.** The app takes screenshots of your monitor (`mss`, the same way OBS or Translumo capture the screen) and reads them with OCR.
* It never reads game memory and never injects anything into the game.
* It never sends keys or clicks, and never touches the League process.
* Its hotkeys use the standard Windows `RegisterHotKey` API, so no keyboard hook is installed.

## Run it
1. Set League to **Borderless** (Settings → Video → Window Mode).
2. Start **`LanguageDiff.exe`** (in this folder: see [Download](#download)). Its window opens; minimise it while you play.
3. Play. The overlay finds the chat by itself the first time chat text is on screen: it looks for the column of `mm:ss` timestamps,
   or, right at the start of a game, the "Type /help for a list of commands" line (confirmed by the timestamps once they appear).

**The app's window is the app**: it opens at start (languages, app language, translation
keys with Test buttons and service order, overlay look, timers, hotkeys, performance, Report a problem). Minimise it
while playing; **closing it quits the app and removes the overlay**. Saved settings apply at once, no restart. The
**tray icon** (the logo) reopens the window; right-click it for show/hide, pause, move, find/mark the
chat box, Report a problem and Quit.

**App language** (Settings → Languages): English, 한국어, Español, Português, 日本語, 简体中文, or the Windows language.
Texts live in `app/i18n_strings.py`; `python tools/check_i18n.py` lists any text missing a translation.

**Report a problem** opens a form: the user describes the problem (optionally adds their email) and presses
**Send**. The report (Windows/screen info, and if they agree the newest log and the settings with every key removed)
goes to `REPORT_URL` in `app/version.py`, a Cloudflare Worker in `report_relay/` that emails it to you; setup in
`report_relay/README.md`. If sending fails, **Save to Desktop instead…** saves the zip to email to `SUPPORT`.

**Overlay only in games** (Settings → Overlay, on by default): the overlay hides while no League game window is
open and comes back when one opens (also when Alt+Tabbed out of a running game). It always shows while being moved.

**Run from source (developers):** `python -m venv .venv`, `.venv\Scripts\pip install -r requirements.txt`, then
`.venv\Scripts\pythonw.exe lolchat.py` (the same app and window as the exe). Offline translation models (the all-language M2M-100, 468 MB, and/or single-language packs, 60–270 MB each) download from Settings → Translation.

## Hotkeys (change them in Settings → Hotkeys)
They don't work while League is the active window (the game keeps the keyboard): Alt+Tab out first.

| Keys | Action |
|---|---|
| **Ctrl+Shift+O** | Show / hide the overlay |
| **Ctrl+Shift+P** | Pause / resume reading |
| **Ctrl+Shift+R** | Recalibrate: drag a rectangle around the chat box |
| **Ctrl+Shift+L** | Move mode: drag the overlay, press again to lock it (click-through again) |
| **Ctrl+Shift+Q** | Quit |

If a combination is already used by another program, the app writes a warning to `logs/debug.log`. Ctrl+Shift+M and Ctrl+Shift+U are taken on this PC, which is why move mode is Ctrl+Shift+L.

## Calibration
* **Automatic (default).** The chat is found from its timestamp column. It is found again if the chat moves or resizes: when text is visible but no chat lines can be read for a while.
* **Manual.** Press **Ctrl+Shift+R** while chat is visible.
  1. A screenshot appears.
  2. Drag a rectangle around all the chat lines. Esc cancels.
  3. The rectangle is saved **per resolution** in `config.json` under `calibration`, and from then on the chat is searched only inside it.
* To go back to automatic, delete that entry from `config.json`.

## What the overlay shows
* **Timers** at the top, soonest first, in the form `Champion — Spell — m:ss`. A timer flashes green at zero, then disappears. A second ping for a spell that is already timing is ignored.
  * Timers use base values with no haste: Flash 300 s, Smite 90 s (one charge); other summoners from Data Dragon (Teleport 300 s).
  * Ultimates use the cooldown of the enemy's ult rank (`R1`/`R2`/`R3`, ranks at levels 6/11/16):
    * **From the Tab scoreboard:** whenever you hold Tab, the app reads every enemy's level from the scoreboard (the number on each champion portrait) and remembers it. A ping then uses the last level seen, carried forward by the usual levelling pace. Which portrait is which champion is found by comparing it with the champion's icon; skins and transformed forms (e.g. Kayn) can look too different, and then the estimate below is used. Turn off with `timers.scoreboard_levels`.
    * **Estimated** (shown with a `?`, e.g. `R2?`) when no level was seen: from the ping's game time, rank 2 from about 15:30 (level 11), rank 3 from about 28:00 (level 16), for a laner. A support or a fed/behind enemy can be a rank off.
    * Values from Data Dragon (`app/data/cooldowns.json`; portraits: `app/data/champ_icons.npz`, built by `tools/build_icons.py`).
  * Ults under 20 s get no timer, because they are toggles, form swaps or ammo: Elise, Jayce, Nidalee, Udyr, Teemo, Corki and others. Shyvana's R also gets none.
  * A blurry enemy name is matched first against the enemy champions already read cleanly in this game, e.g. `Lax` → Lux.
  * Change a value under `timers.overrides`, e.g. `{"Teleport": 360}`. To time only some spells, set `timers.spells` to e.g. `["Flash", "R"]`.
* **Chat**, newest at the bottom: `[All]` and `[Team]` player messages, translated into your language, with the original shown small underneath (`translation.show_original`). Pings, kills and system lines are never shown. Lines fade after `overlay.line_seconds` seconds; `0` keeps them until newer lines push them out (`overlay.max_lines` are kept).
* **Position.** The overlay sits just above the game's chat box until you move it (Ctrl+Shift+L). After that, your position is kept (`overlay.x/y`, the bottom-left corner).
* The overlay is hidden from screen capture (`overlay.hide_from_capture`). This keeps the app from reading its own text, and also keeps the overlay out of Outplayed/OBS recordings. Set it to `false` if you want the overlay in your recordings.

## Languages
* **Translate into:** English, Spanish, Portuguese, French, German, Italian, Polish, Turkish, Russian, Korean,
  Japanese, Chinese (simplified/traditional), Vietnamese (Settings → Languages). Messages already in that language
  are shown as they are. Chat in any other language is translated; the chat languages the app can read are below.
  (One detail: Spanish into a language other than English goes through English, as DeepL reads slangy Spanish best that way.)
* **Chat languages to read:** Latin script is always on. Korean, Chinese + Japanese and Russian/Cyrillic each add
  a second reading model, used only on text the Latin model read poorly. The text detector often skips Korean words
  in the game's font, so with one of these on, each message after "Name (Champion):" is also read as one strip
  (`ocr._strip_read`). A line shown with missing text is replaced when a later frame reads more of it
  (`dedupe.LineTracker._more_text`).
* Chat **timestamps must be on** in League (the app finds chat lines by them). Cooldown timers need the English client.
* Not done yet: chat without timestamps (the Korean client's default), timers from non-English clients.

## Sharing it: the Windows app
`packaging/build.ps1` builds `release\LanguageDiff.zip` (~145 MB): unzip, run `LanguageDiff.exe`, no
Python needed. Each person adds their own DeepL/Azure key; the build never contains `config.json` or keys. The
packaged app keeps its settings in `%APPDATA%\LanguageDiff`. Details: `packaging/README.md`.

## Translation
`translation.backend` is a list of backends tried in order. The default is `["azure", "deepl", "argos"]` (Azure first: its free tier renews 2 million characters every month; DeepL's free plan is a one-time 1,000,000); `"google"` can also be added.
* A backend with no key is skipped.
* If a backend leaves a message untranslated (`porque`, `va yone`), the next one is tried.
* **Argos is offline** and is always the last resort. It uses Argos Translate language packs the user picks in
  Settings → Translation (`app/offline.py`). Always direct, never through English: an Argos pack for the exact
  pair (any language ↔ English, Portuguese ↔ Spanish), else the all-language model M2M-100 418M (MIT, CTranslate2
  int8 copy pinned on Hugging Face, checked by SHA-256). M2M is preferred for Russian and Japanese and is the only
  route for Korean (Argos's Korean packs were mostly nonsense on game chat). Korean game slang is swapped for the
  English terms first (`KO_SLANG` in `translate.py`, also used for the online services); Spanish gets its slang
  handling. Chinese callouts (666, 寄, 没闪, 推) and the English shorthand of every region (ss, oom, mb, ff) become
  what they mean (`gamelex.py`), and champion and item names in Korean, Chinese, Japanese and Russian — the game's
  own localized names (`data/lexicon.json`, from Data Dragon by `tools/build_lexicon.py`) and common nicknames
  (리신, 존야, 瞎子, 中亚 ...) — become the English game names before translating ("盲僧" is Lee Sin, not
  "Blind Monk"). Output that looks stuck or unchanged is dropped (the original is shown instead).

| Backend | Config keys | Free tier |
|---|---|---|
| DeepL | `deepl_api_key` (free keys end in `:fx`) | one-time 1M chars |
| Azure AI Translator | `azure_key` and `azure_region` (the resource's *Location/Region*, e.g. `eastus`; leave empty for a "global" resource) | F0: 2M chars/month |
| Google | `google_api_key` | paid |
| Argos | none (offline language packs) | unlimited |

Error handling:
* **A bad key or used-up quota** switches that backend off until the app restarts, and the next backend takes over.
* **A network error or rate limit** is retried after 60 s.

Keys can also come from environment variables: `DEEPL_API_KEY`, `AZURE_TRANSLATOR_KEY`, `AZURE_TRANSLATOR_REGION`, `GOOGLE_API_KEY`.

Only typed player chat that is not already in your language is sent to an online service. Pings, system lines and
chat the app recognises (on your PC) as already in your language never leave it.

**Keep `config.json` private**: it contains your API keys.

### Getting an Azure Translator F0 key
1. In the Azure portal: **Create a resource** → **Translator**.
2. Pick a region (e.g. East US), set **Pricing tier = Free F0**, then create it.
3. Open the resource → **Keys and Endpoint**. Copy **KEY 1** into `azure_key` and **Location/Region** into `azure_region`.
   Shortcut: click the copy icon next to KEY 1, then run `..\.venv\Scripts\python.exe tools\set_azure_key.py eastus`. It saves the key from the clipboard without printing it, then tests three translations.

This PC's resource: `lolchat-tr-7k2q` (Free F0, East US, resource group `lolchat-rg`, Default Directory).

## Debug log
`logs/debug.log` (rotating, 5 MB × 4) records:
* every OCR'd line, raw OCR text vs. final class (`OCR raw=... -> player|ping_spell|ping|system|other`)
* what was shown (`SHOW` original => translation, and the backend used). Typed chat is shown on its first clean read; if a clearly better read follows, the line is corrected in place (`FIX`)
* timers started or ignored (`TIMER`), dropped lines (`DROP`), chat-region detections, and translation errors

Turn the per-frame OCR lines off with `"debug_log": false`.

## Config reference (`config.json`)
| Key | Meaning |
|---|---|
| `capture.monitor` | Which monitor to capture (1 = primary) |
| `capture.fps` | Chat reads per second (default 2) |
| `capture.ocr_threads` | CPU threads for OCR (default 2). The live app also runs at below-normal priority on only the last 4 logical CPUs (`app/cpu.py`), and OCRs only the newest 6 chat rows on most reads (the whole box every 12 s), so the game keeps the other cores |
| `overlay.width`, `max_lines`, `opacity`, `font_size`, `line_seconds` | Overlay look and timing |
| `hotkeys.*` | e.g. `"ctrl+shift+o"`, `"alt+f9"` |

## Tests and benchmark (`testset/`)
* `python tools/eval.py`: accuracy on 308 hand-verified chat lines from 30 frames of your recordings. Reports detection, OCR, 3-class classification, timers and false positives.
* `python tools/sim_live.py <video> <start> <seconds>`: replays a recording through the full pipeline.
* `python lolchat.py --replay <video> --start <s>`: runs the real overlay on a recording.
* Unit tests: `tools/test_dedupe.py`, `tools/test_timers.py`, `tools/test_calibration.py`, `tools/test_4k.py` (7680×2160 screen).
* `python tools/phase4_pings.py`: every "used" ping in the 49 mined games through the timer parser.
* Reports: `testset/PHASE1_REPORT.md`, `PHASE2_REPORT.md`, `PHASE3_REPORT.md`, `PHASE4_REPORT.md`.

## Files
| Path | Purpose |
|---|---|
| `LanguageDiff.exe`, `launcher/` | The launcher: downloads the release once, then starts it (`launcher/build_launcher.ps1` rebuilds it for each release) |
| `lolchat.py` | App entry point (what the released app runs) |
| `app/capture.py` | Screen capture (`mss`), plus recording replay for testing |
| `app/detect.py` | Chat auto-detection |
| `app/ocr.py` | RapidOCR PP-OCRv5, Latin model, CPU |
| `app/pipeline.py` | Frame → lines |
| `app/classify.py` | Player chat / enemy-spell ping / drop |
| `app/dedupe.py` | Each line shown once |
| `app/translate.py` | DeepL / Google / Argos |
| `app/timers.py` | Cooldowns |
| `app/overlay.py`, `app/hotkeys.py`, `app/engine.py`, `app/config.py` | Overlay window, hotkeys, background loop, config |
| `app/data/cooldowns.json`, `app/data/names.json` | Riot Data Dragon 16.23.1 data. Rebuild with `tools/build_cooldowns.py` and `tools/build_names.py` after a patch |
