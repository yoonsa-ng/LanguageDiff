<p align="center"><img src="assets/logo_artwork.webp" alt="LanguageDiff logo" width="200"></p>

<h1 align="center">LanguageDiff</h1>

<p align="center"><b>Live chat translation for League of Legends.</b><br>
Reads the in-game chat from your screen and shows it in your language, right next to the chat box.</p>

<p align="center"><a href="#download"><b>Download for Windows</b></a></p>

I play League on the LATAM server to learn Spanish. It never worked: how are you supposed to learn from chat you
can't understand a word of? So I built the thing that was missing — a desktop overlay that reads in-game chat and
translates it in real time. Still haven't learned Spanish. But at least now I know what my team is saying.

<p align="center"><img src="assets/example_game.jpg" alt="A League of Legends game with the LanguageDiff overlay under the chat and enemy cooldown timers under the game clock" width="860"></p>
<p align="center"><sub>LanguageDiff in a game: the translated chat under League's chat box, with each original in small
grey text, and enemy cooldown timers under the game clock. Example chat lines; player name blurred.</sub></p>

## What it does

- **Translates the chat as it happens**, from whatever language players write in into the language you pick
  (English, Spanish, Portuguese, French, German, Italian, Polish, Turkish, Russian, Korean, Japanese, Chinese,
  Vietnamese). Chinese typed in pinyin ("women qu da long") is translated too. Messages already in your language
  are shown as they are.
- **Speaks League**: champion, item and summoner spell names come out the way your game client writes them
  (Flash is 점멸 in Korean and Destello in Spanish), and chat short forms and slang (dw, sup, conq, gj, ff15) are
  spelled out before translating, so "no flash" is never a camera flash. Emoticons like `:V` and `xD` are left
  as they are.
- **Champ select and lobby chat too**: role swaps, dodge threats and one-tricks, before the game starts.
- **Small badges** on each message: Shotcall, Question or Flame, and **Tilted** for a player who keeps getting
  angrier. Everything is still translated in full.
- **Enemy cooldown timers** in their own box under the game clock: when a teammate pings "Zed used Flash", a
  timer starts. Ultimates show their rank, read from the Tab scoreboard, and their name, shortened when the box is
  narrow; the times stay lined up on the right.
- **After each game, a recap**: the words and phrases players used most, with what they mean word by word and the
  sentence from your game. Tick the ones you know; the next ones move up. Turn on the **chat summary** and an AI
  service of your choice also sums up what was said in a few lines.
- **Your choice of translators**: Google, Microsoft Azure, DeepL, an AI model with your own key (Claude, OpenAI,
  Gemini, DeepSeek or Groq), or offline packs that run on your PC. They are tried in the order you set; when one
  fails or runs out of free characters, the next one takes over.
- Settings save themselves as you change them. The app's window is in English, Korean, Spanish, Portuguese,
  Japanese or Chinese.

<p align="center">
  <img src="assets/example_overlay_en.png" alt="Overlay: Spanish, Korean, Portuguese and pinyin chat translated into English, with Shotcall and Question badges" width="420">
  <img src="assets/example_overlay_ko.png" alt="Overlay: English and Spanish chat translated into Korean" width="420">
</p>
<p align="center"><sub>The overlay translating into English (left) and into Korean (right). Example chat lines,
translated by the app.</sub></p>

<p align="center">
  <img src="assets/example_timers.png" alt="Cooldown timer box: Flash, Heal and ultimates with their rank and name, times on the right" width="340">
  <img src="assets/screenshot_recap.png" alt="After the game: a chat summary and the phrases to learn, with their meaning word by word" width="420">
</p>
<p align="center"><sub>Enemy cooldown timers (left) and the recap after a game, with its chat summary (right).</sub></p>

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
2. Start LanguageDiff. Its window opens: pick the language to translate into, and the chat languages to read.
3. Add a **translation key**. The Translation tab has a step-by-step guide for each:
   - **Google Cloud Translate**: 500,000 characters free every month (a billing account is needed). The most
     accurate in our tests, and first in the list.
   - **Microsoft Azure Translator**: 2,000,000 characters free every month.
   - **DeepL**: 1,000,000 characters free, once.
   - **An AI model** with your own key, for translating and for the chat summary. These usually cost a little per
     game; free plans exist, but in our tests the free models were less accurate.
   - Without a key, offline language packs (downloaded from the same tab) translate on your PC, a bit less well.
4. Minimise the window and play. The overlay finds the chat by itself.

<p align="center">
  <img src="assets/screenshot_languages.png" alt="LanguageDiff window: Languages tab" width="420">
  <img src="assets/screenshot_translation.png" alt="LanguageDiff window: Translation tab, with the services in the order they are tried" width="420">
</p>

Closing the window quits the app. While a game is on, the window closes by itself to leave memory for the game,
and comes back when the game ends. The tray icon (bottom right) brings it back; right-click it for pause, move
the overlay, last game's phrases, and **Report a problem**. Hotkeys (change them in Settings → Hotkeys) work
when League is not the active window: Ctrl+Shift+O show/hide, Ctrl+Shift+P pause, Ctrl+Shift+L move the
overlay, Ctrl+Shift+R mark the chat box by hand, Ctrl+Shift+Q quit.

## Privacy

Your keys and settings stay on your PC (`%APPDATA%\LanguageDiff`). Only typed player chat that is not already in
your language is sent to the translation service you chose; pings, system lines and your-language chat never
leave your PC. If you turn on the chat summary, the game's typed chat is sent once, when the game ends, to the AI
service you picked for it. Otherwise the app only goes online to download the offline language packs you tick
(from Hugging Face), and to send a report when you press Send in Report a problem. A report holds the
app's log (the chat lines it read) and, unless you turn off "Save chat pictures for bug reports" in Settings,
pictures of the chat box and of LanguageDiff's overlay from your last games (only those two, never the rest of the
screen). Your keys are never in a report.

## Limits

- Windows only. League in windowed or borderless mode (not full screen).
- Teamfight Tactics chat is translated too, but that is still early.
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
