// The shelf: files the buddy holds for you until you need them, for moving files between two places
// that aren't on screen together (Explorer → a browser upload box, three folders → one email).
//   · Drop something on him and press "Hold it" (or Shift-drop) to put it on the shelf.
//   · Your newest screenshot and newest download show up by themselves for 15 minutes ("just now").
//   · While there's anything on it, a little box sits at his feet: drag the box onto any app to drop
//     everything, or click it to pick one item from his bubble.
// Paths only: nothing is copied or moved until you drop it somewhere, and then it's a copy, so the
// originals stay put. Held items are kept in deskbud.json across restarts; files you've since moved
// or deleted drop off by themselves.
import { PRIO } from "./prio.ts";
import { invoke } from "@tauri-apps/api/core";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "./overlay";
import { store } from "../shared/settings.ts";
import { icon } from "../shared/icons.ts";

export interface ShelfItem { path: string; dir: boolean; at: number }
/** From the host: your newest screenshot / download (src-tauri/src/shelf.rs). */
export interface Recent { path: string; at: number; kind: "screenshot" | "download" }
/** One row on the shelf: something you asked him to hold, or a fresh screenshot / download. */
export interface Entry { path: string; dir: boolean; at: number; kind: "held" | Recent["kind"] }

const MAX = 30;
/** how long a new screenshot / download stays on the shelf by itself */
export const FRESH_MS = 15 * 60_000;
const POLL_MS = 6_000;

const ic = (n: string) => icon(n, `i ie ie-${n}`);
const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const short = (s: string, n: number) => (s.length > n ? s.slice(0, n - 1) + "…" : s);
export const baseName = (p: string) => p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || p;
const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** Add paths to the front of a shelf list: no duplicates (case-insensitive, like Windows), newest first, at most MAX. */
export function shelve(list: ShelfItem[], add: { path: string; dir: boolean }[], now: number): ShelfItem[] {
  const key = (p: string) => p.toLowerCase();
  const fresh = add.filter((a, i) => a.path && add.findIndex((b) => key(b.path) === key(a.path)) === i);
  const keys = new Set(fresh.map((a) => key(a.path)));
  return [...fresh.map((a) => ({ ...a, at: now })), ...list.filter((it) => !keys.has(key(it.path)))].slice(0, MAX);
}

/** What was taken off the shelf (dropped, × or Clear), and when: lower-case path → ms. EVERYTHING = Clear. */
export type Cleared = Record<string, number>;
/** "*" can't be in a Windows path */
const EVERYTHING = "*";
/** a file can still be being written when you take it off, which moves its time on a little */
const SETTLE_MS = 5_000;

/** Note what was taken off. By path, not by what the last look at the folders found: something you held
 *  (or your phone sent) is often the newest download, too, and would come straight back as one. */
export function takeOff(cleared: Cleared, paths: string[], now: number, everything = false): Cleared {
  // older notes don't matter: those files aren't fresh any more
  const next: Cleared = Object.fromEntries(Object.entries(cleared).filter(([, at]) => now - at <= FRESH_MS + SETTLE_MS));
  for (const p of paths) next[p.toLowerCase()] = now;
  if (everything) next[EVERYTHING] = now;
  return next;
}

/** Taken off already? A newer file with the same name counts as new. */
const isOff = (r: Recent, cleared: Cleared) =>
  r.at <= (cleared[r.path.toLowerCase()] ?? -Infinity) + SETTLE_MS || r.at <= (cleared[EVERYTHING] ?? -Infinity);

/** Everything on the shelf: fresh screenshots / downloads first (newest first), then what you're holding. */
export function entries(held: ShelfItem[], recent: Recent[], cleared: Cleared, now: number): Entry[] {
  const fresh = recent
    .filter((r) => now - r.at <= FRESH_MS && now - r.at > -60_000 && !isOff(r, cleared) && !held.some((h) => same(h.path, r.path)))
    .filter((r, i, all) => all.findIndex((o) => same(o.path, r.path)) === i) // a screenshot saved into Downloads counts once
    .sort((a, b) => b.at - a.at)
    .map((r): Entry => ({ path: r.path, dir: false, at: r.at, kind: r.kind }));
  return [...fresh, ...held.map((h): Entry => ({ ...h, kind: "held" }))];
}

const ago = (ms: number) => { const m = Math.round(ms / 60_000); return m < 1 ? "just now" : `${m} min ago`; };

