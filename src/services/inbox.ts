// The buddy's inbox (src-tauri/src/inbox.rs): pages and questions from scripts and agents
// (`deskbud --page/--ask`), and Claude Code permission requests when approvals are on (cc.rs).
//   page → he holds up a red sign until you click "Got it"
//   ask  → your two buttons; the answer goes back to the waiting command
//   perm → Allow / Deny / Answer in terminal; anything but Allow/Deny lets Claude ask in the terminal.
//          When Claude asks you something (AskUserQuestion), its own choices are the buttons.
// While you're away, notify.rs also sends them to your phone and marks them `phone`. A permission
// request marked so is held (not passed to the terminal) until you answer on the phone or come
// back; then it shows here as usual. A tap on the phone arrives as a "cancel" that drops it here.
// One at a time; the rest wait their turn. Right-click shows "Answer: …" if a bubble got covered.
import { PRIO } from "../ui/prio.ts";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { answeredBy, type ClaudeEvent } from "./claude.ts";
import { answeredLine, FOLD_MS } from "../shared/bubble.ts";
import type { Buddy } from "../buddy/buddy";
import type { Overlay } from "../ui/overlay";

/** One of Claude's own questions, and what it can be answered with. */
export interface Question { ask: string; options: { label: string; about?: string }[]; many?: boolean }

/** Answering Claude's questions one by one. */
export class Answers {
  readonly said: string[] = [];
  picked = new Set<number>();
  readonly questions: Question[];
  constructor(questions: Question[]) { this.questions = questions; }
  get now(): Question | undefined { return this.questions[this.said.length]; }
  /** A choice was clicked: on to the next question, or (when several may be picked) on or off. */
  pick(i: number) {
    const q = this.now;
    if (!q?.options[i]) return;
    if (!q.many) this.said.push(q.options[i].label);
    else if (!this.picked.delete(i)) this.picked.add(i);
  }
  /** Those are the ones. False: nothing's picked yet. */
  done(): boolean {
    const q = this.now;
    if (!q || !this.picked.size) return false;
    this.said.push(q.options.filter((_, i) => this.picked.has(i)).map((o) => o.label).join(", "));
    this.picked.clear();
    return true;
  }
  /** What goes back to Claude's hook (cc.rs), once all are answered. */
  get result(): string | undefined {
    return this.now ? undefined : "answers:" + JSON.stringify(Object.fromEntries(this.questions.map((q, i) => [q.ask, this.said[i]])));
  }
}

export interface InboxItem {
  kind: "page" | "ask" | "perm" | "cancel";
  id: string;
  text?: string; from?: string; yes?: string; no?: string;
  tool?: string; detail?: string; preview?: string; cut?: boolean; project?: string; session?: string; agent?: string;
  ts: number;
  /** perm: which call it's about, and the helper that made it (see ClaudeEvent) */
  call?: string; sub?: string;
  /** perm: Claude is asking you something (not for permission) */
  questions?: Question[];
  /** also sent to your phone (you were away) */
  phone?: boolean;
  /** held for the phone, and you've come back: show it, don't hold it again */
  back?: boolean;
}

/** Waiting items in arrival order; the first one is on screen. */
export class InboxQueue {
  items: InboxItem[] = [];
  /** Add a request (or a cancel). True when what should be on screen changed. */
  add(it: InboxItem): boolean {
    if (it.kind === "cancel") return this.done(it.id);
    if (!it.id || this.items.some((x) => x.id === it.id)) return false;
    this.items.push(it);
    return this.items.length === 1;
  }
  /** Answered or taken back. True when it was the one on screen. */
  done(id: string): boolean {
    const i = this.items.findIndex((x) => x.id === id);
    if (i < 0) return false;
    this.items.splice(i, 1);
    return i === 0;
  }
  get head(): InboxItem | undefined { return this.items[0]; }
  /** Permission requests this event shows were answered in Claude Code itself. */
  answered(e: ClaudeEvent): InboxItem[] { return answeredIn(this.items, e); }
  /** Claude sessions with a permission request waiting here (their own "needs you" alert is redundant). */
  permSessions() { return new Set(this.items.filter((x) => x.kind === "perm" && x.session).map((x) => x.session!)); }
}

/** (Two waiting about the very same call: one run answers the older one.) */
function answeredIn(items: InboxItem[], e: ClaudeEvent) {
  const hit = items.filter((x) => x.kind === "perm" && !!x.session && x.session === e.session && answeredBy(x, e));
  return e.event === "tool" ? hit.slice(0, 1) : hit;
}

