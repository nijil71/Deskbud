// A private, on-device diary of your working day. It powers the standup notes and the daily comic.
// Only *derived* names are kept (project / document / site), never raw window titles, and
// nothing ever leaves this PC. Private-browsing windows and your ignore-words are skipped.
import { store, today } from "../shared/settings.ts";
import { load, type Store } from "@tauri-apps/plugin-store";
import { archive, type History } from "./report.ts";

export interface Thing { s: number; app: string; kind: "project" | "doc" | "site" | "meeting" | "remote" }
export interface DayLog {
  day: string;                          // YYYY-MM-DD
  first: number; last: number;          // minutes after midnight (first / last time at the desk)
  active: number;                       // seconds at the desk
  apps: Record<string, number>;         // friendly app name -> seconds
  things: Record<string, Thing>;        // project / doc / site -> seconds
  cats: Record<string, number>;         // code / office / browser / teams / … -> seconds
  /** app -> category -> seconds, so My day can show the apps behind a category (missing in older logs) */
  appCats?: Record<string, Record<string, number>>;
  calls: number; callSec: number;
  focus: number; breaks: number; nudges: number; pets: number; news: number;
  lunch: number | null;                 // minutes after midnight
  songs: Record<string, number>;
  /** named focus sessions: task -> finished rounds and focused seconds (missing in logs before 1.0.7) */
  tasks?: Record<string, { n: number; s: number }>;
}

export const newDay = (day = today()): DayLog => ({
  day, first: -1, last: -1, active: 0, apps: {}, things: {}, cats: {}, calls: 0, callSec: 0,
  focus: 0, breaks: 0, nudges: 0, pets: 0, news: 0, lunch: null, songs: {}, tasks: {},
});

export type Activity = Record<string, DayLog>;
/** Recent days live in deskbud.json, which is rewritten every few seconds, so it only holds these.
 *  Older days move to history.json (written about once a day): 90 days in full, then weekly totals. */
const HOT_DAYS = 21;

export async function loadActivity(): Promise<Activity> {
  return ((await (await store()).get<Activity>("activity")) ?? {}) as Activity;
}
export async function saveActivity(a: Activity) {
  const keys = Object.keys(a).sort();
  const old = keys.slice(0, Math.max(0, keys.length - HOT_DAYS));
  // archive first: if we stop in between, the day is in both files (harmless), never in neither
  if (old.length) await saveHistory(archive(await readHistory(), old.map((k) => a[k]), today()));
  for (const k of old) delete a[k];
  const s = await store();
  await s.set("activity", a);
  await s.save();
}

let histP: Promise<Store> | null = null;
const historyStore = () => (histP ??= load("history.json", { autoSave: false, defaults: {} }));

async function readHistory(): Promise<History> {
  const s = await historyStore();
  await s.reload().catch(() => {}); // the panel and the buddy window each hold their own copy
  return { days: (await s.get<History["days"]>("days")) ?? {}, weeks: (await s.get<History["weeks"]>("weeks")) ?? {} };
}
async function saveHistory(h: History) {
  const s = await historyStore();
  await s.set("days", h.days);
  await s.set("weeks", h.weeks);
  await s.save();
}

/** Everything the diary knows: up to 90 days in full (recent days win) plus older weekly totals. */
export async function loadHistory(): Promise<History> {
  const [h, hot] = await Promise.all([readHistory().catch((): History => ({ days: {}, weeks: {} })), loadActivity()]);
  return { days: { ...h.days, ...hot }, weeks: h.weeks };
}

/** Forget one archived day, or the whole archive (null). Recent days are forgotten by ActivityLog. */
export async function forgetHistory(day: string | null) {
  const h = await readHistory();
  if (day) delete h.days[day]; else { h.days = {}; h.weeks = {}; }
  await saveHistory(h);
}

// ------------------------------------------------------------------ naming

