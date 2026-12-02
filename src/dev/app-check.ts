// Dev-only: boots the REAL app (main.ts: brain, menu, timers, settings) in a headless browser on the
// fake Tauri bridge, and records what the buddy does: every action change with the call stack that
// caused it, and where he is each frame. Driven by scripts/app-check.mjs, which runs scenarios like
// "open the menu, switch on background noise, he must not move".
import "./tauri-stub";
import { Buddy } from "../buddy/buddy";

const w = window as any;
export interface Change { t: number; from: string; to: string; how: "play" | "stop" | "force"; stack: string }
const changes: Change[] = [];
w.__changes = changes;

// wrap play/stop to log who replaced what (the stack names the culprit)
const P = Buddy.prototype as any;
const play = P.play, stop = P.stop;
const short = () => (new Error().stack ?? "").split("\n").slice(2, 9).map((l) => l.trim().replace(/\(?https?:\/\/[^/]+\//, "(").replace(/\?[^:)]*/, "")).join(" ← ");
P.play = function (name: string, args?: any, opts: { force?: boolean } = {}) {
  const from = this.actionName;
  const r = play.call(this, name, args, opts);
  if (this.actionName !== from || name === this.actionName) changes.push({ t: performance.now(), from, to: this.actionName, how: opts.force ? "force" : "play", stack: short() });
  return r;
};
P.stop = function () {
  const from = this.actionName;
  stop.call(this);
  if (from) changes.push({ t: performance.now(), from, to: this.actionName || "(none)", how: "stop", stack: short() });
};

await import("../main");
// wait for boot() to finish
for (let i = 0; i < 200 && !w.__app; i++) await new Promise((r) => setTimeout(r, 50));
w.appReady = !!w.__app;
