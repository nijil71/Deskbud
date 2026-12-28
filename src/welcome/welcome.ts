// The welcome window: first run (and "Set me up again" from Help). One question per screen, with
// the real buddy on the left acting out whatever you're looking at:
//   hello (your name) → what to help with → your hours → connect (only for what you picked) → how
//   chatty → here's what I'll do.
// Nothing is saved until the end, except connecting Claude Code or GitHub, which happens when you
// press their button. Closing the window (✕, Alt+F4, "Skip") keeps the usual settings. Either way
// main.ts hears "welcome-done" and, on the first run, starts the first steps on the taskbar.
import "./welcome.css";
import { invoke } from "@tauri-apps/api/core";
import { still } from "../shared/stillness";
import { emit } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { enable as autoOn, disable as autoOff, isEnabled as autoIs } from "@tauri-apps/plugin-autostart";
import { Buddy } from "../buddy/buddy";
import { registerCore } from "../buddy/anims/core";
import { registerLife } from "../buddy/anims/life";
import { registerWork } from "../buddy/anims/work";
import { registerPlay } from "../buddy/anims/play";
import { registerClaude } from "../buddy/anims/claude";
import { CX, GROUND } from "../buddy/rig";
import { icon } from "../shared/icons";
import { loadSettings, patchSettings, type Settings } from "../shared/settings";
import { refreshCustomSkins, resolveSkin } from "../shared/skins";
import { applyLookVars, normalizeLook } from "../shared/look";
import { GOALS, goalsFrom, applyGoals, summary, hhmm, shiftHours, type GoalId, type Connected } from "../shared/onboard";

const win = getCurrentWindow();
const $ = <T extends HTMLElement = HTMLElement>(sel: string, root: ParentNode = document) => root.querySelector<T>(sel)!;
const $$ = <T extends HTMLElement = HTMLElement>(sel: string, root: ParentNode = document) => [...root.querySelectorAll<T>(sel)];
const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]!));
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const CHECK = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>`;
const ARROW = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12h14M13 6l6 6-6 6"/></svg>`;

// ------------------------------------------------------------------ what you choose (saved at the end)

let S: Settings;
let first = true;
let name = "";
const goals = new Set<GoalId>();
/** how the cards started: only the ones you change switch anything (onboard.ts applyGoals) */
let goalsAtStart = new Set<GoalId>();
let goalsTouched = false;
const day = { days: [false, true, true, true, true, true, false], start: 9 * 60, end: 18 * 60 };
let mode: Settings["mode"] = "work";
const conn: Connected = { claude: false, gh: false, outlook: false, autostart: true };
const found = { claude: false };
let gh: { installed: boolean; login: string; error: string } | null = null;
let outlook = "";   // classic Outlook: ok | closed | new | error ("" = not asked yet)

// ------------------------------------------------------------------ the buddy

/** He stands at this scale on the stage (rig px → CSS px) */
const K = 0.98;
const stage = $("#stage");
const b = new Buddy(stage);
registerCore(b); registerLife(b); registerWork(b); registerPlay(b); registerClaude(b);
b.world.size = K;

/** Feet on the ink line, centred on the stage. */
function placeBuddy() {
  const side = $(".side").getBoundingClientRect(), floor = $(".floor").getBoundingClientRect();
  const left = side.width / 2 - CX * K, top = floor.top - side.top - GROUND * K + 1;
  stage.style.transform = `translate(${left}px, ${top}px) scale(${K})`;
  stage.dataset.x = String(left); stage.dataset.y = String(top);
}

/** His eyes follow the pointer: World.windowOrigin() is where his box sits on screen (physical px). */
document.addEventListener("mousemove", (e) => {
  const dpr = window.devicePixelRatio || 1;
  const x = Number(stage.dataset.x ?? 0), y = Number(stage.dataset.y ?? 0);
  b.world.fx = (window.screenX + x) * dpr + CX * dpr * K;
  b.world.fy = (window.screenY + y) * dpr + GROUND * dpr * K;
  b.setCursor(e.screenX * dpr, e.screenY * dpr);
});

