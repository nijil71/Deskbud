# Changelog

All notable changes to Deskbud are listed here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed
- Right-click menu redesigned around standard menu conventions: it now works from the keyboard (arrow keys, Home/End, typing a letter, Enter/Space, Esc) and gives the keyboard back to the window you were in when it closes; clicking another app closes it, like any menu. Always three tiles (Focus becomes Pause/Resume, Stop moves next to the status), things that want you (Claude, a question, the shelf, loose ends, a copied link, plan usage) in their own group at the top so the rest never moves, labels that fit, "…" on items that open something more, switch hints that don't make rows jump, and Settings / Hide buddy as a labelled footer instead of small icon buttons. During a call, "Turn down background apps" now means "not during this call" instead of switching meeting hush off for good. Quicker, calmer open animation; hover hints appear at once for neighbouring items, and on keyboard focus.

### Added
- Shelf: for moving files between places that aren't on screen together (Explorer → a browser upload box, three folders → one email). Drop files or folders on him and press **Hold it** (or Shift-drop); your newest screenshot and newest download also show up by themselves for 15 minutes. While there's anything on it, a little box sits at his feet: drag the box onto any app to drop everything, or click it to pick one item. Works wherever you can drop files from File Explorer (folders, the desktop, Outlook, Teams, browser upload boxes, Word…). Dropping makes a copy, so the originals stay put. Files you move or delete drop off by themselves.
- Claude plan usage: comes on automatically when Claude Code is connected (switching it off sticks). Where the status line isn't available (the VS Code panel doesn't run it), he estimates from Claude Code's local logs instead, like ccusage: when your 5-hour window started and resets, and how busy it is compared with your busiest window of the past week, clearly marked as an estimate. If there are no numbers, right-click → Claude plan… says why. Details:
- Claude plan usage (Settings → Claude Code → Show my plan usage): how much of your Claude Pro / Max 5-hour window and week is used, from Claude Code's own status line data. Right-click → Claude plan shows both with reset times; he gives a heads-up at 80 % and 95 %, and says when a busy window resets. If you have your own status line it keeps working (Deskbud runs it), and turning this off puts it back. Only the percentages and reset times are saved.
- End-of-day loose ends: at wrap-up time he lists repos with uncommitted changes, unpushed commits, branches with commits no remote has, or stashes, from the folders your recent Claude Code sessions used plus any you add. Click a repo to open it. Read-only git; also in the right-click menu when there are any.
- Dance to music: when a song plays (Spotify, Apple Music, YouTube, anything), he finds its beat and dances on it, in a style that fits the song: sway, chill, groove, bounce, disco or rock, re-picked every 8 bars, with a big jump when the song drops. To find the beat he listens to the PC's sound output while music plays (no microphone); it's analysed in memory and never recorded, stored or sent, and never during calls. Settings → Look & personality → Dance to music.
- Meeting hush: during calls, background apps that eat CPU (OneDrive, Dropbox, Google Drive, game launchers, builds, video encodes) go into Windows' Efficiency mode so your call gets the CPU first, and get their usual speed back when the call ends (or when Deskbud quits). They keep working, nothing is closed. Call apps, browsers and Windows itself are never touched. Settings → Meeting hush, where you can edit the list; during a call the right-click menu says what's turned down.
- Focus guard: during a focus round, switching to a distraction (YouTube, Reddit, Instagram… or any program, e.g. discord.exe) gets a gentle nudge with **Back to work**, **5 more min** or **End focus**. Nothing is blocked, a quick alt-tab through is ignored, and he stays quiet in calls and Quiet mode. Edit the list, or turn it off, in Focus → Focus guard.

## 1.0.11 - 2026-12-01

### Added
- Outline: a thin light edge around his hair, arms and legs, so he stays visible on dark wallpapers (invisible on light ones; Settings → Look & personality → Outline, on by default).
- Hover text in the right-click menu: the small entries now say what they do, with their keyboard shortcuts (Launcher: Ctrl+Alt+Space, Clipboard: Ctrl+Alt+V, Pin a screenshot: Ctrl+Alt+T for windows), and show their full name when it's cut off.

