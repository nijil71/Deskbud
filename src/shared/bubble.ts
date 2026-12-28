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