let actKey = "";
const claudeAt = Date.now();
/** Play what he acts out now, unless he's already doing it. */
function act(n: string, args?: unknown, key = n + JSON.stringify(args ?? "")) {
  if (still()) return rest(); // less motion: he just stands with you
  if (key === actKey && b.actionName) return;
  actKey = key;
  const a = n === "claudeWork" ? { get: () => (actKey === key ? { key: "w", state: "working" as const, act: (args as any)?.act ?? "edit", actAt: claudeAt } : null) } : args;
  void b.play(n, a, { force: true });
}
function rest() { actKey = ""; void b.play("idle", undefined, { force: true }); }

// ------------------------------------------------------------------ the steps

interface Step {
  id: string;
  kicker: string;
  title: () => string;
  sub: () => string;
  body: () => string;
  /** wire up the body (runs after it's in the page) */
  bind?: (el: HTMLElement) => void;
  /** what he does when the step opens */
  enter?: () => void;
  next?: () => string;
}

const nm = () => esc(name.trim().split(/\s+/)[0] ?? "");

const HELLO: Step = {
  id: "hello", kicker: "Welcome",
  title: () => `Hi! I'm your <mark>desk buddy</mark>.`,
  sub: () => `I live on your taskbar and take care of the small stuff: your Teams status, breaks, meetings and files. Let's set me up. <b>It takes about a minute.</b>`,
  body: () => `
    <div class="field">
      <label for="nm">What should I call you?</label>
      <input id="nm" class="text" maxlength="30" autocomplete="given-name" spellcheck="false" placeholder="Your first name" value="${esc(name)}">
    </div>
    <p class="small">Optional. I use it when I say hello.</p>
    <p class="small" style="margin-top:22px"><button class="link" id="skip">${first ? "Skip setup, with all of that off" : "Close and keep my settings"}</button></p>`,
  bind: (el) => {
    const i = $<HTMLInputElement>("#nm", el);
    // he types along while you type your name
    i.oninput = () => { name = i.value; b.onKeys(1); if (b.actionName !== "typeAlong") act("typeAlong"); };
    $("#skip", el).onclick = () => void skip();
    setTimeout(() => i.focus(), 60);
  },
  enter: () => act("wave"),
  next: () => "Let's go",
};

const GOALS_STEP: Step = {
  id: "goals", kicker: "What I'll do",
  title: () => (nm() ? `What should I help with, <mark>${nm()}</mark>?` : `What should I <mark>help with</mark>?`),
  sub: () => `${first ? "Nothing is on until you pick it. " : ""}Pick as many as you like. Each one is a switch you can flip later in Settings.`,
  body: () => `<div class="goals" role="group" aria-label="What should I help with?">${GOALS.map((g) => `
    <button class="goal" data-id="${g.id}" aria-pressed="${goals.has(g.id)}">
      <span class="gi">${icon(g.icon)}<span class="tick">${CHECK}</span></span>
      <b>${g.title}${g.id === "claude" && found.claude ? `<em class="found">Found</em>` : ""}${g.id === "dev" && gh?.login ? `<em class="found">Signed in</em>` : ""}</b>
      <small>${g.text}</small>
    </button>`).join("")}</div>`,
  bind: (el) => {
    let hoverT = 0;
    const preview = (id: GoalId | null) => {
      clearTimeout(hoverT);
      hoverT = window.setTimeout(() => {
        const g = GOALS.find((x) => x.id === id) ?? GOALS.find((x) => goals.has(x.id) && x.id === lastOn);
        if (g) act(g.act.name, g.act.args); else rest();
      }, id ? 140 : 380);
    };
    $$<HTMLButtonElement>(".goal", el).forEach((c) => {
      const id = c.dataset.id as GoalId;
      c.onclick = () => {
        goalsTouched = true;
        if (goals.has(id)) goals.delete(id); else { goals.add(id); lastOn = id; }
        c.setAttribute("aria-pressed", String(goals.has(id)));
        if (goals.has(id)) { const g = GOALS.find((x) => x.id === id)!; act(g.act.name, g.act.args); } else rest();
        footer();
      };
      c.onpointerenter = () => preview(id);
      c.onfocus = () => { if (c.matches(":focus-visible")) preview(id); };
    });
    $(".goals", el).onpointerleave = () => preview(null);
  },
  enter: () => act("think"),
  next: () => (goals.size ? "Continue" : "Just keep me company"),
};
let lastOn: GoalId | null = null;