const APPS: Record<string, string> = {
  "code.exe": "VS Code", "cursor.exe": "Cursor", "devenv.exe": "Visual Studio", "idea64.exe": "IntelliJ",
  "pycharm64.exe": "PyCharm", "rider64.exe": "Rider", "webstorm64.exe": "WebStorm", "sublime_text.exe": "Sublime",
  "notepad++.exe": "Notepad++", "notepad.exe": "Notepad", "windowsterminal.exe": "Terminal", "wt.exe": "Terminal",
  "powershell.exe": "PowerShell", "pwsh.exe": "PowerShell", "cmd.exe": "Terminal",
  "msedge.exe": "Edge", "chrome.exe": "Chrome", "firefox.exe": "Firefox", "brave.exe": "Brave", "arc.exe": "Arc", "opera.exe": "Opera",
  "ms-teams.exe": "Teams", "teams.exe": "Teams", "slack.exe": "Slack", "discord.exe": "Discord", "zoom.exe": "Zoom",
  "olk.exe": "Outlook", "outlook.exe": "Outlook", "winword.exe": "Word", "excel.exe": "Excel", "powerpnt.exe": "PowerPoint",
  "onenote.exe": "OneNote", "explorer.exe": "File Explorer", "spotify.exe": "Spotify", "figma.exe": "Figma",
  "notion.exe": "Notion", "obsidian.exe": "Obsidian", "postman.exe": "Postman", "ssms.exe": "SQL Studio",
  "claude.exe": "Claude", "chatgpt.exe": "ChatGPT", "githubdesktop.exe": "GitHub Desktop",
  "vivaldi.exe": "Vivaldi", "windsurf.exe": "Windsurf", "code - insiders.exe": "VS Code Insiders", "zed.exe": "Zed",
  "thunderbird.exe": "Thunderbird", "acrobat.exe": "Acrobat", "acrord32.exe": "Acrobat Reader", "sumatrapdf.exe": "SumatraPDF",
  "whatsapp.exe": "WhatsApp", "whatsapp.root.exe": "WhatsApp", "telegram.exe": "Telegram", "signal.exe": "Signal",
  "webex.exe": "Webex", "ciscocollabhost.exe": "Webex", "skype.exe": "Skype", "lync.exe": "Skype for Business",
  "applemusic.exe": "Apple Music", "vlc.exe": "VLC", "wmplayer.exe": "Media Player", "microsoft.media.player.exe": "Media Player",
  "photos.exe": "Photos", "mspaint.exe": "Paint", "snippingtool.exe": "Snipping Tool", "screenclippinghost.exe": "Snipping Tool",
  "calculatorapp.exe": "Calculator", "calculator.exe": "Calculator", "systemsettings.exe": "Settings", "control.exe": "Control Panel",
  "taskmgr.exe": "Task Manager", "regedit.exe": "Registry Editor", "mmc.exe": "Windows tools", "winstore.app.exe": "Microsoft Store",
  "searchhost.exe": "Start menu", "startmenuexperiencehost.exe": "Start menu", "shellexperiencehost.exe": "Windows",
  "shellhost.exe": "Windows", "pickerhost.exe": "File dialog", "lockapp.exe": "Lock screen", "applicationframehost.exe": "Windows app",
  "deskbud.exe": "Deskbud", "docker desktop.exe": "Docker Desktop", "dbeaver.exe": "DBeaver", "datagrip64.exe": "DataGrip",
  "studio64.exe": "Android Studio", "insomnia.exe": "Insomnia", "bruno.exe": "Bruno",
  "gitkraken.exe": "GitKraken", "fork.exe": "Fork", "sourcetree.exe": "Sourcetree", "putty.exe": "PuTTY", "winscp.exe": "WinSCP",
  "mobaxterm.exe": "MobaXterm", "anydesk.exe": "AnyDesk", "teamviewer.exe": "TeamViewer", "keepass.exe": "KeePass",
  "1password.exe": "1Password", "bitwarden.exe": "Bitwarden", "todoist.exe": "Todoist", "clickup.exe": "ClickUp",
  "linear.exe": "Linear", "miro.exe": "Miro", "canva.exe": "Canva", "photoshop.exe": "Photoshop", "illustrator.exe": "Illustrator",
  "blender.exe": "Blender", "obs64.exe": "OBS", "steam.exe": "Steam",
};

/** Remote desktop / VDI clients: exe -> the name their time is filed under. */
const REMOTE: Record<string, string> = {
  "mstsc.exe": "Remote Desktop", "msrdc.exe": "Remote Desktop", "rdcman.exe": "Remote Desktop",
  "wfica32.exe": "Citrix", "cdviewer.exe": "Citrix",
  "vmware-view.exe": "Horizon", "horizon-client.exe": "Horizon",
  "workspaces.exe": "WorkSpaces",
};
for (const [e, n] of Object.entries(REMOTE)) APPS[e] ??= n;
/** Window-title parts that name the client rather than the machine or app inside it. */
const REMOTE_CHROME = /^(\\+remote|remote desktop( connection( manager)?)?|desktop viewer|citrix workspace|(vmware |omnissa )?horizon( client)?|amazon workspaces|windows app|azure virtual desktop)$/i;
export function appName(exe: string) {
  const e = exe.toLowerCase();
  return APPS[e] ?? (e.replace(/\.exe$/, "").replace(/^./, (c) => c.toUpperCase()) || "Something");
}

