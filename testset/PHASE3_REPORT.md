# Phase 3: live app

Start it with `run_lolchat.bat`. How to run it, the hotkeys and calibration are in `README.md`.

## What was built
| Part | File | Notes |
|---|---|---|
| Screen capture | `app/capture.py` | `mss` copies monitor pixels; only the chat rectangle (≈8 ms) is grabbed after detection. Nothing touches the game. |
| Engine | `app/engine.py` | Background thread at 2 reads/s: detect → OCR → classify → dedupe → translate / timers. |
| Overlay | `app/overlay.py` | PySide6, always on top, semi-transparent, newest line at the bottom, timers above. |
| Hotkeys | `app/hotkeys.py` | Win32 `RegisterHotKey`: no keyboard hook, no input simulation. |
| Calibration | `app/overlay.py` (CalibrationWindow) | Drag a rectangle on a screenshot; saved per resolution. |
| Config | `config.json` via `app/config.py` | Overlay position, hotkeys, translation backend and keys, timers, capture. |
| Debug log | `logs/debug.log` | Raw OCR vs. final class for every line, plus SHOW / TIMER / DROP lines and backend errors. |

How each part behaves:
* **Capture and engine.** OCR is skipped when the chat is hidden (faded) or its text hasn't changed. If text is visible but no chat lines can be read for about 7 s, the chat is searched for again.
* **Overlay.**
  * It is click-through at the window-style level: `WS_EX_TRANSPARENT`, `WS_EX_NOACTIVATE`.
  * Move mode makes it draggable.
  * It follows the detected chat box until you move it.
  * It is excluded from screen capture, so it never reads its own text.
* **Calibration.** If no timestamps are visible yet, the rectangle is used as-is.

## Your PC: 7680×2160 monitor
Your recordings are 2028×1080, so the game probably runs in a window smaller than this super-ultrawide. I made detection independent of that:
* The lower-left of the screen is searched in tiles. On an ultrawide, the whole lower part is searched as well.
* OCR scaling adapts to the chat's line height: 3× at 1080p, 1.5× at 2160p.
* Ctrl+Shift+M and Ctrl+Shift+U are already taken on this PC, so move mode is **Ctrl+Shift+L**.

## Tests run
| Test | Result |
|---|---|
| `tools/eval.py` after all changes (1080p benchmark) | detection 30/30; 3-class accuracy 99.4 %; timers 16/17; 0 false timers; typed-chat characters 95.6 % → **96.4 %** (stray-glyph fix) |
| `tools/test_4k.py`: frames upscaled to 4K inside a 7680×2160 screen, game window left / centre / right | **chat found 9/9**; detection 0.7–2.8 s (once); reading 0.4–0.8 s |
| **Live capture on this PC**: a recording shown in a window on your screen, app capturing with `mss` | chat found at the right place; every typed line shown once; DeepL translating; OCR 0.73 s per read |
| App run on a replayed recording (`--replay`, 90 s) | 16 typed lines shown once each, `[All]` / `[Team]` tagged, DeepL + Argos fallback working |
| Timer through the real app (replay with an enemy Flash ping) | `Miss Fortune — Flash — 4:41` appeared, counting down |
| `tools/test_timers.py` | soonest-first, duplicate ping ignored, green highlight at 0 then removed, override (Teleport 360) |
| `tools/test_dedupe.py` | pass |
| `tools/test_calibration.py`: simulated drag at 200 % DPI | rectangle mapped to capture pixels; chat found inside it; empty-screen fallback works |
| Hotkey registration | 3 of 4 defaults were free; Ctrl+Shift+M was taken, so move mode uses Ctrl+Shift+L |

Overlay snapshot during the replay:

    [Team] AndreBall: yea ff useless team
    [Team] Alamas58: cant believe
    [All] aljosunoleama: what's up, jungler
         q paso jg
    [All] AndreBall: But Aurelio, you suck—they're carrying you.
         pero aurelio eres caca te estan carreando

## Not verified yet
* **It has not run during a real League game.** Every test used your recordings, either decoded directly or shown on screen and captured.
* Things still to confirm in a real game:
  * where the game window sits on your monitor
  * that borderless mode doesn't block capture (it shouldn't: OBS-style capture works in borderless)
  * how the overlay looks at your DPI scaling
* Recordings are compressed video, so live OCR should be **better** than the benchmark, but that has not been measured.
* The game chat may never sit under the overlay's default spot. If it does, move the overlay with Ctrl+Shift+L.

## Next: Phase 4 (timers from Data Dragon)
The timer code and `cooldowns.json` are already running inside the app. Phase 4 will:
* check all 173 champions' ultimate data;
* run every "used" ping found in the 48 mined games through the parser, to measure champion and spell accuracy and the false-timer rate;
* report the results.
