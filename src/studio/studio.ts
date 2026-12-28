// Capture Studio: recent snips, backdrop styling, OCR auto-redact. All local.
import "./studio.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { icon } from "../shared/icons";
import {
  coversForLine, dragToNorm, exportScale, findSecretsInLines, inflateBox, joinCovers, layoutShot, smartName,
  type Aspect, type Box, type CaptureMeta, type OcrWord, type Pad, type Radius, type Shadow,
} from "../services/capture";
import { BACKDROPS, evenTrim, huesOf, luma, type BackdropId, type Trim } from "./backdrops";
import { drawStudio, paintBackdrop, type DrawOpts, type RedactStyle } from "./draw";

interface OcrLine { text: string; words: OcrWord[] }
interface Redact { id: string; box: Box; on: boolean; label: string; manual?: boolean }

const preview = new URLSearchParams(location.search).get("preview") === "1";
const win = preview ? null : getCurrentWindow();
const $ = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector(s) as T;
const canvas = $<HTMLCanvasElement>("#view");
const empty = $("#empty");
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
let undo: Redact[][] = [];
let imgView = { x: 0, y: 0, w: 0, h: 0 };
let drag: { x: number; y: number } | null = null;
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
  backdrop: "glow", color: "#f4b183", pad: "m", radius: 16, shadow: "soft", aspect: "auto", frame: false,
  redacts: [], redactStyle: "ink", look: null, behind: null, trim: null, scale: 1,
};
/** "Even edges" is on, and what it would do to this picture (null: nothing) */
let even = true;
let canEven: Trim | null = null;
/** your wallpaper, and a picture you chose for behind (that one only until the window closes) */
let wallpaper: HTMLImageElement | null = null;
let chosen: HTMLImageElement | null = null;

