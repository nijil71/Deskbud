// Shareable agent day card: local stats + the user's current Deskbud character, as SVG / 2× PNG.
import { Buddy } from "../buddy/buddy";
import { registerCore } from "../buddy/anims/core";
import { registerLife } from "../buddy/anims/life";
import { registerWork } from "../buddy/anims/work";
import { CX, GROUND } from "../buddy/rig";
import { comicRigCss } from "./rigcss";
import rigCss from "../buddy/rig.css?raw";
import { lookPaletteVars, normalizeLook, type LookCfg } from "../shared/look";
import { resolveSkin } from "../shared/skins";
import { BUILTIN_CHARACTER, assetUrl, findCharacter, stateAsset } from "../shared/characters";
import { approvalsSub, fmtLongest, mixLine, type AgentDayStats } from "../services/agentday";
import { comicPng } from "./comic";

export type DayCardTheme = "dark" | "paper";

export interface DayCardLook {
  name?: string;
  skin?: string;
  look?: LookCfg;
  character?: string;
  theme?: DayCardTheme;
}

const FONT = `"Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif`;
const RIG_CSS = comicRigCss(rigCss);
const W = 640, H = 720;

const THEME = {
  dark: { bg: "#101010", ink: "#f7f4ee", mute: "#8a847c", tile: "#1a1918", line: "#2c2a28", accent: "#ff4500", chip: "#221c18" },
  paper: { bg: "#fffdf8", ink: "#1d1a1a", mute: "#6b6560", tile: "#f4efe6", line: "rgba(28,25,23,0.14)", accent: "#ff4500", chip: "#fff4ea" },
} as const;

export function normalizeDayCardTheme(v: unknown): DayCardTheme {
  return v === "paper" ? "paper" : "dark";
}

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

let actor: Buddy | null = null;
function getActor(): Buddy {
  if (actor) return actor;
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;left:-10000px;top:0;width:280px;height:400px;pointer-events:none;opacity:0";
  document.body.appendChild(host);
  const b = new Buddy(host);
  registerCore(b); registerLife(b); registerWork(b);
  b.world.monitors = [{ bounds: { x: 0, y: 0, w: 1920, h: 1080 }, work: { x: 0, y: 0, w: 1920, h: 1040 }, scale: 1, primary: true }];
  return (actor = b);
}

function poseBuddy(o: DayCardLook, wave = true): { markup: string; skin: string; sprite?: string } {
  const pack = o.character && o.character !== BUILTIN_CHARACTER ? findCharacter(o.character) : undefined;
  if (pack && pack.states.idle && !["ronin", "kaito", "sora", "nyx", "vesper", "sumi"].includes(pack.id)) {
    return { markup: "", skin: "", sprite: assetUrl(stateAsset(pack, "idle")) };
  }
  const b = getActor();
  const bb: any = b;
  b.stop(); b.fx.clear();
  b.world.fx = 600; b.world.fy = 1040; b.world.surface = { kind: "floor" };
  b.facing = 1; bb.faceCur = 1;
  b.mood.v = 0.55; b.mood.e = 0.85; b.musicOn = false;
  b.setCursor(400, 300);
  const skinPack = resolveSkin(o.skin ?? "ink");
  const look = normalizeLook(o.look);
  b.setSkinLayers(skinPack.layers);
  b.setLook(look);
  b.setCharacter(pack ?? null);
  const tick = (dt: number) => { b.time += dt; bb.tick(dt); };
  for (let i = 0; i < 16; i++) tick(1 / 30);
  if (wave) b.play("wave", { text: "" }, { force: true });
  for (let t = 0; t < 1.05; t += 1 / 30) { bb.blinkT = -1; bb.blinkIn = 99; tick(1 / 30); }
  const skin = Object.entries(lookPaletteVars(skinPack.id, look)).map(([k, v]) => `${k}:${v}`).join(";");
  return { markup: b.rig.svg.innerHTML.replace(/(rg\d+)_/g, "$1card_"), skin };
}

function tile(x: number, y: number, w: number, h: number, value: string, label: string, sub: string, t: { bg: string; ink: string; mute: string; tile: string; line: string; accent: string; chip: string }) {
  return `<g transform="translate(${x},${y})">
    <rect width="${w}" height="${h}" rx="18" fill="${t.tile}" stroke="${t.line}" stroke-width="1"/>
    <text x="20" y="52" font-family='${FONT}' font-size="34" font-weight="800" fill="${t.ink}" style="font-variant-numeric:tabular-nums">${esc(value)}</text>
    <text x="20" y="78" font-family='${FONT}' font-size="13" font-weight="700" fill="${t.ink}">${esc(label)}</text>
    <text x="20" y="98" font-family='${FONT}' font-size="12" font-weight="600" fill="${t.mute}">${esc(sub)}</text>
  </g>`;
}

