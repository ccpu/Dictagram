> **Personal branch.** Use the [local build guide](docs/001-personal/build.md) and [checklist](.ai/tasks/001-personal/001-windows-build.md). The portable build excludes the updater and starts with agent access, history, audio retention and Windows startup off. The upstream instructions below describe a different build.

<p align="center"><img src="assets/Icon/Dictagram-256.png" width="120" alt="Dictagram icon"></p>
<h1 align="center">Dictagram</h1>
<p align="center"><b>Private, offline voice typing for Windows</b><br>Speech to text on your own PC, built on the recognizer Telegram open-sourced.</p>
<p align="center"><b>English</b> · <a href="docs/README.fa.md">فارسی</a> · <a href="docs/README.tr.md">Türkçe</a> · <a href="docs/README.az.md">Azərbaycanca</a> · <a href="docs/README.ru.md">Русский</a> · <a href="docs/README.ar.md">العربية</a> · <a href="docs/README.zh.md">简体中文</a></p>
<p align="center">
<a href="https://github.com/Evilenor/Dictagram/releases/latest"><img src="https://img.shields.io/github/v/release/Evilenor/Dictagram?style=for-the-badge&color=419CFF" alt="Latest release"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--or--later-blue?style=for-the-badge" alt="GPL-3.0-or-later"></a>
<img src="https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?style=for-the-badge&logo=windows&logoColor=white" alt="Windows 10 and 11">
<img src="https://img.shields.io/badge/Offline-No%20cloud%2C%20no%20account-2ea44f?style=for-the-badge" alt="Offline, no cloud, no account">
</p>
<p align="center">
<a href="https://github.com/Evilenor/Dictagram/releases/latest/download/Dictagram-Setup.exe"><img src="https://img.shields.io/badge/⬇_Download-Dictagram--Setup.exe-419CFF?style=for-the-badge" alt="Download Dictagram for Windows"></a>
<a href="https://github.com/Evilenor/Dictagram/releases/latest/download/Dictagram-Portable.zip"><img src="https://img.shields.io/badge/⬇_Portable-Dictagram--Portable.zip-4B5563?style=for-the-badge" alt="Download the portable Dictagram"></a>
</p>
<p align="center"><img src="assets/screens/dictation.webp" width="860" alt="Dictagram live dictation panel typing English, then mixed Persian and English"></p>

Hold **Right Ctrl**, speak, let go. The text lands where you were typing. Your voice never leaves your computer.

Made for Telegram users, and for anyone who cares about privacy.

**Actively developed:** fixes, upgrades and new features keep coming, and the app updates itself.

## Why Dictagram?

Most voice typing sends your voice to a server. Dictagram does the opposite: the recognizer Telegram open-sourced runs **on your PC**, so dictation works offline, with no account and nothing to upload. It is built to feel like a native part of Windows — one key, live text, paste anywhere — while staying light enough to forget it is running.

## Features

- **Fully offline.** No account, no cloud, no telemetry. The internet is used only to download language models and to check GitHub for updates (you can set updates to Manual).
- **Live text** while you are still speaking, with automatic punctuation and language detection.
- **73 languages**, mostly 30–40 MB per model, downloaded inside the app. Persian + English mixed speech is supported.
- **Works in other apps**: finds the text box and pastes. Choose **Type without clipboard** to type directly and keep your clipboard untouched.
- **Transcribe files**: audio and video to `.srt`, `.vtt`, `.txt`, `.lrc` and `.json`. Dictation always goes first. Click any subtitle line to fix it, then apply it to the files or save a new version. Not happy with a result? **Redo** it with new options; the earlier files stay.
- **History you can replay**: play, seek, copy or save the audio of recent dictations; starred ones stay until you delete them.
- **Quiet while you talk**: other sound on your PC is muted during dictation (on by default).
- **Cancel key**: Esc throws a dictation away. Pick another key or switch it off.
- **Paste it again**: Right Ctrl + ← pastes your last dictation wherever you are now. Use your own keys or switch it off.
- **My words**: add names to favour and “heard = written” fixes right inside the app.
- **Spoken punctuation in all 73 languages** (on by default): say “comma”, “question mark”, “new line” or “delete word” in your own language. Switch it off under **Dictation → Text → Voice commands**. **What you can say** lists the phrases, opening in your language; **Show it as you speak** (also on by default) carries each command out on the panel while you talk. Some languages do not have every command yet, and the list says which. Corrections from native speakers are welcome.
- **Works with AI agents**: one click on the **AI agents** page connects Dictagram to Claude, Codex, Cursor, VS Code, Gemini CLI and more as an MCP server. Subtitles an agent makes are reviewed and corrected before they are saved. `dictagram-cli` does the same job from a terminal.
- **Your panel, your way**: show the words, only your voice, or nothing at all, and choose how text is pasted.
- **Updates itself**: a new version downloads in the background; a red dot tells you, and it installs and restarts when you click. Manual mode is one switch away. **About** keeps the history of what every release brought.
- **Light**: pure Rust, one small installer or a portable zip, no runtime to install. Models are unloaded when idle.

