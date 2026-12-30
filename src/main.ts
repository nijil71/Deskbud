// Buddy window entry: builds the character, wires Rust events and mouse interactions.
import "./style.css";
import { invoke } from "@tauri-apps/api/core";
import { still } from "./shared/stillness";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Buddy } from "./buddy/buddy";
import { registerCore } from "./buddy/anims/core";
import { registerLife } from "./buddy/anims/life";
import { registerWork } from "./buddy/anims/work";
import { registerPlay } from "./buddy/anims/play";
import { registerDance } from "./buddy/anims/dance";
import { registerClaude } from "./buddy/anims/claude";
import { registerCrazy, STUNTS } from "./buddy/anims/crazy";
import { registerDesk } from "./buddy/anims/desk";
import { registerPlace } from "./buddy/anims/place";
import { wireDesk } from "./ui/deskwatch";
import { Helpers } from "./ui/helpers";
import { AttentionHud } from "./ui/attention";
import { rhythm } from "./services/rhythm";
import { offerDownload, setupDrop } from "./ui/drop";
import { Shelf } from "./ui/shelf";
import { isVideoLink } from "./shared/links";
import { describe as describeClip, type Insight } from "./services/insight";
import { checkForUpdate, startUpdateChecks, updateWaiting } from "./services/update";
import { setupClaude, countLabel, fmtDur, goToSession, ACT_WORDS, type ClaudeWatcher } from "./services/claude";
import { setupInbox } from "./services/inbox";
import { setupPhone, phoneLinked } from "./services/phone";
import { GitHubWatch } from "./services/ghwatch";
import { alertText, type GhAlert } from "./services/github";
import { devServers, portName, portQuery, type Listener } from "./services/ports";
import { HELP } from "./shared/help";
import { isSum, launchIcon, launchRows, launchSub, menuFits, type LaunchFrom, type LaunchRow } from "./shared/launch";
import { AppUpdateWatch, appName, type AppUpdate } from "./services/appupdates";
import { lineAt, parseLrc, pickLyrics, searchQuery, type Lyric } from "./services/lyrics";
import { addHeard, hoursText, hoursAllowed, recentLevel, LOUD_DB, SAFE_DB, EMPTY as HEAR_EMPTY, type HearState, type Warn } from "./services/hearing";
import { icon } from "./shared/icons";
import { chime } from "./services/focus";
import { NOISE_KINDS } from "./services/noise";
import { menuShows, menuPlace, splitMenu, type MenuItemId } from "./shared/menu";
import { magneticSnapPoint } from "./shared/polish";
import { flushBeforeQuit, loadSession, onBeforeQuit, saveSession } from "./services/session";
import { ocrSnip } from "./ui/ocr";
import { Quests } from "./ui/quests";
import { Tips } from "./services/tips";
import { forgetHistory } from "./services/activity";
import { Brain, type Presence, type SysStats, type Fg, type Media } from "./buddy/brain";
import { Voice } from "./buddy/voice";
import { Remember } from "./buddy/memory";
import { Overlay, PRIO, type FindRow, type MenuModel, type MenuAct } from "./ui/overlay";
import { W, H, CX, GROUND } from "./buddy/rig";
import { greetWord } from "./shared/shift";
import { HOTKEYS, keysOf, takenKeys, takenLine, type HotkeyId } from "./shared/hotkeys";
import { topLine } from "./ui/topline";
import { joinMeeting } from "./services/calendar";
import { repairPlan, movingOnPurpose } from "./buddy/repair";
import { loadSettings, onSettings, patchSettings, today, type Settings } from "./shared/settings";
import { refreshCustomSkins, resolveSkin, resolveSkinId } from "./shared/skins";
import { applyLookVars, normalizeLook } from "./shared/look";
import { findCharacter, refreshCustomCharacters, resolveCharacterId } from "./shared/characters";

const win = getCurrentWindow();
const stage = document.getElementById("stage")!;
const buddy = new Buddy(stage);
registerCore(buddy);
registerLife(buddy);
registerWork(buddy);
registerPlay(buddy);
registerDance(buddy);
registerClaude(buddy);
registerCrazy(buddy);
registerDesk(buddy);
registerPlace(buddy);
const ui = new Overlay(stage, buddy);
/** a little helper beside him for each Claude Code session he isn't acting out himself */
const helpers = new Helpers(stage, ui);
const attention = new AttentionHud(stage, ui, buddy, {
  openAgents: () => openPanel("agents"),
  here: () => !brain.presence.locked && (brain.presence.youIdleMs ?? brain.presence.idleMs) < 60_000,
});
// actions speak through here: reactions may be silenced, and carry their suggestion key
buddy.say = (text, opts = {}) => {
  if (buddy.silent) return;
  ui.say(text, { ...opts, key: opts.key ?? buddy.sayKey });
};

let settings: Settings;
/** The video link you last copied (cleared when you copy anything else). */
let copiedVideo = "";
/** files the buddy is holding for you (drop → "Hold it", then drag them out of his bubble) */
const shelf = new Shelf(buddy, ui);
shelf.onChange = () => ui.refreshMenu();
const offeredLinks = new Set<string>();
let brain: Brain;
let voice: Voice;
let claude: ClaudeWatcher | null = null;
let inbox: Awaited<ReturnType<typeof setupInbox>> | null = null;
let tips: Tips | null = null;
let github: GitHubWatch | null = null;
let updates: AppUpdateWatch | null = null;
/** dev servers running now (right-click → Dev servers), refreshed every 30 s while that entry is on */
let devPorts: Listener[] = [];
const mem = new Remember();
/** first steps after the welcome window: right-click him, drop a file, rub his head (ui/quests.ts) */
const quests = new Quests(buddy, ui, () => settings);

// ------------------------------------------------------------------ appearance

function applyLook(s: Settings) {
  const skin = resolveSkin(s.skin);
  const look = normalizeLook(s.look);
  applyLookVars(document.documentElement, skin.id, look);
  buddy.setSkinLayers(skin.layers);
  buddy.setLook(look);
  const pack = findCharacter(resolveCharacterId(s.character)) ?? null;
  buddy.setCharacter(pack);
  document.documentElement.classList.toggle("no-outline", !s.outline);
  const acc = s.accessory;
  buddy.hat = acc === "auto" || acc === "none" ? "" : acc;
  const w = buddy.world;
  if (w.size !== s.size || w.stageMode !== s.smoothMove) {
    w.size = s.size;
    w.stageMode = s.smoothMove;
    placeStage();
    w.applyPosition(true); // resizes the window to fit (his box, or his monitor)
  }
}

// The buddy's box inside the window: at 0,0 when the window hugs him, anywhere on the monitor
// with smooth movement. Fractional px are fine (that's the point): translate3d keeps it on the GPU.
let stageX = 0, stageY = 0;
function placeStage() {
  stage.style.transform = `translate3d(${stageX}px, ${stageY}px, 0) scale(${buddy.world.size})`;
}
buddy.world.onStageOffset = (x, y) => { stageX = x; stageY = y; placeStage(); };
buddy.world.onWindowSwitch = (busy) => { stage.style.visibility = busy ? "hidden" : ""; };

function pushKeepalive(s: Settings) {
  invoke("set_keepalive", { cfg: s.keep }).catch(() => {});
}

// ------------------------------------------------------------------ pointer interactions

let down: { x: number; y: number; t: number; offX: number; offY: number; sx: number; sy: number; lx: number; ly: number } | null = null;
let dragSamples: { x: number; y: number; t: number }[] = [];
/** Shaking him while you drag: side-to-side swings (direction changes of 30+ px) in the last 1.5 s.
 *  Enough of them and he comes down with the zoomies. */
let shake = { dir: 0, from: 0, swings: [] as number[] }, shaken = false;
let clickTimer = 0;
let petDist = 0, petLast = { x: 0, y: 0 }, petDecay = 0;

const svg = buddy.rig.svg;

svg.addEventListener("pointerdown", async (e) => {
  if (e.button !== 0) return;
  ui.closeMenu();
  svg.setPointerCapture(e.pointerId);
  // where on his body you pressed (rig px) → which part reacts
  const r = svg.getBoundingClientRect(), sc = r.width / W;
  const d = { x: 0, y: 0, t: performance.now(), offX: NaN, offY: NaN, sx: e.screenX, sy: e.screenY, lx: (e.clientX - r.left) / sc, ly: (e.clientY - r.top) / sc };
  down = d;
  const [cx, cy] = await invoke<[number, number]>("get_cursor");
  Object.assign(d, { x: cx, y: cy, offX: buddy.world.fx - cx, offY: buddy.world.fy - cy });
  // released while we waited (a quick click on a busy PC): don't lock the screen after the fact
  if (down === d) buddy.syncHitbox([], true);
});

// Windows can take the press away without a pointerup: a popup stealing focus, Alt+Tab, Win+L,
// touch or pen gestures. Without this, `down` stayed set and his window, which covers his whole
// screen, kept catching every click there.
function cancelPress() {
  if (!down && !buddy.dragging) return;
  down = null;
  if (buddy.dragging) {
    buddy.dragging = false;
    buddy.world.launch(0, 0);
    buddy.play("airborne", undefined, { force: true });
  }
  buddy.syncHitbox(ui.interactiveRects(), ui.menuOpen);
}
svg.addEventListener("pointercancel", cancelPress);
svg.addEventListener("lostpointercapture", () => { if (down) cancelPress(); });

svg.addEventListener("pointermove", (e) => {
  if (down) {
    if (!buddy.dragging && Math.hypot(e.screenX - down.sx, e.screenY - down.sy) > 5) startDrag();
    return;
  }
  // petting: rubbing the head with the cursor
  const r = svg.getBoundingClientRect();
  const sc = r.width / W;
  const hx = (e.clientX - r.left) / sc, hy = (e.clientY - r.top) / sc;
  const hc = buddy.headPos();
  if (Math.abs(hx - hc.x) < 75 && Math.abs(hy - hc.y) < 90) {
    petDist += Math.hypot(hx - petLast.x, hy - petLast.y);
    petDecay = performance.now();
    if (petDist > 520 && buddy.priority < 4) { petDist = 0; buddy.play("pet"); brain?.onPet(); quests.mark("pet"); }
  }
  petLast = { x: hx, y: hy };
  if (performance.now() - petDecay > 900) petDist = 0;
});

function startDrag() {
  if (buddy.dragging || !down) return;
  buddy.dragging = true;
  dragSamples = [];
  shake = { dir: 0, from: buddy.world.fx, swings: [] };
  ui.hideBubble();
  buddy.world.surface = { kind: "air" };
  buddy.play("dragged", undefined, { force: true });
}

svg.addEventListener("pointerup", (e) => {
  const wasDown = down;
  down = null; // before releasing: lostpointercapture must see a finished press, not a cancelled one
  svg.releasePointerCapture(e.pointerId);
  if (buddy.dragging) {
    buddy.dragging = false;
    // throw velocity from the last ~80ms of samples
    const now = performance.now();
    const recent = dragSamples.filter((s) => now - s.t < 90);
    let vx = 0, vy = 0;
    if (recent.length >= 2) {
      const a = recent[0], z = recent[recent.length - 1];
      const dt = Math.max(16, z.t - a.t) / 1000;
      vx = (z.x - a.x) / dt; vy = (z.y - a.y) / dt;
    }
    const max = 3200 * buddy.world.scale;
    vx = Math.max(-max, Math.min(max, vx)); vy = Math.max(-max, Math.min(max, vy));
    buddy.world.launch(vx, vy);
    buddy.play("airborne", undefined, { force: true });
    return;
  }
  if (!wasDown) return;
  // click vs double-click
  if (clickTimer) {
    clearTimeout(clickTimer); clickTimer = 0;
    if (buddy.actionName === "sleep") buddy.play("wakeUp", undefined, { force: true });
    else { buddy.play("wave", { text: greeting() }, { force: true }); brain?.onWave(); }
  } else {
    clickTimer = window.setTimeout(() => {
      clickTimer = 0;
      if (buddy.actionName === "sleep") { buddy.play("wakeUp", undefined, { force: true }); return; }
      if (ui.bubbleVisible && !ui.asks) { ui.hideBubble(); return; }
      brain?.play.touch(wasDown.lx, wasDown.ly); // hair boings, glasses get pushed up, belly giggles…
    }, 260);
  }
});

