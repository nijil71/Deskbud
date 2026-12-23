// Dev-only: Product Hunt gallery slides. gallery.html?slide=N sets up one slide (words on the
// left, the real buddy on a generic desktop on the right) and sets window.slideReady once the
// pose has settled. Driven by scripts/gallery.mjs, which screenshots each slide.
// Bubble wording is copied from the app (inbox.ts, brain.ts, drop.ts, report.ts) so the slides
// show what he really says.
import "./tauri-stub";

const { Buddy } = await import("../buddy/buddy");
const { registerCore } = await import("../buddy/anims/core");
const { registerLife } = await import("../buddy/anims/life");
const { registerWork } = await import("../buddy/anims/work");
const { registerPlay } = await import("../buddy/anims/play");
const { registerClaude } = await import("../buddy/anims/claude");
const { Helpers } = await import("../ui/helpers");
const { Overlay } = await import("../ui/overlay");
const { CX, GROUND } = await import("../buddy/rig");
const { icon } = await import("../shared/icons");
await import("../style.css");

const w = window as any;
const $ = (id: string) => document.getElementById(id)!;

interface Btn { label: string; primary?: boolean }
interface Slide {
  kicker: string; head: string; sub: string; pills?: string[];
  props?: string;            // windows behind him on the desktop (HTML)
  x?: number;                // his x on the desktop
  anim: string; args?: unknown;
  say?: string; buttons?: Btn[];
  ring?: [number, string];   // focus ring: fraction done, label
  wait?: number;             // ms into the animation to take the picture
  lift?: number;             // raise a tall bubble clear of his head (buddy px)
  helpers?: { key: string; project: string; state: "working" | "waiting" | "done"; act: string; win: number }[];
  tag?: number;              // show this helper's name tag, as on hover
}

const term = (x: number, y: number, wd: number, body: string, title = "Terminal") =>
  `<div class="win term" style="left:${x}px;top:${y}px;width:${wd}px"><div class="bar"><u></u><u></u><u></u>&nbsp;${title}</div><pre>${body}</pre></div>`;
const light = (x: number, y: number, wd: number, h: number, title: string, body = "") =>
  `<div class="win light" style="left:${x}px;top:${y}px;width:${wd}px;height:${h}px"><div class="bar"><u></u><u></u><u></u>&nbsp;${title}</div>${body}</div>`;
const folder = icon("folder", "i ie ie-folder");
const repo = (name: string, what: string) => `<div class="shelf-row">${folder}<span>${name}<em>${what}</em></span></div>`;
const cell = "padding:7px 10px;border-bottom:1px solid #e6eaf2";
const sheet = (rows: string[][]) =>
  `<table style="border-collapse:collapse;margin:10px 14px;font:600 13.5px Segoe UI;color:#3b4357;width:calc(100% - 28px)">` +
  `<tr style="color:#8a93a8">${["", "Mon", "Tue", "Wed", "Thu", "Fri"].map((h) => `<td style="${cell}">${h}</td>`).join("")}</tr>` +
  rows.map((r) => `<tr>${r.map((c, i) => `<td style="${cell}${i ? ";text-align:right" : ""}">${c}</td>`).join("")}</tr>`).join("") + `</table>`;
const call = `<div style="display:flex;gap:14px;padding:30px 24px">${["#c9d6f2", "#f2d9c9", "#d4ecd9"].map((c) => `<div style="width:90px;height:90px;border-radius:50%;background:${c}"></div>`).join("")}</div>`;
const tiles = (cs: string[]) => `<div style="padding:16px;display:grid;grid-template-columns:repeat(3,1fr);gap:14px">${cs.map((c) => `<div style="height:56px;border-radius:8px;background:${c}"></div>`).join("")}</div>`;
const cal = `<div style="padding:14px 16px;font:600 14px Segoe UI;color:#4b5468;line-height:2.3">10:25 &nbsp;<span style="background:#dbe7ff;padding:4px 8px;border-radius:6px;color:#23408e">Standup</span><br>11:00 &nbsp;<span style="background:#eee;padding:4px 8px;border-radius:6px">Design review</span><br>14:30 &nbsp;<span style="background:#eee;padding:4px 8px;border-radius:6px">1:1 with Sam</span></div>`;

