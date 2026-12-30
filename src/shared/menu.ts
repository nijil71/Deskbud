// The right-click menu is short on purpose: seven everyday things, a few more behind one line, and a box that
// finds everything else by typing. What's here is that "everything else": found by typing, and in the menu as
// a line of its own only if you add it (Settings → Right-click menu, settings.menuLines).

/** `live`: only there while it has something to show. `words`: other words people type for it. */
export const MENU_LINES = [
  { id: "day", label: "My day", hint: "Your day as a comic, notes for standup, the weekly report", words: "comic diary standup report week" },
  { id: "clipboard", label: "Things you copied", hint: "Your last 30 copies", words: "clipboard paste history copied link" },
  { id: "pinsnip", label: "Keep a picture on top", hint: "Take a part of the screen, and it floats over your other windows", words: "pin a snip float always on top" },
  { id: "bright", label: "Screen brightness", hint: "Every screen, once you have more than one", words: "brightness monitor dim light", live: true },
  { id: "updates", label: "Updates for your apps", hint: "While an app has a newer version", words: "app updates upgrade winget", live: true },
  { id: "ports", label: "Dev servers", hint: "While one runs: open it, or stop it", words: "ports localhost", live: true },
  { id: "weather", label: "Weather", hint: "In your city", words: "rain forecast temperature" },
  { id: "news", label: "News", hint: "A story from Hacker News", words: "hacker headlines" },
  { id: "nap", label: "Take a nap", hint: "He sleeps until you wake him", words: "sleep wake up" },
  { id: "surprise", label: "Do a trick", hint: "He juggles, does magic or something else", words: "surprise me random" },
  { id: "crazy", label: "Go crazy", hint: "A stunt, like a loop on his jetpack", words: "stunt jetpack fireworks ninja" },
  { id: "lab", label: "All his animations", hint: "Play any of them", words: "animations moves" },
] as const satisfies readonly { id: string; label: string; hint: string; words: string; live?: boolean }[];
export type MenuLineId = (typeof MENU_LINES)[number]["id"];

/** What he keeps an eye on and shows by himself; each can be switched off (settings.menu). */
export const MENU_WATCH = [
  { id: "claude", label: "Claude needs you", hint: "A line at the top of the menu when a Claude Code session waits for you" },
  { id: "updates", label: "Look for app updates", hint: "He asks winget every 6 hours, and tells you at most once a day" },
  { id: "ports", label: "Look for dev servers", hint: "A button beside his head while one runs" },
] as const;
export type MenuWatchId = (typeof MENU_WATCH)[number]["id"];
export const MENU_DEFAULTS: Record<string, boolean> = Object.fromEntries(MENU_WATCH.map((m) => [m.id, true]));

export const menuShows = (menu: Record<string, boolean> | undefined, id: MenuWatchId): boolean => menu?.[id] !== false;

/** What the menu showed straight away by itself before it got short: not something you picked. */
const FIRST_BEFORE = ["ports", "updates", "bright", "copytext", "pinsnip", "studio", "phone", "launcher", "day", "place"];
/** Saved before the menu got short: a line you moved up into it yourself stays a line of its own, and the
 *  three things you could switch off stay off. Everything else is found by typing. */
export function shorterMenu(s: { menu?: Record<string, boolean>; menuFirst?: Record<string, boolean>; menuLines?: string[] }) {
  const ids = MENU_LINES.map((m) => m.id as string), up = s.menuFirst;
  if (up) s.menuLines = [...new Set([...(s.menuLines ?? []), ...ids.filter((id) => up[id] === true && s.menu?.[id] !== false && !FIRST_BEFORE.includes(id))])];
  delete s.menuFirst;
  s.menuLines = (s.menuLines ?? []).filter((id) => ids.includes(id));
  s.menu = Object.fromEntries(MENU_WATCH.map((m) => [m.id, menuShows(s.menu, m.id)]));
}
