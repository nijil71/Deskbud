import { batchTwoPreview } from "./batch-two-preview.ts";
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
const previewSettings: Record<string, unknown> = { firstRun: false };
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
  const batchTwoResult = batchTwoPreview({ command: cmd, args: args ?? {}, emit: fire });
  if (batchTwoResult !== undefined) return batchTwoResult;
  if (cmd === "plugin:store|get") {
    if (args?.key === "notes") return [notes, true];
    if (args?.key === "settings") return [previewSettings, true];
    if (args?.key === "activity") return [previewActivity(), true];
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
    } else fire(args.event, args.payload);
    return null;
  }
  if (cmd === "tg_status") return { linked: true, bot: "deskbud_preview", low: false, unplug: false, full: false, claude: false, inbox: false, approvals: false, handoff: true, status: false, reply: false, error: "", levels: [20, 10], hasBattery: false };
  if (cmd === "file_infos") {
    return (args?.paths ?? []).map((path: string) => ({ path, name: String(path).split(/[\\/]/).pop(), size: 240_000, dir: false, exists: true }));
  }
  if (cmd === "phone_log" || cmd === "tg_log") return [];
  if (cmd === "clip_history") return clips;
  if (cmd === "clip_pins") return [];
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
  if (cmd === "agent_focus") return { exe: "claude.exe", opened: true };
  if (cmd === "clip_set_png") return true;
  if (cmd === "save_day_png") return "Downloads\\\\deskbud-agents.png";
  if (cmd === "inbox_answer") return null;
  return real(cmd, args);
};

function previewActivity() {
  const d = new Date();
  const day = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  return {
    [day]: {
      day, first: 9 * 60 + 12, last: 17 * 60 + 40, active: 6 * 3600 + 42 * 60 + (w.previewExtra ?? 0),
      apps: { "VS Code": 8280, Terminal: 3840, Brave: 3720, Chrome: 2040, Notion: 2400, Word: 1440, Teams: 1680, Zoom: 720, Outlook: 900 },
      things: { Deskbud: { s: 5400, app: "VS Code", kind: "project" }, "panel.ts": { s: 2100, app: "VS Code", kind: "doc" } },
      cats: { code: 9180, terminal: 3840, browser: 3660, office: 1440, mail: 900, teams: 1680, video: 1200, other: 3120 },
      appCats: {
        "VS Code": { code: 8280 }, Terminal: { terminal: 3840 }, Brave: { browser: 2820, code: 900 }, Chrome: { browser: 840, video: 1200 },
        Notion: { other: 2400 }, Word: { office: 1440 }, Teams: { teams: 1680 }, Zoom: { other: 720 }, Outlook: { mail: 900 },
      },
      calls: 3, callSec: 2400, focus: 2, breaks: 1, nudges: 4, pets: 2, news: 1, lunch: 12 * 60 + 30, songs: {},
      tasks: { "panel polish": { n: 2, s: 3000 } },
    },
  };
}

await import("../panel/panel.ts");
w.previewReady = true;
