// Decides what the buddy does: mood- and context-aware idle behaviour, reactions to
// what you're doing (apps, music, calls, system load), reminders, meetings, and
// memories — all filtered through Voice so it never becomes annoying.
import { PRIO } from "../ui/prio.ts";
import { invoke } from "@tauri-apps/api/core";
import type { Buddy } from "./buddy";
import type { Overlay } from "../ui/overlay";
import type { Voice } from "./voice";
import type { Remember } from "./memory";
import { pick, rand } from "./pose";
import { CX } from "./rig";
import { Focus, chime, fmt, type FocusState } from "../services/focus";
import { Noise } from "../services/noise";
import { fetchWeather, weatherText, type Weather } from "../services/weather";
import { fetchNews, pickStory, randomStory, matches, hnThread, ago, type Story } from "../services/news";
import { icon } from "../shared/icons";
import { ActivityLog, appName, standup, thingOf } from "../services/activity";
import { Guard, distraction } from "../services/guard";
import { onMotionChange, still } from "../shared/stillness";
import { rhythm } from "../services/rhythm";
import { parseUsage, standing, usageNudge, clock, untilText, looseText, liveEstimate, type Usage, type Repo, type UsageNudge, type Estimate } from "../services/devtools";
import { summarizeWeek, weekRecap, weekStart, addDays, lastWorkday } from "../services/report";
import { WorkStateTracker, isHelp, remindMoment, type StateOut } from "./state";
import { PlaceKeeper, goneText, type Back } from "./place";
import type { Session } from "../services/session";
import { route, sameMon, type Mon } from "./screens";
import { walkAcross } from "./cross";
import type { Monitor } from "./world";
import { phase, sinceStart, shiftLen, mealGuess, mealWord, greetWord, type Shift } from "../shared/shift";
import { patchSettings, today, type Settings } from "../shared/settings";
import { Playtime } from "./playtime";
import { Routines } from "./routines";
import { Senses, SwitchWatch, isFlick, type Pt, type Response } from "./senses";
import { Lines, type Facts } from "./lines";
import { LINES, CHANCE } from "./lines.data";
import { Diary, recall } from "./diary";
import type { ClaudeNow } from "./anims/claude";
import { Calendar, upcoming, joinMeeting, type Upcoming } from "../services/calendar";
import { buildBrief, countGh, type BriefIn } from "../services/brief";
import { funFact } from "../services/funfact";

export interface Presence { idleMs: number; youIdleMs?: number; locked: boolean; fullscreen: boolean; inCall: boolean; keepalive: boolean; inHours: boolean; }
export interface SysStats { cpu: number; mem: number; hasBattery: boolean; battery: number; charging: boolean; }
export interface Fg { id: number; title: string; exe: string; rect: { x: number; y: number; w: number; h: number }; }
export interface Media { title: string; artist: string; playing: boolean; app: string; }

type Category = "code" | "office" | "browser" | "video" | "teams" | "mail" | "terminal" | "files" | "other";

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const hour = () => new Date().getHours() + new Date().getMinutes() / 60;
const escHtml = (t: string) => t.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);


/** Map the foreground app to a coarse category (exe names, plus titles for browser video). */
export function categorize(exe: string, title: string): Category {
  const t = title.toLowerCase();
  if (/^(code|code - insiders|devenv|idea64|pycharm64|webstorm64|rider64|sublime_text|notepad\+\+|cursor|windsurf)\.exe$/.test(exe)) return "code";
  if (/^(ms-teams|teams)\.exe$/.test(exe)) return "teams";
  if (/^(outlook|olk|thunderbird)\.exe$/.test(exe)) return "mail";
  if (/^(excel|winword|powerpnt|onenote|acrord32|acrobat)\.exe$/.test(exe)) return "office";
  if (/^(windowsterminal|wt|powershell|pwsh|cmd|conhost)\.exe$/.test(exe)) return "terminal";
  if (exe === "explorer.exe") return "files";
  if (/^(vlc|wmplayer|video\.ui|microsoft\.media\.player|mpc-hc64|potplayermini64)\.exe$/.test(exe)) return "video";
  if (/^(chrome|msedge|firefox|brave|opera|arc|vivaldi)\.exe$/.test(exe)) {
    if (/youtube|netflix|prime video|twitch|disney\+|vimeo/.test(t)) return "video";
    if (/github|stack overflow|localhost|docs\./.test(t)) return "code";
    return "browser";
  }
  return "other";
}

type RemindKind = "water" | "stretch" | "eyes" | "posture";
/** Minimum time between two different wellbeing reminders. Same-interval reminders would otherwise
 *  all come due together (four bubbles in a minute, every hour); this spreads them out for good. */
const REMIND_GAP = 10 * 60_000;

export class Brain {
  focus: Focus;
  weather: Weather | null = null;
  presence: Presence = { idleMs: 0, locked: false, fullscreen: false, inCall: false, keepalive: true, inHours: true };
  category: Category = "other";
  private fg: Fg | null = null;
  private lastReal = Date.now();
  private awayStart = 0;
  private lastNudge = 0;
  private away = false;
  private boredom = 0.3;
  private last: Record<string, number> = {};
  private remindAt: Record<string, number> = {};
  /** when each reminder last showed (or the app started): an interval change counts from here */
  private remindLast: Record<string, number> = {};
  private remindEvery: Record<string, number> = {};
  /** when any reminder last showed: two different ones never come within REMIND_GAP */
  private lastRemindT = 0;
  private snoozes: Record<string, number> = {};
  private fired = new Set<string>();
  private newsAt = Date.now() - 25 * 60_000; // first look ~5 min after start
  private newsGap = 30 * 60_000; // re-rolled each time: 20–40 min
  private newsList: Story[] = [];
  private newsIdx = 0;
  activity = new ActivityLog();
  private hiddenByFullscreen = false;
  private fsStreak = 0;
  private covered = false;
  private song = "";
  private lookTimer = 0;
  private ticks = 0;
  private stopped = false;
  /** touch, cursor games, typing along */
  play: Playtime;
  /** what you're doing right now + how interruptible you are (observing only, for now) */
  work = new WorkStateTracker();
  workNow: StateOut | null = null;
  /** focus guard: nudges you off distractions during a focus round */
  private guard = new Guard();
  /** the last window that wasn't a distraction: where "Back to work" takes you */
  private guardBack = 0;
  /** Claude plan usage (from Claude Code's status line), when that's switched on */
  usage: Usage | null = null;
  /** plan usage is switched on (Deskbud is Claude Code's status line), numbers or not */
  usageOn = false;
  /** the fallback when the status line sends nothing (e.g. the VS Code panel): from local logs */
  usageEst: Estimate | null = null;
  private estAt = 0;
  private usageTold = new Set<string>();
  /** repos with work that only exists on this PC (refreshed every half hour in work hours) */
  loose: Repo[] = [];
  private looseAt = 0;
  /** set by main.ts: GitHub's to-do list (null while it's on but hasn't looked yet) and its bubble */
  briefHooks: { gh: () => { note: string }[] | null; showGh: () => void } | null = null;
  /** he holds your place while a call or a break pulls you away (place.ts) */
  place = new PlaceKeeper();
  /** set by main.ts: what Claude finished, or is waiting for, since you left (words for the card, or "") */
  placeNews: (since: number) => string = () => "";
  private bootAt = Date.now();
  /** meeting hush: background programs turned down for the call you're in */
  hushed: string[] = [];
  private hushOn = false;
  private hushTick = 0;
  /** music paused for the call you're in (friendly app names), resumed when it ends */
  callPaused: string[] = [];
  private callPauseOn = false;
  private callOverTicks = 0;
  /** background noise: null = automatic (focus rounds, if that's on), true/false = you chose from the menu */
  noise = new Noise();
  private noiseManual: boolean | null = null;
  /** a reminder that came due, waiting for a natural pause before it shows */
  private remindHold: { kind: RemindKind; since: number } | null = null;
  private lastSwitchT = 0;
  /** the focus round (its end time) we already gave a "break in a minute" heads-up for */
  private headsUpFor = 0;
  /** your calendar (classic Outlook, .ics links), for meeting warnings */
  calendar: Calendar;
  /** daily life: needs, and the little routines that meet them (settings.life) */
  life: Routines;
  /** what he's noticed: habituation, urges for daily life, today's log */
  senses = new Senses();
  private switches = new SwitchWatch();
  private lastCur: Pt | null = null;
  private prevWork = "";
  private stuckSince = 0;
  /** what he says on his own, picked to fit the moment (lines.ts / lines.data.ts) */
  lines: Lines;
  /** one small record per day together, and what he makes of them (diary.ts) */
  diary: Diary;

  constructor(private b: Buddy, private ui: Overlay, public s: Settings, private mem: Remember, private voice: Voice) {
    this.focus = new Focus(s.focus);
    this.calendar = new Calendar(() => this.s.calendar);
    this.play = new Playtime(b, this);
    this.life = new Routines(b, {
      preempted: () => this.preempted,
      ctx: () => ({
        energy: b.mood.e, valence: b.mood.v,
        mode: this.voice.mode === "chill" ? "chill" : "work",
        roam: this.s.roam, onWindow: b.world.surface.kind === "window", multiScreen: this.roamScreens,
        music: b.musicOn, app: this.category, phase: phase(this.shift),
        urges: this.senses.urges(),
      }),
      youX: () => (this.fg ? this.fg.rect.x + this.fg.rect.w / 2 : null),
      watchYou: (ms) => { if (this.fg) this.watch(this.fg, ms); },
      climb: () => this.climb(),
      hopDown: () => this.hopDown(),
      canVisitScreen: () => Date.now() - (this.last.screen ?? 0) > 20 * 60_000,
      visitScreen: () => this.visitScreen(),
      speak: (concept) => this.speakLine(concept),
    }, mem.m.life, () => { mem.m.life = this.life.save(); mem.save(); });
    this.lines = new Lines(LINES, mem.m.lines);
    this.diary = new Diary(mem.m.diary);
    mem.m.diary = this.diary.save(); // the same array: what he notes is saved with the next memory write
    this.senses.onFeel = (type, now) => this.diary.note(type, now);
    if (import.meta.env.DEV) { (window as any).__life = this.life; (window as any).__senses = this.senses; }
    const now = Date.now();
    for (const k of Object.keys(s.reminders)) {
      this.remindAt[k] = now + (s.reminders as any)[k].every * 60_000;
      this.remindLast[k] = now;
      this.remindEvery[k] = (s.reminders as any)[k].every;
    }
    this.focus.onPhase = (n, p) => this.onFocusPhase(n, p);
    this.focus.onTick = (st) => {
      if (st.phase === "idle") return this.ui.setRing(false);
      this.breakHeadsUp(st);
      this.ui.setRing(true, 1 - st.remaining / Math.max(1, st.total), st.paused ? "❚❚" : fmt(st.remaining), st.phase === "work" ? "work" : "break");
    };
    b.mood.v = mem.m.mood.v;
    b.mood.e = mem.m.mood.e;
    b.mood.shift = this.shift;
  }

  /** Short-term memory to carry across a restart (see services/session.ts). */
  sessionSnapshot(): Session {
    const now = Date.now();
    return { at: now, focus: { ...this.focus.s }, work: this.work.snapshot(now), place: this.s.place ? this.place.snapshot() : null };
  }
  restoreSession(s: Session | null) {
    if (!s || !(Date.now() - s.at <= 30 * 60_000)) return;
    this.work.restore(s.work, Date.now());
    if (this.s.place) this.place.restore(s.place, Date.now());
    if (this.focus.restore(s.focus) && this.focus.working) this.b.play("focus", undefined, { force: true });
  }

  get isAway() { return this.away; }
  /** how long since you were last at the desk, while away (0 when you're here) */
  get awayMs() { return this.away ? Date.now() - this.awayStart : 0; }
  /** the foreground window's handle (0 if none seen yet) */
  get fgId() { return this.fg?.id ?? 0; }
  /** play is a non-verbal reaction: off in quiet mode / calls, like other reactions */
  get mayPlay() { return this.voice.mayReact("play"); }

  /** Your working hours: the buddy's whole day (coffee, meal, wrap-up, comic) is relative to these. */
  get shift(): Shift { return { start: this.s.keep.startMin, end: this.s.keep.endMin }; }

