// Organise: what the tidy did. The tidy runs on its own (organize.rs: rules first,
// then the AI step in organize_ai.rs); this window only shows it, live while it runs: where each
// file went, what was renamed, what stayed and why. Stop halts it; Undo puts the whole tidy back.
import "./organize.css";
import { emit, listen } from "@tauri-apps/api/event";
import { icon } from "../shared/icons";

interface Done { name: string; folder: string; renamed: string | null; why: string; by: "rule" | "ai" | "kind" }
interface Skip { name: string; why: string }
interface Report {
  id: number; dir: string; stage: "running" | "done" | "stopped" | "undone";
  total: number; looked: number; note: string;
  done: Done[]; left: Skip[]; skipped: Skip[]; failed: Skip[];
}

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const main = $("main"), foot = $("foot");
/** a small tidy shows every file straight away; a big one starts folded */
const OPEN_UP_TO = 15;
/** organize.rs's reason for a file the memory skipped */
const SKIPPED_UNSURE = "I wasn't sure last time either";

let rep: Report | null = null;
const opened = new Map<string, boolean>();

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}
const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
const folderName = (dir: string) => dir.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || dir;
/** "Work\Dashboards" → "Work › Dashboards" */
const nice = (f: string) => f.replace(/\\/g, " › ");
const base = () => rep!.dir.replace(/[\\/]+$/, "");

function draw() {
  if (!rep) return;
  const r = rep;
  const top = main.scrollTop;
  $("title").textContent = r.stage === "running" ? `Tidying ${folderName(r.dir)}` : `What I tidied in ${folderName(r.dir)}`;
  $("where").textContent = r.dir;
  main.replaceChildren();
  main.classList.toggle("undone", r.stage === "undone");

  const moved = r.done.filter((d) => d.folder);
  const renamed = r.done.filter((d) => d.renamed);
  main.append(status(r, moved.length, renamed.length));

  const groups = new Map<string, Done[]>();
  for (const d of moved) (groups.get(d.folder) ?? groups.set(d.folder, []).get(d.folder)!).push(d);
  const order = [...groups.keys()].sort((a, b) => groups.get(b)!.length - groups.get(a)!.length);
  for (const f of order) {
    if (!opened.has(f)) opened.set(f, moved.length <= OPEN_UP_TO);
    main.append(group(f, groups.get(f)!, r.stage !== "undone"));
  }

  const inPlace = r.done.filter((d) => !d.folder && d.renamed);
  if (inPlace.length) main.append(later(`Renamed where they are (${inPlace.length})`, "Their names said nothing, so I named them from what's inside.", inPlace.map((d) => `${d.name} → ${d.renamed}`), true));
  if (r.left.length) main.append(later(`Left where they were (${r.left.length})`, "I wasn't sure about these, so they stay. I won't ask about them again until they change.", r.left.map((s) => (s.why ? `${s.name} — ${s.why}` : s.name)), r.left.length <= OPEN_UP_TO));
  if (r.skipped.length) main.append(later(`Not touched (${r.skipped.length})`, "", r.skipped.map((s) => `${s.name} — ${s.why}`)));
  if (r.failed.length) main.append(later(`Couldn't move (${r.failed.length})`, "Open somewhere, or Windows said no.", r.failed.map((s) => `${s.name} — ${s.why}`), true, "err"));
  main.scrollTop = top;
  drawFoot(r, moved.length + renamed.length);
}

function status(r: Report, moved: number, renamed: number) {
  const box = el("section", `ai ${r.stage === "running" ? "files" : r.stage}`);
  const head = el("div", "ai-head");
  const spark = el("span", "ai-ico");
  spark.innerHTML = icon(r.stage === "undone" ? "refresh" : "sparkles");
  const txt = el("div", "ai-txt");
  const line = (t: string, sub = "") => {
    txt.append(el("b", "", t));
    if (sub) txt.append(el("span", "ai-sub", sub));
  };
  const did = [moved && `moved ${plural(moved, "file")}`, renamed && `renamed ${renamed}`].filter(Boolean).join(", ");
  switch (r.stage) {
    case "running": line(`Looked at ${r.looked} of ${r.total}${did ? `: ${did}` : ""}`, r.note || "Everything stays on this PC."); break;
    case "done": line(did ? `Done: ${did}` : "Done. Nothing needed moving.", r.left.length ? `${plural(r.left.length, "file")} I wasn't sure about stayed put. Nothing was sent anywhere.` : "Everything was done on this PC; nothing was sent anywhere."); break;
    case "stopped": line(`Stopped${did ? ` after I ${did}` : ""}`, "The files I didn't get to stay where they are."); break;
    case "undone": line("Put back", "Every file is back where it was, under its old name."); break;
  }
  head.append(spark, txt);
  if (r.stage === "running") head.append(btn("Stop", "small", () => emit("org:stop")));
  box.append(head);
  if (r.stage === "running") {
    const bar = el("div", "bar");
    const fill = el("i");
    fill.style.width = `${Math.max(3, (r.looked / Math.max(1, r.total)) * 100)}%`;
    bar.append(fill);
    box.append(bar);
  }
  return box;
}

