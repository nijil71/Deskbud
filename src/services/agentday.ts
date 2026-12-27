// Daily agent stats for the shareable day card. Local hook / session logs only.

import { agentId, fmtWait, type AgentEvent, type AgentId } from "./agents.ts";

export interface AgentDayStats {
  day: string;
  tasksFinished: number;
  allowed: number;
  denied: number;
  longestRunMs: number;
  mix: Record<AgentId, number>;
  costUsd?: number;
  empty: boolean;
}

export function dayKey(d = new Date()): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** Local midnight bounds for a YYYY-MM-DD day. */
export function dayBounds(day: string): { start: number; end: number } {
  const start = new Date(day + "T00:00:00").getTime();
  const end = new Date(day + "T00:00:00");
  end.setDate(end.getDate() + 1);
  return { start, end: end.getTime() };
}

export function inDay(ts: number, day: string): boolean {
  const { start, end } = dayBounds(day);
  return ts >= start && ts < end;
}

function sessionOf(e: AgentEvent): string {
  return `${agentId(e.agent)}:${(e.session || e.project || "session").trim()}`;
}

/** Aggregate one local day from hook events. Cost is optional (Claude Code status line). */
export function statsForDay(events: AgentEvent[], day: string, costUsd?: number): AgentDayStats {
  const mix: Record<AgentId, number> = { claude: 0, codex: 0, cursor: 0 };
  const open = new Map<string, number>();
  let tasksFinished = 0;
  let allowed = 0;
  let denied = 0;
  let longestRunMs = 0;
  let any = false;

  const seen = new Map<AgentId, Set<string>>();
  const ordered = [...events].filter((e) => e && typeof e.ts === "number").sort((a, b) => a.ts - b.ts);
  for (const e of ordered) {
    const agent = agentId(e.agent);
    const key = sessionOf(e);
    if (inDay(e.ts, day)) {
      any = true;
      if (!seen.has(agent)) seen.set(agent, new Set());
      seen.get(agent)!.add(key);
    }
    if (e.event === "prompt") {
      if (!open.has(key)) open.set(key, e.ts);
      continue;
    }
    if (e.event === "stop") {
      const t0 = open.get(key);
      open.delete(key);
      if (!inDay(e.ts, day)) continue;
      tasksFinished++;
      if (t0 !== undefined) longestRunMs = Math.max(longestRunMs, Math.max(0, e.ts - t0));
      continue;
    }
    if (e.event === "end") {
      open.delete(key);
      continue;
    }
    if (e.event === "allow" && inDay(e.ts, day)) { allowed++; continue; }
    if (e.event === "deny" && inDay(e.ts, day)) { denied++; continue; }
  }
  for (const a of ["claude", "codex", "cursor"] as AgentId[]) mix[a] = seen.get(a)?.size ?? 0;

  const cost = typeof costUsd === "number" && Number.isFinite(costUsd) && costUsd >= 0 ? costUsd : undefined;
  return {
    day,
    tasksFinished,
    allowed,
    denied,
    longestRunMs,
    mix,
    costUsd: cost,
    empty: !any && tasksFinished === 0 && allowed === 0 && denied === 0,
  };
}

export function fmtLongest(ms: number): string {
  return ms > 0 ? fmtWait(ms) : "—";
}

export function mixLine(mix: Record<AgentId, number>): string {
  const bits = (["claude", "codex", "cursor"] as AgentId[])
    .filter((a) => mix[a] > 0)
    .map((a) => `${a === "claude" ? "Claude Code" : a === "codex" ? "Codex" : "Cursor"} ${mix[a]}`);
  return bits.join("   ·   ") || "No agent activity yet";
}

export function approvalsLine(s: AgentDayStats): string {
  const n = s.allowed + s.denied;
  if (!n) return "0";
  return `${n}`;
}

export function approvalsSub(s: AgentDayStats): string {
  if (!s.allowed && !s.denied) return "none yet";
  return `${s.allowed} allowed · ${s.denied} denied`;
}