svg.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  // right-click again = close (the pointerdown just before this may already have closed it)
  if (ui.menuOpen || performance.now() - ui.menuClosedAt < 300) { ui.closeMenu(); return; }
  const r = stage.getBoundingClientRect(), sc = r.width / W || 1;
  openMenu({ x: (e.clientX - r.left) / sc, y: (e.clientY - r.top) / sc });
});
function openMenu(at?: { x: number; y: number }) {
  menuMore = alertsMore = false; // the menu opens short each time
  found.armed = ""; found.answer = { q: "", text: "" }; found.told.open = "";
  ui.openMenu(menuModel, at);
  quests.mark("menu");
  invoke<[boolean, string | null, boolean]>("typed_state").then((t) => {
    if (!t) return;
    found.told = { on: t[0], open: t[1] ?? "", low: t[2] };
    if (t[0] || t[1]) ui.refreshMenu();
  }).catch(() => {});
}
/** The shortcut, or "Answer" on a question he asked about something you typed: the menu, ready to type in. */
function openAsk() {
  if (ui.menuOpen) { ui.closeMenu(); return; }
  if (buddy.hidden) { openPanel("launcher"); return; }
  openMenu();
}
window.addEventListener("open-ask", openAsk);
document.addEventListener("contextmenu", (e) => e.preventDefault());

// closing a bubble only closes it. "Don't show these" (behind its ···) is the one thing that stops a kind
ui.canMute = (key) => !!voice?.canMute(key);
ui.onMute = (key) => { voice.mute(key); ui.fold("check", "You won't see these. Settings → Buddy brings them back"); };
ui.onUse = (key) => voice?.engaged(key);
buddy.count = (left, secs) => { if (!brain?.focus.running) ui.setRing(left !== null, left ?? 0, left === null ? "" : String(Math.ceil(left * secs)), "break"); };

function greeting() {
  return `${greetWord()}! 👋`;
}

const mmss = (ms: number) => { const s = Math.max(0, Math.round(ms / 1000)); return `${(s / 60) | 0}:${String(s % 60).padStart(2, "0")}`; };

/** Which keys to take (src-tauri/src/hotkeys.rs); only sent when they changed. The AI helpers' are taken
 *  only while each helper is on, which Rust knows. */
let hotkeysSent = "";
function pushHotkeys(s: Settings) {
  const on: Record<string, boolean> = { launcher: s.launcherHotkey, mic: s.micHotkey, pin: s.pinHotkey, paste: s.plainPaste, answer: s.answerHotkey };
  const keys = Object.fromEntries(HOTKEYS.map((h) => [h.id, (on[h.id] ?? true) ? s.hotkeys[h.id] : ""]));
  const sent = JSON.stringify(keys);
  if (sent === hotkeysSent) return;
  hotkeysSent = sent;
  invoke("hotkeys_set", { keys }).catch((e) => console.warn("hotkeys:", e));
}

const HK_TOLD = "deskbud.hotkeysTold";
/** Another app took one of his shortcuts first: pressing it does something else, and nothing here would say
 *  why. Told once for the same keys, when there's a calm moment. */
async function tellTaken() {
  const all = await invoke<{ id: HotkeyId; state: string }[] | null>("hotkeys_status").catch(() => null);
  const keys = takenKeys(all, keysOf), sig = keys.join(" ");
  if (!sig || localStorage.getItem(HK_TOLD) === sig || ui.bubbleVisible || ui.menuOpen || buddy.hidden || brain.presence.locked || !voice.offer("hotkeys-taken")) return;
  localStorage.setItem(HK_TOLD, sig);
  ui.say(takenLine(keys), { key: "hotkeys-taken", buttons: [{ label: "Change it", primary: true, fn: () => openPanel("settings:keys") }] });
}

/** What the right-click menu shows right now. Re-run on every settings change while it's open. */
function menuModel(): MenuModel {
  const f = brain.focus;
  // Every action reports failures in a bubble instead of failing silently.
  const oops = (what: string) => (e: unknown) => { console.error(what, e); ui.say(`Couldn't ${what} 😕`, { ms: 3000 }); };
  const panel = (tab: string) => () => invoke("open_panel", { tab }).catch(oops(`open ${tab}`));
  const keepOn = settings.keep.enabled;
  const shushed = voice.shushed;
  const asleep = buddy.actionName === "sleep";
  const snip = () => buddy.play("camera", {
    // (without kept snips it's just the screenshot, as Windows takes it)
    then: () => !settings.keepSnips ? invoke<boolean>("shell_open", { target: "ms-screenclip:" })
      .then((ok) => { if (!ok) oops("open the snipping tool")(null); }).catch(oops("open the snipping tool"))
      : invoke<{ id: string }>("capture_snip")
      .then((c) => invoke("open_studio", { id: c.id }))
      .catch((e) => { if (!/No snip taken/.test(String(e))) oops("open the snipping tool")(e); }),
  }, { force: true });
  const until = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

  // the one thing worth knowing now, with its button; a meeting shown here isn't repeated below
  const nm = brain.nextMeeting();
  const top = topLine({
    focus: f.running ? { work: f.s.phase === "work", paused: f.s.paused, left: mmss(f.s.paused ? f.s.remaining : f.s.endsAt - Date.now()) } : null,
    inCall: voice.inCall, micMuted,
    meeting: nm ? { title: nm.title, mins: Math.round((nm.at - Date.now()) / 60_000), at: until(nm.at), today: new Date(nm.at).toDateString() === new Date().toDateString() } : null,
    quiet: shushed ? until(settings.shhUntil) + (new Date(settings.shhUntil).toDateString() === new Date().toDateString() ? "" : " tomorrow") : settings.mode === "quiet" ? "" : null,
    calendar: hasCalendar(), green: keepOn,
    greeting: settings.userName ? `${greetWord()}, ${settings.userName}` : greetWord(),
  });
  const topAct: MenuAct | undefined = top.about === "focus" ? { label: "Stop", icon: "stop", fn: () => f.cmd("stop") }
    : top.about !== "meeting" ? undefined
    : nm!.url ? { label: "Join", icon: "external", fn: () => void joinMeeting(nm!.url).then((ok) => { if (!ok) oops("open the meeting link")(null); }) }
    : { label: "Details", icon: "calendar", fn: () => brain.showNextMeeting() };

  // quiet: for an hour, until the morning, or until you say
  const morning = new Date();
  if (morning.getHours() >= 5) morning.setDate(morning.getDate() + 1); // past midnight, "tomorrow" is after you've slept
  morning.setHours(0, settings.keep.startMin, 0, 0);
  const quietTill = (ms: number) => patchSettings((s) => { if (s.mode === "quiet") s.mode = s.modeBefore ?? "work"; s.shhUntil = ms; }).catch(oops("change quiet time"));

  // meeting hush: only during a call, and only when it's on in Settings
  const hushRow = voice.inCall && settings.hush.on && (brain.hushed.length > 0 || brain.hushSkipped);

  return {
    title: top.title,
    status: top.status,
    find: { rows: findRows, typed: findTyped, asks: found.told.open || undefined },
    statusAct: topAct,
    // three tiles, always: the first one follows the focus timer
    tiles: [
      !f.running
        ? { label: "Focus", icon: "headphones", hint: `${settings.focus.work} min`, accent: true, fn: () => f.cmd("start") }
        : f.s.paused
          ? { label: "Resume", icon: "play", hint: mmss(f.s.remaining), accent: true, fn: () => f.cmd("resume") }
          : { label: "Pause", icon: "pause", hint: mmss(f.s.endsAt - Date.now()), accent: true, fn: () => f.cmd("pause") },
      { label: "Note", icon: "note", fn: panel("notes") },
      { label: "Snip", icon: "camera", fn: snip },
    ],
    chips: focusChips(),
    custom: f.running ? undefined : {
      value: settings.focus.work, on: !FOCUS_CHIPS.includes(settings.focus.work),
      fn: (m) => { f.cmd("start", m); if (settings.focus.work !== m) patchSettings((s) => { s.focus.work = m; }).catch(() => {}); },
    },
    alerts: menuAlerts(top.about === "meeting"),
    items: menuItems(panel, oops, asleep),
    seg: {
      value: shushed ? "quiet" : settings.mode,
      // one scale, loudest to quietest (it's also what Do not disturb and Chattiness used to be)
      options: [
        { value: "chill", label: "Chill", icon: "leaf" },
        { value: "work", label: "Work", icon: "briefcase" },
        { value: "quiet", label: "Quiet", icon: "mute" },
      ],
      // Quiet starts with an hour, so he's never silenced for good by accident; the row under it changes how long
      pick: (v) => v === "quiet" ? quietTill(Date.now() + 60 * 60_000) : brain.setMode(v as Settings["mode"], true).catch(oops("change mode")),
      sub: shushed || settings.mode === "quiet" ? [
        { label: "1 hour", aria: "Quiet for 1 hour. Meetings and Claude still get through", on: shushed && settings.shhUntil < morning.getTime(), fn: () => quietTill(Date.now() + 60 * 60_000) },
        { label: "Until tomorrow", aria: `Quiet until ${until(morning.getTime())} tomorrow. Meetings and Claude still get through`, on: shushed && settings.shhUntil >= morning.getTime(), fn: () => quietTill(morning.getTime()) },
        { label: "Always", aria: "Quiet until you pick another mode. Meetings and Claude still get through", on: !shushed, fn: () => patchSettings((s) => { if (s.mode !== "quiet") s.modeBefore = s.mode; s.mode = "quiet"; s.shhUntil = 0; }).catch(oops("change mode")) },
      ] : undefined,
    },
    toggles: [
      {
        label: "Keep Teams green", short: "Teams green", icon: "dot", on: keepOn,
        hint: keepOn ? "Nudges input while you're away" : "Teams may show you as Away",
        fn: () => patchSettings((s) => { s.keep.enabled = !keepOn; }).catch(oops("change keep-alive")),
      },
      ...(hushRow ? [{
        label: "Meeting hush: background apps turned down", short: "Meeting hush", icon: "leaf", on: !brain.hushSkipped,
        hint: brain.hushSkipped ? "Not during this call" : `${brain.hushed.slice(0, 2).map((e) => e.replace(/\.exe$/i, "")).join(", ")}${brain.hushed.length > 2 ? ` +${brain.hushed.length - 2}` : ""} on low power`,
        fn: () => { brain.skipHush(!brain.hushSkipped); ui.refreshMenu(); },
      }] : []),
      // music we paused for this call: switch off to play it now
      ...(voice.inCall && brain.callPaused.length ? [{
        label: "Music paused for the call", short: "Music paused", icon: "music", on: true,
        hint: `${[...new Set(brain.callPaused)].slice(0, 2).join(", ")} · plays again after`,
        fn: () => { brain.resumeCallMusic(); ui.refreshMenu(); },
      }] : []),
      ...(menuShows(settings.menu, "noise") ? [{
        label: "Background noise", short: "Noise", icon: "volume", on: !!brain.noise.playing,
        hint: NOISE_KINDS.find((k) => k.id === settings.noise.sound)?.label ?? "Brown noise", // sound and volume: Focus tab
        fn: () => { brain.toggleNoise(); ui.refreshMenu(); },
      }] : []),
      // only when it matters: you're in a call, or the mic is already muted
      ...(voice.inCall || micMuted ? [{
        label: "Mute microphone", short: "Mute mic", icon: "micOff", on: micMuted, hint: settings.micHotkey ? keysOf("mic") : "Every app hears silence",
        fn: () => { invoke<boolean>("mic_mute", { on: !micMuted }).then((m) => showMic(m, true)).catch(oops("mute the microphone")); },
      }] : []),
    ],
    footer: [
      { label: "Settings…", icon: "gear", fn: panel("settings") },
      { label: "Help…", icon: "book", fn: panel("help") },
      { label: "Hide", icon: "eyeOff", fn: () => invoke("set_buddy_visible", { visible: false }).catch(oops("hide")), tip: "Hide your buddy. The tray icon brings him back" },
    ],
  };
}

// ------------------------------------------------------------------ the box in the menu

/** What the box goes through. The apps are kept from last time (the panel's Launcher shares the list):
 *  asking Windows takes a second or two. */
const found: LaunchFrom & { loading: boolean; appsAt: number } = {
  pins: [], ports: [], armed: "", answer: { q: "", text: "" }, told: { on: false, open: "" }, loading: false, appsAt: -Infinity,
  apps: (() => { try { return JSON.parse(localStorage.getItem("deskbud.apps") ?? "[]"); } catch { return []; } })(),
};
const loadPorts = () => invoke<Listener[]>("ports_list").then((p) => { found.ports = p; ui.refreshMenu(); }).catch(() => {});

