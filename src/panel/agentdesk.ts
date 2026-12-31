// My day → Agents: the queue of agents that need you, and the day's picture to share.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { icon } from "../shared/icons";
import { collapseAway } from "./micro-ui";
import { openPicture } from "./viewer";
import {
  wentTo, type Went,
  AttentionInbox, agentLabel, fmtWait, inboxFrom, type AgentEvent, type AttentionRow, type PermHint,
} from "../services/agents";
import { applyDismissed, dismissEverywhere, onDismissed } from "../services/dismissed";
import { aboutHtml, answerHtml, esc, focusAfter, settling, syncRows } from "../shared/attnrows";
import { dayKey, statsForDay, type AgentDayStats } from "../services/agentday";
import { dayCardPng, dayCardSvg, normalizeDayCardTheme } from "../comic/daycard";
import type { Settings } from "../shared/settings";
import { refreshCustomCharacters } from "../shared/characters";

export interface AgentDeskOpts {
  settings: Settings;
  save: () => Promise<void>;
  toast: (msg: string) => void;
  openDev: () => void;
  preview?: boolean;
}

interface InboxItem {
  kind: string;
  id: string;
  tool?: string;
  detail?: string;
  preview?: string;
  cut?: boolean;
  project?: string;
  session?: string;
  agent?: string;
  ts: number;
}

let box = new AttentionInbox();
let events: AgentEvent[] = [];
let perms: PermHint[] = [];
let hooksOn = false;

function demoNow() {
  return Date.now();
}

/** Realistic populated fixtures for panel-preview screenshots. */
export function previewAgentSeed(now = demoNow()): { events: AgentEvent[]; perms: PermHint[]; cost: number } {
  const min = 60_000;
  return {
    cost: 1.84,
    events: [
      { event: "prompt", agent: "claude", project: "Deskbud", session: "cl-wait", ts: now - 18 * min, win: 11, title: "Calmer panel animations" },
      { event: "pre", agent: "claude", project: "Deskbud", session: "cl-wait", ts: now - 16 * min, act: "edit" },
      { event: "notify", agent: "claude", project: "Deskbud", session: "cl-wait", ts: now - 4 * min - 8000, message: "Allow edit to panel.ts?", win: 11 },
      { event: "prompt", agent: "codex", project: "atlas-api", session: "cx-stuck", ts: now - 22 * min, win: 12 },
      { event: "pre", agent: "codex", project: "atlas-api", session: "cx-stuck", ts: now - 19 * min, act: "test" },
      { event: "prompt", agent: "cursor", project: "notes-app", session: "cu-fin", ts: now - 9 * min, win: 13 },
      { event: "stop", agent: "cursor", project: "notes-app", session: "cu-fin", ts: now - 3 * min - 12000, message: "Shipped the notes filter", win: 13 },
      { event: "prompt", agent: "claude", project: "Deskbud", session: "cl-done", ts: now - 40 * min },
      { event: "stop", agent: "claude", project: "Deskbud", session: "cl-done", ts: now - 26 * min, title: "Memory use with and without the AI helpers" },
      { event: "allow", agent: "claude", project: "Deskbud", session: "cl-done", ts: now - 38 * min },
      { event: "deny", agent: "codex", project: "atlas-api", session: "cx-stuck", ts: now - 50 * min },
      { event: "prompt", agent: "codex", project: "atlas-api", session: "cx-old", ts: now - 70 * min },
      { event: "stop", agent: "codex", project: "atlas-api", session: "cx-old", ts: now - 56 * min },
      { event: "prompt", agent: "cursor", project: "notes-app", session: "cu-old", ts: now - 80 * min },
      { event: "stop", agent: "cursor", project: "notes-app", session: "cu-old", ts: now - 74 * min },
    ],
    perms: [{
      id: "p-demo", agent: "claude", session: "cl-wait", project: "Deskbud",
      tool: "Edit", detail: "src/panel/panel.ts", preview: "- const wait = 900;\n+ const wait = 400;\n+ const calm = reducedMotion();\n", ts: now - 4 * min - 8000,
    }],
  };
}

async function loadHooks(): Promise<boolean> {
  const [cc, cx, cu] = await Promise.all([
    invoke<boolean>("claude_hooks_status").catch(() => false),
    invoke<boolean>("agent_hooks_status", { agent: "codex" }).catch(() => false),
    invoke<boolean>("agent_hooks_status", { agent: "cursor" }).catch(() => false),
  ]);
  return !!(cc || cx || cu);
}

