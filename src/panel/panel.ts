// Panel window: focus timer, reminders & meetings, notes, clipboard, phone, launcher, settings, animation lab.
import { HOTKEYS, HOTKEY_DEFAULTS, comboFrom, keyCaps, keysOf, withKeys, type HotkeyId } from "../shared/hotkeys";
import "./panel.css";
import qrcode from "qrcode-generator";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { enable as autoOn, disable as autoOff, isEnabled as autoIs } from "@tauri-apps/plugin-autostart";
import {
  loadSettings, saveSettings, loadNotes, saveNotes, uid, today, onSettings, loadMemory, saveMemory, assignDeep, HUSH_DEFAULTS,
  type Settings, type Note,
} from "../shared/settings";
import { allSkins, refreshCustomSkins, resolveSkinId } from "../shared/skins";
import {
  COLOR_LABELS, EXTRA_LABELS, EXTRAS, GLASSES_LABELS, GLASSES_STYLES, HAIR_LABELS, HAIR_STYLES,
  LOOK_COLORS, OUTFIT_LABELS, OUTFITS, lookAsSkin, normalizeLook, paletteWithLook, resetLookColors,
} from "../shared/look";
import {
  BUILTIN_CHARACTER, allCharacters, refreshCustomCharacters, resolveCharacterId,
} from "../shared/characters";
import { geocode } from "../services/weather";
import { fetchNews, matches, hnThread, ago, type Feed, type Story } from "../services/news";
import { loadActivity, loadHistory, standup, appBreakdown, fmtDur, fmtMin, type DayLog } from "../services/activity";
/** lines the AI helpers add to My day (src/ai/*.panel.ts) */
const extraDay = Object.values(import.meta.glob<{ day?: (d: string) => string }>("../ai/*.panel.ts", { eager: true })).flatMap((m) => (m.day ? [m.day] : []));
import { summarizeWeek, weeksWithData, weekStart, weekDays, addDays, timesheet, timesheetCsv, timesheetMarkdown, type History } from "../services/report";
import { comicSvg, comicPng } from "../comic/comic";
import { icon } from "../shared/icons";
import { BREAK_EVERY } from "../buddy/breaks";
import { MENU_ITEMS, MENU_DEFAULTS, MENU_FIRST_DEFAULTS, menuPlace, splitMenu, type MenuItemId, type MenuPlace } from "../shared/menu";
import type { Preview } from "./preview";
import type { FocusState } from "../services/focus";
import { NOISE_KINDS, type NoiseKind } from "../services/noise";
import { linkName, type CalState } from "../services/calendar";
import { HELP, searchHelp } from "../shared/help";
import { abbrProblem, hiddenShortcuts } from "../services/snippets";
import { devServers, portName, portQuery, type Listener } from "../services/ports";
import { weekKey } from "../services/hearing";
import { addPhoneLog, loadPhoneLog, removePhoneLog, clearPhoneLog, PHONE_LOG_EVENT } from "../shared/phonelog";
import { bindHold, collapseAway, copySwap, flashCopied, mountPill, mountTips, shake, type PillHandle } from "./micro-ui";
import { dustAway, mountTimeBar, odoHtml, setOdo } from "./motion-ui";
import { formatChip } from "../shared/motion";
import { playDropFx } from "../ui/dropfx";
import { bindPatient, bindScrollFade, flashBtn, showUndoToast, slideView } from "./polish-ui";
import { durationInRange, normalizeHex, parseDuration, slideDir, undoPush, undoRestore, type UndoSlot } from "../shared/polish";
import { mountFocusDial } from "./focusdial";
import { FOCUS_FACES, FOCUS_FACE_LABEL, normalizeFocusDialTheme, normalizeFocusFace } from "../shared/focusdial";
import { agentDeskHtml, loadAgents, mountAgentCount, mountAgentDesk } from "./agentdesk";
import { closeSheet, openNotes, openPicture } from "./viewer";
import { defaultFigure } from "../comic/daycard";

/** " This week: 23% of the safe amount." (what the buddy has counted, same storage as his window) */
function hearWeek(): string {
  try {
    const h = JSON.parse(localStorage.getItem("deskbud.hearing") ?? "{}");
    if (h.week !== weekKey(new Date()) || !h.secs) return "";
    return ` <b>This week: ${Math.round(h.dose * 100)}% of the safe amount</b> (${Math.round(h.secs / 60)} min of headphone sound).`;
  } catch { return ""; }
}

const win = getCurrentWindow();
const view = document.getElementById("view")!;
// Every field gets a name a screen reader can say: its row's label, else its placeholder or title.
// Tabs render asynchronously and re-render often, so this follows the DOM rather than each template.
function nameFields(root: ParentNode) {
  root.querySelectorAll<HTMLInputElement>("input, select, textarea").forEach((f) => {
    // on/off switches are checkboxes a screen reader should call switches
    if (f.type === "checkbox" && f.parentElement?.classList.contains("switch")) f.setAttribute("role", "switch");
    // a <label> around it only counts if it has words (a switch's label holds just its drawing)
    const labelled = [...(f.labels ?? [])].some((l) => l.textContent?.trim());
    if (f.type === "hidden" || f.getAttribute("aria-label") || f.getAttribute("aria-labelledby") || labelled) return;
    const row = f.closest(".setting");
    const own = row?.querySelector(":scope > .grow") ?? row?.querySelector(":scope > span:not(.ico)");
    const text = own ? [...own.childNodes].filter((n) => n.nodeType === Node.TEXT_NODE).map((n) => n.textContent).join(" ").trim() : "";
    const name = text || f.getAttribute("placeholder") || f.title;
    if (name) f.setAttribute("aria-label", name);
  });
}
new MutationObserver(() => nameFields(view)).observe(view, { childList: true, subtree: true });
const tabsEl = document.getElementById("tabs")!;
const tabPill = mountPill(tabsEl, "button");
mountTips(document);
let setPill: PillHandle | null = null;
document.getElementById("close")!.innerHTML = icon("x");
document.getElementById("min")!.innerHTML = icon("minimize");
document.getElementById("close")!.onclick = () => win.close();
document.getElementById("helpBtn")!.innerHTML = icon("book");
document.getElementById("helpBtn")!.onclick = () => show("help");
document.getElementById("min")!.onclick = () => win.minimize();
// Esc in a field leaves the field (and keeps what you typed); Esc anywhere else, or in the
// launcher (where Esc means "never mind", like any launcher), closes the panel
document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape" || e.defaultPrevented) return;
  const t = e.target as HTMLElement;
  if (current !== "launcher" && t.matches("input:not([type=checkbox]):not([type=radio]):not([type=range]), textarea, select, [contenteditable]:not([contenteditable=false])")) { t.blur(); return; }
  win.close();
});
document.addEventListener("contextmenu", (e) => { if (!(e.target as HTMLElement).closest("input,textarea")) e.preventDefault(); });

// your day, then the things you reach for, then what runs by itself
const TABS = [
  ["focus", "headphones", "Focus"], ["day", "comic", "My day"], ["notes", "note", "Notes"], ["clipboard", "clipboard", "Clipboard"], ["launcher", "rocket", "Launcher"],
  ["automations", "zap", "Automations"], ["phone", "phone", "Phone"], ["news", "news", "News"], ["settings", "gear", "Settings"], ["help", "book", "Help"], ["lab", "film", "Lab"],
] as const;
type Tab = (typeof TABS)[number][0];