function findTyped(v: string) {
  found.armed = "";
  if (!v) { found.loading = false; return; }
  if (performance.now() - found.appsAt > 10 * 60_000) {
    found.appsAt = performance.now();
    invoke<[string, string][]>("installed_apps").then((l) => {
      if (!l?.length) return;
      found.apps = l.map(([name, target]) => ({ name, target }));
      localStorage.setItem("deskbud.apps", JSON.stringify(found.apps));
      ui.refreshMenu();
    }).catch(() => {});
  }
  if (portQuery(v) || /^ports?$/i.test(v)) void loadPorts();
  // its model takes a moment to load: it can while you finish the sentence
  if (found.told.on && !found.loading && v.split(/\s+/).length >= 3) { found.loading = true; void invoke("typing_soon").catch(() => {}); }
  if (isSum(v)) invoke<string | null>("work_out", { q: v }).then((t) => { if (t) { found.answer = { q: v, text: t }; ui.refreshMenu(); } }).catch(() => {});
}

function findRows(v: string, M: MenuModel): FindRow[] {
  const rows = launchRows(v, { ...found, pins: settings.launcher });
  // what's in the menu itself, wherever it is in there
  const flat = (l: MenuAct[]) => l.flatMap((a) => a.expands ? a.more ?? [] : a.collapses ? [] : [a]);
  const own: (FindRow & { label: string })[] = [
    ...[...M.tiles, ...flat(M.alerts), ...flat(M.items), ...M.footer].map((a) => ({ icon: a.icon, label: a.label, sub: a.tip ?? a.hint ?? "In his menu", fn: a.fn })),
    ...M.toggles.map((t) => ({ icon: t.icon, label: t.label, sub: t.on ? "On. Enter turns it off" : "Off. Enter turns it on", fn: t.fn, stays: true })),
    ...M.seg.options.map((o) => ({ icon: o.icon, label: `${o.label} mode`, sub: o.value === M.seg.value ? "It's on now" : "Enter switches to it", fn: () => { if (o.value !== M.seg.value) void M.seg.pick(o.value); }, stays: true })),
  ];
  const mine = portQuery(v) ? [] : menuFits(v, own);
  const names = new Set(mine.map((r) => r.label.replace(/…$/, "").toLowerCase()));
  const rest = rows.filter((r) => r.kind !== "tool" || !names.has(r.name.toLowerCase())).map((r) => ({ k: r.kind, row: { icon: launchIcon(r), label: r.name, sub: launchSub(r), fn: r.kind === "info" ? undefined : () => runFound(r), stays: r.kind === "port" } as FindRow }));
  // a sum, a whole sentence and the answer to his question come before the menu's entries; everything else after
  const at = rest.findIndex((r) => r.k !== "sum" && !(r.k === "ask" && (found.told.open || v.split(/\s+/).length >= 3)));
  const n = at < 0 ? rest.length : at;
  return [...rest.slice(0, n).map((r) => r.row), ...mine, ...rest.slice(n).map((r) => r.row)];
}

function runFound(it: LaunchRow) {
  const sorry = (e: unknown) => ui.say(escHtml(String(e)), { ms: 3500 });
  if (it.kind === "tool") {
    const t = HELP.find((h) => h.id === it.id)?.try;
    return t && "act" in t ? helpTry(t.act) : openPanel(t && "tab" in t ? t.tab : "help");
  }
  if (it.kind === "port" && it.l) {
    const l = it.l, key = `${l.pid}:${l.port}`;
    if (found.armed !== key) { found.armed = key; return; } // stopping takes a second Enter (or click)
    found.armed = "";
    invoke<string>("port_stop", { pid: l.pid, port: l.port }).then((t) => ui.say(escHtml(t), { ms: 3000 }), sorry).finally(loadPorts);
    return;
  }
  if (it.kind === "askoff") return openPanel("settings:ai");
  if (it.kind === "ask") return void invoke("typed_order", { text: it.name }).catch(sorry);
  if (it.kind === "sum") return void invoke<boolean>("clip_set", { text: it.name }).then((ok) => ok ? ui.say("Copied! 📋", { ms: 2000 }) : sorry("Couldn't copy it"), sorry);
  void invoke<boolean>("shell_open", { target: it.open ?? it.target }).catch(() => false).then((ok) => { if (!ok) sorry("Couldn't open that"); });
}

/** Under the tiles: start a round of any common length in one click (it becomes the Focus tile's
 *  length too), or, while a round or break runs, add 5 minutes or move on. */
const FOCUS_CHIPS = [10, 15, 25, 45, 60];

function focusChips(): MenuModel["chips"] {
  const f = brain.focus;
  if (!f.running) {
    return FOCUS_CHIPS.map((m) => ({
      label: String(m), aria: `Focus for ${m} minutes`, on: m === settings.focus.work,
      fn: () => {
        f.cmd("start", m);
        if (settings.focus.work !== m) patchSettings((s) => { s.focus.work = m; }).catch(() => {});
      },
    }));
  }
  const brk = f.s.phase !== "work";
  return [
    { label: "+5 min", aria: brk ? "Make this break 5 minutes longer" : "Make this round 5 minutes longer", fn: () => { f.cmd("extend", 5); ui.done("5 more minutes"); } },
    { label: brk ? "Skip break" : "Break now", aria: brk ? "End the break now" : "End this round and start the break", fn: () => f.cmd("skip") },
  ];
}

/** Things that want you right now. Their own group at the top of the list, so the rest never moves. */
function menuAlerts(meetingOnTop: boolean): MenuAct[] {
  const cc = claude ? countLabel(claude.counts()) : "";
  const plan = brain.usageLabel;
  // the next meeting, once it's within the hour (Join from its bubble)
  const nm = brain.nextMeeting(), nmIn = nm ? Math.round((nm.at - Date.now()) / 60_000) : 0;
  const upd = updateWaiting(buddy, ui);
  const all: (MenuAct | null)[] = [
    nm && nmIn <= 60 && !meetingOnTop ? {
      label: `${nmIn <= 0 ? "Now" : nmIn < 60 ? `In ${nmIn} min` : "In 1 h"}: ${nm.title.length > 22 ? nm.title.slice(0, 21) + "…" : nm.title}`,
      icon: "clock", fn: () => brain.showNextMeeting(), tip: nm.url ? "Your next meeting. Click for the Join button" : "Your next meeting",
    } : null,
    inbox?.pending() ? { label: `Answer: ${inbox.pending()}`, icon: "chat", fn: () => inbox!.reshow(), tip: "The question that's waiting for you" } : null,
    cc && menuShows(settings.menu, "claude") ? { label: `Claude · ${cc}`, icon: "laptop", fn: showClaudeSessions, tip: "Which Claude Code sessions are working or waiting for you" } : null,
    plan ? { label: plan, icon: "zap", fn: () => brain.showUsage(), tip: "Your Claude 5-hour window: when it resets and how much is used" } : null,
    brain.placeHeld ? { label: `Back to: ${short(brain.placeHeld.what || brain.placeHeld.note, 22)}`, icon: "bookmark", fn: () => brain.showHeldPlace(), tip: "The place I'm holding for you, and your note" } : null,
    shelf.count ? { label: `Shelf · ${shelf.count}`, icon: "box", fn: () => void shelf.show(), tip: "Files I'm holding for you. Drag them out onto any app" } : null,
    github?.todo.length ? { label: `GitHub · ${github.todo.length}`, icon: "branch", fn: showGitHub, tip: "Pull requests and checks waiting for you" } : null,
    brain.loose.length ? { label: `Loose ends · ${brain.loose.length}`, icon: "folder", fn: () => void brain.checkLoose(true, true), tip: "Repos with uncommitted or unpushed work" } : null,
    copiedVideo ? { label: "Download copied link…", icon: "download", fn: () => void offerDownload(buddy, ui, copiedVideo), tip: "Save the video you copied, as MP4 or MP3" } : null,
    upd ? { label: `Update Deskbud · v${upd.version}`, icon: "download", fn: upd.fn, tip: upd.tip } : null,
  ];
  const list = all.filter((a): a is MenuAct => !!a);
  if (list.length <= 3) return list;
  if (alertsMore) return [...list, lessRow(() => { alertsMore = false; })];
  // more than three stop reading as "needs you": the first two, and the rest a click away
  const rest = list.slice(2);
  return [...list.slice(0, 2), {
    label: `${rest.length} more`, icon: "dots", expands: true, tip: rest.map((a) => a.label.replace(/…$/, "")).join(", "),
    more: rest, fn: () => { alertsMore = true; ui.refreshMenu(); },
  }];
}

const short = (s: string, n: number) => (s.length > n ? s.slice(0, n - 1) + "…" : s);

/** The way back from "More…": the last row of what it opened. The menu stays open. */
const lessRow = (shut: () => void): MenuAct => ({
  label: "Less", icon: "arrowUp", collapses: true, tip: "Back to the short list", fn: () => { shut(); ui.refreshMenu(); },
});

/** "More…" was opened (until you press Less, or the menu closes) */
let menuMore = false;
/** …and so was "n more" under what needs you */
let alertsMore = false;

/** The list section: the entries you put in the menu in Settings → Right-click menu, then "More…" with the
 *  ones you put there, so the menu stays short. "…" = opens more. */
function menuItems(panel: (tab: string) => () => void, oops: (what: string) => (e: unknown) => void, asleep: boolean): MenuAct[] {
  const all: [MenuItemId, MenuAct][] = [
    ...(devPorts.length ? [["ports", { label: `Dev servers · ${devPorts.length}`, icon: "plug", fn: showPorts, tip: "What's running on which port. Open it, or stop the one in your way" }]] as [MenuItemId, MenuAct][] : []),
    ...(updates?.pending.length ? [["updates", { label: `Updates · ${updates.pending.length}`, icon: "download", fn: () => showUpdates(), tip: "Apps with a newer version. Update them from here" }]] as [MenuItemId, MenuAct][] : []),
    // only with a second screen: on a laptop alone, Windows' own slider already does this
    ...(brain.multiScreen ? [["bright", { label: "Brightness…", icon: "sun", fn: () => void showBrightness(), tip: "Every screen's brightness, external monitors too" }]] as [MenuItemId, MenuAct][] : []),
    ["copytext", { label: "Copy text…", icon: "copy", fn: () => void ocrSnip(buddy, ui), tip: "Snip an area and its text (or QR code) goes to your clipboard" }],
    ["pinsnip", { label: "Pin a snip…", icon: "monitor", fn: pinSnip, tip: `Snip an area and keep it floating on top.${settings.pinHotkey ? ` ${keysOf("pin")} keeps any window on top` : ""}` }],
    ["studio", { label: "Capture Studio…", icon: "camera", fn: () => invoke("open_studio", { id: null }).catch(oops("open Capture Studio")), tip: "Your last snips. Put one on a nice background, or cover what's private before you share it" }],
    ...(phoneLinked() ? [["phone", { label: "Phone…", icon: "phone", fn: panel("phone"), tip: "Send text, links and files to your phone, and see what came from it" }]] as [MenuItemId, MenuAct][] : []),
    ["clipboard", { label: "Clipboard…", icon: "clipboard", fn: panel("clipboard"), tip: `Your last 30 copies.${settings.plainPaste ? ` ${keysOf("paste")} pastes as plain text` : ""}` }],
    ["reminders", { label: "Reminders…", icon: "clock", fn: panel("reminders"), tip: "Water, stretch and eye breaks, and meeting countdowns" }],
    ["day", { label: "My day…", icon: "comic", fn: panel("day"), tip: "Your day as a comic, standup notes and the weekly report" }],
    ...(settings.place ? [["place", { label: "Hold my place…", icon: "bookmark", fn: () => brain.askPlace(), tip: "Someone needs you? Leave yourself a line, and I'll bring you back here" }]] as [MenuItemId, MenuAct][] : []),
    ["brief", { label: "Today's brief", icon: "calendar", fn: () => void brain.showBrief(true), tip: "Meetings ahead, your longest free stretch, GitHub and loose ends" }],
    ["weather", { label: "Weather", icon: "cloud", fn: () => brain.showWeather().catch(oops("check the weather")), tip: "The weather where you are (set your city in Settings)" }],
    ["news", { label: "News", icon: "news", fn: () => brain.showNews().catch(oops("get the news")), tip: "A story from Hacker News" }],
    ["nap", { label: asleep ? "Wake up" : "Nap", icon: asleep ? "sun" : "moon", fn: () => asleep ? buddy.play("wakeUp", undefined, { force: true }) : buddy.play("sleep", { sitting: true }, { force: true }), tip: asleep ? "Wake him up" : "He naps until you wake him" }],
    ["surprise", { label: "Surprise me", icon: "dice", fn: () => buddy.play(["juggle", "music", "magic", "celebrate", "yoyo", "doodle", "news"][(Math.random() * 7) | 0], undefined, { force: true }), tip: "A random trick" }],
    ["crazy", { label: "Go crazy", icon: "zap", fn: () => void goCrazy(), tip: "A stunt: jetpack, headspin, DVD bounce, zoomies, ninja or fireworks" }],
    ["lab", { label: "Animations…", icon: "film", fn: panel("lab"), tip: "Play any of his animations" }],
  ];
  // what the AI helpers add sits with the entries that show straight away
  const ai = extraMenu.flatMap((f) => { const it = f(); return it ? [it] : []; });
  const { first, rest } = splitMenu(all, ([id]) => menuPlace(settings, id));
  const top = first.filter(([id]) => menuPlace(settings, id) === "menu"), last = first.filter(([id]) => menuPlace(settings, id) !== "menu");
  const acts = (rows: [MenuItemId, MenuAct][]) => rows.map(([, it]) => it);
  if (!rest.length) return [...acts(top), ...ai, ...acts(last)];
  if (menuMore) return [...acts(top), ...ai, ...acts([...last, ...rest]), lessRow(() => { menuMore = false; })];
  return [...acts(top), ...ai, {
    label: `More (${rest.length})…`, icon: "dots", expands: true, tip: rest.map(([, it]) => it.label.replace(/…$/, "")).join(", "),
    more: acts(rest), fn: () => { menuMore = true; ui.refreshMenu(); },
  }];
}

