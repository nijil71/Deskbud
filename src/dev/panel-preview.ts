// Dev-only: boot the real panel with the fake Tauri bridge so it can be opened in a browser.
import "./tauri-stub";

const w = window as any;
const real = w.__TAURI_INTERNALS__.invoke;
const notes = [
  { id: "n1", text: "Buy oat milk", color: "#fff4a8", ts: Date.now() - 3600_000 },
  { id: "n2", text: "Standup: menu flyout", color: "#cdeffd", ts: Date.now() - 1800_000 },
  { id: "n3", text: "Call the dentist", color: "#ffd6e0", ts: Date.now() - 600_000 },
];
const clips = ["Deskbud panel preview", "npm test && npm run build", "Hold to clear recent copies"];
w.__TAURI_INTERNALS__.invoke = async (cmd: string, args: any) => {
  if (cmd === "plugin:store|get") {
    if (args?.key === "notes") return [notes, true];
    return real(cmd, args);
  }
  if (cmd === "clip_history") return clips;
  if (cmd === "clip_pins") return [];
  if (cmd === "clip_set" || cmd === "clip_remove" || cmd === "clip_pin") return true;
  if (cmd === "focus_me") return true;
  return real(cmd, args);
};

await import("../panel/panel.ts");
w.previewReady = true;