/** Steps added from other parts of the app, shown after the goals. `summary` adds lines to the last
 *  screen; `save` runs when you finish (not when you skip). */
interface ExtraStep extends Step { summary?: () => { icon: string; text: string }[]; save?: () => Promise<void> }
type StepMaker = (ctx: { act: typeof act; rest: typeof rest; footer: typeof footer; check: string }) => ExtraStep;
const EXTRA_STEPS: ExtraStep[] = [];
EXTRA_STEPS.push(...Object.values(import.meta.glob<{ step?: StepMaker }>("../ai/*.welcome.ts", { eager: true })).flatMap((m) => (m.step ? [m.step({ act, rest, footer, check: CHECK })] : [])));

const DAY_ORDER = [1, 2, 3, 4, 5, 6, 0];
const DAY_LETTER = ["S", "M", "T", "W", "T", "F", "S"];
const DAY_FULL = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const PRESETS = [
  { label: "9 to 5", start: 9 * 60, end: 17 * 60 },
  { label: "9 to 6", start: 9 * 60, end: 18 * 60 },
  { label: "Late shift · 14 to 23", start: 14 * 60, end: 23 * 60 },
  { label: "Night · 22 to 6", start: 22 * 60, end: 6 * 60 },
];
const toMin = (v: string) => { const [h, m] = v.split(":").map(Number); return (h || 0) * 60 + (m || 0); };

const DAY_STEP: Step = {
  id: "day", kicker: "Your hours",
  title: () => `When do you <mark>work</mark>?`,
  sub: () => `I keep you Available, remind you to take breaks and brief you <b>only in these hours</b>. The rest of the time I'm just company.`,
  body: () => `
    <div class="days" role="group" aria-label="Work days">${DAY_ORDER.map((d) => `<button class="day" data-d="${d}" aria-pressed="${day.days[d]}" aria-label="${DAY_FULL[d]}">${DAY_LETTER[d]}</button>`).join("")}</div>
    <div class="times">
      <label>Start<input type="time" id="ts" value="${hhmm(day.start)}"></label>
      <span class="dash">–</span>
      <label>End<input type="time" id="te" value="${hhmm(day.end)}"></label>
      <span class="len" id="len"></span>
    </div>
    <div class="ruler" aria-hidden="true"><div class="track" id="track"></div><div class="ticks"><span>00</span><span>06</span><span>12</span><span>18</span><span>24</span></div></div>
    <div class="presets" role="group" aria-label="Common hours">${PRESETS.map((p, i) => `<button class="chip" data-p="${i}">${p.label}</button>`).join("")}</div>
    <p class="small" id="dayWarn" hidden>No work days picked, so I won't keep you Available or brief you.</p>`,
  bind: (el) => {
    const draw = () => {
      const track = $("#track", el);
      const pct = (m: number) => (m / 1440) * 100;
      const segs = day.end > day.start ? [[day.start, day.end]] : day.end === day.start ? [[0, 1440]] : [[day.start, 1440], [0, day.end]];
      // keep the same two elements so the ink slides when the hours change
      while (track.children.length < 2) track.append(Object.assign(document.createElement("i"), { className: "seg" }));
      [...track.children].forEach((s, i) => {
        const g = segs[i] as number[] | undefined, e = s as HTMLElement;
        e.style.left = `${g ? pct(g[0]) : pct(day.end)}%`;
        e.style.width = `${g ? pct(g[1] - g[0]) : 0}%`;
      });
      let now = track.parentElement!.querySelector<HTMLElement>(".now");
      if (!now) { now = Object.assign(document.createElement("i"), { className: "now" }); track.parentElement!.append(now); }
      const d = new Date();
      now.style.left = `${pct(d.getHours() * 60 + d.getMinutes())}%`;
      $("#len", el).textContent = `${shiftHours(day.start, day.end)} h`;
      $$<HTMLButtonElement>(".chip", el).forEach((c) => { const p = PRESETS[Number(c.dataset.p)]; c.setAttribute("aria-pressed", String(p.start === day.start && p.end === day.end)); });
      $("#dayWarn", el).hidden = day.days.some(Boolean);
      act("holdSign", { text: `${hhmm(day.start)}–${hhmm(day.end)}`, dur: 60 });
    };
    $$<HTMLButtonElement>(".day", el).forEach((c) => (c.onclick = () => {
      const d = Number(c.dataset.d);
      day.days[d] = !day.days[d];
      c.setAttribute("aria-pressed", String(day.days[d]));
      draw();
    }));
    const ts = $<HTMLInputElement>("#ts", el), te = $<HTMLInputElement>("#te", el);
    ts.onchange = () => { if (ts.value) { day.start = toMin(ts.value); draw(); } };
    te.onchange = () => { if (te.value) { day.end = toMin(te.value); draw(); } };
    $$<HTMLButtonElement>(".chip", el).forEach((c) => (c.onclick = () => {
      const p = PRESETS[Number(c.dataset.p)];
      day.start = p.start; day.end = p.end;
      ts.value = hhmm(p.start); te.value = hhmm(p.end);
      draw();
    }));
    draw();
  },
};

