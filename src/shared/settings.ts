// Settings shared by the buddy window and the panel window (tauri-plugin-store).
import { HOTKEY_DEFAULTS, useHotkeys } from "./hotkeys.ts";
import type { NewsCfg } from "../services/news";
import { GUARD_DEFAULTS } from "../services/guard.ts";
import { MENU_DEFAULTS, shorterMenu } from "./menu.ts";
import type { NoiseKind } from "../services/noise.ts";
import type { WaitSound } from "../services/waitsound.ts";
import { SNIPPET_DEFAULTS, type Snippet } from "../services/snippets.ts";
import { untouched } from "./onboard.ts";
import { BREAK_DEFAULT, breakEveryFrom } from "../buddy/breaks.ts";
import { setMotion, type Motion } from "./stillness.ts";
import { LOOK_DEFAULTS, normalizeLook, type LookCfg } from "./look.ts";
import { BUILTIN_CHARACTER } from "./characters.ts";
import {
  FOCUS_DIAL_THEME_DEFAULT, FOCUS_FACE_DEFAULT, normalizeFocusDialTheme, normalizeFocusFace,
  type FocusDialTheme, type FocusFace,
} from "./focusdial.ts";
import { load, type Store } from "@tauri-apps/plugin-store";
import { emit, listen } from "@tauri-apps/api/event";

export interface KeepCfg {
  enabled: boolean;
  thresholdS: number;
  workHoursOnly: boolean;
  days: boolean[];      // Sun..Sat
  startMin: number;
  endMin: number;
  pauseInCall: boolean;
}

export interface Reminder { on: boolean; every: number; } // minutes

export interface LaunchItem { name: string; target: string; }
export interface Note { id: string; text: string; color: string; ts: number; }
export interface Meeting { id: string; time: string; title: string; date: string; } // date YYYY-MM-DD