let S: Settings;
let current: Tab = "focus";
let cleanup: (() => void)[] = [];
let lastTabIdx = -1;
let lastSectionIdx = -1;
const tabIndex = (id: string) => TABS.findIndex((t) => t[0] === id);

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]!));
/** Give SVG thumbs an intrinsic size and viewBox so object-fit can center imported packs. */
function charThumbSrc(thumb: string): string {
  let svg = thumb.trim();
  if (svg.startsWith("data:image/svg+xml")) {
    const comma = svg.indexOf(",");
    if (comma < 0) return thumb;
    const payload = svg.slice(comma + 1);
    svg = svg.includes(";base64,") ? atob(payload) : decodeURIComponent(payload);
  } else if (svg.startsWith("data:")) {
    return thumb;
  }
  if (svg.startsWith("<svg")) {
    if (!/\sviewBox=/i.test(svg)) {
      const w = svg.match(/\swidth=["']?([\d.]+)/i)?.[1];
      const h = svg.match(/\sheight=["']?([\d.]+)/i)?.[1];
      svg = svg.replace("<svg", `<svg viewBox="0 0 ${w && h ? `${w} ${h}` : "160 200"}"`);
    }
    if (!/\swidth=/i.test(svg)) svg = svg.replace("<svg", '<svg width="160" height="200"');
    if (!/\sheight=/i.test(svg)) svg = svg.replace("<svg", '<svg height="200"');
  } else {
    return thumb;
  }
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}
const $ = <T extends HTMLElement = HTMLElement>(sel: string) => view.querySelector(sel) as T;
const $$ = <T extends HTMLElement = HTMLElement>(sel: string) => Array.from(view.querySelectorAll(sel)) as T[];
const save = async () => { await saveSettings(S); };
const lab = (action: string, args?: unknown) => emit("lab-play", { action, args });

function toast(msg: string) {
  const t = document.createElement("div");
  t.className = "toast";
  t.textContent = msg;
  document.body.appendChild(t);
  requestAnimationFrame(() => t.classList.add("show"));
  setTimeout(() => { t.classList.remove("show"); setTimeout(() => t.remove(), 300); }, 1600);
}

/** Put the cursor in a page's box as it opens, unless you're walking along the tabs with the keyboard: then
 *  it stays on them, or the arrow keys would end in the first box they pass. */
function startIn(box: HTMLElement) {
  if (!document.activeElement?.matches("#tabs button:focus-visible")) box.focus();
}

function renderTabs() {
  // Lab and Help only show as a tab while you're on them (Help opens from the header's button)
  const tabs = TABS.filter(([id]) => (id !== "lab" && id !== "help") || current === id);
  const now = [...tabsEl.querySelectorAll<HTMLButtonElement>("button")];
  if (now.map((b) => b.dataset.tab).join() === tabs.map(([id]) => id).join()) {
    // the same tabs: only the open one changes, so the one with the keyboard keeps it
    now.forEach((b) => b.classList.toggle("on", b.dataset.tab === current));
  } else {
    const had = tabsEl.contains(document.activeElement);
    tabsEl.innerHTML = tabs.map(([id, ic, label]) =>
      `<button data-tab="${id}" class="${id === current ? "on" : ""}"><span>${icon(ic)}</span><em>${label}</em></button>`).join("");
    tabsEl.querySelectorAll<HTMLButtonElement>("button").forEach((b) => (b.onclick = () => show(b.dataset.tab as Tab)));
    if (had) tabsEl.querySelector<HTMLElement>(".on")?.focus({ preventScroll: true });
  }
  // a narrow window scrolls the tabs: keep the open one in sight
  tabsEl.querySelector(".on")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  tabPill.place();
}
tabsEl.addEventListener("keydown", (e) => {
  if (e.key !== "ArrowLeft" && e.key !== "ArrowRight" && e.key !== "Home" && e.key !== "End") return;
  const btns = [...tabsEl.querySelectorAll<HTMLButtonElement>("button")];
  const i = btns.indexOf(document.activeElement as HTMLButtonElement);
  if (i < 0) return;
  e.preventDefault();
  const n = e.key === "Home" ? 0 : e.key === "End" ? btns.length - 1 : (i + (e.key === "ArrowRight" ? 1 : -1) + btns.length) % btns.length;
  btns[n].focus();
  show(btns[n].dataset.tab as Tab);
});

/** where links that predate a tab's move land now (the tray, his menu, tips and the tour still say "reminders") */
const MOVED: Record<string, string> = { reminders: "settings:day" };

/** Copy, and say so only once it's really on the clipboard (another app can be holding it). */
const copyText = (text: string, said = "Copied", btn?: HTMLElement | null) =>
  invoke("clip_set", { text }).then(() => { if (btn) flashCopied(btn); toast(said); }, () => toast("Couldn't copy: another app is using the clipboard. Try again"));

/** Open a tab: "notes", "week" or "agents" (parts of My day), or a Settings section like "settings:phone". */
function show(route: string) {
  route = MOVED[route] ?? route;
  // the buddy's weekly recap opens "week", his list of agents opens "agents"
  if (route === "day" || route === "week" || route === "agents") { dayMode = route; dayIdx = weekIdx = 0; route = "day"; }
  const [tab, at] = route.split(":");
  if (tab === "settings") settingsAt = at ?? "";
  current = TABS.some((t) => t[0] === tab) ? tab as Tab : "focus";
  cleanup.forEach((f) => f()); cleanup = [];
  closeSheet();
  view.dataset.tab = current;
  if (current !== "settings") view.classList.remove("two");
  renderTabs();
  const nextIdx = tabIndex(current);
  const dir = slideDir(lastTabIdx, nextIdx);
  lastTabIdx = nextIdx;
  // incoming content slides from the direction of travel; the launcher stays still so you can type
  view.classList.remove("enter", "slide-fwd", "slide-back");
  if (current !== "launcher" && dir !== "none") slideView(view, dir);
  ({ focus, automations, notes, news, day, clipboard, phone, launcher, settings, help, lab: labTab } as Record<Tab, () => void>)[current]();
  cleanup.push(bindScrollFade(view));
}

// ------------------------------------------------------------------ Focus

async function focus() {
  // recent task names from the diary (last 7 days, most focused first) for one-click reuse
  const recent = await loadActivity().then((all) => {
    const t: Record<string, number> = {};
    for (const d of Object.keys(all).sort().slice(-7)) for (const [k, v] of Object.entries(all[d].tasks ?? {})) t[k] = (t[k] ?? 0) + v.s;
    return Object.entries(t).sort((a, b) => b[1] - a[1]).slice(0, 5).map(([k]) => k);
  }).catch(() => [] as string[]);
  if (current !== "focus") return; // switched tabs while loading
  S.focusFace = normalizeFocusFace(S.focusFace);
  S.focusDialTheme = normalizeFocusDialTheme(S.focusDialTheme);
  view.innerHTML = `
    <section class="center">
      <div class="focus-dial" id="fdial" data-face="${S.focusFace}" data-theme="${S.focusDialTheme}">
        <svg viewBox="0 0 200 200"></svg>
        <div class="fd-label"><b id="ft">${S.focus.work}:00</b><small id="fp">Ready</small><em id="fq">100%</em></div>
      </div>
      <input id="ftask" class="task-in" maxlength="80" placeholder="What are you working on? (optional)">
      ${recent.length ? `<div class="chips" id="frecent">${recent.map((t) => `<button class="chip" data-t="${esc(t)}">${esc(t)}</button>`).join("")}</div>` : ""}
      <div class="seg lens" id="presets" role="radiogroup" aria-label="Focus length"></div>
      <div id="fbtns"></div>
    </section>
    <p class="muted go-set"><a href="#" id="fset">${icon("gear")}Timer look, breaks and background noise</a></p>`;
  const dial = mountFocusDial($("#fdial"), S.focusFace, S.focusDialTheme);
  cleanup.push(() => dial.destroy());
  let drawnBtns = "";
  const render = (st: FocusState) => {
    dial.render(st, S.focus.work);
    // naming happens before you start; while a session runs the box shows its task
    const ti = $<HTMLInputElement>("#ftask");
    const running = st.phase !== "idle";
    const typing = document.activeElement === ti;
    ti.disabled = running;
    if (running) ti.value = st.task ?? "";
    $("#frecent")?.classList.toggle("dim", running);
    $("#presets").classList.toggle("dim", running);
    const btn = (a: string, l: string, cls = "") => `<button class="btn ${cls}" data-a="${a}">${l}</button>`;
    // it's told every second, but the buttons only change with the round: redrawing them each time took
    // the keyboard off Pause
    const state = !running ? "idle" : st.paused ? "paused" : "running";
    if (state === drawnBtns) return;
    const act = document.activeElement as HTMLElement | null;
    const had = $("#fbtns").contains(act) ? act?.dataset.a : typing && running ? "pause" : undefined;
    drawnBtns = state;
    $("#fbtns").classList.toggle("run", st.phase !== "idle");
    $("#fbtns").innerHTML = st.phase === "idle"
      ? btn("start", `${icon("play")} Start focus`, "primary") + btn("break", `${icon("coffee")} Take a break`)
      : (st.paused ? btn("resume", `${icon("play")} Resume`, "primary") : btn("pause", `${icon("pause")} Pause`, "primary")) + btn("skip", `${icon("skip")} Skip`) + btn("stop", `${icon("stop")} Stop`);
    $$("#fbtns button").forEach((b) => (b.onclick = () => emit("focus-cmd", { action: b.dataset.a, ...(b.dataset.a === "start" ? { minutes: S.focus.work, task: ti.value } : {}) })));
    if (had) ($$("#fbtns button").find((b) => b.dataset.a === had) ?? $$("#fbtns button")[0])?.focus({ preventScroll: true });
  };
  const idle = () => render({ phase: "idle", endsAt: 0, remaining: S.focus.work * 60000, total: 1, round: 1, rounds: 4, paused: false });
  idle();
  listen<FocusState>("focus-state", (e) => render(e.payload)).then((u) => cleanup.push(u));
  emit("focus-query");
  // picking a length only picks it; Start is what starts it (the same length as his menu's Focus tile)
  const lens = () => {
    const l = [...new Set([10, 15, 25, 45, 60, S.focus.work])].sort((a, b) => a - b);
    $("#presets").innerHTML = l.map((m) => `<button type="button" class="segb${m === S.focus.work ? " on" : ""}" data-m="${m}" role="radio" aria-checked="${m === S.focus.work}">${m} min</button>`).join("");
    $$("#presets .segb").forEach((b) => (b.onclick = () => {
      S.focus.work = +b.dataset.m!;
      void save();
      lens();
      $(`#presets [data-m="${S.focus.work}"]`).focus({ preventScroll: true });
      idle();
    }));
  };
  $$("#frecent .chip").forEach((b) => (b.onclick = () => { $<HTMLInputElement>("#ftask").value = b.dataset.t!; }));
  $<HTMLInputElement>("#ftask").onkeydown = (e) => { if (e.key === "Enter") emit("focus-cmd", { action: "start", minutes: S.focus.work, task: (e.target as HTMLInputElement).value }); };
  lens();
  $("#fset").onclick = (e) => { e.preventDefault(); show("settings:focus"); };
}

// ------------------------------------------------------------------ Work day (a Settings section): breaks, calendar, brief

const BREAKS: [keyof Settings["reminders"], string, string][] = [
  ["water", "droplet", "Drink water"], ["stretch", "stretch", "Stand & stretch"], ["eyes", "eye", "Eye break (20-20-20)"], ["posture", "chair", "Posture check"],
];

/** the usual questions on forms; ai/forms.rs knows other ways to say them */
const DETAILS: [string, string][] = [
  ["Full name", "text"], ["Email", "email"], ["Phone", "tel"], ["Date of birth", "date"], ["Street", "text"], ["Address line 2", "text"],
  ["City", "text"], ["State", "text"], ["Postcode", "text"], ["Country", "text"], ["Company", "text"], ["Job title", "text"],
];
async function bindDetails() {
  const box = $("#mdl"), list = await invoke<[string, string][]>("my_details").catch(() => [] as [string, string][]);
  if (!box.isConnected) return;
  const line = (name: string, value: string, type: string, own: boolean) => {
    const el = document.createElement("div");
    el.className = "setting";
    el.innerHTML = `<label class="grow">${esc(name)}</label>${own ? `<button class="mini" title="Remove">${icon("x")}</button>` : ""}<input type="${type}" maxlength="400" autocomplete="off" spellcheck="false" style="width:230px">`;
    const inp = el.querySelector("input")!;
    el.dataset.name = name;
    inp.value = value;
    inp.setAttribute("aria-label", name);
    inp.onchange = () => void keep();
    const x = el.querySelector("button");
    if (x) x.onclick = () => { el.remove(); void keep(); };
    box.append(el);
    return inp;
  };
  const keep = async () => {
    const all = [...box.querySelectorAll<HTMLElement>("[data-name]")].map((e) => [e.dataset.name!, e.querySelector("input")!.value.trim()]).filter((x) => x[1]);
    try { await invoke("my_details_keep", { list: all }); toast("Saved on this PC"); } catch (e) { toast(String(e)); }
  };
  for (const [n, type] of DETAILS) line(n, list.find((x) => x[0] === n)?.[1] ?? "", type, false);
  for (const [n, v] of list) if (!DETAILS.some((x) => x[0] === n)) line(n, v, "text", true);
  const add = () => {
    const k = $<HTMLInputElement>("#mdk"), n = k.value.trim();
    if (!n) { k.focus(); return; }
    const have = [...box.querySelectorAll<HTMLElement>("[data-name]")].find((e) => e.dataset.name!.toLowerCase() === n.toLowerCase());
    k.value = "";
    (have?.querySelector("input") ?? line(n, "", "text", true)).focus();
  };
  $("#mdadd").onclick = add;
  $<HTMLInputElement>("#mdk").onkeydown = (e) => { if (e.key === "Enter") add(); };
}
function workdayHtml() {
  const R = S.reminders;

  return `
    <section class="card">
      <h3>${icon("droplet")} Breaks</h3>
      <div class="setting">
        <span class="ico">${icon("clock")}</span><span class="grow">How often</span>
        <select id="brevery" aria-label="How often he takes a break">${BREAK_EVERY.map((o) => `<option value="${o}" ${S.breakEvery === o ? "selected" : ""}>every ${o} min</option>`).join("")}</select>
      </div>
      ${BREAKS.map(([k, ic, label]) => `
        <div class="setting">
          <span class="ico">${icon(ic)}</span><span class="grow">${label}</span>
          <button class="mini" data-test="${k}" title="See it" aria-label="See him do it: ${label.toLowerCase()}">${icon("play")}</button>
          <label class="switch"><input type="checkbox" data-on="${k}" ${R[k].on ? "checked" : ""}><i></i></label>
        </div>`).join("")}
      <p class="muted">He does it himself, in one go, without a sound or a question: join in or carry on. Only while you're at the desk, never in calls or focus rounds, and always at a natural pause, like when you stop typing.</p>
    </section>
    <section class="card" id="calcard">
      <h3>${icon("calendar")} Meetings</h3>
      <div class="setting"><span class="grow">Classic Outlook on this PC${hint("Reads today's meetings while Outlook is open.", "Times, titles and Teams links. Nothing leaves your PC, and I never open Outlook myself.")}</span><label class="switch"><input type="checkbox" id="cout" ${S.calendar.outlook ? "checked" : ""}><i></i></label></div>
      <div class="setting"><span class="grow">Calendar links<small>New Outlook, Google or iCloud: paste a published .ics link. <a href="#" id="calhow">How do I get one?</a></small></span></div>
      <div class="row gap"><input id="curl" class="grow" placeholder="https://… .ics"><button class="btn" id="cadd">Add</button></div>
      <p class="muted hidden" id="chow">
        <b>New Outlook or Outlook on the web:</b> Settings → Calendar → Shared calendars → Publish a calendar → pick your calendar and "Can view all details" → Publish → copy the ICS link.<br>
        <b>Google Calendar:</b> Settings → your calendar → Integrate calendar → "Secret address in iCal format".<br>
        <b>iCloud:</b> Calendar → share icon next to the calendar → Public Calendar → copy the link.<br>
        Keep the link private: anyone with it can see your calendar. It's stored only on this PC. Some companies switch publishing off; then classic Outlook is the way.
      </p>
      <ul class="list" id="csrc"></ul>
      <ul class="list" id="ctoday"><li class="empty">Looking at your calendar…</li></ul>
      <h4 class="sub-h">Add one by hand</h4>
      <div class="row gap">
        <input type="time" id="mt" aria-label="Meeting time" value="${nextHalfHour()}">
        <input type="text" id="mn" aria-label="Meeting name" placeholder="Standup, 1:1, demo…" class="grow">
        <button class="btn" id="madd">Add</button>
      </div>
      <ul class="list" id="ml"></ul>
      <p class="muted">He tells you 5 min and 1 min before each meeting, with a <b>Join</b> button for Teams, Zoom, Meet and Webex links. Declined, cancelled and "free" ones are skipped.</p>
    </section>
    <section class="card">
      <h3>${icon("bookmark")} Your place</h3>
      <div class="setting"><span class="grow">Hold my place when I'm pulled away${hint("After a call or a break: where you were, and a button back.", "He remembers the window you were working in and the few steps before it, and shows them when you're back from a call of 2 minutes or more, or a break of 10. Right-click → Hold my place leaves yourself a line first. It uses window titles only: no pictures, nothing you type. Chats, mail, private windows, remote desktops and the words you ignore in My day are left out. The steps are kept in memory; while you're away, the window's name and your line are saved on this PC so an update can't lose them.")}</span><label class="switch"><input type="checkbox" id="plc" ${S.place ? "checked" : ""}><i></i></label></div>
    </section>
    <section class="card">
      <h3>${icon("coffee")} Start-of-day brief</h3>
      <div class="setting"><span class="grow">Brief me when my day starts${hint("One bubble: meetings, free time, GitHub and unpushed work, weather.", "Early in each working day: the meetings ahead and how long you'll be in calls, your longest free stretch, GitHub things waiting for you, repos with unpushed work, and the weather. Right-click → Today's brief shows it any time.")}</span><label class="switch"><input type="checkbox" id="brf" ${S.brief ? "checked" : ""}><i></i></label></div>
      <div class="setting"><span class="grow">End it with a fun fact${hint("A new one each day, from Wikipedia.", "One of Wikipedia's \"Did you know\" facts, never the same one twice until you've seen them all. They come with the app, so nothing is fetched. Click it to read the article.")}</span><label class="switch"><input type="checkbox" id="brff" ${S.briefFact ? "checked" : ""}><i></i></label></div>
    </section>`;
}

/** the meetings you added by hand (today's and later) */
function drawMeetings() {
  const el = document.getElementById("ml");
  if (!el) return;
  const meetings = S.meetings.filter((m) => m.date >= today()).sort((a, b) => (a.date + a.time).localeCompare(b.date + b.time));
  el.innerHTML = meetings.map((m) => `<li><b>${m.time}</b><span class="grow">${esc(m.title)}</span><small>${m.date === today() ? "today" : m.date}</small><button class="mini" data-mdel="${m.id}" title="Remove">${icon("x")}</button></li>`).join("");
  el.querySelectorAll<HTMLElement>("[data-mdel]").forEach((b) => (b.onclick = async () => {
    const li = b.closest("li");
    if (li) await collapseAway(li);
    S.meetings = S.meetings.filter((m) => m.id !== b.dataset.mdel);
    await save();
    drawMeetings();
  }));
}

function bindWorkday() {
  const R = S.reminders;
  $<HTMLSelectElement>("#brevery").onchange = (e) => { S.breakEvery = +(e.target as HTMLSelectElement).value; save(); };
  $$("[data-on]").forEach((c) => ((c as HTMLInputElement).onchange = () => { R[c.dataset.on as keyof typeof R].on = (c as HTMLInputElement).checked; save(); }));
  $$("[data-test]").forEach((b) => (b.onclick = () => lab("__remind", b.dataset.test)));
  $<HTMLInputElement>("#brf").onchange = (e) => { S.brief = (e.target as HTMLInputElement).checked; save(); };
  $<HTMLInputElement>("#plc").onchange = (e) => { S.place = (e.target as HTMLInputElement).checked; save(); };
  $<HTMLInputElement>("#brff").onchange = (e) => { S.briefFact = (e.target as HTMLInputElement).checked; save(); };
  $("#madd").onclick = () => {
    const t = $<HTMLInputElement>("#mt").value, n = $<HTMLInputElement>("#mn").value.trim() || "Meeting";
    if (!t) { shake($("#mt")); return; }
    const now = new Date(), [hh, mm] = t.split(":").map(Number);
    const at = new Date(now.getFullYear(), now.getMonth(), now.getDate(), hh, mm);
    const d = at.getTime() < now.getTime() - 60000 ? new Date(at.getTime() + 86400000) : at;
    const date = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    S.meetings = [...S.meetings.filter((m) => m.date >= today()), { id: uid(), time: t, title: n, date }];
    $<HTMLInputElement>("#mn").value = "";
    save().then(drawMeetings);
    toast("Meeting added");
  };
  $<HTMLInputElement>("#mn").onkeydown = (e) => { if (e.key === "Enter") $("#madd").click(); };
  drawMeetings();
  bindCalendar();
}

/** The Calendar card: sources (Outlook, links) with how each is doing, and today's meetings. */
function bindCalendar() {
  const C = S.calendar;
  const hm = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const count = (n: number) => `${n} meeting${n === 1 ? "" : "s"} today and tomorrow`;
  const render = (st: CalState | null) => {
    const src = $("#csrc"), list = $("#ctoday");
    if (!src || !list) return;
    const rows: string[] = [];
    if (C.outlook) {
      const o = st?.sources.find((x) => x.name.startsWith("Outlook"));
      rows.push(`<li><span class="ico">${icon("calendar")}</span><span class="grow">Outlook (classic)<small>${o ? (o.ok ? count(o.count) : esc(o.note)) : "Checking…"}</small></span></li>`);
    }
    C.links.forEach((u, i) => {
      const o = st?.sources[(C.outlook ? 1 : 0) + i];
      rows.push(`<li><span class="ico">${icon("link")}</span><span class="grow">${esc(linkName(u))}<small>${o ? (o.ok ? count(o.count) : esc(o.note)) : "Checking…"}</small></span><button class="mini" data-cdel="${i}" title="Remove">${icon("x")}</button></li>`);
    });
    src.innerHTML = rows.join("");
    $$("[data-cdel]").forEach((b) => (b.onclick = async () => {
      const li = b.closest("li");
      if (li) await collapseAway(li);
      C.links = C.links.filter((_, i) => i !== +b.dataset.cdel!);
      void save();
      render(null);
    }));
    if (!C.outlook && !C.links.length) { list.innerHTML = `<li class="empty">No calendar connected. Turn on Outlook or add a link.</li>`; return; }
    const d = new Date(); d.setHours(0, 0, 0, 0);
    const from = d.getTime(), to = from + 86_400_000;
    const todays = (st?.events ?? []).filter((e) => !e.allDay && e.start < to && e.end > from);
    list.innerHTML = !st ? `<li class="empty">Looking at your calendar…</li>`
      : todays.length ? todays.map((e) => `<li class="${e.end < Date.now() ? "past" : ""}"><b>${hm(e.start)}</b><span class="grow">${esc(e.title)}${e.busy ? "" : " <small>free</small>"}</span>${e.url ? `<small>${icon("link")} Join link</small>` : ""}</li>`).join("")
      : `<li class="empty">No meetings today.</li>`;
  };
  render(null);
  listen<CalState>("calendar-state", (e) => render(e.payload)).then((u) => cleanup.push(u));
  emit("calendar-query");
  $<HTMLInputElement>("#cout").onchange = (e) => { C.outlook = (e.target as HTMLInputElement).checked; void save(); render(null); };
  $("#calhow").onclick = (e) => { e.preventDefault(); $("#chow").classList.toggle("hidden"); };
    const add = async () => {
    const i = $<HTMLInputElement>("#curl"), v = i.value.trim();
    if (!v) { shake(i); return; }
    if (!/^(https|webcal):\/\//i.test(v)) { shake(i); i.dispatchEvent(new Event("blur")); return; }
    if (C.links.includes(v)) { shake(i); return toast("Already added"); }
    const btn = $<HTMLButtonElement>("#cadd");
    btn.disabled = true; btn.textContent = "Checking…";
    try {
      await invoke<string>("calendar_fetch", { url: v });
      C.links = [...C.links, v];
      i.value = "";
      await save();
      render(null);
      toast("Calendar added");
    } catch (err) { toast(String(err).slice(0, 90)); }
    finally { btn.disabled = false; btn.textContent = "Add"; }
  };
  $("#cadd").onclick = () => void add();
  $<HTMLInputElement>("#curl").onkeydown = (e) => { if (e.key === "Enter") void add(); };
  bindPatient($<HTMLInputElement>("#curl"), (v) => !v.trim() || /^(https|webcal):\/\//i.test(v.trim()) ? null : "Paste the https:// or webcal:// link");
}

function nextHalfHour() {
  const d = new Date(Date.now() + 30 * 60000);
  d.setMinutes(d.getMinutes() < 30 ? 30 : 60, 0);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

// ------------------------------------------------------------------ Notes

const COLORS = ["#fff4a8", "#ffd6e0", "#cdeffd", "#d7f5d0", "#eadcff"];
const COLOR_NAMES = ["Yellow", "Pink", "Blue", "Green", "Lilac"];
// a half-typed note survives another tab, and closing the window
const DRAFT = "deskbud.notedraft";
async function notes() {
  let list = await loadNotes();
  if (current !== "notes") return; // switched tabs while loading
  let live = true;
  cleanup.push(() => { live = false; });
  let color = COLORS[0];
  // one change at a time, each on the list as it is now: notes also come from your phone and from
  // text dropped on him, and saving this window's copy would wipe those
  let queue = Promise.resolve();
  const change = (f: (now: Note[]) => Note[]) => (queue = queue.then(async () => { list = f(await loadNotes()); await saveNotes(list); }).catch(() => toast("Couldn't save the note")));
  const draw = (focusBox = false) => {
    view.innerHTML = `
      <section class="card">
        <textarea id="nt" rows="3" placeholder="Jot something down… (Ctrl+Enter to save)"></textarea>
        <div class="row gap"><div class="swatches">${COLORS.map((c, i) => `<button class="sw ${c === color ? "on" : ""}" data-c="${c}" style="background:${c}" aria-label="${COLOR_NAMES[i]} note" aria-pressed="${c === color}" title="${COLOR_NAMES[i]}"></button>`).join("")}</div><span class="grow"></span><button class="btn primary" id="nadd">Add note</button></div>
      </section>
      <div class="notes">${list.length ? list.map((n) => `
        <article class="note" style="background:${n.color}" data-id="${n.id}">
          <div contenteditable="true" spellcheck="false" role="textbox" aria-multiline="true" aria-label="Note">${esc(n.text)}</div>
          <footer><small>${new Date(n.ts).toLocaleString([], { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" })}</small>
          <span class="grow"></span><button class="mini" data-show title="Buddy holds it up">${icon("hand")}</button><button class="mini" data-copy title="Copy">${copySwap()}</button><button class="mini" data-del title="Delete">${icon("x")}</button></footer>
        </article>`).join("") : `<p class="muted center">No notes yet.</p>`}</div>`;
    const box = $<HTMLTextAreaElement>("#nt");
    box.value = localStorage.getItem(DRAFT) ?? "";
    box.oninput = () => localStorage.setItem(DRAFT, box.value);
    $$(".sw").forEach((b) => (b.onclick = () => { $$(".sw").forEach((x) => { x.classList.toggle("on", x === b); x.setAttribute("aria-pressed", String(x === b)); }); color = b.dataset.c!; }));
    const add = async () => {
      const t = box.value.trim();
      if (!t) { shake(box); return; }
      localStorage.removeItem(DRAFT); box.value = "";
      await change((l) => [{ id: uid(), text: t, color, ts: Date.now() }, ...l]);
      if (current === "notes") draw(true);
    };
    $("#nadd").onclick = add;
    bindScrollFade(view.querySelector(".notes"));
    box.onkeydown = (e) => { if (e.key === "Enter" && e.ctrlKey) add(); };
    if (focusBox) startIn(box);
    $$(".note").forEach((card) => {
      const id = card.dataset.id!;
      const body = card.querySelector("[contenteditable]") as HTMLElement;
      const text = () => body.innerText.trim();
      let saved = text(), t = 0;
      const keep = () => {
        clearTimeout(t);
        const now = text();
        if (now === saved) return;
        saved = now;
        void change((l) => l.map((n) => (n.id === id ? { ...n, text: now } : n)));
      };
      // saved while you type too: Alt+F4 doesn't wait for the field to lose focus
      body.oninput = () => { clearTimeout(t); t = window.setTimeout(keep, 500); };
      body.onblur = keep;
      (card.querySelector("[data-del]") as HTMLElement).onclick = async () => {
        clearTimeout(t);
        await dustAway(card);
        let slot: UndoSlot<Note> | null = null;
        await change((l) => {
          const i = l.findIndex((x) => x.id === id);
          if (i >= 0) slot = undoPush(l[i], i, Date.now());
          return l.filter((x) => x.id !== id);
        });
        if (live && !list.length) draw();
        if (!slot) return;
        const gone: UndoSlot<Note> = slot;
        // back into the notes as they are by then; another tab may be open, so only drawn on this one
        showUndoToast(async () => {
          await change((l) => (l.some((x) => x.id === id) ? l : undoRestore(l, gone)));
          if (live) draw();
        });
      };
      const copyBtn = card.querySelector("[data-copy]") as HTMLElement;
      copyBtn.onclick = () => copyText(text(), "Copied", copyBtn);
      (card.querySelector("[data-show]") as HTMLElement).onclick = () => lab("holdNote", { text: text().slice(0, 120) });
    });
  };
  listen<Note[]>("notes-changed", (e) => {
    const same = JSON.stringify(e.payload) === JSON.stringify(list);
    list = e.payload;
    // not under your fingers: a note you're editing is drawn again when you're done
    if (!same && current === "notes" && !document.activeElement?.closest(".note")) { const typing = document.activeElement?.id === "nt"; draw(typing); }
  }).then((u) => cleanup.push(u));
  draw(true);
}

// ------------------------------------------------------------------ Clipboard

async function clipboard() {
  let q = "";
  const row = (t: string, i: number, pinned: boolean) => `
      <li class="clip${pinned ? " pinned" : ""}" data-i="${i}" tabindex="0" title="Click to copy">
        <pre>${esc(t.length > 400 ? t.slice(0, 400) + "…" : t)}</pre>
        <button class="mini" data-copy title="Copy">${copySwap()}</button>
        <button class="mini pin" data-pin="${i}" title="${pinned ? "Unpin" : "Pin: keep it, even after a restart"}" aria-pressed="${pinned}">${icon("star")}</button>
        ${pinned ? "" : `<button class="mini" data-del="${i}" title="Remove">${icon("x")}</button>`}
      </li>`;
  const draw = async () => {
    const [items, pins] = await Promise.all([invoke<string[]>("clip_history").catch(() => [] as string[]), invoke<string[]>("clip_pins").catch(() => [] as string[])]);
    if (current !== "clipboard") return; // switched tabs while loading
    const has = (t: string) => t.toLowerCase().includes(q.toLowerCase());
    const p = pins.filter(has), f = items.filter((t) => has(t) && !pins.includes(t));
    const all = [...p, ...f];
    $("#cl").innerHTML = (p.length ? `<li class="clip-h">${icon("star")} Pinned</li>` + p.map((t, i) => row(t, i, true)).join("") + (f.length ? `<li class="clip-h">Recent</li>` : "") : "")
      + (f.length ? f.map((t, i) => row(t, p.length + i, false)).join("")
        : p.length ? "" : `<li class="empty">${items.length ? "Nothing matches." : "Copy some text and it'll show up here (last 30, kept in memory only). Star one to keep it."}</li>`);
    const clips = $$("#cl .clip");
    clips.forEach((li, k) => {
      const t = all[+li.dataset.i!];
      const copyBtn = li.querySelector<HTMLElement>("[data-copy]");
      const copy = async () => {
        await copyText(t, "Copied to clipboard", copyBtn);
      };
      li.onclick = async (e) => {
        const el = e.target as HTMLElement;
        if (el.closest("[data-del]")) {
          const index = all.indexOf(t);
          await dustAway(li);
          await invoke("clip_remove", { text: t });
          draw();
          showUndoToast(async () => {
            await invoke("clip_restore", { text: t, index: Math.max(0, index) });
            draw();
          });
          return;
        }
        if (el.closest("[data-pin]")) {
          const on = !pins.includes(t);
          try { await invoke("clip_pin", { text: t, on }); toast(on ? "Pinned. It's kept, encrypted, on this PC" : "Unpinned"); } catch (err) { toast(String(err)); }
          draw(); return;
        }
        await copy();
      };
      li.onkeydown = (e) => {
        if (e.key === "Enter" || e.key === " ") { e.preventDefault(); void copy(); }
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          e.preventDefault();
          const next = clips[k + (e.key === "ArrowDown" ? 1 : -1)];
          next?.focus();
        }
      };
    });
  };
  view.innerHTML = `
    <div class="row gap"><input id="cq" class="grow" placeholder="Search clipboard history…"><button class="btn" id="cc" title="Hold to clear recent copies; pinned clips stay">Clear recent</button></div>
    <ul class="list clips" id="cl"></ul>
    <div class="setting"><span class="grow">${keyCaps(keysOf("paste"))} pastes as plain text<small>Without fonts, colours or links. <a href="#" data-go="settings:keys">Change the keys</a></small></span><label class="switch"><input type="checkbox" id="pp" ${S.plainPaste ? "checked" : ""}><i></i></label></div>
    <div class="setting"><span class="grow">Smart clipboard${hint("When you copy a token, a timestamp or a colour, I say what it is.", "When a token expires, what time a timestamp is here, the colour as a swatch, and buttons to prettify JSON or decode text. It all happens on this PC; a token itself is never shown or stored. Click a note away twice and that kind stops.")}</span><label class="switch"><input type="checkbox" id="scl" ${S.smartClip ? "checked" : ""}><i></i></label></div>`;
  $<HTMLInputElement>("#pp").onchange = (e) => { S.plainPaste = (e.target as HTMLInputElement).checked; save(); };
  $<HTMLInputElement>("#scl").onchange = (e) => { S.smartClip = (e.target as HTMLInputElement).checked; save(); };
  $<HTMLInputElement>("#cq").oninput = (e) => { q = (e.target as HTMLInputElement).value; draw(); };
  $<HTMLInputElement>("#cq").onkeydown = (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); $<HTMLElement>("#cl .clip")?.focus(); }
  };
  bindHold($<HTMLButtonElement>("#cc"), () => { void invoke("clip_remove", { text: null }).catch(() => {}).then(() => draw()); }, "Hold to clear recent copies. Pinned clips stay.");
  startIn($("#cq"));
  listen("clipboard", () => draw()).then((u) => cleanup.push(u));
  draw();
  cleanup.push(bindScrollFade($("#cl")));
}

// ------------------------------------------------------------------ Automations: "when X happens, do Y" (src-tauri/src/ai/auto.rs)

interface AutoShown { id: number; on: boolean; said: string; when: string; doing: string; every: boolean; timed: boolean; next: number; runs: number; last: { at: number; ok: boolean; text: string } | null; note: string; kind: string }
interface AutoCard { auto: { every: boolean }; show: AutoShown }

const AUTO_ICON: Record<string, string> = {
  time: "clock", call_start: "phone", call_end: "phone", meeting: "calendar", claude_done: "check", claude_asks: "chat", ci_fail: "branch", review: "branch", focus_end: "headphones", screenshot: "camera", download: "download", file: "folder",
  message: "chat", mail: "send", battery_low: "charging", battery_full: "charging", plugged: "plug", unplugged: "plug", headphones: "headphones", headphones_out: "headphones", screen_in: "monitor", screen_out: "monitor", usb: "plug", wifi: "globe", offline: "globe", online: "globe",
  copy: "copy", phrase: "mic", screen: "eye", lock: "laptop", unlock: "laptop", startup: "laptop", app_open: "external", app_close: "x",
};
const AUTO_IDEAS = [
  "When my call ends, unmute the sound", "Every weekday at 9, open Outlook and Teams", "When a PDF downloads, move it to Documents", "When I lock the PC, pause the music",
  "When Claude finishes, tell me on my phone", "When the battery drops below 20%, dim the screen", "When the download finishes, shut down the PC", "When I copy a link, save it as a note",
];

async function automations() {
  let cards: AutoCard[] = [], editing: AutoShown | null = null, turn = 0;
  view.innerHTML = `
    <section class="card au-new">
      <h3><label for="aut">When something happens, I'll do the rest</label></h3>
      <form class="row gap" id="auf"><input id="aut" class="grow" maxlength="400" autocomplete="off" spellcheck="true" placeholder="When my call ends, unmute the sound"><button class="btn primary" id="aug">Set it up</button></form>
      <div id="aud" aria-live="polite"></div>
    </section>
    <ul class="list au-list" id="aul"></ul>
    <section class="au-ideas"><p class="muted">Try one, or say it your own way</p><div class="chips">${AUTO_IDEAS.slice(0, 5).map((t) => `<button class="chip" data-t="${esc(t)}">${esc(t)}</button>`).join("")}</div></section>
    <p class="muted center">You can also say these to me, or send them from your phone. They run on this PC only, and I always ask before I send or delete anything.</p>`;
  const box = $<HTMLInputElement>("#aut"), out = $("#aud"), go = $<HTMLButtonElement>("#aug");

  const reset = () => { cards = []; editing = null; box.value = ""; out.innerHTML = ""; go.textContent = "Set it up"; };
  const line = (a: AutoShown) => `<span class="au-ico">${icon(AUTO_ICON[a.kind] ?? "zap")}</span><span class="grow"><b>${esc(a.when)}</b><span class="au-do">${esc(a.doing)}</span></span>`;

  const drawDraft = (say = "") => {
    out.innerHTML = (say ? `<p class="au-say">${esc(say)}</p>` : "") + cards.map(({ auto, show: a }, i) => `
      <div class="au-draft">${line(a)}
        ${a.timed ? "" : `<div class="au-often" role="group" aria-label="How often"><button type="button" data-every="${i}:1" aria-pressed="${auto.every}">Every time</button><button type="button" data-every="${i}:0" aria-pressed="${!auto.every}">Just once</button></div>`}
        ${a.note ? `<p class="muted">${esc(a.note)}</p>` : ""}
      </div>`).join("")
      + (cards.length ? `<div class="row gap au-btns"><button class="btn primary" id="auy">${editing ? "Save it" : "Turn it on"}</button><button class="btn" id="aun">Never mind</button></div>` : "");
    $$("[data-every]").forEach((b) => (b.onclick = () => { const [i, e] = b.dataset.every!.split(":"); cards[+i].auto.every = e === "1"; drawDraft(say); }));
    if (!cards.length) return;
    $("#aun").onclick = () => { reset(); box.focus(); };
    $("#auy").onclick = async () => {
      try {
        await invoke("auto_save", { autos: cards.map((c) => c.auto), replaces: editing?.id ?? null });
        toast(editing ? "Saved" : cards.length > 1 ? "They're on" : "It's on");
        reset();
      } catch (e) { drawDraft(String(e)); }
    };
  };

  $("#auf").onsubmit = async (e) => {
    e.preventDefault();
    const text = box.value.trim();
    if (!text) { box.focus(); return; }
    const my = ++turn;
    go.disabled = true; cards = [];
    // (his model may have to load for this one)
    const slow = setTimeout(() => { if (my === turn) out.innerHTML = `<p class="au-say">Working out what you mean…</p>`; }, 250);
    const r = await invoke<{ say?: string; cards?: AutoCard[] }>("auto_draft", { text }).catch(() => ({ say: "Something went wrong with that one. Try again?" } as { say?: string; cards?: AutoCard[] }));
    clearTimeout(slow);
    if (my !== turn || current !== "automations") return;
    go.disabled = false;
    cards = r.cards ?? [];
    drawDraft(r.say);
    if (cards.length) $("#auy").focus(); else box.focus();
  };
  box.oninput = () => { if (cards.length || out.innerHTML) { cards = []; out.innerHTML = ""; } };
  const fill = (t: string) => { box.value = t; cards = []; out.innerHTML = ""; box.focus(); box.setSelectionRange(t.length, t.length); view.scrollTo({ top: 0, behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" }); };
  $$(".au-ideas .chip").forEach((c) => (c.onclick = () => { editing = null; go.textContent = "Set it up"; fill(c.dataset.t!); }));

  const nextAt = (t: number) => {
    const d = new Date(t * 1000), days = Math.round((new Date(d).setHours(0, 0, 0, 0) - new Date().setHours(0, 0, 0, 0)) / 86_400_000);
    return `${days === 0 ? "today" : days === 1 ? "tomorrow" : d.toLocaleDateString([], days < 7 ? { weekday: "long" } : { day: "numeric", month: "short" })} at ${d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}`;
  };
  const how = (a: AutoShown) => [
    a.timed ? "" : a.every ? "Every time" : "Just once",
    a.on && a.timed && a.next ? `Next ${nextAt(a.next)}` : "",
    a.last ? `<span class="${a.last.ok ? "" : "au-bad"}" title="${esc(a.last.text)}">${a.last.ok ? "Ran" : "Didn't work"} ${whenAgo(a.last.at * 1000)}${a.last.ok ? "" : `: ${esc(a.last.text)}`}</span>` : a.timed ? "" : "Hasn't run yet",
  ].filter(Boolean).join(" · ");
  const draw = async () => {
    const r = await invoke<{ autos: AutoShown[]; edit: string }>("auto_list").catch(() => ({ autos: [] as AutoShown[], edit: "" }));
    if (current !== "automations") return;
    if (r.edit) fill(r.edit); // "Change it", on his bubble
    $("#aul").innerHTML = r.autos.map((a) => `
      <li class="${a.on ? "" : "off"}" data-id="${a.id}">${line(a)}
        <label class="switch" title="${a.on ? "On" : "Off"}"><input type="checkbox" data-on ${a.on ? "checked" : ""} aria-label="${esc(`${a.when}: ${a.doing}`)}"><i></i></label>
        <span class="au-foot"><small>${how(a)}</small><button class="mini" data-try title="Try it now">${icon("play")}</button><button class="mini" data-edit title="Change it">${icon("pencil")}</button><button class="mini" data-del title="Delete">${icon("trash")}</button></span>
      </li>`).join("");
    $$("#aul li").forEach((li) => {
      const a = r.autos.find((x) => x.id === +li.dataset.id!)!;
      const el = <T extends HTMLElement>(s: string) => li.querySelector(s) as T;
      el<HTMLInputElement>("[data-on]").onchange = (e) => void invoke("auto_set", { id: a.id, on: (e.target as HTMLInputElement).checked });
      el("[data-try]").onclick = () => invoke("auto_try", { id: a.id }).then(() => toast("Trying it…"), (e) => toast(String(e)));
      el("[data-edit]").onclick = () => { fill(a.said); editing = a; go.textContent = "Update"; };
      el("[data-del]").onclick = (e) => {
        const b = e.currentTarget as HTMLElement;
        if (!b.dataset.sure) { b.dataset.sure = "1"; b.classList.add("sure"); b.textContent = "Delete?"; setTimeout(() => { if (b.isConnected) { delete b.dataset.sure; b.classList.remove("sure"); b.innerHTML = icon("trash"); } }, 3000); return; }
        void invoke("auto_delete", { id: a.id });
        if (editing?.id === a.id) reset();
      };
    });
  };
  listen("auto:changed", () => draw()).then((u) => cleanup.push(u));
  await draw();
  startIn(box);
}

// ------------------------------------------------------------------ Phone: text, links and files to your phone (Telegram)

type PhoneFile = { path: string; name: string; size: number; state: "ready" | "sending" | "sent" | "error" | "skip"; note: string };
const PHONE_MAX_OUT = 50 * 1024 * 1024; // notify.rs MAX_OUT: Telegram's limit for a bot's uploads
const PHONE_MAX_TEXT = 4000;            // notify.rs send_note: longer goes as a .txt file
// kept while you switch tabs, and while files are still going
let phoneDraft = "";
let phoneFiles: PhoneFile[] = [];
let phoneFilesBusy = false;
let phoneTextBusy = false;
let phoneTextErr = "";
let phoneRedrawText: (() => void) | null = null;
/** set while the Phone tab is open: redraw the file list, take dropped paths, show a drag over the window */
let phoneDrawFiles: (() => void) | null = null;
let phoneTake: ((paths: string[]) => void) | null = null;
let phoneDragging: ((on: boolean) => void) | null = null;
/** set while Settings → Buddy is open: import a dropped pack path */
let packTake: ((paths: string[]) => void) | null = null;
let packDragging: ((on: boolean) => void) | null = null;

const fmtSize = (n: number) => n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${Math.round(n / 1024)} KB` : `${(n / 1024 / 1024).toFixed(n < 10 * 1024 * 1024 ? 1 : 0)} MB`;
const isUrl = (t: string) => /^https?:\/\/\S+$/i.test(t.trim());
const whenAgo = (ts: number) => {
  const s = Math.max(0, (Date.now() - ts) / 1000);
  if (s < 45) return "just now";
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min ago`;
  if (s < 12 * 3600) return `${Math.round(s / 3600)} h ago`;
  const d = new Date(ts);
  return `${d.toLocaleDateString([], { day: "numeric", month: "short" })}, ${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
};

/** Paths (a drop, the Open dialog, "Use again") to the list: what can't go says why, at once. */
async function phoneQueue(paths: string[]) {
  const have = new Set(phoneFiles.map((f) => f.path.toLowerCase()));
  const fresh = [...new Set(paths)].filter((p) => !have.has(p.toLowerCase()));
  if (!fresh.length) return;
  const infos = await invoke<{ path: string; name: string; size: number; dir: boolean; exists: boolean }[]>("file_infos", { paths: fresh }).catch(() => []);
  for (const i of infos) {
    const f: PhoneFile = { path: i.path, name: i.name, size: i.size, state: "ready", note: "" };
    if (!i.exists) Object.assign(f, { state: "skip", note: "Can't find it any more" });
    else if (i.dir) Object.assign(f, { size: 0, state: "skip", note: "A folder: zip it first (right-click → Compress to ZIP), then add the zip" });
    else if (i.size === 0) Object.assign(f, { state: "skip", note: "Empty file: nothing to send" });
    else if (i.size > PHONE_MAX_OUT) Object.assign(f, { state: "skip", note: `Too big: Telegram lets a bot send files up to 50 MB` });
    phoneFiles.push(f);
    if (f.state === "skip") shake(document.getElementById("phdrop"));
  }
  phoneDrawFiles?.();
}

/** Send what's ready (and retry what failed), one file at a time so each shows how it went. */
async function phoneSendFiles() {
  if (phoneFilesBusy) return;
  const todo = phoneFiles.filter((f) => f.state === "ready" || f.state === "error");
  if (!todo.length) return;
  phoneFilesBusy = true;
  let ok = 0, bad = 0;
  for (const f of todo) {
    if (!phoneFiles.includes(f)) continue; // removed meanwhile
    f.state = "sending"; f.note = ""; phoneDrawFiles?.();
    try {
      await invoke("tg_send_files", { paths: [f.path] });
      f.state = "sent"; ok++;
      addPhoneLog([{ dir: "out", kind: "file", path: f.path, name: f.name, size: f.size }]);
    } catch (e) {
      f.state = "error"; f.note = String(e); bad++;
    }
    phoneDrawFiles?.();
  }
  phoneFilesBusy = false;
  phoneDrawFiles?.();
  if (!bad) {
    toast(ok > 1 ? `${ok} files on your phone` : "On your phone");
    // the sent ones leave the list after a moment (unless something new is going)
    setTimeout(() => { if (!phoneFilesBusy) { phoneFiles = phoneFiles.filter((f) => f.state !== "sent"); phoneDrawFiles?.(); } }, 2500);
  } else toast(ok ? `Sent ${ok}, ${bad} didn't go` : bad > 1 ? `${bad} files didn't go` : "That didn't go");
}

async function phone() {
  const t = await invoke<TgStatus>("tg_status").catch(() => null);
  if (current !== "phone") return; // switched tabs while loading
  if (!t) { view.innerHTML = `<section class="card"><p class="muted warn">Couldn't read the phone settings.</p></section>`; return; }
  if (!t.linked) {
    view.innerHTML = `
      <section class="card ph-empty">
        <div class="ph-hero">${icon("phone")}</div>
        <h3>Send things to your phone</h3>
        <p class="muted">Text, links, photos and files go from this PC to your phone through a Telegram bot of your own, with no server in between. Whatever you send the bot comes back here. Setting it up takes about a minute.</p>
        <button class="btn primary" id="phgo">Set up in Settings</button>
      </section>`;
    $("#phgo").onclick = () => openTelegramSettings();
    return;
  }
  view.innerHTML = `
    <section class="card">
      <p class="muted warn ph-err">${esc(t.error)}</p>
      <h3>Send to your phone</h3>
      <textarea id="phtext" rows="3" placeholder="Type or paste a note, a link, an address, a code…"></textarea>
      <div class="row gap">
        <button class="btn" id="phpaste" title="Paste the last thing you copied">${icon("clipboard")}Paste</button>
        <span class="grow ph-count" id="phcount" aria-live="polite"></span>
        <button class="btn primary" id="phsend">${icon("send")}Send</button>
      </div>
      <p class="muted" id="phthint"></p>
      <div class="drop-wrap" id="phdropwrap">
      <button class="ph-drop" id="phdrop" type="button">${icon("upload")}<b>Drop files here, or choose them</b><small>Up to 50 MB each</small></button>
      </div>
      <ul class="list ph-files" id="phfiles"></ul>
      <div class="row gap ph-fbar" id="phfbar"><span class="grow muted" id="phfsum"></span><button class="btn" id="phfclear">Clear</button><button class="btn primary" id="phfsend">${icon("send")}Send</button></div>
    </section>
    <section class="card">
      <div class="row"><h3 class="grow ph-h">Recent</h3><button class="btn ph-small" id="phlclear">Clear</button></div>
      <ul class="list ph-log" id="phlog"></ul>
    </section>
    <p class="muted go-set"><a href="#" id="phset">${icon("gear")}${t.handoff ? "Linked to" : "Sending only, to"} @${esc(t.bot)}</a></p>`;

  $("#phset").onclick = (e) => { e.preventDefault(); openTelegramSettings(); };

  // ---- text
  const ta = $<HTMLTextAreaElement>("#phtext"), sendB = $<HTMLButtonElement>("#phsend"), hint = $("#phthint"), count = $("#phcount");
  ta.value = phoneDraft;
  const drawText = () => {
    const v = ta.value.trim(), n = [...v].length, long = n > PHONE_MAX_TEXT;
    count.textContent = n > PHONE_MAX_TEXT * 0.75 ? `${n.toLocaleString()} / ${PHONE_MAX_TEXT.toLocaleString()}` : "";
    count.classList.toggle("over", long);
    sendB.disabled = !n || phoneTextBusy;
    sendB.innerHTML = phoneTextBusy ? "Sending…" : `${icon("send")}${long ? "Send as a file" : "Send"}`;
    hint.classList.toggle("warn", !!phoneTextErr);
    hint.innerHTML = phoneTextErr ? esc(phoneTextErr)
      : long ? "Too long for one Telegram message, so it goes as a .txt file you can open on your phone."
        : `<kbd>Ctrl</kbd> + <kbd>Enter</kbd> sends. ${isUrl(v) ? "A link opens on your phone with one tap." : "Long-press it on your phone to copy."}`;
  };
  const sendText = async () => {
    const v = ta.value.trim();
    if (!v || phoneTextBusy) return;
    phoneTextBusy = true; phoneTextErr = ""; drawText();
    try {
      await invoke([...v].length > PHONE_MAX_TEXT ? "tg_send_text_file" : "tg_send_note", { text: v });
      addPhoneLog([{ dir: "out", kind: "text", text: v }]);
      // cleared only if you didn't change it while it was going (the tab may have been reopened)
      if (phoneDraft.trim() === v) phoneDraft = "";
      const box = view.querySelector<HTMLTextAreaElement>("#phtext");
      if (box && box.value.trim() === v) box.value = "";
      toast("On your phone");
    } catch (e) { phoneTextErr = String(e); toast("That didn't go"); }
    phoneTextBusy = false;
    phoneRedrawText?.();
  };
  ta.oninput = () => { phoneDraft = ta.value; phoneTextErr = ""; drawText(); };
  ta.onkeydown = (e) => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); void sendText(); } };
  sendB.onclick = () => void sendText();
  $("#phpaste").onclick = async () => {
    const last = (await invoke<string[]>("clip_history").catch(() => [] as string[]))[0]
      ?? await navigator.clipboard.readText().catch(() => "");
    if (!last) { toast("Nothing copied yet"); return; }
    ta.focus();
    ta.setRangeText(last, ta.selectionStart, ta.selectionEnd, "end");
    ta.dispatchEvent(new Event("input"));
  };
  phoneRedrawText = drawText;
  drawText();
  if (!phoneDraft) startIn(ta);

  // ---- files
  const drop = $<HTMLButtonElement>("#phdrop");
  const choose = async () => {
    const paths = await invoke<string[]>("pick_files", { title: "Send to your phone" }).catch(() => [] as string[]);
    if (paths.length) await phoneQueue(paths);
  };
  drop.onclick = () => void choose();
  phoneDrawFiles = () => {
    const ul = $("#phfiles");
    if (!ul) return;
    const stateText = (f: PhoneFile) => f.state === "sending" ? "Sending…" : f.state === "sent" ? "On your phone" : f.note || fmtSize(f.size);
    ul.innerHTML = phoneFiles.map((f, i) => `
      <li class="ph-file ${f.state}" data-i="${i}">
        <span class="ico">${icon(f.state === "sent" ? "check" : f.state === "error" || f.state === "skip" ? "alert" : "note")}</span>
        <span class="grow"><span class="ph-name" title="${esc(f.path)}">${esc(f.name)}</span><small title="${esc(stateText(f))}">${f.state === "ready" || f.state === "sending" || f.state === "sent" ? esc(stateText(f)) : `${f.size ? fmtSize(f.size) + " · " : ""}${esc(f.note)}`}</small></span>
        ${f.state === "sending" ? `<span class="ph-spin" aria-label="Sending"></span>` : `<button class="mini" data-rm="${i}" title="Remove" ${phoneFilesBusy && f.state !== "skip" && f.state !== "sent" ? "disabled" : ""}>${icon("x")}</button>`}
      </li>`).join("");
    ul.querySelectorAll<HTMLButtonElement>("[data-rm]").forEach((b) => (b.onclick = () => { phoneFiles.splice(+b.dataset.rm!, 1); phoneDrawFiles?.(); }));
    const go = phoneFiles.filter((f) => f.state === "ready" || f.state === "error");
    const bytes = go.reduce((s, f) => s + f.size, 0);
    $("#phfbar").hidden = !phoneFiles.length;
    const failed = go.some((f) => f.state === "error");
    $("#phfsum").textContent = phoneFilesBusy ? `Sending ${phoneFiles.filter((f) => f.state === "sent").length + 1} of ${phoneFiles.filter((f) => f.state !== "skip").length}…`
      : go.length ? `${go.length} ${go.length > 1 ? "files" : "file"} · ${fmtSize(bytes)}` : "";
    const sb = $<HTMLButtonElement>("#phfsend");
    sb.disabled = phoneFilesBusy || !go.length;
    sb.innerHTML = phoneFilesBusy ? "Sending…" : `${icon(failed ? "refresh" : "send")}${failed ? "Try again" : go.length > 1 ? `Send ${go.length}` : "Send"}`;
    $<HTMLButtonElement>("#phfclear").disabled = phoneFilesBusy;
  };
  $("#phfsend").onclick = () => void phoneSendFiles();
  $("#phfclear").onclick = () => { if (!phoneFilesBusy) { phoneFiles = []; phoneDrawFiles?.(); } };
  phoneTake = (paths) => {
    playDropFx(drop, paths.map(formatChip), drop.parentElement ?? drop);
    void phoneQueue(paths);
  };
  phoneDragging = (on) => drop.classList.toggle("over", on);
  phoneDrawFiles();

  // ---- recent, both ways
  const drawLog = () => {
    const ul = $("#phlog");
    if (!ul || !ta.isConnected) return; // a listener outliving this render
    const list = loadPhoneLog();
    $<HTMLButtonElement>("#phlclear").hidden = !list.length;
    if (!list.length) {
      ul.innerHTML = `<li class="empty">What you send to your phone, and what it sends here, shows up here.</li>`;
      return;
    }
    ul.innerHTML = list.map((it) => {
      const out = it.dir === "out", link = it.kind === "text" && isUrl(it.text ?? "");
      const what = it.kind === "file"
        ? `<span class="ph-name" title="${esc(it.path ?? "")}">${esc(it.name ?? "File")}</span>${it.text ? `<span class="ph-text">“${esc(it.text)}”</span>` : ""}`
        : `<span class="ph-text${link ? " link" : ""}">${esc((it.text ?? "").slice(0, 600))}</span>`;
      const acts = it.kind === "text"
        ? [`<button class="mini" data-act="copy" title="Copy">${copySwap()}</button>`,
          link ? `<button class="mini" data-act="open" title="Open">${icon("external")}</button>` : "",
          out ? `<button class="mini" data-act="again" title="Put it back in the box above to send again">${icon("repeat")}</button>` : ""]
        : [!out ? `<button class="mini" data-act="open" title="Open">${icon("external")}</button>` : "",
          `<button class="mini" data-act="reveal" title="Show in folder">${icon("folder")}</button>`,
          out ? `<button class="mini" data-act="again" title="Add it to the files above to send again">${icon("repeat")}</button>` : ""];
      return `
        <li class="ph-item ${it.dir}" data-id="${esc(it.id)}">
          <span class="ico" title="${out ? "To your phone" : "From your phone"}">${icon(out ? "send" : "download")}</span>
          <span class="grow">${what}<small>${out ? "To phone" : "From phone"} · ${whenAgo(it.ts)}${it.size ? ` · ${fmtSize(it.size)}` : ""}</small></span>
          <span class="ph-acts">${acts.join("")}<button class="mini" data-act="rm" title="Remove from the list">${icon("x")}</button></span>
        </li>`;
    }).join("");
    ul.querySelectorAll<HTMLButtonElement>("[data-act]").forEach((b) => (b.onclick = async () => {
      const it = list.find((x) => x.id === b.closest<HTMLElement>("li")!.dataset.id);
      if (!it) return;
      switch (b.dataset.act) {
        case "copy": await copyText(it.text ?? "", "Copied", b); break;
        case "open": {
          const ok = await invoke<boolean>("shell_open", { target: it.kind === "file" ? it.path : it.text?.trim() }).catch(() => false);
          if (!ok) toast(it.kind === "file" ? "Can't open it: was it moved or deleted?" : "Couldn't open that");
          break;
        }
        case "reveal": {
          const ok = await invoke<boolean>("reveal_file", { path: it.path }).catch(() => false);
          if (!ok) toast("Can't find it: was it moved or deleted?");
          break;
        }
        case "again":
          if (it.kind === "text") {
            ta.value = it.text ?? ""; phoneDraft = ta.value; phoneTextErr = ""; drawText();
            ta.scrollIntoView({ block: "center", behavior: "smooth" }); ta.focus();
          } else if (it.path) {
            await phoneQueue([it.path]);
            drop.scrollIntoView({ block: "center", behavior: "smooth" });
          }
          break;
        case "rm": {
          const li = b.closest("li");
          if (li) await collapseAway(li);
          removePhoneLog(it.id); drawLog();
          break;
        }
      }
    }));
  };
  bindHold($<HTMLButtonElement>("#phlclear"), () => { clearPhoneLog(); drawLog(); }, "Hold to clear the phone history.");
  drawLog();
  // this window's sends, what arrives from your phone (written by his window), and the times going stale
  const redraw = () => drawLog();
  window.addEventListener(PHONE_LOG_EVENT, redraw);
  listen(PHONE_LOG_EVENT, redraw).then((u) => cleanup.push(u));
  const tick = window.setInterval(drawLog, 60_000);
  cleanup.push(() => {
    window.removeEventListener(PHONE_LOG_EVENT, redraw);
    clearInterval(tick);
    phoneDrawFiles = phoneTake = phoneDragging = phoneRedrawText = null;
  });
}

/** Settings, scrolled to "Alerts on my phone". */
function openTelegramSettings() { show("settings:phone"); }

// ------------------------------------------------------------------ My day: Day, Week and Agents
// Each is one question answered on one screen: how is my day going, how was my week, who needs me.
// Pictures are small here and open whole (viewer.ts); nothing is stacked under something else.

let dayIdx = 0; // 0 = most recent day
let weekIdx = 0; // 0 = this week
let dayMode: "day" | "week" | "agents" = "day";
const isPreview = () => location.pathname.includes("panel-preview") || !!(window as any).previewReady;

/** The line at the top of all three: which day or week on the left, which of the three on the right. */
function dayBar(label: string, agents: boolean, earlier?: boolean, later?: boolean) {
  const seg = (m: typeof dayMode, name: string, more = "") => `<button type="button" class="segb ${dayMode === m ? "on" : ""}" data-mode="${m}" aria-pressed="${dayMode === m}">${name}${more}</button>`;
  const step = (id: string, title: string, ic: string, on: boolean) => `<button type="button" class="mini" id="${id}" title="${title}" aria-label="${title}" ${on ? "" : "disabled"}>${icon(ic)}</button>`;
  return `
    <div class="day-nav">
      ${earlier === undefined ? "" : step("dprev", "Earlier", "chevL", earlier)}<h2>${label}</h2>${later === undefined ? "" : step("dnext", "Later", "chevR", later)}
      <span class="grow"></span>
      <div class="seg" role="group" aria-label="Show">${seg("day", "Day")}${seg("week", "Week")}${agents ? seg("agents", "Agents", `<span class="seg-n" id="agCount" hidden></span>`) : ""}</div>
    </div>`;
}
/** what keeps the open one current: the agents or their number, and today's counting */
let closeDay = () => {};
function bindDayBar(agents: boolean) {
  $$("[data-mode]").forEach((b) => (b.onclick = () => {
    if (dayMode === b.dataset.mode) return;
    dayMode = b.dataset.mode as typeof dayMode;
    void day().then(() => $(`[data-mode="${dayMode}"]`)?.focus({ preventScroll: true }));
  }));
  if (!agents) return;
  const off = dayMode === "agents"
    ? mountAgentDesk(view, { settings: S, save, toast, openDev: () => show("settings:dev"), preview: isPreview() })
    : () => {};
  const offCount = mountAgentCount($("#agCount"), isPreview());
  closeDay = () => { off(); offCount(); closeDay = () => {}; };
}

/** The headline: one big number, and the few that explain it. */
const sumCard = (big: string, small: string, facts: [string, string][]) => `
    <section class="card day-sum">
      <div class="ds-big"><b>${big}</b><small>${small}</small></div>
      ${facts.map(([v, l]) => `<div class="ds-fact"><b>${v}</b><small>${l}</small></div>`).join("")}
    </section>`;

/** Ask the buddy window to write out the latest numbers (it owns the diary). */
async function flushDiary() {
  let heard = () => {};
  const done = new Promise<void>((res) => { heard = res; setTimeout(res, 600); });
  const off = listen("activity-flushed", () => heard());
  void off.then(() => emit("activity-flush"));
  await done;
  void off.then((u) => u());
}

/** Today's numbers keep counting while you look at them. */
let stopLive = () => {};
function keepLive(key: string, show: (d: DayLog) => void) {
  let on = true;
  const t = window.setInterval(async () => {
    if (document.hidden) return;
    await flushDiary();
    const d = (await loadActivity())[key];
    if (on && d) show(d);
  }, 30_000);
  stopLive = () => { on = false; clearInterval(t); stopLive = () => {}; };
  cleanup.push(() => stopLive());
}

/** the apps of a day: the first few, unless you ask for all */
const TOP_APPS = 4;
const barsHtml = (d: DayLog, all: boolean) => {
  const apps = appRows(d), max = Math.max(1, ...apps.map(([, s]) => s)), more = apps.length > TOP_APPS;
  return apps.length ? `<div class="bars">${apps.slice(0, all ? undefined : TOP_APPS).map(([n, s, sub]) => `
        <div class="bar"><span class="grow" title="${esc(n)}">${esc(n)}</span><i style="--w:${Math.round((s / max) * 100)}%"></i><b>${fmtDur(s)}</b>${sub ? `<small class="bar-sub" title="${sub}">${sub}</small>` : ""}</div>`).join("")}</div>
        ${more ? `<button type="button" class="link" data-more aria-expanded="${all}">${all ? "Show fewer" : `Show all ${apps.length} apps`}</button>` : ""}`
    : `<p class="muted">Nothing yet today.</p>`;
};
async function day() {
  // the tab you came from doesn't stay under "My day" while he writes the numbers out
  if (!$(".day-nav")) view.innerHTML = "";
  // ask the buddy window to write out the latest numbers first (it owns the diary)
  const [H, usesAgents] = await Promise.all([flushDiary().then(loadHistory), loadAgents(isPreview())]);
  if (current !== "day") return; // switched tabs while loading
  closeDay();
  stopLive();
  view.scrollTop = 0;
  const agents = usesAgents || dayMode === "agents";
  cleanup.push(() => closeDay());
  if (dayMode === "agents") {
    view.innerHTML = dayBar("Today's agents", true) + agentDeskHtml();
    bindDayBar(true);
    return;
  }
  const all = H.days;
  const days = Object.keys(all).sort().reverse();
  const A = S.activity;
  if (days.length && dayMode === "week") return week(H, agents);
  if (!days.length) {
    view.innerHTML = dayBar(dayMode === "week" ? "This week" : "Today", agents) + `
      <section class="card empty-day">
        <div class="ph-hero">${icon("comic")}</div>
        <h3>${!A.on ? "The diary is off" : dayMode === "week" ? "Your week starts here" : "Your day starts here"}</h3>
        <p class="muted">${A.on ? "Work for a bit and he starts sketching: where your time went, your day as a comic, and standup notes for tomorrow." : "Turn it on and he keeps track of where your time goes, draws your day as a comic and writes your standup notes."} It stays on this PC.</p>
        ${A.on ? "" : `<button class="btn primary" id="aturn">Turn on</button>`}
      </section>`;
    bindDayBar(agents);
    bindPrivacy();
    return;
  }
  dayIdx = Math.min(dayIdx, days.length - 1);
  const d = all[days[dayIdx]];
  const isToday = d.day === today();
  const label = isToday ? "Today" : d.day === addDays(today(), -1) ? "Yesterday" : new Date(d.day + "T12:00:00").toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "short" });
  const live = (key: string, text: string) => `<span data-live="${key}">${odoHtml(text)}</span>`;
  view.innerHTML = dayBar(label, agents, dayIdx < days.length - 1, dayIdx > 0)
    + sumCard(live("active", fmtDur(d.active)), d.first >= 0 ? `at the desk since ${fmtMin(d.first)}` : "at the desk", [
      [live("calls", String(d.calls)), `${d.calls === 1 ? "call" : "calls"}<span data-live="callSec">${d.callSec ? `, ${fmtDur(d.callSec)}` : ""}</span>`],
      [live("focus", String(d.focus)), d.focus === 1 ? "focus round" : "focus rounds"],
      [live("breaks", String(d.breaks)), d.breaks === 1 ? "break" : "breaks"],
    ]) + `
    <div class="day-cols">
      <section class="card">
        <h3>Where your time went</h3>
        <div id="timebar"></div>
        ${extraDay.map((f) => f(d.day)).join("")}
      </section>
      <div class="day-side">
        <button type="button" class="poster" id="copen" aria-label="Open the day as a comic"><span class="poster-pic" id="comic"></span></button>
        <p class="poster-cap">Your day as a comic</p>
        <button type="button" class="btn" id="sopen">${icon("note")} Standup notes</button>
      </div>
    </div>
    ${privacyLine(A, d.day)}`;

  const svg = comicSvg(d, { name: S.userName, skin: S.skin, look: S.look, isToday, shift: { start: S.keep.startMin, end: S.keep.endMin } });
  const [, , w, h] = svg.match(/viewBox="([^"]+)"/)![1].split(" ");
  $("#copen").style.cssText = `--w:${w};--h:${h}`;
  $("#comic").innerHTML = svg;
  bindDayBar(agents);
  const move = (by: number, id: string) => { dayIdx += by; void day().then(() => { const b = $<HTMLButtonElement>(id); if (b) (b.disabled ? $<HTMLButtonElement>(id === "#dprev" ? "#dnext" : "#dprev") : b).focus({ preventScroll: true }); }); };
  $("#dprev").onclick = () => move(1, "#dprev");
  $("#dnext").onclick = () => move(-1, "#dnext");
  $("#copen").onclick = () => openPicture({
    title: isToday ? "Your day so far" : label, svg, png: (x) => comicPng(x),
    save: (bytes) => invoke<string>("save_png", { name: `deskbud-${d.day}`, bytes: Array.from(bytes) }),
  });
  $("#sopen").onclick = () => openNotes("Standup notes", standup(d, isToday ? "Today so far" : label === "Yesterday" ? label : "Worked on"));
  bindPrivacy(d.day);
  let full = false, now = d;
  const bar = mountTimeBar($("#timebar"), d, (x) => barsHtml(x, full));
  $("#timebar").addEventListener("click", (e) => {
    if (!(e.target as HTMLElement).closest("[data-more]")) return;
    full = !full;
    bar.update(now);
    $("#timebar [data-more]")?.focus({ preventScroll: true });
  });
  if (isToday) keepLive(d.day, (n) => {
    now = n;
    const put = (key: string, text: string) => { const el = view.querySelector<HTMLElement>(`[data-live="${key}"]`); if (el) setOdo(el, text); };
    put("active", fmtDur(n.active));
    put("calls", String(n.calls));
    if (n.callSec) $('[data-live="callSec"]').textContent = `, ${fmtDur(n.callSec)}`;
    put("focus", String(n.focus));
    put("breaks", String(n.breaks));
    bar.update(n);
  });
}

const shortDate = (k: string) => new Date(k + "T12:00:00").toLocaleDateString(undefined, { day: "numeric", month: "short" });

/** 6.2h: short enough to stand under a bar */
const hoursOf = (s: number) => (s < 3600 ? `${Math.round(s / 60)}m` : `${(s / 3600).toFixed(1)}h`);

function week(H: History, agents: boolean) {
  const now = today(), thisMon = weekStart(now);
  const weeks = weeksWithData(H.days, H.weeks, now);
  weekIdx = Math.min(weekIdx, weeks.length - 1);
  const mon = weeks[weekIdx];
  const w = summarizeWeek(mon, H.days, H.weeks[mon]);
  const prevMon = addDays(mon, -7);
  const pw = summarizeWeek(prevMon, H.days, H.weeks[prevMon]);
  const label = mon === thisMon ? "This week" : mon === addDays(thisMon, -7) ? "Last week" : `${shortDate(mon)} – ${shortDate(addDays(mon, 6))}`;
  const keys = weekDays(mon);
  const detailed = keys.some((k) => H.days[k]);

  // vs the week before (only for finished weeks, and only when there's a real week to compare with)
  const delta = pw.active >= 4 * 3600 && w.active > 0 ? Math.round(((w.active - pw.active) / pw.active) * 100) : null;
  const than = delta === null || mon === thisMon ? "" : `, ${delta > 0 ? "+" : ""}${delta}% on the week before`;
  const maxDay = Math.max(3600, ...w.perDay);
  const names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const things = Object.entries(w.things).filter(([, t]) => t.s >= 10 * 60).sort((a, b) => b[1].s - a[1].s).slice(0, 6);
  const maxThing = Math.max(1, ...things.map(([, t]) => t.s));
  const tasks = Object.entries(w.tasks).sort((a, b) => b[1].s - a[1].s).slice(0, 3);

  view.innerHTML = dayBar(label, agents, weekIdx < weeks.length - 1, weekIdx > 0)
    + sumCard(fmtDur(w.active), `at the desk${than}`, [
      [w.days ? fmtDur(w.active / w.days) : "–", "a workday"],
      [String(w.calls), `${w.calls === 1 ? "call" : "calls"}${w.callSec ? `, ${fmtDur(w.callSec)}` : ""}`],
      [String(w.focus), w.focus === 1 ? "focus round" : "focus rounds"],
    ]) + `
    <div class="day-cols even">
      <section class="card">
        <h3>Each day</h3>
        <div class="wk-chart" role="group" aria-label="Time at the desk each day">
          ${keys.map((k, i) => {
            const s = w.perDay[i], said = `${names[i]} ${shortDate(k)}: ${k > now ? "still to come" : fmtDur(s)}`;
            return `<button type="button" class="wk-col${k === now ? " today" : ""}" ${H.days[k] ? `data-day="${k}"` : "disabled"} title="${said}" aria-label="${said}">
              <span class="wk-bar">${s >= 60 ? `<i style="--h:${Math.round((s / maxDay) * 100)}%"></i>` : ""}</span><b>${s >= 180 ? hoursOf(s) : ""}</b><small>${names[i]}</small></button>`;
          }).join("")}
        </div>
      </section>
      <section class="card">
        <h3>What you worked on</h3>
        ${things.length ? `<div class="bars">${things.map(([n, t]) => `
          <div class="bar"><span class="grow" title="${esc(n)} · ${esc(t.app)}">${esc(n)}</span><i style="--w:${Math.round((t.s / maxThing) * 100)}%"></i><b>${fmtDur(t.s)}</b></div>`).join("")}</div>`
          : `<p class="muted">No named projects, documents or sites this week.</p>`}
        ${tasks.length ? `<h4 class="wk-h">Focus rounds</h4><div class="bars">${tasks.map(([t, v]) => `<div class="bar flat"><span class="grow" title="${esc(t)}">${esc(t)}</span><small>${v.n}×</small><b>${fmtDur(v.s)}</b></div>`).join("")}</div>` : ""}
      </section>
    </div>
    <div class="day-foot">
      ${detailed ? `<span class="grow">Timesheet: hours a day for each project</span>
      <button type="button" class="btn" id="tcsv">${icon("download")} Save CSV</button>
      <button type="button" class="btn" id="tcopy">${copySwap()} Copy as table</button>` : `<span class="grow">Daily detail is kept for 90 days, so only this week's totals are left.</span>`}
    </div>`;

  bindDayBar(agents);
  const move = (by: number, id: string) => { weekIdx += by; void day().then(() => { const b = $<HTMLButtonElement>(id); if (b) (b.disabled ? $<HTMLButtonElement>(id === "#dprev" ? "#dnext" : "#dprev") : b).focus({ preventScroll: true }); }); };
  $("#dprev").onclick = () => move(1, "#dprev");
  $("#dnext").onclick = () => move(-1, "#dnext");
  // a day's column opens that day
  $$(".wk-col[data-day]").forEach((b) => (b.onclick = () => {
    dayIdx = Math.max(0, Object.keys(H.days).sort().reverse().indexOf(b.dataset.day!));
    dayMode = "day"; day();
  }));
  if (detailed) {
    const ts = timesheet(mon, H.days);
    $("#tcopy").onclick = () => copyText(timesheetMarkdown(ts), "Copied. Paste it into Teams, Word or a ticket", $("#tcopy"));
    $("#tcsv").onclick = async () => {
      const btn = $<HTMLButtonElement>("#tcsv");
      try {
        await flashBtn(btn, async () => {
          const path = await invoke<string>("save_text", { name: `deskbud-timesheet-${mon}`, ext: "csv", text: timesheetCsv(ts) });
          invoke("reveal_file", { path });
        });
      } catch (e) { console.error(e); toast("Couldn't save the timesheet"); }
    };
  }
}

/** My day's rows: [app, seconds, the line under it (escaped html) or ""] */
function appRows(d: DayLog): [string, number, string][] {
  return appBreakdown(d).map((r) => {
    const bits = r.things.map(([n, s]) => `${esc(n)} ${fmtDur(s)}`);
    if (bits.length && r.other >= 60) bits.push(`other ${fmtDur(r.other)}`);
    return [r.app, r.s, bits.join(" · ")];
  });
}

/** My day's last line: where the diary is, and forgetting this day. The rest is in Settings → App. */
function privacyLine(A: Settings["activity"], dayKey: string) {
  return `
    <div class="day-foot">
      <span class="grow">${A.on ? "Kept on this PC only. Names and time, never what's in a window." : "The diary is off, so nothing new is added."}</span>
      ${A.on ? `<button type="button" class="link" id="aforget" data-day="${dayKey}">Forget this day</button>` : `<button type="button" class="btn" id="aturn">Turn on</button>`}
      <button type="button" class="mini" id="aset" title="Privacy settings" aria-label="Privacy settings">${icon("gear")}</button>
    </div>`;
}

/** the buddy window owns the diary: ask it to forget a day (or everything, with null) */
async function forgetDiary(k: string | null) {
  await new Promise<void>((res) => {
    let done = false;
    listen("activity-flushed", () => { if (!done) { done = true; res(); } }).then((u) => cleanup.push(u));
    emit("activity-forget", k);
    setTimeout(() => { if (!done) { done = true; res(); } }, 800);
  });
  toast(k ? "Forgotten" : "Diary cleared");
  if (current === "day") { dayIdx = 0; day(); }
}

function bindPrivacy(dayKey?: string) {
  const f = document.getElementById("aforget");
  if (f && dayKey) bindHold(f as HTMLButtonElement, () => void forgetDiary(dayKey), "Hold to forget this day's diary.");
  const t = document.getElementById("aturn");
  if (t) t.onclick = () => { S.activity.on = true; save(); toast("Diary on"); day(); };
  const g = document.getElementById("aset");
  if (g) g.onclick = () => show("settings:app");
}

// ------------------------------------------------------------------ News (Hacker News)

/** Story-shaped placeholders while Hacker News loads, matching the loaded row layout. */
function newsSkeleton() {
  return `<li class="sr-only">Loading Hacker News…</li>` + Array.from({ length: 8 }, () =>
    `<li class="story skel" aria-hidden="true"><span class="rank"></span><div class="grow"><span class="sk-line sk-title"></span><span class="sk-line sk-meta"></span></div></li>`).join("");
}

function news() {
  const N = S.news;
  const FEEDS: [Feed, string][] = [["top", "Top"], ["best", "Best"], ["new", "New"], ["show", "Show"], ["ask", "Ask"]];
  const open = (u: string) => invoke("shell_open", { target: u }).catch(() => toast("Couldn't open that"));
  view.innerHTML = `
    <div class="news-bar">
      <span class="seg">${FEEDS.map(([f, l]) => `<button class="segb ${N.feed === f ? "on" : ""}" data-feed="${f}">${l}</button>`).join("")}</span>
      <button class="mini" id="nrf" title="Refresh">${icon("refresh")}</button>
    </div>
    <ol class="stories" id="stories" aria-busy="true" aria-label="Hacker News stories">${newsSkeleton()}</ol>
    <p class="muted go-set"><a href="#" id="nset">${icon("gear")}Stories he shares, and your interests</a></p>`;
  const list = $("#stories");
  const load = async (fresh = false) => {
    list.setAttribute("aria-busy", "true");
    list.innerHTML = newsSkeleton();
    let items: Story[] = [];
    try { items = await fetchNews(S.news.feed, 30, fresh); } catch { /* offline */ }
    list.removeAttribute("aria-busy");
    if (!items.length) { list.innerHTML = `<li class="muted">Couldn't reach Hacker News. Check your connection and hit refresh.</li>`; return; }
    list.innerHTML = items.map((st, i) => {
      const kw = matches(st.title, S.news.keywords);
      return `<li class="story ${kw ? "hot" : ""}" tabindex="0" role="link" data-u="${esc(st.url)}" aria-label="${esc(st.title)}">
        <span class="rank">${i + 1}</span>
        <div class="grow">
          <span class="story-title">${esc(st.title)}</span>${st.domain ? ` <small class="dom">${esc(st.domain)}</small>` : ""}
          <div class="meta">${icon("arrowUp")}${st.score} · <a data-thread="${esc(hnThread(st.id))}">${icon("chat")}${st.comments}</a> · ${ago(st.time)} · ${esc(st.by)}${kw ? ` · <b class="tag">${esc(kw)}</b>` : ""}</div>
        </div></li>`;
    }).join("");
    const stories = $$("#stories .story");
    stories.forEach((row, k) => {
      const go = () => open(row.dataset.u!);
      row.onclick = (e) => {
        const thread = (e.target as HTMLElement).closest<HTMLElement>("[data-thread]");
        if (thread) { e.preventDefault(); open(thread.dataset.thread!); return; }
        go();
      };
      row.onkeydown = (e) => {
        if (e.key === "Enter" || e.key === " ") { e.preventDefault(); go(); }
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          e.preventDefault();
          stories[k + (e.key === "ArrowDown" ? 1 : -1)]?.focus();
        }
      };
    });
  };
  $$("[data-feed]").forEach((b) => (b.onclick = () => {
    S.news.feed = b.dataset.feed as Feed; save();
    $$("[data-feed]").forEach((x) => x.classList.toggle("on", x === b));
    load();
  }));
  $("#nrf").onclick = () => load(true);
  $("#nset").onclick = (e) => { e.preventDefault(); show("settings:buddy"); };
  load();
}

// ------------------------------------------------------------------ Launcher

function fuzzy(q: string, s: string) {
  q = q.toLowerCase(); s = s.toLowerCase();
  if (!q) return 1;
  if (s.startsWith(q)) return 3;
  if (s.includes(q)) return 2;
  let i = 0;
  for (const ch of s) if (ch === q[i]) i++;
  return i === q.length ? 1 : 0;
}

/** Every app on the Start menu (name, target), kept from last time so the first letters already find
 *  them: asking Windows takes a second or two. */
let apps: { name: string; target: string }[] = (() => { try { return JSON.parse(localStorage.getItem("deskbud.apps") ?? "[]"); } catch { return []; } })();
/** How well an app's name fits: the start, the start of a word, its initials ("vsc"), or anywhere in it. */
function appScore(q: string, name: string) {
  q = q.toLowerCase(); const s = name.toLowerCase(), words = s.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  if (s === q) return 5;
  if (s.startsWith(q)) return 4;
  if (s.includes(" " + q)) return 3;
  if (q.length > 1 && words.map((w) => w[0]).join("").startsWith(q)) return 2.5;
  if (q.length > 1 && s.includes(q)) return 2;
  return q.split(/\s+/).length > 1 && q.split(/\s+/).every((p) => words.some((w) => w.startsWith(p))) ? 1.5 : 0;
}

type LaunchRow = { name: string; target: string; i: number; kind: string; l?: Listener; open?: string; id?: string };

function launcher() {
  let sel = 0;
  // programs on ports, for "3000" / "port 3000" / "ports"; armed = the Stop waiting for a second Enter
  let ports: Listener[] = [];
  let armed = "";
  let answer = { q: "", text: "" }; // a sum typed here, worked out
  let told = { on: false, open: "", loading: false }; // sentences are understood (Deskbud Mind); a question of his that's open
  void invoke<[string, string][]>("installed_apps").then((l) => {
    if (!l?.length) return;
    apps = l.map(([name, target]) => ({ name, target }));
    localStorage.setItem("deskbud.apps", JSON.stringify(apps));
    if (current === "launcher") draw();
  }).catch(() => {});
  const loadPorts = () => invoke<Listener[]>("ports_list").then((p) => { ports = p; draw(); }).catch(() => {});
  view.innerHTML = `
    <h3 id="lask" hidden style="margin:0 0 10px"></h3>
    <input id="lq" class="search" placeholder="Tell me what to do, or find an app, tool, folder or site" autocomplete="off">
    <ul class="list launch" id="ll"></ul>
    <p class="go-set"><button type="button" class="link" id="pshow" aria-expanded="false">Pin something of your own</button></p>
    <section class="card" id="pform" hidden>
      <h3>Pin something</h3>
      <div class="row gap"><input id="pn" placeholder="Name" style="width:34%"><input id="pt" class="grow" placeholder="Path, app.exe, URL or shell:…"><button class="btn primary" id="padd">Pin</button></div>
    </section>`;
  const q = $<HTMLInputElement>("#lq");
  const results = () => {
    const v = q.value.trim();
    const pins = S.launcher.map((it, i) => ({ ...it, i, score: Math.max(fuzzy(v, it.name), fuzzy(v, it.target) * 0.5) }))
      .filter((x) => x.score > 0).sort((a, b) => b.score - a.score);
    const extra: LaunchRow[] = [];
    // he asked you something: what you type is the answer
    const pq = portQuery(v);
    if (pq) {
      const on = ports.filter((l) => l.port === pq);
      for (const l of on) {
        const key = `${l.pid}:${l.port}`;
        extra.push(l.keep
          ? { name: `Port ${pq}: ${portName(l)}`, target: `Can't stop it from here: ${l.keep}`, i: -1, kind: "info", l }
          : { name: armed === key ? `Press Enter again to stop ${portName(l)}` : `Stop ${portName(l)} on port ${pq}`, target: [l.project, `process ${l.pid}`].filter(Boolean).join(" · "), i: -1, kind: "port", l });
      }
      if (!on.length) extra.push({ name: `Nothing is using port ${pq}`, target: "It's free", i: -1, kind: "info" });
      extra.push({ name: `Open localhost:${pq}`, target: `http://localhost:${pq}`, i: -1, kind: "open" });
      return extra;
    }
    if (/^ports?$/i.test(v)) {
      const dev = devServers(ports);
      for (const l of dev) extra.push({ name: `Open localhost:${l.port} · ${portName(l)}`, target: `http://localhost:${l.port}`, i: -1, kind: "open" });
      if (!dev.length) extra.push({ name: "No dev servers running", target: "Type a port number to see what's on it", i: -1, kind: "info" });
      return extra;
    }
    if (v) {
      if (answer.q === v && answer.text) extra.push({ name: answer.text, target: "Enter copies the answer", i: -1, kind: "sum" });
      const have = new Set(pins.map((p) => p.name.toLowerCase()));
      const found = apps.map((a) => ({ ...a, score: appScore(v, a.name) })).filter((a) => a.score > 0 && !have.has(a.name.toLowerCase()))
        .sort((a, b) => b.score - a.score || a.name.length - b.name.length).slice(0, 6);
      for (const a of found) extra.push({ name: a.name, target: "App", i: -1, kind: "app", open: a.target });
      const looksPath = /^([a-z]:\\|\\\\|https?:\/\/|www\.|[a-z-]+:|.+\.(exe|lnk|bat|cmd|msc)$)/i.test(v);
      if (looksPath) extra.push({ name: `Open ${v}`, target: /^www\./i.test(v) ? `https://${v}` : v, i: -1, kind: "open" });
      extra.push({ name: `Search the web for “${v}”`, target: `https://www.bing.com/search?q=${encodeURIComponent(v)}`, i: -1, kind: "web" });
    }
    // a sentence is for him; a word or two may be, once nothing by that name fits
    const words = v.split(/\s+/).length;
    const ask: LaunchRow[] = v && !/^([a-z]:\\|\\\\|https?:\/\/|www\.)/i.test(v) && (told.on || words >= 3)
      ? [{ name: v, target: told.on ? (told.open ? "Enter to answer" : "Enter, and I'll do it") : "I can do this with Deskbud Mind: turn it on in Settings", i: -1, kind: told.on ? "ask" : "askoff" }] : [];
    // a pin that only has the letters somewhere ("excel" in "Microsoft Teams: …") comes after an app that fits
    const [good, loose] = [pins.filter((p) => !v || p.score >= 2), pins.filter((p) => v && p.score < 2)];
    const row = (p: (typeof pins)[number]) => ({ ...p, kind: "pin" });
    const of = (...k: string[]) => extra.filter((e) => k.includes(e.kind ?? ""));
    const named = good.some((p) => p.name.toLowerCase() === v.toLowerCase());
    // (his question first: "Gmail" is the answer to "Close which?", not an app to open)
    const first = told.on && (!!told.open || words >= 3 && !named);
    // his own tools: one called that comes with the apps, the rest after what he could do himself
    const tools: LaunchRow[] = (v ? searchHelp(v) : []).slice(0, 8).map((h) => ({ name: h.title, target: withKeys(h.how), i: -1, kind: "tool", id: h.id }));
    const called = (r: LaunchRow) => r.name.toLowerCase().includes(v.toLowerCase());
    return [...(told.open ? [] : of("sum")), ...(first ? ask : []), ...good.map(row), ...of("app"), ...tools.filter(called), ...(first ? [] : ask), ...tools.filter((r) => !called(r)), ...loose.map(row), ...extra.filter((e) => e.kind !== "app" && e.kind !== "sum")] as LaunchRow[];
  };
  const draw = () => {
    if (!q.isConnected) return;
    const r = results();
    sel = Math.min(sel, Math.max(0, r.length - 1));
    $("#ll").innerHTML = r.map((it, k) => `
      <li class="${k === sel ? "sel" : ""}" data-k="${k}" tabindex="-1">
        <span class="ico">${icon(it.kind === "ask" || it.kind === "askoff" ? "wand" : it.kind === "sum" ? "calculator" : it.kind === "app" ? "zap" : it.kind === "web" ? "search" : it.kind === "open" ? "external" : it.kind === "port" || it.kind === "info" ? "plug" : it.kind === "tool" ? (HELP.find((h) => h.id === it.id)?.icon ?? "zap") : iconFor(it.target))}</span>
        <span class="grow"><b>${esc(it.name)}</b><small>${esc(it.target)}</small></span>
        ${it.kind === "pin" ? `<button class="mini" data-unpin="${it.i}" title="Unpin">${icon("x")}</button>` : `<kbd>${icon("enter")}</kbd>`}
      </li>`).join("") || `<li class="empty">Nothing pinned matches.</li>`;
    $$("#ll li[data-k]").forEach((li) => (li.onclick = (e) => {
      const un = (e.target as HTMLElement).closest("[data-unpin]") as HTMLElement | null;
      if (un) { S.launcher.splice(+un.dataset.unpin!, 1); save().then(draw); return; }
      go(r[+li.dataset.k!]);
    }));
    $$("#ll li.sel")[0]?.scrollIntoView({ block: "nearest" });
  };
  const go = async (it?: LaunchRow) => {
    if (!it || it.kind === "info") return;
    if (it.kind === "tool") {
      const h = HELP.find((x) => x.id === it.id);
      if (!h) return;
      if (h.try && "tab" in h.try) { show(h.try.tab); return; }
      if (h.try && "act" in h.try) { void emit("help-try", h.try.act); void win.close(); return; }
      helpQuery = h.title; show("help");
      return;
    }
    if (it.kind === "port" && it.l) {
      const key = `${it.l.pid}:${it.l.port}`;
      if (armed !== key) { armed = key; draw(); return; } // stopping takes a second Enter (or click)
      armed = "";
      try { toast(await invoke<string>("port_stop", { pid: it.l.pid, port: it.l.port })); } catch (e) { toast(String(e)); }
      await loadPorts();
      return;
    }
    if (it.kind === "askoff") { show("settings:ai"); return; }
    if (it.kind === "ask") {
      try { await invoke("typed_order", { text: it.name }); void win.close(); } catch (e) { toast(String(e)); }
      return;
    }
    if (it.kind === "sum") { await copyText(it.name, "Answer copied"); return; }
    const ok = await invoke<boolean>("shell_open", { target: it.open ?? it.target }).catch(() => false);
    if (ok) win.close(); else toast("Couldn't open that");
  };
  q.oninput = () => { sel = 0; armed = ""; if (portQuery(q.value) || /^ports?$/i.test(q.value.trim())) void loadPorts(); draw();
    const v = q.value.trim();
    // its model takes a moment to load: it can while you finish the sentence
    if (told.on && !told.loading && v.split(/\s+/).length >= 3) { told.loading = true; void invoke("typing_soon").catch(() => {}); }
    // (a date or a phone number has dashes too, but no spaces around them)
    if (/\d/.test(v) && !/^\+?\d+(-\d+){2,}$/.test(v) && /[-+*/×÷%^x]|\b(times|plus|minus|percent|divided|squared?|cubed?|root)\b/i.test(v))
      void invoke<string | null>("work_out", { q: v }).then((t) => { if (q.value.trim() === v && t) { answer = { q: v, text: t }; sel = 0; draw(); } }).catch(() => {});
  };
  q.onkeydown = (e) => {
    const n = results().length;
    if (e.key === "ArrowDown") { sel = (sel + 1) % Math.max(1, n); draw(); e.preventDefault(); }
    if (e.key === "ArrowUp") { sel = (sel - 1 + n) % Math.max(1, n); draw(); e.preventDefault(); }
    if (e.key === "Enter") go(results()[sel]);
  };
  $("#pshow").onclick = () => { $("#pform").hidden = false; $("#pshow").parentElement!.hidden = true; $("#pn").focus(); };
  $("#padd").onclick = () => {
    const name = $<HTMLInputElement>("#pn").value.trim(), target = $<HTMLInputElement>("#pt").value.trim();
    if (!target) return;
    S.launcher.push({ name: name || target, target });
    save().then(() => { $<HTMLInputElement>("#pn").value = ""; $<HTMLInputElement>("#pt").value = ""; draw(); toast("Pinned"); });
  };
  draw();
  void invoke<[boolean, string | null]>("typed_state").then((t) => {
    if (!t || !q.isConnected) return;
    told.on = t[0]; told.open = t[1] ?? "";
    if (told.open) { const p = $("#lask"); p.hidden = false; p.textContent = told.open; q.placeholder = "Your answer"; }
    draw();
  }).catch(() => {});
  cleanup.push(bindScrollFade($("#ll")));
  setTimeout(() => startIn(q), 30);
}

function iconFor(t: string) {
  if (/^https?:/i.test(t)) return "globe";
  if (/^ms-settings:/i.test(t)) return "gear";
  if (/^msteams:/i.test(t)) return "chat";
  if (/^shell:|\\$|^[a-z]:\\[^.]*$/i.test(t)) return "folder";
  if (/calc/i.test(t)) return "calculator";
  if (/notepad/i.test(t)) return "note";
  if (/screenclip/i.test(t)) return "camera";
  return "zap";
}

// ------------------------------------------------------------------ Settings

/** A setting's explanation: one short line you always see, the rest behind "More". */
const hint = (short: string, more = "") =>
  `<small>${short}${more ? ` <button type="button" class="more-b">More</button><span class="more-t" hidden> ${more}</span>` : ""}</small>`;
const sw = (id: string, on: boolean, extra = "") => `<label class="switch"><input type="checkbox" id="${id}" ${on ? "checked" : ""} ${extra}><i></i></label>`;
/** a row: label (+ hint) on the left, control on the right */
const row = (label: string, h: string, control: string, cls = "", id = "") => `<div class="setting ${cls}"${id ? ` id="${id}"` : ""}><span class="grow">${label}${h}</span>${control}</div>`;
/** options that only matter while their switch is on: hidden until then (a search still finds them) */
const subs = (id: string, on: boolean, html: string) => `<div class="subs ${on ? "" : "off"}" id="${id}">${html}</div>`;
const reveal = (id: string, on: boolean) => document.getElementById(id)?.classList.toggle("off", !on);

// "More" / "Less" on every hint, wherever it is
view.addEventListener("click", (e) => {
  const b = (e.target as HTMLElement).closest<HTMLButtonElement>(".more-b");
  if (!b) return;
  e.preventDefault();
  const t = b.nextElementSibling as HTMLElement | null;
  if (!t) return;
  t.hidden = !t.hidden;
  b.textContent = t.hidden ? "More" : "Less";
});

/** the helpers a Settings group added from elsewhere draws with */
const GH = { row, hint, sw, subs, esc, icon, toast };
/** Settings groups added from other parts of the app: each draws its cards, then wires them up
 *  (what `bind` returns runs when Settings closes). They sit after Phone. */
interface ExtraGroup { id: string; label: string; icon: string; about: string; html: (h: typeof GH) => string; bind: (view: HTMLElement, h: typeof GH) => (() => void) | void }
const EXTRA_GROUPS: ExtraGroup[] = [];
EXTRA_GROUPS.push(...Object.values(import.meta.glob<{ group?: ExtraGroup }>("../ai/*.panel.ts", { eager: true })).flatMap((m) => (m.group ? [m.group] : [])));

/** the sections, in the list's order: id, name, icon, and what's in it */
const SGROUPS: [string, string, string, string][] = [
  ["basics", "Basics", "gear", "The few things most people change."],
  ["buddy", "Buddy", "faceSmile", "How he looks, and what he gets up to."],
  ["menu", "Right-click menu", "pointer", "What you get when you right-click him."],
  ["day", "Work day", "briefcase", "Breaks, meetings and your morning brief."],
  ["focus", "Focus", "headphones", "Fewer distractions while a round runs."],
  ["calls", "Calls", "volume", "Staying Available, and calmer calls."],
  ["keys", "Shortcuts", "zap", "Hotkeys, and short codes that become text."],
  ["phone", "Phone", "phone", "Alerts and files, through a Telegram bot of your own."],
  ...EXTRA_GROUPS.map((g): [string, string, string, string] => [g.id, g.label, g.icon, g.about]),
  ["dev", "Developers", "terminal", "Claude Code, GitHub and your own scripts."],
  ["app", "App", "monitor", "Privacy, updates and quitting."],
];
/** the Settings section to open ("settings:phone"); without one, the section you were last in */
let settingsAt = "";
let sectionNow = "basics";
/** the buddy trying on what you pick (Settings → Buddy) */
let preview: Preview | null = null;

async function settings() {
  const K = S.keep, N = S.news, A = S.activity;
  const days = ["S", "M", "T", "W", "T", "F", "S"];
  const tm = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
  let auto = false;
  try { auto = await autoIs(); } catch { /* dev mode */ }
  await refreshCustomSkins();
  await refreshCustomCharacters();
  const skinId = resolveSkinId(S.skin);
  if (skinId !== S.skin) { S.skin = skinId; void saveSettings(S); }
  const charId = resolveCharacterId(S.character);
  if (charId !== S.character) { S.character = charId; void saveSettings(S); }
  S.look = normalizeLook(S.look);
  const ccOn = await invoke<boolean>("claude_hooks_status").catch(() => false);
  const apOn = await invoke<boolean>("claude_approvals_status").catch(() => false);
  const usOn = await invoke<boolean>("claude_usage_status").catch(() => false);
  const cxOn = await invoke<boolean>("agent_hooks_status", { agent: "codex" }).catch(() => false);
  const cuOn = await invoke<boolean>("agent_hooks_status", { agent: "cursor" }).catch(() => false);
  const cxAp = await invoke<boolean>("agent_approvals_status", { agent: "codex" }).catch(() => false);
  const cuAp = await invoke<boolean>("agent_approvals_status", { agent: "cursor" }).catch(() => false);
  const exe = await invoke<string>("exe_path").catch(() => "deskbud.exe");
  const mem = await loadMemory();
  if (current !== "settings") return; // switched tabs while loading
  const mv = mem.mood.v, me = mem.mood.e;
  const [mIc, mTxt] = me < 0.3 ? ["faceSleep", "Sleepy"] : mv > 0.7 ? ["faceHappy", "Delighted"] : mv > 0.35 ? ["faceSmile", "Happy"] : mv > 0.05 ? ["faceCalm", "Content"] : mv > -0.25 ? ["faceMeh", "A bit bored"] : ["faceSad", "Missing you"];
  const moodLabel = `${icon(mIc)} ${mTxt}`;
  const lunch = mem.lunchMin == null ? "still learning" : `${String(Math.floor(mem.lunchMin / 60)).padStart(2, "0")}:${String(mem.lunchMin % 60).padStart(2, "0")}`;
  const mutedN = Object.keys(mem.muted).length;
  const bday = S.birthday && /^\d{2}-\d{2}$/.test(S.birthday) ? `${new Date().getFullYear()}-${S.birthday}` : "";
  const group = (g: string, body: string) => {
    const [, name] = SGROUPS.find((x) => x[0] === g)!;
    return `<div class="sgroup" data-g="${g}"><h2 class="sg-h">${name}</h2>${body}</div>`;
  };

  preview?.destroy(); preview = null;
  view.classList.add("two");
  view.innerHTML = `<div class="sset">
    <aside class="snav">
      <input id="sq" class="search sq" type="search" placeholder="Search" aria-label="Search settings" autocomplete="off">
      <div class="sjump" role="navigation" aria-label="Settings sections">${SGROUPS.map(([g, l, ic]) => `<button class="sj" data-j="${g}">${icon(ic)}<span>${l}</span></button>`).join("")}</div>
    </aside>
    <div class="sbody" tabindex="-1">
    <p class="muted sq-none" hidden>Nothing matches. Try a shorter word, or look in Help.</p>

    ${group("basics", `
    <section class="card">
      ${row("How much he speaks up", hint("Chill chats most. Work stays calm on the taskbar. Quiet sits still.", "Chill: full personality, climbs windows, brings up to 5 things up himself an hour. Work: at most 2. Quiet: no chatter, offers or breaks. In every mode, meetings and Claude asking for you still get through, and keep-alive keeps working. Right-click him and pick Quiet to have him quiet for an hour, or until tomorrow."),
        `<span class="seg" role="radiogroup" aria-label="Mode">${(["chill", "work", "quiet"] as const).map((m) => `<button class="segb ${S.mode === m ? "on" : ""}" data-mode="${m}" role="radio" aria-checked="${S.mode === m}">${m === "work" ? icon("briefcase") + " Work" : m === "chill" ? icon("leaf") + " Chill" : icon("mute") + " Quiet"}</button>`).join("")}</span>`)}
      ${row("My work hours", hint("His day, your reminders and keep-alive follow these.", "Coffee at the start, a meal break mid-shift, wrap-up at the end, then the comic and standup notes."),
        `<span class="row gap"><input type="time" id="ks" aria-label="Work hours start" value="${tm(K.startMin)}"> – <input type="time" id="kn" aria-label="Work hours end" value="${tm(K.endMin)}"></span>`)}
      ${row("Start with Windows", "", sw("as", auto))}
      ${row("Hide from screen sharing", hint("Calls, recordings and screenshots won't see him. You still will.", "Turn this off to record or screenshot him."), sw("hcap", S.hideFromCapture))}
      ${row("Colours", hint("For his bubbles, his menu and this window.", "Light matches him and shows up on any wallpaper. Match Windows goes dark when your apps are dark."),
        `<span class="seg pick-c" role="radiogroup" aria-label="Colours">${([["light", "Light"], ["windows", "Match Windows"]] as const).map(([v, l]) => `<button type="button" class="segb${S.colours === v ? " on" : ""}" data-col-set="${v}" role="radio" aria-checked="${S.colours === v}">${l}</button>`).join("")}</span>`)}
      ${row("Hide during fullscreen & presentations", "", sw("hf", S.hideFullscreen))}
    </section>
    <section class="card" id="mydet">
      <h3>${icon("user")} My details</h3>
      <p class="muted">For filling in forms: select or drop a PDF form and say “fill this in”. He shows you every answer first. Kept encrypted on this PC. He only puts them in the copy he makes for you.</p>
      <div id="mdl"></div>
      <div class="row gap"><input id="mdk" placeholder="Something else, like Member number" aria-label="Name of a new detail" maxlength="60" style="flex:1"><button class="btn" id="mdadd">Add</button></div>
    </section>`)}

    ${group("buddy", `
    <section class="card look-card">
      <div class="try-on" id="tryon" aria-hidden="true"><i class="try-bar"></i></div>
      <div class="look-opts">
        <h3>${icon("palette")} Appearance</h3>
        <h4 class="look-subhead">Character</h4>
        <div class="looks" id="chars">
          ${allCharacters().map((c) => (c.id === BUILTIN_CHARACTER ? { ...c, thumb: defaultFigure() } : c)).map((c) => `<button class="look ${S.character === c.id ? "on" : ""}" data-char="${esc(c.id)}" aria-pressed="${S.character === c.id}">${c.thumb ? `<img class="char-thumb" alt="" src="${charThumbSrc(c.thumb)}">` : ""}<span>${esc(c.name)}</span></button>`).join("")}
        </div>
        <div class="pack-drop drop-wrap" id="ch-drop">
          <span>${icon("upload")} Drop a folder, .zip, or skin .json</span>
          <div class="skin-acts">
            <button type="button" class="btn" id="ch-folder">Import folder</button>
            <button type="button" class="btn" id="ch-zip">Import .zip</button>
            <button type="button" class="btn subtle" id="ch-open">Open folder</button>
          </div>
          <p class="muted" id="ch-msg" hidden></p>
        </div>
        <div class="skin-acts">
          <button type="button" class="btn" id="ch-reload">Reload</button>
          <button type="button" class="btn" id="ch-tmpl">Create starter character</button>
        </div>
        <div id="builtin-look" ${S.character !== BUILTIN_CHARACTER ? "hidden" : ""}>
        <h4 class="look-subhead">Skin</h4>
        <div class="looks" id="skins">
          ${allSkins().map((s) => `<button class="look ${S.skin === s.id ? "on" : ""}" data-skin="${esc(s.id)}" aria-pressed="${S.skin === s.id}" title="${esc(s.author ? `${s.name} · ${s.author}` : s.name)}"><i style="background:${s.palette.skin};border-color:${s.palette.ink}"><b style="background:${s.palette.hair}"></b></i>${esc(s.name)}</button>`).join("")}
        </div>
        <div class="skin-acts">
          <button type="button" class="btn" id="sk-open">Open skins folder</button>
          <button type="button" class="btn" id="sk-reload">Reload</button>
          <button type="button" class="btn" id="sk-tmpl">Create starter template</button>
        </div>
        ${row("Hairstyle", "", `<select id="lk-hair" aria-label="Hairstyle">${HAIR_STYLES.map((v) => `<option value="${v}" ${S.look.hair === v ? "selected" : ""}>${HAIR_LABELS[v]}</option>`).join("")}</select>`)}
        ${row("Glasses", "", `<select id="lk-glass" aria-label="Glasses">${GLASSES_STYLES.map((v) => `<option value="${v}" ${S.look.glasses === v ? "selected" : ""}>${GLASSES_LABELS[v]}</option>`).join("")}</select>`)}
        ${row("Outfit", "", `<select id="lk-fit" aria-label="Outfit">${OUTFITS.map((v) => `<option value="${v}" ${S.look.outfit === v ? "selected" : ""}>${OUTFIT_LABELS[v]}</option>`).join("")}</select>`)}
        ${row("Extras", "", `<select id="lk-extra" aria-label="Extras">${EXTRAS.map((v) => `<option value="${v}" ${S.look.extra === v ? "selected" : ""}>${EXTRA_LABELS[v]}</option>`).join("")}</select>`)}
        <div class="look-colors" id="lk-colors">
          ${LOOK_COLORS.map((k) => {
            const pal = paletteWithLook(S.skin, S.look);
            return `<label class="swatch"><input type="color" data-col="${k}" value="${pal[k]}" aria-label="${COLOR_LABELS[k]}"><input type="text" class="hex-in" data-hex="${k}" value="${pal[k]}" spellcheck="false" aria-label="${COLOR_LABELS[k]} hex"><span>${COLOR_LABELS[k]}</span></label>`;
          }).join("")}
          <button type="button" class="btn" id="lk-reset">Reset</button>
          <button type="button" class="btn" id="lk-save">Save as skin</button>
        </div>
        ${row("Accessory", "", `<select id="acc" aria-label="Accessory">${[["auto", "Automatic"], ["none", "None"], ["cap", "Cap"], ["headphones", "Headphones"], ["sunglasses", "Sunglasses"], ["crown", "Crown"], ["party", "Party hat"]].map(([v, l]) => `<option value="${v}" ${S.accessory === v ? "selected" : ""}>${l}</option>`).join("")}</select>`)}
        </div>
        ${row("Size", "", `<input type="range" id="sz" aria-label="Size" min="0.7" max="1.4" step="0.05" value="${S.size}">`)}
        ${row("Outline", hint("A light edge, so dark wallpapers don't swallow him."), sw("outl", S.outline))}
      </div>
    </section>

    <section class="card buddy-card">
      <h3>${icon("user")} You & your buddy</h3>
      <div class="stats">
        <div><b>${moodLabel}</b><small>mood</small></div>
        <div><b>${Math.max(1, mem.daysTogether)}</b><small>days together</small></div>
        <div><b>${lunch}</b><small>your usual lunch</small></div>
      </div>
      ${row("Your name", hint("Used in greetings. Stays on this PC."), `<input id="un" placeholder="optional" value="${esc(S.userName)}" style="width:150px">`)}
      ${row("Birthday", "", `<input type="date" id="bd" value="${bday}">`)}
      ${mutedN ? row("Muted suggestions", hint(`${mutedN} kind${mutedN > 1 ? "s" : ""} of suggestion you told him not to show`), `<button class="btn" id="unmute">Unmute all</button>`) : ""}
    </section>

    <section class="card">
      <h3>${icon("hand")} Behavior</h3>
      ${row("Roam around & climb windows", "", sw("ro", S.roam))}
      ${row("How much he moves", hint("Less: he sits still. No roaming, dancing or games.", "“Same as Windows” follows Windows' Animation effects. He still reacts briefly when something needs you, and does what you pick from his menu."), `<select id="motion" aria-label="How much he moves">${([["windows", "Same as Windows"], ["less", "Less"], ["full", "Everything"]] as const).map(([v, l]) => `<option value="${v}" ${S.motion === v ? "selected" : ""}>${l}</option>`).join("")}</select>`)}
      ${row("Smooth movement", hint("Turn off if walking or climbing looks odd.", "He moves inside a see-through window that covers his screen, instead of the window moving with him."), sw("smv", S.smoothMove))}
      ${row("React to my desktop", hint("He grabs files you copy, catches downloads and screenshots, holds up a USB stick when you plug it in.", "Plus: sweeps up when you empty the Recycle Bin, warns when your drive is nearly full or the internet drops, and points out Caps Lock. Each comes with buttons: zip what you copied, eject the drive, open the download."), sw("desk", S.deskReact))}
      ${row("Catch due dates", hint("A bill, contract or ticket lands in Downloads: he offers to remind you before its date.", "He reads new PDFs and Word files there, on this PC only. You can also select or drop one and ask “when is this due?”"), sw("due", S.dueDates))}
      ${row("Keep my snips", hint("Your last 24 screenshots and pinned snips stay in Capture Studio, encrypted on this PC.", "Only the ones you take from his menu; Copy text keeps none. Off: they're deleted, Snip only takes the screenshot, and pictures you open in the studio are gone when you close it."), sw("ksn", S.keepSnips))}
      ${row("Stay on one screen", hint("With more than one monitor, he stays where you put him.", "No wandering over and no following you. Drag him to another screen and he stays there instead."), sw("one", S.oneScreen))}
      ${row("Daily life", hint("He gets bored, curious or tired, and does something about it.", "A coffee by the clock, a book in his favourite spot (where you pet him most), a wander, a visit to your window, a nap. Off: he just picks little things at random."), sw("life", S.life))}
      ${row("Dance to music", hint("Listens to this PC's sound output. Nothing is recorded or sent.", "The beat is analysed in memory only. Never during calls."), sw("dnc", S.dance))}
      ${row("Sing along", hint("Shows the song's words, line by line, in time.", "The lyrics come from LRCLIB, a free lyrics site, so the song's title and artist are sent there. Not during calls, focus rounds or Quiet mode, and never over something he's telling you."), sw("sing", S.singAlong))}
      ${row("Cursor games", hint("Wiggle the cursor near him and he chases it.", "Rest it above his head and he jumps for it; high fives when you come back."), sw("pcur", S.play.cursor))}
      ${row("Type along with me", hint("Counts keystrokes only, never which keys. Nothing is stored."), sw("ptyp", S.play.typing))}
      <p class="muted">Also try: click his hair, glasses, nose, tummy or feet · drop a file, folder, link or text on him.</p>
    </section>

    <section class="card">
      <h3>${icon("cloud")} Weather</h3>
      ${row("Your city", hint("Only the city is sent, to Open-Meteo (free, no account)."), `<span class="row gap"><input id="wc" placeholder="City" value="${esc(S.weather.city)}" style="width:130px"><select id="wu" aria-label="Temperature unit"><option value="c" ${S.weather.unit === "c" ? "selected" : ""}>°C</option><option value="f" ${S.weather.unit === "f" ? "selected" : ""}>°F</option></select></span>`)}
    </section>

    <section class="card">
      <h3>${icon("news")} News he shares</h3>
      ${row("Share Hacker News stories", hint("A big story, or a good read, every 20–40 minutes.", "Only within your mode's bubble budget. The News tab has the full list any time."), sw("non", N.on))}
      ${subs("nsubs", N.on, `
        ${row(`"Big" means at least`, "", `<select id="nms">${[100, 200, 300, 400, 600, 1000].map((v) => `<option value="${v}" ${N.minScore === v ? "selected" : ""}>${v} points</option>`).join("")}</select>`)}
        ${row("My interests", hint("Stories about these get through sooner. Comma separated."), "")}
        <input id="nkw" class="full" placeholder="e.g. rust, tauri, claude, windows" value="${esc(N.keywords.join(", "))}">`)}
    </section>`)}

    ${group("menu", menuEditorHtml())}

    ${group("day", workdayHtml())}

    ${group("focus", `
    <section class="card">
      <h3>${icon("clock")} Timer</h3>
      ${[["fw", "Focus", S.focus.work], ["fs", "Short break", S.focus.short], ["fl", "Long break", S.focus.long]].map(([id, l, v]) => row(`${l}, minutes`, "", `<input type="text" id="${id}" value="${v}" aria-label="${l} length in minutes">`)).join("")}
      ${row("Rounds before a long break", "", `<input type="number" id="fr" min="2" max="8" value="${S.focus.rounds}" aria-label="Rounds before a long break">`)}
      ${row("Face", "", `<span class="seg pick-f" role="radiogroup" aria-label="Timer face">${FOCUS_FACES.map((f) => `<button type="button" class="segb${f === normalizeFocusFace(S.focusFace) ? " on" : ""}" data-face="${f}" role="radio" aria-checked="${f === normalizeFocusFace(S.focusFace)}">${FOCUS_FACE_LABEL[f]}</button>`).join("")}</span>`)}
      ${row("Dial", "", `<span class="seg pick-f" role="radiogroup" aria-label="Dial colour">${[["dark", "Dark"], ["ink", "Paper"]].map(([v, l]) => `<button type="button" class="segb${v === normalizeFocusDialTheme(S.focusDialTheme) ? " on" : ""}" data-dial="${v}" role="radio" aria-checked="${v === normalizeFocusDialTheme(S.focusDialTheme)}">${l}</button>`).join("")}</span>`)}
    </section>
    <section class="card">
      <h3>${icon("eye")} Focus guard</h3>
      ${row("Nudge me off distractions", hint("During a focus round, opening one gets a gentle \"hey\". Nothing is blocked.", "With Back to work, 5 more min or End focus."), sw("gon", S.guard.on))}
      ${subs("gsubs", S.guard.on, `
        ${row("My distractions", hint("Sites by name, programs by file name. Comma separated.", "Sites are matched in browser tab titles; programs by file name, e.g. discord.exe."), "")}
        <input id="glist" class="full" placeholder="e.g. YouTube, Reddit, discord.exe" value="${esc(S.guard.list.join(", "))}">`)}
    </section>
    <section class="card">
      <h3>${icon("volume")} Background noise</h3>
      ${row("Sound", hint("Made on the fly, so it never loops. Pauses for calls."), `<select id="nsnd">${NOISE_KINDS.map((k) => `<option value="${k.id}" ${S.noise.sound === k.id ? "selected" : ""}>${k.label}</option>`).join("")}</select><button class="mini" id="ntry" title="Play or stop">${icon("play")}</button>`)}
      ${row("Volume", "", `<input type="range" id="nvol" min="0.05" max="1" step="0.05" value="${S.noise.volume}">`)}
      ${row("Play during focus rounds", hint("Starts with each round, stops for the break.", "Right-click your buddy → Background noise plays it any time."), sw("nfoc", S.noise.inFocus))}
    </section>`)}

    ${group("calls", `
    <section class="card">
      <h3><span class="live"></span> Keep Teams green</h3>
      ${row("Keep me Available while I step away", hint("Nudges the mouse 1 px before Teams marks you Away.", "Plus a tap of the invisible F15 key. Stops when the PC is locked."), sw("ke", K.enabled))}
      ${subs("ksubs", K.enabled, `
        ${row("Nudge after being idle for", "", `<select id="kt">${[60, 120, 180, 210, 240].map((s) => `<option value="${s}" ${K.thresholdS === s ? "selected" : ""}>${s < 120 ? s + " s" : s / 60 + " min"}</option>`).join("")}</select>`)}
        ${row("Only during work hours", hint(`${tm(K.startMin)}–${tm(K.endMin)}, set in Basics`), sw("kw", K.workHoursOnly))}
        <div class="setting sub ${K.workHoursOnly ? "" : "dim"}"><span class="grow muted">On these days</span>
          <span class="days">${days.map((d, i) => `<button class="day ${K.days[i] ? "on" : ""}" data-d="${i}">${d}</button>`).join("")}</span></div>
        ${row("Pause while I'm in a call", hint("A call is any app using your microphone."), sw("kc", K.pauseInCall))}`)}
    </section>

    <section class="card">
      <h3>${icon("phone")} During calls</h3>
      ${row("Pause music and videos", hint("Things you paused yourself stay paused.", "Spotify, a YouTube tab, any player that shows in Windows' media controls."), sw("cpau", S.callPause))}
      ${row("Turn down background apps", hint("Slows the apps below, so your call gets the CPU first.", "They go into Windows' Efficiency mode (the green leaf in Task Manager) while your microphone is in use: they keep working, just slower, and get their speed back when the call ends. Call apps, browsers and Windows itself are never touched."), sw("hon", S.hush.on))}
      ${subs("hsubs", S.hush.on, `
        ${row("Programs to turn down", hint("File names, comma separated."), `<button class="btn" id="hdef">Reset</button>`)}
        <input id="hlist" class="full" placeholder="e.g. OneDrive.exe, steam.exe" value="${esc(S.hush.list.join(", "))}">`)}
    </section>

    <section class="card">
      <h3>${icon("headphones")} Hearing</h3>
      ${row("Look after my hearing", hint(`Warns when your headphones have been too loud for too long.${hearWeek()}`, "Measured against the WHO's safe amount of 80 dB for 40 hours a week, headphones only (not speakers). It reads Windows' volume meter: nothing is recorded or sent. The level is an estimate, since every headset is different."), sw("hear", S.hearing))}
    </section>`)}

    ${group("keys", `
    <section class="card">
      <h3>${icon("zap")} Hotkeys</h3>
      <p class="muted hk-p">They work in any app. Click the keys to change them.</p>
      ${HOTKEYS.filter((h) => !("ai" in h)).map(hotkeyRow).join("")}
    </section>

    <section class="card">
      <h3>${icon("wand")} AI helpers' hotkeys</h3>
      <p class="muted hk-p">Each is only taken while its helper is on, in <a href="#" data-go="settings:ai">AI</a>.</p>
      ${HOTKEYS.filter((h) => "ai" in h).map(hotkeyRow).join("")}
    </section>

    <section class="card">
      <h3>${icon("pencil")} Text shortcuts</h3>
      ${row("Expand shortcuts as I type", hint("Type a short code in any app and it turns into your text.", "To spot them I look at the last few characters you type, in memory only: nothing is saved or sent. Deskbud's own windows are skipped. Don't use a shortcut that could be part of a password."), sw("snon", S.snippets.on))}
      ${subs("snsubs", S.snippets.on, `
        <div id="snlist"></div>
        <div class="row gap"><button class="btn" id="snadd">${icon("pencil")} Add a shortcut</button></div>
        <p class="muted">Start them with a symbol like <code>;</code> so they never go off inside normal words. <code>{date}</code>, <code>{time}</code> and <code>{clipboard}</code> fill themselves in.</p>
        <p class="muted warn" id="snwarn"></p>`)}
    </section>`)}

    ${group("phone", `
    <section class="card">
      <h3>${icon("phone")} Alerts on my phone</h3>
      <p class="muted">Alerts when you're away, and things sent both ways, through a Telegram bot of your own. No server in between.</p>
      <div id="tg"><p class="muted">Checking…</p></div>
    </section>`)}

    ${EXTRA_GROUPS.map((g) => group(g.id, g.html(GH))).join("")}

    ${group("dev", `
    <section class="card">
      <h3>${icon("laptop")} Claude Code</h3>
      ${row("Tell me when Claude finishes or needs me", hint("For tasks over about 25 s, and whenever Claude waits for you.", "This adds six small hooks to ~/.claude/settings.json (a backup is kept). Right-click your buddy to see which sessions are working."), sw("cch", ccOn))}
      ${subs("ccsubs", ccOn, `
        ${row("Act out what Claude is doing", hint("He reads, types, hammers or tests along with each session.", "A book while it reads files, typing while it edits, a hammer for builds, a flask for tests, and a \"Your turn\" sign when it's waiting. More sessions get a little helper each at his feet; click one to go to that session. Only the kind of tool is recorded, never the command or file."), sw("cshow", S.claudeShow))}
        ${row("Allow or deny Claude's requests from my bubble", hint("Allow, Deny or In terminal. I never answer on my own.", "If you're away, or already in your terminal or editor, Claude asks in the terminal as usual."), sw("cap", apOn))}
        ${row("Show my plan usage", hint("Your 5-hour and weekly Claude use, plus session cost and context when Claude sends them.", "Read from Claude Code's status line (your own status line keeps working). Plan percentages, reset times, session cost and context use are saved on this PC only."), sw("cus", usOn))}
        ${row("Sound when Claude is waiting", hint("Once you've been in another window for 2 minutes.", "A chime once, or soft waiting music until you go back (at most 3 minutes). Never during calls or in Quiet mode."),
          `<select id="cwait">${[["off", "Off"], ["chime", "A chime"], ["music", "Waiting music"]].map(([v, l]) => `<option value="${v}" ${S.claudeWait === v ? "selected" : ""}>${l}</option>`).join("")}</select>`)}`)}
      <p class="muted" id="cchMsg"></p>
    </section>

    <section class="card">
      <h3>${icon("laptop")} Codex CLI</h3>
      ${row("Tell me when Codex finishes or needs me", hint("Adds hooks to ~/.codex/hooks.json (a backup is kept). After connecting, trust them with /hooks in Codex.", "Same file-based hooks as Claude Code: no server. Codex asks you to review new hooks once."), sw("cxh", cxOn))}
      ${subs("cxsubs", cxOn, row("Allow or deny Codex requests from my bubble", hint("Uses Codex's PermissionRequest hook. I never answer on my own."), sw("cxap", cxAp)))}
      <p class="muted" id="cxMsg"></p>
    </section>

    <section class="card">
      <h3>${icon("laptop")} Cursor</h3>
      ${row("Tell me when Cursor finishes or needs me", hint("Adds hooks to ~/.cursor/hooks.json (a backup is kept).", "Activity, tool use and task-done. Cursor reloads hooks from that file."), sw("cuh", cuOn))}
      ${subs("cusubs", cuOn, row("Allow or deny Cursor shell and MCP requests from my bubble", hint("Uses beforeShellExecution and beforeMCPExecution. Unanswered requests stay as Ask.", "This hook runs before each shell command or MCP tool, so leave it off unless you want Deskbud in that path."), sw("cuap", cuAp)))}
      <p class="muted" id="cuMsg"></p>
    </section>

    <section class="card">
      <h3>${icon("branch")} Git & GitHub</h3>
      ${row("End-of-day loose ends", hint("At wrap-up, lists repos with work that's only on this PC.", "Uncommitted changes, unpushed commits or branches, and stashes, in the folders your recent Claude Code sessions used plus any you add. Read-only git commands; nothing is changed."), sw("lon", S.looseEnds.on))}
      ${subs("lsubs", S.looseEnds.on, `<input id="lfold" class="full" placeholder="More folders, comma separated, e.g. C:\\code, D:\\work" value="${esc(S.looseEnds.folders.join(", "))}">`)}
      ${row("Pull request and check alerts", hint("Approvals, change requests, merges, failed checks and review requests.", "Uses the GitHub CLI with your own sign-in, so Deskbud never sees a token. Main branches are watched for the repos you work in here. One small request every 3 minutes while you're at your PC."), sw("ghon", S.github.on))}
      ${subs("ghsubs", S.github.on, `<div class="setting"><span class="grow" id="ghst">Checking the GitHub CLI…</span><span class="row gap" id="ghbtn"></span></div>`)}
    </section>

    <section class="card">
      <h3>${icon("terminal")} Scripts</h3>
      <p class="muted">Any script, build or agent on this PC can tap me on the shoulder, or ask a yes/no question and wait for your click. <button type="button" class="more-b">Show how</button><span class="more-t" hidden>
        <span class="cmd"><code id="cmdPage">${esc(`& "${exe}" --page "Build finished" --from CI`)}</code><button class="mini" data-copy="cmdPage" title="Copy">${copySwap()}</button></span>
        <span class="cmd"><code id="cmdAsk">${esc(`$a = & "${exe}" --ask "Deploy to prod?" --yes Deploy --no Wait`)}</code><button class="mini" data-copy="cmdAsk" title="Copy">${copySwap()}</button></span>
        PowerShell shown. Capture the output (<code>$a = …</code>, or <code>a=$(…)</code> in bash) so the shell waits for your answer: exit code 0 for yes, 1 for no, 2 for no answer.
        Any CLI agent can also send activity: <code>deskbud --agent codex stop</code> or <code>deskbud --agent cursor stop</code>, with the hook JSON on stdin. Claude Code still uses <code>deskbud --cc …</code>.</span></p>
    </section>`)}

    ${group("app", `
    <section class="card">
      <h3>${icon("eyeOff")} Activity diary</h3>
      ${row("Keep an activity diary", hint("Powers My day, the comic and standup notes. Stays on this PC.", "Keeps only project, document and site names plus time spent, never window contents. Private windows are skipped. Days are kept for 90 days, then only weekly totals."), sw("aon", A.on))}
      ${row("Never log windows containing", hint("Comma separated, e.g. a client name or \"salary\"."), "")}
      <input id="aig" class="full" placeholder="optional" value="${esc(A.ignore.join(", "))}">
      <div class="row-btns"><button class="btn danger" id="aclear">${icon("trash")} Clear the diary</button></div>
    </section>

    <section class="card">
      <h3>${icon("monitor")} App</h3>
      ${row("Check for updates", hint("About twice a day, asks GitHub whether a newer version exists."), sw("upd", S.updates.check))}
      ${subs("usubs", S.updates.check, row("Install updates automatically", hint("When your PC is locked or you've been away 10 minutes.", "Downloads in the background, checks it against the release's checksum, and installs it, never during a call or focus round. Settings and notes are kept. Off: you get a Download button instead."), sw("updAuto", S.updates.auto)))}
      <div class="row gap"><button class="btn" id="summon">Bring buddy here</button><button class="btn" id="openlab">${icon("film")} Animation lab</button><span class="grow"></span><button class="btn danger" id="quit">Quit Deskbud</button></div>
    </section>`)}
    </div></div>`;

  // ---- the section list: one section at a time
  const body = $(".sbody");
  const open = (g: string) => {
    if (!SGROUPS.some((x) => x[0] === g)) g = "basics";
    const next = SGROUPS.findIndex((x) => x[0] === g);
    const dir = slideDir(lastSectionIdx, next);
    lastSectionIdx = next;
    sectionNow = g;
    $$(".sgroup").forEach((el) => (el.hidden = el.dataset.g !== g));
    slideView(body, dir);
    $$(".sj").forEach((b) => {
      const on = b.dataset.j === g;
      b.classList.toggle("on", on);
      if (on) { b.setAttribute("aria-current", "page"); b.scrollIntoView({ block: "nearest", inline: "nearest" }); } else b.removeAttribute("aria-current");
    });
    setPill?.place();
    tabPill.place();
    body.scrollTop = 0;
    tryOn();
  };
  setPill?.destroy();
  setPill = mountPill($(".sjump"), ".sj", "sj-pill");
  cleanup.push(() => { setPill?.destroy(); setPill = null; });
  $$(".sj").forEach((b) => (b.onclick = () => {
    if (sq.value) { sq.value = ""; sq.dispatchEvent(new Event("input")); } // a click in the list ends the search
    open(b.dataset.j!);
  }));
  $(".sjump").addEventListener("keydown", (e) => {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown" && e.key !== "Home" && e.key !== "End") return;
    const btns = $$(".sj").filter((b) => !b.classList.contains("none"));
    const i = btns.indexOf(document.activeElement as HTMLElement);
    if (i < 0) return;
    e.preventDefault();
    const n = e.key === "Home" ? 0 : e.key === "End" ? btns.length - 1 : (i + (e.key === "ArrowDown" ? 1 : -1) + btns.length) % btns.length;
    btns[n].focus();
    btns[n].click();
  });
  $$<HTMLAnchorElement>("[data-go]").forEach((a) => (a.onclick = (e) => { e.preventDefault(); show(a.dataset.go!); }));

  /** he's only loaded, and only moves, while his section is on screen */
  let previewLoad = false;
  const lookNow = (react?: "skin" | "hat" | "size") => preview?.look({ skin: S.skin, accessory: S.accessory, outline: S.outline, size: +($<HTMLInputElement>("#sz")?.value ?? S.size), look: S.look, character: S.character }, react);
  const tryOn = () => {
    const box = $("#tryon"), seen = box.offsetParent !== null;
    if (preview) { preview.show(seen); return; }
    if (!seen || previewLoad) return;
    previewLoad = true;
    void import("./preview").then(({ mountPreview }) => {
      if (!box.isConnected) return; // left Settings while he was loading
      preview = mountPreview(box);
      lookNow();
      preview.show(box.offsetParent !== null);
    }).catch((e) => console.warn("preview:", e));
  };
  cleanup.push(() => { preview?.destroy(); preview = null; packTake = null; packDragging = null; });
  for (const g of EXTRA_GROUPS) { const off = g.bind(view, GH); if (off) cleanup.push(off); }
  // ---- search: every word has to appear in a card's title or in one of its rows (hints included);
  // a card whose title matches shows whole, otherwise only its matching rows
  const sq = $<HTMLInputElement>("#sq");
  const norm = (t: string) => t.toLowerCase().replace(/\s+/g, " ");
  sq.oninput = () => {
    const words = norm(sq.value).trim().split(" ").filter(Boolean);
    const has = (t: string) => words.every((w) => norm(t).includes(w));
    view.classList.toggle("searching", words.length > 0);
    if (!words.length) { // done searching: back to the section you were in, whole
      $$(".sgroup .card, .sgroup .setting, .sgroup > p.muted").forEach((el) => (el.hidden = false));
      $$(".sj").forEach((b) => b.classList.remove("none"));
      $<HTMLElement>(".sq-none").hidden = true;
      return open(sectionNow);
    }
    let any = false;
    $$(".sgroup").forEach((g) => {
      let gAny = false;
      g.querySelectorAll<HTMLElement>(".card").forEach((c) => {
        const rows = [...c.querySelectorAll<HTMLElement>(".setting")];
        const whole = has(c.querySelector("h3")?.textContent ?? "") || has(g.querySelector(".sg-h")?.textContent ?? "");
        let hit = whole;
        rows.forEach((r) => { const m = whole || has(r.textContent ?? ""); r.hidden = !m; hit ||= m; });
        if (!hit && has(c.textContent ?? "")) { hit = true; rows.forEach((r) => (r.hidden = false)); }
        c.hidden = !hit; gAny ||= hit;
      });
      g.querySelectorAll<HTMLElement>(":scope > p.muted").forEach((p) => (p.hidden = true));
      g.hidden = !gAny; any ||= gAny;
      $(`.sj[data-j="${g.dataset.g}"]`).classList.toggle("none", !gAny);
    });
    $<HTMLElement>(".sq-none").hidden = any;
    $$(".sj").forEach((b) => { b.classList.remove("on"); b.removeAttribute("aria-current"); });
    body.scrollTop = 0;
    tryOn();
  };
  sq.onkeydown = (e) => { if (e.key === "Escape" && sq.value) { e.stopPropagation(); sq.value = ""; sq.dispatchEvent(new Event("input")); } };
  cleanup.push(() => view.classList.remove("searching"));
  open(settingsAt || sectionNow);
  settingsAt = "";
  tabPill.place();
  cleanup.push(bindScrollFade(body));
  cleanup.push(bindScrollFade($(".sjump")));

  // ---- Basics
  const chk = (id: string, f: (v: boolean) => void) => ($<HTMLInputElement>(id).onchange = (e) => { f((e.target as HTMLInputElement).checked); save(); });
  const sel = (id: string, f: (v: string) => void) => ($<HTMLSelectElement>(id).onchange = (e) => { f((e.target as HTMLSelectElement).value); save(); });
  const list = (id: string, max: number, f: (v: string[]) => void, msg = "Saved") => ($<HTMLInputElement>(id).onchange = (e) => {
    f((e.target as HTMLInputElement).value.split(",").map((k) => k.trim()).filter(Boolean).slice(0, max)); save(); toast(msg);
  });
  /** null when the box was cleared: the old time stays */
  const mins = (v: string) => { const [h, m] = v.split(":").map(Number); return Number.isFinite(h * 60 + m) ? h * 60 + m : null; };
  $$(".segb[data-mode]").forEach((b) => (b.onclick = () => { S.mode = b.dataset.mode as Settings["mode"]; S.shhUntil = 0; $$(".segb[data-mode]").forEach((x) => { x.classList.toggle("on", x === b); x.setAttribute("aria-checked", String(x === b)); }); save(); }));
  $<HTMLInputElement>("#ks").onchange = (e) => { const v = mins((e.target as HTMLInputElement).value); if (v === null) return settings(); K.startMin = v; save(); };
  $<HTMLInputElement>("#kn").onchange = (e) => { const v = mins((e.target as HTMLInputElement).value); if (v === null) return settings(); K.endMin = v; save(); };
  $<HTMLInputElement>("#as").onchange = async (e) => {
    const on = (e.target as HTMLInputElement).checked;
    try { on ? await autoOn() : await autoOff(); S.autostart = on; save(); toast(on ? "Starts with Windows" : "Won't start with Windows"); }
    catch { toast("Couldn't change startup setting"); }
  };
  chk("#hcap", (v) => (S.hideFromCapture = v));
  $$(".pick-c .segb").forEach((b) => (b.onclick = () => {
    S.colours = b.dataset.colSet === "windows" ? "windows" : "light";
    $$(".pick-c .segb").forEach((x) => { x.classList.toggle("on", x === b); x.setAttribute("aria-checked", String(x === b)); });
    save();
  }));
  chk("#hf", (v) => (S.hideFullscreen = v));

  // ---- My details
  void bindDetails();

  // ---- Buddy
  $<HTMLInputElement>("#un").onchange = (e) => { S.userName = (e.target as HTMLInputElement).value.trim().slice(0, 30); save(); toast("Nice to meet you!"); };
  $<HTMLInputElement>("#bd").onchange = (e) => { const v = (e.target as HTMLInputElement).value; S.birthday = v ? v.slice(5) : ""; save(); };
  const um = document.getElementById("unmute");
  if (um) um.onclick = async () => { const m = await loadMemory(); m.muted = {}; m.dismissed = {}; await saveMemory(m); await emit("unmute-all"); /* he keeps his own copy */ toast("All suggestions unmuted"); settings(); };
  $$("#chars .look").forEach((b) => (b.onclick = () => {
    S.character = b.dataset.char || BUILTIN_CHARACTER;
    $$("#chars .look").forEach((x) => { x.classList.toggle("on", x === b); x.setAttribute("aria-pressed", String(x === b)); });
    const box = document.getElementById("builtin-look");
    if (box) box.hidden = S.character !== BUILTIN_CHARACTER;
    lookNow("skin"); save();
  }));
  $$("#skins .look").forEach((b) => (b.onclick = () => {
    S.skin = b.dataset.skin || "ink";
    $$("#skins .look").forEach((x) => { x.classList.toggle("on", x === b); x.setAttribute("aria-pressed", String(x === b)); });
    lookNow("skin"); save();
  }));
  const reloadChars = async (note?: string) => {
    await refreshCustomCharacters();
    const id = resolveCharacterId(S.character);
    if (id !== S.character) { S.character = id; await save(); }
    await emit("characters-changed");
    if (note) toast(note);
    settings();
  };
  const sayImport = (text: string, bad = false) => {
    const el = document.getElementById("ch-msg");
    if (!el) { toast(text); return; }
    el.hidden = false;
    el.textContent = text;
    el.classList.toggle("bad", bad);
    if (bad) shake(document.getElementById("ch-drop"));
  };
  const importPath = async (path: string) => {
    try {
      const got = await invoke<{ kind: string; id: string; name: string }>("characters_import", { path });
      if (got.kind === "skin") {
        await refreshCustomSkins();
        S.skin = got.id;
        S.character = BUILTIN_CHARACTER;
        await save();
        await emit("skins-changed");
        sayImport(`Imported skin ${got.name}`);
      } else {
        await refreshCustomCharacters();
        S.character = got.id;
        await save();
        await emit("characters-changed");
        sayImport(`Imported ${got.name}`);
      }
      settings();
    } catch (e) {
      sayImport(String(e).replace(/^Error:\s*/, "") || "That isn't a character pack.", true);
    }
  };
  packTake = (paths) => {
    const zone = document.getElementById("ch-drop");
    if (zone) playDropFx(zone, paths.map(formatChip), zone);
    if (paths[0]) void importPath(paths[0]);
  };
  packDragging = (on) => document.getElementById("ch-drop")?.classList.toggle("over", on);
  $("#ch-folder").onclick = async () => {
    const path = await invoke<string>("characters_pick_folder").catch(() => "");
    if (path) void importPath(path);
  };
  $("#ch-zip").onclick = async () => {
    const path = await invoke<string>("characters_pick_zip").catch(() => "");
    if (path) void importPath(path);
  };
  $("#ch-open").onclick = () => invoke("characters_open_folder").catch(() => toast("Couldn't open the characters folder"));
  $("#ch-reload").onclick = () => void reloadChars("Characters reloaded");
  $("#ch-tmpl").onclick = async () => {
    const btn = $<HTMLButtonElement>("#ch-tmpl");
    try {
      await flashBtn(btn, async () => { await invoke("characters_create_starter"); await refreshCustomCharacters(); await emit("characters-changed"); }, { busy: "Creating…", done: "✓ Saved" });
      settings();
    }
    catch { toast("Couldn't create the starter character"); }
  };
  const patchLook = (fn: (l: typeof S.look) => void) => { fn(S.look); S.look = normalizeLook(S.look); lookNow("skin"); save(); };
  sel("#lk-hair", (v) => patchLook((l) => { l.hair = v as typeof l.hair; }));
  sel("#lk-glass", (v) => patchLook((l) => { l.glasses = v as typeof l.glasses; }));
  sel("#lk-fit", (v) => patchLook((l) => { l.outfit = v as typeof l.outfit; }));
  sel("#lk-extra", (v) => patchLook((l) => { l.extra = v as typeof l.extra; }));
  $$("#lk-colors input[data-col]").forEach((inp) => {
    (inp as HTMLInputElement).oninput = () => {
      const k = (inp as HTMLInputElement).dataset.col as keyof typeof S.look.colors;
      S.look.colors[k] = (inp as HTMLInputElement).value;
      const hex = view.querySelector<HTMLInputElement>(`input[data-hex="${k}"]`);
      if (hex) hex.value = (inp as HTMLInputElement).value;
      lookNow();
    };
    (inp as HTMLInputElement).onchange = () => { S.look = normalizeLook(S.look); save(); };
  });
  $$("#lk-colors input[data-hex]").forEach((inp) => {
    const el = inp as HTMLInputElement;
    const field = bindPatient(el, (v) => normalizeHex(v) ? null : "Use a hex colour like ff4500 or #FF4500");
    const apply = () => {
      const hex = normalizeHex(el.value);
      if (!hex) { field.show(); shake(el); return; }
      const k = el.dataset.hex as keyof typeof S.look.colors;
      el.value = hex;
      S.look.colors[k] = hex;
      const pick = view.querySelector<HTMLInputElement>(`input[data-col="${k}"]`);
      if (pick) pick.value = hex.length === 9 ? hex.slice(0, 7) : hex;
      S.look = normalizeLook(S.look);
      lookNow();
      save();
    };
    el.onchange = apply;
    el.onblur = apply;
  });
  bindHold($<HTMLButtonElement>("#lk-reset"), () => { S.look = resetLookColors(S.look); lookNow("skin"); save(); settings(); }, "Hold to reset the custom colours.");
  $("#lk-save").onclick = async () => {
    const btn = $<HTMLButtonElement>("#lk-save");
    const id = `look-${Date.now().toString(36)}`;
    try {
      await flashBtn(btn, async () => {
        await invoke("skins_save_pack", { id, name: "My look", palette: lookAsSkin(id, "My look", S.skin, S.look).palette });
        await refreshCustomSkins();
        S.skin = id;
        await save();
        await emit("skins-changed");
      });
      settings();
    } catch { toast("Couldn't save the skin"); }
  };
  const reloadSkins = async (note?: string) => {
    await refreshCustomSkins();
    const id = resolveSkinId(S.skin);
    if (id !== S.skin) { S.skin = id; await save(); }
    await emit("skins-changed");
    if (note) toast(note);
    settings();
  };
  $("#sk-open").onclick = () => invoke("skins_open_folder").catch(() => toast("Couldn't open the skins folder"));
  $("#sk-reload").onclick = () => void reloadSkins("Skins reloaded");
  $("#sk-tmpl").onclick = async () => {
    const btn = $<HTMLButtonElement>("#sk-tmpl");
    try {
      await flashBtn(btn, async () => { await invoke("skins_create_template"); await refreshCustomSkins(); await emit("skins-changed"); }, { busy: "Creating…", done: "✓ Saved" });
      settings();
    }
    catch { toast("Couldn't create the starter skin"); }
  };
  sel("#acc", (v) => { S.accessory = v as Settings["accessory"]; lookNow("hat"); });
  $<HTMLInputElement>("#sz").oninput = () => lookNow(); // here as you drag; the one on your desktop when you let go
  $<HTMLInputElement>("#sz").onchange = (e) => { S.size = +(e.target as HTMLInputElement).value; lookNow("size"); save(); };
  chk("#outl", (v) => { S.outline = v; lookNow(); });
  chk("#smv", (v) => (S.smoothMove = v));
  chk("#ro", (v) => (S.roam = v));
  $<HTMLSelectElement>("#motion").onchange = (e) => { S.motion = (e.target as HTMLSelectElement).value as Settings["motion"]; void save(); };
  chk("#one", (v) => (S.oneScreen = v));
  chk("#desk", (v) => (S.deskReact = v));
  chk("#due", (v) => (S.dueDates = v));
  chk("#ksn", (v) => (S.keepSnips = v));
  chk("#life", (v) => (S.life = v));
  chk("#dnc", (v) => (S.dance = v));
  chk("#sing", (v) => (S.singAlong = v));
  chk("#pcur", (v) => (S.play.cursor = v));
  chk("#ptyp", (v) => (S.play.typing = v));
  sel("#wu", (v) => (S.weather.unit = v as "c" | "f"));
  // the city saves when you leave the box or press Enter, like every other field
  $<HTMLInputElement>("#wc").onchange = async (e) => {
    const i = e.target as HTMLInputElement, c = i.value.trim();
    if (!c || c === S.weather.city) return;
    try {
      const g = await geocode(c);
      if (!g) { toast("City not found"); i.value = S.weather.city; return; }
      S.weather = { ...S.weather, city: g.name, lat: g.lat, lon: g.lon };
      i.value = g.name;
      await save();
      toast(`Weather set for ${g.name}`);
      lab("__weather");
    } catch { toast("Couldn't reach the weather service"); }
  };
  $<HTMLInputElement>("#wc").onkeydown = (e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); };
  chk("#non", (v) => { N.on = v; reveal("nsubs", v); });
  sel("#nms", (v) => (N.minScore = +v));
  list("#nkw", 20, (v) => (N.keywords = v), "Interests saved");

  // ---- Right-click menu
  bindMenuEditor();

  // ---- Work day
  bindWorkday();

  // ---- Focus
  const bindDur = (id: string, key: "work" | "short" | "long", min: number, max: number) => {
    const i = $<HTMLInputElement>(id);
    const field = bindPatient(i, (v) => durationInRange(parseDuration(v), min, max) ? null : `${min} to ${max} minutes, like 25, 25m or 1h 30m`);
    const commit = () => {
      const mins = parseDuration(i.value);
      if (!durationInRange(mins, min, max)) { field.show(); shake(i); return; }
      S.focus[key] = Math.round(mins);
      i.value = String(S.focus[key]);
      save();
    };
    i.onchange = commit;
    i.onblur = commit;
  };
  bindDur("#fw", "work", 5, 180); bindDur("#fs", "short", 1, 30); bindDur("#fl", "long", 5, 60);
  $<HTMLInputElement>("#fr").onchange = () => {
    const i = $<HTMLInputElement>("#fr");
    S.focus.rounds = Math.max(+i.min, Math.min(+i.max, +i.value || S.focus.rounds));
    i.value = String(S.focus.rounds); save();
  };
  $$(".pick-f .segb").forEach((b) => (b.onclick = () => {
    if (b.dataset.face) S.focusFace = normalizeFocusFace(b.dataset.face); else S.focusDialTheme = normalizeFocusDialTheme(b.dataset.dial);
    b.parentElement!.querySelectorAll("button").forEach((x) => { x.classList.toggle("on", x === b); x.setAttribute("aria-checked", String(x === b)); });
    void save();
  }));
  chk("#gon", (v) => { S.guard.on = v; reveal("gsubs", v); });
  list("#glist", 40, (v) => (S.guard.list = v), "Distractions saved");
  sel("#nsnd", (v) => (S.noise.sound = v as NoiseKind));
  $<HTMLInputElement>("#nvol").oninput = (e) => { S.noise.volume = +(e.target as HTMLInputElement).value; save(); };
  chk("#nfoc", (v) => (S.noise.inFocus = v));
  $("#ntry").onclick = () => lab("__noise");

  // ---- Calls
  chk("#ke", (v) => { K.enabled = v; reveal("ksubs", v); });
  sel("#kt", (v) => (K.thresholdS = +v));
  chk("#kw", (v) => { K.workHoursOnly = v; $(".setting.sub").classList.toggle("dim", !v); });
  $$(".day").forEach((b) => (b.onclick = () => { const i = +b.dataset.d!; K.days[i] = !K.days[i]; b.classList.toggle("on", K.days[i]); save(); }));
  chk("#kc", (v) => (K.pauseInCall = v));
  chk("#cpau", (v) => (S.callPause = v));
  chk("#hon", (v) => { S.hush.on = v; reveal("hsubs", v); });
  list("#hlist", 60, (v) => (S.hush.list = v));
  $("#hdef").onclick = () => { S.hush.list = [...HUSH_DEFAULTS]; $<HTMLInputElement>("#hlist").value = S.hush.list.join(", "); save(); toast("Back to the usual list"); };
  chk("#hear", (v) => (S.hearing = v));

  // ---- Shortcuts
  bindHotkeys();
  bindSnippets();

  // ---- Phone
  bindTelegram();

  // ---- Developers
  $<HTMLInputElement>("#cch").onchange = async (e) => {
    const el = e.target as HTMLInputElement, msg = $("#cchMsg");
    try {
      el.checked = await invoke<boolean>("claude_hooks_set", { on: el.checked });
      msg.textContent = el.checked ? "Connected. Takes effect in new Claude Code sessions." : "Disconnected.";
      reveal("ccsubs", el.checked);
      $<HTMLInputElement>("#cus").checked = await invoke<boolean>("claude_usage_status").catch(() => false);
      if (!el.checked) $<HTMLInputElement>("#cap").checked = false;
    } catch (err) { el.checked = !el.checked; msg.textContent = String(err); }
  };
  chk("#cshow", (v) => (S.claudeShow = v));
  $<HTMLInputElement>("#cap").onchange = async (e) => {
    const el = e.target as HTMLInputElement, msg = $("#cchMsg");
    try {
      el.checked = await invoke<boolean>("claude_approvals_set", { on: el.checked });
      msg.textContent = el.checked ? "On. Takes effect in new Claude Code sessions." : "Off. Claude asks in the terminal.";
    } catch (err) { el.checked = !el.checked; msg.textContent = String(err); }
  };
  $<HTMLInputElement>("#cus").onchange = async (e) => {
    const el = e.target as HTMLInputElement, msg = $("#cchMsg");
    try {
      el.checked = await invoke<boolean>("claude_usage_set", { on: el.checked });
      msg.textContent = el.checked ? "On. Shows up after your next message to Claude." : "Off. Your own status line (if any) is back.";
    } catch (err) { el.checked = !el.checked; msg.textContent = String(err); }
  };
  sel("#cwait", (v) => (S.claudeWait = v as Settings["claudeWait"]));
  const bindAgent = (id: string, agent: string, msg: string, subsId: string, apId: string) => {
    const el = document.getElementById(id) as HTMLInputElement | null;
    if (!el) return;
    el.onchange = async () => {
      const m = $(msg);
      try {
        el.checked = await invoke<boolean>("agent_hooks_set", { agent, on: el.checked });
        m.textContent = el.checked ? `Connected. Takes effect in new ${agent === "codex" ? "Codex" : "Cursor"} sessions.` : "Disconnected.";
        reveal(subsId, el.checked);
        if (!el.checked) { const ap = document.getElementById(apId) as HTMLInputElement | null; if (ap) ap.checked = false; }
      } catch (err) { el.checked = !el.checked; m.textContent = String(err); }
    };
  };
  bindAgent("cxh", "codex", "#cxMsg", "cxsubs", "cxap");
  bindAgent("cuh", "cursor", "#cuMsg", "cusubs", "cuap");
  const bindAp = (id: string, agent: string, msg: string) => {
    const el = document.getElementById(id) as HTMLInputElement | null;
    if (!el) return;
    el.onchange = async () => {
      const m = $(msg);
      try {
        el.checked = await invoke<boolean>("agent_approvals_set", { agent, on: el.checked });
        m.textContent = el.checked ? "On. Takes effect in new sessions." : "Off.";
      } catch (err) { el.checked = !el.checked; m.textContent = String(err); }
    };
  };
  bindAp("cxap", "codex", "#cxMsg");
  bindAp("cuap", "cursor", "#cuMsg");
  chk("#lon", (v) => { S.looseEnds.on = v; reveal("lsubs", v); });
  list("#lfold", 20, (v) => (S.looseEnds.folders = v), "Folders saved");
  bindGitHub();
  $$("[data-copy]").forEach((b) => (b.onclick = () => copyText(document.getElementById(b.dataset.copy!)!.textContent ?? "", "Copied", b)));

  // ---- App
  $<HTMLInputElement>("#aon").onchange = (e) => { S.activity.on = (e.target as HTMLInputElement).checked; save(); toast(S.activity.on ? "Diary on" : "Diary paused"); };
  list("#aig", 30, (v) => (S.activity.ignore = v));
  bindHold($<HTMLButtonElement>("#aclear"), () => void forgetDiary(null), "Hold to clear the activity diary.");
  chk("#upd", (v) => { S.updates.check = v; reveal("usubs", v); });
  chk("#updAuto", (v) => (S.updates.auto = v));
  $("#summon").onclick = () => emit("tray", "summon");
  $("#openlab").onclick = () => show("lab");
  $("#quit").onclick = () => invoke("quit");
}

