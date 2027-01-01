import "./character-preview.css";
import { BEHAVIOR_ASSET_STATE, findCharacter, isReservedCharId, resolvedAssetState, type CharacterPack } from "../shared/characters";
import { CHARACTER_STATES, CHARACTER_STATE_LABELS, type CharacterState } from "../shared/character-state.ts";
import { characterBounds, normalizeCharacterGeometry, type CharacterRect } from "../shared/character-geometry.ts";
import type { Settings } from "../shared/settings";
import { mountPreview } from "./preview";
import { openSheet } from "./viewer";

interface CharacterPreviewOptions {
  character: string;
  settings: Settings;
  pack?: CharacterPack;
  apply: (id: string) => Promise<void>;
}
const PREVIEW_POLL_MS = 80;
const PREVIEW_POLL_LIMIT = 30;
const MAX_PREVIEW_SCALE = 1.8;
const PREVIEW_ERROR_PATTERN = /^Error:\s*/;

/** Reuses the live rig and native sheet; trying a pack never changes the selected character. */
export function openCharacterPreview(options: CharacterPreviewOptions): HTMLDialogElement {
  const pack = options.pack ?? findCharacter(options.character);
  const liveRig = !pack || isReservedCharId(pack.id);
  const stateOptions = CHARACTER_STATES.map((state: CharacterState): string => `<option value="${state}">${CHARACTER_STATE_LABELS[state]}</option>`).join("");
  const coverage = CHARACTER_STATES.map((state: CharacterState): string => `<tr><th scope="row">${CHARACTER_STATE_LABELS[state]}</th><td>${liveRig ? "Live character pose" : resolvedAssetState(pack, BEHAVIOR_ASSET_STATE[state])}</td></tr>`).join("");
  const dialog = openSheet(`${pack?.name ?? "Default"} preview`, `
    <div class="character-controls">
      <label>State<select data-state>${stateOptions}</select></label>
      <label>Background<select data-background><option value="light">Light</option><option value="dark">Dark</option><option value="busy">Busy wallpaper</option></select></label>
      <label>Preview size<select data-size><option value="0.8">Small</option><option value="1" selected>Normal</option><option value="1.8">Large</option></select></label>
      <label>Facing<select data-facing><option value="right">Right</option><option value="left">Left</option></select></label>
      <label>Lean<select data-lean><option value="0">Upright</option><option value="-20">Left</option><option value="20">Right</option></select></label>
    </div>
    <div class="character-stage" data-background="light" role="img" aria-label="Character preview"></div>
    <p class="character-notice" data-description></p>
    <details class="character-coverage"><summary>Compatibility and state fallbacks</summary><p data-geometry></p><p>Missing artwork uses the listed fallback. Animated images use one decoded frame for automatic pointer bounds; pack authors should supply a hit area covering every frame. Preview sizes are relative, not a Windows DPI test.</p><table><thead><tr><th>Meaning</th><th>Artwork used</th></tr></thead><tbody>${coverage}</tbody></table></details>`,
    `<span class="sheet-say" role="status" aria-live="polite">Loading preview…</span><button type="button" class="btn" data-cancel>Cancel</button><button type="button" class="btn primary" data-apply disabled>${options.pack ? "Import and use" : "Use character"}</button>`);
  dialog.classList.add("character-sheet");
  const stage = dialog.querySelector<HTMLElement>(".character-stage")!;
  const status = dialog.querySelector<HTMLElement>(".sheet-say")!;
  const description = dialog.querySelector<HTMLElement>("[data-description]")!;
  const apply = dialog.querySelector<HTMLButtonElement>("[data-apply]")!;
  const stateSelect = dialog.querySelector<HTMLSelectElement>("[data-state]")!;
  const sizeSelect = dialog.querySelector<HTMLSelectElement>("[data-size]")!;
  const facingSelect = dialog.querySelector<HTMLSelectElement>("[data-facing]")!;
  const leanSelect = dialog.querySelector<HTMLSelectElement>("[data-lean]")!;
  const backgroundSelect = dialog.querySelector<HTMLSelectElement>("[data-background]")!;
  const preview = mountPreview(stage);
  const geometry = normalizeCharacterGeometry(pack?.geometry);
  dialog.querySelector<HTMLElement>("[data-geometry]")!.textContent = liveRig ? "Built-in character: live poses and attached props." : `Canvas ${geometry.width} × ${geometry.height}; anchor ${geometry.anchor.x}, ${geometry.anchor.y}. Pointer area: ${geometry.hitArea ? "explicit pack metadata" : "automatic opaque artwork bounds"}.`;
  let attempts = 0, poll = 0, pending = false;
  const selectedState = (): CharacterState => stateSelect.value as CharacterState;
  const check = (): void => {
    const result = preview.inspect();
    apply.disabled = pending || !result.loaded;
    status.textContent = result.loaded ? "Preview only. Your current character is unchanged." : attempts >= PREVIEW_POLL_LIMIT ? "This artwork could not be displayed. Choose another state or cancel." : "Loading preview…";
    description.textContent = `${CHARACTER_STATE_LABELS[selectedState()]}${liveRig ? "" : ` · artwork: ${resolvedAssetState(pack, BEHAVIOR_ASSET_STATE[selectedState()])}`}${result.touchesFrame ? " · Artwork touches its image edge; check for clipping in the source." : ""}`;
    attempts++;
    if (!result.loaded && attempts <= PREVIEW_POLL_LIMIT) poll = window.setTimeout(check, PREVIEW_POLL_MS);
  };
  const fit = (): void => {
    const canvas = liveRig ? { ...geometry, width: 280, height: 340 } : geometry;
    const rect = { x: -canvas.width * canvas.anchor.x, y: -canvas.height * canvas.anchor.y, w: canvas.width, h: canvas.height };
    const maximumScale = (liveRig ? 1 : pack.scale) * MAX_PREVIEW_SCALE;
    const envelopes = [-20, 0, 20].flatMap((rotation: number): CharacterRect[] => [-1, 1].map((direction: number): CharacterRect => characterBounds(rect, { x: 0, y: 0, rotation, scaleX: direction * maximumScale, scaleY: maximumScale })));
    const horizontal = Math.max(...envelopes.map((bounds: CharacterRect): number => Math.max(Math.abs(bounds.x), Math.abs(bounds.x + bounds.w)))) * 2;
    const top = Math.min(...envelopes.map((bounds: CharacterRect): number => bounds.y));
    const bottom = Math.max(...envelopes.map((bounds: CharacterRect): number => bounds.y + bounds.h));
    const scale = Math.min(0.62, (stage.clientWidth - 32) / horizontal, (stage.clientHeight - 40) / (bottom - top));
    preview.fit(scale, 20 + scale * bottom);
  };
  const showState = (): void => {
    window.clearTimeout(poll); attempts = 0;
    apply.disabled = true; preview.state(selectedState()); poll = window.setTimeout(check, PREVIEW_POLL_MS);
  };
  const resize = (): void => {
    preview.look({ ...options.settings, character: options.character, pack: options.pack, size: Number(sizeSelect.value) });
    fit(); showState();
  };
  const orient = (): void => { preview.orientation({ left: facingSelect.value === "left", rotation: Number(leanSelect.value) }); };
  const background = (): void => { stage.dataset.background = backgroundSelect.value; };
  const cancel = (): void => dialog.close();
  const confirm = async (): Promise<void> => {
    pending = true; apply.disabled = true; status.textContent = "Saving character…";
    try { await options.apply(options.character); dialog.close(); }
    catch (error: unknown) { status.textContent = String(error).replace(PREVIEW_ERROR_PATTERN, ""); pending = false; apply.disabled = !preview.inspect().loaded; }
  };
  const cleanup = (): void => { window.clearTimeout(poll); observer.disconnect(); preview.destroy(); };
  const observer = new ResizeObserver(fit); observer.observe(stage);
  stateSelect.onchange = showState; sizeSelect.onchange = resize; facingSelect.onchange = orient; leanSelect.onchange = orient; backgroundSelect.onchange = background;
  dialog.querySelector<HTMLButtonElement>("[data-cancel]")!.onclick = cancel;
  apply.onclick = confirm;
  dialog.addEventListener("close", cleanup, { once: true });
  resize();
  return dialog;
}
