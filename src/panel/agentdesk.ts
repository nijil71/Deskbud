// My day: cross-agent attention inbox + shareable agent day card.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { icon } from "../shared/icons";
import { collapseAway, copySwap, flashCopied, mountPill } from "./micro-ui";
import { applyTuck, bindTuck, tuckHtml } from "./motion-ui";
import {
  AttentionInbox, agentLabel, fmtWait, inboxFrom, type AgentEvent, type AttentionRow, type PermHint,
} from "../services/agents";
import { applyDismissed, dismissEverywhere, onDismissed } from "../services/dismissed";
import { aboutHtml, answerHtml, esc, focusAfter, settling, syncRows } from "../shared/attnrows";
import { dayKey, statsForDay, type AgentDayStats } from "../services/agentday";
import { dayCardPng, dayCardSvg, normalizeDayCardTheme, type DayCardTheme } from "../comic/daycard";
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
      { event: "prompt", agent: "claude", project: "Deskbud", session: "cl-wait", ts: now - 18 * min, win: 11 },
      { event: "pre", agent: "claude", project: "Deskbud", session: "cl-wait", ts: now - 16 * min, act: "edit" },
      { event: "notify", agent: "claude", project: "Deskbud", session: "cl-wait", ts: now - 4 * min - 8000, message: "Allow edit to panel.ts?", win: 11 },
      { event: "prompt", agent: "codex", project: "atlas-api", session: "cx-stuck", ts: now - 22 * min, win: 12 },
      { event: "pre", agent: "codex", project: "atlas-api", session: "cx-stuck", ts: now - 19 * min, act: "test" },
      { event: "prompt", agent: "cursor", project: "notes-app", session: "cu-fin", ts: now - 9 * min, win: 13 },
      { event: "stop", agent: "cursor", project: "notes-app", session: "cu-fin", ts: now - 3 * min - 12000, message: "Shipped the notes filter", win: 13 },
      { event: "prompt", agent: "claude", project: "Deskbud", session: "cl-done", ts: now - 40 * min },
      { event: "stop", agent: "claude", project: "Deskbud", session: "cl-done", ts: now - 26 * min },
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

function rowHtml(r: AttentionRow) {
  const pill = r.state === "waiting" ? "Waiting" : r.state === "stuck" ? "Stuck" : "Finished";
  const dismiss = r.state !== "waiting" || !r.permId
    ? `<button class="mini ag-dismiss" data-act="x" data-key="${esc(r.key)}" title="Dismiss" aria-label="Dismiss">${icon("x")}</button>`
    : "";
  return `<article class="ag-row${r.request ? " asks" : ""}" tabindex="-1" data-key="${esc(r.key)}" data-state="${r.state}">
    <div class="ag-main">
      <div class="ag-top">
        <span class="ag-tag">${esc(agentLabel(r.agent))}</span>
        <b class="ag-proj">${esc(r.project || "Untitled workspace")}</b>
        <span class="ag-pill ${r.state}">${pill}</span>
        <time class="ag-wait" datetime="${r.since}"></time>
      </div>
      ${aboutHtml(r, "ag-ctx")}
    </div>
    <div class="ag-acts">
      ${answerHtml(r, "btn", "ag")}
      <button class="btn ag-go" data-act="go" data-win="${r.win}" data-project="${esc(r.project)}" data-agent="${r.agent}">Go to it</button>
      ${dismiss}
    </div>
  </article>`;
}

/** An agent that waits for you always shows: only the rest can be tucked away. */
const needsYou = (r: AttentionRow) => r.state === "waiting" || !!r.asked;

function emptyHtml(hooked: boolean) {
  const setup = hooked ? "" : `<button class="btn" id="agDev">Open Settings → Developers</button>`;
  return `<div class="ag-empty">
      <b>No agents need you</b>
      <p class="muted">${hooked ? "When Claude Code, Codex or Cursor waits, stalls or finishes, it shows up here." : "Connect an agent and Deskbud will queue anything that needs your attention."}</p>
      ${setup}
    </div>`;
}

