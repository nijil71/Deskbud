// Your calendar, for meeting warnings with a Join button. Two sources (Settings → Calls and meetings → Meetings):
//  • classic Outlook, read on this PC while it's open (src-tauri/src/calendar.rs), no setup
//  • calendar links (.ics) that Outlook on the web, Google Calendar or iCloud can publish
// Only today and tomorrow are kept, in memory. Hand-added meetings (settings.meetings) still work.
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { eventsBetween, joinLink, type CalEvent } from "./ics.ts";
import type { Meeting, Settings } from "../shared/settings.ts";

export interface CalSource { name: string; ok: boolean; note: string; count: number }
export interface CalState { at: number; events: CalEvent[]; sources: CalSource[] }

/** A meeting to warn about: from your calendar or added by hand. */
export interface Upcoming { id: string; title: string; at: number; end: number; url: string; source: "calendar" | "manual" }

const OUTLOOK_EVERY = 10 * 60_000;
const LINK_EVERY = 15 * 60_000;

interface OutlookRow { uid: string; title: string; start: string; end: string; allDay: boolean; busy: number; resp: number; status: number; location: string; url: string }

/** Outlook rows → events. Skips meetings you declined and cancelled ones; "free" time is marked. */
export function fromOutlook(rows: OutlookRow[]): CalEvent[] {
  return rows
    .filter((r) => r.resp !== 4 && r.status !== 5 && r.status !== 7) // declined · cancelled · received-and-cancelled
    .map((r) => {
      const start = Date.parse(r.start), end = Date.parse(r.end);
      return {
        id: `${r.uid || r.title}@${start}`, title: (r.title || "Meeting").trim(), start, end, allDay: r.allDay,
        location: r.location ?? "", url: joinLink(r.url ?? "", r.location ?? ""), busy: r.busy !== 0,
      };
    })
    .filter((e) => Number.isFinite(e.start) && Number.isFinite(e.end));
}

/** The same meeting from two sources (Outlook and its published link) counts once. */
export function dedupe(events: CalEvent[]): CalEvent[] {
  const out: CalEvent[] = [];
  for (const e of [...events].sort((a, b) => a.start - b.start)) {
    const twin = out.find((o) => Math.abs(o.start - e.start) < 60_000 && o.title.toLowerCase() === e.title.toLowerCase());
    if (!twin) out.push(e);
    else if (!twin.url && e.url) twin.url = e.url;
  }
  return out;
}

/** Calendar meetings (timed, not "free") and hand-added ones, soonest first. */
export function upcoming(events: CalEvent[], manual: Meeting[], now = Date.now()): Upcoming[] {
  const list: Upcoming[] = events
    .filter((e) => !e.allDay && e.busy && e.end > now)
    .map((e) => ({ id: e.id, title: e.title, at: e.start, end: e.end, url: e.url, source: "calendar" as const }));
  for (const m of manual) {
    const [y, mo, d] = m.date.split("-").map(Number), [hh, mm] = m.time.split(":").map(Number);
    const at = new Date(y, mo - 1, d, hh, mm).getTime();
    if (!Number.isFinite(at) || at < now - 30 * 60_000) continue;
    if (list.some((u) => Math.abs(u.at - at) < 60_000 && u.title.toLowerCase() === m.title.toLowerCase())) continue;
    list.push({ id: m.id, title: m.title, at, end: at + 30 * 60_000, url: "", source: "manual" });
  }
  return list.sort((a, b) => a.at - b.at);
}

/** The first warning's minutes: 5, or fewer if the PC woke up later than that. (The last minute has its own.) */
export const minutesLeft = (ms: number) => Math.min(5, Math.max(2, Math.round(ms / 60_000)));

/** Open a meeting link: Teams links go straight to the Teams app (msteams:), others to the browser. */
export async function joinMeeting(url: string): Promise<boolean> {
  if (!url) return invoke<boolean>("shell_open", { target: "msteams:" });
  const m = url.match(/^https:\/\/teams\.microsoft\.com(\/l\/meetup-join\/.*)$/i);
  if (m && await invoke<boolean>("shell_open", { target: `msteams:${m[1]}` }).catch(() => false)) return true;
  return invoke<boolean>("shell_open", { target: url });
}