## Actively developed

Dictagram is under active development and will keep evolving: fixes, upgrades and new features, release after release. Updates reach you inside the app, so it keeps getting better while you use it.

## Upcoming features

Planned for future updates, with no fixed dates yet:

- **macOS, Linux and Android** versions.
- **Offline translation** between 82 languages with the open-source TinyTranslate models: translate what you dictate, subtitles, files and copied text, all on your device.
- **A careful second pass** for files: transcribe again, compare both results and keep the more accurate words.

## Screenshots

| 🎙️ Dictation settings | 🌍 73 languages, tiny models |
|---|---|
| <img src="assets/screens/settings.png" width="420" alt="Dictation settings"> | <img src="assets/screens/languages.png" width="420" alt="Language and model manager"> |

| 📁 Transcribe audio & video | 🎬 Subtitles in many scripts |
|---|---|
| <img src="assets/screens/files_ready.png" width="420" alt="Files waiting to be transcribed"> | <img src="assets/screens/files_done.png" width="420" alt="Finished subtitles in many scripts"> |

| 🤖 AI agents, one click | 📖 My words |
|---|---|
| <img src="assets/screens/agents.png" width="420" alt="Connecting AI agents to Dictagram"> | <img src="assets/screens/words.png" width="420" alt="Names and fixes in My words"> |

| 🕘 History | ℹ️ About & updates |
|---|---|
| <img src="assets/screens/history.png" width="420" alt="Dictation history"> | <img src="assets/screens/about.png" width="420" alt="About page"> |

## Install

**Requirements:** Windows 10 or 11 and a microphone.