### Fixed
- Signs he holds up ("Claude!", meeting and page signs) were partly hidden behind his arms. He now holds them by the corners with his arms behind the sign.
- Longer sign text ran off the edges of the sign; it now wraps onto two lines and shrinks to fit.

## 1.0.10 - 2026-11-30

### Added
- Weekly time reports: My day now has a **Day | Week** switch. The week view shows your hours each day, the time per workday, calls, focus rounds, what you worked on and your focus sessions, compared with the week before. Click a day to open it.
- Timesheets: **Copy as table** (Markdown, ready for Teams, Word or a ticket) or **Save CSV** (Documents › Deskbud). Each project, document and site gets its hours per day, and the rest of your desk time is "Other", so each day adds up.
- A weekly recap on the last working day of your week ("This week: 32h at the desk, mostly Deskbud. 9 focus rounds."), with a button to open the week.
- **Ctrl + Alt + T** keeps the window you're in on top of all others; press it again to let go (can be turned off in Settings → App).
- **Pin a screenshot** (right-click menu): snip an area and it floats above everything as a reference. Drag it, scroll to resize, Ctrl+scroll to make it see-through, double-click or Esc to close, or save it to Pictures › Deskbud. Dropped pictures get **Pin to screen** too.
- Who's using this file: drop a file that another program has open and the buddy says which program. He can switch to it or ask it to close the normal way, so it can still offer to save your work.
- Allow or deny Claude Code's permission requests from the buddy's bubble (Settings → Claude Code, off by default). He shows the tool and the command or file, with **Allow**, **Deny** and **In terminal**. He never answers on his own. If you're away, or already in your terminal or editor, Claude asks in the terminal as usual, and so it does if you don't answer within a minute.
- Page me from scripts: `deskbud --page "Build finished"` makes him hold up a sign until you click it, and `deskbud --ask "Deploy to prod?" --yes Deploy --no Wait` waits for your answer and prints it (exit code 0 yes, 1 no, 2 no answer, 3 Deskbud isn't running). Settings shows both commands ready to copy. Works for builds, scheduled tasks and AI agents.
- If a question's bubble gets covered, right-click shows **Answer: …** to bring it back.

### Changed
- The diary keeps 90 days instead of 21, then keeps weekly totals for older weeks. Older days live in a separate `history.json`, so the main settings file stays small.
- Dropped pictures offer **Pin to screen** instead of **Pin to launcher**.
- Standup notes for older days no longer repeat the date in their heading.

### Fixed
- Settings: work hours (and other changes made in the same visit, like reminders or news keywords) could jump back after the first change, because the open tab kept editing an outdated copy of your settings.

## 1.0.9 - 2026-11-30

### Fixed
- The installer showed a generic icon instead of Deskbud's. The setup file, installer and uninstaller now use the Deskbud icon, and the installer pages show Deskbud artwork (the MSI too).

## 1.0.8 - 2026-11-30

### Changed
- Smooth movement: walking, climbing and being thrown are much smoother. He now moves inside a see-through window that covers his screen, instead of the whole window being moved a pixel at a time (Settings → Look & personality → Smooth movement, on by default).
- Planted feet: when he walks or runs, the foot on the ground stays put instead of sliding along the taskbar (it slid about 8 px every step), and his hips dip as each foot lands.
- Smoother transitions: when he switches from one thing to another, his arms and head carry their motion into the next move instead of stopping dead, and he no longer snaps back to standing in a single frame when he finishes something.
- Smoother animation: frames are now evenly spaced at every speed. Idle runs at 20 fps (was an uneven 24), and the springs behind hair, head and mouth give the same motion at any frame rate. His breathing pace varies a little from breath to breath, he blinks when his gaze jumps, and his hair tips trail a moment behind when he moves.
- Jumps no longer pop at take-off or at the top of the arc.

### Fixed
- Walking to your other screen: he walks off one screen and onto the next from its edge, at that screen's own size and floor. He used to get stuck halfway looking cut in half (screens with different scaling or heights), or turn back to the first screen.
- Lighter on your PC: some actions started a second animation loop, so he could end up drawing twice as often as needed.

### Removed
- "Go to other screen" in the right-click menu. He still goes on his own (following you, or wandering in Chill mode), and you can drag him over.

## 1.0.7 - 2026-11-30

### Added
- QR codes: snip one with **Copy text** (or drop an image with one) and its contents go to your clipboard, with an **Open** button for links.
- **Ctrl + Alt + M** mutes your microphone for every app (Teams, Zoom, the browser). A red tag sits next to your buddy while it's muted, he goes "shh", and during calls the right-click menu has a Mute microphone switch. Turn the hotkey off in Settings → App.
- Pin clips: star a clip in Clipboard history and it's kept across restarts, encrypted so only your Windows account can read it (up to 50).
- **Ctrl + Alt + V** pastes what you copied as plain text, without fonts, colours or links. Turn it off in the Clipboard tab if AltGr+V types a character on your keyboard.
- Your PC stays awake while a conversion, video download or tool install is running, so it finishes even if you walk away. The screen can still turn off.
- Name your focus sessions: "What are you working on?" in the Focus tab (recent tasks are one click away). The buddy mentions it when you start, and your standup notes list each task with its sessions and time.

## 1.0.6 - 2026-11-30

### Added
- One-click install of the free helper tools (FFmpeg, yt-dlp, pandoc, LibreOffice): when a conversion or video download needs one, the buddy offers to install it for you.
- Claude Code session counter: right-click shows "Claude · 2 working · 1 needs you" while sessions are live; click it to see each project and how long it has been going. Uses two new hooks (PostToolUse, SessionEnd), added automatically if you'd already connected Claude Code.
- Choose what's in the right-click menu (Settings → Right-click menu). Clipboard, Reminders and Animation lab can now be added; every existing entry can be hidden.

### Security
- Clipboard history no longer keeps passwords and keys. Anything a password manager marks as private (1Password, Bitwarden, KeePass and others) is skipped, as is text that looks like an API key, token, private key or a URL with a password in it.

## 1.0.5 - 2026-11-30

### Added
- Hidden from screen sharing: people in your call, recordings and screenshots don't see the buddy, but you still do. On by default; turn it off in Settings → Look & personality.

### Fixed
- The buddy no longer walks away while his right-click menu is open.

## 1.0.4 - 2026-11-25

First public release.

### Added
- Ready-made Windows installers published on [GitHub Releases](https://github.com/nijil71/Deskbuddy/releases).
- The buddy tells you when a new release is out (about twice a day it asks GitHub; turn it off in Settings → App).
- Installer now sets up Microsoft WebView2 automatically if it's missing.
- Open-source project files: license (MIT), contributing guide, code of conduct, security policy, issue and pull request templates, CI.

### Changed
- Default work hours are now Monday–Friday 09:00–18:00. Your saved hours are not touched.
- Updated build tools (Vite 8, TypeScript 7) and dependencies.

## 1.0.3 - 2026-11-25

### Added
- Two screens: the buddy walks (or hops) to your other monitor, follows you there, or goes on request.
- Short-term memory: what you were doing, a running focus timer and today's work tracking survive a restart.
- Daily backups of your settings and notes (last 7 days), restored automatically if the file is damaged.

### Fixed
- Claude Code alerts now fire reliably for long tasks and permission prompts.

## 1.0.2 - 2026-11-25

### Fixed
- Copy text (OCR) no longer leaves the Snipping Tool's auto-saved screenshot behind.

### Added
- Copied video links offer a download.

## 1.0.1 - 2026-11-25

### Added
- File converter: drop a file on the buddy to convert images, audio, video and documents.
- Local self-update for builds made with `npm run release`.
- Claude Code alerts when a long task finishes or needs permission.
- Copy text from anything on screen (Windows OCR).
- Video and MP3 downloads through yt-dlp.
- Typing-along and work-state tracking.
- Cursor games, touch zones and high fives.
- Daily comic and private activity diary.
- Hacker News stories.
- Mood and memory system.

## 1.0.0 - 2026-11-23

- First version: the animated buddy, Teams keep-alive, focus timer, reminders, meetings, notes, clipboard history, launcher and weather.

[Unreleased]: https://github.com/nijil71/Deskbuddy/commits/main
