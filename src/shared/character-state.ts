/** Behavioral meaning is independent of facial expressions and artwork. */
export const CHARACTER_STATES = ["neutral", "walking", "listening", "thinking", "working", "permission", "attention", "success", "failure", "resting"] as const;
export type CharacterState = (typeof CHARACTER_STATES)[number];
export const CHARACTER_STATE_LABELS: Record<CharacterState, string> = { neutral: "Ready", walking: "Moving", listening: "Listening", thinking: "Thinking", working: "Working", permission: "Needs your answer", attention: "Attention", success: "Done", failure: "Needs another try", resting: "Resting" };
const SLEEP_PATTERN = /^(sleep|nap|doze)$/;
const PERMISSION_PATTERN = /ask|page/;
const ATTENTION_PATTERN = /alert|meet|notify|sign/;
const FAILURE_PATTERN = /^(huh|confused|error|failure|shrug)$/;
const THINKING_PATTERN = /think|ponder/;
const SUCCESS_PATTERN = /happy|pet|cheer|celebrat|dance|wave|hop|party|gotit/;
const WORK_PATTERN = /work|type|laptop|claude|build|read|hammer|flask|focus/;
const WALK_PATTERN = /walk|run|roam|climb|visit|stroll/;
export interface CharacterContext { action: string; sleeping?: boolean; walking?: boolean; happy?: boolean; alert?: boolean }
export function characterStateForAction(context: CharacterContext): CharacterState {
  const action = context.action.toLowerCase();
  if (context.sleeping || SLEEP_PATTERN.test(action)) return "resting";
  if (PERMISSION_PATTERN.test(action)) return "permission";
  if (ATTENTION_PATTERN.test(action)) return "attention";
  if (FAILURE_PATTERN.test(action)) return "failure";
  if (THINKING_PATTERN.test(action)) return "thinking";
  if (SUCCESS_PATTERN.test(action)) return "success";
  if (WORK_PATTERN.test(action)) return "working";
  if (context.walking || WALK_PATTERN.test(action)) return "walking";
  if (context.alert) return "attention";
  if (context.happy) return "success";
  return "neutral";
}
export function characterStateForVoice(state: string): CharacterState {
  switch (state) { case "listen": return "listening"; case "think": return "thinking"; case "do": return "working"; case "done": return "success"; case "huh": return "failure"; default: return "neutral"; }
}