// ---- connect: one row per thing you picked that needs a connection

function connectRows() {
  const rows: string[] = [];
  const row = (id: string, ic: string, title: string, text: string, action: string, ok = false) =>
    `<div class="row${ok ? " ok" : ""}" data-row="${id}"><span class="gi">${icon(ok ? "check" : ic)}</span><div><b>${title}</b><span>${text}</span></div><div class="act">${action}</div></div>`;
  const okTag = (t: string) => `<span class="ok-tag">${CHECK}${t}</span>`;
  if (goals.has("claude")) {
    rows.push(conn.claude
      ? row("claude", "laptop", "Claude Code", "Connected. New sessions tell me when they finish or need you.", okTag("Connected"), true)
      : row("claude", "laptop", "Claude Code", found.claude
        ? "Adds my hooks to <b>~/.claude/settings.json</b>. A backup is kept, and Settings undoes it."
        : "Not on this PC yet. Connect anyway and it works as soon as you install it.", `<button class="btn" id="ccGo">Connect</button>`));
  }
  if (goals.has("dev")) {
    rows.push(!gh ? row("gh", "plug", "GitHub", "Checking for the GitHub CLI…", "")
      : gh.login ? row("gh", "plug", "GitHub", `Signed in as <b>${esc(gh.login)}</b>. I'll tell you about reviews, merges and failed checks.`, okTag("Ready"), true)
      : !gh.installed ? row("gh", "plug", "GitHub", "Uses the free GitHub CLI with your own sign-in, so I never see a token.", `<button class="btn" id="ghInstall">Install</button>`)
      : row("gh", "plug", "GitHub", "Sign in once in your browser. I never see a token.", `<button class="btn" id="ghSign">Sign in</button><button class="btn soft" id="ghCheck">Check</button>`));
  }
  if (goals.has("calls")) {
    rows.push(outlook === "" ? row("cal", "calendar", "Meetings", "Looking for classic Outlook…", "")
      : outlook === "ok" ? row("cal", "calendar", "Meetings", "Classic Outlook found. I'll warn you 5 minutes before each meeting, with Join.", okTag("Found"), true)
      : outlook === "closed" ? row("cal", "calendar", "Meetings", "I read classic Outlook whenever it's open. Other calendars: Settings → Work day.", "")
      : row("cal", "calendar", "Meetings", "Add meetings from my menu (type “14:30 Standup”), or a calendar link in Settings → Work day.", ""));
  }
  return rows.join("");
}