/** Right-click → Go crazy (and shaking him): a random stunt, never the same one twice in a row.
 *  While a bubble with buttons is up he stays where he is, so only the ones done on the spot. */
let lastStunt = "";
const STUNT_NAMES = new Set([...STUNTS.map((s) => s.name), "yeet"]);
const STUNT_LINES: Record<string, string[]> = {
  rocket: ["Nailed it.", "Ten out of ten landing.", "Did you see that?!"],
  headspin: ["🕺", "Still got it.", "Dizzy… worth it."],
  fireworks: ["Just because! 🎆", "Ooooh. Aaaah.", "Happy random Tuesday! 🎆"],
};
function goCrazy(only?: string) {
  const ok = STUNTS.filter((s) => s.name !== lastStunt && (!buddy.stayingPut || !s.moves));
  const name = only ?? ok[(Math.random() * ok.length) | 0]?.name ?? "headspin";
  lastStunt = name;
  const lines = STUNT_LINES[name];
  return buddy.play(name, lines ? { text: lines[(Math.random() * lines.length) | 0] } : undefined, { force: true });
}

const escHtml = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

/** Dev servers: refresh the list (cheap: Windows' own connection table). */
async function refreshPorts() {
  const want = menuShows(settings.menu, "ports");
  const list = want ? devServers(await invoke<Listener[]>("ports_list").catch(() => [] as Listener[])) : [];
  const key = (l: Listener[]) => l.map((x) => `${x.pid}:${x.port}`).join(",");
  const changed = key(list) !== key(devPorts);
  devPorts = list;
  if (changed) ui.refreshMenu();
}

/** Right-click → Dev servers: each one with its port and project. Click to open, Stop to end it. */
function showPorts() {
  if (!devPorts.length) { ui.say("No dev servers running right now", { ms: 2500 }); return; }
  const list = devPorts.slice(0, 6);
  const rows = list.map((l, i) =>
    `<div class="shelf-row" data-i="${i}" title="Open http://localhost:${l.port}">${icon("plug", "i ie")}<span>${escHtml(portName(l))}<em>:${l.port}${l.project ? ` · ${escHtml(l.project)}` : ""}${l.local ? "" : " · open to your network"}</em></span><button class="port-stop" data-stop="${i}" title="Stop ${escHtml(portName(l))}">Stop</button></div>`).join("");
  const more = devPorts.length > 6 ? `<small>and ${devPorts.length - 6} more (type a port in the launcher)</small>` : "";
  // wired each time it's on screen (it may wait its turn, or come back after something more important)
  const wire = (el: HTMLElement) => {
    // a bubble with buttons is part of his hit box, so the rows and Stop can be clicked
    el.querySelectorAll<HTMLElement>(".shelf-row").forEach((row) => row.addEventListener("click", (e) => {
      e.stopPropagation();
      const l = list[+row.dataset.i!];
      const stop = (e.target as HTMLElement).closest("[data-stop]");
      ui.hideBubble(); // or the answer would wait behind this bubble
      if (stop) void stopPort(l);
      else void invoke("shell_open", { target: `http://localhost:${l.port}` });
    }));
  };
  ui.say(`<div class="shelf"><small>Running on this PC · click one to open it</small>${rows}${more}</div>`, { html: true, ms: 20_000, key: "!ports", buttons: [{ label: "Done" }], prio: PRIO.you, once: true, onShow: wire });
}

async function stopPort(l: Listener) {
  try {
    const said = await invoke<string>("port_stop", { pid: l.pid, port: l.port });
    ui.say(`${escHtml(said)}. Port ${l.port} is free`, { ms: 3000 });
  } catch (e) {
    ui.say(`${escHtml(String(e))} 😕`, { ms: 3500 });
  }
  await refreshPorts();
}

// ---------------------------------------------------------------- app updates (winget)

let updating = false;

/** Right-click → App updates: each app with its versions. Update one, skip a version, or update all. */
function showUpdates(page = 0) {
  const list = updates?.pending ?? [];
  if (!list.length) { ui.say(updates?.error ? `Couldn't check for updates: ${escHtml(updates.error)} 😕` : "All your apps are up to date ✨", { ms: 3000 }); return; }
  if (updating) { ui.say("I'm already updating. One thing at a time 🔧", { ms: 2500 }); return; }
  updatesSeen(); // the button beside him has done its job
  const PER = 4, pages = Math.ceil(list.length / PER);
  page = Math.max(0, Math.min(page, pages - 1));
  const shown = list.slice(page * PER, page * PER + PER);
  const rows = shown.map((u, i) =>
    `<div class="shelf-row upd" data-i="${i}"><span>${escHtml(appName(u))}<em>${escHtml(u.version)} → ${escHtml(u.available)}</em></span>`
    + `<button class="quiet" data-skip="${i}" aria-label="Skip ${escHtml(appName(u))} ${escHtml(u.available)}">Skip</button>`
    + `<button data-up="${i}" aria-label="Update ${escHtml(appName(u))}">Update</button></div>`).join("");
  // more than fit: page through them, PER at a time
  const first = page * PER + 1, last = page * PER + shown.length;
  const more = pages > 1 ? `<div class="upd-pager"><small>${first}–${last} of ${list.length}</small>`
    + (page > 0 ? `<button class="port-stop" data-page="${page - 1}" aria-label="Previous updates">Back</button>` : "")
    + (page < pages - 1 ? `<button class="port-stop" data-page="${page + 1}" aria-label="More updates">Next ${Math.min(PER, list.length - last)}</button>` : "")
    + `</div>` : "";
  // wired each time it's on screen (it may wait its turn, or come back after something more important)
  const wire = (el: HTMLElement) => {
    el.querySelectorAll<HTMLElement>("[data-up],[data-skip]").forEach((b) => b.addEventListener("click", (e) => {
      e.stopPropagation();
      ui.hideBubble();
      if (b.dataset.up) void runUpdates([shown[+b.dataset.up]]);
      else {
        const u = shown[+b.dataset.skip!];
        patchSettings((s) => { s.appUpdates.skip[u.id] = u.available; })
          .then(() => { ui.refreshMenu(); ui.say(`OK, I'll skip ${escHtml(appName(u))} ${escHtml(u.available)}`, { ms: 2200 }); })
          .catch(() => {});
      }
    }));
    el.querySelectorAll<HTMLElement>("[data-page]").forEach((b) => b.addEventListener("click", (e) => {
      e.stopPropagation();
      showUpdates(+b.dataset.page!);
    }));
  };
  ui.say(`<div class="shelf"><b class="b-title">${list.length} app update${list.length > 1 ? "s" : ""}</b><small>Windows may ask for permission for some.</small>${rows}${more}</div>`, {
    html: true, ms: 30_000, key: "!updates", prio: PRIO.you, once: true, onShow: wire,
    buttons: [{ label: list.length > 1 ? `Update all ${list.length}` : "Update", primary: true, fn: () => void runUpdates(list) }, { label: "Done" }],
  });
}

interface UpdProgress { stage: "download" | "verify" | "install"; pct: number | null; size: string | null }
/** the app being updated now, "2 of 32", and how far it is (from winget, via "app-update-progress") */
let updNow = "";
let updOf = "";
let updState: UpdProgress | null = null;
/** for the updates button: "45%" while downloading, "…" otherwise */
let updProgress = "";

const STAGE: Record<UpdProgress["stage"], string> = { download: "Downloading", verify: "Checking the download", install: "Installing" };

/** The "Updating…" bubble: which app, a bar, and the stage in words. */
function updHtml() {
  const p = updState;
  const pct = p?.pct ?? null;
  const words = !p ? "Starting…" : `${STAGE[p.stage]}${pct !== null ? ` · ${pct}%` : "…"}${p.size ? ` · ${escHtml(p.size)}` : ""}`;
  // no number (checking, or an installer that doesn't say): the bar slides instead
  return `Updating <b>${escHtml(updNow)}</b>${updOf ? ` <small>(${updOf})</small>` : ""} 🔧`
    + `<div class="upd-prog${pct === null ? " busy" : ""}"><i style="transform:scaleX(${(pct ?? 0) / 100})"></i></div><small class="upd-stage">${words}</small>`;
}

/** Show (or bring back) the progress bubble. */
function tellUpdating() {
  if (updating) ui.say(updHtml(), { html: true, ms: 10_000, key: "!updating" });
}

function onUpdProgress(p: UpdProgress) {
  updState = p;
  updProgress = p.pct !== null && p.stage === "download" ? `${p.pct}%` : "…";
  // update the open bubble in place (saying it again would replay its pop-in on every percent)
  if (ui.bubbleVisible && ui.currentKey === "!updating") {
    const bar = ui.bubble.querySelector<HTMLElement>(".upd-prog"), words = ui.bubble.querySelector<HTMLElement>(".upd-stage");
    if (bar && words) {
      const tmp = document.createElement("div");
      tmp.innerHTML = updHtml();
      const fresh = tmp.querySelector<HTMLElement>(".upd-prog")!;
      // same kind of bar: move its fill, so it glides; from sliding to a number (or back): swap it
      const fill = bar.querySelector<HTMLElement>("i");
      if (fill && bar.className === fresh.className) fill.style.transform = fresh.querySelector<HTMLElement>("i")!.style.transform;
      else bar.replaceWith(fresh);
      words.replaceWith(tmp.querySelector(".upd-stage")!);
    }
  }
}

/** Update apps one after the other, saying how it goes. */
async function runUpdates(list: AppUpdate[]) {
  if (updating) return;
  updating = true;
  let ok = 0;
  const failed: string[] = [];
  try {
    for (const [i, u] of list.entries()) {
      updNow = appName(u); updOf = list.length > 1 ? `${i + 1} of ${list.length}` : ""; updState = null; updProgress = "…";
      // once, as it starts. After that the button beside him carries it; an open bubble moves on to the next app
      if (!i) tellUpdating();
      else if (ui.bubbleVisible && ui.currentKey === "!updating") ui.bubble.querySelector(".bubble-text")!.innerHTML = updHtml();
      try {
        await invoke("app_update", { id: u.id });
        ok++;
        updates?.done(u.id);
      } catch (e) {
        failed.push(`${escHtml(appName(u))}: ${escHtml(String(e))}`);
      }
    }
  } finally {
    updating = false;
    updNow = ""; updOf = ""; updState = null; updProgress = "";
  }
  if (ok) buddy.play("celebrate", undefined, { force: true });
  const head = ok ? `Updated ${ok === 1 && list.length === 1 ? escHtml(appName(list[0])) : `${ok} app${ok === 1 ? "" : "s"}`} ✨` : "That didn't work 😕";
  ui.say(failed.length ? `${head}<br><small>${failed.join("<br>")}</small>` : head, { html: true, ms: failed.length ? 9000 : 3500 });
  updates?.soon(Date.now() + 60_000);
}

