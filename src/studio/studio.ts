// Capture Studio: recent snips, backdrop styling, OCR auto-redact. All local.
import "./studio.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { icon } from "../shared/icons";
import { editRegion, initialRegion, REGION_FIELDS } from "./geometry";
import {
  clampBox, coversForLine, exportScale, findSecretsInLines, inflateBox, joinCovers, layoutShot, smartName,
  type Aspect, type Box, type CaptureMeta, type OcrWord, type Pad, type Radius, type Shadow,
} from "../services/capture";
import { BACKDROPS, evenTrim, huesOf, luma, type BackdropId, type Trim } from "./backdrops";
import { drawMarks, drawStudio, paintBackdrop, type DrawOpts, type RedactStyle } from "./draw";
import { boundsOf, COLORS, fitText, FONT, fontOf, gripsOf, hit, inkOn, moved, pulled, straight, unit, visibleText, type Grip, type Mark, type MarkTool, type Size } from "./marks";

interface OcrLine { text: string; words: OcrWord[] }
type Tool = MarkTool | "cover" | "crop";
interface Rect { x: number; y: number; w: number; h: number }
/** everything you did to a picture */
interface Work { redacts: Redact[]; marks: Mark[]; crop: Rect | null }
interface Redact { id: string; box: Box; on: boolean; label: string; manual?: boolean }

const preview = new URLSearchParams(location.search).get("preview") === "1";
const win = preview ? null : getCurrentWindow();
const $ = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector(s) as T;
const canvas = $<HTMLCanvasElement>("#view");
const empty = $("#empty");
/** the snips you took are still on their way */
let loading = true;
const listEl = $("#list");
const dropEl = $("#drop");
const side = $("#side");

let captures: CaptureMeta[] = [];
let current: CaptureMeta | null = null;
let image: HTMLImageElement | null = null;
let thumbs = new Map<string, string>();
/** what was read in the picture, once for each reading */
let reads: OcrLine[][] = [];
let redacts: Redact[] = [];
let marks: Mark[] = [];
/** the part of the picture that's kept, in its pixels; null: all of it */
let crop: Rect | null = null;
let undo: Work[] = [];
let redo: Work[] = [];
/** what you did to the other pictures, for as long as the window is open */
const work = new Map<string, Work & { undo: Work[]; redo: Work[] }>();
let imgView = { x: 0, y: 0, w: 0, h: 0 };
/** what the last Auto-redact, Copy or Save came to */
let told = { redact: "", out: "" };
/** which opening of a picture this is: whatever comes back for an earlier one is dropped */
let turn = 0;

// (names, and above all what was read in a picture, are other people's text)
const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]!));
const why = (e: unknown) => (typeof e === "string" && e ? e : "Something went wrong");
function say(where: "redact" | "out", text: string) {
  told[where] = text;
  const p = document.querySelector<HTMLElement>(`#say-${where}`);
  if (p) { p.textContent = text; p.hidden = !text; }
}

const opts: DrawOpts = {
  backdrop: "paper", color: "#f4b183", pad: "m", radius: 16, shadow: "soft", aspect: "auto", frame: false,
  redacts: [], redactStyle: "ink", look: null, behind: null, trim: null, marks: [], cropped: false, scale: 1,
};
/** "Even edges" is on, and what it would do to this picture (null: nothing) */
let even = true;
let canEven: Trim | null = null;
/** your wallpaper, and a picture you chose for behind (that one only until the window closes) */
let wallpaper: HTMLImageElement | null = null;
let chosen: HTMLImageElement | null = null;

/** the tool in your hand, its colours (a highlighter has its own) and size */
let tool: Tool = "arrow";
let inks = { mark: COLORS[0].id, hi: COLORS[1].id };
let size: Size = 2;
/** the mark you picked up, and the part to keep while you choose it */
let sel = "";
let cropping: Rect | null = null;

// The look you left is the look the next picture gets.
const LOOK = "deskbud.studio.look";
function keepLook() {
  const { backdrop, color, pad, radius, shadow, aspect, frame } = opts;
  try { localStorage.setItem(LOOK, JSON.stringify({ backdrop, color, pad, radius, shadow, aspect, frame, even, inks, size })); } catch { /* (then it's the usual one next time) */ }
}
function recallLook() {
  try {
    const l = JSON.parse(localStorage.getItem(LOOK) ?? "{}");
    const one = <T>(v: T, of: readonly T[], or: T) => (of.includes(v) ? v : or);
    // (the picture you chose isn't kept)
    opts.backdrop = one<BackdropId>(l.backdrop, BACKDROPS.flatMap((g) => g.items.map((i) => i.id)).filter((i) => i !== "picture"), "paper");
    opts.color = /^#[0-9a-f]{6}$/i.test(l.color) ? l.color : opts.color;
    opts.pad = one<Pad>(l.pad, ["none", "s", "m", "l"], "m");
    opts.radius = one<Radius>(l.radius, [0, 10, 16, 24], 16);
    opts.shadow = one<Shadow>(l.shadow, ["none", "soft", "deep"], "soft");
    opts.aspect = one<Aspect>(l.aspect, ["auto", "16:9", "4:3", "1:1", "4:5"], "auto");
    opts.frame = l.frame === true;
    even = l.even !== false;
    const ids = COLORS.map((c) => c.id);
    inks = { mark: one(l.inks?.mark, ids, inks.mark), hi: one(l.inks?.hi, ids, inks.hi) };
    size = one<Size>(l.size, [1, 2, 3], 2);
  } catch { /* the usual look */ }
}

const load = async (blob: Blob) => {
  const img = new Image(), url = URL.createObjectURL(blob);
  try { await new Promise<void>((res, rej) => { img.onload = () => res(); img.onerror = () => rej("That picture couldn't be opened"); img.src = url; }); } finally { setTimeout(() => URL.revokeObjectURL(url), 1000); }
  return img;
};

/** What this picture brings to its background, and the plain space around what's in it. */
function readShot(img: HTMLImageElement) {
  const w = img.naturalWidth, h = img.naturalHeight, at = (cw: number, ch: number) => {
    const c = Object.assign(document.createElement("canvas"), { width: cw, height: ch }), x = c.getContext("2d", { willReadFrequently: true })!;
    x.imageSmoothingQuality = "high";
    x.drawImage(img, 0, 0, cw, ch);
    return { c, px: x.getImageData(0, 0, cw, ch).data };
  };
  const px = at(w, h).px, mid = (w >> 1) * 4, tiny = at(20, 13);
  let light = 0;
  for (let i = 0; i < tiny.px.length; i += 4) light += luma([tiny.px[i], tiny.px[i + 1], tiny.px[i + 2]]) / (tiny.px.length / 4);
  opts.look = { hues: huesOf(px), tiny: tiny.c, light, top: [px[mid], px[mid + 1], px[mid + 2]] };
  canEven = evenTrim(px, w, h);
}

/** The background as it's painted, in the little squares too. */
function paintSwatches() {
  side.querySelectorAll<HTMLCanvasElement>("canvas[data-sw]").forEach((c) => {
    const id = c.dataset.sw as BackdropId;
    paintBackdrop(c.getContext("2d")!, { backdrop: id, color: opts.color, look: opts.look, behind: id === "wallpaper" ? wallpaper : id === "picture" ? chosen : null }, c.width, c.height);
  });
}

