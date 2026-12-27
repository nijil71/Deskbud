// The buddy and your desktop (src-tauri/src/desk.rs + the shelf's watcher): what you do in Windows,
// acted out, each with the one or two things you'd want next.
//   • Copy or cut files in Explorer → he snatches them out of the air. Hold them / Zip them.
//   • A download or screenshot lands → it drops into his arms. Open / Show in folder.
//   • A bill, contract or ticket among them → he offers a reminder for its date (ai/due.rs).
//   • A USB stick goes in → he holds it up. Open / Eject (and he waves it off when it's pulled).
//   • The Recycle Bin is emptied → he sweeps up, and says how much came back.
//   • Your system drive runs low → he strains under a box. Empty the bin / Storage settings.
//   • The internet drops → he's left holding a cut cable, and cheers when it's back.
//   • Typing a sentence with Caps Lock on → he points it out (once in a while).
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "./overlay";
import { PRIO } from "./overlay";
import type { Voice } from "../buddy/voice";
import type { Shelf, Recent } from "./shelf";

interface ClipFiles { paths: string[]; count: number; dirs: number; cut: boolean }
interface Drive { letter: string; label: string; kind: "usb" | "disk" | "cd" | "net"; free: number; total: number }
interface Bin { items: number; bytes: number }

/** Extra buttons for files he's holding (local extensions add their own: "What's in it?"…). */
export type FileAct = (paths: string[]) => { label: string; fn: () => void } | null;
export const fileActs: FileAct[] = [];

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const base = (p: string) => p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || p;
const short = (s: string, n = 28) => (s.length > n ? s.slice(0, n - 1) + "…" : s);
export const gb = (b: number) => (b >= 1 << 30 ? `${(b / (1 << 30)).toFixed(b >= 10 * (1 << 30) ? 0 : 1)} GB` : `${Math.max(1, Math.round(b / (1 << 20)))} MB`);
const PIC = /\.(png|jpe?g|gif|webp|bmp|heic)$/i;
const DOC = /\.(pdf|docx?|pptx?|xlsx?|txt|md|csv|rtf)$/i;
const ARCHIVE = /\.(zip|7z|rar|tar|gz)$/i;
const INSTALLER = /\.(exe|msi|msix|appx)$/i;

interface Ctx {
  buddy: Buddy; ui: Overlay; voice: Voice; shelf: Shelf;
  /** the user's "desk reactions" switch */
  on: () => boolean;
  /** the "due dates" switch */
  dates: () => boolean;
}

