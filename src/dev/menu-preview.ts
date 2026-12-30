// Dev-only: opens the real right-click menu (ui/overlay.ts) with a stand-in model, so
// scripts/menu-check.mjs can drive it with real key events and check roles, layout and labels.
import "./tauri-stub";

const w = window as any;
// the menu asks the host for the keyboard; here the page always has it
const real = w.__TAURI_INTERNALS__.invoke;
w.keys = []; // who has the keyboard, in order: true = he took it, false = given back
w.__TAURI_INTERNALS__.invoke = async (cmd: string, args: any) => (cmd === "menu_focus" ? (w.keys.push(args.take), true) : real(cmd, args));

const { Buddy } = await import("../buddy/buddy");
const { registerCore } = await import("../buddy/anims/core");
const { Overlay } = await import("../ui/overlay");
const { launchIcon, launchRows, launchSub, menuFits } = await import("../shared/launch");
await import("../style.css");

const b = new Buddy(document.getElementById("stage")!);
registerCore(b);
await b.world.init();
const ui = new Overlay(document.getElementById("stage")!, b);
b.start();

// a model shaped like main.ts menuModel(), with state the checks can flip
const st = { more: false, focus: false, keep: true, shh: false, mode: "work", alerts: true, clicked: "", typed: "", asks: "" };
const hit = (label: string) => () => { st.clicked = label; };
w.st = st;
/** like main.ts menuAlerts(): more than three, and the rest wait behind "n more" */
const fold = (l: any[]) => st.more || l.length <= 3 ? l : [...l.slice(0, 2), { label: `${l.length - 2} more`, icon: "dots", expands: true, tip: "The rest", more: l.slice(2), fn: () => { st.more = true; ui.refreshMenu(); } }];
const quiet = (hour: boolean) => () => { st.shh = hour; if (!hour) st.mode = "quiet"; else if (st.mode === "quiet") st.mode = "work"; ui.refreshMenu(); };
w.model = () => ({
  find: { typed: (v: string) => { st.typed = v; }, asks: st.asks || undefined, rows: (v: string, M: any) => [
    ...menuFits(v, [...M.tiles, ...M.items, ...M.footer].filter((a: any) => !a.expands).map((a: any) => ({ icon: a.icon, label: a.label, sub: a.tip ?? "In his menu", fn: a.fn }))),
    ...launchRows(v, { pins: [{ name: "Downloads", target: "shell:Downloads" }], apps: [{ name: "Google Chrome", target: "chrome" }, { name: "Notepad", target: "notepad" }, { name: "Word", target: "word" }], ports: [], armed: "", answer: { q: "12% of 80", text: "9.6" }, told: { on: true, open: "" } })
      .map((r) => ({ icon: launchIcon(r), label: r.name, sub: launchSub(r), fn: hit(`${r.kind}: ${r.name}`) })),
  ] },
  title: "Good morning",
  status: st.focus ? "Focus on · 18:42" : "Keeping you green",
  statusAct: st.focus ? { label: "Stop", icon: "stop", fn: hit("Stop") } : undefined,
  tiles: [
    st.focus ? { label: "Pause", icon: "pause", hint: "18:42", accent: true, fn: hit("Pause") } : { label: "Focus", icon: "headphones", hint: "25 min", accent: true, fn: hit("Focus") },
    { label: "Note", icon: "note", fn: hit("Note") },
    { label: "Snip", icon: "camera", fn: hit("Snip") },
  ],
  alerts: fold(st.alerts ? [
    { label: "Answer: Deploy to production?", icon: "chat", fn: hit("Answer"), tip: "The question that's waiting for you" },
    { label: "Claude · 1 working, 1 needs you", icon: "laptop", fn: hit("Claude"), tip: "Sessions" },
    { label: "Claude plan · 62% used", icon: "zap", fn: hit("Plan"), tip: "Your window" },
    { label: "Shelf · 3", icon: "box", fn: hit("Shelf"), tip: "Files" },
    { label: "Loose ends · 2", icon: "folder", fn: hit("Loose"), tip: "Repos" },
    { label: "Download copied link…", icon: "download", fn: hit("Download"), tip: "Save" },
  ] : []),
  items: [
    { label: "Copy text…", icon: "copy", fn: hit("Copy text"), tip: "Snip an area and its text goes to your clipboard" },
    { label: "Pin a snip…", icon: "monitor", fn: hit("Pin"), tip: "Keep a snip on top" },
    { label: "Clipboard…", icon: "clipboard", fn: hit("Clipboard"), tip: "Last 30 copies" },
    { label: "Reminders…", icon: "clock", fn: hit("Reminders"), tip: "Breaks and meetings" },
    { label: "My day…", icon: "comic", fn: hit("My day"), tip: "Comic and standup" },
    { label: "Weather", icon: "cloud", fn: hit("Weather"), tip: "Weather" },
    { label: "News", icon: "news", fn: hit("News"), tip: "Hacker News" },
    { label: "Nap", icon: "moon", fn: hit("Nap"), tip: "Nap" },
    { label: "Surprise me", icon: "dice", fn: hit("Surprise"), tip: "A trick" },
    { label: "Animations…", icon: "film", fn: hit("Lab"), tip: "Animations" },
    { label: "More (4)…", icon: "dots", expands: true, tip: "Today's brief, Go crazy",
      more: [
        { label: "Today's brief", icon: "calendar", fn: hit("Brief") },
        { label: "Go crazy", icon: "zap", fn: hit("Crazy") },
        { label: "Phone…", icon: "phone", fn: hit("Phone") },
        { label: "Brightness…", icon: "sun", fn: hit("Bright") },
        { label: "Dev servers · 2", icon: "plug", fn: hit("Ports") },
        { label: "App updates · 1", icon: "download", fn: hit("Updates") },
      ],
      fn: () => {} },
  ],
  chips: st.focus
    ? [{ label: "+5 min", aria: "Make this round 5 minutes longer", fn: hit("+5 min") }, { label: "Break now", aria: "End this round and start the break", fn: hit("Break now") }]
    : [10, 15, 25, 45, 60].map((m) => ({ label: String(m), aria: `Focus for ${m} minutes`, on: m === 25, fn: hit(`${m} min`) })),
  custom: st.focus ? undefined : { value: 25, on: false, fn: (m: number) => hit(`custom ${m} min`)() },
  seg: {
    sub: st.shh || st.mode === "quiet" ? [
      { label: "1 hour", aria: "Quiet for 1 hour", on: st.shh, fn: quiet(true) },
      { label: "Until tomorrow", aria: "Quiet until 9:00 AM tomorrow", on: false, fn: () => {} },
      { label: "Always", aria: "Quiet until you pick another mode", on: !st.shh, fn: quiet(false) },
    ] : undefined,
    value: st.shh ? "quiet" : st.mode, options: [{ value: "work", label: "Work", icon: "briefcase" }, { value: "chill", label: "Chill", icon: "leaf" }, { value: "quiet", label: "Quiet", icon: "mute" }], pick: (v: string) => { if (v === "quiet") quiet(true)(); else { st.shh = false; st.mode = v; ui.refreshMenu(); } } },
  toggles: [
    { label: "Keep Teams green", short: "Teams green", icon: "dot", on: st.keep, hint: st.keep ? "Nudges input while you're away" : "Teams may show you as Away", fn: () => { st.keep = !st.keep; ui.refreshMenu(); } },
    { label: "Turn down background apps", short: "Calm apps", icon: "leaf", on: true, hint: "OneDrive, Steam +1 on low power", fn: () => {} },
    { label: "Music paused for the call", short: "Music paused", icon: "music", on: true, hint: "Spotify · plays again after", fn: () => {} },
    { label: "Background noise", short: "Noise", icon: "volume", on: false, hint: "Brown noise", fn: () => {} },
    { label: "Mute microphone", short: "Mute mic", icon: "micOff", on: false, hint: "Ctrl + Alt + M", fn: () => {} },
  ],
  footer: [{ label: "Settings…", icon: "gear", fn: hit("Settings") }, { label: "Help…", icon: "book", fn: hit("Help") }, { label: "Hide", icon: "eyeOff", fn: hit("Hide") }],
});
w.ui = ui;
// room around the buddy, as with "smooth movement" (the window covers the monitor)
(b.world as any).winRect = { x: -2000, y: -2000, w: 6000, h: 6000 };
w.open = () => ui.openMenu(w.model, { x: 140, y: 230 });
w.demoReady = true;
export {};
