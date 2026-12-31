// "Hey buddy", his side (loaded by main.ts from src/ai/*.main.ts). voice.rs listens and does what you
// ask; this plays the conversation and says how it went.
//  • Called, he gets an outline (buddy/aura.ts) for as long as he's listening: with it he means
//    "talk", without it "call me". He stays after each thing he does.
//  • If what you asked for is something he does himself (dance, the weather), he keeps the outline on, and
//    then he's listening again.
//  • A sentence typed in the Launcher goes the same way, without the outline: nobody is listening.
//  • Right-click → Start listening: the microphone's switch.
import { keysOf } from "../shared/hotkeys";
import { emit, listen } from "@tauri-apps/api/event";
import { registerVoice, type VoiceNow, type VoiceState } from "../buddy/anims/voice";
import { registerPoint } from "../buddy/anims/point";
import { Aura } from "../buddy/aura";
import { standFor } from "../buddy/pointspot";
import type { Buddy } from "../buddy/buddy";
import { chime } from "../services/focus";
import type { MenuRow, Overlay } from "../ui/overlay";
import { Ring } from "../ui/ring";

interface Ctx {
  buddy: Buddy;
  ui: Overlay;
  PRIO: { high?: number; normal: number; you: number };
  menu: (f: () => MenuRow | null) => void;
}
interface Ear {
  ev: "wake" | "level" | "hears" | "think" | "listen" | "heard" | "doing" | "done" | "huh" | "ask" | "bye" | "act" | "brief" | "timer" | "loading" | "error" | "point" | "unpoint" | "auto" | "auto_did";
  v?: number; text?: string; step?: boolean; options?: string[]; action?: string; ms?: number;
  x?: number; y?: number; w?: number; h?: number;
  typed?: boolean;
  named?: boolean;
}

const KEY = "voice";
/** The work itself often takes 50 ms. What he shows for it stays long enough to be seen (ms). */
const HOLD: Partial<Record<VoiceState, number>> = { do: 450, done: 1300, huh: 1200 };
const ENCORE = 8000;                    // dancing has no end of its own
const ENDLESS = ["dance", "zoomies"];

