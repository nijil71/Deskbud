// What went between this PC and your phone (Telegram, src/services/phone.ts), newest first: the
// Phone tab's "Recent" list. Kept in localStorage, which the buddy window (things your phone sends,
// "To phone" on a drop) and the panel (its own sends) share; PHONE_LOG_EVENT says it changed.
import { emit } from "@tauri-apps/api/event";

export interface PhoneLogItem {
  id: string;
  /** out: this PC → phone · in: phone → this PC */
  dir: "out" | "in";
  kind: "text" | "file";
  text?: string;
  path?: string;
  name?: string;
  size?: number;
  ts: number;
}

const KEY = "deskbud.phone.log";
export const PHONE_LOG_EVENT = "phone-log";
const MAX = 60;
const MAX_TEXT = 20_000;

export function loadPhoneLog(): PhoneLogItem[] {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((x) => x && (x.dir === "out" || x.dir === "in") && (x.kind === "text" || x.kind === "file")) : [];
  } catch { return []; }
}

function store(list: PhoneLogItem[]) {
  try { localStorage.setItem(KEY, JSON.stringify(list.slice(0, MAX))); } catch { /* full: keep what's there */ }
  // this window at once; the other one through Tauri
  window.dispatchEvent(new Event(PHONE_LOG_EVENT));
  void emit(PHONE_LOG_EVENT).catch(() => {});
}

export function addPhoneLog(items: Omit<PhoneLogItem, "id" | "ts">[]) {
  if (!items.length) return;
  const now = Date.now();
  const fresh = items.map((it, i) => ({
    ...it,
    ...(it.text != null ? { text: it.text.slice(0, MAX_TEXT) } : {}),
    id: `${now.toString(36)}-${i}-${Math.random().toString(36).slice(2, 7)}`,
    ts: now,
  }));
  store([...fresh, ...loadPhoneLog()]);
}

export function removePhoneLog(id: string) {
  store(loadPhoneLog().filter((x) => x.id !== id));
}

export function clearPhoneLog() {
  store([]);
}
