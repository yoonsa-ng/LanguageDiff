LanguageDiff
===================
Translates League of Legends chat on your screen and shows enemy summoner/ultimate cooldowns from pings.
It only reads screen pixels (like OBS): it never touches the game, its memory or your inputs.

1. Unzip this folder anywhere and run LanguageDiff.exe.
   Windows may say "Windows protected your PC" (the app is not signed): More info -> Run anyway.
2. The app's window opens. Pick the app language, the language to translate into and the chat
   languages you see.
3. Add a translation key (Translation services tab). Free choices:
   - Google Cloud Translation: tried first by default
   - Azure Translator: tier F0 (free, 2,000,000 characters every month)
   - DeepL: deepl.com/pro-api -> Developer plan (free, a one-time 1,000,000 characters)
   Optional: an AI translator with your own key, and the AI chat summary after each game.
   Use the arrows to choose which service is tried first. Your keys stay on your PC, in
   %APPDATA%\LanguageDiff\config.json.
   Optional: offline translation (same tab, downloaded from Hugging Face) for when the online
   services are down or used up.
   The all-language model (about 600 MB) covers every language, Korean included; single-language
   packs are a little better for some. Lower quality than the online services.
4. In League: Video -> Window mode: Borderless.  Interface -> Chat: turn on timestamps (it helps).
5. Minimise the app's window and play. Translations appear next to the chat - in the game, and in the
   League client too (champ select, party and post-game lobby chat) while the client is in front.
   After a game, the recap shows words and phrases from its chat to learn.
   Teamfight Tactics works too (still early): there the translations appear at the bottom left.

Badges next to messages: Shotcall (a call to act), Question, Flame (insults; still translated in full). Tilted: that player keeps getting angrier - don't count on them for risky plays.

Quitting: close the app's window (or "Quit (closes the overlay)"). That removes the overlay.
The tray icon (bottom right, the app's logo) reopens the window if you can't find it.

Hotkeys don't work while League is the active window: Alt+Tab out first.

Something wrong? Click "Report a problem..." in the window: send it from there, or save it as a zip on
your Desktop. It holds the app's log and your settings (without your keys) unless you untick that.

Cooldown timers work in every game client language. Uses a little CPU (at most 4 cores, at low priority).

License: GNU GPL v3.0 (the LICENSE file next to this one). Source code:
https://github.com/yoonsa-ng/LanguageDiff