const SITES: [RegExp, string][] = [
  [/github/i, "GitHub"], [/gitlab/i, "GitLab"], [/azure devops|dev\.azure/i, "Azure DevOps"], [/jira/i, "Jira"],
  [/confluence/i, "Confluence"], [/stack ?overflow/i, "Stack Overflow"], [/youtube/i, "YouTube"], [/gmail/i, "Gmail"],
  [/outlook/i, "Outlook"], [/chatgpt/i, "ChatGPT"], [/claude/i, "Claude"], [/hacker news/i, "Hacker News"],
  [/linkedin/i, "LinkedIn"], [/figma/i, "Figma"], [/notion/i, "Notion"], [/google docs/i, "Google Docs"],
  [/google sheets/i, "Google Sheets"], [/reddit/i, "Reddit"], [/wikipedia/i, "Wikipedia"], [/sharepoint/i, "SharePoint"],
  [/microsoft learn|learn\.microsoft/i, "Microsoft Learn"], [/aws|amazon web services/i, "AWS"], [/azure portal|portal\.azure/i, "Azure Portal"],
];
const BROWSERS = /^(msedge|chrome|firefox|brave|arc|opera|vivaldi)\.exe$/i;
/** the browser's own name at the end of its window title ("… - Brave", "… — Mozilla Firefox") */
const BROWSER_PART = /^(google chrome|chrome|brave|microsoft\s*edge|mozilla firefox|firefox|opera|vivaldi|arc)$/i;
/** an Edge / Chrome profile name sitting before the browser's ("… - Personal - Microsoft Edge") */
const PROFILE_PART = /^(personal|work|school|guest|default|profile \d+)$/i;

/** The site a browser tab is on, from its title. Sites name themselves at the end ("Inbox - Gmail",
 *  "Post title : r/sub"): only that part is kept, never the page's own words. A title without one
 *  (just the page's name) stays unnamed, and its time is the browser's "other pages". */
export function siteOf(title: string): string | null {
  const parts = title.replace(/[\u200b-\u200d\ufeff]/g, "").split(/ [-–—|·] /).map((p) => p.trim()).filter(Boolean);
  while (parts.length && BROWSER_PART.test(parts[parts.length - 1])) parts.pop();
  while (parts.length > 1 && PROFILE_PART.test(parts[parts.length - 1])) parts.pop();
  if (!parts.length) return null;
  parts[0] = parts[0].replace(/\s+and \d+ more pages?$/i, "");
  const last = parts[parts.length - 1];
  if (/\s:\s*r\/\w+$/.test(last) || /^r\/\w+$/.test(last)) return "Reddit";
  // a known site, by the part that names it: the last part first, the page's own words (first part) last
  const order = parts.length === 1 ? [0] : [...parts.keys()].reverse().filter((i) => i > 0);
  for (const i of order) {
    const hit = SITES.find(([re]) => re.test(parts[i]));
    if (hit) return hit[1];
  }
  if (parts.length === 1) {
    if (/^(localhost|127\.0\.0\.1)(:\d+)?\b/i.test(last)) return "localhost"; // a dev server with no title yet
    const dom = last.match(/^((?:[\w-]+\.)+[a-z]{2,})(?::|\s*$)/i); // "Amazon.in: Online Shopping"
    return dom ? dom[1].replace(/^www\./i, "") : null;
  }
  // any other site that names itself: short, like a name rather than a sentence
  const name = last.replace(/^www\./i, "").replace(/^(localhost|127\.0\.0\.1)(:\d+)?.*$/i, "localhost");
  if (name.length > 32 || name.split(/\s+/).length > 4 || /[.?!]$/.test(name) || /^\d+$/.test(name)) return null;
  return name;
}
const PRIVATE = /inprivate|incognito|private browsing/i;

