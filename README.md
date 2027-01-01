<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="128" alt="Deskbud logo: an ink-drawn character with round glasses">

# Deskbud — Free Windows Desktop Companion with Local AI

**A free, open-source desktop companion for Windows 10 and 11.** A hand-drawn buddy on your taskbar with optional **local AI**, **Claude Code, Codex and Cursor alerts**, focus timers, OCR, and file tools. Built with **Rust**, **TypeScript** and **Tauri 2**.

He keeps you showing as Available while you grab a coffee, reminds you to drink water and rest your eyes,<br>
runs your focus timer, converts files you drop on him, and has a personality of his own.

[![Latest release](https://img.shields.io/github/v/release/nijil71/Deskbud?label=download&color=2ea44f)](https://github.com/nijil71/Deskbud/releases/latest)
[![CI](https://github.com/nijil71/Deskbud/actions/workflows/ci.yml/badge.svg)](https://github.com/nijil71/Deskbud/actions/workflows/ci.yml)
[![Platform: Windows 10/11](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6)](#install)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

[**Download**](https://github.com/nijil71/Deskbud/releases/latest) · [Live site](https://deskbud-nine.vercel.app/) · [Features](#what-he-does) · [Privacy](#privacy) · [FAQ](#faq) · [Contributing](CONTRIBUTING.md)

</div>

<p align="center"><b>Free and open source.</b> No account, no tracking, no ads, no subscription. About 5 MB to download.</p>

---

## Find your workflow

| What you need | Start here |
|---|---|
| A Windows desktop buddy with focus timers and break reminders | [Install Deskbud](#install) and choose your goals during setup |
| A Claude Code, Codex or Cursor companion | [Coding-agent alerts and setup](docs/CODING-AGENTS.md) |
| A local AI assistant for writing, files and voice commands | [AI helpers, model requirements and privacy](docs/AI.md) |
| OCR, file conversion, clipboard tools or meeting reminders | [Every feature and how to use it](docs/FEATURES.md) |

## Install

1. **Download** `Deskbud_x.y.z_x64-setup.exe` from the [latest release](https://github.com/nijil71/Deskbud/releases/latest).
2. **Run it.** No admin rights needed. If Windows says *"Windows protected your PC"*, click **More info → Run anyway** ([why?](#windows-protected-your-pc)).
3. **Say hi.** Your buddy drops onto the taskbar, waves, and asks a few quick questions (about a minute, or Skip). Then right-click him for everything else.

That's it. He can start with Windows too: he asks in those first questions, and it's a switch in Settings.

**winget:**

```powershell
winget install nijil71.Deskbud
```

**Scoop:**

```powershell
scoop install https://raw.githubusercontent.com/nijil71/Deskbud/main/packaging/scoop/deskbud.json
```

**Requirements:** Windows 10 or 11, 64-bit. Nothing else. The installer adds Microsoft WebView2 if your PC is missing it.

**Updating:** it's automatic. When a new version is out, your buddy downloads it, checks it against the release's checksums, and installs it the next time you lock your PC or step away (or right away with right-click → **Update me**). Your settings and notes are kept. Prefer to do it yourself? Switch off Settings → Him → Updates → Install updates automatically and he tells you about a new version once, with a **Download** button.

## Getting started

| To… | Do this |
|---|---|
| Open the menu | **Right-click** the buddy |
| Find or do anything | Right-click and just type: an app, a folder, "weather", "12% of 80", or a whole sentence |
| Find any feature | Right-click → **Help** (search for "mute", "pdf", "meeting"…) |
| Change settings, notes, reminders | Right-click → **Settings**, or click the tray icon |
| Pet him | Rub the cursor back and forth over his head |
| Move him | Drag him. Throw him if you like, he bounces |
| Get there without the mouse | Press **Ctrl + Alt + Space** anywhere, and type |
| Merge, shrink, split, resize or convert files | Drop them on him and say how you want them: "merge, under 2 MB" |
| Copy text from the screen | Right-click → **Copy text from a picture**, then select an area |
| Focus for 10, 15, 45… minutes | Right-click → **Focus timer**; click the minutes on that line for another length |
| Make him quiet | Right-click → **Don't disturb me**: for an hour, until tomorrow, or until you say so |

## What he does

**Work helpers**

- **Stays Available.** When you've been idle for about 3.5 minutes during work hours, he nudges the mouse by 1 pixel and back so Teams (and similar apps) don't mark you Away. He stops during calls and when your PC is locked.
- **Focus timer.** Pomodoro rounds with breaks, a heads-up a minute before each break (+5 min if you need it), and optional brown noise, rain or waves. His own breaks wait until yours.
- **Focus guard.** During a focus round, opening YouTube, Reddit or anything else on your list gets a gentle nudge back to work. Nothing is blocked.
- **Breaks he takes himself.** About once an hour he stretches, drinks some water and looks far away for 20 seconds, and you can join in. No sound, nothing to click away, and only at a natural pause.
- **Smoother calls.** During a call he turns down OneDrive, game launchers, builds and other background hogs (Windows' Efficiency mode), and gives them their speed back afterwards. Your music pauses when the call starts and plays again when it ends.
- **Meeting warnings with a Join button.** He reads your calendar (classic Outlook just works; Google, iCloud and the new Outlook through a calendar link) and tells you 5 minutes and 1 minute before each meeting, with **Join** for Teams, Zoom and Meet links. Or quick-add "14:30 Standup".
- **He holds your place.** Back from a call or a break, he shows what you were in the middle of, the steps that led there and the line you left yourself, with a button that takes you back.
- **Start-of-day brief.** When your day starts: the meetings ahead and how long you'll be in calls, your longest free stretch, GitHub things waiting for you and repos with unpushed work, in one bubble. Right-click → **Reminders, meetings, more** → **Meetings and weather** any time.
- **A shelf for files.** Drop files on him to hold them, then drag them back out onto any folder, email or chat when you need them.
- **Convert files.** Images, audio, video and documents. The original is never overwritten.
- **Fill in PDF forms.** Save your details once, then select or drop a form and say "fill this in". He shows you every answer first. Or give him a spreadsheet and get a filled-in copy for every row.
- **Ask a spreadsheet.** Drop a CSV or Excel file on him and ask "total amount by month" or "how much did I spend on food in March". The sums are done in code, never guessed, and he says which rows he used.
- **Automations.** "When my call ends, unmute the sound", "every weekday at 9, open Outlook and Teams", "when a PDF downloads, move it to Documents". He shows what he understood, and it runs only once you say yes.
- **Catches due dates.** A bill, contract or ticket lands in Downloads, and he offers to remind you before it's due.
- **Copy text from anything.** Select an area of the screen and its text goes to your clipboard. Works offline.
- **Capture Studio.** Mark up your last snips with arrows, text and numbered steps, crop them, put them on a nice background, and cover passwords, keys and emails before you share them. All on this PC.
- **Save videos.** Copy a YouTube, Vimeo, X, Instagram, TikTok or Reddit link and he offers to save the video or an MP3.
- **Smart clipboard.** Copy a login token and he tells you when it expires; a timestamp, and you see it in your time; a colour code, and you get a swatch; minified JSON, and one click prettifies it.
- **Sticky notes, clipboard history, and one box that finds anything.**
- **Text shortcuts.** Type `;addr` in any app and it becomes your address. Your own shortcuts for signatures, replies and anything you type often; `{date}` and `{clipboard}` fill themselves in.
- **Weekly time reports.** Hours per day, what you worked on, calls and focus rounds, compared with last week. Copy a timesheet as a table or save it as CSV. All from a private diary that never leaves your PC.
- **Keep things in view.** Ctrl+Alt+T keeps any window on top, and **Pin a screenshot** floats a snip above everything.
- **"Who's using this file?"** Drop a file that won't delete or save, and he names the program holding it and can ask it to close.
- **Claude Code.** Optional: he tells you when a long [Claude Code](https://claude.com/claude-code) task finishes, and can show its permission requests in his bubble so you can **Allow** or **Deny**, or answer its questions, without going back to the terminal.
- **Watch Claude work.** While Claude Code works he acts it out: a book while it reads files, his laptop while it edits, a hammer for builds, a flask for tests, and a "Your turn" sign when it needs you. Other sessions get a little helper each at his feet; click one to jump to that session.
- **All your agents in one list.** Claude Code, Codex and Cursor sessions that are waiting for you, stuck or finished, sorted by who has waited longest. **Go to it** opens the right window, or the exact session in the Claude app.
- **Claude plan usage.** Optional: how much of your Claude 5-hour window and week is left, with a heads-up near the limit.
- **What's on that port?** Right-click him and type **dev servers**: it lists what's running on which port (vite, next, uvicorn, your debug build…), with **Stop** for the one that's in your way. Or type `3000` in the box at the top of his menu.
- **GitHub alerts.** Optional: he tells you when your pull request is approved or merged, when checks fail, and when someone asks for your review. Through the GitHub CLI with your own sign-in.
- **Loose ends.** At the end of the day he lists repos with uncommitted or unpushed work, so nothing is stranded on this PC overnight.
- **Page me from scripts.** `deskbud --page "Build finished"` makes him hold up a sign; `deskbud --ask "Deploy?"` waits for your answer. Handy for builds, scheduled tasks and AI agents.
- **Codex and Cursor.** Optional: the same one-click hooks as Claude Code, for activity and task-done alerts. Approvals from the bubble where the agent's hook protocol supports it.

**Companion**

- **Gets around.** Walks along the taskbar, climbs on top of your windows and rides along when you move them, and walks over to your other monitor.
- **Notices you.** Sleeps when you're away, greets you when you're back, ducks out of the way during fullscreen video and presentations.
- **Private in meetings.** Invisible when you share your screen: people in the call (and recordings and screenshots) don't see him, but you still do.
- **Dances to your music.** Play a song in Spotify, Apple Music, YouTube or anything else and he dances on its beat, in a style that fits: a sway for ballads, a head-nod groove for hip-hop, a bounce for pop and house, disco points, a headbang for fast rock. A drop gets a big jump.
- **Reacts to your day.** The weather, your CPU and battery, the time of day, and your birthday.
- **A personality.** Hobbies, moods and outfits. Blinks, breathes and watches your cursor.
- **Skins.** Default, Night, Colour, Neon, Paper, or a pack you drop in the skins folder. Settings → Him → His looks. [Make a skin →](docs/SKINS.md)
- **Looks.** Change his hair, glasses, outfit, extras and colours in Settings → Him → His looks, or switch to Ronin, Kaito, Sora, Nyx, Vesper or Sumi. Drop a character folder or `.zip` there, or open **Add or make your own** and choose one. [Make a character →](docs/CHARACTERS.md)
- **Keyboard, screen readers and less motion.** <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>J</kbd> takes you to his bubble to answer him without the mouse, screen readers are told what he says, and he can sit still if you'd rather he didn't move about.
- **Light on your PC.** An installer of about 5 MB, and about 1 ms of work per frame. He slows to 20 frames per second when idle, 10 while asleep, and stops completely when hidden. (Measured with `npm run bench`.)

**AI helpers (optional, off until you turn them on)**

- **Writing help anywhere.** Select text and press <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>R</kbd> to rephrase it, make it polite or shorter, or explain it. <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F</kbd> fixes the spelling and grammar of whatever you're typing.
- **Tidy folders and find anything.** Files are sorted by what's in them, and you can search your documents and pictures by their contents.
- **“Hey buddy”** *(experimental)*. Say what you want, in your own words: open an app, search, type, play a video, set a timer. He sees what's on your screen, so “close this” and “where's the save button?” just work. No microphone? Right-click him and type the same sentence.
- **Talk to him.** Tell him about your day or ask “why is the sky blue?”, and he answers in a sentence or two instead of taking it as an order.
- **Tools for other apps.** Connect GitHub, Notion or any other MCP server, then ask in your own words. He shows you what he's about to send before a tool changes anything.
- **A phone assistant** *(experimental)*. Ask your PC for a file, or for anything else, from Telegram.
- **Deskbud Mind, our own model, on your PC.** One small model (1.2 GB) does all of it, and it reads the situation, not just your words: what's open, what's on screen, what you just asked. Nothing leaves your PC. Or use your own model: a .gguf file, Ollama, LM Studio, or a cloud API with your key. Turn on only the helpers you want. [How it works →](docs/AI.md)

**[See every feature in detail →](docs/FEATURES.md)**

### Optional extras

Some features use free tools. When one is needed, the buddy offers to install it for you with one click (through winget), or you can install it yourself:

| For | Install |
|---|---|
| Audio and video conversion | `winget install Gyan.FFmpeg` |
| Document conversion (docx, xlsx, pptx → pdf, pdf → docx…) without Microsoft Office | `winget install TheDocumentFoundation.LibreOffice` or `winget install JohnMacFarlane.Pandoc` |
| Video downloads | `winget install yt-dlp.yt-dlp` |

## Privacy

Deskbud has no account, no analytics and no tracking. Everything stays on your PC except the requests below. Three of them carry your own things, and only after you set them up yourself: your phone (Telegram), a cloud model, and tools you add.

| What | When | Sent to | Turn it off |
|---|---|---|---|
| Weather | Only after you set a city | [Open-Meteo](https://open-meteo.com) (the city name or coordinates) | Leave the city empty |
| Hacker News stories | Every 20–40 minutes | [Hacker News API](https://github.com/HackerNews/API) | Panel → **News** tab |
| Update check | About twice a day | GitHub (asks for the latest release) | Settings → Him → Updates → Check for updates |
| Update download | When there's a new version | GitHub (the release's installer and checksum file) | Settings → Him → Updates → Install updates automatically |
| Calendar link | Every 15 minutes, only if you add one | The calendar service the link is from (Outlook, Google, iCloud) | Settings → Calls and meetings → Meetings (remove the link) |
| Sing along | Once per song, only if you switch it on | [LRCLIB](https://lrclib.net) (the song's title and artist) | Settings → Him → What he does → Sing along |
| App updates | A few minutes after start, then every 6 hours | Microsoft's winget catalogue, through winget itself (the same check `winget upgrade` makes); updates download only when you click Update | Settings → Him → Updates |
| Video downloads | Only when you click Video or MP3 | The video site, through yt-dlp | Don't click it |
| AI model downloads | Once, when you switch on an AI helper that needs a model you don't have | GitHub and Hugging Face (the pinned files listed in [docs/AI.md](docs/AI.md)) | Leave the AI helpers off |
| Your own cloud model | Only if you choose a cloud API in Settings → AI | The service you chose (the text, files or messages that helper works on) | Choose Deskbud's model or a local one |
| Alerts on my phone | Only if you link a Telegram bot of your own | [Telegram](https://telegram.org): the alerts you switch on, and what they're about. With phone approvals or replies on, that's the whole command or file change Claude asks about, and its last message | Settings → Phone |
| Phone assistant *(experimental)* | Only if you switch it on, when you message your bot | Telegram: your messages and his answers, and the files (up to 50 MB) and screenshots you ask for. Bot chats aren't end-to-end encrypted | Settings → Phone |
| Tools for other apps (MCP) | Only for tools you add, when you ask for something they do | The app or service the tool belongs to (what you asked, and what he filled in for it) | Settings → AI → Tools |
| GitHub alerts | Every 3 minutes, only if you switch them on | GitHub, through the GitHub CLI with your own sign-in (your pull requests, reviews asked of you, and the main branch of repos you work in here) | Settings → Developers |

**Read on your PC only:** the first pages of new PDFs and Word files in Downloads, to catch due dates (Settings → My day → Catch due dates; only a reminder you say yes to is kept). With classic Outlook open, today's and tomorrow's meeting times, titles, locations and Teams links (never the body), kept in memory.

**Stored only on your PC**, in `%APPDATA%\com.deskbud.app\`: settings (including any calendar link you add), notes, meetings, mood, and the optional activity diary (app and site names plus time spent, never window contents). Backups of the last 7 days and the last 6 hours sit next to it in `backups\`. AI models, the phone assistant's log and its newest 20 voice notes, and a log of crashes (only where in the code, never your text) are in `%LOCALAPPDATA%\Deskbud\`; downloaded updates are in `%LOCALAPPDATA%\Deskbud-updates\`.

**Encrypted:** the details you save for filling in forms, for your Windows account on this PC only.

**Never stored:** clipboard history lives in memory and is gone when Deskbud quits, except clips you pin, which are saved encrypted (Windows DPAPI) so only your account on this PC can read them. Passwords copied from a password manager, and text that looks like an API key or token, are never added to it. "Type along" counts keystrokes but never records which keys. Text shortcuts (off unless you switch them on) keep only the last few characters you type, in memory, to spot a shortcut, and forget them on any click, window switch or pause. "Dance to music" listens to your PC's sound output only while a song is playing (never during calls) to find the beat: it's analysed in memory a few milliseconds at a time and never recorded, stored or sent.

## FAQ

### "Windows protected your PC"

Windows shows this for apps that aren't signed with a paid code-signing certificate, and Deskbud isn't signed yet. Click **More info → Run anyway**. If you'd rather check first, every release is built in the open by [GitHub Actions](https://github.com/nijil71/Deskbud/actions/workflows/release.yml) from this source code, and each release lists SHA-256 checksums of its files.

### Is the keep-alive feature allowed at my workplace?

It only simulates a 1-pixel mouse move and a press of the unused F15 key; it doesn't touch Teams. Whether it's appropriate is up to you and your workplace's policies. You can turn it off, or limit it to your work hours, in Settings → **Keep Teams green**.

### How do I change my work hours?

Settings → **My work hours**. The default is Monday–Friday, 09:00–18:00. Your buddy's whole day follows these: morning coffee, meal break, wrap-up time, and when keep-alive is active. Night shifts that cross midnight work too.

### He's too chatty / I'm in a meeting

Right-click → **Don't disturb me** silences him for an hour, until tomorrow, or until you say so. The tray has it too. **How much he speaks up** is in Settings: **A lot**, **Now and then** or **Hardly ever** (no chatter or break reminders). Meetings and Claude asking for you always get through. He also goes quiet by himself when your microphone is in use.

### How do I uninstall?

1. If you turned on Claude Code alerts, turn them off first in Settings so the hooks are removed from `~/.claude/settings.json`.
2. Windows Settings → **Apps** → **Deskbud** → **Uninstall**.
3. To also delete your notes and settings, delete the folder `%APPDATA%\com.deskbud.app`. For AI models and logs, delete `%LOCALAPPDATA%\Deskbud` and `%LOCALAPPDATA%\Deskbud-updates`.

### Does it work on macOS or Linux?

Not yet. Deskbud relies on Windows features (taskbar position, idle time, built-in OCR). Contributions to port it are welcome.

### Something's wrong

Please [open a bug report](https://github.com/nijil71/Deskbud/issues/new?template=bug_report.yml). Your version number is shown in the tray menu, next to "Check for updates".

## Build from source

You need Windows 10/11, [Node.js](https://nodejs.org) 22.6+, [Rust](https://rustup.rs) and the Visual Studio C++ build tools. [CONTRIBUTING.md](CONTRIBUTING.md#set-up-your-computer) has one-line install commands for each.

```powershell
git clone https://github.com/nijil71/Deskbud.git
cd Deskbud
npm install
npm run tauri dev      # run with live reload
npm run tauri build    # make an installer in src-tauri/target/release/bundle/
```

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).
*Status: application in progress. Current releases are not signed yet.*

- **Committers and reviewers:** [@nijil71](https://github.com/nijil71). Changes from other contributors are merged only after review.
- **Approvers:** [@nijil71](https://github.com/nijil71). Every signed release is approved by hand.
- Only installers built from this repository by the [Release workflow](.github/workflows/release.yml) are signed. Third-party tools Deskbud can use (FFmpeg, yt-dlp, pandoc, LibreOffice) and the optional AI engine and models ([THIRD_PARTY.md](THIRD_PARTY.md)) are not included or signed by this project.
- **Privacy:** see the [Privacy](#privacy) section. Deskbud sends nothing about you unless you connect something yourself (a Telegram bot, a cloud model, a tool). Its network requests are listed there, and each one can be turned off.
- **System changes:** Deskbud starts with Windows only if you choose it, simulates a 1-pixel mouse move and an F15 key press only when keep-alive is on, and changes `~/.claude/settings.json` only when you turn on Claude Code alerts. It can be removed from Windows Settings → Apps.

## Contributing

Bug reports, ideas, new animations and code are all welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md). It covers setup, how the code is organised, and how to open a pull request. Please follow the [Code of Conduct](CODE_OF_CONDUCT.md). To report a security problem, see [SECURITY.md](SECURITY.md).

## Built with

[Tauri 2](https://v2.tauri.app) and Rust for the Windows side, TypeScript and SVG for the buddy (no images: every part of him is drawn and animated in code), [Open-Meteo](https://open-meteo.com) for weather, the Windows OCR engine for reading text, and English Wikipedia's [Did you know](https://en.wikipedia.org/wiki/Wikipedia:Did_you_know) hooks for the brief's fun facts (CC BY 3.0, by Wikipedia's editors, via the [enwiki-did-you-know](https://huggingface.co/datasets/derenrich/enwiki-did-you-know) dataset).

## License

[MIT](LICENSE). Use it, change it, share it.
