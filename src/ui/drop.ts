// Drop things on the buddy: files, folders, images, links or a bit of text.
// He catches it, shows what it is, and offers something useful to do with it:
//   folder / file → pin to the launcher, open · image → holds it up · text file → reads it (word count)
//   link → save to the launcher, open · text snippet → save as a sticky note
//   image → "Copy text" (OCR) · video link → download MP4 / MP3 (yt-dlp)
//   any file or folder → "Hold it" on the shelf (Shift-drop shelves straight away), see ./shelf.ts
//   files, links, text → "To phone" when Telegram is linked with the handoff on (src/services/phone.ts)
//   PDFs, pictures, documents, video, sound → a box to say how they should end up ("merge, under 2 MB"),
//     with the common ones as buttons (src-tauri/src/filedo.rs understands and does it)
//   a spreadsheet → ask it something ("total amount by month"): exact, worked out in code (src-tauri/src/sheet.rs)
//   any convertible file → "Convert" to another format (jpg→png, mov→mp4, wav→mp3, docx→pdf…), see src-tauri/src/convert.rs
// File paths come from WebView2 via postMessageWithAdditionalObjects (see src-tauri/src/input.rs).
import { fileActs } from "./deskwatch";
import { keysOf } from "../shared/hotkeys";
import { PRIO } from "./prio.ts";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "./overlay";
import { dropKind, fmtBytes, niceName, wordStats, type DropKind } from "../buddy/play";
import { isVideoLink } from "../shared/links";
import { loadNotes, patchSettings, saveNotes, uid } from "../shared/settings";
import { icon } from "../shared/icons";
import { ocrFile } from "./ocr";
import type { Shelf } from "./shelf";
import { phoneReady, sendFilesToPhone, sendNoteToPhone } from "../services/phone";
import { playDropFx } from "./dropfx";
import { dropLabels } from "../shared/motion";

const ic = (n: string) => icon(n, `i ie ie-${n}`);

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const short = (s: string, n: number) => (s.length > n ? s.slice(0, n - 1) + "…" : s);

interface Dropped { kind: DropKind; name: string; path?: string; paths: string[]; size?: number; file?: File; url?: string; text?: string; more: number }

/** Ask the host for the dropped files' real paths (WebView2 only knows them on its side). */
let pathWaiter: ((p: string[]) => void) | null = null;
function askPaths(files: FileList): Promise<string[]> {
  const wv = (window as any).chrome?.webview;
  if (!wv?.postMessageWithAdditionalObjects) return Promise.resolve([]);
  return new Promise((res) => {
    const timer = setTimeout(() => { pathWaiter = null; res([]); }, 900);
    pathWaiter = (p) => { clearTimeout(timer); pathWaiter = null; res(p); };
    try { wv.postMessageWithAdditionalObjects("deskbud-drop", files); } catch { clearTimeout(timer); pathWaiter = null; res([]); }
  });
}

let shelf: Shelf | null = null;

/** "Change it…" on files he just caught (copied, or downloaded a moment ago): the same box as for dropped ones. */
const CHANGES = /\.(pdf|png|jpe?g|webp|heic|bmp|tiff?|mp4|mkv|mov|avi|webm|mp3|wav|m4a|docx?|pptx?|xlsx?)$/i;
async function changeThese(b: Buddy, ui: Overlay, paths: string[]) {
  const [ideas, targets] = await Promise.all([invoke<Ideas | null>("file_ideas", { paths }).catch(() => null), paths.length === 1 ? convertTargets(paths[0]) : NO_TARGETS]);
  if (!ideas) { ui.say("I can't find that file anymore", { ms: 3000 }); return; }
  void b.play("holdUp", { prop: "paper", dur: 3 }, { force: true });
  const name = baseName(paths[0]);
  const d: Dropped = { kind: "file", name, path: paths[0], paths, more: paths.length - 1 };
  const box = jobBox(b, ui, paths, ideas, "", targets.formats.length ? () => offerConvert(b, ui, d, targets.formats) : undefined);
  ui.say(`<b>${paths.length > 1 ? `${paths.length} files` : esc(short(name, 32))}</b>${box.html}`, { html: true, ms: 0, prio: PRIO.you, once: true, onShow: box.onShow, onHide: box.onHide, onClose: () => { void invoke("file_let_go").catch(() => {}); }, buttons: [{ label: "Never mind" }] });
}

