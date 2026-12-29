// The rows of agents waiting for you, shared by the buddy's popover (ui/attention.ts) and My day
// (panel/agentdesk.ts): what a permission request shows, and redrawing without pulling a button out
// from under your pointer or the keyboard.
import { mayAllow, type AttentionRow } from "../services/agents.ts";
import { icon } from "./icons.ts";

export const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

/** What the row is about: a request in full (it scrolls if it's long), anything else in one line. */
export function aboutHtml(r: AttentionRow, lineCls = ""): string {
  const q = r.request;
  if (!q) return `<p class="${lineCls}">${esc(r.context)}</p>`;
  const code = (text: string, cls: string, label: string) => text ? `<code class="perm${cls}" tabindex="0" role="group" aria-label="${label}">${esc(text)}</code>` : "";
  return `<div class="ask">Wants to use <b>${esc(q.tool)}</b>${code(q.detail, "", "What it wants to do")}${code(q.preview, " perm-diff", "What changes")}
    ${r.permCut ? `<small class="perm-cut">Too long to show in full. Check it in the terminal.</small>` : ""}</div>`;
}

/** Allow (only next to the whole request, and never the highlighted one) and Deny. */
export function answerHtml(r: AttentionRow, cls: string, prefix: string): string {
  if (!r.permId || !r.request) return "";
  const b = (act: string, label: string) => `<button type="button" class="${cls} ${prefix}-${act} ans-${act === "allow" ? "yes" : "no"}" data-act="${act}" data-id="${esc(r.permId!)}">${icon(act === "allow" ? "check" : "x")}${label}</button>`;
  return (mayAllow(r) ? b("allow", "Allow") : "") + b("deny", "Deny");
}

const drawn = new WeakMap<Element, string>();
const movedAt = new WeakMap<Element, number>();

/** The rows just changed: a click now was probably meant for what was there before. */
export const settling = (list: Element | null) => !!list && performance.now() - (movedAt.get(list) ?? -1e9) < 400;

/** Draw `rows` into `list`, touching only the ones that changed. */
export function syncRows(list: HTMLElement, rows: { key: string; html: string }[]) {
  const active = document.activeElement as HTMLElement | null;
  const from = active && list.contains(active) ? active : null;
  const rowOf = (el: Element | null) => el?.closest<HTMLElement>("article") ?? null;
  const at = from ? [...list.children].indexOf(rowOf(from)!) : -1;
  const old = new Map([...list.children].map((el) => [(el as HTMLElement).dataset.key ?? "", el as HTMLElement]));
  const want = new Set(rows.map((r) => r.key));
  let moved = false;
  for (const [key, el] of old) if (!want.has(key)) { el.remove(); moved = true; }
  rows.forEach((r, i) => {
    let el = old.get(r.key);
    if (!el || drawn.get(el) !== r.html) {
      const t = document.createElement("template");
      t.innerHTML = r.html.trim();
      const fresh = t.content.firstElementChild as HTMLElement;
      drawn.set(fresh, r.html);
      if (el) el.replaceWith(fresh);
      el = fresh;
      moved = true;
    }
    if (list.children[i] !== el) { list.insertBefore(el, list.children[i] ?? null); moved = true; }
  });
  if (moved) movedAt.set(list, performance.now());
  if (!from || document.activeElement === from) return;
  // the same button for the same request; otherwise the row, never another request's Allow
  const row = [...list.children].find((el) => (el as HTMLElement).dataset.key === rowOf(from)?.dataset.key) as HTMLElement | undefined;
  const same = row && from.dataset.act
    ? [...row.querySelectorAll<HTMLElement>("[data-act]")].find((b) => b.dataset.act === from.dataset.act && b.dataset.id === from.dataset.id) : undefined;
  (same ?? row ?? (list.children[Math.min(at, list.children.length - 1)] as HTMLElement | undefined))?.focus({ preventScroll: true });
}

/** A row is about to go: where the keyboard should be afterwards (nowhere new if it wasn't in it). */
export function focusAfter(row: HTMLElement | null): () => void {
  if (!row?.contains(document.activeElement)) return () => {};
  const next = (row.nextElementSibling ?? row.previousElementSibling) as HTMLElement | null;
  return () => next?.focus({ preventScroll: true });
}