/** the switch each of his own hotkeys has (the AI helpers' come and go with the helper) */
const HK_ON: Partial<Record<HotkeyId, "launcherHotkey" | "micHotkey" | "pinHotkey" | "plainPaste" | "answerHotkey">> = { answer: "answerHotkey", launcher: "launcherHotkey", mic: "micHotkey", pin: "pinHotkey", paste: "plainPaste" };

function hotkeyRow(h: (typeof HOTKEYS)[number]) {
  const on = HK_ON[h.id];
  return `<div class="setting hk" data-hk="${h.id}"><span class="grow">${h.label}<small>${h.hint}</small><small class="hk-say" aria-live="polite" hidden></small></span>
    <button class="mini hk-back" title="Back to ${HOTKEY_DEFAULTS[h.id]}" aria-label="Back to ${HOTKEY_DEFAULTS[h.id]}" hidden>${icon("repeat")}</button>
    <button class="hk-keys"></button>
    ${on ? `<label class="switch"><input type="checkbox" aria-label="${h.label}" ${S[on] ? "checked" : ""}><i></i></label>` : ""}</div>`;
}

/** Settings → Shortcuts: change a hotkey by pressing the new one. Rust says which ones other apps have. */
function bindHotkeys() {
  type St = { id: HotkeyId; state: "on" | "taken" | "off"; types: string | null };
  let states: St[] = [];
  let stop: (() => void) | null = null; // set while listening for new keys
  const rowOf = (id: string) => view.querySelector<HTMLElement>(`[data-hk="${id}"]`)!;
  const say = (id: string, text: string, bad = false) => { const s = rowOf(id).querySelector<HTMLElement>(".hk-say")!; s.textContent = text; s.hidden = !text; s.classList.toggle("bad", bad); };

  const draw = (h: (typeof HOTKEYS)[number]) => {
    const r = rowOf(h.id), keys = S.hotkeys[h.id], b = r.querySelector<HTMLElement>(".hk-keys")!, st = states.find((x) => x.id === h.id);
    b.innerHTML = keyCaps(keys);
    b.setAttribute("aria-label", `${h.label}: ${keys}. Change`);
    b.classList.remove("rec");
    r.querySelector<HTMLElement>(".hk-back")!.hidden = keys === h.keys;
    if (st?.state === "taken") say(h.id, "Another app has these keys. Pick others.", true);
    else if (st?.state === "on" && st.types) say(h.id, `These keys also type “${st.types}” on one of your keyboards.`, true);
    else say(h.id, "");
  };
  const drawAll = () => { if (!stop) HOTKEYS.forEach(draw); };

  const set = (id: HotkeyId, keys: string) => { S.hotkeys = { ...S.hotkeys, [id]: keys }; states = states.filter((s) => s.id !== id); return save(); };
  /** whose keys these are already, if they're one of his */
  const owner = (keys: string, id: HotkeyId) => HOTKEYS.find((h) => h.id !== id && S.hotkeys[h.id] === keys);

  const record = (h: (typeof HOTKEYS)[number]) => {
    stop?.();
    const b = rowOf(h.id).querySelector<HTMLElement>(".hk-keys")!;
    const ask = () => { b.textContent = "Press the keys…"; };
    b.classList.add("rec");
    ask();
    say(h.id, "Esc keeps the ones you have.");
    void invoke("hotkeys_pause", { on: true }).catch(() => {});
    let busy = false;
    const key = async (e: KeyboardEvent) => {
      e.preventDefault(); e.stopImmediatePropagation();
      if (busy) return;
      if (e.type === "keyup") { if (b.textContent!.includes("…")) ask(); return; }
      if (e.key === "Escape" || e.key === "Tab") { stop?.(); return; }
      const gr = e.getModifierState("AltGraph"); // AltGr is Ctrl+Alt, but the browser reports it on its own
      const c = comboFrom({ ctrl: e.ctrlKey || gr, alt: e.altKey || gr, shift: e.shiftKey, meta: e.metaKey, code: e.keyCode });
      if ("holding" in c) { if (c.holding) b.innerHTML = `${keyCaps(c.holding)} + …`; return; }
      if ("error" in c) { say(h.id, c.error, true); shake(b); return; }
      b.innerHTML = keyCaps(c.keys);
      const mine = owner(c.keys, h.id);
      if (mine) { say(h.id, `That's already “${mine.label}”. Pick another.`, true); shake(b); return; }
      busy = true;
      const k = await invoke<{ ok: boolean; free: boolean }>("hotkey_check", { keys: c.keys }).catch(() => null);
      busy = false;
      if (!stop) return; // left meanwhile
      if (k && !k.free) { say(h.id, "Another app has those. Pick others.", true); shake(b); return; }
      if (c.keys !== S.hotkeys[h.id]) { await set(h.id, c.keys); toast(`${h.label}: ${c.keys}`); }
      stop?.();
    };
    const away = () => stop?.();
    const timer = window.setTimeout(away, 15_000); // Rust takes them back by itself after 20 s
    document.addEventListener("keydown", key, true);
    document.addEventListener("keyup", key, true);
    window.addEventListener("blur", away);
    b.addEventListener("blur", away);
    stop = () => {
      stop = null;
      clearTimeout(timer);
      document.removeEventListener("keydown", key, true);
      document.removeEventListener("keyup", key, true);
      window.removeEventListener("blur", away);
      b.removeEventListener("blur", away);
      void invoke("hotkeys_pause", { on: false }).catch(() => {});
      if (b.isConnected) drawAll();
    };
  };

  for (const h of HOTKEYS) {
    const r = rowOf(h.id), b = r.querySelector<HTMLElement>(".hk-keys")!, on = HK_ON[h.id];
    b.onclick = () => { if (b.classList.contains("rec")) stop?.(); else { b.focus(); record(h); } };
    r.querySelector<HTMLElement>(".hk-back")!.onclick = () => {
      const mine = owner(h.keys, h.id);
      if (mine) { say(h.id, `${h.keys} is “${mine.label}” now. Change that one first.`, true); return; }
      void set(h.id, h.keys);
      draw(h);
    };
    if (on) r.querySelector<HTMLInputElement>(".switch input")!.onchange = (e) => { S[on] = (e.target as HTMLInputElement).checked; void save(); };
  }
  const got = (l: St[] | null) => { states = l ?? []; if (view.querySelector("[data-hk]")) drawAll(); };
  const un = listen<St[]>("hotkeys", (e) => got(e.payload));
  void invoke<St[]>("hotkeys_status").then(got).catch(() => {});
  drawAll();
  cleanup.push(() => { stop?.(); void un.then((f) => f()); });
}