function setBackdrop(id: BackdropId) {
  if (id === "picture" && (!chosen || opts.backdrop === "picture")) { $<HTMLInputElement>("#behind").click(); return; }
  if (id === "color") $<HTMLInputElement>("#tint").click();
  opts.backdrop = id;
  keepLook(); paint(); renderSide();
}

const copySwap = () =>
  `<span class="ico-swap" aria-hidden="true"><span class="ico-from">${icon("copy")}</span><span class="ico-to">${icon("check")}</span></span>`;

function flashCopied(btn: HTMLElement) {
  btn.classList.add("copied");
  window.setTimeout(() => btn.classList.remove("copied"), 1200);
}

/** "More options" is open */
let more = false;
function set<T extends string | number>(key: string, label: string, items: { id: T; label: string }[], cur: T) {
  return `<div class="set"><span id="l-${key}">${label}</span><div class="pills" role="group" aria-labelledby="l-${key}">${items.map((it) =>
    `<button type="button" class="pill${it.id === cur ? " on" : ""}" data-set="${key}" data-v="${it.id}" aria-pressed="${it.id === cur}">${it.label}</button>`).join("")}</div></div>`;
}

/** "vscode" → "Vscode", and when it was taken, as this PC writes dates */
const appName = (c: CaptureMeta) => c.app.charAt(0).toUpperCase() + c.app.slice(1).replace(/-/g, " ");
const taken = (c: CaptureMeta) => {
  const d = new Date(c.at), today = d.toDateString() === new Date().toDateString();
  return `${today ? "Today" : d.toLocaleDateString([], { day: "numeric", month: "short" })}, ${d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}`;
};

function renderSide() {
  const at = document.activeElement as HTMLElement | null, d = at?.dataset ?? {};
  const key = !at || !side.contains(at) ? "" : at.id ? `#${at.id}` : d.set ? `[data-set="${d.set}"][data-v="${d.v}"]` : d.bd ? `[data-bd="${d.bd}"]` : d.rs ? `[data-rs="${d.rs}"]` : d.rid ? `[data-rid="${d.rid}"]` : "";
  const was = side.querySelector(".side-scroll")?.scrollTop ?? 0; // (it stays where you scrolled it)
  const has = !!image;
  side.innerHTML = `<div class="side-scroll">
    <section class="group"><h2>Hide private info</h2>
      <button class="btn wide" id="auto" ${has ? "" : "disabled"}>${icon("eyeOff")} Find and cover it</button>
      <p class="hint">Finds passwords, keys, emails and phone numbers. Or take <b>Cover</b> above the picture and drag over anything.</p>
      <p class="hint say" id="say-redact" role="status" ${told.redact ? "" : "hidden"}>${esc(told.redact)}</p>
      ${redacts.length ? `<div class="hits" role="group" aria-label="Covered">${redacts.map((r) =>
        `<label class="hit"><input type="checkbox" data-rid="${r.id}" ${r.on ? "checked" : ""}><span title="${esc(r.label)}">${esc(r.label)}</span></label>`).join("")}</div>
      <div class="set"><span id="l-rs">Cover with</span><div class="pills" role="group" aria-labelledby="l-rs">
        <button type="button" class="pill${opts.redactStyle === "ink" ? " on" : ""}" data-rs="ink" aria-pressed="${opts.redactStyle === "ink"}">Solid</button>
        <button type="button" class="pill${opts.redactStyle === "pixel" ? " on" : ""}" data-rs="pixel" aria-pressed="${opts.redactStyle === "pixel"}" title="Solid hides better">Pixels</button></div></div>` : ""}
      ${redacts.length ? `<div class="links"><button id="clear">Uncover all</button></div>` : ""}
    </section>
    <section class="group"><h2>Background</h2>
      ${BACKDROPS.map((g) => `<h3>${g.group}</h3><div class="swatches" role="group" aria-label="${g.group}">${g.items.filter((b) => b.id !== "wallpaper" || wallpaper).map((b) =>
        `<button type="button" class="swatch sw-${b.id}${opts.backdrop === b.id ? " on" : ""}" data-bd="${b.id}" aria-pressed="${opts.backdrop === b.id}">${b.id === "clear" || b.id === "picture" && !chosen ? `<i aria-hidden="true">${b.id === "picture" ? icon("upload") : ""}</i>` : `<canvas data-sw="${b.id}" width="116" height="68" aria-hidden="true"></canvas>`}${b.label}</button>`).join("")}</div>`).join("")}
      <input type="color" id="tint" value="${opts.color}" tabindex="-1" aria-label="Your colour">
      <input type="file" id="behind" accept="image/*" hidden>
    </section>
    <details class="group" id="more" ${more ? "open" : ""}><summary>More options${icon("chevR")}</summary>
      ${set("pad", "Space around", [{ id: "none", label: "None" }, { id: "s", label: "S" }, { id: "m", label: "M" }, { id: "l", label: "L" }], opts.pad)}
      ${set("radius", "Corners", [{ id: 0, label: "Square" }, { id: 10, label: "S" }, { id: 16, label: "M" }, { id: 24, label: "L" }], opts.radius)}
      ${set("shadow", "Shadow", [{ id: "none", label: "None" }, { id: "soft", label: "Soft" }, { id: "deep", label: "Deep" }], opts.shadow)}
      ${set("aspect", "Shape", [{ id: "auto", label: "Auto" }, { id: "16:9", label: "16:9" }, { id: "4:3", label: "4:3" }, { id: "1:1", label: "1:1" }, { id: "4:5", label: "4:5" }], opts.aspect)}
      ${set("frame", "Window bar", [{ id: 0, label: "Off" }, { id: 1, label: "On" }], opts.frame ? 1 : 0)}
      ${canEven ? set("even", "Even edges", [{ id: 0, label: "Off" }, { id: 1, label: "On" }], even ? 1 : 0) : ""}
    </details>
    </div>
    <div class="side-out">
      <button class="btn primary" id="copy" ${has ? "" : "disabled"}>${copySwap()} Copy</button>
      <button class="btn" id="save" ${has ? "" : "disabled"}>${icon("download")} Save</button>
      <button class="btn quiet" id="words" ${has ? "" : "disabled"}>${icon("letterT")} Copy text</button>
      <button class="btn quiet" id="out" ${has ? "" : "disabled"} title="Hold it and drag the picture into a chat, an email or a folder">${icon("external")} Drag out</button>
      <p class="hint say" id="say-out" role="status" ${told.out ? "" : "hidden"}>${esc(told.out)}</p>
    </div>`;

  side.querySelector(".side-scroll")!.scrollTop = was;
  if (key) side.querySelector<HTMLElement>(key)?.focus(); // the keyboard stays on the button you pressed

  side.querySelectorAll<HTMLButtonElement>("[data-bd]").forEach((b) => b.onclick = () => setBackdrop(b.dataset.bd as BackdropId));
  paintSwatches();
  // (while you pick a colour the picture follows, and the picker stays open)
  $<HTMLInputElement>("#tint").oninput = (e) => { opts.color = (e.target as HTMLInputElement).value; opts.backdrop = "color"; paint(); paintSwatches(); };
  $<HTMLInputElement>("#tint").onchange = () => { keepLook(); renderSide(); };
  $<HTMLInputElement>("#behind").onchange = async (e) => {
    const file = (e.target as HTMLInputElement).files?.[0];
    if (!file) return;
    try { chosen = await load(file); opts.backdrop = "picture"; paint(); renderSide(); } catch (err) { say("out", why(err)); }
  };
  const apply: Record<string, (v: string) => void> = {
    pad: (v) => { opts.pad = v as Pad; }, radius: (v) => { opts.radius = Number(v) as Radius; }, shadow: (v) => { opts.shadow = v as Shadow; },
    aspect: (v) => { opts.aspect = v as Aspect; }, frame: (v) => { opts.frame = v === "1"; }, even: (v) => { even = v === "1"; },
  };
  side.querySelectorAll<HTMLButtonElement>(".pill[data-set]").forEach((b) => b.onclick = () => { apply[b.dataset.set!](b.dataset.v!); keepLook(); paint(); renderSide(); });
  $<HTMLDetailsElement>("#more").ontoggle = (e) => { more = (e.target as HTMLDetailsElement).open; };
  side.querySelectorAll<HTMLButtonElement>("[data-rs]").forEach((b) => b.onclick = () => { opts.redactStyle = b.dataset.rs as RedactStyle; paint(); renderSide(); });
  $("#auto").onclick = () => void autoRedact();
  const clear = $("#clear");
  if (clear) clear.onclick = () => { pushUndo(); redacts = []; told.redact = ""; paint(); renderSide(); };
  $("#copy").onclick = () => void copyPng($("#copy"));
  $("#save").onclick = () => void savePng();
  $("#words").onclick = () => void copyWords();
  wireOut($("#out"));
  side.querySelectorAll<HTMLInputElement>("[data-rid]").forEach((c) => c.onchange = () => {
    const r = redacts.find((x) => x.id === c.dataset.rid);
    if (r) { pushUndo(); r.on = c.checked; paint(); renderSide(); }
  });
}

