// Phone ↔ PC handoff, through your own Telegram bot (src-tauri/src/notify.rs, Settings → Alerts on
// my phone → "Send things to this PC from my phone"):
//   phone → PC: photos and files are saved to Downloads and put on his shelf; text and links show in
//     his bubble with Copy and Open (a video link also gets Download). Away from the desk, the
//     bubble waits until you're back; several files that arrive together share one bubble.
//   PC → phone: "To phone" on a dropped file, link or text (ui/drop.ts), or the panel's Phone tab.
// Both ways are written to the Phone tab's Recent list (shared/phonelog.ts).
import { PRIO } from "../ui/prio.ts";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "../ui/overlay";
import type { Shelf } from "../ui/shelf";
import { fmtBytes, niceName } from "../buddy/play";
import { isVideoLink } from "../shared/links";
import { loadNotes, saveNotes, uid } from "../shared/settings";
import { icon } from "../shared/icons";
import { addPhoneLog } from "../shared/phonelog";

export interface PhoneIn {
  kind: "file" | "text";
  path?: string; name?: string; size?: number; image?: boolean; caption?: string;
  text?: string;
}

const ic = (n: string) => icon(n, `i ie ie-${n}`);
const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const short = (s: string, n: number) => (s.length > n ? s.slice(0, n - 1) + "…" : s);
const isLink = (t: string) => /^https?:\/\/\S+$/i.test(t.trim());

// ------------------------------------------------------------------ PC → phone

let readyAt = 0, ready = false, linked = false;
/** Linked, with the handoff on? (Asked at most every 30 s: it's checked on every drop.) */
export async function phoneReady(): Promise<boolean> {
  if (Date.now() - readyAt < 30_000) return ready;
  const t = await invoke<{ linked: boolean; handoff: boolean }>("tg_status").catch(() => null);
  linked = !!t?.linked;
  ready = linked && !!t?.handoff;
  readyAt = Date.now();
  return ready;
}
/** Telegram linked, as last asked (his menu's "Phone…" entry; the menu is built synchronously). */
export const phoneLinked = () => linked;

let sending = false;
async function send(b: Buddy, ui: Overlay, what: string, go: () => Promise<unknown>, log: Parameters<typeof addPhoneLog>[0]) {
  if (sending) { ui.say("Still sending the last one ⏳", { ms: 2500 }); return; }
  sending = true;
  b.play("holdUp", { prop: "box", dur: 2 }, { force: true });
  ui.say(`${ic("phone")} Sending ${what} to your phone… ⏳`, { html: true, ms: 0 });
  try {
    await go();
    addPhoneLog(log);
    ui.say(`${ic("check")} On your phone`, { html: true, ms: 3000 });
  } catch (e) {
    ui.say(`Couldn't send that 😕<br><small>${esc(short(String(e), 160))}</small>`, { html: true, ms: 7000 });
  } finally { sending = false; }
}

export const sendFilesToPhone = (b: Buddy, ui: Overlay, paths: string[]) =>
  send(b, ui, paths.length > 1 ? `${paths.length} files` : `<b>${esc(short(niceName(paths[0]), 30))}</b>`, () => invoke("tg_send_files", { paths }),
    paths.map((path) => ({ dir: "out" as const, kind: "file" as const, path, name: path.split(/[\\/]/).pop() || path })));

export const sendNoteToPhone = (b: Buddy, ui: Overlay, text: string) =>
  send(b, ui, isLink(text) ? "the link" : "the text", () => invoke("tg_send_note", { text }), [{ dir: "out", kind: "text", text: text.trim() }]);

// ------------------------------------------------------------------ phone → PC

export interface PhoneDeps {
  b: Buddy;
  ui: Overlay;
  shelf: Shelf;
  /** at the desk (not locked, not idle): someone will see the bubble */
  present: () => boolean;
  /** Video / MP3 for a video link (drop.ts) */
  download: (url: string) => void;
}