/** A new batch of updates, at a good moment (at most once every 3 days): a small button beside him, no
 *  bubble. It goes once you've opened the list or right-clicked it; the menu keeps the list. */
const UPD_NEW_KEY = "deskbud.updatesNew";
let updNew = localStorage.getItem(UPD_NEW_KEY) === "1";
function tellUpdates() { updNew = true; localStorage.setItem(UPD_NEW_KEY, "1"); chipsTick(); }
function updatesSeen() { updNew = false; localStorage.removeItem(UPD_NEW_KEY); }

// ---------------------------------------------------------------- brightness (every screen)

interface Screen { id: string; name: string; level: number | null; primary: boolean; }

/** One brightness change in flight per screen; the latest value wins (monitors are slow to answer). */
const brightQ = new Map<string, { busy: boolean; want: number | null }>();
function sendBright(id: string, level: number) {
  const q = brightQ.get(id) ?? { busy: false, want: null };
  brightQ.set(id, q);
  q.want = level;
  if (q.busy) return;
  q.busy = true;
  void (async () => {
    while (q.want !== null) {
      const v = q.want;
      q.want = null;
      await invoke("screen_brightness", { id, level: v }).catch((e) => ui.say(`${escHtml(String(e))} 😕`, { ms: 3000 }));
    }
    q.busy = false;
  })();
}

/** Right-click → Brightness: a slider for each screen. */
async function showBrightness() {
  const list = await invoke<Screen[]>("screens").catch(() => [] as Screen[]);
  const can = list.filter((s) => s.level !== null);
  if (!can.length) { ui.say("I can't change these screens. A monitor needs DDC/CI switched on in its own menu", { ms: 5000 }); return; }
  const rows = can.map((s, i) =>
    `<label class="bri-row">${icon("sun", "i ie")}<span>${escHtml(s.name)}</span>`
    + `<input type="range" min="0" max="100" step="5" value="${s.level}" data-i="${i}" aria-label="${escHtml(s.name)} brightness"><b>${s.level}%</b></label>`).join("");
  const off = list.filter((s) => s.level === null).map((s) => `<small>${escHtml(s.name)}: can't be set (DDC/CI is off in its menu)</small>`).join("");
  const wire = (el: HTMLElement) => el.querySelectorAll<HTMLInputElement>(".bri-row input").forEach((r) => {
    const s = can[+r.dataset.i!];
    const out = r.nextElementSibling as HTMLElement;
    const apply = () => { out.textContent = `${r.value}%`; sendBright(s.id, +r.value); };
    r.addEventListener("pointerdown", (e) => e.stopPropagation()); // a slider drag, not a buddy drag
    r.addEventListener("input", apply);
    // the wheel works too (the buddy window doesn't take the keyboard)
    r.addEventListener("wheel", (e) => { e.preventDefault(); r.value = String(Math.max(0, Math.min(100, +r.value + (e.deltaY < 0 ? 5 : -5)))); apply(); }, { passive: false });
  });
  ui.say(`<div class="shelf bri"><small>Brightness</small>${rows}${off}</div>`, { html: true, ms: 60_000, key: "!bright", prio: PRIO.you, once: true, onShow: wire, buttons: [{ label: "Done" }] });
}

// ---------------------------------------------------------------- sing along (lyrics in time)

interface SongTime { title: string; artist: string; album: string; playing: boolean; pos_ms: number; dur_ms: number; }

/** per song: its timed lyrics, or null when LRCLIB has none */
const lyricCache = new Map<string, Lyric[] | null>();
/** the song he follows: where it is (base: performance.now() at its 0:00), the line on show */
let sing: { key: string; lines: Lyric[]; base: number; playing: boolean; shown: number; synced: number } | null = null;
let singBusy = false;
/** LRCLIB couldn't be reached: not before this (performance.now()) */
let singRetryAt = 0;

const maySing = () => settings.singAlong && !voice.inCall && !brain.focus.working && voice.mode !== "quiet"
  && !brain.presence.locked && !ui.menuOpen && !buddy.hidden;

// ---------------------------------------------------------------- quick buttons beside his head
// Each one shows only while it's useful, and does its thing in one click (no menu, no Settings).

function chipsTick() {
  const ok = !buddy.hidden && !buddy.dragging && buddy.world.surface.kind !== "air";
  const f = brain.focus;
  quests.tick(ok);

  // in a call (or still muted after one): mute / unmute the microphone
  ui.setChip("mic", !ok || !(voice.inCall || micMuted) ? null : {
    icon: micMuted ? "micOff" : "mic", alert: micMuted, on: micMuted, tip: micMuted ? "Unmute mic" : "Mute mic",
    label: micMuted ? "Your mic is muted. Click to unmute" : `Mute your mic${settings.micHotkey ? ` (${keysOf("mic")})` : ""}`,
    fn: () => { invoke<boolean>("mic_mute", { on: !micMuted }).then((m) => showMic(m, true)).catch((e) => ui.say(`Couldn't change the microphone: ${escHtml(String(e))} 😕`, { html: true, ms: 3500 })); },
  });

  // a song: sing along on / off
  singChip(ok && buddy.musicOn && !voice.inCall);

  // loud headphones for the last minutes: how much of the week's safe listening is used
  const lvl = recentLevel(hear);
  ui.setChip("hear", !ok || !settings.hearing || lvl.secs < 60 || lvl.db < 85 ? null : {
    icon: "ear", alert: lvl.db >= LOUD_DB, tip: `Loud: ${Math.round(lvl.db)} dB`, label: `About ${Math.round(lvl.db)} dB in your headphones. Click for this week's total`,
    fn: showHearing,
  });

  // dev servers: open the one running (or pick from several); right-click for the list with Stop
  const one = devPorts.length === 1 ? devPorts[0] : null;
  ui.setChip("ports", !ok || !devPorts.length ? null : {
    icon: "plugZap", badge: devPorts.length > 1 ? String(devPorts.length) : undefined, tip: one ? `Open localhost:${one.port}` : `${devPorts.length} dev servers`,
    label: one ? `${portName(one)} on :${one.port}. Click to open, right-click to stop` : `${devPorts.length} dev servers running. Click to see them`,
    fn: one ? () => void invoke("shell_open", { target: `http://localhost:${one.port}` }) : showPorts,
    alt: showPorts,
  });

  // app updates: new ones, until you've looked (or while they install, with how far along)
  const n = updates?.pending.length ?? 0;
  ui.setChip("updates", !ok || (!updating && (!n || !updNew)) ? null : updating ? {
    icon: "arrowDownCircle", tip: `Updating ${updNow}${updProgress.endsWith("%") ? ` · ${updProgress}` : "…"}`, progress: updState?.stage === "download" && updState.pct !== null ? updState.pct : null,
    label: `Updating ${updNow}${updProgress.endsWith("%") ? ` (${updProgress})` : ""}. Click to see how it's going`,
    fn: () => tellUpdating(),
  } : {
    icon: "arrowDownCircle", badge: String(n), tip: `${n} app update${n > 1 ? "s" : ""} · right-click hides`,
    label: `${n} app update${n > 1 ? "s" : ""} waiting. Click to see them, right-click to hide this`,
    fn: () => showUpdates(),
    alt: () => {
      updatesSeen();
      chipsTick();
      ui.say("Hidden. They're under right-click → Updates", { ms: 3000 });
    },
  });

  ui.onRing = f.running ? showFocusControls : null;
}

/** Click on the focus ring: pause or resume, +5 min, move on, or stop. */
function showFocusControls() {
  const f = brain.focus;
  if (!f.running) return;
  const brk = f.s.phase !== "work";
  const left = f.s.paused ? f.s.remaining : f.s.endsAt - Date.now();
  ui.say(`${brk ? "Break" : f.s.task ? escHtml(f.s.task) : "Focus"}: ${mmss(left)} left${f.s.paused ? " (paused)" : ""}`, {
    html: true, ms: 12_000, key: "!focus", prio: PRIO.you, once: true,
    buttons: [
      f.s.paused ? { label: "Resume", primary: true, fn: () => f.cmd("resume") } : { label: "Pause", primary: true, fn: () => f.cmd("pause") },
      { label: "+5 min", fn: () => { f.cmd("extend", 5); ui.done("5 more minutes"); } },
      { label: brk ? "Skip break" : "Break now", fn: () => f.cmd("skip") },
      { label: "Stop", fn: () => f.cmd("stop") },
    ],
  });
}

/** The headphones button: right now, and this week against the WHO's safe amount. */
function showHearing() {
  const lvl = recentLevel(hear);
  const pct = Math.round(hear.dose * 100);
  ui.say(`About ${Math.round(lvl.db)} dB right now 🎧<br><small>This week: ${hoursText(hear.secs / 3600)} of headphones, ${pct}% of the safe amount${lvl.db > SAFE_DB ? `. At this level it lasts ${hoursText(hoursAllowed(lvl.db))}` : ""}.</small>`, {
    html: true, ms: 15_000, key: "!hearing", prio: PRIO.you, once: true,
    buttons: [{ label: "Turn it down", primary: true, fn: () => {
      invoke<number>("hearing_turn_down", { by: 0.15 }).then((v) => ui.say(`Turned down to ${Math.round(v * 100)}% 🎧`, { ms: 2500 })).catch((e) => ui.say(`${escHtml(String(e))} 😕`, { ms: 3000 }));
    } }, { label: "OK" }],
  });
}

/** Sing along on / off, while a song plays. */
function singChip(show: boolean) {
  ui.setChip("sing", !show ? null : {
    icon: "micVocal", on: settings.singAlong, tip: settings.singAlong ? "Stop singing" : "Sing along",
    label: settings.singAlong ? "Singing along. Click to stop" : "Sing along to this song",
    fn: () => {
      const on = !settings.singAlong;
      patchSettings((s) => { s.singAlong = on; }).then(() => {
        settings.singAlong = on; // the settings-changed event follows; flip the button now
        if (!on) { if (ui.currentKey === "♪") ui.hideBubble(); ui.say("OK, I'll just listen 🎧", { ms: 2000 }); }
        else ui.say("Let's sing! 🎤<br><small>Words from LRCLIB (it gets the song's title and artist)</small>", { html: true, ms: 3500 });
        chipsTick();
      }).catch(() => {});
    },
  });
}

/** Every 250 ms: ask the player where the song is every 5 s (or when it changes), show the line due now. */
async function singTick() {
  if (!settings.singAlong) { sing = null; return; }
  const now = performance.now();
  if ((!sing || now - sing.synced > 5000) && !singBusy && now >= singRetryAt) {
    singBusy = true;
    try {
      const t = await invoke<SongTime | null>("song_time").catch(() => null);
      if (!t?.title) { sing = null; return; }
      const key = `${t.artist}\u0000${t.title}`;
      if (sing?.key !== key) {
        sing = { key, lines: [], base: 0, playing: false, shown: -2, synced: now };
        let lines = lyricCache.get(key);
        if (lines === undefined) {
          const song = { title: t.title, artist: t.artist, album: t.album, durMs: t.dur_ms };
          const json = await invoke<string | null>("lrclib", { query: searchQuery(song) }).catch(() => undefined);
          if (json === undefined) { sing = null; singRetryAt = now + 60_000; return; } // offline: try again in a minute
          let lrc = pickLyrics(json, t.dur_ms);
          // players that put odd things in the artist field: try the title alone, matched on length
          // and on an artist named somewhere in that field
          if (!lrc && t.dur_ms > 0 && t.artist) {
            lrc = pickLyrics(await invoke<string | null>("lrclib", { query: searchQuery({ ...song, artist: "" }) }).catch(() => null), t.dur_ms, t.artist);
          }
          lines = lrc ? parseLrc(lrc) : null;
          lyricCache.set(key, lines);
        }
        sing.lines = lines ?? [];
      }
      sing.base = performance.now() - t.pos_ms;
      sing.playing = t.playing;
      sing.synced = performance.now();
    } finally {
      singBusy = false;
    }
  }
  if (!sing?.playing || !sing.lines.length) return;
  const pos = performance.now() - sing.base;
  const i = lineAt(sing.lines, pos + 150); // a hair early, like karaoke
  if (i === sing.shown) return;
  sing.shown = i;
  if (i < 0) return;
  const line = sing.lines[i], next = sing.lines[i + 1];
  // an instrumental gap, or he can't sing now: let a line he's showing go
  if (!line.text || !maySing()) { if (ui.currentKey === "♪") ui.hideBubble(); return; }
  if (ui.bubbleVisible && ui.currentKey !== "♪") return; // never over something he's telling you
  const ms = Math.min(8000, Math.max(1200, (next ? next.t : line.t + 4000) - pos));
  ui.say(`🎵 ${line.text}`, { ms, key: "♪" });
}

