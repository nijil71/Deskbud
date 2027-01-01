export type Fps = "high" | "mid" | "idle" | "low";
export const FRAME_FPS: Record<Fps, number> = { high: 60, mid: 30, idle: 20, low: 10 };
export function frameTier(context: { action: Fps; urgent: boolean; blending: boolean; fastEffects: boolean }): Fps {
  if (context.urgent || context.action === "high") return "high";
  if (context.blending || context.fastEffects) return "mid";
  return context.action;
}