/** What you were working *on*: a project, a document or a site. Null = nothing worth naming. */
export function thingOf(exe: string, title: string, ignore: string[] = []): { name: string; kind: Thing["kind"] } | null {
  const e = exe.toLowerCase();
  const t = title.replace(/^[●•*]\s*/, "").trim();
  if (!t || PRIVATE.test(t)) return null;
  if (ignore.some((w) => w && t.toLowerCase().includes(w.toLowerCase()))) return null;
  const parts = t.split(/ [-–—|] /).map((s) => s.trim()).filter(Boolean);
  const clip = (s: string) => s.length > 40 ? s.slice(0, 39) + "…" : s;

  // "host - Remote Desktop Connection", "Win11 Desktop - Desktop Viewer", "Book1 - Excel (Remote)"
  const client = REMOTE[e];
  if (client) {
    const inner = parts.map((p) => p.replace(/\s*\(remote\)$/i, "")).filter((p) => p && !REMOTE_CHROME.test(p));
    const what = inner[inner.length - 1];
    return { name: what ? `${client}: ${clip(what)}` : client, kind: "remote" };
  }

  if (/^(code|cursor)\.exe$/.test(e)) {           // "file.ts - Project - Visual Studio Code"
    const p = parts.length >= 3 ? parts[parts.length - 2] : parts.length === 2 ? parts[0] : "";
    return p && !/visual studio code|cursor/i.test(p) ? { name: clip(p.replace(/ \(Workspace\)$/, "")), kind: "project" } : null;
  }
  if (e === "devenv.exe") return parts[0] ? { name: clip(parts[0]), kind: "project" } : null;
  if (/(idea|pycharm|rider|webstorm)64\.exe$/.test(e)) return parts[0] ? { name: clip(parts[0]), kind: "project" } : null;
  if (/^(winword|excel|powerpnt)\.exe$/.test(e)) {    // "Budget.xlsx - Excel"
    const d = parts[0]?.replace(/\s+(-\s+)?(saved|compatibility mode|read-only|autosaved).*$/i, "");
    return d && !/^(word|excel|powerpoint)$/i.test(d) ? { name: clip(d), kind: "doc" } : null;
  }
  if (BROWSERS.test(e)) {
    const site = siteOf(t);
    if (!site) return null;
    if (site === "GitHub") {
      const repo = t.match(/\b([\w.-]+\/[\w.-]+)\b/);
      if (repo && !/\.(com|org|io)$/.test(repo[1])) return { name: `GitHub: ${clip(repo[1])}`, kind: "site" };
    }
    return { name: clip(site), kind: "site" };
  }
  return null;
}

export function fmtDur(sec: number) {
  const m = Math.round(sec / 60);
  if (m < 60) return `${m}m`;
  return `${Math.floor(m / 60)}h${m % 60 ? " " + (m % 60) + "m" : ""}`;
}
export const fmtMin = (min: number) => `${String(Math.floor(min / 60)).padStart(2, "0")}:${String(Math.round(min % 60)).padStart(2, "0")}`;

export function topThings(d: DayLog, n = 6, minSec = 8 * 60) {
  return Object.entries(d.things).filter(([, v]) => v.s >= minSec).sort((a, b) => b[1].s - a[1].s).slice(0, n);
}
export function topApps(d: DayLog, n = 4) {
  return Object.entries(d.apps).sort((a, b) => b[1] - a[1]).slice(0, n);
}

/** Every app you used, biggest first, each with what you did in it (named projects, documents and
 *  sites, then the rest as `other`), so the rows add up to the time at the desk. Apps under a
 *  minute are folded into one "Other apps" row at the end. */
export function appBreakdown(d: DayLog, n = 8) {
  const rows = Object.entries(d.apps).filter(([, s]) => s >= 1).sort((a, b) => b[1] - a[1]).map(([app, s]) => {
    const things = Object.entries(d.things).filter(([, t]) => t.app === app && t.s >= 60)
      .sort((a, b) => b[1].s - a[1].s).map(([name, t]): [string, number] => [name, t.s]);
    const named = things.reduce((x, [, s2]) => x + s2, 0);
    return { app, s, things: things.slice(0, 3), other: Math.max(0, s - named) + things.slice(3).reduce((x, [, s2]) => x + s2, 0) };
  });
  const big = rows.filter((r, i) => i < n && r.s >= 60), small = rows.filter((r) => !big.includes(r));
  const rest = small.reduce((x, r) => x + r.s, 0);
  if (rest >= 30) big.push({ app: small.length === 1 ? small[0].app : `${small.length} other apps`, s: rest, things: [], other: 0 });
  return big;
}

/** Standup notes, ready to paste. */
export function standup(d: DayLog, label = "Yesterday") {
  const dt = new Date(d.day + "T12:00:00");
  const when = dt.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" });
  const lines = [`${label} (${when}):`];
  const things = topThings(d);
  for (const [name, v] of things) lines.push(`• ${name}${v.kind === "project" || v.kind === "doc" ? ` (${v.app})` : ""} — ${fmtDur(v.s)}`);
  if (!things.length) for (const [a, s] of topApps(d)) if (s >= 10 * 60) lines.push(`• ${a} — ${fmtDur(s)}`);
  if (d.callSec >= 5 * 60) lines.push(`• Calls & meetings — ${fmtDur(d.callSec)}${d.calls > 1 ? ` (${d.calls} calls)` : ""}`);
  const tasks = Object.entries(d.tasks ?? {}).sort((a, b) => b[1].s - a[1].s);
  for (const [t, v] of tasks.slice(0, 5)) lines.push(`• ${t} — ${v.n} focus session${v.n > 1 ? "s" : ""} (${fmtDur(v.s)})`);
  const unnamed = d.focus - tasks.reduce((n, [, v]) => n + v.n, 0);
  if (unnamed > 0) lines.push(`• ${unnamed} ${tasks.length ? "other " : ""}focus session${unnamed > 1 ? "s" : ""}`);
  lines.push("", "Today:", "• ", "", "Blockers: none");
  return lines.join("\n");
}