export interface Settings {
  panelTextSize: "compact" | "comfortable" | "large";
  keep: KeepCfg;
  /** Built-in id (`ink`, `night`, `color`, `neon`, `paper`) or a custom pack id from skins/. */
  skin: string;
  /** `builtin` or a custom character pack id from characters/. */
  character: string;
  look: LookCfg;
  accessory: "auto" | "none" | "cap" | "headphones" | "crown" | "sunglasses" | "party";
  size: number;             // 0.8 .. 1.3
  /** The one control for how much he speaks up (it replaced "Do not disturb" and "Chattiness"):
   *  chill: full personality, chatty, 5 unprompted bubbles/h · work: calm, stays on the taskbar, 2/h ·
   *  quiet: sits still, no chatter or reminders. In every mode, meetings and things waiting for your
   *  answer (Claude asking, a question from a script) still get through, and keep-alive still works. */
  mode: "work" | "chill" | "quiet";
  /** the mode to go back to when Quiet is switched off from the tray */
  modeBefore: "work" | "chill";
  shhUntil: number;         // epoch ms; Quiet for a while ("Quiet for 1 hour"), then back to `mode`
  userName: string;
  birthday: string;         // "MM-DD" or 
  roam: boolean;            // walk around / climb windows
  oneScreen: boolean;
  /** acts out what you do in Windows: files copied, downloads, USB drives, the bin, the internet (ui/deskwatch.ts) */
  /** a bill, contract or ticket lands in Downloads: he offers a reminder for its date */
  dueDates: boolean;
  /** the last 24 screenshots and pinned snips stay in Capture Studio, encrypted (capture.rs) */
  keepSnips: boolean;
  deskReact: boolean;       // never goes to another monitor on his own (dragging him there still works)
  /** daily life: needs (fun, company, curiosity, rest) drive what he does, as little routines at
   *  places on your desktop. Off = the older moment-to-moment random picks. */
  life: boolean;
  hideFullscreen: boolean;
  /** invisible in screen shares, recordings and screenshots (still visible on your own screen) */
  hideFromCapture: boolean;
  /** what his break is made of. (`every` is from when each had its own clock: breakEvery is the one now) */
  reminders: { water: Reminder; stretch: Reminder; eyes: Reminder; posture: Reminder };
  /** minutes between breaks */
  breakEvery: number;
  focus: { work: number; short: number; long: number; rounds: number };
  /** Focus tab circular face: dotted radial, sweeping arc, liquid wave, or breathing rings */
  focusFace: FocusFace;
  /** Focus dial surface: matte dark (default) or warm paper / ink */
  focusDialTheme: FocusDialTheme;
  /** Agent day card surface: Dark or Paper, same pair as the Focus dial */
  agentCardTheme: "dark" | "paper";
  /** end-of-day loose ends: repos with uncommitted / unpushed work (recent Claude Code folders + these) */
  looseEnds: { on: boolean; folders: string[] };
  /** text shortcuts: type an abbreviation in any app and it's replaced with its text
   *  (src-tauri/src/expand.rs). Off until you switch it on: it has to see which keys you type */
  snippets: { on: boolean; list: Snippet[] };
  /** GitHub alerts through the GitHub CLI (your own sign-in): your pull requests, reviews waiting
   *  for you, checks on the main branch of the repos you work in (the loose-ends folders) */
  github: { on: boolean };
  /** start-of-day brief: early in your shift, one bubble with the meetings ahead, the longest free
   *  stretch, GitHub things waiting, loose ends and the weather (services/brief.ts) */
  brief: boolean;
  /** he holds your place: after a call or a break, where you were and how to get back (buddy/place.ts) */
  place: boolean;
  /** a fun fact from Wikipedia's "Did you know" at the end of the brief (services/funfact.ts; offline) */
  briefFact: boolean;
  /** sing along: while a song plays he shows its lyrics in time, from LRCLIB (sends the song's
   *  title and artist there, so it's off until you switch it on) */
  singAlong: boolean;
  /** press YouTube's Skip button on ads */
  skipAds: boolean;
  /** hearing safety: counts loud headphone listening against the WHO weekly allowance (on this PC only) */
  hearing: boolean;
  /** app updates (winget): versions you chose to skip, by package id (a newer version shows again) */
  appUpdates: { skip: Record<string, string> };
  /** dance to music: while a song plays he listens to the PC's sound output to find the beat (in memory only) */
  dance: boolean;
  /** meeting hush: during calls, these background programs go into Efficiency mode (restored after) */
  hush: { on: boolean; list: string[] };
  /** pause whatever is playing (Spotify, a YouTube tab…) when a call starts; play it again after */
  callPause: boolean;
  /** background noise, made live (no audio files): which sound, how loud (0..1), and whether it
   *  plays by itself during focus rounds (it can always be switched on from the right-click menu) */
  noise: { sound: NoiseKind; volume: number; inFocus: boolean };
  /** a sound when Claude Code has waited for you 2+ minutes while you're in another window */
  claudeWait: WaitSound;
  /** act out what Claude Code is doing (and a little helper for each other session) */
  claudeShow: boolean;
  /** focus guard: a nudge when you open one of these during a focus round (sites by name, programs by .exe) */
  guard: { on: boolean; list: string[] };
  weather: { city: string; lat: number | null; lon: number | null; unit: "c" | "f" };
  /** Hacker News: buddy mentions big stories (or ones matching your keywords) */
  news: NewsCfg;
  /** private on-device diary → standup notes + daily comic */
  activity: { on: boolean; ignore: string[] };
  /** interactions: cursor games (chase, reach, high fives) and typing along (keystroke counts only) */
  play: { cursor: boolean; typing: boolean };
  launcher: LaunchItem[];
  meetings: Meeting[];
  /** meeting warnings from your calendar: classic Outlook on this PC (while it's open) and published .ics links */
  calendar: { outlook: boolean; links: string[] };
  autostart: boolean;
  /** true until the welcome window is finished or closed (then he never shows it again by himself) */
  firstRun: boolean;
  /** the three first steps after the welcome (right-click, drop a file, pet), shared/onboard.ts.
   *  Off by default so people who installed before it don't get them. */
  firstSteps: { done: string[]; off: boolean; since: number };
  /** look for new releases on GitHub (one small request about twice a day); `auto`: download the
   *  new installer in the background and run it when you step away */
  updates: { check: boolean; auto: boolean };
  /** what he shows in the menu by himself, switched on or off (shared/menu.ts MENU_WATCH) */
  menu: Record<string, boolean>;
  /** lines you added to the menu yourself (MENU_LINES), in no order of their own */
  menuLines: string[];
  /** the keys for each hotkey, by id (shared/hotkeys.ts); the switches below turn each on or off */
  hotkeys: Record<string, string>;
  /** a hotkey opens the Launcher */
  launcherHotkey: boolean;
  /** a hotkey pastes the clipboard as plain text */
  plainPaste: boolean;
  /** smart clipboard: a word about what you copied (a JWT's expiry, a timestamp, a colour, JSON…), services/insight.ts */
  smartClip: boolean;
  /** a hotkey mutes / unmutes the microphone for every app */
  micHotkey: boolean;
  /** a hotkey keeps the window you're in above all others (press again to undo) */
  pinHotkey: boolean;
  /** a hotkey takes the keyboard to his bubble: a question, a permission request, or the last thing he said */
  answerHotkey: boolean;
  /** how much he moves: as Windows' Animation effects say, always less, or always everything (shared/stillness.ts) */
  motion: Motion;
  /** smooth movement: a see-through window covers his monitor and he moves inside it */
  smoothMove: boolean;
  /** a thin light edge around his hair, arms and legs, so he stays visible on dark wallpapers */
  outline: boolean;
  /** the colours of his bubbles, menu and every window: always light like him, or dark when Windows is */
  colours: "light" | "windows";
}

