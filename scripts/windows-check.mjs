// Windows check: opens every tab, every Settings section, the welcome, Organise and a pinned image in
// headless Edge, on a fake bridge with full, empty and hostile data (very long names, HTML, other
// scripts), at the normal and the smallest window size, and presses every control. Reports errors,
// things that don't fit, controls without a name, and text that could run as HTML.
//   npm run windows-check            → results; exit code 1 on any failure
//   npm run windows-check -- --shots dir
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const arg = (k) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : ""; };
const SHOTS = arg("--shots");
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const EDGE = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"].find(existsSync);
if (!EDGE) { console.error("Microsoft Edge not found"); process.exit(1); }
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

/** Runs in the page before anything else: the fake bridge. window.__T = { data, fail } picks the scenario. */
function bridge(T) {
  const w = window;
  w.__errs = []; w.__calls = []; w.__xss = 0;
  w.addEventListener("error", (e) => w.__errs.push("error: " + (e.message || e)));
  w.addEventListener("unhandledrejection", (e) => w.__errs.push("unhandled: " + (e.reason?.stack || e.reason)));
  const H = `<img src=x onerror="window.__xss=1">"'&`, L = "Averyveryverylongnamewithoutanyspaces".repeat(4), U = "عنوان طويل 会议标题 🦊👩‍👩‍👧 Zoë";
  const names = T.data === "empty" ? [] : T.data === "bad" ? [H, L, U, H + L] : ["Design review", "Invoice March", "Standup", "Notes for Priya"];
  const now = Date.now(), d = new Date(), pad = (n) => String(n).padStart(2, "0");
  const day = (k) => { const x = new Date(now - k * 864e5); return `${x.getFullYear()}-${pad(x.getMonth() + 1)}-${pad(x.getDate())}`; };
  const log = (k) => ({ day: day(k), first: 540, last: 1060, active: 21000, apps: Object.fromEntries(names.map((n, i) => [n, 4000 - i * 900])), things: Object.fromEntries(names.map((n, i) => [n, { s: 3000 - i * 600, app: n, kind: "doc", cat: "code" }])), cats: { code: 9000, browser: 4000 }, calls: 2, callSec: 2400, focus: 3, breaks: 2, nudges: 1, pets: 4, news: 1, lunch: 780, songs: Object.fromEntries(names.map((n) => [n, 2])), tasks: Object.fromEntries(names.map((n) => [n, { n: 2, s: 3000 }])) });
  const store = w.__store = new Map();
  if (T.data !== "empty") {
    store.set("notes", names.map((n, i) => ({ id: "n" + i, text: n + "\nline two", color: "#fff4a8", ts: now - i * 1e6 })));
    store.set("activity", Object.fromEntries([0, 1, 2, 3, 6, 8, 9].map((k) => [day(k), log(k)])));
    store.set("settings", { firstRun: T.first ?? false, userName: names[0], launcher: names.map((n) => ({ name: n, target: n })), meetings: names.map((n, i) => ({ id: "m" + i, time: "23:5" + i, title: n, date: day(0) })),
      calendar: { outlook: true, links: names.map((n) => "https://example.com/" + n + ".ics") }, guard: { on: true, list: names }, hush: { on: true, list: names }, news: { on: true, feed: "top", minScore: 400, keywords: names },
      looseEnds: { on: true, folders: names.map((n) => "C:\\work\\" + n) }, snippets: { on: true, list: names.map((n, i) => ({ abbr: ";a" + i, text: n, on: true })) }, github: { on: true }, activity: { on: true, ignore: names }, weather: { city: names[0], lat: 1, lon: 1, unit: "c" } });
  }
  w.localStorage.clear();
  if (T.data !== "empty") try { localStorage.setItem("deskbud.phonelog", JSON.stringify(names.map((n, i) => ({ id: "p" + i, dir: i % 2 ? "in" : "out", kind: i % 2 ? "text" : "file", text: n, path: "C:\\x\\" + n, name: n, size: 1e5, ts: now - i * 1e6 })))); } catch {}
  const cbs = new Map(); let n = 0;
  const subs = new Map();
  w.__fire = (ev, payload) => { for (const h of subs.get(ev) ?? []) cbs.get(h)?.({ event: ev, id: h, payload }); };
  const FEATS = ["writing", "fix_in_place", "autofix", "tidy", "find", "phone", "talk", "prewarm"];
  let ai = { on: T.data !== "empty", ...Object.fromEntries(FEATS.map((f) => [f, T.data !== "empty"])), models: { writing: { kind: "default" }, brain: { kind: "default" }, embed: { kind: "default" } }, keys: { writing: false, brain: false, embed: false } };
  if (T.data === "bad") ai.models = { writing: { kind: "file", path: "C:\\" + H }, brain: { kind: "local", url: H, model: L }, embed: { kind: "cloud", provider: "openai", url: H, model: L } };
  const packs = ["mind", "speech"].map((id, i) => ({ id, title: names[i] ?? id, source: names[i] ?? "HF", license: "MIT", size: 1.2e9, done: i ? 4e8 : 1.2e9, state: T.data === "bad" ? "error" : i ? "downloading" : "ready", needed: true, error: T.data === "bad" ? H : null }));
  const onEmit = (ev, p) => {
    if (ev === "activity-flush" || ev === "activity-forget") setTimeout(() => w.__fire("activity-flushed"), 100);
    if (ev === "ai:get") w.__fire("ai:cfg", ai);
    if (ev === "ai:set") { ai = { ...ai, ...p, models: { ...ai.models, ...(p?.models ?? {}) } }; w.__fire("ai:cfg", ai); }
    if (ev === "ai:dl-get") w.__fire("ai:dl", { busy: T.data !== "empty", paused: false, done: 4e8, total: 1.2e9, packs, too_small: T.data === "bad" ? ["talk"] : [], ram_mb: 16000, needs: Object.fromEntries(FEATS.map((f) => [f, { packs: ["mind"], too_small: T.data === "bad" }])) });
    if (ev === "calendar-query") w.__fire("calendar-state", { at: now, events: names.map((t, i) => ({ id: "e" + i, title: t, start: now + i * 3e5, end: now + 36e5, allDay: false, busy: i > 0, url: "https://x" })), sources: [{ name: "Outlook", ok: T.data !== "bad", note: H, count: 2 }, ...names.map((x) => ({ name: x, ok: false, note: x, count: 0 }))] });
    if (ev === "org:hello") {
      const f = (x) => ({ name: x, why: x });
      w.__fire("org:report", { id: 1, dir: "C:\\" + (names[0] ?? ""), stage: "done", total: names.length, looked: names.length, note: names[1] ?? "", done: names.flatMap((x) => ["rule", "ai", "kind"].map((by) => ({ name: x, folder: x, renamed: x, why: x, by }))), left: names.map(f), skipped: names.map(f), failed: names.map(f) });
    }
  };
  const tg = { linked: T.data !== "empty", bot: names[0] ?? "", low: true, unplug: true, full: false, claude: true, inbox: true, approvals: true, handoff: true, status: true, reply: true, error: T.data === "bad" ? H : "", levels: [20, 10, 6], hasBattery: true };
  const PNG = Uint8Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="), (c) => c.charCodeAt(0)).buffer;
  const reply = {
    auto_list: () => ({ autos: [], edit: "" }), auto_draft: () => ({ say: "I did not get that one.", cards: [] }),
    plugs_list: () => names.map((x, i) => ({ id: "p" + i, name: x, on: i % 2 === 0, how: x, tools: names.map((y) => ({ name: y, about: y, looks: true })) })),
    plugs_found: () => names.map((x) => ({ name: x, command: x, args: [], env: {} })),
    my_details: () => (T.data === "empty" ? [] : [["Full name", names[0]], ["Email", "asha@example.com"], ["Date of birth", "1990-04-23"], ["Member number", names[1]]]),
    installed_apps: () => [["Excel", "x"], ["Visual Studio Code", "v"], ["Paint", "p"], ...names.map((x) => [x + " app", x])], typed_state: () => T.typed ?? null, work_out: (a) => (a.q === "12*7" ? "84" : null),
    get_monitors: () => [{ bounds: { x: 0, y: 0, w: 1920, h: 1080 }, work: { x: 0, y: 0, w: 1920, h: 1040 }, scale: 1, primary: true }],
    clip_history: () => names, clip_pins: () => names.slice(0, 1), tg_status: () => tg, claude_hooks_status: () => T.data !== "empty", claude_approvals_status: () => T.data !== "empty",
    claude_usage_status: () => T.data !== "empty", claude_present: () => true, exe_path: () => "C:\\Users\\" + (names[1] ?? "me") + "\\deskbud.exe", gh_status: () => ({ installed: T.data !== "empty", login: names[0] ?? "", error: T.data === "bad" ? H : "" }),
    ports_list: () => names.map((x, i) => ({ port: 5000 + i, pid: i + 9, exe: x, label: x, project: x, local: i % 2 === 0, dev: true, keep: i === 1 ? x : "" })),
    hotkeys_status: () => [], hotkey_check: () => ({ ok: true, free: true }), file_infos: (a) => a.paths.map((p, i) => ({ path: p, name: p.split("\\").pop(), size: [0, 5, 9e7][i % 3], dir: false, exists: i !== 1 })),
    pick_files: () => names.map((x) => "C:\\x\\" + x), get_cursor: () => [500, 400], pin_data: () => PNG, pin_save: () => "C:\\x.png", save_text: () => "C:\\x.csv", save_png: () => "C:\\x.png", tg_connect: () => ({ bot: "b", url: "https://t.me/x" }),
    tg_link_wait: () => new Promise(() => {}), calendar_fetch: () => "BEGIN:VCALENDAR\nEND:VCALENDAR", calendar_outlook: () => ({ status: "ok", data: "[]" }), claude_hooks_set: (a) => a.on, claude_approvals_set: (a) => a.on, claude_usage_set: (a) => a.on, shell_open: () => true, reveal_file: () => true,
  };
  w.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "panel" }, currentWebview: { windowLabel: "panel", label: "panel" } },
    transformCallback: (f) => { cbs.set(++n, f); return n; }, unregisterCallback: (i) => cbs.delete(i), convertFileSrc: (p) => p,
    invoke: async (cmd, a) => {
      w.__calls.push([cmd, a]);
      if (cmd === "plugin:event|listen") { if (!subs.has(a.event)) subs.set(a.event, new Set()); subs.get(a.event).add(a.handler); return a.handler; }
      if (cmd === "plugin:event|unlisten") { subs.get(a.event)?.delete(a.eventId); return; }
      if (cmd.startsWith("plugin:event|emit")) { setTimeout(() => { w.__fire(a.event, a.payload); onEmit(a.event, a.payload); }); return; }
      if (cmd.startsWith("plugin:store|")) {
        const op = cmd.slice(13);
        if (op === "load" || op === "get_store") return 1;
        if (op === "get") return store.has(a.key) ? [structuredClone(store.get(a.key)), true] : [null, false];
        if (op === "set") { store.set(a.key, structuredClone(a.value)); return null; }
        if (op === "delete") return store.delete(a.key);
        return op === "has" ? store.has(a.key) : null;
      }
      if (cmd === "plugin:window|inner_size") return { width: 300, height: 200 };
      if (cmd.startsWith("plugin:window|")) return null;
      if (cmd === "plugin:autostart|is_enabled") return true;
      if (cmd.startsWith("plugin:")) return null;
      if (T.fail) throw "It didn't work this time";
      return reply[cmd] ? reply[cmd](a) : null;
    },
  };
  w.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (ev, i) => subs.get(ev)?.delete(i) };
  // nothing here may really leave the page or block it
  w.fetch = async (u) => (String(u).startsWith(location.origin) ? new Response("") : new Response("null", { status: T.fail ? 500 : 200 }));
  w.open = () => null; w.alert = () => {}; w.confirm = () => true;
}