function cardChrome(theme: DayCardTheme) {
  return `<div class="adc-tools">
    <div class="fd-theme" role="radiogroup" aria-label="Day card theme">
      <button type="button" class="fd-surf ${theme === "dark" ? "on" : ""}" data-card="dark" role="radio" aria-checked="${theme === "dark"}">Dark</button>
      <button type="button" class="fd-surf ${theme === "paper" ? "on" : ""}" data-card="paper" role="radio" aria-checked="${theme === "paper"}">Paper</button>
    </div>
    <div class="row-btns adc-btns">
      <button class="btn primary" id="adcCopy">${copySwap()} Copy image</button>
      <button class="btn" id="adcSave">${icon("download")} Save PNG</button>
    </div>
  </div>
  <p class="adc-msg muted" id="adcMsg" hidden></p>`;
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

async function paintCard(host: HTMLElement, S: Settings, preview?: boolean) {
  await refreshCustomCharacters();
  const stats = await currentStats(preview);
  const svg = dayCardSvg(stats, {
    name: S.userName, skin: S.skin, look: S.look, character: S.character,
    theme: normalizeDayCardTheme(S.agentCardTheme),
  });
  host.innerHTML = svg;
  host.dataset.svg = svg;
  host.dataset.theme = normalizeDayCardTheme(S.agentCardTheme);
}

function tickWaits(root: ParentNode) {
  const now = Date.now();
  root.querySelectorAll<HTMLElement>(".ag-wait").forEach((el) => {
    const since = Number(el.getAttribute("datetime"));
    if (since) el.textContent = fmtWait(now - since);
  });
}

/** Markup for the two My day sections (inbox first, then the day card). */
export function agentDeskHtml(S: Settings) {
  const theme = normalizeDayCardTheme(S.agentCardTheme);
  return `
    <section class="card ag-inbox" id="agInbox">
      <h3>${icon("terminal")} Needs attention
        <span class="ag-tuck"><span aria-hidden="true">Tuck away</span><label class="switch" title="Tuck stuck and finished agents away. The ones waiting for you stay."><input type="checkbox" id="agTuck" role="switch" aria-label="Tuck stuck and finished agents away"><i></i></label></span>
      </h3>
      <div id="agBody"><p class="muted">Looking…</p></div>
    </section>
    <section class="card ag-card" id="agCard">
      <h3>${icon("calendar")} Agent day card</h3>
      ${cardChrome(theme)}
      <div class="adc-frame" id="adcFrame"><div class="muted">Drawing…</div></div>
    </section>`;
}

export async function mountAgentDesk(view: HTMLElement, o: AgentDeskOpts): Promise<() => void> {
  const S = o.settings;
  S.agentCardTheme = normalizeDayCardTheme(S.agentCardTheme);
  hooksOn = o.preview ? true : await loadHooks();
  events = await loadEvents(o.preview);
  perms = await loadPerms(o.preview);
  rebuild(o.preview);

  const body = view.querySelector("#agBody") as HTMLElement | null;
  const frame = view.querySelector("#adcFrame") as HTMLElement | null;
  if (!body || !frame) return () => {};

  const inboxCard = view.querySelector("#agInbox") as HTMLElement | null;
  const paintInbox = () => {
    const rows = box.rows();
    if (!rows.length) {
      if (body.querySelector(".ag-empty")) return;
      body.innerHTML = emptyHtml(hooksOn);
      body.querySelector("#agDev")?.addEventListener("click", () => o.openDev());
      return;
    }
    if (!body.querySelector(".ag-fold")) body.innerHTML = `<div class="ag-list"></div>${tuckHtml(`<div class="ag-list"></div>`)}`;
    const [waiting, rest] = body.querySelectorAll<HTMLElement>(".ag-list");
    const draw = (l: AttentionRow[]) => l.map((r) => ({ key: r.key, html: rowHtml(r) }));
    syncRows(waiting, draw(rows.filter(needsYou)));
    const others = rows.filter((r) => !needsYou(r));
    syncRows(rest, draw(others));
    body.querySelector<HTMLElement>(".ag-fold")!.hidden = !others.length;
    tickWaits(body);
    bindRows(body, o, paintInbox);
    if (inboxCard) applyTuck(inboxCard);
  };
  if (inboxCard) bindTuck(inboxCard);

  paintInbox();
  await paintCard(frame, S, o.preview);

  const onEvent = (e: AgentEvent) => {
    events.push(e);
    box.handle(e);
    paintInbox();
  };
  const unsubs: Array<() => void> = [];
  if (!o.preview) {
    unsubs.push(await onDismissed((key, at) => {
      if (box.isDismissed(key, at)) return;
      box.dismiss(key, at);
      paintInbox();
    }));
    unsubs.push(await listen<AgentEvent>("claude-event", ({ payload }) => onEvent(payload)));
    unsubs.push(await listen<InboxItem>("inbox", ({ payload }) => {
      if (payload.kind === "perm") {
        perms = perms.filter((p) => p.id !== payload.id).concat([{
          id: payload.id, agent: payload.agent, session: payload.session, project: payload.project,
          tool: payload.tool, detail: payload.detail, preview: payload.preview, cut: payload.cut, ts: payload.ts,
        }]);
        rebuild();
        paintInbox();
      } else if (payload.kind === "cancel") {
        perms = perms.filter((p) => p.id !== payload.id);
        box.dropPerm(payload.id);
        paintInbox();
      }
    }));
  }

  const tick = window.setInterval(() => {
    tickWaits(view);
    const before = body.querySelectorAll(".ag-row").length;
    const rows = box.rows();
    if (rows.length !== before || rows.some((r) => body.querySelector(`.ag-row[data-key="${CSS.escape(r.key)}"]`)?.getAttribute("data-state") !== r.state)) {
      paintInbox();
    }
  }, 1000);

  const themeTrack = view.querySelector<HTMLElement>(".ag-card .fd-theme");
  const themePill = themeTrack ? mountPill(themeTrack, "button", "fd-pill") : null;

  view.querySelectorAll<HTMLButtonElement>("[data-card]").forEach((b) => {
    b.onclick = async () => {
      const theme = normalizeDayCardTheme(b.dataset.card);
      if (S.agentCardTheme === theme) return;
      S.agentCardTheme = theme;
      await o.save();
      view.querySelectorAll<HTMLButtonElement>("[data-card]").forEach((x) => {
        const on = x.dataset.card === theme;
        x.classList.toggle("on", on);
        x.setAttribute("aria-checked", String(on));
      });
      themePill?.place();
      await paintCard(frame, S, o.preview);
    };
  });

  const msg = view.querySelector("#adcMsg") as HTMLElement | null;
  const showMsg = (text: string) => {
    if (!msg) return;
    msg.hidden = false;
    msg.textContent = text;
  };

  const copyBtn = view.querySelector("#adcCopy") as HTMLButtonElement | null;
  if (copyBtn) copyBtn.onclick = async () => {
    try {
      const svg = frame.dataset.svg || frame.innerHTML;
      const bytes = await dayCardPng(svg);
      const ok = await invoke<boolean>("clip_set_png", { bytes: Array.from(bytes) }).catch(() => false);
      if (!ok) throw new Error("clipboard");
      flashCopied(copyBtn);
      showMsg("Copied a 2× PNG. Paste it anywhere.");
    } catch {
      showMsg("Couldn't copy the image.");
    }
  };

  const saveBtn = view.querySelector("#adcSave") as HTMLButtonElement | null;
  if (saveBtn) saveBtn.onclick = async () => {
    try {
      const svg = frame.dataset.svg || frame.innerHTML;
      const bytes = await dayCardPng(svg);
      const path = await invoke<string>("save_day_png", { name: `deskbud-agents-${dayKey()}`, bytes: Array.from(bytes) });
      showMsg(path ? `Saved ${path}` : "Save cancelled.");
    } catch {
      showMsg("Couldn't save the PNG.");
    }
  };

  return () => {
    clearInterval(tick);
    themePill?.destroy();
    unsubs.forEach((u) => u());
  };
}

function bindRows(body: HTMLElement, o: AgentDeskOpts, repaint: () => void) {
  body.querySelectorAll<HTMLButtonElement>(".ag-go").forEach((b) => {
    b.onclick = async () => {
      const ok = await invoke<boolean>("agent_focus", {
        win: Number(b.dataset.win) || 0,
        project: b.dataset.project ?? "",
        agent: b.dataset.agent ?? "claude",
      }).catch(() => false);
      o.toast(ok ? "Brought that window forward" : "That window seems to be gone");
    };
  });
  body.querySelectorAll<HTMLButtonElement>(".ag-allow, .ag-deny").forEach((b) => {
    b.onclick = async () => {
      if (settling(body.querySelector(".ag-list"))) return;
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
      repaint(); // (the list, or the part that folds away, may be empty now)
    };
  });
}