/** Things that eat CPU in the background and can wait until the call is over: sync, launchers, builds, encodes.
 *  Call apps, browsers and Windows itself are never hushed whatever the list says (src-tauri/src/hush.rs). */
export const HUSH_DEFAULTS = [
  "OneDrive.exe", "Dropbox.exe", "GoogleDriveFS.exe", "Box.exe", "MEGAsync.exe",
  "steam.exe", "EpicGamesLauncher.exe", "Battle.net.exe", "EADesktop.exe", "upc.exe",
  "cargo.exe", "rustc.exe", "MSBuild.exe", "cl.exe", "link.exe",
  "ffmpeg.exe", "HandBrake.exe", "yt-dlp.exe",
];

export const DEFAULTS: Settings = {
  panelTextSize: "comfortable",
  keep: {
    enabled: true, thresholdS: 210, workHoursOnly: true,
    days: [false, true, true, true, true, true, false], startMin: 9 * 60, endMin: 18 * 60, pauseInCall: true,
  },
  skin: "ink",
  character: BUILTIN_CHARACTER,
  look: { ...LOOK_DEFAULTS, colors: {} },
  accessory: "auto",
  size: 1,
  mode: "work",
  modeBefore: "work",
  shhUntil: 0,
  userName: "",
  birthday: "",
  roam: true,
  oneScreen: false,
  dueDates: true,
  keepSnips: true,
  deskReact: true,
  life: true,
  hideFullscreen: true,
  hideFromCapture: true,
  reminders: {
    water: { on: true, every: 60 },
    stretch: { on: true, every: 50 },
    eyes: { on: true, every: 20 },
    posture: { on: false, every: 45 },
  },
  breakEvery: BREAK_DEFAULT,
  focus: { work: 25, short: 5, long: 15, rounds: 4 },
  focusFace: FOCUS_FACE_DEFAULT,
  focusDialTheme: FOCUS_DIAL_THEME_DEFAULT,
  agentCardTheme: "dark",
  guard: { on: true, list: [...GUARD_DEFAULTS] },
  hush: { on: true, list: [...HUSH_DEFAULTS] },
  callPause: true,
  noise: { sound: "brown", volume: 0.5, inFocus: false },
  claudeWait: "off",
  claudeShow: true,
  dance: true,
  looseEnds: { on: true, folders: [] },
  snippets: { on: false, list: SNIPPET_DEFAULTS.map((s) => ({ ...s })) },
  github: { on: false },
  brief: true,
  place: true,
  briefFact: true,
  singAlong: false,
  skipAds: false,
  hearing: true,
  appUpdates: { skip: {} },
  weather: { city: "", lat: null, lon: null, unit: "c" },
  news: { on: true, feed: "top", minScore: 400, keywords: [] },
  activity: { on: true, ignore: [] },
  play: { cursor: true, typing: true },
  launcher: [
    { name: "Microsoft Teams", target: "msteams:" },
    { name: "Notepad", target: "notepad.exe" },
    { name: "Calculator", target: "calc.exe" },
    { name: "File Explorer", target: "explorer.exe" },
    { name: "Downloads", target: "shell:Downloads" },
    { name: "Task Manager", target: "taskmgr.exe" },
    { name: "Windows Settings", target: "ms-settings:" },
    { name: "Snipping Tool", target: "ms-screenclip:" },
  ],
  meetings: [],
  calendar: { outlook: true, links: [] },
  autostart: true,
  firstRun: true,
  firstSteps: { done: [], off: true, since: 0 },
  updates: { check: true, auto: true },
  menu: { ...MENU_DEFAULTS },
  menuLines: [],
  hotkeys: { ...HOTKEY_DEFAULTS },
  launcherHotkey: true,
  plainPaste: true,
  smartClip: true,
  micHotkey: true,
  pinHotkey: true,
  answerHotkey: true,
  motion: "windows",
  smoothMove: true,
  outline: true,
  colours: "light",
};

