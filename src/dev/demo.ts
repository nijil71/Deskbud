// Dev-only: plays a short scripted "day" for the README GIF. Driven by scripts/demo.mjs, which
// records frames until window.demoDone. The fake Tauri bridge must load before anything else.
import "./tauri-stub";

const { Buddy } = await import("../buddy/buddy");
const { registerCore } = await import("../buddy/anims/core");
const { registerLife } = await import("../buddy/anims/life");
const { registerWork } = await import("../buddy/anims/work");
const { registerPlay } = await import("../buddy/anims/play");
const { Overlay } = await import("../ui/overlay");
const { CX, GROUND } = await import("../buddy/rig");
await import("../style.css");

const w = window as any;
const stage = document.getElementById("stage")!;
// feet on the taskbar (its top is 40 px above the scene's bottom), a little right of centre
const SCENE_H = 360, BAR = 40, X = 410;
stage.style.left = `${X - CX}px`;
stage.style.top = `${SCENE_H - BAR - GROUND}px`;

const b = new Buddy(stage);
registerCore(b); registerLife(b); registerWork(b); registerPlay(b);
await b.world.init();
const ui = new Overlay(stage, b);
b.start();

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** one beat: an animation plus what he says, held for `ms` */
async function beat(action: string, args: unknown, say: string, ms: number) {
  void b.play(action, args, { force: true });
  if (say) ui.say(say, { ms: ms - 200 });
  await sleep(ms);
}

w.demoReady = true;
await sleep(Number(new URLSearchParams(location.search).get("lead") ?? 600)); // recorder starts here
w.demoStart = performance.now();
await beat("wave", undefined, "Hi! I'm your desk buddy 👋", 2600);
await beat("holdSign", { text: "5 min!", dur: 3 }, "Standup in 5 minutes", 3000);
await beat("drink", { text: "" }, "Water break 💧", 3000);
await beat("focus", undefined, "Focus: 25 min. I'll keep quiet 🎧", 3200);
await beat("celebrate", undefined, "Round done! 🎉", 2400);
await beat("holdSign", { text: "Claude!", dur: 3 }, "✅ Claude finished in deskbud", 3000);
await beat("sleep", { sitting: true }, "", 2600);
w.demoDone = true;
export {};