const CONNECT: Step = {
  id: "connect", kicker: "Connect",
  title: () => `Plug me into your <mark>tools</mark>.`,
  sub: () => `One click each, and all optional. Skip any of them and connect later in Settings.`,
  body: () => `<div class="rows" id="rows">${connectRows()}</div>`,
  bind: (el) => {
    const redraw = () => { $("#rows", el).innerHTML = connectRows(); wire(); };
    const busy = (id: string, label: string) => { const x = document.getElementById(id) as HTMLButtonElement | null; if (x) { x.disabled = true; x.textContent = label; } };
    const say = (rowId: string, text: string) => { const s = el.querySelector(`[data-row="${rowId}"] div span`); if (s) s.textContent = text; };
    const wire = () => {
      const cc = document.getElementById("ccGo");
      if (cc) cc.onclick = async () => {
        busy("ccGo", "Connecting…");
        try { conn.claude = await invoke<boolean>("claude_hooks_set", { on: true }); if (conn.claude) act("celebrate"); redraw(); }
        catch (e) { redraw(); say("claude", `Couldn't connect: ${String(e)}`); }
      };
      const gi = document.getElementById("ghInstall");
      if (gi) gi.onclick = async () => {
        busy("ghInstall", "Installing…");
        say("gh", "Installing the GitHub CLI with winget. About a minute.");
        act("holdUp", { prop: "box", dur: 90 });
        try { await invoke("install_tool", { tool: "GitHub CLI" }); } catch (e) { say("gh", String(e)); }
        await checkGh(); redraw();
      };
      const gs = document.getElementById("ghSign");
      if (gs) gs.onclick = async () => {
        try { await invoke("gh_sign_in"); say("gh", "Finish signing in in the window that opened, then press Check."); } catch (e) { say("gh", String(e)); }
      };
      const gc = document.getElementById("ghCheck");
      if (gc) gc.onclick = async () => { busy("ghCheck", "Checking…"); await checkGh(); redraw(); if (gh?.login) act("celebrate"); };
    };
    wire();
    // answers that arrive while the step is open
    onConnectChange = redraw;
    if (goals.has("calls") && outlook === "") void checkOutlook();
    if (goals.has("dev") && !gh) void checkGh().then(() => onConnectChange?.());
  },
  enter: () => act("holdUp", { prop: "plug", dur: 60 }),
};
let onConnectChange: (() => void) | null = null;

async function checkGh() {
  gh = await invoke<{ installed: boolean; login: string; error: string }>("gh_status").catch((e) => ({ installed: false, login: "", error: String(e) }));
  conn.gh = !!gh.login;
}
async function checkOutlook() {
  const r = await invoke<{ status: string }>("calendar_outlook", { days: 1 }).catch(() => ({ status: "error" }));
  outlook = r.status;
  conn.outlook = outlook === "ok";
  onConnectChange?.();
}

const MODES: { id: Settings["mode"]; icon: string; title: string; text: string; act: [string, unknown?] }[] = [
  { id: "work", icon: "briefcase", title: "Work", text: "Calm. Stays on the taskbar and speaks up about twice an hour.", act: ["typeAlong"] },
  { id: "chill", icon: "party", title: "Chill", text: "Full personality. Wanders, climbs your windows and chats more.", act: ["juggle"] },
  { id: "quiet", icon: "moon", title: "Quiet", text: "Sits still. No chatter and no break reminders.", act: ["sleep", { sitting: true }] },
];

const MODE_STEP: Step = {
  id: "mode", kicker: "Personality",
  title: () => `How much should I <mark>speak up</mark>?`,
  sub: () => `In every mode, meetings and anything waiting for your answer still get through.`,
  body: () => `
    <div class="modes" role="radiogroup" aria-label="How much should I speak up?">${MODES.map((m) => `
      <button class="mode" role="radio" data-m="${m.id}" aria-checked="${mode === m.id}" tabindex="${mode === m.id ? 0 : -1}">${icon(m.icon)}<b>${m.title}</b><small>${m.text}</small></button>`).join("")}</div>
    <div class="switch-row">
      <div><b>Start with Windows</b><span>So I'm on your taskbar every morning.</span></div>
      <button class="sw" id="auto" role="switch" aria-checked="${conn.autostart}" aria-label="Start with Windows"></button>
    </div>`,
  bind: (el) => {
    const pick = (m: Settings["mode"], focus = false) => {
      mode = m;
      $$<HTMLButtonElement>(".mode", el).forEach((x) => { const on = x.dataset.m === m; x.setAttribute("aria-checked", String(on)); x.tabIndex = on ? 0 : -1; if (on && focus) x.focus(); });
      const d = MODES.find((x) => x.id === m)!;
      act(d.act[0], d.act[1]);
    };
    $$<HTMLButtonElement>(".mode", el).forEach((x) => {
      x.onclick = () => pick(x.dataset.m as Settings["mode"]);
      x.onkeydown = (e) => {
        const i = MODES.findIndex((m) => m.id === mode);
        if (e.key === "ArrowRight" || e.key === "ArrowDown") { e.preventDefault(); pick(MODES[(i + 1) % 3].id, true); }
        if (e.key === "ArrowLeft" || e.key === "ArrowUp") { e.preventDefault(); pick(MODES[(i + 2) % 3].id, true); }
      };
    });
    const sw = $<HTMLButtonElement>("#auto", el);
    sw.onclick = () => { conn.autostart = !conn.autostart; sw.setAttribute("aria-checked", String(conn.autostart)); };
  },
  enter: () => { const d = MODES.find((x) => x.id === mode)!; act(d.act[0], d.act[1]); },
};

