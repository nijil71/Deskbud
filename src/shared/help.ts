// Everything he can do, in one searchable list: the panel's Help tab shows it, the tour and the
// "did you know" tips point into it. `try` is what the Try button does: open a panel tab, or ask
// the buddy window to do something (main.ts → "help-try").

export interface HelpItem {
  id: string;
  title: string;
  icon: string;
  group: "Everyday" | "Calls & meetings" | "Files & screen" | "Focus & breaks" | "Claude Code" | "Coding" | "Your day" | "Him";
  /** what it does, one or two sentences */
  text: string;
  /** how to get to it */
  how: string;
  /** extra words people might search for */
  words?: string;
  try?: { tab: string; label?: string } | { act: string; label?: string };
}

export const HELP: HelpItem[] = [
  // Everyday
  { id: "menu", group: "Everyday", icon: "pointer", title: "The right-click menu", text: "Focus timer, notes, snips, the next meeting, Claude sessions, the shelf, quiet time and settings all live here.", how: "Right-click him. Arrow keys and letters work too.", words: "menu options" },
  { id: "phone", group: "Everyday", icon: "phone", title: "Alerts on my phone", text: "A Telegram message when the laptop's battery runs low (the last one just before Windows puts it to sleep). While you're away from the desk, also when Claude finishes or needs you, and pages and questions from scripts, with buttons you tap to answer. You can even allow or deny Claude's requests from your phone. It goes from this PC to your own Telegram bot, with no server in between.", how: "Settings → Alerts on my phone. Make a bot with @BotFather, paste its token, press Start in the link.", words: "telegram phone mobile notification battery low charger unplugged alert push message remote away claude approve allow deny page ask script", try: { tab: "settings", label: "Set up" } },
  { id: "keep", group: "Everyday", icon: "dot", title: "Stay Available in Teams", text: "When you've been idle about 3.5 minutes in work hours, he nudges the mouse by 1 px so Teams doesn't mark you Away. Stops in calls and when the PC is locked.", how: "On by default. Right-click → Keep Teams green.", words: "away status green presence idle", try: { tab: "settings", label: "Settings" } },
  { id: "launcher", group: "Everyday", icon: "rocket", title: "Launcher", text: "Search apps, folders, sites and Windows settings, or the web, from anywhere.", how: "Ctrl + Alt + Space", words: "search open app start", try: { tab: "launcher" } },
  { id: "smartclip", group: "Everyday", icon: "clipboard", title: "Smart clipboard", text: "Copy a login token and he says when it expires; a Unix or UTC timestamp, and he shows it in your time; a colour code, and you get a swatch and its RGB and HSL; minified JSON, and one click prettifies it; URL-encoded text, and he decodes it. All on this PC: a token is never shown or stored, only its times.", how: "On by default. Clipboard tab → Smart clipboard. Click a note away twice and that kind stops.", words: "jwt token expiry timestamp epoch unix iso utc time zone colour color hex rgb hsl json prettify format minify url decode developer", try: { tab: "clipboard", label: "Settings" } },
  { id: "clipboard", group: "Everyday", icon: "clipboard", title: "Clipboard history and plain paste", text: "Your last 30 copies, searchable; star one to keep it. Ctrl+Alt+V pastes without fonts, colours or links. Passwords and API keys are skipped.", how: "Right-click → Clipboard (switch it on in Settings → Right-click menu), or the tray icon.", words: "copy paste history plain text formatting", try: { tab: "clipboard" } },
  { id: "snippets", group: "Everyday", icon: "pencil", title: "Text shortcuts", text: "Type a short code like ;addr in any app and it turns into your full address, a signature or a canned reply. {date}, {time} and {clipboard} fill themselves in.", how: "Settings → Text shortcuts (off until you switch it on).", words: "snippet expander abbreviation autotext template signature canned reply autocorrect", try: { tab: "settings", label: "Set up" } },
  { id: "notes", group: "Everyday", icon: "note", title: "Sticky notes", text: "Coloured notes that save as you type.", how: "Right-click → Note.", try: { tab: "notes" } },
  { id: "pinwin", group: "Everyday", icon: "monitor", title: "Keep a window on top", text: "The window you're in stays above all others: a call, a calculator, notes. Press again to let go.", how: "Ctrl + Alt + T", words: "always on top pin window" },
  { id: "quiet", group: "Everyday", icon: "mute", title: "Quiet time", text: "Pause his chatter for an hour, or switch to Quiet mode. Meetings and keep-alive still get through.", how: "Right-click → Pause chatter for 1 hour, or the Quiet button.", words: "shh silence do not disturb dnd mute" },
  { id: "page", group: "Everyday", icon: "chat", title: "Page me from scripts", text: "A build, scheduled task or AI agent can tap you on the shoulder, or ask a yes/no question and wait for your click.", how: "deskbud --page \"Build finished\" · deskbud --ask \"Deploy?\" (Settings → Page me from scripts).", words: "cli command line notify script build ci", try: { tab: "settings", label: "Show me" } },
  { id: "updates", group: "Everyday", icon: "download", title: "App updates", text: "A few minutes after you start, and every 6 hours, he asks winget which of your apps have a newer version, and tells you when new ones appear (at most once a day). Update one, all of them, or skip a version. Nothing is installed until you click; installers that need admin rights show Windows' usual prompt.", how: "Right-click → App updates (shows while some are waiting). Switch it off in Settings → Right-click menu.", words: "winget upgrade update apps outdated new version install" },
  { id: "sing", group: "Him", icon: "music", title: "Sing along", text: "While a song plays he shows its words in time, line by line (Spotify, YouTube, Apple Music… anything that shows in Windows' media controls). The lyrics come from LRCLIB, a free lyrics site, so the song's title and artist are sent there; that's why it's off until you switch it on.", how: "Settings → What he gets up to → Sing along.", words: "lyrics karaoke song words music spotify", try: { tab: "settings", label: "Settings" } },
  { id: "hearing", group: "Everyday", icon: "headphones", title: "Look after my hearing", text: "He counts how loud and how long sound goes into your headphones against the WHO's safe amount (80 dB for 40 hours a week; half as long for every 3 dB louder). If a week's worth is used up, or it's very loud for a few minutes, he says so and offers to turn it down. Headphones only, from Windows' volume meter: nothing is recorded or sent.", how: "On by default. Settings → Look after my hearing shows this week's share.", words: "ears loud volume headphones headset noise dose who safe listening", try: { tab: "settings", label: "Settings" } },
  { id: "bright", group: "Everyday", icon: "sun", title: "Brightness for every screen", text: "One slider per screen, external monitors included (Windows' own slider only reaches a laptop's screen). Monitors take it over DDC/CI, the same setting their buttons change; a few have DDC/CI switched off in their own menu.", how: "Right-click → Brightness (shows when a second screen is connected). Scroll on a slider to nudge it.", words: "brightness dim monitor external screen ddc display darker brighter" },

  // Calls & meetings
  { id: "brief", group: "Calls & meetings", icon: "coffee", title: "Start-of-day brief", text: "Early in each working day, one bubble with what's ahead: your meetings and how long you'll be in calls, the longest free stretch for focus, GitHub things waiting for you, repos with unpushed work, and the weather. Copy standup is right there too.", how: "On by default. Right-click → Today's brief any time; Reminders → Start-of-day brief to switch it off.", words: "morning brief agenda today day plan summary overview schedule start of day new outlook", try: { act: "brief", label: "Show it" } },
  { id: "calendar", group: "Calls & meetings", icon: "calendar", title: "Meeting warnings from your calendar", text: "A sign 5 minutes and 1 minute before each meeting, with a Join button for Teams, Zoom, Meet and Webex links. Reads classic Outlook while it's open, or a calendar link (.ics) from Outlook on the web, Google or iCloud.", how: "Reminders → Calendar. Right-click shows the next meeting once it's within the hour.", words: "outlook google ics meeting join teams zoom agenda schedule", try: { tab: "reminders", label: "Connect" } },
  { id: "mic", group: "Calls & meetings", icon: "micOff", title: "Mute your mic everywhere", text: "Mutes the microphone in Windows, so every app hears silence. A red tag shows while it's muted.", how: "Ctrl + Alt + M", words: "microphone mute unmute" },
  { id: "callpause", group: "Calls & meetings", icon: "music", title: "Music pauses for calls", text: "Spotify, a YouTube tab or any player pauses when a call starts and plays again after.", how: "On by default. Settings → Meeting hush.", words: "spotify youtube pause call" },
  { id: "hush", group: "Calls & meetings", icon: "leaf", title: "Smoother calls", text: "OneDrive, game launchers, builds and other background hogs slow down during calls, so the call gets the CPU first.", how: "On by default. Settings → Meeting hush.", words: "cpu lag efficiency mode" },
  { id: "capture", group: "Calls & meetings", icon: "eyeOff", title: "Invisible when you share your screen", text: "People in the call, recordings and screenshots don't see him. You still do.", how: "On by default. Settings → App & privacy → Hide from screen sharing.", words: "screen share hide record" },

  // Files & screen
  { id: "drop", group: "Files & screen", icon: "box", title: "Drop files on him", text: "Convert images, audio, video and documents (the original is kept), hold them on his shelf, pin a picture, copy its text, or find out which program is locking a file.", how: "Drag files onto him and pick what to do.", words: "convert pdf png jpg mp3 mp4 docx file locked in use shelf" },
  { id: "shelf", group: "Files & screen", icon: "box", title: "The shelf", text: "Hold files while you get the other window ready, then drag them out onto any app: a folder, an email, a chat, an upload box. Your newest screenshot and download show up there too.", how: "Drop files → Hold it (or Shift-drop). Click the box at his feet.", words: "drag drop move files" },
  { id: "ocr", group: "Files & screen", icon: "copy", title: "Copy text from the screen", text: "Snip any area and its text goes to your clipboard. QR codes too. Works offline.", how: "Right-click → Copy text.", words: "ocr text recognition qr code read image", try: { act: "copytext", label: "Try it" } },
  { id: "pinsnip", group: "Files & screen", icon: "camera", title: "Pin a snip", text: "Snip an area and keep it floating above everything, handy while you type something up from it.", how: "Right-click → Pin a snip.", words: "screenshot float reference", try: { act: "pinsnip", label: "Try it" } },
  { id: "video", group: "Files & screen", icon: "download", title: "Save videos", text: "Copy a YouTube, Vimeo, X, Instagram, TikTok or Reddit link and he offers to save the video or an MP3.", how: "Copy a link. (Needs yt-dlp; he offers to install it.)", words: "youtube download mp3 mp4" },

  // Focus & breaks
  { id: "focus", group: "Focus & breaks", icon: "headphones", title: "Focus timer", text: "Pomodoro rounds with breaks. He stays quiet, holds reminders until the break, and gives you a heads-up before it.", how: "Right-click → Focus, or pick a length under it (Custom for your own).", words: "pomodoro timer concentrate custom length minutes", try: { act: "focus", label: "Start 25 min" } },
  { id: "guard", group: "Focus & breaks", icon: "eye", title: "Focus guard", text: "During a focus round, opening YouTube, Reddit or anything on your list gets a gentle nudge back. Nothing is blocked.", how: "Focus → Focus guard.", words: "distraction block social media", try: { tab: "focus" } },
  { id: "noise", group: "Focus & breaks", icon: "volume", title: "Background noise", text: "Brown noise, pink noise, rain or waves, made live so it never loops.", how: "Right-click → Background noise.", words: "white noise rain sound ambient", try: { act: "noise", label: "Play / stop" } },
  { id: "reminders", group: "Focus & breaks", icon: "droplet", title: "Water, stretch and eye breaks", text: "Each on its own schedule, only while you're at the desk, and always at a natural pause.", how: "Reminders tab.", words: "water hydrate stretch eyes 20-20-20 posture break", try: { tab: "reminders" } },

  // Claude Code
  { id: "claude", group: "Claude Code", icon: "laptop", title: "Claude Code notifications", text: "He tells you when a long Claude Code task finishes or needs you, with Go to it. Optionally Allow or Deny its requests from his bubble.", how: "Settings → Claude Code.", words: "ai agent hooks permission", try: { tab: "settings", label: "Settings" } },
  { id: "claude-act", group: "Claude Code", icon: "laptop", title: "Watch Claude work", text: "While Claude Code works he acts it out: a book for reading files, the laptop for edits, a hammer for builds, a flask for tests, and a \"Your turn\" sign when it's waiting. Each extra session gets a little helper at his feet; click it to go there.", how: "Settings → Claude Code → Act out what Claude is doing.", words: "ai agent sessions helpers status activity", try: { tab: "settings", label: "Settings" } },
  { id: "plan", group: "Claude Code", icon: "zap", title: "Claude plan usage", text: "How much of your 5-hour window and week is used, with a heads-up near the limit.", how: "Settings → Claude Code → Show my plan usage.", words: "limit quota rate" },
  { id: "loose", group: "Claude Code", icon: "folder", title: "Loose ends", text: "At the end of the day he lists repos with uncommitted or unpushed work, so nothing's stranded on this PC.", how: "Automatic at wrap-up time. Settings → Claude Code.", words: "git commit push uncommitted" },

  // Coding
  { id: "ports", group: "Coding", icon: "plug", title: "What's using that port?", text: "Lists the dev servers running on this PC (node, python, java, dotnet…) with their port and project. Open one in the browser, or Stop the one that's in your way.", how: "Right-click → Dev servers (shows while one runs), or type a port number in the launcher.", words: "port 3000 8080 localhost in use eaddrinuse kill server node vite", try: { tab: "launcher", label: "Launcher" } },
  { id: "github", group: "Coding", icon: "branch", title: "GitHub alerts", text: "He tells you when your pull request is approved, gets change requests or is merged, when checks fail, when someone asks for your review, and when the main branch you pushed to goes red. Uses the GitHub CLI with your own sign-in.", how: "Settings → GitHub. Right-click shows what's waiting for you.", words: "pull request pr review ci checks actions build failed merged approved", try: { tab: "settings", label: "Set up" } },

  // Your day
  { id: "day", group: "Your day", icon: "comic", title: "My day and standup notes", text: "Your day as a comic, plus standup notes of what you worked on. A private diary that never leaves your PC.", how: "Right-click → My day.", words: "standup summary diary", try: { tab: "day" } },
  { id: "week", group: "Your day", icon: "calendar", title: "Weekly timesheet", text: "Hours per day and what you worked on, compared with last week. Copy it as a table or save a CSV.", how: "My day → Week.", words: "timesheet hours report csv", try: { tab: "week", label: "Open" } },
  { id: "weather", group: "Your day", icon: "cloud", title: "Weather", text: "Set your city and he dresses for the weather.", how: "Settings → Weather.", try: { act: "weather", label: "Show" } },

  // Him
  { id: "move", group: "Him", icon: "hand", title: "Drag, throw and pet him", text: "Drag him anywhere, throw him and he bounces. Rub his head to pet him; click his hair, glasses or tummy.", how: "With the mouse.", words: "play pet throw drag" },
  { id: "dance", group: "Him", icon: "music", title: "He dances to your music", text: "Play a song and he finds the beat and dances in a style that fits.", how: "On by default. Settings → What he gets up to.", words: "music spotify dance beat" },
  { id: "look", group: "Him", icon: "palette", title: "Looks and personality", text: "Skins, accessories, size, how chatty he is, and Work, Chill or Quiet mode.", how: "Settings → His look, and the mode under You & your buddy.", words: "skin dark night theme size hat", try: { tab: "settings" } },
  { id: "tour", group: "Him", icon: "sparkles", title: "The tour", text: "The one-minute introduction from the first day.", how: "Here, or the tray icon.", try: { act: "tour", label: "Take the tour" } },
];

/** Search: every word must appear in the title, text, how or extra words. */
export function searchHelp(q: string, items: HelpItem[] = HELP): HelpItem[] {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return items;
  return items.filter((h) => {
    const hay = `${h.title} ${h.text} ${h.how} ${h.words ?? ""} ${h.group}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}