const now = (): Work => structuredClone({ redacts, marks, crop });
function pushUndo(refreshControls: boolean = true): void { undo.push(now()); if (undo.length > 100) undo.shift(); redo = []; if (refreshControls) renderTools(); }
function step(from: Work[], to: Work[]) {
  const w = from.pop();
  if (!w) return;
  to.push(now());
  ({ redacts, marks, crop } = w);
  sel = ""; cropping = null;
  if (tool === "crop") tool = "arrow";
  paint(); renderSide();
}

function paint(refreshControls: boolean = true): void {
  if (!image || !current) {
    canvas.hidden = true;
    empty.hidden = loading; // (not "take a snip" while the ones you took are still loading)
    if (refreshControls) renderTools();
    renderOver();
    return;
  }
  empty.hidden = true;
  canvas.hidden = false;
  opts.redacts = redacts;
  // (what's cut away is cut like uneven space is, with nothing put back)
  opts.cropped = !!crop && !cropping;
  opts.trim = cropping ? null : crop ? { l: crop.x, t: crop.y, r: current.w - crop.x - crop.w, b: current.h - crop.y - crop.h, m: 0, color: opts.look?.top ?? [240, 238, 234] } : even ? canEven : null;
  opts.marks = marks;
  opts.behind = opts.backdrop === "wallpaper" ? wallpaper : opts.backdrop === "picture" ? chosen : null;
  const lay = drawStudio(canvas, image, current.w, current.h, { ...opts, scale: 1 });
  const rect = canvas.getBoundingClientRect();
  const sx = rect.width / lay.canvasW;
  const sy = rect.height / lay.canvasH;
  imgView = { x: rect.left + lay.imgX * sx, y: rect.top + lay.imgY * sy, w: lay.imgW * sx, h: lay.imgH * sy };
  if (refreshControls) renderTools();
  renderOver();
}

function renderTray() {
  const focusedButton = document.activeElement?.closest<HTMLButtonElement>(".shot button[data-act]");
  const focusedCapture = focusedButton?.closest<HTMLElement>(".shot")?.dataset.id;
  const focusedAction = focusedButton?.dataset.act;
  listEl.innerHTML = captures.map((capture: CaptureMeta): string => `
    <div class="shot${current?.id === capture.id ? " on" : ""}" data-id="${esc(capture.id)}">
      <button type="button" class="shot-select" data-act="select" aria-label="${esc(`${appName(capture)}, ${taken(capture)}`)}" aria-pressed="${current?.id === capture.id}" title="${esc(capture.name)}">
        <img alt="" src="${thumbs.get(capture.id) ?? ""}">
        <span class="meta"><span class="name">${esc(appName(capture))}</span><span class="dim">${esc(taken(capture))}</span></span>
      </button>
      <div class="acts">
        <button type="button" class="mini copy" data-act="copy" aria-label="Copy" title="Copy">${copySwap()}</button>
        <button type="button" class="mini" data-act="pin" aria-label="Keep it on top of other windows" title="Keep it on top of other windows">${icon("monitor")}</button>
        <button type="button" class="mini" data-act="reveal" aria-label="Save the original to Downloads" title="Save the original to Downloads">${icon("folder")}</button>
        <button type="button" class="mini" data-act="del" aria-label="Delete" title="Delete">${icon("trash")}</button>
      </div>
    </div>`).join("") || `<p class="hint">Snips you take from his menu show up here.</p>`;
  if (captures.length > 1) {
    listEl.insertAdjacentHTML("beforeend", `<button class="btn all" id="all">Delete all</button>`);
    const b = $<HTMLButtonElement>("#all");
    b.onclick = async () => {
      if (!b.dataset.sure) { b.dataset.sure = "1"; b.textContent = `Delete all ${captures.length}?`; setTimeout(() => { if (b.isConnected) { delete b.dataset.sure; b.textContent = "Delete all"; } }, 3000); return; }
      if (!preview) await invoke("capture_clear").catch(() => {});
      captures = []; thumbs.forEach((u) => URL.revokeObjectURL(u)); thumbs.clear();
      turn++; current = null; image = null; opts.look = null; canEven = null; work.clear(); redacts = []; marks = []; crop = null; undo = []; redo = []; told = { redact: "", out: "" };
      renderTray(); renderSide(); paint();
    };
  }

  listEl.querySelectorAll<HTMLElement>(".shot").forEach((row: HTMLElement): void => {
    const onTrayAction = (event: MouseEvent): void => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-act]");
      const action = button?.dataset.act;
      const id = row.dataset.id;
      if (!action || !id || !button) return;
      if (action === "select") { void openCapture(id); return; }
      void trayAct(id, action, button);
    };
    row.onclick = onTrayAction;
  });
  if (focusedCapture && focusedAction) {
    listEl.querySelector<HTMLButtonElement>(`.shot[data-id="${CSS.escape(focusedCapture)}"] button[data-act="${CSS.escape(focusedAction)}"]`)?.focus();
  }
}