/** In the page: what's wrong with how it looks and reads right now. */
function audit() {
  const out = [], W = innerWidth, seen = (e) => { const r = e.getBoundingClientRect(), s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== "hidden" && +s.opacity > 0; };
  const nm = (e) => `${e.tagName.toLowerCase()}${e.id ? "#" + e.id : ""}${typeof e.className === "string" && e.className ? "." + e.className.trim().split(/\s+/).join(".") : ""}`;
  const scrolls = (e) => { for (let p = e.parentElement; p; p = p.parentElement) if (/auto|scroll|hidden/.test(getComputedStyle(p).overflowX) && p !== document.body && p.scrollWidth > p.clientWidth + 1 && /auto|scroll/.test(getComputedStyle(p).overflowX) && !p.matches("#view,.sbody,main")) return true; return false; };
  if (document.documentElement.scrollWidth > W + 1) out.push(`page is ${document.documentElement.scrollWidth - W} px too wide`);
  for (const e of document.querySelectorAll("button, input, select, textarea, a, [role=button]")) {
    if (!seen(e)) continue;
    const r = e.getBoundingClientRect(), name = (e.getAttribute("aria-label") || e.textContent || e.title || e.placeholder || [...(e.labels ?? [])].map((l) => l.textContent).join("")).trim();
    if (!name && e.type !== "hidden") out.push(`no name: ${nm(e)}`);
    if ((r.right > W + 1 || r.left < -1) && !scrolls(e)) out.push(`off the side: ${nm(e)} "${name.slice(0, 24)}" ${Math.round(r.left)}..${Math.round(r.right)} of ${W}`);
  }
  if (window.__xss) out.push("HTML from data ran");
  if (/\bundefined\b|\bNaN\b|\[object /.test(document.body.innerText)) out.push("shows: " + document.body.innerText.match(/.{0,30}(\bundefined\b|\bNaN\b|\[object ).{0,20}/)[0]);
  return [...new Set(out)];
}

const server = await createServer({ server: { port: 1434, strictPort: false }, logLevel: "error" });
await server.listen();
const base = server.resolvedUrls.local[0];
const profile = mkdtempSync(join(tmpdir(), "deskbud-win-"));
const port = 9300 + Math.floor(Math.random() * 500);
const edge = spawn(EDGE, ["--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--mute-audio", "--window-size=1200,900", "about:blank"], { stdio: "ignore" });
const cleanup = async () => {
  try { execFileSync("taskkill", ["/PID", String(edge.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
  const ps = `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${profile.replace(/'/g, "''")}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }`;
  try { execFileSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore" }); } catch {}
  await server.close(); await wait(1000);
  try { rmSync(profile, { recursive: true, force: true }); } catch {}
};
let bad = 0, good = 0, pressed = 0;
const check = (name, problems) => { if (problems.length) { bad++; console.log(`✗ ${name}\n    ${[...new Set(problems)].slice(0, 12).join("\n    ")}`); } else good++; };

try {
  let ws;
  for (let i = 0; i < 100 && !ws; i++) { await wait(200); try { ws = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((p) => p.type === "page")?.webSocketDebuggerUrl; } catch {} }
  if (!ws) throw new Error("couldn't connect to headless Edge");
  const sock = new WebSocket(ws);
  await new Promise((r, j) => { sock.onopen = r; sock.onerror = j; });
  let id = 0; const waiting = new Map();
  sock.addEventListener("message", (ev) => { const m = JSON.parse(ev.data); waiting.get(m.id)?.(m); waiting.delete(m.id); });
  const send = (method, params = {}) => new Promise((r) => { const my = ++id; waiting.set(my, r); sock.send(JSON.stringify({ id: my, method, params })); });
  const js = async (expression) => { const m = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); const x = m.result?.exceptionDetails; if (x) throw new Error(x.exception?.description ?? x.text); return m.result?.result?.value; };
  await send("Page.enable"); await send("Emulation.setFocusEmulationEnabled", { enabled: true });
  let script;
  const open = async (page, T, w, h, ready) => {
    if (script) await send("Page.removeScriptToEvaluateOnNewDocument", { identifier: script });
    script = (await send("Page.addScriptToEvaluateOnNewDocument", { source: `if (location.protocol.startsWith("http")) (${bridge})(${JSON.stringify(T)});` })).result.identifier;
    await send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    await send("Page.navigate", { url: "about:blank" });
    await send("Page.navigate", { url: base + page });
    for (let i = 0; i < 100; i++) { if (await js(ready).catch(() => false)) break; await wait(100); }
    await wait(250);
  };
  const shot = async (name) => { if (SHOTS) writeFileSync(join(SHOTS, `${name.replace(/[^a-z0-9]+/gi, "-")}.png`), Buffer.from((await send("Page.captureScreenshot", { format: "png" })).result.data, "base64")); };
  const errs = () => js("window.__errs.splice(0)");

  // ---- every tab and section: does it draw, fit, and have names
  const tabs = ["focus", "automations", "notes", "news", "day", "week", "agents", "clipboard", "phone", "launcher", "help", "lab"];
  await open("panel.html#settings", { data: "full" }, 760, 620, "!!document.querySelector('.sjump')");
  const secs = await js("[...document.querySelectorAll('.sj')].map((b) => 'settings:' + b.dataset.j)");
  const routes = [...tabs, ...secs];
  const unfold = "document.querySelectorAll('.sgroup:not([hidden]) .fold, #hlist .fold').forEach((f) => (f.open = true))"; // (what's folded has to fit and work too)
  for (const data of ["full", "empty", "bad"]) for (const [w, h] of [[760, 620], [360, 420]]) {
    await open("panel.html#focus", { data }, w, h, "document.getElementById('view').children.length > 0");
    for (const r of routes) {
      await js(`window.__fire("tab", ${JSON.stringify(r)})`); await wait(200); await js(unfold); await wait(150);
      const p = [...await js(`(${audit})()`), ...await errs()];
      if (!(await js("document.getElementById('view').innerText.trim().length"))) p.push("nothing is shown");
      check(`${r} · ${data} · ${w} wide`, p); await shot(`${r}-${data}-${w}`);
    }
  }

  // ---- a page is one screen at the size the window opens at, and stands in line: the same edges for every
  // block, one height for controls next to each other
  for (const r of ["focus", "day", "week", "agents", "notes", "clipboard", "launcher", "automations", "phone"]) {
    await open("panel.html#" + r, { data: "full" }, 820, 700, "document.getElementById('view').children.length > 0"); await wait(200);
    check(`${r}: one screen, in line`, await js(`(() => {
      const v = document.getElementById("view"), p = [], R = (e) => e.getBoundingClientRect(), seen = (e) => R(e).width > 0 && R(e).height > 0;
      if (v.scrollHeight > v.clientHeight + 1) p.push("scrolls: " + v.scrollHeight + " in " + v.clientHeight);
      const own = [...v.children].filter((e) => seen(e) && !e.matches(".notes")); // (the notes' box is wider than the notes)
      for (const side of ["left", "right"]) { const at = [...new Set(own.map((e) => Math.round(R(e)[side])))]; if (at.length > 1) p.push(side + " edges: " + at.join(", ")); }
      for (const box of v.querySelectorAll("*")) {
        const c = [...box.children].filter((e) => seen(e) && e.matches(".btn, .seg, select, input:not([type=checkbox])"));
        for (let i = 1; i < c.length; i++) { const a = R(c[i - 1]), b = R(c[i]); if (a.bottom > b.top + 4 && b.bottom > a.top + 4 && (Math.abs(a.height - b.height) > 1 || Math.abs(a.top - b.top) > 1)) p.push("not in line: " + c[i - 1].textContent.trim().slice(0, 16) + " / " + c[i].textContent.trim().slice(0, 16)); }
      }
      return p; })()`));
  }

  // ---- press everything, working and with every call failing
  for (const fail of [false, true]) for (const r of routes) {
    await open("panel.html#" + r, { data: "full", fail }, 760, 620, "document.getElementById('view').children.length > 0");
    await wait(200); await js(unfold); await wait(100);
    const res = await js(`(async () => {
      const sleep = (ms) => new Promise((r) => setTimeout(r, ms)), view = document.getElementById("view"), problems = [];
      const sel = "button, input, select, textarea, a[href], [contenteditable=true], .clip, summary";
      const count = view.querySelectorAll(sel).length; let n = 0;
      for (let i = 0; i < Math.min(count, 800); i++) {
        const e = view.querySelectorAll(sel)[i]; if (!e) break;
        if (e.offsetParent === null && e.type !== "checkbox") continue;
        const what = (e.id || e.dataset.j || e.getAttribute("aria-label") || e.textContent || e.className || "").toString().trim().slice(0, 40);
        n++;
        const set = (v) => { e.focus(); e.value = v; e.dispatchEvent(new Event("input", { bubbles: true })); e.dispatchEvent(new Event("change", { bubbles: true })); };
        try {
          if (e.matches("select")) { for (const o of [...e.options].map((o) => o.value)) { set(o); await sleep(4); } }
          else if (e.matches("input[type=range],input[type=number]")) for (const v of [e.min || "0", e.max || "9999", "", "-5"]) { set(v); await sleep(4); }
          else if (e.matches("input[type=time]")) for (const v of ["00:00", "23:59", ""]) { set(v); await sleep(4); }
          else if (e.matches("input[type=date]")) for (const v of ["2024-02-29", ""]) { set(v); await sleep(4); }
          else if (e.matches("input:not([type=checkbox]):not([type=radio]), textarea")) { for (const v of ["", "   ", "\\u202Eعربي 🦊 <b>x</b> \\\\ ( [ * +", "x".repeat(5000)]) { set(v); e.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })); await sleep(4); } }
          else if (e.matches("summary")) { e.click(); await sleep(10); if (!e.parentElement.open) e.click(); }
          else { e.click(); await sleep(25); if (e.matches("input[type=checkbox]") && e.isConnected) { e.click(); await sleep(10); } }
        } catch (x) { problems.push(what + ": " + x.message); }
        for (const x of window.__errs.splice(0)) problems.push("[" + what + "] " + x.slice(0, 220));
        if (!view.children.length) { problems.push(what + ": the window went blank"); break; }
        if (!location.hash.includes("x") && n % 1 === 0) {
          const settings = view.classList.contains("two"), want = ${JSON.stringify(r)}.startsWith("settings");
          if (settings !== want || e.matches(".sj") || !view.querySelectorAll(sel)[i + 1]) { window.__fire("tab", ${JSON.stringify(r)}); await sleep(120); }
        }
      }
      await sleep(300);
      for (const x of window.__errs.splice(0)) problems.push("[after] " + x.slice(0, 220));
      const s = window.__store.get("settings");
      const walk = (o, p) => { for (const [k, v] of Object.entries(o ?? {})) { if (typeof v === "number" && !Number.isFinite(v)) problems.push("saved a broken number: " + p + k); if (typeof v === "object") walk(v, p + k + "."); } };
      walk(s, "");
      return { n, problems };
    })()`);
    pressed += res.n;
    check(`press everything · ${r}${fail ? " · every call fails" : ""}`, res.problems);
  }

  // ---- notes: a note added elsewhere (by voice, a dropped file) while the tab is open must survive
  await open("panel.html#notes", { data: "full" }, 760, 620, "!!document.querySelector('.note')");
  check("notes: one added elsewhere while the tab is open isn't lost", await js(`(async () => {
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const l = window.__store.get("notes"); const more = [{ id: "voice", text: "said out loud", color: "#fff4a8", ts: Date.now() }, ...l];
    const nt = document.querySelector("#nt"); nt.value = "half typed"; nt.dispatchEvent(new Event("input"));
    window.__store.set("notes", more); window.__fire("notes-changed", more); await sleep(100);
    const p = [];
    if (document.querySelector("#nt").value !== "half typed") p.push("what you were typing is gone");
    document.querySelectorAll(".note [data-del]")[1].click(); await sleep(150);
    if (document.querySelector("#nt").value !== "half typed") p.push("deleting a note wiped what you were typing");
    if (!window.__store.get("notes").some((n) => n.id === "voice")) p.push("the note was overwritten");
    return p; })()`));

  // ---- a tab shows its own page, even when the one before it is still loading
  await open("panel.html#news", { data: "full" }, 760, 620, "!!document.querySelector('#stories')");
  check("tabs: switching quickly never shows the wrong page", await js(`(async () => {
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms)), p = [];
    const own = { focus: ".focus-dial", notes: "#nt", news: "#stories", day: ".day-nav,.empty-day", clipboard: "#cq", phone: ".card", launcher: "#lq", "settings:basics": ".sset" };
    for (const a of Object.keys(own)) for (const b of Object.keys(own)) {
      if (a === b) continue;
      window.__fire("tab", a); await sleep(0); window.__fire("tab", b); await sleep(b === "day" ? 250 : 60);
      if (!document.querySelector("#view").querySelector(own[b])) p.push(a + " → " + b + ": wrong page");
      else if (b !== "news" && document.querySelector("#stories")) p.push(a + " → " + b + ": still News");
    }
    window.__fire("tab", "news"); await sleep(50); window.__fire("tab", "day"); await sleep(60);
    if (document.querySelector("#stories")) p.push("My day shows News while it loads");
    return [...p, ...window.__errs]; })()`));

  // ---- the launcher: apps you haven't pinned, and sums
  await open("panel.html#launcher", { data: "full" }, 760, 620, "!!document.querySelector('#lq')");
  check("launcher: finds installed apps and works out sums", await js(`(async () => {
    const q = document.querySelector("#lq"), p = [];
    const first = async (v) => { q.value = v; q.dispatchEvent(new Event("input")); await new Promise((r) => setTimeout(r, 60)); return document.querySelector("#ll li b")?.textContent; };
    for (const [v, want] of [["exc", "Excel"], ["vsc", "Visual Studio Code"], ["code", "Visual Studio Code"], ["12*7", "84"], ["stand", "Standup"], ["PAINT", "Paint"]]) { const got = await first(v); if (got !== want) p.push(v + " → " + got); }
    if (!/Search the web/.test(await first("zzz nothing"))) p.push("no web search for the rest");
    await first("exc"); q.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" })); await new Promise((r) => setTimeout(r, 40));
    if (!window.__calls.some((c) => c[0] === "shell_open" && c[1].target === "x")) p.push("Enter didn't open it");
    return p; })()`));

  // ---- a sentence in the launcher: his to do, and his question answered there
  const typedIn = (steps) => js(`(async () => {
    const q = document.querySelector("#lq"), p = [], sleep = (ms) => new Promise((r) => setTimeout(r, ms)); await sleep(80);
    const rows = async (v) => { q.value = v; q.dispatchEvent(new Event("input")); await sleep(60); return [...document.querySelectorAll("#ll li")].map((l) => [l.querySelector("b")?.textContent, l.querySelector("small")?.textContent]); };
    const enter = async () => { q.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" })); await sleep(60); };
    const told = () => window.__calls.filter((c) => c[0] === "typed_order").map((c) => c[1].text);
    ${steps} return [...p, ...window.__errs, ...(${audit})()]; })()`);
  await open("panel.html#launcher", { data: "full", typed: [true, null] }, 760, 620, "!!document.querySelector('#lq')");
  check("launcher: a sentence is his to do, a name still opens the app", await typedIn(`
    if ((await rows("excel"))[0][0] !== "Excel") p.push("excel isn't Excel first");
    const s = "send me the invoice from last week please"; if ((await rows(s))[0][0] !== s) p.push("the sentence isn't first");
    await enter(); if (told()[0] !== s) p.push("not passed on: " + told()); if (!window.__calls.some((c) => c[0] === "typing_soon")) p.push("the model isn't loaded meanwhile");`));
  await shot("launcher sentence");
  await open("panel.html#launcher", { data: "full", typed: [true, "Close which one?"] }, 760, 620, "!!document.querySelector('#lq')");
  check("launcher: his open question is shown and answered", await typedIn(`
    if (document.querySelector("#lask").hidden || document.querySelector("#lask").textContent !== "Close which one?") p.push("question not shown");
    const r = await rows("Excel"); if (r[0][1] !== "Enter to answer") p.push("the answer isn't first: " + JSON.stringify(r[0])); await enter(); if (told()[0] !== "Excel") p.push("not passed on: " + told());`));
  await shot("launcher question");
  await open("panel.html#launcher", { data: "full", typed: [false, null] }, 760, 620, "!!document.querySelector('#lq')");
  check("launcher: without Deskbud Mind it says how to turn it on", await typedIn(`
    if (!(await rows("close all my browser windows")).some((r) => /turn it on in Settings/.test(r[1]))) p.push("no hint"); await enter(); if (told().length) p.push("passed on without the model");`));

  // ---- the welcome: through every step, both ways, with every line on and off
  for (const data of ["full", "empty", "bad"]) for (const fail of [false, true]) {
    await open("welcome.html", { data, fail, first: true }, 860, 600, "!!document.querySelector('#step h1')");
    const p = await js(`(async () => {
      const sleep = (ms) => new Promise((r) => setTimeout(r, ms)), out = [], audit = ${audit};
      for (let k = 0; k < 12; k++) {
        const count = "step " + (k + 1) + ":";
        out.push(...audit().map((x) => count + " " + x));
        const el = document.querySelector(".body"); if (el && el.scrollHeight > el.clientHeight + 4 && getComputedStyle(el).overflowY === "hidden") out.push(count + " cut off below");
        for (const b of el?.querySelectorAll("button, input") ?? []) { if (b.type === "time") { b.value = ""; b.dispatchEvent(new Event("change", { bubbles: true })); b.dispatchEvent(new Event("input", { bubbles: true })); } else b.click(); await sleep(20); if (b.isConnected && !b.matches(".mode[data-m]")) b.click(); await sleep(10); }
        if (k === 3) { document.querySelector("#back").click(); await sleep(300); }
        if (window.__calls.some((c) => c[0] === "plugin:window|close")) break;
        document.querySelector("#next").click(); await sleep(350);
      }
      await sleep(300);
      const s = window.__store.get("settings");
      if (!s || s.firstRun !== false) out.push("finishing didn't save");
      if (s && !(s.keep.startMin >= 0 && s.keep.endMin >= 0)) out.push("saved work hours: " + s.keep.startMin + "–" + s.keep.endMin);
      return [...out, ...window.__errs]; })()`);
    check(`welcome · ${data}${fail ? " · every call fails" : ""}`, p);
  }

  // ---- organise and a pinned image
  for (const data of ["full", "empty", "bad"]) for (const w of [520, 380]) {
    await open("organize.html", { data }, w, 600, "!document.querySelector('.pad')");
    const p = await js(`(${audit})()`); await shot(`organise-${data}-${w}`);
    p.push(...await js(`(async () => { for (let i = 0; i < 40; i++) { const b = document.querySelectorAll("button, summary")[i]; if (!b) break; b.click(); await new Promise((r) => setTimeout(r, 25)); } return window.__errs; })()`));
    check(`organise · ${data} · ${w} wide`, p);
  }
  for (const fail of [false, true]) {
    await open("pin.html", { data: "full", fail }, 300, 200, fail ? "true" : "document.getElementById('img').naturalWidth > 0");
    check(`pinned image${fail ? " · nothing to show" : ""}`, await js(`(async () => { for (let i = 0; i < 30; i++) document.dispatchEvent(new WheelEvent("wheel", { deltaY: i % 3 ? 100 : -100, ctrlKey: i % 2 === 0, cancelable: true })); document.getElementById("save").click(); await new Promise((r) => setTimeout(r, 200)); return [...window.__errs, ...(${audit})()]; })()`));
  }
  console.log(`\n${good} passed, ${bad} failed · ${pressed} controls pressed`);
} catch (e) { console.error(e); bad++; } finally { await cleanup(); }
process.exit(bad ? 1 : 0);
