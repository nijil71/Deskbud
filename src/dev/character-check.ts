import "./tauri-stub";
import { invoke } from "@tauri-apps/api/core";
import "../style.css";
import "../panel/panel.css";
import { Buddy } from "../buddy/buddy";
import { registerCore } from "../buddy/anims/core";
import { registerLife } from "../buddy/anims/life";
import { registerPlay } from "../buddy/anims/play";
import { registerWork } from "../buddy/anims/work";
import { registerVoice, type VoiceState } from "../buddy/anims/voice";
import { registerClaude, type ClaudeNow } from "../buddy/anims/claude";
import { parseCharacter, type CharacterPack } from "../shared/characters";
import { CHARACTER_STATES, type CharacterState } from "../shared/character-state.ts";
import { DEFAULTS } from "../shared/settings";
import { setMotion } from "../shared/stillness";
import { openCharacterPreview } from "../panel/character-preview";
import { CX, GROUND } from "../buddy/rig";
import { setOdo, dustAway, odoHtml } from "../panel/motion-ui";
import { collapseAway } from "../panel/micro-ui";

interface CheckResult { name: string; passed: boolean; error?: string }
interface SleepProbe { frames: number; targetFps: number[]; actualFps: number; activeEffects: boolean }
interface CheckReport { ready: boolean; checks: CheckResult[]; sleep?: SleepProbe }
declare global { interface Window { characterCheck?: CheckReport; characterPreviewDemo?: () => Promise<void> } }
const report: CheckReport = { ready: false, checks: [] }; window.characterCheck = report;
const INVALID_NUMBER_PATTERN = /NaN|Infinity/;
const wait = (milliseconds: number): Promise<void> => new Promise((resolve: () => void): number => window.setTimeout(resolve, milliseconds));
const assert = (condition: boolean, message: string): void => { if (!condition) throw new Error(message); };
async function check(name: string, operation: () => void | Promise<void>): Promise<void> {
  try { await operation(); report.checks.push({ name, passed: true }); }
  catch (error: unknown) { report.checks.push({ name, passed: false, error: String(error) }); }
}
async function makeBuddy(): Promise<Buddy> {
  const host = document.createElement("div"); document.getElementById("live")!.appendChild(host);
  const buddy = new Buddy(host); buddy.silent = true;
  registerCore(buddy); registerLife(buddy); registerPlay(buddy); registerWork(buddy); registerVoice(buddy); registerClaude(buddy);
  await buddy.world.init(); buddy.time = 10; return buddy;
}
function step(buddy: Buddy, delta: number): void {
  buddy.time += delta; (buddy as unknown as { tick: (delta: number) => void }).tick(delta);
}
function fixturePack(): CharacterPack {
  const svg = (color: string): { kind: string; mime: string; src: string } => ({ kind: "svg", mime: "image/svg+xml", src: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><rect x="20" y="10" width="160" height="80" fill="${color}"/></svg>` });
  return parseCharacter({ id: "fixture-pack", name: "Fixture", states: { idle: svg("#f4c38a"), sleep: svg("#6688bb"), working: svg("#3c8"), alert: svg("#f80"), happy: svg("#f78") } })!;
}
const pack = fixturePack();
for (const fps of [30, 10]) {
  await check(`real rig transitions, props and finite poses at ${fps} fps`, async (): Promise<void> => {
    const buddy = await makeBuddy();
    const scenarios: { action: string; args?: object; state: CharacterState; prop?: string }[] = [
      { action: "menuHold", args: { pose: "drink" }, state: "neutral", prop: "bottle" },
      { action: "menuHold", args: { pose: "sleep" }, state: "resting" },
      { action: "menuHold", args: { pose: "read" }, state: "working", prop: "book" },
      { action: "menuHold", args: { pose: "thumb" }, state: "success" },
      { action: "stretch", state: "neutral" },
    ];
    for (const scenario of scenarios) {
      void buddy.play(scenario.action, scenario.args, { force: true });
      let propSeen = !scenario.prop;
      for (let frame = 0; frame < fps * 3; frame++) {
        step(buddy, 1 / fps);
        for (const value of Object.values(buddy.pose)) if (typeof value === "number") assert(Number.isFinite(value), `${scenario.action}: nonfinite pose`);
        assert(!INVALID_NUMBER_PATTERN.test(buddy.rig.svg.outerHTML), `${scenario.action}: invalid SVG transform`);
        if (scenario.prop === buddy.pose.propR || scenario.prop === buddy.pose.propL) propSeen = true;
        if (scenario.action === "menuHold") assert(buddy.characterState === scenario.state, `${scenario.action}/${scenario.args ? JSON.stringify(scenario.args) : ""}: ${buddy.characterState}`);
      }
      assert(propSeen, `${scenario.action}: missing attached ${scenario.prop}`);
    }
    buddy.setHidden(true);
  });
}
await check("voice and coding-agent meanings follow the displayed phase", async (): Promise<void> => {
  const buddy = await makeBuddy(); let voiceState: VoiceState = "listen";
  void buddy.play("voice", { get: () => ({ state: voiceState, level: 0 }), calm: true }, { force: true });
  const phases: [VoiceState, CharacterState][] = [["listen", "listening"], ["think", "thinking"], ["do", "working"], ["done", "success"], ["huh", "failure"]];
  for (const [phase, expected] of phases) { voiceState = phase; step(buddy, 0.1); assert(buddy.characterState === expected, `voice ${phase}: ${buddy.characterState}`); }
  for (const state of ["working", "waiting"] as const) {
    const now: ClaudeNow = { key: "fixture", state, act: "think", actAt: Date.now() };
    void buddy.play("claudeWork", { get: () => now }, { force: true }); step(buddy, 0.1);
    assert(buddy.characterState === (state === "waiting" ? "permission" : "thinking"), `agent ${state}`);
  }
});
await check("sprite pointer bounds track real CSS drawing, flip, scale and lean", async (): Promise<void> => {
  const buddy = await makeBuddy(); buddy.setCharacter(pack); await wait(100);
  assert(!buddy.sprite.touchesFrame, "SVG transparent margins were lost");
  for (const scale of [0.4, 1, 1.8, 2.2]) for (const face of [-1, 1]) for (const rotation of [-25, 0, 30]) {
    Object.assign(buddy.pose, { x: 0, y: 0, sx: 1, sy: 1, face, rot: rotation }); pack.scale = scale;
    buddy.sprite.render(buddy.pose, "neutral");
    const bounds = buddy.sprite.bbox(buddy.pose);
    assert(bounds.w > 0 && bounds.h > 0, "artwork has no pointer bounds");
    const radians = rotation * Math.PI / 180;
    const middle = { x: CX + 50 * scale * Math.sin(radians), y: GROUND - 50 * scale * Math.cos(radians) };
    assert(buddy.sprite.contains(buddy.pose, middle), "visible artwork center misses pointer");
    assert(!buddy.sprite.contains(buddy.pose, { x: middle.x + 1000, y: middle.y }), "distant pointer captured");
    assert(buddy.sprite.el.style.transform.includes(`scale(${scale * face}, ${scale})`), "CSS scale differs from pointer scale");
  }
  pack.scale = 1;
  void buddy.play("menuHold", { pose: "drink" }, { force: true });
  for (let frame = 0; frame < 40; frame++) step(buddy, 0.1);
  assert(buddy.characterState === "neutral" && buddy.sprite.el.alt === "Fixture: Ready", "awake drink selected sleep image");
});
await check("preview is isolated, complete and handles failed saves", async (): Promise<void> => {
  let attempts = 0;
  const apply = async (): Promise<void> => { attempts++; throw new Error("Fixture save failed"); };
  const dialog = openCharacterPreview({ character: pack.id, pack, settings: DEFAULTS, apply });
  await wait(160);
  const state = dialog.querySelector<HTMLSelectElement>("[data-state]")!, button = dialog.querySelector<HTMLButtonElement>("[data-apply]")!;
  assert(!button.disabled, "decoded pack cannot be applied");
  for (const meaning of CHARACTER_STATES) {
    state.value = meaning; state.dispatchEvent(new Event("change")); await wait(100);
    assert(dialog.querySelector(".character-stage [data-character-state]")?.getAttribute("data-character-state") === meaning, `preview missing ${meaning}`);
  }
  for (const [selector, value] of [["[data-size]", "1.8"], ["[data-facing]", "left"], ["[data-lean]", "20"], ["[data-background]", "busy"]]) {
    const control = dialog.querySelector<HTMLSelectElement>(selector)!; control.value = value; control.dispatchEvent(new Event("change"));
  }
  await wait(150); button.click(); await wait(30);
  assert(attempts === 1 && dialog.open && dialog.textContent!.includes("Fixture save failed"), "failed save should stay recoverable");
  assert(DEFAULTS.character === "builtin", "preview mutated selection");
  dialog.querySelector<HTMLDetailsElement>("details")!.open = true;
  await wait(30);
  assert(dialog.getBoundingClientRect().height <= innerHeight - 30, "expanded compatibility cannot fit the viewport");
  assert(getComputedStyle(dialog).overflowY === "auto", "expanded compatibility is not scrollable");
  dialog.querySelector<HTMLButtonElement>("[data-cancel]")!.click();
  await wait(50);
  assert(!dialog.isConnected, "preview did not clean up");
});
await check("reduced motion freezes imported imagery without losing state labels", async (): Promise<void> => {
  setMotion("less"); const buddy = await makeBuddy(); buddy.setCharacter(pack); await wait(100);
  buddy.sprite.render(buddy.pose, "thinking"); await wait(100);
  assert(buddy.sprite.el.src.startsWith("data:image/png"), "reduced image not frozen");
  assert(buddy.sprite.el.alt === "Fixture: Thinking", "frozen fallback loses meaning");
  setMotion("full"); buddy.sprite.render(buddy.pose, "thinking"); await wait(100);
  assert(buddy.sprite.el.src.startsWith("data:image/svg+xml"), "full motion did not restore source");
});
await check("frequent utility changes commit immediately", async (): Promise<void> => {
  const host = document.createElement("div"); document.body.appendChild(host); host.innerHTML = odoHtml("9m"); setOdo(host, "10m");
  assert(host.textContent === "10m", "stat update delayed");
  const row = document.createElement("div"); host.appendChild(row); void dustAway(row); assert(!row.isConnected, "delete waits for animation");
  const other = document.createElement("div"); host.appendChild(other); void collapseAway(other); assert(!other.isConnected, "collapse waits for layout animation"); host.remove();
});
await check("settled live sleep remains at 10 fps with visible Z effects", async (): Promise<void> => {
  const buddy = await makeBuddy(); void buddy.play("sleep", undefined, { force: true }); buddy.start();
  await wait(2000);
  const intervals: number[] = [], targets = new Set<number>(); let activeEffects = false;
  buddy.probe = (interval: number, _cost: number, target: number): void => { intervals.push(interval); targets.add(target); activeEffects ||= buddy.fx.active; };
  await wait(4000); buddy.probe = undefined; buddy.setHidden(true);
  report.sleep = { frames: intervals.length, targetFps: [...targets], actualFps: 1000 / (intervals.reduce((total: number, interval: number): number => total + interval, 0) / intervals.length), activeEffects };
  assert(intervals.length >= 25 && targets.size === 1 && targets.has(10) && activeEffects, JSON.stringify(report.sleep));
});
report.ready = true;
document.getElementById("results")!.textContent = JSON.stringify(report, null, 2);

window.characterPreviewDemo = async (): Promise<void> => {
  const characters = await invoke<unknown[]>("characters_list");
  const demo = parseCharacter(characters[0])!;
  document.getElementById("live")!.hidden = true;
  openCharacterPreview({ character: demo.id, pack: demo, settings: DEFAULTS, apply: async (): Promise<void> => {} });
};