const TOOLS = ["Claude Code alerts", "Allow / Deny", "Plan usage", "Page me from scripts", "Loose ends", "Meeting Join",
  "Pause music for calls", "Meeting hush", "Keep Teams green", "Focus guard", "Background noise", "Copy text (OCR)",
  "Convert files", "Who's using this file", "Shelf", "Weekly timesheets", "Launcher", "Clipboard history",
  "Keep on top", "Pin a screenshot", "Watch Claude work", "GitHub alerts", "Dev servers", "App updates",
  "Text shortcuts", "Brightness"];

const SLIDES: Slide[] = [
  {
    kicker: "Claude Code, on Windows",
    head: "A taskbar buddy who taps you when Claude needs you",
    sub: "Allow or Deny a request <b>right from his bubble</b>, without hunting for the terminal.",
    props: term(24, 24, 380, `<span class="dim">&gt;</span> add a retry to the upload job\n\n<span class="ok">●</span> Reading src/upload.ts\n<span class="ok">●</span> Editing src/upload.ts\n<span class="q">?</span> Run <b>npm test</b>?\n  <span class="dim">waiting for you…</span>`, "Terminal · api"),
    x: 400, anim: "holdSign", args: { text: "Claude!", dur: 60 },
    say: "🔐 Claude wants to use <b>Bash</b> in <b>api</b><br><small>npm test</small>",
    buttons: [{ label: "Allow", primary: true }, { label: "Deny" }, { label: "In terminal" }],
  },
  {
    kicker: "Claude Code, while it works",
    head: "See what Claude is doing at a glance",
    sub: "He types while it edits, hammers while it builds and shakes a flask while tests run. <b>Every other session gets a little helper</b> at his feet that jumps when it needs you. Click one to go to its window.",
    props: term(24, 24, 380, `<span class="dim">&gt;</span> add a retry to the upload job

<span class="ok">●</span> Reading src/upload.ts
<span class="ok">●</span> Editing src/upload.ts
  <span class="dim">+ 18 lines</span>`, "Terminal · api"),
    x: 410, anim: "claudeWork", args: { act: "edit" }, wait: 2200,
    helpers: [
      { key: "a", project: "website", state: "working", act: "test", win: 1 },
      { key: "b", project: "billing", state: "waiting", act: "think", win: 2 },
      { key: "c", project: "docs", state: "done", act: "think", win: 3 },
    ], tag: 1,
  },
  {
    kicker: "Claude Code",
    head: "Know when it's done. Know what's left.",
    sub: "A sign when a long task finishes, <b>Go to it</b> jumps to that window, and your 5-hour and weekly plan at a glance.",
    props: term(24, 24, 360, `<span class="dim">&gt;</span> refactor the billing module\n\n<span class="ok">✓</span> 14 files changed\n<span class="ok">✓</span> All tests pass\n\n<span class="dim">Done in 6m 12s</span>`, "Terminal · billing"),
    x: 400, anim: "celebrate", wait: 900,
    say: `<div class="usage"><div class="usage-row"><span>5-hour window</span><b>62%</b></div><div class="usage-bar"><i style="width:62%"></i></div><small>resets at 3:40 PM, in 1 h 52 min</small><div class="usage-row"><span>This week</span><b>38%</b></div><div class="usage-bar"><i style="width:38%"></i></div><small>resets Monday</small></div>`,
  },
  {
    kicker: "Builds, scripts and AI agents",
    head: "Anything can tap you on the shoulder",
    sub: "<b style='white-space:nowrap'>deskbud --page</b> holds up a sign. <b style='white-space:nowrap'>deskbud --ask</b> waits for your click and returns the answer, so a build, a scheduled task or an agent can check with you before it deploys.",
    props: term(20, 24, 430, `<span class="dim">$</span> npm run build &amp;&amp; deskbud --page "Build done"\n<span class="ok">✓</span> built in 41s\n\n<span class="dim">$</span> deskbud --ask "Deploy to prod?" \\\n    --yes Deploy --no Wait\n  <span class="dim">waiting for your answer…</span>`, "Terminal · release"),
    x: 410, anim: "holdSign", args: { text: "Question!", dur: 60 },
    say: "❓ Deploy to prod?", buttons: [{ label: "Deploy", primary: true }, { label: "Wait" }],
  },
  {
    kicker: "GitHub and dev servers",
    head: "Hear about your PR without refreshing",
    sub: "He tells you when a pull request is <b>approved, gets changes or is merged</b>, and when checks fail, at a good moment, never mid-call. <b>Dev servers</b> shows what's on which port: open it, or stop the one in your way.",
    props: term(24, 24, 400, `<span class="dim">$</span> git push -u origin feature/retry
<span class="ok">✓</span> pushed, PR #214 opened

<span class="dim">$</span> npm run dev
  VITE ready on <b>:5173</b>`, "Terminal · api"),
    x: 410, anim: "holdSign", args: { text: "CI ✗", dur: 60 },
    say: "❌ Checks failed on <b>#214 Add a retry to the upload job</b><br><small>api</small>",
    buttons: [{ label: "Open", primary: true }, { label: "OK" }],
  },
  {
    kicker: "End of the day",
    head: "Nothing stranded on this PC overnight",
    sub: "At wrap-up time he lists repos with <b>uncommitted changes, unpushed commits, never-pushed branches or stashes</b>. Click one to open it. Read-only git.",
    x: 410, anim: "holdSign", args: { text: "Loose ends?", dur: 60 },
    say: `<div class="shelf"><small>Before you go: work that's only on this PC · click to open</small>${repo("api", "3 changed, 2 to push")}${repo("billing", "feature/retry never pushed")}</div>`, lift: 78,
    buttons: [{ label: "Got it", primary: true }, { label: "Remind me in 30 min" }],
  },
  {
    kicker: "Meetings",
    head: "Never be the one who's late to standup",
    sub: "Reads your Outlook, Google or iCloud calendar and holds up a sign 5 and 1 minute before, with a <b>Join</b> button for Teams, Zoom and Meet.",
    props: light(30, 30, 330, 250, "Calendar", cal),
    x: 400, anim: "holdSign", args: { text: "1 min!", dur: 60 },
    say: "📅 <b>Standup</b> in 1 minute!", buttons: [{ label: "Join", primary: true }, { label: "OK" }],
  },
  {
    kicker: "Calls",
    head: "Your call gets the CPU",
    sub: "During a call, OneDrive, game launchers and builds go into <b>Windows' Efficiency mode</b> and get their speed back after. Your music pauses and resumes. He's invisible when you share your screen.",
    props: light(24, 30, 360, 230, "Call · 00:12", call),
    x: 410, anim: "shh", args: { text: "" }, wait: 1100,
    say: "Shh… you're in a call 🤫",
  },
  {
    kicker: "Drop a file on him",
    head: "\"Who's using this file?\"",
    sub: "A file won't delete or save? He names the app holding it and can ask it to close. Drop files to <b>convert</b> them, <b>copy text</b> off the screen, or park them on his <b>shelf</b>.",
    props: light(30, 30, 300, 210, "Documents", tiles(["#d4f0dc", "#cde3ff", "#e3d4ff", "#ffd9a8", "#ffd0d0", "#eee"])),
    x: 400, anim: "holdUp", args: { prop: "paper", dur: 60, read: true }, wait: 1200,
    say: "<b>Excel</b> has <b>Q4 report.xlsx</b> open.<br><small>Closing asks nicely, so it can still offer to save your work.</small>",
    buttons: [{ label: "Switch to Excel", primary: true }, { label: "Ask Excel to close" }],
  },
  {
    kicker: "Weekly reports",
    head: "A timesheet that fills itself in",
    sub: "Hours per day and what you worked on, compared with last week. <b>Copy as a table</b> or save a CSV. From a private diary that never leaves your PC.",
    props: light(20, 24, 440, 250, "My week", sheet([["api", "3.5h", "4h", "2h", "5h", "3h"], ["billing", "2h", "1.5h", "4h", "1h", "2.5h"], ["Calls", "1h", "2h", "0.5h", "1.5h", "1h"], ["Other", "1h", "0.5h", "1h", "0.5h", "1h"]])),
    x: 420, anim: "read", wait: 1200,
    say: "This week: 32h at the desk, mostly api. 9 focus rounds, 6h in calls.", buttons: [{ label: "Open week", primary: true }],
  },
  {
    kicker: "Free and open source",
    head: "One buddy, 25+ tools",
    sub: "Right-click him for everything. Free, MIT-licensed, no account, 1.9 MB.",
    pills: TOOLS,
    x: 300, anim: "wave", wait: 900,
    say: "Right-click me for everything 👋",
  },
];

