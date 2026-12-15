// My day (Settings panel): one line about the day's writing help, under "At a glance".
// Loaded by panel.ts through its glob of src/ai/*.panel.ts; the buddy window keeps the
// counts (textfx.main.ts, fx:count), in this PC's localStorage only.
import { DAYS_KEY, type WritingDays } from "./textfx.main";
import { icon } from "../shared/icons";

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** "Tidied 6 messages, fixed 21 typos" for a day (YYYY-MM-DD), or "" if there was nothing. */
export function writingLine(days: WritingDays, d: string): string {
  const r = days[d];
  if (!r || (!r.tidied && !r.typos)) return "";
  const parts = [r.tidied ? `tidied ${plural(r.tidied, "message", "messages")}` : "", r.typos ? `fixed ${plural(r.typos, "typo", "typos")}` : ""].filter(Boolean);
  const s = parts.join(", ");
  return s[0].toUpperCase() + s.slice(1);
}

export function day(d: string): string {
  let days: WritingDays = {};
  try { days = JSON.parse(localStorage.getItem(DAYS_KEY) ?? "{}") as WritingDays; } catch { return ""; }
  const line = writingLine(days, d);
  return line ? `<p class="muted" style="display:flex;align-items:center;gap:6px">${icon("pencil")}<span>${line}</span></p>` : "";
}