// ---------------------------------------------------------------- hearing safety (headphones)

const HEAR_KEY = "deskbud.hearing";
let hear: HearState = (() => { try { return { ...HEAR_EMPTY, ...JSON.parse(localStorage.getItem(HEAR_KEY) ?? "{}") }; } catch { return { ...HEAR_EMPTY }; } })();
let hearPending: Warn | null = null;

/** Every 10 s: add what went into the headphones, and warn (at a good moment) when it's too much. */
async function hearTick() {
  if (!settings.hearing) return;
  const t = await invoke<{ secs: number; leq: number }>("hearing_take").catch(() => null);
  if (!t) return;
  const r = addHeard(hear, t.secs, t.leq, new Date());
  hear = r.st;
  localStorage.setItem(HEAR_KEY, JSON.stringify(hear));
  if (r.warn) hearPending = r.warn;
  const mayTalk = !voice.inCall && !brain.focus.working && !brain.presence.locked && !(ui.bubbleVisible && ui.currentKey !== "♪");
  if (hearPending && mayTalk) { tellHearing(hearPending); hearPending = null; }
}

function tellHearing(w: Warn) {
  const text = w.kind === "week"
    ? "Your ears have had a week's worth of loud headphone sound 🎧<br><small>The WHO's safe amount is 80 dB for 40 hours a week. Keep it quieter until Monday?</small>"
    : `That's loud for headphones 🎧<br><small>About ${w.db} dB: at this level a week's safe listening is used up in ${hoursText(w.hours)}.</small>`;
  ui.say(text, {
    html: true, ms: 30_000, key: "!hearing-warn", prio: PRIO.low,
    buttons: [{ label: "Turn it down", primary: true, fn: () => {
      invoke<number>("hearing_turn_down", { by: 0.15 }).then((v) => ui.say(`Turned down to ${Math.round(v * 100)}% 🎧`, { ms: 2500 })).catch((e) => ui.say(`${escHtml(String(e))} 😕`, { ms: 3000 }));
    } }, { label: "OK" }],
  });
}

/** GitHub news, when the moment is right (ghwatch.ts decides when). */
function tellGitHub(a: GhAlert) {
  const t = alertText(a);
  if (a.kind === "merged" && !still()) buddy.play("headspin", undefined, { force: true }); // merged: a breakdance, on the spot
  else if (t.good) buddy.play("celebrate", undefined, { force: true });
  const open = a.url.startsWith("https://github.com/") ? [{ label: "Open", primary: true, fn: () => void invoke("shell_open", { target: a.url }) }] : [];
  ui.say(t.html, { html: true, ms: 20_000, key: `!gh:${a.url}`, prio: PRIO.normal, buttons: [...open, { label: "OK" }] });
}

/** Right-click → GitHub · n: what's waiting for you, click one to open it. */
function showGitHub() {
  const todo = github?.todo ?? [];
  if (!todo.length) { ui.say("Nothing waiting for you on GitHub ✨", { ms: 2500 }); return; }
  const list = todo.slice(0, 6);
  const rows = list.map((t, i) => `<div class="shelf-row" data-i="${i}" title="${escHtml(t.url)}">${icon(t.icon, "i ie")}<span>${escHtml(t.text)}<em>${escHtml(t.note)}</em></span></div>`).join("");
  const more = todo.length > 6 ? `<small>and ${todo.length - 6} more</small>` : "";
  const wire = (el: HTMLElement) => el.querySelectorAll<HTMLElement>(".shelf-row").forEach((row) => row.addEventListener("click", (e) => {
    e.stopPropagation();
    ui.hideBubble();
    const url = list[+row.dataset.i!].url;
    if (url.startsWith("https://github.com/")) void invoke("shell_open", { target: url });
  }));
  ui.say(`<div class="shelf"><small>Waiting for you on GitHub · click to open</small>${rows}${more}</div>`, { html: true, ms: 20_000, key: "!github", prio: PRIO.you, once: true, onShow: wire, buttons: [{ label: "Done" }] });
}

/** Snip an area of the screen; it opens as a small window floating above everything. */
function pinSnip() {
  ui.say("Snip what you want to keep in view ✂️", { ms: 5000 }); // Esc in the overlay just times out quietly
  invoke("pin_snip").then(() => ui.hideBubble()).catch((e) => {
    if (!/No snip taken/.test(String(e))) ui.say(`${String(e)} 😕`, { ms: 3500 });
  });
}

/** The keep-on-top hotkey (Rust): the window you're in now stays on top, or goes back to normal. */
function onPinWindow(p: { on?: boolean; title?: string; error?: string }) {
  const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
  const t = p.title ?? "";
  const name = `<b>${esc(t.length > 36 ? t.slice(0, 35) + "…" : t)}</b>`;
  if (p.error === "none") ui.say(`Click the window you want on top, then press ${keysOf("pin")} 📌`, { ms: 3500 });
  else if (p.error) ui.say(`Windows won't let me pin ${name}. It's probably running as administrator 😕`, { html: true, ms: 4500 });
  else ui.say(p.on ? `📌 ${name} stays on top<br><small>${keysOf("pin")} again to let it go</small>` : `${name} is back to normal`, { html: true, ms: p.on ? 3200 : 2200 });
}

/** Which Claude Code sessions are working or waiting, and for how long. */
function showClaudeSessions() {
  const list = claude?.sessions() ?? [];
  if (!list.length) { ui.say("No Claude sessions running right now", { ms: 2500 }); return; }
  const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
  const rows = list.slice(0, 6).map((s) =>
    `${s.state === "waiting" ? "🔔" : "⏳"} <b>${esc(s.project || "Claude")}</b> <small>${s.state === "waiting" ? "needs you" : ACT_WORDS[s.act]} · ${fmtDur(Date.now() - s.since)}</small>`);
  if (list.length > 6) rows.push(`<small>and ${list.length - 6} more</small>`);
  // "Go to …": jump to a session's terminal / editor (the ones waiting for you first)
  const go = list.filter((s) => s.win || s.host).slice(0, 3).map((s) => ({
    label: `Go to ${(s.project || "Claude").slice(0, 16)}`, primary: s.state === "waiting", fn: () => goToSession(ui, s.win ?? 0, s.host),
  }));
  ui.say(rows.join("<br>"), { html: true, ms: go.length ? 15_000 : 10_000, prio: PRIO.you, once: true, buttons: go.length ? go : undefined });
}

let micMuted = false;
/** Reflect the mic state; `react` = you just pressed the hotkey, so he reacts. */
function showMic(muted: boolean, react: boolean) {
  micMuted = muted;
  chipsTick();
  ui.refreshMenu();
  if (!react) return;
  if (muted) buddy.play("shh", undefined, { force: true });
  ui.say(muted ? "🎙️ Mic muted" : "🎙️ Mic on", { ms: 1600 });
}

// ------------------------------------------------------------------ per-frame glue

let hitAcc = 0;
buddy.onFrame = (dt) => {
  const w = buddy.world;
  if (buddy.dragging && down) {
    invoke<[number, number]>("get_cursor").then(([x, y]) => {
      if (!down || Number.isNaN(down.offX)) return;
      w.fx = x + down.offX;
      w.fy = y + down.offY;
      const m = w.monitorAt(w.fx, w.fy);
      const pad = w.edgePad();
      const snapped = magneticSnapPoint(w.fx, w.fy, {
        x: [m.bounds.x + pad, m.bounds.x + m.bounds.w - pad, m.work.x + pad, m.work.x + m.work.w - pad],
        y: [m.bounds.y, m.work.y, w.floorY(w.fx), m.bounds.y + m.bounds.h],
      });
      w.fx = snapped.x;
      w.fy = snapped.y;
      dragSamples.push({ x: w.fx, y: w.fy, t: performance.now() });
      if (dragSamples.length > 12) dragSamples.shift();
      // a swing = 30 px or more in the other direction from the last one
      const d = w.fx - shake.from;
      if (Math.abs(d) > 30 * w.scale) {
        const dir = Math.sign(d), now = performance.now();
        if (shake.dir && dir !== shake.dir) {
          shake.swings = [...shake.swings.filter((t) => now - t < 1500), now];
          if (shake.swings.length >= 6 && !shaken) { shaken = true; buddy.rig.impulse("hair", 1.5); }
        }
        shake.dir = dir; shake.from = w.fx;
      }
    });
  } else if (w.surface.kind !== "air") {
    w.follow(dt);
  }
  w.applyPosition();
  const stunt = STUNT_NAMES.has(buddy.actionName);
  if (stunt !== document.body.classList.contains("stunt")) document.body.classList.toggle("stunt", stunt);
  ui.place();
  attention.place();
  hitAcc += dt;
  if (hitAcc > 0.1) { hitAcc = 0; buddy.syncHitbox(ui.interactiveRects(), buddy.dragging || !!down || ui.menuOpen); }
};

buddy.world.onLand = (impact, surface) => {
  if (buddy.dragging) return;
  const hard = impact > 1900;
  // dizzy the first times; grumpy when you keep doing it; by the fifth toss he's enjoying the ride
  const felt = hard ? brain?.onRoughLanding() : undefined;
  const wild = shaken;
  shaken = false;
  buddy.play("land", { impact }, { force: true }).then((ok) => {
    if (ok && wild && surface.kind === "floor") void goCrazy("zoomies"); // all shaken up: he has to run it off
    else if (ok && hard) buddy.play(felt === "fedUp" ? "grumpy" : felt === "ignore" ? "hop" : "dizzy", undefined, { force: true });
    else if (ok && surface.kind === "window") buddy.play("sit", { dur: 4 });
  });
};
buddy.world.onFall = () => buddy.play("airborne", undefined, { force: true });

// ------------------------------------------------------------------ tour and help

const hasCalendar = () => brain.calendar.sources.some((x) => x.ok);
const openPanel = (tab: string) => void invoke("open_panel", { tab }).catch(() => {});
/** The welcome window: on the first run, and "Set me up again" from Help or the tray. */
function tour() {
  return invoke("open_welcome").catch((e) => console.warn("welcome:", e));
}

/** Help tab → "Try it": things that happen here, in the buddy window. */
function helpTry(act: string) {
  if (act === "tour") return void tour();
  if (act === "copytext") return void ocrSnip(buddy, ui);
  if (act === "pinsnip") return pinSnip();
  if (act === "studio") return void invoke("open_studio", { id: null }).catch(() => {});
  if (act === "noise") { brain.toggleNoise(); return ui.refreshMenu(); }
  if (act === "weather") return void brain.showWeather();
  if (act === "brief") return void brain.showBrief(true);
  if (act === "focus") return brain.focus.running ? ui.say("A focus round is already running 🎧", { ms: 2500 }) : brain.focus.cmd("start", 25);
  if (act === "news") return void brain.showNews().catch(() => ui.say("Couldn't get the news just now", { ms: 2500 }));
  if (act === "nap") return void buddy.play("sleep", { sitting: true }, { force: true });
  if (act === "crazy") return void goCrazy();
}

// ------------------------------------------------------------------ smart clipboard

let insightAt = 0, insightLast = "";
/** menu items the AI helpers add (src/ai/*.main.ts) */
const extraMenu: (() => MenuAct | null)[] = [];

/** You copied a token, timestamp, colour, JSON or encoded text: say what it is, with its buttons. Never in a
 *  call or Quiet mode, never over a bubble that's telling you something else, and not twice for the same copy. */
