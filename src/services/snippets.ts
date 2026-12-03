// Text shortcuts, the pure part (the typing side is src-tauri/src/expand.rs). Tested in tests/github.test.ts.

export interface Snippet { abbr: string; text: string }

export const SNIPPET_DEFAULTS: Snippet[] = [
  { abbr: ";date", text: "{date}" },
  { abbr: ";time", text: "{time}" },
  { abbr: ";shrug", text: "¯\\_(ツ)_/¯" },
];

/** Same rules as expand.rs: 2–32 characters, no spaces. Returns why not, or "" if it's fine. */
export function abbrProblem(abbr: string): string {
  const a = abbr.trim(), n = [...a].length;
  if (!a) return "Type a shortcut";
  if (n < 2) return "At least 2 characters";
  if (n > 32) return "At most 32 characters";
  if (/\s/.test(a)) return "No spaces";
  return "";
}

/**
 * Shortcuts that can never be typed: a shortcut fires the moment it's complete, so ";ad" fires
 * while you're on your way to ";addr". Returns each hidden one with the one that gets there first.
 */
export function hiddenShortcuts(list: Snippet[]): { abbr: string; by: string }[] {
  const out: { abbr: string; by: string }[] = [];
  const abbrs = [...new Set(list.map((s) => s.abbr.trim()).filter(Boolean))];
  for (const b of abbrs) {
    const by = abbrs.find((a) => a !== b && a.length < b.length && [...Array(b.length - 1).keys()].some((k) => b.slice(0, k + 1).endsWith(a)));
    if (by) out.push({ abbr: b, by });
  }
  return out;
}
