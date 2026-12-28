// Dismissed agent sessions, shared by the buddy's pill and My day, and kept over a restart.
import { emit, listen } from "@tauri-apps/api/event";
import type { AttentionInbox } from "./agents";

const KEY = "agent-dismissed";
const KEEP_MS = 24 * 3600_000;

type Saved = Record<string, number>;

function saved(): Saved {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return v && typeof v === "object" ? (v as Saved) : {};
  } catch { return {}; }
}

/** After an inbox is built from the log: leave out what you already dismissed. */
export function applyDismissed(box: AttentionInbox) {
  for (const [key, at] of Object.entries(saved())) if (typeof at === "number") box.dismiss(key, at);
}

/** Dismiss here, in the other window, and after a restart. */
export function dismissEverywhere(box: AttentionInbox, key: string) {
  const at = Date.now();
  box.dismiss(key, at);
  const all = Object.fromEntries(Object.entries(saved()).filter(([, t]) => at - t < KEEP_MS));
  all[key] = at;
  try { localStorage.setItem(KEY, JSON.stringify(all)); } catch { /* it's still gone here */ }
  void emit("agent-dismissed", { key, at }).catch(() => {});
}

/** The other window dismissed one. (This window's own ones are in its inbox already.) */
export function onDismissed(cb: (key: string, at: number) => void) {
  return listen<{ key: string; at: number }>("agent-dismissed", ({ payload }) => cb(payload.key, payload.at));
}