async function loadEvents(preview?: boolean): Promise<AgentEvent[]> {
  if (preview) return previewAgentSeed().events;
  const rows = await invoke<AgentEvent[]>("agent_events").catch(() => [] as AgentEvent[]);
  return Array.isArray(rows) ? rows : [];
}

async function loadPerms(preview?: boolean): Promise<PermHint[]> {
  if (preview) return previewAgentSeed().perms;
  const raw = await invoke<InboxItem[]>("inbox_pending").catch(() => [] as InboxItem[]);
  const items = Array.isArray(raw) ? raw : [];
  return items.filter((x) => x.kind === "perm").map((x) => ({
    id: x.id, agent: x.agent, session: x.session, project: x.project,
    tool: x.tool, detail: x.detail, preview: x.preview, cut: x.cut, ts: x.ts,
  }));
}

function rebuild(preview?: boolean) {
  box = inboxFrom(events, perms);
  if (!preview) applyDismissed(box);
}

const STATE: Record<AttentionRow["state"], string> = { waiting: "Waiting", stuck: "Stuck", finished: "" };

function rowHtml(r: AttentionRow) {
  const dismiss = r.state !== "waiting" || !r.permId
    ? `<button class="mini ag-dismiss" data-act="x" data-key="${esc(r.key)}" title="Dismiss" aria-label="Dismiss">${icon("x")}</button>`
    : "";
  const name = r.title || r.project || "Untitled workspace";
  const line = [r.title ? r.project : "", agentLabel(r.agent), STATE[r.state], r.request ? "" : r.context].filter(Boolean).map(esc).join(" · ");
  return `<article class="ag-row${r.request ? " asks" : ""}" tabindex="-1" data-key="${esc(r.key)}" data-state="${r.state}">
    <div class="ag-main">
      <div class="ag-top">
        <i class="ag-dot" aria-hidden="true"></i>
        <b class="ag-proj" title="${esc(name)}">${esc(name)}</b>
        <time class="ag-wait" data-since="${r.since}"${r.state === "finished" ? " data-ago" : ""}></time>
      </div>
      <p class="ag-ctx" title="${line}">${line}</p>
      ${r.request ? aboutHtml(r) : ""}
    </div>
    <div class="ag-acts">
      ${answerHtml(r, "btn", "ag")}
      <button class="btn ag-go" data-act="go" data-win="${r.win}" data-project="${esc(r.project)}" data-agent="${r.agent}" data-host="${esc(r.host)}" data-title="${esc(r.title)}">Go to it</button>
      ${dismiss}
    </div>
  </article>`;
}

/** Everything that isn't simply done: it waits for you, or it has stopped getting anywhere. */
const needsYou = (r: AttentionRow) => r.state !== "finished";

function emptyHtml(hooked: boolean) {
  return `<b>${hooked ? "All clear" : "No agents connected"}</b>
    <p class="muted">${hooked ? "When Claude Code, Codex or Cursor waits, gets stuck or finishes, it shows up here." : "Connect Claude Code, Codex or Cursor, and you'll see here when one needs you."}</p>
    ${hooked ? "" : `<button class="btn" id="agDev">Connect one</button>`}`;
}

async function currentStats(preview?: boolean): Promise<AgentDayStats> {
  const day = dayKey();
  let cost: number | undefined;
  if (preview) cost = previewAgentSeed().cost;
  else {
    const u = await invoke<{ cost_usd?: number; at?: number } | null>("claude_usage").catch(() => null);
    // (what a session cost days ago isn't today's)
    if (u && typeof u.cost_usd === "number" && dayKey(new Date(Number(u.at) || 0)) === day) cost = u.cost_usd;
  }
  const raw = preview ? previewAgentSeed().events : await invoke<AgentEvent[]>("agent_day_events").catch(() => events);
  const log = Array.isArray(raw) ? raw : [];
  return statsForDay(log.length ? log : events, day, cost);
}

async function cardSvg(S: Settings, stats: AgentDayStats) {
  await refreshCustomCharacters();
  return dayCardSvg(stats, {
    name: S.userName, skin: S.skin, look: S.look, character: S.character,
    theme: normalizeDayCardTheme(S.agentCardTheme),
  });
}

