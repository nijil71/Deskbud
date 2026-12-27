// Dev-only: boot the real panel with the fake Tauri bridge so it can be opened in a browser.
import "./tauri-stub";

const w = window as any;
const real = w.__TAURI_INTERNALS__.invoke;
const notes = [
  { id: "n1", text: "Buy oat milk", color: "#fff4a8", ts: Date.now() - 3600_000 },
  { id: "n2", text: "Standup: menu flyout", color: "#cdeffd", ts: Date.now() - 1800_000 },
  { id: "n3", text: "Call the dentist", color: "#ffd6e0", ts: Date.now() - 600_000 },
  { id: "n4", text: "Print the boarding pass", color: "#d7f5d0", ts: Date.now() - 500_000 },
  { id: "n5", text: "Water the plants", color: "#eadcff", ts: Date.now() - 400_000 },
  { id: "n6", text: "Reply to the landlord", color: "#fff4a8", ts: Date.now() - 300_000 },
  { id: "n7", text: "Pack a charger", color: "#cdeffd", ts: Date.now() - 200_000 },
  { id: "n8", text: "Book the dentist follow-up", color: "#ffd6e0", ts: Date.now() - 100_000 },
];
const clips = [
  "Deskbud panel preview", "npm test && npm run build", "Hold to clear recent copies",
  "Soft layered shadows on the menu", "Scroll-edge fade on long lists", "Undo a deleted note",
  "Save as skin", "Focus for 25m", "Pin a snip near the taskbar", "Clipboard history item ten",
  "Another recent copy for the fade", "Last preview clip so the list overflows",
];

const q = new URLSearchParams(location.search);
const dayKey = (d = new Date()) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
const addDays = (key: string, n: number) => { const d = new Date(key + "T12:00:00"); d.setDate(d.getDate() + n); return dayKey(d); };
const today = dayKey();
const atToday = (h: number, m: number) => { const d = new Date(); d.setHours(h, m, 0, 0); return d.getTime(); };
const previewDay = (day: string, activeH: number, first = 9 * 60 + 5) => ({
  day, first, last: first + Math.round(activeH * 60), active: Math.round(activeH * 3600),
  apps: { "VS Code": Math.round(activeH * 1800), Chrome: Math.round(activeH * 900), Terminal: Math.round(activeH * 600) },
  things: {}, cats: {}, calls: 3, callSec: 18 * 60, focus: 5, breaks: 4, nudges: 0, pets: 0, news: 0, lunch: 12 * 60 + 30, songs: {},
});
const previewActivity: Record<string, ReturnType<typeof previewDay>> = { [today]: previewDay(today, 5) };
for (let i = 1; i <= 16; i++) previewActivity[addDays(today, -i)] = previewDay(addDays(today, -i), i < 7 ? 6.2 : 5.2);
try {
  localStorage.setItem("deskbud.phone.log", JSON.stringify([
    { id: "p1", dir: "out", kind: "text", text: "Standup notes for Monday", ts: Date.now() - 5 * 60_000 },
    { id: "p2", dir: "in", kind: "file", name: "boarding-pass.pdf", size: 184320, ts: Date.now() - 26 * 3600_000 },
    { id: "p3", dir: "out", kind: "file", name: "deskbud-agents.png", size: 462848, ts: Date.now() - 27 * 3600_000 },
    { id: "p4", dir: "in", kind: "text", text: "https://github.com/nijil71/Deskbud/pull/18", ts: Date.now() - 28 * 3600_000 },
    { id: "p5", dir: "out", kind: "text", text: "Groceries: oat milk, rice, coffee", ts: Date.now() - 50 * 3600_000 },
  ]));
} catch { /* private mode */ }
const previewSettings: Record<string, unknown> = {
  firstRun: false,
  meetings: [
    { id: "m1", time: "12:00", title: "Standup", date: today },
    { id: "m2", time: "15:30", title: "Design review", date: today },
  ],
};
if (q.get("face")) previewSettings.focusFace = q.get("face");
if (q.get("theme")) previewSettings.focusDialTheme = q.get("theme");
if (q.get("card")) previewSettings.agentCardTheme = q.get("card") === "paper" ? "paper" : "dark";
if (q.get("char")) previewSettings.character = q.get("char");
if (q.get("skin")) previewSettings.skin = q.get("skin");
if (q.get("tab") && !location.hash) location.hash = q.get("tab")!;

const cbs = new Map<number, (payload: unknown) => void>();
let cbId = 1;
w.__TAURI_INTERNALS__.transformCallback = (cb: (payload: unknown) => void) => {
  const id = cbId++;
  cbs.set(id, cb);
  return id;
};

const listeners = new Map<string, { id: number; handler: number }[]>();
let eventId = 1;
const fire = (event: string, payload: unknown) => {
  for (const l of listeners.get(event) ?? []) cbs.get(l.handler)?.({ event, id: l.id, payload });
};

let focus = {
  phase: "idle" as "idle" | "work" | "short" | "long",
  endsAt: 0, remaining: 25 * 60_000, total: 25 * 60_000, round: 1, rounds: 4, paused: false, task: "",
};
if (q.get("run") === "1") {
  const total = 25 * 60_000;
  const left = Math.min(1, Math.max(0, Number(q.get("left") ?? "0.62")));
  const remaining = Math.round(total * left);
  focus = { phase: q.get("break") === "1" ? "short" : "work", endsAt: Date.now() + remaining, remaining, total, round: 1, rounds: 4, paused: q.get("paused") === "1", task: "" };
}