/** Settings → Right-click menu: a small copy of the menu, and where each entry goes in it. */
function menuEditorHtml() {
  const choice = (m: (typeof MENU_ITEMS)[number]) => {
    const opts: [MenuPlace, string][] = "kind" in m ? [["menu", "On"], ["off", "Off"]] : [["menu", "Menu"], ["more", "More"], ["off", "Off"]];
    return `<span class="seg pick" role="radiogroup" aria-label="${m.label}">${opts.map(([v, l]) => `<label class="segb"><input type="radio" name="mi-${m.id}" value="${v}"><span>${l}</span></label>`).join("")}</span>`;
  };
  return `<div class="med">
      <div class="med-see"><div id="mprev"></div></div>
      <section class="card med-list">
        <p class="muted med-p"><b>Menu</b> shows it straight away. <b>More</b> keeps it one click further, so the menu stays short.</p>
        ${MENU_ITEMS.map((m) => `<div class="setting" data-mi="${m.id}"><span class="ico">${icon(m.icon)}</span><span class="grow">${m.label}</span>${choice(m)}</div>`).join("")}
        <div class="row-btns"><button class="btn" id="mreset">Back to the usual menu</button></div>
      </section>
    </div>`;
}

function bindMenuEditor() {
  // "alert" and "switch" entries have only On and Off
  const placeOf = (m: (typeof MENU_ITEMS)[number]): MenuPlace => { const p = menuPlace(S, m.id); return p === "more" && "kind" in m ? "menu" : p; };
  const draw = () => {
    for (const m of MENU_ITEMS) $<HTMLInputElement>(`input[name="mi-${m.id}"][value="${placeOf(m)}"]`).checked = true;
    const { first, rest } = splitMenu(MENU_ITEMS.filter((m) => !("kind" in m)), placeOf);
    const ordered = [...first.filter((m) => placeOf(m) === "menu"), ...first.filter((m) => placeOf(m) === "more")];
    const it = (m: (typeof MENU_ITEMS)[number]) => `<span class="mp-i ${"live" in m ? "live" : ""}" data-pi="${m.id}">${icon(m.icon)}<em>${m.label}</em></span>`;
    const on = (id: MenuItemId) => menuPlace(S, id) !== "off";
    $("#mprev").innerHTML = `<div class="mp" role="img" aria-label="Your menu: ${ordered.map((m) => m.label).join(", ")}${rest.length ? `. Under More: ${rest.map((m) => m.label).join(", ")}` : ""}">
      <div class="mp-t"><span class="ink">${icon("headphones")}Focus</span><span>${icon("note")}Note</span><span>${icon("camera")}Snip</span></div>
      ${on("claude") ? `<div class="mp-a"><span class="mp-i live" data-pi="claude">${icon("laptop")}<em>Claude · 1 working</em></span></div>` : ""}
      <div class="mp-l">${ordered.map(it).join("")}${rest.length ? `<span class="mp-i" data-pi-more>${icon("dots")}<em>More (${rest.length})…</em></span>` : ""}</div>
      <div class="mp-m"><span class="${S.mode === "chill" ? "on" : ""}">Chill</span><span class="${S.mode === "work" ? "on" : ""}">Work</span><span class="${S.mode === "quiet" ? "on" : ""}">Quiet</span></div>
      <div class="mp-s"><span>Teams green</span>${on("noise") ? `<span data-pi="noise">Noise</span>` : ""}</div>
      <div class="mp-f"><span>Settings…</span><span>Help…</span><span>Hide</span></div>
    </div>
    <p class="muted center">Faded ones only show while there's something in them.</p>`;
  };
  /** point at an entry in the small menu while you're on its row */
  const mark = (id: string | null) => {
    $$("#mprev .hl").forEach((e) => e.classList.remove("hl"));
    if (id) (view.querySelector(`#mprev [data-pi="${id}"]`) ?? (menuPlace(S, id as MenuItemId) === "more" ? view.querySelector("#mprev [data-pi-more]") : null))?.classList.add("hl");
  };
  $$("[data-mi]").forEach((r) => {
    const id = r.dataset.mi!;
    r.onmouseenter = () => mark(id);
    r.onmouseleave = () => mark(null);
    r.addEventListener("focusin", () => mark(id));
    r.addEventListener("focusout", () => mark(null));
    r.onchange = (e) => {
      const v = (e.target as HTMLInputElement).value as MenuPlace;
      S.menu = { ...S.menu, [id]: v !== "off" };
      if (v !== "off") S.menuFirst = { ...S.menuFirst, [id]: v === "menu" };
      save(); draw(); mark(id);
    };
  });
  bindHold($<HTMLButtonElement>("#mreset"), () => { S.menu = { ...MENU_DEFAULTS }; S.menuFirst = { ...MENU_FIRST_DEFAULTS }; save(); draw(); toast("Back to the usual menu"); }, "Hold to reset the right-click menu.");
  // a mode picked under Basics shows in the small menu too
  $$(".segb[data-mode]").forEach((b) => b.addEventListener("click", draw));
  draw();
}