const DONE: Step = {
  id: "done", kicker: "All set",
  title: () => (nm() ? `You're all set, <mark>${nm()}</mark>.` : `You're <mark>all set</mark>.`),
  sub: () => `Here's what I'll do. Change any of it from right-click → Settings.`,
  body: () => {
    const preview = structuredClone(S);
    applyChoices(preview);
    const lines = summary(preview, goals, conn);
    // their lines go before the last one (starting with Windows)
    lines.splice(lines.length - 1, 0, ...EXTRA_STEPS.flatMap((s) => s.summary?.() ?? []));
    return `<ul class="list">${lines.map((l, i) => `<li style="animation-delay:${0.12 + i * 0.05}s">${icon(l.icon)}<span>${esc(l.text)}</span></li>`).join("")}</ul>
      ${first ? `<p class="list-note">Next, three quick things to try with me on your taskbar.</p>` : ""}`;
  },
  enter: () => act("celebrate"),
  next: () => `${first ? "Meet me on the taskbar" : "Done"} ${ARROW}`,
};

/** Today's steps: Connect only when something you picked needs it. */
const steps = () => [HELLO, GOALS_STEP, ...EXTRA_STEPS, DAY_STEP, ...(goals.has("claude") || goals.has("dev") || goals.has("calls") ? [CONNECT] : []), MODE_STEP, DONE];

// ------------------------------------------------------------------ moving between steps

let at = 0;
let moving = false;
const stepEl = $("#step");

function footer() {
  const list = steps(), s = list[at];
  $("#back").hidden = at === 0;
  $("#next").innerHTML = s.next?.() ?? "Continue";
  $("#hint").innerHTML = at === list.length - 1 ? "" : `<kbd>Enter</kbd> to continue`;
  const p = list.length > 1 ? at / (list.length - 1) : 1;
  $<HTMLElement>(".floor-ink").style.setProperty("--p", String(p));
  $(".floor").setAttribute("aria-valuenow", String(Math.round(p * 100)));
  $("#countN").textContent = String(at + 1).padStart(2, "0");
  $("#countOf").textContent = `/ ${String(list.length).padStart(2, "0")}`;
}

function render(dir: 1 | -1 | 0) {
  const s = steps()[at];
  onConnectChange = null;
  stepEl.className = "step";
  stepEl.innerHTML = `<p class="kicker">${s.kicker}</p><h1 tabindex="-1">${s.title()}</h1><p class="sub">${s.sub()}</p><div class="body">${s.body()}</div>`;
  void stepEl.offsetWidth; // restart the entrance
  stepEl.className = `step in${dir < 0 ? " back" : ""}`;
  s.bind?.(stepEl);
  s.enter?.();
  footer();
  // the keyboard lands on the heading: Tab goes to the first control, and Enter is Continue, as it says
  if (s.id !== "hello" && dir !== 0) $("h1", stepEl).focus({ preventScroll: true });
}

async function go(dir: 1 | -1) {
  if (moving) return;
  const list = steps();
  const to = at + dir;
  if (to < 0) return;
  if (to >= list.length) return void finish();
  moving = true;
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (!reduce) { stepEl.className = "step out"; await sleep(130); }
  at = to;
  render(dir);
  moving = false;
}

