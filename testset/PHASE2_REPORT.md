# Phase 2: offline pipeline on test frames, with measured accuracy

The pipeline is chat detection → OCR → classification → dedupe → translation → timers. It lives in `app/`, and the live app (Phase 3) will reuse it unchanged.

## Your decisions (applied)
* Timers start for **Flash, R and every other summoner spell**.
* **`[All]` chat is translated** as well as `[Team]`.
* **English lines are shown untranslated.**
* **Teleport uses the base 300 s.** Runes cannot be read from screen pixels: Cosmic Insight and Ionian Boots are never visible for enemies, not even on Tab. The value can be overridden in the config.

## Test set
| | frames | lines | player | ping_spell | dropped (ping/system) |
|---|---|---|---|---|---|
| Set 1 (`gt_manual.json`, mixed) | 18 | 183 | 16 | 17 | 150 |
| Set 2 (`gt_player.json`, typed-chat heavy, 6 new games) | 12 | 125 | 98 | 0 | 27 |
| **Total (hand-verified)** | **30** | **308** | **114** | **17** | **177** |

Every line was read off the frame by eye. Chat detection is benchmarked on the 30 frames whose chat rectangle was labelled independently of the detector. Set 2 is mostly Spanish slang, English and mixed lines.

## Results (`python tools/eval.py`, 3× upscale)
| Metric | Set 1 | Set 2 | **All** |
|---|---|---|---|
| Chat region auto-detected | 30/30 | – | **30/30** |
| Lines read (line recall) | 99.5 % | 100 % | **99.7 %** |
| Character accuracy (whole line) | 95.6 % | 96.7 % | **96.1 %** |
| 3-class accuracy (player / ping_spell / dropped) | 99.5 % | 99.2 % | **99.4 %** |
| Typed chat found (→ translate) | 16/16 | 97/98 | **113/114** |
| Typed-chat message character accuracy | 98.6 % | 95.1 % | **95.6 %** |
| Enemy-spell timers correct (champion + spell) | 16/17 | – | **16/17** |
| **False timers** | 0 | 0 | **0** |
| Lines wrongly sent to translation | 1 | 0 | **1** |
| Pings/system wrongly shown | 0 | 0 | **0** |

Speed on CPU (RX 9070 XT unused, ONNX Runtime CPU):
* Chat detection: about 0.6–1.1 s. It runs only at start, on recalibrate, and when the chat moves.
* Reading the chat: **about 0.6 s per frame** in the replays.

### How the numbers moved while iterating
| Step | 3-class | Timers | False "player" lines |
|---|---|---|---|
| First run (draft classifier, Set 1) | 94.0 % | 14/17 | 16 |
| OCR-tolerant classifier: stray colons, `(Tahm) Kench)`, `usea l Flash`, lost `R -` | 99.5 % | 16/17 | 4 |
| Strict typed-chat check (needs a valid champion in `( )` and a valid timestamp), `used !` fix | 99.4 % (both sets) | 16/17 | 1 |

Preprocessing variants tried, Set 1:

| Variant | Lines read | Characters | Note |
|---|---|---|---|
| 2× cubic | – | 82.6 % | small-chat frames only |
| **3× cubic** | 98.9 % | 95.5 % | **chosen** |
| 4× cubic | 98.4 % | 95.7 % | slower |
| colour isolation (text on black) | 55.7 % | – | rejected |
| sharpen / gamma / Lanczos | – | 76–82 % | small-chat frames only, all worse |

### Remaining errors (all of them)
* **1 missed timer.** `Master Yi used Flash` was read as `Masaes a used Flash` in a blurry video frame. `Miss Forrceme. used ! Flash` is now recovered as Miss Fortune.
* **1 missed typed line.** `09:37 … (Tristana): ...` has a message that is only dots, and OCR returned nothing for it.
* **1 line wrongly sent to translation**: a garbled, half-visible line at the top of the chat (`inistana used masn`). Live, the two-read consensus makes this rarer.
* **Small 2025 chat (9 px glyphs) reads at only about 83 % of characters.** Every line affected is a ping or system line, and all are still correctly dropped. The recordings are compressed H.264. Live capture with `mss` is lossless, so expect better OCR in game than on these recordings.

