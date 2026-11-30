// The right-click menu's list section: which entries exist and which are on by default.
// Settings → "Right-click menu" lets you switch each one on or off (settings.menu[id]).
// The big tiles (Focus, Note, Snip), the header buttons, the mode picker and the switches are always there;
// "Go to other screen" and "Download copied link" still appear on their own when they apply.

export const MENU_ITEMS = [
  { id: "claude", label: "Claude sessions", icon: "laptop", on: true, hint: "Only while a Claude Code session is working or needs you" },
  { id: "weather", label: "Weather", icon: "cloud", on: true },
  { id: "news", label: "News", icon: "news", on: true },
  { id: "copytext", label: "Copy text", icon: "copy", on: true },
  { id: "clipboard", label: "Clipboard", icon: "clipboard", on: false },
  { id: "reminders", label: "Reminders", icon: "clock", on: false },
  { id: "day", label: "My day", icon: "comic", on: true },
  { id: "launcher", label: "Launcher", icon: "rocket", on: true },
  { id: "nap", label: "Nap / Wake up", icon: "moon", on: true },
  { id: "surprise", label: "Surprise me", icon: "dice", on: true },
  { id: "lab", label: "Animation lab", icon: "film", on: false },
] as const;

export type MenuItemId = (typeof MENU_ITEMS)[number]["id"];

export const MENU_DEFAULTS: Record<string, boolean> = Object.fromEntries(MENU_ITEMS.map((m) => [m.id, m.on]));

/** Is this entry switched on? Unknown or missing ids fall back to the catalogue default. */
export function menuShows(menu: Record<string, boolean> | undefined, id: MenuItemId): boolean {
  const v = menu?.[id];
  return typeof v === "boolean" ? v : MENU_DEFAULTS[id];
}