/** Settings → Text shortcuts: the list, edited in place (saved as you go). */
function bindSnippets() {
  const SN = S.snippets;
  const list = $("#snlist");
  const draw = () => {
    list.innerHTML = SN.list.map((s, i) => `
      <div class="snip-row">
        <input class="snab" data-i="${i}" value="${esc(s.abbr)}" placeholder=";sig" spellcheck="false" aria-label="Shortcut">
        <textarea class="sntx" data-i="${i}" rows="${Math.min(4, s.text.split("\n").length)}" placeholder="What it becomes" aria-label="Text">${esc(s.text)}</textarea>
        <button class="mini" data-del="${i}" title="Delete">${icon("x")}</button>
      </div>`).join("") || `<p class="muted">No shortcuts yet.</p>`;
    const hidden = hiddenShortcuts(SN.list);
    $("#snwarn").textContent = hidden.map((h) => `"${h.abbr}" can't be typed: "${h.by}" goes off first.`).join(" ");
    $$<HTMLInputElement>(".snab").forEach((el) => (el.onchange = () => {
      const i = +el.dataset.i!;
      const p = abbrProblem(el.value);
      if (p) { toast(p); shake(el); el.value = SN.list[i].abbr; return; }
      if (SN.list.some((s, j) => j !== i && s.abbr === el.value.trim())) { toast("You already have that one"); shake(el); el.value = SN.list[i].abbr; return; }
      SN.list[i].abbr = el.value.trim();
      save(); draw();
    }));
    $$<HTMLTextAreaElement>(".sntx").forEach((el) => (el.onchange = () => {
      const i = +el.dataset.i!;
      if (!el.value) { toast("Give it some text"); shake(el); el.value = SN.list[i].text; return; }
      SN.list[i].text = el.value.slice(0, 4000);
      save();
    }));
    $$<HTMLButtonElement>("[data-del]").forEach((b) => (b.onclick = async () => {
      const row = b.closest<HTMLElement>(".snip-row");
      if (row) await collapseAway(row);
      SN.list.splice(+b.dataset.del!, 1); save(); draw();
    }));
  };
  $<HTMLInputElement>("#snon").onchange = (e) => { SN.on = (e.target as HTMLInputElement).checked; save(); toast(SN.on ? "Shortcuts on. Try typing ;date" : "Shortcuts off"); };
  $("#snadd").onclick = () => {
    let n = SN.list.length + 1;
    while (SN.list.some((s) => s.abbr === `;new${n}`)) n++;
    SN.list.push({ abbr: `;new${n}`, text: "Your text here" });
    save(); draw();
    const rows = $$<HTMLInputElement>(".snab");
    rows[rows.length - 1]?.select();
  };
  draw();
}