let still = "";
/** The default character as he really looks, standing still: his picture in the character picker. */
export function defaultFigure(): string {
  if (still) return still;
  const { markup, skin } = poseBuddy({}, false);
  return (still = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${CX - 96} ${GROUND - 246} 192 252" width="192" height="252" style="${skin}"><style>${RIG_CSS}</style><g class="rg">${markup}</g></svg>`);
}

/** Standalone SVG for the day card. Character markup is posed from the live rig. */
export function dayCardSvg(stats: AgentDayStats, o: DayCardLook = {}): string {
  const theme = normalizeDayCardTheme(o.theme);
  const t = THEME[theme];
  const posed = poseBuddy(o);
  const date = new Date(stats.day + "T12:00:00").toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" });
  const who = o.name?.trim() ? `${esc(o.name.trim())}'s agents` : "Your agents today";
  const approvals = String(stats.allowed + stats.denied);
  const longest = fmtLongest(stats.longestRunMs);
  const mix = mixLine(stats.mix);
  const cost = stats.costUsd != null ? (stats.costUsd < 0.01 ? `$${stats.costUsd.toFixed(3)}` : `$${stats.costUsd.toFixed(2)}`) : "";
  const mixShown = stats.empty ? "No agent activity yet" : mix;
  const hint = stats.empty
    ? ["Nothing recorded yet today.", "Connect Claude Code, Codex or Cursor", "in Settings → Developers to light this up."]
    : [];
  const k = 0.50;
  const feet = H - 58;
  const tx = W - 36 - CX * k - 52;
  const ty = feet - GROUND * k;
  const figure = posed.sprite
    ? `<image href="${posed.sprite}" x="${W - 214}" y="${H - 268}" width="168" height="210" preserveAspectRatio="xMidYMax meet"/>`
    : `<g class="rg" transform="translate(${tx.toFixed(1)},${ty.toFixed(1)}) scale(${k})">${posed.markup}</g>`;

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" style="${posed.skin}">
    <style>${RIG_CSS}
      text { font-variant-numeric: tabular-nums; }
    </style>
    <rect width="${W}" height="${H}" rx="28" fill="${t.bg}"/>
    <rect x="14" y="14" width="${W - 28}" height="${H - 28}" rx="20" fill="none" stroke="${t.line}" stroke-width="1.2"/>
    <text x="40" y="58" font-family='${FONT}' font-size="13" font-weight="700" fill="${t.mute}" letter-spacing="1.4">${esc(date.toUpperCase())}</text>
    <text x="${W - 40}" y="58" text-anchor="end" font-family='${FONT}' font-size="13" font-weight="800" fill="${t.accent}" letter-spacing="0.6">Deskbud</text>
    <text x="40" y="104" font-family='${FONT}' font-size="32" font-weight="800" fill="${t.ink}">${who}</text>
    <text x="40" y="130" font-family='${FONT}' font-size="14" font-weight="600" fill="${t.mute}">A local recap of Claude Code, Codex and Cursor.</text>
    ${tile(40, 158, 270, 118, String(stats.tasksFinished), "Tasks finished", stats.tasksFinished ? "today" : "none yet", t)}
    ${tile(330, 158, 270, 118, approvals, "Approvals handled", approvalsSub(stats), t)}
    ${tile(40, 292, 270, 118, longest, "Longest run", stats.longestRunMs ? "from prompt to done" : "no finished run yet", t)}
    ${tile(330, 292, 270, 118, cost || "—", "Session cost", cost ? "Claude Code reported" : "not reported", t)}
    <rect x="40" y="430" width="360" height="92" rx="18" fill="${t.chip}"/>
    <text x="60" y="464" font-family='${FONT}' font-size="12" font-weight="800" fill="${t.accent}" letter-spacing="1.1">AGENT MIX</text>
    <text x="60" y="494" font-family='${FONT}' font-size="15" font-weight="700" fill="${t.ink}">${esc(mixShown.length > 42 ? mixShown.slice(0, 41) + "…" : mixShown)}</text>
    ${hint.map((line, i) => `<text x="40" y="${548 + i * 20}" font-family='${FONT}' font-size="13" font-weight="600" fill="${t.mute}">${esc(line)}</text>`).join("")}
    <clipPath id="cardClip"><rect x="14" y="14" width="${W - 28}" height="${H - 28}" rx="20"/></clipPath>
    <g clip-path="url(#cardClip)">${figure}</g>
    <text x="40" y="${H - 36}" font-family='${FONT}' font-size="12" font-weight="600" fill="${t.mute}">Made on this PC · no account, no upload</text>
  </svg>`;
}

export async function dayCardPng(svg: string, scale = 2): Promise<Uint8Array> {
  return comicPng(svg, scale);
}
