// What you type to find or start something: the box in his menu (main.ts) and the panel's Launcher tab
// both show these rows.

import { HELP, searchHelp } from "./help.ts";
import { withKeys } from "./hotkeys.ts";
import { devServers, portName, portQuery, type Listener } from "../services/ports.ts";

export type App = { name: string; target: string };
export type LaunchRow = { name: string; target: string; i: number; kind: string; l?: Listener; open?: string; id?: string };

function fuzzy(q: string, s: string) {
  q = q.toLowerCase(); s = s.toLowerCase();
  if (!q) return 1;
  if (s.startsWith(q)) return 3;
  if (s.includes(q)) return 2;
  let i = 0;
  for (const ch of s) if (ch === q[i]) i++;
  return i === q.length ? 1 : 0;
}

/** How well an app's name fits: the start, the start of a word, its initials ("vsc"), or anywhere in it. */
export function appScore(q: string, name: string) {
  q = q.toLowerCase(); const s = name.toLowerCase(), words = s.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  if (s === q) return 5;
  if (s.startsWith(q)) return 4;
  if (s.includes(" " + q)) return 3;
  if (q.length > 1 && words.map((w) => w[0]).join("").startsWith(q)) return 2.5;
  if (q.length > 1 && s.includes(q)) return 2;
  return q.split(/\s+/).length > 1 && q.split(/\s+/).every((p) => words.some((w) => w.startsWith(p))) ? 1.5 : 0;
}

/** What the rows are made from. `armed`: the Stop waiting for a second Enter; `answer`: a sum, worked out;
 *  `told`: sentences are understood (Deskbud Mind), and a question of his that's still open. */
export interface LaunchFrom { pins: App[]; apps: App[]; ports: Listener[]; armed: string; answer: { q: string; text: string }; told: { on: boolean; open: string; /** too little memory for a whole sentence now */ low?: boolean } }

export function launchRows(v: string, { pins: pins0, apps, ports, armed, answer, told }: LaunchFrom): LaunchRow[] {
  const pins = pins0.map((it, i) => ({ ...it, i, score: Math.max(fuzzy(v, it.name), fuzzy(v, it.target) * 0.5) }))
    .filter((x) => x.score > 0).sort((a, b) => b.score - a.score);
  const extra: LaunchRow[] = [];
  // he asked you something: what you type is the answer
  const pq = portQuery(v);
  if (pq) {
    const on = ports.filter((l) => l.port === pq);
    for (const l of on) {
      const key = `${l.pid}:${l.port}`;
      extra.push(l.keep
        ? { name: `Port ${pq}: ${portName(l)}`, target: `Can't stop it from here: ${l.keep}`, i: -1, kind: "info", l }
        : { name: armed === key ? `Press Enter again to stop ${portName(l)}` : `Stop ${portName(l)} on port ${pq}`, target: [l.project, `process ${l.pid}`].filter(Boolean).join(" · "), i: -1, kind: "port", l });
    }
    if (!on.length) extra.push({ name: `Nothing is using port ${pq}`, target: "It's free", i: -1, kind: "info" });
    extra.push({ name: `Open localhost:${pq}`, target: `http://localhost:${pq}`, i: -1, kind: "open" });
    return extra;
  }
  if (/^ports?$/i.test(v)) {
    const dev = devServers(ports);
    for (const l of dev) extra.push({ name: `Open localhost:${l.port} · ${portName(l)}`, target: `http://localhost:${l.port}`, i: -1, kind: "open" });
    if (!dev.length) extra.push({ name: "No dev servers running", target: "Type a port number to see what's on it", i: -1, kind: "info" });
    return extra;
  }
  if (v) {
    if (answer.q === v && answer.text) extra.push({ name: answer.text, target: "Enter copies the answer", i: -1, kind: "sum" });
    const have = new Set(pins.map((p) => p.name.toLowerCase()));
    const found = apps.map((a) => ({ ...a, score: appScore(v, a.name) })).filter((a) => a.score > 0 && !have.has(a.name.toLowerCase()))
      .sort((a, b) => b.score - a.score || a.name.length - b.name.length).slice(0, 6);
    for (const a of found) extra.push({ name: a.name, target: "App", i: -1, kind: "app", open: a.target });
    const looksPath = /^([a-z]:\\|\\\\|https?:\/\/|www\.|[a-z-]+:|.+\.(exe|lnk|bat|cmd|msc)$)/i.test(v);
    if (looksPath) extra.push({ name: `Open ${v}`, target: /^www\./i.test(v) ? `https://${v}` : v, i: -1, kind: "open" });
    extra.push({ name: `Search the web for “${v}”`, target: `https://www.bing.com/search?q=${encodeURIComponent(v)}`, i: -1, kind: "web" });
  }
  // a sentence is for him; a word or two may be, once nothing by that name fits
  const words = v.split(/\s+/).length;
  // (two letters are the start of a name, unless they answer his question)
  const ask: LaunchRow[] = v && (v.length > 2 || !!told.open) && !/^([a-z]:\\|\\\\|https?:\/\/|www\.)/i.test(v) && (told.on || words >= 3)
    ? [{ name: v, target: told.on ? (told.open ? "Enter to answer" : told.low ? "Low on memory: only quick things work. Close an app for more" : "Enter, and I'll do it") : "I can do this with Deskbud Mind: turn it on in Settings", i: -1, kind: told.on ? "ask" : "askoff" }] : [];
  // a pin that only has the letters somewhere ("excel" in "Microsoft Teams: …") comes after an app that fits
  const [good, loose] = [pins.filter((p) => !v || p.score >= 2), pins.filter((p) => v && p.score < 2)];
  const row = (p: (typeof pins)[number]) => ({ ...p, kind: "pin" });
  const of = (...k: string[]) => extra.filter((e) => k.includes(e.kind ?? ""));
  const named = good.some((p) => p.name.toLowerCase() === v.toLowerCase());
  // (his question first: "Gmail" is the answer to "Close which?", not an app to open)
  const first = told.on && (!!told.open || words >= 3 && !named);
  // his own tools: one called that comes with the apps, the rest after what he could do himself
  const tools: LaunchRow[] = (v ? searchHelp(v) : []).slice(0, 8).map((h) => ({ name: h.title, target: withKeys(h.how), i: -1, kind: "tool", id: h.id }));
  const called = (r: LaunchRow) => r.name.toLowerCase().includes(v.toLowerCase());
  const vague = v.length > 2 ? tools.filter((r) => !called(r)) : [];
  return [...(told.open ? [] : of("sum")), ...(first ? ask : []), ...good.map(row), ...of("app"), ...tools.filter(called), ...(first ? [] : ask), ...vague, ...loose.map(row), ...extra.filter((e) => e.kind !== "app" && e.kind !== "sum")] as LaunchRow[];
}

