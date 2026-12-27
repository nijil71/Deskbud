// DOM wiring for the polish pass: scroll-edge fades, inline button status, undo toasts,
// patient field validation, and directional view slides.
import {
  FADE_PX, SLIDE_MS, SLIDE_PX, UNDO_MS,
  patientBlur, patientIdle, patientInput, scrollFade, type PatientField, type SlideDir,
} from "../shared/polish";
import { reducedMotion } from "./micro-ui";

export function bindScrollFade(el: HTMLElement | null | undefined) {
  if (!el) return () => {};
  el.classList.add("fade-scroll");
  const paint = () => {
    const fade = scrollFade(el.scrollTop, el.clientHeight, el.scrollHeight, FADE_PX);
    el.style.setProperty("--fade-t", `${fade.top}px`);
    el.style.setProperty("--fade-b", `${fade.bottom}px`);
    el.classList.toggle("fade-top", fade.top > 0);
    el.classList.toggle("fade-bot", fade.bottom > 0);
  };
  paint();
  el.addEventListener("scroll", paint, { passive: true });
  const ro = new ResizeObserver(paint);
  ro.observe(el);
  const mo = new MutationObserver(paint);
  mo.observe(el, { childList: true, subtree: true });
  requestAnimationFrame(paint);
  return () => {
    el.removeEventListener("scroll", paint);
    ro.disconnect();
    mo.disconnect();
  };
}

/** Keep the button's width while it says Saving… then ✓ Saved. */
export async function flashBtn(
  btn: HTMLButtonElement,
  run: () => Promise<void>,
  labels: { busy?: string; done?: string } = {},
) {
  const prev = btn.innerHTML;
  const w = btn.getBoundingClientRect().width;
  btn.style.minWidth = `${w}px`;
  btn.style.width = `${w}px`;
  btn.disabled = true;
  btn.classList.add("btn-busy");
  btn.textContent = labels.busy ?? "Saving…";
  try {
    await run();
    btn.classList.remove("btn-busy");
    btn.classList.add("btn-done");
    btn.textContent = labels.done ?? "✓ Saved";
    await new Promise((r) => setTimeout(r, 900));
  } catch (err) {
    btn.classList.remove("btn-busy", "btn-done");
    btn.innerHTML = prev;
    btn.disabled = false;
    btn.style.minWidth = "";
    btn.style.width = "";
    throw err;
  }
  btn.classList.remove("btn-busy", "btn-done");
  btn.innerHTML = prev;
  btn.disabled = false;
  btn.style.minWidth = "";
  btn.style.width = "";
}

let undoTimer = 0;
let undoEl: HTMLElement | null = null;

export function hideUndoToast() {
  clearTimeout(undoTimer);
  undoEl?.remove();
  undoEl = null;
}

/** Compact bottom toast: Deleted · Undo. Restores on click; times out after ~5s. */
export function showUndoToast(restore: () => void, label = "Deleted") {
  hideUndoToast();
  const t = document.createElement("div");
  t.className = "toast undo-toast";
  t.setAttribute("role", "status");
  t.innerHTML = `<span>${label}</span><button type="button" class="undo-go">Undo</button>`;
  document.body.appendChild(t);
  undoEl = t;
  requestAnimationFrame(() => t.classList.add("show"));
  t.querySelector("button")!.onclick = () => {
    hideUndoToast();
    restore();
  };
  undoTimer = window.setTimeout(() => {
    t.classList.remove("show");
    window.setTimeout(() => { if (undoEl === t) hideUndoToast(); }, 220);
  }, UNDO_MS);
}

export function bindPatient(
  input: HTMLInputElement | HTMLTextAreaElement,
  check: (value: string) => string | null,
) {
  let state: PatientField = patientIdle();
  const errId = `${input.id || "f"}-err`;
  let hint = input.parentElement?.querySelector<HTMLElement>(`#${CSS.escape(errId)}`) ?? null;
  const paint = () => {
    input.classList.toggle("bad", !!state.error);
    input.setAttribute("aria-invalid", state.error ? "true" : "false");
    if (state.error) {
      if (!hint) {
        hint = document.createElement("small");
        hint.id = errId;
        hint.className = "field-err";
        input.insertAdjacentElement("afterend", hint);
      }
      hint.hidden = false;
      hint.textContent = state.error;
    } else if (hint) {
      hint.hidden = true;
      hint.textContent = "";
    }
  };
  const run = (kind: "input" | "blur") => {
    const msg = check(input.value);
    const valid = !msg;
    state = kind === "blur" ? patientBlur(state, valid, msg ?? "") : patientInput(state, valid);
    paint();
    return valid;
  };
  input.addEventListener("input", () => run("input"));
  input.addEventListener("blur", () => run("blur"));
  return {
    valid: () => !check(input.value),
    show: () => run("blur"),
  };
}

export function slideView(el: HTMLElement, dir: SlideDir) {
  el.classList.remove("enter", "slide-fwd", "slide-back");
  if (dir === "none" || reducedMotion()) return;
  void el.offsetWidth;
  el.classList.add(dir === "forward" ? "slide-fwd" : "slide-back");
  window.setTimeout(() => el.classList.remove("slide-fwd", "slide-back"), SLIDE_MS + 40);
}

export { SLIDE_PX };
