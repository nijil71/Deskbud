// One clock for the panel: 12-hour times, month-first dates, and short relative ages.
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

const asDate = (v: number | Date) => (v instanceof Date ? v : new Date(v));

/** `9:05 AM` / `3:30 PM` — 12-hour, no leading zero on the hour. */
export function fmtClock(h24: number, min: number): string {
  const ap = h24 >= 12 ? "PM" : "AM";
  const h = ((h24 % 12) + 12) % 12 || 12;
  return `${h}:${String(min).padStart(2, "0")} ${ap}`;
}

export function fmtTime(v: number | Date): string {
  const d = asDate(v);
  return fmtClock(d.getHours(), d.getMinutes());
}

/** Minutes from midnight → `9:05 AM`. */
export function fmtMin12(min: number): string {
  const m = ((Math.round(min) % 1440) + 1440) % 1440;
  return fmtClock(Math.floor(m / 60), m % 60);
}

/** Stored `HH:MM` (24-hour) → `9:05 AM`. */
export function fmtHm(hm: string): string {
  const [h, m] = hm.split(":").map(Number);
  if (!Number.isFinite(h) || !Number.isFinite(m)) return hm;
  return fmtClock(h, m);
}

/** `Dec 27` */
export function fmtDate(v: number | Date): string {
  const d = asDate(v);
  return `${MONTHS[d.getMonth()]} ${d.getDate()}`;
}

/** `Dec 27, 9:05 AM` */
export function fmtDateTime(v: number | Date): string {
  return `${fmtDate(v)}, ${fmtTime(v)}`;
}

/** Relative age: `just now`, `5m ago`, `2h ago`, `3d ago`. */
export function fmtAgo(msAgo: number): string {
  const s = Math.max(0, Math.round(msAgo / 1000));
  if (s < 45) return "just now";
  const m = Math.max(1, Math.round(s / 60));
  if (m < 60) return `${m}m ago`;
  const h = Math.round(m / 60);
  if (h < 48) return `${h}h ago`;
  return `${Math.max(1, Math.round(h / 24))}d ago`;
}

/** Inbox / pill wait: always relative, including seconds under a minute. */
export function fmtAgoWait(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  if (s < 60) return s < 8 ? "just now" : `${s}s ago`;
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 48 * 3600) return `${Math.floor(s / 3600)}h ago`;
  return `${Math.floor(s / 86400)}d ago`;
}

/** Recent → relative; older → `Dec 27, 9:05 AM`. */
export function fmtWhen(ts: number, now = Date.now()): string {
  const ago = now - ts;
  if (ago < 12 * 3600_000) return fmtAgo(ago);
  return fmtDateTime(ts);
}
