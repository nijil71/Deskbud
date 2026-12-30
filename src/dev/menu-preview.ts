// Dev-only: opens the real right-click menu (ui/overlay.ts) with a stand-in model, so
// scripts/menu-check.mjs can drive it with real key and mouse events and check roles, layout and labels.
import "./tauri-stub";
import type { MenuModel, MenuRow } from "../ui/overlay";

const w = window as any;
// the menu asks the host for the keyboard; here the page always has it
const real = w.__TAURI_INTERNALS__.invoke;
w.keys = []; // who has the keyboard, in order: true = he took it, false = given back
w.__TAURI_INTERNALS__.invoke = async (cmd: string, args: any) => (cmd === "menu_focus" ? (w.keys.push(args.take), true) : real(cmd, args));

const { Buddy } = await import("../buddy/buddy");
const { registerCore } = await import("../buddy/anims/core");
const { registerLife } = await import("../buddy/anims/life");
const { registerWork } = await import("../buddy/anims/work");
const { registerPlay } = await import("../buddy/anims/play");
const { registerDesk } = await import("../buddy/anims/desk");
const { registerPlace } = await import("../buddy/anims/place");
const { Overlay } = await import("../ui/overlay");
const { launchRows, menuFits } = await import("../shared/launch");
await import("../style.css");

const b = new Buddy(document.getElementById("stage")!);
for (const r of [registerCore, registerLife, registerWork, registerPlay, registerDesk, registerPlace]) r(b);
await b.world.init();
const ui = new Overlay(document.getElementById("stage")!, b);
b.say = (t) => ui.say(t);
b.start();

