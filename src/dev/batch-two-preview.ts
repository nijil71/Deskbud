// Browser-only fixtures. No filesystem, model, network or automation actions are executed here.
import { emptyAutomation, type Automation, type AutomationCard, type AutomationPreview, type AutomationShown, type RunEntry } from "../panel/automation-data.ts";
import type { AiCfg } from "../ai/aicfg.ts";

interface PreviewRequest { command: string; args: Record<string, unknown>; emit: (event: string, payload: unknown) => void }
export const previewCalls: string[] = [];
const PREVIEW_NOW = Math.floor(Date.now() / 1000);
const INITIAL_AUTOMATION: Automation = { ...emptyAutomation(), id: 1001, made: PREVIEW_NOW - 86400, steps: [{ said: "unmute the sound", intent: "words", slots: [], sure: 1 }] };
let autos: Automation[] = [INITIAL_AUTOMATION];
let history: RunEntry[] = [{ id: 1, automation: 1001, at: PREVIEW_NOW - 3600, state: "succeeded", events: ["Trigger observed.", "Conditions checked.", "Action step completed.", "All action steps completed."] }];
let paused = false;
let indexed = 148;
let failed = 2;
let queued = 12;
let lastScan = PREVIEW_NOW - 600;
const CONFIGURATION: AiCfg = { on: true, writing: true, fix_in_place: false, autofix: false, tidy: true, find: true, phone: false, talk: false, prewarm: false,
  models: { writing: { kind: "default" }, brain: { kind: "default" }, embed: { kind: "default" } }, keys: { writing: false, brain: false, embed: false } };

function shown(automation: Automation): AutomationShown {
  const moment = automation.when[0];
  return { raw: automation, id: automation.id, on: automation.on, said: automation.said,
    when: moment.on === "time" ? moment.at : moment.on === "download" ? "When a PDF downloads" : moment.on === "file" ? `When a file appears in ${moment.folder}` : "When your call ends",
    doing: automation.doing, every: automation.every, timed: moment.on === "time", next: automation.next, runs: automation.runs, last: automation.last, note: "", kind: moment.on };
}
function preview(automation: Automation): AutomationPreview {
  return { conditions: automation.when.map((moment: Automation["when"][number]): AutomationPreview["conditions"][number] => ({ trigger: shown(automation).when, condition: moment.only, passesNow: true, folder: moment.on === "download" ? "C:\\Users\\Preview\\Downloads" : moment.folder || null })),
    steps: automation.steps.map((step: Automation["steps"][number]): AutomationPreview["steps"][number] => ({ description: step.said, approval: step.intent === "file_trash", countdown: step.intent === "shutdown" })),
    note: "Preview does not execute actions, read file contents or load a model. Conditions are checked again when a real trigger arrives." };
}
function review(automation: Automation): AutomationCard {
  if (automation.when.some((moment): boolean => moment.only === "when it rains")) throw new Error("Only if supports days, hours, call or battery conditions. Enter one supported condition.");
  if (!automation.doing) throw new Error("Describe an action.");
  automation.steps = [{ said: automation.doing, intent: "words", slots: [], sure: 1 }];
  return { auto: automation, show: shown(automation) };
}
export function batchTwoPreview(request: PreviewRequest): unknown {
  const { command, args, emit } = request;
  if (command.startsWith("auto_") || command.startsWith("index_")) previewCalls.push(command);
  if (command === "plugin:event|emit" && args.event === "ai:get") { emit("ai:cfg", CONFIGURATION); return null; }
  if (command === "plugin:event|emit" && args.event === "ai:set") { Object.assign(CONFIGURATION, args.payload); emit("ai:cfg", CONFIGURATION); return null; }
  if (command === "auto_list") return { autos: autos.map(shown), edit: "" };
  if (command === "auto_draft") {
    const text = String(args.text);
    const automation = emptyAutomation();
    automation.said = text;
    if (text.toLowerCase().includes("pdf")) { automation.when[0].on = "download"; automation.when[0].of = "pdf"; automation.doing = "move it to Documents"; }
    return { cards: [review(automation)] };
  }
  if (command === "auto_review") return review({ ...emptyAutomation(), when: args.moments as Automation["when"], doing: String(args.doing), every: Boolean(args.every) });
  if (command === "auto_preview") return preview(args.automation as Automation);
  if (command === "auto_save") {
    const replacing = autos.find((automation: Automation): boolean => automation.id === args.replaces);
    autos = autos.filter((automation: Automation): boolean => automation.id !== args.replaces);
    const additions = (args.autos as Automation[]).map((automation: Automation, index: number): Automation => ({ ...automation, id: replacing?.id ?? 1002 + autos.length + index, on: replacing?.on ?? true }));
    autos.push(...additions); emit("auto:changed", null); return null;
  }
  if (command === "auto_set") { const automation = autos.find((candidate: Automation): boolean => candidate.id === args.id); if (automation) automation.on = Boolean(args.on); emit("auto:changed", null); return null; }
  if (command === "auto_delete") { autos = autos.filter((automation: Automation): boolean => automation.id !== args.id); emit("auto:changed", null); return null; }
  if (command === "auto_history") { if (args.clear) history = []; return history; }
  if (command === "auto_screen_access") return 0;
  if (command === "auto_run_review") {
    const automation = autos.find((candidate: Automation): boolean => candidate.id === args.id);
    if (!automation) throw new Error("That automation is gone.");
    if (args.confirmation) {
      history.unshift({ id: history.length + 2, automation: automation.id, at: PREVIEW_NOW, state: "queued", events: ["Preview fixture: a real run would now be queued. No actions were executed."] }); emit("auto:changed", null); return { queued: true };
    }
    return { token: "fixture-review", target: automation.when[0].on === "download" ? "C:\\Users\\Preview\\Downloads\\invoice.pdf" : null, preview: preview(automation) };
  }
  if (command === "index_status") return { state: paused ? "paused" : "waiting", reason: paused ? "Paused by you." : "Waiting: you're here. Indexing resumes while you're away.", paused, enabled: true, indexed, failed, queued, waitingVectors: 0, lastScan,
    roots: ["Downloads", "Screenshots", "Pictures", "Documents", "Desktop"].map((name: string): { name: string; path: string } => ({ name, path: `C:\\Users\\Preview\\${name}` })), excludedFolders: ["node_modules", "target", "dist"], projectMarkers: [".git", "package.json"], path: "C:\\Users\\Preview\\AppData\\Local\\Deskbud\\agent\\index.json" };
  if (command === "index_control") { paused = args.action === "pause" || args.action === "delete"; if (args.action === "delete" || args.action === "rebuild") { indexed = 0; failed = 0; queued = 0; lastScan = 0; } return null; }
  if (command === "my_details") return [];
  if (command === "gh_status") return { installed: false, login: "", error: "Browser fixture: GitHub CLI is not queried." };
  if (command === "plugs_list" || command === "plugs_found") return [];
  return undefined;
}