/** A scalable SVG QR code for a short URL (offline; drawn in the panel). */
function qrSvg(text: string): string {
  const q = qrcode(0, "M");
  q.addData(text);
  q.make();
  return q.createSvgTag({ cellSize: 4, margin: 4, scalable: true });
}

/** Settings → Phone: link your own Telegram bot, then pick what it tells you. */
type TgStatus = { linked: boolean; bot: string; low: boolean; unplug: boolean; full: boolean; claude: boolean; inbox: boolean; approvals: boolean; handoff: boolean; status: boolean; reply: boolean; error: string; levels: number[]; hasBattery: boolean };
function bindTelegram() {
  const box = $("#tg");
  const pcts = (l: number[]) => l.map((n) => `${n}%`).join(", ").replace(/, ([^,]*)$/, " and $1");
  const sw = (id: string, on: boolean) => `<label class="switch"><input type="checkbox" id="${id}" ${on ? "checked" : ""}><i></i></label>`;
  const render = async () => {
    if (!box.isConnected) return;
    const t = await invoke<TgStatus>("tg_status").catch(() => null);
    if (!t) { box.innerHTML = `<p class="muted warn">Couldn't read the alert settings.</p>`; return; }
    const [apOn, ccOn] = await Promise.all([invoke<boolean>("claude_approvals_status").catch(() => false), invoke<boolean>("claude_hooks_status").catch(() => false)]);
    if (!t.linked) {
      box.innerHTML = `
        <ol class="muted steps">
          <li>In Telegram, open <a href="#" id="tgbf">@BotFather</a>, send <code>/newbot</code>, give it any name, and copy the token it gives you.</li>
          <li>Paste the token here and press Connect.</li>
          <li>Open the link I show you and press <b>Start</b>. That chat is where alerts go.</li>
        </ol>
        <div class="row gap"><input id="tgtok" class="grow" type="password" placeholder="Bot token, like 123456789:AAH…" autocomplete="off" spellcheck="false"><button class="btn primary" id="tgcon">Connect</button></div>
        <p class="muted warn">${esc(t.error)}</p>`;
      $("#tgbf").onclick = (e) => { e.preventDefault(); void invoke("shell_open", { target: "https://t.me/BotFather" }); };
      const go = async () => {
        const i = $<HTMLInputElement>("#tgtok"), b = $<HTMLButtonElement>("#tgcon");
        if (!i.value.trim()) return toast("Paste the token from @BotFather");
        b.disabled = true; b.textContent = "Checking…";
        try { wait(await invoke<{ bot: string; url: string }>("tg_connect", { token: i.value })); }
        catch (e) { toast(String(e).slice(0, 120)); b.disabled = false; b.textContent = "Connect"; }
      };
      $("#tgcon").onclick = () => void go();
      $<HTMLInputElement>("#tgtok").onkeydown = (e) => { if (e.key === "Enter") void go(); };
      return;
    }
    box.innerHTML = `
      <div class="setting"><span class="grow">Sending to <b>@${esc(t.bot)}</b></span><span class="row gap"><button class="btn" id="tgtest">Send a test</button><button class="btn danger" id="tgun">Unlink</button></span></div>
      <h4 class="sub-h">Battery</h4>
      ${t.hasBattery ? "" : `<p class="muted">This PC has no battery, so there's nothing to warn you about yet.</p>`}
      <div class="setting"><span class="grow">Battery low${hint(`At ${pcts(t.levels)} while not charging.`, "The last one comes just before Windows puts the laptop to sleep, because nothing can be sent after that.")}</span>${sw("tglow", t.low)}</div>
      <div class="setting"><span class="grow">Charger unplugged${hint("At most once every 10 minutes.")}</span>${sw("tgunp", t.unplug)}</div>
      <div class="setting"><span class="grow">Fully charged${hint("Sent silently, so your phone doesn't buzz.")}</span>${sw("tgfull", t.full)}</div>
      <h4 class="sub-h">While I'm away from the desk</h4>
      <p class="muted">Away: the PC is locked, or untouched for 2 minutes. At the desk, he tells you himself.</p>
      <div class="setting"><span class="grow">Pages and questions from scripts${hint("Questions come with their two buttons; your tap answers the script.", "<code>deskbud --page</code> arrives as a message; <code>deskbud --ask</code> comes with its two buttons.")}</span>${sw("tginb", t.inbox)}</div>
      ${ccOn ? "" : `<p class="muted">Using Claude Code? <a href="#" data-j2="dev">Connect it</a> and Claude can reach you here too.</p>`}
      <div class="subs ${ccOn ? "" : "off"}">
        <div class="setting"><span class="grow">Claude Code finished or needs me</span>${sw("tgcl", t.claude)}</div>
        <div class="setting ${apOn ? "" : "dim"}"><span class="grow">Allow or deny Claude's requests from my phone${hint(apOn ? "The whole command, with Allow, Deny and In terminal." : "Needs \"Allow or deny Claude's requests from my bubble\" (Developers) first.", "Only taps from your own Telegram chat count. Claude waits up to 10 minutes for you, then asks in the terminal as usual; if you come back first, the request moves to his bubble.")}</span>${sw("tgap", t.approvals)}</div>
        <div class="setting"><span class="grow">Reply to Claude from my phone${hint("Reply to its last message and Claude carries on, as if you'd typed it.", "When Claude finishes, you get the last thing it said. Reply to that message (or just send one, if only one session is waiting) and Claude carries on in the same session. While it waits, the session looks busy on the PC. It stops waiting when you come back to the desk, when you tap <b>Let it stop</b>, or after 8 hours. Only messages from your own Telegram chat count. A session that was already open before you turned this on may need restarting first.")}</span>${sw("tgrp", t.reply)}</div>
        <div class="setting"><span class="grow">Answer /claude with what Claude is doing${hint(`Send <b>@${esc(t.bot)}</b> <code>/claude</code> for each session's task, step and plan.`, "The command it's running, the file it's editing, what it's searching for, its plan and the last thing it said, with a Refresh button. Commands go with passwords and tokens masked as best I can. The details are kept on this PC only while this is on, and go through Telegram only when you ask.")}</span>${sw("tgcs", t.status)}</div>
      </div>
      <h4 class="sub-h">Between my phone and this PC</h4>
      <div class="setting"><span class="grow">Send things to this PC from my phone${hint(`Send <b>@${esc(t.bot)}</b> a photo, file, link or text and it lands here.`, "Photos and files (up to 20 MB, Telegram's limit for bots) are saved to Downloads and put on his shelf; text and links show in his bubble with Copy and Open. A 👌 on your message means it arrived. The other way: the <b>Phone</b> tab, or drop a file, link or text on him and press <b>To phone</b> (files up to 50 MB). While this is on, Deskbud keeps one quiet connection to Telegram open.")}</span>${sw("tgho", t.handoff)}</div>
      <p class="muted warn">${esc(t.error)}</p>
      <p class="muted">The laptop has to be on and online to send; if it's offline, the alert goes out when it's back, unless that's over 15 minutes later or you've plugged in since. The token is kept encrypted on this PC only.</p>`;
    $$<HTMLAnchorElement>("[data-j2]").forEach((a) => (a.onclick = (e) => { e.preventDefault(); view.querySelector<HTMLButtonElement>(`.sj[data-j="${a.dataset.j2}"]`)?.click(); }));
    const on = (id: string) => $<HTMLInputElement>(id).checked;
    const opts = () => invoke("tg_set", { opts: { low: on("#tglow"), unplug: on("#tgunp"), full: on("#tgfull"), claude: on("#tgcl"), inbox: on("#tginb"), approvals: on("#tgap"), handoff: on("#tgho"), status: on("#tgcs") } }).catch((e) => toast(String(e)));
    ["#tglow", "#tgunp", "#tgfull", "#tgcl", "#tginb", "#tgap", "#tgho", "#tgcs"].forEach((id) => ($<HTMLInputElement>(id).onchange = () => void opts()));
    // replying changes Claude Code's settings too: if that can't be done, the switch goes back
    $<HTMLInputElement>("#tgrp").onchange = async () => {
      const el = $<HTMLInputElement>("#tgrp");
      try {
        await invoke("tg_set", { opts: { low: on("#tglow"), unplug: on("#tgunp"), full: on("#tgfull"), claude: on("#tgcl"), inbox: on("#tginb"), approvals: on("#tgap"), handoff: on("#tgho"), status: on("#tgcs"), reply: el.checked } });
        toast(el.checked ? "When Claude finishes while you're away, reply from your phone" : "Claude no longer waits for your phone");
      } catch (e) { el.checked = !el.checked; toast(String(e).slice(0, 140)); }
    };
    $("#tgtest").onclick = async () => {
      const b = $<HTMLButtonElement>("#tgtest");
      b.disabled = true;
      try { await invoke("tg_test"); toast("Sent. Check your phone"); } catch (e) { toast(String(e).slice(0, 120)); }
      void render();
    };
    $("#tgun").onclick = async () => { await invoke("tg_unlink").catch(() => {}); toast("Telegram unlinked"); void render(); };
  };
  const wait = (c: { bot: string; url: string }) => {
    box.innerHTML = `
      <div class="setting"><span class="grow">Now open <b>@${esc(c.bot)}</b> and press Start<small>Waiting for you… This link works once, for 10 minutes. Open it in Telegram on this PC, or scan the code below with your phone.</small></span></div>
      <div class="cmd"><code id="tglink">${esc(c.url)}</code><button class="mini" id="tgcopy" title="Copy">${copySwap()}</button></div>
      <div class="tgqr">${qrSvg(c.url)}<small>Point your phone's camera here, open the link, then press Start in Telegram.</small></div>
      <div class="row gap"><button class="btn primary" id="tgopen">Open in Telegram</button><button class="btn" id="tgcancel">Cancel</button></div>`;
    $("#tgopen").onclick = () => void invoke("shell_open", { target: c.url });
    $("#tgcopy").onclick = () => copyText(c.url, "Copied", $("#tgcopy"));
    $("#tgcancel").onclick = () => { void invoke("tg_cancel"); void render(); };
    invoke<string>("tg_link_wait")
      .then((bot) => { toast(`Linked to @${bot}`); void render(); })
      .catch((e) => { if (String(e) !== "cancelled") { toast(String(e).slice(0, 120)); void render(); } });
  };
  void render();
}

/** Settings → GitHub: on/off, and whether the GitHub CLI is installed and signed in. */
function bindGitHub() {
  const st = $("#ghst"), btns = $("#ghbtn");
  const button = (label: string, fn: () => void, primary = false) => {
    const b = document.createElement("button");
    b.className = primary ? "btn primary" : "btn";
    b.textContent = label;
    b.onclick = fn;
    btns.append(b);
  };
  const check = async () => {
    st.textContent = "Checking the GitHub CLI…";
    btns.innerHTML = "";
    const g = await invoke<{ installed: boolean; login: string; error: string }>("gh_status").catch((e) => ({ installed: false, login: "", error: String(e) }));
    btns.innerHTML = "";
    if (!g.installed) {
      st.innerHTML = `The GitHub CLI isn't installed<small>Free, from GitHub. I can install it for you with winget.</small>`;
      button("Install it", async () => {
        st.textContent = "Installing the GitHub CLI… (about a minute)";
        btns.innerHTML = "";
        try { await invoke("install_tool", { tool: "GitHub CLI" }); toast("GitHub CLI installed"); } catch (e) { toast(String(e)); }
        void check();
      }, true);
    } else if (!g.login) {
      st.innerHTML = `${esc(g.error || "Not signed in to GitHub yet")}<small>Sign in once with GitHub's own sign-in; it opens your browser.</small>`;
      button("Sign in", async () => {
        try { await invoke("gh_sign_in"); st.innerHTML = `Finish signing in in the window that opened<small>Then press Check again.</small>`; } catch (e) { toast(String(e)); }
      }, true);
      button("Check again", () => void check());
    } else {
      st.innerHTML = `Signed in as <b>${esc(g.login)}</b>`;
      button("Check again", () => void check());
    }
  };
  $<HTMLInputElement>("#ghon").onchange = (e) => {
    S.github.on = (e.target as HTMLInputElement).checked;
    reveal("ghsubs", S.github.on);
    save();
    toast(S.github.on ? "GitHub alerts on" : "GitHub alerts off");
  };
  void check();
}