// The look you left is the look the next picture gets.
const LOOK = "deskbud.studio.look";
function keepLook() {
  const { backdrop, color, pad, radius, shadow, aspect, frame } = opts;
  try { localStorage.setItem(LOOK, JSON.stringify({ backdrop, color, pad, radius, shadow, aspect, frame, even })); } catch { /* (then it's the usual one next time) */ }
}
function recallLook() {
  try {
    const l = JSON.parse(localStorage.getItem(LOOK) ?? "{}");
    const one = <T>(v: T, of: readonly T[], or: T) => (of.includes(v) ? v : or);
    // (the picture you chose isn't kept)
    opts.backdrop = one<BackdropId>(l.backdrop, BACKDROPS.flatMap((g) => g.items.map((i) => i.id)).filter((i) => i !== "picture"), "glow");
    opts.color = /^#[0-9a-f]{6}$/i.test(l.color) ? l.color : opts.color;
    opts.pad = one<Pad>(l.pad, ["none", "s", "m", "l"], "m");
    opts.radius = one<Radius>(l.radius, [0, 10, 16, 24], 16);
    opts.shadow = one<Shadow>(l.shadow, ["none", "soft", "deep"], "soft");
    opts.aspect = one<Aspect>(l.aspect, ["auto", "16:9", "4:3", "1:1", "4:5"], "auto");
    opts.frame = l.frame === true;
    even = l.even !== false;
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
      <p class="hint">Finds passwords, keys, emails and phone numbers. Or drag on the picture to cover anything yourself.</p>
      <p class="hint say" id="say-redact" role="status" ${told.redact ? "" : "hidden"}>${esc(told.redact)}</p>
      ${redacts.length ? `<div class="hits" role="group" aria-label="Covered">${redacts.map((r) =>
        `<label class="hit"><input type="checkbox" data-rid="${r.id}" ${r.on ? "checked" : ""}><span title="${esc(r.label)}">${esc(r.label)}</span></label>`).join("")}</div>
      <div class="set"><span id="l-rs">Cover with</span><div class="pills" role="group" aria-labelledby="l-rs">
        <button type="button" class="pill${opts.redactStyle === "ink" ? " on" : ""}" data-rs="ink" aria-pressed="${opts.redactStyle === "ink"}">Solid</button>
        <button type="button" class="pill${opts.redactStyle === "pixel" ? " on" : ""}" data-rs="pixel" aria-pressed="${opts.redactStyle === "pixel"}" title="Solid hides better">Pixels</button></div></div>` : ""}
      ${redacts.length || undo.length ? `<div class="links"><button id="undo" ${undo.length ? "" : "disabled"}>Undo</button><button id="clear" ${redacts.length ? "" : "disabled"}>Uncover all</button></div>` : ""}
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
  const back = $("#undo"), clear = $("#clear");
  if (back) back.onclick = () => { const prev = undo.pop(); if (prev) { redacts = prev; paint(); renderSide(); } };
  if (clear) clear.onclick = () => { pushUndo(); redacts = []; told.redact = ""; paint(); renderSide(); };
  $("#copy").onclick = () => void copyPng($("#copy"));
  $("#save").onclick = () => void savePng();
  side.querySelectorAll<HTMLInputElement>("[data-rid]").forEach((c) => c.onchange = () => {
    const r = redacts.find((x) => x.id === c.dataset.rid);
    if (r) { r.on = c.checked; paint(); renderSide(); }
  });
}

function pushUndo() { undo.push(redacts.map((r) => ({ ...r, box: { ...r.box } }))); }

function paint() {
  if (!image || !current) {
    canvas.hidden = true;
    empty.hidden = false;
    return;
  }
  empty.hidden = true;
  canvas.hidden = false;
  opts.redacts = redacts;
  opts.trim = even ? canEven : null;
  opts.behind = opts.backdrop === "wallpaper" ? wallpaper : opts.backdrop === "picture" ? chosen : null;
  const lay = drawStudio(canvas, image, current.w, current.h, { ...opts, scale: 1 });
  const rect = canvas.getBoundingClientRect();
  const sx = rect.width / lay.canvasW;
  const sy = rect.height / lay.canvasH;
  imgView = { x: rect.left + lay.imgX * sx, y: rect.top + lay.imgY * sy, w: lay.imgW * sx, h: lay.imgH * sy };
}

function renderTray() {
  listEl.innerHTML = captures.map((c) => `
    <div class="shot${current?.id === c.id ? " on" : ""}" data-id="${esc(c.id)}" tabindex="0" role="button" aria-label="${esc(`${appName(c)}, ${taken(c)}`)}" title="${esc(c.name)}">
      <img alt="" src="${thumbs.get(c.id) ?? ""}">
      <div class="meta">
        <div class="name">${esc(appName(c))}</div>
        <div class="dim">${esc(taken(c))}</div>
        <div class="acts">
          <button class="mini copy" data-act="copy" title="Copy">${copySwap()}</button>
          <button class="mini" data-act="pin" title="Keep it on top of other windows">${icon("monitor")}</button>
          <button class="mini" data-act="reveal" title="Save the original to Downloads">${icon("folder")}</button>
          <button class="mini" data-act="del" title="Delete">${icon("trash")}</button>
        </div>
      </div>
    </div>`).join("") || `<p class="hint">Snips you take from his menu show up here.</p>`;
  if (captures.length > 1) {
    listEl.insertAdjacentHTML("beforeend", `<button class="btn all" id="all">Delete all</button>`);
    const b = $<HTMLButtonElement>("#all");
    b.onclick = async () => {
      if (!b.dataset.sure) { b.dataset.sure = "1"; b.textContent = `Delete all ${captures.length}?`; setTimeout(() => { if (b.isConnected) { delete b.dataset.sure; b.textContent = "Delete all"; } }, 3000); return; }
      if (!preview) await invoke("capture_clear").catch(() => {});
      captures = []; thumbs.forEach((u) => URL.revokeObjectURL(u)); thumbs.clear();
      turn++; current = null; image = null; opts.look = null; canEven = null; redacts = []; undo = []; told = { redact: "", out: "" };
      renderTray(); renderSide(); paint();
    };
  }

  listEl.querySelectorAll<HTMLElement>(".shot").forEach((row) => {
    const id = row.dataset.id!;
    row.onclick = (e) => {
      const act = (e.target as HTMLElement).closest<HTMLElement>("[data-act]")?.dataset.act;
      if (act) { e.stopPropagation(); void trayAct(id, act, e.target as HTMLElement); return; }
      void openCapture(id);
    };
    row.onkeydown = (e) => { if (e.target === row && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); void openCapture(id); } };
  });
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
    const row = listEl.querySelector<HTMLElement>(`.shot[data-id="${id}"]`);
    if (row && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
      const h = row.getBoundingClientRect().height;
      row.style.height = `${h}px`;
      row.classList.add("collapsing");
      await new Promise((r) => requestAnimationFrame(() => { row.style.height = "0"; row.style.opacity = "0"; row.style.margin = "0"; row.style.padding = "0"; setTimeout(r, 200); }));
    }
    if (!preview) await invoke("capture_delete", { id }).catch(() => {});
    captures = captures.filter((c) => c.id !== id);
    thumbs.delete(id);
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
  image = img;
  readShot(img);
  current = { ...meta, w: img.naturalWidth, h: img.naturalHeight };
  redacts = [];
  undo = [];
  told = { redact: "", out: "" };
  if (!preview) reads = [];
  renderTray();
  renderSide();
  paint();
}

