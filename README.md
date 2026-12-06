<p align="center"><img src="assets/logo_artwork.webp" alt="LanguageDiff logo" width="200"></p>

<h1 align="center">LanguageDiff</h1>

<p align="center"><b>Live chat translation for League of Legends.</b><br>
Reads the in-game chat from your screen and shows it in your language, right under the chat box.</p>

<p align="center"><a href="#download"><b>Download for Windows</b></a></p>

I play League on the LATAM server to learn Spanish. It never worked: how are you supposed to learn from chat you
can't understand a word of? So I built the thing that was missing — a desktop overlay that reads in-game chat and
translates it in real time. Still haven't learned Spanish. But at least now I know what my team is saying.

<p align="center"><img src="assets/example_game.jpg" alt="A League of Legends game with the LanguageDiff overlay under the chat" width="860"></p>
<p align="center"><sub>League's chat on the left; LanguageDiff's overlay under it, with the Spanish in English and the
original in small grey text. Player names blurred.</sub></p>

## What it does

- **Translates the chat as it happens**, from whatever language players write in into the language you pick
  (English, Spanish, Portuguese, French, German, Italian, Polish, Turkish, Russian, Korean, Japanese, Chinese,
  Vietnamese). Messages already in your language are shown as they are.
- **Champ select and lobby chat too**: role swaps, dodge threats and one-tricks, before the game starts.
- **Small badges** on each message: Shotcall, Question or Flame, and **Tilted** for a player who keeps getting
  angrier. Everything is still translated in full.
- **Enemy cooldown timers**: when a teammate pings "Zed used Flash", a timer starts, with the ult's rank read from
  the Tab scoreboard.
- **After each game, a phrase recap**: the words and phrases your teammates and opponents used most, with what
  they mean word by word and the sentence from your game. Tick the ones you know; the next ones move up.
- The app's window is in English, Korean, Spanish, Portuguese, Japanese or Chinese.

<p align="center">
  <img src="assets/example_overlay_en.png" alt="Overlay: chat in several languages translated into English" width="420">
  <img src="assets/example_overlay_es.png" alt="Overlay: chat translated into Spanish" width="420">
</p>

## Safe to use: screen pixels only

LanguageDiff works like OBS or a screen-reading translator: it takes screenshots of your monitor and reads the
chat with OCR. It never reads game memory, never injects anything into the game, never sends keys or clicks, and
never touches the League process.

## Download

**[Download LanguageDiff.exe](https://github.com/yoonsa-ng/LanguageDiff/raw/main/LanguageDiff.exe)** (200 KB) and
double-click it. No Python or install needed.

The first time, it downloads the app from [Releases](https://github.com/yoonsa-ng/LanguageDiff/releases/latest)
(about 75 MB), checks the file, and opens it. After that it opens straight away, and each time you start it, it
checks Releases and updates itself when there is a new version.

Or take the zip from the [latest release](https://github.com/yoonsa-ng/LanguageDiff/releases/latest) yourself,
unzip it, and run the `LanguageDiff.exe` inside it.

The exe is not code-signed yet, so Windows may warn the first time: **More info → Run anyway**.

## Setting it up

1. Set League to **Windowed** or **Borderless** (Settings → Video → Window Mode; both work, full screen does not)
   and, if you can, turn on **chat timestamps**
   (Esc → Interface → Chat → Show timestamps): the app finds the chat fastest by them. Chat without them is read too.
   If you read **Korean**, **Chinese** or **Japanese** chat, keep timestamps on if you can: that chat is much harder
   to find without them.
2. Start LanguageDiff. Its window opens: pick the language to translate into.
3. Add a **free translation key**. The Translation tab has a step-by-step guide for each:
   - **Microsoft Azure Translator**: 2,000,000 characters free every month (the main one).
   - **DeepL**: 1,000,000 characters free, once.
   - Without a key, offline language packs (downloaded from the same tab) translate on your PC, a bit less well.
4. Minimise the window and play. The overlay finds the chat by itself.

<p align="center">
  <img src="assets/screenshot_languages.png" alt="LanguageDiff window: Languages tab" width="420">
  <img src="assets/screenshot_translation.png" alt="LanguageDiff window: Translation tab" width="420">
</p>

Closing the window quits the app. While a game is on, the window closes by itself to leave memory for the game,
and comes back when the game ends. The tray icon (bottom right) brings it back; right-click it for pause, move
the overlay, last game's phrases, and **Report a problem**. Hotkeys (change them in Settings → Hotkeys) work
when League is not the active window: Ctrl+Shift+O show/hide, Ctrl+Shift+P pause, Ctrl+Shift+L move the
overlay, Ctrl+Shift+R mark the chat box by hand, Ctrl+Shift+Q quit.

## Privacy

Your keys and settings stay on your PC (`%APPDATA%\LanguageDiff`). Only typed player chat that is not already in
your language is sent to the translation service you chose; pings, system lines and your-language chat never
leave your PC. Otherwise the app only goes online to download the offline language packs you tick (from Argos
and Hugging Face), and to send a report when you press Send in Report a problem. A report holds the app's log (the chat lines it
read) and, unless you turn off "Save chat pictures for bug reports" in Settings, pictures of the chat box and of
LanguageDiff's overlay from your last games (only those two, never the rest of the screen).

## Limits

- Windows only. League in windowed or borderless mode (not full screen).
- Cooldown timers work in every game client language. On a Korean, Japanese, Chinese or Russian client, tick that script in the settings too.
- Chat without timestamps is found by its "Name (Champion):" lines. That works for clients in Latin-script
  languages; on Korean, Japanese and Chinese clients turn timestamps on, or mark the chat box by hand (Ctrl+Shift+R).

## For developers

How it works, running from source, building, settings and tests: [docs/DEVELOPING.md](docs/DEVELOPING.md).

## License

LanguageDiff is free software under the [GNU General Public License v3.0](LICENSE): you can use, share and change
it, and anything you build from it and share must stay under the same license, with its source.

LanguageDiff isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone
officially involved in producing or managing Riot Games properties. Riot Games and all associated properties are
trademarks or registered trademarks of Riot Games, Inc.