export class Shelf {
  items: ShelfItem[] = [];
  private recent: Recent[] = [];
  private cleared: Cleared = {};
  onChange?: () => void;
  private b: Buddy;
  private ui: Overlay;
  /** the box at his feet */
  private tag: HTMLDivElement;
  private shownCount = 0;

  constructor(b: Buddy, ui: Overlay) {
    this.b = b; this.ui = ui;
    this.tag = document.createElement("div");
    this.tag.className = "shelf-tag";
    this.tag.title = "Drag me onto any app to drop everything · click to pick one";
    ui.bubble.parentElement!.appendChild(this.tag);
    ui.hitExtras.push(this.tag);
    this.wireDrag(this.tag, () => this.list().map((e) => e.path), () => void this.show());
  }

  /** What's on the shelf right now. */
  list(now = Date.now()) { return entries(this.items, this.recent, this.cleared, now); }
  get count() { return this.list().length; }

  async load() {
    this.items = ((await (await store()).get<ShelfItem[]>("shelf")) ?? []).filter((it) => it && typeof it.path === "string");
    this.cleared = (await (await store()).get<Cleared>("shelfCleared")) ?? {};
    await this.prune();
    await this.refresh();
    setInterval(() => void this.refresh(), POLL_MS);
  }

  /** Look for a new screenshot / download (cheap: the newest file in two folders). */
  private async refresh() {
    const first = this.seenRecent === null;
    this.recent = await invoke<Recent[]>("recent_files").catch(() => this.recent);
    const seen = this.seenRecent ?? new Set<string>();
    for (const r of this.recent) {
      if (seen.has(r.path)) continue;
      seen.add(r.path);
      // a new one since he started: he catches it as it lands (desk integration in main.ts)
      if (!first && Date.now() - r.at < 2 * POLL_MS) this.onFresh?.(r);
    }
    this.seenRecent = seen;
    this.render();
  }
  /** paths of screenshots / downloads already seen (null until the first look) */
  private seenRecent: Set<string> | null = null;
  /** a screenshot or download that just landed */
  onFresh?: (r: Recent) => void;

  /** Box at his feet with a count; menu entry kept in sync. Pops when something new arrives. */
  private render() {
    const n = this.count;
    if (n !== this.shownCount) {
      const grew = n > this.shownCount;
      this.shownCount = n;
      this.tag.innerHTML = n ? `${icon("box")}<b>${n > 9 ? "9+" : n}</b>` : "";
      this.tag.classList.toggle("show", n > 0);
      if (grew) { this.tag.classList.remove("pop"); void this.tag.offsetWidth; this.tag.classList.add("pop"); }
      this.onChange?.();
    }
  }

  private async save() {
    const s = await store();
    await s.set("shelf", this.items);
    await s.set("shelfCleared", this.cleared);
    await s.save();
    this.render();
    this.onChange?.();
  }

  /** Forget files that are gone (moved, deleted, a USB stick unplugged). */
  private async prune() {
    if (!this.items.length) return;
    const ok = await invoke<boolean[]>("paths_exist", { paths: this.items.map((i) => i.path) }).catch(() => null);
    if (!ok) return;
    const kept = this.items.filter((_, i) => ok[i]);
    if (kept.length !== this.items.length) { this.items = kept; await this.save(); }
  }

  /** `quiet`: no bubble of its own (the caller says something). */
  async add(add: { path: string; dir: boolean }[], quiet = false) {
    if (!add.length) return;
    this.items = shelve(this.items, add, Date.now());
    await this.save();
    if (quiet) return;
    const n = add.length;
    this.b.play("holdUp", { prop: "box", dur: 2 }, { force: true });
    this.ui.say(`${ic("box")} Holding ${n === 1 ? `<b>${esc(short(baseName(add[0].path), 30))}</b>` : `${n} things`} for you.<br><small>Drag the box at my feet onto any app when you need ${n === 1 ? "it" : "them"}.</small>`, { html: true, ms: 4500 });
  }

  /** Dropped somewhere, × or Clear (`everything`): off the shelf, and not back as "just now". */
  private async done(paths: string[], everything = false) {
    this.cleared = takeOff(this.cleared, paths, Date.now(), everything);
    const gone = new Set(paths.map((p) => p.toLowerCase()));
    this.items = this.items.filter((it) => !gone.has(it.path.toLowerCase()));
    await this.save();
  }

