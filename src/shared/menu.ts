// The right-click menu's list section: which entries exist, which are on by default, and which show
// straight away instead of waiting behind "More…". In the order the menu lists them.
// Settings → Right-click menu puts each one in the menu, under More, or off (settings.menu[id] and
// settings.menuFirst[id]).
// The big tiles (Focus, Note, Snip), the header buttons, the mode picker and the switches are always there;
// So is the box at the top: typing in it finds all of these, on or off, and everything in the Launcher.
// "Download copied link" still appears on its own when there is one.

/** `kind`: "alert" and "switch" entries have a place of their own in the menu, so they're only on or off.
 *  `live`: only there while it has something to show. */
export const MENU_ITEMS = [
  { id: "claude", label: "Claude sessions", icon: "laptop", on: true, kind: "alert", live: true, hint: "While a session is working or needs you" },
  { id: "ports", label: "Dev servers", icon: "plug", on: true, first: true, live: true, hint: "While one runs: its port, and Stop" },
  { id: "updates", label: "App updates", icon: "download", on: true, first: true, live: true, hint: "When apps have updates (uses winget)" },
  { id: "bright", label: "Brightness", icon: "sun", on: true, first: true, live: true, hint: "With a second screen" },
  { id: "copytext", label: "Copy text", icon: "copy", on: true, first: true, hint: "Copies the text in an area you snip" },
  { id: "pinsnip", label: "Pin a snip", icon: "monitor", on: true, first: true, hint: "Keeps a snip floating on top" },
  { id: "studio", label: "Capture Studio", icon: "camera", on: true, first: true, hint: "Your last snips: hide private info, add a background" },
  { id: "phone", label: "Phone", icon: "phone", on: true, live: true, hint: "Once Telegram is linked under Phone" },
  { id: "clipboard", label: "Clipboard", icon: "clipboard", on: false, hint: "Your last 30 copies" },
  { id: "reminders", label: "Reminders", icon: "clock", on: false, hint: "Water, stretch and eye breaks" },
  { id: "day", label: "My day", icon: "comic", on: true, first: true, hint: "Comic, standup notes, weekly report" },
  { id: "place", label: "Hold my place", icon: "bookmark", on: true, hint: "Leave yourself a line, and he brings you back" },
  { id: "brief", label: "Today's brief", icon: "calendar", on: true, hint: "Meetings, free time and loose ends" },
  { id: "weather", label: "Weather", icon: "cloud", on: true, hint: "The weather in your city" },
  { id: "news", label: "News", icon: "news", on: true, hint: "A story from Hacker News" },
  { id: "nap", label: "Nap", icon: "moon", on: true, hint: "He naps until you wake him" },
  { id: "surprise", label: "Surprise me", icon: "dice", on: true, hint: "A random trick" },
  { id: "crazy", label: "Go crazy", icon: "zap", on: true, hint: "A random stunt, like a jetpack loop" },
  { id: "lab", label: "Animations", icon: "film", on: false, hint: "Play any of his animations" },
  { id: "noise", label: "Background noise", icon: "volume", on: true, kind: "switch", hint: "Brown noise, rain or waves, any time" },
] as const satisfies readonly { id: string; label: string; icon: string; on: boolean; hint: string; first?: boolean; live?: boolean; kind?: "alert" | "switch" }[];

export type MenuItemId = (typeof MENU_ITEMS)[number]["id"];
/** where an entry is: in the menu, behind "More…", or nowhere */
export type MenuPlace = "menu" | "more" | "off";

export const MENU_DEFAULTS: Record<string, boolean> = Object.fromEntries(MENU_ITEMS.map((m) => [m.id, m.on]));
export const MENU_FIRST_DEFAULTS: Record<string, boolean> = Object.fromEntries(MENU_ITEMS.map((m) => [m.id, "first" in m]));

/** What showed straight away before the menu had its box to type in. */
const FIRST_BEFORE = ["ports", "updates", "bright", "copytext", "pinsnip", "studio", "phone", "launcher", "day", "place"];
/** Saved before the box: the Launcher entry goes (the box does that), and a menu you never rearranged gets the
 *  shorter list. One you did stays as you left it. */
export function shorterMenu(s: { menu?: Record<string, boolean>; menuFirst?: Record<string, boolean> }) {
  const f = s.menuFirst;
  if (f && "launcher" in f) {
    if (Object.keys(f).every((k) => f[k] === FIRST_BEFORE.includes(k))) s.menuFirst = { ...MENU_FIRST_DEFAULTS };
    else delete f.launcher;
  }
  if (s.menu) delete s.menu.launcher;
}

/** Is this entry switched on? Unknown or missing ids fall back to the catalogue default. */
export function menuShows(menu: Record<string, boolean> | undefined, id: MenuItemId): boolean {
  const v = menu?.[id];
  return typeof v === "boolean" ? v : MENU_DEFAULTS[id];
}

export function menuPlace(s: { menu?: Record<string, boolean>; menuFirst?: Record<string, boolean> }, id: MenuItemId): MenuPlace {
  if (!menuShows(s.menu, id)) return "off";
  const v = s.menuFirst?.[id];
  return (typeof v === "boolean" ? v : MENU_FIRST_DEFAULTS[id]) ? "menu" : "more";
}

/** The list as the menu draws it: what shows straight away, and what waits behind "More…". One leftover
 *  isn't worth a "More…" row of its own, so it joins the list. */
export function splitMenu<T>(list: T[], place: (t: T) => MenuPlace): { first: T[]; rest: T[] } {
  const first = list.filter((t) => place(t) === "menu"), rest = list.filter((t) => place(t) === "more");
  return rest.length <= 1 ? { first: [...first, ...rest], rest: [] } : { first, rest };
}