async function trayAct(id: string, act: string, el: HTMLElement) {
  if (act === "copy") {
    await openCapture(id);
    await copyPng(el.closest("button") ?? el);
  } else if (act === "pin") {
    if (!preview) await invoke("capture_pin", { id }).catch((e) => say("out", why(e)));
  } else if (act === "reveal") {
    if (!preview) await invoke("capture_reveal", { id }).then(() => say("out", "The original is in Downloads, with nothing covered."), (e) => say("out", why(e)));
  } else if (act === "del") {
    // it leaves the list once it's really gone
    if (!preview && !(await invoke("capture_delete", { id }).then(() => true, () => false))) { say("out", "Couldn't delete that one. Try again."); return; }
    const row = listEl.querySelector<HTMLElement>(`.shot[data-id="${id}"]`);
    if (row && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
      const h = row.getBoundingClientRect().height;
      row.style.height = `${h}px`;
      row.classList.add("collapsing");
      await new Promise((r) => requestAnimationFrame(() => { row.style.height = "0"; row.style.opacity = "0"; row.style.margin = "0"; row.style.padding = "0"; setTimeout(r, 200); }));
    }
    captures = captures.filter((c) => c.id !== id);
    if (current?.id === id) image = null; // (nothing of it to remember)
    work.delete(id);
    thumbs.delete(id);
    if (current?.id === id) { redacts = []; marks = []; crop = null; undo = []; redo = []; }
    if (current?.id === id) { current = captures[0] ?? null; if (current) await openCapture(current.id); else { image = null; paint(); } }
    renderTray();
  }
}

async function loadBytes(id: string): Promise<Blob> {
  if (preview) {
    const src = thumbs.get(id);
    if (!src) throw new Error("missing preview");
    return await (await fetch(src)).blob();
  }
  const buf = await invoke<ArrayBuffer>("capture_data", { id });
  return new Blob([buf], { type: "image/png" });
}

async function openCapture(id: string) {
  const meta = captures.find((c) => c.id === id);
  if (!meta) return;
  const my = ++turn;
  let img: HTMLImageElement;
  try {
    img = await load(await loadBytes(id));
  } catch (e) { if (my === turn) say("out", why(e)); return; }
  if (my !== turn) return; // another one was opened meanwhile
  if (current && image) work.set(current.id, { redacts, marks, crop, undo, redo });
  image = img;
  readShot(img);
  current = { ...meta, w: img.naturalWidth, h: img.naturalHeight };
  ({ redacts, marks, crop, undo, redo } = work.get(id) ?? { redacts: [], marks: [], crop: null, undo: [], redo: [] });
  sel = ""; cropping = null;
  if (tool === "crop") tool = "arrow";
  told = { redact: "", out: "" };
  if (!preview) reads = [];
  renderTray();
  renderSide();
  paint();
}

async function refresh(select?: string) {
  if (preview) return;
  captures = await invoke<CaptureMeta[]>("capture_list").catch((e) => { loading = false; paint(); throw e; });
  for (const c of captures) {
    if (thumbs.has(c.id)) continue;
    try {
      const blob = await loadBytes(c.id);
      thumbs.set(c.id, URL.createObjectURL(blob));
    } catch { /* missing file */ }
  }
  renderTray();
  loading = false;
  const pick = select ?? current?.id ?? captures[0]?.id;
  if (pick) await openCapture(pick);
  else { current = null; image = null; paint(); renderSide(); }
}

async function addBlob(blob: Blob, app = "dropped") {
  const buf = new Uint8Array(await blob.arrayBuffer());
  if (preview) {
    const id = `p${Date.now()}`;
    const url = URL.createObjectURL(blob);
    const img = new Image();
    await new Promise<void>((res) => { img.onload = () => res(); img.src = url; });
    const meta = { id, name: smartName({ app }), w: img.naturalWidth, h: img.naturalHeight, at: Date.now(), app };
    captures = [meta, ...captures];
    thumbs.set(id, url);
    await openCapture(id);
    return;
  }
  const meta = await invoke<CaptureMeta>("capture_add_bytes", { bytes: Array.from(buf), app });
  await refresh(meta.id);
}

/** Read the picture, once. False when another one was opened meanwhile. */
async function read(): Promise<boolean> {
  const my = turn;
  if (preview || reads.length || !current) return true;
  const got = await invoke<OcrLine[][]>("ocr_boxes", { id: current.id });
  if (my !== turn) return false;
  reads = got;
  return true;
}

async function autoRedact() {
  if (!current) return;
  const my = turn;
  if (!preview) say("redact", "Reading the picture…");
  try {
    if (!await read()) return; // that was for the picture you had open before
  } catch (e) {
    if (my === turn) say("redact", `${why(e)}. Nothing new is covered.`);
    return;
  }
  const found: Redact[] = joinCovers(reads.flatMap((lines) => {
    const secrets = findSecretsInLines(lines.map((l) => l.text));
    return lines.flatMap((line, i) => coversForLine(line.text, line.words, secrets[i]));
  }))
    .map(({ box, label }, i) => ({ id: `a${i}`, box: inflateBox(box, 0.006), on: true, label }));
  pushUndo();
  redacts = [...redacts.filter((r) => r.manual), ...found];
  told.redact = found.length ? "Look it over before you share it: I can miss one, above all long numbers."
    : reads.some((l) => l.length) ? "Nothing here looks like a secret to me. Look it over yourself, too: I can miss one, above all long numbers."
    : "I couldn't read any text in this picture. Cover secrets by hand.";
  paint();
  renderSide();
}

async function exportPng(): Promise<{ blob: Blob; bytes: Uint8Array }> {
  if (!image || !current) throw new Error("nothing to export");
  settle();
  const out = document.createElement("canvas");
  const scale = exportScale(layoutShot(current.w, current.h, opts.pad, opts.aspect, opts.frame, opts.trim));
  drawStudio(out, image, current.w, current.h, { ...opts, redacts, scale });
  const blob = await new Promise<Blob>((res, rej) => out.toBlob((b) => b ? res(b) : rej(), "image/png"));
  return { blob, bytes: new Uint8Array(await blob.arrayBuffer()) };
}

async function copyPng(btn: HTMLElement) {
  try {
    const { blob, bytes } = await exportPng();
    if (preview) {
      await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
    } else {
      if (!await invoke<boolean>("clip_set_png", { bytes: Array.from(bytes) })) throw "Another app is using the clipboard. Try again";
    }
    flashCopied(btn);
    say("out", "Copied");
  } catch (e) { say("out", `Couldn't copy it. ${why(e)}.`); }
}

/** The words in it, without the ones you covered or cut away. */
async function copyWords() {
  if (!current) return;
  const my = turn, cw = current.w, ch = current.h;
  settle();
  say("out", "Reading the picture…");
  try {
    if (!await read()) return;
    const best = reads.reduce<OcrLine[]>((a, b) => (b.map((l) => l.text).join("").length > a.map((l) => l.text).join("").length ? b : a), []);
    const text = visibleText(best, redacts.filter((r) => r.on).map((r) => r.box), crop && { x: crop.x / cw, y: crop.y / ch, w: crop.w / cw, h: crop.h / ch });
    if (!text) { say("out", "I couldn't read any text in this picture."); return; }
    if (preview) await navigator.clipboard.writeText(text); else await invoke("clip_set", { text });
    if (my === turn) say("out", "Copied the text");
  } catch (e) { if (my === turn) say("out", `Couldn't copy the text. ${why(e)}.`); }
}

