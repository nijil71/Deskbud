// He holds your place. A call, a lock or a visitor pulls you away mid-thought; when you're back he
// knows which window you were in, the steps that led there, and the line you left yourself.
//
// Why it looks like this (docs/FEATURES.md has the sources): automatic cues doubled how many
// interrupted programming tasks got finished, and people preferred them in time order, so the card is
// a short trail that ends at your place. A one-line plan for coming back frees your head for the thing
// that interrupted you, so you can leave one.
//
// Pure logic, no DOM or Tauri: brain.ts feeds it and shows the card. The trail stays in memory. It never
// sees what you type, takes no pictures, and skips private windows, chats, mail and remote desktops.
import { appName, siteOf } from "../services/activity.ts";

const MIN = 60_000;

export const P = {
  keepMs: 30 * MIN,        // steps older than this are forgotten
  recent: 12 * MIN,        // what counts towards "where you were"
  halfLife: 4 * MIN,
  minDwell: 45_000,        // less time than this in a window isn't a place
  typedKeys: 15,           // you typed there: more likely the thing you were doing
  trailMin: 6_000,         // passing through a window isn't a step
  trailMax: 3,
  awayIdle: 5 * MIN,
  heldIdle: MIN,           // you asked him to hold it: a minute's absence is leaving
  callGap: 2 * MIN,        // shorter calls and breaks don't make you lose your place
  awayGap: 10 * MIN,
  settle: 3 * MIN,         // pulled away again this soon after coming back: still the same place
  worked: 300,             // keys during a call: you carried on working, nothing was interrupted
  workedThere: MIN,
  tooOld: 4 * 24 * 60 * MIN,
};

export interface Label { what: string; where: string }
export interface TrailStep extends Label { t: number; copy?: boolean }
export interface Place extends Label {
  id: number; exe: string; note: string; trail: TrailStep[]; leftAt: number;
  /** what pulled you away ("you": you asked him to hold it) */
  by: "call" | "away" | "you";
}
export interface Back { place: Place; by: "call" | "away" | "you"; gone: number }

// ------------------------------------------------------------------ names for windows

const BROWSER = /^(msedge|chrome|firefox|brave|arc|opera|vivaldi|zen|librewolf|chromium)\.exe$/i;
const BROWSER_PART = /^(google chrome|chrome|chromium|brave|microsoft\s*edge|mozilla firefox|firefox|opera|vivaldi|arc|zen browser|librewolf)$/i;
const PROFILE_PART = /^(personal|work|school|guest|default|profile \d+)$/i;
const PRIVATE = /inprivate|incognito|private browsing/i;
/** Another computer's screen: never a place, never in the trail (win.rs is_remote_desktop is the same list). */
const REMOTE = /vmware|horizon|omnissa|citrix|wfica|cdviewer|^(mstsc|msrdc|rdcman|workspaces|windows365)\.exe$/i;
const REMOTE_TITLE = /remote desktop|azure virtual desktop|windows 365|horizon|citrix|omnissa/i;
/** People, not work: these are what interrupts you. */
const CHAT = /^(ms-teams|teams|zoom|slack|discord|webex|ciscocollabhost|skype|lync|whatsapp|whatsapp\.root|telegram|signal|outlook|olk|hxoutlook|thunderbird)\.exe$/i;
const CHAT_SITE = /^(gmail|outlook|slack|discord|whatsapp( web)?|telegram( web)?|messenger|microsoft teams|zoom|google meet|webex|proton ?mail)$/i;
/** Windows' own surfaces, players and password managers. */
const SKIP = /^(explorer|searchhost|searchapp|startmenuexperiencehost|shellexperiencehost|shellhost|lockapp|logonui|pickerhost|taskmgr|snippingtool|screenclippinghost|consent|credentialuibroker|deskbud|spotify|applemusic|keepass|keepassxc|1password|bitwarden|dashlane|lastpass|protonpass)\.exe$/i;

const clip = (s: string, n = 60) => (s.length > n ? s.slice(0, n - 1).trimEnd() + "…" : s);