1. Download [`Dictagram-Setup.exe`](https://github.com/Evilenor/Dictagram/releases/latest/download/Dictagram-Setup.exe) and run it.
2. Windows may show a SmartScreen warning because the installer is not code-signed yet. Choose **More info → Run anyway**. (The full source is in this repo if you would rather build it yourself.)
3. On first run, a setup window suggests languages from your keyboards, downloads the models and shows how to dictate. Add or remove languages later under **Languages**; for English mixed with Persian, take **English + Persian** and **English, Russian, Ukrainian** (the stronger English model).

**Portable, no install:** download [`Dictagram-Portable.zip`](https://github.com/Evilenor/Dictagram/releases/latest/download/Dictagram-Portable.zip), unzip it to a folder you can write to (Documents, a USB drive) and run `Dictagram.exe`. By default, settings, history, recordings, your words and the models all stay in that folder, so you can carry it to another PC without downloading the models again. It updates itself too.

## One folder for everything

Go to **About → Your data → Use one folder for everything**. Choose an empty private folder outside your current data and models folders. Finish active downloads, dictation and transcription first, including CLI jobs. Allow space for a second copy of your models and recordings.

Dictagram copies settings, custom words, history and logs into the chosen folder, with `models`, `recordings`, `drafts` and `exports` underneath. After the copy succeeds, the app and CLI use that folder. New subtitle and text exports go into `exports`. Explicit destinations such as `--out-dir` and Save As still work. Existing exports outside Dictagram and destinations saved in unfinished drafts stay where they were.

The originals remain as a backup. Keep them private. The default folder (`data` beside a portable app or `%APPDATA%\Dictagram` for an installation) holds `data_path.txt`. If the drive is unavailable, reconnect it before starting. To return to the original backup, quit the app and CLI and rename that pointer file. Later changes in the new folder will stay there.

For scripts, set `DICTAGRAM_DATA` to an absolute path to use a profile directly without copying anything. It takes precedence over the picker. With a unified folder, models always come from its `models` subfolder. Without one, existing model and export settings still apply.

## How to use

| Do this | To |
|---|---|
| Tap Right Ctrl | talk hands-free, tap again to finish |
| Hold Right Ctrl | talk, release to paste |
| Press Right Ctrl + ← | paste the last dictation again |
| Press Esc | throw the dictation away |

Make it yours under **Dictation**: pick the key (Right Ctrl, Right Alt, Caps Lock, an F key, Insert, Scroll Lock, Menu or a mouse side button) and how it works (tap or hold, hold only, tap only or double-tap). No Right Ctrl on your keyboard (some laptops and tablets have none)? Pick another key on the last page of the first run, or under **Dictation**; you can also press your own key or combination. Accuracy depends on the language, your microphone and the noise around you; names and rare words can come out wrong.

To use a mouse button that sends a key combination, choose **Dictation → Shortcut → Other…** and press the combination on your keyboard. Turn on **Allow remapped shortcuts**. This is off by default because other apps can send the same combination to start dictation. If your mouse sends a quick tap even when held, choose **Tap only** and click once to start and again to finish.

## For AI agents and scripts

The quickest way is the **AI agents** page in the app. It lists the agents found on this PC; switch one on and Dictagram adds its MCP server to that agent's settings, leaving the rest of the file as it was. The server (`dictagram-cli mcp`) offers five tools: `transcribe`, `make_subtitles`, `read_draft`, `finish_subtitles` and `list_languages`. Subtitles made this way start as a draft: the agent has to open every page and answer each doubtful line before any file is written. The same page switches the server off. Your audio stays on your PC; the text an agent receives is then handled by that agent.

The installer puts `dictagram-cli.exe` and `SKILL.md` in `C:\Program Files\The Evilenor\Dictagram`; a portable copy has both in its own folder. Give your agent the `SKILL.md` file and ask in plain words, for example "subtitle this video". By hand, in PowerShell:

```
& "C:\Program Files\The Evilenor\Dictagram\dictagram-cli.exe" subtitles "C:\Videos\talk.mp4" --format srt,vtt
```

It runs offline with the languages you installed in the app. `help` lists every option; `--json` gives output a program can read.

## Privacy

- Recognition runs locally with Telegram's TinyASR models — your audio is never uploaded.
- No account, no analytics, no telemetry.
- History keeps your text, and the audio of your last 5 dictations, on this PC only. Under **History** you can keep 10 or 25, choose **No audio**, or switch history off.
- Network access is limited to downloading language models and, unless you set updates to Manual, checking GitHub for a newer release.

## FAQ

**Does it work without internet?**
Yes, once your language model is downloaded. Dictation and file transcription run entirely on your PC.

**Which languages are supported?**
73, each as a small model (mostly 30–40 MB) you download inside the app from **Languages**. Mixed Persian + English speech is supported.

**Why does Windows warn me about the installer?**
The installer is not code-signed yet, so SmartScreen shows a warning for any new unsigned app. Choose **More info → Run anyway**, or build from source below.

**The text did not paste. What happened?**
By default, if Dictagram cannot find a text box, it copies your words so you can press Ctrl+V.

To avoid copying, go to **Settings → Dictation → Paste**, keep **Paste into the active app** on and choose **Type without clipboard**. If the words don't appear, click the text box and use **Paste last again** (Right Ctrl + ← by default). This works even with history off.

**Can it make subtitles?**
Yes. Drop audio or video files into **Transcribe** and export `.srt`, `.vtt`, `.txt`, `.lrc` or `.json`.

**Is this an official Telegram app?**
No. Dictagram is an independent project built on the recognizer Telegram open-sourced. It is not affiliated with or endorsed by Telegram.

## Build from source

```
cargo build --release
cargo build --release --manifest-path setup\Cargo.toml
```

`tools\dist.ps1` builds both and leaves the installer and the portable zip in `dist\`.

## Credits

The speech recognition is Telegram's work: the [TinyASR models](https://huggingface.co/TelegramMessenger/TinyASR) and the [tinyasr](https://github.com/dkaraush/tinyasr) engine (commit `39021c5`, in `engine/`, Apache-2.0 since 29 December 2026). Dictagram turns them into a Windows app. Icons and fonts come from [Telegram for Android](https://github.com/DrKLO/Telegram) (see `assets/telegram/NOTICE.txt`), speech detection is [Silero VAD](https://github.com/snakers4/silero-vad) (MIT), and the sound dots follow the layout of TelegramMessenger/Dictator (MIT, © 2026 Telegram Messenger LLP).

**An independent project, not affiliated with or endorsed by Telegram.**

## Support

Dictagram is free and open source. A [donation](https://the-evilenor.vercel.app/support) or a ⭐ helps it grow. Bug reports are welcome in [Issues](https://github.com/Evilenor/Dictagram/issues).

[Website](https://the-evilenor.vercel.app) · [GitHub](https://github.com/Evilenor) · [X](https://x.com/evilenor0) · [Telegram](https://t.me/TheEvilenor)

## Ideas and pull requests

New ideas are very welcome; the key options above came from a tester's note. Open an [issue](https://github.com/Evilenor/Dictagram/issues) to talk something over, or send a pull request: keep it to one change, build with `cargo build --release`, run `cargo test`, and say what you tried. Reports on how well your language is recognised help too.

## License

[GPL-3.0-or-later](LICENSE). The app includes work ported from Telegram for Android (GPL), so it stays under the GPL. The engine and models it uses are Apache-2.0.