// ------------------------------------------------------------------ recorder (lives in the buddy window)

type Cat = string;
export class ActivityLog {
  all: Activity = {};
  private seg: { app: string; cat: Cat; thing: ReturnType<typeof thingOf> } | null = null;
  private lastTick = 0;
  private dirty = false;
  private wasInCall = false;
  on = true;
  ignore: string[] = [];

  async load() { try { this.all = await loadActivity(); } catch { this.all = {}; } }

  get day(): DayLog {
    const k = today();
    return (this.all[k] ??= newDay(k));
  }

  foreground(exe: string, title: string, cat: Cat) {
    this.credit();
    // explorer.exe is both File Explorer and the desktop / taskbar (which have no title of their own)
    const desk = exe.toLowerCase() === "explorer.exe" && (!title.trim() || title === "Program Manager");
    this.seg = { app: desk ? "Desktop" : appName(exe), cat, thing: desk ? null : thingOf(exe, title, this.ignore) };
  }

  /** Every few seconds from the presence worker. Only time you're actually at the desk counts:
   *  you touched the mouse or keyboard lately, or you're on a call (listening counts), or you're
   *  watching something in the window in front (a video plays on with your hands off). */
  presence(idleMs: number, inCall: boolean, locked: boolean) {
    if (inCall && !this.wasInCall && this.on) { this.day.calls++; this.dirty = true; }
    this.wasInCall = inCall;
    const watching = this.seg?.cat === "video" && idleMs < 30 * 60_000;
    this.credit(!locked && (idleMs < 90_000 || inCall || watching), inCall);
  }

  private credit(present = true, inCall = this.wasInCall) {
    const now = Date.now();
    const dt = this.lastTick ? Math.min(15, (now - this.lastTick) / 1000) : 0;
    this.lastTick = now;
    if (!this.on || !present || dt <= 0) return;
    const d = this.day;
    const m = new Date(); const min = m.getHours() * 60 + m.getMinutes();
    if (d.first < 0) d.first = min;
    d.last = min;
    d.active += dt;
    if (inCall) d.callSec += dt;
    const s = this.seg;
    if (s) {
      d.apps[s.app] = (d.apps[s.app] ?? 0) + dt;
      d.cats[s.cat] = (d.cats[s.cat] ?? 0) + dt;
      const ac = ((d.appCats ??= {})[s.app] ??= {});
      ac[s.cat] = (ac[s.cat] ?? 0) + dt;
      if (s.thing) {
        const t = (d.things[s.thing.name] ??= { s: 0, app: s.app, kind: s.thing.kind });
        t.s += dt;
      }
    }
    this.dirty = true;
  }

  count(k: "focus" | "breaks" | "nudges" | "pets" | "news") { if (this.on) { this.day[k]++; this.dirty = true; } }
  /** A finished focus round on a named task. */
  task(name: string, sec: number) {
    if (!this.on || !name) return;
    const t = (this.day.tasks ??= {});
    const v = (t[name] ??= { n: 0, s: 0 });
    v.n++; v.s += Math.round(sec); this.dirty = true;
  }
  song(title: string) { if (this.on && title) { const s = this.day.songs; s[title] = (s[title] ?? 0) + 1; this.dirty = true; } }
  lunchAt(min: number) { if (this.on) { this.day.lunch = min; this.dirty = true; } }

  /** Most recent earlier day with real work in it (for "yesterday" — skips weekends/days off). */
  previous(minActive = 30 * 60): DayLog | null {
    const k = today();
    const days = Object.keys(this.all).filter((d) => d < k).sort().reverse();
    for (const d of days) if (this.all[d].active >= minActive) return this.all[d];
    return null;
  }

  async flush() {
    if (!this.dirty) return;
    this.dirty = false;
    try { await saveActivity(this.all); } catch { this.dirty = true; }
  }

  forget(day?: string) {
    if (day) delete this.all[day]; else this.all = {};
    this.dirty = true;
  }
}
