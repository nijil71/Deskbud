// Dev-only: claude-sheet.html renders every "Claude at work" pose (anims/claude.ts) and the helpers
// (ui/helpers.ts) side by side, for a headless screenshot. ?t=seconds into each pose (default 2),
// ?fps=low to run at the 10 fps he uses when idle.
import "./tauri-stub";

const { Buddy } = await import("../buddy/buddy");
const { registerCore } = await import("../buddy/anims/core");
const { registerClaude } = await import("../buddy/anims/claude");
const { Overlay } = await import("../ui/overlay");
const { Helpers } = await import("../ui/helpers");
const { CX, GROUND } = await import("../buddy/rig");
await import("../style.css");

const q = new URLSearchParams(location.search);
const T = Number(q.get("t") ?? 2);
const FPS = q.get("fps");
const acts = ["think", "read", "search", "edit", "plan", "web", "agent", "test", "build", "install", "git", "run", "tool", "wait", "helpers"];
const grid = document.getElementById("grid")!;

const cells: Promise<void>[] = [];
for (const act of acts) {
  const cell = document.createElement("div");
  cell.className = "cell";
  cell.innerHTML = `<div class="floor"></div><div class="lbl">${act}</div>`;
  const st = document.createElement("div");
  st.className = "st";
  const s = act === "helpers" ? 0.72 : 0.55;
  st.style.transform = `scale(${s})`;
  st.style.left = `${110 - CX * s}px`;
  st.style.top = `${238 - GROUND * s}px`;
  cell.appendChild(st);
  grid.appendChild(cell);
  const b = new Buddy(st);
  registerCore(b); registerClaude(b);
  if (FPS) b.forceFps = FPS as any;
  cells.push((async () => {
    await b.world.init();
    const ui = new Overlay(st, b);
    b.start();
    const now = {
      key: "s", state: act === "wait" ? "waiting" : "working",
      act: act === "wait" || act === "helpers" ? "think" : act,
      actAt: Date.now() - (act === "build" ? 120_000 : 0), // a long build: he sweats
    } as any;
    void b.play("claudeWork", { get: () => now }, { force: true });
    if (act === "helpers") {
      const h = new Helpers(st, ui);
      h.update([
        { key: "a", project: "website", state: "working", act: "test", win: 1 },
        { key: "b", project: "api", state: "waiting", act: "think", win: 2 },
        { key: "c", project: "docs", state: "done", act: "think", win: 3 },
        { key: "d", project: "infra", state: "working", act: "build", win: 4 },
        { key: "e", project: "mobile", state: "working", act: "edit", win: 5 },
      ], () => {});
      (st.querySelector(".helper .h-tag") as HTMLElement).style.opacity = "1"; // one name tag, as on hover
    }
  })());
}
await Promise.all(cells);
await new Promise((r) => setTimeout(r, T * 1000));
(window as any).sheetReady = true;
export {};
