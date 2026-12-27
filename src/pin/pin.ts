// A pinned image: a snip or a dropped picture that floats above every window (src-tauri/src/pin.rs).
// Drag to move · scroll to resize · Ctrl+scroll for see-through · double-click or Esc to close.
import "./pin.css";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, PhysicalPosition, PhysicalSize } from "@tauri-apps/api/window";
import { icon } from "../shared/icons";
import { magneticSnapRect, type SnapRect } from "../shared/polish";

const win = getCurrentWindow();
const img = document.getElementById("img") as HTMLImageElement;
const hint = document.getElementById("hint")!;
document.getElementById("save")!.innerHTML = icon("download");
document.getElementById("close")!.innerHTML = icon("x");

let hintTimer = 0;
function flash(text: string) {
  hint.textContent = text;
  hint.classList.add("show");
  clearTimeout(hintTimer);
  hintTimer = window.setTimeout(() => hint.classList.remove("show"), 1100);
}

const close = () => win.close();
document.getElementById("close")!.onclick = close;
document.getElementById("save")!.onclick = () => {
  const btn = document.getElementById("save") as HTMLButtonElement;
  const prev = btn.innerHTML;
  const w = Math.ceil(btn.getBoundingClientRect().width);
  btn.style.minWidth = `${w}px`;
  btn.disabled = true;
  invoke<string>("pin_save").then(() => {
    btn.textContent = "✓ Saved";
    flash("Saved to Pictures › Deskbud");
    window.setTimeout(() => { btn.innerHTML = prev; btn.disabled = false; btn.style.minWidth = ""; }, 900);
  }, () => {
    btn.innerHTML = prev; btn.disabled = false; btn.style.minWidth = "";
    flash("Couldn't save it");
  });
};
document.addEventListener("keydown", (e) => { if (e.key === "Escape") close(); });
img.addEventListener("dblclick", close);
document.addEventListener("contextmenu", (e) => e.preventDefault());

type Monitor = { bounds: SnapRect; work: SnapRect };
/** Offset from the cursor to the window origin, both in physical pixels. */
let drag: { dx: number; dy: number } | null = null;
let dragGen = 0;
let held = false;
let moving = false;
let queued = false;
/** this press moved it: a plain click must not snap it anywhere */
let moved = false;

async function snapPlace(x: number, y: number) {
  const size = await win.innerSize();
  const mons = await invoke<Monitor[]>("get_monitors").catch(() => [] as Monitor[]);
  const bars = await invoke<SnapRect[]>("get_taskbars").catch(() => [] as SnapRect[]);
  const cx = x + size.width / 2, cy = y + size.height / 2;
  const mon = mons.find((m) => cx >= m.bounds.x && cx < m.bounds.x + m.bounds.w && cy >= m.bounds.y && cy < m.bounds.y + m.bounds.h)
    ?? mons[0]
    ?? { bounds: { x: 0, y: 0, w: 1920, h: 1080 }, work: { x: 0, y: 0, w: 1920, h: 1040 } };
  return magneticSnapRect({ x, y, w: size.width, h: size.height }, mon.work, bars);
}

img.addEventListener("pointerdown", async (e) => {
  if (e.button !== 0) return; // (a pointerdown has no click count: its detail is always 0)
  img.setPointerCapture(e.pointerId);
  held = true;
  moved = false;
  const gen = ++dragGen;
  // Win32 cursor + outerPosition are physical pixels, so mixed-DPI screens stay 1:1 with the mouse
  const [pos, cursor] = await Promise.all([win.outerPosition(), invoke<[number, number]>("get_cursor")]);
  // a quick click can release before this returns: don't start a drag with no button held
  if (gen !== dragGen || !held) return;
  drag = { dx: cursor[0] - pos.x, dy: cursor[1] - pos.y };
});
const follow = async () => {
  if (!drag || !held) return;
  if (moving) { queued = true; return; }
  moving = true;
  const gen = dragGen;
  try {
    const cursor = await invoke<[number, number]>("get_cursor");
    if (!drag || !held || gen !== dragGen) return;
    const next = await snapPlace(cursor[0] - drag.dx, cursor[1] - drag.dy);
    if (!drag || !held || gen !== dragGen) return;
    await win.setPosition(new PhysicalPosition(Math.round(next.x), Math.round(next.y)));
  } finally {
    moving = false;
    if (queued && drag && held) { queued = false; void follow(); }
    else queued = false;
  }
};
img.addEventListener("pointermove", (e) => {
  if (!drag) return;
  if (e.buttons === 0) { held = false; drag = null; return; }
  moved = true;
  void follow();
});
const endDrag = () => {
  if (!held && !drag) return; // lostpointercapture follows every pointerup
  held = false; dragGen++; drag = null; queued = false;
};
/** Letting go: a last move, so a fast drag ends where the mouse did and not a step behind. */
const drop = async () => {
  const d = moved ? drag : null;
  endDrag();
  if (!d) return;
  const gen = dragGen;
  const cursor = await invoke<[number, number]>("get_cursor");
  const next = await snapPlace(cursor[0] - d.dx, cursor[1] - d.dy);
  if (gen === dragGen) await win.setPosition(new PhysicalPosition(Math.round(next.x), Math.round(next.y)));
};
img.addEventListener("pointerup", () => void drop());
img.addEventListener("pointercancel", endDrag);
img.addEventListener("lostpointercapture", endDrag);

// scroll: resize around the image's shape · Ctrl+scroll: see-through
let opacity = 1;
let busy = false;
document.addEventListener("wheel", async (e) => {
  e.preventDefault();
  const up = e.deltaY < 0;
  if (e.ctrlKey) {
    opacity = Math.min(1, Math.max(0.2, opacity + (up ? 0.1 : -0.1)));
    img.style.opacity = String(opacity);
    flash(`${Math.round(opacity * 100)}%`);
    return;
  }
  if (busy || !img.naturalWidth) return;
  busy = true;
  try {
    const s = await win.innerSize();
    const k = up ? 1.1 : 1 / 1.1;
    const w = Math.max(48, Math.round(s.width * k));
    const h = Math.max(48, Math.round(w * (img.naturalHeight / img.naturalWidth)));
    await win.setSize(new PhysicalSize(w, h));
    flash(`${Math.round((w / img.naturalWidth) * 100)}%`);
  } finally { busy = false; }
}, { passive: false });

invoke<ArrayBuffer>("pin_data").then((bytes) => {
  img.src = URL.createObjectURL(new Blob([bytes]));
}, () => close());