/** What a window is, in words you'd recognise: the file and its project, the page and its site.
 *  null = not something to keep. */
export function labelOf(exe: string, title: string, cat = "", ignore: string[] = []): Label | null {
  if (SKIP.test(exe) || CHAT.test(exe) || REMOTE.test(exe) || cat === "video" || PRIVATE.test(title)) return null;
  // unsaved dots, a terminal's spinner, "(3) Inbox"
  const t = title.replace(/[\u200b-\u200d\ufeff]/g, "").replace(/^[\s●•*✳✻✽✶✢·\u2800-\u28ff]+/u, "").replace(/^\(\d+\+?\)\s*/, "").trim();
  if (!t || ignore.some((w) => w && t.toLowerCase().includes(w.toLowerCase()))) return null;
  const parts = t.split(/\s+[-–—|·]\s+/).map((p) => p.trim()).filter(Boolean);
  const app = appName(exe);

  if (BROWSER.test(exe)) {
    while (parts.length && BROWSER_PART.test(parts[parts.length - 1])) parts.pop();
    while (parts.length > 1 && PROFILE_PART.test(parts[parts.length - 1])) parts.pop();
    if (!parts.length) return null;
    parts[parts.length - 1] = parts[parts.length - 1].replace(/\s+and \d+ more pages?$/i, "");
    const site = siteOf(t);
    const page = parts.join(" - ");
    if ((site && CHAT_SITE.test(site)) || /^meet$/i.test(parts[0]) || REMOTE_TITLE.test(page) || /^new tab$/i.test(page)) return null;
    if (site && parts.length > 1 && parts[parts.length - 1].toLowerCase().includes(site.toLowerCase())) parts.pop();
    const what = parts.join(" - ");
    return { what: clip(what), where: site && site !== what ? site : app };
  }

  // the app's own name at the end ("… - Visual Studio Code", "… - Word"), or anything after it
  const own = new RegExp(`^(microsoft |visual studio code|${app.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}|${exe.replace(/\.exe$/i, "").replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$)`, "i");
  if (parts.length > 1 && own.test(parts[parts.length - 1])) parts.pop();
  if (parts.length > 1 && /^(read-only|compatibility mode|saved|autosaved)$/i.test(parts[parts.length - 1])) parts.pop();
  if (parts.length === 1 && own.test(parts[0]) && !/[.\\/]/.test(parts[0])) return null; // just the app, nothing open
  // JetBrains puts the project first; the others put the file first
  const jet = /^(idea|pycharm|webstorm|rider|goland|clion|phpstorm|rubymine)(64)?\.exe$/i.test(exe);
  if (jet && parts.length > 1) return { what: clip(parts[1]), where: `${clip(parts[0], 28)} · ${app}` };
  if (/^(code|code - insiders|cursor|windsurf|vscodium)\.exe$/i.test(exe) && parts.length > 1)
    return { what: clip(parts[0]), where: `${clip(parts[parts.length - 1].replace(/ \(Workspace\)$/, ""), 28)} · ${app}` };
  return { what: clip(parts.join(" - ")), where: app };
}

// ------------------------------------------------------------------ keeping your place

interface Step extends Label { id: number; exe: string; t: number; end: number; keys: number }

export class PlaceKeeper {
  private steps: Step[] = [];
  private copies: { t: number; text: string }[] = [];
  /** the window in front now, whether or not it's one to keep */
  private front = 0;
  private frontSince = 0;
  /** the place he's holding for you */
  held: Place | null = null;
  private backAt = 0;
  /** you've been out of the held window since (you asked him to hold it) */
  private leftWin = 0;
  private out: { since: number; call: boolean; locked: boolean; keys: number; there: number } | null = null;
  private quiet = 0;
  ignore: string[] = [];

