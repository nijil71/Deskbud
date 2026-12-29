// Dev-only: the taskbar buddy with a seeded attention inbox, for screenshots.
import "./tauri-stub";
import "../style.css";
import { Buddy } from "../buddy/buddy";
import { registerCore } from "../buddy/anims/core";
import { registerLife } from "../buddy/anims/life";
import { registerWork } from "../buddy/anims/work";
import { Overlay } from "../ui/overlay";
import { AttentionHud } from "../ui/attention";
import { CX, GROUND } from "../buddy/rig";
import { previewAgentSeed } from "../panel/agentdesk";
import { playDropFx } from "../ui/dropfx";
import { dropLabels } from "../shared/motion";

const w = window as any;
const real = w.__TAURI_INTERNALS__.invoke;
w.__TAURI_INTERNALS__.invoke = async (cmd: string, args: any) => {
  if (cmd === "agent_focus") return { exe: "claude.exe", opened: true };
  if (cmd === "inbox_answer" || cmd === "open_panel") return true;
  if (cmd === "agent_events") return previewAgentSeed().events;
  if (cmd === "inbox_pending") return previewAgentSeed().perms.map((p) => ({ kind: "perm", ...p }));
  return real(cmd, args);
};

const stage = document.getElementById("stage")!;
const SCENE_H = 720, BAR = 44, X = Number(new URLSearchParams(location.search).get("x") ?? 460); // x: try the screen edges
stage.style.left = `${X - CX}px`;
stage.style.top = `${SCENE_H - BAR - GROUND}px`;

const buddy = new Buddy(stage);
registerCore(buddy);
registerLife(buddy);
registerWork(buddy);
await buddy.world.init();
buddy.world.fx = X;
buddy.world.fy = SCENE_H - BAR;
buddy.world.stageMode = true;
buddy.world.winRect = { x: 0, y: 0, w: 920, h: 720 };
buddy.world.monitors = [{ bounds: { x: 0, y: 0, w: 920, h: 720 }, work: { x: 0, y: 0, w: 920, h: 676 }, scale: 1, primary: true }];
const ui = new Overlay(stage, buddy);
const seed = previewAgentSeed();
const hud = new AttentionHud(stage, ui, buddy, {
  preview: true,
  seed,
  openAgents: () => {},
});
buddy.start();
buddy.play("idle", { dur: 0.1 });
await hud.start();
const fitScene = () => {
  buddy.world.stageMode = true;
  buddy.world.winRect = { x: 0, y: 0, w: 920, h: 720 };
  buddy.world.monitors = [{ bounds: { x: 0, y: 0, w: 920, h: 720 }, work: { x: 0, y: 0, w: 920, h: 676 }, scale: 1, primary: true }];
  buddy.world.fx = X;
  buddy.world.fy = SCENE_H - BAR;
};
fitScene();
if (new URLSearchParams(location.search).get("open") === "1") hud.show();
const loop = () => { fitScene(); ui.place(); hud.place(); requestAnimationFrame(loop); };
loop();
w.previewDrop = (names: string[] = ["holiday-photos.zip", "notes.pdf", "shot.png", "clip.mp4"], kind = "file") => playDropFx(stage, dropLabels(kind, names), stage);
w.__p = { ui, hud, buddy, stage }; // for checking what covers what
w.previewReady = true;
