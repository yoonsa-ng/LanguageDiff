# Phase 4: timers from Data Dragon

## Summary
* **Ultimate data:** all 173 champions are present from Riot Data Dragon **16.23.1** (the latest patch). It was cross-checked against a second source, Meraki Analytics. Two values were wrong and are fixed; 14 ults now get no timer on purpose.
* **Ping parsing**, measured on every "used" line OCR'd in the **49 mined games** (4,673 reads, 499 enemy-spell pings):

| | Before Phase 4 | After |
|---|---|---|
| Reads of a "used" ping that start a timer | about 87 % | **93.8 %** |
| Reads whose champion agrees with the rest of the ping | about 95 % | **98.0 %** |
| Pings whose **first** timer names the right champion (what the app does) | – | **490/499 (98.2 %)** |
| False timers from lines without "used" | 0 | **0** |

  * "Before" comes from the first run with the old parser, which grouped reads more loosely, so it is approximate.
  * The 499 pings: Flash 191, R 171, Ignite 39, Exhaust 30, Barrier 24, Ghost 15, Smite 13, Heal 8, Teleport 5, Cleanse 3.
* **No regressions:**
  * 1080p benchmark (`tools/eval.py`): classification still 99.4 %, timers 16/17, 0 false timers, typed chat 113/114.
  * `test_dedupe`, `test_timers` and `test_calibration` pass.
  * The real app replaying a recording started `Miss Fortune — Flash`.

## 1. Ultimate data audit (`app/data/cooldowns.json`)
Data Dragon's rank-1 R cooldown was checked for every champion and compared with Meraki Analytics.
* Meraki's data is from patch 25.x and Data Dragon's is 16.23. So where they disagree on a real value (Brand, Braum, Fizz, Hwei, Kai'Sa, Kayle, Mordekaiser, Nocturne, Sejuani, Veigar), **Data Dragon is kept**: those are recent balance changes.
* Locke and Zaahen are only in Data Dragon (new champions).

| Fix | Why |
|---|---|
| **Tahm Kench R = 120 s** | Data Dragon lists 0 |
| **Smite = 90 s** | Data Dragon lists 15 s between charges; a used charge comes back after 90 s |
| **No timer for ults under 20 s** (`MIN_R` in `app/timers.py`) | They are toggles, form swaps or ammo, so a timer would be noise: Elise, Nidalee, Jayce, Udyr (forms), Anivia (toggle), Teemo, Corki (ammo), Kog'Maw, Kassadin, Samira, Quinn, Bel'Veth, Zoe. Shyvana's R has no fixed cooldown (0) |

Both fixes live in `tools/build_cooldowns.py`, so a rebuild after the next patch keeps them.

## 2. Parser fixes (`app/classify.py`)
All of these are real lines from your games that used to be missed or mis-read:

| Problem | Example | Now |
|---|---|---|
| Hyphen or stray mark before "used" (these also showed up as chat lines) | `Lux- used Flash`, `JIrnx-used Flash`, `Lillis used) B - Lilting Lullaby` | timer |
| Stray glyphs before the champion | `: Morgana used Flash`, `I : Nasus used Ghost`, `2 Zsshen used R – Grim Deliverance` | timer |
| "R" misread | `Seraphine used B. - Encore`, `Trundle used Ri - Subjugate`, `Fizz used È - Chum the Waters` | R timer |
| Text after the spell | `Smolder used Unleashed Teleport (Top Lane Quest…` | Teleport timer |
| Smite variants | `Unleashed Smite`, `Primal Smite`, `Unleashied Smite` | Smite timer |
| Champion name unreadable, ult name clear | `Ceición used R Ace in the Hole`, `Madimte used R. - Hemoolugue` | Caitlyn R, Vladimir R (from the ult name) |
| No space before the pinger's bracket | `-Musslas(Kai'Sa): Caitlyn used R - Ace in the Hole` | timer |

**Champion list per game (`Roster`).** The app now records each enemy champion the first time its name is read cleanly in a "used" ping. Later blurry names are matched against those first:
* `Lax` → Lux, not Jax
* `Ahn` → Ahri, not Akshan
* `Zafer` → Zaahen, not Zeri

A name that clearly matches another champion still wins. The list resets when the chat clock jumps back (a new game).

Effect, measured with and without the champion list:
* reads starting a timer: 92.2 % → 93.8 %
* champion agreement: 96.6 % → 98.0 %
* first timer right: 483/494 → 490/499

Still correct: these lines never start a timer:
* `Yunara Flash` (no "used": the spell is up)
* `Blitzcrank used Q - Rocket Grab` (Q, not R)
* `[Team] … used Flash` (typed chat)

## 3. What's left
* **About 1.6 % of pings start a timer for the wrong champion.** This happens when the first read of a new champion's name is badly garbled, early in the game before the champion list knows it. Examples: `Yarom` → Karma instead of Yuumi, `Miasuse` → Miss Fortune instead of Nasus.
* **About 6 % of reads still don't parse.** Nearly all are frames where the whole line is unreadable, e.g. `rrancosn (rone): Anni usea riasn`. The same ping is usually caught on another read, so the timer still starts.
* **These numbers use the Phase 1 miner's OCR, which runs at lower resolution than the app** (no 3× upscaling). The live app should do better, but that has not been measured in a real game.
* **Base cooldowns only.** No ability haste, Cosmic Insight or rune cooldown reduction, and no rank above 1 for ults. A late-game R timer will run long.

## Files
* `tools/phase4_pings.py` runs the measurement. Add `--no-roster` to compare without the champion list. Output: `eval/phase4_pings.json`.
* Changed: `app/classify.py`, `app/timers.py`, `app/pipeline.py`, `app/engine.py`, `tools/build_cooldowns.py`, `app/data/cooldowns.json`.