  /** The shelf in his bubble: drag a row out to drop it somewhere, click to open, × to take it off. */
  async show() {
    await this.prune();
    await this.refresh();
    const list = this.list();
    if (!list.length) {
      this.ui.say("Your shelf is empty.<br><small>Drop a file on me and press <b>Hold it</b>. Your newest screenshot or download also shows up here for 15 minutes.</small>", { html: true, ms: 5000 });
      return;
    }
    const now = Date.now();
    const label = (e: Entry) => e.kind === "screenshot" ? `<em>Screenshot · ${ago(now - e.at)}</em>` : e.kind === "download" ? `<em>Download · ${ago(now - e.at)}</em>` : "";
    const rows = list.slice(0, 8).map((e, i) =>
      `<div class="shelf-row ${e.kind !== "held" ? "fresh" : ""}" data-i="${i}" title="${esc(e.path)}">${ic(e.dir ? "folder" : e.kind === "screenshot" ? "camera" : e.kind === "download" ? "download" : "note")}<span>${esc(short(baseName(e.path), 26))}${label(e)}</span><b class="shelf-x" title="Take off the shelf">×</b></div>`).join("");
    const more = list.length > 8 ? `<small>and ${list.length - 8} more (drag “All” to take everything)</small>` : "";
    const all = list.length > 1 ? `<div class="shelf-row shelf-all" data-i="all">${ic("box")}<span>All ${list.length}</span></div>` : "";
    this.ui.say(`<div class="shelf"><small>Drag out to drop anywhere · click to open</small>${rows}${more}${all}</div>`, {
      html: true, ms: 0, key: "shelf", prio: PRIO.you, once: true, onShow: (el) => this.wireRows(el, list),
      buttons: [
        { label: "Done", primary: true, fn: () => {} },
        { label: "Clear", fn: () => { void this.done(this.list().map((e) => e.path), true).then(() => this.ui.say("Shelf cleared 🧹", { ms: 1800 })); } },
      ],
    });
  }

  /** The rows of the shelf bubble: drag one out, click to open, × to take it off. */
  private wireRows(el: HTMLElement, list: Entry[]) {
    el.querySelectorAll<HTMLElement>(".shelf-row").forEach((row) => {
      const pick = () => row.dataset.i === "all" ? list.map((e) => e.path) : [list[+row.dataset.i!].path];
      this.wireDrag(row, pick, (e) => {
        if ((e.target as HTMLElement).closest(".shelf-x")) {
          void this.done(pick()).then(() => this.count ? this.show() : this.ui.say("Shelf's empty now", { ms: 1800 }));
          return;
        }
        if (row.dataset.i === "all") return;
        invoke<boolean>("shell_open", { target: pick()[0] }).then((ok) => { if (!ok) this.ui.say("Couldn't open that 😕", { ms: 2500 }); });
      });
    });
  }

  /** Press and move = a real Windows drag of `paths()`; a plain click calls `onClick`. */
  private wireDrag(el: HTMLElement, paths: () => string[], onClick: (e: MouseEvent) => void) {
    let start: { x: number; y: number } | null = null;
    let dragging = false;
    el.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || (e.target as HTMLElement).closest(".shelf-x")) return;
      e.stopPropagation();
      start = { x: e.clientX, y: e.clientY };
    });
    el.addEventListener("pointerup", () => { start = null; });
    el.addEventListener("pointermove", async (e) => {
      if (!start || dragging || !(e.buttons & 1) || Math.hypot(e.clientX - start.x, e.clientY - start.y) < 5) return;
      start = null;
      const ps = paths();
      if (!ps.length) return;
      dragging = true;
      el.classList.add("lifted");
      const t0 = performance.now();
      try {
        const dropped = await invoke<boolean>("shelf_drag", { paths: ps });
        // over before you could have moved anywhere: the drag never really started
        if (!dropped && performance.now() - t0 < 250) this.ui.say("Hmm, the drag didn't take. Press and drag a little slower? 🤔", { ms: 3500 });
        if (dropped) {
          await this.done(ps);
          this.b.play("celebrate", undefined, { force: true });
          if (this.ui.currentKey === "shelf" && this.ui.bubbleVisible) {
            if (this.count) void this.show(); else this.ui.say("Delivered! Shelf's empty now ✨", { ms: 2200 });
          }
        }
      } catch (err) {
        this.ui.say(`${esc(String(err))} 😕`, { html: true, ms: 3000 });
        await this.prune();
      } finally { el.classList.remove("lifted"); dragging = false; }
    });
    el.addEventListener("click", (e) => {
      e.stopPropagation(); // a click in the bubble would otherwise dismiss it
      if (!dragging) onClick(e);
    });
  }
}
