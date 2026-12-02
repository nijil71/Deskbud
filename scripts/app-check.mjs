// App check: runs the REAL app (brain, menu, timers) in headless Edge on a fake Tauri bridge, with no
// window on your desktop and no sound, and plays scenarios against it. For each one it records what
// the buddy did: every action change with the code path that caused it, and how far he moved.
//   npm run app-check            → results; exit code 1 on any failure
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const EDGE = [
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
].find(existsSync);
if (!EDGE) { console.error("Microsoft Edge not found"); process.exit(1); }

const server = await createServer({ server: { port: 1434, strictPort: false }, logLevel: "error" });
await server.listen();
const url = `${server.resolvedUrls.local[0]}app-check.html`;
const profile = mkdtempSync(join(tmpdir(), "deskbud-app-"));
const port = 9300 + Math.floor(Math.random() * 500);
const edge = spawn(EDGE, [
  "--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--mute-audio",
  "--autoplay-policy=no-user-gesture-required", "--window-size=1920,1080", url,
], { stdio: "ignore" });

const cleanup = async () => {
  try { execFileSync("taskkill", ["/PID", String(edge.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
  const ps = `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${profile.replace(/'/g, "''")}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`;
  try { execFileSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore" }); } catch {}
  await server.close();
  await new Promise((r) => setTimeout(r, 1500));
  try { rmSync(profile, { recursive: true, force: true }); } catch {}
};

const results = [];
const check = (name, ok, detail = "") => { results.push({ name, ok }); console.log(`${ok ? "✓" : "✗"} ${name}${detail ? `  (${detail})` : ""}`); };

try {
  let ws;
  for (let i = 0; i < 100 && !ws; i++) {
    await new Promise((r) => setTimeout(r, 200));
    try { ws = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((p) => p.type === "page" && p.url.includes("app-check"))?.webSocketDebuggerUrl; } catch {}
  }
  if (!ws) throw new Error("couldn't connect to headless Edge");
  const sock = new WebSocket(ws);
  await new Promise((r, j) => { sock.onopen = r; sock.onerror = j; });
  let id = 0;
  const js = (expression) => new Promise((resolve, reject) => {
    const my = ++id;
    const h = (ev) => {
      const m = JSON.parse(ev.data);
      if (m.id !== my) return;
      sock.removeEventListener("message", h);
      if (m.result?.exceptionDetails) reject(new Error(m.result.exceptionDetails.exception?.description ?? m.result.exceptionDetails.text));
      else resolve(m.result?.result?.value);
    };
    sock.addEventListener("message", h);
    sock.send(JSON.stringify({ id: my, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true } }));
  });
  for (let i = 0; i < 100; i++) { if (await js("!!window.appReady").catch(() => false)) break; await new Promise((r) => setTimeout(r, 200)); }
  if (!(await js("!!window.appReady"))) throw new Error("the app didn't boot (window.__app missing)");
  await js("new Promise((r) => setTimeout(r, 2500))"); // let the greeting and first idle bits play

  /** Open the menu, optionally do something inside it, then watch him for `ms`. In the page. */
  const menuStill = (label, action, ms) => js(`(async () => {
    const A = window.__app, b = A.buddy;
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    A.ui.openMenu(A.menuModel);
    await sleep(400);
    const t0 = performance.now(), x0 = b.world.fx, y0 = b.world.fy;
    const before = window.__changes.length;
    ${action}
    let maxDx = 0, maxDy = 0, acts = new Set(), closed = false;
    while (performance.now() - t0 < ${ms}) {
      await sleep(50);
      if (!A.ui.menuOpen) { closed = true; break; }
      maxDx = Math.max(maxDx, Math.abs(b.world.fx - x0)); maxDy = Math.max(maxDy, Math.abs(b.world.fy - y0));
      acts.add(b.actionName);
    }
    const changes = window.__changes.slice(before).filter((c) => c.from === "menuHold");
    A.ui.closeMenu();
    await sleep(300);
    return { maxDx, maxDy, acts: [...acts], closed, changes };
  })()`);

  const report = (name, r) => {
    const ok = !r.closed && r.maxDx < 2 && r.maxDy < 2 && r.changes.length === 0 && r.acts.every((a) => a === "menuHold");
    check(name, ok, ok ? `still: ${r.maxDx.toFixed(1)} px` : `moved ${r.maxDx.toFixed(0)}×${r.maxDy.toFixed(0)} px, actions ${r.acts.join(",")}${r.closed ? ", menu closed" : ""}`);
    for (const c of r.changes) console.log(`    menuHold → ${c.to} by ${c.how}: ${c.stack}`);
  };

  // (with no real mouse the menu closes itself after 8 s if never entered, by design)
  report("menu open, nothing pressed: he stays put", await menuStill("idle", "", 7000));
  const flip = (label) => `document.querySelector('[data-label="${label}"]')?.click();`;
  report("switching on Background noise in the menu: he stays put", await menuStill("noise", flip("Background noise"), 6000));
  report("switching it off again: he stays put", await menuStill("noise off", flip("Background noise"), 4000));
  report("flipping Keep Teams green: he stays put", await menuStill("keep", flip("Keep Teams green"), 4000));
  report("flipping Pause chatter: he stays put", await menuStill("shh", flip("Pause chatter for 1 hour"), 4000));
  report("changing mode to Chill: he stays put", await menuStill("chill", `document.querySelector('[data-label="Chill"]')?.click();`, 4000));
  report("changing mode back to Work: he stays put", await menuStill("work", `document.querySelector('[data-label="Work"]')?.click();`, 4000));
  // things that happen on their own while the menu is open
  report("a reminder comes due: he stays put (it waits)", await menuStill("remind", "A.brain.remind('water');", 4000));
  report("a forced reaction (e.g. Claude finished): he stays put", await menuStill("celebrate", "b.play('celebrate', undefined, { force: true });", 4000));
  report("a focus round starts: he stays put", await menuStill("focus", "A.brain.focus.cmd('start', 10);", 4000));
  report("noise switched on during focus: he stays put", await menuStill("noise+focus", flip("Background noise"), 4000));
  await js("window.__app.brain.focus.cmd('stop'); window.__app.brain.toggleNoise && window.__app.brain.noise.playing && window.__app.brain.toggleNoise()");
  // and once it closes he's free again
  const after = await js(`(async () => { const A = window.__app; A.ui.openMenu(A.menuModel); await new Promise((r) => setTimeout(r, 300)); A.ui.closeMenu(); await new Promise((r) => setTimeout(r, 200)); const ok = await A.buddy.play("wave", undefined, { force: true }) !== undefined; return { held: A.buddy.held, act: A.buddy.actionName }; })()`);
  check("after the menu closes he moves freely again", !after.held && after.act !== "menuHold", `held=${after.held}, action=${after.act}`);
  sock.close();
} finally {
  await cleanup();
}
const failed = results.filter((r) => !r.ok).length;
console.log(failed ? `${failed} of ${results.length} checks failed` : `all ${results.length} checks passed`);
process.exitCode = failed ? 1 : 0;