  setSettings(s: Settings) {
    const wasQuiet = this.voice.mode === "quiet";
    const calChanged = JSON.stringify(s.calendar) !== JSON.stringify(this.s.calendar);
    this.s = s;
    if (calChanged) this.calendar.settingsChanged();
    this.voice.s = s;
    this.b.mood.shift = this.shift;
    this.activity.on = s.activity.on; this.activity.ignore = s.activity.ignore;
    this.diary.on = s.activity.on;
    this.place.ignore = s.activity.ignore;
    if (!s.place) this.place.forget();
    this.focus.cfg = s.focus;
    this.syncNoise();
    // a reminder's interval changed in Settings: reschedule it now, from when it last showed
    for (const [k, r] of Object.entries(s.reminders)) {
      if (this.remindEvery[k] === r.every) continue;
      this.remindEvery[k] = r.every;
      this.remindAt[k] = Math.max(Date.now() + 60_000, (this.remindLast[k] ?? Date.now()) + r.every * 60_000);
    }
    // leaving quiet mode: let the idle loop pick something livelier straight away
    if (wasQuiet && this.voice.mode !== "quiet" && this.b.actionName === "quiet") this.b.stop();
    if (!wasQuiet && this.voice.mode === "quiet" && this.b.priority < 1) this.b.stop();
    this.syncMotion();
  }

  /** Less motion was switched on or off (here or in Windows): settle down, or carry on, straight away. */
  private wasStill = still();
  syncMotion() {
    if (still() === this.wasStill) return;
    this.wasStill = still();
    if (this.b.priority < 2) this.b.stop();
  }

  private get calm() {
    return !this.presence.inCall && !this.away && !this.b.dragging && !this.b.hidden;
  }
  private cooldown(key: string, ms: number) {
    const now = Date.now();
    if (now - (this.last[key] ?? 0) < ms) return false;
    this.last[key] = now;
    return true;
  }

  /** Play a reaction: with its speech bubble if the budget allows, silently if only
   *  an animation is appropriate, or not at all (quiet mode / muted / in a call). */
  private react(action: string, args: any, key: string) {
    if (this.voice.allow(key)) {
      this.b.sayKey = key;
      return this.b.play(action, args).finally(() => { this.b.sayKey = ""; });
    }
    if (!this.voice.mayReact(key)) return Promise.resolve(false);
    this.b.silent = true;
    return this.b.play(action, args).finally(() => { this.b.silent = false; });
  }

  // ------------------------------------------------------------------ idle loop

  async run() {
    onMotionChange(() => this.syncMotion());
    while (!this.stopped) {
      const b = this.b;
      if (b.hidden || b.dragging || b.world.surface.kind === "air") { await sleep(400); continue; }
      if (b.actionName && b.priority >= 1) { this.justDid = b.actionName; await b.whenDone(); continue; }
      const first = this.override();
      this.justDid = "";
      if (first) { this.justDid = first[0]; await b.play(first[0], first[1]); }
      else if (this.s.life) await this.life.runOne();
      else { const [name, args] = this.choose(); await b.play(name, args); }
      await sleep(b.stayingPut && !b.actionName ? 400 : 30); // a walk refused while a bubble waits: don't spin
    }
  }

  /** Something more important than his own little life owns him right now. The daily-life
   *  routines check this between steps and give way. */
  private get preempted() {
    const b = this.b;
    return this.away || this.focus.working || this.presence.inCall || this.voice.mode === "quiet" || this.mayDance
      || this.play.typingNow || !this.s.life || b.hidden || b.dragging || b.world.surface.kind === "air"
      || this.claudeShown()?.state === "waiting" || b.stayingPut; // a bubble with buttons is up: no trips
  }

  // ------------------------------------------------------------------ Claude Code, acted out

  /** The Claude Code session he follows (main.ts wires it to the watcher's lead()). */
  claudeNow: () => ClaudeNow | null = () => null;
  /** since when he's been acting Claude's work out without a break of his own (0 = he isn't) */
  private claudeSince = 0;
  /** a little break of his own, until then: a long stretch of work shouldn't stop his whole day */
  private claudeBreakUntil = 0;

  /** What he should act out right now: null when it's off, or something more important owns him
   *  (the same things that come before it in override()). */
  claudeShown = (): ClaudeNow | null => {
    const b = this.b;
    if (still() || !this.s.claudeShow || this.away || this.focus.working || this.presence.inCall || this.voice.mode === "quiet"
      || this.mayDance || this.play.typingNow || b.hidden) return null;
    const s = this.claudeNow();
    if (!s) return null;
    // on a break: work waits, you don't
    if (s.state === "working" && Date.now() < this.claudeBreakUntil) return null;
    return s;
  };

  /** Should he act Claude's work out now? Every 4 minutes of it he takes ~1.5 minutes of his own
   *  life (a coffee, a book), unless a session is waiting for you. */
  private claudeTurn(): boolean {
    const s = this.claudeShown(), now = Date.now();
    if (!s) { if (now >= this.claudeBreakUntil) this.claudeSince = 0; return false; }
    if (!this.claudeSince) this.claudeSince = now;
    if (s.state === "working" && now - this.claudeSince > 4 * 60_000) {
      this.claudeBreakUntil = now + 90_000;
      this.claudeSince = 0;
      return false;
    }
    return true;
  }

  /** A Claude Code event came in: if he's only pottering about, start acting it out now instead of
   *  after his current little thing (a book can take 20 s). Never cuts into anything that matters. */
  onClaudeActivity() {
    const b = this.b, s = this.claudeShown();
    if (!s || this.screenTrip || b.priority > 1 || b.world.surface.kind === "air") return;
    if (["claudeWork", "typeAlong", "focus", "sleep", "quiet", "dance", "walk", "jumpTo", "menuHold"].includes(b.actionName)) return;
    // his short settling beat after a reaction (settleBeat): a second or three, let it finish
    if (b.actionName === this.lastBeat && this.justDid === this.lastBeat) return;
    b.stop();
  }

  /** what last held him (an action the loop waited on, or one it started): see settleBeat() */
  private justDid = "";
  private lastBeat = "";
  /** things that aren't a one-off reaction: no settling beat after them */
  private static readonly ONGOING = new Set(["", "claudeWork", "typeAlong", "focus", "sleep", "quiet", "dance", "walk",
    "jumpTo", "airborne", "land", "dragged", "menuHold", "idle", "sit", "fixGlasses", "lookAround", "stretch"]);

  /** A short beat of his own between a reaction and going back to Claude's work, ~2 times in 3. */
  private settleBeat(): [string, any?] | null {
    const was = this.justDid;
    if (Brain.ONGOING.has(was) || this.claudeShown()?.state === "waiting" || Math.random() > 0.65) return null;
    const pool = ["fixGlasses", "lookAround", "stretch"].filter((n) => n !== this.lastBeat);
    const pick = pool[(Math.random() * pool.length) | 0];
    this.lastBeat = pick;
    return [pick];
  }

  /** What he must do now, whatever he'd like to: sleep while you're away, focus with you, keep
   *  quiet in calls, dance, type along, watch your video with you. null = his own time. */
  private override(): [string, any?] | null {
    const b = this.b;
    const ph = phase(this.shift);
    const late = ph === "over" || ph === "night";
    if (this.lookTimer) { clearTimeout(this.lookTimer); this.lookTimer = 0; }
    b.lookAt = null;

    if (this.away) return ["sleep", { sitting: true, cap: late }];
    if (this.focus.working) return ["focus"];
    if (still()) return ["quiet"]; // less motion: he sits, and still tells you things
    if (this.presence.inCall || this.voice.mode === "quiet") return ["quiet"];
    if (this.mayDance) return ["dance"];
    // you're typing: he types along on his little laptop (silently)
    if (this.play.typingNow) return ["typeAlong"];
    // Claude Code is working (or waiting for you): he acts out what it's doing. Straight after a
    // one-off reaction (a wave, a poke, a sign) he usually takes a short beat of his own first,
    // so a long session isn't reaction → laptop → reaction → laptop. Not while it waits for you.
    if (this.claudeTurn()) {
      const beat = this.settleBeat();
      return beat ?? ["claudeWork", { get: this.claudeShown }];
    }
    // watching a video? sit down and watch it with you
    if (this.category === "video" && this.fg && Math.random() < 0.6) {
      this.watch(this.fg);
      return ["sit", { dur: rand(15, 30) }];
    }
    return null;
  }

  /** The older way to fill his own time (settings.life off): one random little thing at a time. */
  private choose(): [string, any?] {
    const b = this.b, w = b.world;
    const ph = phase(this.shift);
    const late = ph === "over" || ph === "night";
    const onWin = w.surface.kind === "window";
    const mode = this.voice.mode;
    const { v, e } = b.mood;

    this.boredom = Math.min(1, this.boredom + 0.12);
    const chill = mode === "chill";
    const hobby = (chill ? 1.3 : 0.6) * (0.6 + Math.max(0, v)) * (0.5 + e) * this.boredom;
    const glum = v < -0.15;
    const cat = this.category;

    const [lo, hi] = w.range();
    const roam = this.s.roam;
    const opts: [number, () => [string, any?]][] = [
      [3 + (glum ? 2 : 0), () => [onWin ? "sit" : "idle", { dur: rand(6, 16) }]],
      [roam && !onWin ? 2 * (0.6 + e) : 0.4, () => ["walk", { x: rand(lo, hi), maxT: 12 }]],
      // two screens: now and then, go and see what's happening on the other one
      [roam && !onWin && this.roamScreens && Date.now() - (this.last.screen ?? 0) > 20 * 60_000 ? 0.6 : 0,
        () => { setTimeout(() => void this.visitScreen(), 0); return ["lookAround"]; }],
      [1.2 + (glum ? 1.5 : 0) + (1 - e), () => ["sit", { dur: rand(10, 22) }]],
      [0.9, () => ["lookAround"]],
      [1.2 * hobby + (cat === "office" || cat === "mail" ? 0.8 : 0), () => ["read"]],
      [1.0 * hobby + (b.musicOn ? 2.5 : 0), () => ["music"]],
      [0.8 * hobby, () => ["juggle"]],
      [0.7 * hobby, () => ["doodle"]],
      [0.6 * hobby, () => ["yoyo"]],
      [0.35 * hobby, () => ["magic"]],
      // mimic your work: a little laptop session while you code / write
      [cat === "code" || cat === "office" || cat === "terminal" ? 1.4 : 0, () => ["focus", { dur: rand(12, 25) }]],
      [0.5, () => ["think", { text: glum ? "*sigh*" : pick(["Hmm…", "What was I doing?", "🤔", "Big thoughts…"]) }]],
      [ph === "mid" || ph === "wrap" || late ? 1.2 - e : 0.15, () => ["yawn"]],
      [0.5, () => ["stretch"]],
      [ph === "start" ? 0.9 : 0.25, () => ["coffee"]],
      [roam && chill && !onWin ? 0.4 : 0, () => ["peek"]],
      // climbing windows is "chill" behaviour; in work mode he stays on the taskbar
      [roam && chill ? (onWin ? 0.7 : 0.9) : onWin ? 1.5 : 0, () => (onWin ? ["__hopDown"] : ["__climb"])],
      [0.4, () => ["turn"]],
      // stunts are Chill-mode showing off (never in Work mode): a jetpack loop, a headspin, ninja…
      [roam && chill && !onWin && !late ? 0.3 * hobby : 0, () => [pick(["rocket", "headspin", "dvd", "zoomies", "ninja", "fireworks"])]],
      [late ? 1.2 : 0, () => ["sleep", { sitting: true, cap: true }]],
    ];
    const total = opts.reduce((a, [wgt]) => a + wgt, 0);
    let r = Math.random() * total;
    for (const [wgt, f] of opts) {
      r -= wgt;
      if (r <= 0) {
        const res = f();
        if (["read", "music", "juggle", "doodle", "yoyo", "magic", "rocket", "headspin", "dvd", "zoomies", "ninja", "fireworks"].includes(res[0])) this.boredom = 0;
        if (res[0] === "__climb") { this.climb(); return ["idle", { dur: 0.6 }]; }
        if (res[0] === "__hopDown") { this.hopDown(); return ["sit", { dur: 0.6 }]; }
        return res;
      }
    }
    return ["idle", { dur: 5 }];
  }