// ------------------------------------------------------------------ Help

let helpQuery = "";
function help() {
  view.innerHTML = `
    <section class="card help-top">
      <div class="row gap"><input id="hq" class="grow" placeholder="Search help, e.g. mute, pdf" value="${esc(helpQuery)}" autocomplete="off"><button class="btn primary" id="htour">${icon("user")} Set me up again</button></div>
    </section>
    <div id="hlist"></div>`;
  const list = $("#hlist");
  const render = () => {
    const found = searchHelp(helpQuery);
    if (!found.length) { list.innerHTML = `<section class="card"><p class="muted">Nothing about "${esc(helpQuery)}" yet. Try another word, or right-click your buddy and look around.</p></section>`; return; }
    const groups = [...new Set(found.map((h) => h.group))];
    list.innerHTML = groups.map((g) => `
      <section class="card">
        <h3>${esc(g)}</h3>
        ${found.filter((h) => h.group === g).map((h) => {
          const nav = !!(h.try && "tab" in h.try);
          return `
          <div class="help-it${nav ? " help-go" : ""}"${nav ? ` role="button" tabindex="0" data-try="${h.id}"` : ""}>
            <span class="ico">${icon(h.icon)}</span>
            <span class="grow"><b>${esc(h.title)}</b><span class="help-tx">${esc(withKeys(h.text))}</span><small>${esc(withKeys(h.how))}</small></span>
            ${h.try ? (nav ? `<span class="help-chev" aria-hidden="true">${icon("chevR")}</span>` : `<button class="btn" data-try="${h.id}">${esc(h.try.label ?? "Open")}</button>`) : ""}
          </div>`;
        }).join("")}
      </section>`).join("");
    const runTry = (id: string) => {
      const t = HELP.find((h) => h.id === id)?.try;
      if (!t) return;
      if ("tab" in t) show(t.tab);
      else { void emit("help-try", t.act); if (t.act === "copytext" || t.act === "pinsnip" || t.act === "studio") void win.minimize(); }
    };
    $$("[data-try]").forEach((el) => {
      const go = () => runTry(el.dataset.try!);
      el.onclick = go;
      if (el.classList.contains("help-go")) el.onkeydown = (e) => {
        if (e.key === "Enter" || e.key === " ") { e.preventDefault(); go(); }
      };
    });
  };
  render();
  const q = $<HTMLInputElement>("#hq");
  q.oninput = () => { helpQuery = q.value; render(); };
  startIn(q);
  $("#htour").onclick = () => { void emit("help-try", "tour"); void win.close(); };
}