export async function setupDrop(b: Buddy, ui: Overlay, onTouch: () => void, s?: Shelf) {
  shelf = s ?? null;
  fileActs.unshift((paths) => (paths.every((p) => CHANGES.test(p)) ? { label: "Change it…", fn: () => void changeThese(b, ui, paths) } : null));
  await listen<string[]>("drop-paths", (e) => pathWaiter?.(e.payload));
  // "hey buddy, merge these", said right after dropping them
  await listen<{ paths: string[]; want: unknown }>("file-said", (e) => void runJob(b, ui, e.payload.paths, e.payload.want));

  let hovering = false;
  const isExternal = (e: DragEvent) => !!e.dataTransfer && [...e.dataTransfer.types].some((t) => t === "Files" || t === "text/uri-list" || t === "text/plain");

  document.addEventListener("dragenter", (e) => {
    if (!isExternal(e)) return;
    e.preventDefault();
    if (!hovering) {
      hovering = true;
      if (b.priority < 3 && !b.dragging) b.play("eager", undefined, { force: true });
    }
  });
  document.addEventListener("dragover", (e) => {
    if (!isExternal(e)) return;
    e.preventDefault();
    e.dataTransfer!.dropEffect = "copy";
  });
  document.addEventListener("dragleave", (e) => {
    if (e.relatedTarget) return; // still inside the page
    hovering = false;
    if (b.actionName === "eager") b.stop();
  });
  document.addEventListener("drop", async (e) => {
    e.preventDefault();
    hovering = false;
    const dt = e.dataTransfer;
    if (!dt) return;
    onTouch();
    const d = await read(dt);
    if (!d) { if (b.actionName === "eager") b.stop(); return; }
    const stage = document.getElementById("stage") ?? document.body;
    playDropFx(stage, dropLabels(d.kind, d.paths.length ? d.paths : [d.name]), stage);
    // Shift-drop: straight onto the shelf, no questions
    if (e.shiftKey && shelf && d.paths.length) { void shelf.add(holdable(d)); return; }
    const isFile = !!d.path && d.kind !== "folder";
    const [targets, lockers, phone, ideas, asks] = await Promise.all([
      isFile ? convertTargets(d.path!) : NO_TARGETS,
      isFile ? invoke<Locker[]>("file_lockers", { paths: d.paths.slice(0, 50) }).catch(() => [] as Locker[]) : [] as Locker[],
      phoneReady(),
      isFile ? invoke<Ideas | null>("file_ideas", { paths: d.paths }).catch(() => null) : null,
      isFile && d.paths.length === 1 ? invoke<[string, string][] | null>("table_ideas", { path: d.path }).catch(() => null) : null,
    ]);
    // a spreadsheet: questions about it come first
    react(b, ui, d, targets, lockers, phone, asks ? { hint: asks[1]?.[1] ?? asks[0]?.[1] ?? "how many rows", chips: asks, table: true } : ideas);
  });
}

