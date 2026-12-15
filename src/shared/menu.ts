// The right-click menu's list section: which entries exist and which are on by default.
// Settings → "Right-click menu" lets you switch each one on or off (settings.menu[id]).
// The big tiles (Focus, Note, Snip), the header buttons, the mode picker and the switches are always there;
// "Download copied link" still appears on its own when there is one.

export const MENU_ITEMS = [
  { id: "claude", label: "Claude sessions", icon: "laptop", on: true, hint: "Only while a Claude Code session is working or needs you" },
  { id: "weather", label: "Weather", icon: "cloud", on: true },
  { id: "news", label: "News", icon: "news", on: true },
  { id: "ports", label: "Dev servers", icon: "plug", on: true, hint: "Only while one is running: what's on which port, with Stop" },
  { id: "updates", label: "App updates", icon: "download", on: true, hint: "Only when apps have updates: update them in one click (uses winget)" },
  { id: "bright", label: "Brightness", icon: "sun", on: true, hint: "Every screen's brightness, external monitors too" },
  { id: "copytext", label: "Copy text", icon: "copy", on: true },
  { id: "pinsnip", label: "Pin a snip", icon: "camera", on: true, hint: "Snip an area and keep it floating on top" },
  { id: "phone", label: "Phone", icon: "phone", on: true, hint: "Only once Telegram is linked (Settings → Phone): send text, links and files to your phone" },
  { id: "clipboard", label: "Clipboard", icon: "clipboard", on: false },
  { id: "reminders", label: "Reminders", icon: "clock", on: false },
  { id: "noise", label: "Background noise", icon: "volume", on: true, hint: "Brown noise, rain or waves, any time" },
  { id: "day", label: "My day", icon: "comic", on: true },
  { id: "brief", label: "Today's brief", icon: "calendar", on: true, hint: "Meetings ahead, your longest free stretch, GitHub and loose ends" },
  { id: "launcher", label: "Launcher", icon: "rocket", on: true },
  { id: "nap", label: "Nap / Wake up", icon: "moon", on: true },
  { id: "surprise", label: "Surprise me", icon: "dice", on: true },
  { id: "crazy", label: "Go crazy", icon: "zap", on: true, hint: "A random stunt: jetpack loop, headspin, DVD bounce, zoomies, ninja, fireworks" },
  { id: "lab", label: "Animation lab", icon: "film", on: false },
] as const;

export type MenuItemId = (typeof MENU_ITEMS)[number]["id"];

export const MENU_DEFAULTS: Record<string, boolean> = Object.fromEntries(MENU_ITEMS.map((m) => [m.id, m.on]));

/** Is this entry switched on? Unknown or missing ids fall back to the catalogue default. */
export function menuShows(menu: Record<string, boolean> | undefined, id: MenuItemId): boolean {
  const v = menu?.[id];
  return typeof v === "boolean" ? v : MENU_DEFAULTS[id];
}