export async function wireDesk(c: Ctx) {
  const { buddy: b, ui, voice, shelf } = c;
  const last: Record<string, number> = {};
  const cool = (k: string, ms: number) => { const now = Date.now(); if (now - (last[k] ?? 0) < ms) return false; last[k] = now; return true; };
  /** free to act something out: not in a call, not dragged/hidden, nothing more important on */
  const free = (prio = 2) => c.on() && !voice.inCall && voice.mode !== "quiet" && !b.dragging && !b.hidden && b.priority < prio;
  const play = (name: string, args: unknown) => void b.play(name, args, { force: b.priority < 2 });
  const open = (p: string) => void invoke("shell_open", { target: p });
  const reveal = (p: string) => void invoke("reveal_file", { path: p });

  // ---------------------------------------------------------------- copy / cut in Explorer
  let lastSig = "";
  await listen<ClipFiles>("clip-files", (e) => {
    const f = e.payload, sig = f.paths.join("|") + f.cut;
    if (sig === lastSig) return; // the same copy again (Explorer re-sets the clipboard sometimes)
    lastSig = sig;
    if (!free() || !cool("grab", 4000)) return;
    const one = f.count === 1 ? f.paths[0] : "";
    const prop = f.dirs === f.count ? "folder" : f.count > 1 ? "stack" : PIC.test(one) ? "pic" : ARCHIVE.test(one) ? "box" : "paper";
    const what = one ? `<b>${esc(short(base(one)))}</b>` : `<b>${f.count} ${f.dirs === f.count ? "folders" : "things"}</b>`;
    play("grab", { prop, cut: f.cut });
    if (voice.muted("desk-copy")) return;
    const acts = [
      { label: "Hold it", fn: () => void shelf.add(f.paths.map((p, i) => ({ path: p, dir: i < f.dirs }))) },
      ...(f.count > 1 || f.dirs ? [{ label: "Zip it", fn: () => void zip(f.paths) }] : []),
      ...fileActs.map((a) => a(f.paths)).filter((a): a is { label: string; fn: () => void } => !!a),
    ].slice(0, 4);
    setTimeout(() => ui.say(`${f.cut ? "✂️ Cut" : "📋 Got"} ${what}${f.cut ? ". Paste it where it goes" : ""}`, { html: true, ms: 7000, key: "desk-copy", prio: PRIO.normal, buttons: acts }), 700);
  });

  async function zip(paths: string[]) {
    b.play("think", undefined, { force: true }).catch(() => {});
    ui.say("Zipping… 🗜️", { ms: 30_000, key: "desk-zip" });
    try {
      const out = await invoke<string>("zip_files", { paths });
      b.stop();
      void b.play("catchDrop", { prop: "box" }, { force: true });
      ui.say(`Zipped into <b>${esc(base(out))}</b>`, { html: true, ms: 8000, key: "desk-zip", buttons: [{ label: "Show it", fn: () => reveal(out) }, { label: "Hold it", fn: () => void shelf.add([{ path: out, dir: false }]) }] });
    } catch (err) {
      b.stop();
      ui.say(`Couldn't zip that: ${esc(String(err))} 😕`, { ms: 4000, key: "desk-zip" });
    }
  }

  // ---------------------------------------------------------------- downloads and screenshots land
  interface Due { line: string; what: string; times: [string, number][] }
  async function dates(path: string) {
    if (!c.dates()) return;
    const [d] = await Promise.all([invoke<Due | null>("due_find", { path }).catch(() => null), new Promise((r) => setTimeout(r, 5000))]);
    if (!d) return;
    // on a call, or hidden: it can wait, for a few hours
    for (let i = 0; voice.inCall || voice.mode === "quiet" || b.hidden; i++) {
      if (i > 360) return;
      await new Promise((r) => setTimeout(r, 30_000));
    }
    if (!c.dates()) return;
    if (b.priority < 2 && !b.dragging) play("holdUp", { prop: "paper", dur: 3 });
    ui.say(`${esc(d.line)} Shall I remind you?`, {
      html: true, ms: 45_000, key: `due ${path}`, prio: PRIO.normal,
      buttons: [...d.times.map(([label, at], i) => ({ label, primary: i === 0, fn: () => {
        invoke("due_remind", { what: d.what, at }).then(() => ui.say(`OK, I'll remind you at 9: ${label.toLowerCase()}.`, { ms: 4000, key: "due-ok", prio: PRIO.you }), (e) => ui.say(esc(String(e)), { ms: 5000, key: "due-ok" }));
      } })), { label: "No thanks", fn: () => {} }],
    });
  }
  shelf.onFresh = (r: Recent) => {
    if (r.kind === "download" && /\.(pdf|docx)$/i.test(r.path)) void dates(r.path);
    if (!free() || !cool("fresh", 8000) || voice.muted("desk-fresh")) return;
    const name = base(r.path), pic = r.kind === "screenshot" || PIC.test(name);
    void b.play("catchDrop", { prop: pic ? "pic" : DOC.test(name) ? "paper" : "box" }, { force: b.priority < 2 });
    const acts = [
      { label: "Open", fn: () => open(r.path) },
      { label: "Show in folder", fn: () => reveal(r.path) },
      ...fileActs.map((a) => a([r.path])).filter((a): a is { label: string; fn: () => void } => !!a),
    ].slice(0, 4);
    const msg = r.kind === "screenshot" ? "📸 Screenshot saved" : INSTALLER.test(name) ? `📦 <b>${esc(short(name))}</b> downloaded. Only run it if you trust where it came from` : `⬇️ <b>${esc(short(name))}</b> downloaded`;
    setTimeout(() => ui.say(msg, { html: true, ms: 8000, key: "desk-fresh", prio: PRIO.normal, buttons: acts }), 600);
  };

  // ---------------------------------------------------------------- USB drives
  await listen<Drive>("drive-in", (e) => {
    const d = e.payload, name = d.label || (d.kind === "usb" ? "USB drive" : "Drive");
    if (!c.on() || voice.inCall || voice.mode === "quiet") return;
    if (!b.dragging && !b.hidden && b.priority < 3) play("driveIn", {});
    ui.say(`🔌 <b>${esc(name)}</b> (${d.letter}) plugged in${d.total ? ` · ${gb(d.free)} free of ${gb(d.total)}` : ""}`, {
      html: true, ms: 10_000, key: "desk-drive", prio: PRIO.normal,
      buttons: [
        { label: "Open", fn: () => open(d.letter + "\\") },
        ...(d.kind !== "cd" ? [{ label: "Eject", fn: () => void eject(d, name) }] : []),
      ],
    });
  });
  let ejecting = "";
  async function eject(d: Drive, name: string) {
    ejecting = d.letter;
    ui.say(`Ejecting ${esc(name)}…`, { ms: 12_000, key: "desk-drive" });
    try { await invoke("drive_eject", { letter: d.letter }); ui.say(`✅ Safe to pull out <b>${esc(name)}</b>`, { html: true, ms: 5000, key: "desk-drive" }); play("driveOut", {}); }
    catch (err) { ui.say(`Couldn't eject ${esc(name)}: ${esc(String(err))}`, { ms: 6000, key: "desk-drive" }); }
    finally { setTimeout(() => (ejecting = ""), 3000); }
  }
  await listen<Drive>("drive-out", (e) => {
    const d = e.payload;
    if (ejecting === d.letter || !free(3)) return;
    play("driveOut", {});
    ui.say(`Bye, ${esc(d.label || d.letter)} 👋`, { ms: 2500, key: "desk-drive" });
  });

  // ---------------------------------------------------------------- Recycle Bin, disk space
  await listen<Bin>("bin-emptied", (e) => {
    if (!free() || !cool("sweep", 60_000)) return;
    play("sweep", {});
    if (e.payload.bytes > 0) ui.say(`🧹 Bin emptied: ${gb(e.payload.bytes)} back`, { ms: 3500, key: "desk-bin" });
  });
  await listen<{ letter: string; free: number; total: number }>("disk-low", async (e) => {
    const k = "disk-low-" + new Date().toDateString();
    if (!free() || localStorage.getItem(k) || voice.muted("desk-disk")) return;
    localStorage.setItem(k, "1");
    const bin = await invoke<Bin>("bin_info").catch(() => ({ items: 0, bytes: 0 }));
    void b.play("heavyBox", { text: "", label: e.payload.letter }, { force: b.priority < 2 });
    ui.say(`💾 Your ${e.payload.letter} drive is nearly full: <b>${gb(e.payload.free)}</b> left`, {
      html: true, ms: 14_000, key: "desk-disk", prio: PRIO.normal,
      buttons: [
        ...(bin.bytes > 200 * (1 << 20) ? [{ label: `Empty bin (${gb(bin.bytes)})`, fn: () => void invoke("bin_empty").catch(() => {}) }] : []),
        { label: "Storage settings", fn: () => open("ms-settings:storagesense") },
      ],
    });
  });

  // ---------------------------------------------------------------- the internet
  let downAt = 0;
  const down = () => {
    // a blip shorter than 4 s isn't worth a scene
    downAt = Date.now();
    setTimeout(() => {
      if (navigator.onLine || !downAt || !free()) return;
      play("netDown", {});
      ui.say("📡 The internet's gone. I'll tell you when it's back", { ms: 5000, key: "desk-net" });
    }, 4000);
  };
  const up = () => {
    if (!downAt) return;
    const long = Date.now() - downAt > 4500;
    downAt = 0;
    if (!long || !free(3)) return;
    void b.play("celebrate", undefined, { force: b.priority < 2 }).catch(() => {});
    ui.say("📶 Back online!", { ms: 2500, key: "desk-net" });
  };
  window.addEventListener("offline", down);
  window.addEventListener("online", up);

  // ---------------------------------------------------------------- Caps Lock, left on by accident
  let capsKeys = 0;
  return {
    /** from the "keys" event: keystrokes in the last 250 ms and whether Caps Lock is on */
    onKeys(n: number, caps: boolean) {
      capsKeys = caps ? capsKeys + n : 0;
      if (capsKeys < 25 || !free() || voice.muted("desk-caps") || !cool("caps", 10 * 60_000)) return;
      capsKeys = 0;
      void b.play("holdSign", { text: "CAPS LOCK!", dur: 3.5, say: "Psst: Caps Lock is on" }, { force: b.priority < 2 });
    },
  };
}
