# Phase 1 — Recording analysis, test set, and the real chat line formats

## 1. Recordings inventory
| | |
|---|---|
| Files | 364 `.mp4` in `E:\Outplayed\League of Legends` (539 GB) |
| Resolution | **all 2028×1080** (Outplayed capture) |
| Duration | 103 h total, median 20 min. 183 full games (≥20 min), 151 clips under 60 s |
| Keyframes | every 1.0 s, so the miner decodes keyframes only (fast) |
| Client language | **English**. All system and ping text is English. Players type Spanish (LATAM slang), English, and a mix |

Full table: `testset/inventory.json`.

## 2. The chat box in your recordings
* It sits in the bottom-left of the screen and **fades out when idle**. It is visible only for about 10 s after a new line arrives.
* **Position and scale vary between games.** The chat bottom sits anywhere from y≈740 to y≈1000 (of 1080).
* **Glyph height varies**: about 9 px in older 2025 games and about 12–13 px in 2026 games, so your HUD/chat scale changed.
* The shop panel, scoreboard (Tab) and kill-feed numbers can sit right next to or over the chat. The detector must not merge those into the chat.
* Every chat line starts with a white `mm:ss` timestamp at a fixed left edge. That column is the anchor the auto-detector will lock onto.
* Lines that do not fit wrap onto a second line with no timestamp, e.g. `(Bonus Bounty: 113G)`.

## 3. Line formats found (12 games mined so far, about 37k OCR line reads)
Census with counts: `testset/format_census.txt`. All lines below are real, copied from your games.

### Colors (useful as a classifier signal)
* Ally names are **blue** and enemy names are **red**.
* In a ping line, the enemy champion is **red** and the spell or object is **orange**.
* Typed player chat has a **white** message body.
* System kill and objective text is **orange/yellow**.

### (a) Player-typed chat → TRANSLATE
```
mm:ss [Team] <Name> (<Champion>): <message>        ally team chat
mm:ss [All] <Name> (<Champion>): <message>         all chat (enemy names in red)
mm:ss <Name> (<Champion>): <message>               (prefix sometimes absent)
```
Real examples:
* `15:22 [Team] Francosh (Yone): la morgana ya me gankeo como 5`
* `12:29 [All] Maldito abril (Irelia): pero pega como padrastro borracho`
* `24:29 [All] xDieguel (Zed): alv nasus , cual es tu odio? xd`
* `26:23 [Team] maxpoterm (Tahm Kench): todos bot`
* `[Team] …: when sup is perma roaming` (English, so no translation is needed)

### (c) Ping lines that report an enemy spell → START TIMER
This is the only format that means "the enemy just **used** it":
```
mm:ss <Pinger> (<PingerChamp>): <EnemyChampion> used <SummonerSpell>
mm:ss <Pinger> (<PingerChamp>): <EnemyChampion> used R - <Ultimate Name>
```
Real examples:
* `27:35 xDieguel (Zed): Miss Fortune used Flash`
* `24:19 Itou Makoto (Swain): Gwen used Exhaust`
* `18:28 xXSnuppyXx (Gnar): Garen used R - Demacian Justice`
* `15:53 soryegeiton (Yasuo): Olaf used R - Ragnarok`
* `16:32 Error402 (Morgana): Zaahen used Ignite`

Frequency across the 731 reads:

| Spell | Reads |
|---|---|
| Flash | 417 |
| R | 135 |
| Exhaust | 62 |
| Ghost | 35 |
| Ignite | 26 |
| Barrier | 26 |
| Teleport ("Unleashed Teleport") | 16 |
| Cleanse | 10 |
| Heal | 4 |

**Look-alikes that must NOT start a timer:**
* `03:06 GigaNoraver (Poppy): Yunara Flash` / `19:56 ICG Fayro27 (Jhin): Caitlyn R` / `Blitzcrank Hexflash`. There is no "used", so these mean the spell is **up**.
* `Ahri Unleashed Teleport`, `Viego Conqueror`: spell, item or rune status pings.

People ping the same "used" event 2–3 times in a row (seen in your games), so de-duplication matters.

