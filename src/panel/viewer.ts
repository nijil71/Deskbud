// One thing at a time, over the page: a picture (the day's comic, the agents' card) shown whole, fitted
// to the window, or the standup notes. Esc, the cross and a click outside close it.
// (Toasts and tooltips are drawn under a modal dialog, so what happened is said in its own footer.)
import { invoke } from "@tauri-apps/api/core";
import { icon } from "../shared/icons";
import { copySwap, flashCopied, shake } from "./micro-ui";
import { flashBtn } from "./polish-ui";

/** Close whatever is open (the page under it is about to change). */
export const closeSheet = () => document.querySelector<HTMLDialogElement>("dialog.sheet")?.close();

export function openSheet(title: string, body: string, foot: string): HTMLDialogElement {
  closeSheet();
  const d = document.createElement("dialog");
  d.className = "sheet";
  d.setAttribute("aria-label", title);
  d.innerHTML = `
    <div class="sheet-in">
      <header class="sheet-h"><h2></h2><button type="button" class="mini sheet-x" aria-label="Close">${icon("x")}</button></header>
      ${body}
      <footer class="sheet-f">${foot}</footer>
    </div>`;
  d.querySelector("h2")!.textContent = title;
  d.addEventListener("keydown", (e) => { if (e.key === "Escape") e.stopPropagation(); }); // (Esc on the page closes the panel)
  d.addEventListener("pointerdown", (e) => { if (e.target === d) d.close(); });
  d.querySelector<HTMLElement>(".sheet-x")!.onclick = () => d.close();
  d.addEventListener("close", () => d.remove());
  document.body.appendChild(d);
  d.showModal();
  return d;
}

export interface PictureOpts {
  title: string;
  svg: string;
  png: (svg: string) => Promise<Uint8Array>;
  /** writes it and says where it went, or "" if you changed your mind */
  save: (bytes: Uint8Array) => Promise<string>;
  /** other ways it can look: [id, label], the one it has now, and drawing it another way */
  looks?: { all: [string, string][]; now: string; pick: (id: string) => Promise<string> };
}

export function openPicture(o: PictureOpts) {
  let svg = o.svg, saved = "";
  const looks = o.looks;
  const d = openSheet(o.title, `<div class="sheet-pic"></div>`, `
    ${looks ? `<span class="seg" role="radiogroup" aria-label="Background">${looks.all.map(([id, label]) => `<button type="button" class="segb" data-look="${id}" role="radio">${label}</button>`).join("")}</span>` : ""}
    <span class="sheet-say" role="status"></span>
    <button type="button" class="btn" data-save>${icon("download")} Save</button>
    <button type="button" class="btn primary" data-copy>${copySwap()} Copy picture</button>`);
  const pic = d.querySelector<HTMLElement>(".sheet-pic")!, say = d.querySelector<HTMLElement>(".sheet-say")!;
  const draw = () => {
    pic.innerHTML = svg;
    const el = pic.querySelector("svg")!, [, , w, h] = (el.getAttribute("viewBox") ?? "0 0 1 1").split(" ").map(Number);
    pic.style.setProperty("--w", String(w));
    pic.style.setProperty("--h", String(h));
    el.setAttribute("role", "img");
    el.setAttribute("aria-label", o.title);
  };
  const mark = (now: string) => d.querySelectorAll<HTMLElement>("[data-look]").forEach((b) => {
    b.classList.toggle("on", b.dataset.look === now);
    b.setAttribute("aria-checked", String(b.dataset.look === now));
  });
  draw();
  if (looks) {
    mark(looks.now);
    d.querySelectorAll<HTMLElement>("[data-look]").forEach((b) => (b.onclick = async () => { svg = await looks.pick(b.dataset.look!); mark(b.dataset.look!); draw(); }));
  }
  const copy = d.querySelector<HTMLButtonElement>("[data-copy]")!, save = d.querySelector<HTMLButtonElement>("[data-save]")!;
  copy.onclick = async () => {
    try {
      if (!(await invoke<boolean>("clip_set_png", { bytes: Array.from(await o.png(svg)) }))) throw new Error("clipboard");
      flashCopied(copy);
      say.textContent = "Copied. Paste it anywhere.";
    } catch { shake(copy); say.textContent = "Couldn't copy it. Try again."; }
  };
  save.onclick = async () => {
    try {
      let path = "";
      await flashBtn(save, async () => { path = await o.save(await o.png(svg)); if (!path) throw null; });
      saved = path;
      say.innerHTML = `<button type="button" class="link">Show in folder</button>`;
      say.querySelector("button")!.onclick = () => void invoke("reveal_file", { path: saved });
    } catch (e) { say.textContent = e === null ? "" : "Couldn't save it."; }
  };
  copy.focus({ preventScroll: true });
}

export function openNotes(title: string, text: string) {
  const d = openSheet(title, `<textarea class="sheet-text" id="sup" spellcheck="false"></textarea>`, `
    <span class="sheet-say" role="status"></span>
    <button type="button" class="btn primary" data-copy>${copySwap()} Copy</button>`);
  const box = d.querySelector("textarea")!, say = d.querySelector<HTMLElement>(".sheet-say")!, copy = d.querySelector<HTMLButtonElement>("[data-copy]")!;
  box.value = text;
  box.setAttribute("aria-label", title);
  box.rows = Math.min(16, Math.max(6, text.split("\n").length + 1));
  copy.onclick = () => void invoke("clip_set", { text: box.value }).then(
    () => { flashCopied(copy); say.textContent = "Copied. Paste it in your standup."; },
    () => { shake(copy); say.textContent = "Another app is using the clipboard. Try again."; });
  copy.focus({ preventScroll: true });
}
