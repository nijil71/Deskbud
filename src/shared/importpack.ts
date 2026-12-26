// Frontend checks for a dropped or picked character / skin import.
// Rust does the real copy; these helpers keep the rules testable without Tauri.

export type ImportKind = "folder" | "zip" | "skin" | "unknown";

export function classifyImportPath(path: string): ImportKind {
  const p = path.trim().replace(/\\/g, "/");
  if (!p) return "unknown";
  const base = p.split("/").pop() ?? "";
  const lower = base.toLowerCase();
  if (lower.endsWith(".zip")) return "zip";
  if (lower.endsWith(".json")) return "skin";
  if (!base.includes(".")) return "folder";
  return "unknown";
}

/** Zip entry names must stay inside the archive: no absolute paths, drives, or ... */
export function safeZipEntry(name: string): boolean {
  const n = name.replace(/\\/g, "/").trim();
  if (!n || n.startsWith("/") || /^[a-zA-Z]:/.test(n)) return false;
  if (n.includes("://") || n.includes("\0")) return false;
  const parts = n.split("/").filter(Boolean);
  if (!parts.length || parts.some((p) => p === ".." || p === ".")) return false;
  return true;
}

export function importErrorMessage(err: unknown): string {
  const t = String(err ?? "").replace(/^Error:\s*/, "").trim();
  return t || "That isn't a character pack or skin.";
}