  /** The window in front changed, or its title did. Coming back to a place you asked him to hold counts as coming back. */
  fg(f: { id: number; exe: string; title: string }, cat: string, t: number): Back | null {
    if (f.id !== this.front) { this.leaveFront(t); this.front = f.id; this.frontSince = t; }
    const h = this.held;
    let back: Back | null = null;
    if (h && !this.out) {
      if (h.id === f.id) {
        if (h.by === "you" && this.leftWin && t - this.leftWin >= MIN) back = { place: h, by: "you", gone: t - this.leftWin };
        if (this.backAt || this.leftWin) this.release(); // you're there
      } else if (h.by === "you" && !this.leftWin) this.leftWin = t;
    }
    if (this.out) return back; // whatever you click during a call isn't the trail
    const l = labelOf(f.exe, f.title, cat, this.ignore);
    const last = this.steps[this.steps.length - 1];
    if (l && last && last.id === f.id && last.what === l.what && t - last.end < 2_000) { last.end = t; last.where = l.where; return back; }
    this.close(t);
    if (l) this.steps.push({ ...l, id: f.id, exe: f.exe, t, end: t, keys: 0 });
    this.open = !!l;
    this.prune(t);
    return back;
  }

  private open = false;
  private close(t: number) {
    const s = this.steps[this.steps.length - 1];
    if (s && this.open) s.end = Math.max(s.end, t);
    this.open = false;
  }
  /** Time back in the held window during a call. Only if you went back to it: left in front while you listen isn't work. */
  private leaveFront(t: number) {
    if (this.out && this.held && this.front === this.held.id && this.frontSince > this.out.since) this.out.there += t - this.frontSince;
  }

  keys(n: number, t: number) {
    if (this.out) { this.out.keys += n; return; }
    const s = this.steps[this.steps.length - 1];
    if (s && this.open) { s.keys += n; s.end = t; }
  }

  /** You copied some text (the clipboard history's preview: secrets never get here). */
  copied(text: string, t: number) {
    const one = text.replace(/\s+/g, " ").trim();
    if (this.out || one.length < 2 || !this.open) return; // nor a copy made in a window he doesn't keep
    this.copies = [...this.copies.filter((c) => c.text !== one), { t, text: clip(one, 44) }].slice(-10);
  }

  /** Every few seconds. `idleMs`: since you last touched anything (without keep-alive's own nudges). */
  presence(p: { idleMs: number; locked: boolean; inCall: boolean }, t: number): Back | null {
    const idle = p.idleMs >= (this.held?.by === "you" && !this.backAt ? P.heldIdle : P.awayIdle);
    if (p.inCall || p.locked || idle) {
      this.quiet = 0;
      if (!this.out) {
        const since = p.inCall ? t : t - p.idleMs; // you left when you last touched something
        this.leave(p.inCall ? "call" : "away", since);
        this.out = { since, call: p.inCall, locked: p.locked, keys: 0, there: 0 };
        this.frontSince = Math.max(this.frontSince, since);
      }
      this.out.call ||= p.inCall; this.out.locked ||= p.locked;
      return null;
    }
    const o = this.out;
    if (!o) return null;
    // a call app can let go of the microphone for a moment: wait for a second look
    if (o.call && ++this.quiet < 2) return null;
    this.leaveFront(t);
    this.out = null; this.quiet = 0; this.frontSince = t;
    this.steps = []; this.open = false; // what led there is on the card; a new trail starts here
    const h = this.held;
    if (!h) return null;
    const gone = t - o.since;
    const least = h.note || h.by === "you" ? MIN : o.call ? P.callGap : P.awayGap;
    const carriedOn = !h.note && o.call && !o.locked && (o.keys >= P.worked || o.there >= P.workedThere);
    if (gone < least || carriedOn || t - h.leftAt > P.tooOld) {
      if (h.by !== "you" || carriedOn || t - h.leftAt > P.tooOld) this.release();
      return null;
    }
    this.backAt = t;
    return { place: h, by: o.call ? "call" : "away", gone };
  }

  /** You asked him to hold it, with a line for when you're back (may be empty). */
  hold(note: string, t: number): Place {
    this.close(t);
    const p = this.pick(t, 0);
    this.held = { ...(p ?? { id: 0, exe: "", what: "", where: "", trail: [], leftAt: t }), by: "you", note: clip(note.replace(/\s+/g, " ").trim(), 200) };
    this.backAt = 0; this.leftWin = 0;
    this.open = !!this.steps.length && this.steps[this.steps.length - 1].id === this.front;
    return this.held;
  }

