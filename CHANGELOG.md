# Changelog

All notable changes to Deskbud are listed here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- My day: a cross-agent attention inbox for Claude Code, Codex and Cursor. Waiting, stuck and finished sessions share one local queue, with Go to it, Allow / Deny when a permission is pending, and Dismiss.
- The taskbar buddy shows a live attention pill whenever that inbox has something waiting, stuck or finished. Click it for a compact quick-inbox above him, with the same actions, without opening the panel.
- My day: a shareable agent day card (tasks finished, approvals, longest run, agent mix) with your current character, Dark / Paper themes, Copy image and Save PNG. Built only from hook logs on this PC.
- Focus tab: four circular timer faces (dotted radial, sweeping arc, liquid wave, breathing rings) and a Dark / Paper dial. Deskbud remembers the face and surface you pick.
- Small panel motions: a sliding tab pill, copy icons that blur into a check, rows that collapse when deleted, hold-to-clear on destructive buttons, a shake on rejected input, and quicker tooltips once you've seen one. His right-click More list can open beside the menu, and a safe-triangle keeps it open while you move toward it.
- Richer Allow / Deny previews: file edits show a short old → new snippet, and shell commands still show in full with scrolling.
- Claude plan usage also shows this session's cost and context-window use when Claude Code's status line sends them.
- Optional Codex CLI and Cursor hooks, with one-click setup in Settings → Developers, plus a documented `deskbud --agent` interface.
- The launcher (Ctrl+Alt+Space) finds Deskbud's own tools as well as apps, folders and sites.
- Custom skins. Settings → Buddy lists Default, Night, Color, Neon and Paper, plus any packs in `%APPDATA%\com.deskbud.app\skins\`. Open skins folder, Reload, and Create starter template sit beside the picker. A pack is a folder with `skin.json` (palette colours and optional SVG layers) or a single `.json` file. SVG is sanitised before it is drawn. If a custom skin is missing, he falls back to Default. See [docs/SKINS.md](docs/SKINS.md).
- Character customizer. Settings → Buddy changes the built-in buddy's hairstyle, glasses, outfit, extras and colours, live, and can save the look as a skin.
- Custom character packs. Settings → Buddy: drop a folder or `.zip`, or press Import folder / Import .zip. Missing states use idle. See [docs/CHARACTERS.md](docs/CHARACTERS.md).
- Built-in characters. Settings → Buddy can switch Default Deskbud for Ronin, Kaito, Sora, Nyx, Vesper or Sumi. Those six are drawn on the live rig, with their own hair, clothes, neck, sleeves and shoes.

### Fixed
- Answered or timed-out agent permissions no longer come back as Waiting, cancelling Save PNG no longer writes a file, and the day log no longer keeps permission command details.
- Built-in characters have rounded sloping shoulders, short necks under raised collars, Kaito's curved fringe, and Sora's clean hoodie hem with collar headphones. The Character picker shows those live-rig drawings, labels Character and Skin, and centers imported pack thumbnails.

### Changed
- README, winget manifests and Scoop manifest match the v2.0.0 release (about 3 MB, `nijil71/Deskbud`).
- The panel is quieter to scan: Settings drops section subtitles and restating hints, Help and News rows are fully clickable, Clipboard and Launcher use one list with hairline dividers, and Hacker News shows story-shaped placeholders while it loads.

## 2.0.0 - 2026-12-23

### Added
- AI helpers, optional and off until you switch them on: in the welcome (the new AI helpers step, which starts on "Not now") or in Settings → AI, one by one. Text actions (select text, Ctrl+Alt+R: rephrase, polite, shorter, explain, summarise), Fix where I'm typing (Ctrl+Alt+F), Fix typos as I type (Windows' spell checker, no download), Tidy folders with AI, Find anything, and, as experiments, “Hey buddy”, a Phone assistant over your Telegram bot and Start the writing model early. They all run on Deskbud Mind, our own small model (1.3 GB, trained from Qwen3.5 2B), on your PC. It downloads in the background when you switch the first helper on (from Hugging Face, with a copy on GitHub), checked against their SHA-256 and resumed after a restart. Each switch shows its download size first. Or use your own model for any of them: a .gguf file, a model server on your PC (Ollama, LM Studio, llama.cpp) or a cloud API with your key, which is kept encrypted for your Windows account. Everything is in [docs/AI.md](docs/AI.md), and the licenses are in [THIRD_PARTY.md](THIRD_PARTY.md).
- Deskbud Mind, our own model. One small model does everything the AI helpers do, instead of a different one per job. It reads the whole situation, not just your words: the window in front, the other windows and tabs, the buttons in view, what you asked a moment ago, and what the speech recognition heard, even when it heard you wrong. Then it says what to do, step by step. It also writes: fix, rephrase, polite, shorter, explain, summarise. It reads pictures for Tidy, Find and the phone assistant. Trained on made-up examples and public data, with nobody's real speech, screens or text; Apache-2.0, and its page is on [Hugging Face](https://huggingface.co/nmnijilkhan/deskbud-mind).
- “Hey buddy” *(experimental)*. Say “Hey buddy”, or hold Ctrl+Alt+B, then what you want: open an app, search, type where your cursor is, play a video, set a timer. Keep talking after “type …” and he keeps typing; “delete the last sentence”, “change this to that” and “undo” edit it. “Where's the save button?”: he flies over and points at it. Your voice is understood on this PC and never saved or sent, and the microphone is let go during calls. Needs 6 GB of RAM.
- A fun fact to start your day. The start-of-day brief now ends with one of Wikipedia's "Did you know" facts, a new one each day and none repeated until you've seen them all. Click it to read the article. They come with the app, so nothing is fetched. Settings → Work day → End it with a fun fact turns it off.
- Reply to Claude from your phone (Settings → Phone, off by default). When Claude Code finishes while you're away, your phone gets the last thing it said. Reply, and Claude carries on in the same session as if you'd typed it at the desk. It stops waiting when you come back, when you tap Let it stop, or after 8 hours.
- He goes crazy. Right-click → Go crazy picks a stunt: a jetpack flight with a loop-the-loop and a superhero landing, a breakdance headspin, curling into a ball and bouncing round the screen like an old DVD logo until he hits the corner, zoomies, ninja smoke-teleports, or fireworks. In Chill mode he sometimes shows off on his own (never in Work mode). Shake him hard while you drag him and he lands with the zoomies. Type fast for a long stretch and his laptop catches fire (at most every 45 minutes). A Claude task that ran 10 minutes or more ends in fireworks, and a merged pull request gets a headspin. All of them are in the Animation lab under Crazy.
- He reacts to what you do in Windows, each time with the buttons you'd want next. Copy or cut files in Explorer and he reaches up and snatches them out of the air (Hold it, Zip it). A download or a screenshot drops into his arms (Open, Show in folder; an installer comes with a word of caution). Plug in a USB stick and he holds it up with its free space (Open, Eject, which waits until Windows says it's safe to pull out), and waves it goodbye when you unplug it. Empty the Recycle Bin and he sweeps up and says how much space came back. When your system drive is nearly full he strains under a box, once a day (Empty the bin, Storage settings). When the internet drops he's left holding a cut cable, and he cheers when it's back. Type a sentence with Caps Lock on and he holds up a sign. Settings → Buddy → React to my desktop turns it all off. The scenes are in the Animation lab under Desk.
- A welcome for new installs, in place of the six-bubble tour. A small window opens beside him with one question per screen while he acts out each answer: your name, what he should help with (staying Available, breaks, focus, calls and meetings, Claude Code, GitHub), your working hours (with presets, late and night shifts included), one-click connections for what you picked (Claude Code, GitHub, classic Outlook), and how much he should speak up. It ends with a list of exactly what he'll do. About a minute; Skip or ✕ keeps the usual settings. Run it again from Help → Set me up again.
- First steps on the taskbar after the welcome: right-click him, drop a file on him, rub his head. Each is ticked off the moment you do it, wherever you found it, and a small sparkle button beside him shows what's left (right-click it to hide them). They go away once done, or after a week.
- Yeet. Drop files or a folder on him and press Yeet: a full wind-up throw, and they go to the Recycle Bin (never deleted for good; Windows asks first if something can't go to the bin).

### Changed
- He stays clear of the sides of the screen: his whole body, hair included, stays at least 10 px from the left and right ends when he walks, is thrown or flies. Peeking at a screen edge is now leaning out over it, not walking off it.
- A new Settings. Sections are listed on the left (Basics, Buddy, Right-click menu, Work day, Focus, Calls, Shortcuts, Phone, AI, Developers and App) and open one at a time, instead of one long page; search still looks through all of them. Each setting has one short line of explanation, and More says the rest. The window is wider to fit; in a narrow one the list moves on top.
- Try his look on. Under Settings → Buddy he stands beside the choices and wears each skin, accessory and size as you pick it, on a light and a dark background at once.
- Change any hotkey. In Settings → Shortcuts, click a hotkey's keys and press new ones, the AI helpers' included. It says so when another app already has them, or when they also type a character on your keyboard (Ctrl+Alt is AltGr on many). The Launcher's can be turned off now too.
- A calmer right-click menu. The top line is the one thing worth knowing now: your next meeting with Join, a focus round with Stop, or how long you're free. When more than three things need you, two show and the rest are a click away. Quiet is one button: it starts with an hour, and a row under it makes that until tomorrow or always.
- Decide what's in his right-click menu. Settings → Right-click menu puts each entry in the menu, under More, or off, and a small copy of the menu shows the result.
- Every setting is now in Settings. Water, stretch and eye breaks, your calendar and the start-of-day brief are under Work day (the Reminders tab is gone, and Right-click → Reminders opens Work day). Focus guard and background noise are under Focus, the stories he shares under Buddy, and the activity diary under App. The Focus, News and My day tabs each link to their settings.
- All your keyboard shortcuts are in one place (Settings → Shortcuts), and the city for the weather saves like every other field, with no Set button.

### Fixed
- "Start with Windows" was shown as on for new installs but never actually turned on, so he didn't start with Windows until you flipped it in Settings. The welcome now turns it on (or leaves it off if you say so).
- Show in folder opened the wrong folder for a file with a comma in its name (like "Image Jun 10, 2026.png"). It now opens the file's own folder with the file selected.

## 1.0.19 - 2026-12-09

### Added
- Alerts on my phone (Settings → Alerts on my phone). Link your own Telegram bot and get a message when the laptop's battery runs low: at 20%, at 10%, and a last one just before Windows puts the laptop to sleep. You can also get one when the charger is unplugged or the battery is full. Messages go from your PC straight to your bot, with no Deskbud server in between.
- While you're away from the desk (PC locked, or untouched for 2 minutes), your phone also hears when Claude finishes or needs you. It gets `deskbud --page` messages, and `deskbud --ask` questions with their buttons; your tap answers the script. You can allow or deny Claude's permission requests from your phone too (off by default). Claude waits up to 10 minutes, and if you come back first the request moves to his bubble.
- Start-of-day brief. Early in each working day, one bubble shows what's ahead: your meetings and time in calls, your longest free stretch, GitHub things waiting for you, repos with unpushed work, and the weather, with Copy standup. Right-click → Today's brief shows it any time.
- Smart clipboard. Copy a token (JWT), a timestamp, a colour, JSON or URL-encoded text and he says what it is, with buttons to prettify, minify or decode it. A token's contents never leave your PC.

### Changed
- One Quiet mode. Chill · Work · Quiet replaces Do not disturb and Chattiness, in the menu, Settings and tray. Your old settings carry over.
- Bubbles take turns by how much they matter. A reminder waits behind Claude asking or a meeting, then comes back, still clickable.
- Claude's permission bubble shows the whole command and scrolls. It has no Allow button when the command had to be cut, and no button is highlighted in advance.
- The right-click menu opens short, with More… for the rest. Settings are grouped by task and have a search.
- The poke, drink and turn animations are redone, with a bigger bottle.

### Fixed
- Opening his menu, Settings or a snip no longer opens the menu bar of the app you were in (Notepad's menu, Office's key tips), so your next keystroke lands in your text.
- With Smooth movement on, his screen no longer stays stuck catching every click after a cancelled press (Alt+Tab, Win+L, touch).
- Clipboard history no longer cuts its last line in half.

## 1.0.18 - 2026-12-07

### Added
- My day lists every app you used, adding up to your total time at the desk. Each app has its projects, documents and sites underneath, and sites are named from the window title (any site, not a fixed list). A page's own text is never stored.
- Tracking continues while he's hidden. It covers the desktop, the Start menu, file dialogs, Deskbud's own panel and Store apps (by their real names). Listening on a call or watching a video counts as time at the desk.

### Changed
- He holds signs up high on a picket stick, with a quick reaction before he raises it. This includes Claude's "Your turn".

### Fixed
- He stays put while a bubble with buttons is open (App updates, Brightness, the shelf, a reminder) for up to a minute, so the buttons don't move away from your pointer. They also hold still while he dances or hops in place.
- A timed bubble no longer closes while your pointer is on it.
- The heavy-box animation no longer reuses the sign pose.

## 1.0.17 - 2026-12-04

### Added
- Quick buttons beside him that show up only while they're useful and work in one click: sing along while a song plays, mute in a call, loud headphones, dev servers and app updates. The focus ring is clickable too.
- App updates show their progress as they download and install ("25% - 16.2 MB of 65.0 MB"), and the updates list pages through every app instead of stopping at "and 26 more". Right-click the updates button to hide it until tomorrow or until more updates arrive.
- My day gives Remote Desktop, Windows App/AVD, RDCMan, Citrix, Horizon and WorkSpaces their own line, named after the machine when the window title has it.
- During a Claude session he sometimes fixes his glasses, looks around or stretches between reactions instead of going straight back to the laptop.

### Changed
- Smoother, more deliberate movement. His joints settle in order (hips first, head last), so moves no longer start and stop all at once. Blinks close quickly and open slowly, his eyes dart and his head follows, and his breathing has a natural rhythm.
- Standing still, he rests his weight on one leg and shifts it now and then. His fidgets are clear poses he holds for a moment.
- Waving, hopping, celebrating, stretching and looking around were redone with a wind-up, a clear pose, a hold and a release.
- Walking: he leans into the first step, sinks a little with each step and slows to a stop. Sitting: he actually sits down and stands up instead of sliding, and his legs swing now and then rather than nonstop.

### Fixed
- A white window frame with a close button could appear around the whole screen he was on.
- Hopping onto an auto-hiding taskbar: he lands on it, falls when it hides, and no longer floats above the screen edge.
- The rain umbrella no longer cuts into his hair, and tall props lift his speech bubble out of the way.
- A song already playing when Deskbud starts is now noticed.

## 1.0.16 - 2026-12-03

### Fixed
- With the right-click menu on his right, the hints for its items came out as a narrow strip, a word or two per line. They're the same full width now as on his left.

## 1.0.15 - 2026-12-03

### Added
- App updates: he tells you when your apps have newer versions (through winget) and updates them in one click. Right-click → App updates.
- Brightness for every screen, external monitors included: right-click → Brightness (when a second screen is connected).
- Sing along: while a song plays he shows its words in time (lyrics from LRCLIB; off until you switch it on in Settings).
- Look after my hearing: he counts loud headphone listening against the WHO's safe weekly amount and offers to turn it down when it's too much.
- Focus for any length: right-click → **Custom** under the Focus tile turns into a minutes field (1 to 240). Type the minutes and press Enter.
- Text shortcuts: type an abbreviation like `;addr` in any app and it turns into your text (an address, a signature, a canned reply). `{date}`, `{time}` and `{clipboard}` fill themselves in; text with line breaks is pasted, and your clipboard is put back. Settings → Text shortcuts (off until you switch it on). Only the last few characters you type are kept, in memory, to spot a shortcut; nothing is stored or sent.
- Dev servers: right-click → Dev servers lists what's running on which port (node, python, java, dotnet…, named like "vite · :5173 · shop"). Click one to open it in the browser, or Stop the one that's in your way. Type a port in the launcher (`3000`, `port 3000`) to see what's using it. Windows' own services and the Docker/WSL relays are never stopped.
- GitHub alerts: he tells you when your pull request is approved, gets change requests or is merged, when its checks fail, when someone asks for your review, and when checks fail on the main branch after your push, at a good moment (never in calls or focus rounds). Right-click → GitHub · n shows what's waiting for you. Uses the GitHub CLI with your own sign-in; Settings → GitHub installs it and opens the sign-in if needed. Off by default.

### Changed
- A shorter right-click menu: the switches (Keep Teams green, Pause chatter, Background noise, Mute mic…) are now toggle tiles, two to a row, like Windows' Quick Settings. What each one does shows when you point at it.
- A smaller download: the installer is 1.9 MB, down from 2.1 MB (the app is now built for size).
- The menu, its hints and his speech bubbles stay full size when you make your buddy smaller, and still fit when his window is only his own box (at a screen's edge the menu used to run off the side; now he steps in from the edge to make room for it). At 80% the text used to shrink to about 9px.
- The right-click menu opens beside him instead of over him: on his right, or his left when he's near the right edge of the screen. With Smooth movement off it still opens over him, since his window is only his own box.

### Fixed
- After using the right-click menu, your typing went nowhere until you clicked back into your app: the keyboard now goes back to the window you were in.
- Dev servers and GitHub lists: Stop and the rows couldn't be clicked (the click went to the window behind).
- He keeps walking if you put the mouse on him: now he stops and waits until you move it off.
- Settings is easier to use with a screen reader and a keyboard: every field has a name, small buttons are at least 24×24 px, the note colours have names, and red buttons are easier to read.

## 1.0.14 - 2026-12-03

### Added
- Daily life: he has needs now (fun, company, curiosity, rest) that run down over the day, and he does something about them, as a little routine at a place on your desktop instead of one random animation at a time. Coffee by the clock when he's tired, a book in his favourite spot, a wander to the far end of the screen (or up a window, or to your other screen), coming over to keep you company, setting up his laptop next to you while you code, a nap that ends with a start. Something more important (a reminder, a meeting, you picking him up) pauses the routine and he carries on afterwards; you leaving, a focus round or typing ends it. His favourite spot is wherever you pet him most. He notices more, and gets used to things: a window dropped on him startles him the first time, annoys him the second, and after that he just shuffles out of the way; tossed about he gets dizzy, then grumpy, and if you keep going he starts to enjoy it. When you're stuck (lots of deleting, hopping between help sites) he comes and sits with you, and hops for joy when you get going again; in deep focus he keeps to quiet things near you. Flicking between apps like mad makes his head spin, a cursor whizzing past makes him whip round, and when a song stops mid-bop the headphones come off. What he says fits the moment now: about 180 lines, each tagged with when it applies (third coffee of the day, a Friday afternoon, rain outside, you being stuck, the window that's landed on him twice), and the most fitting one wins. He doesn't repeat a line for two days while he has others, still within the hourly bubble budget; Settings → Chatter sets how talkative he is (Quiet: none). And he remembers: one small record per day (when you were around, pets, tough moments, focus, songs), kept for 60 days on this PC only. Looking back over it he notices patterns and now and then brings one up: "Late one again? That's 3 this week", "You're in early today!", "Yesterday was a tough one. Fresh start today", "your song this week", how many days in a row you've been together. He also learns what you like: whatever you tend to pet him during, he does a bit more of. Pausing or clearing the diary in Settings → Privacy covers his memory too. Settings → Look & personality → Daily life (on by default; off brings back the old random picks).
- Meeting warnings from your calendar: classic Outlook is read on this PC while it's open (no setup, nothing leaves the PC, Outlook is never started for you), and calendar links (.ics) from the new Outlook, Outlook on the web, Google Calendar or iCloud work too (Reminders → Calendar). The 5-minute and 1-minute signs now have a **Join** button for Teams, Zoom, Meet and Webex links (Teams links open straight in the Teams app). Declined and cancelled meetings and "free" time are skipped. Right-click shows the next meeting once it's within the hour; a focus round that runs into a meeting says so when it starts; reminders wait until after a meeting that's about to begin. Hand-added meetings still work.
- Updates install themselves: when a new version is out, he downloads its installer in the background, checks it against the release's checksums, and installs it the next time your PC is locked or you've been away 10 minutes (never during a call or a focus round), then says what's new. **Update now** does it straight away. Settings → App → Install updates automatically (on by default). MSI installs, and anyone who switches it off, get the Download button as before.
- A short tour on the first day (six bubbles, each acted out), and again any time from Help or the tray.
- Help: every feature in one searchable list ("mute", "pdf", "meeting"…) with Try / Open buttons. The **?** in the panel's header, right-click → Help…, or tray → Help & tour.
- Tips at the moment they'd help, for features you haven't found yet: snipping → Copy text; lots of copying → clipboard history; after a call → Ctrl+Alt+M; Claude Code in a terminal → notifications. At most one a day, each only once, never on the first day; wave them away twice and they stop.
- Watch Claude work: while a Claude Code session works, he acts out what it's doing. He reads a book while it reads files, types on his laptop while it edits, sweeps a magnifying glass while it searches, hammers while it builds, shakes a flask while tests run, carries a box in while packages install, files a folder for git, ticks off a list while it plans, scrolls his phone while it reads the web, waves a wand when it hands work to a sub-agent, and rests his chin on his hand while it thinks. When it's waiting for you he holds up "Your turn". A build or test that runs over a minute and a half makes him sweat. Each pose stays at least 3.5 s, so quick bursts of tool calls don't make him flicker, and every 4 minutes or so he takes a short break for his own day (except while a session is waiting for you).
- Helpers for your other sessions: each extra Claude Code session gets a little ink helper at his feet (up to four, then "+N"). A helper shows what its session is doing with a small icon, jumps with a red "!" when it needs you, and gives a green tick when it finishes. Hover to see the project; click to go to that session's window. The sessions list (right-click → Claude) now says what each one is doing too. Settings → Claude Code → Act out what Claude is doing (on by default). This adds one more hook (PreToolUse), added automatically if Claude Code is already connected. It records only the kind of tool (read, edit, test, build…), never the command, file or query.
- "Go to it" for Claude Code: the "Claude finished" and "Claude needs you" bubbles, and the sessions list (right-click → Claude), take you straight to that session's terminal or editor window (Windows Terminal, a console, VS Code, Cursor…). Deskbud works out the window when you send a prompt, from the window you typed in.
- Sound when Claude is waiting (Settings → Claude Code, off by default): if Claude has finished or needs you and you've been in another window for 2 minutes, a chime plays once, or soft waiting music until you go back (at most 3 minutes). Going to that window, or clicking the bubble, counts as answering. Never during calls, in Quiet mode or when the PC is locked. Made on the fly, no audio files.

### Changed
- The right-click menu's footer is Settings… · Help… · Hide.

### Fixed
- Wellbeing reminders came in bunches: reminders with the same interval came due together, so you'd get water, stretch, eyes and posture within a minute every hour. Now two different reminders are always at least 10 minutes apart, and they stay spread out.
- Changing a reminder's interval in Settings now applies straight away (it used to wait until that reminder had shown once more).

## 1.0.13 - 2026-12-02

### Added
- Pause music for calls: when a call starts, whatever is playing (Spotify, a YouTube tab, any player that shows in Windows' media controls) pauses, and plays again about 10 seconds after the call ends. Only what he paused is resumed; call apps are never touched; quitting mid-call doesn't start anything. During the call the right-click menu shows what's paused, and switching it off plays it now. On by default; Settings → Meeting hush → Pause music and videos during calls.
- Background noise: brown noise, pink noise, rain or waves, made on the fly (no audio files, so the download stays small), so it never loops audibly or fades out by itself. Right-click → Background noise plays it any time; Focus → Background noise picks the sound and volume, and can play it during every focus round (stopping for breaks). It stops for calls, when the PC locks and when you've been away a while, and doesn't make him dance.
- Focus length from the right-click menu: a row under the tiles starts a 10, 15, 25, 45 or 60 minute round in one click (the length you pick becomes the Focus tile's default). During a round or break the same row offers **+5 min** and **Break now** / **Skip break**.
- Heads-up before a focus break: in the last 90 seconds of a round he says the break is coming (at a pause in your typing, or with 25 seconds left regardless), with **+5 min** if you're in the middle of something.

### Fixed
- He no longer moves or acts while the right-click menu is open. A forced animation (Pause chatter's "shh", a reminder, a focus round starting, a Claude notification) used to replace his "hold still" pose, after which he could walk off mid-menu. Now nothing but the menu can move him until it closes; reminders wait for it.
- Dragging files out of the shelf dropped them back on the buddy (his "Ooh, nice picture!" bubble) instead of in Teams, a chat, Claude Code or a folder, whenever smooth movement was on. His see-through window now lets the drop through to whatever is under the cursor.
- The right-click menu's header no longer shrinks a few pixels when a focus round starts, so nothing below it moves.

### Changed
- Reminders wait for a natural pause: a water, stretch, eye or posture reminder that comes due now shows when you've just finished something, stopped typing or switched apps, instead of in the middle of a sentence. If you're deep in work it waits up to 20 minutes, then takes the next moment you aren't typing. The break at the end of a focus round is announced once you stop typing (at most a minute late; the break timer itself starts on time).

## 1.0.12 - 2026-12-01

### Changed
- Right-click menu redesigned around standard menu conventions: it now works from the keyboard (arrow keys, Home/End, typing a letter, Enter/Space, Esc) and gives the keyboard back to the window you were in when it closes; clicking another app closes it, like any menu. Always three tiles (Focus becomes Pause/Resume, Stop moves next to the status), things that want you (Claude, a question, the shelf, loose ends, a copied link, plan usage) in their own group at the top so the rest never moves, labels that fit, "…" on items that open something more, switch hints that don't make rows jump, and Settings / Hide buddy as a labelled footer instead of small icon buttons. During a call, "Turn down background apps" now means "not during this call" instead of switching meeting hush off for good. Quicker, calmer open animation; hover hints appear at once for neighbouring items, and on keyboard focus.

### Added
- Shelf: for moving files between places that aren't on screen together (Explorer → a browser upload box, three folders → one email). Drop files or folders on him and press **Hold it** (or Shift-drop); your newest screenshot and newest download also show up by themselves for 15 minutes. While there's anything on it, a little box sits at his feet: drag the box onto any app to drop everything, or click it to pick one item. Works wherever you can drop files from File Explorer (folders, the desktop, Outlook, Teams, browser upload boxes, Word…). Dropping makes a copy, so the originals stay put. Files you move or delete drop off by themselves.
- Claude plan usage (Settings → Claude Code → Show my plan usage, on automatically when Claude Code is connected; switching it off sticks): how much of your Claude Pro / Max 5-hour window and week is used, from Claude Code's own status line data. Right-click → Claude plan shows both with reset times; he gives a heads-up at 80 % and 95 %, and says when a busy window resets. If you have your own status line it keeps working (Deskbud runs it), and turning this off puts it back. Only the percentages and reset times are saved. Where the status line isn't available (the VS Code panel doesn't run it), he estimates from Claude Code's local logs instead, like ccusage: when your 5-hour window started and resets, and how busy it is compared with your busiest window of the past week, clearly marked as an estimate. If there are no numbers, right-click → Claude plan… says why.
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
- Ready-made Windows installers published on [GitHub Releases](https://github.com/nijil71/Deskbud/releases).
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

[Unreleased]: https://github.com/nijil71/Deskbud/commits/main
