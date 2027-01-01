/** Shared vocabulary for background work, previews and run history. */
export type JobState = "queued" | "running" | "waiting" | "approval" | "paused" | "blocked" | "skipped" | "cancelled" | "failed" | "succeeded" | "interrupted";

export const JOB_LABELS: Record<JobState, string> = {
  queued: "Queued", running: "Running", waiting: "Waiting", approval: "Needs approval", paused: "Paused",
  blocked: "Blocked", skipped: "Skipped", cancelled: "Cancelled", failed: "Failed", succeeded: "Completed", interrupted: "Interrupted",
};
const ACTIVE_JOB_STATES: string[] = ["queued", "running", "waiting", "approval", "blocked"];

export function jobIsActive(state: string): boolean {
  return ACTIVE_JOB_STATES.includes(state);
}

export function jobLabel(state: string): string {
  return JOB_LABELS[state as JobState] ?? "Unknown status";
}

export function jobNeedsAttention(state: string): boolean {
  return ["blocked", "failed", "interrupted"].includes(state);
}