function tickWaits(root: ParentNode) {
  const now = Date.now();
  root.querySelectorAll<HTMLElement>(".ag-wait").forEach((el) => {
    const ms = now - Number(el.dataset.since), min = Math.floor(ms / 60_000);
    // a wait counts up; something that's done only needs "how long ago"
    const text = !("ago" in el.dataset) ? fmtWait(ms) : min < 1 ? "just now" : min < 60 ? `${min}m ago` : `${Math.floor(min / 60)}h ago`;
    if (el.textContent !== text) el.textContent = text;
  });
}

/** Read what the agents have been up to. Says whether you use any: without one, My day has no Agents. */
export async function loadAgents(preview?: boolean): Promise<boolean> {
  [hooksOn, events, perms] = await Promise.all([preview ? true : loadHooks(), loadEvents(preview), loadPerms(preview)]);
  rebuild(preview);
  return hooksOn || box.rows().length > 0;
}

/** Keep the rows up to date, and say when they change. */
function follow(preview: boolean | undefined, changed: () => void): () => void {
  const offs: Promise<() => void>[] = [];
  if (!preview) {
    offs.push(onDismissed((key, at) => {
      if (box.isDismissed(key, at)) return;
      box.dismiss(key, at);
      changed();
    }));
    offs.push(listen<AgentEvent>("claude-event", ({ payload }) => { events.push(payload); box.handle(payload); changed(); }));
    offs.push(listen<InboxItem>("inbox", ({ payload }) => {
      if (payload.kind === "perm") {
        perms = perms.filter((p) => p.id !== payload.id).concat([{
          id: payload.id, agent: payload.agent, session: payload.session, project: payload.project,
          tool: payload.tool, detail: payload.detail, preview: payload.preview, cut: payload.cut, ts: payload.ts,
        }]);
        rebuild();
        changed();
      } else if (payload.kind === "cancel") {
        perms = perms.filter((p) => p.id !== payload.id);
        box.dropPerm(payload.id);
        changed();
      }
    }));
  }
  // time passing changes them too: one that stopped getting anywhere becomes stuck
  const look = () => box.rows().map((r) => r.key + r.state).join();
  let was = look();
  const tick = window.setInterval(() => { const now = look(); if (now !== was) { was = now; changed(); } }, 1000);
  return () => { clearInterval(tick); offs.forEach((p) => void p.then((off) => off())); };
}

/** The number on My day's Agents button: how many wait for you. */
export function mountAgentCount(el: HTMLElement, preview?: boolean): () => void {
  const paint = () => {
    const n = box.rows().filter(needsYou).length;
    el.hidden = !n;
    el.innerHTML = `${n}<span class="sr-only"> need you</span>`;
  };
  paint();
  return follow(preview, paint);
}

/** My day → Agents: who needs you on the left, the day's picture on the right. */
export const agentDeskHtml = () => `
    <div class="day-cols">
      <section class="card ag-inbox" id="agInbox">
        <div id="agNeeds"><h3>Needs you</h3><div class="ag-list" id="agWait"></div></div>
        <div id="agOver"><div class="ag-h"><h3>Finished</h3><button type="button" class="link" id="agClear">Clear</button></div><div class="ag-list" id="agDone"></div></div>
        <div class="ag-empty" id="agEmpty" hidden></div>
      </section>
      <div class="day-side">
        <button type="button" class="poster" id="adcOpen" style="--w:640;--h:720" aria-label="Open today's agents as a picture"><span class="poster-pic" id="adcFrame"></span></button>
        <p class="poster-cap">What they did today, as a picture to share</p>
      </div>
    </div>`;

