// Real-machine check: runs the REAL app (debug build: real Rust, real window, real click-through)
// on your desktop and drives it with your REAL mouse and keyboard, the way you would.
// It takes over the mouse and keyboard for a few minutes: don't run it during a call.
//   npm run real-check             → results; exit code 1 on any failure
//   npm run real-check -- --keep   → leave the debug app running afterwards
// What it does to your PC, and undoes:
//   · stops the installed Deskbud while it runs and starts it again at the end;
//   · backs up your settings (%APPDATA%\com.deskbud.app\deskbud.json) and puts them back;
//   · opens a scratch text box to type into, and a throwaway node server on a free port, and closes both.
// Screenshots come from inside Deskbud's own web view (its transparent window only), never your screen.
// They're saved to %TEMP%\deskbud-real-check\ for a look afterwards.
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer as netServer } from "node:net";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const KEEP = process.argv.includes("--keep");
const ONLY = process.argv.find((a) => a.startsWith("--only="))?.slice(7).split(",").map(Number);
const want = (n) => !ONLY || ONLY.includes(n);
const OUT = join(tmpdir(), "deskbud-real-check");
rmSync(OUT, { recursive: true, force: true });
mkdirSync(OUT, { recursive: true });
const ROAM = join(process.env.APPDATA, "com.deskbud.app");
const INSTALLED = join(process.env.LOCALAPPDATA, "Deskbud", "deskbud.exe");
const CDP_PORT = 9333;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const results = [];
const notes = [];
const check = (name, ok, detail = "") => { results.push({ name, ok }); console.log(`${ok ? "✓" : "✗"} ${name}${detail ? `  (${detail})` : ""}`); };
const note = (s) => { notes.push(s); console.log(`  · ${s}`); };

