// Dev-only: a fake Tauri bridge so the buddy can run in a plain browser (scripts/bench.mjs).
// Must be imported before anything from @tauri-apps/api is evaluated.
export const calls: { cmd: string; args: any; t: number }[] = [];

let monitors: any[] = [{ bounds: { x: 0, y: 0, w: 1920, h: 1080 }, work: { x: 0, y: 0, w: 1920, h: 1040 }, scale: 1, primary: true }];
/** Swap in a different screen layout (e.g. two monitors) for a scenario. */
export const setMonitors = (m: any[]) => { monitors = m; };
let cb = 0;

(window as any).__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
  transformCallback: () => ++cb,
  unregisterCallback: () => {},
  convertFileSrc: (p: string) => p,
  invoke: async (cmd: string, args: any) => {
    calls.push({ cmd, args, t: performance.now() });
    if (cmd === "get_monitors") return monitors;
    if (cmd === "get_foreground") return null;
    if (cmd.startsWith("get_")) return [];
    return null;
  },
};
(window as any).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