  /** Look at a window (screen rect) for a while. */
  private watch(f: Fg, ms = 0) {
    const w = this.b.world, o = w.windowOrigin(), s = w.scale;
    this.b.lookAt = { x: (f.rect.x + f.rect.w / 2 - o.x) / s, y: (f.rect.y + f.rect.h / 2 - o.y) / s };
    if (ms) {
      if (this.lookTimer) clearTimeout(this.lookTimer);
      this.lookTimer = window.setTimeout(() => { this.b.lookAt = null; this.lookTimer = 0; }, ms);
    }
  }

  // ------------------------------------------------------------------ two (or more) screens

  private screenTrip = false;
  /** The screen your foreground window is on, and since when. */
  private attn: { mon: Mon | null; since: number } = { mon: null, since: 0 };

  get multiScreen() { return this.b.world.monitors.length > 1; }
  /** May he go to another screen on his own? (Settings → Stay on one screen.) */
  get roamScreens() { return this.multiScreen && !this.s.oneScreen; }

  /** Walk to the next screen (or duck out and pop up there if the screens aren't side by side).
   *  `to`: a specific screen; otherwise the nearest neighbour. */
  async visitScreen(to?: Mon | null): Promise<boolean> {
    const b = this.b, w = b.world;
    if (this.screenTrip || !this.multiScreen || w.surface.kind !== "floor" || b.dragging || b.priority >= 2) return false;
    const r = route(w.monitors, w.monitorAt(w.fx), to);
    if (!r) return false;
    this.screenTrip = true;
    this.last.screen = Date.now();
    const s = w.scale;
    try {
      if (r.kind === "walk") {
        if (!(await walkAcross(b, w.monitorAt(w.fx), r.dest as Monitor, r.dir))) return false;
      } else {
        await b.play("hideDuck", undefined, { force: true });
        const d = r.dest.work;
        w.fx = d.x + d.w - rand(220, 480) * s;
        w.fy = w.floorY(w.fx); w.vx = 0; w.vy = 0; w.surface = { kind: "floor" };
        w.applyPosition(true);
        await sleep(300);
        await b.play("popUp", undefined, { force: true });
      }
      const arrived = sameMon(w.monitorAt(w.fx), r.dest);
      if (arrived && b.priority < 2) void b.play("lookAround");
      return arrived;
    } finally {
      w.crossTo = null;
      w.pin = null;
      this.screenTrip = false;
    }
  }

  /** You've been working on the other screen for a while: go where you are. */
  private maybeFollowYou() {
    const b = this.b, w = b.world, a = this.attn, now = Date.now();
    if (still() || !this.roamScreens || !a.mon || this.away || this.hiddenByFullscreen || this.voice.mode === "quiet" || this.focus.working) return;
    if (now - a.since < 90_000 || now - (this.last.screen ?? 0) < 10 * 60_000) return;
    if (sameMon(w.monitorAt(w.fx), a.mon) || b.actionName === "sleep") return;
    void this.visitScreen(a.mon);
  }

  private async climb() {
    const b = this.b, w = b.world;
    const win = await w.foregroundPerch();
    if (!win || b.priority >= 1) return;
    const s = w.scale;
    const x = Math.min(win.rect.x + win.rect.w - 80 * s, Math.max(win.rect.x + 80 * s, w.fx));
    if (Math.abs(x - w.fx) > 8 * s) await b.play("walk", { x, maxT: 8 });
    if (b.priority >= 2) return;
    const fresh = await w.foregroundPerch();
    if (!fresh || fresh.id !== win.id) return;
    await b.play("jumpTo", {
      x, y: fresh.rect.y,
      onLand: () => { w.surface = { kind: "window", id: fresh.id, title: fresh.title, x0: fresh.rect.x, x1: fresh.rect.x + fresh.rect.w }; },
    });
  }

  private async hopDown() {
    const b = this.b, w = b.world;
    const x = w.fx + rand(-120, 120) * w.scale;
    await b.play("jumpTo", { x, y: w.floorY(x), onLand: () => { w.surface = { kind: "floor" }; } });
  }

  // ------------------------------------------------------------------ you, interacting

  onPet() { this.b.mood.nudge(0.12, 0.03); this.mem.interacted(); this.activity.count("pets"); this.life.petted(); this.senses.feel("pet"); }
  onPoke(by = 0.03) { this.b.mood.nudge(by); this.mem.interacted(); this.life.poked(by); }
  onWave() { this.b.mood.nudge(0.05); this.mem.interacted(); this.life.waved(); }
  /** Thrown or dropped hard. Dizzy the first times, grumpy when it keeps happening, and if you
   *  really keep at it he starts to enjoy the ride (main.ts picks the animation from this). */
  onRoughLanding(): Response {
    this.b.mood.nudge(-0.03); this.mem.interacted();
    this.life.needs.add({ rest: -0.05, social: 0.05 });
    const r = this.senses.feel("tossed");
    if (r === "fedUp" || r === "ignore") this.autoLine("tossed", "tossed", { r });
    return r;
  }

  /** `quiet`: the caller shows the change itself (the menu), so skip the bubble. */
  async setMode(m: Settings["mode"], quiet = false) {
    await patchSettings((s) => { s.mode = m; s.shhUntil = 0; });
    if (quiet) return;
    const text = { work: "Work mode: calm and quiet-ish 💼", chill: "Chill mode: full personality! 🎈", quiet: "Quiet mode: I'll just sit here 🤐" }[m];
    this.ui.say(text, { ms: 2400 });
  }

  async shh(minutes = 60, quiet = false) {
    await patchSettings((s) => { s.shhUntil = Date.now() + minutes * 60_000; });
    this.b.play("shh", quiet ? { text: "" } : { text: `🤐 Quiet for ${minutes === 60 ? "an hour" : minutes + " min"}. Meetings and Claude still get through.` }, { force: true });
  }

  async unshh(quiet = false) {
    await patchSettings((s) => { s.shhUntil = 0; });
    this.b.play("wave", quiet ? {} : { text: "I'm back! 👋" }, { force: true });
  }

  // ------------------------------------------------------------------ events from Rust

  onPresence(p: Presence) {
    const prev = this.presence;
    this.presence = p;
    this.maybeFollowYou();
    this.work.presence(p.idleMs, p.inCall, p.locked, Date.now());
    this.voice.inCall = p.inCall;
    this.voice.idleMs = p.idleMs;
    const back = this.s.place ? this.place.presence({ idleMs: p.youIdleMs ?? p.idleMs, locked: p.locked, inCall: p.inCall }, Date.now()) : null;
    if (back) this.placeDue = back;
    this.activity.presence(p.idleMs, p.inCall, p.locked);
    const now = Date.now();
    const nudgedRecently = now - this.lastNudge < 9000;
    if (p.idleMs < 6000 && !nudgedRecently && !p.locked) {
      this.diary.seen(now);
      if (this.away) this.welcomeBack(now - this.lastReal);
      else this.showPlaceDue();
      this.lastReal = now - p.idleMs;
      this.away = false;
    } else if (!this.away && now - this.lastReal > 5 * 60_000 && !this.focus.working) {
      this.away = true;
      this.awayStart = this.lastReal;
      if (this.b.priority < 1) this.b.stop();
    }

    // fullscreen must hold for two checks (~10 s) before he ducks away; he comes back at once
    this.fsStreak = p.fullscreen ? this.fsStreak + 1 : 0;
    if (this.s.hideFullscreen && this.fsStreak >= 2 && !this.hiddenByFullscreen) {
      this.hiddenByFullscreen = true;
      this.b.play("hideDuck", undefined, { force: true }).then(() => this.syncWindow());
    } else if (this.hiddenByFullscreen && (!p.fullscreen || !this.s.hideFullscreen)) {
      this.hiddenByFullscreen = false;
      void this.syncWindow().then(() => this.b.play("popUp", undefined, { force: true }));
    }

    if (p.locked !== prev.locked) this.b.setHidden(p.locked || this.hiddenByFullscreen);
    // self-heal: never sit visible-but-frozen (e.g. after a hide/show raced)
    else if (!this.hiddenByFullscreen && !p.locked && this.b.hidden && this.userVisible) void this.syncWindow();

    if (p.inCall && !prev.inCall && this.voice.mode !== "quiet" && this.cooldown("shh", 10 * 60_000)) this.b.play("shh");
    if (!p.inCall && prev.inCall && this.b.actionName === "quiet") this.b.stop();
    if (this.voice.mode === "quiet" && this.b.priority < 1 && this.b.actionName !== "quiet" && this.b.actionName !== "sleep") this.b.stop();

    this.syncHush(p.inCall);
    this.syncCallPause(p.inCall);
    this.syncNoise();
    this.syncDance();
    this.ui.setBadge(!p.keepalive ? "off" : p.inHours ? "on" : "off");
    this.voice.flush(); // a presence tick is a chance for a queued line, if you've paused
  }

  onNudgeRequest() {
    this.lastNudge = Date.now();
    this.activity.count("nudges");
    if (this.b.hidden) { invoke("do_nudge"); return; }
    this.ui.setBadge("active");
    this.b.play("nudge", undefined, { force: this.b.priority < 6 }).then(() => this.ui.setBadge("on"));
  }

  onNudgeDone() { this.lastNudge = Date.now(); }

  /** The app you're in, for My day (every window, even while he's hidden; see "fg-app"). */
  onApp(exe: string, title: string) { this.activity.foreground(exe, title, categorize(exe, title)); }

  /** You switched apps (or moved the window you're in). */
  onForeground(f: Fg) {
    const switched = !this.fg || this.fg.id !== f.id;
    this.fg = f;
    if (f.rect.w > 0 && f.rect.h > 0) {
      const m = this.b.world.monitorAt(f.rect.x + f.rect.w / 2, f.rect.y + f.rect.h / 2);
      if (!sameMon(m, this.attn.mon)) this.attn = { mon: m, since: Date.now() };
    }
    const cat = categorize(f.exe, f.title);
    if (this.s.place) {
      const held = this.place.held, back = this.place.fg(f, cat, Date.now());
      if (back) { this.placeDue = back; this.showPlaceDue(); }
      else if (held && !this.place.held) this.ui.drop("place"); // you found your own way back
    }
    this.work.fg(cat, thingOf(f.exe, f.title, this.s.activity.ignore)?.name ?? null, isHelp(f.exe, f.title), Date.now());
    const catChanged = cat !== this.category;
    this.category = cat;
    this.checkGuard();
    const b = this.b, w = b.world;
    if (switched) {
      // glance at the window you just switched to (cheap, wordless, very "alive")
      if (b.priority < 1 && this.calm && this.voice.mayReact("glance")) this.watch(f, 1400);
      if (catChanged && b.priority < 1 && (cat === "video" || b.actionName === "focus")) b.stop();
      this.voice.flush(); // switching apps is a natural breakpoint
      this.lastSwitchT = Date.now();
      // flicking between apps like mad: his head spins trying to keep up
      if (this.switches.add() && this.calm && b.priority < 2 && this.voice.mayReact("switchStorm")) {
        const r = this.senses.feel("switchStorm");
        if (r === "fresh") { b.play("dizzy", undefined, { force: true }); this.autoLine("switchStorm"); }
        else if (r === "again") void b.play("turn").then((ok) => ok && b.play("lookAround"));
      }
    }

    // a window dragged on top of him: startle and scoot out from under it
    const s = w.scale, o = w.windowOrigin(), hc = b.headPos();
    const hx = o.x + hc.x * s, hy = o.y + hc.y * s;
    const mon = w.monitorAt(hx).work;
    const big = f.rect.w > mon.w * 0.85 || f.rect.h > mon.h * 0.85;
    const over = !big && hx > f.rect.x && hx < f.rect.x + f.rect.w && hy > f.rect.y && hy < f.rect.y + f.rect.h;
    if (over && !this.covered && w.surface.kind === "floor" && b.priority < 2 && this.calm && this.voice.mayReact("covered")) {
      const left = f.rect.x - 90 * s, right = f.rect.x + f.rect.w + 90 * s;
      const [lo, hi] = w.range();
      const x = Math.abs(left - w.fx) < Math.abs(right - w.fx) && left > lo ? left : right < hi ? right : left;
      // the first time it startles him; again soon after, he's annoyed; then he just shuffles out
      // of the way; after that he can't be bothered and stays put under it
      const r = this.senses.feel("covered");
      if (r === "fresh") {
        b.play("poke", { kind: "startle" }, { force: true }).then(() => b.play("walk", { x, run: true, maxT: 4 }));
        this.autoLine("covered", "covered", { r });
      } else if (r === "again") {
        b.play("grumpy", undefined, { force: true }).then((ok) => ok && b.play("walk", { x, maxT: 5 }));
        this.autoLine("covered", "covered", { r });
      } else if (r === "fedUp") b.play("walk", { x, maxT: 6 }, { force: true });
    }
    this.covered = over;
  }

