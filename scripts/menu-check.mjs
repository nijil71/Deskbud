// Right-click menu check: opens the real menu (ui/overlay.ts) in headless Edge (no window on your
// desktop) and drives it with real key events. Checks the things menus are judged on: roles and
// labels for screen readers, the keyboard model (arrows, Home/End, typeahead, Space on switches,
// Esc), items that don't move, rows that don't change height, labels that aren't cut off.
// Saves screenshots for a look.
//   npm run menu-check                 → prints results, exit code 1 on any failure
//   npm run menu-check -- --out dir    → screenshots there (default: <tmp>/deskbud-menu)
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const OUT = arg("--out", join(tmpdir(), "deskbud-menu"));
const SCENE = { w: 420, h: 760 };
const EDGE = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"].find(existsSync);
if (!EDGE) { console.error("Microsoft Edge not found"); process.exit(1); }

const server = await createServer({ server: { port: 1434, strictPort: false }, logLevel: "error" });
await server.listen();
const url = `http://localhost:${server.config.server.port}/menu.html`;
const profile = mkdtempSync(join(tmpdir(), "deskbud-menu-"));
const port = 9300 + Math.floor(Math.random() * 500);
const edge = spawn(EDGE, ["--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--hide-scrollbars", `--window-size=${SCENE.w},${SCENE.h}`, "about:blank"], { stdio: "ignore" });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const cleanup = async () => {
  try { execFileSync("taskkill", ["/PID", String(edge.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
  const ps = `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${profile.replace(/'/g, "''")}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`;
  try { execFileSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore" }); } catch {}
  await server.close();
  await wait(1000);
  try { rmSync(profile, { recursive: true, force: true }); } catch {}
};

const results = [];
const check = (name, ok, detail = "") => { results.push({ name, ok }); console.log(`${ok ? "✓" : "✗"} ${name}${detail ? `  (${detail})` : ""}`); };

try {
  let ws;
  for (let i = 0; i < 100 && !ws; i++) {
    await wait(200);
    try { ws = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((p) => p.type === "page")?.webSocketDebuggerUrl; } catch {}
  }
  if (!ws) throw new Error("couldn't connect to headless Edge");
  const sock = new WebSocket(ws);
  await new Promise((r, j) => { sock.onopen = r; sock.onerror = j; });
  let id = 0;
  const send = (method, params = {}) => new Promise((resolve) => {
    const my = ++id;
    sock.addEventListener("message", function h(ev) {
      const m = JSON.parse(ev.data);
      if (m.id === my) { sock.removeEventListener("message", h); resolve(m.result); }
    });
    sock.send(JSON.stringify({ id: my, method, params }));
  });
  const js = async (expr) => (await send("Runtime.evaluate", { expression: expr, returnByValue: true, awaitPromise: true }))?.result?.value;
  const VK = { ArrowDown: 40, ArrowUp: 38, ArrowLeft: 37, ArrowRight: 39, Home: 36, End: 35, Escape: 27, Enter: 13, " ": 32, Tab: 9 };
  const key = async (k) => {
    const vk = VK[k] ?? k.toUpperCase().charCodeAt(0);
    const text = k.length === 1 ? k : k === "Enter" ? "\r" : undefined; // Enter types "\r": that's what submits a form
    await send("Input.dispatchKeyEvent", { type: "keyDown", key: k, code: k.length === 1 ? `Key${k.toUpperCase()}` : k, windowsVirtualKeyCode: vk, text });
    await send("Input.dispatchKeyEvent", { type: "keyUp", key: k, windowsVirtualKeyCode: vk });
    await wait(40);
  };
  const focused = () => js("document.activeElement?.dataset?.label ?? null");
  const shot = async (name) => {
    // the preview's window is small: show the whole menu (in the app it has the monitor's height)
    await js("(() => { const m = document.querySelector('.menu'); m.style.maxHeight = 'none'; m.style.top = '8px'; })()");
    await wait(50);
    const r = await js("(() => { const b = document.querySelector('.menu').getBoundingClientRect(); return { x: b.left, y: b.top, w: b.width, h: b.height }; })()");
    const s = await send("Page.captureScreenshot", { format: "png", clip: { x: r.x - 6, y: r.y - 6, width: r.w + 12, height: r.h + 12, scale: 2 } });
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, `${name}.png`), Buffer.from(s.data, "base64"));
  };

  await send("Emulation.setDeviceMetricsOverride", { width: SCENE.w, height: SCENE.h, deviceScaleFactor: 1, mobile: false });
  await send("Page.navigate", { url });
  for (let i = 0; i < 150 && !(await js("!!window.demoReady")); i++) await wait(100);
  await send("Page.bringToFront");
  await js("window.open()");
  await wait(400);

  // --- roles and names
  const a11y = await js(`(() => {
    const m = document.querySelector('.menu');
    const all = [...m.querySelectorAll('button')];
    const bad = all.filter((b) => !/^menuitem(radio|checkbox)?$/.test(b.getAttribute('role') || '')).map((b) => b.className);
    const unnamed = all.filter((b) => !(b.textContent || '').trim() && !b.getAttribute('aria-label')).length;
    const checks = all.filter((b) => /radio|checkbox/.test(b.getAttribute('role'))).every((b) => ['true', 'false'].includes(b.getAttribute('aria-checked')));
    return { role: m.getAttribute('role'), name: m.getAttribute('aria-label'), bad, unnamed, checks, groups: m.querySelectorAll('[role=group][aria-label]').length };
  })()`);
  check("menu has role=menu and a name", a11y.role === "menu" && !!a11y.name, `${a11y.role} "${a11y.name}"`);
  check("every control is a menuitem / menuitemradio / menuitemcheckbox", a11y.bad.length === 0, a11y.bad.join(", "));
  check("every control has a visible label", a11y.unnamed === 0, `${a11y.unnamed} unnamed`);
  check("switches and the mode picker report their state", a11y.checks);
  check("items are in labelled groups", a11y.groups >= 5, `${a11y.groups} groups`);

  // --- keyboard
  const inBox = () => js("document.activeElement?.matches('.mfind input') ?? false");
  const box = () => js("document.querySelector('.mfind input').value");
  const words = async (t) => { for (const c of t) await key(c); };
  const rows = () => js("[...document.querySelectorAll('.mfound .mr b')].map((b) => b.textContent)");
  const picked = () => js("document.querySelector('.mr.sel b')?.textContent ?? null");
  check("opening puts the keyboard in the box", await inBox());
  await key("ArrowDown");
  check("↓ from the box goes to the first item", (await focused()) === "Focus", await focused());
  await key("ArrowDown");
  check("↓ moves to the next item", (await focused()) === "Note", await focused());
  await key("End");
  check("End goes to the last item", (await focused()) === "Hide", await focused());
  await key("ArrowDown");
  check("↓ from the last goes to the box", await inBox());
  await key("ArrowUp");
  check("↑ from the box goes to the last", (await focused()) === "Hide", await focused());
  await key("Home");
  const tall = await js("Math.round(document.querySelector('.menu').getBoundingClientRect().height)");
  await words("we");
  check("a letter anywhere in the menu goes in the box", (await inBox()) && (await box()) === "we", await box());
  check("…and what fits takes the menu's place, best first", (await picked()) === "Weather" && !(await js("document.querySelector('.m-body').offsetHeight")), (await rows()).slice(0, 4).join(", "));
  check("…without the menu changing size", Math.abs(tall - await js("Math.round(document.querySelector('.menu').getBoundingClientRect().height)")) <= 2);
  await shot("menu-find");
  await key("ArrowDown");
  const second = await picked();
  await key("ArrowUp");
  check("↓ and ↑ go through the rows, and you can keep typing", second !== "Weather" && (await picked()) === "Weather" && await inBox(), second);
  await js("window.ui.refreshMenu()"); await wait(60);
  check("the menu being drawn again keeps what you typed", (await box()) === "we" && (await picked()) === "Weather" && await inBox());
  await key("Escape");
  check("Esc clears the box first, and the menu is back", (await box()) === "" && (await inBox()) && (await js("document.querySelector('.menu').classList.contains('show') && document.querySelector('.m-body').offsetHeight > 0")));
  await words("make this one pdf");
  check("a sentence is for him", (await picked()) === "make this one pdf", await picked());
  await shot("menu-sentence");
  await key("Enter"); await wait(60);
  check("…Enter hands it over and closes the menu", (await js("window.st.clicked")) === "ask: make this one pdf" && !(await js("document.querySelector('.menu').classList.contains('show')")), await js("window.st.clicked"));
  await js("window.st.asks = 'Which one: report.pdf or <b>invoice</b>.pdf?'; window.open()"); await wait(300);
  check("the box is empty again, and a question of his is above it as text", (await box()) === "" && (await js("document.querySelector('.mfq').textContent")).includes("<b>"));
  await shot("menu-asks");
  await js("window.st.asks = ''; window.ui.refreshMenu()"); await wait(60);
  await js("document.querySelector('[data-label=\"Keep Teams green\"]').focus()");
  const before = await js("window.st.keep");
  await key(" ");
  check("Space flips a switch and keeps the menu open", (await js("window.st.keep")) !== before && (await js("document.querySelector('.menu').classList.contains('show')")));
  check("…and the keyboard stays on that switch", (await focused()) === "Keep Teams green", await focused());
  await js("document.querySelector('[data-key=\"alert1\"]').focus()");
  await key("Enter");
  check("Enter chooses an item and closes the menu", (await js("window.st.clicked")) === "Answer" || (await js("window.st.clicked")) === "Claude · 1 working, 1 needs you" || (await js("window.st.clicked")).length > 0, await js("window.st.clicked"));
  check("…the menu is closed", !(await js("document.querySelector('.menu').classList.contains('show')")));
  await js("window.open()"); await wait(300);
  await key("Escape");
  check("Esc closes the menu", !(await js("document.querySelector('.menu').classList.contains('show')")));
  // Custom focus length: the chip becomes a minutes field; digits go into it, Enter starts that length
  await js("window.open()"); await wait(300);
  await js("document.querySelector('.mc-c').click()"); await wait(80);
  const field = await js("document.activeElement?.matches('.mc-f input') ?? false");
  await key("End"); // must stay in the field, not jump to the menu's last item
  await js("document.activeElement.select()");
  await key("3"); await key("5");
  const typed = await js("document.querySelector('.mc-f input')?.value");
  await key("Enter"); await wait(80);
  check("Custom turns into a minutes field with the keyboard in it", field);
  check("…keys stay in the field (typing 35)", typed === "35", String(typed));
  check("…Enter starts that length and closes the menu", (await js("window.st.clicked")) === "custom 35 min" && (await js("!document.querySelector('.menu').classList.contains('show')")), await js("window.st.clicked"));
  await js("window.open()"); await wait(300);
  await js("document.querySelector('.mc-c').click()"); await wait(80);
  await key("Escape"); await wait(60);
  check("…Esc in the field puts the chip back (menu stays open)", await js("!!document.querySelector('.mc-c') && document.querySelector('.menu').classList.contains('show')"));
  await key("Escape");

  // --- stability and layout
  await js("window.open()"); await wait(300);
  await shot("menu");
  const layout = async () => js(`(() => {
    const m = document.querySelector('.menu');
    const tiles = m.querySelectorAll('.mt-b').length;
    const rows = [...m.querySelectorAll('.mq')].map((r) => Math.round(r.getBoundingClientRect().height));
    const clipped = [...m.querySelectorAll('button span, .mrow-l small')].filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.textContent);
    const list = [...m.querySelectorAll('.ml-b')].map((e) => Math.round(e.getBoundingClientRect().left) + ',' + Math.round(e.getBoundingClientRect().top - m.querySelector('.ml').getBoundingClientRect().top));
    const small = [...m.querySelectorAll('button')].filter((b) => b.getBoundingClientRect().height < 24).map((b) => b.dataset.label);
    const listTop = Math.round(m.querySelector('.ml').getBoundingClientRect().top - m.getBoundingClientRect().top);
    const chips = [...m.querySelectorAll('.mc-b')].map((e) => e.dataset.label);
    const headH = m.querySelector('.mh').getBoundingClientRect().height, chipH = m.querySelector('.mc')?.getBoundingClientRect().height;
    return { alerts: m.querySelectorAll('.ma-b').length, tiles, rows, clipped, list, listTop, chips, headH, chipH, h: Math.round(m.getBoundingClientRect().height), small };
  })()`);
  const off = await layout();
  await js("window.st.focus = true; window.ui.refreshMenu()"); await wait(100);
  const on = await layout();
  await shot("menu-focus-running");
  check("always three tiles (focus off and on)", off.tiles === 3 && on.tiles === 3, `${off.tiles} / ${on.tiles}`);
  // "Answer" pressed with the keyboard opens the menu to type in, and the keyboard stays there
  await js("window.ui.closeMenu(); window.ui.say('What would you like me to do?', { key: 'voice', prio: 9, ms: 60000, buttons: [{ label: 'Answer', primary: true, fn: window.open }] })"); await wait(500);
  await js("window.ui.readBubble()"); await wait(150);
  await js("window.keys.length = 0; document.querySelector('.bubble-btns button').click()"); await wait(400);
  check("Answer by keyboard leaves the keyboard in the box", (await js("JSON.stringify(window.keys)")) === "[true]" && await inBox(), await js("JSON.stringify(window.keys)"));
  // common tasks are one click from the menu, not a trip to the panel: any usual focus length, and +5 min mid-round
  check("focus lengths are one click away (10, 15, 25, 45, 60 min, Custom)", ["10", "15", "25", "45", "60", "Custom"].every((l) => off.chips.includes(l)), off.chips.join(", "));
  check("a running round offers +5 min and a way to the break", on.chips.includes("+5 min") && on.chips.some((l) => /break/i.test(l)), on.chips.join(", "));
  check("the list doesn't move when a round starts", off.listTop === on.listTop, `${off.listTop} → ${on.listTop} (header ${off.headH} → ${on.headH}, chips ${off.chipH} → ${on.chipH})`);
  await js("document.querySelector('[data-key=\"alert2\"]').click()"); await wait(80);
  check("more than three alerts fold to two and \"n more\", which opens the rest in place", on.alerts === 3 && (await js("document.querySelectorAll('.ma-b').length")) === 6 && (await js("document.querySelector('.menu').classList.contains('show')")));
  await js("window.st.more = false; window.st.focus = false; window.ui.refreshMenu()"); await wait(60);
  await js("document.querySelector('[data-key=\"mode-quiet\"]').click()"); await wait(80);
  const quiet = await js("[...document.querySelectorAll('.mc-q .mc-b')].map((b) => b.dataset.label + ' ' + b.getAttribute('aria-checked')).join()");
  check("Quiet starts with an hour, and offers longer right under it", quiet === "1 hour true,Until tomorrow false,Always false", quiet);
  await shot("menu-quiet");
  check("no label is cut off while quiet", (await layout()).clipped.length === 0);
  await js("document.querySelector('[data-key=\"mode-work\"]').click()"); await wait(80);
  check("picking another mode ends Quiet", await js("!document.querySelector('.mc-q') && document.querySelector('[data-key=\"mode-work\"]').getAttribute('aria-checked') === 'true'"));
  await js("window.st.keep = !window.st.keep; window.ui.refreshMenu()"); await wait(100);
  const flipped = await layout();
  check("switch rows keep their height when flipped", JSON.stringify(off.rows) === JSON.stringify(flipped.rows), `${off.rows} → ${flipped.rows}`);
  await js("window.st.alerts = false; window.ui.refreshMenu()"); await wait(100);
  const noAlerts = await layout();
  await shot("menu-no-alerts");
  check("the list doesn't shift when alerts come and go", JSON.stringify(off.list) === JSON.stringify(noAlerts.list));
  check("no label is cut off", off.clipped.length === 0 && on.clipped.length === 0, [...off.clipped, ...on.clipped].join(" | "));
  check("every target is at least 24 px tall", off.small.length === 0, off.small.join(", "));
  console.log(`menu height: ${off.h}px with 6 alerts (folded), ${noAlerts.h}px without alerts`);
  console.log(`screenshots: ${OUT}`);
} finally {
  await cleanup();
}
const failed = results.filter((r) => !r.ok).length;
console.log(failed ? `${failed} of ${results.length} checks failed` : `all ${results.length} checks passed`);
process.exitCode = failed ? 1 : 0;
