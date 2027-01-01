export interface AutomationMoment { on: string; of: string; app: string; folder: string; n: string; at: string; only: string }
export interface AutomationStep { intent: string; said: string; slots: [string, string][]; sure: number }
export interface Automation {
  id: number; on: boolean; said: string; when: AutomationMoment[]; doing: string; steps: AutomationStep[];
  every: boolean; made: number; next: number; runs: number; fails: number; last: { at: number; ok: boolean; text: string } | null;
}
export interface AutomationShown {
  raw: Automation; id: number; on: boolean; said: string; when: string; doing: string; every: boolean;
  timed: boolean; next: number; runs: number; last: Automation["last"]; note: string; kind: string;
}
export interface AutomationCard { auto: Automation; show: AutomationShown }
export interface AutomationEditorState { autos: Automation[]; replacing: number | null; reviewed: boolean; sentence: string }
export interface RunEntry { id: number; automation: number; at: number; state: string; events: string[] }
export interface AutomationPreview {
  conditions: { trigger: string; condition: string; passesNow: boolean; folder: string | null }[];
  steps: { description: string; approval: boolean; countdown: boolean }[]; note: string;
}

export const AUTOMATION_IDEAS: string[] = [
  "When my call ends, unmute the sound", "Every weekday at 9, open Outlook and Teams",
  "When a PDF downloads, move it to Documents", "When I lock the PC, pause the music",
];

/** Values mirror happens::KINDS; fields remain visible so existing trigger details are never lost. */
export const AUTOMATION_TRIGGERS: [string, string][] = [
  ["time", "Time or schedule"], ["call_start", "Call starts"], ["call_end", "Call ends"], ["meeting", "Meeting"],
  ["claude_done", "Claude finishes"], ["claude_asks", "Claude needs an answer"], ["ci_fail", "CI fails"], ["review", "Review requested"],
  ["focus_end", "Focus ends"], ["screenshot", "Screenshot"], ["download", "Download"], ["file", "File appears"],
  ["message", "Message"], ["mail", "Email"], ["battery_low", "Battery low"], ["battery_full", "Battery full"],
  ["plugged", "Power connected"], ["unplugged", "Power disconnected"], ["lock", "PC locks"], ["unlock", "PC unlocks"],
  ["away", "Away"], ["back", "Back at PC"], ["startup", "PC starts"], ["headphones", "Headphones connected"],
  ["headphones_out", "Headphones disconnected"], ["screen_in", "Monitor connected"], ["screen_out", "Monitor disconnected"],
  ["usb", "USB connected"], ["wifi", "Wi-Fi connected"], ["offline", "Offline"], ["online", "Online"],
  ["copy", "Clipboard changes"], ["quiet", "Quiet app"], ["phrase", "Phrase heard"], ["screen", "Text on screen"],
  ["app_open", "App opens"], ["app_close", "App closes"],
];

export type MomentDetailField = "at" | "of" | "app" | "folder" | "n";
export const MOMENT_DETAIL_LABELS: Record<MomentDetailField, { label: string; placeholder: string }> = {
  at: { label: "Schedule", placeholder: "every weekday at 9" },
  of: { label: "Match", placeholder: "PDF, app name, Wi-Fi name or phrase" },
  app: { label: "App", placeholder: "App name" },
  folder: { label: "Folder", placeholder: "Full folder path" },
  n: { label: "Threshold (%) or duration", placeholder: "20, or 5 minutes" },
};
export function momentDetailFields(moment: AutomationMoment): MomentDetailField[] {
  const fields: MomentDetailField[] = [];
  if (moment.on === "time") fields.push("at");
  if (["download", "screenshot", "file", "wifi", "app_open", "app_close", "screen", "copy", "phrase", "message", "mail"].includes(moment.on)) fields.push("of");
  if (["screen", "message", "mail"].includes(moment.on)) fields.push("app");
  if (moment.on === "file") fields.push("folder");
  if (["battery_low", "battery_full", "away", "meeting"].includes(moment.on)) fields.push("n");
  // Preserve unusual details in old drafts so changing an existing automation never hides data.
  for (const field of Object.keys(MOMENT_DETAIL_LABELS) as MomentDetailField[]) {
    if (moment[field] && !fields.includes(field)) fields.push(field);
  }
  return fields;
}

export function emptyAutomation(): Automation {
  return { id: 0, on: true, said: "", when: [{ on: "call_end", of: "", app: "", folder: "", n: "", at: "", only: "" }],
    doing: "unmute the sound", steps: [], every: true, made: 0, next: 0, runs: 0, fails: 0, last: null };
}

export function automationMatches(automation: AutomationShown, query: string): boolean {
  return `${automation.when} ${automation.doing}`.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase());
}

export function draftForGoal(state: AutomationEditorState, sentence: string): AutomationEditorState {
  return { ...state, sentence, autos: [], reviewed: false };
}