## Chat region auto-detection (`app/detect.py`)
* OCR the lower-left area once and keep the fragments that read as `mm:ss`.
* Find a vertical column of them with a regular line pitch. That gives the left edge, the bottom of the chat, the line pitch and the scale.
* No coordinates are hard-coded. Your games have the chat at x=32 or x=57 and a bottom between y=703 and y=858, and all were found.
* The crop always reaches 14 lines up plus one line below the newest line, for system lines that have no timestamp.

## Dedupe across frames (`app/dedupe.py`)
Each line is shown once by combining four rules:
1. **Matching:** the timestamp plus a fuzzy text match.
2. **Game clock:** new lines must carry the newest timestamp, which rejects old lines re-read badly as the chat scrolls or fades.
3. **Two-read consensus:** a line is shown once it has been read in two frames, using the best read ("q paso" beats "a paso"). Timer pings are shown at once.
4. **Same row:** a hard-to-read line at the same screen row is not counted as new, and the matching accounts for the chat scrolling.

Real repeated pings, where the same line appears twice in one frame, are kept.

Checks:
* `tools/test_dedupe.py` passes.
* `tools/sim_live.py` replays a recording through the whole pipeline at 1 frame per second. On 70 s and 90 s of real games, every chat line appeared **exactly once**, with no junk re-reads. Logs: `testset/eval/sim1.log`, `sim2.log`.

## Translation (`app/translate.py`)
* **Backend:** Argos es→en, local and offline. DeepL or Google are used if keys are in the config, and fall back to Argos on any error.
* **Language check:**
  * Only messages with real Spanish evidence are translated.
  * `gg`, `ggez`, `useless`, `great iq`, `jesus christ zoe` and champion names pass through untranslated.
  * On the test set, all 27 English or neutral typed messages were correctly left untranslated.
* **Before translation:**
  * ALL CAPS is lowered, and stretched letters are collapsed (`queeee` → `que`).
  * About 60 LATAM abbreviations are expanded (`q`, `xq`, `alv`, `wey`, `pto`, `osea`).
  * LoL verbs are mapped (`carreando` → carrying, `gankeo`), and champion names are protected.
  * Keyboard-smash and laughter are kept out of the model.
* **After translation:** mangled champion names are repaired (`Seraprine` → Seraphine), `ganar` becomes "win", and a broken output falls back to the original text.

**Quality, honestly:** I judged all 56 Spanish test messages by hand, and **36/56 (64 %) keep their meaning**. Full list: `testset/eval/translations_argos.txt`.

| Input | Argos output |
|---|---|
| quiere ganar y no ayuda | wants to win and doesn't help |
| una torre que ya estaba destruida 1 mnto despuesde baron | a tower that was already destroyed 1 minute after Baron |
| pero aurelio eres caca te estan carreando | but aurelius you're poop they're carrying you |
| cierra el pto hocico | Shut the fuck up. |
| q paso jg | What happened to jungle |
| NO LA HICE MUY BIEN JAJA | I didn't do it so well. jaja |
| me la pelas | ✗ That's how I feel. |
| pero pega como padrastro borracho | ✗ but pat as drunk stepfather |
| ni llegaba wey | ✗ and Güey came. |

Argos is a small general-purpose model and LATAM gaming slang is beyond it. **A free DeepL API key is the real fix**: 500k characters a month, roughly years of chat. It goes into the config, with automatic fallback to offline Argos. I would also show the original Spanish in small dim text under each translation, so a bad translation can still be read. That is on by default and can be switched off.