export function init(ctx: object) {
  const c = ctx as Ctx, b = c.buddy;
  registerVoice(b);
  registerPoint(b);
  const aura = new Aura(b);
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  const now: VoiceNow = { state: "listen", level: 0 };
  let on = false;            // a conversation is going on
  let tick = 0, timer = 0, encore = 0;
  let until = 0;             // what he's showing now stays up until then
  let showing = 0;           // … and the bubble with your own words until then
  let line: { state?: VoiceState; then?: () => void }[] = [];
  let aside = 0;             // he's busy performing: his body isn't the listener's until then
  let asking = false;        // the bubble up is a question of his
  let reading = 0;           // a long answer of his is up until then: other talk in the room leaves it alone

  const say = (text: string, o: { ms?: number; thought?: boolean; buttons?: { label: string; primary?: boolean; fn: () => void }[] } = {}) => {
    if (b.hidden) return;
    // a question of his is over once he says anything else
    if (asking) c.ui.drop(KEY);
    asking = !!o.buttons?.length;
    reading = !o.thought && text.length > 80 ? Date.now() + 25_000 : 0;
    c.ui.say(text, { key: KEY, prio: c.PRIO.you, over: true, ms: o.ms ?? Math.min(text.length > 160 ? 25_000 : 9000, 2600 + text.length * 45), thought: o.thought, buttons: o.buttons });
  };

  /** What happens next, in order, each shown for at least its moment. */
  const then = (state?: VoiceState, f?: () => void) => { line.push({ state, then: f }); pump(); };
  function pump() {
    clearTimeout(timer);
    while (line.length) {
      const wait = Math.max(until, line[0].state === "done" || line[0].state === "huh" ? showing : 0) - Date.now();
      if (wait > 0) { timer = window.setTimeout(pump, wait); return; }
      const n = line.shift()!;
      if (n.state) {
        now.state = n.state; now.level = 0;
        until = Date.now() + (HOLD[n.state] ?? 0);
      }
      n.then?.();
    }
  }
  /** You're talking: whatever he was still showing is over. */
  const cut = () => { clearTimeout(timer); const l = line; line = []; until = showing = 0; for (const n of l) if (!n.state || n.state === "bye") n.then?.(); };

  /** He holds the conversation with his whole body, unless he's in your hand, in the air or performing. */
  function attend() {
    if (!on || b.actionName === "voice" || b.hidden || b.dragging || b.world.surface.kind === "air") return;
    if (Date.now() < aside && b.actionName) return;
    if (encore || b.actionName === "sleep" && aside) return;
    void b.play("voice", { get: () => now, calm: calm.matches }, { force: true });
  }

  function called(typed = false) {
    cut();
    now.state = "listen"; now.level = 0;
    aside = 0; gone = true;
    if (encore) { clearTimeout(encore); encore = 0; b.stop(); }
    c.ui.drop(KEY);
    on = true; asking = false;
    if (!b.hidden && !typed) aura.show(() => now, calm.matches);
    attend();
    clearInterval(tick);
    tick = window.setInterval(attend, 250);
  }

  function bye() {
    if (asking) { c.ui.drop(KEY); asking = false; } // its buttons do nothing any more
    on = false;
    clearInterval(tick);
    aura.hide();
    // (he reads "bye" from `now`, and that ends the action)
  }

  const ring = new Ring();
  let pointing = 0;          // which one he's on; "you've got it" is for that one only
  let gone = false;          // what he points at moved away
  /** He flies there and points; the ring is there at once. */
  function pointAt(e: Ear) {
    if (b.hidden) return;
    const me = ++pointing, at = { x: e.x!, y: e.y!, w: e.w!, h: e.h! };
    gone = false;
    let since = 0;
    /** your pointer has been on it for a moment: you've got it */
    const got = () => {
      const p = b.pointer, on = p.x >= at.x && p.x <= at.x + at.w && p.y >= at.y && p.y <= at.y + at.h;
      since = on ? since || Date.now() : 0;
      return gone || (since > 0 && Date.now() - since > 500);
    };
    aside = Date.now() + 30_000;
    c.ui.drop(KEY);
    // in your hand or in the air already: the ring does it alone, for a while
    const from = b.world.fx;
    const can = !b.dragging && (b.world.surface.kind !== "air" || b.actionName === "point");
    if (can) void b.play("point", { at, over: got, calm: calm.matches }, { force: true }).then(() => { if (me === pointing) { ring.hide(); aside = 0; } });
    else b.world.applyPosition();
    const wr = b.world.winRect, dpr = b.world.pin?.scale || devicePixelRatio || 1;
    const draw = () => {
      if (me !== pointing || gone) return;
      const st = can ? standFor(at, b.world.monitorAt(at.x + at.w / 2, at.y + at.h / 2).work, b.world.scale, from) : null;
      ring.show({ x: (at.x - wr.x) / dpr, y: (at.y - wr.y) / dpr, w: at.w / dpr, h: at.h / dpr }, e.text ?? "", st?.how === "up", st ? (st.face > 0 ? -1 : 1) : 0);
    };
    // (his window may be on its way to that screen, or growing to cover it)
    if (innerWidth * dpr > wr.w - 4) draw(); else setTimeout(draw, 160);
    const watch = window.setInterval(() => {
      if (me !== pointing) return clearInterval(watch);
      if (got() || (!can && Date.now() > aside - 22_000)) { ring.hide(); clearInterval(watch); if (!can) aside = 0; }
    }, 120);
  }

  /** Something he does himself. It has the stage; the outline stays on. */
  function perform(action: string) {
    aside = Date.now() + 20_000;
    if (b.actionName === "voice") b.stop();
    if (action.startsWith("__")) { void emit("lab-play", { action }); return; }
    void b.play(action, undefined, { force: true }).then(() => { if (!encore) aside = 0; });
    if (ENDLESS.includes(action)) {
      clearTimeout(encore);
      encore = window.setTimeout(() => { encore = 0; aside = 0; if (b.actionName === action) b.stop(); }, ENCORE);
    }
  }

  /** What you're saying, while you say it. None: it wasn't for him after all. */
  function hears(text: string, named = false) {
    if (!text) return c.ui.unwrite(KEY);
    if (b.hidden || !on || !named && Date.now() < reading) return;
    if (c.ui.write(KEY, text, c.PRIO.you)) reading = 0;
  }

  void listen<Ear>("ears", ({ payload: e }) => {
    switch (e.ev) {
      case "wake": return called(e.typed);
      case "level": now.level = now.state === "listen" ? e.v ?? 0 : 0; return;
      case "hears": return hears(e.text ?? "", e.named);
      case "think": cut(); return then("think", () => { if (e.text) say(e.text, { ms: 12_000, thought: true }); });
      case "listen": return then("listen");
      case "heard": return then(undefined, () => { showing = Date.now() + 700; say(`“${e.text}”`, { ms: 8000, thought: true }); });
      case "doing": return then("do", () => { if (e.step && e.text) say(e.text, { ms: 12_000, thought: true }); });
      case "done": return then("done", () => { if (e.text) say(e.text); else if (!asking) c.ui.drop(KEY); then("listen"); });
      case "huh": return then("huh", () => { say(e.text || "Sorry, what was that?"); then("listen"); });
      case "ask": return then("listen", () => say(e.text ?? "", {
        ms: e.ms ?? 22_000,
        // (three or more are numbered, which keeps them all in view: none may hide behind "···")
        // without choices it's a question to answer out loud, or where you typed it
        buttons: e.typed ? [{ label: "Answer", primary: true, fn: () => window.dispatchEvent(new Event("open-ask")) }] : e.options?.length ? e.options.map((label, i, all) => ({ label, primary: i === 0, num: all.length > 2 ? i + 1 : undefined, fn: () => { asking = false; void emit("ears:pick", { i }); } })) : undefined,
      }));
      case "bye": return then("bye", bye);
      case "act": return then(undefined, () => perform(e.action ?? ""));
      case "point": return then(undefined, () => pointAt(e));
      case "unpoint": gone = true; return;
      case "brief": return then(undefined, () => { perform("__"); void emit("help-try", "brief"); });
      case "timer":
        chime();
        if (b.hidden) return;
        c.ui.say(e.text ?? "Time's up!", { key: `timer ${Date.now()}`, prio: c.PRIO.you, buttons: [{ label: "Got it", primary: true }] });
        if (!on) void b.play("celebrate", undefined, { force: !b.dragging && b.world.surface.kind !== "air" });
        return;
      // an automation (auto.rs): what you wanted to be told stays until you've seen it; what it did, a moment
      case "auto":
        if (b.hidden) return;
        chime();
        return c.ui.say(e.text ?? "", { key: `auto ${Date.now()}`, prio: c.PRIO.you, buttons: [{ label: "Got it", primary: true }] });
      case "auto_did":
        if (b.hidden || on) return;
        return c.ui.say(e.text ?? "", { key: "auto", prio: c.PRIO.normal, ms: 7000 });
      case "loading": return say("One moment, I'm still waking my ears up.", { ms: 3000 });
      case "error": then("bye", bye); return say(`I can't hear you: ${e.text}`);
    }
  });

  // the switch
  let is = { on: false, installed: false };
  void listen<typeof is>("ears:is", (e) => { is = e.payload; c.ui.refreshMenu(); }).then(() => emit("ears:get"));
  c.menu(() => !is.installed ? null : is.on
    ? { label: "Listen for “Hey buddy”", words: "voice microphone ears talk stop listening", on: true, fn: () => void emit("ears:set", { on: false }) }
    : { label: "Listen for “Hey buddy”", words: "voice microphone ears talk start listening", on: false,
        fn: () => { void emit("ears:set", { on: true }); say(`I'm all ears. Say “Hey buddy”, or hold ${keysOf("talk")} and talk. I keep nothing I hear.`, { ms: 8000 }); } });
}