  /** Media session changed (song/video started, paused, changed). */
  onMedia(m: Media | null) {
    const playing = !!m?.playing && !!m.title;
    const was = this.b.musicOn;
    this.b.musicOn = playing;
    this.syncDance();
    if (!playing || !m) {
      // the song stopped while he was enjoying it: headphones off, a little deflated
      if (was && this.b.actionName === "music") {
        this.senses.feel("musicStopped");
        this.b.mood.nudge(-0.02);
        this.b.stop();
        this.autoLine("musicStopped");
      }
      this.song = "";
      return;
    }
    if (m.title === this.song) return;
    this.song = m.title;
    rhythm.feel.reset(); // a new song: judge its feel afresh (the beat clock re-locks by itself)
    const plays = this.mem.playedSong(m.title);
    this.diary.song(m.title);
    this.activity.song(m.title);
    if (!was && this.b.priority < 1 && this.voice.mayReact("music")) this.b.stop(); // start bopping
    if (plays >= 4 && this.mem.once(`repeat:${m.title}`)) {
      this.voice.auto("repeat", `"${m.title}" again? That's ${plays} times today 🔁`);
    } else if (Math.random() < 0.35) {
      this.voice.auto("song", `🎵 ${m.title}${m.artist ? " — " + m.artist : ""}`);
    }
  }

  onSysmon(s: SysStats) {
    if (!this.calm) return;
    if (s.cpu > 88 && this.cooldown("cpu", 15 * 60_000)) this.react("sweaty", { cpu: s.cpu }, "cpu");
    else if (s.mem > 92 && this.cooldown("mem", 25 * 60_000)) this.react("heavyBox", { mem: s.mem }, "mem");
    if (s.hasBattery) {
      if (!s.charging && s.battery <= 20 && this.cooldown("bat", 15 * 60_000)) this.react("lowBattery", { pct: s.battery }, "!battery");
      if (s.charging && this.last.wasDischarging && this.cooldown("chg", 60_000)) this.react("charging", {}, "charging");
      this.last.wasDischarging = s.charging ? 0 : 1;
    }
  }

  onClipboard(preview: string) {
    if (this.s.place) this.place.copied(preview, Date.now());
    if (!this.calm || this.b.priority >= 2) return;
    if (this.cooldown("clip", 25_000)) this.react("catchPaper", { text: preview.length > 40 ? preview.slice(0, 40) + "…" : preview }, "clip");
  }

  /** Keystrokes from Rust (count + Backspace/Delete count per 250 ms). */
  onKeys(n: number, corr: number) {
    this.work.keys(n, corr, Date.now());
    if (this.s.place && n > 0) this.place.keys(n, Date.now());
    if (n > 0) this.play.onKeys(n);
  }

  // ------------------------------------------------------------------ what he says

  /** Everything a line can be tagged with, right now. */
  lineFacts(extra: Facts = {}): Facts {
    const b = this.b, n = this.life.needs.v, d = new Date(), ph = phase(this.shift);
    const dayMs = d.getTime() - new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
    const t = this.life.todayCounts(), S = this.senses;
    return {
      hour: d.getHours() + d.getMinutes() / 60, phase: ph, dow: d.getDay(),
      mode: this.voice.mode === "chill" ? "chill" : "work", app: this.category, work: this.workNow?.state ?? "",
      energy: b.mood.e, valence: b.mood.v, fun: n.fun, social: n.social, curiosity: n.curiosity, rest: n.rest, lowest: this.life.needs.lowest,
      music: b.musicOn, song: this.song, late: ph === "over" || ph === "night",
      name: this.s.userName, days: this.mem.m.daysTogether,
      weather: this.weather?.kind ?? "", temp: this.weather?.temp ?? null,
      coffees: t.coffee ?? 0, naps: t.nap ?? 0, reads: t.read ?? 0, explores: t.explore ?? 0, visits: t.visit ?? 0, plays: t.play ?? 0,
      pets: S.count("pet", dayMs), tossed: S.count("tossed", dayMs), covered: S.count("covered", dayMs),
      stuckTimes: S.count("stuck", dayMs), storms: S.count("switchStorm", dayMs),
      onWindow: b.world.surface.kind === "window", multiScreen: this.roamScreens,
      ...this.recalled(d.getTime()),
      ...extra,
    };
  }

  /** Looking back over the diary (past days don't change, so it's worked out once a day and only
   *  today's part is fresh). Plus: is the song playing now your song of the week? */
  private recallCache: { day: string; f: Facts } | null = null;
  private recalled(now: number): Facts {
    const day = new Date(now).toDateString();
    if (this.recallCache?.day !== day || Math.random() < 0.2) this.recallCache = { day, f: recall(this.diary.days, now, this.shift) };
    const f = this.recallCache.f;
    return { ...f, favNow: !!this.song && this.song.slice(0, 80) === f.favSong };
  }

  /** Pick a line for this moment, if he's in the mood to talk and one fits. The mode sets how likely
   *  (chill: chattier, quiet: never), and every line still spends the hourly bubble budget. */
  private lineFor(concept: string, extra?: Facts) {
    const talk = { quiet: 0, work: 1, chill: 1.5 }[this.voice.mode] ?? 1;
    if (Math.random() >= (CHANCE[concept] ?? 0.5) * talk) return null;
    return this.lines.pick(concept, this.lineFacts(extra));
  }
  private said(line: Parameters<Lines["mark"]>[0]) {
    this.lines.mark(line);
    this.mem.m.lines = this.lines.used;
    this.mem.save();
  }

  /** Say it now, as part of what he's doing (a routine step). True if a bubble went up. */
  speakLine(concept: string, extra?: Facts): boolean {
    const key = `line:${concept}`;
    if (this.voice.muted(key) || this.ui.bubbleVisible) return false;
    const p = this.lineFor(concept, extra);
    if (!p || !this.voice.allow(key)) return false;
    this.said(p.line);
    this.voice.say(key, p.text, { ms: p.line.thought ? 3600 : 3200, thought: p.line.thought });
    return true;
  }

  /** Say it at the next natural pause (reactions, chatter). */
  private autoLine(concept: string, key = concept, extra?: Facts): boolean {
    if (this.voice.muted(key)) return false;
    const p = this.lineFor(concept, extra);
    if (!p) return false;
    return this.voice.auto(key, p.text, p.line.thought ? { thought: true } : {}, () => this.said(p.line));
  }

  /** What you're doing changes what he wants to do. You're stuck: he'd like to come and sit with
   *  you (and keeps the juggling down). You got unstuck: a happy little hop. Deep focus: he keeps
   *  to quiet things near you for as long as it lasts. */
  private senseWork(st: string, now = Date.now()) {
    const prev = this.prevWork;
    if (st === "deep") {
      const quiet = [["play", 0.3], ["explore", 0.35], ["visit", 0.2], ["stretchLegs", 0.5], ["workAlong", 1.6], ["lounge", 1.2]] as const;
      for (const [id, k] of quiet) this.senses.urge(id, k, 90_000, now);
    }
    if (st === prev) return;
    this.prevWork = st;
    if (st === "deep") this.senses.feel("deep", now);
    if (st === "stuck") {
      this.stuckSince = now;
      this.senses.feel("stuck", now);
      this.senses.urge("visit", 5, 8 * 60_000, now);
      this.senses.urge("play", 0.4, 8 * 60_000, now);
      this.senses.urge("explore", 0.5, 8 * 60_000, now);
      this.b.mood.nudge(-0.03); // he feels it with you
    } else if (prev === "stuck" && (st === "working" || st === "deep") && now - this.stuckSince > 2 * 60_000) {
      const r = this.senses.feel("unstuck", now);
      this.senses.urge("visit", 1, 1, now); // done comforting
      this.b.mood.nudge(0.05);
      if ((r === "fresh" || r === "again") && this.calm && this.b.priority < 2) {
        void this.react("hop", undefined, "unstuck");
        this.autoLine("unstuck");
      }
    }
  }

  /** Cursor moves (screen px): a fast flick past his head makes him whip round to look. */
  onCursorSense(x: number, y: number) {
    const now = Date.now(), prev = this.lastCur;
    this.lastCur = { x, y, t: now };
    const b = this.b, w = b.world;
    if (!prev || still() || !this.calm || b.priority >= 2 || b.actionName === "run" || b.actionName === "pounce") return;
    const o = w.windowOrigin(), s = w.scale, h = b.headPos();
    if (!isFlick(prev, this.lastCur, { x: o.x + h.x * s, y: o.y + h.y * s }, s)) return;
    if (!this.voice.mayReact("flick") || !this.cooldown("flick", 8_000)) return;
    const r = this.senses.feel("flick", now);
    if (r === "ignore") return;
    b.facing = Math.sign(x - prev.x) || b.facing; // turns to follow where it went
    b.rig.impulse("head", r === "fresh" ? 1 : 0.5);
    if (r === "fresh" && b.priority < 1) void b.play("lookAround");
  }

  /** ≈1 s: re-evaluate what you're doing. Cheap (a few array scans over ≤15 min of buckets). */
  workTick() {
    const d = new Date();
    this.workNow = this.work.tick(Date.now(), d.getHours() * 60 + d.getMinutes(), this.s.keep.endMin ?? null);
    this.senseWork(this.workNow.state);
    this.checkGuard();
    this.syncDance();
    this.tryRemind(this.workNow);
    return this.workNow;
  }

  // ------------------------------------------------------------------ scheduler (every 20s)