// a model shaped like main.ts menuModel(), with state the checks can flip
const st = { focus: false, keep: true, sound: false, quiet: "", call: false, wait: 0, added: false, clicked: "", typed: "", asks: "", draft: "" };
w.st = st;
const hit = (label: string) => () => { st.clicked = label; };
const set = (f: () => void) => () => { f(); ui.refreshMenu(); };
const WAIT: MenuRow[] = [
  { label: "Answer: Deploy to <b>production</b> tonight or tomorrow?", pose: "ask", fn: hit("Answer") },
  { label: "Claude needs you", pose: "ask", fn: hit("Claude") },
  { label: "Files I'm holding", value: "3", pose: "files", fn: hit("Shelf") },
  { label: "Waiting on GitHub", value: "2", fn: hit("GitHub") },
];
w.model = (): MenuModel => {
  const waiting = WAIT.slice(0, st.wait);
  return {
    rest: st.focus ? "focus" : undefined,
    card: st.call ? { title: "You're in a call", acts: [{ label: "Mute your mic", stays: true, fn: hit("Mute") }, { label: "Play music", stays: true, fn: hit("Play") }] } : undefined,
    find: { typed: (v) => { st.typed = v; }, asks: st.asks || undefined, rows: (v, M) => [
      ...menuFits(v, [...M.main.filter((r): r is MenuRow => typeof r === "object"), ...M.foot, ...M.screens.more.rows.filter((r): r is MenuRow => "fn" in r), ...M.also]),
      ...launchRows(v, { pins: [{ name: "Downloads", target: "shell:Downloads" }], apps: [{ name: "Google Chrome", target: "chrome" }, { name: "Notepad", target: "notepad" }, { name: "Word", target: "word" }], ports: [], armed: "", answer: { q: "12% of 80", text: "9.6" }, told: { on: true, open: st.asks } })
        .map((r): MenuRow => ({ label: r.kind === "ask" ? `Ask me: “${r.name}”` : r.name, value: r.kind === "app" ? "Open" : undefined, fn: hit(`${r.kind}: ${r.name}`) })),
    ] },
    main: [
      ...(waiting.length > 2 ? [waiting[0], { label: `${waiting.length - 1} more waiting`, opens: "waiting", fn() {} }] : waiting).map((r) => ({ ...r, waits: true })),
      ...(waiting.length ? ["line" as const] : []),
      st.focus ? { label: "Focusing, 18 min left", pose: "focus", fn: hit("Focus controls"), btn: { label: "Stop", aria: "Stop the focus timer", fn: set(() => { st.focus = false; }) } }
        : { label: "Focus timer", pose: "focus", fn: hit("Focus"), btn: { label: "25 min", aria: "25 minutes. Pick another length", opens: "length" } },
      { label: "Take a note", pose: "note", opens: "note", fn() {} },
      { label: "Take a screenshot", pose: "camera", fn: hit("Snip") },
      { label: "Copy text from a picture", pose: "words", fn: hit("Copy text") },
      "line",
      st.quiet ? { label: `Quiet ${st.quiet}`, pose: "quiet", opens: "quiet", fn() {}, btn: { label: "Talk again", aria: "Talk again", fn: set(() => { st.quiet = ""; }) } }
        : { label: "Don't disturb me", pose: "quiet", words: "mute silent", opens: "quiet", fn() {} },
      { label: "Reminders, meetings, more", pose: "juggle", opens: "more", fn() {} },
    ],
    foot: [{ label: "Settings", pose: "wrench", fn: hit("Settings") }, { label: "Help", pose: "ask", fn: hit("Help") }, { label: "Hide me", pose: "wave", fn: hit("Hide") }],
    screens: {
      length: { title: "Focus for how long?", rows: [10, 15, 25, 45, 60].map((m) => ({ label: `${m} minutes`, pose: "focus", value: m === 25 ? "last time" : undefined, fn: hit(`${m} min`) })), minutes: { value: 25, fn: (m) => hit(`own ${m} min`)() } },
      note: { title: "New note", rows: [{ label: "All your notes", value: "6", fn: hit("Notes") }], note: { text: st.draft, typed: (v) => { st.draft = v; }, save: (v) => { st.draft = ""; hit(`note ${v}`)(); } } },
      quiet: { title: "Don't disturb me", rows: [
        { label: "For an hour", small: "I talk again at 4:12 PM", pose: "quiet", fn: hit("hour") },
        { label: "Until tomorrow", small: "I talk again in the morning", pose: "sleep", fn: hit("tomorrow") },
        { label: "Until I say so", small: "I stay here, but I don't talk", pose: "quiet", fn: hit("always") },
      ] },
      more: { title: "More", rows: [
        { head: "Your day" },
        { label: "Drink and stretch reminders", pose: "drink", words: "water", fn: hit("Reminders") },
        { label: "Meetings and weather", pose: "sun", words: "calendar", fn: hit("Brief") },
        { head: "Your things" },
        { label: "Screenshots you took", pose: "photo", fn: hit("Studio") },
        { label: "Send to my phone", pose: "phone", fn: hit("Phone") },
        { label: "Remember where I am", pose: "place", fn: hit("Place") },
        ...(st.added ? [{ head: "Lines you added" }, { label: "Screen brightness", pose: "sun" as const, fn: hit("Bright") }, { label: "Updates for your apps", value: "3", pose: "wrench" as const, fn: hit("Updates") }] : []),
        { head: "How I behave" },
        { label: "Keep you green in Teams", pose: "thumb", on: st.keep, words: "status", fn: set(() => { st.keep = !st.keep; }) },
        { label: "Background sound", pose: "music", on: st.sound, fn: set(() => { st.sound = !st.sound; }) },
        { label: "Be more playful", pose: "party", on: false, fn: hit("Playful") },
      ] },
      waiting: { title: "Waiting for you", rows: waiting },
    },
    also: [{ label: "Weather", pose: "sun", fn: hit("Weather") }, { label: "News", fn: hit("News") }],
  };
};
w.ui = ui;
w.b = b;
// room around the buddy, as with "smooth movement" (the window covers the monitor). `side`: where there's room
const world = b.world as any;
world.applyPosition = () => false; // (his window stays where room() put it)
w.room = (side: "right" | "left") => { world.winRect = side === "right" ? { x: world.windowOrigin().x - 40, y: -2000, w: 6000, h: 6000 } : { x: -6000, y: -2000, w: 6000 + world.windowOrigin().x + 320, h: 6000 }; world.monitorAt = () => ({ work: world.winRect, bounds: world.winRect, scale: 1 }); };
w.room("right");
w.open = () => ui.openMenu(w.model, { x: 140, y: 230 });
w.demoReady = true;
export {};