function showInsight(i: Insight) {
  const now = Date.now(), sig = JSON.stringify(i);
  if (!settings.smartClip || voice.mode === "quiet" || voice.inCall || buddy.hidden) return;
  if (sig === insightLast && now - insightAt < 60_000) return;
  if (ui.bubbleVisible && !ui.currentKey.startsWith("clip-")) return;
  // a copied video link gets its download offer instead
  if (i.kind === "urlEncoded" && isVideoLink(i.preview)) return;
  const when = (ms: number) => new Date(ms).toLocaleString([], { weekday: "short", day: "numeric", month: "short", hour: "numeric", minute: "2-digit" });
  const v = describeClip(i, now, when);
  if (!v || !voice.offer(v.key)) return;
  insightAt = now; insightLast = sig;
  const sw = v.swatch ? `<span class="ins-sw" style="background:${v.swatch}"></span>` : "";
  const html = `<div class="ins">${sw || icon(v.icon, "i")}<span><b>${escHtml(v.title)}</b><small>${escHtml(v.note)}</small></span></div>`;
  ui.say(html, {
    html: true, key: v.key, ms: v.acts.length ? 9000 : 6000, prio: PRIO.normal,
    buttons: v.acts.map((a) => ({
      label: a.label,
      fn: () => {
        const done = "copy" in a ? invoke<boolean>("clip_set", { text: a.copy }).then((ok) => { if (!ok) throw new Error("Couldn't write to the clipboard"); })
          : invoke("clip_transform", { op: a.op });
        void done.then(() => ui.done("copy" in a ? "Copied" : a.op === "decode" ? "Decoded and copied" : "Done, on your clipboard"))
          .catch((e) => ui.say(escHtml(String(e)), { ms: 3000 }));
      },
    })),
  });
}

// ------------------------------------------------------------------ boot

async function boot() {
  settings = await loadSettings();
  invoke("set_capture_hidden", { hidden: settings.hideFromCapture }).catch(() => {});
  invoke("set_colours", { windows: settings.colours === "windows" }).catch(() => {});
  pushHotkeys(settings);
  invoke("snippets_set", { on: settings.snippets.on, list: settings.snippets.list }).catch((e) => console.warn("text shortcuts:", e));
  await refreshCustomSkins();
  await refreshCustomCharacters();
  const skinId = resolveSkinId(settings.skin);
  if (skinId !== settings.skin) {
    settings.skin = skinId;
    void patchSettings((s) => { s.skin = skinId; });
  }
  const charId = resolveCharacterId(settings.character);
  if (charId !== settings.character) {
    settings.character = charId;
    void patchSettings((s) => { s.character = charId; });
  }
  applyLook(settings);
  await buddy.world.init();
  await mem.load();
  const gap = mem.startSession();
  voice = new Voice(ui, settings, mem.m, mem.save);
  brain = new Brain(buddy, ui, settings, mem, voice);
  // Short-term memory: pick up where we left off before a restart/update, and keep saving it.
  brain.restoreSession(await loadSession().catch(() => null));
  const saveNow = () => saveSession(brain.sessionSnapshot()).catch(() => {});
  onBeforeQuit(saveNow);
  setInterval(saveNow, 30_000);
  await listen("before-quit", () => void flushBeforeQuit());
  for (const m of Object.values(import.meta.glob<{ init?: (ctx: object) => void }>("./ai/*.main.ts", { eager: true }))) m.init?.({ buddy, ui, voice, PRIO, settings: () => settings, menu: (f: () => MenuAct | null) => extraMenu.push(f) });
  brain.activity.on = settings.activity.on; brain.activity.ignore = settings.activity.ignore;
  await brain.activity.load();
  // the panel asks for fresh numbers / to forget a day; the diary lives here, so we do the writing
  await listen("unmute-all", () => voice.unmuteAll());
  await listen("activity-flush", () => brain.activity.flush().then(() => emit("activity-flushed")));
  await listen<string | null>("activity-forget", (e) => {
    brain.activity.forget(e.payload ?? undefined);
    brain.diary.forget(e.payload ?? undefined); // his memory of those days goes too
    mem.save();
    Promise.all([brain.activity.flush(), forgetHistory(e.payload ?? null).catch(() => {})]).then(() => emit("activity-flushed"));
  });
  brain.setSettings(settings);
  pushKeepalive(settings);

  await listen<[number, number]>("cursor", (e) => { ui.onCursor(e.payload[0], e.payload[1]); buddy.setCursor(e.payload[0], e.payload[1]); brain.play.onCursor(e.payload[0], e.payload[1]); brain.onCursorSense(e.payload[0], e.payload[1]); });
  const desk = await wireDesk({ buddy, ui, voice, shelf, on: () => settings.deskReact !== false, dates: () => settings.dueDates !== false });
  await listen<[number, number, boolean?]>("keys", (e) => { brain.onKeys(e.payload[0], e.payload[1]); desk.onKeys(e.payload[0], !!e.payload[2]); });
  // what you're doing right now; the Lab tab can watch it live (heartbeat, so a closed panel stops the feed)
  let workWatchUntil = 0;
  await listen("workstate-watch", () => { workWatchUntil = Date.now() + 6000; });
  setInterval(() => {
    const w = brain.workTick();
    if (Date.now() < workWatchUntil) emit("workstate", { ...w, log: brain.work.log.slice(-25), totals: brain.work.totals, boundaries: brain.work.boundaries }).catch(() => {});
  }, 1000);
  await shelf.load().catch((e) => console.error("shelf", e));
  await setupDrop(buddy, ui, () => { brain.onPoke(0.04); quests.mark("drop"); }, shelf);
  await setupPhone({
    b: buddy, ui, shelf,
    present: () => !brain.presence.locked && (brain.presence.youIdleMs ?? brain.presence.idleMs) < 2 * 60_000,
    download: (url) => void offerDownload(buddy, ui, url),
  });
  // a downloaded update installs when the PC is locked or you've been away 10+ minutes
  // …but not while Claude Code is mid-task (restarting then would miss the end of it), nor in the
  // minute after one finishes (its message to your phone may still be going)
  const claudeBusy = () => !!claude && (claude.sessions().some((s) => s.state === "working" && Date.now() - s.seen < 5 * 60_000) || Date.now() - claude.lastStopAt < 60_000);
  startUpdateChecks(buddy, ui, () => ({ away: brain.presence.locked || brain.awayMs >= 10 * 60_000, busy: voice.inCall || brain.focus.running || claudeBusy() }));
  brain.calendar.onChange = () => ui.refreshMenu();
  await soon(brain.calendar.start(), "calendar");
  // Microphone: its hotkey (Rust) or the menu switch toggles it; a poll catches changes made elsewhere.
  await listen<{ on?: boolean; title?: string; error?: string }>("pin-window", (e) => onPinWindow(e.payload));
  await listen("launcher-key", openAsk);
  // (after the others that start with Windows had their turn; again later, for an app opened since)
  setTimeout(tellTaken, 90_000);
  setInterval(tellTaken, 15 * 60_000);
  // the hotkey to his bubble: what's on screen, then what's waiting, then the last thing he said
  await listen("answer-key", () => {
    if (ui.menuOpen) return;
    if (!ui.bubbleVisible) {
      if (inbox?.pending()) inbox.reshow();
      else if (attention.showForKeys()) return;
    }
    void ui.readBubble();
  });
  await listen<{ muted?: boolean; error?: string }>("mic-mute", (e) => {
    if (e.payload.error) { ui.say(`Couldn't mute: ${e.payload.error} 😕`, { ms: 3000 }); return; }
    showMic(!!e.payload.muted, true);
  });
  setInterval(() => { invoke<boolean | null>("mic_muted").then((m) => { if (m !== null && m !== micMuted) showMic(m, false); }).catch(() => {}); }, 4000);
  invoke<boolean | null>("mic_muted").then((m) => showMic(!!m, false)).catch(() => {});

  inbox = await setupInbox({
    b: buddy, ui,
    where: () => ({ idleMs: brain.presence.idleMs, youIdleMs: brain.presence.youIdleMs ?? brain.presence.idleMs, locked: brain.presence.locked, category: brain.category }),
    changed: () => ui.refreshMenu(),
    chime: () => chime("up"),
  });
  github = new GitHubWatch({
    settings: () => settings,
    active: () => !brain.presence.locked && brain.presence.idleMs < 15 * 60_000,
    // like reminders: never in a call or a focus round, never over another bubble, not in Quiet mode
    mayTalk: () => voice.mode !== "quiet" && !voice.inCall && !brain.focus.working && !brain.presence.locked
      && !ui.bubbleVisible && brain.presence.idleMs < 10 * 60_000,
    tell: tellGitHub,
    changed: () => ui.refreshMenu(),
  });
  // the start-of-day brief counts what's waiting on GitHub (null until the first look, so it can wait for it)
  brain.briefHooks = { gh: () => (github?.snap || github?.error ? github.todo : null), showGh: showGitHub };
  const UPD_KEY = "deskbud.appUpdates";
  updates = new AppUpdateWatch({
    on: () => menuShows(settings.menu, "updates"),
    skip: () => settings.appUpdates.skip,
    active: () => !brain.presence.locked && brain.presence.idleMs < 15 * 60_000,
    mayTalk: () => voice.mode !== "quiet" && !voice.inCall && !brain.focus.working && !brain.presence.locked
      && !ui.bubbleVisible && !updating && brain.presence.idleMs < 10 * 60_000,
    list: () => invoke<AppUpdate[]>("app_updates"),
    tell: tellUpdates,
    changed: () => ui.refreshMenu(),
    load: () => { try { return { seen: [], nudged: 0, ...JSON.parse(localStorage.getItem(UPD_KEY) ?? "{}") }; } catch { return { seen: [], nudged: 0 }; } },
    save: (v) => localStorage.setItem(UPD_KEY, JSON.stringify(v)),
  });
  claude = await setupClaude({
    b: buddy, ui,
    quiet: () => voice.mode === "quiet",
    changed: () => ui.refreshMenu(),
    asking: () => inbox?.permSessions() ?? new Set(),
    fg: () => brain.fgId,
    idleMs: () => brain.presence.youIdleMs ?? brain.presence.idleMs,
    sound: () => settings.claudeWait,
    hush: () => voice.inCall || voice.mode === "quiet" || brain.presence.locked,
    helpers,
    onActivity: () => brain.onClaudeActivity(),
  });
  brain.placeNews = (since) => {
    const { done, waiting } = claude?.news(since) ?? { done: [], waiting: [] };
    const names = (l: string[]) => l.length > 2 ? `${l.length} projects` : l.join(" and ");
    return [waiting.length ? `Claude needs you in ${names(waiting)}` : "", done.length ? `Claude finished in ${names(done)}` : ""].filter(Boolean).join(". ");
  };
  // he acts out the session he follows; helpers hide while he's carried or flying
  brain.claudeNow = () => claude?.lead() ?? null;
  helpers.visible = () => settings.claudeShow && !buddy.dragging && buddy.world.surface.kind !== "air" && !buddy.hidden;
  await soon(attention.start(), "attention inbox");
  invoke("set_typing", { on: settings.play.typing }).catch(() => {});
  let wasInCall = false;
  await listen<Presence>("presence", (e) => {
    brain.onPresence(e.payload);
    if (wasInCall && !e.payload.inCall) setTimeout(() => tips?.onCallEnd(), 90_000); // once you've settled back in
    wasInCall = e.payload.inCall;
  });
  await listen("nudge-request", () => brain.onNudgeRequest());
  await listen("nudge-done", () => brain.onNudgeDone());
  await listen<SysStats>("sysmon", (e) => brain.onSysmon(e.payload));
  await listen<string>("clipboard", (e) => { copiedVideo = ""; brain.onClipboard(e.payload); tips?.onCopy(); });
  // Smart clipboard: a word about what you copied (src-tauri/src/insight.rs recognises it)
  await listen<Insight>("clipboard-insight", (e) => showInsight(e.payload));
  // You copied a video link: offer to download it (once per link; "Not now" twice turns this off).
  await listen<string>("clipboard-link", (e) => {
    const url = e.payload;
    if (!isVideoLink(url)) return;
    copiedVideo = url;
    if (offeredLinks.has(url)) return;
    offeredLinks.add(url);
    void offerDownload(buddy, ui, url, { may: () => voice.offer("dl-offer") });
  });
  await listen<{ exe: string; title: string }>("fg-app", (e) => brain.onApp(e.payload.exe, e.payload.title));
  await listen<Fg>("fg", (e) => { brain.onForeground(e.payload); tips?.onForeground(e.payload.exe, e.payload.title, brain.category); });
  await soon(rhythm.start(), "rhythm");
  await listen<Media | null>("media", (e) => { brain.onMedia(e.payload); if (sing) sing.synced = 0; /* new song or paused: look now */ });
  // "media" only comes when the song changes: one already playing when we start (or the page
  // reloads) would go unnoticed, with no bobbing along and no sing button, until the next song
  void invoke<SongTime | null>("song_time").then((t) => {
    if (t?.title && t.playing && !buddy.musicOn) brain.onMedia({ title: t.title, artist: t.artist, playing: true, app: "" });
  }).catch(() => {});
  setInterval(() => { chipsTick(); void singTick(); }, 250);
  await listen<UpdProgress>("app-update-progress", (e) => onUpdProgress(e.payload));
  invoke("hearing_set", { on: settings.hearing }).catch(() => {});
  invoke("capture_keep", { on: settings.keepSnips }).catch(() => {});
  setInterval(() => void hearTick(), 10_000);
  await listen<boolean>("visibility", (e) => { brain.userVisible = e.payload; buddy.setHidden(!e.payload); });
  await listen<{ x: number; y: number; w: number; h: number }[]>("taskbars", (e) => { buddy.world.taskbars = e.payload; });
  // auto-hide taskbar slides up → hop onto it; slides away → drop back down
  let lastHop = -1e9;
  buddy.world.onFloorShift = (from, to) => {
    const busy = ["jumpTo", "airborne", "land", "dragged"].includes(buddy.actionName);
    if (busy) return true; // already mid-air: the landing will find the new floor
    if (buddy.priority >= 2 || buddy.actionName === "sleep" || buddy.actionName === "sit" || buddy.dragging) return false;
    // the floor left from under him: he falls, always (snapping down 60 px in one frame looked
    // like a glitch). Up onto it: the full leap once in a while, a quick plain hop in between.
    if (to > from) { buddy.world.launch(0, 0); buddy.play("airborne", undefined, { force: true }); return true; }
    const quick = performance.now() - lastHop < 15_000;
    if (!quick) lastHop = performance.now();
    // onLand: back to standing on the floor (without it he stayed "in the air" after the hop:
    // never falling when the taskbar left, floating above the screen's edge)
    buddy.play("jumpTo", { x: buddy.world.fx, y: to, quick, onLand: () => { const w = buddy.world; w.surface = { kind: "floor" }; w.fy = w.floorY(); } }, { force: true });
    return true;
  };
  await listen<boolean>("keepalive-toggled", (e) => {
    patchSettings((s) => { s.keep.enabled = e.payload; });
    ui.say(e.payload ? "Keep Teams green: on. I'll keep you green 🟢" : "Keep Teams green: off. Teams may show Away.", { ms: 2600 });
  });
  await listen<string>("tray", (e) => {
    if (e.payload === "summon") {
      const m = buddy.world.monitorAt(buddy.world.fx);
      if (buddy.world.fx < m.work.x || buddy.world.fx > m.work.x + m.work.w) buddy.world.fx = m.work.x + m.work.w / 2;
      buddy.play("wave", { text: greeting() }, { force: true });
    }
    // the tray's "Quiet mode": on, or back to the mode you had
    if (e.payload === "dnd") patchSettings((s) => {
      if (s.mode === "quiet") { s.mode = s.modeBefore ?? "work"; s.shhUntil = 0; } else { s.modeBefore = s.mode; s.mode = "quiet"; }
    });
    if (e.payload === "shh") voice.shushed ? brain.unshh() : brain.shh(60);
    if (e.payload === "update") void checkForUpdate(buddy, ui, true);
    if (e.payload === "tour") void tour();
  });
  await listen<string>("help-try", (e) => helpTry(e.payload));
  // the welcome window closed: on the first run, the first steps on the taskbar begin
  await listen<{ first: boolean; skipped: boolean }>("welcome-done", (e) => {
    if (e.payload.first) setTimeout(() => void quests.intro(), 900);
    else if (!e.payload.skipped) { void buddy.play("hop"); ui.say("Saved! I'm all yours 👋", { ms: 3000 }); }
  });
  tips = new Tips(voice, mem, {
    settings: () => settings, panel: openPanel, hasCalendar,
    claudeOn: () => invoke<boolean>("claude_hooks_status").catch(() => true),
  });
  setInterval(() => { if (!brain.isAway && !voice.inCall) tips?.onIdleMoment(mem.m.daysTogether); }, 10 * 60_000);
  await listen<{ action: string; args?: any }>("lab-play", (e) => {
    const { action, args } = e.payload;
    if (action === "__say") return ui.say(args, { ms: 3000 });
    if (action === "__weather") return brain.showWeather();
    if (action === "__news") return brain.showNews();
    if (action === "__remind") return brain.remind(args);
    if (action === "__noise") return brain.toggleNoise();
    if (action === "__throw") { buddy.world.launch(-900 * buddy.world.scale, -1400 * buddy.world.scale); buddy.play("airborne", undefined, { force: true }); return; }
    if (action === "__nudge") return brain.onNudgeRequest();
    if (action === "__climb") return (brain as any).climb();
    if (action === "__screen") return brain.visitScreen();
    buddy.play(action, args, { force: true });
  });
  await listen("skins-changed", async () => {
    await refreshCustomSkins();
    const id = resolveSkinId(settings.skin);
    if (id !== settings.skin) settings.skin = id;
    applyLook(settings);
  });
  await listen("characters-changed", async () => {
    await refreshCustomCharacters();
    const id = resolveCharacterId(settings.character);
    if (id !== settings.character) settings.character = id;
    applyLook(settings);
  });
  await onSettings((s) => {
    const keepChanged = JSON.stringify(s.keep) !== JSON.stringify(settings.keep);
    if (s.github.on && !settings.github.on) github?.soon();
    if (JSON.stringify(s.snippets) !== JSON.stringify(settings.snippets))
      invoke("snippets_set", { on: s.snippets.on, list: s.snippets.list }).catch((e) => console.warn("text shortcuts:", e));
    if (menuShows(s.menu, "ports") !== menuShows(settings.menu, "ports")) setTimeout(() => void refreshPorts(), 0);
    if (menuShows(s.menu, "updates") && !menuShows(settings.menu, "updates")) updates?.soon();
    if (s.keepSnips !== settings.keepSnips) invoke("capture_keep", { on: s.keepSnips }).catch(() => {});
    if (s.hearing !== settings.hearing) invoke("hearing_set", { on: s.hearing }).catch(() => {});
    if (!s.singAlong && ui.currentKey === "♪") ui.hideBubble();
    settings = s;
    applyLook(s);
    brain.setSettings(s);
    if (keepChanged) pushKeepalive(s);
    invoke("set_typing", { on: s.play.typing }).catch(() => {});
    invoke("set_dnd", { on: s.mode === "quiet" });
    invoke("set_capture_hidden", { hidden: s.hideFromCapture }).catch(() => {});
    invoke("set_colours", { windows: s.colours === "windows" }).catch(() => {});
    pushHotkeys(s);
    ui.refreshMenu(); // a switch in the menu flipped: show its new state
  });

  setInterval(() => { brain.tick(); void github?.tick(); void updates?.tick(); }, 20_000);
  setInterval(() => void refreshPorts(), 30_000);
  void refreshPorts();
  setInterval(() => brain.refreshWeather(), 30 * 60_000);
  brain.refreshWeather();

  buddy.start();
  buddy.play("idle", { dur: 0.1 });
  await win.show();
  clearTimeout(stuck);
  if (saidStuck) ui.drop("!stuck");
  buddy.syncHitbox();

  // window watchdog: display changes (VDI/RDP fullscreen, docking, scaling) can resize or move our
  // window behind our back — check every 2 s and right after any scale change, repair what drifted
  let repairing = false;
  const repairWindow = async () => {
    if (repairing || !brain.userVisible) return;
    repairing = true;
    try {
      // window on screen but the loop thinks it's hidden (or the other way round): re-sync both
      const shown = await win.isVisible();
      if (shown && buddy.hidden && !brain.presence.locked) { await brain.syncWindow(); return; }
      if (buddy.hidden) return;
      const w = buddy.world;
      await w.refreshMonitors();
      const dpr = window.devicePixelRatio || 1;
      const [size, pos] = await Promise.all([win.innerSize(), win.outerPosition()]);
      const o = w.windowOrigin();
      const plan = repairPlan({
        actualSize: { w: size.width, h: size.height },
        wantSize: { w: w.winRect.w || Math.round(W * settings.size * dpr), h: w.winRect.h || Math.round(H * settings.size * dpr) },
        actualPos: { x: pos.x, y: pos.y },
        wantPos: Number.isFinite(w.winRect.x) ? { x: w.winRect.x, y: w.winRect.y } : { x: Math.round(o.x), y: Math.round(o.y) },
        feet: { x: w.fx, y: w.fy }, monitors: w.monitors.map((m) => m.bounds),
        busy: movingOnPurpose({ dragging: buddy.dragging, surface: w.surface.kind, pinned: w.pin !== null, action: buddy.actionName }),
      });
      if (plan.rehome) {
        const m = w.monitors.find((x) => x.primary) ?? w.monitors[0];
        w.surface = { kind: "floor" };
        w.fx = m.work.x + m.work.w - 220 * w.scale;
        w.fy = w.floorY(w.fx);
      }
      if (plan.resize || plan.reposition) { w.applyPosition(true); buddy.syncHitbox(); }
      if (plan.rehome) buddy.play("land", { impact: 600 }, { force: true });
    } catch { /* window busy; try again next round */ } finally { repairing = false; }
  };
  setInterval(repairWindow, 2000);
  win.onScaleChanged(() => setTimeout(repairWindow, 300)).catch(() => {});
  win.onResized(() => setTimeout(repairWindow, 300)).catch(() => {});

  // entrance: drop in from above
  const w = buddy.world;
  const floor = w.fy;
  w.fy = floor - 420 * w.scale;
  w.applyPosition(true);
  w.launch(0, 0);
  await buddy.play("airborne", undefined, { force: true });

  if (!settings.firstRun) setTimeout(() => brain.greet(gap, false), 900);
  // first run: he lands, waves, and the welcome window opens beside him. It clears firstRun itself
  // when it's finished or closed, so a crash or a restart halfway through shows it again.
  if (settings.firstRun) {
    setTimeout(() => void buddy.play("wave", undefined, { force: true }), 500);
    setTimeout(() => void tour(), 1300);
  }
  brain.run();
  // dev builds only (stripped from releases): lets scripts/app-check.mjs drive the real app headlessly
  if (import.meta.env.DEV) (window as any).__app = { brain, buddy, ui, voice, menuModel, tour, quests, github, updates, refreshPorts, showPorts, showUpdates, showBrightness, singTick, hearTick, tellHearing, get sing() { return sing; }, get hear() { return hear; }, chipsTick, onUpdProgress, tellUpdating, showFocusControls, chipTest: { mic: (v: boolean) => { micMuted = v; }, ports: (v: Listener[]) => { devPorts = v; }, upd: (on: boolean, name = "") => { updating = on; updNow = name; }, hear: (v: HearState) => { hear = v; } }, patchSettings, get settings() { return settings; } };
}