// ------------------------------------------------------------------ real input
const input = spawn("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(ROOT, "scripts", "real-input.ps1")], { stdio: ["pipe", "pipe", "inherit"] });
let inBuf = "";
const waiting = [];
input.stdout.on("data", (d) => {
  inBuf += d;
  let i;
  while ((i = inBuf.indexOf("\n")) >= 0) { const line = inBuf.slice(0, i).trim(); inBuf = inBuf.slice(i + 1); if (line) waiting.shift()?.(JSON.parse(line)); }
});
const real = (cmd) => new Promise((res, rej) => {
  waiting.push((m) => (m.ok ? res(m.v) : rej(new Error(m.e))));
  input.stdin.write(JSON.stringify(cmd) + "\n");
});
const VK = { down: 0x28, up: 0x26, esc: 0x1b, enter: 0x0d, tab: 0x09, end: 0x23, home: 0x24 };

// ------------------------------------------------------------------ CDP
async function connect(match) {
  for (let i = 0; i < 150; i++) {
    try {
      const t = (await (await fetch(`http://127.0.0.1:${CDP_PORT}/json`)).json()).find((p) => p.type === "page" && match(p.url));
      if (t) {
        const sock = new WebSocket(t.webSocketDebuggerUrl);
        await new Promise((r, j) => { sock.onopen = r; sock.onerror = j; });
        return page(sock, t.url);
      }
    } catch {}
    await sleep(200);
  }
  throw new Error("no such page");
}
function page(sock, url) {
  let id = 0;
  const pending = new Map();
  const errors = [];
  sock.addEventListener("message", (ev) => {
    const m = JSON.parse(ev.data);
    if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); return; }
    if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
    if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") errors.push(m.params.args.map((a) => a.value ?? a.description ?? "").join(" "));
  });
  const send = (method, params = {}) => new Promise((res) => { const my = ++id; pending.set(my, res); sock.send(JSON.stringify({ id: my, method, params })); });
  const js = async (expression) => {
    const m = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (m.result?.exceptionDetails) throw new Error(m.result.exceptionDetails.exception?.description ?? m.result.exceptionDetails.text);
    return m.result?.result?.value;
  };
  const shot = async (name, clip) => {
    const m = await send("Page.captureScreenshot", { format: "png", ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
    if (m.result?.data) writeFileSync(join(OUT, `${name}.png`), Buffer.from(m.result.data, "base64"));
  };
  send("Runtime.enable");
  return { js, shot, send, errors, url, close: () => sock.close() };
}

// ------------------------------------------------------------------ the app
const procs = (name) => {
  try {
    return execFileSync("powershell", ["-NoProfile", "-Command", `Get-CimInstance Win32_Process -Filter "Name='${name}'" | ForEach-Object { "$($_.ProcessId)|$($_.ExecutablePath)" }`], { encoding: "utf8" })
      .split(/\r?\n/).filter(Boolean).map((l) => { const [pid, path] = l.split("|"); return { pid: +pid, path }; });
  } catch { return []; }
};
const kill = (pid) => { try { execFileSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" }); } catch {} };
const freePort = () => new Promise((r) => { const s = netServer(); s.listen(0, "127.0.0.1", () => { const p = s.address().port; s.close(() => r(p)); }); });

const BACKUP = join(OUT, "settings-backup");
mkdirSync(BACKUP, { recursive: true });
const SAVED = ["deskbud.json", "history.json"].filter((f) => existsSync(join(ROAM, f)));
for (const f of SAVED) copyFileSync(join(ROAM, f), join(BACKUP, f));
// only the installed copy (a debug build left over from a run with --keep isn't started again)
const wasRunning = procs("deskbud.exe").filter((p) => !/cargo-target|[\\/]target[\\/]/i.test(p.path ?? ""));
const extra = []; // processes we started (killed at the end)
let vite, app, main, box;

async function cleanup() {
  try { main?.close(); } catch {}
  if (!KEEP && app) kill(app.pid);
  for (const p of extra) kill(p.pid);
  try { input.stdin.end(); } catch {}
  if (!KEEP) {
    await vite?.close();
    await sleep(800);
    for (const f of SAVED) copyFileSync(join(BACKUP, f), join(ROAM, f));
    // through Explorer, so it isn't our child (a child can be ended along with this script)
    if (wasRunning.length && existsSync(INSTALLED)) spawn("explorer.exe", [INSTALLED], { detached: true, stdio: "ignore" }).unref();
  }
}

try {
  console.log("Building the debug app…");
  // from src-tauri, so cargo picks up src-tauri/.cargo/config.toml (the build folder outside OneDrive)
  // CARGO_TARGET_DIR wins over the config (a folder of its own when the editor's rust-analyzer holds
  // the shared debug build's DLLs open: LNK1104)
  execFileSync("cargo", ["build"], { cwd: join(ROOT, "src-tauri"), stdio: ["ignore", "ignore", "inherit"] });
  const target = process.env.CARGO_TARGET_DIR || (readFileSync(join(ROOT, "src-tauri", ".cargo", "config.toml"), "utf8").match(/target-dir\s*=\s*"([^"]+)"/)?.[1] ?? join(ROOT, "src-tauri", "target"));
  const exe = join(target, "debug", "deskbud.exe");

  for (const p of wasRunning) kill(p.pid);
  await sleep(600);
  vite = await createServer({ root: ROOT, logLevel: "error" });
  await vite.listen();
  app = spawn(exe, [], { env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${CDP_PORT}` }, stdio: "ignore" });
  main = await connect((u) => /localhost:1420\/(index\.html)?(#.*)?$/.test(u));
  for (let i = 0; i < 100 && !(await main.js("!!window.__app")); i++) await sleep(100);
  const before = await real({ c: "pos" });

  // ---- helpers inside the page
  await main.js(`(() => {
    window.__rc = { down: 0, move: 0 };
    addEventListener("pointerdown", () => window.__rc.down++, true);
    addEventListener("pointermove", () => window.__rc.move++, true);
    // what got invoked on the Rust side (still calls through)
    const orig = window.__TAURI_INTERNALS__.invoke;
    window.__rc.calls = [];
    window.__TAURI_INTERNALS__.invoke = (cmd, args, o) => { const c = { cmd }; window.__rc.calls.push(c); const p = orig.call(window.__TAURI_INTERNALS__, cmd, args, o); p.then((v) => { c.v = JSON.stringify(v)?.slice(0, 200); }, (e) => { c.e = String(e).slice(0, 200); }); return p; };
  })()`);
  const win = async () => (await real({ c: "rect", pid: app.pid, title: "Deskbud" }))[0];
  // screen px of a DOM element's centre (or of a rig point)
  const elAt = async (sel) => {
    const w = await win();
    const r = await main.js(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return null; const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height, dpr: devicePixelRatio }; })()`);
    return r && { x: Math.round(w.x + r.x * r.dpr), y: Math.round(w.y + r.y * r.dpr) };
  };
  const body = () => main.js(`(() => { const b = __app.buddy, w = b.world, o = w.windowOrigin(), s = w.scale, bb = b.rig.bbox(b.pose); return { x: Math.round(o.x + (bb.x + bb.w / 2) * s), y: Math.round(o.y + (bb.y + bb.h * 0.6) * s), top: Math.round(o.y + bb.y * s), left: Math.round(o.x + bb.x * s), right: Math.round(o.x + (bb.x + bb.w) * s), fx: w.fx, scale: s }; })()`);
  const settle = () => main.js(`(async () => { const b = __app.buddy; __app.ui.closeMenu(); __app.ui.hideBubble(); b.stop(); for (let i = 0; i < 60 && b.priority >= 1; i++) await new Promise((r) => setTimeout(r, 100)); })()`);
  const away = async () => { const b = await body(); await real({ c: "move", x: b.left - 400 > 0 ? b.left - 400 : b.right + 400, y: b.top - 300 }); await sleep(250); };

  // ---- 1. it starts cleanly
  await sleep(2500);
  // RC_PROBE='["expr", …]': print what each expression gives in the running app (for digging into a failure)
  for (const e of JSON.parse(process.env.RC_PROBE ?? "[]")) console.log(`  probe: ${e}\n    → ${JSON.stringify(await main.js(e).catch((x) => "THREW " + x.message)).slice(0, 1500)}`);
  const w0 = await win();
  check("starts: the window is on screen", !!w0 && w0.w > 50, JSON.stringify(w0));
  check("starts: no script errors", main.errors.length === 0, main.errors.slice(0, 3).join(" | "));
  await main.js(`__app.brain.onPresence({ idleMs: 3000, locked: false, fullscreen: false, inCall: false, keepalive: true, inHours: true })`).catch(() => {});

  // ---- 2. click-through: the pointer over empty window space doesn't reach him, over his body it does
  if (want(2)) {
  await settle();
    const b = await body();
    const w = await win();
    const empty = { x: w.x + 6, y: w.y + 6 };
    const inEmpty = !(empty.x >= b.left && empty.x <= b.right && empty.y >= b.top);
    await real({ c: "move", x: empty.x, y: empty.y }); await sleep(400);
    await main.js("window.__rc.move = 0");
    await real({ c: "move", x: empty.x + 3, y: empty.y + 3 }); await sleep(300);
    const emptyMoves = await main.js("window.__rc.move");
    await real({ c: "move", x: b.x, y: b.y }); await sleep(400);
    await main.js("window.__rc.move = 0");
    await real({ c: "move", x: b.x + 3, y: b.y + 2 }); await sleep(300);
    const bodyMoves = await main.js("window.__rc.move");
    if (inEmpty) check("click-through: empty space around him lets the mouse through", emptyMoves === 0, `${emptyMoves} moves reached the page`);
    else note("click-through: the window is all buddy here, skipped the empty-space test");
    check("click-through: on his body the mouse reaches him", bodyMoves > 0, `${bodyMoves} moves`);
    await away();
  }

  // ---- 3. the right-click menu, with the real mouse and keyboard
  if (want(3)) {
  await settle();
  const fgBefore = await real({ c: "fg" });
    const b = await body();
    await real({ c: "click", x: b.x, y: b.y, b: "right" }); await sleep(700);
    const open = await main.js("__app.ui.menuOpen");
    check("menu: a right-click on him opens it", open);
    const m = await main.js(`(() => { const m = document.querySelector("#menu, .menu, [role=menu]"); const r = m.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height, scroll: m.scrollHeight - m.clientHeight, items: m.querySelectorAll('[role^="menuitem"]').length, focused: document.activeElement?.dataset?.label ?? "", vh: innerHeight }; })()`);
    await main.shot("menu", { x: m.x - 8, y: m.y - 8, width: m.w + 16, height: m.h + 16 });
    note(`menu: ${m.items} items, ${Math.round(m.w)}×${Math.round(m.h)} css px${m.scroll > 0 ? `, scrolls by ${m.scroll}px` : ""}`);
    check("menu: fits without scrolling", m.scroll <= 0, `${m.scroll}px hidden`);
    check("menu: takes the keyboard (first item focused)", !!m.focused, m.focused);
    await real({ c: "key", vk: VK.down }); await sleep(150);
    const f2 = await main.js("document.activeElement?.dataset?.label ?? ''");
    check("menu: ↓ moves to the next item", !!f2 && f2 !== m.focused, `${m.focused} → ${f2}`);
    await real({ c: "key", vk: VK.end }); await sleep(150);
    const fe = await main.js("document.activeElement?.dataset?.label ?? ''");
    await real({ c: "key", vk: VK.home }); await sleep(150);
    note(`menu: End → ${fe}`);

    // accessibility of what's open now
    const a11y = await main.js(AUDIT("#menu, .menu, [role=menu]"));
    for (const k of Object.keys(a11y)) check(`menu a11y: ${k}`, a11y[k].length === 0, a11y[k].slice(0, 4).join(" | "));

    // a hint shows on hover (a real hover, not a synthetic one)
    const tipSel = await main.js(`(() => { const e = [...document.querySelectorAll("[data-tip]")].find((e) => e.offsetParent); if (!e) return null; e.id ||= "rc-tip"; return "#" + e.id; })()`);
    if (tipSel) {
      const at = await elAt(tipSel);
      await real({ c: "move", x: at.x, y: at.y }); await sleep(900);
      const tip = await main.js(`[...document.querySelectorAll(".tip, .mtip, [class*=tip]")].some((e) => e.classList.contains("show"))`);
      check("menu: hovering an item shows its hint", tip);
    }

    await real({ c: "key", vk: VK.esc }); await sleep(400);
    check("menu: Esc closes it", !(await main.js("__app.ui.menuOpen")));
    await sleep(300);
    const fgAfter = await real({ c: "fg" });
    // back to the window you were in (if Deskbud itself was in front, to the last one before it)
    const ours = (await win()).hwnd;
    check("menu: closing gives the keyboard back to the window you were in", fgAfter !== ours && (fgBefore === ours || fgAfter === fgBefore), `${fgBefore} → ${fgAfter} (Deskbud ${ours})`);
  }

  // ---- 4. a real click on a menu item (Focus 25 min chip), then Stop in the header
  if (want(4)) {
  await settle();
    const b = await body();
    await real({ c: "click", x: b.x, y: b.y, b: "right" }); await sleep(700);
    const chip = await main.js(`(() => { const e = [...document.querySelectorAll(".mc-b")].find((e) => /25/.test(e.textContent)); if (!e) return null; e.id = "rc-chip"; return "#rc-chip"; })()`);
    if (!chip) check("focus: the 25 min chip is there", false);
    else {
      const at = await elAt(chip);
      await real({ c: "click", x: at.x, y: at.y }); await sleep(600);
      const running = await main.js("__app.brain.focus.running");
      check("focus: clicking 25 min starts a round", running);
      await real({ c: "click", x: (await body()).x, y: (await body()).y, b: "right" }); await sleep(700);
      const stop = await main.js(`(() => { const e = document.querySelector(".mh-a"); if (!e) return null; e.id = "rc-stop"; return "#rc-stop"; })()`);
      const m = await main.js(`(() => { const m = document.querySelector("[role=menu]"); const r = m.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()`);
      await main.shot("menu-focus-running", { x: m.x - 8, y: m.y - 8, width: m.w + 16, height: m.h + 16 });
      if (stop) { const s = await elAt(stop); await real({ c: "click", x: s.x, y: s.y }); await sleep(500); }
      check("focus: Stop in the menu ends it", !(await main.js("__app.brain.focus.running")));
    }
    await away();
    // a length of your own: Custom → type 35 → Enter (real clicks and keys)
    await real({ c: "click", x: (await body()).x, y: (await body()).y, b: "right" }); await sleep(700);
    const cust = await elAt(".mc-c");
    if (!cust) check("focus: there's a Custom length", false);
    else {
      await real({ c: "click", x: cust.x, y: cust.y }); await sleep(300);
      const field = await main.js("document.activeElement?.matches('.mc-f input') ?? false");
      const m = await main.js(`(() => { const r = document.querySelector("[role=menu]").getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()`);
      await main.shot("menu-custom", { x: m.x - 8, y: m.y - 8, width: m.w + 16, height: m.h + 16 });
      await real({ c: "vkeys", vks: [0x23] }); // End: stays in the field
      await main.js("document.activeElement.select?.()");
      await real({ c: "type", text: "35" }); await sleep(200);
      await real({ c: "key", vk: VK.enter }); await sleep(600);
      const f = await main.js("({ running: __app.brain.focus.running, left: __app.brain.focus.s.endsAt - Date.now(), work: __app.settings.focus.work })");
      check("focus: Custom opens a minutes field with the keyboard in it", field);
      check("focus: typing 35 and Enter starts a 35-minute round", f.running && Math.abs(f.left - 35 * 60_000) < 5000, JSON.stringify(f));
      await main.js("__app.brain.focus.cmd('stop')");
    }
    await away();
  }

  // ---- 5. a bubble with buttons takes real clicks
  if (want(5)) {
  await settle();
    await main.js(`window.__rc.btn = 0; __app.ui.say("Real click test", { buttons: [{ label: "Yes", fn: () => window.__rc.btn++ }] })`);
    await sleep(500);
    const at = await elAt(".bubble button, #bubble button");
    const downs = await main.js("window.__rc.down");
    const why = await main.js(`(() => { const b = document.querySelector(".bubble button").getBoundingClientRect(); const u = document.querySelector(".bubble").getBoundingClientRect(); return { btn: [b.left, b.top, b.width, b.height].map(Math.round), bubble: [u.left, u.top, u.width, u.height].map(Math.round), hit: __app.ui.interactiveRect() && [...["x", "y", "width", "height"].map((k) => Math.round(__app.ui.interactiveRect()[k]))], mz: document.querySelector(".bubble").style.getPropertyValue("--mz"), act: __app.buddy.actionName }; })()`).catch((e) => String(e));
    if (at) { await real({ c: "click", x: at.x, y: at.y }); await sleep(400); }
    const got = await main.js(`window.__rc.down - ${downs}`);
    check("bubble: a button can be clicked", (await main.js("window.__rc.btn")) === 1, `clicked ${JSON.stringify(at)} · pointerdowns ${got} · ${JSON.stringify(why)}`);
  }

  // ---- 6. dev servers: a real node server, stopped with a real click on Stop
  if (want(6)) {
  await settle();
    const port = await freePort();
    const dir = join(OUT, "rc-shop");
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "vite.js"), `require("http").createServer((q, s) => s.end("ok")).listen(${port}, "127.0.0.1");`);
    const srv = spawn(process.execPath, [join(dir, "vite.js")], { cwd: dir, stdio: "ignore" });
    extra.push(srv);
    await sleep(800);
    await main.js("__app.refreshPorts()");
    await main.js("__app.showPorts()"); await sleep(500);
    const row = await main.js(`(() => { const r = [...document.querySelectorAll(".shelf-row")].find((r) => r.textContent.includes(":${port}")); if (!r) return null; const b = r.querySelector("[data-stop]"); b.id = "rc-portstop"; return { text: r.textContent }; })()`);
    check("dev servers: the real server is listed", !!row, row?.text ?? "not in the list: " + JSON.stringify(await main.js(`[__app.settings.menu, window.__rc.calls.filter((c) => c.cmd === "ports_list").slice(-1)]`)));
    const bub = await main.js(`(() => { const r = document.querySelector(".bubble, #bubble").getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()`);
    await main.shot("dev-servers", { x: bub.x - 8, y: bub.y - 8, width: bub.w + 16, height: bub.h + 16 });
    if (row) {
      const at = await elAt("#rc-portstop");
      await real({ c: "click", x: at.x, y: at.y });
      let gone = false;
      for (let i = 0; i < 30 && !gone; i++) { await sleep(200); gone = srv.exitCode !== null; }
      check("dev servers: a real click on Stop stops it", gone);
      await sleep(400);
      const said = await main.js(`document.querySelector(".bubble, #bubble").textContent`);
      check("dev servers: he says the port is free", new RegExp(`${port} is free`).test(said), said);
    }
    await away();
  }

  // ---- 7. he stops walking while the pointer is on him
  if (want(7)) {
  await settle();
    const r = await main.js(`(() => { const w = __app.buddy.world, [lo, hi] = w.range(); return { lo, hi, fx: w.fx, s: w.scale }; })()`);
    const x = r.fx - r.lo > r.hi - r.fx ? r.lo + 60 * r.s : r.hi - 60 * r.s;
    await main.js(`__app.buddy.play("walk", { x: ${x}, maxT: 25 }, { force: true }); 0`);
    await sleep(900);
    const b = await body();
    await real({ c: "move", x: b.x + (x > r.fx ? 30 : -30) * r.s, y: b.y }); await sleep(500);
    const f0 = (await body()).fx; await sleep(1500); const f1 = (await body()).fx;
    const act1 = await main.js("__app.buddy.actionName");
    check("walking: he stops while the real pointer is on him", Math.abs(f1 - f0) < 1, `moved ${Math.round(Math.abs(f1 - f0))}px`);
    await away(); await sleep(1500);
    const f2 = (await body()).fx;
    const act2 = await main.js("__app.buddy.actionName");
    check("walking: he goes on when it moves off", Math.abs(f2 - f1) > 20 * r.s, `moved ${Math.round(Math.abs(f2 - f1))}px; ${act1} → ${act2}`);
  }

  // ---- 8. drag and drop him with the real mouse
  if (want(8)) {
  await settle();
    const b = await body();
    const dx = b.x - 300 > 0 ? -220 : 220;
    await real({ c: "move", x: b.x, y: b.y }); await sleep(200);
    await real({ c: "down" });
    for (let i = 1; i <= 12; i++) { await real({ c: "move", x: b.x + (dx * i) / 12, y: b.y - (i * 8) }); await sleep(30); }
    const dragging = await main.js("__app.buddy.dragging");
    await sleep(200);
    await real({ c: "up" });
    await sleep(2200);
    const a = await body();
    check("drag: he can be picked up", dragging);
    check("drag: dropped where you let go", Math.abs(a.fx - (b.fx + dx)) < 120 * b.scale, `wanted ~${Math.round(b.fx + dx)}, at ${Math.round(a.fx)}`);
    check("drag: back on the ground afterwards", await main.js(`__app.buddy.world.surface.kind !== "air"`));
    await away();
  }

  // ---- 9. text shortcuts in a real app (a scratch text box)
  if (want(9)) {
  await settle();
    const file = join(OUT, "box.txt");
    const ps = join(OUT, "box.ps1");
    writeFileSync(ps, `Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form; $f.Text = "Deskbud real check"; $f.Width = 520; $f.Height = 220; $f.TopMost = $true; $f.StartPosition = "CenterScreen"
$t = New-Object Windows.Forms.TextBox; $t.Multiline = $true; $t.Dock = "Fill"; $t.Font = New-Object Drawing.Font("Segoe UI", 12)
$t.Add_TextChanged({ [IO.File]::WriteAllText("${file.replace(/\\/g, "\\\\")}", $t.Text) })
$f.Controls.Add($t); $f.Add_Shown({ $f.Activate(); $t.Focus() }); [void]$f.ShowDialog()`);
    box = spawn("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-STA", "-File", ps], { stdio: "ignore" });
    extra.push(box);
    await main.js(`__app.patchSettings((s) => { s.snippets.on = true; })`);
    await sleep(2500);
    const bw = (await real({ c: "rect", pid: box.pid, title: "Deskbud real check" }))[0];
    if (!bw) check("shortcuts: the scratch text box opened", false);
    else {
      await real({ c: "click", x: bw.x + bw.w / 2, y: bw.y + bw.h / 2 }); await sleep(300);
      // Deskbud ignores keys typed by programs (SendInput), so its own typing and the keep-alive nudges
      // never set off a shortcut. That's all a script can check here: a real keyboard is needed for the rest
      // (covered by the Rust tests, and by trying it once by hand).
      await real({ c: "type", text: "hi ;shrug" }); await sleep(800);
      const t1 = existsSync(file) ? readFileSync(file, "utf8") : "";
      check("shortcuts: keys typed by another program don't set one off", t1 === "hi ;shrug", JSON.stringify(t1));
    }
    kill(box.pid);
    await main.js(`__app.patchSettings((s) => { s.snippets.on = false; })`);
  }

  // ---- 10. Settings window: opens from the menu with a real click, and an accessibility pass on every tab
  if (want(10)) {
  await settle();
    const b = await body();
    await real({ c: "click", x: b.x, y: b.y, b: "right" }); await sleep(700);
    await main.js(`(() => { const e = [...document.querySelectorAll(".mf-b")].find((e) => /Settings/.test(e.textContent)); e.id = "rc-settings"; })()`);
    const at = await elAt("#rc-settings");
    await real({ c: "click", x: at.x, y: at.y });
    let panel = null;
    try { panel = await connect((u) => u.includes("panel.html")); } catch {}
    check("settings: opens from the menu", !!panel);
    if (panel) {
      await sleep(1500);
      const tabs = await panel.js(`[...document.querySelectorAll("[role=tab], nav button, .tabs button")].map((t) => t.textContent.trim()).filter(Boolean)`);
      note(`settings tabs: ${tabs.join(", ")}`);
      for (const [i, t] of tabs.entries()) {
        await panel.js(`[...document.querySelectorAll("[role=tab], nav button, .tabs button")].filter((t) => t.textContent.trim())[${i}].click()`);
        await sleep(500);
        await panel.shot(`panel-${i}-${t.replace(/[^a-z0-9]+/gi, "_")}`);
        const a = await panel.js(AUDIT("body"));
        for (const k of Object.keys(a)) if (a[k].length) check(`settings a11y (${t}): ${k}`, false, a[k].slice(0, 4).join(" | "));
      }
      const cut = await panel.js(`[...document.querySelectorAll("nav button em")].filter((e) => e.scrollWidth > e.clientWidth + 1 || e.getBoundingClientRect().right > innerWidth).map((e) => e.textContent)`);
      check("settings: every tab label shows whole (Reminders too)", !cut.length, cut.join(", "));
      await panel.js(`[...document.querySelectorAll("nav button")].find((b) => /Settings/.test(b.textContent)).click()`); await sleep(500);
      const sq = await panel.js(`(() => { const q = document.querySelector("#sq"); q.value = "hearing"; q.dispatchEvent(new Event("input"));
        const vis = (sel) => [...document.querySelectorAll(sel)].filter((e) => e.offsetParent).length;
        const r = { cards: vis(".card"), rows: vis(".setting") }; q.value = "zzqx"; q.dispatchEvent(new Event("input"));
        r.none = !document.querySelector(".sq-none").hidden; q.value = ""; q.dispatchEvent(new Event("input")); r.all = vis(".card"); return r; })()`);
      check("settings: search narrows to what you typed", sq.cards >= 1 && sq.cards <= 2 && sq.rows <= 3 && sq.none && sq.all >= 1, JSON.stringify(sq));
      check("settings: grouped by task", (await panel.js(`document.querySelectorAll(".sgroup").length`)) >= 5);
      check("settings: no script errors", panel.errors.length === 0, panel.errors.slice(0, 3).join(" | "));
      await panel.js("window.close()").catch(() => {});
      panel.close();
    }
  }

  const bubbleRect = () => main.js(`(() => { const r = document.querySelector(".bubble, #bubble").getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()`);
  const shotBubble = async (name) => { const b = await bubbleRect(); await main.shot(name, { x: b.x - 8, y: b.y - 8, width: b.w + 16, height: b.h + 16 }); };
  const auditBubble = async (what) => {
    // (his window never takes the keyboard by itself, and a focus ring only shows in one that has it)
    await main.send("Emulation.setFocusEmulationEnabled", { enabled: true });
    const a = await main.js(AUDIT(".bubble, #bubble"));
    await main.send("Emulation.setFocusEmulationEnabled", { enabled: false });
    const issues = Object.entries(a).filter(([, v]) => v.length);
    check(`${what}: accessibility of the bubble`, !issues.length, issues.map(([k, v]) => `${k}: ${v.slice(0, 3).join(" | ")}`).join(" ; "));
  };

  // ---- 11. app updates: the real winget list, the bubble, Skip (no app is updated: that installs software)
  if (want(11)) {
    await settle();
    await main.js("(() => { __app.updates.soon(0); return __app.updates.tick(); })()");
    let n = 0;
    for (let i = 0; i < 90 && !n; i++) { await sleep(1000); n = await main.js("__app.updates.pending.length"); }
    const err = await main.js("__app.updates.error");
    check("app updates: winget's list arrives", n > 0, err ? `error: ${err}` : `${n} waiting`);
    const inMenu = await main.js(`JSON.stringify(__app.menuModel()).includes("Updates · ${n}")`).catch(() => false);
    check("app updates: the menu shows Updates · n", inMenu);
    if (n) {
      await main.js("__app.ui.hideBubble(); __app.showUpdates()"); await sleep(600);
      const rows = await main.js(`[...document.querySelectorAll(".shelf-row.upd")].map((r) => r.textContent)`);
      check("app updates: the bubble lists them with versions", rows.length === Math.min(6, n) && rows.every((t) => t.includes("→")), rows.slice(0, 2).join(" | "));
      await shotBubble("app-updates");
      await auditBubble("app updates");
      const skipped = await main.js(`(() => { const b = document.querySelector("[data-skip='0']"); const id = __app.updates.pending[0].id; b.click(); return id; })()`);
      await sleep(1200);
      const after = await main.js(`({ n: __app.updates.pending.length, skip: __app.settings.appUpdates.skip })`);
      check("app updates: × skips that version", after.n === n - 1 && !!after.skip[skipped], JSON.stringify({ skipped, ...after }).slice(0, 200));
    }
  }

  // ---- 12. brightness: a slider per screen, and moving one really changes that screen (then it's put back)
  if (want(12)) {
    await settle();
    const screens = await main.js(`window.__TAURI_INTERNALS__.invoke("screens")`);
    const can = screens.filter((s) => s.level !== null);
    note(`screens: ${screens.map((s) => `${s.name} ${s.level ?? "n/a"}`).join(", ")}`);
    check("brightness: the menu has Brightness… with a second screen", !(await main.js("__app.brain.multiScreen")) || await main.js(`JSON.stringify(__app.menuModel()).includes("Brightness")`));
    await main.js("__app.showBrightness()"); await sleep(1500);
    const sliders = await main.js(`[...document.querySelectorAll(".bri-row input")].map((r) => ({ v: +r.value, name: r.getAttribute("aria-label") }))`);
    check("brightness: one slider per screen that can be set", sliders.length === can.length && sliders.every((s, i) => s.v === can[i].level), JSON.stringify(sliders));
    await shotBubble("brightness");
    await auditBubble("brightness");
    for (const [i, s] of can.entries()) {
      const to = Math.max(5, s.level - 10);
      const move = (v) => main.js(`(() => { const r = document.querySelectorAll(".bri-row input")[${i}]; r.value = "${v}"; r.dispatchEvent(new Event("input", { bubbles: true })); return r.nextElementSibling.textContent; })()`);
      const label = await move(to);
      await sleep(1500);
      const now = (await main.js(`window.__TAURI_INTERNALS__.invoke("screens")`)).find((x) => x.id === s.id)?.level;
      await move(s.level);
      await sleep(1500);
      const back = (await main.js(`window.__TAURI_INTERNALS__.invoke("screens")`)).find((x) => x.id === s.id)?.level;
      check(`brightness: the ${s.name} slider sets it (${s.level} → ${to} → back)`, Math.abs(now - to) <= 1 && label === `${to}%`, `read ${now}, label ${label}`);
      check(`brightness: the ${s.name} is back at ${s.level}`, Math.abs(back - s.level) <= 1, `read ${back}`);
    }
    await main.js("__app.ui.hideBubble()");
  }

  // ---- 13. the window is only his own box (at a screen edge, or smooth movement off): menu, hint and
  //          bubbles still fit inside it (full size ran off the side once)
  if (want(13)) {
    await settle();
    await main.js("(() => { const w = __app.buddy.world; w.stageMode = false; w.applyPosition(true); })()");
    await sleep(1500);
    const inside = (sel) => main.js(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return "missing"; const r = e.getBoundingClientRect(); const ok = r.left >= -1 && r.top >= -1 && r.right <= innerWidth + 1 && r.bottom <= innerHeight + 1; return ok ? true : JSON.stringify({ l: Math.round(r.left), t: Math.round(r.top), r: Math.round(r.right), b: Math.round(r.bottom), win: [innerWidth, innerHeight] }); })()`);
    const winSize = await main.js("[innerWidth, innerHeight]");
    note(`box window: ${winSize.join("×")} css px`);
    await main.js("__app.ui.openMenu(__app.menuModel)"); await sleep(500);
    const mi = await inside(".menu");
    check("box window: the menu fits", mi === true, String(mi));
    const m = await main.js(`(() => { const r = document.querySelector(".menu").getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()`);
    await main.shot("box-menu", { x: Math.max(0, m.x - 4), y: Math.max(0, m.y - 4), width: Math.min(winSize[0], m.w + 8), height: Math.min(winSize[1], m.h + 8) });
    // a hint: point at a row with one (what the mouse would do)
    await main.js(`(() => { const r = [...document.querySelectorAll(".menu [data-tip]")].at(-1); r.dispatchEvent(new PointerEvent("pointerenter", { bubbles: true })); r.dispatchEvent(new MouseEvent("mouseover", { bubbles: true })); r.dispatchEvent(new PointerEvent("pointermove", { bubbles: true })); })()`);
    await sleep(900);
    const shown = await main.js(`document.querySelector(".mtip")?.classList.contains("show") ?? false`);
    if (shown) { const ti = await inside(".mtip"); check("box window: a menu hint fits", ti === true, String(ti)); }
    else note("hint didn't open from synthetic events (not checked)");
    await main.js("__app.ui.closeMenu()"); await sleep(300);
    await main.js(`__app.ui.say("A long bubble with buttons, to see that it stays inside his box when the window is only that big", { buttons: [{ label: "First button", fn: () => {} }, { label: "Second", fn: () => {} }, { label: "Third", fn: () => {} }] })`);
    await sleep(700);
    const bi = await inside(".bubble");
    check("box window: a wide bubble fits", bi === true, String(bi));
    await shotBubble("box-bubble");
    await main.js("(() => { __app.ui.hideBubble(); const w = __app.buddy.world; w.stageMode = true; w.applyPosition(true); })()");
  }

  // ---- 14. sing along: a real LRCLIB search through the app; lyric bubbles if a song is playing now
  if (want(14)) {
    await settle();
    const json = await main.js(`window.__TAURI_INTERNALS__.invoke("lrclib", { query: "search?track_name=Never%20Gonna%20Give%20You%20Up&artist_name=Rick%20Astley" })`).catch((e) => "ERR " + e);
    const n = await main.js(`(() => { const a = JSON.parse(${JSON.stringify(json)}); return a.filter((h) => h.syncedLyrics).length; })()`).catch(() => 0);
    check("sing along: LRCLIB answers through the app", n > 0, `${n} timed results`);
    const t = await main.js(`window.__TAURI_INTERNALS__.invoke("song_time")`);
    note(`playing now: ${t ? `${t.artist} – ${t.title} at ${Math.round(t.pos_ms / 1000)} s of ${Math.round(t.dur_ms / 1000)} s (${t.playing ? "playing" : "paused"})` : "nothing"}`);
    if (t?.playing) {
      await main.js("__app.settings.singAlong = true");
      const seen = new Set();
      let shot = false;
      for (let i = 0; i < 40; i++) {
        await sleep(500);
        const s = await main.js(`__app.ui.currentKey === "♪" && __app.ui.bubbleVisible ? document.querySelector(".bubble").textContent.trim() : ""`);
        if (s) seen.add(s);
        if (s && !shot) { shot = true; await sleep(400); await shotBubble("sing-along"); }
      }
      const st = await main.js(`__app.sing && { lines: __app.sing.lines.length }`);
      note(`lyrics found: ${st?.lines ?? 0} lines; shown: ${[...seen].slice(0, 4).join(" / ")}`);
      check("sing along: a playing song with lyrics gets its lines in bubbles", !st?.lines || seen.size > 0, `${seen.size} lines shown`);
      await main.js("__app.settings.singAlong = false; __app.ui.hideBubble()");
    } else note("no song playing: play one to see lyric bubbles (not checked)");
  }

  // ---- 15. hearing: a quiet test tone into the headphones is counted at the level it should be
  if (want(15)) {
    await settle();
    await main.js("__app.settings.hearing = false"); // his own 10 s count would take the reading first
    const s0 = await main.js(`window.__TAURI_INTERNALS__.invoke("hearing_take")`);
    const wav = join(OUT, "tone.wav");
    { const sr = 48000, n = sr * 2, b = Buffer.alloc(44 + n * 2); b.write("RIFF", 0); b.writeUInt32LE(36 + n * 2, 4); b.write("WAVEfmt ", 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22); b.writeUInt32LE(sr, 24); b.writeUInt32LE(sr * 2, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write("data", 36); b.writeUInt32LE(n * 2, 40);
      for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(Math.sin(2 * Math.PI * 440 * i / sr) * 0.05 * 32767), 44 + i * 2); writeFileSync(wav, b); }
    execFileSync("powershell", ["-NoProfile", "-Command", `(New-Object Media.SoundPlayer '${wav}').PlaySync()`]);
    const s = await main.js(`window.__TAURI_INTERNALS__.invoke("hearing_take")`);
    const dev = await main.js(`window.__TAURI_INTERNALS__.invoke("song_time").then(() => null)`).catch(() => null);
    note(`before the tone: ${JSON.stringify(s0)} · with it: ${JSON.stringify(s)}`);
    // 0.05 mono → 0.0354 per channel → 100 + 20·log10(0.0354) − 9 + volume dB ≈ 62 dB at full volume
    check("hearing: the test tone is counted (headphones)", s.on_secs === 0 || (s.secs >= 1 && s.secs <= 3), JSON.stringify(s));
    if (s.secs) check("hearing: at about the level it should be", s.leq > 45 && s.leq < 63, `${s.leq.toFixed(1)} dB`);
    else note("the output isn't headphones: nothing counted (by design)");
    await main.js("__app.settings.hearing = true");
    await main.js(`__app.tellHearing({ kind: "loud", db: 94, hours: 1.6 })`); await sleep(700);
    const txt = await main.js(`document.querySelector(".bubble").textContent`);
    check("hearing: the warning offers Turn it down", /Turn it down/.test(txt) && /94 dB/.test(txt), txt.slice(0, 120));
    await shotBubble("hearing-warning");
    await auditBubble("hearing warning");
    await main.js("__app.ui.hideBubble()");
  }

  // ---- 16. at each screen's left and right edge (his box straddles it, so the window is only his box):
  //          the menu, measured on screen, stays on his screen
  if (want(16)) {
    await settle();
    const mons = await main.js(`__app.buddy.world.monitors.map((m) => ({ x: m.work.x, y: m.work.y, w: m.work.w, h: m.work.h }))`);
    note(`screens (work areas, px): ${mons.map((m) => `${m.x},${m.y} ${m.w}×${m.h}`).join(" · ")}`);
    const smooth0 = await main.js("__app.buddy.world.stageMode");
    for (const smooth of [true, false]) for (const [mi, m] of mons.entries()) for (const at of ["left", "middle", "right"]) {
      const fx = at === "left" ? m.x + 25 : at === "right" ? m.x + m.w - 25 : m.x + Math.round(m.w / 2);
      const where = `${smooth ? "smooth" : "box"}, screen ${mi + 1} ${at === "middle" ? "middle" : `${at} edge`}`;
      await main.js(`(() => { __app.ui.closeMenu(); const b = __app.buddy, w = b.world; b.stop(); w.stageMode = ${smooth}; w.fx = ${fx}; w.applyPosition(true); })()`);
      await sleep(1200);
      await main.js(`(() => { __app.buddy.world.fx = ${fx}; __app.buddy.world.applyPosition(true); __app.ui.openMenu(__app.menuModel); })()`);
      await sleep(700);
      const w = await win();
      // menu and his body (head centre ± 82 rig px, the hair), in screen px
      const r = await main.js(`(() => { const r = document.querySelector(".menu").getBoundingClientRect(), h = document.querySelector("#stage").getBoundingClientRect(), k = h.width / 280, bx = h.left + (140 + __app.buddy.pose.x) * k;
        return { l: r.left, t: r.top, r: r.right, b: r.bottom, bl: bx - 82 * k, br: bx + 82 * k, dpr: devicePixelRatio, side: __app.ui.menuSide, mz: document.querySelector(".menu").style.getPropertyValue("--mz") }; })()`);
      const X = (v) => Math.round(w.x + v * r.dpr), Y = (v) => Math.round(w.y + v * r.dpr);
      const s = { l: X(r.l), r: X(r.r), t: Y(r.t), b: Y(r.b) }, body = { l: X(r.bl), r: X(r.br) };
      const onScreen = s.l >= m.x - 1 && s.r <= m.x + m.w + 1 && s.t >= m.y - 1 && s.b <= m.y + m.h + 1;
      const info = `menu ${s.l}…${s.r} × ${s.t}…${s.b}, him ${body.l}…${body.r}, screen ${m.x}…${m.x + m.w}, window ${w.x},${w.y} ${w.w}×${w.h}, side ${r.side}, mz ${r.mz}`;
      check(`menu: ${where}: stays on the screen`, onScreen, info);
      if (smooth) {
        // beside him: right unless he's at the right edge; never over him
        const want = at === "right" ? "left" : "right";
        const clear = s.r <= body.l || s.l >= body.r;
        check(`menu: ${where}: opens on his ${want}, not over him`, r.side === want && clear, info);
      }
      if (!onScreen || (smooth && r.side === null) || (smooth && at !== "left")) await main.shot(`menu-${smooth ? "s" : "b"}${mi + 1}-${at}`, { x: Math.max(0, Math.min(r.l, r.bl) - 4), y: Math.max(0, r.t - 4), width: Math.max(r.r, r.br) - Math.min(r.l, r.bl) + 8, height: r.b - r.t + 8 });
    }
    await main.js(`(() => { __app.ui.closeMenu(); const w = __app.buddy.world; w.stageMode = ${smooth0}; w.applyPosition(true); })()`);
  }

  // ---- 17. hints with the menu on his right and on his left: a real hover over a row in each column;
  //          the hint sits just under (or over) its row, on screen, and is the same either side
  if (want(17)) {
    await settle();
    const m = (await main.js(`__app.buddy.world.monitors.map((m) => m.work)`))[0];
    const smooth0 = await main.js("__app.buddy.world.stageMode");
    const seen = {};
    for (const [side, fx] of [["right", m.x + Math.round(m.w / 2)], ["left", m.x + m.w - 25]]) {
      await main.js(`(() => { __app.ui.closeMenu(); const b = __app.buddy, w = b.world; b.stop(); w.stageMode = true; w.fx = ${fx}; w.applyPosition(true); })()`);
      await sleep(1200);
      await main.js(`(() => { __app.ui.openMenu(__app.menuModel); })()`);
      await sleep(700);
      for (const col of [0, 1]) {
        const sel = `.menu .ml > [data-tip]:nth-child(${col + 1})`;
        if (!(await main.js(`!!document.querySelector(${JSON.stringify(sel)})`))) { note(`hint: no row in column ${col + 1}`); continue; }
        const park = await elAt(".menu .mh"); // off the rows, still on the menu
        await real({ c: "move", x: park.x, y: park.y }); await sleep(500);
        const at = await elAt(sel);
        await real({ c: "move", x: at.x, y: at.y }); await sleep(1000);
        const w = await win();
        const r = await main.js(`(() => { const t = document.querySelector(".mtip"), a = t.getBoundingClientRect(), b = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(), mz = t.style.getPropertyValue("--mz");
          return { show: t.classList.contains("show"), dx: Math.round(a.left + a.width / 2 - (b.left + b.width / 2)), dy: Math.round(a.top - b.bottom), w: Math.round(a.width), h: Math.round(a.height), l: a.left, t: a.top, r: a.right, b: a.bottom, rl: b.left, rt: b.top, rr: b.right, rb: b.bottom, mz, dpr: devicePixelRatio, op: getComputedStyle(t).opacity }; })()`);
        const sl = Math.round(w.x + r.l * r.dpr), sr = Math.round(w.x + r.r * r.dpr);
        const ok = r.show && sl >= m.x - 1 && sr <= m.x + m.w + 1 && Math.abs(r.dy) <= 12;
        seen[`${side}${col}`] = r;
        check(`hint: menu on his ${side}, column ${col + 1}: shows by its row, on screen`, ok, `shown ${r.show}, opacity ${r.op}, ${r.w}×${r.h}, centre ${r.dx} px from the row's, top ${r.dy} px below it, mz ${r.mz}`);
        const x0 = Math.min(r.l, r.rl) - 6, y0 = Math.min(r.t, r.rt) - 6;
        await main.shot(`hint-${side}-${col + 1}`, { x: Math.max(0, x0), y: Math.max(0, y0), width: Math.max(r.r, r.rr) - x0 + 6, height: Math.max(r.b, r.rb) - y0 + 6 });
      }
    }
    for (const col of [0, 1]) {
      const a = seen[`right${col}`], b = seen[`left${col}`];
      if (a && b) check(`hint: column ${col + 1} looks the same with the menu on either side`, a.w === b.w && a.h === b.h && a.mz === b.mz && Math.abs(a.dy - b.dy) <= 2 && Math.abs(a.dx - b.dx) <= 2, `right ${a.w}×${a.h} dx ${a.dx} dy ${a.dy} mz ${a.mz} · left ${b.w}×${b.h} dx ${b.dx} dy ${b.dy} mz ${b.mz}`);
    }
    await main.js(`(() => { __app.ui.closeMenu(); const w = __app.buddy.world; w.stageMode = ${smooth0}; w.applyPosition(true); })()`);
  }

  // ---- 18. bubbles take turns by how much they matter; a long command scrolls; the menu's More…
  if (want(18)) {
    await settle();
    // a reminder can't cover something waiting for your answer: it waits, then comes back
    await main.js(`(() => { window.__rc.q = []; const P = { ask: 5, low: 1, meeting: 4 };
      __app.ui.say("Claude asks (test)", { key: "!rc-ask", prio: P.ask, buttons: [{ label: "Deny", fn: () => window.__rc.q.push("ask") }] });
      __app.ui.say("Water? (test)", { key: "rc-low", prio: P.low, onShow: (el) => { window.__rc.q.push("shown-low"); el.querySelector(".bubble-btns button")?.setAttribute("data-rc", "low"); }, buttons: [{ label: "Done", fn: () => window.__rc.q.push("low") }] });
    })()`);
    await sleep(500);
    check("turns: a reminder doesn't cover Claude asking", await main.js(`__app.ui.currentKey === "!rc-ask"`), await main.js("__app.ui.currentKey"));
    let at = await elAt(".bubble-btns button");
    if (at) { await real({ c: "click", x: at.x, y: at.y }); await sleep(900); }
    check("turns: answered, the reminder that waited comes back", await main.js(`__app.ui.currentKey === "rc-low" && __app.ui.bubbleVisible`), await main.js("__app.ui.currentKey"));
    check("turns: a bubble that waited is wired up when it shows (onShow ran)", await main.js(`window.__rc.q.includes("shown-low") && !!document.querySelector('[data-rc="low"]')`));
    // something more important comes: the reminder steps aside and comes back after
    await main.js(`__app.ui.say("Standup in 5 min (test)", { key: "!rc-meet", prio: 4, buttons: [{ label: "OK", fn: () => window.__rc.q.push("meet") }] })`);
    await sleep(500);
    check("turns: a meeting takes the place of a reminder", await main.js(`__app.ui.currentKey === "!rc-meet"`));
    at = await elAt(".bubble-btns button");
    if (at) { await real({ c: "click", x: at.x, y: at.y }); await sleep(900); }
    check("turns: the reminder it moved aside comes back, still clickable", await main.js(`__app.ui.currentKey === "rc-low"`));
    at = await elAt(".bubble-btns button");
    if (at) { await real({ c: "click", x: at.x, y: at.y }); await sleep(500); }
    check("turns: each button answered once, in order", JSON.stringify(await main.js("window.__rc.q.filter((x) => !x.startsWith('shown'))")) === JSON.stringify(["ask", "meet", "low"]), JSON.stringify(await main.js("window.__rc.q")));

    // the permission bubble's command: all of it, scrolled with the real wheel instead of cut off
    await settle();
    const cmd = "cd repo && " + "npm run step && ".repeat(40) + "rm -rf build";
    await main.js(`__app.ui.say('🔐 Claude wants to use <b>Bash</b><code class="perm">' + ${JSON.stringify(cmd)} + '</code>', { html: true, ms: 0, key: "!rc-perm", buttons: [{ label: "Allow", fn: () => {} }, { label: "Deny", fn: () => {} }] })`);
    await sleep(600);
    const code = await main.js(`(() => { const c = document.querySelector(".bubble code.perm"); return { text: c.textContent.length, sh: c.scrollHeight, ch: c.clientHeight, top: c.scrollTop, ov: getComputedStyle(c).overflowY }; })()`);
    check("perm: the whole command is in the bubble", code.text === cmd.length, `${code.text} of ${cmd.length} chars`);
    check("perm: a long command scrolls (nothing hidden for good)", code.ov === "auto" && code.sh > code.ch, JSON.stringify(code));
    const c = await elAt(".bubble code.perm");
    await real({ c: "move", x: c.x, y: c.y }); await sleep(200);
    for (let i = 0; i < 6; i++) { await real({ c: "wheel", d: -120 }); await sleep(60); }
    await sleep(300);
    const after = await main.js(`document.querySelector(".bubble code.perm").scrollTop`);
    check("perm: the real mouse wheel scrolls to the end of it", after > 0, `scrollTop ${after}`);
    const bb = await main.js(`(() => { const r = document.querySelector(".bubble").getBoundingClientRect(); return { x: r.left, y: r.top, width: r.width, height: r.height }; })()`);
    await main.shot("perm-bubble", { x: bb.x - 8, y: bb.y - 8, width: bb.width + 16, height: bb.height + 16 });
    check("perm: no button is pre-highlighted", await main.js(`!document.querySelector(".bubble-btns button.primary")`));
    await settle();

    // the menu: the rest of the list waits behind More…, which opens in place with a real click
    const b = await body();
    await real({ c: "click", x: b.x, y: b.y, b: "right" }); await sleep(700);
    const n0 = await main.js(`document.querySelectorAll(".menu .ml-b").length`);
    check("menu: the quick buttons beside him step out of the menu's way", await main.js(`(() => { const c = document.querySelector(".chips"); return !c || !c.querySelector(".show") || getComputedStyle(c).visibility === "hidden"; })()`));
    const more = await elAt(".menu .ml-more");
    if (!more) note("menu: no More… (every list entry fits, or few are switched on)");
    else {
      const h0 = await main.js(`document.querySelector(".menu").getBoundingClientRect().height`);
      await real({ c: "click", x: more.x, y: more.y }); await sleep(500);
      const n1 = await main.js(`document.querySelectorAll(".menu .ml-b").length`);
      const cut = await main.js(`[...document.querySelectorAll(".menu button span")].filter((e) => e.offsetParent && e.scrollWidth > e.clientWidth + 1).map((e) => e.textContent)`);
      check("menu: no label is cut off (with live counts like Updates · 18)", cut.length === 0, cut.join(" | "));
      check("menu: More… opens the rest in place (the menu stays open)", (await main.js("__app.ui.menuOpen")) && n1 > n0 && !(await main.js(`!!document.querySelector(".menu .ml-more")`)), `${n0} → ${n1} rows`);
      const m = await main.js(`(() => { const r = document.querySelector("[role=menu]").getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()`);
      note(`menu: ${Math.round(h0)} px tall, ${Math.round(m.h)} px with More… open`);
      await main.shot("menu-more", { x: m.x - 8, y: m.y - 8, width: m.w + 16, height: m.h + 16 });
      await real({ c: "key", vk: VK.esc }); await sleep(400);
      await real({ c: "click", x: b.x, y: b.y, b: "right" }); await sleep(700);
      check("menu: opens short again next time", await main.js(`!!document.querySelector(".menu .ml-more")`));
      await real({ c: "key", vk: VK.esc }); await sleep(400);
    }
    const seg = await main.js(`[...document.querySelectorAll(".menu .mseg-b")].map((e) => e.dataset.label)`);
    check("menu: modes read as one scale, Chill · Work · Quiet", JSON.stringify(seg) === JSON.stringify(["Chill", "Work", "Quiet"]), JSON.stringify(seg));
  }

  check("whole run: no script errors in the buddy", main.errors.length === 0, main.errors.slice(0, 3).join(" | "));
  await real({ c: "move", x: before.x, y: before.y });
} catch (e) {
  console.error(e);
  check("ran to the end", false, String(e.message ?? e));
} finally {
  await cleanup();
}
const bad = results.filter((r) => !r.ok);
console.log(`\n${bad.length ? `${bad.length} of ${results.length} checks failed` : `all ${results.length} checks passed`}  ·  screenshots: ${OUT}`);
process.exit(bad.length ? 1 : 0);