/** The finished picture is on its way into another app: dropping it back here does nothing. */
let goingOut = false;
/** Hold the button and drag: the picture is made as you press, and Windows takes over once you move. */
function wireOut(btn: HTMLElement) {
  btn.onpointerdown = (e) => {
    if (e.button || !current || goingOut) return;
    const name = current.name.replace(/\.png$/i, "") + "-studio.png", made = exportPng(), x = e.clientX, y = e.clientY;
    made.catch(() => {});
    btn.setPointerCapture(e.pointerId);
    let held = true, going = false;
    btn.onpointerup = btn.onpointercancel = () => { held = false; btn.onpointermove = null; if (!going) say("out", "Hold it and drag the picture into a chat, an email or a folder."); };
    btn.onpointermove = async (m) => {
      if (going || Math.hypot(m.clientX - x, m.clientY - y) < 5) return;
      going = true;
      try {
        const { bytes } = await made;
        if (!held) { say("out", "Hold it a moment longer, then drag."); return; }
        if (preview) return;
        goingOut = true;
        if (await invoke<boolean>("studio_drag", bytes, { headers: { name } })) say("out", "Dropped it there");
      } catch (err) { say("out", `Couldn't drag it. ${why(err)}.`); }
      finally { btn.onpointermove = null; setTimeout(() => { goingOut = false; }, 200); }
    };
  };
}

async function savePng() {
  if (!current) return;
  try { await savePngNow(); } catch (e) { say("out", `Couldn't save it. ${why(e)}.`); }
}

async function savePngNow() {
  if (!current) return;
  const { blob, bytes } = await exportPng();
  const name = current.name.replace(/\.png$/i, "") + "-studio.png";
  if (preview) {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = name;
    a.click();
    return;
  }
  const path = await invoke<string>("capture_save_png", { name, bytes: Array.from(bytes) });
  say("out", `Saved to Downloads: ${path.split(/[\\/]/).pop()}`);
}

function wireDrop() {
  const over = (e: DragEvent) => { e.preventDefault(); dropEl.classList.add("on"); };
  dropEl.addEventListener("dragover", over);
  document.addEventListener("dragover", (e) => e.preventDefault());
  dropEl.addEventListener("dragleave", () => dropEl.classList.remove("on"));
  const take = async (files: FileList | File[] | null) => {
    dropEl.classList.remove("on");
    const file = [...(files ?? [])].find((f) => f.type.startsWith("image/"));
    if (file) await addBlob(file).catch((e) => say("out", why(e)));
  };
  document.addEventListener("drop", (e) => { e.preventDefault(); if (!goingOut) void take(e.dataTransfer?.files ?? null); });
  document.addEventListener("paste", (e) => {
    const item = [...(e.clipboardData?.items ?? [])].find((i) => i.type.startsWith("image/"));
    const file = item?.getAsFile();
    if (file) void addBlob(file, "paste").catch((e) => say("out", why(e)));
  });
}

const TOOLS: { id: Tool; name: string; key: string; icon: string; how: string }[] = [
  { id: "arrow", name: "Arrow", key: "A", icon: "arrow", how: "Drag to point at something" },
  { id: "box", name: "Box", key: "R", icon: "square", how: "Drag around something" },
  { id: "pen", name: "Pen", key: "P", icon: "scribble", how: "Draw anything" },
  { id: "hi", name: "Highlight", key: "H", icon: "highlighter", how: "Drag over words" },
  { id: "text", name: "Text", key: "T", icon: "letterT", how: "Click where it goes" },
  { id: "num", name: "Numbers", key: "N", icon: "one", how: "Click each step" },
  { id: "spot", name: "Spotlight", key: "S", icon: "spot", how: "Drag over what matters, the rest gets dark" },
  { id: "cover", name: "Cover", key: "B", icon: "eyeOff", how: "Drag over what nobody should see" },
  { id: "crop", name: "Crop", key: "C", icon: "crop", how: "Drag over the part to keep" },
];
const toolsEl = $("#tools");
const board = $("#board");
const over = $("#over");
/** the words being typed: an existing text, or a new one */
let typing: { m: Mark; fresh: boolean } | null = null;

/** Marks and covers alike, as things to pick up. */
const things = (): Mark[] => {
  if (!current) return [];
  const { w, h } = current;
  return [...redacts.filter((r) => r.on).map((r): Mark => ({ id: r.id, t: "cover", x: r.box.x * w, y: r.box.y * h, w: r.box.w * w, h: r.box.h * h, color: "", size: 1 })), ...marks];
};
const picked = () => things().find((m) => m.id === sel);
function put(m: Mark) {
  if (m.t !== "cover") { marks = marks.map((x) => (x.id === m.id ? m : x)); return; }
  const { w, h } = current!;
  redacts = redacts.map((r) => (r.id === m.id ? { ...r, box: clampBox({ x: m.x / w, y: m.y / h, w: m.w / w, h: m.h / h }) } : r));
}
const U = () => (current ? unit(current.w, current.h) : 1);
const fit = (m: Mark) => fitText(canvas.getContext("2d")!, m, U());
let count = 0;
const newId = () => `k${Date.now()}-${count++}`;

const colored = (t: Tool | Mark["t"]) => t !== "spot" && t !== "cover" && t !== "crop";
const sized = (t: Tool | Mark["t"]) => colored(t) && t !== "hi";

