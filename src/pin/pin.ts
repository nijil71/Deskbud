// A pinned image: a snip or a dropped picture that floats above every window (src-tauri/src/pin.rs).
// Drag to move · scroll to resize · Ctrl+scroll for see-through · double-click or Esc to close.
import "./pin.css";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, PhysicalSize } from "@tauri-apps/api/window";
import { icon } from "../shared/icons";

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
document.getElementById("save")!.onclick = () =>
  invoke<string>("pin_save").then(() => flash("Saved to Pictures › Deskbud"), () => flash("Couldn't save it"));
document.addEventListener("keydown", (e) => { if (e.key === "Escape") close(); });
img.addEventListener("dblclick", close);
img.addEventListener("mousedown", (e) => { if (e.button === 0 && e.detail === 1) win.startDragging(); });
document.addEventListener("contextmenu", (e) => e.preventDefault());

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