/** The menu's own lines that fit, best first: every word start counts, letters somewhere inside don't. By their
 *  name, or by other words people use for them. */
export function menuFits<T extends { label: string; words?: string }>(v: string, all: T[]): T[] {
  const said = v.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  const fit = (t: T) => {
    const s = appScore(v, t.label);
    if (s >= 3) return s;
    const has = `${t.label} ${t.words ?? ""}`.toLowerCase().split(/[^\p{L}\p{N}]+/u);
    return v.length > 1 && said.length && said.every((w) => has.some((x) => x.startsWith(w))) ? 2 : 0;
  };
  return all.map((t) => ({ t, s: fit(t) })).filter((x) => x.s).sort((a, b) => b.s - a.s).slice(0, 5).map((x) => x.t);
}

/** "note call the bank", "take a note: milk": the words to write down, or "" when it isn't one.
 *  A single word needs the colon ("note pad" is somebody looking for Notepad). */
export function typedNote(v: string): string {
  const m = /^(?:(?:take|make|write|add)\s+(?:a\s+)?|new\s+)?note(\s*:\s*|\s+)(\S[\s\S]*)$/i.exec(v.trim());
  return m && (m[1].includes(":") || /\s/.test(m[2])) ? m[2].trim() : "";
}

/** Looks like a sum: worth asking Rust to work it out. (A date or a phone number has dashes too, but no
 *  spaces around them.) */
export const isSum = (v: string) => /\d/.test(v) && !/^\+?\d+(-\d+){2,}$/.test(v) && /[-+*/×÷%^x]|\b(times|plus|minus|percent|divided|squared?|cubed?|root)\b/i.test(v);

export function launchIcon(it: LaunchRow): string {
  return it.kind === "ask" || it.kind === "askoff" ? "chat" : it.kind === "sum" ? "calculator" : it.kind === "app" ? "program" : it.kind === "web" ? "search" : it.kind === "open" ? "external" : it.kind === "port" || it.kind === "info" ? "plug" : it.kind === "tool" ? (HELP.find((h) => h.id === it.id)?.icon ?? "program") : iconFor(it.target);
}
function iconFor(t: string) {
  if (/^https?:/i.test(t)) return "globe";
  if (/^ms-settings:/i.test(t)) return "gear";
  if (/^msteams:/i.test(t)) return "chat";
  if (/^shell:|\\$|^[a-z]:\\[^.]*$/i.test(t)) return "folder";
  if (/calc/i.test(t)) return "calculator";
  if (/notepad/i.test(t)) return "note";
  if (/screenclip/i.test(t)) return "camera";
  return "program";
}

/** The small line under a row, in words: what it is, never the address Windows knows it by
 *  ("shell:Downloads"). A path or a site is shown, since that's how you'd know it. */
export function launchNote(it: LaunchRow): string {
  if (it.kind === "web") return "In your browser";
  if (it.kind !== "pin") return it.target;
  const t = it.target.trim();
  if (/^https?:/i.test(t)) { try { return new URL(t).hostname.replace(/^www\./, ""); } catch { return t; } }
  if (/^ms-settings:/i.test(t)) return "Settings";
  if (/^shell:(?!appsfolder)/i.test(t)) return "Folder";
  if (/^[a-z]:\\|^\\\\/i.test(t)) return t;
  return "App";
}
/** What Windows has a picture for: apps, files and folders. (A site shows a globe; a network path could
 *  keep him waiting.) */
export const picturedBy = (it: LaunchRow) => (it.kind === "app" ? it.open ?? "" : it.kind === "pin" && !/^(https?:|\\\\)/i.test(it.target) ? it.target : "");