function renderTools() {
  const at = document.activeElement as HTMLElement | null, d = toolsEl.contains(at) ? at!.dataset : {};
  const key = d.geometry ? `[data-geometry="${d.geometry}"]` : d.tool ? `[data-tool="${d.tool}"]` : d.ink ? `[data-ink="${d.ink}"]` : d.size ? `[data-size="${d.size}"]` : d.do ? `[data-do="${d.do}"]` : "";
  const m = picked(), kind = m?.t ?? tool, def = TOOLS.find((t) => t.id === tool)!, off = image ? "" : "disabled";
  const ink = m?.color || inks[kind === "hi" ? "hi" : "mark"], sz = m?.size ?? size;
  toolsEl.innerHTML = `<div class="bar main" role="toolbar" aria-label="Mark up the picture">${TOOLS.map((t) =>
    `${t.id === "cover" ? `<span class="gap"></span>` : ""}<button type="button" class="tool${tool === t.id ? " on" : ""}" data-tool="${t.id}" title="${t.name} (${t.key})" aria-label="${t.name}" aria-pressed="${tool === t.id}" ${off}>${icon(t.icon)}</button>`).join("")}
    <span class="gap"></span>
    <button type="button" class="tool" data-do="undo" title="Undo (Ctrl+Z)" aria-label="Undo" ${undo.length ? "" : "disabled"}>${icon("undo")}</button>
    <button type="button" class="tool" data-do="redo" title="Redo (Ctrl+Y)" aria-label="Redo" ${redo.length ? "" : "disabled"}>${icon("redo")}</button></div>
  <div class="bar how">${!image ? "" : `${m ? "" : `<span>${def.how}</span>`}
    ${colored(kind) ? `<span class="set-of" role="group" aria-label="Colour">${COLORS.map((c) => `<button type="button" class="ink${c.id === ink ? " on" : ""}" data-ink="${c.id}" title="${c.name}" aria-label="${c.name}" aria-pressed="${c.id === ink}"><i style="background:${c.id}"></i></button>`).join("")}</span>` : ""}
    ${sized(kind) ? `<span class="set-of" role="group" aria-label="Size">${([1, 2, 3] as Size[]).map((s) => `<button type="button" class="size${s === sz ? " on" : ""}" data-size="${s}" title="${["Small", "Medium", "Large"][s - 1]}" aria-label="${["Small", "Medium", "Large"][s - 1]}" aria-pressed="${s === sz}"><i style="width:${3 + s * 3}px;height:${3 + s * 3}px"></i></button>`).join("")}</span>` : ""}
    ${m ? `<button type="button" class="plain" data-do="del">${icon("trash")} Delete</button>` : ""}
    ${cropping ? `<button type="button" class="plain" data-do="whole">Whole picture</button><button type="button" class="plain" data-do="cancel-crop">Cancel crop</button><button type="button" class="plain go" data-do="crop">Done</button>` : !m && ["box", "cover"].includes(tool) ? `<button type="button" class="plain" data-do="add-region">Add ${tool === "cover" ? "cover" : "box"}</button>` : ""}`}</div>${regionEditor()}`;
  if (key) (toolsEl.querySelector<HTMLElement>(key) ?? toolsEl.querySelector<HTMLElement>(`[data-tool="${tool}"]`))?.focus();
}

/** Numeric geometry is also the non-drag alternative for crop, boxes and manual covers. */
function regionEditor(): string {
  const selected = picked();
  const region = cropping ?? (selected && ["box", "cover"].includes(selected.t) ? selected : null);
  if (!region || !current) return "";
  const label = cropping ? "Crop area" : selected?.t === "cover" ? "Covered area" : "Box area";
  return `<fieldset class="region-editor"><legend>${label} in pixels</legend>${REGION_FIELDS.map((field: (typeof REGION_FIELDS)[number]): string =>
    `<label>${field.label}<input type="number" data-geometry="${field.key}" min="${field.key === "x" || field.key === "y" ? 0 : 1}" max="${field.key === "x" || field.key === "w" ? current!.w : current!.h}" step="1" value="${Math.round(region[field.key])}" aria-describedby="region-help"></label>`).join("")}
    <small id="region-help">Enter a value, then Tab to apply it. Values stay inside the picture.</small></fieldset>`;
}

function changeRegion(event: Event): void {
  const input = event.target as HTMLInputElement;
  const field = REGION_FIELDS.find((candidate: (typeof REGION_FIELDS)[number]): boolean => candidate.key === input.dataset.geometry)?.key;
  if (!field || !current || !Number.isFinite(input.valueAsNumber)) return;
  const selected = picked();
  const region = cropping ?? selected;
  if (!region) return;
  let next = region;
  for (const fieldDescription of REGION_FIELDS) {
    const fieldInput = toolsEl.querySelector<HTMLInputElement>(`[data-geometry="${fieldDescription.key}"]`);
    if (!fieldInput || !Number.isFinite(fieldInput.valueAsNumber)) continue;
    next = editRegion({ region: next, bounds: { x: 0, y: 0, w: current.w, h: current.h }, field: fieldDescription.key, value: fieldInput.valueAsNumber });
  }
  const changed = REGION_FIELDS.some((fieldDescription: (typeof REGION_FIELDS)[number]): boolean => next[fieldDescription.key] !== region[fieldDescription.key]);
  if (changed) {
    if (cropping) cropping = next;
    else if (selected) { pushUndo(false); put({ ...selected, ...next }); }
    paint(false);
  }
  for (const fieldDescription of REGION_FIELDS) {
    const fieldInput = toolsEl.querySelector<HTMLInputElement>(`[data-geometry="${fieldDescription.key}"]`);
    if (fieldInput) fieldInput.value = String(next[fieldDescription.key]);
  }
}

function addRegion(): void {
  if (!current || !image || (tool !== "box" && tool !== "cover")) return;
  const region = initialRegion({ x: 0, y: 0, w: current.w, h: current.h });
  const id = newId();
  pushUndo();
  if (tool === "cover") redacts.push({ id, box: { x: region.x / current.w, y: region.y / current.h, w: region.w / current.w, h: region.h / current.h }, on: true, manual: true, label: "Manual cover" });
  else marks.push({ ...region, id, t: "box", color: inks.mark, size });
  sel = id;
  paint(); renderSide();
  toolsEl.querySelector<HTMLInputElement>('[data-geometry="x"]')?.focus();
}

/** What you picked up, with grips to pull, or the part to keep: over the picture, never in it. */
function renderOver(draft?: Mark) {
  over.querySelectorAll(".sel, .grip, .keep").forEach((e) => e.remove());
  if (!current || !image || typing) return;
  const b = board.getBoundingClientRect(), k = imgView.w / current.w;
  const px = (x: number, y: number) => [imgView.x - b.left + x * k, imgView.y - b.top + y * k];
  const add = (cls: string, x: number, y: number, w?: number, h?: number) => {
    const e = document.createElement("div"), [l, t] = px(x, y);
    e.className = cls; e.style.left = `${l}px`; e.style.top = `${t}px`;
    if (w !== undefined) { e.style.width = `${w * k}px`; e.style.height = `${h! * k}px`; }
    over.append(e);
  };
  const m: Mark | undefined = cropping ? asMark(cropping) : draft ?? picked();
  if (!m) return;
  const r = boundsOf(m, U());
  if (cropping) add("keep", r.x, r.y, r.w, r.h);
  else if (m.t !== "arrow") { const p = 4 / k; add("sel", r.x - p, r.y - p, r.w + 2 * p, r.h + 2 * p); }
  if (!draft) for (const g of gripsOf(m, U())) add("grip", g.x, g.y);
}
const asMark = (r: Rect): Mark => ({ ...r, id: "crop", t: "box", color: "", size: 1 });

function take(t: Tool) {
  settle();
  if (!image || !current) return;
  sel = "";
  tool = t;
  if (t === "crop") cropping = crop ? { ...crop } : { x: 0, y: 0, w: current.w, h: current.h };
  paint();
}

/** Finish what's half done: the words you're typing, the part you're choosing. */
function settle() {
  typed();
  if (!cropping || !current) return;
  const c = cropping, all = c.x <= 0 && c.y <= 0 && c.w >= current.w && c.h >= current.h, next = all ? null : c;
  if (JSON.stringify(next) !== JSON.stringify(crop)) { pushUndo(); crop = next; }
  cropping = null;
  tool = "arrow";
  paint();
}

function drop() {
  if (!sel) return;
  pushUndo();
  marks = marks.filter((m) => m.id !== sel); redacts = redacts.filter((r) => r.id !== sel);
  sel = "";
  paint(); renderSide();
}