async function read(dt: DataTransfer): Promise<Dropped | null> {
  const files = dt.files;
  if (files && files.length) {
    const f = files[0];
    const entry = dt.items?.[0]?.webkitGetAsEntry?.();
    const paths = await askPaths(files);
    const isDir = !!entry?.isDirectory;
    const kind = dropKind({ name: f.name, type: f.type, isDir });
    return { kind, name: f.name, path: paths[0], paths, size: f.size, file: f, more: files.length - 1 };
  }
  const uri = (dt.getData("text/uri-list") || "").split(/\r?\n/).find((l) => l && !l.startsWith("#"));
  const text = dt.getData("text/plain") || "";
  if (uri && /^https?:\/\//i.test(uri)) return { kind: "link", name: niceName(uri), url: uri, paths: [], more: 0 };
  if (/^https?:\/\/\S+$/i.test(text.trim())) return { kind: "link", name: niceName(text.trim()), url: text.trim(), paths: [], more: 0 };
  if (text.trim()) return { kind: "snippet", name: "", text, paths: [], more: 0 };
  return null;
}

async function pin(ui: Overlay, name: string, target: string) {
  let dup = false;
  await patchSettings((s) => {
    dup = s.launcher.some((i) => i.target.toLowerCase() === target.toLowerCase());
    if (!dup) s.launcher.push({ name: short(name, 40), target });
  });
  ui.say(dup ? "Already in your launcher 👍" : `Pinned! Press ${keysOf("launcher")} to launch it 🚀`, { ms: 3000 });
}

const open = (ui: Overlay, target: string) =>
  invoke<boolean>("shell_open", { target }).then((ok) => { if (!ok) ui.say("Couldn't open that 😕", { ms: 2500 }); }).catch(() => ui.say("Couldn't open that 😕", { ms: 2500 }));

function react(b: Buddy, ui: Overlay, d: Dropped, targets: Targets, lockers: Locker[] = [], phone = false, ideas: Ideas | null = null) {
  // a file some program has open: say who, and offer to sort it out
  const inUse = lockers.length ? `<br><small>${ic("eye")} Open in <b>${esc(short(lockers.map((l) => l.name).join(", "), 40))}</b></small>` : "";
  const more = (d.more > 0 ? `<br><small>+ ${d.more} more</small>` : "") + inUse;
  const btn = (label: string, fn: () => void, primary = false) => ({ label, fn, primary });
  const lockBtn = lockers.length ? [btn("Who's using it?", () => showLockers(ui, d, lockers))] : [];
  const convertBtn = targets.formats.length
    ? [btn("Convert…", () => offerConvert(b, ui, d, targets.formats))]
    : targets.missing ? [btn("Convert…", () => explainMissing(ui, d.name, targets.missing!))] : [];
  const holdBtn = d.paths.length && shelf ? [btn("Hold it", () => void shelf!.add(holdable(d)))] : [];
  // folders can't go (Telegram takes files); the host says so if one is among several
  const phoneBtn = phone && d.paths.length && d.kind !== "folder" ? [btn("To phone", () => void sendFilesToPhone(b, ui, d.paths))] : [];
  // a file someone has open can't be recycled anyway, so no Yeet while it's in use
  const yeetBtn = d.paths.length && !lockers.length ? [btn("Yeet 🗑️", () => yeet(b, ui, d))] : [];
  const fileBtns = (name: string) => d.path ? [...lockBtn, btn("Pin to launcher", () => pin(ui, name, d.path!), !lockBtn.length && !ideas), btn("Open", () => open(ui, d.path!)), ...holdBtn, ...phoneBtn, ...(ideas ? [] : convertBtn), ...yeetBtn] : [];
  const box = ideas ? jobBox(b, ui, d.paths, ideas, "", convertBtn[0]?.fn) : null;
  const say = (html: string, buttons: ReturnType<typeof btn>[], ms = 9000) => ui.say(html + (box?.html ?? ""), { html: true, prio: PRIO.you, once: true, buttons: buttons.length ? buttons : undefined, ms: buttons.length ? 0 : ms, onShow: box?.onShow, onHide: box?.onHide });

  switch (d.kind) {
    case "folder": {
      const name = niceName(d.path ?? d.name);
      b.play("holdUp", { prop: "folder", dur: 3 }, { force: true });
      say(`${ic("folder")} <b>${esc(short(name, 32))}</b>${more}<br>Want it one keypress away?`, fileBtns(name));
      break;
    }
    case "image": {
      const src = d.file ? URL.createObjectURL(d.file) : "";
      if (src) b.play("showPhoto", { src, dur: 5 }, { force: true }).then(() => setTimeout(() => URL.revokeObjectURL(src), 500));
      // pictures: pin it on screen instead of to the launcher
      const imgBtns = d.path ? [
        ...lockBtn,
        btn("Pin to screen", () => { invoke("pin_image", { path: d.path }).catch((e) => ui.say(`${esc(String(e))} 😕`, { html: true, ms: 3500 })); }, !lockBtn.length),
        btn("Open in Studio", () => { invoke<{ id: string }>("capture_add_path", { path: d.path }).then((c) => invoke("open_studio", { id: c.id })).catch((e) => ui.say(`${esc(String(e))} 😕`, { html: true, ms: 3500 })); }),
        btn("Open", () => open(ui, d.path!)), ...holdBtn, ...phoneBtn, ...convertBtn, btn("Copy text", () => void ocrFile(b, ui, d.path!)), ...yeetBtn,
      ] : [];
      say(`${pick(["Ooh, nice picture!", "Look what you gave me!", "Framing this one!"])} ${ic("camera")}<br><small>${esc(short(d.name, 34))} · ${fmtBytes(d.size ?? 0)}</small>${more}`, imgBtns);
      break;
    }
    case "text": {
      b.play("holdUp", { prop: "paper", dur: 3.2, read: true }, { force: true });
      if (ideas?.table) say(`${ic("paper")} <b>${esc(short(d.name, 30))}</b> · ${fmtBytes(d.size ?? 0)}${more}`, fileBtns(d.name));
      else if (d.file && (d.size ?? 0) <= 2 * 1024 * 1024) {
        d.file.text().then((t) => {
          const w = wordStats(t);
          say(`${ic("paper")} <b>${esc(short(d.name, 30))}</b>${more}<br>${w.words.toLocaleString()} words · ${w.lines.toLocaleString()} lines · ~${w.mins} min read`, fileBtns(d.name));
        }).catch(() => say(`${ic("paper")} <b>${esc(short(d.name, 30))}</b>`, fileBtns(d.name)));
      } else say(`${ic("paper")} <b>${esc(short(d.name, 30))}</b> · ${fmtBytes(d.size ?? 0)}${more}<br>Too long for me to read ${ic("faceSmile")}`, fileBtns(d.name));
      break;
    }
    case "file": {
      b.play("holdUp", { prop: "box", dur: 3 }, { force: true });
      say(`${ic("box")} <b>${esc(short(d.name, 30))}</b> · ${fmtBytes(d.size ?? 0)}${more}`, fileBtns(d.name));
      break;
    }
    case "link": {
      b.play("holdUp", { prop: "link", dur: 3 }, { force: true });
      const linkBtns = [btn("Save to launcher", () => pin(ui, d.name, d.url!), true), btn("Open", () => open(ui, d.url!)),
        ...(phone ? [btn("To phone", () => void sendNoteToPhone(b, ui, d.url!))] : [])];
      if (isVideoLink(d.url!)) {
        invoke<boolean>("ytdlp_available").catch(() => false).then((ok) => say(
          `${ic("film")} <b>${esc(short(d.name, 34))}</b><br>Download it, or save it for later?`,
          ok ? [btn("Video", () => void download(b, ui, d.url!, false), true), btn("MP3", () => void download(b, ui, d.url!, true)), ...linkBtns]
             : [btn("Download…", () => explainMissing(ui, d.name, "yt-dlp")), ...linkBtns],
        ));
      } else say(`${ic("link")} <b>${esc(short(d.name, 34))}</b><br>Save it for later?`, linkBtns);
      break;
    }
    case "snippet": {
      const t = d.text!.trim();
      const w = wordStats(t);
      b.play("holdUp", { prop: "paper", dur: 3, read: true }, { force: true });
      say(`“${esc(short(t.replace(/\s+/g, " "), 70))}”<br><small>${w.words.toLocaleString()} word${w.words === 1 ? "" : "s"}</small>`, [
        btn("Save as note", async () => {
          const list = await loadNotes();
          await saveNotes([{ id: uid(), text: short(t, 2000), color: "#fff4a8", ts: Date.now() }, ...list]);
          b.play("holdNote", { text: short(t.replace(/\s+/g, " "), 40) }, { force: true });
        }, true),
        ...(phone ? [btn("To phone", () => void sendNoteToPhone(b, ui, t))] : []),
      ]);
      break;
    }
  }
}

/** Yeet: a big wind-up throw, and the dropped files go to the Recycle Bin (never deleted for good:
 *  Windows asks first if something can't go to the bin). */
function yeet(b: Buddy, ui: Overlay, d: Dropped) {
  const prop = d.kind === "folder" ? "folder" : d.kind === "file" ? "box" : "paper";
  void b.play("yeet", {
    prop, text: "",
    onRelease: () => {
      invoke<number>("recycle_files", { paths: d.paths })
        .then((k) => ui.say(`YEET! 🗑️<br><small>${k === 1 ? esc(short(d.name, 30)) + " is" : `${k} items are`} in the Recycle Bin if you miss ${k === 1 ? "it" : "them"}</small>`, { html: true, ms: 4000 }))
        .catch((e) => ui.say(`${esc(String(e))} 😕`, { html: true, ms: 3500 }));
    },
  }, { force: true });
}

/** What goes on the shelf from a drop: every dropped path (only the first one's folder-ness is known). */
const holdable = (d: Dropped) => d.paths.map((path, i) => ({ path, dir: i === 0 && d.kind === "folder" }));

// ------------------------------------------------------------------ "who's using this file?"

interface Locker { pid: number; name: string; exe: string }

function showLockers(ui: Overlay, d: Dropped, lockers: Locker[]) {
  const file = `<b>${esc(short(d.name, 30))}</b>`;
  const l = lockers[0];
  const who = lockers.length === 1 ? `<b>${esc(l.name)}</b> has ${file} open.` : `${lockers.map((x) => `<b>${esc(x.name)}</b>`).join(", ")} have ${file} open.`;
  // File Explorer also runs the desktop and taskbar, so it's never asked to close
  if (lockers.every((x) => x.exe === "explorer.exe")) {
    ui.say(`File Explorer has ${file} open.<br><small>Close its preview pane, or the folder window showing it.</small>`, { html: true, ms: 7000 });
    return;
  }
  const closable = lockers.filter((x) => x.exe !== "explorer.exe");
  ui.say(`${who}<br><small>Closing asks nicely, so it can still offer to save your work.</small>`, {
    html: true, ms: 0,
    prio: PRIO.you, once: true,
    buttons: [
      { label: `Switch to ${short(l.name, 18)}`, primary: true, fn: () => { invoke<boolean>("app_focus", { pid: l.pid }).then((ok) => { if (!ok) ui.say("It has no window I can show 😕", { ms: 3000 }); }); } },
      { label: closable.length > 1 ? "Ask them to close" : `Ask ${short(closable[0].name, 16)} to close`, fn: () => void askClose(ui, d, closable) },
    ],
  });
}

async function askClose(ui: Overlay, d: Dropped, lockers: Locker[]) {
  const asked = (await Promise.all(lockers.map((l) => invoke<number>("app_close", { pid: l.pid }).catch(() => 0)))).reduce((a, b) => a + b, 0);
  if (!asked) { ui.say("It has no window to close. It may be a background app 😕", { ms: 4000 }); return; }
  ui.say("Asked it to close… ⏳", { ms: 3000 });
  await new Promise((r) => setTimeout(r, 2500));
  const still = await invoke<Locker[]>("file_lockers", { paths: d.paths.slice(0, 50) }).catch(() => [] as Locker[]);
  ui.say(still.length ? `Still open. ${esc(still[0].name)} may be asking you to save ✋` : `${ic("check")} <b>${esc(short(d.name, 30))}</b> is free now`, { html: true, ms: 4500 });
}

// ------------------------------------------------------------------ "drop it, say it"

interface Ideas { hint: string; chips: [string, string][]; /** a spreadsheet he can answer questions about */ table?: boolean }
interface TableAnswer { text: string; how: string; heads: string[]; rows: string[][] }
interface JobOut { files: string[]; folder: string | null; bytes: number; was: number; notes: string[]; met: boolean; failed: string[] }

/** A line for the result you want, and the usual ones as buttons. He takes the keyboard only once you click into it. */
function jobBox(b: Buddy, ui: Overlay, paths: string[], ideas: Ideas, text = "", convert?: () => void) {
  let keys = false;
  const go = (t: string) => { ui.hideBubble(); void sayJob(b, ui, paths, t, ideas); };
  return {
    html: `<form class="job"><label for="job-in">${ideas.table ? "What do you want to know?" : `How do you want ${paths.length > 1 ? "them" : "it"}?`}</label>`
      + `<span class="job-line"><input id="job-in" maxlength="200" autocomplete="off" spellcheck="false" placeholder="${esc(ideas.hint)}"><button type="submit" aria-label="Do it">${icon("check")}</button></span>`
      + `<span class="job-chips">${ideas.chips.map(([l], i) => `<button type="button" data-i="${i}">${esc(l)}</button>`).join("")}${convert ? `<button type="button" data-all>Format…</button>` : ""}</span></form>`,
    onShow: (el: HTMLElement) => {
      const f = el.querySelector<HTMLFormElement>("form.job")!, inp = f.querySelector("input")!;
      inp.value = text;
      inp.oninput = () => { text = inp.value; };
      f.onclick = (e) => e.stopPropagation();
      inp.onpointerdown = () => {
        if (keys) return;
        keys = true;
        void invoke("menu_focus", { take: true }).then(() => inp.focus()).catch(() => {});
      };
      inp.onkeydown = (e) => { if (e.key === "Escape") ui.hideBubble(); };
      f.onsubmit = (e) => { e.preventDefault(); if (inp.value.trim()) go(inp.value.trim()); else inp.focus(); };
      f.querySelectorAll<HTMLButtonElement>("[data-i]").forEach((x) => { x.onclick = (e) => { e.stopPropagation(); go(ideas.chips[Number(x.dataset.i)][1]); }; });
      const all = f.querySelector<HTMLButtonElement>("[data-all]");
      if (all) all.onclick = (e) => { e.stopPropagation(); ui.hideBubble(); convert!(); };
    },
    onHide: () => { if (keys) { keys = false; void invoke("menu_focus", { take: false }).catch(() => {}); } },
  };
}

/** Work out what the line asks for. Known wordings are done at once; what the model made of it, he asks about first. */
async function sayJob(b: Buddy, ui: Overlay, paths: string[], text: string, ideas: Ideas) {
  const wait = setTimeout(() => ui.say("Let me think about that… 🤔", { ms: 0, prio: PRIO.you, once: true }), 400);
  if (ideas.table) {
    // a question first; "to PDF, under 2 MB" works on a spreadsheet, too
    const ask = (model: boolean) => invoke<TableAnswer>("table_ask", { path: paths[0], question: text, model }).catch((e) => String(e));
    let a = await ask(false);
    const job = a === "" ? await invoke<[unknown, boolean, string] | null>("file_say", { paths, text, exact: true }).catch(() => null) : null;
    if (a === "" && !job) a = await ask(true);
    clearTimeout(wait);
    if (job) void runJob(b, ui, paths, job[0]);
    else if (typeof a === "string") again(b, ui, paths, ideas, text, a ? `${a}${/[.?!]$/.test(a) ? "" : "."}` : "I didn't get that one.");
    else showTable(b, ui, paths, ideas, a);
    return;
  }
  // a form: he asks before he fills it in (ai/forms.rs). "When is this due?" (ai/due.rs)
  if (paths.some((p) => /\.(pdf|docx|png|jpe?g|webp|bmp)$/i.test(p)) && await invoke<boolean>("form_say", { paths, text }).catch(() => false)) { clearTimeout(wait); ui.hideBubble(); return; }
  const got = await invoke<[unknown, boolean, string] | null>("file_say", { paths, text }).catch(() => null);
  clearTimeout(wait);
  if (got?.[1]) { void runJob(b, ui, paths, got[0]); return; }
  if (got) {
    ui.say(`${esc(got[2])}?`, {
      html: true, ms: 0, prio: PRIO.you, once: true,
      buttons: [{ label: "Yes, do it", primary: true, fn: () => void runJob(b, ui, paths, got[0]) }, { label: "Not that", fn: () => again(b, ui, paths, ideas, text) }],
    });
    return;
  }
  again(b, ui, paths, ideas, text, "I can't do that one, or I didn't get it.");
}
function again(b: Buddy, ui: Overlay, paths: string[], ideas: Ideas, text: string, why = "OK, say it another way.") {
  const box = jobBox(b, ui, paths, ideas, text);
  ui.say(`${esc(why)}<br><small>${ideas.table ? "Try its column names: totals, averages, the most, the least, how many, by month." : "I can join, split, pick pages, turn, cut, resize, convert, and get under a size."}</small>${box.html}`, {
    html: true, ms: 0, prio: PRIO.you, once: true, onShow: box.onShow, onHide: box.onHide,
    onClose: () => { void invoke("file_let_go").catch(() => {}); }, buttons: [{ label: "Never mind" }],
  });
}

/** The answer, how it was worked out, its rows, and the box for the next question. */
function showTable(b: Buddy, ui: Overlay, paths: string[], ideas: Ideas, a: TableAnswer) {
  const MAX = 8;
  const many = a.rows.length > 1 || a.heads.length > 2;
  // two columns with numbers in the second: bars, so the big ones stand out
  const n = a.rows.map((r) => Number((r[1] ?? "").replace(/[^\d.-]/g, "")));
  const top = a.heads.length === 2 && n.every((x) => Number.isFinite(x) && x >= 0) ? Math.max(...n) : 0;
  const cols = a.heads.slice(0, 4);
  const rows = a.rows.slice(0, MAX).map((r, i) => `<tr${top ? ` style="--w:${((n[i] / top) * 100).toFixed(1)}%"` : ""}>${cols.map((_, c) => `<td>${esc(short(r[c] ?? "", 26))}</td>`).join("")}</tr>`).join("");
  const table = many ? `<table class="ans${top ? " bars" : ""}"><thead><tr>${cols.map((h) => `<th>${esc(short(h, 18))}</th>`).join("")}</tr></thead><tbody>${rows}</tbody></table>`
    + (a.rows.length > MAX ? `<small>+ ${a.rows.length - MAX} more</small>` : "") : "";
  const box = jobBox(b, ui, paths, { ...ideas, hint: ideas.chips.at(-1)?.[1] ?? ideas.hint, chips: [] });
  b.play("holdUp", { prop: "paper", dur: 3, read: true }, { force: true });
  const text = many ? [a.heads, ...a.rows].map((r) => r.join("\t")).join("\n") : a.text;
  ui.say(`<b class="ans-top">${esc(a.text)}</b><br><small>${esc(a.how)}</small>${table}${box.html.replace("What do you want to know?", "Anything else?")}`, {
    html: true, ms: 0, prio: PRIO.you, once: true, onShow: box.onShow, onHide: box.onHide,
    buttons: [
      { label: "Copy", fn: () => { invoke("clip_set", { text }).then(() => ui.done("Copied"), () => ui.say("Couldn't copy it: another app is using the clipboard", { ms: 3500 })); } },
      ...(many ? [{ label: "Save as CSV", fn: () => { invoke<string>("table_save", { path: paths[0], answer: a }).then((p) => ui.say(`${ic("check")} <b>${esc(short(baseName(p), 40))}</b>`, { html: true, ms: 8000, prio: PRIO.you, buttons: [{ label: "Open", primary: true, fn: () => open(ui, p) }, { label: "Folder", fn: () => { invoke("reveal_file", { path: p }).catch(() => {}); } }] }), (e) => ui.say(`${esc(String(e))}.`, { html: true, ms: 5000 })); } }] : []),
      { label: "OK" },
    ],
  });
}

/** 1 MB = 1,000,000 here, like the sites that set the limits. */
const mb = (n: number) => (n < 1e6 ? `${Math.ceil(n / 1000)} KB` : `${(Math.ceil(n / 1e5) / 10).toFixed(1)} MB`);

async function runJob(b: Buddy, ui: Overlay, paths: string[], want: unknown) {
  if (converting) { ui.say("Hang on, I'm still on the last one ⏳", { ms: 2500 }); return; }
  converting = true;
  b.play("magic", undefined, { force: true });
  // (most are done before you could read it)
  const wait = setTimeout(() => ui.say("Working on it… ✨", { ms: 0, prio: PRIO.you, once: true, buttons: [{ label: "Stop", fn: () => void invoke("file_stop").catch(() => {}) }] }), 500);
  let o: JobOut;
  try { o = await invoke<JobOut>("file_do", { paths, want }); }
  catch (e) {
    const why = String(e);
    if (why === "stopped") { ui.say("Stopped. Nothing was changed 👍", { ms: 3000 }); return; }
    if (why.startsWith("need:")) { explainMissing(ui, baseName(paths[0]), why.slice(5)); return; }
    b.play("poke", { kind: "startle" }, { force: true });
    ui.say(`${esc(why)}.`, { html: true, ms: 9000, prio: PRIO.you });
    return;
  } finally { clearTimeout(wait); converting = false; }

  const notes = [...o.notes, ...o.failed.slice(0, 3)].map((n) => `<br><small>${esc(n)}</small>`).join("");
  if (!o.files.length) { ui.say(`Nothing to do${notes}`, { html: true, ms: 7000, prio: PRIO.you }); return; }
  const last = o.files[0];
  const name = o.folder ? `${o.files.length} files in “${esc(short(baseName(o.folder), 28))}”` : o.files.length > 1 ? `${o.files.length} files` : esc(short(baseName(last), 40));
  const size = o.bytes < o.was * 0.97 ? `${mb(o.bytes)}, was ${mb(o.was)}` : mb(o.bytes);
  if (o.met) b.play("celebrate", undefined, { force: true });
  ui.say(`${ic(o.met ? "check" : "eye")} <b>${name}</b><br><small>${size}</small>${notes}`, {
    html: true, ms: 0, prio: PRIO.you, once: true,
    buttons: [
      ...(o.files.length === 1 ? [{ label: "Open", primary: true, fn: () => open(ui, last) }] : []),
      { label: "Folder", primary: o.files.length > 1, fn: () => { invoke("reveal_file", { path: o.folder ?? last }).catch(() => {}); } },
      // straight from his hands into the upload box
      ...(shelf ? [{ label: "Hold it", fn: () => void shelf!.add(o.folder ? [{ path: o.folder, dir: true }] : o.files.map((path) => ({ path, dir: false }))) }] : []),
      { label: "OK" },
    ],
  });
}

// ------------------------------------------------------------------ convert

interface Targets { formats: string[]; missing: string | null }
const NO_TARGETS: Targets = { formats: [], missing: null };
const convertTargets = (path: string) => invoke<Targets>("convert_targets", { path }).catch(() => NO_TARGETS);
const extOf = (p: string) => (p.match(/\.([^.\\/]+)$/)?.[1] ?? "").toLowerCase();
const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;

const INSTALL: Record<string, string> = {
  FFmpeg: "winget install Gyan.FFmpeg",
  pandoc: "winget install JohnMacFarlane.Pandoc",
  LibreOffice: "winget install TheDocumentFoundation.LibreOffice",
  "yt-dlp": "winget install yt-dlp.yt-dlp",
};

/** Free helper tools, installed once with winget. LibreOffice is big and asks for admin rights. */
const BIG: Record<string, string> = { LibreOffice: " (about 350 MB, Windows will ask for permission)" };

function explainMissing(ui: Overlay, name: string, tool: string) {
  const cmd = INSTALL[tool] ?? "";
  const verb = tool === "yt-dlp" ? "save videos" : `convert <b>${esc(short(name, 28))}</b>`;
  ui.say(`To ${verb} I need a free tool called <b>${esc(tool)}</b>.<br><small>I can install it for you${BIG[tool] ?? ""}.</small>`, {
    html: true, ms: 0,
    prio: PRIO.you, once: true,
    buttons: [
      { label: "Install it", primary: true, fn: () => void installTool(ui, tool) },
      { label: "Copy command", fn: () => { invoke("clip_set", { text: cmd }).then(() => ui.say("Copied! Paste it in a terminal 📋"), () => ui.say(`Couldn't copy it. It's: <code>${esc(cmd)}</code>`, { html: true, ms: 60_000 })); } },
      { label: "Later" },
    ],
  });
}

let installing = false;
async function installTool(ui: Overlay, tool: string) {
  if (installing) { ui.say("Hang on, I'm still installing ⏳", { ms: 2500 }); return; }
  installing = true;
  ui.say(`Installing <b>${esc(tool)}</b>… ⏳<br><small>This can take a minute. I'll tell you when it's ready.</small>`, { html: true, ms: 0 });
  try {
    await invoke("install_tool", { tool });
    ui.say(`${ic("faceSmile")} <b>${esc(tool)}</b> is ready! Try that again.`, { html: true, ms: 6000 });
  } catch (e) {
    const cmd = INSTALL[tool] ?? "";
    ui.say(`Couldn't install ${esc(tool)} 😕<br><small>${esc(short(String(e), 140))}</small>`, {
      html: true, ms: 0,
      prio: PRIO.you, once: true,
      buttons: [
        { label: "Copy command", primary: true, fn: () => { invoke("clip_set", { text: cmd }).then(() => ui.say("Copied! Paste it in a terminal 📋"), () => ui.say(`Couldn't copy it. It's: <code>${esc(cmd)}</code>`, { html: true, ms: 60_000 })); } },
        { label: "OK" },
      ],
    });
  } finally { installing = false; }
}

function offerConvert(b: Buddy, ui: Overlay, d: Dropped, formats: string[]) {
  const ext = extOf(d.path!);
  // Several files dropped: convert every one of the same type as the first.
  const batch = d.paths.filter((p) => extOf(p) === ext);
  const what = batch.length > 1 ? `${batch.length} .${ext} files` : esc(short(d.name, 28));
  ui.say(`${ic("box")} Turn <b>${what}</b> into…`, {
    html: true, ms: 0,
    prio: PRIO.you, once: true,
    buttons: [
      ...formats.map((f, i) => ({ label: f.toUpperCase(), primary: i === 0, fn: () => runConvert(b, ui, batch.length ? batch : [d.path!], f) })),
      { label: "Cancel" },
    ],
  });
}

let converting = false;
async function runConvert(b: Buddy, ui: Overlay, paths: string[], to: string) {
  if (converting) { ui.say("Hang on, I'm still converting the last one ⏳", { ms: 2500 }); return; }
  converting = true;
  const label = to.toUpperCase();
  b.play("magic", undefined, { force: true });
  const done: string[] = [];
  const failed: string[] = [];
  try {
    for (const [i, p] of paths.entries()) {
      ui.say(`Converting to ${label}${paths.length > 1 ? ` (${i + 1}/${paths.length})` : ""}… ✨`, { ms: 0 });
      try { done.push(await invoke<string>("convert_file", { path: p, to })); }
      catch (e) { failed.push(String(e)); }
    }
  } finally { converting = false; }

  if (!done.length) {
    b.play("poke", { kind: "startle" }, { force: true });
    ui.say(`Couldn't convert that 😕<br><small>${esc(short(failed[0] ?? "", 120))}</small>`, { html: true, ms: 6000 });
    return;
  }
  const last = done[done.length - 1];
  const head = done.length > 1 ? `${done.length} files → ${label}` : esc(short(baseName(last), 34));
  const fails = failed.length ? `<br><small>${failed.length} couldn't be converted</small>` : "";
  b.play("celebrate", undefined, { force: true });
  ui.say(`${ic("faceSmile")} Done! <b>${head}</b>${fails}<br><small>Saved next to the original</small>`, {
    html: true, ms: 0,
    prio: PRIO.you, once: true,
    buttons: [
      ...(done.length === 1 ? [{ label: "Open", primary: true, fn: () => open(ui, last) }] : []),
      { label: "Show in folder", primary: done.length > 1, fn: () => { invoke("reveal_file", { path: last }).catch(() => {}); } },
      { label: "OK" },
    ],
  });
}

// ------------------------------------------------------------------ download (yt-dlp)

/** Offer Video / MP3 for a link: from the menu, or right after you copied one (`auto`). */
export async function offerDownload(b: Buddy, ui: Overlay, url: string, auto?: { may: () => boolean }) {
  const ok = await invoke<boolean>("ytdlp_available").catch(() => false);
  const name = niceName(url);
  if (!ok) { if (!auto) explainMissing(ui, name, "yt-dlp"); return; }
  if (auto && (ui.bubbleVisible || !auto.may())) return; // never push aside something already showing
  ui.say(`${ic("film")} Download <b>${esc(short(name, 34))}</b>?`, {
    html: true, ms: auto ? 9000 : 0, key: auto ? "dl-offer" : undefined,
    prio: auto ? PRIO.low : PRIO.you, once: true,
    buttons: [
      { label: "Video", primary: true, fn: () => void download(b, ui, url, false) },
      { label: "MP3", fn: () => void download(b, ui, url, true) },

    ],
  });
}

let downloading = false;
async function download(b: Buddy, ui: Overlay, url: string, audio: boolean) {
  if (downloading) { ui.say("One download at a time — still on the last one ⏳", { ms: 2500 }); return; }
  downloading = true;
  const what = audio ? "MP3" : "video";
  b.play("magic", undefined, { force: true });
  ui.say(`Downloading the ${what}… ⏳`, { ms: 0, key: "download" });
  let shown = -1;
  const un = await listen<{ pct: number }>("dl-progress", (e) => {
    const p = Math.floor(e.payload.pct);
    if (p !== shown && p % 5 === 0) { shown = p; ui.say(`Downloading the ${what}… ${p}% ⏳`, { ms: 0, key: "download" }); }
  });
  try {
    const path = await invoke<string>("download_media", { url, audio });
    b.play("celebrate", undefined, { force: true });
    ui.say(`<b>${esc(short(baseName(path), 46))}</b>`, {
      html: true, ms: 0, key: "download",
      prio: PRIO.you, once: true,
      buttons: [
        { label: audio ? "Play" : "Watch", primary: true, fn: () => open(ui, path) },
        { label: "Show in folder", fn: () => { invoke("reveal_file", { path }).catch(() => {}); } },
        { label: "OK" },
      ],
    });
  } catch (e) {
    ui.say(`Couldn't download that 😕<br><small>${esc(short(String(e), 140))}</small>`, { html: true, ms: 7000 });
  } finally { un(); downloading = false; }
}

const pick = <T,>(a: T[]) => a[(Math.random() * a.length) | 0];
