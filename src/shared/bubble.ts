// Pure helpers for his speech bubble (ui/overlay.ts, services/inbox.ts): no document here, so they can be unit-tested.

export const GLIDE_MS = 240;
/** how long "Allowed: …" stays */
export const FOLD_MS = 1100;

export interface Rect { left: number; top: number; right: number; bottom: number }

/** The bubble's surface drawn where it was (`from`), in the px of the box it fills now (`to`, drawn at `scale`):
 *  its CSS inset. `edge` is the inset it has at rest. */
export function glideInset(from: Rect, to: Rect, scale: number, edge = -1): string {
  const px = (n: number) => `${Math.round((edge + n / (scale || 1)) * 10) / 10}px`;
  return [from.top - to.top, to.right - from.right, to.bottom - from.bottom, from.left - to.left].map(px).join(" ");
}

/** "2 more" on the edge of a bubble with others waiting behind it. */
export const moreLabel = (n: number) => (n > 0 ? `${n > 9 ? "9+" : n} more` : "");

/** Which answer a key picks (1–9), or 0. Held-down keys don't count: they'd answer the next question too. */
export function answerDigit(e: { key: string; ctrlKey?: boolean; altKey?: boolean; metaKey?: boolean; repeat?: boolean }): number {
  return !e.repeat && !e.ctrlKey && !e.altKey && !e.metaKey && /^[1-9]$/.test(e.key) ? Number(e.key) : 0;
}

/** What you just allowed or denied, on one line: the command, the file's name, or the tool. */
export function answeredLine(yes: boolean, tool = "", detail = ""): string {
  const line = detail.split(/\r?\n/).map((l) => l.trim()).find(Boolean) ?? "";
  let what = tool;
  if (/^(bash|shell|powershell|terminal|run_?command|beforeShellExecution)$/i.test(tool) && line) what = line;
  else if (/(edit|write|read)$/i.test(tool) && line) what = `${tool} ${line.split(/[\\/]/).pop()}`;
  if (what.length > 60) what = what.slice(0, 59) + "…";
  return `${yes ? "Allowed" : "Denied"}${what ? `: ${what}` : ""}`;
}

// ---------------------------------------------------------------- what form it takes

/** One rule for how long words stay: time to notice them, then to read them (~17 characters a second). */
export const readMs = (chars: number) => Math.round(Math.min(9000, Math.max(2200, 1400 + 60 * chars)));

/** How long before a question you haven't answered folds away to a small tab. */
export const tuckMs = (chars: number) => Math.max(9000, readMs(chars) + 4000);

/** He says it (a balloon by his mouth: nothing to click) or he holds it (a slip: something to press, or more
 *  than a remark's worth to read). `rich`: it has rows, small print, a field or a picture in it. */
export const formOf = (o: { buttons: number; rich: boolean; chars: number; fold?: boolean }): "talk" | "slip" =>
  o.buttons || o.rich || o.fold || o.chars > 120 ? "slip" : "talk";

/** Which buttons show, by index; the others wait behind "···". One, unless hiding the rest would hide an
 *  answer: Allow and Deny, the choices of a question, or the two sides of one. */
export function inView(btns: { primary?: boolean; num?: number; answer?: string }[], text: string): number[] {
  const all = btns.map((_, i) => i);
  if (btns.length < 2) return all;
  if (btns.some((b) => b.answer)) return all.filter((i) => btns[i].answer);
  if (btns.some((b) => b.num)) return all.filter((i) => btns[i].num || btns[i].primary);
  if (btns.length === 2 && /[?？؟]\s*$/.test(text)) return all;
  const first = btns.findIndex((b) => b.primary);
  return [Math.max(0, first)];
}

/** What an unanswered one is called once it's folded to a tab: its first line, short. */
export function tabLabel(text: string, max = 30): string {
  const line = text.split(/\n/).map((l) => l.trim()).find(Boolean) ?? "";
  return line.length > max ? `${line.slice(0, max - 1).trimEnd()}…` : line;
}

// ---------------------------------------------------------------- the ink balloon

export interface Tail { /** where it leaves the bottom edge */ base: number; /** its point */ x: number; y: number; width: number }

/** The balloon's outline, `grow` px outside a w × h box. The line is drawn as two shapes that don't quite
 *  agree (`sway` 1 and −1), so it swells and thins like a pen's. Without `tail` it's a closed balloon. */
export function balloonPath(w: number, h: number, tail: Tail | null, grow: number, sway: number): string {
  const n = (v: number) => String(Math.round(v * 10) / 10), at = (...v: number[]) => v.map(n).join(" ");
  const x0 = -grow, y0 = -grow, x1 = w + grow, y1 = h + grow, r = Math.min(h / 2 + grow, w / 2 + grow, 27);
  const wob = (y: number) => y + sway * Math.sin(y * 12.9 + w) * 0.9;
  let d = `M${at(x0 + r, y0)} C${at(w * 0.35, wob(y0) - 1.2 * sway)} ${at(w * 0.7, wob(y0) + 1.1 * sway)} ${at(x1 - r, y0)}`
    + ` C${at(x1 - r * 0.4, y0)} ${at(x1, y0 + r * 0.4)} ${at(x1, y0 + r)} L${at(x1, y1 - r)}`
    + ` C${at(x1, y1 - r * 0.4)} ${at(x1 - r * 0.4, y1)} ${at(x1 - r, y1)}`;
  if (tail) {
    // it bends toward the point; the ink reaches past it by more than its thickness, or the tip would be all line
    const half = tail.width / 2 + grow * 0.9, len = Math.hypot(tail.x - tail.base, tail.y - h) || 1;
    const ex = tail.x + (tail.x - tail.base) / len * grow * 1.7, ey = tail.y + (tail.y - h) / len * grow * 1.7;
    d += ` L${at(tail.base + half, y1)} Q${at(tail.base + half * 0.55, y1 + (ey - y1) * 0.62)} ${at(ex, ey)}`
      + ` Q${at(tail.base - half * 0.75, y1 + (ey - y1) * 0.42)} ${at(tail.base - half, y1)}`;
  }
  return `${d} L${at(x0 + r, y1)} C${at(x0 + r * 0.4, y1)} ${at(x0, y1 - r * 0.4)} ${at(x0, y1 - r)} L${at(x0, y0 + r)}`
    + ` C${at(x0, y0 + r * 0.4)} ${at(x0 + r * 0.4, y0)} ${at(x0 + r, y0)}Z`;
}