// ------------------------------------------------------------------ accessibility pass (runs in the page)
// WCAG 2.2 AA basics that can be checked from the DOM: names, contrast, target size, visible focus, roles.
function AUDIT(rootSel) {
  return `(() => {
    const root = document.querySelector(${JSON.stringify(rootSel)}) ?? document.body;
    const out = { "every control has a name": [], "text contrast ≥ 4.5:1 (3:1 large)": [], "targets ≥ 24×24 px": [], "focus is visible": [], "images have alt text": [], "form fields have labels": [] };
    const vis = (e) => { const r = e.getBoundingClientRect(); const cs = getComputedStyle(e); return r.width > 0 && r.height > 0 && cs.visibility !== "hidden" && cs.display !== "none" && +cs.opacity !== 0; };
    const name = (e) => (e.getAttribute("aria-label") || e.getAttribute("aria-labelledby") && document.getElementById(e.getAttribute("aria-labelledby"))?.textContent || e.textContent || e.getAttribute("title") || e.value || "").trim();
    const who = (e) => (e.dataset?.label || name(e) || e.id || e.className || e.tagName).toString().slice(0, 40);
    const ctrls = [...root.querySelectorAll('button, a[href], input, select, textarea, [role^="menuitem"], [role=button], [role=tab], [role=switch], [role=checkbox], [tabindex]:not([tabindex="-1"])')].filter(vis);
    // names
    for (const e of ctrls) {
      if (e.matches("input, select, textarea")) {
        const lab = e.labels?.length || e.getAttribute("aria-label") || e.getAttribute("aria-labelledby") || e.closest("label") || e.title || (e.type === "hidden");
        if (!lab && !["submit", "button"].includes(e.type)) out["form fields have labels"].push((e.name || e.id || e.type) + " " + (e.placeholder ? "(placeholder only)" : ""));
      } else if (!name(e)) out["every control has a name"].push(e.outerHTML.slice(0, 70));
    }
    // targets (WCAG 2.5.8: 24×24, inline links in text excepted)
    for (const e of ctrls) {
      if (e.matches("input[type=checkbox], input[type=radio]") && e.closest("label")) continue;
      if (e.matches("a") && getComputedStyle(e).display === "inline") continue;
      const r = e.getBoundingClientRect();
      if (r.width < 23.5 || r.height < 23.5) // (half a pixel is only rounding)
        out["targets ≥ 24×24 px"].push(who(e) + " " + Math.round(r.width) + "×" + Math.round(r.height));
    }
    // images
    for (const i of root.querySelectorAll("img")) if (vis(i) && !i.hasAttribute("alt")) out["images have alt text"].push(i.src.split("/").pop());
    // contrast (WCAG 1.4.3) for every visible text node
    // any CSS colour (oklch, color-mix, color(srgb …)) → sRGB, by letting a canvas paint it
    const cv = document.createElement("canvas"); cv.width = cv.height = 1; const cx = cv.getContext("2d", { willReadFrequently: true });
    const rgb = (c) => { cx.clearRect(0, 0, 1, 1); cx.fillStyle = "#000"; cx.fillStyle = c; cx.fillRect(0, 0, 1, 1); const d = cx.getImageData(0, 0, 1, 1).data; return { r: d[0], g: d[1], b: d[2], a: d[3] / 255 }; };
    const lum = ({ r, g, b }) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
    const mix = (top, bot) => ({ r: top.r * top.a + bot.r * (1 - top.a), g: top.g * top.a + bot.g * (1 - top.a), b: top.b * top.a + bot.b * (1 - top.a), a: 1 });
    const bgOf = (e) => {
      const stack = [];
      for (let n = e; n && n.nodeType === 1; n = n.parentElement) { const c = rgb(getComputedStyle(n).backgroundColor); if (c.a > 0) stack.push(c); if (c.a >= 1) break; }
      let c = { r: 255, g: 255, b: 255, a: 1 }; // assume a light surface under a see-through one
      for (const s of stack.reverse()) c = mix(s, c);
      return c;
    };
    const seen = new Set();
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const t = walker.currentNode, e = t.parentElement;
      if (!t.textContent.trim() || !e || seen.has(e) || !vis(e)) continue;
      seen.add(e);
      const cs = getComputedStyle(e);
      if (e.closest("svg")) continue;
      const fg = mix(rgb(cs.color), bgOf(e)), bg = bgOf(e);
      const L1 = lum(fg), L2 = lum(bg), ratio = (Math.max(L1, L2) + 0.05) / (Math.min(L1, L2) + 0.05);
      const px = parseFloat(cs.fontSize), bold = +cs.fontWeight >= 700;
      const need = px >= 24 || (bold && px >= 18.66) ? 3 : 4.5;
      if (ratio < need) out["text contrast ≥ 4.5:1 (3:1 large)"].push('"' + t.textContent.trim().slice(0, 24) + '" ' + ratio.toFixed(2) + ":1");
    }
    // focus visible (WCAG 2.4.7): focusing changes outline, box-shadow, border or background
    for (const e of ctrls.slice(0, 40)) {
      if (e.matches("input[type=range]")) continue;
      const look = () => { const c = getComputedStyle(e); return [c.outlineStyle !== "none" && parseFloat(c.outlineWidth) > 0 ? c.outlineColor + c.outlineWidth : "", c.boxShadow, c.borderColor, c.backgroundColor].join("|"); };
      const prev = document.activeElement;
      const still = document.createElement("style"); still.textContent = "*, *::before, *::after { transition: none !important; animation: none !important; }"; document.head.append(still);
      e.blur(); const a = look();
      e.focus({ preventScroll: true, focusVisible: true }); const b = document.activeElement === e ? look() : a;
      if (document.activeElement === e && a === b) out["focus is visible"].push(who(e));
      e.blur(); prev?.focus?.({ preventScroll: true });
      still.remove(); // (a focus ring that fades in would be read before it shows)
    }
    return out;
  })()`;
}