w.__TAURI_INTERNALS__.invoke = async (cmd: string, args: any) => {
  if (cmd === "plugin:store|get") {
    if (args?.key === "notes") return [notes, true];
    if (args?.key === "settings") return [previewSettings, true];
    if (args?.key === "activity") return [previewActivity, true];
    return real(cmd, args);
  }
  if (cmd === "plugin:store|set") {
    if (args?.key === "settings") Object.assign(previewSettings, args.value ?? {});
    if (args?.key === "notes" && Array.isArray(args.value)) {
      notes.splice(0, notes.length, ...args.value);
    }
    return real(cmd, args);
  }
  if (cmd === "plugin:event|listen") {
    const list = listeners.get(args.event) ?? [];
    const id = eventId++;
    list.push({ id, handler: args.handler });
    listeners.set(args.event, list);
    return id;
  }
  if (cmd === "plugin:event|unlisten") {
    const list = listeners.get(args.event) ?? [];
    listeners.set(args.event, list.filter((l) => l.id !== args.eventId && l.id !== args.id));
    return null;
  }
  if (cmd === "plugin:event|emit") {
    if (args.event === "focus-query") fire("focus-state", { ...focus, remaining: focus.paused || focus.phase === "idle" ? focus.remaining : Math.max(0, focus.endsAt - Date.now()) });
    else if (args.event === "focus-cmd") {
      const a = args.payload?.action;
      if (a === "start" || a === "break") {
        const mins = args.payload?.minutes ?? (a === "break" ? 5 : 25);
        const total = mins * 60_000;
        focus = { phase: a === "break" ? "short" : "work", endsAt: Date.now() + total, remaining: total, total, round: 1, rounds: 4, paused: false, task: args.payload?.task ?? "" };
      } else if (a === "pause" && focus.phase !== "idle") {
        focus.remaining = Math.max(0, focus.endsAt - Date.now()); focus.paused = true;
      } else if (a === "resume" && focus.paused) {
        focus.endsAt = Date.now() + focus.remaining; focus.paused = false;
      } else if (a === "stop" || a === "skip") {
        focus = { phase: "idle", endsAt: 0, remaining: 25 * 60_000, total: 25 * 60_000, round: 1, rounds: 4, paused: false, task: "" };
      }
      fire("focus-state", { ...focus });
    } else if (args.event === "calendar-query") {
      fire("calendar-state", {
        at: Date.now(),
        sources: [{ name: "Outlook", ok: true, note: "", count: 4 }],
        events: [
          { id: "e1", title: "Daily standup", start: atToday(9, 5), end: atToday(9, 20), allDay: false, location: "", url: "https://teams.microsoft.com/l/meetup-join/demo", busy: true },
          { id: "e2", title: "Design review · Capture Studio", start: atToday(11, 30), end: atToday(12, 0), allDay: false, location: "", url: "", busy: true },
          { id: "e3", title: "1:1 with Arun", start: atToday(14, 5), end: atToday(14, 35), allDay: false, location: "", url: "https://meet.google.com/demo", busy: true },
          { id: "e4", title: "Focus block", start: atToday(16, 0), end: atToday(17, 0), allDay: false, location: "", url: "", busy: false },
        ],
      });
    } else fire(args.event, args.payload);
    return null;
  }
  if (cmd === "clip_history") return clips;
  if (cmd === "clip_pins") return clips.slice(0, 1);
  if (cmd === "clip_remove") {
    if (args?.text == null) clips.splice(0, clips.length);
    else {
      const i = clips.indexOf(args.text);
      if (i >= 0) clips.splice(i, 1);
    }
    return true;
  }
  if (cmd === "clip_restore") {
    const text = String(args?.text ?? "");
    const i = Math.max(0, Math.min(Number(args?.index ?? clips.length), clips.length));
    if (text && !clips.includes(text)) clips.splice(i, 0, text);
    return true;
  }
  if (cmd === "clip_set" || cmd === "clip_pin") return true;
  if (cmd === "skins_save_pack") return "";
  if (cmd === "focus_me") return true;
  if (cmd === "claude_hooks_status" || cmd === "agent_hooks_status") return q.get("hooks") !== "0";
  if (cmd === "agent_events" || cmd === "agent_day_events") {
    if (q.get("empty") === "1") return [];
    const { previewAgentSeed } = await import("../panel/agentdesk");
    return previewAgentSeed().events;
  }
  if (cmd === "inbox_pending") {
    if (q.get("empty") === "1") return [];
    const { previewAgentSeed } = await import("../panel/agentdesk");
    return previewAgentSeed().perms.map((p) => ({ kind: "perm", ...p }));
  }
  if (cmd === "claude_usage") return q.get("empty") === "1" ? null : { cost_usd: 1.84 };
  if (cmd === "tg_status") return { linked: true, bot: "deskbud_bot", low: true, unplug: false, full: false, claude: true, inbox: true, approvals: false, handoff: true, status: true, reply: false, error: "", levels: [20, 10], hasBattery: true };
  if (cmd === "agent_focus" || cmd === "clip_set_png") return true;
  if (cmd === "save_day_png") return "Downloads\\\\deskbud-agents.png";
  if (cmd === "inbox_answer") return null;
  return real(cmd, args);
};

await import("../panel/panel.ts");
w.previewReady = true;