$("#next").onclick = () => void go(1);
$("#back").onclick = () => void go(-1);
$("#close").onclick = () => void skip();
document.addEventListener("keydown", (e) => {
  if (e.key !== "Enter" || e.repeat || e.isComposing) return;
  const t = e.target as HTMLElement;
  // Enter on a button presses that button; anywhere else (the page, a text or time field) it's Continue.
  // On something you switch or pick (a card, a mode, a switch) too: Space does that, and Enter right
  // after clicking a card used to unpick it.
  if (t.tagName === "BUTTON" && !t.matches("[aria-pressed], [aria-checked]")) return;
  e.preventDefault();
  void go(1);
});

// ------------------------------------------------------------------ saving

/** Everything chosen here, onto a settings object. */
function applyChoices(s: Settings) {
  if (name.trim()) s.userName = name.trim().slice(0, 30);
  applyGoals(s, goals, goalsAtStart);
  s.keep.days = [...day.days];
  s.keep.startMin = day.start;
  s.keep.endMin = day.end;
  s.mode = mode;
  if (mode !== "quiet") s.modeBefore = mode;
  s.shhUntil = 0;
  s.autostart = conn.autostart;
}

let closing = false;
async function setAutostart(on: boolean) {
  try { if (on) await autoOn(); else if (await autoIs()) await autoOff(); } catch { /* dev build: no autostart */ }
}

async function done(skipped: boolean) {
  if (closing) return;
  closing = true;
  try {
    await patchSettings((s) => {
      if (!skipped) applyChoices(s);
      s.firstRun = false;
      if (first) s.firstSteps = { done: [], off: false, since: Date.now() };
    });
    if (!skipped) for (const s of EXTRA_STEPS) await s.save?.().catch(() => {});
    // (skipped on a new install: it stays off, see untouched() in shared/onboard.ts)
    await setAutostart(skipped ? (first ? S.autostart : await autoIs().catch(() => S.autostart)) : conn.autostart);
    await emit("welcome-done", { first, skipped });
  } finally {
    await win.close();
  }
}
const finish = () => done(false);
const skip = () => done(true);
// Alt+F4 or the taskbar's Close: the same as Skip
void win.onCloseRequested(async (e) => { if (!closing) { e.preventDefault(); await skip(); } });

// ------------------------------------------------------------------ boot

(async () => {
  S = await loadSettings();
  first = S.firstRun;
  name = S.userName;
  day.days = [...S.keep.days]; day.start = S.keep.startMin; day.end = S.keep.endMin;
  mode = S.mode === "quiet" ? "quiet" : S.mode;
  await refreshCustomSkins();
  const skin = resolveSkin(S.skin);
  applyLookVars(document.documentElement, skin.id, normalizeLook(S.look));
  b.setSkinLayers(skin.layers);
  b.setLook(S.look);
  b.hat = S.accessory === "auto" || S.accessory === "none" ? "" : S.accessory;

  const [present, hooks, auto] = await Promise.all([
    invoke<boolean>("claude_present").catch(() => false),
    invoke<boolean>("claude_hooks_status").catch(() => false),
    first ? Promise.resolve(S.autostart) : autoIs().catch(() => S.autostart),
  ]);
  found.claude = present || hooks;
  conn.claude = hooks;
  conn.autostart = auto;
  goalsFrom(S, { claude: found.claude && !first, gh: false }).forEach((g) => goals.add(g));
  goalsAtStart = new Set(goals);

  // GitHub is slower to ask (it runs gh): if you're signed in, the card says so. When you set him up
  // again it's picked for you too, but only
  // before you've seen the cards or while they're open and untouched; never behind your back later
  void checkGh().then(() => {
    if (!gh?.login) return void onConnectChange?.();
    const onCards = steps()[at].id === "goals";
    if (!first && (at === 0 || (onCards && !goalsTouched))) goals.add("dev");
    if (onCards) {
      const c = document.querySelector<HTMLElement>('.goal[data-id="dev"]');
      if (c && !c.querySelector(".found")) c.querySelector("b")!.insertAdjacentHTML("beforeend", `<em class="found">Signed in</em>`);
      c?.setAttribute("aria-pressed", String(goals.has("dev")));
      footer();
    }
    onConnectChange?.();
  });

  placeBuddy();
  b.start();
  render(0);
  // shown only once it has drawn: no white flash
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  await win.show();
  await invoke("focus_me").catch(() => win.setFocus());
  $<HTMLInputElement>("#nm")?.focus();
})();