// gallery.html?set=kaggle: the Kaggle writeup card (voice and the order model), not part of the PH gallery
const KAGGLE: Slide[] = [
  {
    kicker: "On-device AI · Windows",
    head: "Say the goal. He does every step.",
    sub: "One sentence, up to ten steps. A <b>23 MB model I trained</b> understands it in <b>~6 ms</b>, on your own PC. Not sure? He asks first. Bigger jobs go to Deskbud Mind, our own model, on your PC.",
    pills: ["94% on 500 blind orders", "~6 ms", "23 MB", "No cloud", "Open source"],
    props: light(18, 330, 250, 160, "Chat · Anna",
      `<div style="padding:16px 14px;display:flex;flex-direction:column;gap:10px;font:600 14px Segoe UI">` +
      `<span style="align-self:flex-start;background:#eef1f6;color:#3b4357;padding:8px 12px;border-radius:14px">standup in 10?</span>` +
      `<span style="align-self:flex-end;background:#4f7be8;color:#fff;padding:8px 12px;border-radius:14px">I'm running late</span></div>`),
    x: 400, anim: "voice", args: { get: () => ({ state: "done", level: 0 }) }, wait: 1600, lift: 95,
    say: `<div class="steps"><i>🎙️ “close word, text anna i'm running late, put on some lo-fi and remind me about standup at ten”</i>` +
      `<ol><li>Closed <b>Word</b></li><li>Texted <b>Anna</b>: “I'm running late”</li><li>Playing <b>lo-fi</b></li><li>Reminder: <b>standup</b> at 10:00</li></ol>` +
      `<small>4 steps from one sentence · all on this PC</small></div>`,
  },
];
const SET = new URLSearchParams(location.search).get("set") === "kaggle" ? KAGGLE : SLIDES;
const n = Math.max(1, Math.min(SET.length, Number(new URLSearchParams(location.search).get("slide") ?? 1)));
const s = SET[n - 1];
w.slideCount = SET.length;

