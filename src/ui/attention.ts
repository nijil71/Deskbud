// Live attention pill + quick-inbox popover on the taskbar buddy.
// Same AttentionInbox queue as My day; click-through uses Overlay.hitExtras.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Buddy } from "../buddy/buddy";
import { CX, FACE, HIP_Y, NECK } from "../buddy/rig";
import { collapseAway } from "../panel/micro-ui";
import {
  AttentionInbox, agentLabel, clampBox, fmtWait, inboxFrom, pillSummary,
  type AgentEvent, type AttentionRow, type PermHint,
} from "../services/agents";
import type { Overlay } from "./overlay";

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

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

export interface AttentionHudOpts {
  openDay: () => void;
  preview?: boolean;
  seed?: { events: AgentEvent[]; perms: PermHint[] };
}

export class AttentionHud {
  readonly pill: HTMLButtonElement;
  readonly pop: HTMLDivElement;
  private box = new AttentionInbox();
  private events: AgentEvent[] = [];
  private perms: PermHint[] = [];
  private open = false;
  private tick = 0;

  constructor(private host: HTMLElement, private ui: Overlay, private buddy: Buddy, private opts: AttentionHudOpts) {
    this.pill = document.createElement("button");
    this.pill.type = "button";
    this.pill.className = "attn-pill";
    this.pill.setAttribute("aria-haspopup", "dialog");
    this.pill.addEventListener("pointerdown", (e) => e.stopPropagation());
    this.pill.addEventListener("click", (e) => { e.stopPropagation(); this.toggle(); });
    host.appendChild(this.pill);

    this.pop = document.createElement("div");
    this.pop.className = "attn-pop";
    this.pop.setAttribute("role", "dialog");
    this.pop.setAttribute("aria-label", "Agents that need you");
    this.pop.addEventListener("pointerdown", (e) => e.stopPropagation());
    host.appendChild(this.pop);

    ui.hitExtras.push(this.pill, this.pop);

    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && this.open) { e.preventDefault(); this.close(); }
    });
    document.addEventListener("pointerdown", (e) => {
      if (!this.open) return;
      const t = e.target as Node;
      if (this.pop.contains(t) || this.pill.contains(t)) return;
      this.close();
    }, true);
  }

  async start() {
    try {
      await this.load();
    } catch (e) {
      console.warn("attention inbox:", e);
    }
  }

  private async load() {
    if (this.opts.preview && this.opts.seed) {
      this.events = [...this.opts.seed.events];
      this.perms = [...this.opts.seed.perms];
    } else {
      const ev = await invoke<AgentEvent[]>("agent_events").catch(() => [] as AgentEvent[]);
      this.events = Array.isArray(ev) ? ev : [];
      const raw = await invoke<InboxItem[]>("inbox_pending").catch(() => [] as InboxItem[]);
      const items = Array.isArray(raw) ? raw : [];
      this.perms = items.filter((x) => x.kind === "perm").map((x) => ({
        id: x.id, agent: x.agent, session: x.session, project: x.project,
        tool: x.tool, detail: x.detail, preview: x.preview, cut: x.cut, ts: x.ts,
      }));
      await listen<AgentEvent>("claude-event", ({ payload }) => {
        this.events.push(payload);
        this.box.handle(payload);
        this.paint();
      });
      await listen<InboxItem>("inbox", ({ payload }) => {
        if (payload.kind === "perm") {
          this.perms = this.perms.filter((p) => p.id !== payload.id).concat([{
            id: payload.id, agent: payload.agent, session: payload.session, project: payload.project,
            tool: payload.tool, detail: payload.detail, preview: payload.preview, cut: payload.cut, ts: payload.ts,
          }]);
          this.box.applyPerm(this.perms[this.perms.length - 1]);
        } else if (payload.kind === "cancel") {
          this.perms = this.perms.filter((p) => p.id !== payload.id);
          this.box.dropPerm(payload.id);
        }
        this.paint();
      });
    }
    this.box = inboxFrom(this.events, this.perms);
    this.paint();
    this.tick = window.setInterval(() => this.paintWaits(), 1000);
  }

  stop() {
    clearInterval(this.tick);
  }

  /** His menu (and the moment it fades out) and his stunts have the room beside him to themselves. */
  private get aside() {
    return this.ui.menuOpen || performance.now() - this.ui.menuClosedAt < 160 || document.body.classList.contains("stunt");
  }

  /** Follow him every frame: pill beside the head, popover above, both kept on screen. */
  place() {
    const rows = this.box.rows();
    const sum = pillSummary(rows);
    const hide = !sum || this.buddy.hidden || this.buddy.dragging || this.aside;
    if (this.ui.menuOpen) this.open = false; // the menu takes its place, and it doesn't jump back after
    this.pill.classList.toggle("show", !!sum && !hide && !this.open);
    this.pop.classList.toggle("show", this.open && !!sum && !hide);
    if (!sum) { this.open = false; return; }

    const area = this.open ? this.besideBubble(this.visible()) : this.visible();
    const p = this.buddy.pose;
    const headY = HIP_Y + p.y + NECK + FACE;
    const bx = CX + p.x;

    // pill: right of the hair, clear of the face and of the left-side chips
    const pw = this.pill.offsetWidth || 96, ph = this.pill.offsetHeight || 24;
    let pillLeft = bx + 92 + 8;
    let pillTop = headY - 78;
    if (this.ui.bubbleVisible) pillTop = Math.min(pillTop, headY - 108);
    const pillAt = clampBox(pillLeft, pillTop, pw, ph, area);
    this.pill.style.left = `${Math.round(pillAt.left)}px`;
    this.pill.style.top = `${Math.round(pillAt.top)}px`;

    if (!this.open) return;
    const popW = Math.min(268, Math.max(200, area.x1 - area.x0));
    this.pop.style.width = `${Math.round(popW)}px`;
    const hair = headY - 128;
    const roomAbove = hair - 18 - area.y0;
    let maxH = Math.max(140, Math.min(440, area.y1 - area.y0 - 8));
    let left = bx - popW / 2;
    let top = 0;
    if (roomAbove >= 160) {
      maxH = Math.min(maxH, roomAbove);
      this.pop.style.maxHeight = `${Math.round(maxH)}px`;
      const popH = Math.min(this.pop.offsetHeight || this.pop.scrollHeight || 220, maxH);
      top = hair - 18 - popH;
    } else {
      this.pop.style.maxHeight = `${Math.round(maxH)}px`;
      const popH = Math.min(this.pop.offsetHeight || this.pop.scrollHeight || 220, maxH);
      const right = bx + 100;
      const leftSide = bx - 100 - popW;
      if (right + popW <= area.x1) { left = right; top = Math.max(area.y0, hair - 20); }
      else if (leftSide >= area.x0) { left = leftSide; top = Math.max(area.y0, hair - 20); }
      else top = area.y0;
      const atSide = clampBox(left, top, popW, popH, area);
      this.pop.style.left = `${Math.round(atSide.left)}px`;
      this.pop.style.top = `${Math.round(atSide.top)}px`;
      return;
    }
    const popH = Math.min(this.pop.offsetHeight || this.pop.scrollHeight || 220, maxH);
    const at = clampBox(left, top, popW, popH, area);
    this.pop.style.left = `${Math.round(at.left)}px`;
    this.pop.style.top = `${Math.round(at.top)}px`;
  }

  toggle() {
    if (this.open) this.close();
    else this.show();
  }

  show() {
    if (!pillSummary(this.box.rows())) return;
    this.open = true;
    this.paintPop();
    this.place();
  }

  close() {
    this.open = false;
    this.pop.classList.remove("show");
    this.pill.classList.toggle("show", !!pillSummary(this.box.rows()) && !this.buddy.hidden && !this.aside);
  }

  private paint() {
    const sum = pillSummary(this.box.rows());
    if (!sum) { this.close(); this.pill.classList.remove("show"); return; }
    this.pill.dataset.state = sum.state;
    this.pill.innerHTML = `<i class="attn-dot" aria-hidden="true"></i><span>${esc(sum.label)}</span>`;
    this.pill.setAttribute("aria-label", `${sum.label}. Open the attention inbox`);
    if (this.open) this.paintPop();
    this.place();
  }

  private paintPop() {
    const rows = this.box.rows();
    const now = Date.now();
    this.pop.innerHTML = `
      <div class="attn-list">${rows.map((r) => this.rowHtml(r, now)).join("")}</div>
      <button type="button" class="attn-more">Open My day →</button>`;
    this.pop.querySelector(".attn-more")?.addEventListener("click", (e) => {
      e.stopPropagation();
      this.close();
      this.opts.openDay();
    });
    this.bindRows();
  }

  private rowHtml(r: AttentionRow, now: number) {
    const pill = r.state === "waiting" ? "Waiting" : r.state === "stuck" ? "Stuck" : "Finished";
    const allow = r.state === "waiting" && r.permId && !r.permCut
      ? `<button type="button" class="attn-allow" data-id="${esc(r.permId)}">Allow</button>
         <button type="button" class="attn-deny" data-id="${esc(r.permId)}">Deny</button>`
      : "";
    const dismiss = r.state !== "waiting" || !r.permId
      ? `<button type="button" class="attn-x" data-key="${esc(r.key)}" aria-label="Dismiss">×</button>`
      : "";
    return `<article class="attn-row" data-key="${esc(r.key)}" data-state="${r.state}">
      <div class="attn-top">
        <span class="attn-tag">${esc(agentLabel(r.agent))}</span>
        <b>${esc(r.project || "Untitled workspace")}</b>
        <span class="attn-st ${r.state}">${pill}</span>
        <time class="attn-wait" datetime="${r.since}">${fmtWait(now - r.since)}</time>
      </div>
      <p>${esc(r.context)}</p>
      <div class="attn-acts">
        ${allow}
        <button type="button" class="attn-go" data-win="${r.win}" data-project="${esc(r.project)}" data-agent="${r.agent}">Go to it</button>
        ${dismiss}
      </div>
    </article>`;
  }

  private bindRows() {
    this.pop.querySelectorAll<HTMLButtonElement>(".attn-go").forEach((b) => {
      b.onclick = async (e) => {
        e.stopPropagation();
        await invoke<boolean>("agent_focus", {
          win: Number(b.dataset.win) || 0,
          project: b.dataset.project ?? "",
          agent: b.dataset.agent ?? "claude",
        }).catch(() => false);
      };
    });
    this.pop.querySelectorAll<HTMLButtonElement>(".attn-allow, .attn-deny").forEach((b) => {
      b.onclick = async (e) => {
        e.stopPropagation();
        const id = b.dataset.id!;
        const answer = b.classList.contains("attn-allow") ? "yes" : "no";
        try {
          await invoke("inbox_answer", { id, answer });
          const hit = this.perms.find((p) => p.id === id);
          this.perms = this.perms.filter((p) => p.id !== id);
          const line = {
            event: answer === "yes" ? "allow" : "deny", id, ts: Date.now(),
            agent: hit?.agent, session: hit?.session, project: hit?.project,
          };
          this.events.push(line);
          this.box.handle(line);
          this.box.dropPerm(id);
          this.paint();
        } catch { /* hook already gone */ }
      };
    });
    this.pop.querySelectorAll<HTMLButtonElement>(".attn-x").forEach((b) => {
      b.onclick = async (e) => {
        e.stopPropagation();
        const key = b.dataset.key!;
        const row = this.pop.querySelector<HTMLElement>(`.attn-row[data-key="${CSS.escape(key)}"]`);
        this.box.dismiss(key);
        if (row) await collapseAway(row);
        this.paint();
      };
    });
  }

  private paintWaits() {
    const now = Date.now();
    this.host.querySelectorAll<HTMLElement>(".attn-wait").forEach((el) => {
      const since = Number(el.getAttribute("datetime"));
      if (since) el.textContent = fmtWait(now - since);
    });
    const sig = this.box.rows(now).map((r) => r.state + r.key).join();
    if (sig !== this.pop.dataset.sig) {
      this.pop.dataset.sig = sig;
      this.paint();
    } else this.place();
  }

  /** A bubble above his head may have buttons: the inbox gets the wider side of it, if it fits there. */
  private besideBubble(a: { x0: number; y0: number; x1: number; y1: number }) {
    if (!this.ui.bubbleVisible) return a;
    const h = this.host.getBoundingClientRect(), k = h.width / 280 || 1, b = this.ui.bubble.getBoundingClientRect();
    const l = (b.left - h.left) / k - 8, r = (b.right - h.left) / k + 8;
    const right = a.x1 - r, left = l - a.x0;
    if (Math.max(right, left) < 200) return a;
    return right >= Math.min(left, 340) ? { ...a, x0: r } : { ...a, x1: l };
  }

  private visible() {
    // CSS window → rig px, so the popover can sit above him in a monitor-sized window
    // and still stay inside a hugging buddy window.
    const hr = this.host.getBoundingClientRect();
    const k = hr.width / 280 || 1;
    const x0 = (0 - hr.left) / k + 4;
    const y0 = (0 - hr.top) / k + 4;
    const x1 = (window.innerWidth - hr.left) / k - 4;
    const y1 = (window.innerHeight - hr.top) / k - 4;
    if (x1 - x0 > 80 && y1 - y0 > 80) return { x0, y0, x1, y1 };
    return { x0: 4, y0: 4, x1: 276, y1: 396 };
  }
}