export const linkName = (url: string) => {
  try {
    const h = new URL(url.replace(/^webcal:/i, "https:")).hostname;
    return /outlook|office/.test(h) ? "Outlook link" : /google/.test(h) ? "Google Calendar link" : /icloud/.test(h) ? "iCloud link" : h;
  } catch { return "Calendar link"; }
};

export class Calendar {
  events: CalEvent[] = [];
  sources: CalSource[] = [];
  at = 0;
  /** classic Outlook is switched on, but only the new Outlook is here: it has no COM, so its meetings can't be read */
  newOutlook = false;
  private outlookEvents: CalEvent[] = [];
  private linkEvents = new Map<string, CalEvent[]>();
  private outlookAt = 0;
  private linkAt = new Map<string, number>();
  private busy = false;
  onChange: () => void = () => {};

  private cfg: () => Settings["calendar"];
  constructor(cfg: () => Settings["calendar"]) { this.cfg = cfg; }

  async start() {
    await listen("calendar-refresh", () => void this.refresh(true));
    await listen("calendar-query", () => void this.publish());
    setTimeout(() => void this.refresh(), 8_000); // after startup settles
    setInterval(() => void this.refresh(), 60_000); // each source keeps its own pace
  }

  /** Settings changed: re-read sources that were added, forget ones that were removed. */
  settingsChanged() {
    const links = new Set(this.cfg().links);
    for (const u of [...this.linkEvents.keys()]) if (!links.has(u)) { this.linkEvents.delete(u); this.linkAt.delete(u); }
    if (!this.cfg().outlook) { this.outlookEvents = []; this.newOutlook = false; }
    void this.refresh();
  }

  async refresh(force = false) {
    if (this.busy) return;
    this.busy = true;
    try {
      const c = this.cfg(), now = Date.now();
      const sources: CalSource[] = [];
      const d = new Date(); d.setHours(0, 0, 0, 0);
      const from = d.getTime(), to = from + 2 * 86_400_000;
      if (c.outlook) {
        if (force || now - this.outlookAt > OUTLOOK_EVERY) {
          this.outlookAt = now;
          const r = (await invoke<{ status: string; data: string } | null>("calendar_outlook", { days: 2 }).catch((e) => ({ status: "error", data: String(e) }))) ?? { status: "error", data: "" };
          this.newOutlook = r.status === "new";
          if (r.status === "ok") {
            try { this.outlookEvents = fromOutlook(JSON.parse(r.data)); this.outlookNote = ""; }
            catch { this.outlookNote = "Outlook's answer couldn't be read"; }
          } else {
            // keep the last good list if Outlook was just closed for a moment
            this.outlookNote = r.status === "closed" ? "Outlook isn't open" : r.status === "new" ? "The new Outlook can't share its calendar this way" : r.data || "Couldn't read Outlook";
            if (r.status !== "closed") this.outlookEvents = [];
          }
        }
        sources.push({ name: "Outlook (classic)", ok: !this.outlookNote, note: this.outlookNote, count: this.outlookEvents.filter((e) => e.start < to && e.end > from).length });
      }
      for (const url of c.links) {
        if (force || now - (this.linkAt.get(url) ?? 0) > LINK_EVERY) {
          this.linkAt.set(url, now);
          try {
            const text = await invoke<string>("calendar_fetch", { url });
            this.linkEvents.set(url, eventsBetween(text, from - 86_400_000, to));
            this.linkNotes.delete(url);
          } catch (e) {
            this.linkNotes.set(url, String(e));
            if (!this.linkEvents.has(url)) this.linkEvents.set(url, []);
          }
        }
        const note = this.linkNotes.get(url) ?? "";
        sources.push({ name: linkName(url), ok: !note, note, count: (this.linkEvents.get(url) ?? []).filter((e) => e.start < to && e.end > from).length });
      }
      this.events = dedupe([...this.outlookEvents, ...[...this.linkEvents.values()].flat()]).filter((e) => e.end > from - 86_400_000);
      this.sources = sources;
      this.at = now;
      this.onChange();
      await this.publish();
    } finally { this.busy = false; }
  }

  private outlookNote = "";
  private linkNotes = new Map<string, string>();

  /** For Settings → Calls and meetings → Meetings. */
  publish() {
    const s: CalState = { at: this.at, events: this.events, sources: this.sources };
    return emit("calendar-state", s).catch(() => {});
  }
}