$("kicker").textContent = s.kicker;
$("head").textContent = s.head;
$("sub").innerHTML = s.sub;
$("pills").innerHTML = (s.pills ?? []).map((p) => `<span>${p}</span>`).join("");
$("props").innerHTML = s.props ?? "";
// a long list of pills: smaller, so the column still fits
if ((s.pills?.length ?? 0) > 8) $("copy").classList.add("many");

// the buddy, scaled up: feet on the taskbar (its top is 52 px above the desk's bottom)
const SCALE = 1.4, DESK_H = 648, BAR = 52, X = s.x ?? 400;
const stage = $("stage");
stage.style.transform = `scale(${SCALE})`;
stage.style.left = `${X - CX * SCALE}px`;
stage.style.top = `${DESK_H - BAR - GROUND * SCALE}px`;

const b = new Buddy(stage);
registerCore(b); registerLife(b); registerWork(b); registerPlay(b); registerClaude(b); (await import("../buddy/anims/voice")).registerVoice(b);
await b.world.init();
const ui = new Overlay(stage, b);
b.start();

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
await sleep(400);
// "Claude at work" reads the session from a getter, like the brain hands it over
const args = s.anim === "claudeWork" ? { get: () => ({ key: "lead", state: "working", act: (s.args as any).act, actAt: Date.now() }) } : s.args;
void b.play(s.anim, args, { force: true });
if (s.helpers) {
  const h = new Helpers(stage, ui);
  h.update(s.helpers as any, () => {});
  if (s.tag !== undefined) (stage.querySelectorAll(".helper .h-tag")[s.tag] as HTMLElement).style.opacity = "1";
}
if (s.ring) ui.setRing(true, s.ring[0], s.ring[1]);
await sleep(250);
if (s.say) ui.say(s.say, { html: true, ms: 0, buttons: s.buttons?.map((x) => ({ ...x, fn: () => {} })) ?? [{ label: "", fn: () => {} }] });
// a bubble without buttons: drop the empty button row we used to keep it on screen
if (s.lift) ui.bubble.style.translate = `0 -${s.lift}px`;
if (!s.buttons) document.querySelectorAll<HTMLElement>(".bubble-btns").forEach((e) => e.remove());
await sleep(s.wait ?? 1400);
w.slideReady = true;
export {};