/**
 * Should a permission request skip the bubble and go straight to the terminal prompt?
 * Yes when you're away (nobody would click it) or already in a terminal or editor (you'll see
 * Claude's own prompt; waiting for the bubble would only delay it).
 */
export function stepAside(p: { idleMs: number; locked: boolean; category: string }) {
  if (p.locked || p.idleMs > 2 * 60_000) return true;
  return (p.category === "terminal" || p.category === "code") && p.idleMs < 15_000;
}

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const short = (s: string, n: number) => (s.length > n ? s.slice(0, n - 1) + "…" : s);

interface Ctx {
  b: Buddy;
  ui: Overlay;
  /** where you are right now (for stepAside) */
  where: () => { idleMs: number; youIdleMs: number; locked: boolean; category: string };
  /** the queue changed (refresh the open menu) */
  changed?: () => void;
  /** a little sound when something arrives */
  chime: () => void;
}

export async function setupInbox(c: Ctx) {
  const q = new InboxQueue();
  // permission requests waiting on your phone while you're away
  const held = new Map<string, InboxItem>();
  // how far you are with Claude's questions, if the bubble gets covered halfway
  const answers = new Map<string, Answers>();
  const answer = (it: InboxItem, a: "yes" | "no" | "dismiss" | `answers:${string}`) => {
    answers.delete(it.id);
    invoke("inbox_answer", { id: it.id, answer: a }).catch(() => {
      // (a page only says it's been read, and a closed bubble answers nothing)
      if (a !== "dismiss" && it.kind !== "page") c.ui.say("That answer didn't get through. Answer where it was asked.", { ms: 6000 });
    });
    next(it.id);
  };
  /** Allow or Deny, from his bubble: it says which, once the answer is really on its way. */
  const decide = (it: InboxItem, yes: boolean) => {
    invoke("inbox_answer", { id: it.id, answer: yes ? "yes" : "no" })
      .then(() => c.ui.fold(yes ? "check" : "x", answeredLine(yes, it.tool, it.detail)),
        () => c.ui.say("That answer didn't get through. Answer in the terminal.", { ms: 6000 }));
    next(it.id, FOLD_MS);
  };
  // its own key, so taking one back never hides some other bubble, and one waiting in line can be dropped
  const key = (id: string) => `!inbox:${id}`;
  const next = (id: string, wait = 400) => { answers.delete(id); c.ui.drop(key(id)); if (q.done(id)) setTimeout(show, wait); c.ui.showWaiting(); c.changed?.(); };
  c.ui.moreWaiting = () => q.items.length - 1; // (the first is said, or in his line of bubbles)

  function show() {
    const it = q.head;
    if (!it) return;
    const from = it.from ? `<small>from ${esc(it.from)}</small><br>` : "";
    if (it.kind === "page") {
      c.chime();

      c.ui.say(`${from}<b>${esc(it.text ?? "")}</b>`, { html: true, ms: 0, key: key(it.id), prio: PRIO.ask, onClose: () => answer(it, "yes"), buttons: [{ label: "Got it", primary: true, fn: () => answer(it, "yes") }] });
    } else if (it.kind === "ask") {
      c.chime();

      c.ui.say(`${from}${esc(it.text ?? "")}`, {
        onClose: () => answer(it, "dismiss"), html: true, ms: 0, key: key(it.id), prio: PRIO.ask,
        buttons: [
          { label: it.yes || "Yes", primary: true, fn: () => answer(it, "yes") },
          { label: it.no || "No", fn: () => answer(it, "no") },
        ],
      });
    } else if (it.kind === "perm") {
      // away, or already looking at Claude: let the terminal prompt appear right away
      if (stepAside(c.where())) {
        if (it.phone && !it.back) { held.set(it.id, it); next(it.id); return; }
        answer(it, "dismiss"); return;
      }
      c.chime();
      const who = it.agent === "codex" ? "Codex" : it.agent === "cursor" ? "Cursor" : "Claude";

      const where = it.project ? ` in <b>${esc(it.project)}</b>` : "";
      if (it.questions?.length) return showQuestion(it, where);
      // the whole command, never cut short: the part that matters is often at the end (… && rm -rf x).
      // Edits add a short old → new snippet. Both scroll if long. Too long even for that: no Allow.
      const detail = it.detail ? `<code class="perm" tabindex="0">${esc(it.detail)}</code>` : "";
      const preview = it.preview ? `<code class="perm perm-diff" tabindex="0">${esc(it.preview)}</code>` : "";
      const cut = it.cut ? `<small class="perm-cut">Too long to show in full. Check it in the terminal.</small>` : "";
      // no button is the highlighted default: allowing should be a choice you read, not a reflex
      const buttons = [
        ...(it.cut ? [] : [{ label: "Allow", answer: "yes" as const, fn: () => decide(it, true) }]),
        { label: "Deny", answer: "no" as const, fn: () => decide(it, false) },
        { label: "In terminal", fn: () => answer(it, "dismiss") },
      ];
      c.ui.say(`${who} wants to use <b>${esc(it.tool ?? "a tool")}</b>${where}${detail}${preview}${cut}`, { tab: `${who} is waiting`, onClose: () => answer(it, "dismiss"), html: true, ms: 0, key: key(it.id), prio: PRIO.ask, buttons });
    }
  }

  /** Claude's own question, with its choices as the buttons. */
  function showQuestion(it: InboxItem, where: string) {
    const a = answers.get(it.id) ?? new Answers(it.questions!);
    answers.set(it.id, a);
    const q = a.now;
    if (!q) return;
    const n = a.questions.length > 1 ? ` <small>${a.said.length + 1} of ${a.questions.length}</small>` : "";
    const about = q.options.filter((o) => o.about).map((o) => `<small class="choice"><b>${esc(o.label)}</b> ${esc(short(o.about!, 110))}</small>`).join("");
    const on = () => { if (a.result) answer(it, a.result as `answers:${string}`); else showQuestion(it, where); };
    c.ui.say(`Claude asks${where}${n}<br><b>${esc(short(q.ask, 400))}</b>${about}`, {
      tab: "Claude asks",
      onClose: () => answer(it, "dismiss"), html: true, ms: 0, key: key(it.id), prio: PRIO.ask,
      buttons: [
        ...q.options.map((o, i) => ({ num: i < 9 ? i + 1 : undefined, label: `${a.picked.has(i) ? "✓ " : ""}${short(o.label, 40)}`, fn: () => { a.pick(i); on(); } })),
        ...(q.many ? [{ label: "Done", primary: true, fn: () => { a.done(); on(); } }] : []),
        { label: "Answer in Claude", fn: () => answer(it, "dismiss") },
      ],
    });
  }

  /** Taken back, or answered somewhere else: down it comes, and the next one follows. */
  const gone = (id: string) => { held.delete(id); next(id); };
  await listen<InboxItem>("inbox", ({ payload }) => {
    if (payload.kind === "cancel") { gone(payload.id); return; }
    if (q.add(payload)) show();
    c.ui.showWaiting();
    c.changed?.();
  });
  // My day and the agents list answer on their own. (From this bubble it has left the line already.)
  await listen<string>("inbox-answered", ({ payload: id }) => gone(id));

  // You answered in Claude Code itself: take the bubble down, and let its hook end ("dismiss" leaves
  // the decision to Claude Code; it also tidies the message on your phone).
  await listen<ClaudeEvent>("claude-event", ({ payload: e }) => {
    for (const it of [...q.answered(e), ...answeredIn([...held.values()], e)]) { held.delete(it.id); answer(it, "dismiss"); }
  });

  // back at the desk: requests held for the phone come here (or go to the terminal, if you're in it)
  setInterval(() => {
    if (!held.size) return;
    const w = c.where();
    // youIdleMs: a keep-alive nudge isn't you coming back
    if (w.locked || w.youIdleMs > 10_000) return;
    for (const it of held.values()) { it.back = true; if (q.add(it)) show(); }
    held.clear();
    c.changed?.();
  }, 2000);

  return {
    /** "Answer: …" in the right-click menu when something is waiting */
    pending: () => q.head ? (q.head.kind === "perm" ? `${q.head.agent === "codex" ? "Codex" : q.head.agent === "cursor" ? "Cursor" : "Claude"} asks: ${q.head.tool ?? "permission"}` : short(q.head.text ?? "", 28)) : "",
    reshow: show,
    permSessions: () => new Set([...q.permSessions(), ...[...held.values()].flatMap((x) => (x.session ? [x.session] : []))]),
  };
}
