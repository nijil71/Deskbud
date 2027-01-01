import type { AiCfg, Choice, Role } from "./aicfg.ts";
import type { DlState, FeatureId, PackSt } from "./aiplan.ts";

const PATH_SEPARATOR = /[\\/]/;
const DEFAULT_MODELS: Record<Role, string> = {
  writing: "Deskbud Mind",
  brain: "Deskbud Mind with picture reader",
  embed: "Qwen3 Embedding 0.6B",
};
const ROLE_PACKS: Record<Role, string[]> = {
  writing: ["engine", "mind"], brain: ["engine", "mind", "eyes"], embed: ["engine", "search"],
};
const ROLE_FEATURES: Record<Role, FeatureId[]> = {
  writing: ["writing", "fix_in_place"],
  brain: ["tidy", "find", "phone"],
  embed: ["find"],
};
const IPV4_PATTERN = /^\d+\.\d+\.\d+\.\d+$/;
const IPV6_BRACKETS_PATTERN = /^\[|\]$/g;
const ROLE_CONTENT: Record<Role, string> = {
  writing: "the text you select or fix", brain: "file contents, pictures and phone messages used by these helpers", embed: "pieces of file text used for search",
};
const CAPABILITY_NAMES: Record<ModelCapability, string> = { text: "Text", images: "Images", embeddings: "Embeddings", structured: "Structured output" };
export type ModelCapability = "text" | "images" | "embeddings" | "structured";
export type ModelCapabilities = Partial<Record<ModelCapability, boolean>>;
export type EndpointLocation = "thisPc" | "network" | "external" | "invalid";

export function endpointLocation(address: string): EndpointLocation {
  let url: URL;
  try { url = new URL(address); } catch { return "invalid"; }
  if (url.protocol !== "http:" && url.protocol !== "https:") return "invalid";
  const hostname = url.hostname.toLowerCase().replace(IPV6_BRACKETS_PATTERN, "");
  if (hostname === "localhost" || hostname === "::1") return "thisPc";
  if (IPV4_PATTERN.test(hostname)) {
    const [first, second] = hostname.split(".").map(Number);
    if (first === 127) return "thisPc";
    if (first === 10 || first === 192 && second === 168 || first === 172 && second >= 16 && second <= 31 || first === 169 && second === 254) return "network";
  }
  if (hostname.endsWith(".local") || hostname.startsWith("fe80:") || hostname.startsWith("fc") && hostname.includes(":") || hostname.startsWith("fd") && hostname.includes(":")) return "network";
  return "external";
}

export function providerDisclosure(choice: Choice, role: Role): string {
  if (choice.kind !== "local" && choice.kind !== "cloud") return "";
  const location = endpointLocation(choice.url);
  if (location === "invalid") return "Enter a valid http:// or https:// model address.";
  const host = new URL(choice.url).host;
  const destination = location === "thisPc" ? `the server at ${host} on this PC` : location === "network" ? `${host} on your network, outside this PC` : `${host}, outside this PC`;
  return `Deskbud sends ${ROLE_CONTENT[role]} to ${destination}. Your server or service may forward or retain requests; its own settings determine that.${choice.kind === "cloud" ? " Your API key is kept encrypted on this PC." : ""}`;
}

export interface ModelTestReply {
  role: Role;
  requestId: string;
  ok: boolean;
  ms?: number;
  error?: string;
  capabilities?: ModelCapabilities;
  sees?: boolean | null;
}

export interface ModelCheck {
  requestId: string;
  fingerprint: string;
  state: "testing" | "passed" | "partial" | "failed";
  at: number;
  ms?: number;
  error?: string;
  capabilities?: ModelCapabilities;
}

export function modelFingerprint(config: AiCfg, role: Role): string {
  return JSON.stringify({ on: config.on, choice: config.models[role], keySaved: config.keys[role] });
}

export function providerLabel(choice: Choice, role: Role): string {
  if (choice.kind === "default") return `${DEFAULT_MODELS[role]} · on this PC`;
  if (choice.kind === "file") return `${choice.path.split(PATH_SEPARATOR).pop() ?? choice.path} · file on this PC`;
  let host = "invalid address";
  try { host = new URL(choice.url).host; } catch { /* The editable address may be incomplete. */ }
  const location = endpointLocation(choice.url);
  const destination = location === "thisPc" ? " · on this PC" : location === "network" ? " · private network, outside this PC" : location === "external" ? " · outside this PC" : "";
  return `${choice.model || "No model selected"} · ${choice.kind === "cloud" ? "cloud API" : "model server"} · ${host}${destination}`;
}

