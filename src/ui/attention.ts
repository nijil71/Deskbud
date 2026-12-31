// Live attention pill + quick-inbox popover on the taskbar buddy.
// Same AttentionInbox queue as My day → Agents; click-through uses Overlay.hitExtras.
import { icon } from "../shared/icons.ts";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Buddy } from "../buddy/buddy";
import { CX, FACE, HIP_Y, NECK } from "../buddy/rig";
import { collapseAway } from "../panel/micro-ui";
import {
  wentTo, type Went,
  AttentionInbox, FINISHED_SHOW_MS, FinishedGlance, agentLabel, clampBox, fmtWait, inboxFrom, pillSummary,
  type AgentEvent, type AttentionRow, type PermHint,
} from "../services/agents";
import { applyDismissed, dismissEverywhere, onDismissed } from "../services/dismissed";
import { aboutHtml, answerHtml, esc, focusAfter, settling, syncRows } from "../shared/attnrows";
import type { Overlay } from "./overlay";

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
  openAgents: () => void;
  /** you're at the PC */
  here?: () => boolean;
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
  private list: HTMLElement;
  /** opened with the hotkey: the popover has the keyboard, and gives it back when it closes */
  private keys = false;
  /** where he stood when it opened: it holds still there, not on his bobbing head */
  private spot = { x: 0, y: 0 };
  /** your pointer is on it: nothing in it moves until you leave */
  private over = false;
  /** …or on the button that opens it */
  private overPill = false;
  private stayTimer = 0;
  /** what finished shows for a minute, not until it's old */
  private glance = new FinishedGlance();
  private ticked = Date.now();

  constructor(private host: HTMLElement, private ui: Overlay, private buddy: Buddy, private opts: AttentionHudOpts) {
    this.pill = document.createElement("button");
    this.pill.type = "button";
    this.pill.className = "attn-pill";
    this.pill.setAttribute("aria-haspopup", "dialog");
    this.pill.addEventListener("pointerdown", (e) => e.stopPropagation());
    this.pill.addEventListener("click", (e) => { e.stopPropagation(); this.toggle(); });
    this.pill.addEventListener("pointerenter", () => { if (this.open) return; this.overPill = true; this.stand(); this.stay(); });
    this.pill.addEventListener("pointerleave", () => { this.overPill = false; if (!this.open) this.shut(); });
    host.appendChild(this.pill);

    this.pop = document.createElement("div");
    this.pop.className = "attn-pop";
    this.pop.setAttribute("role", "dialog");
    this.pop.setAttribute("aria-label", "Agents that need you");
    this.pop.addEventListener("pointerdown", (e) => { e.stopPropagation(); this.holdKeys(); });
    this.pop.innerHTML = `<div class="attn-head"><b>Your agents</b><button type="button" class="attn-close" aria-label="Close">${icon("x")}</button></div><div class="attn-list"></div><button type="button" class="attn-more">See all agents →</button>`;
    this.list = this.pop.querySelector<HTMLElement>(".attn-list")!;
    this.pop.querySelector<HTMLElement>(".attn-close")!.addEventListener("click", (e) => { e.stopPropagation(); this.close(); });
    this.pop.querySelector<HTMLElement>(".attn-more")!.onclick = (e) => {
      e.stopPropagation();
      this.keys = false; // (the panel takes the keyboard itself)
      this.close();
      this.opts.openAgents();
    };
    this.pop.addEventListener("pointerenter", () => { this.over = this.open; if (this.open) this.stay(); });
    this.pop.addEventListener("pointerleave", () => { this.over = false; if (this.open) this.stay(); });
    host.appendChild(this.pop);
    window.addEventListener("blur", () => { this.keys = false; });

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
      await onDismissed((key, at) => {
        if (this.box.isDismissed(key, at)) return;
        this.box.dismiss(key, at);
        this.paint();
      });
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
    if (!this.opts.preview) applyDismissed(this.box);
    this.glance.looked(this.box.rows().filter((r) => Date.now() - r.since > FINISHED_SHOW_MS)); // (from before he started)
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

  /** He stands still while it's open, so the buttons don't walk off. (Left alone for a minute he may go
   *  again, and it goes with him: open for hours, it shouldn't keep him rooted to the spot.) */
  private stay() {
    clearTimeout(this.stayTimer);
    this.buddy.stayPut(true, "agents");
    if (!this.over) this.stayTimer = window.setTimeout(() => this.buddy.stayPut(false, "agents"), 60_000);
  }

  /** where he is now (not mid-hop) */
  private stand() { this.spot = { x: this.buddy.pose.x, y: Math.max(0, this.buddy.pose.y) }; }

  private shut() {
    this.open = this.over = this.overPill = false;
    clearTimeout(this.stayTimer);
    this.buddy.stayPut(false, "agents");
  }

  /** Follow him every frame: pill beside the head, popover above, both kept on screen. */
  place() {
    const rows = this.box.rows();
    const sum = this.open ? pillSummary(rows) : this.pillNow(rows);
    if (this.ui.menuOpen && this.open) { this.shut(); this.keys = false; } // the menu takes its place (and the keyboard), and it doesn't jump back after
    // his slip is about the only one there is: the pill would say the same thing beside it
    const said = !!sum && rows.filter((r) => r.state === sum.state).length === 1 && !this.open && /^!(inbox|claude):/.test(this.ui.bubbleVisible ? this.ui.currentKey : "");
    const hide = !sum || said || this.buddy.hidden || this.buddy.dragging || (this.aside && !this.keys);
    this.pill.classList.toggle("show", !!sum && !hide && !this.open);
    this.pop.classList.toggle("show", this.open && !!sum && !hide);
    if (!sum) { if (this.open) this.shut(); return; }
    if (this.buddy.dragging) this.spot = { x: 0, y: 0 };
    if (hide) this.over = this.overPill = false;
    if (this.open && this.over) return;

    const area = this.open ? this.besideBubble(this.visible()) : this.visible();
    const p = this.open || this.overPill ? this.spot : this.buddy.pose;
    const headY = HIP_Y + p.y + NECK + FACE;
    const bx = CX + p.x;

    // pill: right of the hair, clear of the face and of the left-side chips
    // (full size whatever his size, like the menu: his layout px times z)
    const pz = this.ui.fitZoom(this.pill.offsetWidth || 96);
    this.pill.style.setProperty("--mz", String(pz));
    const pw = (this.pill.offsetWidth || 96) * pz, ph = (this.pill.offsetHeight || 24) * pz;
    // no room there at the right edge of the screen: the other side of his head, past the quick buttons
    let pillLeft = bx + 92 + 8;
    if (pillLeft + pw > area.x1 && bx - 100 - this.ui.chipsWide() - pw >= area.x0) pillLeft = bx - 100 - this.ui.chipsWide() - pw;
    let pillTop = headY - 78;
    // beside his head is where his bubble goes: the pill sits on top of it, or under it with no room above
    const box = this.ui.bubbleBox();
    if (box && pillLeft < box.x1 + 6 && pillLeft + pw > box.x0 - 6 && pillTop < box.y1 + 6 && pillTop + ph > box.y0 - 20)
      pillTop = box.y0 - 20 - ph >= area.y0 ? box.y0 - 20 - ph : box.y1 + 8;
    const pillAt = clampBox(pillLeft, pillTop, pw, ph, area);
    this.pill.style.left = `${Math.round(pillAt.left)}px`;
    this.pill.style.top = `${Math.round(pillAt.top)}px`;

    if (!this.open) return;
    const z = this.ui.fitZoom(268);
    this.pop.style.setProperty("--mz", String(z));
    const popW = Math.min(328 * z, Math.max(200, area.x1 - area.x0));
    this.pop.style.width = `${Math.round(popW / z)}px`;
    const height = (max: number) => {
      this.pop.style.maxHeight = `${Math.round(max / z)}px`;
      return Math.min((this.pop.offsetHeight || this.pop.scrollHeight || 220) * z, max);
    };
    const hair = headY - 128;
    const roomAbove = hair - 18 - area.y0;
    let maxH = Math.max(140, Math.min(440 * z, area.y1 - area.y0 - 8));
    let left = bx - popW / 2;
    let top = 0;
    if (roomAbove >= 160) {
      maxH = Math.min(maxH, roomAbove);
      top = hair - 18 - height(maxH);
    } else {
      const popH = height(maxH);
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
    const at = clampBox(left, top, popW, height(maxH), area);
    this.pop.style.left = `${Math.round(at.left)}px`;
    this.pop.style.top = `${Math.round(at.top)}px`;
  }

  private pillNow(rows = this.box.rows()) { return pillSummary(this.glance.pill(rows)); }

  toggle() {
    if (this.open) this.close();
    else { this.show(); this.holdKeys(); }
  }

  /** A click on it brings his window to the front, and with it the keyboard: note whose it was, so closing
   *  gives it back and what you type next isn't lost. */
  private holdKeys() {
    if (!this.open || this.keys) return;
    void this.ui.takeKeys().then((ok) => {
      if (!ok || this.ui.menuOpen) return; // (his menu gives it back itself)
      if (this.open) this.keys = true;
      else this.ui.giveKeys();
    });
  }

  show() {
    if (!pillSummary(this.box.rows())) return;
    this.open = true;
    if (!this.overPill) this.stand();
    this.overPill = false;
    this.stay();
    this.paintPop();
    this.place();
  }

  /** From the hotkey: open it with the keyboard on the first row. False: nobody needs you. */
  showForKeys(): boolean {
    if (!pillSummary(this.box.rows()) || this.buddy.hidden) return false;
    this.show();
    void this.ui.takeKeys().then((ok) => {
      if (!ok) return;
      if (!this.open) { this.ui.giveKeys(); return; }
      this.keys = true;
      this.place(); // a stunt doesn't hide it while you're in it: hidden, it couldn't take the keyboard
      (this.list.firstElementChild as HTMLElement | null)?.focus({ preventScroll: true });
    });
    return true;
  }

  close() {
    if (this.open) this.glance.looked(this.box.rows());
    this.shut();
    if (this.keys) { this.keys = false; this.ui.giveKeys(); }
    this.pop.classList.remove("show");
    this.pill.classList.toggle("show", !!this.pillNow() && !this.buddy.hidden && !this.aside);
  }

  private paint() {
    if (!this.box.rows().length) { this.close(); this.pill.classList.remove("show"); return; }
    if (this.open) this.paintPop();
    const sum = this.pillNow();
    if (!sum) { this.pill.classList.remove("show"); this.place(); return; }
    this.pill.dataset.state = sum.state;
    this.pill.innerHTML = `<i class="attn-dot" aria-hidden="true"></i><span>${esc(sum.label)}</span>`;
    this.pill.setAttribute("aria-label", `${sum.label}. Open the attention inbox`);
    this.place();
  }

  private paintPop() {
    syncRows(this.list, this.box.rows().map((r) => ({ key: r.key, html: this.rowHtml(r) })));
    this.tickWaits();
    this.bindRows();
  }

  private rowHtml(r: AttentionRow) {
    // (one that's finished says so in its own line)
    const pill = r.state === "waiting" ? "Waiting" : r.state === "stuck" ? "Stuck" : "";
    const dismiss = r.state !== "waiting" || !r.permId
      ? `<button type="button" class="attn-x" data-act="x" data-key="${esc(r.key)}" >Dismiss</button>`
      : "";
    return `<article class="attn-row" tabindex="-1" data-key="${esc(r.key)}" data-state="${r.state}">
      <div class="attn-top">
        <b>${esc(r.project || "Untitled workspace")}</b>
        <span class="attn-tag">${esc(agentLabel(r.agent))}</span>
        ${pill ? `<span class="attn-st ${r.state}">${pill}</span>` : ""}
        <time class="attn-wait" datetime="${r.since}"></time>
      </div>
      ${r.title ? `<p class="attn-title" title="${esc(r.title)}">${esc(r.title)}</p>` : ""}
      ${aboutHtml(r)}
      <div class="attn-acts">
        ${answerHtml(r, "", "attn")}
        <button type="button" class="attn-go" data-act="go" data-win="${r.win}" data-project="${esc(r.project)}" data-agent="${r.agent}" data-host="${esc(r.host)}" data-title="${esc(r.title)}">Go to it</button>
        ${dismiss}
      </div>
    </article>`;
  }

  private bindRows() {
    this.pop.querySelectorAll<HTMLButtonElement>(".attn-go").forEach((b) => {
      b.onclick = async (e) => {
        e.stopPropagation();
        const project = b.dataset.project ?? "";
        const went = await invoke<Went | null>("agent_focus", {
          win: Number(b.dataset.win) || 0, project, agent: b.dataset.agent ?? "claude", host: b.dataset.host ?? "",
        }).catch(() => null);
        // you've gone to look: off the list. (One that waits stays till you answer it; a stuck one comes back
        // if it moves on and stops again.)
        const row = b.closest<HTMLElement>(".attn-row");
        if (went && row && row.dataset.state !== "waiting") {
          if (this.opts.preview) this.box.dismiss(row.dataset.key!);
          else dismissEverywhere(this.box, row.dataset.key!);
        }
        // the list goes and he says where you are: with that window in front already, nothing else would show it worked
        this.close();
        this.paint();
        this.ui.say(wentTo(went, b.dataset.title || project), { ms: 4000 });
      };
    });
    this.pop.querySelectorAll<HTMLButtonElement>(".attn-allow, .attn-deny").forEach((b) => {
      b.onclick = async (e) => {
        e.stopPropagation();
        if (settling(this.list)) return;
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
        if (this.opts.preview) this.box.dismiss(key);
        else dismissEverywhere(this.box, key);
        const refocus = focusAfter(row);
        if (row) await collapseAway(row);
        this.paint();
        refocus();
      };
    });
  }

  private tickWaits(now = Date.now()) {
    this.host.querySelectorAll<HTMLElement>(".attn-wait").forEach((el) => {
      const since = Number(el.getAttribute("datetime"));
      if (since) el.textContent = fmtWait(now - since);
    });
  }

  private paintWaits() {
    const now = Date.now();
    this.tickWaits(now);
    // (not while the mouse is on the pill, and a sleep of the PC isn't you looking at it)
    this.glance.tick(this.box.rows(now), Math.min(now - this.ticked, 3000), !this.overPill && (this.opts.here?.() ?? true));
    this.ticked = now;
    const sig = this.box.rows(now).map((r) => r.state + r.key).join() + "|" + (this.pillNow()?.label ?? "");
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
    const e = window.innerWidth > hr.width * 1.5 ? 10 : 4; // clear of the screen's edge
    const x0 = (0 - hr.left) / k + e;
    const y0 = (0 - hr.top) / k + 4;
    const x1 = (window.innerWidth - hr.left) / k - e;
    const y1 = (window.innerHeight - hr.top) / k - 4;
    if (x1 - x0 > 80 && y1 - y0 > 80) return { x0, y0, x1, y1 };
    return { x0: 4, y0: 4, x1: 276, y1: 396 };
  }
}
