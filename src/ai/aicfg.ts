// Which AI features are on (src-tauri/src/ai/aicfg.rs keeps it, in ai.json). Every window
// that shows an AI feature reads it here: ask once, then every change arrives as ai:cfg.
import { emit, listen } from "@tauri-apps/api/event";

/** Where a kind of work runs (aicfg.rs Choice). */
export type Choice =
  | { kind: "default" }
  | { kind: "file"; path: string }
  | { kind: "local"; url: string; model: string; vision?: boolean }
  | { kind: "cloud"; provider: "openai" | "anthropic"; url: string; model: string; vision?: boolean };

export type Role = "writing" | "brain" | "embed";

export interface AiCfg {
  on: boolean;
  writing: boolean;
  fix_in_place: boolean;
  autofix: boolean;
  tidy: boolean;
  find: boolean;
  phone: boolean;
  better_writing: boolean;
  prewarm: boolean;
  models: Record<Role, Choice>;
  /** which roles have a cloud key saved (never the keys) */
  keys: Record<Role, boolean>;
}

export type AiFeature = "writing" | "fix_in_place" | "autofix" | "tidy" | "find" | "phone" | "prewarm";

const OFF: AiCfg = {
  on: false, writing: false, fix_in_place: false, autofix: false, tidy: false, find: false, phone: false, better_writing: false, prewarm: false,
  models: { writing: { kind: "default" }, brain: { kind: "default" }, embed: { kind: "default" } },
  keys: { writing: false, brain: false, embed: false },
};

let cfg: AiCfg = OFF;
let started = false;
const subs: ((c: AiCfg) => void)[] = [];

/** The settings now (all off until the first answer arrives). */
export function aiCfg(): AiCfg {
  start();
  return cfg;
}

/** This feature is on, and so is AI. */
export function aiHas(f: AiFeature): boolean {
  const c = aiCfg();
  return c.on && c[f];
}

/** Called with the settings now and on every change; returns a function that stops it. */
export function onAiCfg(f: (c: AiCfg) => void): () => void {
  start();
  subs.push(f);
  f(cfg);
  return () => { const i = subs.indexOf(f); if (i >= 0) subs.splice(i, 1); };
}

/** Change some of them (the rest stay). */
export function setAi(patch: Partial<Omit<AiCfg, "models" | "keys">> & { models?: Partial<Record<Role, Choice>> }) {
  void emit("ai:set", patch);
}

function start() {
  if (started) return;
  started = true;
  void listen<AiCfg>("ai:cfg", (e) => {
    cfg = { ...OFF, ...e.payload };
    for (const f of subs) f(cfg);
  }).then(() => emit("ai:get"));
}
