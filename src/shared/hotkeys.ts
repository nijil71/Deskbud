// His hotkeys: what each does, the keys it starts with, and the ones you chose instead
// (Settings → Him → Hotkeys; settings.hotkeys). Rust takes them (src-tauri/src/hotkeys.rs). Any text that
// names one writes {{id}} and goes through withKeys(), so it always says the keys you really have.

export const HOTKEYS = [
  { id: "launcher", keys: "Ctrl+Alt+Space", label: "Ask or find anything", hint: "The box in his menu: apps, folders, sites, his own tools, or something for him to do." },
  { id: "mic", keys: "Ctrl+Alt+M", label: "Mute my microphone", hint: "In every app. A red tag shows next to your buddy while it's muted." },
  { id: "pin", keys: "Ctrl+Alt+T", label: "Keep a window on top", hint: "Handy for a call, a calculator or notes. Press again to let go." },
  { id: "paste", keys: "Ctrl+Alt+V", label: "Paste as plain text", hint: "Without fonts, colours or links." },
  { id: "answer", keys: "Ctrl+Alt+J", label: "Go to what he's saying", hint: "A question, a permission request or his last message. Tab moves, Esc goes back." },
  { id: "writing", keys: "Ctrl+Alt+R", label: "Text actions", hint: "On the text you've selected.", ai: true },
  { id: "fix", keys: "Ctrl+Alt+F", label: "Fix where I'm typing", hint: "Spelling and grammar in the box you're in.", ai: true },
  { id: "autofix", keys: "Ctrl+Alt+Shift+F", label: "Typo fixing on or off", hint: "Switches Fix typos as I type.", ai: true },
  { id: "talk", keys: "Ctrl+Alt+B", label: "Hold to talk to him", hint: "Let go when you've said it.", ai: true },
] as const satisfies readonly { id: string; keys: string; label: string; hint: string; ai?: true }[];

export type HotkeyId = (typeof HOTKEYS)[number]["id"];

export const HOTKEY_DEFAULTS: Record<string, string> = Object.fromEntries(HOTKEYS.map((h) => [h.id, h.keys]));

let now: Record<string, string> = HOTKEY_DEFAULTS;
/** settings were read or changed (settings.ts calls this in every window) */
export function useHotkeys(keys: Record<string, string> | undefined) { now = { ...HOTKEY_DEFAULTS, ...keys }; }
/** the keys an action has now: "Ctrl+Alt+M" */
export const keysOf = (id: HotkeyId) => now[id];
/** "Ctrl+Alt+M" as key caps */
export const keyCaps = (keys: string) => keys.split("+").map((k) => `<kbd>${k}</kbd>`).join(" + ");
/** {{mic}} → Ctrl+Alt+M; {{kbd:mic}} → the same as key caps */
export const withKeys = (text: string) => text.replace(/\{\{(kbd:)?(\w+)\}\}/g, (m, kbd, id) => (id in now ? (kbd ? keyCaps(now[id]) : now[id]) : m));

/** The keys of his that another app has. */
export const takenKeys = (all: { id: HotkeyId; state: string }[] | null, keys: (id: HotkeyId) => string) => (all ?? []).filter((s) => s.state === "taken").map((s) => keys(s.id));
export function takenLine(keys: string[]): string {
  const l = keys.length > 1 ? `${keys.slice(0, -1).join(", ")} and ${keys[keys.length - 1]}` : keys[0];
  return `Another app already uses ${l}, so ${keys.length > 1 ? "those don't" : "it doesn't"} reach me. Pick other keys?`;
}

// ------------------------------------------------------------------ recording new keys

const NAMED: Record<number, string> = { 32: "Space", 33: "PageUp", 34: "PageDown", 35: "End", 36: "Home", 37: "Left", 38: "Up", 39: "Right", 40: "Down", 45: "Insert" };

/** `code` is the event's keyCode: Windows' own number for the key, which is what a hotkey is taken by
 *  (e.key is no use here: with Ctrl+Alt down it's whatever AltGr types). */
export interface Pressed { ctrl: boolean; alt: boolean; shift: boolean; meta: boolean; code: number }

/** What you're holding, as keys: finished, still only modifiers, or not usable (and why). */
export function comboFrom(p: Pressed): { keys: string } | { holding: string } | { error: string } {
  const mods = [p.ctrl && "Ctrl", p.alt && "Alt", p.shift && "Shift"].filter(Boolean) as string[];
  if ([16, 17, 18, 91, 92].includes(p.code)) return { holding: mods.join("+") };
  if (p.meta) return { error: "Windows keeps the Windows key for itself" };
  const f = p.code >= 112 && p.code <= 135;
  const key = NAMED[p.code] ?? (f ? `F${p.code - 111}` : (p.code >= 65 && p.code <= 90) || (p.code >= 48 && p.code <= 57) ? String.fromCharCode(p.code) : "");
  if (!key || key === "F12") return { error: "Use a letter, a number, an arrow or an F-key" };
  if (key === "F4" && mods.length === 1 && !p.shift) return { error: "That closes windows. Pick another" };
  if (mods.length < 2 && !(f && mods.length === 1)) return { error: "Hold two of Ctrl, Alt and Shift, so no other app loses its shortcut" };
  return { keys: [...mods, key].join("+") };
}