let storeP: Promise<Store> | null = null;
export const store = () => (storeP ??= load("deskbud.json", { autoSave: 300, defaults: {} }));

function merge<T>(base: T, over: any): T {
  if (over === undefined || over === null) return structuredClone(base);
  if (Array.isArray(base) || typeof base !== "object" || base === null) return over as T;
  if (typeof over !== "object" || Array.isArray(over)) return structuredClone(base);
  // union of keys: defaults fill gaps, and map-like fields (Record<…>) keep their entries
  const out: any = { ...over };
  for (const k of Object.keys(base as any)) out[k] = merge((base as any)[k], over[k]);
  return out;
}

export async function loadSettings(): Promise<Settings> {
  const s = await store();
  const raw = await s.get<any>("settings");
  const v = migrate(merge(DEFAULTS, raw), raw);
  if (raw === undefined || raw === null) untouched(v);
  useHotkeys(v.hotkeys);
  setMotion(v.motion);
  return v;
}

/** Settings saved by older versions, in today's terms. "Do not disturb" was Quiet mode under another
 *  name: it becomes Quiet (and switching Quiet off goes back to the mode you had). "Chattiness" is now
 *  part of the mode, so it's dropped. */
export function migrate(v: Settings, raw: any): Settings {
  const o = v as any;
  if (raw?.dnd === true && v.mode !== "quiet") { v.modeBefore = v.mode; v.mode = "quiet"; }
  delete o.dnd; delete o.chatter;
  if (raw?.reminders && raw.breakEvery === undefined) v.breakEvery = breakEveryFrom(raw.reminders);
  if (typeof v.skin !== "string" || !v.skin.trim()) v.skin = "ink";
  else v.skin = v.skin.trim().toLowerCase();
  if (typeof v.character !== "string" || !v.character.trim()) v.character = BUILTIN_CHARACTER;
  else v.character = v.character.trim().toLowerCase();
  shorterMenu(v);
  v.look = normalizeLook(v.look);
  v.focusFace = normalizeFocusFace(v.focusFace);
  v.focusDialTheme = normalizeFocusDialTheme(v.focusDialTheme);
  v.colours = v.colours === "windows" ? "windows" : "light";
  v.agentCardTheme = v.agentCardTheme === "paper" ? "paper" : "dark";
  return v;
}

export async function saveSettings(v: Settings) {
  useHotkeys(v.hotkeys);
  setMotion(v.motion);
  const s = await store();
  await s.set("settings", v);
  await s.save();
  await emit("settings-changed", v);
}

export async function patchSettings(fn: (s: Settings) => void) {
  const v = await loadSettings();
  fn(v);
  await saveSettings(v);
  return v;
}

