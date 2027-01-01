// Dev-only: a fake Tauri bridge so the buddy can run in a plain browser (scripts/bench.mjs).
// Must be imported before anything from @tauri-apps/api is evaluated.
export const calls: { cmd: string; args: any; t: number }[] = [];

let monitors: any[] = [{ bounds: { x: 0, y: 0, w: 1920, h: 1080 }, work: { x: 0, y: 0, w: 1920, h: 1040 }, scale: 1, primary: true }];
/** Swap in a different screen layout (e.g. two monitors) for a scenario. */
export const setMonitors = (m: any[]) => { monitors = m; };
let cb = 0;
const store = new Map<string, unknown>();
// event listeners, so a check can send one as the Rust side would: window.__emit("claude-event", {…})
const fns = new Map<number, (e: any) => void>();
const heard: [string, number][] = [];
(window as any).__emit = (event: string, payload: unknown) => { for (const [n, id] of heard) if (n === event) fns.get(id)?.({ event, id, payload }); };

(window as any).__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
  transformCallback: (fn: (e: any) => void) => { fns.set(++cb, fn); return cb; },
  unregisterCallback: () => {},
  convertFileSrc: (p: string) => p,
  invoke: async (cmd: string, args: any) => {
    calls.push({ cmd, args, t: performance.now() });
    if (cmd === "plugin:event|listen") { heard.push([args.event, args.handler]); return args.handler; }
    // tauri-plugin-store, in memory (settings, memory, notes): enough to boot the real app
    if (cmd.startsWith("plugin:store|")) {
      const op = cmd.slice(13);
      if (op === "load" || op === "get_store") return 1;
      if (op === "get") return store.has(args.key) ? [store.get(args.key), true] : [null, false];
      if (op === "set") { store.set(args.key, args.value); return null; }
      if (op === "has") return store.has(args.key);
      if (op === "delete") return store.delete(args.key);
      if (op === "keys") return [...store.keys()];
      if (op === "entries") return [...store.entries()];
      if (op === "length") return store.size;
      return null;
    }
    if (cmd === "get_monitors") return monitors;
    // classic Outlook, as a scenario sets it (window.__outlook = [rows]); otherwise "not open"
    if (cmd === "calendar_outlook") return (window as any).__outlook ? { status: "ok", data: JSON.stringify((window as any).__outlook) } : { status: "closed", data: "" };
    if (cmd === "update_can_install") return false;
    if (cmd === "hearing_take") return { secs: 0, leq: 0, on_secs: 0 };
    // commands the app reads a list from
    if (["clip_history", "clip_pins", "file_lockers", "hush_apply", "loose_ends", "media_pause_for_call", "recent_files", "ports_list", "app_updates", "screens"].includes(cmd)) return [];
    if (cmd === "skins_list") return [];
    if (cmd === "skins_open_folder") return true;
    if (cmd === "skins_create_template") return "";
    if (cmd === "skins_save_pack") return "";
    if (cmd === "characters_list") return (window as any).__characters ?? previewCharacters();
    if (cmd === "characters_open_folder") return true;
    if (cmd === "characters_create_starter") return "";
    if (cmd === "characters_import") throw new Error("Import works in the Deskbud app.");
    if (cmd === "characters_pick_folder" || cmd === "characters_pick_zip") return "";
    if (cmd === "paths_exist") return (args?.paths ?? []).map(() => true);
    if (cmd === "get_foreground") return null;
    if (cmd.startsWith("get_")) return [];
    if (cmd === "agent_events" || cmd === "agent_day_events" || cmd === "inbox_pending") return [];
    if (cmd === "agent_focus") return { exe: "claude.exe", opened: true };
    if (cmd === "clip_set_png") return true;
    if (cmd === "save_day_png") return "";
    if (cmd === "inbox_answer") return null;
    return null;
  },
};
(window as any).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };

function previewCharacters() {
  const face = (extra: string) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 200"><ellipse cx="80" cy="188" rx="36" ry="8" fill="#000" opacity=".16"/><ellipse cx="80" cy="118" rx="52" ry="58" fill="#f4c38a" stroke="#2b2118" stroke-width="5"/><circle cx="52" cy="62" r="16" fill="#f4c38a" stroke="#2b2118" stroke-width="4"/><circle cx="108" cy="62" r="16" fill="#f4c38a" stroke="#2b2118" stroke-width="4"/>${extra}</svg>`;
  const svg = (extra: string) => ({ kind: "svg", mime: "image/svg+xml", src: face(extra) });
  return [{
    id: "pip", name: "Pip", author: "You", version: "1.0.0", scale: 1, flipOnLeft: true, pixelated: false,
    states: {
      idle: svg(`<circle cx="64" cy="112" r="6" fill="#2b2118"/><circle cx="96" cy="112" r="6" fill="#2b2118"/><path d="M68 136 Q80 146 92 136" fill="none" stroke="#2b2118" stroke-width="4"/>`),
      happy: svg(`<path d="M56 114 Q64 104 72 114" fill="none" stroke="#2b2118" stroke-width="4"/><path d="M88 114 Q96 104 104 114" fill="none" stroke="#2b2118" stroke-width="4"/><path d="M64 132 Q80 150 96 132" fill="none" stroke="#2b2118" stroke-width="4"/>`),
    },
  }];
}