export async function setupPhone(d: PhoneDeps) {
  const { b, ui, shelf } = d;
  const queue: { it: PhoneIn; at: number }[] = [];

  const open = (target: string) => invoke<boolean>("shell_open", { target }).catch(() => false)
    .then((ok) => { if (!ok) ui.say("Couldn't open that 😕", { ms: 2500 }); });
  const copy = (text: string) => invoke("clip_set", { text }).then(() => ui.say("Copied 📋", { ms: 1800 }), () => ui.say("Another app is using the clipboard. Try again?", { ms: 3000 }));
  const say = (html: string, buttons: { label: string; fn: () => void; primary?: boolean }[]) =>
    ui.say(html, { html: true, ms: 0, prio: PRIO.you, once: true, buttons });

  function showFiles(files: PhoneIn[]) {
    const last = files[files.length - 1].path!;
    const reveal = { label: "Show in folder", fn: () => { invoke("reveal_file", { path: last }).catch(() => {}); } };
    b.play("holdUp", { prop: "box", dur: 3 }, { force: true });
    if (files.length === 1) {
      const f = files[0];
      const cap = f.caption ? `<br>“${esc(short(f.caption.replace(/\s+/g, " "), 80))}”` : "";
      say(`📱 From your phone: <b>${esc(short(f.name ?? niceName(last), 34))}</b> · ${fmtBytes(f.size ?? 0)}${cap}<br><small>In Downloads, and on my shelf</small>`,
        [{ label: "Open", primary: true, fn: () => void open(last) }, reveal, { label: "OK", fn: () => {} }]);
      return;
    }
    const photos = files.every((f) => f.image);
    say(`📱 ${files.length} ${photos ? "photos" : "files"} from your phone<br><small>In Downloads, and on my shelf</small>`,
      [{ ...reveal, primary: true }, { label: "OK", fn: () => {} }]);
  }

  function showText(t: string) {
    if (isLink(t)) {
      const url = t.trim();
      b.play("holdUp", { prop: "link", dur: 3 }, { force: true });
      const video = isVideoLink(url);
      say(`📱 A link from your phone<br><b>${esc(short(niceName(url), 40))}</b>`, [
        ...(video ? [{ label: "Download…", primary: true, fn: () => d.download(url) }] : []),
        { label: "Open", primary: !video, fn: () => void open(url) },
        { label: "Copy", fn: () => void copy(url) },
      ]);
      return;
    }
    b.play("holdUp", { prop: "paper", dur: 3, read: true }, { force: true });
    say(`📱 From your phone:<br>“${esc(short(t.replace(/\s+/g, " "), 160))}”`, [
      { label: "Copy", primary: true, fn: () => void copy(t) },
      { label: "Save as note", fn: async () => {
        await saveNotes([{ id: uid(), text: short(t, 2000), color: "#fff4a8", ts: Date.now() }, ...(await loadNotes())]);
        b.play("holdNote", { text: short(t.replace(/\s+/g, " "), 40) }, { force: true });
      } },
      { label: "OK", fn: () => {} },
    ]);
  }

  /** Show what's waiting, once you're at the desk and he isn't saying something else (or it has waited 30 s). */
  function flush() {
    if (!queue.length || !d.present()) return;
    if (ui.bubbleVisible && Date.now() - queue[0].at < 30_000) return;
    const head = queue[0].it;
    if (head.kind === "file") {
      // the files that came together (a few photos at once): one bubble
      let n = 0;
      while (n < queue.length && queue[n].it.kind === "file") n++;
      showFiles(queue.splice(0, n).map((q) => q.it));
    } else {
      queue.shift();
      showText(head.text ?? "");
    }
  }

  await listen<PhoneIn>("phone-in", (e) => {
    const it = e.payload;
    addPhoneLog([it.kind === "file"
      ? { dir: "in", kind: "file", path: it.path, name: it.name, size: it.size, ...(it.caption ? { text: it.caption } : {}) }
      : { dir: "in", kind: "text", text: it.text ?? "" }]);
    // on the shelf straight away, even before he says anything
    if (it.kind === "file" && it.path) void shelf.add([{ path: it.path, dir: false }], true);
    queue.push({ it, at: Date.now() });
    // photos sent together arrive a moment apart: wait a little to show them as one
    setTimeout(flush, 1500);
  });
  setInterval(flush, 3000);
  // keep phoneLinked() current for his menu
  void phoneReady();
  setInterval(() => void phoneReady(), 60_000);
}