  tick() {
    const now = Date.now();
    this.devTick(now);
    const d = new Date();
    const h = hour();
    const active = now - this.lastReal < 90_000;
    this.ticks++;
    if (this.ticks % 3 === 0) {
      this.mem.m.mood = { v: this.b.mood.v, e: this.b.mood.e };
      this.mem.touch();
      void this.activity.flush();
    }

    // meetings always get through (T-5, T-1, T-0): from your calendar and the ones you added
    this.meetingTick(now);

    // shh timer ran out
    if (this.s.shhUntil && now > this.s.shhUntil && this.mem.once(`unshh:${this.s.shhUntil}`, "ever")) {
      patchSettings((s) => { s.shhUntil = 0; });
    }

    if (!active || this.voice.mode === "quiet" || this.presence.inCall) {
      // don't nag an empty chair (or while shushed); push reminders back a little
      for (const k in this.remindAt) this.remindAt[k] = Math.max(this.remindAt[k], now + 2 * 60_000);
      this.remindHold = null;
      return;
    }

    // feeling ignored? (active at the desk but no interaction for 3h) — gentle, never guilt
    if (now - this.mem.m.lastInteract > 3 * 3_600_000 && this.cooldown("lonely-drift", 3_600_000)) {
      this.b.mood.nudge(-0.06);
      if (this.b.mood.v < -0.1) this.voice.auto("lonely", pick(["*pokes you* Remember me? 🥺", "Pet me maybe? 👉👈"]));
    }

    // wellbeing reminders (held during focus work — they come in the break). One that comes due
    // waits for a natural pause (tryRemind, every second); nothing else starts meanwhile.
    if (this.focus.working) this.remindHold = null;
    else if (this.remindHold) return;
    else if (this.b.priority < 2) {
      const R = this.s.reminders;
      // the one that's been due longest first; and never two different ones within REMIND_GAP
      const due = (Object.keys(R) as (keyof typeof R)[]).filter((k) => R[k].on && now >= this.remindAt[k]).sort((a, b) => this.remindAt[a] - this.remindAt[b])[0];
      if (due && now - this.lastRemindT >= REMIND_GAP) {
        this.remindHold = { kind: due, since: now };
        this.tryRemind(this.workNow);
        return;
      }
    }

    if (!this.calm || this.b.priority >= 1) return;

    // special days
    if (this.mem.isBirthday(this.s.birthday) && this.mem.once("birthday")) {
      this.b.play("celebrate", { text: `Happy birthday${this.s.userName ? ", " + this.s.userName : ""}! 🎂🎉`, hat: true }, { force: true });
      this.b.mood.nudge(0.3);
      return;
    }
    const ms = this.mem.milestone();
    if (ms) {
      this.b.play("celebrate", { text: `We've been buddies for ${ms} days! 🎉`, hat: true }, { force: true });
      this.b.mood.nudge(0.2);
      return;
    }

    // time-of-day moments, once a day each (budgeted)
    // all relative to *your* shift (e.g. 14:00–23:00), not the wall clock
    const sh = this.shift, ph = phase(sh), since = sinceStart(sh), L = shiftLen(sh) / 60;
    const lunchMin = this.mem.m.lunchMin ?? mealGuess(sh);
    const mins = d.getHours() * 60 + d.getMinutes();
    const meal = mealWord(lunchMin);
    // start-of-day brief: once the calendar (and GitHub) have answered, early in a working day
    const briefDue = this.briefDue(d, ph);
    if (briefDue && this.briefReady(now) && this.voice.allow("brief")) {
      this.mem.once("brief"); this.mem.once("morning");
      void this.showBrief(false);
      return;
    }
    if (ph === "start" && !briefDue && this.mem.once("morning")) { if (this.voice.allow("morning")) this.morning(); return; }
    if (mins >= lunchMin - 5 && mins < lunchMin + 45 && this.mem.once("lunch")) {
      if (this.voice.allow("lunch")) this.b.play("holdSign", { text: `${meal}? 🍜`, dur: 5, say: this.mem.m.lunchMin != null ? `Your usual ${meal.toLowerCase()} time!` : `Don't skip your ${meal.toLowerCase()}!` });
      return;
    }
    // standup notes from your last working day, early in your shift
    if ((ph === "start" || ph === "early") && !briefDue && this.s.activity.on && this.activity.previous() && this.mem.once("standup")) {
      if (this.voice.allow("standup")) this.offerStandup();
      return;
    }
    // end of a real day's work: he draws you a comic of it
    if ((ph === "wrap" || ph === "over") && this.s.activity.on && this.activity.day.active >= 2 * 3600 && this.mem.once("comic")) {
      if (this.voice.allow("comic")) this.offerComic();
      return;
    }
    // last working day of your week: a recap of the week (or the old cheer when there's little to say)
    if (d.getDay() === lastWorkday(this.s.keep.days) && ph === "late" && this.mem.once("friday")) {
      const mon = weekStart(today());
      const recap = this.s.activity.on ? weekRecap(summarizeWeek(mon, this.activity.all), summarizeWeek(addDays(mon, -7), this.activity.all)) : null;
      if (!recap) { this.voice.auto("friday", d.getDay() === 5 ? "Almost weekend! 🎉" : "Last day of your week! 🎉"); return; }
      if (this.voice.allow("friday")) {
        this.b.play("holdNote", { text: "Your week ✓" }, { force: true });
        setTimeout(() => this.voice.say("friday", recap, {
          prio: PRIO.low,
          buttons: [
            { label: "Show week", primary: true, fn: () => { this.voice.engaged("friday"); invoke("open_panel", { tab: "week" }); } },
            { label: "Nice", fn: () => {} },
          ],
        }), 1200);
      }
      return;
    }
    // wrap-up: anything you'd leave stranded on this PC overnight?
    if (ph === "wrap" && this.s.looseEnds.on && this.mem.once("loose")) { void this.checkLoose(true); return; }
    if (ph === "wrap" && this.mem.once("evening")) { this.voice.auto("evening", "Wrapping up soon? 🌇"); return; }
    if (since >= L + 1 && since < L + 6 && this.mem.once("late")) { this.voice.auto("late", "Your shift ended a while ago… time to rest? 🌙"); return; }

    // Hacker News: every 20–40 min, a big story, one about your interests, or a random pick
    if (this.s.news.on && now - this.newsAt > this.newsGap) { this.newsAt = now; this.newsGap = rand(20, 40) * 60_000; void this.checkNews(); return; }

    // chatter: how often and how many both come from the mode
    const every = { quiet: Infinity, work: 12 * 60_000, chill: 5 * 60_000 }[this.voice.mode];
    if (Number.isFinite(every) && this.cooldown("quip", every * rand(0.8, 1.4))) {
      // half the time, something he remembers (if anything fits), otherwise everyday chatter
      if (!(Math.random() < 0.5 && this.autoLine("recall"))) this.autoLine("quip");
    }
  }

  /** Every second while a reminder is due: show it at a good moment, not mid-sentence (see
   *  remindMoment). Dropped if you leave, go quiet, take a call or start focusing; it comes back
   *  later through the normal schedule. */
  private tryRemind(w: StateOut | null, now = Date.now()) {
    const h = this.remindHold;
    if (!h) return;
    const R = this.s.reminders;
    if (!R[h.kind].on || this.focus.working || this.voice.mode === "quiet" || this.presence.inCall || this.away) { this.remindHold = null; return; }
    if (this.b.priority >= 2 || this.ui.bubbleVisible || this.ui.menuOpen) return;
    if (!remindMoment(w, now - h.since, now - this.lastSwitchT)) return;
    // a meeting is about to start: the reminder can wait until after it
    const next = this.nextMeeting(now);
    if (next && next.at > now && next.at - now < 4 * 60_000) return;
    this.remindHold = null;
    this.remindAt[h.kind] = now + R[h.kind].every * 60_000;
    this.remindLast[h.kind] = now;
    this.lastRemindT = now;
    this.remind(h.kind);
  }

  remind(kind: RemindKind) {
    chime();
    const key = `remind:${kind}`;
    const snooze = () => {
      this.snoozes[kind] = (this.snoozes[kind] ?? 0) + 1;
      if (this.snoozes[kind] >= 2) {
        // snoozed twice in a row: stop asking about this one for the rest of the day
        const end = new Date(); end.setHours(28, 0, 0, 0); // 4 in the morning, when nobody is asked
        this.remindAt[kind] = end.getTime();
        this.snoozes[kind] = 0;
        this.ui.say("Got it — I'll leave that one for today 👍", { ms: 2400 });
      } else {
        this.remindAt[kind] = Date.now() + 10 * 60_000;
        this.ui.say("Okay, in 10 minutes ⏰", { ms: 2000 });
      }
    };
    const done = () => {
      this.snoozes[kind] = 0;
      this.activity.count("breaks");
      this.voice.engaged(key);
      this.b.mood.nudge(0.08);
      this.mem.interacted();
      this.b.play("celebrate", { text: pick(["Nice! 🎉", "Proud of you!", "That's the spirit!"]) });
    };
    const buttons = [{ label: "Done ✓", primary: true, fn: done }, { label: "Snooze", fn: snooze }];
    const opts = { buttons, prio: PRIO.low };
    if (kind === "water") { this.b.play("drink", { text: "Water break! 💧" }, { force: true }); setTimeout(() => this.voice.say(key, "Have a glass of water?", opts), 5200); }
    if (kind === "stretch") { this.b.play("breakTime", { text: "Stand up & stretch! 🙆" }, { force: true }); setTimeout(() => this.voice.say(key, "Did you stretch?", opts), 5200); }
    if (kind === "eyes") this.b.play("eyeBreak", { secs: 20 }, { force: true });
    if (kind === "posture") this.b.play("posture", undefined, { force: true });
  }

  private async morning() {
    await this.b.play("coffee", { text: `${greetWord()}${this.s.userName ? ", " + this.s.userName : ""}! Shift's starting ☕${this.weather ? "  " + weatherText(this.weather, this.s.weather.unit) : ""}` });
  }

  /** The brief hasn't been shown today, and it's early in one of your working days. */
  private briefDue(d: Date, ph = phase(this.shift, d)) {
    return this.s.brief && !this.voice.muted("brief") && (ph === "start" || ph === "early") && !!this.s.keep.days[d.getDay()] && this.mem.m.done.brief !== today();
  }

  /** The calendar has answered, GitHub too if it's on (or it's taking too long), and the launch greeting is over. */
  private briefReady(now: number) {
    if (now - this.bootAt < 60_000) return false;
    if (now - this.bootAt > 4 * 60_000) return true;
    return this.calendar.at > 0 && (!this.s.github.on || this.briefHooks?.gh() != null);
  }

  /** Today's fun fact: a new one on the first brief of each day, the same one if you ask again. */
  private async todaysFact() {
    const f = this.mem.m.fact;
    if (f.day !== today()) { f.n += 1; f.day = today(); this.mem.save(); }
    return funFact(f.n, this.mem.m.firstMet);
  }