function restyle(change: { color?: string; size?: Size }) {
  const m = picked();
  if (typing) { typing.m = fit({ ...typing.m, ...change }); layType(); }
  else if (m && m.t !== "cover") { pushUndo(); const next = { ...m, ...change }; put(m.t === "text" ? fit(next) : next); }
  if (change.color) inks[(typing?.m ?? m)?.t === "hi" || !m && !typing && tool === "hi" ? "hi" : "mark"] = change.color;
  if (change.size) size = change.size;
  keepLook(); paint();
}

function layType() {
  const el = document.querySelector<HTMLTextAreaElement>("#type");
  if (!typing || !el || !current) return;
  const b = board.getBoundingClientRect(), k = imgView.w / current.w, m = typing.m, f = fontOf(m, U()) * k, edge = inkOn(m.color);
  Object.assign(el.style, {
    left: `${imgView.x - b.left + m.x * k}px`, top: `${imgView.y - b.top + m.y * k}px`, width: `${Math.max(m.w * k + f * 0.4, f * 1.5)}px`, height: `${m.h * k}px`,
    font: `700 ${f}px/1.25 ${FONT}`, color: m.color, caretColor: m.color, webkitTextStroke: "", textShadow: `0 0 ${f * 0.12}px ${edge}, 0 0 ${f * 0.12}px ${edge}, 0 0 ${f * 0.06}px ${edge}`,
  });
}

function type(m: Mark, fresh: boolean) {
  typing = { m: fit(m), fresh };
  opts.skip = m.id;
  sel = "";
  paint();
  const el = document.createElement("textarea");
  el.id = "type"; el.value = m.text ?? ""; el.rows = 1; el.spellcheck = false; el.setAttribute("aria-label", "Text on the picture");
  el.oninput = () => { if (typing) { typing.m = fit({ ...typing.m, text: el.value }); layType(); } };
  el.onkeydown = (e) => {
    e.stopPropagation();
    if (e.isComposing) return;
    if (e.key === "Enter" && !e.shiftKey || e.key === "Escape") { e.preventDefault(); typed(); }
  };
  over.append(el);
  layType();
  el.focus();
}

/** The words are in. Empty ones are gone. */
function typed() {
  if (!typing) return;
  const { m, fresh } = typing, text = (m.text ?? "").replace(/\s+$/, ""), was = marks.find((x) => x.id === m.id);
  typing = null;
  opts.skip = undefined;
  document.querySelector("#type")?.remove();
  if (text && (fresh || JSON.stringify(was) !== JSON.stringify(m))) {
    pushUndo();
    if (fresh) marks = [...marks, fit({ ...m, text })]; else put(fit({ ...m, text }));
    sel = m.id; // (still in your hand: move it, or give it another colour)
  } else if (!text && !fresh) { pushUndo(); marks = marks.filter((x) => x.id !== m.id); }
  paint();
}

function wireCanvas() {
  toolsEl.addEventListener("pointerdown", (e) => { if (typing) e.preventDefault(); }); // (the words keep the keyboard while you pick their colour)
  toolsEl.addEventListener("change", changeRegion);
  toolsEl.onclick = (e) => {
    const d = (e.target as HTMLElement).closest<HTMLElement>("button")?.dataset;
    if (!d) return;
    if (d.tool) take(d.tool as Tool);
    else if (d.ink) restyle({ color: d.ink });
    else if (d.size) restyle({ size: Number(d.size) as Size });
    else if (d.do === "undo") { typed(); step(undo, redo); }
    else if (d.do === "redo") { typed(); step(redo, undo); }
    else if (d.do === "del") drop();
    else if (d.do === "crop") settle();
    else if (d.do === "cancel-crop") { cropping = null; tool = "arrow"; paint(); }
    else if (d.do === "add-region") addRegion();
    else if (d.do === "whole" && current) { cropping = { x: 0, y: 0, w: current.w, h: current.h }; settle(); }
  };

  type Act = { kind: "draw" | "move" | "pull" | "crop-draw" | "crop-move" | "crop-pull"; from: Mark; x: number; y: number; grip?: Grip; began: boolean };
  let act: Act | null = null, frame = 0;
  /** the picture without its marks, while you drag one */
  let base: { c: HTMLCanvasElement; lay: ReturnType<typeof layoutShot> } | null = null;
  const pic = (e: MouseEvent) => ({ x: (e.clientX - imgView.x) / imgView.w * current!.w, y: (e.clientY - imgView.y) / imgView.h * current!.h });
  const near = (css: number) => css * current!.w / imgView.w;

  const live = (draft?: Mark) => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      if (!image || !current) return;
      if (draft?.t === "cover" || picked()?.t === "cover") { if (!draft) paint(); renderOver(draft); return; }
      if (!base) { const c = document.createElement("canvas"); base = { c, lay: drawStudio(c, image, current.w, current.h, { ...opts, marks: [], scale: 1 }) }; }
      const ctx = canvas.getContext("2d")!;
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(base.c, 0, 0);
      drawMarks(ctx, base.lay, { ...opts, marks: draft ? [...marks, draft] : marks });
      if (draft) renderOver({ ...draft, id: "" }); else renderOver();
    });
  };

  board.addEventListener("pointerdown", (e) => {
    if (!current || !image || e.button || (e.target as HTMLElement).id === "type") return;
    if (typing) { e.preventDefault(); typed(); return; }
    const p = pic(e), u = U(), grab = (m: Mark) => gripsOf(m, u).find((g) => Math.hypot(g.x - p.x, g.y - p.y) <= near(10))?.g;
    const start = (kind: Act["kind"], from: Mark, grip?: Grip) => { act = { kind, from, x: p.x, y: p.y, grip, began: false }; board.setPointerCapture(e.pointerId); };
    if (cropping) {
      const m = asMark(cropping), g = grab(m), whole = m.w >= current.w && m.h >= current.h;
      if (g) start("crop-pull", m, g);
      else if (!whole && hit(m, p.x, p.y, u, 0, true)) start("crop-move", m);
      else start("crop-draw", { ...m, x: p.x, y: p.y, w: 0, h: 0 });
      return;
    }
    const cur = picked(), g = cur && grab(cur);
    if (cur && g) { start("pull", cur, g); return; }
    const found = [...things()].reverse().find((m) => hit(m, p.x, p.y, u, near(5), m.id === sel));
    if (found) { sel = found.id; start("move", found); paint(); return; }
    const m: Mark = { id: newId(), t: tool as Mark["t"], x: p.x, y: p.y, w: 0, h: 0, color: inks[tool === "hi" ? "hi" : "mark"], size };
    if (tool === "text") { e.preventDefault(); const f = fontOf(m, u); type({ ...m, y: p.y - f * 0.62, text: "" }, true); return; }
    if (tool === "num") { pushUndo(); marks = [...marks, m]; sel = m.id; start("move", m); act!.began = true; paint(); return; }
    if (tool === "pen") m.pts = [p.x, p.y];
    start("draw", m);
  });

  /** what the drag has come to so far */
  let draft: Mark | null = null;
  board.addEventListener("pointermove", (e) => {
    if (!act || !current) return;
    const p = pic(e), dx = p.x - act.x, dy = p.y - act.y, { w: W, h: H } = current;
    if (!act.began && Math.hypot(dx, dy) < near(4)) return;
    if (!act.began) { act.began = true; if (act.kind === "move" || act.kind === "pull") pushUndo(); }
    if (act.kind.startsWith("crop")) {
      const cx = Math.max(0, Math.min(W, p.x)), cy = Math.max(0, Math.min(H, p.y));
      let r: Rect = act.from;
      if (act.kind === "crop-move") r = { ...r, x: Math.max(0, Math.min(W - r.w, r.x + dx)), y: Math.max(0, Math.min(H - r.h, r.y + dy)) };
      else if (act.kind === "crop-pull") r = pulled(act.from, act.grip!, cx, cy);
      else { const ax = Math.max(0, Math.min(W, act.x)), ay = Math.max(0, Math.min(H, act.y)); r = { x: Math.min(ax, cx), y: Math.min(ay, cy), w: Math.abs(cx - ax), h: Math.abs(cy - ay) }; }
      const x = Math.round(r.x), y = Math.round(r.y);
      cropping = { x, y, w: Math.max(8, Math.min(W - x, Math.round(r.w))), h: Math.max(8, Math.min(H - y, Math.round(r.h))) };
      cropping.x = Math.min(cropping.x, W - cropping.w); cropping.y = Math.min(cropping.y, H - cropping.h);
      renderOver();
      return;
    }
    if (act.kind === "move") { put(moved(act.from, dx, dy)); live(); return; }
    if (act.kind === "pull") { put(pulled(act.from, act.grip!, p.x, p.y)); live(); return; }
    const m = act.from;
    if (m.t === "pen") {
      const pts = m.pts!, n = pts.length;
      if (Math.hypot(p.x - pts[n - 2], p.y - pts[n - 1]) >= near(2)) pts.push(p.x, p.y);
      const xs = pts.filter((_, i) => !(i % 2)), ys = pts.filter((_, i) => i % 2), x = xs.reduce((a, b) => Math.min(a, b)), y = ys.reduce((a, b) => Math.min(a, b));
      draft = { ...m, x, y, w: xs.reduce((a, b) => Math.max(a, b)) - x, h: ys.reduce((a, b) => Math.max(a, b)) - y };
    } else {
      const s = e.shiftKey ? straight(m.t, dx, dy) : { w: dx, h: dy };
      draft = m.t === "arrow" ? { ...m, ...s } : { ...m, x: Math.min(act.x, act.x + s.w), y: Math.min(act.y, act.y + s.h), w: Math.abs(s.w), h: Math.abs(s.h) };
    }
    live(draft);
  });

  const end = (keep: boolean) => (e: PointerEvent) => {
    if (!act || !current) return;
    const a = act, d = draft;
    act = null; draft = null; base = null;
    cancelAnimationFrame(frame);
    if (a.kind === "draw" && keep) {
      if (!d) { const p = pic(e); sel = [...things()].reverse().find((m) => hit(m, p.x, p.y, U(), near(5), true))?.id ?? ""; } // just a click: pick up what's there
      else if (d.t === "cover") {
        const box = clampBox({ x: d.x / current.w, y: d.y / current.h, w: d.w / current.w, h: d.h / current.h });
        if (box.w > 0 && box.h > 0) { pushUndo(); redacts = [...redacts, { id: d.id, box, on: true, label: "Covered by hand", manual: true }]; sel = d.id; }
      } else { pushUndo(); marks = [...marks, d]; sel = d.id; }
    }
    paint();
    if (d?.t === "cover" || picked()?.t === "cover") renderSide();
  };
  board.addEventListener("pointerup", end(true));
  board.addEventListener("pointercancel", end(false));
  board.addEventListener("dblclick", (e) => {
    if (!current || cropping || typing) return;
    const p = pic(e), m = [...marks].reverse().find((x) => x.t === "text" && hit(x, p.x, p.y, U(), near(5), true));
    if (m) type(m, false);
  });
}

