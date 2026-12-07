// Dev-only: the Product Hunt video. A scripted Claude Code session in a terminal while the real
// buddy acts out each step (anims/claude.ts), helpers for other sessions turn up at his feet
// (ui/helpers.ts), then the Allow bubble and the "finished" alert. Driven by scripts/video.mjs,
// which records frames from window.videoStart until window.videoDone.
import "./tauri-stub";

const { Buddy } = await import("../buddy/buddy");
const { registerCore } = await import("../buddy/anims/core");
const { registerLife } = await import("../buddy/anims/life");
const { registerWork } = await import("../buddy/anims/work");
const { registerPlay } = await import("../buddy/anims/play");
const { registerClaude } = await import("../buddy/anims/claude");
const { Overlay } = await import("../ui/overlay");
const { Helpers } = await import("../ui/helpers");
const { CX, GROUND } = await import("../buddy/rig");
await import("../style.css");

const w = window as any;
const $ = (id: string) => document.getElementById(id)!;
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// the buddy, scaled up: feet on the taskbar
const SCALE = 1.4, DESK_H = 626, BAR = 52, X = 440;
const stage = $("stage");
stage.style.transform = `scale(${SCALE})`;
stage.style.left = `${X - CX * SCALE}px`;
stage.style.top = `${DESK_H - BAR - GROUND * SCALE}px`;

const b = new Buddy(stage);
registerCore(b); registerLife(b); registerWork(b); registerPlay(b); registerClaude(b);
await b.world.init();
const ui = new Overlay(stage, b);
b.start();
const helpers = new Helpers(stage, ui);

// ---------------------------------------------------------------- captions and terminal

async function swap(el: HTMLElement, html: string) {
  if (el.innerHTML === html) return;
  el.classList.add("out");
  await sleep(280);
  el.innerHTML = html;
  el.classList.remove("out");
}
const head = (t: string) => void swap($("head"), t);
const now = (claude: string, him: string) => void swap($("now"), `<span class="tag">Claude</span>${claude}<br><b>→ ${him}</b>`);

const term = $("term");
let lines: string[] = [];
const draw = (cursor = false) => { term.innerHTML = lines.join("\n") + (cursor ? `<span class="cur"></span>` : ""); };
const line = (s: string) => { lines.push(s); if (lines.length > 9) lines = [lines[0], "", ...lines.slice(-7)]; draw(); };
async function type(prefix: string, text: string, ms: number) {
  for (let i = 1; i <= text.length; i++) {
    lines[lines.length - 1] = prefix + text.slice(0, i);
    draw(true);
    await sleep(ms / text.length);
  }
}

// ---------------------------------------------------------------- Claude, as the brain would hand it over

let act = { key: "lead", state: "working", act: "think", actAt: Date.now() };
function work(a: string) {
  act = { ...act, act: a, actAt: Date.now() };
  const cur = act;
  void b.play("claudeWork", { get: () => cur }, { force: true });
}
type H = { key: string; project: string; state: "working" | "waiting" | "done"; act: string; win: number };
const hs: H[] = [];
const setHelpers = () => helpers.update(hs.map((h) => ({ ...h })) as any, () => {});
const tag = (i: number, on: boolean) => { const t = stage.querySelectorAll<HTMLElement>(".helper .h-tag")[i]; if (t) t.style.opacity = on ? "1" : ""; };

// ---------------------------------------------------------------- the script

lines = [""];
draw(true);
w.videoReady = true;
await sleep(Number(new URLSearchParams(location.search).get("lead") ?? 800)); // recorder starts here
w.videoStart = true;

head("He acts out what Claude is doing");
await sleep(500);
lines = [""];
await type(`<span class="dim">&gt;</span> `, "add a retry to the upload job", 1300);
draw();
line("");

work("think"); now("is thinking", "chin on his hand");
await sleep(3000);

work("read"); now("reads <b>upload.ts</b>", "he reads a book");
line(`<span class="ok">●</span> Reading src/upload.ts`);
await sleep(3800);

work("search"); now("searches the code", "out comes the magnifier");
line(`<span class="ok">●</span> Searching for "retry"`);
await sleep(3800);

work("edit"); now("edits the file", "he types on his laptop");
line(`<span class="ok">●</span> Editing src/upload.ts`);
line(`  <span class="dim">+ 18 lines</span>`);
await sleep(1600);
head("Your other sessions get little helpers");
hs.push({ key: "w", project: "website", state: "working", act: "test", win: 1 }); setHelpers();
await sleep(1100);
hs.push({ key: "bl", project: "billing", state: "working", act: "edit", win: 2 }); setHelpers();
await sleep(1500);

work("test"); now("runs the tests", "he shakes a flask");
line(`<span class="ok">●</span> Running npm test`);
await sleep(1400);
hs[1].state = "waiting"; setHelpers(); tag(1, true);
await sleep(1400);
line(`  <span class="ok">✓</span> 24 passed`);
await sleep(1200);
tag(1, false);

// asks permission: the bubble with Allow / Deny
head("Allow or Deny, right from his bubble");
now("wants to run <b>git push</b>", "he holds up a sign");
line(`<span class="q">?</span> Run <b>git push</b>?`);
void b.play("holdSign", { text: "Claude!", dur: 4.2 }, { force: true });
await sleep(300);
ui.say("🔐 Claude wants to use <b>Bash</b> in <b>api</b><br><small>git push origin feature/retry</small>",
  { html: true, ms: 0, buttons: [{ label: "Allow", primary: true, fn: () => {} }, { label: "Deny", fn: () => {} }, { label: "In terminal", fn: () => {} }] });
await sleep(2600);
document.querySelector<HTMLElement>(".bubble-btns button")?.classList.add("pressed");
await sleep(350);
ui.hideBubble();
lines[lines.length - 1] = `<span class="ok">✓</span> Allowed from Deskbud`;
draw();

work("git"); now("pushes the branch", "he files a folder");
line(`<span class="ok">●</span> git push origin feature/retry`);
await sleep(1400);
hs[0].state = "done"; setHelpers();
await sleep(2200);

// done
head("And taps you the moment it's done");
now("is done", "he celebrates, and Go to it jumps back");
line(`<span class="ok">✓</span> Done in 4m 12s`);
hs.splice(0, 1); setHelpers(); // a finished helper leaves after a while
void b.play("celebrate", undefined, { force: true });
await sleep(400);
ui.say("✅ Claude finished in <b>api</b>", { html: true, ms: 0, buttons: [{ label: "Go to it", primary: true, fn: () => {} }, { label: "OK", fn: () => {} }] });
await sleep(3600);

// end card
ui.hideBubble();
hs.length = 0; setHelpers();
head("Deskbud: Claude Code alerts and 25+ Windows tools, in one buddy");
void swap($("now"), `<b>Free, open source, 1.9 MB.</b><br>github.com/nijil71/Deskbud`);
void b.play("wave", undefined, { force: true });
await sleep(400);
ui.say("Right-click me for everything 👋", { ms: 0, buttons: [{ label: "", fn: () => {} }] }); // a button row keeps it up
document.querySelectorAll<HTMLElement>(".bubble-btns").forEach((e) => e.remove());
await sleep(3800);
w.videoDone = true;
export {};
