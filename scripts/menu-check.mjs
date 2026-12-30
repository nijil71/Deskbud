// Right-click menu check: opens the real menu (ui/overlay.ts) in headless Edge (no window on your
// desktop) and drives it with real key and mouse events. Checks the things menus are judged on: how much is
// on it, roles and labels for screen readers, the keyboard model (arrows, → ←, Home/End, Esc back and out),
// typing, switches that stay open, what he does for each line, his side and the menu's, light and dark.
//   npm run menu-check                 → prints results, exit code 1 on any failure
//   npm run menu-check -- --out dir    → screenshots there (default: <tmp>/deskbud-menu)
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const OUT = arg("--out", join(tmpdir(), "deskbud-menu"));
const SCENE = { w: 960, h: 880 };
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
  const focused = () => js("document.activeElement?.closest('[data-label]')?.dataset?.label ?? null");
  const shot = async (name, whole = true) => {
    await wait(60);
    const r = await js("(() => { const b = document.querySelector('.menu').getBoundingClientRect(); return { x: b.left, y: b.top, w: b.width, h: b.height }; })()");
    const s = await send("Page.captureScreenshot", { format: "png", clip: whole ? { x: 110, y: 330, width: SCENE.w - 110, height: SCENE.h - 330, scale: 1 } : { x: r.x - 30, y: r.y - 6, width: r.w + 60, height: r.h + 12, scale: 2 } });
    mkdirSync(OUT, { recursive: true });
    writeFileSync(join(OUT, `${name}.png`), Buffer.from(s.data, "base64"));
  };
  const mouse = (x, y, type = "mouseMoved", extra = {}) => send("Input.dispatchMouseEvent", { type, x, y, ...extra });
  const at = (sel) => js(`(() => { const e = ${sel}; if (!e) return null; const r = e.getBoundingClientRect(); return { x: r.left + Math.min(60, r.width / 2), y: r.top + r.height / 2 }; })()`);
  const line = (label) => `[...document.querySelectorAll('.menu .r')].find((e) => e.dataset.label.startsWith(${JSON.stringify(label)}))`;
  const hover = async (label) => { const p = await at(line(label)); if (!p) return false; await mouse(p.x - 2, p.y); await mouse(p.x, p.y); return true; };
  const click = async (sel) => { const p = await at(sel); await mouse(p.x, p.y); await mouse(p.x, p.y, "mousePressed", { button: "left", clickCount: 1 }); await mouse(p.x, p.y, "mouseReleased", { button: "left", clickCount: 1 }); await wait(80); };
  const opened = () => js("document.querySelector('.menu').classList.contains('show')");
  const title = () => js("document.querySelector('.mtitle')?.textContent ?? ''");
  const clicked = () => js("window.st.clicked");

  await send("Emulation.setDeviceMetricsOverride", { width: SCENE.w, height: SCENE.h, deviceScaleFactor: 1, mobile: false });
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
  await send("Page.navigate", { url });
  for (let i = 0; i < 150 && !(await js("!!window.demoReady")); i++) await wait(100);
  await send("Page.bringToFront");
  await mouse(5, 5);
  await js("window.open()");
  await wait(400);
  await shot("menu");

  // --- how much there is, and what it says
  const labels = await js("[...document.querySelectorAll('.menu .r')].map((e) => e.dataset.label)");
  check("one short list: nine lines, no icons", labels.length === 9 && !(await js("document.querySelectorAll('.m-in svg, .m-in img').length")), labels.join(", "));
  check("nothing about pasting what you copied (Windows has Win+V)", !labels.some((l) => /paste|clipboard/i.test(l)));
  const a11y = await js(`(() => {
    const m = document.querySelector('.menu'), all = [...m.querySelectorAll('.r, button')];
    return { role: m.getAttribute('role'), name: m.getAttribute('aria-label'), bad: all.filter((b) => !/^menuitem(checkbox)?$/.test(b.getAttribute('role') || '')).length, unnamed: all.filter((b) => !(b.textContent || '').trim()).length, small: all.filter((b) => b.getBoundingClientRect().height < 24).length };
  })()`);
  check("menu has role=menu and a name", a11y.role === "menu" && !!a11y.name, `${a11y.role} "${a11y.name}"`);
  check("every line is a menu item with a visible name, at least 24 px tall", !a11y.bad && !a11y.unnamed && !a11y.small, JSON.stringify(a11y));

  // --- keyboard
  const inBox = () => js("document.activeElement?.matches('.mfind input') ?? false");
  const box = () => js("document.querySelector('.mfind input').value");
  const words = async (t) => { for (const c of t) await key(c); };
  const rows = () => js("[...document.querySelectorAll('.found .r')].map((b) => b.dataset.label)");
  const picked = () => js("document.querySelector('.r.on')?.dataset.label ?? null");
  check("opening puts the keyboard in the box, and picks nothing", (await inBox()) && (await picked()) === null);
  await key("ArrowDown");
  check("↓ from the box goes to the first line", (await focused()) === "Focus timer" && (await picked()) === "Focus timer", await focused());
  await key("ArrowDown");
  check("↓ moves on", (await focused()) === "Take a note", await focused());
  await key("End");
  check("End goes to the last", (await focused()) === "Hide me", await focused());
  await key("ArrowLeft");
  check("← moves along the bottom row", (await focused()) === "Help", await focused());
  await key("End"); await key("ArrowDown");
  check("↓ from the last goes to the box", await inBox());
  await key("ArrowUp");
  check("↑ from the box goes to the last", (await focused()) === "Hide me", await focused());
  await key("Home"); await key("ArrowRight");
  check("→ on Focus timer goes to its length", await js("document.activeElement?.matches('.r-b')"));
  await key("Enter");
  check("…Enter opens the lengths, on the first one", (await title()) === "Focus for how long?" && (await focused()) === "10 minutes", await focused());
  await key("Escape");
  check("Esc goes back, to the line you came from, and the menu stays open", (await opened()) && (await focused()) === "Focus timer", await focused());
  await key("End"); await key("ArrowUp"); await key("ArrowUp"); await key("ArrowUp");
  await key("ArrowRight");
  check("→ opens a line's screen", (await title()) === "More", `${await title()} · ${await focused()}`);
  await js(`${line("Keep you green")}.focus()`);
  const before = await js("window.st.keep");
  await key(" ");
  check("Space flips a switch, and you stay on it", (await js("window.st.keep")) !== before && (await opened()) && (await focused()) === "Keep you green in Teams", await focused());
  await key("ArrowLeft");
  check("← goes back", (await title()) === "" && (await focused()) === "Reminders, meetings, more", await focused());
  const tall = await js("Math.round(document.querySelector('.menu').getBoundingClientRect().height)");
  await words("we");
  check("a letter anywhere goes in the box", (await inBox()) && (await box()) === "we", await box());
  check("…and what fits takes the list's place, best first", (await picked()) === "Weather", (await rows()).slice(0, 4).join(", "));
  check("…without the menu changing size", Math.abs(tall - await js("Math.round(document.querySelector('.menu').getBoundingClientRect().height)")) <= 2);
  await shot("menu-find");
  await key("ArrowDown");
  const second = await picked();
  await key("ArrowUp");
  check("↓ and ↑ go through them, and you can keep typing", second !== "Weather" && (await picked()) === "Weather" && await inBox(), second);
  await js("window.ui.refreshMenu()"); await wait(60);
  check("the menu being drawn again keeps what you typed", (await box()) === "we" && (await picked()) === "Weather" && await inBox());
  await key("Escape");
  check("Esc clears the box first, and the menu is back", (await box()) === "" && (await inBox()) && (await opened()) && (await js("document.querySelectorAll('.menu .r').length")) === 9);
  await words("water");
  check("typing finds what's on another screen, by another word for it", (await picked()) === "Drink and stretch reminders", await picked());
  await key("Escape");
  await words("make this one pdf");
  check("a sentence is for him", (await picked()) === "Ask me: “make this one pdf”", await picked());
  await key("Enter"); await wait(60);
  check("…Enter hands it over and closes the menu", (await clicked()) === "ask: make this one pdf" && !(await opened()), await clicked());
  await js("window.st.asks = 'Which one: report.pdf or <b>invoice</b>.pdf?'; window.open()"); await wait(300);
  check("the box is empty again, and a question of his is above it as text", (await box()) === "" && (await js("document.querySelector('.mfq').textContent")).includes("<b>"));
  await shot("menu-asks");
  await js("window.st.asks = ''; window.ui.closeMenu(); window.open()"); await wait(250);
  await key("Escape");
  check("Esc closes the menu", !(await opened()));

  // --- the mouse
  await js("window.open()"); await wait(250);
  await click(line("Don't disturb me"));
  check("a click opens a screen in the same place, and picks nothing by itself", (await title()) === "Don't disturb me" && (await opened()), String(await picked()));
  await shot("menu-quiet");
  const foot = () => js("Math.round(document.querySelector('.menu').getBoundingClientRect().bottom)");
  const f1 = await foot();
  await click(line("‹ Back"));
  check("…its bottom edge stays where it was, and Back brings the menu back", Math.abs(f1 - await foot()) <= 1 && (await title()) === "", `${f1} / ${await foot()}`);
  await click(line("Focus timer"));
  check("one click starts the timer", (await clicked()) === "Focus" && !(await opened()), await clicked());
  await js("window.open()"); await wait(250);
  await click("document.querySelector('.r-b')");
  await shot("menu-length");
  await click("document.querySelector('.mlen input')");
  await words("35");
  await key("Enter"); await wait(80);
  check("your own length: type it, Enter starts it", (await clicked()) === "own 35 min" && !(await opened()), await clicked());
  await js("window.open()"); await wait(250);
  await click("document.querySelector('.r-b')"); await click("document.querySelector('.mlen input')");
  await words("999"); await key("Enter");
  check("…a length that can't be says so, and nothing starts", (await opened()) && /240/.test(await js("document.querySelector('.mlen small')?.textContent ?? ''")));
  await key("Escape"); await key("Escape");

  // --- a note, written in the menu
  const now = () => js("JSON.stringify({ a: window.b.actionName, hat: window.b.pose.hat, r: window.b.pose.propR, l: window.b.pose.propL, talk: document.querySelector('.bubble').classList.contains('show') })").then(JSON.parse);
  const noted = () => js("document.querySelector('.mnote textarea')?.value ?? null");
  const inNote = () => js("document.activeElement?.matches('.mnote textarea') ?? false");
  await js("window.open()"); await wait(250);
  await click(line("Take a note")); await wait(1300);
  check("Take a note opens a box in the menu, ready to type, and he writes along", (await title()) === "New note" && await inNote() && (await now()).r === "pencil", JSON.stringify(await now()));
  await shot("menu-note-empty");
  await key("Enter");
  check("…an empty note isn't kept", (await opened()) && await inNote());
  await words("milk and eggs");
  await js("window.ui.refreshMenu()");
  check("…letters, spaces and a refresh stay in the box", (await noted()) === "milk and eggs" && await inNote(), await noted());
  await shot("menu-note");
  await key("Escape");
  check("…Esc goes back to its line", (await title()) === "" && (await focused()) === "Take a note", await focused());
  await js("window.ui.closeMenu(); window.open()"); await wait(250);
  await click(line("Take a note"));
  check("…and what you had is still there", (await noted()) === "milk and eggs" && await inNote(), await noted());
  await key("Enter"); await wait(80);
  check("…Enter keeps it", (await clicked()) === "note milk and eggs" && !(await opened()), await clicked());
  await js("window.open()"); await wait(250);
  await key("ArrowDown"); await key("ArrowDown"); await key("Enter");
  check("…by keyboard too, empty again", (await inNote()) && (await noted()) === "");
  await words("ab"); await key("Tab");
  check("…Tab goes on to Save", await js("document.activeElement?.matches('.mnote button') ?? false"));
  await key("Enter"); await wait(80);
  check("…which keeps it as well", (await clicked()) === "note ab" && !(await opened()), await clicked());

  // --- he acts out the line you point at, silently, and stops when you leave
  await js("window.open()"); await wait(300);
  const POSES = [["Focus timer", (p) => p.hat === "headphones"], ["Take a note", (p) => p.r === "pencil"], ["Take a screenshot", (p) => p.hat === "camera"], ["Copy text", (p) => p.r === "picket"], ["Settings", (p) => p.r === "wrench"], ["Help", (p) => p.r === "picket"]];
  const wrong = [];
  for (const [l, ok] of POSES) { await hover(l); await wait(1300); const p = await now(); await shot(`act-${l.split(" ").pop().toLowerCase()}`); if (!ok(p) || p.a !== "menuHold" || p.talk) wrong.push(`${l}: ${JSON.stringify(p)}`); }
  check("he acts out the line under the mouse, without a word", !wrong.length, wrong.join("; "));
  for (const l of ["Don't disturb me", "Reminders, meetings", "Hide me"]) { await hover(l); await wait(1300); await shot(`act-${l.split(" ").pop().toLowerCase()}`); }
  await mouse(5, 5); await wait(700);
  const gone = await now();
  check("the mouse leaves: nothing is picked, and he stands there again", (await picked()) === null && !gone.hat && !gone.r && gone.a === "menuHold", JSON.stringify(gone));
  await click(line("Reminders, meetings"));
  await shot("menu-more");
  for (const l of ["Drink and", "Meetings and", "Screenshots you", "Send to", "Remember where", "Keep you", "Background", "Be more"]) { await hover(l); await wait(1500); await shot(`act-more-${l.split(" ").pop().toLowerCase()}`); }
  await key("Escape"); await key("Escape");

  // --- the menu and he: on either side, tail at his face, and never on top of him
  const geo = async () => js(`(() => { const m = document.querySelector('.menu').getBoundingClientRect(), t = document.querySelector('.mtail').getBoundingClientRect(), s = document.querySelector('#stage').getBoundingClientRect(), him = s.left + 140 + window.b.pose.x; return { side: window.ui.menuSide, gap: Math.round(m.left > him ? t.left - him : him - t.right), tail: Math.round(t.top + t.height / 2 - s.top), l: Math.round(m.left), r: Math.round(m.right) }; })()`);
  const sides = [];
  for (const side of ["right", "left"]) {
    await js(`document.querySelector('#stage').style.left = '${side === "right" ? 340 : 340}px'; window.room('${side}'); window.open()`); await wait(350);
    sides.push(await geo());
    await hover("Copy text"); await wait(1300); await shot(`side-${side}`);
    await hover("Settings"); await wait(1300); await shot(`side-${side}-settings`);
    await js("window.ui.closeMenu()"); await mouse(5, 5); await wait(150);
  }
  check("it opens on whichever side has room, its tail the same small step from his face", sides[0].side === "right" && sides[1].side === "left" && Math.abs(sides[0].gap - sides[1].gap) <= 2 && sides.every((g) => g.gap >= 90 && g.gap <= 110), JSON.stringify(sides));
  check("the tail points at his face", sides.every((g) => Math.abs(g.tail - 225) < 30), sides.map((g) => g.tail).join(" / "));
  await js("document.querySelector('#stage').style.left = '340px'; window.room('right')");

  // --- things that come and go
  await js("window.st.call = true; window.st.wait = 1; window.st.focus = true; window.st.quiet = 'until 4:12 PM'; window.open()"); await wait(700);
  await shot("menu-busy");
  const busy = await js("[...document.querySelectorAll('.menu .r')].map((e) => e.dataset.label)");
  check("a call, a question, a running round and quiet all show, the question as text", busy.some((l) => l.includes("<b>")) && busy.includes("Focusing, 18 min left") && busy.includes("Quiet until 4:12 PM") && (await js("document.querySelectorAll('.now button').length")) === 2, busy.join(", "));
  await click("document.querySelector('.now button')");
  check("muting keeps the menu open", (await clicked()) === "Mute" && await opened());
  await js("window.st.wait = 4; window.ui.refreshMenu()"); await wait(80);
  check("more than two that wait fold into one line", (await js("document.querySelectorAll('.r.waits').length")) === 2);
  await click(line("3 more"));
  check("…which has them all", (await title()) === "Waiting for you" && (await js("document.querySelectorAll('.menu .r').length")) === 5);
  await shot("menu-waiting");
  await js("window.st.wait = 0; window.ui.refreshMenu()"); await wait(80);
  check("nothing waits any more: you're back in the menu", (await title()) === "" && await opened());
  await click("document.querySelector('.r-b')");
  check("Stop ends the round, and the menu stays", (await js("window.st.focus")) === false && await opened());
  await js("window.st.call = false; window.st.quiet = ''; window.ui.closeMenu()");

  // "Answer" pressed with the keyboard opens the menu to type in, and the keyboard stays there
  await js("window.ui.say('What would you like me to do?', { key: 'voice', prio: 9, ms: 60000, buttons: [{ label: 'Answer', primary: true, fn: window.open }] })"); await wait(500);
  await js("window.ui.readBubble()"); await wait(150);
  await js("window.keys.length = 0; document.querySelector('.bubble-btns button').click()"); await wait(400);
  check("Answer by keyboard leaves the keyboard in the box", (await js("JSON.stringify(window.keys)")) === "[true]" && await inBox(), await js("JSON.stringify(window.keys)"));
  const cut = () => js("[...document.querySelectorAll('.menu .r-t b, .menu .now button')].filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.textContent)");
  const cuts = [...await cut()];
  for (const s of ["length", "note", "quiet", "more"]) { await js(`window.st.added = true; window.ui.goTo('${s}', false)`); cuts.push(...await cut()); if (await js("document.querySelector('.m-in').scrollHeight > document.querySelector('.m-in').clientHeight + 1")) cuts.push(`${s} scrolls`); }
  check("no line is cut off, on any screen", !cuts.length, cuts.join(" | "));
  await js("window.ui.closeMenu()");

  // --- dark
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
  await js("document.querySelector('#scene').style.background = '#1b1d22'; window.st.wait = 2; window.st.call = true; window.open()"); await wait(300);
  await hover("Take a screenshot"); await wait(1200); await shot("dark");
  await js("window.st.wait = 0; window.st.call = false; window.ui.goTo('more', false)"); await hover("Background"); await wait(900); await shot("dark-more");
  await js("window.ui.goTo('note', false)"); await wait(900); await shot("dark-note");
  await js("window.ui.closeMenu()");
  // --- he keeps still with less motion
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
  await js("window.open()"); await wait(250); await hover("Take a screenshot"); await wait(900);
  check("with less motion he doesn't act things out", !(await now()).hat, JSON.stringify(await now()));
  console.log(`menu height: ${tall}px`);
  console.log(`screenshots: ${OUT}`);
} finally {
  await cleanup();
}
const failed = results.filter((r) => !r.ok).length;
console.log(failed ? `${failed} of ${results.length} checks failed` : `all ${results.length} checks passed`);
process.exitCode = failed ? 1 : 0;