  /** What's ahead in the rest of your shift, in one bubble. `asked`: from the menu, right now. */
  async showBrief(asked: boolean) {
    if (this.s.looseEnds.on) await this.checkLoose(false);
    const now = Date.now(), L = shiftLen(this.shift) / 60, since = sinceStart(this.shift);
    // after your shift: the rest of today
    const midnight = new Date(); midnight.setHours(24, 0, 0, 0);
    const shiftEnd = since > L ? midnight.getTime() : now + (L - since) * 3_600_000;
    const cal = this.calendar;
    const todo = this.s.github.on ? this.briefHooks?.gh() ?? null : null;
    const w = this.weather && now - this.weather.at < 3 * 3_600_000 ? this.weather : null;
    const input: BriefIn = {
      now, shiftEnd,
      calendar: cal.sources.some((x) => x.ok) ? "ok" : cal.newOutlook ? "new" : "none",
      meetings: this.meetings(now).map((m) => ({ title: m.title, at: m.at, end: m.end, url: m.url })),
      gh: todo ? countGh(todo) : null,
      loose: this.s.looseEnds.on ? this.loose.length : 0,
      // the row has its own icon: drop the emoji in front
      weather: w ? weatherText(w, this.s.weather.unit).replace(/^\S+\s+/, "") : "",
      weatherIcon: w?.kind,
      fact: this.s.briefFact ? await this.todaysFact() : null,
    };
    const rows = buildBrief(input, clock);
    const prev = this.s.activity.on ? this.activity.previous() : null;
    const notes = prev ? standup(prev, this.isYesterday(prev.day) ? "Yesterday" : "Last time") : "";
    if (!asked && notes) this.mem.once("standup"); // its button is in the brief: no second bubble for it

    const name = this.s.userName ? `, ${escHtml(this.s.userName)}` : "";
    const rowHtml = rows.map((r, i) => {
      const role = r.act ? ` role="button" tabindex="0"` : "";
      const note = r.note ? `<em>${escHtml(r.note)}</em>` : "";
      const go = r.act ? icon("chevR", "i ie brief-go") : "";
      return `<div class="shelf-row${r.act ? "" : " still"}" data-i="${i}"${role}>${icon(r.icon, `i ie ie-${r.icon}`)}<span>${escHtml(r.text)}${note}</span>${go}</div>`;
    }).join("");
    const html = `<div class="shelf brief"><small>${greetWord()}${name}! ${asked ? "The rest of your day" : "Here's your day"}</small>${rowHtml}</div>`;
    const act = (a: string | undefined) => {
      const next = this.nextMeeting();
      if (a === "calendar") void invoke("open_panel", { tab: "reminders" });
      else if (a === "join" && next) this.joinButton(next).fn();
      else if (a === "github") this.briefHooks?.showGh();
      else if (a === "loose") this.showLoose(true);
      else if (a === "fact" && input.fact) void invoke("shell_open", { target: input.fact.url });
    };
    if (!asked) this.b.play("coffee", { text: `${greetWord()}! ☕` }, { force: true });
    setTimeout(() => this.voice.say("brief", html, {
      html: true, ms: 0,
      prio: asked ? PRIO.you : PRIO.low, once: asked,
      // wired each time it's on screen (it may wait its turn)
      onShow: (el) => el.querySelectorAll<HTMLElement>(".brief .shelf-row:not(.still)").forEach((row) => {
        const go = (e: Event) => { e.stopPropagation(); this.voice.engaged("brief"); act(rows[+row.dataset.i!]?.act); };
        row.addEventListener("click", go);
        row.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); go(e); } });
      }),
      buttons: [
        // a meeting that's on or about to start: Join comes first
        ...(rows.some((r) => r.act === "join") ? [{ label: "Join", primary: true, fn: () => { this.voice.engaged("brief"); act("join"); } }] : []),
        { label: "Got it", primary: !rows.some((r) => r.act === "join"), fn: () => {} },
        ...(notes ? [{ label: "Copy standup", fn: () => { this.voice.engaged("brief"); invoke("clip_set", { text: notes }).then(() => this.ui.say("Standup notes copied 📋", { ms: 2000 }), () => this.ui.say("Another app is using the clipboard. They're in My day too", { ms: 4000 })); } }] : []),
      ],
    }), asked ? 0 : 1600);
  }

  /** On launch: a greeting that knows how long we've been apart. */
  async greet(gapMs: number, firstRun: boolean) {
    const text = this.mem.greeting(this.s.userName, firstRun ? 0 : gapMs);
    const days = gapMs / 86_400_000;
    if (days >= 2) this.b.mood.nudge(0.25); // so happy you're back
    // a morning launch greeting counts as the day's morning hello
    if (phase(this.shift) === "start") this.mem.once("morning");
    await this.b.play(days >= 2 ? "celebrate" : "wave", { text }, { force: true });
  }

  private welcomeBack(awayMs: number) {
    const mins = Math.round(awayMs / 60_000);
    const name = this.s.userName ? `, ${this.s.userName}` : "";
    const lunch = this.mem.learnLunch(new Date(this.awayStart || Date.now() - awayMs), awayMs, this.shift);
    if (lunch) { const a = new Date(this.awayStart || Date.now() - awayMs); this.activity.lunchAt(a.getHours() * 60 + a.getMinutes()); }
    this.b.mood.nudge(mins >= 30 ? 0.12 : 0.05);
    this.b.play("wakeUp", undefined, { force: true }).then(() => {
      if (this.voice.mode === "quiet") return;
      if (this.placeDue && this.showPlaceDue()) return; // more use than a hello
      if (lunch) this.b.play("wave", { text: pick([`How was ${mealWord(this.mem.m.lunchMin ?? mealGuess(this.shift)).toLowerCase()}${name}? 🍜`, `Welcome back${name}! Good break?`]) });
      else if (mins >= 30) this.b.play("celebrate", { text: `Welcome back${name}! You were away ${mins >= 90 ? Math.round(mins / 60) + "h" : mins + " min"}.` });
      else if (Math.random() < 0.5) this.play.highFive(pick([`You're back${name}! High five? ✋`, `Hey${name}! Up top ✋`]));
      else this.b.play("wave", { text: pick([`Oh! You're back${name} 👋`, `Welcome back${name}!`, "Hey there!"]) });
    });
  }

  // ------------------------------------------------------------------ holding your place

  private placeDue: Back | null = null;

  /** You're back from a call or a break: show where you were. False if there's nothing to say. */
  private showPlaceDue(): boolean {
    const back = this.placeDue;
    if (!back) return false;
    this.placeDue = null;
    if (this.voice.mode === "quiet" || this.voice.muted("place") || !this.userVisible) return false;
    const p = back.place, news = this.placeNews(p.leftAt);
    // already in it: only your own line or news is worth a word
    if (this.fg?.id === p.id && !p.note && !news) { this.place.release(); return false; }
    void this.showPlace(back, news);
    return true;
  }

  /** The card: the last few steps in order, ending at where you were, and the way back. */
  private async showPlace(back: Back, news: string, asked = false) {
    const p = back.place;
    const there = p.id ? await invoke<boolean>("window_there", { id: p.id, exe: p.exe }).catch(() => false) : false;
    if (!there && !p.note && !news && !asked) { this.place.release(); return; }
    // you went back to it yourself, or left again, while we looked
    if (!asked && (this.presence.inCall || this.presence.locked)) return;
    const inIt = there && this.fg?.id === p.id;
    const head = back.by === "call" ? "Before your call" : back.by === "away" ? "Before you left" : "Your place";
    const step = (s: { t: number; what: string; where: string; copy?: boolean }) =>
      `<li${s.copy ? ` class="cp"` : ""}><time>${clock(s.t)}</time><span>${s.copy ? icon("copy", "i ie") : ""}${escHtml(s.what)}</span></li>`;
    const now = p.what ? `<li class="pl-now"><i>${icon("bookmark", "i")}</i><span><b>${escHtml(p.what)}</b><em>${escHtml(p.where)}${there ? "" : " · closed now"}</em></span></li>` : "";
    const html = `<div class="place"><small>${head} · ${goneText(back.gone)} ago</small>`
      + (p.trail.length || now ? `<ol>${p.trail.map(step).join("")}${now}</ol>` : "")
      + (p.note ? `<p class="pl-note">${escHtml(p.note)}</p>` : "")
      + (news ? `<p class="pl-news">${icon("laptop", "i ie")}${escHtml(news)}</p>` : "") + `</div>`;
    const go = () => {
      this.voice.engaged("place");
      this.place.release();
      invoke<boolean>("window_focus", { id: p.id }).then((ok) => { if (!ok) this.ui.say("Windows wouldn't switch to it. It's flashing on the taskbar", { ms: 3000 }); }).catch(() => {});
    };
    const say = () => this.voice.say("place", html, {
      html: true, ms: p.note ? 0 : 30_000, prio: asked ? PRIO.you : PRIO.normal, once: asked,
      buttons: [
        ...(there && !inIt ? [{ label: "Take me back", primary: true, fn: go }] : []),
        { label: "OK", primary: !there || inIt, fn: () => { this.voice.engaged("place"); this.place.release(); } },
      ],
    });
    // the card opens as the book does; if something more important has him, it comes without
    let said = false;
    const open = () => { if (!said) { said = true; say(); } };
    void this.b.play("yourPlace", { onOpen: open }).then(open);
  }

  /** What the menu shows while he's holding a place. */
  get placeHeld() { return this.s.place ? this.place.held : null; }
  showHeldPlace() {
    const p = this.place.held;
    if (p) void this.showPlace({ place: p, by: p.by, gone: Date.now() - p.leftAt }, this.placeNews(p.leftAt), true);
  }

  /** "Hold my place": a line to yourself, for when you're back. The bubble takes the keyboard while it's open. */
  askPlace() {
    let note = "", kept = false;
    const keep = () => {
      kept = true;
      const p = this.place.hold(note, Date.now());
      const what = p.what ? `<b>${escHtml(p.what)}</b>` : p.note ? "your note" : "";
      this.ui.hideBubble();
      if (!what) { this.place.release(); this.ui.say("There's nothing open I can keep your place in 🤔", { ms: 2800 }); return; }
      void this.b.play("holdPlace", undefined, { force: true });
      this.ui.say(`Got it. I'm holding ${what} for you`, { html: true, ms: 2600 });
    };
    const html = `<form class="place-ask"><label for="pl-in">What's next when you're back?</label><input id="pl-in" maxlength="200" autocomplete="off" placeholder="Leave empty to just hold it"></form>`;
    this.ui.say(html, {
      html: true, ms: 0, key: "!place-ask", prio: PRIO.you, once: true,
      onShow: (el) => {
        const f = el.querySelector("form")!, inp = el.querySelector("input")!;
        inp.value = note;
        inp.oninput = () => { note = inp.value; };
        f.onsubmit = (e) => { e.preventDefault(); keep(); };
        f.onclick = (e) => e.stopPropagation(); // clicking into the field isn't waving the bubble away
        inp.onkeydown = (e) => { if (e.key === "Escape") this.ui.hideBubble(); };
        void invoke<boolean>("menu_focus", { take: true }).then(() => { if (!kept) inp.focus(); }).catch(() => {});
      },
      onHide: () => void invoke("menu_focus", { take: false }).catch(() => {}),
      buttons: [{ label: "Hold it", primary: true, fn: () => keep() }, { label: "Never mind", fn: () => {} }],
    });
  }

  // ------------------------------------------------------------------ meetings

  /** Meetings coming up (calendar + hand-added), soonest first. */
  meetings(now = Date.now()): Upcoming[] {
    return upcoming(this.calendar.events, this.s.meetings, now);
  }

  /** The next meeting that hasn't started yet (or started in the last 5 minutes). */
  nextMeeting(now = Date.now()): Upcoming | null {
    return this.meetings(now).find((m) => m.at > now - 5 * 60_000) ?? null;
  }

  private joinButton(m: Upcoming, primary = true) {
    return m.url
      ? { label: "Join", primary, fn: () => void joinMeeting(m.url).then((ok) => { if (!ok) this.ui.say("Couldn't open the meeting link 😕", { ms: 3000 }); }) }
      : { label: "Open Teams", primary, fn: () => void invoke("shell_open", { target: "msteams:" }) };
  }

  private meetingTick(now: number) {
    for (const m of this.meetings(now)) {
      const mins = (m.at - now) / 60_000;
      if (mins > 6) break; // sorted: the rest are later
      const fire = (stage: string, cond: boolean, f: () => void) => {
        const k = `${m.id}:${stage}`;
        if (cond && !this.fired.has(k)) { this.fired.add(k); f(); }
      };
      fire("5", mins <= 5 && mins > 1.2, () => {
        chime();
        this.b.play("holdSign", { text: "5 min!", dur: 7 }, { force: true });
        this.ui.say(`📅 <b>${escHtml(m.title)}</b> starts in 5 minutes`, { html: true, key: `!meeting:${m.id}`, prio: PRIO.meeting, buttons: [this.joinButton(m), ...(this.s.place ? [{ label: "Hold my place", fn: () => this.askPlace() }] : []), { label: "OK", fn: () => {} }] });
      });
      fire("1", mins <= 1.2 && mins > 0, () => {
        chime();
        this.b.play("holdSign", { text: "1 min!", dur: 6 }, { force: true });
        this.ui.say(`📅 <b>${escHtml(m.title)}</b> in 1 minute!`, { html: true, ms: m.url ? 0 : 8000, key: `!meeting:${m.id}`, prio: PRIO.meeting, buttons: m.url ? [this.joinButton(m), { label: "OK", fn: () => {} }] : undefined });
      });
      fire("0", mins <= 0 && mins > -2, () => {
        if (this.presence.inCall) return; // already in it
        if (!m.url) { this.b.play("wave", { text: `"${m.title}" is starting now 🎬` }, { force: true }); return; }
        this.b.play("wave", undefined, { force: true });
        this.ui.say(`🎬 <b>${escHtml(m.title)}</b> is starting now`, { html: true, ms: 60_000, key: `!meeting:${m.id}`, prio: PRIO.meeting, buttons: [this.joinButton(m), { label: "Skip", fn: () => {} }] });
      });
    }
  }

  /** The bubble for the menu's "Next: …" entry: when, and Join. */
  showNextMeeting() {
    const m = this.nextMeeting();
    if (!m) { this.ui.say("No more meetings today 🎉", { ms: 2500 }); return; }
    const t = new Date(m.at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
    const mins = Math.round((m.at - Date.now()) / 60_000);
    const when = mins <= 0 ? "started" : mins < 60 ? `in ${mins} min` : `at ${t}`;
    this.ui.say(`📅 <b>${escHtml(m.title)}</b><br><small>${t} · ${when}</small>`, { html: true, ms: 0, prio: PRIO.you, once: true, buttons: [this.joinButton(m), { label: "OK", fn: () => {} }] });
  }

  // ------------------------------------------------------------------ focus

  /** length of the focus round now running (the state's `total` becomes the break's when it ends) */

  private onFocusPhase(next: string, prev: string) {
    if (next === "work" && this.noiseManual === false) this.noiseManual = null; // "off" lasts until the next round
    this.syncNoise();
    if (next === "work") {
      if (prev !== "work") this.guard.reset();
      chime("up");
      this.b.play("focus", undefined, { force: true });
      const task = this.focus.s.task;
      const esc = (t: string) => t.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
      // a meeting starts before this round ends: say so now, rather than at T-5
      const now = Date.now(), ends = now + this.focus.s.total;
      const clash = prev !== "work" ? this.meetings(now).find((m) => m.at > now && m.at < ends) : undefined;
      const note = clash ? `<br><small>📅 ${esc(clash.title)} at ${new Date(clash.at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}, ${Math.round((clash.at - now) / 60_000)} min in. I'll warn you 5 min before.</small>` : "";
      if (task) this.ui.say(`Focus: ${Math.round(this.focus.s.total / 60_000)} min on <b>${esc(task)}</b>. I'll keep quiet 🎧${note}`, { html: true, ms: note ? 6000 : 3500 });
      else this.ui.say(`Focus mode: ${Math.round(this.focus.s.total / 60_000)} min. I'll keep quiet 🎧${note}`, { html: true, ms: note ? 6000 : 3000 });
    } else if (next === "short" || next === "long") {
      chime("down");
      this.work.focusBreak(Date.now());
      // skipped early: the minutes you did count, but it's no finished round
      const { ms, whole } = this.focus.last;
      if (prev === "work" && whole) this.activity.count("focus");
      if (prev === "work" && ms >= 60_000) this.activity.task(this.focus.s.task ?? "", ms / 1000);
      this.b.mood.nudge(0.1);
      this.ui.setRing(true, 0, "", "break");
      const brk = () => this.b.play("breakTime", { text: next === "long" ? "Long break! Go for a walk 🚶" : "Break time! Stretch with me 🙆" }, { force: true });
      // a finished round earns a high five first, once you've finished your sentence (at most a minute late)
      this.atPause(() => {
        if (this.focus.s.phase !== next) return; // skipped or stopped meanwhile
        if (prev === "work" && whole) this.play.highFive("Round done! High five ✋").then(brk); else brk();
      }, 60_000);
    } else if (next === "idle" && (prev === "short" || prev === "long")) {
      chime("up");
      this.ui.setRing(false);
      this.voice.say("focus-again", "Break's over. Ready for another round?", {
        prio: PRIO.focus,
        buttons: [
          { label: "Start focus", primary: true, fn: () => { this.voice.engaged("focus-again"); this.focus.cmd("start"); } },
          { label: "Not now", fn: () => { this.voice.dismissed("focus-again"); } },
        ],
      });
    } else if (next === "idle") {
      this.ui.setRing(false);
      if (this.b.actionName === "focus") this.b.stop();
    }
  }

  // ------------------------------------------------------------------ Claude plan usage & loose ends

  /** Every scheduler tick: read the latest plan usage (a tiny local file) and the loose ends (every 30 min). */
  private devTick(now: number) {
    void invoke("claude_usage").then((raw) => {
      const u = parseUsage(raw);
      // older than a week: the status line was switched off or Claude Code isn't used any more
      this.usage = u && now - u.at < 7 * 24 * 3600_000 ? u : null;
      const n = usageNudge(this.usage, now, this.usageTold);
      if (n) this.sayUsage(n);
    }).catch(() => {});
    void invoke<{ installed: boolean }>("claude_usage_seen").then((d) => { this.usageOn = !!d?.installed; }).catch(() => {});
    // no real numbers: estimate from Claude Code's logs (once a minute; it only reads what's new)
    if (this.usageOn && !this.usageNow.five && now - this.estAt > 60_000) {
      this.estAt = now;
      void invoke<Estimate>("claude_usage_estimate").then((e) => { this.usageEst = e; }).catch(() => {});
    }
    if (this.s.looseEnds.on && this.presence.inHours && now - this.looseAt > 30 * 60_000) void this.checkLoose(false);
  }

  /** Plan usage as it stands now: what's too old to be true any more is left out. */
  get usageNow() { return standing(this.usage, Date.now()); }

  private sayUsage(n: NonNullable<UsageNudge>) {
    const now = Date.now();
    if (n.kind === "reset") { this.voice.auto("claude-reset", "Fresh Claude window, full tank again ⚡"); return; }
    const when = `${clock(n.resetsAt)} (in ${untilText(n.resetsAt, now)})`;
    if (n.kind === "almost") this.b.play("holdSign", { text: `${Math.round(n.pct)}%`, dur: 4 }, { force: true });
    this.voice.auto(`claude-${n.kind}`, n.kind === "almost"
      ? `Claude window almost used up: ${Math.round(n.pct)}%. It resets at ${when}.`
      : `You've used ${Math.round(n.pct)}% of your Claude window. It resets at ${when}.`);
  }

  /** Plan usage in a bubble (right-click → Claude plan). */
  showUsage() {
    const { five, week, cost, context } = this.usageNow, now = Date.now();
    const est = five ? null : liveEstimate(this.usageEst, now);
    if (!five && !week && cost == null && context == null && !est) {
      void this.explainNoUsage();
      return;
    }
    const line = (label: string, w: typeof five) => !w ? "" :
      `<div class="usage-row"><span>${label}</span><b>${Math.round(w.pct)}%</b></div><div class="usage-bar"><i style="width:${Math.min(100, w.pct)}%" class="${w.pct >= 95 ? "full" : w.pct >= 80 ? "high" : ""}"></i></div>` +
      (w.resetsAt ? `<small>resets ${w.resetsAt - now < 20 * 3600_000 ? `at ${clock(w.resetsAt)}, in ${untilText(w.resetsAt, now)}` : new Date(w.resetsAt).toLocaleDateString([], { weekday: "long" })}</small>` : "<small>fresh window</small>");
    const extra = [
      cost != null ? `<div class="usage-row"><span>This session</span><b>$${cost < 0.01 ? cost.toFixed(3) : cost.toFixed(2)}</b></div>` : "",
      context != null ? `<div class="usage-row"><span>Context window</span><b>${Math.round(context)}%</b></div><div class="usage-bar"><i style="width:${Math.min(100, context)}%" class="${context >= 95 ? "full" : context >= 80 ? "high" : ""}"></i></div>` : "",
    ].join("");
    if (est) { this.showEstimate(est, now, line("This week", week) + extra); return; }
    this.ui.say(`<div class="usage">${line("5-hour window", five)}${line("This week", week)}${extra}</div>`, { html: true, ms: 9000 });
  }

  /** The fallback in a bubble: when the window resets for sure, how busy it is compared with your own past. */
  private showEstimate(e: Estimate, now: number, known: string) {
    const bar = e.pct == null ? "" :
      `<div class="usage-row"><span>vs your busiest window this week</span><b>${Math.round(e.pct)}%</b></div><div class="usage-bar"><i style="width:${Math.min(100, e.pct)}%" class="${e.pct >= 95 ? "full" : e.pct >= 80 ? "high" : ""}"></i></div>`;
    this.ui.say(`<div class="usage"><div class="usage-row"><span>5-hour window</span><b>resets ${clock(e.resets_at)}</b></div><small>started ${clock(e.started_at)} · ${untilText(e.resets_at, now)} to go</small>${bar}<small>Estimated from your Claude Code history: your plan's exact limit is only shared with Claude Code in a terminal.</small>${known}</div>`, { html: true, ms: 10_000 });
  }

  /** The window in the menu: real numbers, or the estimate. */
  get usageLabel(): string | null {
    const { five, cost, context } = this.usageNow;
    if (five) return `Claude plan · ${Math.round(five.pct)}% used`;
    if (context != null) return `Claude context · ${Math.round(context)}%`;
    if (cost != null) return `Claude session · $${cost < 0.01 ? cost.toFixed(3) : cost.toFixed(2)}`;
    const est = liveEstimate(this.usageEst, Date.now());
    if (est) return `Claude window · resets ${clock(est.resets_at)}`;
    return this.usageOn ? "Claude plan…" : null;
  }

  /** No numbers yet: say why, from what the status line has (or hasn't) seen. */
  private async explainNoUsage() {
    const d = await invoke<{ installed: boolean; seen: { at: number; limits: boolean } | null }>("claude_usage_seen").catch(() => null);
    const say = (t: string) => this.ui.say(t, { html: true, ms: 7000 });
    if (!d?.installed) return say("Plan usage is off. Turn it on in Settings → Claude Code.");
    if (!d.seen) return say("No plan usage yet: Claude Code hasn't shown its status line.<br><small>The status line (where plan usage comes from) shows in Claude Code in a terminal. The VS Code panel doesn't seem to run it.</small>");
    if (!d.seen.limits) return say("Claude Code ran the status line but sent no plan limits.<br><small>It only sends them on Pro, Max and Ultra plans, after the first reply in a session.</small>");
    return say("No recent plan usage. It shows after your next message to Claude Code in a terminal.");
  }

  /** Repos with uncommitted or unpushed work. `show`: tell you about them (wrap-up, or you asked). */
  async checkLoose(show: boolean, asked = false) {
    this.looseAt = Date.now();
    this.loose = await invoke<Repo[]>("loose_ends", { folders: this.s.looseEnds.folders }).catch(() => [] as Repo[]);
    if (show) this.showLoose(asked);
  }

  showLoose(asked: boolean) {
    const esc = (t: string) => t.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
    if (!this.loose.length) {
      if (asked) this.ui.say("No loose ends: everything's committed and pushed ✨", { ms: 3000 });
      return;
    }
    const rows = this.loose.slice(0, 5).map((r, i) =>
      `<div class="shelf-row" data-i="${i}" title="${esc(r.path)}">${icon("folder", "i ie ie-folder")}<span>${esc(r.name)}<em>${esc(looseText(r))}</em></span></div>`).join("");
    const more = this.loose.length > 5 ? `<small>and ${this.loose.length - 5} more</small>` : "";
    if (!asked) this.b.play("holdSign", { text: "Loose ends?", dur: 4 }, { force: true });
    const list = [...this.loose];
    this.ui.say(`<div class="shelf"><small>${asked ? "Work that's only on this PC" : "Before you go: work that's only on this PC"} · click to open</small>${rows}${more}</div>`, {
      html: true, ms: 0, key: "loose",
      // you asked: now; at wrap-up time: like any other heads-up
      prio: asked ? PRIO.you : PRIO.normal, once: asked,
      // wired each time it's on screen (it may wait its turn)
      onShow: (el) => el.querySelectorAll<HTMLElement>(".shelf-row").forEach((row) => row.addEventListener("click", (e) => {
        e.stopPropagation();
        void invoke<boolean>("shell_open", { target: list[+row.dataset.i!].path });
      })),
      buttons: [
        { label: "Got it", primary: true, fn: () => {} },
        ...(asked ? [] : [{ label: "Remind me in 30 min", fn: () => { setTimeout(() => void this.checkLoose(true), 30 * 60_000); } }]),
      ],
    });
  }

  // ------------------------------------------------------------------ dancing to music

  /** Dancing is on, music is playing, and nothing more important is going on. */
  private get canDance() {
    return this.s.dance && !still() && this.b.musicOn && !this.presence.inCall && !this.presence.locked && !this.away
      && !this.focus.working && this.voice.mode !== "quiet" && this.userVisible && !this.hiddenByFullscreen;
  }
  /** ...and there's a beat to dance to. */
  get mayDance() { return this.canDance && rhythm.grooving(); }

  /** Listen for the beat only while he could dance (never in a call: that audio is nobody's business),
   *  and start dancing as soon as the beat's found instead of waiting for the current idle bit to end. */
  syncDance() {
    rhythm.listen(this.canDance);
    if (this.mayDance && this.b.priority < 2 && (this.b.actionName === "music" || this.b.actionName === "idle" || this.b.actionName === "lookAround" || this.b.actionName === "sit")) this.b.stop();
  }

  // ------------------------------------------------------------------ meeting hush

  /** On each presence tick (~5 s): hush at the start of a call, re-check every ~15 s for apps
   *  that start mid-call, give everything back when it ends or hush is switched off. Silent: it's a call. */
  /** "Not during this call": give everything back now and leave it until the call ends. */
  hushSkipped = false;
  skipHush(skip: boolean) {
    this.hushSkipped = skip;
    if (skip && this.hushOn) { this.hushOn = false; this.hushed = []; invoke("hush_release").catch(() => {}); }
    else if (!skip) { this.hushTick = 0; this.syncHush(this.presence.inCall); }
  }

  private syncHush(inCall: boolean) {
    if (!inCall) this.hushSkipped = false; // the next call starts fresh
    if (inCall && this.s.hush.on && !this.hushSkipped) {
      if (this.hushOn && ++this.hushTick % 3 !== 0) return;
      this.hushOn = true;
      invoke<string[]>("hush_apply", { list: this.s.hush.list }).then((n) => { this.hushed = n; }).catch(() => {});
    } else if (this.hushOn) {
      this.hushOn = false;
      this.hushed = [];
      invoke("hush_release").catch(() => {});
    }
  }

  /** Run `fn` once you stop typing for a moment, or after `maxMs` whatever happens. */
  private atPause(fn: () => void, maxMs: number) {
    const t0 = Date.now();
    const check = () => {
      if (!this.workNow?.f.typingNow || Date.now() - t0 >= maxMs) fn(); else setTimeout(check, 500);
    };
    check();
  }

  /** Focus round ending soon: a heads-up in the last 90 s (at a pause in your typing, or at 25 s
   *  left regardless), with +5 min in case you're in the middle of something. Once a round. */
  private breakHeadsUp(st: FocusState) {
    if (st.phase !== "work" || st.paused || st.total < 10 * 60_000 || st.remaining > 90_000 || st.remaining < 5_000) return;
    if (this.headsUpFor === st.endsAt || this.voice.mode === "quiet" || this.presence.inCall) return;
    if (this.workNow?.f.typingNow && st.remaining > 25_000) return;
    this.headsUpFor = st.endsAt;
    const left = st.remaining > 50_000 ? "about a minute" : "a few seconds";
    this.voice.say("focus-heads-up", `Break in ${left}. Finish your thought ✍️`, {
      ms: 9000, prio: PRIO.focus, once: true,
      buttons: [
        { label: "+5 min", primary: true, fn: () => { this.focus.cmd("extend", 5); this.headsUpFor = this.focus.s.endsAt; this.ui.say("5 more minutes ⏳", { ms: 1800 }); } },
        { label: "OK", fn: () => {} },
      ],
    });
  }

  // ------------------------------------------------------------------ pause music for calls

  /** On each presence tick: pause what's playing when a call starts; play it again once the call
   *  has been over for two ticks (~10 s), so a call app briefly letting go of the mic doesn't
   *  start the music mid-call. Silent either way. */
  private syncCallPause(inCall: boolean) {
    if (inCall) {
      this.callOverTicks = 0;
      if (this.callPauseOn || !this.s.callPause) return;
      this.callPauseOn = true;
      invoke<string[]>("media_pause_for_call").then((n) => { this.callPaused = n; }).catch(() => {});
    } else if (this.callPauseOn && ++this.callOverTicks >= 2) {
      this.callPauseOn = false;
      this.callPaused = [];
      invoke("media_resume_after_call").catch(() => {});
    }
  }

  /** "Play it now" from the menu: resume during the call; it won't be paused again this call. */
  resumeCallMusic() {
    this.callPaused = [];
    invoke("media_resume_after_call").catch(() => {});
  }

  // ------------------------------------------------------------------ background noise

  /** Plays when you switched it on from the menu, or during focus rounds if that's on in Settings.
   *  Never during calls, while the PC is locked, or once you've been away a while. */
  syncNoise() {
    const N = this.s.noise;
    const want = this.noiseManual ?? (N.inFocus && this.focus.working);
    const gone = this.presence.inCall || this.presence.locked || (this.away && Date.now() - this.lastReal > 15 * 60_000);
    if (want && !gone) this.noise.play(N.sound, N.volume);
    else if (this.noise.playing) this.noise.stop();
  }

  /** Menu switch: on if it's off, off if it's on (automatic focus noise stays off until the next round). */
  toggleNoise() {
    this.noiseManual = !this.noise.playing;
    this.syncNoise();
    if (this.noiseManual && !this.noise.playing && (this.presence.inCall || this.presence.locked)) this.ui.say("After your call 🤫", { ms: 2000 });
  }

  // ------------------------------------------------------------------ focus guard

  /** Called on every app switch and every second (cheap: a few string checks). */
  private checkGuard(now = Date.now()) {
    const f = this.fg;
    const hit = f && this.s.guard.on ? distraction(f.exe, f.title, appName(f.exe), this.s.guard.list) : null;
    if (f && !hit) {
      // somewhere to come back to: a real window, not the taskbar or the Alt+Tab switcher passing by
      if (f.title && !/^(task switching|task view|search|start)$/i.test(f.title)) this.guardBack = f.id;
      // you went back by yourself: the nudge has done its job
      if (this.ui.currentKey === "guard" && this.ui.bubbleVisible) this.ui.hideBubble();
    }
    const focusing = this.focus.working && !this.away && !this.presence.inCall && !this.presence.locked && this.voice.mode !== "quiet";
    const what = this.guard.check(hit, now, focusing);
    if (what) this.nudgeFocus(what);
  }

  private nudgeFocus(what: string) {
    const esc = (t: string) => t.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
    const left = Math.max(1, Math.round((this.focus.s.endsAt - Date.now()) / 60_000));
    const task = this.focus.s.task;
    const on = task ? ` on <b>${esc(task)}</b>` : "";
    this.b.play("holdSign", { text: "Focus!", dur: 4 }, { force: true });
    this.ui.say(pick([
      `Psst… <b>${esc(what)}</b>? ${left} min left${on} 🎧`,
      `<b>${esc(what)}</b> will still be there at the break.<br><small>${left} min to go${on}</small>`,
      `Hey, focus round! ${left} min left${on}.<br><small>${esc(what)} can wait 🙂</small>`,
    ]), {
      html: true, ms: 0, key: "guard", prio: PRIO.focus, once: true,
      buttons: [
        { label: "Back to work", primary: true, fn: () => this.backToWork() },
        { label: "5 more min", fn: () => this.guard.snooze(what, 5 * 60_000, Date.now()) },
        { label: "End focus", fn: () => this.focus.cmd("stop") },
      ],
    });
  }

  private backToWork() {
    const id = this.guardBack;
    const fallback = () => this.ui.say("Switch back whenever you're ready 💪", { ms: 2500 });
    if (!id) return fallback();
    invoke<boolean>("window_focus", { id }).then((ok) => { if (!ok) fallback(); }).catch(fallback);
  }

  // ------------------------------------------------------------------ weather

  async refreshWeather() {
    const w = this.s.weather;
    if (w.lat == null || w.lon == null) return null;
    if (this.weather && Date.now() - this.weather.at < 25 * 60_000) return this.weather;
    this.weather = await fetchWeather(w.lat, w.lon, w.unit);
    return this.weather;
  }

  // ------------------------------------------------------------------ your day: standup + comic

  offerStandup() {
    const prev = this.activity.previous();
    if (!prev) return;
    const text = standup(prev, this.isYesterday(prev.day) ? "Yesterday" : "Last time");
    this.b.play("holdNote", { text: "Standup notes ✓" }, { force: true });
    setTimeout(() => this.voice.say("standup", "I wrote your standup notes from yesterday 📝", {
      prio: PRIO.low,
      buttons: [
        { label: "Copy", primary: true, fn: () => { invoke("clip_set", { text }).then(() => this.ui.say("Copied! Paste away 📋", { ms: 2000 }), () => this.ui.say("Another app is using the clipboard. They're in My day too", { ms: 4000 })); } },
        { label: "Show", fn: () => invoke("open_panel", { tab: "day" }) },
      ],
    }), 1200);
  }

  offerComic() {
    this.b.play("doodle", undefined, { force: true });
    setTimeout(() => this.voice.say("comic", "I drew a comic of your day ✏️", {
      prio: PRIO.low,
      buttons: [
        { label: "Show me", primary: true, fn: () => invoke("open_panel", { tab: "day" }) },
        { label: "Later", fn: () => {} },
      ],
    }), 2600);
  }

  private isYesterday(day: string) {
    const y = new Date(); y.setDate(y.getDate() - 1);
    return day === `${y.getFullYear()}-${String(y.getMonth() + 1).padStart(2, "0")}-${String(y.getDate()).padStart(2, "0")}`;
  }

  // ------------------------------------------------------------------ Hacker News

  private storyHtml(st: Story, head: string) {
    const e = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]!));
    return `<div class="nw-h">${icon("news", "i ie")}<span>${e(head)}</span></div>`
      + `<div class="nw-t">${e(st.title)}</div>`
      + `<div class="nw-m">${icon("arrowUp", "i ie")}${st.score} · ${st.comments} comments · ${ago(st.time)}${st.domain ? " · " + e(st.domain) : ""}</div>`;
  }
  private storyButtons(st: Story) {
    const open = (u: string) => () => { invoke("shell_open", { target: u }).catch(() => {}); this.b.mood.nudge(0.03); };
    return [{ label: "Read", primary: true, fn: open(st.url) }, { label: "Comments", fn: open(hnThread(st.id)) }];
  }

  /** Background check: tell you about at most one story, within the bubble budget. */
  async checkNews() {
    let items: Story[];
    try { items = await fetchNews(this.s.news.feed); } catch { return; }
    const seen = this.mem.m.newsSeen;
    for (const k in seen) if (Date.now() - seen[k] > 3 * 86_400_000) delete seen[k];
    const big = pickStory(items, seen, this.s.news);
    const st = big ?? randomStory(items, seen);
    if (!st || !this.calm || this.focus.working || this.b.priority >= 1) return;
    if (!this.voice.allow("news")) return; // over budget → try again next round
    seen[st.id] = Date.now(); this.mem.save(); this.activity.count("news");
    const kw = matches(st.title, this.s.news.keywords);
    // the bubble pops exactly when he lowers the paper to tell you
    this.b.play("news", { onPeek: () => this.voice.say("news", this.storyHtml(st, kw ? `About ${kw} on Hacker News` : big ? "Big on Hacker News" : pick(["Spotted on Hacker News", "Fun read from HN", "Hacker News is talking about"])),
      { html: true, ms: 20_000, prio: PRIO.low, once: true, buttons: this.storyButtons(st) }) }, { force: true });
  }

  /** You asked: buddy reads the paper, then you can flip through stories in the bubble. */
  async showNews() {
    let peeked = false, loaded = false;
    this.b.play("news", { onPeek: () => { peeked = true; if (loaded) this.browseNews(); } }, { force: true });
    try { this.newsList = await fetchNews(this.s.news.feed); } catch { this.newsList = []; }
    if (!this.newsList.length) { this.ui.say("Couldn't reach Hacker News 😕", { ms: 3000 }); return; }
    this.newsIdx = 0; loaded = true;
    if (peeked || this.b.actionName !== "news") this.browseNews(); // slow network, or he got interrupted
  }
  private browseNews() {
    const n = this.newsList.length;
    const st = this.newsList[this.newsIdx % n];
    this.mem.m.newsSeen[st.id] = Date.now();
    const feed = { top: "Top", best: "Best", show: "Show HN", ask: "Ask HN", new: "Newest" }[this.s.news.feed];
    const next = { label: "Next ›", fn: () => { this.newsIdx++; this.b.pose.pupilX = 0.8; this.browseNews(); } };
    this.ui.say(this.storyHtml(st, `${feed} on HN · ${(this.newsIdx % n) + 1}/${n}`), { html: true, ms: 45_000, key: "!news", prio: PRIO.you, once: true, buttons: [...this.storyButtons(st), next] });
  }

  async showWeather() {
    if (this.s.weather.lat == null) {
      this.ui.say("Tell me your city in Settings and I'll check the weather ⛅", {
        prio: PRIO.you, once: true,
        buttons: [{ label: "Settings", primary: true, fn: () => invoke("open_panel", { tab: "settings" }) }],
      });
      return;
    }
    this.weather = null;
    const w = await this.refreshWeather();
    if (!w) return this.ui.say("Couldn't reach the weather service 😕");
    this.b.play("weather", { kind: w.kind, text: `${this.s.weather.city}: ${weatherText(w, this.s.weather.unit)}` }, { force: true });
  }

  /** Make the OS window and the animation loop match the *current* wanted state. Serialised, so
   *  a quick hide→show can't finish out of order and leave him visible but frozen mid-duck. */
  private syncing: Promise<void> = Promise.resolve();
  userVisible = true; // tray / menu "Hide buddy"
  syncWindow() {
    this.syncing = this.syncing.then(async () => {
      const { getCurrentWindow } = await import("@tauri-apps/api/window");
      const hide = this.hiddenByFullscreen || !this.userVisible;
      if (hide) await getCurrentWindow().hide(); else if (this.userVisible) await getCurrentWindow().show();
      this.b.setHidden(hide || this.presence.locked);
    }).catch(() => {});
    return this.syncing;
  }
}

void CX;