// ------------------------------------------------------------------ Animation lab

function labTab() {
  const groups: [string, [string, string, string, unknown?][]][] = [
    ["Moves", [["walk", "walk", "Walk"], ["__throw", "throw", "Throw"], ["__climb", "mountain", "Climb window"], ["__screen", "monitor", "Other screen"], ["peek", "eye", "Peek"], ["turn", "turn", "Turn"], ["lookAround", "search", "Look around"], ["dizzy", "star", "Dizzy"]]],
    ["Play", [["boing", "faceHappy", "Hair boing"], ["fixGlasses", "glasses", "Glasses"], ["boop", "heart", "Boop"], ["tickle", "faceHappy", "Tickle"], ["hop", "arrowUp", "Hop"], ["grumpy", "faceMeh", "Grumpy", { text: "Hey! Enough poking" }], ["pounce", "pointer", "Pounce", { x: 0 }], ["pant", "faceSmile", "Pant"], ["eager", "hand", "Eager"], ["typeAlong", "laptop", "Type along"]]],
    ["Feelings", [["wave", "hand", "Wave", { text: "Hello!" }], ["celebrate", "party", "Celebrate", { text: "Woohoo!", hat: true }], ["pet", "heart", "Pet"], ["poke", "pointer", "Poke"], ["yawn", "moon", "Yawn"], ["stretch", "stretch", "Stretch"], ["sleep", "zzz", "Sleep", { sitting: true }], ["wakeUp", "clock", "Wake"], ["shh", "mute", "Shh"], ["think", "bulb", "Think"]]],
    ["Hobbies", [["read", "book", "Read"], ["juggle", "juggle", "Juggle"], ["music", "headphones", "Music"], ["doodle", "pencil", "Doodle"], ["yoyo", "yoyo", "Yo-yo"], ["coffee", "coffee", "Coffee"], ["magic", "wand", "Magic"], ["news", "news", "Newspaper"], ["__news", "news", "HN headlines"], ["holdPhone", "phone", "Phone", { text: "Scrolling…" }]]],
    ["Work", [["__nudge", "dot", "Keep-alive nudge"], ["focus", "laptop", "Focus"], ["breakTime", "leaf", "Break"], ["drink", "droplet", "Water"], ["eyeBreak", "glasses", "Eye break", { secs: 6 }], ["posture", "chair", "Posture"], ["holdSign", "sign", "Sign", { text: "Standup!" }], ["holdNote", "note", "Note", { text: "Buy milk" }]]],
    ["Crazy", [["rocket", "rocket", "Jetpack", { text: "Nailed it." }], ["headspin", "music", "Headspin", { text: "🕺" }], ["dvd", "monitor", "DVD bounce"], ["zoomies", "walk", "Zoomies"], ["ninja", "eyeOff", "Ninja"], ["fireworks", "party", "Fireworks"], ["onFire", "zap", "On fire", { text: "You're on fire 🔥" }], ["yeet", "trash", "Yeet"]]],
    ["Your place", [["yourPlace", "bookmark", "Your place"], ["holdPlace", "bookmark", "Hold it"]]],
    ["Desk", [["grab", "folder", "Grab a copy", { prop: "folder" }], ["catchDrop", "download", "Catch a download", { prop: "box" }], ["driveIn", "plug", "USB in"], ["driveOut", "plug", "USB out"], ["sweep", "trash", "Sweep the bin"], ["netDown", "plug", "Internet down"]]],
    ["System", [["sweaty", "thermo", "High CPU", { cpu: 93 }], ["heavyBox", "box", "High RAM", { mem: 94 }], ["lowBattery", "batteryLow", "Low battery", { pct: 12 }], ["charging", "charging", "Charging"], ["camera", "camera", "Camera"], ["catchPaper", "paper", "Clipboard", { text: "copied text" }], ["__weather", "cloud", "Weather"], ["weather", "rain", "Rain", { kind: "rain", text: "Rainy!" }], ["weather", "snow", "Snow", { kind: "snow", text: "Snow!" }], ["weather", "sun", "Sunny", { kind: "sun", text: "Sunny!" }]]],
  ];
  view.innerHTML = workCard() + `<p class="muted">Tap any animation to see your buddy perform it.</p>` + groups.map(([g, list]) => `
    <section class="card"><h3>${g}</h3><div class="labgrid">
      ${list.map(([a, ic, l, args], i) => `<button class="chip" data-a="${a}" data-args='${args ? esc(JSON.stringify(args)) : ""}' data-i="${i}">${icon(ic)}${l}</button>`).join("")}
    </div></section>`).join("");
  $$(".labgrid .chip").forEach((b) => (b.onclick = async () => {
    const a = b.dataset.a!;
    let args = b.dataset.args ? JSON.parse(b.dataset.args) : undefined;
    if (a === "walk") {
      const [x] = await invoke<[number, number]>("get_cursor").catch(() => [500, 500]);
      args = { x };
    }
    lab(a, args);
    b.classList.add("pop"); setTimeout(() => b.classList.remove("pop"), 250);
  }));
  watchWork();
}

// ------------------------------------------------------------------ work state (live, for tuning)

const WS_LABEL: Record<string, string> = {
  deep: "Deep focus", working: "Working", reading: "Reading", stuck: "Stuck", between: "Between tasks",
  windingDown: "Winding down", idle: "Paused", away: "Away", call: "In a call",
};

function workCard() {
  return `<section class="card" id="ws"><h3><span class="live"></span>What I think you're doing</h3>
    <div class="ws-now"><b id="ws-state">…</b><span id="ws-for" class="muted"></span></div>
    <div class="ws-meter" title="How OK it is to interrupt you"><i id="ws-score"></i></div>
    <p class="muted" id="ws-why">Waiting for the buddy…</p>
    <div class="stats" id="ws-f"></div>
    <div class="row gap"><b class="grow" style="font-size:12px">Recent changes</b><button class="mini" id="ws-copy" title="Copy log">${copySwap()} Copy log</button></div>
    <ol class="ws-log" id="ws-log"></ol>
  </section>`;
}

function watchWork() {
  const ping = () => emit("workstate-watch").catch(() => {});
  ping();
  const hb = window.setInterval(ping, 2000);
  const ago = (t: number) => { const s = Math.max(0, Math.round((Date.now() - t) / 1000)); return s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${s % 60}s`; };
  const hhmm = (t: number) => new Date(t).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  let lastLog: { t: number; from: string; to: string; why: string }[] = [];
  const un = listen<any>("workstate", (e) => {
    const w = e.payload, f = w.f;
    if (!$("#ws")) return;
    $("#ws-state").textContent = WS_LABEL[w.state] ?? w.state;
    $("#ws-for").textContent = ` for ${ago(w.since)}`;
    const sc = $("#ws-score"); sc.style.transform = `scaleX(${Math.max(0, Math.min(1, w.score))})`; sc.dataset.lvl = w.score >= 0.6 ? "hi" : w.score >= 0.3 ? "mid" : "lo";
    $("#ws-why").textContent = `${w.why}${w.anchor ? ` · on ${w.anchor.replace(/^[a-z]+:/, "")}` : ""}`;
    $("#ws-f").innerHTML = [
      [f.kpm5.toFixed(0), "keys/min"], [`${Math.round(f.corr5 * 100)}%`, "corrections"], [`${f.active10}/10`, "typing min"],
      [f.switches10, "switches"], [f.pingPong10, "help hops"], [`${Math.round(f.dwellMin)}m`, "on this"],
    ].map(([v, l]) => `<div><b>${v}</b><small>${l}</small></div>`).join("");
    lastLog = w.log;
    $("#ws-log").innerHTML = w.log.slice().reverse().slice(0, 8)
      .map((l: any) => `<li><span>${hhmm(l.t)}</span> ${esc(WS_LABEL[l.to] ?? l.to)} <small>${esc(l.why)}</small></li>`).join("");
  });
  $("#ws-copy").onclick = () => {
    const txt = lastLog.map((l) => `${new Date(l.t).toISOString()}\t${l.from} -> ${l.to}\t${l.why}`).join("\n");
    navigator.clipboard.writeText(txt).then(() => { flashCopied($("#ws-copy")); toast("Log copied"); }, () => { shake($("#ws-copy")); toast("Couldn't copy"); });
  };
  cleanup.push(() => { clearInterval(hb); un.then((f) => f()); });
}

// ------------------------------------------------------------------ boot

(async () => {
  S = await loadSettings();
  // update in place: open tabs hold references like `const K = S.keep` (see assignDeep)
  onSettings((s) => { assignDeep(S, s); });
  show(location.hash.slice(1) || "focus");
  listen<string>("tab", (e) => show(e.payload));
  // files dropped on the panel: to the Phone tab's list while it's open (Tauri's drop gives real paths)
  void getCurrentWebview().onDragDropEvent((e) => {
    const p = e.payload;
    if (p.type === "enter" || p.type === "over") { phoneDragging?.(true); packDragging?.(true); }
    else if (p.type === "leave") { phoneDragging?.(false); packDragging?.(false); }
    else {
      phoneDragging?.(false); packDragging?.(false);
      if (p.paths.length) {
        if (packTake && document.getElementById("ch-drop")) packTake(p.paths);
        else phoneTake?.(p.paths);
      }
    }
  }).catch(() => {});
  await win.show();
  // in front without tao's stray Alt into the app you were in (win.rs bring_to_front)
  await invoke("focus_me").catch(() => win.setFocus());
})();