async function refresh(select?: string) {
  if (preview) return;
  captures = await invoke<CaptureMeta[]>("capture_list");
  for (const c of captures) {
    if (thumbs.has(c.id)) continue;
    try {
      const blob = await loadBytes(c.id);
      thumbs.set(c.id, URL.createObjectURL(blob));
    } catch { /* missing file */ }
  }
  renderTray();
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

async function autoRedact() {
  if (!current) return;
  const my = turn;
  if (!preview) {
    say("redact", "Reading the picture…");
    try {
      const got = await invoke<OcrLine[][]>("ocr_boxes", { id: current.id });
      if (my !== turn) return; // that was for the picture you had open before
      reads = got;
    } catch (e) {
      if (my === turn) say("redact", `${why(e)}. Nothing new is covered.`);
      return;
    }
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
  document.addEventListener("drop", (e) => { e.preventDefault(); void take(e.dataTransfer?.files ?? null); });
  document.addEventListener("paste", (e) => {
    const item = [...(e.clipboardData?.items ?? [])].find((i) => i.type.startsWith("image/"));
    const file = item?.getAsFile();
    if (file) void addBlob(file, "paste").catch((e) => say("out", why(e)));
  });
}

function wireCanvas() {
  canvas.addEventListener("pointerdown", (e) => {
    if (!current) return;
    canvas.setPointerCapture(e.pointerId);
    drag = { x: e.clientX, y: e.clientY };
  });
  // what you're about to cover, while you drag
  const mark = document.createElement("div");
  mark.className = "mark"; mark.hidden = true;
  $("#stage").appendChild(mark);
  canvas.addEventListener("pointermove", (e) => {
    if (!drag) return;
    const s = $("#stage").getBoundingClientRect(), v = imgView;
    const cx = (x: number) => Math.min(v.x + v.w, Math.max(v.x, x)), cy = (y: number) => Math.min(v.y + v.h, Math.max(v.y, y));
    const x0 = cx(Math.min(drag.x, e.clientX)), x1 = cx(Math.max(drag.x, e.clientX)), y0 = cy(Math.min(drag.y, e.clientY)), y1 = cy(Math.max(drag.y, e.clientY));
    Object.assign(mark.style, { left: `${x0 - s.left}px`, top: `${y0 - s.top}px`, width: `${x1 - x0}px`, height: `${y1 - y0}px` });
    mark.hidden = false;
  });
  canvas.addEventListener("pointercancel", () => { drag = null; mark.hidden = true; });
  canvas.addEventListener("pointerup", (e) => {
    mark.hidden = true;
    if (!drag || !current) { drag = null; return; }
    const box = dragToNorm(drag.x, drag.y, e.clientX, e.clientY, imgView);
    drag = null;
    if (!box) return;
    pushUndo();
    redacts.push({ id: `m${Date.now()}`, box, on: true, label: "Covered by hand", manual: true });
    paint();
    renderSide();
  });
}

async function bootPreview() {
  const { demoCaptures, demoOcr } = await import("../dev/studio-preview");
  const demo = await demoCaptures();
  captures = demo.list;
  thumbs = demo.thumbs;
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
window.addEventListener("resize", () => paint());
wireDrop();
wireCanvas();
if (!preview) recallLook();
renderSide();
// (no wallpaper, just a colour: then there's no such choice)
if (!preview) void invoke<ArrayBuffer>("studio_wallpaper").then((b) => load(new Blob([b]))).then((img) => { wallpaper = img; paint(); renderSide(); }, () => {
  if (opts.backdrop === "wallpaper") { opts.backdrop = "glow"; paint(); renderSide(); }
});

if (preview) void bootPreview();
else {
  void refresh(new URLSearchParams(location.hash.slice(1)).get("id") ?? undefined);
  void listen<string>("studio-open", (e) => void refresh(e.payload));
}