function group(folder: string, files: Done[], live: boolean) {
  const box = el("section", "group");
  const head = el("div", "head plain");
  const title = el("div");
  const link = el("button", "dest-link") as HTMLButtonElement;
  link.innerHTML = icon("folder");
  link.append(el("span", "name", nice(folder)));
  link.title = `Open ${nice(folder)}`;
  link.disabled = !live;
  link.onclick = () => emit("org:show", { path: `${base()}\\${folder}` });
  title.append(link);
  const open = opened.get(folder) ?? false;
  const tog = el("button", "toggle") as HTMLButtonElement;
  tog.innerHTML = icon("chevR");
  tog.setAttribute("aria-expanded", String(open));
  tog.setAttribute("aria-label", `Show the files in ${nice(folder)}`);
  const right = el("div", "right");
  right.append(el("span", "count", plural(files.length, "file")), tog);
  head.append(title, right);
  box.append(head);
  const list = el("ul", "files");
  list.hidden = !open;
  for (const d of files) {
    const li = el("li", "row");
    const fn = el("span", "fn");
    if (d.renamed) {
      fn.append(el("s", "old", d.name), el("span", "arrow", " → "), el("span", "", d.renamed));
    } else fn.textContent = d.name;
    li.append(fn, el("span", "why", d.by === "ai" ? d.why : d.why || "by its kind"));
    list.append(li);
  }
  tog.onclick = () => {
    list.hidden = !list.hidden;
    opened.set(folder, !list.hidden);
    tog.setAttribute("aria-expanded", String(!list.hidden));
  };
  box.append(list);
  return box;
}

function later(summary: string, note: string, items: string[], open = false, cls = "") {
  const d = el("details", `later ${cls}`.trim());
  d.open = open;
  d.append(el("summary", "", summary));
  if (note) d.append(el("p", "muted", note));
  const ul = el("ul");
  for (const t of items) ul.append(el("li", "", t));
  d.append(ul);
  return d;
}

function btn(text: string, cls: string, fn: () => void) {
  const b = el("button", `btn ${cls}`.trim(), text) as HTMLButtonElement;
  b.onclick = fn;
  return b;
}

function drawFoot(r: Report, changed: number) {
  const list: HTMLElement[] = [el("span", "grow", r.stage === "running" ? "Nothing is deleted. You can undo it all." : r.stage === "undone" ? "" : "Nothing was deleted.")];
  if (r.stage === "running") list.push(btn("Stop", "", () => emit("org:stop")), btn("Hide", "primary", () => emit("org:close")));
  else {
    if (r.stage !== "undone" && changed) list.push(btn("Undo all", "", () => {
      foot.querySelectorAll("button").forEach((b) => (b.disabled = true));
      emit("org:undo", { id: r.id });
    }));
    // files the memory skipped (unsure last time): one press looks at them properly
    const skipped = r.left.filter((l) => l.why === SKIPPED_UNSURE).length;
    if (r.stage !== "undone" && skipped) list.push(btn(`Look at ${skipped} again`, "", () => {
      foot.querySelectorAll("button").forEach((b) => (b.disabled = true));
      emit("org:again");
    }));
    list.push(btn("Open folder", "", () => emit("org:show", { path: r.dir })), btn("Close", "primary", () => emit("org:close")));
  }
  foot.replaceChildren(...list);
  foot.hidden = false;
}

// redraws come in bursts while it runs: one per frame is plenty
let queued = false;
const ready = [
  listen<Report>("org:report", (e) => {
    if (rep?.id !== e.payload.id) opened.clear();
    rep = e.payload;
    if (!queued) {
      queued = true;
      requestAnimationFrame(() => {
        queued = false;
        draw();
      });
    }
  }),
];

addEventListener("keydown", (e) => {
  if (e.key === "Escape") emit("org:close");
});

// ask for the report only once the listener is in place, or it can arrive first and be lost
Promise.all(ready).then(() => emit("org:hello"));
