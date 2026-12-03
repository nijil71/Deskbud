// "What's using port 3000?", the pure part (the listing and stopping is src-tauri/src/ports.rs).
// Tested in tests/devtools.test.ts.

export interface Listener {
  port: number;
  pid: number;
  exe: string;
  /** what a runtime is running: "vite", "manage.py"… */
  label: string;
  project: string;
  /** only reachable from this PC */
  local: boolean;
  dev: boolean;
  /** why it can't be stopped from here ("" = it can) */
  keep: string;
}

/** "vite (node)", or the program's name. */
export function portName(l: Listener): string {
  const exe = l.exe.replace(/\.exe$/i, "") || `process ${l.pid}`;
  return l.label && l.label.toLowerCase() !== exe.toLowerCase() ? `${l.label} (${exe})` : exe;
}

/** The dev servers worth listing, by port. */
export function devServers(list: Listener[] | null | undefined): Listener[] {
  return (list ?? []).filter((l) => l.dev && !l.keep).sort((a, b) => a.port - b.port);
}

/** A port number someone typed in the launcher: "3000", ":3000", "port 3000", "localhost:3000". */
export function portQuery(q: string): number | null {
  const m = /^(?:port\s*|:|localhost:|127\.0\.0\.1:)?(\d{2,5})$/i.exec(q.trim());
  const n = m ? Number(m[1]) : NaN;
  return n >= 1 && n <= 65535 ? n : null;
}