## Files
* `app/ocr.py`: RapidOCR (PP-OCRv5 det, Latin rec, ONNX CPU) and line assembly.
* `app/detect.py`: chat auto-detection.
* `app/pipeline.py`: frame → classified lines. Wrapped lines are joined only if the text colour continues.
* `app/classify.py`: classifier, using Data Dragon champions, summoners, ultimates, items and runes.
* `app/dedupe.py`, `app/translate.py`.
* `app/timers.py`: cooldown timers. Its logic is used in the replays; the overlay comes in Phase 4.
* `app/data/cooldowns.json`, `app/data/names.json`: Data Dragon 16.23.1.
* `tools/eval.py` (benchmark), `tools/sim_live.py` (replay a recording), `tools/test_dedupe.py`.
* `testset/gt_manual.json`, `testset/gt_player.json`, `testset/eval/*.json`: results.

## Next: Phase 3 (live app)
* `mss` capture of the game monitor in borderless mode. Nothing touches the game process.
* Frames are skipped while the chat area is unchanged, to save CPU.
* PySide6 overlay: always on top, click-through, semi-transparent, draggable via a hotkey toggle, newest line at the bottom.
* Hotkeys: toggle overlay, recalibrate, pause.
* Manual calibration (drag a rectangle), saved per resolution.
* `config.json` and a debug log of raw OCR vs. final classification.

## Update: DeepL added (translation backend)
* **Where the key lives:** your DeepL API Free key is in `config.json` (`translation.deepl_api_key`), with `backend: "deepl"`.
  * The `DEEPL_API_KEY` environment variable overrides the file.
  * The key is only on this PC. Don't share `config.json`.
* **What is sent:**
  * Only Spanish typed-chat messages go to DeepL, after slang expansion, plus a short "LoL LATAM game chat" context hint.
  * English lines, pings and system lines never leave the PC.
* **Fallbacks:**
  * If DeepL returns the text unchanged (very short messages like `porque`, `va yone`), Argos translates it instead.
  * Bad key or quota used up (HTTP 403/456): DeepL is switched off for the session, and offline Argos is used.
  * Network error: Argos is used, and DeepL is retried after 60 s.
* **Usage:** the account showed 515k of 1,000k characters used this period. One game's chat is roughly 1–5k characters.

Same 56 Spanish test messages, judged by hand (`testset/eval/translations_compare.md`, `tools/compare_translation.py`):

| Backend | Meaning kept |
|---|---|
| Argos (offline) | 36/56 (64 %) |
| DeepL, raw text | 44/56 (79 %) |
| **DeepL, slang-expanded, with Argos fallback for untranslated** | **51/56 (91 %)** |

Examples: `me la pelas` → "You're messing with me" · `pero pega como padrastro borracho` → "but it hits like a drunk stepdad" · `ni llegaba wey` → "He didn't even show up, man" · `q paso jg` → "what's up, jungler" · `la morgana ya me gankeo como 5` → "Morgana has already ganked me like 5 times".

Still wrong:
* `habla com osi fuera bueno`: a typo of "como si"; DeepL misses the meaning.
* `la maddre`: left untranslated.
* `que mates no significa que ganes`: DeepL quoted the Spanish phrase instead of translating it.
* `queeee`: just "que".
* `veces`: given as "times" with no context.

## Azure Translator update (2026-12-02)
I added Azure AI Translator, Free F0 tier (resource `lolchat-tr-7k2q`, East US), as the second backend: `["deepl", "azure", "argos"]`. I scored the same 56 Spanish messages by hand, all with the normalised text (full table in `eval/translations_compare.md`):

| Backend | Good translations |
|---|---|
| DeepL | 51/56 |
| Azure | about 39/56 |
| Argos (offline) | 36/56 |

* Azure is weaker on slang and Mexican/LAN chat. Examples: `alv` → "to the dick", `me la pelas` → "you peel me", `con la senna?` → "with the Seine?".
* Azure does translate several short lines that DeepL leaves untouched: `porque`, `va yone`, `pà eso`.
* So the order stays: DeepL first, Azure when DeepL fails or runs out, Argos when offline.
* DeepL usage after this run: 517,793 of 1,000,000. At about 270 characters per game, the remaining ~480k characters cover roughly 1,800 games.