/**
 * Copy `src` into `target` in place, keeping every nested object the same object. The panel holds
 * references like `const K = S.keep` while a tab is open; replacing S on "settings-changed" left
 * those pointing at a stale copy, so later edits were silently dropped (e.g. work hours reverting).
 */
export function assignDeep<T extends object>(target: T, src: T): T {
  const t = target as any, s = src as any;
  for (const k of Object.keys(t)) if (!(k in s)) delete t[k];
  for (const [k, v] of Object.entries(s)) {
    const plain = (x: unknown) => typeof x === "object" && x !== null && !Array.isArray(x);
    if (plain(v) && plain(t[k])) assignDeep(t[k], v as object);
    else t[k] = Array.isArray(v) ? [...v] : v;
  }
  return target;
}

export function onSettings(cb: (s: Settings) => void) {
  return listen<Settings>("settings-changed", (e) => { const v = merge(DEFAULTS, e.payload); useHotkeys(v.hotkeys); setMotion(v.motion); cb(v); });
}

export async function loadNotes(): Promise<Note[]> {
  return ((await (await store()).get<Note[]>("notes")) ?? []) as Note[];
}
export async function saveNotes(n: Note[]) {
  const s = await store();
  await s.set("notes", n);
  await s.save();
  await emit("notes-changed", n);
}
/** A half-written note: the same one in his menu and on the Notes page. */
export const NOTE_DRAFT = "deskbud.notedraft";
export const NOTE_COLOR = "#fff4a8";
/** A new note, on top of the others as they are now. */
export async function addNote(text: string) {
  await saveNotes([{ id: uid(), text, color: NOTE_COLOR, ts: Date.now() }, ...await loadNotes()]);
}

export const uid = () => Math.random().toString(36).slice(2, 10);
export const today = () => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

export { SKINS } from "./skins.ts";

// ------------------------------------------------------------------ the buddy's memory of you

export interface Memory {
  firstMet: number;          // epoch ms
  lastSeen: number;          // updated every minute while running
  lastDay: string;           // YYYY-MM-DD of last session
  daysTogether: number;      // distinct days we've spent together
  lunchMin: number | null;   // learned usual lunch start (minutes after midnight)
  lunchN: number;
  mood: { v: number; e: number };   // valence -1..1, energy 0..1
  dismissed: Record<string, number>; // suggestion key -> times you waved it away
  muted: Record<string, true>;       // keys muted after 2 dismissals
  songs: Record<string, number>;     // title -> plays (today)
  songsDay: string;
  done: Record<string, string>;      // once-per-day/once-ever events -> day fired
  lastInteract: number;
  newsSeen: Record<string, number>; // HN story id -> when the buddy told you about it
  /** daily life (buddy/routines.ts): his needs, favourite spot, when he last did each thing */
  life: { needs: Record<string, number>; homeFrac: number; last: Record<string, number>; today?: { day: string; n: Record<string, number> }; likes?: Record<string, number> };
  /** his diary of your days together (buddy/diary.ts): one small record a day, 60 days */
  diary: { days: import("../buddy/diary").DayRec[] };
  /** his lines (buddy/lines.ts): line → when he last said it, so he doesn't repeat himself */
  lines: Record<string, number>;
  /** the brief's fun fact (services/funfact.ts): how far into this install's order, and the day it moved on */
  fact: { n: number; day: string };
}

export const MEMORY_DEFAULTS: Memory = {
  firstMet: 0, lastSeen: 0, lastDay: "", daysTogether: 0, lunchMin: null, lunchN: 0,
  mood: { v: 0.3, e: 0.8 }, dismissed: {}, muted: {}, songs: {}, songsDay: "", done: {}, lastInteract: 0, newsSeen: {},
  life: { needs: {}, homeFrac: 0.78, last: {} },
  lines: {},
  diary: { days: [] },
  fact: { n: -1, day: "" },
};

export async function loadMemory(): Promise<Memory> {
  const s = await store();
  return merge(MEMORY_DEFAULTS, await s.get("memory"));
}
export async function saveMemory(m: Memory) {
  const s = await store();
  await s.set("memory", m);
  await s.save();
}