### (b) System and other generated lines → DROP
Same `<Name> (<Champ>)` prefix with **no colon**, or no player prefix at all:
* Pings: `signals that enemies are missing`, `signals enemy has vision here`, `signals to retreat`, `signals to be cautious`, `signals to all in`, `signals X - (Champ) to fall back`, `is on the way`, `is asking for assistance`, `is asking for vision`, `has targeted <X>`, `is defending the Outer Turret (Plating 5/5)`, `wants to push forward`, `purchased Control Ward`
* **Ping lines WITH a colon** (they look like chat but are not):
  * `<Champ> - Alive`, `<Champ> Alive`
  * `R - Ready`, `Q - Ready`, `R - Not enough Mana`, `R - Not learned yet`
  * `Wait For R - 95s`, `Wait for Stealth Ward - 38s`
  * `Mana 5%`, `Health 25%`
  * `Infernal Drake - Spawning in 3:09`, `Gangplank - Respawning in 9s`
  * `Smite - 7s - 1400 True Damage`
  * `Leona Control Ward - 2 charges`, `Thornmail Can purchase`
  * `<EnemyChamp> <Item>` (e.g. `Nasus Essence Reaver`)
  * `Ping is 154 ms`
* Kills and objectives:
  * `has drawn first blood!`, `is on a killing spree! / rampage! / unstoppable! / dominating! / godlike! / legendary!`
  * `has slain X (Champ) for a double kill!`, `has shut down X! (Bonus Bounty: 172G)`
  * `has slain Baron Nashor!`, `The enemy team has slain the Mountain Drake!`
  * `has crushed the Eye of the Herald!`, `Sylas has stolen Lux's ultimate!`
* Game messages:
  * `Type /help for a list of commands`
  * `X wants to fist bump - you can respond by pressing [[u]]!`
  * `Objective Bounties are available soon`
  * `A surrender vote has been started!…`, `Surrender vote failed for your team 1 / 2.`
  * `You must wait before issuing more pings.`
  * `<Name> (<Champ>) Mid/Jungle/Ward Quest Complete!`

## 4. Classifier and timer design (draft in `tools/formats.py`, confirm before I finalize)
1. Strip the timestamp. Fuzzy-fix the champion name in `( )` against the 173 Data Dragon champions; OCR turns `Jarvan IV` into `Jarvan IM` and `Jinx` into `linx`.
2. `…: <Champion> used <Spell>` with a known champion name → **ping_spell** → timer.
3. `<Name> (<Champ>) <verb…>` with no colon → ping/system → drop.
4. `[Team|All] <Name> (<Champ>): <msg>` → **player**, *unless* `<msg>` matches the structured ping-body list above or is `<Champion> <item/spell/rune>`. That check uses the Data Dragon item, spell and rune names, which I'll add in Phase 2.
5. Anything else → system → drop.
6. Color check: the champion in a "used" ping must be red (an enemy). A white message body is evidence of typed chat.

## 5. Test set (the benchmark for every later phase)
* `testset/frames/*.png`: 30 full-resolution 2028×1080 frames from 9 games (3 per game), picked where the chat is visible with at least 4 lines and a mix of line types. More frames get added as mining finishes.
* `testset/gt_manual.json`: **hand-verified ground truth for 18 frames from 9 games, 183 lines** (109 ping, 41 system, 17 ping_spell, 16 player). I read every line off the video frame by eye; nothing was copied from OCR. The set covers:
  * small 2025 chat (about 9 px glyphs) and large 2026 chat (about 13 px)
  * shop and scoreboard overlapping the chat
  * wrapped continuation lines
  * repeated pings
  * `[Team]` and `[All]` chat
* `testset/labels.json`: chat rectangle plus draft labels for all 30 frames, used for the chat-detection benchmark.
* Mining continues in the background (12 of 48 games done, spread from Aug 2025 to Dec 2026).

Raw single-pass OCR quality, measured so far: large 2026 chat reads mostly correctly at 2–3×. Small 2025 chat is poor (`El Chino (Udyr)` → `El Cl?no (U0y)`). Phase 2 preprocessing has to fix that.

## 6. Decisions I need from you
1. **Timer spells**: start timers for Flash, R, and all other summoner spells (Ghost, Ignite, Exhaust, Barrier, Heal, Cleanse, Teleport)? Or Flash and R only?
2. **Translate `[All]` chat** from enemies too, or `[Team]` only? (Proposed: both.)
3. **Already-English lines** (`go next`, `bg`, `why die?`): show them untranslated in the overlay, or hide them? (Proposed: show untranslated.)
4. **Teleport cooldown**: Data Dragon 16.23.1 lists Teleport at 300 s, and the file uses that base value. OK?