export function mountAgentDesk(view: HTMLElement, o: AgentDeskOpts): () => void {
  const S = o.settings;
  const $ = <T extends HTMLElement>(id: string) => view.querySelector<T>(`#${id}`)!;
  const wait = $("agWait"), done = $("agDone"), empty = $("agEmpty"), frame = $("adcFrame"), poster = $<HTMLButtonElement>("adcOpen");
  // nothing happened today: a picture full of zeros says nothing
  let svg = "", gone = false, noDay = !events.length;

  const paintRows = () => {
    const rows = box.rows(), draw = (l: AttentionRow[]) => l.map((r) => ({ key: r.key, html: rowHtml(r) }));
    syncRows(wait, draw(rows.filter(needsYou)));
    syncRows(done, draw(rows.filter((r) => !needsYou(r))));
    $("agNeeds").hidden = !wait.childElementCount;
    $("agOver").hidden = !done.childElementCount;
    view.querySelector(".day-cols")!.classList.toggle("solo", noDay);
    if (empty.hidden === !rows.length) {
      empty.hidden = !!rows.length;
      empty.innerHTML = emptyHtml(hooksOn);
      empty.querySelector("#agDev")?.addEventListener("click", () => o.openDev());
    }
    tickWaits(view);
    bindRows($("agInbox"), o, paintRows);
  };
  const paintCard = async () => {
    const stats = await currentStats(o.preview), s = await cardSvg(S, stats);
    if (gone) return;
    noDay = stats.empty;
    view.querySelector(".day-cols")!.classList.toggle("solo", noDay);
    if (s !== svg) frame.innerHTML = svg = s;
  };

  $("agClear").onclick = () => {
    for (const r of box.rows().filter((x) => !needsYou(x))) { if (o.preview) box.dismiss(r.key); else dismissEverywhere(box, r.key); }
    paintRows();
  };
  poster.onclick = () => {
    if (!svg) return;
    openPicture({
      title: "Your agents today", svg, png: (x) => dayCardPng(x),
      save: (bytes) => invoke<string>("save_day_png", { name: `deskbud-agents-${dayKey()}`, bytes: Array.from(bytes) }),
      looks: {
        all: [["dark", "Dark"], ["paper", "Paper"]], now: normalizeDayCardTheme(S.agentCardTheme),
        pick: async (id) => { S.agentCardTheme = normalizeDayCardTheme(id); await o.save(); await paintCard(); return svg; },
      },
    });
  };

  paintRows();
  void paintCard().catch(console.error);
  let redraw = 0;
  const stop = follow(o.preview, () => { paintRows(); clearTimeout(redraw); redraw = window.setTimeout(() => void paintCard(), 1500); });
  const tick = window.setInterval(() => tickWaits(view), 1000);
  return () => { gone = true; clearInterval(tick); clearTimeout(redraw); stop(); };
}

function bindRows(body: HTMLElement, o: AgentDeskOpts, repaint: () => void) {
  body.querySelectorAll<HTMLButtonElement>(".ag-go").forEach((b) => {
    b.onclick = async () => {
      const project = b.dataset.project ?? "";
      const went = await invoke<Went | null>("agent_focus", {
        win: Number(b.dataset.win) || 0, project, agent: b.dataset.agent ?? "claude", host: b.dataset.host ?? "",
      }).catch(() => null);
      o.toast(wentTo(went, b.dataset.title || project));
      // you've gone to look: off the list. (One that waits stays till you answer it; a stuck one comes back
      // if it moves on and stops again.)
      const row = b.closest<HTMLElement>(".ag-row");
      if (went && row && row.dataset.state !== "waiting") {
        if (o.preview) box.dismiss(row.dataset.key!);
        else dismissEverywhere(box, row.dataset.key!);
        repaint();
      }
    };
  });
  body.querySelectorAll<HTMLButtonElement>(".ag-allow, .ag-deny").forEach((b) => {
    b.onclick = async () => {
      if (settling(b.closest(".ag-list"))) return;
      const id = b.dataset.id!;
      const answer = b.classList.contains("ag-allow") ? "yes" : "no";
      try {
        await invoke("inbox_answer", { id, answer });
        const hit = perms.find((p) => p.id === id);
        perms = perms.filter((p) => p.id !== id);
        const line: AgentEvent = {
          event: answer === "yes" ? "allow" : "deny", id, ts: Date.now(),
          agent: hit?.agent, session: hit?.session, project: hit?.project,
        };
        events.push(line);
        box.handle(line);
        box.dropPerm(id);
        rebuild(o.preview);
        repaint();
      } catch {
        o.toast("Couldn't send that answer");
      }
    };
  });
  body.querySelectorAll<HTMLButtonElement>(".ag-dismiss").forEach((b) => {
    b.onclick = async () => {
      const key = b.dataset.key!;
      const row = body.querySelector<HTMLElement>(`.ag-row[data-key="${CSS.escape(key)}"]`);
      if (o.preview) box.dismiss(key);
      else dismissEverywhere(box, key);
      const refocus = focusAfter(row);
      if (row) await collapseAway(row);
      refocus();
      repaint(); // (its list may be empty now)
    };
  });
}