/** A step he can do without at start-up: if it fails or hangs, he starts anyway (and it may still finish). */
function soon(p: Promise<unknown>, what: string, ms = 5000): Promise<unknown> {
  const late = new Promise((r) => setTimeout(() => { r(null); }, ms));
  return Promise.race([p.catch((e) => console.warn(`start-up, ${what}:`, e)), late]);
}

// A step that hangs would leave him invisible for good, with nothing said: after a while, say so.
let saidStuck = false;
const stuck = setTimeout(() => {
  saidStuck = true;
  void getCurrentWindow().show().then(() => ui.say("I'm taking a while to start.", { key: "!stuck", ms: 0, buttons: [{ label: "Try again", primary: true, fn: () => location.reload() }] }));
}, 20_000);

// Something at start-up failed (a file in use, a busy PC): try once more rather than stay invisible.
boot().then(() => sessionStorage.removeItem("boot-again")).catch((e) => {
  clearTimeout(stuck);
  console.error("start-up:", e);
  if (!sessionStorage.getItem("boot-again")) {
    sessionStorage.setItem("boot-again", "1");
    setTimeout(() => location.reload(), 3000);
    return;
  }
  void getCurrentWindow().show().then(() => ui.say(`I couldn't start properly: ${String(e).slice(0, 120)}`, { ms: 0, buttons: [{ label: "Try again", primary: true, fn: () => location.reload() }] }));
});

// keep CX/GROUND imports used for type-checkers / future tweaks
void CX; void GROUND;