/** Files being present is not evidence that a model can load or answer. */
export function readinessLabel(options: { config: AiCfg; role: Role; downloads: DlState | null; check?: ModelCheck }): string {
  const { config, role, downloads, check } = options;
  if (!config.on) return "AI is off. Saved selection; no model test will run.";
  if (check?.fingerprint === modelFingerprint(config, role)) {
    if (check.state === "testing") return "Testing with a short sample… This may load the model.";
    if (check.state === "failed") return `Test failed: ${check.error ?? "The model did not answer"}`;
    const checkedAt = new Date(check.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    const capabilities = (Object.entries(check.capabilities ?? {}) as [ModelCapability, boolean][]).map(([name, passed]: [ModelCapability, boolean]): string => `${CAPABILITY_NAMES[name]}: ${passed ? "passed" : "failed"}`).join(" · ");
    return `Answered a test at ${checkedAt}${check.ms !== undefined ? ` · ${(check.ms / 1000).toFixed(1)} s` : ""}.${capabilities ? ` ${capabilities}.` : ""} Models may unload when idle.`;
  }
  const choice = config.models[role];
  if (choice.kind === "cloud") return config.keys[role] ? "Configured; not tested. Test sends a short sample to this provider." : "API key required.";
  if (choice.kind === "local") return "Configured; not tested. The server must be running.";
  if (choice.kind === "file") return "File selected; not tested. Test checks that it can load and answer.";
  if (!downloads) return "Checking required downloads…";
  const features = ROLE_FEATURES[role];
  const blocked = features.every((feature: FeatureId): boolean => downloads.needs[feature]?.too_small === true);
  if (blocked) return "Needs more RAM, or choose a model server or cloud API.";
  const packIds = new Set(ROLE_PACKS[role]);
  const packs = downloads.packs.filter((pack: PackSt): boolean => packIds.has(pack.id));
  if (packs.length !== packIds.size) return "Checking required downloads…";
  if (packs.some((pack: PackSt): boolean => pack.state === "error")) return "Download failed. See Downloads below.";
  if (packs.some((pack: PackSt): boolean => pack.state !== "ready")) return downloads.paused ? "Downloads cancelled. Resume below before testing." : "Required downloads are incomplete.";
  return "Files downloaded; not tested. The model loads on demand.";
}

/** Ignore replies for a previous provider, a closed panel, or a superseded test. */
export function acceptModelTest(options: { config: AiCfg; check?: ModelCheck; reply: ModelTestReply; now: number }): ModelCheck | null {
  const { config, check, reply, now } = options;
  if (!check || check.requestId !== reply.requestId || check.fingerprint !== modelFingerprint(config, reply.role)) return null;
  const capabilities: ModelCapabilities = { ...reply.capabilities, ...(typeof reply.sees === "boolean" ? { images: reply.sees } : {}) };
  const partial = Object.values(capabilities).some((passed: boolean): boolean => !passed);
  return { ...check, state: reply.ok ? partial ? "partial" : "passed" : "failed", at: now, ms: reply.ms, error: reply.error, capabilities };
}

export function downloadPercent(pack: Pick<PackSt, "done" | "size">): number {
  if (!Number.isFinite(pack.size) || pack.size <= 0 || !Number.isFinite(pack.done)) return 0;
  return Math.floor(Math.min(1, Math.max(0, pack.done / pack.size)) * 100);
}

export function downloadLabel(pack: PackSt): string {
  const percent = downloadPercent(pack);
  if (pack.state === "ready") return pack.needed ? "Downloaded · required by enabled helpers" : "Downloaded";
  if (pack.state === "downloading") return percent === 100 ? "Checking and installing…" : `Downloading ${percent}%`;
  if (pack.state === "paused") return `Cancelled at ${percent}% · partial files kept`;
  if (pack.state === "waiting") return "Waiting";
  if (pack.state === "error") return "Download failed";
  return pack.done > 0 ? `${percent}% downloaded` : "Not downloaded";
}
