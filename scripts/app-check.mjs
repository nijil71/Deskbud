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
  const flip = (label) => `A.ui.goTo("more", false); { const l = document.querySelector('.menu [data-label="${label}"]'); if (!l) throw new Error("not in the menu: ${label}"); l.click(); }`;
  report("switching on Background sound in the menu: he stays put", await menuStill("noise", flip("Background sound"), 6000));
  report("switching it off again: he stays put", await menuStill("noise off", flip("Background sound"), 4000));
  report("flipping Keep you green in Teams: he stays put", await menuStill("keep", flip("Keep you green in Teams"), 4000));
  report("being more playful: he stays put", await menuStill("chill", flip("Be more playful"), 4000));
  report("…and back: he stays put", await menuStill("work", flip("Be more playful"), 4000));
  // things that happen on their own while the menu is open
  report("a reminder comes due: he stays put (it waits)", await menuStill("remind", "A.brain.remind('water');", 4000));
  report("a forced reaction (e.g. Claude finished): he stays put", await menuStill("celebrate", "b.play('celebrate', undefined, { force: true });", 4000));
  report("a focus round starts: he stays put", await menuStill("focus", "A.brain.focus.cmd('start', 10);", 4000));
  report("noise switched on during focus: he stays put", await menuStill("noise+focus", flip("Background sound"), 4000));
  await js("window.__app.brain.focus.cmd('stop'); window.__app.brain.toggleNoise && window.__app.brain.noise.playing && window.__app.brain.toggleNoise()");
  // and once it closes he's free again
  const after = await js(`(async () => { const A = window.__app; A.ui.openMenu(A.menuModel); await new Promise((r) => setTimeout(r, 300)); A.ui.closeMenu(); await new Promise((r) => setTimeout(r, 200)); const ok = await A.buddy.play("wave", undefined, { force: true }) !== undefined; return { held: A.buddy.held, act: A.buddy.actionName }; })()`);
  check("after the menu closes he moves freely again", !after.held && after.act !== "menuHold", `held=${after.held}, action=${after.act}`);

  // ---- breaks: fast-forward 4 hours of a working day and count the ones he takes
  // One an hour. Time is simulated (Date.now is shifted), in 20 s steps, like the real scheduler;
  // you're at the desk typing a little, with a 30 min break of your own at 2:00.
  const day = await js(`(async () => {
    const A = window.__app, B = A.brain, b = A.buddy, ui = A.ui;
    const realNow = Date.now.bind(Date); let off = 0; Date.now = () => realNow() + off;
    const R = A.settings.reminders;
    for (const k of Object.keys(R)) R[k].on = true;
    A.settings.breakEvery = 60; A.settings.mode = "work"; A.settings.chatter = "quiet";
    A.settings.calendar.outlook = true; // (off on a new install until you pick it; the calendar check below reads it)
    B.setSettings(A.settings);
    B.breakLast = Date.now(); B.breakAt = Date.now() + 60 * 60_000; // start the schedule fresh, as at launch
    const shown = [], looks = [];
    const take = B.takeBreak.bind(B);
    B.takeBreak = (parts) => { shown.push({ parts, min: Math.round(off / 60_000) }); return take(parts); };
    const LOOK = new Set(["drink", "breakTime", "eyeBreak", "posture", "coffee"]);
    const seen = window.__changes.length;
    const STEP = 20_000, END = 4 * 3600_000;
    let lastInput = 0, asked = 0;
    for (off = 0; off < END; off += STEP) {
      const min = off / 60_000;
      const away = min >= 120 && min < 150;
      if (!away) lastInput = off;
      B.onPresence({ idleMs: off - lastInput, locked: false, fullscreen: false, inCall: false, keepalive: true, inHours: true });
      B.tick();
      for (let s = 0; s < 20; s++) B.workTick(); // the 1 s timer, 20 times per step
      if (shown.length && ui.bubbleVisible && ui.asks && /water|stretch|sit up|far away/i.test(ui.bubble.textContent)) asked++;
      // you click away bubbles and he finishes what he's doing (as the real minutes would)
      ui.hideBubble(); if (b.priority >= 2) b.stop();
    }
    for (const c of window.__changes.slice(seen)) if (LOOK.has(c.to)) looks.push({ to: c.to, stack: c.stack });
    // how often changed in Settings: it should apply now, counted from the last one
    const last = Math.max(...shown.map((x) => x.min));
    const S2 = structuredClone(A.settings); S2.breakEvery = 90; B.setSettings(S2);
    const next = Math.round((B.breakAt - realNow()) / 60_000);
    B.takeBreak = take; Date.now = realNow;
    return { shown, looks, last, next, asked };
  })()`);
  const mins = day.shown.map((x) => x.min);
  check("breaks: one an hour, never closer together", mins.length >= 2 && mins.length <= 4 && mins.slice(1).every((m, i) => m - mins[i] >= 58), `at ${mins.join(", ")}`);
  check("breaks: each is everything that's switched on, in one go", day.shown.every((x) => x.parts.join() === "posture,stretch,water,eyes"), day.shown[0]?.parts.join());
  check("breaks: he never asks about one", day.asked === 0, `${day.asked} with buttons`);
  check("breaks: how often applies right away", Math.abs(day.next - (day.last + 90)) <= 1, `last at ${day.last}, next at ${day.next}`);
  check("breaks: none while you're away, and no burst when you're back", !mins.some((m) => m > 121 && m < 150) && mins.filter((m) => m >= 150 && m < 160).length <= 1, mins.join(", "));
  const extra = day.looks.filter((l) => !/takeBreak/.test(l.stack));
  check("breaks: he doesn't act one out at any other time", extra.length === 0, [...new Set(extra.map((l) => `${l.to} via ${l.stack}`))].slice(0, 4).join(" | "));
  // ---- calendar: a Teams meeting from Outlook 4½ minutes away gets the T-5 sign with Join, and the menu names it
  const cal = await js(`(async () => {
    const A = window.__app, B = A.brain, ui = A.ui;
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    await sleep(6000); // the reminder run above leaves follow-up bubbles due ~5 s later
    for (let i = 0; i < 6 && ui.bubbleVisible; i++) { ui.hideBubble(); await sleep(400); }
    A.buddy.stop();
    const at = Date.now() + 4.5 * 60_000, iso = (t) => new Date(t).toISOString().slice(0, 19) + "Z";
    window.__outlook = [
      { uid: "x1", title: "Design review", start: iso(at), end: iso(at + 30 * 60_000), allDay: false, busy: 2, resp: 3, status: 1, location: "", url: "https://teams.microsoft.com/l/meetup-join/abc" },
      { uid: "x2", title: "Declined thing", start: iso(at), end: iso(at + 30 * 60_000), allDay: false, busy: 2, resp: 4, status: 1, location: "", url: "" },
    ];
    await B.calendar.refresh(true);
    const before = window.__changes.length;
    B.tick();
    await sleep(300);
    const text = ui.bubble.textContent, buttons = [...ui.bubble.querySelectorAll("button")].map((b) => b.textContent);
    const sign = window.__changes.slice(before).some((c) => c.to === "present") && !window.__changes.slice(before).some((c) => c.to === "holdSign");
    ui.hideBubble();
    const mm = A.menuModel(), menu = [mm.card?.title + " · " + mm.card?.small, ...(mm.card?.acts ?? []).map((a) => a.label)];
    const opened = []; const orig = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => { if (cmd === "shell_open") { opened.push(args.target); return true; } return orig(cmd, args); };
    B.showNextMeeting(); await sleep(100);
    [...ui.bubble.querySelectorAll("button")].find((b) => b.textContent === "Join")?.click();
    await sleep(100);
    window.__TAURI_INTERNALS__.invoke = orig;
    window.__outlook = null; await B.calendar.refresh(true);
    return { text, buttons, sign, menu, opened, sources: B.calendar.sources };
  })()`);
  check("calendar: T-5 bubble names the meeting, with Join", /Design review/.test(cal.text) && /5 minutes/.test(cal.text) && cal.buttons.includes("Join"), `"${cal.text}" [${cal.buttons.join(", ")}]`);
  check("calendar: he shows you the slip, and holds up no sign as well", cal.sign);
  check("calendar: declined meetings are left out", !/Declined/.test(cal.menu.join()), cal.menu.join(" | "));
  check("calendar: the menu shows the next meeting", /^Design review · In [45] min/.test(cal.menu[0]) && cal.menu.includes("Join"), cal.menu.join(" | "));
  check("calendar: Join opens the Teams app (msteams:)", cal.opened[0]?.startsWith("msteams:/l/meetup-join/"), cal.opened.join(", "));
  // ---- the tour is a window of its own now (src/welcome): here only that asking for it opens it
  const tr = await js(`(async () => {
    const A = window.__app, orig = window.__TAURI_INTERNALS__.invoke, asked = [];
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => (cmd === "open_welcome" ? (asked.push(cmd), null) : orig(cmd, args));
    try { await A.tour(); } finally { window.__TAURI_INTERNALS__.invoke = orig; }
    return asked;
  })()`);
  check("tour: opens the welcome window", tr.length === 1, tr.join());
  // ---- the real menu: short, and everything that isn't on it is found by typing
  const mn = await js(`(async () => {
    const A = window.__app, ui = A.ui, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const labels = () => [...document.querySelectorAll(".menu .r")].map((e) => e.dataset.label);
    ui.openMenu(A.menuModel); await sleep(200);
    const main = labels(); ui.goTo("more", false); await sleep(100); const more = labels(); ui.goTo("main", false);
    const box = document.querySelector(".mfind input"), found = {};
    for (const v of ["clipboard", "weather", "nap", "animations", "my day", "writing", "tidy"]) { box.value = v; box.dispatchEvent(new Event("input", { bubbles: true })); await sleep(60); found[v] = labels(); }
    ui.closeMenu();
    A.settings.menuLines = ["weather"]; ui.openMenu(A.menuModel); ui.goTo("more", false); await sleep(100); const added = labels(); ui.closeMenu(); A.settings.menuLines = [];
    return { main, more, found, added };
  })()`);
  check("menu: short, and no line about pasting", mn.main.length >= 9 && mn.main.length <= 12 && !mn.main.some((l) => /paste|clipboard/i.test(l)), mn.main.join(" | "));
  const want = { clipboard: "Things you copied", weather: "Weather", nap: "Take a nap", animations: "All his animations", "my day": "My day" };
  check("menu: what isn't on it is found by typing", Object.entries(want).every(([v, l]) => mn.found[v].includes(l)), JSON.stringify(mn.found));
  check("menu: a line you added in Settings is under Reminders, meetings, more", !mn.more.includes("Weather") && mn.added.includes("Weather"), mn.added.join(" | "));
  // ---- at the edges of the screen everything around him stays on it (his window used to shrink to his box there)
  const edges = await js(`(async () => {
    const A = window.__app, b = A.buddy, w = b.world, ui = A.ui, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const was = { fx: w.fx, stage: w.stageMode, size: w.size }, off = [];
    let seen = 0;
    ui.setChip("edge", { icon: "music", label: "Edge", on: true, fn() {} });
    w.stageMode = true;
    for (const size of [1, 0.8]) for (const side of [0, 1]) {
      w.size = size; w.surface = { kind: "floor" }; b.stayPut(true); w.fx = w.range()[side]; w.applyPosition(true); await sleep(250);
      for (const [what, open] of [
        ["bubble", () => ui.say("Two hours without a break. Water?", { ms: 0 })],
        ["question", () => ui.say("Claude wants to use Bash in a project with a long name", { ms: 0, buttons: [{ label: "Allow", fn() {} }, { label: "Deny", fn() {} }, { label: "In terminal", fn() {} }] })],
        ["menu", () => ui.openMenu(A.menuModel)],
      ]) {
        ui.closeMenu(); ui.queue = []; ui.hideBubble(); await sleep(120); open(); await sleep(400);
        for (const e of document.querySelectorAll(".bubble.show, .menu.show, .attn-pill.show, .chip.show")) {
          const r = e.getBoundingClientRect(); if (!r.width) continue;
          seen++;
          if (r.left < 0 || r.top < 0 || r.right > 1920 || r.bottom > 1080) off.push([what, side ? "right" : "left", size, e.className, Math.round(r.left), Math.round(r.right)].join(" "));
        }
      }
    }
    ui.closeMenu(); ui.queue = []; ui.hideBubble(); ui.setChip("edge", null); b.stayPut(false);
    w.size = was.size; w.stageMode = was.stage; w.fx = was.fx; w.applyPosition(true);
    return { seen, off };
  })()`);
  check("screen edges: bubbles, menu and buttons all stay on the screen", edges.seen >= 12 && !edges.off.length, edges.off.join("; ") || `${edges.seen} measured`);
  // ---- his bubble: what he says takes no clicks and goes by itself, what he holds waits for you
  const bub = await js(`(async () => {
    const A = window.__app, ui = A.ui, sleep = (ms) => new Promise((r) => setTimeout(r, ms)), clear = () => { ui.queue = []; ui.hideBubble(); };
    const hits = () => { const b = ui.bubbleBox(); return ui.interactiveRects().some((r) => r.x <= b.x0 + 2 && r.right >= b.x1 - 2 && r.y <= b.y0 + 2 && r.bottom >= b.y1 - 2); };
    A.buddy.stop(); clear(); await sleep(200);
    ui.say("Just a thought about nothing"); await sleep(250);
    const talk = { hit: hits(), form: ui.form };
    // the pointer near it: it fades, and its clock runs on
    const b = ui.bubbleBox(), due = ui.hideAt;
    ui.cursorRig = { x: (b.x0 + b.x1) / 2, y: (b.y0 + b.y1) / 2 }; ui.place(); talk.shy = ui.bubble.classList.contains("shy"); talk.clock = ui.hideAt === due;
    // it hides with the pointer still there: gone, not a ghost
    ui.hideBubble(); await sleep(300); talk.gone = getComputedStyle(ui.bubble).opacity; ui.say("Just a thought about nothing"); await sleep(100);
    ui.cursorRig = { x: -1e9, y: -1e9 }; ui.place(); talk.back = !ui.bubble.classList.contains("shy");
    clear(); await sleep(150);
    // a slip: one button, the rest behind the dots; the first line stays where it was
    const was = { can: ui.canMute, mute: ui.onMute }; let muted = "";
    ui.canMute = (key) => key === "t-slip"; ui.onMute = (key) => { muted = key; };
    ui.say("<b>report.pdf</b>", { html: true, key: "t-slip", buttons: [{ label: "Open", fn() {} }, { label: "Show in folder", fn() {} }] }); await sleep(300);
    const vis = () => [...ui.bubble.querySelectorAll("button")].filter((x) => x.offsetParent && !x.matches(".bubble-x")).map((x) => x.textContent);
    const slip = { hit: hits(), shown: vis(), top: ui.bubble.getBoundingClientRect().top };
    ui.bubble.querySelector(".bubble-dots").click(); await sleep(350);
    slip.open = vis(); slip.moved = Math.abs(ui.bubble.getBoundingClientRect().top - slip.top);
    [...ui.bubble.querySelectorAll("button")].find((x) => /Don.t show these/.test(x.textContent))?.click(); await sleep(50); slip.muted = muted;
    ui.canMute = was.can; ui.onMute = was.mute; clear(); await sleep(150);
    // nobody answers: it folds to a tab, and comes back whole
    ui.say("Claude wants to use <b>Bash</b><code class='perm'>npm run build</code>", { html: true, ms: 0, key: "!t-perm", tab: "Claude is waiting", buttons: [{ label: "Allow", answer: "yes", fn() {} }, { label: "Deny", answer: "no", fn() {} }, { label: "In terminal", fn() {} }] }); await sleep(300);
    const perm = { shown: vis(), primary: !!ui.bubble.querySelector(".primary") };
    ui.tuck(); await sleep(250); perm.tab = vis(); perm.still = ui.bubbleVisible && ui.asks;
    ui.say("Something small"); await sleep(50); perm.kept = ui.currentKey === "!t-perm"; ui.queue = [];
    ui.bubble.querySelector(".bubble-tab").click(); await sleep(250); perm.back = vis();
    clear();
    return { talk, slip, perm };
  })()`);
  check("bubble: a remark takes no clicks, fades near the pointer and keeps its time", bub.talk.form === "talk" && !bub.talk.hit && bub.talk.shy && bub.talk.clock && bub.talk.back && bub.talk.gone === "0", JSON.stringify(bub.talk));
  check("bubble: a slip shows one button, and the rest under it without moving", bub.slip.hit && bub.slip.shown.join() === "Open,···" && bub.slip.open.length === 4 && bub.slip.moved < 1.5 && bub.slip.muted === "t-slip", JSON.stringify(bub.slip));
  check("bubble: a permission shows Allow and Deny alike, folds to a tab and comes back", bub.perm.shown.join() === "Allow,Deny,···" && !bub.perm.primary && bub.perm.tab.join() === "Claude is waiting" && bub.perm.still && bub.perm.kept && bub.perm.back.join() === "Allow,Deny,···", JSON.stringify(bub.perm));
  // ---- Claude waiting sounds: they start, keep playing, and stop cleanly (muted Edge)
  const snd = await js(`(async () => {
    const m = await import(location.origin + "/src/services/waitsound.ts");
    const errs = []; const onErr = (e) => errs.push(String(e.message ?? e)); window.addEventListener("error", onErr);
    m.waitChime();
    const music = new m.WaitMusic(); music.start();
    await new Promise((r) => setTimeout(r, 2500));
    const ctx = music.ctx, state = ctx?.state, ahead = music.next - (ctx?.currentTime ?? 0);
    music.stop();
    await new Promise((r) => setTimeout(r, 1800));
    window.removeEventListener("error", onErr);
    return { state, ahead: +ahead.toFixed(1), closed: ctx?.state, playing: music.playing, errs };
  })()`);
  check("waiting music plays, with music scheduled ahead", snd.state === "running" && snd.ahead > 1, `state ${snd.state}, ${snd.ahead}s scheduled ahead`);
  check("waiting music stops and frees the audio device", !snd.playing && snd.closed === "closed" && snd.errs.length === 0, `after stop: ${snd.closed}${snd.errs.length ? ", errors: " + snd.errs.join("; ") : ""}`);
  // ---- daily life: a need runs low, he does something about it as a multi-step routine, and
  // gives way at once when something more important comes (you go away)
  const life = await js(`(async () => {
    const A = window.__app, B = A.brain, b = A.buddy, L = B.life, ui = A.ui;
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const errs = []; const onErr = (e) => errs.push(String(e.message ?? e)); window.addEventListener("error", onErr);
    // (reminders left from above come back one by one; while one with buttons is up he goes nowhere)
    for (let i = 0; i < 12; i++) { ui.hideBubble(); await sleep(400); if (!ui.bubbleVisible) break; }
    A.settings.life = true; A.settings.roam = true; A.settings.mode = "chill"; A.settings.dnd = false; A.settings.shhUntil = 0;
    B.setSettings(A.settings);
    const ran = (window.__lifeRan = []);
    const one = L.runOne.bind(L);
    L.runOne = async () => { if (!ran.length) window.__lifeSeen = window.__changes.length; const p = one(); await sleep(0); ran.push(L.current); return p; };
    // a long-idle buddy who's dying to know what's over there
    // (whatever he's in the middle of, he finishes first: wait for the next pick)
    for (let i = 0; i < 1000 && !ran.length; i++) {
      L.needs.v = { fun: 0.9, social: 0.9, curiosity: 0.02, rest: 0.95 };
      L.last = {};
      await sleep(100);
    }
    const x0 = b.world.fx, seen = window.__lifeSeen ?? window.__changes.length;
    let maxDx = 0;
    const t0 = performance.now();
    // watch the whole activity, to the start of the next one
    while (performance.now() - t0 < 75000 && ran.length < 2) { await sleep(100); maxDx = Math.max(maxDx, Math.abs(b.world.fx - x0)); }
    const steps = window.__changes.slice(seen).map((c) => c.to).filter((a) => a && a !== "(none)");
    const curiosity = L.needs.v.curiosity, took = Math.round((performance.now() - t0) / 1000);
    // now you leave: he should drop what he's doing and nap, without finishing the routine first
    L.needs.v = { fun: 0.9, social: 0.05, curiosity: 0.9, rest: 0.95 }; // wants to come and see you…
    await sleep(2500);
    B.away = true; B.awayStart = Date.now();
    b.stop();
    const t1 = performance.now();
    while (performance.now() - t1 < 4000 && b.actionName !== "sleep") await sleep(100);
    const slept = b.actionName === "sleep", after = Math.round(performance.now() - t1);
    B.away = false; b.stop();
    window.removeEventListener("error", onErr);
    return { ran, steps, took, maxDx: Math.round(maxDx / b.world.scale), curiosity: +curiosity.toFixed(2), slept, after, errs, describe: L.describe() };
  })()`);
  console.log(`    activities: ${life.ran.join(" → ")}\n    actions: ${life.steps.join(" → ")}\n    ${life.describe}`);
  check("daily life: low curiosity sends him exploring (or reading)", ["explore", "read"].includes(life.ran[0]), `first: ${life.ran[0]}`);
  check("daily life: an activity is several steps, not one animation", life.steps.length >= 3, `${life.steps.length} steps`);
  check("daily life: exploring actually goes somewhere", life.ran[0] !== "explore" || life.maxDx > 100, `${life.maxDx} px`);
  check("daily life: curiosity was satisfied", life.curiosity > 0.15,`curiosity ${life.curiosity}`);
  check("daily life: you leave → he gives way and naps at once", life.slept && life.after < 1500, `${life.slept ? "asleep" : "not asleep"} after ${life.after} ms`);
  check("daily life: no errors", life.errs.length === 0, life.errs.join("; "));
  // ---- senses: he gets used to things, and what he notices steers what he wants to do
  const sen = await js(`(async () => {
    const A = window.__app, B = A.brain, b = A.buddy, S = B.senses, w = b.world;
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const errs = []; const onErr = (e) => errs.push(String(e.message ?? e)); window.addEventListener("error", onErr);
    A.ui.hideBubble();
    // (a hello of his own can start in between: wait until he's idle and stays it)
    const settle = async () => { for (let k = 0; k < 6; k++) { b.stop(); for (let i = 0; i < 80 && b.priority >= 1; i++) await sleep(100); await sleep(200); if (b.priority < 1) return; } };
    // a window dropped on him, three times
    const head = () => { const o = w.windowOrigin(), s = w.scale, h = b.headPos(); return { x: o.x + h.x * s, y: o.y + h.y * s }; };
    const covered = [], state = [];
    for (let i = 0; i < 3; i++) {
      await settle();
      w.surface = { kind: "floor" };
      const hp = head(), seen = window.__changes.length;
      state.push((b.actionName || "-") + "/p" + b.priority + "/" + w.surface.kind + "/calm " + B.calm + "/react " + B.voice.mayReact("covered") + "/cov " + B.covered);
      B.onForeground({ id: 900 + i, title: "Notes", exe: "notepad.exe", rect: { x: hp.x - 200, y: hp.y - 150, w: 400, h: 300 } });
      await sleep(250);
      covered.push(window.__changes.slice(seen).map((c) => c.to)[0] ?? "(nothing)");
      B.onForeground({ id: 999, title: "Elsewhere", exe: "notepad.exe", rect: { x: 0, y: 0, w: 300, h: 200 } });
    }
    // tossed five times in a row
    const tossed = [0, 1, 2, 3, 4].map(() => B.onRoughLanding());
    // you get stuck: he wants to come over (urge), and the routine scores agree
    await settle();
    B.senseWork("working"); B.senseWork("stuck");
    const urge = B.life.ctx().urges?.visit ?? 1;
    B.life.needs.v = { fun: 0.6, social: 0.85, curiosity: 0.6, rest: 0.8 }; // not lonely, a bit bored, chill mode
    B.life.last = {};
    const { scoreAll } = await import(location.origin + "/src/buddy/life.ts");
    const topStuck = scoreAll(B.life.ctx())[0].id;
    B.senseWork("working");
    // a flick past his head
    await settle();
    const hp = head(), before = S.count("flick", 60_000);
    B.lastCur = null;
    B.onCursorSense(hp.x - 400, hp.y);
    await sleep(60);
    B.onCursorSense(hp.x + 400, hp.y + 10);
    const flicked = S.count("flick", 60_000) > before, facing = b.facing;
    window.removeEventListener("error", onErr);
    await settle();
    return { covered, state, tossed, urge, topStuck, flicked, facing, errs, log: S.log.slice(-12).map((e) => e.type + ":" + e.r) };
  })()`);
  console.log(`    window on him ×3: ${sen.covered.join(" → ")}  [${sen.state.join(" | ")}]\n    tossed ×5: ${sen.tossed.join(" → ")}\n    log: ${sen.log.join(" ")}`);
  check("senses: a window on him startles, then annoys, then he just shuffles off", sen.covered.join() === "poke,grumpy,walk", sen.covered.join(" → "));
  check("senses: tossed again and again: dizzy → grumpy → enjoying it", sen.tossed.join() === "fresh,again,fedUp,fedUp,ignore", sen.tossed.join(" → "));
  check("senses: you're stuck → he wants to come and sit with you", sen.urge >= 4.9 && sen.topStuck === "visit", `urge ×${sen.urge.toFixed(1)}, top: ${sen.topStuck}`);
  check("senses: a cursor flicked past his head makes him turn to follow it", sen.flicked && sen.facing === 1, `flick ${sen.flicked}, facing ${sen.facing}`);
  check("senses: no errors", sen.errs.length === 0, sen.errs.join("; "));
  // ---- lines: the real brain provides every fact the lines are tagged with, and he speaks
  const ln = await js(`(async () => {
    const A = window.__app, B = A.brain, ui = A.ui;
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const { FACT_KEYS } = await import(location.origin + "/src/buddy/lines.data.ts");
    A.settings.chatter = "chatty"; A.settings.mode = "chill"; B.setSettings(A.settings);
    const f = B.lineFacts();
    const missing = FACT_KEYS.filter((k) => k !== "r" && !(k in f));
    ui.hideBubble(); await sleep(300);
    // a coffee line, said as part of the routine (retry: each moment only has a chance)
    let said = "";
    for (let i = 0; i < 40 && !said; i++) {
      B.voice.sent = []; ui.hideBubble();
      if (B.speakLine("coffee")) said = ui.bubble.textContent;
    }
    ui.hideBubble();
    return { missing, said, quip: B.lines.pick("quip", f)?.text ?? "" };
  })()`);
  check("lines: the brain provides every fact lines can be tagged with", ln.missing.length === 0, ln.missing.join(", "));
  check("lines: a routine says something that fits", ln.said.length > 0, `"${ln.said}"`);
  check("lines: chatter comes from the line database", ln.quip.length > 0, `"${ln.quip}"`);
  // ---- diary: what happens today is written down, saved with his memory, and recalled
  const di = await js(`(async () => {
    const A = window.__app, B = A.brain;
    const before = B.diary.today().n.pet ?? 0;
    B.onPresence({ idleMs: 0, locked: false, fullscreen: false, inCall: false, keepalive: true, inHours: true });
    B.onPet();
    const rec = B.diary.today(), saved = B.mem.m.diary.days.find((r) => r.d === rec.d);
    const f = B.lineFacts();
    // forget today, as Settings → Privacy does
    const k = rec.d;
    B.diary.forget(k);
    const gone = !B.diary.days.some((r) => r.d === k) && !B.mem.m.diary.days.some((r) => r.d === k);
    return { pets: rec.n.pet - before, sameAsSaved: rec === saved, seen: rec.last >= 0, streak: f.streak, known: f.known, gone };
  })()`);
  check("diary: a pet is written into today's record", di.pets === 1 && di.seen, `+${di.pets} pet`);
  check("diary: it's part of his saved memory", di.sameAsSaved);
  check("diary: lines can see the look-back facts", di.streak >= 1 && di.known >= 1, `streak ${di.streak}, ${di.known} day(s) known`);
  check("diary: forgetting a day removes it from his memory too", di.gone);
  // ---- dev servers: the menu shows them while one runs; Stop asks Rust to stop that pid on that port
  const dv = await js(`(async () => {
    const A = window.__app, ui = A.ui, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const orig = window.__TAURI_INTERNALS__.invoke, stops = [], opened = [];
    let list = [
      { port: 5173, pid: 41, exe: "node.exe", label: "vite", project: "shop", local: true, dev: true, keep: "" },
      { port: 135, pid: 900, exe: "svchost.exe", label: "", project: "", local: false, dev: false, keep: "part of Windows" },
    ];
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === "ports_list") return list;
      if (cmd === "port_stop") { stops.push(args); list = list.filter((l) => l.pid !== args.pid); return "Stopped node.exe (vite)"; }
      if (cmd === "shell_open") { opened.push(args.target); return true; }
      return orig(cmd, args);
    };
    try {
      for (let i = 0; i < 6 && ui.bubbleVisible; i++) { ui.hideBubble(); await sleep(300); }
      await A.refreshPorts();
      const items = A.menuModel().also.map((i) => i.label + " " + (i.value ?? ""));
      A.showPorts(); await sleep(100);
      const text = ui.bubble.textContent;
      const at = ui.bubbleBox(), clickable = ui.interactiveRects().some((r) => r.x <= at.x0 + 1 && r.right >= at.x1 - 1); // (the menu is closed)
      ui.bubble.querySelector(".shelf-row span")?.click(); await sleep(50);
      ui.bubble.querySelector("[data-stop]")?.click(); await sleep(150);
      const after = ui.bubble.textContent;
      const itemsAfter = A.menuModel().also.map((i) => i.label + " " + (i.value ?? ""));
      ui.hideBubble();
      return { items, text, clickable, opened, stops, after, itemsAfter };
    } finally { window.__TAURI_INTERNALS__.invoke = orig; await A.refreshPorts(); }
  })()`);
  check("dev servers: typing finds them in the menu while one runs (not Windows' own)", dv.items.includes("Dev servers 1"), dv.items.join(" | "));
  check("dev servers: the bubble names it with port and project", /vite \(node\)/.test(dv.text) && /:5173/.test(dv.text) && /shop/.test(dv.text), dv.text);
  check("dev servers: the list is part of his hit box, so Stop can be clicked", dv.clickable);
  check("dev servers: clicking one opens localhost", dv.opened[0] === "http://localhost:5173", dv.opened.join(", "));
  check("dev servers: Stop stops that pid on that port", dv.stops.length === 1 && dv.stops[0].pid === 41 && dv.stops[0].port === 5173, JSON.stringify(dv.stops));
  check("dev servers: he says it's free, and the entry goes away", /port 5173 is free/i.test(dv.after) && !dv.itemsAfter.some((l) => l.startsWith("Dev servers")), `"${dv.after}" | ${dv.itemsAfter.join(" | ")}`);
  // ---- walking: the pointer on him stops him; he goes on once it moves off
  const hv = await js(`(async () => {
    const A = window.__app, b = A.buddy, w = b.world, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const [lo, hi] = w.range();
    const start = w.fx, x = start - lo > hi - start ? lo + 40 * w.scale : hi - 40 * w.scale;
    b.setCursor(-99999, -99999);
    const walking = b.play("walk", { x, maxT: 20 }, { force: true });
    await sleep(600);
    const o = w.windowOrigin(), bb = b.rig.bbox(b.pose);
    b.setCursor(o.x + (bb.x + bb.w / 2) * w.scale, o.y + (bb.y + bb.h / 2) * w.scale);
    await sleep(300);
    const f0 = w.fx; await sleep(1200); const f1 = w.fx;
    b.setCursor(-99999, -99999);
    await sleep(1200); const f2 = w.fx;
    void walking;
    return { moved: Math.abs(f0 - start), held: Math.abs(f1 - f0), resumed: Math.abs(f2 - f1), scale: w.scale };
  })()`);
  check("walking: he stops while the pointer is on him", hv.moved > 5 && hv.held < 1, JSON.stringify(hv));
  check("walking: he goes on once it moves off", hv.resumed > 20 * hv.scale, JSON.stringify(hv));
  // ---- GitHub: the first look is quiet, a failing check after it is told (with Open), and listed in the menu
  const gh = await js(`(async () => {
    const A = window.__app, ui = A.ui, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const orig = window.__TAURI_INTERNALS__.invoke;
    const snap = (ci) => ({ viewer: { login: "me", pullRequests: { nodes: [{ number: 12, title: "Add shelf drag", url: "https://github.com/me/app/pull/12", state: "OPEN", isDraft: false, reviewDecision: "REVIEW_REQUIRED", repository: { nameWithOwner: "me/app" }, mergedBy: null, latestReviews: { nodes: [] }, commits: { nodes: [{ commit: { oid: "a1", statusCheckRollup: { state: ci } } }] } }] } }, reviews: { nodes: [] } });
    let ci = "PENDING", asked = 0;
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => (cmd === "gh_snapshot" ? (asked++, snap(ci)) : orig(cmd, args));
    try {
      for (let i = 0; i < 6 && ui.bubbleVisible; i++) { ui.hideBubble(); await sleep(300); }
      A.settings.github.on = true;
      A.brain.onPresence({ idleMs: 4000, locked: false, fullscreen: false, inCall: false, keepalive: true, inHours: true });
      const t0 = Date.now();
      await A.github.tick(t0);
      // (he may be saying something of his own)
      const quiet = !ui.bubbleVisible || !/Checks|#12/.test(ui.bubble.textContent);
      ci = "FAILURE";
      for (let i = 0; i < 6 && ui.bubbleVisible; i++) { ui.hideBubble(); await sleep(300); }
      const before = window.__changes.length;
      await A.github.tick(t0 + 4 * 60_000);
      await sleep(150);
      const text = ui.bubble.textContent, buttons = [...ui.bubble.querySelectorAll("button")].map((b) => b.textContent);
      const sign = window.__changes.slice(before).some((c) => c.to === "present") && !window.__changes.slice(before).some((c) => c.to === "holdSign");
      ui.hideBubble();
      const menu = A.menuModel().main.filter((a) => a.waits).map((a) => a.label + " " + (a.value ?? ""));
      A.settings.github.on = false;
      await A.github.tick(t0 + 8 * 60_000);
      const menuOff = A.menuModel().main.filter((a) => a.waits).map((a) => a.label + " " + (a.value ?? ""));
      return { asked, quiet, text, buttons, sign, menu, menuOff };
    } finally { window.__TAURI_INTERNALS__.invoke = orig; A.settings.github.on = false; }
  })()`);
  check("github: the first look only sets the starting point", gh.quiet && gh.asked >= 1);
  check("github: a check failing after that is told, with Open", /Checks failed/.test(gh.text) && /#12/.test(gh.text) && gh.buttons.includes("Open"), `"${gh.text}" [${gh.buttons.join(", ")}]`);
  check("github: he shows you the slip, and holds up no sign as well", gh.sign);
  check("github: the menu shows what's waiting", gh.menu.includes("Waiting on GitHub 1"), gh.menu.join(" | "));
  check("github: switched off, it's gone from the menu", !gh.menuOff.some((l) => l.includes("GitHub")), gh.menuOff.join(" | "));
  // ---- Claude asks: answered in Claude Code itself, both kinds of bubble go by themselves
  const cl = await js(`(async () => {
    const A = window.__app, ui = A.ui, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const clear = async () => { for (let i = 0; i < 8 && ui.bubbleVisible; i++) { ui.hideBubble(); await sleep(300); } };
    const shows = (re) => ui.bubbleVisible && re.test(ui.bubble.textContent);
    const orig = window.__TAURI_INTERNALS__.invoke, answers = [];
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => (cmd === "inbox_answer" ? (answers.push(args.id + ":" + args.answer), null) : orig(cmd, args));
    const t = Date.now(), base = { project: "shop", session: "ccx", message: "" };
    const say = async (o) => { window.__emit("claude-event", { ...base, ...o }); await sleep(120); };
    try {
      A.brain.onPresence({ idleMs: 30000, locked: false, fullscreen: false, inCall: false, keepalive: false, inHours: true });
      await clear();
      await say({ event: "prompt", ts: t });
      await say({ event: "pre", ts: t + 10, act: "run", tool: "Bash", call: "c1" });
      window.__emit("inbox", { kind: "perm", id: "pp1", tool: "Bash", detail: "npm test", project: "shop", session: "ccx", call: "c1", ts: t + 20 });
      await sleep(200);
      const asked = shows(/wants to use/);
      await say({ event: "tool", ts: t + 3000, act: "read", tool: "Read", call: "c2" });
      const kept = shows(/wants to use/);
      await say({ event: "tool", ts: t + 5000, act: "run", tool: "Bash", call: "c1" });
      const gone = !shows(/wants to use/);
      await sleep(500); await clear();
      await say({ event: "pre", ts: t + 6000, act: "tool", tool: "AskUserQuestion", call: "c3" });
      await say({ event: "notify", ts: t + 12000, message: "Claude needs your permission to use AskUserQuestion" });
      const told = shows(/needs you/);
      await say({ event: "tool", ts: t + 15000, act: "tool", tool: "AskUserQuestion", call: "c3" });
      const untold = !shows(/needs you/);
      await say({ event: "end", ts: t + 16000 });
      // his own question: its choices are the buttons, one question after the other
      await sleep(500); await clear();
      const press = async (re) => { [...ui.bubbleBtns.querySelectorAll("button")].find((b) => re.test(b.textContent))?.click(); await sleep(250); };
      window.__emit("inbox", { kind: "perm", id: "pp2", tool: "AskUserQuestion", detail: "", project: "shop", session: "ccy", ts: t + 20000, questions: [
        { ask: "Which database should the shop use?", options: [{ label: "SQLite (Recommended)", about: "One file, nothing to install" }, { label: "Postgres", about: "Better once there's more than one server" }], many: false },
        { ask: "Which tests?", options: [{ label: "Unit", about: "" }, { label: "E2E", about: "" }], many: true },
      ] });
      await sleep(300);
      const ask1 = shows(/Which database/) && !shows(/wants to use/);
      await press(/Postgres/);
      const ask2 = shows(/Which tests/) && shows(/2 of 2/);
      await press(/Unit/); await press(/E2E/);
      const marked = [...ui.bubbleBtns.querySelectorAll("button")].filter((b) => /✓/.test(b.textContent) || b.querySelector("svg")).length;
      await press(/Done/);
      const picked = answers.filter((x) => x.startsWith("pp2:")).join();
      return { asked, kept, gone, told, untold, answers: answers.filter((x) => x.startsWith("pp1:")), ask1, ask2, marked, picked };
    } finally { window.__TAURI_INTERNALS__.invoke = orig; await clear(); }
  })()`);
  check("claude: a permission bubble stays while something else runs", cl.asked && cl.kept, JSON.stringify(cl));
  check("claude: answered in Claude Code itself, the permission bubble goes", cl.gone && cl.answers.join() === "pp1:dismiss", JSON.stringify(cl));
  check("claude: its own question shows its choices, one after the other", cl.ask1 && cl.ask2 && cl.marked === 2, JSON.stringify(cl));
  check("claude: what you picked goes back to it", cl.picked === 'pp2:answers:{"Which database should the shop use?":"Postgres","Which tests?":"Unit, E2E"}', cl.picked);
  check("claude: answered there, 'Claude needs you' goes too", cl.told && cl.untold, JSON.stringify(cl));
  // ---- his own window: he's in it, or on the taskbar, never both
  const inw = await js(`(async () => {
    const A = window.__app, ui = A.ui, sleep = (ms) => new Promise((r) => setTimeout(r, ms)), clear = () => { ui.queue = []; ui.hideBubble(); };
    const orig = window.__TAURI_INTERNALS__.invoke, may = [], hits = [];
    window.__TAURI_INTERNALS__.invoke = (cmd, a) => {
      if (cmd === "plugin:event|emit" && a.event === "him-may") may.push(a.payload);
      if (cmd === "set_hitbox") hits.push(a.w);
      return orig(cmd, a);
    };
    // (what he says of his own accord in between would rightly keep him here)
    const say = ui.say; ui.say = (text, o) => { if (text === "Something for you") say.call(ui, text, o); };
    const gone = () => document.body.classList.contains("in-window");
    try {
      A.buddy.stop(); clear(); await sleep(400);
      window.__emit("him-here", true); await sleep(1900);
      const left = gone(), box = hits.at(-1);
      const x = A.buddy.world.fx; void A.buddy.play("walk", { x: x - 300 }); await sleep(500);
      const put = Math.abs(A.buddy.world.fx - x) < 2;
      ui.say("Something for you", { ms: 0 }); await sleep(200);
      const back = !gone();
      window.__emit("him-here", true); clear(); await sleep(2100);
      const again = gone();
      window.__emit("him-here", false); await sleep(50);
      const closed = !gone();
      window.__emit("him-here", true); await sleep(1900);
      const l2 = gone(); await sleep(4000); // not a word from his window: it's gone
      return { left, box, put, back, again, closed, crashed: l2 && !gone(), may };
    } finally { window.__TAURI_INTERNALS__.invoke = orig; ui.say = say; window.__emit("him-here", false); clear(); }
  })()`);
  check("his window: he leaves the taskbar for it, takes no clicks there and stays put", inw.left && inw.box === 0 && inw.put, JSON.stringify(inw));
  check("his window: a bubble brings him back, and he goes in again after", inw.back && inw.again && inw.may.slice(0, 3).join() === "true,false,true", JSON.stringify(inw));
  check("his window: closed or crashed, he's back on the taskbar", inw.closed && inw.crashed, JSON.stringify(inw));
  sock.close();
} finally {
  await cleanup();
}
const failed = results.filter((r) => !r.ok).length;
console.log(failed ? `${failed} of ${results.length} checks failed` : `all ${results.length} checks passed`);
process.exitCode = failed ? 1 : 0;