function wireKeys() {
  document.addEventListener("keydown", (e) => {
    const el = e.target as HTMLElement;
    if (!image || el.id === "type" || el.matches("input:not([type=checkbox])")) return;
    // (a keyboard for another alphabet: the key in that place)
    const k = /^[a-z]$/i.test(e.key) || e.key.length > 1 ? e.key.toLowerCase() : e.code.startsWith("Key") ? e.code.slice(3).toLowerCase() : e.key;
    if (e.ctrlKey && !e.altKey) {
      if (k === "z") { if (e.shiftKey) step(redo, undo); else step(undo, redo); }
      else if (k === "y") step(redo, undo);
      else if (k === "c") void copyPng($("#copy"));
      else if (k === "s") void savePng();
      else return;
      e.preventDefault();
      return;
    }
    if (e.altKey || e.metaKey) return;
    const m = picked(), way = { arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1] }[k];
    if ((k === "delete" || k === "backspace") && m) drop();
    else if (k === "escape") { if (cropping) { cropping = null; tool = "arrow"; } sel = ""; paint(); }
    else if (k === "enter" && cropping && !el.closest("button")) settle();
    else if (way && m) { if (!e.repeat) pushUndo(); const n = e.shiftKey ? 10 : 1; put(moved(m, way[0] * n, way[1] * n)); paint(); }
    else { const t = TOOLS.find((x) => x.key.toLowerCase() === k); if (!t) return; take(t.id); }
    e.preventDefault();
  });
}

async function bootPreview() {
  const { demoCaptures, demoOcr } = await import("../dev/studio-preview");
  const demo = await demoCaptures();
  captures = demo.list;
  thumbs = demo.thumbs;
  loading = false;
  reads = [demoOcr(new URLSearchParams(location.search).get("view") ?? "backdrop")];
  renderTray();
  const view = new URLSearchParams(location.search).get("view") ?? "backdrop";
  const pick = view === "tray" ? captures[0]?.id : view === "redact" ? captures.find((c) => c.app === "terminal")?.id ?? captures[0]?.id : captures[0]?.id;
  if (pick) await openCapture(pick);
  if (view === "redact") {
    await autoRedact();
  } else if (view === "backdrop") {
    opts.frame = true;
    paint();
    renderSide();
  } else {
    paint();
    renderSide();
    document.body.classList.add("tray-demo");
    const first = listEl.querySelector<HTMLElement>(".shot");
    first?.classList.add("on");
  }
}

$("#close").onclick = () => win?.close();
$("#min").onclick = () => win?.minimize();
window.addEventListener("resize", (): void => { typed(); paint(); });
wireDrop();
wireCanvas();
wireKeys();
if (!preview) recallLook();
renderTools();
renderSide();
// (no wallpaper, just a colour: then there's no such choice)
if (!preview) void invoke<ArrayBuffer>("studio_wallpaper").then((b) => load(new Blob([b]))).then((img) => { wallpaper = img; paint(); renderSide(); }, () => {
  if (opts.backdrop === "wallpaper") { opts.backdrop = "paper"; paint(); renderSide(); }
});

if (preview) void bootPreview();
else {
  void refresh(new URLSearchParams(location.hash.slice(1)).get("id") ?? undefined);
  void listen<string>("studio-open", (e) => void refresh(e.payload));
}