  /** You're back in it, or don't need it any more. */
  release() { this.held = null; this.backAt = 0; this.leftWin = 0; }
  /** You switched it off: forget all of it. */
  forget() { this.release(); this.steps = []; this.copies = []; this.open = false; this.out = null; }

  private leave(by: "call" | "away", t: number) {
    this.close(t);
    // pulled away again before you'd settled: the first place is still the one
    if (this.held && (this.held.by === "you" ? !this.backAt || t - this.backAt < P.settle : t - this.backAt < P.settle)) return;
    const p = this.pick(t, P.minDwell);
    this.held = p && { ...p, by, note: "" };
    this.backAt = 0; this.leftWin = 0;
  }

  /** The window you were really in: time spent there, the last minutes counting most, typing counting extra. */
  private pick(t: number, least: number): Omit<Place, "by" | "note"> | null {
    const at = new Map<number, { score: number; dwell: number }>();
    const steps = this.steps.filter((s) => s.t <= t).map((s) => ({ ...s, end: Math.min(s.end, t) }));
    for (const s of steps) {
      if (t - s.end > P.recent) continue;
      const dwell = s.end - s.t, a = at.get(s.id) ?? { score: 0, dwell: 0 };
      a.dwell += dwell;
      a.score += (dwell + 1) * 2 ** (-(t - s.end) / P.halfLife) * (s.keys >= P.typedKeys ? 1.8 : 1);
      at.set(s.id, a);
    }
    const best = [...at].filter(([, a]) => a.dwell >= least).sort((a, b) => b[1].score - a[1].score)[0];
    if (!best) return null;
    // where in that window: the last thing you stayed on (a tab you flicked past isn't it)
    const mine = steps.filter((s) => s.id === best[0]);
    const spot = [...mine].reverse().find((s) => s.end - s.t >= P.trailMin) ?? mine[mine.length - 1];
    return { id: spot.id, exe: spot.exe, what: spot.what, where: spot.where, leftAt: t, trail: this.trail(steps, spot, t) };
  }

  /** The last few other things, oldest first: windows you stayed in, and the last text you copied. */
  private trail(steps: Step[], spot: Step, t: number): TrailStep[] {
    const seen = new Set([`${spot.what}|${spot.where}`]);
    const out: TrailStep[] = [];
    const copy = [...this.copies].reverse().find((c) => c.t <= t && t - c.t < P.recent);
    if (copy) out.push({ t: copy.t, what: copy.text, where: "", copy: true });
    for (const s of [...steps].reverse()) {
      if (out.length >= P.trailMax) break;
      const k = `${s.what}|${s.where}`;
      if (t - s.end > P.recent || s.end - s.t < P.trailMin || seen.has(k)) continue;
      seen.add(k);
      out.push({ t: s.t, what: s.what, where: s.where });
    }
    return out.sort((a, b) => a.t - b.t);
  }

  private prune(t: number) {
    this.steps = this.steps.filter((s) => t - s.end < P.keepMs).slice(-80);
    this.copies = this.copies.filter((c) => t - c.t < P.keepMs);
  }

  // ------------------------------------------------------------------ across a restart

  /** An update may install while you're away: your place and your note survive it. Not the trail. */
  snapshot(): Place | null { return this.held && { ...this.held, trail: [] }; }
  restore(p: Place | null | undefined, t: number) {
    if (!p || typeof p.leftAt !== "number" || t - p.leftAt > P.tooOld) return;
    this.held = { ...p, trail: [] };
    this.out = p.by === "you" ? null : { since: p.leftAt, call: p.by === "call", locked: true, keys: 0, there: 0 };
  }
}

/** "32 min", "2 h": how long you were gone. */
export function goneText(ms: number): string {
  const m = Math.max(1, Math.round(ms / MIN));
  if (m < 60) return `${m} min`;
  const h = Math.round(m / 60);
  return h < 24 ? `${h} h` : `${Math.round(h / 24)} day${h < 36 ? "" : "s"}`;
}
