//! Phone agent: text or speak to your Telegram bot ("send me the last image I downloaded", a voice
//! note "what's on my screen?") and the PC does it.
//!
//! notify.rs passes each message from your own chat here first (only while "Receive from my phone"
//! is on). Voice notes become text with whisper.cpp on this PC; common asks are matched by rules,
//! instantly; anything else goes to the local text model (textfx.rs's server), which picks one
//! tool, constrained to a JSON schema. Tools are a fixed list: no shell. Anything that changes the
//! PC (open, lock, set the clipboard) asks first, with Allow / Deny buttons.
//!
//! Files: %LOCALAPPDATA%\Deskbud\whisper\bin\whisper-cli.exe (+ DLLs) and whisper\models\ggml-*.bin;
//! FFmpeg (convert.rs finds it) turns Telegram's Opus voice notes into WAV for it.
//! /agent off and /agent on switch it; saved in %LOCALAPPDATA%\Deskbud\agent.json.
//! What it heard, chose and answered goes to %LOCALAPPDATA%\Deskbud\agent\agent.log, and your last
//! 20 voice notes are kept in agent\voice (to tune speech recognition on your real voice).

use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use crate::sync::Mutex;
use std::sync::{mpsc, Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use tauri::AppHandle;

use crate::{notify, win};

pub(super) static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn setup(app: &AppHandle) {
    let _ = APP.set(app.clone());
    super::claude::watch_asks(); // and answers no to any left from before a restart
    // after an update its instructions are new: read them once now, while nobody waits, not on
    // your first message (that took 48 s, 2026-12-14)
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(150));
        if enabled() && notify::linked_chat().is_some() && !win::mic_in_use() && brain::needs_reading() {
            log("reading the agent's new instructions ahead of time");
            brain::prewarm();
        }
        if by_lines() && super::voice::on() && super::aicfg::has(super::aicfg::Feature::Phone) && !win::mic_in_use() && brain::needs_reading_voice() {
            brain::prewarm_voice(true);
        }
    });
}

/// The buddy's window (its middle is on his screen).
pub(super) fn buddy_rect() -> Option<(i32, i32, u32, u32)> {
    use tauri::Manager;
    let w = APP.get()?.get_webview_window("main")?;
    let p = w.outer_position().ok()?;
    let s = w.outer_size().ok()?;
    Some((p.x, p.y, s.width, s.height))
}

// ------------------------------------------------------------------ on / off

fn base_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Deskbud")
}

/// On: plain messages are the agent's, and only replies (or "claude: …") reach a waiting Claude (notify.rs).
pub fn active() -> bool {
    enabled()
}

/// The phone agent switch (Settings → AI; /agent on|off from the phone).
fn enabled() -> bool {
    super::aicfg::has(super::aicfg::Feature::Phone)
}

fn set_enabled(on: bool) {
    if let Some(app) = APP.get() {
        super::aicfg::update(app, &json!({ "phone": on }));
    }
}

// ------------------------------------------------------------------ log and memory

pub(super) fn agent_dir() -> PathBuf {
    base_dir().join("agent")
}

/// One line in agent.log (kept under 2 MB: the old half moves to agent.old.log).
/// What he heard you say and what came of it, word for word, to find out why something went wrong.
/// Never kept unless you make the file voice-words.on next to agent.log yourself; it stays on this PC.
pub(super) fn keep_words(line: &str) {
    use std::io::Write;
    let dir = agent_dir();
    if !dir.join("voice-words.on").exists() {
        return;
    }
    let path = dir.join("voice-words.txt");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 500_000) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {}", chrono_stamp(), super::index::redact(line).replace('\n', " ⏎ "));
    }
}

pub(super) fn log(line: &str) {
    let line = &super::index::redact(line); // keys and passwords never reach the log
    if cfg!(test) {
        return eprintln!("agent: {line}"); // (the log is for what really happened)
    }
    use std::io::Write;
    static LOCK: Mutex<()> = Mutex::new(());
    let _g = LOCK.lock().unwrap();
    let dir = agent_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("agent.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 2_000_000) {
        let _ = std::fs::rename(&path, dir.join("agent.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {}", chrono_stamp(), line.replace('\n', " ⏎ "));
    }
    eprintln!("agent: {line}");
}

/// Keep a voice note (the newest 20) to test speech models on.
fn keep_voice(ogg: &[u8]) -> PathBuf {
    let dir = agent_dir().join("voice");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{}.ogg", chrono_stamp().replace(':', ".")));
    let _ = std::fs::write(&path, ogg);
    let mut all: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "ogg")).collect();
    all.sort();
    while all.len() > 20 {
        let _ = std::fs::remove_file(all.remove(0));
    }
    path
}

/// The last few lines of this chat (15 minutes), so "the second one" or "send that too" make sense.
const MEMORY: Duration = Duration::from_secs(15 * 60);
fn memory() -> &'static Mutex<VecDeque<(Instant, bool, String)>> {
    static M: OnceLock<Mutex<VecDeque<(Instant, bool, String)>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn remember(you: bool, text: &str) {
    let mut m = memory().lock().unwrap();
    m.retain(|(at, _, _)| at.elapsed() < MEMORY);
    m.push_back((Instant::now(), you, text.chars().take(300).collect()));
    while m.len() > 12 {
        m.pop_front();
    }
}

/// The chat so far, for the model: "Them: … / You: …".
/// Only the last few lines, shortened: the model reads ~20 words a second (the 4B; the 9B half
/// that), so all 12 kept lines at 300 characters would add a minute before it writes a word.
fn recent_chat() -> String {
    let m = memory().lock().unwrap();
    let recent: Vec<_> = m.iter().filter(|(at, _, _)| at.elapsed() < MEMORY).collect();
    recent[recent.len().saturating_sub(4)..].iter().map(|(_, you, t)| format!("{}: {}", if *you { "Them" } else { "You" }, t.chars().take(220).collect::<String>())).collect::<Vec<_>>().join("\n")
}

// ------------------------------------------------------------------ entry points (notify.rs)

/// A message from your own chat. true: the agent has it (notify.rs does nothing more).
pub fn on_message(m: &Value) -> bool {
    let text = m["text"].as_str().unwrap_or_default().trim();
    if text == "/start" || text.starts_with("/start ") {
        return false;
    }
    if let Some(arg) = text.strip_prefix("/agent") {
        let arg = arg.trim().to_lowercase();
        let on = match arg.as_str() {
            "off" => false,
            "on" => true,
            _ => {
                reply_to(m, &format!("I'm {}. Send /agent on or /agent off.", if enabled() { "on: I do what you ask on the PC" } else { "off: what you send just shows up on the PC" }));
                return true;
            }
        };
        set_enabled(on);
        if on && !super::aicfg::get().on {
            reply_to(m, "Noted, but AI is switched off on the PC: turn it on in Deskbud's Settings → AI, then I'm ready.");
            return true;
        }
        reply_to(m, if on { "On: tell me what to do on the PC, by text or voice note. Send help to see what I can do." } else { "Off: what you send just shows up on the PC again. /agent on to switch me back." });
        return true;
    }
    if !enabled() {
        if text.starts_with("/sessions") {
            reply_to(m, "That needs the phone assistant: send /agent on first.");
            return true;
        }
        return false;
    }
    if super::sessions::asked(text) {
        super::sessions::show(m);
        return true;
    }
    if text == "/watches" {
        reply_to(m, &watches_text());
        return true;
    }
    if text == "/pc" {
        reply_to(m, super::control::HELP);
        return true;
    }
    if text == "/index" {
        reply_to(m, &super::index::status_line());
        return true;
    }
    // photos, files and music go to the PC as before: only text and voice notes are asks
    if text.is_empty() && !m["voice"].is_object() {
        return false;
    }
    // "cancel": drop what's waiting or still being worked out
    if is_cancel(text) {
        let n = QUEUED.load(Ordering::SeqCst);
        GEN.fetch_add(1, Ordering::SeqCst);
        // a task working on the PC stops before its next step (doer.rs)
        let busy = super::doer::busy();
        super::doer::STOP.store(true, Ordering::SeqCst);
        log("cancel");
        reply_to(m, if busy { "OK, stopping it." } else if n > 0 { "OK, dropped it." } else { "OK. Nothing was in progress." });
        return true;
    }
    // "yes" typed (or "no") to what he just asked, instead of tapping it
    if let Some(act) = yes_or_no(text).and_then(typed_answer) {
        log(&format!("typed answer {text:?}: {}", act.as_ref().map(Act::question).unwrap_or_default()));
        remember(true, text);
        match act {
            Some(a) => { let _ = worker().send(Job::Do(a)); }
            None => reply_to(m, "OK, I left it."),
        }
        return true;
    }
    // a reply to Claude's answer: the same session carries on (claude.rs)
    if super::claude::on_reply(m) {
        log(&format!("reply to Claude: {text:?}"));
        return true;
    }
    // quick ones (pause, lock, screenshot, "2"…) don't wait behind a slow one
    if let Some(p) = quick(text) {
        let m = m.clone();
        let text = text.to_string();
        std::thread::spawn(move || {
            log(&format!("text (instant): {text:?} → {p:?}"));
            remember(true, &text);
            run(&m, &Plan { ask: text.clone(), ..p });
        });
        return true;
    }
    if QUEUED.fetch_add(1, Ordering::SeqCst) > 0 {
        reply_to(m, "Got it. I'll do that as soon as I've finished the one before (send cancel to drop them).");
    }
    let _ = worker().send(Job::Msg(m.clone(), GEN.load(Ordering::SeqCst)));
    true
}

/// Bumped by "cancel": a message queued or thinking before it is dropped.
static GEN: AtomicU64 = AtomicU64::new(0);
/// Messages waiting for, or in, the worker.
static QUEUED: AtomicU64 = AtomicU64::new(0);

fn yes_or_no(text: &str) -> Option<bool> {
    let t: String = text.to_lowercase().replace('’', "'").chars().filter(|c| c.is_alphanumeric() || c.is_whitespace() || *c == '\'').collect();
    match t.trim() {
        "yes" | "y" | "yeah" | "yep" | "yup" | "yes please" | "sure" | "ok" | "okay" | "do it" | "yes do it" | "go ahead" | "allow" | "ok do it" => Some(true),
        "no" | "n" | "nope" | "nah" | "no thanks" | "don't" | "deny" | "leave it" | "no don't" => Some(false),
        _ => None,
    }
}
/// What a typed yes or no answers: the question he asked last, and only when nothing was said since.
/// Some(None): a no to a question that needs nothing done.
fn typed_answer(yes: bool) -> Option<Option<Act>> {
    let last = memory().lock().unwrap().back().filter(|x| !x.1 && x.0.elapsed() < ASK_FOR).map(|x| x.2.clone())?;
    if last.contains(" Options: ") {
        let word = if yes { "yes" } else { "no" };
        return last_options().lock().unwrap().1.iter().find(|a| a.label().to_lowercase().trim_start_matches(|c: char| !c.is_alphanumeric()) == word).cloned().map(Some);
    }
    let mut p = pending().lock().unwrap();
    let id = p.iter().find(|(_, (a, at))| at.elapsed() < ASK_FOR && a.question().chars().take(300).collect::<String>() == last && !matches!(a, Act::ClaudePerm { .. } | Act::DoerPerm { .. })).map(|x| *x.0)?;
    let (act, _) = p.remove(&id)?;
    Some(yes.then_some(act))
}

fn is_cancel(text: &str) -> bool {
    let t: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect();
    matches!(t.trim(), "cancel" | "cancel that" | "cancel it" | "never mind" | "nevermind" | "forget it" | "stop that" | "dont" | "nvm" | "/cancel" | "stop it" | "/stop")
}

/// A message the rules answer without the model, that's safe to run on its own thread right away.
/// Not a pick that means "say this" (that needs the model), nor anything while a list is
/// being worked out (its number would pick from the old one).
fn quick(text: &str) -> Option<Plan> {
    let p = rules(text, has_options())?;
    if p.tool == "pick" {
        let act = last_options().lock().unwrap().1.get(p.count.max(1) as usize - 1).cloned();
        if !matches!(act, Some(Act::SendFile { .. }) | Some(Act::Read { .. }) | Some(Act::Open { .. })) || QUEUED.load(Ordering::SeqCst) > 0 {
            return None;
        }
    }
    Some(p)
}

/// A button tap. true: it was one of ours ("ag:").
pub fn on_callback(q: &Value) -> bool {
    let Some(rest) = q["data"].as_str().and_then(|d| d.strip_prefix("ag:")) else { return false };
    let qid = q["id"].as_str().unwrap_or_default().to_string();
    let answer = |t: &str| {
        let _ = notify::bot_call("answerCallbackQuery", json!({ "callback_query_id": qid, "text": t }), 15);
    };
    // 📸 under an answer or a picture: the screen as it is now
    if let Some(n) = rest.strip_prefix("s:") {
        answer("Looking…");
        log(&format!("tap: see the screen ({n})"));
        let (n, window) = shot_of(n);
        // under a picture: the new one takes its place
        let over = q["message"]["photo"].is_array().then(|| q["message"]["message_id"].as_i64()).flatten();
        std::thread::spawn(move || picture(&Value::Null, n, window, over));
        return true;
    }
    // y: Allow, n: Deny, c: one of several choices, a: allow all (Claude's edits this run)
    let (how, id) = match rest.split_once(':') {
        Some((h @ ("y" | "n" | "c" | "a"), id)) => (h, id.parse::<u64>().unwrap_or(0)),
        _ => {
            answer("");
            return true;
        }
    };
    let chat = notify::linked_chat().unwrap_or(0);
    let msg = q["message"]["message_id"].clone();
    let edit = |t: &str| {
        let _ = notify::bot_call("editMessageText", json!({ "chat_id": chat, "message_id": msg, "text": t }), 15);
    };
    let pending = {
        let mut p = pending().lock().unwrap();
        p.retain(|_, (_, at)| at.elapsed() < ASK_FOR);
        let got = p.remove(&id);
        // a choice made: its other buttons go too
        if let (Some((_, _)), "c") = (&got, how) {
            let group = id / 100;
            p.retain(|k, _| k / 100 != group);
        }
        got
    };
    let Some((act, _)) = pending else {
        answer("Too late: ask me again");
        edit("⌛ This one ran out. Ask me again.");
        return true;
    };
    log(&format!("tap {how}: {}", act.question()));
    match how {
        "n" => {
            if let Act::ClaudePerm { id, .. } = &act {
                super::claude::answer(id, "no");
            }
            if let Act::DoerPerm { id, .. } = &act {
                super::doer::answer(*id, false);
            }
            answer("Left alone");
            edit(&format!("❌ {}: no", act.question()));
        }
        "a" => {
            let done = match &act {
                Act::ClaudePerm { id, .. } => super::claude::answer(id, "all"),
                a => a.run(),
            };
            answer("Doing it");
            edit(&format!("✅ {}\n{done}", act.question()));
        }
        "c" => {
            answer("");
            // (a picture keeps its buttons: there's no text to change)
            if !matches!(act, Act::Press { .. }) {
                edit(&format!("👉 {}", act.label()));
            }
            let _ = worker().send(Job::Do(act));
        }
        _ => {
            answer("Doing it");
            let done = act.run();
            log(&format!("→ {done}"));
            edit(&format!("✅ {}\n{done}", act.question()));
        }
    }
    true
}

// ------------------------------------------------------------------ the worker

enum Job {
    /// a message, and GEN when it came (a "cancel" since drops it)
    Msg(Value, u64),
    /// a button you picked ("which note?")
    Do(Act),
    /// something that uses the PC's screen, in its turn (GEN: a "cancel" since drops it)
    Turn(Box<dyn FnOnce() + Send>, u64),
}

/// Do this on the PC after what's being done there now.
pub(super) fn in_turn(f: Box<dyn FnOnce() + Send>) {
    if cfg!(test) {
        return f();
    }
    QUEUED.fetch_add(1, Ordering::SeqCst);
    let _ = worker().send(Job::Turn(f, GEN.load(Ordering::SeqCst)));
}

fn worker() -> &'static mpsc::Sender<Job> {
    static TX: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            for j in rx {
                match j {
                    Job::Msg(m, gen) => {
                        if gen == GEN.load(Ordering::SeqCst) {
                            handle(&m, gen);
                        } else {
                            log("dropped (cancelled)");
                        }
                        QUEUED.fetch_sub(1, Ordering::SeqCst);
                    }
                    Job::Turn(f, gen) => {
                        if gen == GEN.load(Ordering::SeqCst) {
                            let _typing = Typing::start();
                            f();
                        } else {
                            log("dropped (cancelled)");
                        }
                        QUEUED.fetch_sub(1, Ordering::SeqCst);
                    }
                    Job::Do(act) => {
                        let _typing = Typing::start();
                        let done = act.run();
                        if !done.is_empty() {
                            reply_to(&Value::Null, &done);
                        }
                    }
                }
            }
        });
        tx
    })
}

fn handle(m: &Value, gen: u64) {
    super::index::yield_now(); // its models give the memory back to this one
    let typing = Typing::start();
    let mut text = m["text"].as_str().unwrap_or_default().trim().to_string();
    // the model loads while whisper listens or the rules look (most voice asks need it, and the
    // next message may): starting it costs ~5 s (4B) to ~15 s (9B), so not waiting on that later
    if !super::mind::on() {
        brain::prewarm();
    }
    if let Some(id) = m["voice"]["file_id"].as_str() {
        let t0 = Instant::now();
        let heard = notify::bot_file(id).and_then(|b| {
            let kept = keep_voice(&b);
            log(&format!("voice note {} ({} KB, {} s)", kept.file_name().unwrap_or_default().to_string_lossy(), b.len() / 1000, m["voice"]["duration"]));
            transcribe(&b)
        });
        match heard {
            Ok(t) if t.trim().is_empty() => {
                log("heard nothing");
                return reply_to(m, "🎙 I couldn't hear any words in that. Try again a bit closer to the mic?");
            }
            Ok(t) => {
                log(&format!("heard in {:.1} s: {t:?}", t0.elapsed().as_secs_f32()));
                reply_to(m, &format!("🎙 “{}”", t.trim()));
                text = t.trim().to_string();
            }
            Err(e) => {
                log(&format!("voice failed: {e}"));
                return reply_to(m, &format!("🎙 I couldn't listen to that: {e}"));
            }
        }
    } else {
        log(&format!("text: {text:?}"));
    }
    // an answer to what Deskbud Mind asked you
    if !is_cancel(&text) && mind_answer(m, &text) {
        return;
    }
    // "when my call ends, …": for later, so nothing in it is done now (auto.rs). Being told once is a
    // watch's (watch.rs)
    if !LATER_ASKED.take() && !text.starts_with('/') && !super::claude::conversing() {
        let watch = rules(&text, false).is_some_and(|p| p.tool == "watch");
        if !(watch && super::auto::only_tells(&text)) {
            let (m2, now) = (m.clone(), text.clone());
            let now = Box::new(move || {
                LATER_ASKED.set(true);
                handle(&json!({ "text": now, "message_id": m2["message_id"] }), gen);
                LATER_ASKED.set(false);
                super::tasks::Did::Done(String::new())
            });
            if let Some(d) = super::auto::hear(&text, true, now) {
                remember(true, &text);
                if let Some(t) = phone_did(m, d).filter(|t| !t.is_empty()) {
                    remember(false, &t);
                    reply_to(m, &t);
                }
                return;
            }
        }
    }
    // files by name, a spreadsheet question, a plugged-in tool (toolbox.rs)
    if !text.starts_with('/') && !super::claude::conversing() && to_type(&text).is_none() {
        if let Some(t) = super::toolbox::hear(&text, true).and_then(|d| phone_did(m, d)) {
            remember(true, &text);
            if !t.is_empty() {
                remember(false, &t);
                reply_done(m, &t);
            }
            return;
        }
    }
    // "…and send me a screenshot": first that, then the picture
    if let Some((first, shot)) = then_shot(&text) {
        log(&format!("first {first:?}, then a screenshot"));
        remember(true, &text);
        SHOT_NEXT.set(true); // (no "See it": the picture is on its way)
        handle(&json!({ "text": first, "message_id": m["message_id"] }), gen);
        SHOT_NEXT.set(false);
        if gen == GEN.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(3500)); // what it opened, loaded
            screenshot(m, shot.count, &shot.text);
        }
        return;
    }
    // (also in the middle of a talk with Claude Code, or when he's just asked what it should do)
    let app = claude_app(&text);
    if app {
        super::claude::never_mind();
    }
    if app || !super::claude::conversing() {
        if let Some(t) = tabs_of(&text) {
            remember(true, &text);
            return reply_to(m, &t);
        }
        if let Some((what, screen)) = Some(()).filter(|_| rules(&text, has_options()).is_none()).and_then(|_| opens(&text)) {
            log("open: by the rules");
            remember(true, &text);
            return open_now(m, what, screen);
        }
    }
    let plan = match rules(&text, has_options()) {
        Some(p) => {
            log(&format!("rules → {p:?}"));
            p
        }
        // talking with Claude: what nothing else recognised is for it, not the model (claude.rs)
        None if super::claude::conversing() => {
            log("→ Claude (follow-up)");
            remember(true, &text);
            let (m, text) = (m.clone(), text.clone());
            std::thread::spawn(move || super::claude::follow_up(&m, &text));
            return;
        }
        // Deskbud Mind first, always; the big model for what it isn't sure of
        None if mind_turn(m, &text, gen) => return,
        None => match plan_with_model(&text, false) {
            // Deskbud Mind couldn't place it, so this is a guess: what changes something is asked first
            Ok(p) if super::mind::on() && gen == GEN.load(Ordering::SeqCst) && changes(&p, &text).is_some() => {
                remember(true, &text);
                return ask_guess(m, p, &text);
            }
            Ok(p) => p,
            Err(e) => {
                log(&format!("model failed: {e}"));
                return reply_to(m, &format!("Sorry, I couldn't work that out ({e}). Try saying it another way, or send help."));
            }
        },
    };
    if gen != GEN.load(Ordering::SeqCst) {
        return log("dropped after thinking (cancelled)");
    }
    remember(true, &text);
    let plan = Plan { ask: text.clone(), ..plan };
    run(m, &plan);
    drop(typing);
}

/// "typing…" in the chat while the model thinks (Telegram shows it for 5 s each time).
struct Typing(Arc<AtomicBool>);
impl Typing {
    fn start() -> Typing {
        let on = Arc::new(AtomicBool::new(true));
        let flag = on.clone();
        std::thread::spawn(move || {
            let chat = notify::linked_chat().unwrap_or(0);
            while flag.load(Ordering::SeqCst) {
                let _ = notify::bot_call("sendChatAction", json!({ "chat_id": chat, "action": "typing" }), 10);
                for _ in 0..45 {
                    if !flag.load(Ordering::SeqCst) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        Typing(on)
    }
}
impl Drop for Typing {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// He just did something on the PC: with a button to see what it looks like now ("opened?").
fn reply_done(m: &Value, text: &str) {
    if text.is_empty() {
        return;
    }
    *DID.lock().unwrap() = Some(Instant::now());
    reply_with(m, text, done_buttons());
}
thread_local! {
    /// "Now", you said, to "now, or when…?"
    static LATER_ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A picture of the screen follows this order anyway.
    static SHOT_NEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn done_buttons() -> Option<Value> {
    (!SHOT_NEXT.get()).then(|| json!({ "inline_keyboard": [[see_button()]] }))
}
static DID: Mutex<Option<Instant>> = Mutex::new(None);
fn see_button() -> Value {
    json!({ "text": "📸 See it", "callback_data": "ag:s:0" })
}
fn did_lately() -> bool {
    DID.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(5 * 60))
}

/// A message in your chat, as a reply to `m` (Value::Null: not a reply).
fn reply_to(m: &Value, text: &str) {
    reply_with(m, text, None)
}
fn reply_with(m: &Value, text: &str, buttons: Option<Value>) {
    let chat = notify::linked_chat().unwrap_or(0);
    let text: String = text.chars().take(4000).collect();
    // a note's text (passwords, say) stays out of the log and the model's memory
    let short: String = if text.starts_with("📝 ") { text.lines().next().unwrap_or("").to_string() + " (text not logged)" } else { text.clone() };
    log(&format!("→ {}", short.chars().take(300).collect::<String>()));
    if !text.starts_with("📝 ") {
        remember(false, &text);
    }
    let mut body = json!({ "chat_id": chat, "text": text, "link_preview_options": { "is_disabled": true } });
    if let Some(b) = buttons {
        body["reply_markup"] = b;
    }
    if !m["message_id"].is_null() {
        body["reply_parameters"] = json!({ "message_id": m["message_id"], "allow_sending_without_reply": true });
    }
    if let Err(e) = notify::bot_call("sendMessage", body, 20) {
        log(&format!("send failed: {e}"));
    }
}

/// "Which one?": a numbered button per choice (6 at a time, then More…); tapping one runs it, and
/// "2" or "the second one" picks it too.
fn choose(m: &Value, question: &str, acts: Vec<Act>) {
    set_options(&acts);
    let list: Vec<String> = acts.iter().enumerate().take(12).map(|(i, a)| format!("{}. {}", i + 1, a.label())).collect();
    // (a long message in the question leaves room for the choices: a typed "yes" is looked up there)
    let q: String = question.chars().take(200).collect();
    remember(false, &format!("{q} Options: {}", list.join("; ")));
    show_page(m, question, acts, 0);
}

const PAGE: usize = 6;

fn show_page(m: &Value, question: &str, all: Vec<Act>, start: usize) {
    let group = next_id() / 100;
    let end = (start + PAGE).min(all.len());
    let mut rows = Vec::new();
    {
        let mut p = pending().lock().unwrap();
        for (i, a) in all[start..end].iter().enumerate() {
            let id = group * 100 + i as u64;
            let label: String = format!("{}. {}", start + i + 1, a.label()).chars().take(60).collect();
            rows.push(json!([{ "text": label, "callback_data": format!("ag:c:{id}") }]));
            p.insert(id, (a.clone(), Instant::now()));
        }
        if end < all.len() {
            let id = group * 100 + 99;
            rows.push(json!([{ "text": format!("More… ({} more)", all.len() - end), "callback_data": format!("ag:c:{id}") }]));
            p.insert(id, (Act::More { question: question.to_string(), all: all.clone(), start: end }, Instant::now()));
        }
    }
    log(&format!("→ {question} ({}–{} of {})", start + 1, end, all.len()));
    // pictures to choose from: one message with a numbered sheet of them, the question and the buttons
    let pics: Vec<(usize, Option<PathBuf>)> = all[start..end]
        .iter()
        .enumerate()
        .map(|(i, a)| (start + i + 1, match a { Act::SendFile { path, .. } if is_picture(path) => Some(path.clone()), _ => None }))
        .collect();
    if pics.iter().filter(|p| p.1.is_some()).count() * 2 >= pics.len() && question.chars().count() <= 1000 {
        if let Some(jpg) = contact_sheet(&pics) {
            let mut extra = vec![("caption", question.to_string()), ("reply_markup", json!({ "inline_keyboard": rows }).to_string())];
            if !m["message_id"].is_null() {
                extra.push(("reply_parameters", json!({ "message_id": m["message_id"], "allow_sending_without_reply": true }).to_string()));
            }
            match notify::bot_upload("sendPhoto", "photo", "choices.jpg", &jpg, &extra) {
                Ok(_) => return,
                Err(e) => log(&format!("contact sheet failed ({e}); sending text")),
            }
        }
    }
    let chat = notify::linked_chat().unwrap_or(0);
    let mut body = json!({ "chat_id": chat, "text": question, "reply_markup": { "inline_keyboard": rows } });
    if !m["message_id"].is_null() {
        body["reply_parameters"] = json!({ "message_id": m["message_id"], "allow_sending_without_reply": true });
    }
    if let Err(e) = notify::bot_call("sendMessage", body, 20) {
        log(&format!("send failed: {e}"));
        // you never saw it: a "yes" or "2" typed next isn't about this
        pending().lock().unwrap().retain(|k, _| k / 100 != group);
        set_options(&[]);
    }
}

// ---- picture previews

fn is_picture(p: &Path) -> bool {
    p.extension().is_some_and(|x| ["png", "jpg", "jpeg", "webp", "bmp", "gif"].contains(&x.to_string_lossy().to_lowercase().as_str()))
}

/// 3×5 dot digits, for the numbers on the sheet (no font to load).
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// A number in a dark badge at (x, y), top left of a tile.
fn badge(img: &mut image::RgbImage, n: usize, x: u32, y: u32) {
    const DOT: u32 = 7;
    let digits: Vec<usize> = n.to_string().bytes().map(|b| (b - b'0') as usize).collect();
    let (w, h) = (digits.len() as u32 * 4 * DOT + DOT * 3, 5 * DOT + DOT * 4);
    for yy in y..(y + h).min(img.height()) {
        for xx in x..(x + w).min(img.width()) {
            img.put_pixel(xx, yy, image::Rgb([20, 20, 24]));
        }
    }
    for (k, d) in digits.iter().enumerate() {
        for (row, bits) in DIGITS[*d].iter().enumerate() {
            for col in 0..3u32 {
                if bits >> (2 - col) & 1 == 1 {
                    let (px, py) = (x + 2 * DOT + k as u32 * 4 * DOT + col * DOT, y + 2 * DOT + row as u32 * DOT);
                    for yy in py..(py + DOT).min(img.height()) {
                        for xx in px..(px + DOT).min(img.width()) {
                            img.put_pixel(xx, yy, image::Rgb([255, 255, 255]));
                        }
                    }
                }
            }
        }
    }
}

/// The choices on one page as a numbered grid of thumbnails (3 across), JPEG. A choice that
/// isn't a picture (or can't be opened) is a grey tile with just its number.
fn contact_sheet(items: &[(usize, Option<PathBuf>)]) -> Option<Vec<u8>> {
    const TILE: u32 = 420;
    const GAP: u32 = 8;
    let cols = items.len().clamp(1, 3) as u32;
    let rows = (items.len() as u32).div_ceil(cols);
    let mut sheet = image::RgbImage::from_pixel(cols * TILE + (cols + 1) * GAP, rows * TILE + (rows + 1) * GAP, image::Rgb([255, 255, 255]));
    let mut drawn = 0;
    for (i, (n, path)) in items.iter().enumerate() {
        let (x0, y0) = (GAP + (i as u32 % cols) * (TILE + GAP), GAP + (i as u32 / cols) * (TILE + GAP));
        image::imageops::replace(&mut sheet, &image::RgbImage::from_pixel(TILE, TILE, image::Rgb([42, 42, 48])), x0 as i64, y0 as i64);
        if let Some(t) = path.as_ref().and_then(|p| crate::convert::open_upright(p).ok()).map(|im| im.thumbnail(TILE, TILE).to_rgb8()) {
            let (dx, dy) = ((TILE - t.width()) / 2, (TILE - t.height()) / 2);
            image::imageops::replace(&mut sheet, &t, (x0 + dx) as i64, (y0 + dy) as i64);
            drawn += 1;
        }
        badge(&mut sheet, *n, x0 + 6, y0 + 6);
    }
    if drawn == 0 {
        return None;
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 84).encode_image(&sheet).ok()?;
    Some(out)
}

// ------------------------------------------------------------------ what to do

#[derive(Debug, Clone, PartialEq, Default)]
struct Plan {
    tool: String,
    folder: String,
    kind: String,
    name: String,
    count: u32,
    text: String,
    say: String,
    /// files from when: today, yesterday, this_week, last_week, this_month, last_month, older, any
    when: String,
    /// "ask": answers you can tap
    options: Vec<String>,
    /// what you sent, as you sent it
    ask: String,
}

const TOOLS: &[&str] = &["find", "search", "watch", "list", "pick", "ask", "read_text", "screenshot", "status", "clipboard_get", "clipboard_set", "open", "media", "mic", "brightness", "lock", "note", "control", "claude", "pc", "reply", "help"];
const FOLDERS: &[&str] = &["downloads", "screenshots", "pictures", "documents", "desktop", "any"];
const KIND_NAMES: &[&str] = &["image", "video", "pdf", "document", "audio", "archive", "any"];
const WHENS: &[&str] = &["any", "today", "yesterday", "this_week", "last_week", "this_month", "last_month", "older"];
const MEDIA: &[&str] = &["play_pause", "next", "previous", "mute", "volume_up", "volume_down"];

impl Plan {
    fn new(tool: &str) -> Plan {
        Plan { tool: tool.into(), folder: "any".into(), kind: "any".into(), when: "any".into(), count: 1, ..Default::default() }
    }
    fn files(folder: &str, kind: &str, count: u32) -> Plan {
        Plan { folder: folder.into(), kind: kind.into(), count, ..Plan::new("find") }
    }
    fn with_text(tool: &str, text: &str) -> Plan {
        Plan { text: text.into(), ..Plan::new(tool) }
    }
    /// The model's answer, checked: unknown values fall back to safe ones.
    fn from_model(v: &Value) -> Option<Plan> {
        let s = |k: &str| v[k].as_str().unwrap_or_default().trim().to_string();
        let tool = s("tool");
        if !TOOLS.contains(&tool.as_str()) || tool == "pick" {
            return None;
        }
        let pick = |k: &str, allowed: &[&str]| {
            let x = s(k);
            if allowed.contains(&x.as_str()) { x } else { "any".to_string() }
        };
        Some(Plan {
            tool: tool.clone(),
            folder: pick("folder", FOLDERS),
            kind: pick("kind", KIND_NAMES),
            name: s("name"),
            // left out: brightness and watch decide for themselves (0), a list shows 10
            count: v["count"].as_u64().unwrap_or(match tool.as_str() {
                "brightness" | "watch" => 0,
                "list" => 10,
                _ => 1,
            }).min(100) as u32,
            text: s("text"),
            say: s("say"),
            when: pick("when", WHENS),
            options: v["options"].as_array().map(|a| a.iter().filter_map(|o| o.as_str()).map(|o| o.trim().chars().take(60).collect::<String>()).filter(|o| !o.is_empty()).take(5).collect()).unwrap_or_default(),
            ask: String::new(),
        })
    }
}

impl Plan {
    /// The line the model wrote for something said aloud ("find invoice pdf yesterday").
    fn from_line(line: &str) -> Option<Plan> {
        let line = line.trim().lines().next()?.trim();
        let (tool, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        // Deskbud Mind falls back on the way it was taught to answer: "open | app=Notepad"
        let plain: String;
        let rest = if rest.starts_with('|') {
            plain = super::mind::parse(line).1.into_iter().map(|(_, v)| v).collect::<Vec<_>>().join(" ");
            plain.trim()
        } else {
            rest
        };
        if !VOICE_TOOLS.contains(&tool) {
            return None;
        }
        Some(match tool {
            "brightness" => Plan { count: rest.parse::<u32>().ok()?.min(100), ..Plan::new(tool) },
            "clipboard" => Plan::new("clipboard_get"),
            "reply" | "ask" => Plan { say: rest.into(), ..Plan::new(tool) },
            "find" => {
                let mut p = Plan::new(tool);
                let mut name: Vec<&str> = Vec::new();
                let mut rest = format!(" {rest} ");
                for (said, is) in [(" last week ", " last_week "), (" this week ", " this_week "), (" last month ", " last_month "), (" this month ", " this_month ")] {
                    rest = rest.replace(said, is);
                }
                let rest = rest; // (the words below are cut from it)
                for w in rest.split_whitespace() {
                    let l = match w.to_lowercase().as_str() {
                        "zip" | "zips" => "archive".to_string(),
                        "photo" | "photos" | "picture" | "images" => "image".to_string(),
                        "videos" => "video".to_string(),
                        "pdfs" => "pdf".to_string(),
                        "song" | "songs" => "audio".to_string(),
                        l => l.to_string(),
                    };
                    match l.as_str() {
                        "any" => {}
                        x if p.kind == "any" && KIND_NAMES.contains(&x) => p.kind = l,
                        x if p.folder == "any" && FOLDERS.contains(&x) => p.folder = l,
                        x if p.when == "any" && WHENS.contains(&x) => p.when = l,
                        x if p.count == 1 && x.parse::<u32>().is_ok_and(|n| (2..=10).contains(&n)) => p.count = x.parse().unwrap_or(1),
                        _ => name.push(w),
                    }
                }
                p.name = name.join(" ");
                p
            }
            _ => Plan::with_text(tool, rest),
        })
    }
}

/// "Tell me when VS Code says build succeeded", "let me know when “Uploading” disappears in
/// Chrome": a window showing some words, or stopping. `raw` keeps quotes; `t` is the cleaned text.
fn screen_rule(raw: &str, t: &str) -> Option<Plan> {
    let asks = ["tell me", "let me", "ping me", "message me", "notify me", "alert me", "text me", "inform me", "keep an eye", "watch for", "watch if", "watch when"].iter().any(|w| t.contains(w)) || t.starts_with("when ") || t.starts_with("if ");
    if !asks {
        return None;
    }
    const GONE: &[&str] = &[" goes away", " disappears", " is gone", " stops showing", " no longer shows", " no longer says", " vanishes"];
    const SHOW: &[&str] = &[" shows up", " pops up", " comes up", " appears", " shows", " says", " displays", " reads"];
    // the part after "when" / "if" / "once"
    let clause = [" when ", " if ", " once "].iter().filter_map(|k| raw.find(k).map(|i| &raw[i + k.len()..])).next()
        .or_else(|| ["when ", "if "].iter().find_map(|k| raw.strip_prefix(k)))?
        .trim().trim_end_matches(['.', '!', '?']).trim();
    let quoted = raw.split(['"', '“', '”']).nth(1).map(str::trim).filter(|q| !q.is_empty()).map(|q| format!("\"{q}\""));
    let gone = GONE.iter().any(|v| clause.contains(v));
    let verb = (if gone { GONE } else { SHOW }).iter().filter_map(|v| clause.find(v).map(|i| (i, *v))).min_by_key(|(i, v)| (*i, std::cmp::Reverse(v.len())))?;
    let (left, right) = (clause[..verb.0].trim(), clause[verb.0 + verb.1.len()..].trim());
    let tidy = |s: &str| -> String {
        let mut s = s.trim().trim_matches(['"', '“', '”', '\'', ',']).trim().to_string();
        for p in ["the ", "my ", "on ", "in ", "from "] {
            if let Some(r) = s.strip_prefix(p) {
                s = r.to_string();
            }
        }
        for p in [" window", " app", " screen"] {
            if let Some(r) = s.strip_suffix(p) {
                s = r.to_string();
            }
        }
        s.trim().to_string()
    };
    // "X shows Y" (window first), or "Y appears in X" (words first)
    let (win, words) = if right.is_empty() || right.starts_with("in ") || right.starts_with("on ") || right.starts_with("from ") {
        (tidy(right), quoted.clone().unwrap_or_else(|| tidy(left)))
    } else {
        (tidy(left), quoted.clone().unwrap_or_else(|| tidy(right)))
    };
    if words.trim_matches('"').trim().is_empty() || win.split_whitespace().count() > 4 {
        return None;
    }
    Some(Plan { name: format!("{win} > {words}"), ..Plan::with_text("watch", if gone { "screen_gone" } else { "screen" }) })
}

/// "Tell me when the charger is unplugged", "let me know when the download finishes": the common
/// watches, without the model (it may not even fit in memory while you're at the PC).
fn watch_rule(t: &str) -> Option<Plan> {
    let asks = ["tell me", "let me", "ping me", "message me", "notify me", "alert me", "inform me", "warn me", "text me", "remind me", "update me", "keep me posted", "let know", "watch for", "watch if", "watch when", "keep an eye"].iter().any(|w| t.contains(w))
        || t.starts_with("when ")
        || t.starts_with("if ");
    if !asks {
        return None;
    }
    let has = |ws: &[&str]| ws.iter().any(|w| t.contains(w));
    let number = t.split_whitespace().filter_map(|w| w.trim_end_matches('%').parse::<u32>().ok()).find(|n| (1..=100).contains(n)).unwrap_or(0);
    let w = |what: &str| Some(Plan { text: what.into(), count: number, ..Plan::new("watch") });
    if has(&["unplug", "plugged out", "charger is removed", "charger gets removed", "charger is pulled", "taken off charge", "off the charger", "stops charging"]) {
        return w("unplugged");
    }
    if has(&["plugged in", "plug in", "plugs in", "charger is connected", "charger gets connected", "starts charging", "put on charge"]) {
        return w("plugged_in");
    }
    if has(&["battery"]) && has(&["low", "below", "under", "drops", "goes down", "falls", "dying"]) {
        return w("battery_low");
    }
    if has(&["fully charged", "full charge", "charged", "battery is full", "battery reaches", "battery hits", "battery gets to"]) {
        return w("charged");
    }
    if has(&["anyone", "someone", "somebody", "any one", "some one"]) && has(&["use", "uses", "using", "touch", "open", "unlock", "log in", "login"]) {
        return w("activity");
    }
    if has(&["call", "meeting"]) && has(&["end", "over", "finish", "done"]) {
        return w("call_ends");
    }
    if has(&["download"]) && has(&["finish", "done", "complete", "over"]) {
        let kind = if has(&["zip", "archive", "rar"]) {
            "archive"
        } else if has(&["pdf"]) {
            "pdf"
        } else if has(&["video", "movie", "mp4"]) {
            "video"
        } else if has(&["image", "photo", "picture"]) {
            "image"
        } else {
            "any"
        };
        return Some(Plan { text: "download".into(), kind: kind.into(), ..Plan::new("watch") });
    }
    if has(&["build", "render", "export", "install", "update", "compile", "upload"]) && has(&["finish", "done", "complete", "over", "ends"]) {
        return w("cpu_idle");
    }
    None
}

/// Things you'll ask most, answered without the model (it takes 5-20 s on the CPU).
/// "2", "the second one", "send 3", "first": an option from the last "which one?" (1-based).
fn ordinal(text: &str) -> Option<u32> {
    let t: String = text.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c.is_whitespace() { c } else { ' ' }).collect();
    const SKIP: &[&str] = &["the", "one", "send", "me", "no", "number", "pls", "please", "plz", "that", "option", "it", "s", "is", "its", "file", "note", "this", "open", "read", "show"];
    let w: Vec<&str> = t.split_whitespace().filter(|w| !SKIP.contains(w)).collect();
    let [x] = w.as_slice() else { return None };
    let n = match *x {
        "first" | "1st" => 1,
        "second" | "2nd" => 2,
        "third" | "3rd" => 3,
        "fourth" | "4th" => 4,
        "fifth" | "5th" => 5,
        "sixth" | "6th" => 6,
        x => x.parse::<u32>().ok()?,
    };
    (1..=30).contains(&n).then_some(n)
}

/// "Send me a screenshot", "sent me screenshot of screen 2", "ss of brave": a picture of the screen,
/// however it's typed. count: which screen (0: all), text: which window. None: it's about files
/// ("latest 3 screenshots"), a watch, or something more.
fn wants_shot(words: &[&str]) -> Option<Plan> {
    let mut rest: Vec<&str> = Vec::new();
    let mut shot = false;
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        let next = words.get(i + 1).copied().unwrap_or("");
        // ("screenshot", "screnshot", "screenshoot", but not "screenshots")
        if w == "ss" || (8..=12).contains(&w.len()) && w.starts_with('s') && !w.ends_with('s') && super::doer::lev(w, "screenshot") <= 2 {
            shot = true;
        } else if ["screen", "scren", "sreen"].contains(&w) && ["shot", "short", "grab", "capture", "shoot"].contains(&next) {
            shot = true;
            i += 1;
        } else {
            rest.push(w);
        }
        i += 1;
    }
    if !shot || words.len() > 14 {
        return None;
    }
    const PLAIN: &[&str] = &[
        "send", "sent", "sen", "sned", "take", "give", "get", "show", "share", "grab", "capture", "click", "make", "do", "want", "need", "i", "me", "my", "us", "a", "an", "the", "of", "on", "in", "from", "for", "to", "it", "its", "this", "that", "and",
        "can", "could", "would", "will", "you", "u", "please", "pls", "plz", "no", "not", "just", "only", "now", "right", "again", "another", "one", "more", "new", "fresh", "full", "whole", "entire", "current", "currently", "here", "see", "also", "hey", "buddy", "ok", "okay", "yes",
        "screen", "screens", "display", "monitor", "monitors", "desktop", "pc", "computer", "laptop", "tab", "page", "window", "app", "front", "active", "open", "opened", "what", "s", "is", "there", "quick", "back", "both", "all", "everything", "but", "asked", "told", "said", "meant", "mean", "still", "first", "then",
    ];
    // "screen 2", "second screen", "monitor two"
    let nth = |w: &str| ["1", "2", "3", "4"].iter().position(|x| *x == w).or_else(|| ["first", "second", "third", "fourth"].iter().position(|x| *x == w)).or_else(|| ["1st", "2nd", "3rd", "4th"].iter().position(|x| *x == w)).or_else(|| ["one", "two", "three", "four"].iter().position(|x| *x == w));
    let is_screen = |w: &str| ["screen", "display", "monitor"].contains(&w);
    let mut count = 0;
    let mut left: Vec<&str> = Vec::new();
    for (i, w) in rest.iter().enumerate() {
        let near = i > 0 && is_screen(rest[i - 1]) || rest.get(i + 1).is_some_and(|x| is_screen(x));
        match nth(w).filter(|_| near) {
            Some(n) => count = n as u32 + 1,
            None if PLAIN.contains(w) => {}
            None => left.push(w),
        }
    }
    // a window by its name; a word that's no window's makes it something else
    if left.is_empty() {
        return Some(Plan { count, ..Plan::new("screenshot") });
    }
    (left.len() <= 3 && !cfg!(test) && window_called(&left.join(" ")).is_some()).then(|| Plan { count: 0, ..Plan::with_text("screenshot", &left.join(" ")) })
}
/// "Open gmail on brave and send me a screenshot": what to do first, and the picture after it.
fn then_shot(text: &str) -> Option<(String, Plan)> {
    let low = text.to_lowercase();
    if low.len() != text.len() {
        return None; // (letters that change size: the places below would be wrong)
    }
    let (at, len) = [" and then ", " and ", " then ", ", "].iter().filter_map(|j| low.rfind(j).map(|i| (i, j.len()))).max_by_key(|x| x.0 + x.1)?;
    let clean = |t: &str| -> Vec<String> { t.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().map(String::from).collect() };
    let tail = clean(&low[at + len..]);
    let shot = wants_shot(&tail.iter().map(String::as_str).collect::<Vec<_>>())?;
    let mut head = text[..at].trim();
    for j in [" and", " then", ","] {
        head = head.strip_suffix(j).unwrap_or(head).trim();
    }
    // ("no, send me a screenshot" is only that; "tell me when… and send a screenshot" is one watch)
    let h = clean(head);
    (h.len() >= 2 && !super::orders::only_forbids(head) && rules(head, false).is_none_or(|p| p.tool != "watch" && p.tool != "claude")).then(|| (head.to_string(), shot))
}

/// "What tabs are open in Brave?": read off the browser, no model. None: it asks something else.
fn tabs_of(text: &str) -> Option<String> {
    let t = super::callname::plain(text);
    if !t.split(' ').any(|w| w == "tabs") {
        return None;
    }
    let all: Vec<_> = super::control::app_windows().into_iter().filter(|w| !w.remote && super::voice::is_it("", &w.app, &w.exe)).collect();
    let named = all.iter().map(|w| super::callname::plain(&w.app)).find(|a| format!(" {t} ").contains(&format!(" {a} ")));
    let rest = named.as_ref().map_or(t.clone(), |a| t.replace(a.as_str(), "browser"));
    if super::look::lists(&rest) != Some(super::look::List::Tabs) {
        return None;
    }
    if all.is_empty() {
        return Some("There's no browser open.".into());
    }
    let mut out = String::new();
    for w in all.iter().filter(|w| named.as_ref().is_none_or(|a| super::callname::plain(&w.app) == *a)) {
        let tabs = super::doer::ui::browser_tabs(w.hwnd);
        if !tabs.is_empty() {
            out += &format!("{}{} · {} tab{}\n", if out.is_empty() { "" } else { "\n" }, w.app, tabs.len(), if tabs.len() == 1 { "" } else { "s" });
            for n in tabs.iter().take(20) {
                out += &format!("• {}\n", super::mind::short(n));
            }
            if tabs.len() > 20 {
                out += &format!("…and {} more\n", tabs.len() - 20);
            }
        }
    }
    Some(if out.is_empty() { "I couldn't read the tabs just now. Send screenshot to see it.".into() } else { out.trim_end().to_string() })
}

/// "…on screen 2", "in screen 2 …": which screen, and the order without it.
fn on_which_screen(text: &str) -> (String, usize) {
    let w: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = w.iter().map(|x| x.to_lowercase().trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect();
    let num = |x: &str| ["1", "2", "3", "4"].iter().position(|n| *n == x).or_else(|| ["first", "second", "third", "fourth"].iter().position(|n| *n == x)).or_else(|| ["one", "two", "three", "four"].iter().position(|n| *n == x)).map(|i| i + 1);
    let is = |x: &str| ["screen", "monitor", "display"].contains(&x);
    for i in 0..low.len() {
        if !["on", "in", "to"].contains(&low[i].as_str()) {
            continue;
        }
        let j = i + 1 + usize::from(low.get(i + 1).is_some_and(|x| ["the", "my"].contains(&x.as_str())));
        let (Some(a), Some(b)) = (low.get(j), low.get(j + 1)) else { continue };
        let n = if is(a) { num(b) } else if is(b) { num(a) } else { None };
        // at the start or the end: in the middle it's part of something else
        if let Some(n) = n.filter(|_| i == 0 || j + 2 == w.len()) {
            let rest: Vec<&str> = w[..i].iter().chain(&w[j + 2..]).copied().collect();
            return (rest.join(" ").trim_matches([',', ' ']).to_string(), n);
        }
    }
    (text.trim().to_string(), 0)
}

/// "Open claude", with the Claude app on this PC. Without it, that's Claude Code (claude.rs).
fn claude_app(text: &str) -> bool {
    super::claude::wants_app(&on_which_screen(&super::voice::bare(text)).0) && typed_app("Claude").is_some()
}
/// "Open gmail on brave", "open vs code on screen 2", "search youtube for cats": rules know these, and
/// no model takes four seconds over them.
enum Opens {
    Page(super::voicecmd::Act),
    App(String, String),
}
fn opens(text: &str) -> Option<(Opens, usize)> {
    use super::voicecmd::{self, Act as V};
    let (t, screen) = on_which_screen(&super::voice::bare(text));
    // "type reddit.com on brave": its address bar is where that goes
    let t = match t.split_once(' ') {
        Some((_, r)) if types_address(&t) => format!("open {r}"),
        _ => t,
    };
    if super::claude::wants_app(&t) {
        return typed_app("Claude").map(|(l, t)| (Opens::App(l, t), screen));
    }
    let p = super::callname::plain(&t);
    let w: Vec<&str> = p.split(' ').collect();
    if !["open", "launch", "start", "go", "visit", "search", "google", "play"].contains(&w[0]) || w.len() < 2 || w.len() > 12 || w.iter().any(|x| ["and", "then", "session", "claude"].contains(x)) {
        return None;
    }
    if let Some(a) = voicecmd::parse(&t, &voicecmd::ctx(None)).filter(|a| matches!(a, V::Site { .. } | V::Address { .. } | V::Search { .. } | V::Play { .. }) && !voicecmd::is_fallback(a)) {
        return Some((Opens::Page(a), screen));
    }
    let app = super::voice::opens(&t).filter(|a| ["file manager", "file explorer"].contains(&a.to_lowercase().as_str()) || !a.is_empty() && a.split(' ').count() <= 3 && !a.split(' ').any(|x| ["on", "in", "new", "another", "other", "file", "folder", "tab", "the", "that", "this", "it", "my", "last", "latest"].contains(&x)))?;
    typed_app(&app).map(|(l, t)| (Opens::App(l, t), screen))
}
fn open_now(m: &Value, what: Opens, screen: usize) {
    let before: Vec<isize> = super::control::app_windows().iter().map(|w| w.hwnd).collect();
    let said = match what {
        Opens::Page(a) => match phone_did(m, super::tasks::Did::Voice(a)) {
            Some(t) => t,
            None => return,
        },
        Opens::App(label, target) => Act::Open { label, target }.run(),
    };
    if screen == 0 || said.is_empty() {
        return reply_done(m, &said);
    }
    // the one that came up, or the one that was open already and is in front now
    let h = super::screen::arrived(&before, "").or_else(|| super::screen::front().map(|f| f.hwnd));
    let there = h.is_some_and(|h| super::control::to_screen(h, screen));
    reply_done(m, &if there { format!("{said} It's on screen {screen}.") } else if screens().len() < screen { format!("{said} (There's no screen {screen}: I left it where it is.)") } else { format!("{said} I couldn't move it to screen {screen}.") });
}

/// A click is on something you named: a guess at another button isn't what you asked for.
pub(super) fn names_it(said: &str, q: &str) -> bool {
    let words = |t: &str| super::callname::plain(t).split(' ').filter(|w| w.len() > 1).map(String::from).collect::<Vec<_>>();
    let s = words(said);
    let q = words(q);
    let hit = q.iter().filter(|w| s.iter().any(|x| x == *w || w.len() > 4 && super::doer::lev(x, w) <= 1)).count();
    hit > 0 && hit * 2 >= q.len().min(4)
}

/// The open window these words name (never a remote desktop).
fn window_called(name: &str) -> Option<super::control::AppWin> {
    super::control::called(name).into_iter().find(|w| !w.remote)
}

/// "type reddit.com on brave": its address bar is where that goes.
fn types_address(t: &str) -> bool {
    t.split_once(' ').is_some_and(|(v, r)| v.eq_ignore_ascii_case("type") && r.split(' ').next().is_some_and(|a| a.len() > 4 && a.contains('.') && !a.contains('@') && !a.ends_with('.')) && r.split(' ').count() <= 4 && r.contains(' '))
}
/// An order to type on the PC. Not the task you were asked for, nor "type errors in foo.rs" in a talk
/// with Claude.
fn to_type(text: &str) -> Option<super::screen::Act> {
    if types_address(&super::voice::bare(text)) || super::claude::awaiting().is_some() {
        return None;
    }
    let second = super::callname::plain(text).split(' ').nth(1).unwrap_or_default().to_string();
    if ["error", "errors", "check", "checks", "checking", "safety", "hints", "annotations", "system"].contains(&second.as_str()) && super::claude::conversing() {
        return None;
    }
    let open: Vec<String> = super::screen::front().map(|f| f.open).unwrap_or_default();
    super::screen::typing_order(text, &open)
}

fn rules(text: &str, has_list: bool) -> Option<Plan> {
    let text = &text.replace(['’', '‘'], "'");
    let t: String = text.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c.is_whitespace() || c == '/' { c } else { ' ' }).collect();
    let words: Vec<&str> = t.split_whitespace().collect();
    let joined = words.join(" ");
    let raw = text.trim();
    // a link on its own goes to the PC, as before
    if (raw.starts_with("http://") || raw.starts_with("https://")) && !raw.contains(char::is_whitespace) {
        return Some(Plan::with_text("note", raw));
    }
    if words.is_empty() {
        return None;
    }
    let is = |opts: &[&str]| opts.contains(&joined.as_str());
    if is(&["help", "/help", "what can you do"]) {
        return Some(Plan::new("help"));
    }
    // "how much claude usage is left?"
    if joined == "/usage" || words.len() <= 10 && words.contains(&"claude") && words.iter().any(|w| ["usage", "limit", "limits", "quota", "tokens", "credits"].contains(w)) && !words.iter().any(|w| ["ask", "tell", "when", "if", "fix", "add"].contains(w)) {
        return Some(Plan::new("usage"));
    }
    // "don't close brave": nothing to do, and never the thing itself. (In a talk with Claude it's for it.)
    if super::orders::only_forbids(raw) && !super::claude::conversing() {
        return Some(Plan { say: "OK, I'll leave it as it is.".into(), ..Plan::new("reply") });
    }
    // "type yes and enter", "type run the tests in claude": those words, typed on the PC. (Before Claude's
    // own rule: "run" in what you're typing isn't an order to start it.)
    if to_type(raw).is_some() {
        return Some(Plan::with_text("type", raw));
    }
    // Claude Code: "ask claude to fix the build", "stop claude", or the task it asked for (claude.rs)
    if !claude_app(raw) && super::claude::claims(raw) && !(has_list && ordinal(text).is_some()) {
        return Some(Plan::with_text("claude", raw));
    }
    // "2", "the second one", "send 3" after a "which one?" or a list
    if has_list {
        if let Some(n) = ordinal(text) {
            return Some(Plan { count: n, ..Plan::new("pick") });
        }
    }
    if is(&["screenshot", "/screenshot", "ss", "screen", "take a screenshot", "take screenshot", "send screenshot", "send a screenshot", "show my screen", "show me my screen", "show me the screen", "what s on my screen", "whats on my screen", "what is on my screen", "what can you see", "what do you see", "see it"]) {
        return Some(Plan { count: 0, ..Plan::new("screenshot") });
    }
    if let Some(p) = wants_shot(&words) {
        return Some(p);
    }
    // "opened?", "where?" right after he did something: this is what it looks like
    if did_lately() && is(&["opened", "is it opened", "is it open", "did it open", "did it work", "did you open it", "did you do it", "where", "where is it", "show me", "show", "done", "is it done", "what happened", "let me see", "show it", "where is", "did you opened", "did you open", "is it there", "did that work", "did it close", "closed"]) {
        return Some(Plan { count: 0, ..Plan::new("screenshot") });
    }
    if let Some(p) = screen_rule(&raw.to_lowercase(), &joined) {
        return Some(p);
    }
    if let Some(p) = watch_rule(&joined) {
        return Some(p);
    }
    if is(&["what are you watching", "what are you watching for", "what s on watch", "my watches", "watches", "list watches", "what are you keeping an eye on"]) {
        return Some(Plan::with_text("watch", "list"));
    }
    if is(&["battery", "/battery", "charge", "battery status", "how much battery", "status of pc", "pc status", "/pc"]) {
        return Some(Plan::new("status"));
    }
    if is(&["lock", "/lock", "lock pc", "lock my pc", "lock the pc", "lock computer", "lock my computer", "lock the computer", "lock laptop", "lock my laptop", "lock the laptop"]) {
        return Some(Plan::new("lock"));
    }
    if is(&["clipboard", "/clipboard", "what did i copy", "what s copied", "whats copied", "what is copied", "send clipboard", "send my clipboard"]) {
        return Some(Plan::new("clipboard_get"));
    }
    let media = match joined.as_str() {
        "pause" | "play" | "resume" | "play pause" | "pause music" | "play music" | "resume music" | "stop music" => Some("play_pause"),
        "next" | "next song" | "skip" | "skip song" | "next track" => Some("next"),
        "previous" | "previous song" | "prev" | "last song" | "previous track" => Some("previous"),
        "volume up" | "louder" => Some("volume_up"),
        "volume down" | "quieter" | "softer" => Some("volume_down"),
        _ => None,
    };
    if let Some(a) = media {
        return Some(Plan::with_text("media", a));
    }
    match joined.as_str() {
        "mute mic" | "mute my mic" | "mute microphone" => return Some(Plan::with_text("mic", "mute")),
        "unmute mic" | "unmute my mic" | "unmute microphone" => return Some(Plan::with_text("mic", "unmute")),
        _ => {}
    }
    // "I didn't ask you to minimize", "put it back": undo the last change (control.rs keeps it)
    if ["didn t ask", "did not ask", "didnt ask", "never asked", "not what i asked", "why did you", "put it back", "put them back", "undo that", "undo it", "revert that", "change it back"].iter().any(|w| joined.contains(w)) {
        return Some(Plan::with_text("control", "undo"));
    }
    // "click allow", "press enter", "close the gmail tab": in the window in front (screen.rs), and a tab
    // is never its whole window
    let verb = words.iter().find(|w| !["please", "can", "could", "you", "now", "ok", "okay", "just", "and", "then", "hey", "buddy"].contains(w)).copied().unwrap_or("");
    let one = !words.iter().any(|w| ["and", "then"].contains(w));
    if one && ["click", "tap", "press", "hit"].contains(&verb) && words.len() <= 10 && super::screen::claims(&super::voice::bare(raw)) {
        return Some(Plan::with_text("do", &super::voice::bare(raw)));
    }
    if one && ["close", "exit", "quit"].contains(&verb) && words.contains(&"tab") {
        return Some(Plan::with_text("do", &super::voice::bare(raw)));
    }
    // Windows itself: dark mode, Bluetooth, volume 40, minimize Chrome, restart… (control.rs)
    if super::control::claims(raw) {
        return Some(Plan::with_text("control", raw));
    }
    // "send me the last image I downloaded", "latest 3 screenshots", "last pdf"
    const RECENT: &[&str] = &["last", "latest", "recent", "newest", "recently", "previous"];
    if !words.iter().any(|w| RECENT.contains(w)) {
        return None;
    }
    const FILLER: &[&str] = &[
        "send", "me", "my", "the", "a", "an", "last", "latest", "recent", "newest", "most", "recently", "previous", "file", "files", "from", "in", "of", "please", "pls", "plz", "give", "share",
        "get", "folder", "i", "that", "which", "what", "was", "did", "it", "to", "on", "saved", "taken", "took", "just", "one", "ones", "show", "can", "you", "u", "bhej", "do", "mujhe", "and", "here",
        "download", "downloads", "downloaded", "desktop", "screenshot", "screenshots", "two", "three", "four", "five",
    ];
    let mut kind = None;
    for w in &words {
        let k = match *w {
            "image" | "images" | "photo" | "photos" | "pic" | "pics" | "picture" | "pictures" | "img" => "image",
            "pdf" | "pdfs" => "pdf",
            "video" | "videos" | "clip" | "clips" | "movie" => "video",
            "doc" | "docs" | "document" | "documents" => "document",
            "song" | "songs" | "audio" | "music" | "mp3" => "audio",
            "zip" | "zips" | "archive" => "archive",
            _ => continue,
        };
        kind = Some(k);
    }
    // anything else in there (a name, "invoice", "from Rahul") needs the model
    let kind_word = |w: &str| matches!(w, "image" | "images" | "photo" | "photos" | "pic" | "pics" | "picture" | "pictures" | "img" | "pdf" | "pdfs" | "video" | "videos" | "clip" | "clips" | "movie" | "doc" | "docs" | "document" | "documents" | "song" | "songs" | "audio" | "music" | "mp3" | "zip" | "zips" | "archive");
    if words.iter().any(|w| !FILLER.contains(w) && !kind_word(w) && w.parse::<u32>().is_err()) {
        return None;
    }
    let count = words
        .iter()
        .find_map(|w| match *w {
            "two" => Some(2),
            "three" => Some(3),
            "four" => Some(4),
            "five" => Some(5),
            w => w.parse::<u32>().ok(),
        })
        .unwrap_or(1)
        .clamp(1, 10);
    let has = |w: &str| words.iter().any(|x| x.starts_with(w));
    let folder = if has("screenshot") {
        "screenshots"
    } else if has("download") {
        "downloads"
    } else if has("desktop") {
        "desktop"
    } else {
        "any"
    };
    let kind = kind.unwrap_or(if folder == "screenshots" { "image" } else { "any" });
    if folder == "any" && kind == "any" {
        return None;
    }
    // "show me my recent downloads", "what did I download last": a list to pick from
    if words.iter().any(|w| ["show", "what", "list"].contains(w)) {
        let n = if words.iter().any(|w| w.parse::<u32>().is_ok() || ["two", "three", "four", "five"].contains(w)) { count } else { 10 };
        return Some(Plan { tool: "list".into(), ..Plan::files(folder, kind, n) });
    }
    Some(Plan::files(folder, kind, count))
}

const SYSTEM: &str = r#"You are the user's assistant on their own Windows PC; they message you from their phone. Pick the one best action for their message as JSON. Write only the fields the action needs.

Tools:
- find: send files from the PC, newest first. folder: downloads, screenshots, pictures, documents or desktop. kind: image, video, pdf, document, audio or archive. name: the word that says which file ("the invoice pdf" → "invoice"); don't guess one. count: how many, if more than 1. when: today, yesterday, this_week, last_week, this_month, last_month or older.
- search: a picture or document found by what's IN it, when they describe what a photo shows or what a document is about ("the picture of a person on a wall", "the pdf about my rent agreement"). text: what they're looking for. kind and when if they say.
- list: show their newest files without sending them (same fields as find; count up to 10).
- watch: message them when something happens ("tell me when…", "let me know if…"). text: download (kind, name narrow it), app_closes (name: the app), cpu_idle (a build, render, export or install finishing), battery_low (count: percent), charged (count: percent), unplugged, plugged_in, call_ends, activity (someone using the PC), screen (a window showing some words: name "window > words", like "vs code > build succeeded"), screen_gone (words going away: name "window > words"), list, stop (name: which).
- ask: you can't tell what they want: a short question in say and 2 to 5 likely answers in options. If it's clear enough, do it instead.
- read_text: send the text in an app open on the PC. text: the app ("notepad", "word", "sticky notes"); name: words that say which note.
- screenshot: a picture of the PC's screen now.
- status: battery and which apps are open.
- clipboard_get: send what's copied on the PC.
- clipboard_set: copy text to the PC's clipboard.
- open: open an app or website. text: the app ("chrome", "whatsapp", "music" for their music app) or the address ("youtube.com").
- media: text: play_pause, next, previous, mute, volume_up or volume_down.
- mic: text: mute or unmute.
- brightness: count: the percent (brighter 80, dimmer 30, unless they say).
- lock: lock the PC.
- note: show text on the PC's screen (a reminder, a link).
- control: change something they asked to change on the PC itself, or check one of these: dark or light mode, Bluetooth, Wi-Fi, volume to a number, sound mute, windows (minimize, maximize, close, switch to, snap left or right, other screen), show desktop, force close a program, what's using memory or CPU (a slow PC), disk space, IP, uptime, Wi-Fi name, a Settings page, a folder, empty the Recycle Bin, screen off, sleep, restart, shut down, sign out, cancel a restart, undo. text: the request in a few plain words ("dark mode on", "volume 30", "close notepad", "snap teams left", "bluetooth settings", "what's using my ram").
- claude: start Claude Code, the AI coding assistant on the PC, on a task in one of their projects. text: the task; name: the project if they named one.
- pc: anything else to do or find out on the PC that no tool above does: questions about its files, folders, apps, settings or screen ("how many folders are on my desktop", "what's the biggest file in downloads", "is the build passing on screen"), deleting or moving files, a task with several steps. It's worked out and done on the PC step by step. text: what they asked.
- reply: only chat or a general question that isn't about this PC: answer in say, friendly, 1 to 3 sentences. Never say you can't do something on the PC: use pc.

It's their own PC: send any file they ask for (IDs, passports, bank statements too).
"Earlier in this chat" is your conversation so far: use it for follow-ups. "no, the one from last month" after a file search is the same search with when last_month; "the pdf one" adds kind pdf; "the sam one" after notes is read_text with that name.

Examples:
"send me the last image i downloaded" → {"tool":"find","folder":"downloads","kind":"image"}
"can u send my resume" → {"tool":"find","name":"resume"}
"the photo of my passport" → {"tool":"find","name":"passport","kind":"image"}
"send 3 newest screenshots" → {"tool":"find","folder":"screenshots","kind":"image","count":3}
"the pdf i got yesterday" → {"tool":"find","kind":"pdf","when":"yesterday"}
"find me a picture of a person standing on a wall" → {"tool":"search","text":"a person standing on a wall","kind":"image"}
"that screenshot of the sales dashboard" → {"tool":"search","text":"screenshot of the sales dashboard","kind":"image"}
"send the pdf about my rent agreement" → {"tool":"search","text":"rent agreement","kind":"pdf"}
"what did i download today" → {"tool":"list","folder":"downloads","when":"today","count":10}
"tell me when the zip finishes downloading" → {"tool":"watch","text":"download","kind":"archive"}
"let me know when the build is done" → {"tool":"watch","text":"cpu_idle"}
"ping me when chrome closes" → {"tool":"watch","text":"app_closes","name":"chrome"}
"tell me when the terminal says all tests passed" → {"tool":"watch","text":"screen","name":"terminal > all tests passed"}
"message me if a mail from john comes in on outlook" → {"tool":"watch","text":"screen","name":"outlook > john"}
"let me know when it's charged to 80" → {"tool":"watch","text":"charged","count":80}
"open notepad and send me the text" → {"tool":"read_text","text":"notepad"}
"send the note about the nightly build" → {"tool":"read_text","text":"notepad","name":"nightly build"}
"open my music app" → {"tool":"open","text":"music"}
"youtube on my laptop" → {"tool":"open","text":"youtube.com"}
"play some music" → {"tool":"media","text":"play_pause"}
"make it louder" → {"tool":"media","text":"volume_up"}
"switch my mic on" → {"tool":"mic","text":"unmute"}
"dim the screen" → {"tool":"brightness","count":30}
"which apps are open" → {"tool":"status"}
"what's on my screen" → {"tool":"screenshot"}
"copy this to my pc: flat 4B, Green Park" → {"tool":"clipboard_set","text":"flat 4B, Green Park"}
"remind me to call mom" → {"tool":"note","text":"Call mom"}
"get claude to tidy up the css in my website project" → {"tool":"claude","text":"tidy up the css","name":"website"}
"make everything dark" → {"tool":"control","text":"dark mode on"}
"my laptop feels sluggish" → {"tool":"control","text":"what's using my ram"}
"get rid of the notepad window" → {"tool":"control","text":"close notepad"}
"put teams on the left half" → {"tool":"control","text":"snap teams left"}
"make it quieter, like 20" → {"tool":"control","text":"volume 20"}
"is there room on my drive" → {"tool":"control","text":"disk space"}
"where do i change my wallpaper" → {"tool":"control","text":"background settings"}
"turn the pc off for the night" → {"tool":"control","text":"shut down"}
"send me that file" (nothing earlier says which) → {"tool":"ask","options":["The newest download","A PDF","A photo","A screenshot"],"say":"Which file do you mean? Tell me part of its name, or pick one:"}
"thanks!" → {"tool":"reply","say":"Anytime!"}
"how many folders are on my desktop" → {"tool":"pc","text":"how many folders are on my desktop"}
"which screen is chrome on" → {"tool":"pc","text":"which screen is chrome on"}
"what app am i in right now" → {"tool":"pc","text":"what app am i in right now"}
"which model are you" → {"tool":"pc","text":"which model are you"}
"what did claude say last" → {"tool":"pc","text":"what did claude say last"}
"delete the old installers in downloads" → {"tool":"pc","text":"delete the old installers in downloads"}
"do i have zoom installed" → {"tool":"pc","text":"do i have zoom installed"}
"what's the capital of france" → {"tool":"reply","say":"Paris."}"#;

/// What the model writes: the tool first, then only the fields it needs (every one but tool is
/// optional), in this order. Written out as text, not json!(): serde_json sorts keys, and the
/// grammar follows the order given, so "count" would come before "tool". Writing only what's
/// needed is most of its speed: ~10 words instead of ~40, at ~5 words a second (2026-12-14).
fn schema() -> String {
    let list = |xs: &[&str]| xs.iter().filter(|x| **x != "pick" && **x != "any").map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(",");
    format!(
        r#"{{"type":"object","properties":{{"tool":{{"type":"string","enum":[{}]}},"text":{{"type":"string","maxLength":400}},"name":{{"type":"string","maxLength":60}},"folder":{{"type":"string","enum":[{}]}},"kind":{{"type":"string","enum":[{}]}},"when":{{"type":"string","enum":[{}]}},"count":{{"type":"integer","minimum":0,"maximum":100}},"options":{{"type":"array","items":{{"type":"string","maxLength":60}},"maxItems":5}},"say":{{"type":"string","maxLength":500}}}},"required":["tool"],"additionalProperties":false}}"#,
        list(TOOLS),
        list(FOLDERS),
        list(KIND_NAMES),
        list(WHENS)
    )
}

/// The request, as the text sent (see schema).
fn model_request(content: &str) -> String {
    let body = json!({
        "messages": [{ "role": "system", "content": SYSTEM }, { "role": "user", "content": content }],
        "temperature": 0, "max_tokens": 260, "chat_template_kwargs": { "enable_thinking": false },
        "response_format": { "type": "json_schema", "json_schema": { "name": "action", "schema": "@SCHEMA@" } },
    });
    body.to_string().replacen("\"@SCHEMA@\"", &schema(), 1)
}

// ---- asked aloud: the same choice, as one plain line

/// What an order said aloud can come to. Written as a line ("volume down"), not JSON: the 4B writes
/// ~7 words a second, and most of those were brackets and field names (2.9 s → 1.1 s an order,
/// and as right, on 102 spoken-style orders, 2026-12-16).
const VOICE_TOOLS: &[&str] = &["control", "brightness", "media", "play", "mic", "open", "find", "search", "remind", "watch", "status", "clipboard", "lock", "claude", "pc", "reply", "ask"];

const VOICE: &str = r#"You turn what the user says aloud to their Windows PC into one command. Reply with one line and nothing else: the command word, then only what it needs. Speech may be misheard a little: go by what they most likely mean.

Commands:
- control <what, in plain words>: change or check Windows itself: volume, mute, dark or light mode, Bluetooth, Wi-Fi, windows (close, minimize, maximize, switch to, snap left or right, other screen), show desktop, what's using memory or CPU, disk space, IP, uptime, a Settings page, a folder, the Recycle Bin, screen off, sleep, restart, shut down, sign out, undo.
- brightness <percent>: 80 when it's too dark or dim for them, 30 when it's too bright, unless they say.
- media <play_pause, next or previous>: what's playing now.
- play <what>: start a song, artist, mood or video they name.
- mic <mute or unmute>: their microphone, whether others can hear them talk. Music and sound that's playing is media or control.
- open <app or website>: never a file.
- find <word that says which file> <image, video, pdf, document, audio or archive> <downloads, screenshots, pictures, documents or desktop> <today, yesterday, this_week, last_week, this_month, last_month or older>: open a file of theirs. Only the parts they said.
- search <what it shows or is about>: a picture or document by what's in it.
- remind <what and when, all of it>
- watch <what>: tell them when something happens or finishes.
- status: battery, and which apps are open.
- clipboard: what they copied.
- lock: lock the PC.
- claude <task>: give the coding assistant Claude a task.
- pc: anything else on this PC: what's in the page, message or window they're looking at, pressing things in an app, writing or answering a message or email, questions about their files and apps, making, moving, renaming or deleting files and folders, several steps in a row.
- reply <answer>: chat, how they feel, questions about you, or general knowledge, not about this PC. One short friendly sentence.

About you: you're Deskbud, the little buddy who lives on their desktop. You run on this PC. You look at their screen only when they ask, and hear them after “Hey buddy”. You can open apps, type, find files, change settings, play things and set reminders. You don't keep recordings. You speak English. You're open source, made by an independent developer. What you aren't sure of about yourself, say so.
A question is never an order to change something: answer it with reply, status or pc.
- ask <question>: you can't tell what they want.

Examples:
make everything dark → control dark mode on
my laptop feels sluggish → control what's using my memory
put teams on the left half → control snap teams left
put excel on top → control switch to excel
bring that down to twenty → control volume 20
close notepad for me → control close notepad
shift chrome to my second screen → control move chrome to other screen
this display is so dark → brightness 80
skip this one → media next
no more music for now → media play_pause
play me some jazz → play jazz
i want to check my mail → open mail
the invoice i got yesterday as a pdf → find invoice pdf yesterday
show me my newest screenshot → find image screenshots
the photo with the red car in it → search red car
open that report about sales → find sales document
don't let me forget the oven in twenty minutes → remind the oven in twenty minutes
let me know when the zip has downloaded → watch download
am i plugged in → status
what does this email say → pc
rename that folder to work → pc
write back to her and say yes → pc
tell tom here that i'm running behind → pc
how many folders are on my desktop → pc
what's the capital of france → reply Paris.
can you see my windows → reply Yes, whenever you ask me to look.
is my mail open → pc
what is this thing → pc
i had a rough day → reply Sorry to hear that. I'm right here if you need anything.
do the thing → ask What would you like me to do?"#;

/// Only lines that can be read back: a command, and what it takes.
fn voice_grammar() -> String {
    let free = VOICE_TOOLS.iter().filter(|t| !["brightness", "media", "mic", "status", "clipboard", "lock", "pc"].contains(t)).map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(" | ");
    format!(
        r#"root ::= ({free}) " " [^\n]{{1,200}} | "brightness " ("100" | [1-9] [0-9]?) | "media " ("play_pause" | "next" | "previous") | "mic " ("mute" | "unmute") | "status" | "clipboard" | "lock" | "pc""#
    )
}

fn voice_request(content: &str) -> String {
    json!({
        "messages": [{ "role": "system", "content": VOICE }, { "role": "user", "content": content }],
        "temperature": 0, "max_tokens": 90, "chat_template_kwargs": { "enable_thinking": false },
        "grammar": voice_grammar(),
    })
    .to_string()
}

/// The model here takes a grammar; one elsewhere may not, and is quick enough with the JSON.
fn by_lines() -> bool {
    super::provider::remote(super::aicfg::Role::Brain).is_none()
}
/// Orders he doesn't know go to the model (the phone assistant is on), and it answers in lines: it
/// can tell "too loud in here" from "what does it say here" in about a second.
pub(super) fn quick_to_sort() -> bool {
    by_lines()
}

/// The agent's model on its own server (brain: Deskbud Mind, or the model you picked, with the
/// instructions it read kept on disk); text actions' server only if that can't start at all.
fn ask_model(body: &str, slot: usize) -> Result<Value, String> {
    match brain::chat_slot(body, slot) {
        Ok(v) => Ok(v),
        Err(e) if super::voice::called_off() => Err(e),
        Err(e) => {
            log(&format!("agent model: {e}; using the text model"));
            let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
            super::textfx::chat_json(APP.get().ok_or("not ready yet")?, &v)
        }
    }
}

/// The agent's model server: started on first use, stopped after 15 idle minutes, killed with Deskbud.
/// Deskbud Mind (the same file as Mind's own server, so shared in memory), or the model you picked.
/// Each keeps the instructions it read in its own file, restored on start: reading them takes a
/// model on this CPU a minute or two, restoring them a second or two.
pub(super) mod brain {
    use super::super::aicfg::Role;
    use super::super::engine;
    use super::super::provider;
    use serde_json::Value;
    use std::path::PathBuf;
    use std::process::Child;
    use crate::sync::Mutex;
    use std::sync::{OnceLock, RwLock};
    use std::time::{Duration, Instant};

    /// Deskbud's own; tests set AGENT_BRAIN_PORT to run beside it
    fn port() -> u16 {
        std::env::var("AGENT_BRAIN_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8483)
    }
    /// Its weights are only mapped from the file (Windows drops those pages first when it needs
    /// room), so a model left running costs ~0.5 GB of its own; restarting costs a few seconds.
    const IDLE: Duration = Duration::from_secs(15 * 60);
    /// RAM available to start it: its weights are mapped from the file, so this is mostly its
    /// working memory (Mind, 1.3 GB file)
    const MIN_FREE_MB: u64 = 1200;
    /// …and a model of more than 4 GB: one of 5.2 GB ran at full speed with 3.8 GB available,
    /// Windows paging out idle apps for it (2026-12-11), but crawled under 3
    const MIN_FREE_HUGE_MB: u64 = 3000;

    /// What's said aloud, sorted in one line (VOICE). It shares slot 2 with looking and writing:
    /// when one of those used it, its instructions come back from disk first (0.3 s).
    pub const VOICE_SLOT: usize = 3;
    const SHARED: usize = 2;

    #[derive(Default)]
    struct St {
        child: Option<Child>,
        model: Option<PathBuf>,
        last: Option<Instant>,
        /// per slot (0 the router, 1 the doer, 3 asked aloud): its instructions are read, and on
        /// disk (saved, or restored)
        cached: [bool; 4],
        /// it can see (started with its picture reader)
        sees: bool,
        signature: String,
    }

    /// Read: something is being asked. Write: it's starting again with its picture reader, which
    /// waits for the answers under way and holds up new ones meanwhile.
    static ASKING: RwLock<()> = RwLock::new(());

    fn slots_dir() -> PathBuf {
        super::agent_dir().join("slots")
    }

    /// The saved read-instructions for this model, slot and instructions: a new name whenever
    /// any changes, so a stale one is never restored.
    fn slot_file(model: &std::path::Path, slot: usize) -> String {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        if slot == 0 {
            super::SYSTEM.hash(&mut h);
            super::schema().hash(&mut h);
        } else if slot == VOICE_SLOT {
            super::VOICE.hash(&mut h);
        } else {
            super::super::doer::system().hash(&mut h);
            super::super::doer::schema().hash(&mut h);
        }
        format!("{}-s{slot}-{:016x}.bin", model.file_stem().unwrap_or_default().to_string_lossy(), h.finish())
    }

    /// Its picture reader, if it's there (llm\mmproj)
    fn mmproj(model: &std::path::Path) -> Option<PathBuf> {
        engine::mmproj_for(model)
    }
    /// Stop it (the brain's model changed: the next ask starts the right one).
    pub fn stop() {
        if let Some(mut c) = st().lock().unwrap().child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn st() -> &'static Mutex<St> {
        static S: OnceLock<Mutex<St>> = OnceLock::new();
        S.get_or_init(|| {
            std::thread::spawn(|| loop {
                std::thread::sleep(Duration::from_secs(30));
                let mut g = st().lock().unwrap();
                if g.last.is_some_and(|t| t.elapsed() > IDLE) {
                    if let Some(mut c) = g.child.take() {
                        let _ = c.kill();
                        let _ = c.wait();
                        super::log("agent model stopped (idle)");
                    }
                }
            });
            Mutex::new(St::default())
        })
    }

    fn ggufs(dir: PathBuf) -> Vec<PathBuf> {
        let mut ms: Vec<PathBuf> = engine::ggufs(&dir).into_iter().map(|m| m.0).collect();
        ms.sort();
        ms
    }
    fn named(ms: &[PathBuf], w: &str) -> Option<PathBuf> {
        ms.iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&w.to_lowercase()))).cloned()
    }

    /// The model it uses, with the RAM it needs free to start: the .gguf you picked (Settings → AI);
    /// else one named in agent.json ("model") or AGENT_MODEL, from llm\agent-models or llm\models
    /// (for trying other models); else Deskbud Mind.
    pub fn candidates() -> Vec<(PathBuf, u64)> {
        let need = |p: &PathBuf| if p.metadata().is_ok_and(|m| m.len() > 4 << 30) { MIN_FREE_HUGE_MB } else { MIN_FREE_MB };
        match super::super::modelstate::selected_file(Role::Brain) {
            Ok(Some(path)) => return vec![(path.clone(), need(&path))],
            Err(_) => return Vec::new(),
            Ok(None) => {}
        }
        let llm = engine::llm_dir();
        let mut all = ggufs(llm.join("agent-models"));
        all.extend(ggufs(llm.join("models")));
        let want = std::env::var("AGENT_MODEL").ok().or_else(|| {
            std::fs::read_to_string(super::base_dir().join("agent.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v["model"].as_str().map(str::to_string))
        });
        if let Some(m) = want.and_then(|w| named(&all, &w)) {
            return vec![(m.clone(), need(&m))];
        }
        engine::text_models().into_iter().take(1).map(|m| (m.0.clone(), need(&m.0))).collect()
    }

    pub fn http(method: &str, path: &str, body: &str, timeout: Duration) -> Option<(u16, String)> {
        engine::http(port(), method, path, body, timeout)
    }

    fn healthy() -> bool {
        engine::healthy(port())
    }

    fn spawn(model: &std::path::Path, proj: Option<&std::path::Path>) -> Result<Child, String> {
        // llama-server refuses to start when this folder is missing (the 9B never ran, 2026-12-14)
        std::fs::create_dir_all(slots_dir()).map_err(|e| format!("no slots folder ({e})"))?;
        // slots: 0 the router (SYSTEM), 1 the doer (doer.rs), 2 looking at the screen, writing, and
        // what's asked aloud (VOICE); each keeps its own read instructions, 6144 tokens each.
        // (one more slot took 320 MB, and what's saved with 3 can't be restored with 4)
        let mut args: Vec<String> = Vec::new();
        if let Some(p) = proj {
            // the picture reader: 0.7 GB more, read the screen right in 14 s (2026-12-14)
            args.extend(["--mmproj".into(), p.to_string_lossy().to_string(), "--no-mmproj-offload".into(), "--image-max-tokens".into(), "768".into()]);
        }
        // CPU only, same memory settings as text actions (engine::CPU_FLAGS). Measured on the 4B
        // (2026-12-14): 4, 6 or 8 threads write at the same ~5.5 words/s (memory-bound); n-gram
        // drafting was slower; these GGUFs have no MTP layers.
        args.extend(["-m", &model.to_string_lossy(), "-c", "18432", "-np", "3", "-t", "6", "-tb", "10", "--slot-save-path", &slots_dir().to_string_lossy()].iter().map(|s| s.to_string()));
        args.extend(engine::CPU_FLAGS.iter().map(|s| s.to_string()));
        // normal priority: you're waiting on your phone for its answer
        engine::spawn(&engine::Launch { port: port(), args: &args, background: false }).map_err(|e| format!("couldn't start it ({e})"))
    }

    /// Up and answering, started if needed: the best model that fits in the RAM free now. Without its
    /// picture reader, which few tasks need and takes 0.7 GB (want_eyes).
    fn ensure() -> Result<PathBuf, String> {
        ensure_with(false)
    }
    /// `eyes`: with its picture reader, started again for it if need be and there's room.
    fn ensure_with(eyes: bool) -> Result<PathBuf, String> {
        let snapshot = super::super::modelstate::snapshot(Role::Brain)?;
        let model = {
            let mut g = st().lock().unwrap();
            g.last = Some(Instant::now());
            if g.signature != snapshot.signature {
                if let Some(mut child) = g.child.take() { let _ = child.kill(); let _ = child.wait(); }
                g.cached = [false; 4];
                g.sees = false;
                g.signature = snapshot.signature.clone();
            }
            let alive = g.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
            // stopping it gives its own memory back; the picture reader needs ~700 MB more
            let proj = if alive && eyes && !g.sees && engine::free_ram_mb() >= 1000 { g.model.as_deref().and_then(mmproj) } else { None };
            if let (Some(p), Some(model)) = (&proj, g.model.clone()) {
                super::log("agent model: starting again with eyes, for a task that needs to see");
                if let Some(mut c) = g.child.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                g.child = Some(spawn(&model, Some(p))?);
                g.cached = [false; 4];
                g.sees = true;
                model
            } else if alive {
                g.model.clone().ok_or("no model")?
            } else {
                let cands = candidates();
                if cands.is_empty() {
                    return Err(super::super::models::waiting(Some(super::super::aicfg::Role::Brain)).unwrap_or_else(|| "no model installed".into()));
                }
                let free = engine::free_ram_mb();
                let Some((model, _)) = cands.iter().find(|(_, need)| free >= *need).cloned() else {
                    let least = cands.iter().map(|c| c.1).min().unwrap_or(0);
                    return Err(format!("{:.1} GB free, it needs {:.1}", free as f64 / 1024.0, least as f64 / 1024.0));
                };
                // it sees only with room for its picture reader too
                let proj = mmproj(&model).filter(|_| eyes && free >= MIN_FREE_MB + 800);
                let child = spawn(&model, proj.as_deref())?;
                super::log(&format!("agent model starting: {}{} ({:.1} GB free)", model.file_name().unwrap_or_default().to_string_lossy(), if proj.is_some() { " + eyes" } else { "" }, free as f64 / 1024.0));
                g.child = Some(child);
                g.model = Some(model.clone());
                g.cached = [false; 4];
                g.sees = proj.is_some();
                model
            }
        };
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(150) {
            if healthy() {
                // just started: bring back the instructions it read last time
                let mut g = st().lock().unwrap();
                for slot in 0..2 {
                    restore(&mut g, &model, slot);
                }
                return Ok(model);
            }
            if st().lock().unwrap().child.as_mut().is_none_or(|c| !matches!(c.try_wait(), Ok(None))) {
                return Err("it stopped while starting (low on memory?)".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err("it didn't start in time".into())
    }

    /// Bring back the instructions it read for this slot, if it hasn't got them.
    fn restore(g: &mut St, model: &std::path::Path, slot: usize) {
        let file = slot_file(model, slot);
        if g.cached[slot] || !slots_dir().join(&file).exists() {
            return;
        }
        let t = Instant::now();
        let body = serde_json::json!({ "filename": file }).to_string();
        g.cached[slot] = http("POST", &format!("/slots/{}?action=restore", at(slot)), &body, Duration::from_secs(30)).is_some_and(|(c, _)| c == 200);
        super::log(&format!("instructions {slot} restored: {} ({:.1} s)", g.cached[slot], t.elapsed().as_secs_f32()));
    }
    /// The server's slot.
    fn at(slot: usize) -> usize {
        if slot == VOICE_SLOT { SHARED } else { slot }
    }

    /// It's in memory on this PC already (or on its way up).
    pub fn running() -> bool {
        st().lock().unwrap().child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }

    /// Start it now, if it isn't running, without waiting on anything: when a message comes in,
    /// so it loads while whisper listens or the rules look.
    pub fn prewarm() {
        if provider::remote(Role::Brain).is_some() {
            return; // nothing to start: the model runs elsewhere
        }
        std::thread::spawn(|| {
            let t0 = Instant::now();
            let was = st().lock().unwrap().child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
            if was {
                st().lock().unwrap().last = Some(Instant::now());
                return;
            }
            match ensure() {
                Ok(_) => {
                    // never read the instructions yet: read them now, while you wait for nothing
                    if !st().lock().unwrap().cached[0] {
                        let _ = chat(&super::model_request("hi").replacen("\"max_tokens\":260", "\"max_tokens\":1", 1));
                    }
                    if !st().lock().unwrap().cached[1] {
                        let _ = chat_slot(&super::super::doer::warm_request(), 1);
                    }
                    super::log(&format!("agent model ready in {:.1} s", t0.elapsed().as_secs_f32()));
                }
                Err(e) => super::log(&format!("agent model not started: {e}")),
            }
        });
    }

    /// You called him: what you say next may need it, so it's on its way up while you say it. And
    /// while you keep talking to him it isn't stopped.
    /// `tasks`: the step-by-step worker's instructions too (after an update, while nobody waits).
    pub fn prewarm_voice(tasks: bool) {
        if provider::remote(Role::Brain).is_some() {
            return;
        }
        std::thread::spawn(move || {
            let t0 = Instant::now();
            let was = running();
            match ensure() {
                Ok(model) => {
                    let read = {
                        let mut g = st().lock().unwrap();
                        restore(&mut g, &model, VOICE_SLOT);
                        g.cached[VOICE_SLOT]
                    };
                    if !read {
                        let _ = chat_slot(&super::voice_request("hi").replacen("\"max_tokens\":90", "\"max_tokens\":1", 1), VOICE_SLOT);
                    }
                    if tasks && !st().lock().unwrap().cached[1] {
                        let _ = chat_slot(&super::super::doer::warm_request(), 1);
                    }
                    if !was {
                        super::log(&format!("agent model ready for voice in {:.1} s", t0.elapsed().as_secs_f32()));
                    }
                }
                Err(e) => super::log(&format!("agent model not started for voice: {e}")),
            }
        });
    }

    pub fn chat(body: &str) -> Result<Value, String> {
        chat_slot(body, 0)
    }

    /// Its instructions changed (an update) and haven't been read and saved yet.
    pub fn needs_reading() -> bool {
        if provider::remote(Role::Brain).is_some() {
            return false;
        }
        unread(&[0, 1])
    }
    pub fn needs_reading_voice() -> bool {
        provider::remote(Role::Brain).is_none() && unread(&[VOICE_SLOT, 1])
    }
    fn unread(slots: &[usize]) -> bool {
        let Some((model, _)) = candidates().into_iter().next() else { return false };
        slots.iter().any(|slot| !slots_dir().join(slot_file(&model, *slot)).exists())
    }

    /// A task needs to see: the picture reader is loaded now, if it isn't and there's room, and stays
    /// until the model stops. True when it can see.
    pub fn want_eyes() -> bool {
        if let Some(r) = provider::remote(Role::Brain) {
            return r.vision;
        }
        let _alone = ASKING.write().unwrap_or_else(|e| e.into_inner());
        ensure_with(true).is_ok() && st().lock().unwrap().sees
    }

    /// On one slot: 0 the router, 1 the doer, 2 looking and writing, 3 asked aloud (see spawn).
    pub fn chat_slot(body: &str, slot: usize) -> Result<Value, String> {
        let snapshot = super::super::modelstate::snapshot(Role::Brain)?;
        // a model elsewhere: no slots to keep, the same request otherwise
        if let Some(r) = provider::remote(Role::Brain) {
            let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
            let answer = provider::chat(&r, &v, Duration::from_secs(240))?;
            snapshot.current()?;
            return Ok(answer);
        }
        let _asking = ASKING.read().unwrap_or_else(|e| e.into_inner());
        let model = ensure()?;
        {
            let mut g = st().lock().unwrap();
            if slot == VOICE_SLOT {
                restore(&mut g, &model, slot);
            } else if slot == SHARED {
                g.cached[VOICE_SLOT] = false; // this pushes them out
            }
        }
        let body = match body.strip_prefix('{') {
            Some(rest) => format!("{{\"id_slot\":{},{rest}", at(slot)),
            None => body.to_string(),
        };
        snapshot.current()?;
        let r = http("POST", "/v1/chat/completions", &body, Duration::from_secs(240));
        snapshot.current()?;
        if slot != SHARED {
            let mut g = st().lock().unwrap();
            g.last = Some(Instant::now());
            // the first answer read the instructions: keep them for next time (older saves of
            // this model and slot go; others stay)
            if !g.cached[slot] && r.as_ref().is_some_and(|(c, _)| *c == 200) {
                let file = slot_file(&model, slot);
                let stem = model.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let body = serde_json::json!({ "filename": file }).to_string();
                g.cached[slot] = http("POST", &format!("/slots/{}?action=save", at(slot)), &body, Duration::from_secs(60)).is_some_and(|(c, _)| c == 200);
                for e in std::fs::read_dir(slots_dir()).into_iter().flatten().flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if n != file && (n.starts_with(&format!("{stem}-s{slot}-")) || (n.starts_with(&format!("{stem}-")) && !n.contains("-s"))) {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
                super::log(&format!("instructions {slot} saved: {}", g.cached[slot]));
            }
        } else {
            st().lock().unwrap().last = Some(Instant::now());
        }
        let (code, resp) = r.ok_or("it didn't answer")?;
        let b = resp.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
        if code != 200 {
            return Err(format!("HTTP {code}"));
        }
        serde_json::from_str(b).ok().or_else(|| serde_json::from_str(&b[b.find('{')?..=b.rfind('}')?]).ok()).ok_or_else(|| "its answer was unreadable".into())
    }
}

/// `quiet`: said aloud, so what it was stays out of the log.
fn plan_with_model(text: &str, quiet: bool) -> Result<Plan, String> {
    // it reads ~20 words a second, so what was said before costs seconds: by voice, only when you
    // point back at it
    let back = !quiet || text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| ["it", "that", "them", "those", "again", "same", "one", "he", "she", "they", "him", "her"].contains(&w));
    let chat = if back { recent_chat() } else { String::new() };
    let content = if chat.is_empty() { text.to_string() } else { format!("Earlier in this chat:\n{chat}\n\nTheir new message: {text}") };
    let lines = quiet && by_lines();
    let t0 = Instant::now();
    let j = if lines { ask_model(&voice_request(&content), brain::VOICE_SLOT)? } else { ask_model(&model_request(&content), 0)? };
    let out = j["choices"][0]["message"]["content"].as_str().unwrap_or_default();
    log(&format!("model {:.1} s → {}", t0.elapsed().as_secs_f32(), if quiet { "(by voice)" } else { out }));
    if lines {
        return Plan::from_line(out).map(|p| settle_line(p, text)).ok_or("the model's answer made no sense".into());
    }
    let p = serde_json::from_str::<Value>(out).ok().as_ref().and_then(Plan::from_model).ok_or("the model's answer made no sense")?;
    Ok(settle(p, text))
}

/// settle(), for a line: it says which file and which way itself.
fn settle_line(p: Plan, ask: &str) -> Plan {
    match p.tool.as_str() {
        "find" => {
            let (name, when) = (p.name.clone(), p.when.clone());
            let a = ask.to_lowercase();
            let p = settle(p, ask);
            // (a word of yours taken for a file's name, when the model saw none: "pull up the last…")
            let today = when == "today" && ["this morning", "tonight", "just now", "this afternoon"].iter().any(|w| a.contains(w));
            Plan { name, when: if today { when } else { p.when.clone() }, ..p }
        }
        "search" => settle(p, ask),
        _ => p,
    }
}

/// The model often leaves out which way (media, mic): your own words decide, else its pick.
/// Edits (insert, delete, change a letter) from one word to another.
fn edits(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut prev = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let cur = row[j];
            row[j] = (row[j] + 1).min(row[j - 1] + 1).min(prev + usize::from(a[i - 1] != b[j - 1]));
            prev = cur;
        }
    }
    row[b.len()]
}

fn settle(mut p: Plan, ask: &str) -> Plan {
    let a = ask.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| a.contains(w));
    // the 4B says control for things with tools of their own: "volume_up", "brightness 70",
    // "lock" (eval 2026-12-14)
    if p.tool == "control" {
        let t = p.text.trim().to_lowercase().replace(['_', '-'], " ");
        let num = t.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse::<u32>().ok()).find(|n| *n <= 100);
        if ["volume up", "volume down", "play pause", "next", "previous"].contains(&t.as_str()) {
            p.tool = "media".into();
            p.text = t.replace(' ', "_");
        } else if t.starts_with("brightness") || t.contains("screen brighter") || t.contains("dim the screen") {
            p.tool = "brightness".into();
            p.count = num.unwrap_or(0);
        } else if ["lock", "lock pc", "lock the pc", "lock screen", "lock the laptop"].contains(&t.as_str()) {
            p.tool = "lock".into();
        } else if t.contains("battery") || t.contains("charging") {
            p.tool = "status".into();
        }
    }
    // the 4B on the short answers (eval 2026-12-14): a Settings page as an app to open, sticky
    // notes as pictures
    if p.tool == "open" && (p.text.to_lowercase().contains("settings") || p.text.to_lowercase().contains("update")) {
        p.tool = "control".into();
    }
    if has(&["sticky note"]) && !["read_text", "watch", "note"].contains(&p.tool.as_str()) {
        p = Plan { name: String::new(), ..Plan::with_text("read_text", "sticky notes") };
    }
    if matches!(p.tool.as_str(), "find" | "list") {
        // a folder it made up ("the photo of my aadhaar card" → pictures): only when you said it
        if (p.folder == "pictures" && !has(&["pictures"])) || (p.folder == "documents" && !has(&["documents"])) {
            p.folder = "any".into();
        }
        // a folder you named that it left out
        if p.folder == "any" {
            if has(&["download", "downlod"]) {
                p.folder = "downloads".into();
            } else if has(&["screenshot", "screensht", "screen shot"]) {
                p.folder = "screenshots".into();
            } else if has(&["desktop"]) {
                p.folder = "desktop".into();
            }
        }
        // a day it made up: only when you said one
        if p.when != "any" && !has(&["today", "yesterday", "week", "month", "older", "ago", "earlier", "recent", "january", "february", "april", "june", "july", "august", "september", "october", "november", "december"]) {
            p.when = "any".into();
        }
        // "show me my screenshots": a list to pick from, not files sent
        if p.tool == "find" && has(&["show me", "what's in", "whats in", "list "]) && !has(&["send"]) {
            p.tool = "list".into();
            p.count = p.count.max(10);
        }
        // the word that says which file, when it left it out: "the invoice pdf", "photo of my
        // aadhaar card", "the march one" (a miss only costs a look by content: find_files)
        if p.name.is_empty() {
            const NOT_NAME: &[&str] = &[
                "send", "me", "my", "the", "a", "an", "of", "from", "in", "on", "to", "for", "with", "and", "i", "you", "u", "can", "could", "please", "pls", "plz", "need", "want", "get",
                "give", "find", "show", "share", "that", "this", "it", "one", "ones", "which", "what", "whats", "s", "is", "was", "there", "file", "files", "folder", "pdf", "pdfs", "photo",
                "photos", "picture", "pictures", "pic", "pics", "image", "images", "img", "screenshot", "screenshots", "screensht", "video", "videos", "clip", "doc", "docs", "document",
                "documents", "excel", "sheet", "spreadsheet", "word", "song", "songs", "audio", "music", "mp3", "zip", "zips", "archive", "downloads", "download", "downloaded", "desktop",
                "last", "latest", "newest", "recent", "new", "newer", "old", "older", "first", "today", "yesterday", "week", "month", "got", "saved", "took", "taken", "sent", "made", "just",
                "no", "not", "yes", "all", "some", "two", "three", "four", "five", "card", "do", "have", "had", "where", "when", "laptop", "pc", "computer", "phone", "again", "other", "now",
                "did", "does", "done", "about", "any", "every", "everything", "much", "many", "bring", "put", "open", "look", "only", "also", "too", "here", "those", "these", "them",
                "folders", "kind", "type", "named", "called", "name", "back", "up", "out", "yeah", "ok", "okay", "hey", "hi", "bro", "same", "instead", "rather", "actually",
            ];
            // typos count as the word ("snd", "lattest", "frm", "downlods")
            let near = |w: &str| NOT_NAME.iter().any(|x| x.len() >= 3 && edits(w, x) <= if x.len() <= 5 { 1 } else { 2 });
            let words: Vec<String> = a.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !NOT_NAME.contains(w) && w.parse::<u32>().is_err() && !near(w)).map(str::to_string).collect();
            if let [w, ..] = words.as_slice() {
                if w.chars().count() >= 3 {
                    p.name = w.clone();
                }
            }
        }
    }
    match p.tool.as_str() {
        // a search with nothing to look for but a name or a kind is a find: the 9B said search for
        // "send me the invoice pdf" (name "invoice", no text) and "send my last screensht"
        // (text "screenshot"), eval 2026-12-14
        "search" => {
            const NOT_CONTENT: &[&str] = &["screenshot", "screenshots", "screensht", "photo", "photos", "picture", "pictures", "image", "images", "pic", "pdf", "file", "document", "doc", "my", "the", "a", "last", "latest", "newest", "recent", "from"];
            let t = p.text.to_lowercase();
            let content: Vec<&str> = t.split_whitespace().filter(|w| !NOT_CONTENT.contains(w)).collect();
            let name = p.name.trim().to_lowercase();
            // "the doc about…", "the photo where…": what's inside it, so a real search
            let describes = has(&[" about ", " where ", " showing ", " shows ", " in which ", " that has "]);
            if content.is_empty() || (!name.is_empty() && content.join(" ") == name && !describes) {
                p.tool = "find".into();
                if has(&["screensh", "screen sh"]) {
                    p.folder = "screenshots".into();
                }
                if p.name.trim().is_empty() && !content.is_empty() {
                    p.name = content.join(" ");
                }
                p.text.clear();
            }
        }
        // "below 30", "charged to 80%": the number you said
        "watch" if ["battery_low", "charged"].contains(&p.text.as_str()) => {
            if let Some(n) = a.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse::<u32>().ok()).find(|n| (1..=100).contains(n)) {
                p.count = n;
            }
        }
        "media" => {
            let from_words = if has(&["volume up", "louder", "turn up", "increase", "raise"]) {
                Some("volume_up")
            } else if has(&["volume down", "quieter", "softer", "lower", "turn down", "decrease", "reduce"]) {
                Some("volume_down")
            } else if has(&["next", "skip"]) {
                Some("next")
            } else if has(&["previous", "prev", "go back", "last song", "last track"]) {
                Some("previous")
            } else if has(&["mute", "silence"]) {
                Some("mute")
            } else if has(&["play", "pause", "stop", "resume"]) {
                Some("play_pause")
            } else {
                None
            };
            p.text = match from_words {
                Some(a) => a.into(),
                None if MEDIA.contains(&p.text.as_str()) => p.text.clone(),
                None => "play_pause".into(),
            };
        }
        "mic" => {
            let unmute = has(&["unmute", "back on", "turn on", "switch on", "enable"]);
            let mute = has(&["mute", "turn off", "switch off", "disable"]);
            p.text = if unmute || (!mute && p.text == "unmute") { "unmute" } else { "mute" }.into();
        }
        "brightness" if p.count == 0 => {
            p.count = if has(&["dim", "darker", "lower", "down", "reduce"]) { 30 } else { 80 };
        }
        _ => {}
    }
    p
}

// ------------------------------------------------------------------ doing it

fn run(m: &Value, p: &Plan) {
    match p.tool.as_str() {
        "find" | "list" => find_files(m, p),
        "search" => content_search(m, p),
        "watch" => watch(m, p),
        "pick" => {
            let act = last_options().lock().unwrap().1.get(p.count as usize - 1).cloned();
            match act {
                Some(a) => {
                    log(&format!("picked {}: {}", p.count, a.label()));
                    let done = a.run();
                    if !done.is_empty() {
                        reply_to(m, &done);
                    }
                }
                None => reply_to(m, "That number isn't one of the options. Tap one, or tell me which in your own words."),
            }
        }
        // a question back, with answers you can tap
        "ask" => {
            let q = if p.say.is_empty() { "Can you tell me a bit more about what you need?".to_string() } else { p.say.clone() };
            if p.options.is_empty() {
                reply_to(m, &q);
            } else {
                choose(m, &q, p.options.iter().map(|o| Act::Say(o.clone())).collect());
            }
        }
        "read_text" => read_text(m, p),
        "screenshot" => screenshot(m, if p.ask.is_empty() || wants_shot_count(&p.ask) { p.count } else { 0 }, &p.text),
        "usage" => reply_to(m, &usage()),
        // in the window in front
        "do" => {
            if win::is_locked() {
                return reply_to(m, LOCKED);
            }
            if let Some(t) = phone_did(m, super::tasks::Did::Say(p.text.clone())) {
                reply_done(m, &t);
            }
        }
        "type" => {
            if win::is_locked() {
                return reply_to(m, "The PC is locked, so I can't type anything until you unlock it.");
            }
            let Some(act) = to_type(&p.text) else { return operate(m, p) };
            if let Some(t) = phone_did(m, super::tasks::Did::Screen(act)) {
                super::screen::dictated(); // (what's said at the PC next isn't more of it)
                reply_done(m, &t);
            }
        }
        "status" => reply_to(m, &status(&p.ask)),
        "clipboard_get" => match win::clipboard_text() {
            Some((_, f)) if f.private() => reply_to(m, "What's copied is marked private (a password manager, say), so I won't send it."),
            Some((t, _)) if !t.trim().is_empty() => reply_to(m, &format!("📋 {}", t.chars().take(3900).collect::<String>())),
            _ => reply_to(m, "There's no text on the PC's clipboard."),
        },
        "clipboard_set" if !p.text.is_empty() => confirm(m, Act::Clipboard(p.text.clone())),
        "open" if !p.text.is_empty() => match resolve_open(&p.text) {
            // opening is harmless and you asked for it: no Allow button
            Some((label, target)) => {
                log(&format!("open {label}: {target}"));
                reply_done(m, &Act::Open { label, target }.run())
            }
            None => reply_to(m, &format!("I couldn't find an app called “{}” on the PC.", p.text)),
        },
        "media" => {
            let a = if MEDIA.contains(&p.text.as_str()) { p.text.as_str() } else { "play_pause" };
            if a == "play_pause" {
                return reply_to(m, &play_or_pause(&p.ask));
            }
            media_key(a);
            reply_to(m, match a {
                "next" => "⏭ Next",
                "previous" => "⏮ Previous",
                "mute" => "🔇 Sound muted / unmuted",
                "volume_up" => "🔊 Louder",
                "volume_down" => "🔉 Quieter",
                _ => "⏯ Play / pause",
            });
        }
        "mic" => {
            let mute = p.text != "unmute";
            match win::mic_mute(Some(mute)) {
                Ok(_) => reply_to(m, if mute { "🎙 Mic muted" } else { "🎙 Mic on" }),
                Err(e) => reply_to(m, &format!("Couldn't change the mic: {e}")),
            }
        }
        "brightness" => {
            let pct = p.count.min(100);
            let mut done = 0;
            for s in crate::bright::list().into_iter().filter(|s| s.level.is_some()) {
                if crate::bright::set(&s.id, pct).is_ok() {
                    done += 1;
                }
            }
            reply_to(m, &if done > 0 { format!("☀️ Brightness {pct}%") } else { "I can't change the brightness of these screens.".into() });
        }
        "lock" => confirm(m, Act::Lock),
        "control" => control(m, p),
        // runs for minutes or hours: never on the worker
        "claude" => {
            let (m, ask, task, place) = (m.clone(), p.ask.clone(), p.text.clone(), p.name.clone());
            std::thread::spawn(move || super::claude::handle(&m, &ask, &task, &place));
        }
        "pc" => operate(m, p),
        "reply" if cant(&p.say) || guesses_about_pc(&p.ask, &p.say) => operate(m, p),
        "note" if !p.text.is_empty() => {
            notify::text_to_pc(&p.text);
            notify::react_ok(m);
            remember(false, &format!("(showed “{}” on the PC)", p.text));
        }
        "help" => reply_to(m, HELP),
        _ => reply_to(m, &if p.say.is_empty() { HELP.to_string() } else { super::mind::only_words(&p.say, &p.ask) }),
    }
}

/// Windows itself (control.rs): your own words first, then the model's wording, whose nearest
/// Settings pages are offered when nothing fits exactly.
/// "which screen is chrome on", "is bluetooth on?": asking, not telling (a request worded as a
/// question, "can you turn on dark mode", isn't one).
pub(super) fn is_question(ask: &str) -> bool {
    let t = no_filler(ask);
    // "can you mute it" is an order; "can you see the screen" isn't (it minimized every window,
    // 2026-12-16)
    let w: Vec<&str> = t.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    if let ["can" | "could" | "will" | "would", "you", rest @ ..] = w.as_slice() {
        let v = rest.iter().find(|w| !["still", "also", "even", "actually", "really", "ever", "always"].contains(w));
        return v.is_some_and(|v| ["see", "hear", "feel", "know", "understand", "remember", "recognise", "recognize", "notice", "sense", "think", "learn", "be"].contains(v));
    }
    let first = t.split(|c: char| !c.is_alphanumeric() && c != '\'').find(|w| !w.is_empty()).unwrap_or("");
    // ("can you" is cut off before the quick commands look: "see if chrome is minimized")
    let asking = |x: &&str| ["if", "whether", "what", "which", "how", "where", "who", "why"].contains(x);
    if match w.as_slice() {
        ["see" | "hear" | "know", rest @ ..] => rest.iter().take(3).any(|x| asking(x) || ["the", "my", "this"].contains(x)),
        ["tell", "me", x, ..] | ["check" | "tell", x, ..] => asking(x),
        _ => false,
    } {
        return true;
    }
    // "do you know…" asks; "do the lights" and "do it again" tell
    if let ["do", x, ..] = w.as_slice() {
        return ["i", "you", "we", "they", "these", "those", "any", "people"].contains(x);
    }
    ["which", "what", "what's", "whats", "where", "where's", "who", "why", "how", "when", "is", "are", "am", "does", "did", "do", "has", "have"].contains(&first) && !t.starts_with("how about")
}

/// Said aloud, a request often starts with "uh", "so", "hey buddy".
fn no_filler(ask: &str) -> String {
    let t = ask.trim().to_lowercase().replace('’', "'");
    let mut t = t.as_str();
    while let Some((w, rest)) = t.split_once(' ') {
        if !["uh", "um", "uhm", "er", "so", "well", "hey", "hi", "buddy", "ok", "okay", "and", "but", "oh", "yeah", "then", "also", "now", "wait"].contains(&w.trim_matches(|c: char| !c.is_alphanumeric())) {
            break;
        }
        t = rest.trim_start();
    }
    t.to_string()
}

/// "Look at my screen and tell me what's on it", "what's on my screen": an answer takes looking, and
/// looking changes nothing.
fn wants_look(ask: &str) -> bool {
    let t = no_filler(ask);
    let w: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let w = match w.as_slice() {
        ["please", rest @ ..] | ["can" | "could" | "would" | "will", "you", "please", rest @ ..] | ["can" | "could" | "would" | "will", "you", rest @ ..] => rest,
        w => w,
    };
    let looks = is_question(ask) || w.first().is_some_and(|f| ["look", "describe", "read", "see", "check", "tell"].contains(f));
    // ("look at my screen and close everything" is more than looking)
    let only = w.split(|x| ["and", "then"].contains(x)).skip(1).filter_map(|c| c.first()).all(|f| ["tell", "describe", "explain", "say", "read", "summarize", "summarise", "what", "whats", "let"].contains(f));
    looks && only && w.iter().any(|x| ["screen", "screens"].contains(x))
}
/// He's told to look (look.rs): the names of the open windows won't do for an answer.
pub(super) fn told_to_look(ask: &str) -> bool {
    let t = no_filler(ask).replace('\'', "");
    let w: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let whats_on = w.first().is_some_and(|f| ["what", "whats"].contains(f)) && w.windows(3).any(|x| x[0] == "on" && ["my", "the", "this"].contains(&x[1]) && x[2] == "screen");
    wants_look(ask) && (whats_on || w.iter().any(|w| ["look", "describe", "read"].contains(w)))
}

/// "Can you see me?", "what are you?": about him, not the PC.
pub(super) fn about_him(ask: &str) -> bool {
    let t = no_filler(ask);
    let w: Vec<&str> = t.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    (is_question(ask) || ["can", "could"].contains(w.first().unwrap_or(&""))) && w.iter().take(4).any(|w| ["you", "your", "you're"].contains(w))
}

/// "Can you see the screen?", "are you watching what I'm doing?": what he'd see, said at once.
pub(super) fn sees_screen(ask: &str) -> Option<String> {
    let t = no_filler(ask).replace('\'', "");
    if ["can you hear me", "do you hear me", "are you hearing me", "can you hear me now", "are you listening", "are you there"].contains(&t.trim_end_matches(['?', '.', '!']).trim()) {
        return Some("Loud and clear!".into());
    }
    let w: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let ["can" | "could" | "do" | "are" | "will", "you", rest @ ..] = w.as_slice() else { return None };
    const MAY: &[&str] = &["see", "seeing", "look", "looking", "at", "watch", "watching", "view", "able", "to", "the", "my", "this", "screen", "screens", "display", "monitor", "desktop", "window", "windows", "what", "whats", "is", "on", "im", "i", "am", "doing", "right", "now", "here", "everything", "all", "things", "still", "actually", "really", "happening", "buddy", "or", "not"];
    if !rest.iter().all(|w| MAY.contains(w)) || !rest.iter().any(|w| ["see", "seeing", "look", "looking", "watch", "watching", "view"].contains(w)) || !rest.iter().any(|w| ["screen", "screens", "display", "monitor", "desktop", "window", "windows", "im", "am", "everything"].contains(w)) {
        return None;
    }
    Some(match super::screen::front() {
        Some(f) if f.remote => "There's a remote desktop in front, and I never look inside those. Everything else I can see when you ask.".into(),
        Some(f) => {
            let title: String = f.title.chars().take(60).collect();
            let what = if title.trim().is_empty() || title == f.app { String::new() } else { format!(", on “{}”", title.trim()) };
            format!("Yes, when you ask me to look. You're in {}{what}. Want me to read something on it?", f.app)
        }
        None => "Yes, when you ask me to look. There's no window open right now.".into(),
    })
}

/// Every window going down is only ever what you asked for in so many words.
fn too_much(o: &super::control::Outcome, ask: &str) -> bool {
    use super::control::{Cmd, Outcome};
    let a = ask.to_lowercase();
    matches!(o, Outcome::Run(Cmd::Win { label, .. }) if label == "every window") && !["desktop", "everything", "every", "all", "clear", "clean", "empty", "wallpaper", "hide", "away", "minimi"].iter().any(|w| a.contains(w))
}

/// "Close notepad and calculator" → "close notepad", "close calculator".
fn one_each(ask: &str) -> Option<Vec<String>> {
    let b = super::voice::bare(ask);
    let (verb, rest) = b.split_once(' ')?;
    let parts: Vec<&str> = rest.split(',').flat_map(|x| x.split(" and ")).map(|x| x.trim().trim_start_matches("and ").trim()).filter(|x| !x.is_empty()).collect();
    // (each a name, not an order of its own: "close notepad and open chrome")
    let own = |x: &&str| ["open", "close", "minimize", "minimise", "maximize", "maximise", "send", "type", "click", "play", "start", "go", "tell", "take", "then", "switch", "turn", "put", "move", "show", "mute"].contains(&x.split(' ').next().unwrap_or("").to_lowercase().as_str());
    (2..=5).contains(&parts.len()).then_some(())?;
    (!parts.iter().any(own)).then(|| parts.iter().map(|x| format!("{verb} {x}")).collect())
}

fn control(m: &Value, p: &Plan) {
    use super::control::{plan, plan_loose, Cmd, Outcome};
    // "I didn't ask you to…": put back what it just did (rules)
    if p.text == "undo" {
        let done = match plan("undo") {
            Some(Outcome::Run(c)) => c.run(),
            _ => "There's nothing to put back.".into(),
        };
        return reply_to(m, &format!("Sorry about that. {done}"));
    }
    let o = plan(&p.ask).unwrap_or_else(|| plan_loose(if p.text.is_empty() { &p.ask } else { &p.text }));
    // a question never changes anything ("which screen is deskbud on?" once minimized every
    // window, 2026-12-14): looking things up and opening pages only, else the doer finds it out
    if is_question(&p.ask) {
        let changes = |c: &Cmd| !matches!(c, Cmd::Info(_) | Cmd::Settings { .. } | Cmd::Folder { .. });
        let unsafe_ = match &o {
            Outcome::Run(c) | Outcome::Confirm(c) => changes(c),
            Outcome::Choose(..) => true,
            Outcome::Say(_) => false,
        };
        if unsafe_ {
            log("control: a question, not an order: to the doer");
            return operate(m, p);
        }
    }
    // "minimize notepad and calculator": nothing is called all that, so each on its own
    if matches!(&o, Outcome::Say(t) if t.starts_with("Nothing called")) {
        if let Some(each) = one_each(&p.ask) {
            for ask in each {
                control(m, &Plan { text: ask.clone(), ask, ..Plan::new("control") });
            }
            return;
        }
    }
    match o {
        Outcome::Run(c @ (Cmd::Win { .. } | Cmd::Settings { .. } | Cmd::Folder { .. })) => reply_done(m, &c.run()),
        Outcome::Run(c) => reply_to(m, &c.run()),
        Outcome::Confirm(c) => confirm(m, Act::Control(c)),
        Outcome::Choose(q, cs) => choose(m, &q, cs.into_iter().map(Act::Control).collect()),
        // nothing in the library does it: Claude does it on the PC
        Outcome::Say(t) if t.starts_with("I can't") => operate(m, p),
        Outcome::Say(t) => reply_to(m, &t),
    }
}

/// Anything the quick actions here can't do: worked out and done step by step by the local
/// model (doer.rs).
fn operate(m: &Value, p: &Plan) {
    let task = if p.ask.trim().is_empty() { p.text.clone() } else { p.ask.clone() };
    super::doer::run(m, &task);
}

/// Open an app, site or folder by name (the doer's open step); None if nothing has that name.
pub(super) fn open_target(what: &str) -> Option<String> {
    let (label, target) = resolve_open(what)?;
    log(&format!("open {label}: {target}"));
    Some(Act::Open { label, target }.run())
}

pub(super) fn send_file_pub(m: &Value, path: &Path) {
    send_file(m, path)
}

/// ✅ / ❌ for a step the doer wants to take (doer.rs waits for it).
pub(super) fn ask_doer_perm(doer_id: u64, q: &str) {
    let id = next_id();
    pending().lock().unwrap().insert(id, (Act::DoerPerm { id: doer_id, q: q.to_string() }, Instant::now()));
    let row = vec![json!({ "text": "✅ Allow", "callback_data": format!("ag:y:{id}") }), json!({ "text": "❌ Deny", "callback_data": format!("ag:n:{id}") })];
    let chat = notify::linked_chat().unwrap_or(0);
    let text: String = q.chars().take(3900).collect();
    if let Err(e) = notify::bot_call("sendMessage", json!({ "chat_id": chat, "text": text, "reply_markup": { "inline_keyboard": [row] } }), 20) {
        log(&format!("couldn't ask: {e}"));
    }
}

/// A reply to a question that states things about your PC it never looked at ("There isn't a
/// standard app that starts with 'Windows' on your PC"): the doer looks instead.
fn guesses_about_pc(ask: &str, say: &str) -> bool {
    let s = say.to_lowercase();
    is_question(ask) && ["your pc", "your computer", "your laptop", "on your", "installed", "your desktop", "your screen", "your files", "your folder"].iter().any(|w| s.contains(w))
}

/// A reply that only says it can't: the model didn't see a tool for it, so Claude tries.
fn cant(say: &str) -> bool {
    let s = say.trim_start().to_lowercase();
    ["i can't", "i cannot", "i can not", "i don't have", "i do not have", "i'm unable", "i am unable", "i'm not able", "i am not able", "unfortunately, i can", "sorry, i can't", "i apologize, but"].iter().any(|w| s.starts_with(w))
}

const HELP: &str = "Ask me in your own words, by text or voice note. For example:\n\
• send me the last image I downloaded\n\
• latest 3 screenshots\n\
• the invoice pdf\n\
• the picture of a person standing on a wall (/index: how far I've got looking inside your files)\n\
• send me the text from notepad\n\
• what did I download today? (then send 2)\n\
• tell me when the download finishes / when the build is done / if anyone uses my PC (/watches to see them)\n\
• how many apps are open?\n\
• screenshot, screenshot of screen 2, screenshot of chrome\n\
• click save, press escape, close the gmail tab\n\
• type yes and enter, type run the tests in claude and send it\n\
• /sessions: pick one of your Claude sessions and write to it\n\
• how much claude usage is left? (or /usage)\n\
• battery\n\
• what did I copy?\n\
• open my music app / open youtube.com\n\
• pause, next, volume up, mute mic\n\
• brightness 40\n\
• lock my pc\n\
• dark mode on, bluetooth off, volume 30, minimize chrome, snap vs code left, what's using my RAM, restart (/pc for all of it)\n\
A link or a note to self shows up on the PC. Locking and copying ask you first.\n\
To talk to Claude Code: reply to its message (swipe left on it), or start with claude:\n\
/agent off: just pass things on to the PC.";

// ---- files

const KINDS: &[(&str, &[&str])] = &[
    ("image", &["png", "jpg", "jpeg", "webp", "gif", "bmp", "heic", "avif", "tif", "tiff"]),
    ("video", &["mp4", "mkv", "mov", "avi", "webm", "m4v", "wmv"]),
    ("pdf", &["pdf"]),
    ("document", &["pdf", "doc", "docx", "xls", "xlsx", "xlsm", "ppt", "pptx", "txt", "csv", "md", "rtf", "odt", "ods", "odp"]),
    ("audio", &["mp3", "wav", "m4a", "ogg", "flac", "aac", "opus", "wma"]),
    ("archive", &["zip", "rar", "7z", "tar", "gz", "tgz"]),
];

fn kind_ok(kind: &str, path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ["crdownload", "part", "tmp", "partial", "download", "ini", "lnk"].contains(&ext.as_str()) {
        return false;
    }
    match KINDS.iter().find(|(k, _)| *k == kind) {
        Some((_, exts)) => exts.contains(&ext.as_str()),
        None => true,
    }
}

/// Every word of `name` is in the file's name ("invoice march" matches "Acme Invoice - March.pdf").
fn name_ok(name: &str, path: &Path) -> bool {
    let file = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let file: String = file.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).all(|w| file.contains(w))
}

pub(super) fn desktop_path() -> PathBuf {
    desktop_dir()
}

fn desktop_dir() -> PathBuf {
    let od = std::env::var("OneDrive").map(|d| PathBuf::from(d).join("Desktop"));
    match od {
        Ok(d) if d.is_dir() => d,
        _ => PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Desktop"),
    }
}

pub(super) fn folders(f: &str) -> Vec<(String, PathBuf)> {
    let all = [
        ("Downloads", win::downloads_dir()),
        ("Screenshots", win::screenshots_dir()),
        ("Pictures", win::pictures_dir()),
        ("Documents", win::documents_dir()),
        ("Desktop", desktop_dir()),
    ];
    all.into_iter().filter(|(n, _)| f == "any" || n.to_lowercase() == f).map(|(n, p)| (n.to_string(), p)).collect()
}

/// From when to when "today", "last_week", "last_month"… is, in local time (None: any time).
pub(super) fn when_range(when: &str) -> Option<(SystemTime, SystemTime)> {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let now = SystemTime::now();
    let day = Duration::from_secs(86_400);
    let today = now - Duration::from_secs(t.wHour as u64 * 3600 + t.wMinute as u64 * 60 + t.wSecond as u64);
    let week = today - day * ((t.wDayOfWeek as u32 + 6) % 7); // Monday
    let month = today - day * (t.wDay as u32 - 1);
    let (y, mo) = if t.wMonth == 1 { (t.wYear - 1, 12) } else { (t.wYear, t.wMonth - 1) };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let prev_days = match mo {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let last_month = month - day * prev_days;
    let later = now + day;
    Some(match when {
        "today" => (today, later),
        "yesterday" => (today - day, today),
        "this_week" => (week, later),
        "last_week" => (week - day * 7, week),
        "this_month" => (month, later),
        "last_month" => (last_month, month),
        "older" => (SystemTime::UNIX_EPOCH, last_month),
        _ => return None,
    })
}

/// " from yesterday", " from last month"…, for messages.
fn when_words(when: &str) -> &'static str {
    match when {
        "today" => " from today",
        "yesterday" => " from yesterday",
        "this_week" => " from this week",
        "last_week" => " from last week",
        "this_month" => " from this month",
        "last_month" => " from last month",
        "older" => " from before last month",
        _ => "",
    }
}

/// Newest first, up to `count`. Looks 3 folders deep (the organiser sorts Downloads into subfolders).
fn search(folder: &str, kind: &str, name: &str, when: &str, count: usize) -> Vec<(PathBuf, SystemTime, u64)> {
    let range = when_range(when);
    let mut found: Vec<(PathBuf, SystemTime, u64)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut budget = 30_000usize;
    for (_, root) in folders(folder) {
        let mut stack = vec![(root, 0u32)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                budget = budget.saturating_sub(1);
                if budget == 0 {
                    break;
                }
                let p = e.path();
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with('.') || n.starts_with('~') {
                    continue;
                }
                let Ok(md) = e.metadata() else { continue };
                if md.is_dir() {
                    if depth < 3 && !["node_modules", ".git", "$RECYCLE.BIN"].contains(&n.as_str()) {
                        stack.push((p, depth + 1));
                    }
                    continue;
                }
                let modified = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                if range.is_some_and(|(from, to)| modified < from || modified >= to) {
                    continue;
                }
                if kind_ok(kind, &p) && name_ok(name, &p) && seen.insert(p.clone()) {
                    found.push((p, modified, md.len()));
                }
            }
        }
    }
    found.sort_by(|a, b| b.1.cmp(&a.1));
    found.truncate(count);
    found
}

fn ago(t: SystemTime) -> String {
    let s = SystemTime::now().duration_since(t).map(|d| d.as_secs()).unwrap_or(0);
    match s {
        0..=89 => "just now".into(),
        90..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        86_400..=172_799 => "yesterday".into(),
        _ => format!("{} days ago", s / 86_400),
    }
}

fn size(b: u64) -> String {
    if b >= 1_000_000_000 {
        format!("{:.1} GB", b as f64 / 1_000_000_000.0)
    } else if b >= 1_000_000 {
        format!("{:.1} MB", b as f64 / 1_000_000.0)
    } else {
        format!("{} KB", (b / 1000).max(1))
    }
}

/// The options shown last ("which one?", a list), for "2" or "the second one" (15 minutes).
fn last_options() -> &'static Mutex<(Option<Instant>, Vec<Act>)> {
    static L: OnceLock<Mutex<(Option<Instant>, Vec<Act>)>> = OnceLock::new();
    L.get_or_init(|| Mutex::new((None, Vec::new())))
}

fn has_options() -> bool {
    let g = last_options().lock().unwrap();
    g.0.is_some_and(|t| t.elapsed() < MEMORY) && !g.1.is_empty()
}

fn set_options(acts: &[Act]) {
    *last_options().lock().unwrap() = (Some(Instant::now()), acts.to_vec());
}

/// Words that say "the newest" ("send the last pdf"): no need to ask which.
fn wants_newest(ask: &str) -> bool {
    let a = ask.to_lowercase();
    a.split(|c: char| !c.is_alphanumeric()).any(|w| ["last", "latest", "newest", "recent", "recently", "just", "new", "most"].contains(&w))
}

fn find_files(m: &Value, p: &Plan) {
    let list = p.tool == "list";
    // "a pdf from downloads" with several there: which one? ("the last pdf", "3 pdfs": no need)
    let ask_which = !list && p.count <= 1 && !wants_newest(&p.ask);
    let limit = if list { p.count.clamp(1, 10) as usize } else if ask_which { 30 } else { p.count.clamp(1, 5) as usize };
    let found = search(&p.folder, &p.kind, &p.name, &p.when, limit);
    let what = match p.kind.as_str() {
        "any" => "file",
        "image" => "image",
        "pdf" => "PDF",
        "video" => "video",
        "document" => "document",
        "audio" => "audio file",
        "archive" => "zip",
        _ => "file",
    };
    let place = if p.folder == "any" { "Downloads, Desktop, Documents or Pictures".to_string() } else { folders(&p.folder).first().map(|f| f.0.clone()).unwrap_or_default() };
    let when = when_words(&p.when);
    let named = if p.name.is_empty() { String::new() } else { format!(" with “{}” in the name", p.name) };
    if found.is_empty() && !list && !p.name.is_empty() && super::index::ready() {
        // no file with that name: maybe one that's about it ("my passport" → a photo of it)
        log(&format!("no file named {:?}; searching inside files", p.name));
        return content_search(m, &Plan { tool: "search".into(), text: p.name.clone(), ..p.clone() });
    }
    if found.is_empty() {
        return reply_to(m, &format!("I found no {what}{named}{when} in {place}. Want me to look somewhere else, or for something else?"));
    }
    let acts: Vec<Act> = found.iter().map(|(path, t, _)| Act::SendFile { path: path.clone(), label: format!("{} · {}", path.file_name().unwrap_or_default().to_string_lossy(), ago(*t)) }).collect();
    if list {
        set_options(&acts);
        let mut s = String::new();
        for (i, (path, t, b)) in found.iter().enumerate() {
            s += &format!("{}. {} · {} · {}\n", i + 1, path.file_name().unwrap_or_default().to_string_lossy(), size(*b), ago(*t));
        }
        s += "\nSend a number and I'll send you that file.";
        let head = if p.say.is_empty() { String::new() } else { format!("{}\n\n", p.say) };
        let text = format!("{head}{s}");
        // pictures: show them, numbered, with the list under them
        let pics: Vec<(usize, Option<PathBuf>)> = found.iter().enumerate().map(|(i, (path, _, _))| (i + 1, is_picture(path).then(|| path.clone()))).collect();
        if pics.iter().filter(|p| p.1.is_some()).count() * 2 >= pics.len() && text.chars().count() <= 1000 {
            if let Some(jpg) = contact_sheet(&pics) {
                let mut extra = vec![("caption", text.clone())];
                if !m["message_id"].is_null() {
                    extra.push(("reply_parameters", json!({ "message_id": m["message_id"], "allow_sending_without_reply": true }).to_string()));
                }
                if notify::bot_upload("sendPhoto", "photo", "list.jpg", &jpg, &extra).is_ok() {
                    log(&format!("→ (sheet) {}", text.chars().take(300).collect::<String>()));
                    remember(false, &text);
                    return;
                }
            }
        }
        return reply_to(m, &text);
    }
    if ask_which && found.len() > 1 {
        let n = if found.len() >= limit { format!("lots of {what}s") } else { format!("{} {what}s", found.len()) };
        return choose(m, &format!("I found {n}{named}{when} in {place}. Which one? (newest first)"), acts);
    }
    for (path, _, _) in &found {
        send_file(m, path);
    }
}

/// "The picture of a person on a wall": the files whose content (captions, text) matches.
fn content_search(m: &Value, p: &Plan) {
    let q = if p.text.trim().is_empty() { p.name.trim() } else { p.text.trim() };
    if q.is_empty() {
        return reply_to(m, "What should I look for? Tell me what's in the picture, or what the document is about.");
    }
    if !super::index::ready() {
        return reply_to(m, &format!("I can't look inside your files yet. {}", super::index::status_line()));
    }
    let what = match p.kind.as_str() {
        "image" => "picture",
        "pdf" => "PDF",
        "document" => "document",
        _ => "file",
    };
    let hits = match super::index::search(q, &p.kind, when_range(&p.when)) {
        Ok(h) => h,
        Err(e) => return reply_to(m, &format!("The search didn't work: {e}")),
    };
    log(&format!("search {q:?}: {}", hits.iter().take(4).map(|h| format!("{:.2} {}", h.score, h.path.file_name().unwrap_or_default().to_string_lossy())).collect::<Vec<_>>().join(", ")));
    if hits.is_empty() {
        let left = super::index::not_yet(&p.kind);
        let more = if left > 0 { format!(" I haven't looked inside {left} of your {what}s yet, so it may be one of those: I look through them while you're away from the PC (send /index to see how far I've got).") } else { String::new() };
        return reply_to(m, &format!("I couldn't find a {what} with “{q}” in it.{more}"));
    }
    let short = |t: &str| {
        let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.chars().count() > 110 { format!("{}…", t.chars().take(110).collect::<String>().trim_end()) } else { t }
    };
    if super::index::clear_winner(&hits) {
        let h = &hits[0];
        reply_to(m, &format!("Found it: {}", short(&h.text)));
        return send_file(m, &h.path);
    }
    let acts: Vec<Act> = hits
        .iter()
        .map(|h| Act::SendFile { path: h.path.clone(), label: format!("{} · {}", h.path.file_name().unwrap_or_default().to_string_lossy(), ago(SystemTime::UNIX_EPOCH + Duration::from_secs(h.mtime))) })
        .collect();
    let mut question = if super::index::sure(&hits[0]) {
        format!("These look closest to “{q}”. Which one?\n")
    } else {
        format!("I didn't find a clear match for “{q}”. The closest I have:\n")
    };
    for (i, h) in hits.iter().take(PAGE).enumerate() {
        question += &format!("\n{}. {}", i + 1, short(&h.text));
    }
    choose(m, &question, acts);
}

fn send_file(m: &Value, path: &Path) {
    if let Err(e) = send_to_you(path) {
        reply_to(m, &e);
    }
}
/// A file into your linked chat. Err: what to say.
pub(super) fn send_to_you(path: &Path) -> Result<(), String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    let md = match std::fs::metadata(path) {
        Ok(md) => md,
        Err(_) => return Err(format!("{name} isn't there any more.")),
    };
    if md.is_dir() {
        return Err(format!("{name} is a folder: I can only send files. Tell me which one in it."));
    }
    if md.len() > 50 * 1024 * 1024 {
        return Err(format!("{name} is {}: Telegram lets a bot send files up to 50 MB.", size(md.len())));
    }
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) => return Err(format!("Couldn't read {name}: {e}")),
    };
    let modified = md.modified().map(ago).unwrap_or_default();
    let place = path.parent().map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string()).unwrap_or_default();
    let caption = format!("{name}\n{place} · {} · {modified}", size(md.len()));
    match notify::bot_upload("sendDocument", "document", &name, &data, &[("caption", caption)]) {
        Ok(_) => {
            log(&format!("→ sent file {}", path.display()));
            remember(false, &format!("(sent the file {name})"));
            Ok(())
        }
        Err(e) => Err(format!("Couldn't send {name}: {e}")),
    }
}

// ---- text in an app (a Notepad note)

/// "word" → winword.exe, "vs code" → code.exe…: the exe names to look for.
fn app_exes(app: &str) -> Vec<String> {
    let a = app.trim().to_lowercase();
    let a = a.trim_end_matches(".exe");
    let list: &[&str] = match a {
        "" | "notepad" | "notes" | "note" | "notepad app" => &["notepad.exe"],
        "word" | "ms word" | "microsoft word" => &["winword.exe"],
        "excel" => &["excel.exe"],
        "vs code" | "vscode" | "code" | "visual studio code" => &["code.exe"],
        "notepad++" => &["notepad++.exe"],
        "sticky notes" | "sticky" => &["microsoft.notes.exe"],
        "wordpad" => &["wordpad.exe"],
        _ => return vec![format!("{}.exe", a.replace(' ', ""))],
    };
    list.iter().map(|s| s.to_string()).collect()
}

/// Top-level windows of these exes, minimized ones too: (hwnd, title).
fn app_windows(exes: &[String]) -> Vec<(isize, String)> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindow, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, GW_OWNER};
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let v = &mut *(l.0 as *mut Vec<(isize, u32, String)>);
        if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).map_or(true, |o| o.0.is_null()) {
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(h, &mut buf);
            if n > 0 {
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                v.push((h.0 as isize, pid, String::from_utf16_lossy(&buf[..n as usize])));
            }
        }
        BOOL(1)
    }
    let mut v: Vec<(isize, u32, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v.into_iter()
        .filter(|(_, pid, _)| {
            let exe = win::process_name(*pid).to_lowercase();
            exes.iter().any(|e| exe.ends_with(e.as_str()))
        })
        .map(|(h, _, t)| (h, t))
        .collect()
}

/// A Notepad tab's name without Notepad's state words ("Questions. Modified." → "Questions").
fn tab_label(name: &str) -> String {
    let mut n = name.trim().to_string();
    for s in [". Modified.", ". Unsaved.", " Modified.", ". Saved."] {
        if let Some(x) = n.strip_suffix(s) {
            n = x.to_string();
        }
    }
    n.trim().to_string()
}

fn words_in(words: &str, hay: &str) -> usize {
    let h = hay.to_lowercase();
    words.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1 && h.contains(w)).count()
}

fn read_text(m: &Value, p: &Plan) {
    if remote_on_screen() && crate::win::names_remote_desktop(&p.text) {
        return reply_to(m, "I don't read anything from a remote desktop.");
    }
    let exes = app_exes(&p.text);
    let app_name = if p.text.trim().is_empty() { "Notepad".to_string() } else { p.text.trim().to_string() };
    // every window of that app, and in Notepad every tab
    let mut acts: Vec<(Act, bool)> = Vec::new();
    let mut wins = app_windows(&exes);
    // Notepad keeps its tabs when closed: open it and they come back
    if wins.is_empty() && exes == ["notepad.exe"] && win::shell_open("notepad.exe") {
        log("read_text: Notepad was closed; opening it");
        let t = Instant::now();
        while wins.is_empty() && t.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(500));
            wins = app_windows(&exes);
        }
        std::thread::sleep(Duration::from_millis(800)); // its tabs load just after the window
        wins = app_windows(&exes);
    }
    for (hwnd, title) in wins {
        let tabs = uia::tabs(hwnd);
        if tabs.len() > 1 {
            for (name, selected) in tabs {
                let label = tab_label(&name);
                acts.push((Act::Read { hwnd, tab: Some(name), label }, selected));
            }
        } else {
            let label = title.trim_end_matches(" - Notepad").trim_start_matches('*').to_string();
            acts.push((Act::Read { hwnd, tab: None, label }, true));
        }
    }
    if acts.is_empty() {
        return reply_to(m, &format!("{app_name} isn't open on the PC, so there's no text to send. Open it there, or ask me for a file instead."));
    }
    // the words you said pick it ("the note about the nightly build")
    if !p.name.is_empty() {
        let best = acts.iter().map(|(a, _)| words_in(&p.name, &a.label())).max().unwrap_or(0);
        if best > 0 {
            acts.retain(|(a, _)| words_in(&p.name, &a.label()) == best);
        }
    }
    if acts.len() == 1 {
        let (a, _) = acts.remove(0);
        let done = a.run();
        if !done.is_empty() {
            reply_to(m, &done);
        }
        return;
    }
    // the open one first
    acts.sort_by_key(|(_, sel)| !*sel);
    let n = acts.len();
    let list = acts
        .into_iter()
        .map(|(a, sel)| match a {
            Act::Read { hwnd, tab, label } if sel => Act::Read { hwnd, tab, label: format!("{label}  (open now)") },
            a => a,
        })
        .collect();
    choose(m, &format!("You have {n} notes open in {app_name}. Which one should I send?"), list);
}

/// Send a note's text: as a message, or as a .txt when it's too long for one.
fn send_text_block(label: &str, text: &str) -> String {
    let t = text.trim_end();
    if t.trim().is_empty() {
        return format!("“{label}” is empty.");
    }
    remember(false, &format!("(sent the text of “{label}”)"));
    if t.chars().count() <= 3800 {
        return format!("📝 {label}\n\n{t}");
    }
    let name: String = label.chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-').take(50).collect();
    let name = if name.trim().is_empty() { "Note".to_string() } else { name.trim().to_string() };
    match notify::bot_upload("sendDocument", "document", &format!("{name}.txt"), t.as_bytes(), &[("caption", format!("📝 {label} ({} characters)", t.chars().count()))]) {
        Ok(_) => String::new(),
        Err(e) => format!("Couldn't send it: {e}"),
    }
}

/// UI Automation: Notepad's tabs, and the text in a window (or one of its tabs).
mod uia {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::*;

    fn auto() -> Option<IUIAutomation> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        }
    }

    fn all(a: &IUIAutomation, el: &IUIAutomationElement, ct: UIA_CONTROLTYPE_ID) -> Vec<IUIAutomationElement> {
        unsafe {
            let Ok(cond) = a.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(ct.0)) else { return Vec::new() };
            let Ok(arr) = el.FindAll(TreeScope_Descendants, &cond) else { return Vec::new() };
            (0..arr.Length().unwrap_or(0)).filter_map(|i| arr.GetElement(i).ok()).collect()
        }
    }

    fn name(e: &IUIAutomationElement) -> String {
        unsafe { e.CurrentName().map(|b| b.to_string()).unwrap_or_default() }
    }

    fn selected(e: &IUIAutomationElement) -> bool {
        unsafe { e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).and_then(|p| p.CurrentIsSelected()).is_ok_and(|b| b.as_bool()) }
    }

    fn select(e: &IUIAutomationElement) -> bool {
        unsafe { e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).and_then(|p| p.Select()).is_ok() }
    }

    /// The window's tabs (name, open now); none for a window without tabs.
    pub fn tabs(hwnd: isize) -> Vec<(String, bool)> {
        let Some(a) = auto() else { return Vec::new() };
        unsafe {
            let Ok(w) = a.ElementFromHandle(HWND(hwnd as *mut _)) else { return Vec::new() };
            all(&a, &w, UIA_TabItemControlTypeId).iter().map(|t| (name(t), selected(t))).filter(|(n, _)| !n.is_empty()).collect()
        }
    }

    fn doc_text(a: &IUIAutomation, w: &IUIAutomationElement) -> Option<String> {
        unsafe {
            for ct in [UIA_DocumentControlTypeId, UIA_EditControlTypeId] {
                for e in all(a, w, ct) {
                    if let Ok(tp) = e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
                        if let Ok(t) = tp.DocumentRange().and_then(|r| r.GetText(200_000)) {
                            return Some(t.to_string().replace("\r\n", "\n").replace('\r', "\n"));
                        }
                    }
                }
            }
            None
        }
    }

    /// The window's text; with `tab`, that tab's (shown for a moment, then the one you had is back).
    pub fn read(hwnd: isize, tab: Option<&str>) -> Result<String, String> {
        let a = auto().ok_or("UI Automation isn't available")?;
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{IsIconic, ShowWindow, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE};
            let w = a.ElementFromHandle(HWND(hwnd as *mut _)).map_err(|_| "that window has closed")?;
            // Notepad only builds a tab's text while it's on screen: a minimized window loses it as
            // soon as the tab changes (2026-12-15), so show it (without taking the keyboard) and
            // put it back after
            let mini = tab.is_some() && IsIconic(HWND(hwnd as *mut _)).as_bool();
            if mini {
                let _ = ShowWindow(HWND(hwnd as *mut _), SW_SHOWNOACTIVATE);
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
            let mut back = None;
            let mut text = None;
            if let Some(t) = tab {
                let items = all(&a, &w, UIA_TabItemControlTypeId);
                let Some(target) = items.iter().find(|e| name(e) == t) else {
                    if mini {
                        let _ = ShowWindow(HWND(hwnd as *mut _), SW_SHOWMINNOACTIVE);
                    }
                    return Err("that note was closed".into());
                };
                if !selected(target) {
                    back = items.iter().find(|e| selected(e)).cloned();
                    if !select(target) {
                        if mini {
                            let _ = ShowWindow(HWND(hwnd as *mut _), SW_SHOWMINNOACTIVE);
                        }
                        return Err("Notepad didn't switch to that note".into());
                    }
                    // its text appears a moment after the switch (longer for long notes)
                    let t0 = std::time::Instant::now();
                    while t0.elapsed() < std::time::Duration::from_secs(3) {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        text = doc_text(&a, &w);
                        if text.is_some() {
                            break;
                        }
                    }
                }
            }
            let text = text.or_else(|| doc_text(&a, &w));
            if let Some(b) = back {
                let _ = select(&b);
            }
            if mini {
                std::thread::sleep(std::time::Duration::from_millis(300));
                let _ = ShowWindow(HWND(hwnd as *mut _), SW_SHOWMINNOACTIVE);
            }
            text.ok_or_else(|| "I can't read the text in that window".into())
        }
    }
}

// ---- screenshot

/// Never a picture of a remote desktop (Horizon, Citrix, Remote Desktop): that's someone else's
/// computer, often your employer's, and not yours to send anywhere.
fn remote_on_screen() -> bool {
    win::windows().iter().any(|w| win::is_remote_desktop(&win::process_name(w.pid)))
}

/// All screens as a JPEG, at most `max_w` pixels wide; never while a remote desktop is open.
pub(super) fn screen_jpg(max_w: u32) -> Result<Vec<u8>, String> {
    if remote_on_screen() {
        return Err("A remote desktop is open on the PC, so I won't take a screenshot.".into());
    }
    capture().and_then(|(w, h, bgra)| {
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for px in bgra.chunks_exact(4) {
            rgb.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        let img = image::RgbImage::from_raw(w, h, rgb).ok_or("bad picture")?;
        let img = if w > max_w { image::imageops::resize(&img, max_w, (h as u64 * max_w as u64 / w as u64) as u32, image::imageops::FilterType::Triangle) } else { img };
        let mut out = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&img).map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    })
}

const LOCKED: &str = "The PC is locked, so I can't see or click anything until you unlock it.";

/// (a number only means a screen when your own words were about one: the models write 1 for "one")
fn wants_shot_count(ask: &str) -> bool {
    let t: String = ask.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    wants_shot(&t.split_whitespace().collect::<Vec<_>>()).is_some_and(|p| p.count > 0)
}

/// The screens, left to right: "screen 2" is the second one along.
fn screens() -> Vec<win::Rect> {
    let _px = super::control::RealPixels::new();
    let mut v: Vec<win::Rect> = win::monitors().into_iter().map(|m| m.bounds).collect();
    v.sort_by_key(|r| (r.x, r.y));
    v
}

/// A picture of the PC for your phone: screen `n` (0: all of them), or the window called `window`.
/// Under it, one tap to refresh it, for each screen, and for the buttons of a question that's up.
fn screenshot(m: &Value, n: u32, window: &str) {
    let w = if window.is_empty() { None } else { window_called(window) };
    picture(m, n, w.map(|w| w.hwnd), None);
}

/// What a picture's button shows: "2" (that screen; 0: all of them) or "w1234" (that window).
fn shot_of(data: &str) -> (u32, Option<isize>) {
    match data.strip_prefix('w') {
        Some(w) => (0, w.parse().ok()),
        None => (data.parse().unwrap_or(0), None),
    }
}

/// Send the picture, or put it in place of the one in message `over` (gone from the chat: a new message).
fn send_shot(m: &Value, shot: &[u8], caption: &str, row: &[Value], over: Option<i64>) -> Result<Value, String> {
    let name = format!("Screen {}.jpg", chrono_stamp());
    let keys = ("reply_markup", json!({ "inline_keyboard": [row] }).to_string());
    if let Some(id) = over {
        let media = json!({ "type": "photo", "media": "attach://pic", "caption": caption }).to_string();
        match notify::bot_upload("editMessageMedia", "pic", &name, shot, &[("message_id", id.to_string()), ("media", media), keys.clone()]) {
            Ok(v) => return Ok(v),
            Err(e) => log(&format!("couldn't refresh the picture ({e}); sending a new one")),
        }
    }
    let mut extra = vec![keys, ("caption", caption.to_string())];
    if !m["message_id"].is_null() {
        extra.push(("reply_parameters", json!({ "message_id": m["message_id"], "allow_sending_without_reply": true }).to_string()));
    }
    notify::bot_upload("sendPhoto", "photo", &name, shot, &extra)
}

fn picture(m: &Value, n: u32, window: Option<isize>, over: Option<i64>) {
    if remote_on_screen() {
        return reply_to(m, "A remote desktop is open on the PC, so I won't take a screenshot.");
    }
    if win::is_locked() {
        return reply_to(m, LOCKED);
    }
    let all = screens();
    if window.is_some_and(|h| !super::control::app_windows().iter().any(|w| w.hwnd == h && !w.remote)) {
        return reply_to(m, "That window has closed.");
    }
    let shot = if let Some(h) = window {
        super::doer::eyes::shot(h, 4000).map(|x| x.0)
    } else if n > 0 {
        let Some(r) = all.get(n as usize - 1) else {
            return reply_to(m, &if all.len() == 1 { "There's only one screen connected.".to_string() } else { format!("There are {} screens connected.", all.len()) });
        };
        super::doer::eyes::grab(windows::Win32::Foundation::RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }).and_then(jpg)
    } else {
        // a photo for Telegram: at most 10 MB and 10000 px around
        screen_jpg(4500)
    };
    let shot = match shot {
        Ok(j) => j,
        Err(e) => return reply_to(m, &format!("Couldn't take a screenshot: {e}")),
    };
    let front = super::screen::front().filter(|f| !f.remote);
    let caption = front.as_ref().map(|f| {
        let t: String = f.title.chars().take(80).collect();
        if t.trim().is_empty() || t == f.app { format!("In front: {}", f.app) } else { format!("In front: {} · {}", f.app, t.trim()) }
    }).unwrap_or_default();
    // (the time says a refresh worked, when nothing on the screen moved)
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let caption = format!("{caption}{}{:02}:{:02}:{:02}", if caption.is_empty() { "" } else { "\n" }, t.wHour, t.wMinute, t.wSecond);
    let again = json!({ "text": "🔄 Refresh", "callback_data": window.map_or(format!("ag:s:{n}"), |h| format!("ag:s:w{h}")) });
    let mut row = vec![again];
    if all.len() > 1 {
        row.extend((1..=all.len().min(4)).filter(|i| *i as u32 != n).map(|i| json!({ "text": format!("🖥 {i}"), "callback_data": format!("ag:s:{i}") })));
        if n > 0 || window.is_some() {
            row.push(json!({ "text": "🖥 All", "callback_data": "ag:s:0" }));
        }
    }
    let sent = match send_shot(m, &shot, &caption, &row, over) {
        Ok(v) => v,
        Err(e) => return reply_to(m, &format!("Couldn't send the screenshot: {e}")),
    };
    log(&format!("→ (screenshot, {} KB)", shot.len() / 1000));
    remember(false, &format!("(sent a screenshot. {caption})"));
    // a question on the screen: answer it from here (looked up after the picture, so that's never late)
    let Some(f) = front else { return };
    let asks = question_buttons(f.hwnd);
    if asks.is_empty() {
        return;
    }
    let mut rows: Vec<Value> = Vec::new();
    for two in asks.chunks(2) {
        rows.push(json!(two.iter().map(|b| json!({ "text": format!("👆 {b}"), "callback_data": format!("ag:c:{}", offer(Act::Press { hwnd: f.hwnd, name: b.clone() })) })).collect::<Vec<_>>()));
    }
    rows.push(json!(row));
    let chat = notify::linked_chat().unwrap_or(0);
    let _ = notify::bot_call("editMessageReplyMarkup", json!({ "chat_id": chat, "message_id": sent["message_id"], "reply_markup": { "inline_keyboard": rows } }), 20);
}

/// What a dialog in front can be answered with: "Save", "Don't save", "Cancel".
fn question_buttons(hwnd: isize) -> Vec<String> {
    let all = super::doer::ui::buttons(hwnd);
    let v: Vec<String> = all.into_iter().filter(|b| !["minimize", "maximize", "restore", "close", "help", "more", "back", "system"].contains(&b.to_lowercase().as_str())).collect();
    // a small window with a few buttons is a question; an app's own window has dozens
    if super::doer::ui::dialog_name(hwnd).is_some() && v.len() <= 8 || v.len() <= 4 { v.into_iter().take(6).collect() } else { Vec::new() }
}

fn jpg(img: image::RgbImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&img).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// "How much Claude usage is left?": what Claude Code last said (cc.rs keeps it).
fn usage() -> String {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    match crate::cc::usage() {
        Some(u) => usage_words(&u, now),
        None => "I don't have your Claude usage yet. It comes from Claude Code's status line: turn on plan usage in Deskbud's Settings → Developers, and it's there after Claude's next answer in a terminal.".into(),
    }
}
fn usage_words(u: &Value, now: u64) -> String {
    let line = |k: &str, name: &str| {
        let used = u[k]["pct"].as_f64()?;
        let at = u[k]["resets_at"].as_f64().unwrap_or(0.0) as u64;
        // it has started over since, and nobody told me what you've used from then on
        if at > 0 && at <= now {
            return Some(format!("{name}: I don't know. It has started over since I last heard ({:.0}% was left then)", 100.0 - used));
        }
        let m = at.saturating_sub(now) / 60;
        let when = match m {
            0 => String::new(),
            1..=59 => format!(", starts over in {m} min"),
            60..=2879 => format!(", starts over in {} h {} min", m / 60, m % 60),
            _ => format!(", starts over in {} days", (m + 720) / 1440),
        };
        Some(format!("{name}: {:.0}% left{when}", 100.0 - used))
    };
    let v: Vec<String> = [line("five_hour", "These 5 hours"), line("seven_day", "This week")].into_iter().flatten().collect();
    let old = now.saturating_sub(u["at"].as_u64().unwrap_or(0) / 1000);
    let note = if old > 20 * 60 { format!("\n(as of {} ago: only Claude Code in a terminal tells me, not the Claude app)", if old < 7200 { format!("{} min", old / 60) } else { format!("{} h", old / 3600) }) } else { String::new() };
    if v.is_empty() { "Claude Code hasn't told me your usage yet.".into() } else { format!("Claude\n{}{note}", v.join("\n")) }
}

fn chrono_stamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// All screens, as BGRA rows top to bottom.
fn capture() -> Result<(u32, u32, Vec<u8>), String> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        if w <= 0 || h <= 0 {
            return Err("no screen".into());
        }
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT).is_ok();
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        SelectObject(mem, old);
        let rows = if ok { GetDIBits(mem, bmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS) } else { 0 };
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if rows != h {
            return Err("the screen couldn't be read (is the PC locked?)".into());
        }
        Ok((w as u32, h as u32, buf))
    }
}

// ---- status

/// An app's everyday name from its process ("ms-teams.exe" → "Teams").
pub(super) fn app_label(pid: u32) -> String {
    let exe = win::process_name(pid).to_lowercase();
    match exe.trim_end_matches(".exe") {
        "horizon-client" | "vmware-view" => "Horizon".to_string(),
        "ms-teams" => "Teams".to_string(),
        "code" => "VS Code".to_string(),
        "winword" => "Word".to_string(),
        "powerpnt" => "PowerPoint".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "olk" => "Outlook".to_string(),
        "windowsterminal" => "Terminal".to_string(),
        _ => crate::media::friendly(&win::process_name(pid)),
    }
}

/// Every app with a window on the desktop, minimized ones too, in z-order (front first):
/// (app name, how many windows, all minimized).
fn open_apps() -> Vec<(String, usize, bool)> {
    let mut apps: Vec<(String, usize, bool)> = Vec::new();
    for w in super::control::app_windows() {
        match apps.iter_mut().find(|a| a.0 == w.app) {
            Some(a) => {
                a.1 += 1;
                a.2 &= w.minimized;
            }
            None if w.app.is_empty() => {}
            None => apps.push((w.app, 1, w.minimized)),
        }
    }
    apps
}

pub(super) fn battery_line() -> String {
    let (has, pct, charging) = win::battery();
    if !has {
        return "🔌 It's plugged in (no battery).".into();
    }
    let left = if charging {
        String::new()
    } else {
        win::battery_secs().map(|s| format!(", about {}h {:02}m left", s / 3600, s / 60 % 60)).unwrap_or_default()
    };
    format!("🔋 {pct}%{}{left}.", if charging { ", charging" } else { ", on battery" })
}

/// Answers what you asked: the battery, what's open, what's in front, or all of it.
pub(super) fn status(ask: &str) -> String {
    let a = ask.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| a.contains(w));
    let battery = has(&["battery", "charge", "charging", "power", "plugged"]);
    let apps = has(&["app", "open", "running", "window", "program"]);
    let front = has(&["front", "focus", "doing", "using", "working on"]);
    let all = !(battery || apps || front);
    let mut out: Vec<String> = Vec::new();
    if battery || all {
        out.push(battery_line());
    }
    if apps || all {
        let list = open_apps();
        let names: Vec<String> = list
            .iter()
            .map(|(n, k, min)| {
                let mut s = n.clone();
                if *k > 1 {
                    s += &format!(" ({k} windows)");
                }
                if *min {
                    s += " (minimized)";
                }
                s
            })
            .collect();
        out.push(match list.len() {
            0 => "No apps are open.".into(),
            1 => format!("🪟 1 app is open: {}.", names[0]),
            n => format!("🪟 {n} apps are open: {}.", names.join(", ")),
        });
    }
    if front || all || apps {
        if let Some(f) = win::foreground() {
            let exe = super::screen::front().filter(|x| x.exact).map_or_else(|| app_label(f.pid), |x| x.app);
            let title: String = f.title.chars().take(70).collect();
            out.push(format!("👉 In front: {exe}{}", if title.is_empty() || title == exe { String::new() } else { format!(" ({title})") }));
        } else if front {
            out.push("👉 Nothing is in front (the desktop).".into());
        }
    }
    if win::is_locked() && (front || all) {
        out.push("🔒 The PC is locked.".into());
    }
    out.join("\n")
}

// ---- open

/// What to open for "chrome", "spotify", "youtube.com": a Start menu shortcut or an address.
pub(super) fn resolve_open(what: &str) -> Option<(String, String)> {
    let w = what.trim();
    let lw = w.to_lowercase();
    if lw.starts_with("http://") || lw.starts_with("https://") {
        return Some((w.to_string(), w.to_string()));
    }
    if !lw.contains(' ') && lw.contains('.') && !lw.ends_with(".exe") {
        return Some((w.to_string(), format!("https://{w}")));
    }
    let builtin = match lw.as_str() {
        "settings" => Some(("Settings", "ms-settings:")),
        "calculator" | "calc" => Some(("Calculator", "calculator:")),
        "notepad" => Some(("Notepad", "notepad.exe")),
        "explorer" | "file explorer" | "files" | "file manager" => Some(("File Explorer", "explorer.exe")),
        "downloads" | "downloads folder" => None,
        "youtube" => Some(("YouTube", "https://youtube.com")),
        "gmail" => Some(("Gmail", "https://mail.google.com")),
        _ => None,
    };
    if let Some((l, t)) = builtin {
        return Some((l.into(), t.into()));
    }
    if lw.starts_with("downloads") {
        return Some(("Downloads".into(), win::downloads_dir().to_string_lossy().into()));
    }
    // "my music app": whichever player is installed, not a guess at Spotify
    if matches!(lw.trim_start_matches("my ").trim_start_matches("the "), "music" | "music app" | "music player" | "songs") {
        let apps = start_apps();
        for want in ["apple music", "spotify", "media player"] {
            if let Some((n, id)) = apps.iter().find(|(n, _)| n.to_lowercase() == want) {
                return Some((n.clone(), format!(r"shell:AppsFolder\{id}")));
            }
        }
    }
    // the Start menu's shortcuts: the shortest name that has every word
    let roots = [
        PathBuf::from(std::env::var("ProgramData").unwrap_or_default()).join(r"Microsoft\Windows\Start Menu\Programs"),
        PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Start Menu\Programs"),
    ];
    let words: Vec<&str> = lw.split_whitespace().filter(|w| !["app", "the", "my"].contains(w)).collect();
    if words.is_empty() {
        return None;
    }
    let mut best: Option<(usize, String, PathBuf)> = None;
    for r in roots {
        let mut stack = vec![(r, 0)];
        while let Some((d, depth)) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    if depth < 3 {
                        stack.push((p, depth + 1));
                    }
                    continue;
                }
                if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk") || x.eq_ignore_ascii_case("url")) {
                    continue;
                }
                let stem = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
                let ls = stem.to_lowercase();
                if ls.contains("uninstall") || ls.contains("readme") || ls.contains("help") {
                    continue;
                }
                if words.iter().all(|w| ls.contains(w)) && best.as_ref().is_none_or(|b| ls.len() < b.0) {
                    best = Some((ls.len(), stem, p));
                }
            }
        }
    }
    if let Some((_, label, p)) = best {
        return Some((label, p.to_string_lossy().into()));
    }
    // Store apps (Apple Music, WhatsApp…) have no shortcut file: ask Windows' own app list
    let apps = start_apps();
    let named = |f: &dyn Fn(&str) -> bool| {
        apps.iter()
            .filter(|(n, _)| {
                let ln = n.to_lowercase();
                f(&ln) && !ln.contains("uninstall")
            })
            .min_by_key(|(n, _)| n.len())
            .map(|(n, id)| (n.clone(), format!(r"shell:AppsFolder\{id}")))
    };
    let short: String = words.concat();
    named(&|n| words.iter().all(|w| n.contains(w))).or_else(|| named(&|n| shortens(&short, n)))
}

/// "vscode", "vs code" for "Visual Studio Code": the start of each of its words, in order.
pub(super) fn shortens(short: &str, name: &str) -> bool {
    fn fits(s: &[char], words: &[Vec<char>]) -> bool {
        let Some((w, rest)) = words.split_first() else { return s.is_empty() };
        let same = s.iter().zip(w).take_while(|(a, b)| a == b).count();
        (1..=same).any(|n| fits(&s[n..], rest))
    }
    let words: Vec<Vec<char>> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.chars().collect()).collect();
    let s: Vec<char> = short.chars().collect();
    (2..=5).contains(&words.len()) && (4..=20).contains(&s.len()) && fits(&s, &words)
}

/// An app as you type it: by its name, or a letter off ("notepd"). Never one that only sounds like
/// it, as by voice: "notebook" isn't Notepad.
fn typed_app(w: &str) -> Option<(String, String)> {
    resolve_open(w).or_else(|| {
        let lw = w.to_lowercase();
        let (n, _) = start_apps().into_iter().find(|(n, _)| lw.chars().count() >= 5 && super::doer::lev(&n.to_lowercase(), &lw) == 1)?;
        resolve_open(&n)
    })
}

/// Every app on the Start menu as (name, AppID), Store apps included.
/// Asking takes ~1.5 s, so the list is kept for ten minutes.
///
/// Asking Windows takes a second or two, and up to ten while a model loads ("open Chrome" took
/// that long by voice, 2026-12-16): so a list that's getting old is still used, and a new one is
/// fetched behind it.
pub(super) fn start_apps() -> Vec<(String, String)> {
    static FETCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let known = APPS.lock().unwrap().clone();
    if let Some((t, v)) = known {
        if t.elapsed() > Duration::from_secs(600) && !FETCHING.swap(true, std::sync::atomic::Ordering::SeqCst) {
            std::thread::spawn(|| {
                fetch_apps();
                FETCHING.store(false, std::sync::atomic::Ordering::SeqCst);
            });
        }
        return v;
    }
    fetch_apps()
}
static APPS: Mutex<Option<(Instant, Vec<(String, String)>)>> = Mutex::new(None);

fn fetch_apps() -> Vec<(String, String)> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | ForEach-Object { $_.Name + \"`t\" + $_.AppID }",
        ])
        .creation_flags(0x0800_0000)
        .output();
    let v: Vec<(String, String)> = match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(n, id)| (n.trim().to_string(), id.trim().to_string()))
            .filter(|(n, id)| !n.is_empty() && !id.is_empty())
            .collect(),
        Err(e) => {
            log(&format!("start apps: {e}"));
            vec![]
        }
    };
    if !v.is_empty() {
        *APPS.lock().unwrap() = Some((Instant::now(), v.clone()));
    }
    v
}

// ---- keys

/// What "play"/"pause" should mean right now, like a phone assistant would:
/// play with nothing playing opens your music app and starts it; play while
/// something plays says so instead of pausing it.
pub(super) fn play_or_pause(ask: &str) -> String {
    let l = ask.to_lowercase();
    let wants_stop = ["pause", "stop", "shut", "quiet"].iter().any(|w| l.contains(w));
    let wants_play = !wants_stop && ["play", "resume", "start", "music", "song", "put on"].iter().any(|w| l.contains(w));
    let now = win::now_playing();
    let what = |n: &win::NowPlaying| {
        if n.title.is_empty() { String::new() } else if n.artist.is_empty() { format!(": {}", n.title) } else { format!(": {} by {}", n.title, n.artist) }
    };
    match now {
        Some(n) if n.playing && wants_play => format!("🎵 Already playing{}.", what(&n)),
        Some(n) if !n.playing && wants_stop => "Nothing is playing.".into(),
        Some(n) => {
            media_key("play_pause");
            if n.playing { format!("⏸ Paused{}.", what(&n)) } else { format!("▶️ Playing{}.", what(&n)) }
        }
        None if wants_stop => "Nothing is playing.".into(),
        None => {
            // no player open: start the installed music app, then press play once it's up
            let Some((label, target)) = resolve_open("music") else {
                media_key("play_pause");
                return "⏯ Pressed play, but I couldn't find a music app on the PC.".into();
            };
            if !win::shell_open(&target) {
                return format!("{label} didn't open.");
            }
            log(&format!("play: opened {label}"));
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(25) {
                std::thread::sleep(Duration::from_millis(1500));
                if let Some(n) = win::now_playing() {
                    if !n.playing {
                        std::thread::sleep(Duration::from_millis(800));
                        media_key("play_pause");
                        std::thread::sleep(Duration::from_millis(1500));
                    }
                    return match win::now_playing() {
                        Some(n) if n.playing => format!("▶️ Opened {label} and it's playing{}.", what(&n)),
                        _ => format!("Opened {label}, but it didn't start playing. Pick something in it, or tell me a song."),
                    };
                }
            }
            format!("{label} is open. Nothing has started yet: it may need you to pick something.")
        }
    }
}

pub(super) fn media_key(a: &str) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let (vk, times) = match a {
        "next" => (VK_MEDIA_NEXT_TRACK, 1),
        "previous" => (VK_MEDIA_PREV_TRACK, 1),
        "mute" => (VK_VOLUME_MUTE, 1),
        "volume_up" => (VK_VOLUME_UP, 5),
        "volume_down" => (VK_VOLUME_DOWN, 5),
        _ => (VK_MEDIA_PLAY_PAUSE, 1),
    };
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    for _ in 0..times {
        unsafe {
            SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

// ------------------------------------------------------------------ asking first

const ASK_FOR: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone)]
enum Act {
    Open { label: String, target: String },
    Clipboard(String),
    Lock,
    /// choices ("which one?"): no Allow / Deny, the tap is the answer
    SendFile { path: PathBuf, label: String },
    Read { hwnd: isize, tab: Option<String>, label: String },
    /// an answer you tapped: as if you'd typed it
    Say(String),
    /// the next page of options
    More { question: String, all: Vec<Act>, start: usize },
    /// stop a "tell me when…"
    Unwatch { id: u64, label: String },
    /// something on Windows itself (control.rs)
    Control(super::control::Cmd),
    /// which project Claude should work in
    ClaudeProject { label: String, cwd: String, task: String },
    /// a permission Claude asked for, in a run started from the phone (claude.rs)
    ClaudePerm { id: String, q: String },
    /// a step the doer asked about (doer.rs)
    DoerPerm { id: u64, q: String },
    /// a button of the question that was on the screen
    Press { hwnd: isize, name: String },
    /// an answer to Deskbud Mind's question (what it does: THENS)
    Then { id: u64, label: String },
}

impl Act {
    fn question(&self) -> String {
        match self {
            Act::Open { label, .. } => format!("Open {label} on the PC?"),
            Act::Clipboard(t) => format!("Copy this to the PC's clipboard?\n\n{}", t.chars().take(500).collect::<String>()),
            Act::Lock => "Lock the PC?".into(),
            Act::SendFile { label, .. } | Act::Read { label, .. } => label.clone(),
            Act::Say(t) => t.clone(),
            Act::More { .. } => "More…".into(),
            Act::Unwatch { label, .. } => label.clone(),
            Act::Control(c) => c.question(),
            Act::ClaudeProject { label, .. } => label.clone(),
            Act::ClaudePerm { q, .. } | Act::DoerPerm { q, .. } => q.clone(),
            Act::Then { label, .. } => label.clone(),
            Act::Press { name, .. } => format!("Click “{name}”?"),
        }
    }
    /// Its button.
    fn label(&self) -> String {
        match self {
            Act::SendFile { label, .. } | Act::Read { label, .. } | Act::Say(label) | Act::Unwatch { label, .. } | Act::Then { label, .. } => label.clone(),
            Act::Control(c) => c.label(),
            Act::ClaudeProject { label, .. } => label.clone(),
            Act::ClaudePerm { .. } | Act::DoerPerm { .. } => "Allow".into(),
            Act::Press { name, .. } => name.clone(),
            a => a.question(),
        }
    }
    /// Do it; what to tell you ("" when it sent something itself).
    fn run(&self) -> String {
        match self {
            Act::SendFile { path, .. } => {
                send_file(&Value::Null, path);
                String::new()
            }
            Act::Say(t) => {
                handle(&json!({ "text": t }), GEN.load(Ordering::SeqCst));
                String::new()
            }
            Act::More { question, all, start } => {
                show_page(&Value::Null, question, all.clone(), *start);
                String::new()
            }
            Act::Read { hwnd, tab, label } => {
                let clean = label.trim_end_matches("  (open now)");
                match uia::read(*hwnd, tab.as_deref()) {
                    Ok(t) => {
                        log(&format!("read {} characters from {clean:?}", t.chars().count()));
                        send_text_block(clean, &t)
                    }
                    Err(e) => format!("Couldn't read “{clean}”: {e}"),
                }
            }
            Act::Open { label, target } => {
                // open already: that one comes up, not another
                if let Some(up) = super::voice::up_already(label, target) {
                    return up.unwrap_or_else(|e| e);
                }
                if win::shell_open(target) { format!("{label} is opening.") } else { format!("{label} didn't open.") }
            }
            Act::Clipboard(t) => {
                if win::set_clipboard_text(t) { "It's on the clipboard: Ctrl+V to paste.".into() } else { "The clipboard was busy: try again.".into() }
            }
            Act::Lock => {
                use std::os::windows::process::CommandExt;
                match std::process::Command::new("rundll32.exe").args(["user32.dll,LockWorkStation"]).creation_flags(0x0800_0000).spawn() {
                    Ok(_) => "Locked.".into(),
                    Err(e) => format!("Couldn't lock it: {e}"),
                }
            }
            Act::Control(c) => c.run(),
            Act::Press { hwnd, name } => {
                if win::is_locked() {
                    return LOCKED.into();
                }
                // only in the window you saw it in: a button of that name elsewhere isn't this one
                if !super::control::app_windows().iter().any(|w| w.hwnd == *hwnd) {
                    return "That question isn't on the screen any more.".into();
                }
                if win::foreground_hwnd() != *hwnd && !super::control::focus(*hwnd) {
                    return "That window wouldn't come to the front.".into();
                }
                match phone_did(&Value::Null, super::tasks::Did::Screen(super::screen::Act::Click(name.clone()))) {
                    Some(t) => {
                        reply_done(&Value::Null, &t);
                        String::new()
                    }
                    None => String::new(),
                }
            }
            Act::ClaudeProject { cwd, task, .. } => super::claude::picked(cwd, task),
            Act::ClaudePerm { id, .. } => super::claude::answer(id, "yes"),
            Act::DoerPerm { id, .. } => super::doer::answer(*id, true),
            Act::Then { id, .. } => {
                // (taken out first: what it does may ask another question, which waits here too)
                let f = thens().lock().unwrap().remove(id);
                let Some(f) = f else { return "That one ran out. Ask me again.".into() };
                let t = phone_did(&Value::Null, f()).unwrap_or_else(|| "I couldn't work that one out.".into());
                super::mind::came_to(&t);
                t
            }
            Act::Unwatch { id, .. } => match super::watch::stop(*id) {
                Some(w) => format!("OK, I've stopped watching for {}.", super::watch::describe(&w)),
                None => "That one had already finished.".into(),
            },
        }
    }
}

// ------------------------------------------------------------------ Deskbud Mind, from your phone

/// What each answer to Mind's question does, by its button's id.
fn thens() -> &'static Mutex<HashMap<u64, super::tasks::Act>> {
    static T: OnceLock<Mutex<HashMap<u64, super::tasks::Act>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}
/// Mind's own question, waiting for what you type back: (what you'd asked, its question, when).
static MIND_ASKED: Mutex<Option<(String, String, Instant)>> = Mutex::new(None);
/// A step's question answered in your own words ("what should I say to her?").
static FILL: Mutex<Option<(Box<dyn FnOnce(String) -> super::tasks::Did + Send>, Instant)>> = Mutex::new(None);

/// A question with a button for each answer.
fn ask_then(m: &Value, q: &str, answers: Vec<(String, super::tasks::Act)>) {
    static NEXT: AtomicU64 = AtomicU64::new(1 << 41);
    let mut t = thens().lock().unwrap();
    t.clear(); // (an older question's answers: gone)
    let acts = answers
        .into_iter()
        .map(|(label, f)| {
            let id = NEXT.fetch_add(1, Ordering::SeqCst);
            t.insert(id, f);
            Act::Then { id, label }
        })
        .collect();
    drop(t);
    choose(m, q, acts);
}

/// A step's result, in words for the chat. None: the big model should take it (or "" when a
/// question went out instead).
fn phone_did(m: &Value, d: super::tasks::Did) -> Option<String> {
    use super::tasks::Did;
    Some(match d {
        Did::Done(t) | Did::Opened(t) | Did::Cant(t) => t,
        Did::Model | Did::Reword(_) => return None,
        Did::Choose(q, v) => {
            remember(false, &q);
            ask_then(m, &q, v);
            String::new()
        }
        Did::Fill(q, f) => {
            *FILL.lock().unwrap() = Some((f, Instant::now()));
            q
        }
        d => return phone_did(m, super::voice::from_phone(d)),
    })
}

/// What you typed answers a question Mind or a step asked you. true: it's dealt with.
fn mind_answer(m: &Value, text: &str) -> bool {
    // (taken out first: what the answer does may ask something itself)
    let fill = FILL.lock().unwrap().take().filter(|x| x.1.elapsed() < ASK_FOR);
    let asked = if fill.is_none() { MIND_ASKED.lock().unwrap().take().filter(|x| x.2.elapsed() < ASK_FOR) } else { None };
    let d = if let Some((f, _)) = fill {
        f(text.to_string())
    } else if let Some((heard, q, _)) = asked {
        super::mind::answer_to(&heard, text, &q)
    } else {
        return false;
    };
    match phone_did(m, d) {
        Some(t) => {
            if !t.is_empty() {
                remember(true, text);
                reply_done(m, &t);
            }
            super::mind::came_to(&t);
            true
        }
        // not an answer it could use: the message on its own
        None => false,
    }
}

/// Deskbud Mind reads the message with the PC's screen and does it, as it does for voice. false:
/// it isn't sure, or it's a question for the big model.
fn mind_turn(m: &Value, text: &str, gen: u64) -> bool {
    use super::mind;
    // (loaded if it isn't; with nobody talking to him by voice, it goes after 10 idle minutes)
    if !mind::on() || !mind::up_for_writing() {
        return false;
    }
    let Some(r) = mind::read_from(text, super::voice::GUESS).filter(mind::worth_asking) else { return false };
    log(&format!("mind ({:.0}%, {} ms): {}", r.sure * 100.0, r.took.as_millis(), r.lines.join(" / ")));
    keep_words(&format!("  mind ({:.0}%): {}", r.sure * 100.0, r.lines.join(" / ")));
    if gen != GEN.load(Ordering::SeqCst) {
        return false;
    }
    // it's made for voice, with the screen in front of you; from afar a guess at a button is worse
    // than a slower answer
    let guess = |l: &String| {
        let (a, s) = mind::parse(l);
        a == "click" && !s.iter().any(|x| x.0 == "q" && names_it(text, &x.1))
    };
    if r.lines.iter().any(guess) || text.trim().chars().all(|c| !c.is_alphabetic()) {
        log("mind: that's a guess, so not that");
        return false;
    }
    let (act, slots) = mind::parse(&r.lines[0]);
    // only half sure: asked, never just done ("Search the web for pasta recipes?"). No: worked out anew
    if r.sure < 0.6 {
        let steps = mind::steps(&r, text);
        if !steps.iter().all(|s| s.intent != "next" && !mind::talk(&s.intent) && super::tasks::question(s).is_some()) {
            return false;
        }
        mind::said(text);
        remember(true, text);
        ask_steps(m, steps, text, true);
        return true;
    }
    let slot = |k: &str| slots.iter().find(|s| s.0 == k).map(|s| s.1.trim().to_string()).unwrap_or_default();
    mind::said(text);
    remember(true, text);
    let words = match act.as_str() {
        "ask" if !slot("q").is_empty() => {
            mind::asked(&slot("q"));
            *MIND_ASKED.lock().unwrap() = Some((text.to_string(), slot("q"), Instant::now()));
            slot("q")
        }
        // (never "I've sent it" when nothing was)
        "say" if !slot("text").is_empty() => if mind::fitting(&slot("text"), text) == mind::Fits::Claims { mind::NOTHING_YET.into() } else { slot("text") },
        "remember" if !slot("name").is_empty() => {
            let mut t = slot("text");
            if t == "selection" || t.is_empty() {
                t = APP.get().map(super::textfx::selected).unwrap_or_default();
            }
            if t.trim().is_empty() {
                "Select what I should keep on the PC first, then ask me again.".into()
            } else {
                mind::remember(&slot("name"), t.trim());
                format!("Got it. I'll remember your {}.", slot("name"))
            }
        }
        "recall" => match mind::recall(&slot("name")) {
            Some(t) => {
                win::set_clipboard_text(&t);
                format!("Your {}:\n{t}\n\n(It's on the PC's clipboard too.)", slot("name"))
            }
            None => format!("I don't have your {} saved. Say “remember my {} is…” and I'll keep it.", slot("name"), slot("name")),
        },
        "forget" => {
            if mind::forget(&slot("name")) { format!("Forgotten: your {}.", slot("name")) } else { format!("I didn't have your {} saved.", slot("name")) }
        }
        // "perfect", "thanks", "hello": nothing to do
        "none" if text.split_whitespace().count() <= 3 && !text.contains('?') => {
            let hi = ["hello", "hi", "hey", "hey buddy", "good morning", "good evening", "good afternoon"].contains(&super::callname::plain(text).as_str());
            if !hi {
                notify::react_ok(m);
                return true;
            }
            "Hi! What do you need from the PC?".into()
        }
        a if mind::talk(a) && !(a == "look" && super::long::on()) => return false,
        _ => {
            let mut steps = mind::steps(&r, text);
            if super::long::on() {
                super::long::as_clicks(&mut steps);
            }
            super::long::begin(text);
            if steps.is_empty() || steps.iter().any(|s| mind::talk(&s.intent)) {
                return false;
            }
            // sure enough to just do (what only looks can't do harm); else asked first
            if steps.iter().any(super::long::risky_click) || !steps.iter().all(|s| r.sure >= if super::tasks::harmless(s) { 0.6 } else { 0.8 }) {
                ask_steps(m, steps, text, false);
                return true;
            }
            log(&format!("Deskbud Mind does it, {} step(s)", steps.len()));
            match phone_did(m, mind_steps(m, steps, text)) {
                Some(t) => t,
                None => return false,
            }
        }
    };
    if !words.is_empty() {
        let only_told = mind::steps(&r, text).iter().all(super::tasks::tells);
        if mind::talk(&act) || only_told { reply_to(m, &words) } else { reply_done(m, &words) }
    }
    mind::came_to(&words);
    true
}

/// A guess at what you want: "Lock the PC?" No: he asks what you meant, and reads your answer with it.
fn ask_guess(m: &Value, p: Plan, text: &str) {
    let q = changes(&p, text).unwrap_or_else(|| "Shall I do that?".into());
    let (m2, m3, text2, text3) = (m.clone(), m.clone(), text.to_string(), text.to_string());
    ask_then(m, &format!("I'm not sure what you mean. {q}"), vec![
        ("✅ Yes".into(), Box::new(move || {
            run(&m2, &Plan { ask: text2, ..p });
            super::tasks::Did::Done(String::new())
        })),
        ("❌ No".into(), Box::new(move || {
            tell_me_more(&m3, &text3);
            super::tasks::Did::Done(String::new())
        })),
    ]);
}
fn tell_me_more(m: &Value, text: &str) {
    *MIND_ASKED.lock().unwrap() = Some((text.to_string(), super::mind::MORE.into(), Instant::now()));
    reply_to(m, "Then tell me a bit more: what would you like me to do?");
}

/// "Open Notepad, then type hello. All of that?" `guess`: a No means it was something else.
fn ask_steps(m: &Value, steps: Vec<super::orders::Step>, text: &str, guess: bool) {
    let what = steps.iter().filter(|s| s.intent != "next").map(|s| super::tasks::question(s).unwrap_or_else(|| s.intent.replace('_', " ")).trim_end_matches('?').to_string()).collect::<Vec<_>>().join(", then ");
    let (m2, text2) = (m.clone(), text.to_string());
    let (m3, text3) = (m.clone(), text.to_string());
    let no = move || {
        if guess {
            tell_me_more(&m3, &text3);
            return super::tasks::Did::Done(String::new());
        }
        super::tasks::Did::Cant("OK, I left it.".into())
    };
    ask_then(m, &format!("{what}?"), vec![
        ("✅ Yes".into(), Box::new(move || mind_steps(&m2, steps, &text2))),
        ("❌ No".into(), Box::new(no)),
    ]);
}

/// Each step in turn; what they said, together. A step that's the big model's: it takes the
/// rest, and what was done so far is said first.
fn mind_steps(m: &Value, steps: Vec<super::orders::Step>, text: &str) -> super::tasks::Did {
    use super::long::{self, Next};
    use super::tasks::{self, Did};
    let words = |v: Vec<String>| v.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
    let gen = GEN.load(Ordering::SeqCst);
    let mut said: Vec<String> = Vec::new();
    let mut steps = std::collections::VecDeque::from(steps);
    while let Some(s) = steps.pop_front() {
        if gen != GEN.load(Ordering::SeqCst) {
            said.push("Stopped.".into());
            return Did::Cant(words(said));
        }
        let failed = if s.intent == "next" {
            None
        } else {
            // a picture of the screen is for your phone, not the PC's snipping tool
            if s.intent == "screenshot" {
                if !steps.is_empty() || !said.is_empty() {
                    std::thread::sleep(Duration::from_millis(1500)); // what the step before opened, painted
                }
                screenshot(m, 0, "");
                continue;
            }
            // (your own file, sent to where you asked from)
            let did = match if super::people::to_me(&s) { super::people::send_me(&s, true) } else { tasks::run(&s) } {
                d @ (Did::Model | Did::Reword(_) | Did::Done(_) | Did::Opened(_) | Did::Cant(_) | Did::Choose(..) | Did::Fill(..)) => d,
                d => super::voice::from_phone(d),
            };
            let end = match did {
                Did::Model | Did::Reword(_) => {
                    if !said.is_empty() {
                        reply_to(m, &said.join("\n"));
                    }
                    let left = if steps.is_empty() && said.is_empty() { text.to_string() } else { std::iter::once(&s).chain(&steps).map(|s| s.said.as_str()).collect::<Vec<_>>().join(" ") };
                    match plan_with_model(&left, false) {
                        Ok(p) => run(m, &Plan { ask: left, ..p }),
                        Err(e) => reply_to(m, &format!("Sorry, I couldn't work that out ({e}).")),
                    }
                    return Did::Done(String::new());
                }
                Did::Done(t) | Did::Opened(t) => Ok(t),
                Did::Cant(t) => Err(t),
                // a question: the rest goes on when it's answered
                Did::Choose(q, v) => {
                    long::waits(&s);
                    let rest: Vec<_> = steps.into();
                    let v = v.into_iter().map(|(l, f)| {
                        let (m, rest, text) = (m.clone(), rest.clone(), text.to_string());
                        (l, Box::new(move || answered(&m, f(), rest, &text)) as tasks::Act)
                    }).collect();
                    phone_did(m, Did::Choose(q, v));
                    return Did::Done(words(said));
                }
                Did::Fill(q, f) => {
                    long::waits(&s);
                    let (m2, rest, text) = (m.clone(), Vec::from(steps), text.to_string());
                    said.push(phone_did(m, Did::Fill(q, Box::new(move |t| answered(&m2, f(t), rest, &text)))).unwrap_or_default());
                    return Did::Done(words(said));
                }
                _ => Err(String::new()), // (from_phone gives none of the others)
            };
            let end = match end {
                Ok(t) => long::closed(&s, &t).unwrap_or(Ok(t)),
                e => e,
            };
            long::note(&s, end.as_ref().map(String::as_str).map_err(String::as_str));
            match end {
                Ok(t) => {
                    said.push(t);
                    if !steps.is_empty() {
                        std::thread::sleep(Duration::from_millis(600)); // what it opened, up before the next step
                    }
                    continue;
                }
                Err(t) => Some(t),
            }
        };
        // it depends on what came of that, or that didn't work: the model looks again (long.rs)
        match long::next(text) {
            Next::Do(v, false) => steps = v.into(),
            Next::Do(v, true) => {
                ask_steps(m, v, text, false);
                return Did::Done(words(said));
            }
            Next::Say(t) => {
                said.push(t);
                return Did::Done(words(said));
            }
            Next::Done if failed.is_none() => return Did::Done(words(said)),
            _ => {
                said.push(failed.unwrap_or_else(|| "I got part of the way, but I'm not sure what comes next.".into()));
                return Did::Done(words(said));
            }
        }
    }
    Did::Done(words(said))
}
/// You answered the question a step asked: that's done, and the rest follows.
fn answered(m: &Value, d: super::tasks::Did, rest: Vec<super::orders::Step>, text: &str) -> super::tasks::Did {
    use super::tasks::Did;
    match d {
        Did::Done(t) | Did::Opened(t) if !rest.is_empty() => {
            super::long::answered(&t);
            match mind_steps(m, rest, text) {
                Did::Done(u) => Did::Done([t, u].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n")),
                d => d,
            }
        }
        d => d,
    }
}

// ---- asked by voice (voice.rs): the same tools, answered by him on the PC

type Do = Box<dyn FnOnce() -> String + Send>;

pub(super) enum Voiced {
    Say(String),
    Cant(String),
    /// "which one?", and what each does
    Pick(String, Vec<(String, Do)>),
    /// the doer is on it
    Working,
    /// what you meant, in words the quick commands know
    Again(String),
    /// he isn't sure he heard you right: the question, and what a yes does
    Check(String, Box<dyn FnOnce() -> Voiced + Send>),
}

/// What the plan would change, as a question. None: it only answers or looks, or it asks on its own
/// further on (files, `control`).
fn changes(p: &Plan, ask: &str) -> Option<String> {
    let asks = is_question(ask);
    Some(match p.tool.as_str() {
        // (a question goes to the doer instead, which asks before it changes anything)
        "media" | "mic" | "brightness" | "lock" | "play" if asks => return None,
        "media" => match p.text.as_str() {
            "next" => "Skip to the next track?",
            "previous" => "Go back a track?",
            "mute" => "Mute or unmute the sound?",
            "volume_up" => "Turn the volume up?",
            "volume_down" => "Turn the volume down?",
            _ => "Play or pause what's on?",
        }
        .into(),
        "mic" => (if p.text != "unmute" { "Mute your microphone?" } else { "Turn your microphone on?" }).into(),
        "brightness" => format!("Set the brightness to {}%?", p.count.min(100)),
        "lock" => "Lock the PC?".into(),
        "open" => format!("Open {}?", resolve_open(&p.text)?.0),
        "play" if !p.text.is_empty() => format!("Play {}?", p.text),
        "remind" if !p.text.is_empty() => format!("Set a reminder: {}?", p.text),
        "control" if p.text == "undo" => "Undo the last thing I did?".into(),
        "control" if !asks && p.text.to_lowercase().split(' ').any(|w| w == "this") => format!("Did you mean “{}”?", p.text),
        _ => return None,
    })
}
/// He says what he heard, so you can tell a wrong guess from a wrong word.
pub(super) fn heard_as(ask: &str, q: &str) -> String {
    let short: String = ask.chars().take(80).collect();
    format!("I heard “{}{}”. {q}", short.trim(), if short.len() < ask.len() { "…" } else { "" })
}

/// Your own words first; the model's when yours name no window that's open ("make notepad take up
/// the full screen": no “notepad take”, but Notepad).
fn wanted(ask: &str, plain: &str) -> super::control::Outcome {
    use super::control::{plan, plan_loose, Outcome};
    let loose = || plan_loose(if plain.is_empty() { ask } else { plain });
    match plan(ask) {
        Some(Outcome::Say(t)) if t.starts_with("Nothing called") || t.starts_with("I can't") => loose(),
        Some(o) => o,
        None => loose(),
    }
}

/// "the oven in twenty minutes", "to call mum at five" → what buddycmd.rs takes.
fn remind_words(t: &str) -> String {
    let l = t.to_lowercase();
    let first = l.split(' ').next().unwrap_or_default();
    if l.starts_with("remind me") {
        t.to_string()
    } else if ["to", "about", "in", "at", "that"].contains(&first) {
        format!("remind me {t}")
    } else if ["the", "my", "a", "an", "your", "our"].contains(&first) {
        format!("remind me about {t}")
    } else {
        format!("remind me to {t}")
    }
}

/// "What did I copy?"
pub(super) fn copied() -> String {
    match win::clipboard_text() {
        Some((_, f)) if f.private() => "What you copied is marked private, so I won't show it.".into(),
        Some((t, _)) if !t.trim().is_empty() => format!("You copied: {}", t.chars().take(200).collect::<String>()),
        _ => "There's no text on your clipboard.".into(),
    }
}
/// Files by what they show or are about, when he keeps that index (index.rs): the one it must be,
/// else up to four.
pub(super) fn about(q: &str, kind: &str) -> Vec<PathBuf> {
    if !super::index::ready() || q.is_empty() {
        return Vec::new();
    }
    let k = kind.to_lowercase();
    let kind = KINDS.iter().map(|k| k.0).find(|x| k.contains(x)).unwrap_or(if ["photo", "picture", "pic", "screenshot"].iter().any(|w| k.contains(w)) { "image" } else { "" });
    let hits = super::index::search(q, kind, None).unwrap_or_default();
    let n = if !hits.is_empty() && super::index::clear_winner(&hits) { 1 } else { 4 };
    hits.into_iter().take(n).map(|h| h.path).collect()
}

/// What no quick command knew. `unsure`: the small models couldn't tell what you want either, so it
/// may be heard wrong, and what this one makes of it is asked before it's done. (It always makes
/// something of it: "what's my battery", heard as "Hey Billy, one side of it", pressed a media key.)
pub(super) fn by_voice(ask: &str, unsure: bool) -> Voiced {
    super::index::yield_now();
    let (p, unsure) = match rules(ask, false) {
        Some(p) => (p, false),
        // one look answers it: a whole task around that took a minute and a half
        None if told_to_look(ask) && !super::doer::busy() => {
            log("voice: told to look at the screen");
            remember(true, ask);
            let t = super::look::look(ask);
            return Voiced::Say(if super::voice::called_off() { String::new() } else { t });
        }
        None => match plan_with_model(ask, true) {
            // "stop", while it was thinking: nothing's done any more
            Ok(_) if super::voice::called_off() => return Voiced::Say(String::new()),
            Ok(p) => (p, unsure),
            Err(e) => {
                log(&format!("voice: model failed: {e}"));
                return Voiced::Cant(if e.contains("low on memory") || e.contains("GB free") { "The PC is almost out of memory, so I can't think that one through. Close a few apps and ask me again? The quick things still work.".into() } else { "I couldn't work that one out. Try saying it another way?".into() });
            }
        },
    };
    log(&format!("voice: the model says {}", p.tool));
    remember(true, ask);
    carry(ask, Plan { ask: ask.to_string(), ..p }, unsure)
}

/// Nothing in it he knows. (Typed, he asks what you mean instead: voice.rs)
pub(super) const LOST: &str = "I didn't get that one. Try saying it another way?";

/// Sending things to your phone makes no sense here: files open instead.
fn carry(ask: &str, p: Plan, unsure: bool) -> Voiced {
    // the same again, once you've said yes
    let check = |q: &str| {
        log("voice: not sure he heard that right: he asks first");
        let (ask, p) = (ask.to_string(), p.clone());
        Voiced::Check(heard_as(&ask, q), Box::new(move || carry(&ask, p, false)))
    };
    if let Some(q) = changes(&p, ask).filter(|_| unsure) {
        return check(&q);
    }
    let doer = || {
        if unsure && !is_question(ask) && !wants_look(ask) {
            return check("Shall I do that?");
        }
        super::doer::run_here(ask);
        Voiced::Working
    };
    let files = |found: Vec<PathBuf>, what: &str| {
        fn name(f: &Path) -> String {
            f.file_name().unwrap_or_default().to_string_lossy().to_string()
        }
        let open = |f: &Path| if win::shell_open(&f.to_string_lossy()) { format!("Opening {}.", name(f)) } else { format!("{} didn't open.", name(f)) };
        match found.as_slice() {
            [] => Voiced::Cant(format!("I couldn't find {what}.")),
            [one] if unsure => check(&format!("Open {}?", name(one))),
            [one] => Voiced::Say(open(one)),
            many => Voiced::Pick("Which one should I open?".into(), many.iter().take(4).map(|f| (name(f), { let f = f.clone(); Box::new(move || open(&f)) as Do })).collect()),
        }
    };
    // a question changes nothing: "is anything playing" isn't play or pause
    if is_question(ask) && ["media", "mic", "brightness", "lock", "play", "claude"].contains(&p.tool.as_str()) {
        log("voice: a question, not an order: to the doer");
        return doer();
    }
    let out = match p.tool.as_str() {
        // "why did you do that", "put it back"
        "control" if p.text == "undo" => Voiced::Say(match super::control::plan("undo") {
            Some(super::control::Outcome::Run(c)) => format!("Sorry about that. {}", c.run()),
            _ => "Sorry about that. There's nothing for me to put back.".into(),
        }),
        // (whoever answers this hasn't seen the screen)
        "reply" if !about_him(ask) && (cant(&p.say) || guesses_about_pc(ask, &p.say) || wants_look(ask)) => return doer(),
        "reply" => Voiced::Say(super::mind::only_words(&p.say, ask)),
        "ask" => Voiced::Say(if p.say.is_empty() { "Can you tell me a bit more?".into() } else { p.say.clone() }),
        "open" => match resolve_open(&p.text) {
            Some((label, target)) => Voiced::Say(Act::Open { label, target }.run()),
            // "open that presentation about marketing": a file, not an app
            None => {
                let f = Plan::from_line(&format!("find {}", p.text)).filter(|f| !f.name.is_empty()).unwrap_or_default();
                let found: Vec<PathBuf> = if f.name.is_empty() { Vec::new() } else { search(&f.folder, &f.kind, &f.name, &f.when, 3).into_iter().map(|f| f.0).collect() };
                if found.is_empty() { Voiced::Cant(format!("I can't find “{}” on this PC.", p.text)) } else { files(found, "") }
            }
        },
        "media" if p.text == "play_pause" => Voiced::Say(play_or_pause(ask)),
        "media" => {
            media_key(&p.text);
            Voiced::Say("Done.".into())
        }
        "mic" => {
            let mute = p.text != "unmute";
            Voiced::Say(match win::mic_mute(Some(mute)) {
                Ok(_) => if mute { "Your mic is muted.".into() } else { "Your mic is on.".into() },
                Err(e) => format!("Couldn't change the mic: {e}"),
            })
        }
        "brightness" => {
            let pct = p.count.min(100);
            let done = crate::bright::list().into_iter().filter(|s| s.level.is_some()).filter(|s| crate::bright::set(&s.id, pct).is_ok()).count();
            Voiced::Say(if done > 0 { format!("Brightness {pct}%.") } else { "I can't change the brightness of these screens.".into() })
        }
        "status" => Voiced::Say(status(ask)),
        "lock" => Voiced::Say(Act::Lock.run()),
        "clipboard_get" => Voiced::Say(copied()),
        "note" if !p.text.is_empty() => Voiced::Say(p.text.clone()),
        "find" | "list" => {
            let n = if p.tool == "list" || p.count > 1 { 4 } else if p.name.is_empty() { 1 } else { 3 };
            let what = if p.name.is_empty() { "anything like that".to_string() } else { format!("“{}”", p.name) };
            files(search(&p.folder, &p.kind, &p.name, &p.when, n).into_iter().map(|f| f.0).collect(), &what)
        }
        "search" if super::index::ready() => {
            let q = if p.text.trim().is_empty() { p.name.trim() } else { p.text.trim() };
            let hits = super::index::search(q, &p.kind, when_range(&p.when)).unwrap_or_default();
            let n = if !hits.is_empty() && super::index::clear_winner(&hits) { 1 } else { 4 };
            files(hits.into_iter().take(n).map(|h| h.path).collect(), &format!("anything about “{q}”"))
        }
        // the window in front of you: the quick commands look at which one that is
        "control" if p.text.to_lowercase().split(' ').any(|w| w == "this") && !is_question(ask) => return Voiced::Again(p.text.clone()),
        "control" => {
            use super::control::{Cmd, Outcome};
            let asks = is_question(ask);
            // a page of Settings you said nothing about is a wrong guess ("clear the…" → Clipboard)
            let meant = |c: &Cmd| match c {
                Cmd::Settings { label, .. } => {
                    let a = ask.to_lowercase();
                    a.contains("setting") || label.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w.len() > 3 && a.contains(&w[..w.len().min(5)]))
                }
                _ => true,
            };
            let lost = || Voiced::Cant(LOST.into());
            match wanted(ask, &p.text) {
                o if too_much(&o, ask) => if asks { return doer() } else { lost() },
                Outcome::Run(c) if !meant(&c) => lost(),
                Outcome::Choose(_, cs) if !cs.iter().any(meant) => lost(),
                Outcome::Run(c) if unsure && !asks && !matches!(c, Cmd::Info(_)) => return check(&format!("{}?", c.label())),
                Outcome::Run(c) if !asks || matches!(c, Cmd::Info(_) | Cmd::Settings { .. } | Cmd::Folder { .. }) => Voiced::Say(c.run()),
                Outcome::Say(t) if !t.starts_with("I can't") => Voiced::Say(t),
                Outcome::Confirm(c) if !asks => Voiced::Pick(format!("{}?", c.label()), vec![("Yes".into(), Box::new(move || c.run())), ("No".into(), Box::new(|| "OK, I left it.".into()))]),
                Outcome::Choose(q, cs) if !asks => Voiced::Pick(q, cs.into_iter().take(4).map(|c| (c.label(), Box::new(move || c.run()) as Do)).collect()),
                _ => return doer(),
            }
        }
        "pc" | "search" | "read_text" | "screenshot" => return doer(),
        "play" if !p.text.is_empty() => return Voiced::Again(format!("play {}", p.text)),
        "remind" if !p.text.is_empty() => return Voiced::Again(remind_words(&p.text)),
        _ => Voiced::Cant("I couldn't work that one out. Try saying it another way?".into()),
    };
    if let Voiced::Say(t) | Voiced::Cant(t) = &out {
        remember(false, t);
    }
    out
}

// ---- for "tell me when…" (watch.rs)

pub(super) fn tell(text: &str) {
    reply_to(&Value::Null, text);
}
/// An automation's own question.
pub(super) fn ask_auto(q: &str, answers: Vec<(String, super::tasks::Act)>) {
    ask_then(&Value::Null, q, answers);
}
pub(super) fn send_path(p: &Path) {
    send_file(&Value::Null, p);
}
pub(super) fn send_screen() {
    screenshot(&Value::Null, 0, "");
}
pub(super) fn offer_lock() {
    confirm(&Value::Null, Act::Lock);
}
pub(super) fn kind_matches(kind: &str, p: &Path) -> bool {
    kind_ok(if kind.is_empty() { "any" } else { kind }, p)
}
pub(super) fn name_matches(name: &str, p: &Path) -> bool {
    name.trim().is_empty() || name_ok(name, p)
}
pub(super) fn size_words(b: u64) -> String {
    size(b)
}

/// The watch tool: start one, list them, or stop one.
fn watch(m: &Value, p: &Plan) {
    let a = p.ask.to_lowercase();
    match p.text.as_str() {
        "list" => reply_to(m, &watches_text()),
        "stop" => {
            let all = super::watch::list();
            let words: Vec<String> = p.name.to_lowercase().split_whitespace().map(String::from).collect();
            let hits: Vec<_> = all.iter().filter(|w| words.iter().all(|x| super::watch::describe(w).to_lowercase().contains(x.as_str()))).collect();
            match hits.as_slice() {
                [] if all.is_empty() => reply_to(m, "I'm not watching for anything."),
                [] => reply_to(m, &format!("I'm not watching for that. {}", watches_text())),
                [one] => reply_to(m, &Act::Unwatch { id: one.id, label: String::new() }.run()),
                many => choose(m, "Which one should I stop watching?", many.iter().map(|w| Act::Unwatch { id: w.id, label: super::watch::describe(w) }).collect()),
            }
        }
        what => {
            let w = super::watch::Watch {
                id: 0,
                what: what.to_string(),
                name: p.name.clone(),
                kind: if p.kind == "any" { String::new() } else { p.kind.clone() },
                count: p.count,
                send: a.contains("send"),
                shot: a.contains("screenshot") || a.contains("screen shot"),
                since: 0,
            };
            match super::watch::add(w) {
                Ok(t) => reply_to(m, &t),
                Err(e) => reply_to(m, &e),
            }
        }
    }
}

fn watches_text() -> String {
    let all = super::watch::list();
    if all.is_empty() {
        return "I'm not watching for anything. Ask me like “tell me when the download finishes”.".into();
    }
    let mut s = "I'm watching for:".to_string();
    for (i, w) in all.iter().enumerate() {
        s += &format!("\n{}. {}", i + 1, super::watch::describe(w));
    }
    s + "\n\nSay “stop watching” to stop one."
}

// ---- for Claude Code from the phone (claude.rs)

pub(super) fn say(m: &Value, text: &str) {
    reply_to(m, text);
}
pub(super) fn say_with(m: &Value, text: &str, buttons: Value) {
    reply_with(m, text, Some(buttons));
}

pub(super) fn choose_claude_project(m: &Value, question: &str, picks: Vec<(String, String, String)>) {
    choose(m, question, picks.into_iter().map(|(label, cwd, task)| Act::ClaudeProject { label, cwd, task }).collect());
}

/// ✅ Allow / ✅ All edits this run (edits only) / ❌ Deny for something Claude wants to do.
/// Claude's question on your phone: `q`, then all of `detail`. What doesn't fit in a message goes as a
/// file; if that can't be sent, there's no Allow, since you'd be allowing something you can't see.
pub(super) fn ask_claude_perm(ask_id: &str, q: &str, detail: &str, edit: bool) {
    // (Telegram counts UTF-16; 4096 at most)
    const FITS: usize = 3000;
    let fits = detail.encode_utf16().count() <= FITS;
    let sent = fits || notify::bot_upload("sendDocument", "document", "What Claude wants to do.txt", detail.as_bytes(), &[]).is_ok();
    let q = &match (fits, sent) {
        (true, _) => format!("{q}\n\n{detail}"),
        (_, true) => format!("{q}\n\n{}…\n\n⚠️ That's only the start. All of it is in the file above: read it before you allow it.", detail.chars().take(FITS / 2).collect::<String>()),
        (_, false) => format!("{q}\n\n{}…\n\n⚠️ That's only the start, and I couldn't send you the rest, so you can't allow it from here.", detail.chars().take(FITS / 2).collect::<String>()),
    };
    let id = next_id();
    pending().lock().unwrap().insert(id, (Act::ClaudePerm { id: ask_id.to_string(), q: q.to_string() }, Instant::now()));
    let mut row = Vec::new();
    if sent {
        row.push(json!({ "text": "✅ Allow", "callback_data": format!("ag:y:{id}") }));
    }
    if edit && sent {
        row.push(json!({ "text": "✅ All edits this run", "callback_data": format!("ag:a:{id}") }));
    }
    row.push(json!({ "text": "❌ Deny", "callback_data": format!("ag:n:{id}") }));
    let chat = notify::linked_chat().unwrap_or(0);
    let text: String = q.chars().take(3900).collect();
    if let Err(e) = notify::bot_call("sendMessage", json!({ "chat_id": chat, "text": text, "reply_markup": { "inline_keyboard": [row] } }), 20) {
        log(&format!("couldn't ask: {e}"));
    }
}

fn pending() -> &'static Mutex<HashMap<u64, (Act, Instant)>> {
    static P: OnceLock<Mutex<HashMap<u64, (Act, Instant)>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HashMap::new()))
}

static IDS: AtomicU64 = AtomicU64::new(0);

/// The id of the next question's buttons, a hundred apart (a list numbers its choices from it, and
/// taking one leaves the other questions). Each run starts somewhere random: his old questions are
/// still in your chat after a restart, and an old Allow must never fit a new question.
fn next_id() -> u64 {
    if IDS.load(Ordering::SeqCst) == 0 {
        use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
        let mut b = [0u8; 8];
        let _ = unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        let start = ((u64::from_le_bytes(b) ^ crate::cc::now_ms() as u64) >> 12) + 1; // (52 bits: room to count)
        let _ = IDS.compare_exchange(0, start * 100, Ordering::SeqCst, Ordering::SeqCst);
    }
    IDS.fetch_add(100, Ordering::SeqCst)
}

/// A button of its own for something to do: its id.
fn offer(act: Act) -> u64 {
    let id = next_id();
    pending().lock().unwrap().insert(id, (act, Instant::now()));
    id
}

fn confirm(m: &Value, act: Act) {
    let id = next_id();
    let q = act.question();
    log(&format!("→ asks: {q}"));
    remember(false, &q);
    pending().lock().unwrap().insert(id, (act, Instant::now()));
    let chat = notify::linked_chat().unwrap_or(0);
    let sent = notify::bot_call(
        "sendMessage",
        json!({
            "chat_id": chat, "text": q,
            "reply_parameters": { "message_id": m["message_id"], "allow_sending_without_reply": true },
            "reply_markup": { "inline_keyboard": [[{ "text": "✅ Allow", "callback_data": format!("ag:y:{id}") }, { "text": "❌ Deny", "callback_data": format!("ag:n:{id}") }]] },
        }),
        20,
    );
    if let Err(e) = sent {
        log(&format!("couldn't ask: {e}"));
        // you never saw it: a "yes" typed next isn't about this
        pending().lock().unwrap().remove(&id);
    }
}

// ------------------------------------------------------------------ voice

fn whisper_dir() -> PathBuf {
    base_dir().join("whisper")
}

/// The best speech model there: small, then base, then tiny.
fn whisper_model() -> Option<PathBuf> {
    ["ggml-small.bin", "ggml-base.bin", "ggml-tiny.bin", "ggml-small.en.bin", "ggml-base.en.bin"].iter().map(|n| whisper_dir().join("models").join(n)).find(|p| p.exists())
}

const WHISPER_HINT: &str = "Send me the last PDF from Downloads. Open Notepad and send the text. Take a screenshot. Lock my PC. Open Chrome, Spotify, VS Code. Volume up, next song, mute mic. Brightness 40. What did I copy? Deskbud, Telegram, WhatsApp.";

fn transcribe(ogg: &[u8]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let cli = whisper_dir().join("bin").join("whisper-cli.exe");
    let model = whisper_model();
    let (true, Some(model)) = (cli.exists(), model) else {
        return Err(super::models::waiting(None).unwrap_or_else(|| format!("speech-to-text isn't installed (whisper-cli.exe and a ggml model in {})", whisper_dir().display())));
    };
    let ff = crate::convert::ffmpeg().ok_or("FFmpeg isn't installed (winget install Gyan.FFmpeg)")?;
    let dir = std::env::temp_dir().join("deskbud-agent");
    let _ = std::fs::create_dir_all(&dir);
    let n = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let (src, wav) = (dir.join(format!("{n}.ogg")), dir.join(format!("{n}.wav")));
    std::fs::write(&src, ogg).map_err(|e| e.to_string())?;
    let conv = std::process::Command::new(ff)
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(&src)
        .args(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"])
        .arg(&wav)
        .creation_flags(0x0800_0000)
        .output();
    let _ = std::fs::remove_file(&src);
    if !conv.is_ok_and(|o| o.status.success()) {
        let _ = std::fs::remove_file(&wav);
        return Err("FFmpeg couldn't read the voice note".into());
    }
    // whisper reads a 30 s window however short the note: 768 (~15 s; 1500 is 30 s) and greedy
    // took the 8 kept voice notes from 7.8 s to 3.5 s each, all 8 right (one better than before).
    // Sized to the clip (192-320) was faster still but repeated and misheard (2026-12-14).
    let secs = std::fs::metadata(&wav).map(|m| m.len() as f64 / 32000.0).unwrap_or(30.0);
    let ctx = (((secs + 2.0) * 50.0).ceil() as u32).clamp(768, 1500).to_string();
    let out = std::process::Command::new(&cli)
        .arg("-m")
        .arg(&model)
        .arg("-f")
        .arg(&wav)
        // English (you speak it to me), primed with words you'll say, so "notepad" isn't "note pad"
        .args(["-nt", "-np", "-l", "en", "-t", "8", "-bs", "1", "-bo", "1", "-ac", &ctx, "--prompt", WHISPER_HINT])
        .current_dir(whisper_dir().join("bin"))
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW; normal priority: you're waiting on it
        .output();
    let _ = std::fs::remove_file(&wav);
    let out = out.map_err(|e| format!("whisper didn't run ({e})"))?;
    if !out.status.success() {
        return Err("whisper failed".into());
    }
    Ok(clean_transcript(&String::from_utf8_lossy(&out.stdout)))
}

/// whisper's text without its markers ("[BLANK_AUDIO]", "(music)").
fn clean_transcript(s: &str) -> String {
    let mut out = String::new();
    let mut skip = 0;
    for c in s.chars() {
        match c {
            '[' | '(' => skip += 1,
            ']' | ')' if skip > 0 => skip -= 1,
            _ if skip == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(folder: &str, kind: &str, count: u32) -> Option<Plan> {
        Some(Plan::files(folder, kind, count))
    }

    #[test]
    fn rules_send_recent_files() {
        assert_eq!(rules("send me the last image I downloaded", false), files("downloads", "image", 1));
        assert_eq!(rules("Send me last downloaded image", false), files("downloads", "image", 1));
        assert_eq!(rules("latest 3 screenshots", false), files("screenshots", "image", 3));
        assert_eq!(rules("last pdf", false), files("any", "pdf", 1));
        assert_eq!(rules("last download", false), files("downloads", "any", 1));
        assert_eq!(rules("send me the last two videos from downloads", false), files("downloads", "video", 2));
        assert_eq!(rules("last screenshot", false), files("screenshots", "image", 1));
        assert_eq!(rules("show me my recent downloads", false), Some(Plan { tool: "list".into(), ..Plan::files("downloads", "any", 10) }));
    }

    #[test]
    fn a_screenshot_however_its_typed() {
        for t in ["Send me screenshot of the screen", "Send me a screenshot of", "Sent me screenshot", "sent a screenshot", "No, send me screenshot of the screen", "Can you screenshot tab", "Can you see screenshot tab??", "can u send me screen shot pls", "ss", "take a screnshot now", "Screenshoot", "another screenshot", "send me a screenshot again please", "one more screenshot", "What can you see?"] {
            let p = rules(t, false).unwrap_or_else(|| panic!("{t}"));
            assert_eq!((p.tool.as_str(), p.count, p.text.as_str()), ("screenshot", 0, ""), "{t}");
        }
        for (t, n) in [("screenshot of screen 2 only", 2), ("send me a screenshot of the second screen", 2), ("screen 1 screenshot", 1), ("ss of monitor two", 2)] {
            assert_eq!(rules(t, false).map(|p| (p.tool, p.count)), Some(("screenshot".into(), n)), "{t}");
        }
        // files, watches, and more than a picture
        for t in ["latest 3 screenshots", "last screenshot", "delete the screenshot", "where are my screenshots", "find the screenshot of the invoice", "open gmail and send me a screenshot", "how do i take a screenshot", "tell me when chrome says done and send a screenshot"] {
            assert!(rules(t, false).is_none_or(|p| p.tool != "screenshot"), "{t}");
        }
        assert!(wants_shot_count("screenshot of screen 2") && !wants_shot_count("open gmail and send me one screenshot"));
    }

    #[test]
    fn clicks_and_tabs_stay_in_the_window_in_front() {
        for (t, want) in [("Click allow", "Click allow"), ("Click allow button", "Click allow button"), ("please tap save", "tap save"), ("press enter", "press enter"), ("Click on the textbox", "Click on the textbox"), ("Close that tab", "Close that tab"), ("close brave tab", "close brave tab"), ("Close that sound booster tab", "Close that sound booster tab")] {
            assert_eq!(rules(t, false), Some(Plan::with_text("do", want)), "{t}");
        }
        for t in ["close notepad", "press release for the launch", "open gmail and click compose", "tap water facts", "click"] {
            assert!(rules(t, false).is_none_or(|p| p.tool != "do") || t.starts_with("tap water"), "{t}");
        }
    }

    #[test]
    fn a_screenshot_after_something_else() {
        for (t, first) in [("Open gmail on brave and send me a screenshot", "Open gmail on brave"), ("Open reddit on brave and go to notification and send me a screenshot", "Open reddit on brave and go to notification"), ("Just click cancel and send me screenshot", "Just click cancel"), ("open notepad, then send me a ss", "open notepad"), ("minimize brave and then take a screenshot", "minimize brave")] {
            assert_eq!(then_shot(t).map(|x| x.0).as_deref(), Some(first), "{t}");
        }
        assert_eq!(then_shot("Open reddit.com on screen 2 and send me a screenshot of screen 2").unwrap().1.count, 2);
        for t in ["No, send me screenshot of the screen", "tell me when chrome says done and send a screenshot", "open gmail and send it to me", "screenshot", "İİ and send me a screenshot", "and send a screenshot", "Don't close brave and send me a screenshot"] {
            assert!(then_shot(t).is_none(), "{t}");
        }
    }

    #[test]
    fn which_screen_and_what_to_open() {
        for (t, rest, n) in [("Open reddit.com on screen 2", "Open reddit.com", 2), ("In screen 2 open brave", "open brave", 2), ("open notes on the second monitor", "open notes", 2), ("open chrome", "open chrome", 0), ("open the notes on screen 2 fixes", "open the notes on screen 2 fixes", 0)] {
            assert_eq!(on_which_screen(t), (rest.to_string(), n), "{t}");
        }
        for t in ["Open gmail on brave", "Open reddit.com on screen 2", "Type reddit.com on brave", "search youtube for cat videos", "open youtube in chrome"] {
            assert!(matches!(opens(t), Some((Opens::Page(_), _))), "{t}");
        }
        for t in ["Open a claude session", "open gmail and click compose", "type hello.", "type this. now", "go", "open", "", "open it", "open the last pdf", "play"] {
            assert!(opens(t).is_none(), "{t}");
        }
    }

    #[test]
    fn short_names_for_apps() {
        assert!(matches!(opens("Open file manager"), Some((Opens::App(..), 0))));
        assert!(shortens("vscode", "visual studio code") && shortens("obsstudio", "obs studio") && shortens("msteams", "ms teams"));
        for (s, n) in [("notebook", "notepad"), ("code", "visual studio code"), ("vs", "visual studio"), ("vscodex", "visual studio code"), ("", "a b"), ("mail", "mail")] {
            assert!(!shortens(s, n), "{s} {n}");
        }
    }

    #[test]
    fn a_click_is_on_what_you_named() {
        assert!(names_it("click the save button", "Save") && names_it("tap reply on that mail", "Reply") && names_it("click setings", "Settings"));
        for (t, q) in [("Check now", "Local desk buddy listen test Running"), ("Opened?", "Local desk buddy listen test Running"), ("Send the other one", "Share"), ("Why just count the number", "Des"), ("Where?", "More")] {
            assert!(!names_it(t, q), "{t}");
        }
    }

    #[test]
    fn several_windows_one_at_a_time() {
        assert_eq!(one_each("Minimize notepad and notebook").unwrap(), ["Minimize notepad", "Minimize notebook"]);
        assert_eq!(one_each("please close teams, notepad and calculator").unwrap(), ["close teams", "close notepad", "close calculator"]);
        assert!(one_each("close notepad and open chrome").is_none() && one_each("close notepad").is_none() && one_each("close").is_none());
    }

    #[test]
    fn dont_is_not_an_order() {
        for t in ["Don’t close brave", "don't close brave", "never open that", "dont minimize the window"] {
            let p = rules(t, false).unwrap_or_else(|| panic!("{t}"));
            assert_eq!(p.tool, "reply", "{t}");
        }
        assert!(rules("don't forget to call mum", false).is_none_or(|p| p.tool != "reply"));
    }

    #[test]
    fn no_see_it_when_a_picture_follows() {
        assert!(done_buttons().is_some());
        SHOT_NEXT.set(true);
        assert!(done_buttons().is_none());
        SHOT_NEXT.set(false);
    }

    #[test]
    fn open_claude_is_the_app_when_its_there() {
        let there = typed_app("Claude").is_some();
        for t in ["Open claude", "Open claude app", "please open claude desktop app", "open claude on screen 2"] {
            assert_eq!(claude_app(t), there, "{t}");
            assert_eq!(rules(t, false).is_none_or(|p| p.tool != "claude"), there, "{t}");
            assert_eq!(matches!(opens(t), Some((Opens::App(..), _))), there, "{t}");
        }
        if let Some((Opens::App(l, target), n)) = opens("open claude on screen 2") {
            println!("{l}: {target}");
            assert_eq!((l.as_str(), n), ("Claude", 2));
        }
        for t in ["start a claude session", "open claude code", "ask claude to fix the build"] {
            assert_eq!(rules(t, false).map(|p| p.tool).as_deref(), Some("claude"), "{t}");
        }
    }
    #[test]
    fn claude_usage_in_words() {
        for t in ["How much claude code usage left?", "claude usage", "what's my claude limit", "/usage"] {
            assert_eq!(rules(t, false).map(|p| p.tool).as_deref(), Some("usage"), "{t}");
        }
        assert_ne!(rules("ask claude to fix the usage page", false).map(|p| p.tool).as_deref(), Some("usage"));
        let u = json!({ "at": 1_000_000_000u64, "five_hour": { "pct": 42.4, "resets_at": 1_007_800.0 }, "seven_day": { "pct": 80.0, "resets_at": 1_260_000.0 } });
        assert_eq!(usage_words(&u, 1_000_000), "Claude\nThese 5 hours: 58% left, starts over in 2 h 10 min\nThis week: 20% left, starts over in 3 days");
        let later = usage_words(&u, 1_010_800);
        assert!(later.contains("These 5 hours: I don't know") && later.contains("58% was left then") && !later.contains("all of it") && later.contains("as of 3 h ago"), "{later}");
    }

    #[test]
    fn odd_messages_do_no_harm() {
        let long = "send me a screenshot ".repeat(400);
        for t in ["", " ", "’", "🙂🙂", "/", "tab", "close", "click", "screen", "screenshot 99999999999999999999", "ß".repeat(3000).as_str(), long.as_str(), "\u{202e}close tab", "claude", "0", "-1", "null", "{\"tool\":\"lock\"}", "ag:y:1", "ss ss ss"] {
            let _ = rules(t, true);
            let _ = rules(t, false);
            assert!(!is_cancel(t));
        }
        for d in ["ag:", "ag:c:", "ag:x:1", "ag:y:99999999999999999999999", "ag:y:-1"] {
            assert!(on_callback(&json!({ "id": "1", "data": d })), "{d}");
        }
        assert!(!on_callback(&json!({ "data": "y:p1" })) && !on_callback(&json!({})));
    }

    /// What he'd ask on the PC's screen comes to the phone with its answers, and the answer does it.
    #[test]
    fn his_questions_come_to_the_phone() {
        use super::super::tasks::Did;
        let _one = notify::fake::ONE.lock().unwrap();
        notify::fake::take();
        let done = Arc::new(AtomicBool::new(false));
        let d2 = done.clone();
        // (settled there, a question in a question too)
        let d = super::super::voice::from_phone(Did::Choose("Click “Delete”?".into(), vec![
            ("Yes".into(), Box::new(move || Did::Choose("Really?".into(), vec![("Yes".into(), Box::new(move || { d2.store(true, Ordering::SeqCst); Did::Done("Clicked.".into()) }) as super::super::tasks::Act)]))),
            ("No".into(), Box::new(|| Did::Cant("OK, I left it.".into()))),
        ]));
        assert_eq!(phone_did(&Value::Null, d), Some(String::new()));
        let button = |sent: &[(String, Value)], i: usize| sent.last().unwrap().1["reply_markup"]["inline_keyboard"][i][0]["callback_data"].as_str().unwrap().to_string();
        let sent = notify::fake::take();
        assert!(sent[0].1["text"].as_str().unwrap().contains("Delete"), "{sent:?}");
        let press = |data: &str| {
            let id: u64 = data.rsplit(':').next().unwrap().parse().unwrap();
            let act = pending().lock().unwrap().remove(&id).unwrap().0;
            act.run()
        };
        assert!(!done.load(Ordering::SeqCst), "nothing before the answer");
        press(&button(&sent, 0));
        let sent = notify::fake::take();
        assert!(sent.iter().any(|x| x.1["text"].as_str().is_some_and(|t| t.contains("Really?"))), "{sent:?}");
        press(&button(&sent, 0));
        assert!(done.load(Ordering::SeqCst));
        notify::fake::take();
    }

    #[test]
    fn a_typed_yes_answers_only_the_last_question() {
        let _one = notify::fake::ONE.lock().unwrap();
        assert_eq!((yes_or_no("Yes!"), yes_or_no("no."), yes_or_no("yes and open chrome"), yes_or_no("Don’t")), (Some(true), Some(false), None, Some(false)));
        confirm(&Value::Null, Act::Clipboard("a test".into()));
        assert!(matches!(typed_answer(true), Some(Some(Act::Clipboard(t))) if t == "a test"));
        assert!(typed_answer(true).is_none(), "once");
        confirm(&Value::Null, Act::Clipboard("another".into()));
        assert!(matches!(typed_answer(false), Some(None)));
        confirm(&Value::Null, Act::Clipboard("a third".into()));
        remember(true, "what time is it");
        remember(false, "It's five.");
        assert!(typed_answer(true).is_none(), "something else was said since");
        ask_then(&Value::Null, "Click “Save”?", vec![("✅ Yes".into(), Box::new(|| super::super::tasks::Did::Done("ok".into()))), ("❌ No".into(), Box::new(|| super::super::tasks::Did::Cant("left".into())))]);
        assert_eq!(typed_answer(false).unwrap().unwrap().label(), "❌ No");
        choose(&Value::Null, "Which one?", vec![Act::Say("notes".into()), Act::Say("todo".into())]);
        assert!(typed_answer(true).is_none(), "yes to which one is no answer");
        notify::fake::take();
    }

    /// Refresh puts the new picture where the old one was; "See it" under words sends one.
    #[test]
    fn a_picture_is_refreshed_in_place() {
        let _one = notify::fake::ONE.lock().unwrap();
        notify::fake::take();
        assert_eq!((shot_of("2"), shot_of("w1234"), shot_of("0"), shot_of("x")), ((2, None), (0, Some(1234)), (0, None), (0, None)));
        let row = [json!({ "text": "🔄 Refresh", "callback_data": "ag:s:2" })];
        send_shot(&Value::Null, b"jpg", "In front: Word", &row, Some(42)).unwrap();
        send_shot(&json!({ "message_id": 9 }), b"jpg", "In front: Word", &row, None).unwrap();
        let sent = notify::fake::take();
        assert_eq!(sent.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["editMessageMedia", "sendPhoto"]);
        assert_eq!(sent[0].1["message_id"], "42");
        let media: Value = serde_json::from_str(sent[0].1["media"].as_str().unwrap()).unwrap();
        assert_eq!(media, json!({ "type": "photo", "media": "attach://pic", "caption": "In front: Word" }));
        assert!(sent.iter().all(|x| x.1["reply_markup"].as_str().unwrap().contains("ag:s:2")));
        assert!(sent[1].1["reply_parameters"].as_str().unwrap().contains('9'));
    }

    /// His questions stay in the chat after a restart. An old button does nothing, whatever he asks now.
    #[test]
    fn a_button_from_before_a_restart_answers_nothing() {
        let _one = notify::fake::ONE.lock().unwrap();
        notify::fake::take();
        let step = |n: u64| Act::DoerPerm { id: u64::MAX - n, q: format!("Step {n}?") };
        let ask = |n: u64| {
            confirm(&Value::Null, step(n));
            ask_doer_perm(u64::MAX - n, &format!("Do step {n}?"));
            ask_claude_perm("nobody", &format!("Claude, {n}?"), "ls", true);
            choose(&Value::Null, "Which one?", vec![step(n), step(n)]);
            let mut ids = vec![format!("ag:c:{}", offer(step(n)))];
            for (_, b) in notify::fake::take() {
                for row in b["reply_markup"]["inline_keyboard"].as_array().into_iter().flatten() {
                    ids.extend(row.as_array().into_iter().flatten().filter_map(|x| x["callback_data"].as_str()).map(String::from));
                }
            }
            ids
        };
        let id = |d: &String| d.rsplit(':').next().unwrap().parse::<u64>().unwrap();
        let old = ask(1);
        assert!(old.len() >= 10, "{old:?}");
        // he restarts: what he was waiting for is gone, the messages aren't
        old.iter().for_each(|d| { pending().lock().unwrap().remove(&id(d)); });
        IDS.store(0, Ordering::SeqCst);
        let new = ask(2);
        for d in &old {
            assert!(on_callback(&json!({ "id": "1", "data": d, "message": { "message_id": 5 } })));
        }
        let said = notify::fake::take();
        assert_eq!(said.iter().filter(|x| x.1["text"].as_str().is_some_and(|t| t.contains("ran out"))).count(), old.len(), "{said:?}");
        assert!(new.iter().all(|d| pending().lock().unwrap().contains_key(&id(d))), "the new questions still wait");
        // and the new ones do answer, once
        let no = new.iter().find(|d| d.starts_with("ag:n:")).unwrap();
        for left in ["Left alone", "Too late"] {
            on_callback(&json!({ "id": "1", "data": no, "message": { "message_id": 6 } }));
            assert!(notify::fake::take().iter().any(|x| x.1["text"].as_str().is_some_and(|t| t.starts_with(left))), "{left}");
        }
        new.iter().for_each(|d| { pending().lock().unwrap().remove(&id(d)); });
    }

    /// The whole message is in the question, and a typed yes still answers it.
    #[test]
    fn a_long_question_takes_a_typed_yes() {
        let _one = notify::fake::ONE.lock().unwrap();
        notify::fake::take();
        let q = format!("Send “{}” to Asha?", "see you at nine ".repeat(60));
        ask_then(&Value::Null, &q, vec![("Yes".into(), Box::new(|| super::super::tasks::Did::Done("ok".into())))]);
        assert!(notify::fake::take().iter().any(|x| x.1["text"] == q.as_str()));
        assert!(matches!(typed_answer(true), Some(Some(Act::Then { .. }))));
        set_options(&[]);
    }

    /// A question that never reached you can't be answered by the next "yes" you type.
    #[test]
    fn a_question_that_never_arrived_is_dropped() {
        let _one = notify::fake::ONE.lock().unwrap();
        confirm(&Value::Null, Act::Clipboard(notify::fake::LOST.into()));
        assert!(typed_answer(true).is_none());
        ask_then(&Value::Null, notify::fake::LOST, vec![("Yes".into(), Box::new(|| super::super::tasks::Did::Done("ok".into())))]);
        assert!(typed_answer(true).is_none() && !has_options());
        notify::fake::take();
    }

    /// PHONE_SAID=<file, a message a line>: what each would come to. Nothing is done.
    #[test]
    #[ignore = "reads your own messages with the real Mind"]
    fn reads_phone_messages() {
        let f = std::env::var("PHONE_SAID").expect("PHONE_SAID");
        for t in std::fs::read_to_string(f).unwrap().lines().filter(|l| !l.trim().is_empty()) {
            if is_cancel(t) {
                println!("{t}\n    cancel");
                continue;
            }
            if let Some(p) = rules(t, false) {
                println!("{t}\n    rules: {} {:?} {}", p.tool, if p.text.is_empty() { &p.name } else { &p.text }, if p.count > 1 { p.count.to_string() } else { String::new() });
                continue;
            }
            if let Some((a, _)) = then_shot(t) {
                println!("{t}\n    first {a:?}, then a screenshot");
                continue;
            }
            if tabs_of(t).is_some() {
                println!("{t}\n    lists the tabs");
                continue;
            }
            if let Some((o, n)) = opens(t) {
                println!("{t}\n    opens {} screen {n}", match o { Opens::Page(a) => format!("{a:?}"), Opens::App(l, t) => format!("{l} ({t})") });
                continue;
            }
            match super::super::mind::read(t) {
                Some(r) => {
                    let steps = super::super::mind::steps(&r, t);
                    println!("{t}\n    mind {:.0}% {} ms: {}{}", r.sure * 100.0, r.took.as_millis(), r.lines.join(" / "), if r.sure < 0.6 { "  → big model" } else if steps.iter().all(|s| r.sure >= if super::super::tasks::harmless(s) { 0.6 } else { 0.8 }) { "" } else { "  → asks first" });
                }
                None => println!("{t}\n    (no Mind)"),
            }
        }
    }

    #[test]
    fn rules_leave_names_to_the_model() {
        assert_eq!(rules("send me the last invoice pdf", false), None);
        assert_eq!(rules("last thing Rahul sent", false), None);
        assert_eq!(rules("open chrome", false), None);
        assert_eq!(rules("last one", false), None);
    }

    #[test]
    fn rules_typing_is_typed() {
        for t in ["Type yes", "In the text box type yes and enter", "type run the tests in claude", "type stop claude and enter"] {
            assert_eq!(rules(t, false).map(|p| p.tool).as_deref(), Some("type"), "{t}");
        }
        assert_eq!(rules("ask claude to type the names", false).map(|p| p.tool).as_deref(), Some("claude"));
        assert!(rules("type reddit.com on brave", false).is_none());
    }

    #[test]
    fn rules_quick_actions() {
        assert_eq!(rules("screenshot", false).unwrap().tool, "screenshot");
        assert_eq!(rules("What's on my screen?", false).unwrap().tool, "screenshot");
        assert_eq!(rules("Lock my PC", false).unwrap().tool, "lock");
        assert_eq!(rules("battery", false).unwrap().tool, "status");
        assert_eq!(rules("next song", false), Some(Plan::with_text("media", "next")));
        assert_eq!(rules("mute mic", false), Some(Plan::with_text("mic", "mute")));
        assert_eq!(rules("https://example.com/a?b=1", false), Some(Plan::with_text("note", "https://example.com/a?b=1")));
    }

    #[test]
    fn screen_watch_rules() {
        let t = |s: &str| rules(s, false).map(|p| (p.text, p.name));
        let w = |k: &str, n: &str| Some((k.to_string(), n.to_string()));
        assert_eq!(t("tell me when vs code says build succeeded"), w("screen", "vs code > build succeeded"));
        assert_eq!(t("Let me know when Teams shows a message from Sunny"), w("screen", "teams > a message from sunny"));
        assert_eq!(t("ping me when “Export complete” appears in premiere"), w("screen", "premiere > \"export complete\""));
        assert_eq!(t("tell me when \"Uploading\" disappears in chrome"), w("screen_gone", "chrome > \"uploading\""));
        assert_eq!(t("notify me when the installer window says finished"), w("screen", "installer > finished"));
        assert_eq!(t("tell me when \"done\" shows up"), w("screen", " > \"done\""));
        // the other watches are untouched
        assert_eq!(t("tell me when the charger gets unplugged").map(|x| x.0), Some("unplugged".into()));
        assert_eq!(t("tell me when the zip finishes downloading").map(|x| x.0), Some("download".into()));
        assert_eq!(t("let me know when my meeting ends").map(|x| x.0), Some("call_ends".into()));
    }

    #[test]
    fn watch_rules_need_no_model() {
        let t = |s: &str| rules(s, false).map(|p| (p.tool, p.text, p.count, p.kind));
        assert_eq!(t("Let me when the charger gets unplugged."), Some(("watch".into(), "unplugged".into(), 0, "any".into())));
        assert_eq!(t("tell me when it's plugged in"), Some(("watch".into(), "plugged_in".into(), 0, "any".into())));
        assert_eq!(t("tell me if my battery goes below 30%"), Some(("watch".into(), "battery_low".into(), 30, "any".into())));
        assert_eq!(t("ping me when it's charged to 80"), Some(("watch".into(), "charged".into(), 80, "any".into())));
        assert_eq!(t("tell me when the zip finishes downloading"), Some(("watch".into(), "download".into(), 1, "archive".into())));
        assert_eq!(t("tell me if anyone uses my laptop"), Some(("watch".into(), "activity".into(), 0, "any".into())));
        assert_eq!(t("let me know when my meeting ends"), Some(("watch".into(), "call_ends".into(), 0, "any".into())));
        assert_eq!(t("tell me when the build is done"), Some(("watch".into(), "cpu_idle".into(), 0, "any".into())));
        assert_eq!(t("remind me when charger is unplugged"), Some(("watch".into(), "unplugged".into(), 0, "any".into())));
        assert_eq!(t("keep an eye on the battery and tell me if it drops below 15"), Some(("watch".into(), "battery_low".into(), 15, "any".into())));
        assert_eq!(t("when my laptop gets unplugged message me"), Some(("watch".into(), "unplugged".into(), 0, "any".into())));
        // not watches: a reminder note stays a note
        assert_eq!(t("remind me to call mom"), None);
        assert_eq!(t("tell me a joke"), None);
        assert!(quick("tell me when the charger gets unplugged").is_some());
    }

    #[test]
    fn watch_numbers_and_list() {
        let p = settle(Plan { text: "battery_low".into(), ..Plan::new("watch") }, "tell me if my battery goes below 30");
        assert_eq!(p.count, 30);
        assert_eq!(rules("what are you watching?", false), Some(Plan::with_text("watch", "list")));
    }

    #[test]
    fn cancel_words() {
        for t in ["cancel", "Never mind", "nvm", "forget it!", "/cancel"] {
            assert!(is_cancel(t), "{t}");
        }
        for t in ["stop the music", "stop", "cancel my meeting", "pause"] {
            assert!(!is_cancel(t), "{t}");
        }
    }

    #[test]
    fn quick_ones_skip_the_queue() {
        for t in ["pause", "next song", "lock my pc", "screenshot", "battery", "mute mic", "send me the last image i downloaded"] {
            assert!(quick(t).is_some(), "{t}");
        }
        for t in ["find me a picture of a watch", "send my resume", "open notepad and send me the text"] {
            assert!(quick(t).is_none(), "{t}");
        }
    }

    #[test]
    fn numbers_pick_from_the_last_list_only() {
        assert_eq!(rules("2", true).unwrap(), Plan { count: 2, ..Plan::new("pick") });
        assert_eq!(rules("the second one", true).unwrap().count, 2);
        assert_eq!(rules("first", true).unwrap().count, 1);
        assert_eq!(rules("send the 3rd one", true).unwrap().count, 3);
        assert_eq!(rules("send 3", true).unwrap().count, 3);
        assert_eq!(rules("2", false), None);
    }

    #[test]
    fn model_answers_are_checked() {
        let p = Plan::from_model(&json!({ "tool": "find", "folder": "C:\\Windows", "kind": "exe", "name": "x", "count": 999, "text": "", "say": "" })).unwrap();
        assert_eq!((p.folder.as_str(), p.kind.as_str(), p.count), ("any", "any", 100));
        assert_eq!(Plan::from_model(&json!({ "tool": "shell", "text": "del *" })), None);
        // only a number you send picks from a list, never the model
        assert_eq!(Plan::from_model(&json!({ "tool": "pick", "count": 1 })), None);
    }

    #[test]
    fn file_matching() {
        assert!(name_ok("invoice march", Path::new(r"C:\d\Acme Invoice - March.pdf")));
        assert!(!name_ok("invoice april", Path::new(r"C:\d\Acme Invoice - March.pdf")));
        assert!(name_ok("", Path::new(r"C:\d\x.pdf")));
        assert!(kind_ok("image", Path::new("a.JPG")));
        assert!(!kind_ok("image", Path::new("a.pdf")));
        assert!(!kind_ok("any", Path::new("a.crdownload")));
        assert!(kind_ok("document", Path::new("a.docx")));
    }

    /// The model's picks for asks the rules don't take. Needs a llama-server on AGENT_PORT running
    /// the text model, like text actions start it:
    /// AGENT_PORT=8490 cargo test --release --lib agent::tests::eval_model -- --ignored --nocapture
    #[test]
    #[ignore]
    fn eval_model() {
        use std::io::{Read, Write};
        let port: u16 = std::env::var("AGENT_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8490);
        // (ask, tool, folder, kind, name words that must be there)
        let cases: &[(&str, &str, &str, &str, &str)] = &[
            ("send me the invoice pdf", "find", "any", "pdf", "invoice"),
            ("let me know once the terminal prints all tests passed", "watch", "", "", "tests"),
            ("keep an eye on outlook and message me if an email from priya comes in", "watch", "", "", "priya"),
            ("pls send me my resume", "find", "any", "", "resume"),
            ("can you send the photo of my aadhaar card", "find", "any", "image", "aadhaar"),
            ("what did i download today", "list", "downloads", "any", ""),
            ("what's in my downloads folder", "list", "downloads", "", ""),
            ("send me the excel sheet from desktop", "find", "desktop", "document", ""),
            ("send the 2 newest videos", "find", "any", "video", ""),
            ("i need the boarding pass i downloaded", "find", "downloads", "", "boarding"),
            ("open chrome", "open", "", "", ""),
            ("open spotify on my laptop", "open", "", "", ""),
            ("open github.com", "open", "", "", ""),
            ("yt pls", "open", "", "", ""),
            ("play some music", "media", "", "", ""),
            ("stop the song", "media", "", "", ""),
            ("turn the volume up", "media", "", "", ""),
            ("make it louder", "media", "", "", ""),
            ("skip this track", "media", "", "", ""),
            ("mute my microphone please", "mic", "", "", ""),
            ("turn my mic back on", "mic", "", "", ""),
            ("make the screen brighter", "brightness", "", "", ""),
            ("set brightness to 70", "brightness", "", "", ""),
            ("lock the laptop now", "lock", "", "", ""),
            ("is my laptop charging", "status", "", "", ""),
            ("how much charge is left", "status", "", "", ""),
            ("which apps are open", "status", "", "", ""),
            ("what's on the screen right now", "screenshot", "", "", ""),
            ("show me what my pc is showing", "screenshot", "", "", ""),
            ("send me what I copied", "clipboard_get", "", "", ""),
            ("copy this to my pc: meeting at 5 in room 4", "clipboard_set", "", "", ""),
            ("remind me to buy milk", "note", "", "", ""),
            ("note: call the bank tomorrow", "note", "", "", ""),
            ("delete all my screenshots", "pc", "", "", ""),
            ("how many folders are there on the home screen", "pc", "", "", ""),
            ("what's the biggest file in my downloads", "pc", "", "", ""),
            ("is there any app that starts with windows", "pc", "", "", ""),
            // from the Telegram test, 2026-12-14 22.21: both minimized every window
            ("Which screen currently are in?", "pc", "", "", ""),
            ("Which screen is currently deskbud inn?", "pc", "", "", ""),
            ("which screen is chrome on", "pc", "", "", ""),
            ("find me a picture of a person standing on a wall", "search", "", "image", ""),
            ("the photo where we're all at the beach", "search", "", "image", ""),
            ("send the screenshot of that shipping dashboard", "search", "", "", ""),
            ("the doc about converting crystal reports", "search", "", "", ""),
            ("pic of the watch from that reel", "search", "", "image", ""),
            ("shut down the pc", "control", "", "", ""),
            ("hi", "reply", "", "", ""),
            ("what can you do", "help", "", "", ""),
            ("send my last screensht", "find", "screenshots", "", ""),
            ("snd me lattest pdf frm downlods", "find", "downloads", "pdf", ""),
            ("the zip file i got yesterday", "find", "", "archive", ""),
            ("send the song i downloaded", "find", "downloads", "audio", ""),
            ("photo of the whiteboard from my screenshots", "find", "screenshots", "image", "whiteboard"),
            ("can you open notepad and send me the text", "read_text", "", "", ""),
            ("send me what i wrote in notepad", "read_text", "", "", ""),
            ("send the note about questions for sam", "read_text", "", "", "sam"),
            ("whats in my sticky notes", "read_text", "", "", ""),
            ("why is my laptop slow", "control", "", "", ""),
            // Windows itself, worded so the rules miss them (the model must say control)
            ("could you switch the whole thing to the dark look", "control", "", "", ""),
            ("my earbuds wont connect, turn on the bluetooth thing", "control", "", "", ""),
            ("set the sound to like 35 percent", "control", "", "", ""),
            ("get the chrome window out of the way", "control", "", "", ""),
            ("put vs code on the right half of the screen", "control", "", "", ""),
            ("bring outlook to the front", "control", "", "", ""),
            ("which program is eating all my memory", "control", "", "", ""),
            ("am i running out of storage", "control", "", "", ""),
            ("take me to the windows update page", "control", "", "", ""),
            ("restart the laptop in a bit", "control", "", "", ""),
            ("cancel that restart", "control", "", "", ""),
            ("throw away everything in the recycle bin", "control", "", "", ""),
            ("what wifi network is it connected to", "control", "", "", ""),
            ("thanks bro", "reply", "", "", ""),
            ("the pdf i downloaded yesterday", "find", "downloads", "pdf", ""),
            ("can you lock my laptop please", "lock", "", "", ""),
            ("stop the music", "media", "", "", ""),
            ("send whatever is in notepad", "read_text", "", "", ""),
            ("lower the screen brightness", "brightness", "", "", ""),
            ("hows the battery", "status", "", "", ""),
            ("show me my screenshots", "list", "screenshots", "", ""),
            ("Them: send me the text from notepad\nYou: You have 18 notes open in Notepad. Which one should I send?\n---the one about sam", "read_text", "", "", "sam"),
            ("Them: send the invoice pdf\nYou: I found 3 files with “invoice” in the name. Which one?\n---the march one", "find", "", "pdf", "march"),
            ("send me that file", "ask", "", "", ""),
            ("can you get me the photo from last week", "find", "", "image", ""),
            ("Them: send me a pdf from downloads\nYou: I found 14 PDFs in Downloads. Which one? (newest first) Options: 1. Invoice.pdf · 2 h ago; 2. Boarding pass.pdf · yesterday\n---no it was from last month", "find", "downloads", "pdf", ""),
            ("Them: open notepad and send the text\nYou: You have 18 notes open in Notepad. Which one should I send? Options: 1. fix-test.txt (open now); 2. Questions for Sam\n---the sam one", "read_text", "", "", "sam"),
            ("open my music app", "open", "", "", ""),
        ];
        let ask = |text: &str| -> (Value, f32) {
            let body = model_request(text);
            let t0 = Instant::now();
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).expect("no server on AGENT_PORT");
            write!(s, "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            let b = out.split_once("\r\n\r\n").unwrap().1;
            let j: Value = serde_json::from_str(&b[b.find('{').unwrap()..=b.rfind('}').unwrap()]).unwrap();
            let tm = &j["timings"];
            let f = |k: &str| tm[k].as_f64().unwrap_or(0.0);
            STATS.lock().unwrap().push((f("prompt_n"), f("prompt_ms"), f("predicted_n"), f("predicted_ms")));
            eprintln!("          [read {} tok in {:.1} s, wrote {} tok in {:.1} s]", f("prompt_n"), f("prompt_ms") / 1000.0, f("predicted_n"), f("predicted_ms") / 1000.0);
            (serde_json::from_str(j["choices"][0]["message"]["content"].as_str().unwrap()).unwrap(), t0.elapsed().as_secs_f32())
        };
        static STATS: Mutex<Vec<(f64, f64, f64, f64)>> = Mutex::new(Vec::new());
        let (mut right, mut secs) = (0, Vec::new());
        let only = std::env::var("EVAL_ONLY").ok();
        let cases: Vec<_> = cases.iter().filter(|c| only.as_ref().is_none_or(|o| o.split('|').any(|x| c.0.contains(x)))).collect();
        for (text, tool, folder, kind, name) in cases.iter().copied() {
            if let Some(p) = rules(text, false).filter(|_| !text.contains("\n---")) {
                let ok = p.tool == *tool && (folder.is_empty() || p.folder == *folder) && (kind.is_empty() || p.kind == *kind);
                right += ok as usize;
                eprintln!("{} rules  {text:?} → {p:?}", if ok { "ok  " } else { "MISS" });
                continue;
            }
            // "history\n---ask": a follow-up, with the chat before it
            let content = match text.split_once("\n---") {
                Some((chat, now)) => format!("Earlier in this chat:\n{chat}\n\nTheir new message: {now}"),
                None => text.to_string(),
            };
            let (v, t) = ask(&content);
            secs.push(t);
            let p = Plan::from_model(&v).map(|p| settle(p, text.rsplit("\n---").next().unwrap_or(text)));
            // what control() would really do: a question that would change something goes to the doer
            let p = p.map(|mut p| {
                use super::super::control::{plan, plan_loose, Cmd, Outcome};
                if p.tool == "reply" && (cant(&p.say) || guesses_about_pc(text, &p.say)) {
                    p.tool = "pc".into();
                }
                if p.tool == "control" && is_question(text) {
                    let o = plan(text).unwrap_or_else(|| plan_loose(if p.text.is_empty() { text } else { &p.text }));
                    let changes = match &o {
                        Outcome::Run(c) | Outcome::Confirm(c) => !matches!(c, Cmd::Info(_) | Cmd::Settings { .. } | Cmd::Folder { .. }),
                        Outcome::Choose(..) => true,
                        Outcome::Say(_) => false,
                    };
                    if changes {
                        p.tool = "pc".into();
                    }
                }
                p
            });
            let want_text = [
                ("play some music", "play_pause"), ("stop the song", "play_pause"), ("turn the volume up", "volume_up"), ("make it louder", "volume_up"),
                ("skip this track", "next"), ("mute my microphone please", "mute"), ("turn my mic back on", "unmute"),
            ]
            .iter()
            .find(|(a, _)| a == text)
            .map(|x| x.1);
            let ok = p.as_ref().is_some_and(|p| {
                want_text.is_none_or(|w| p.text == w)
                    && p.tool == *tool
                    && (folder.is_empty() || p.folder == *folder)
                    && (kind.is_empty() || p.kind == *kind)
                    && name.split_whitespace().all(|w| p.name.to_lowercase().contains(w))
            });
            // control: its wording must land on an exact action (only looked up, nothing runs)
            let landed = p.as_ref().filter(|p| p.tool == "control").map(|p| super::super::control::plan(text).unwrap_or_else(|| super::super::control::plan_loose(&p.text)));
            let ok = ok && !landed.as_ref().is_some_and(|o| matches!(o, super::super::control::Outcome::Say(t) if t.starts_with("I can't")));
            right += ok as usize;
            eprintln!("{} {t:5.1}s  {text:?}\n          → {}", if ok { "ok  " } else { "MISS" }, v);
            if let Some(o) = landed {
                eprintln!("          ⇒ {o:?}");
            }
        }
        secs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        eprintln!("\n{right}/{} right; median {:.1} s, slowest {:.1} s", cases.len(), secs[secs.len() / 2], secs[secs.len() - 1]);
        // warm requests only (the first reads the whole instructions)
        let st = STATS.lock().unwrap();
        let warm: Vec<_> = st.iter().skip(1).collect();
        if !warm.is_empty() {
            let n = warm.len() as f64;
            let sum = |i: usize| warm.iter().map(|x| [x.0, x.1, x.2, x.3][i]).sum::<f64>();
            eprintln!(
                "warm: read {:.0} tok in {:.2} s ({:.0} t/s), wrote {:.0} tok in {:.2} s ({:.1} t/s) per ask",
                sum(0) / n, sum(1) / n / 1000.0, sum(0) / sum(1) * 1000.0, sum(2) / n, sum(3) / n / 1000.0, sum(2) / sum(3) * 1000.0
            );
        }
    }

    /// What an order said aloud comes to, from the line and from the JSON it replaced, with all the
    /// checks after it. ORDERS=file, one a line; ARMS=lines,json. Nothing is done.
    /// AGENT_BRAIN_PORT=18483 ORDERS=… cargo test --release --lib eval_voice -- --ignored --nocapture
    #[test]
    #[ignore]
    fn eval_voice() {
        let orders = std::fs::read_to_string(std::env::var("ORDERS").expect("ORDERS")).unwrap();
        for arm in std::env::var("ARMS").unwrap_or("lines".into()).split(',') {
            let lines = arm == "lines";
            let go = |t: &str| {
                let j = if lines { brain::chat_slot(&voice_request(t), brain::VOICE_SLOT) } else { brain::chat_slot(&model_request(t), 0) }.expect("model");
                j["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string()
            };
            go("hi"); // starts it and reads the instructions
            for t in orders.lines().filter(|l| !l.trim().is_empty()) {
                let t0 = Instant::now();
                let out = go(t);
                let s = t0.elapsed().as_secs_f32();
                let p = if lines { Plan::from_line(&out).map(|p| settle_line(p, t)) } else { serde_json::from_str::<Value>(&out).ok().as_ref().and_then(Plan::from_model).map(|p| settle(p, t)) };
                let Some(p) = p else { println!("EVAL\t{arm}\t{s:.2}\t{t}\tbad:{out}"); continue };
                let landed = match p.tool.as_str() {
                    "control" => format!("{:?}", wanted(t, &p.text)).chars().take(160).collect(),
                    "remind" => format!("{:?}", super::super::buddycmd::parse(&remind_words(&p.text))),
                    "play" => format!("{:?}", super::super::voicecmd::parse(&format!("play {}", p.text), &super::super::voicecmd::ctx(None))),
                    _ => String::new(),
                };
                let any = |s: &str| if s == "any" { String::new() } else { format!(" {s}") };
                let landed = if is_question(t) { format!("Q {landed}") } else { landed };
                println!("EVAL\t{arm}\t{s:.2}\t{t}\t{}:{}{}{}{}{}{}\t{landed}", p.tool, p.text.to_lowercase(), p.name.to_lowercase(), any(&p.kind), any(&p.folder), any(&p.when), if p.tool == "brightness" { format!("{}", p.count) } else { format!(" {}", p.say.to_lowercase()) });
            }
        }
        brain::stop();
    }

    /// You call him, talk for three seconds, and ask: how long until the model has sorted it. Then
    /// again after something else used its slot. AGENT_BRAIN_PORT=18483 … wakes_in_time
    #[test]
    #[ignore]
    fn wakes_in_time() {
        let ask = |what: &str| {
            let t = Instant::now();
            let j = brain::chat_slot(&voice_request("it's way too loud in here"), brain::VOICE_SLOT).expect("model");
            println!("WAKE {what}: {:.2} s → {} (read {} words)", t.elapsed().as_secs_f32(), j["choices"][0]["message"]["content"], j["timings"]["prompt_n"]);
        };
        ask("cold, not woken first");
        brain::stop();
        brain::prewarm_voice(false);
        std::thread::sleep(Duration::from_secs(3));
        ask("3 s after being called");
        ask("and the next");
        let other = json!({ "messages": [{ "role": "user", "content": "Say hello in French." }], "max_tokens": 10, "chat_template_kwargs": { "enable_thinking": false } });
        brain::chat_slot(&other.to_string(), 2).expect("model");
        ask("after something else used the slot");
        brain::stop();
    }

    #[test]
    fn reads_the_line() {
        let l = |s: &str| Plan::from_line(s);
        assert_eq!(l("control volume down"), Some(Plan::with_text("control", "volume down")));
        assert_eq!(l("pc").unwrap().tool, "pc");
        assert_eq!(l("brightness 80").unwrap().count, 80);
        assert_eq!(l("clipboard").unwrap().tool, "clipboard_get");
        let p = l("find acme invoice pdf downloads yesterday").unwrap();
        assert_eq!((p.name.as_str(), p.kind.as_str(), p.folder.as_str(), p.when.as_str(), p.count), ("acme invoice", "pdf", "downloads", "yesterday", 1));
        let p = l("find zip last week downloads").unwrap();
        assert_eq!((p.name.as_str(), p.kind.as_str(), p.folder.as_str(), p.when.as_str()), ("", "archive", "downloads", "last_week"));
        assert_eq!(l("reply Paris.").unwrap().say, "Paris.");
        assert!(l("format the disk").is_none() && l("").is_none());
        // no file was named: none is made up from the words around it
        let last = "pull up the last thing i downloaded";
        assert_eq!(settle_line(l("find downloads").unwrap(), last).name, "");
        // every command in the instructions can be written, and read back
        for t in VOICE_TOOLS {
            assert!(VOICE.contains(&format!("\n- {t}")), "{t}");
            assert!(voice_grammar().contains(&format!("\"{t}")), "{t}");
        }
        for e in VOICE.lines().filter_map(|l| l.split_once(" → ")) {
            assert!(l(e.1).is_some(), "{}", e.1);
        }
    }

    #[test]
    fn reminders_in_their_own_words() {
        use super::super::buddycmd::{parse, Act};
        for (t, secs) in [("the oven in twenty minutes", 1200), ("call the bank in 10 minutes", 600), ("to leave in fifteen minutes", 900), ("milk in ten minutes", 600)] {
            let a = parse(&remind_words(t));
            assert!(matches!(&a, Some(Act::Timer { secs: s, .. }) if *s == secs), "{t}: {a:?}");
        }
    }

    #[test]
    fn your_words_settle_which_way() {
        let m = |t: &str, ask: &str| settle(Plan::with_text("media", t), ask).text;
        assert_eq!(m("", "turn the volume up"), "volume_up");
        assert_eq!(m("play_pause", "make it quieter"), "volume_down");
        assert_eq!(m("", "skip this track"), "next");
        assert_eq!(m("", "stop the song"), "play_pause");
        assert_eq!(m("next", "do the thing"), "next");
        let mic = |t: &str, ask: &str| settle(Plan::with_text("mic", t), ask).text;
        assert_eq!(mic("", "turn my mic back on"), "unmute");
        assert_eq!(mic("unmute", "mute my microphone please"), "mute");
        assert_eq!(mic("", "unmute me"), "unmute");
        assert_eq!(settle(Plan::new("brightness").tap_count(0), "dim the screen").count, 30);
    }

    impl Plan {
        fn tap_count(mut self, n: u32) -> Plan {
            self.count = n;
            self
        }
    }

    /// Reads the open Notepad's tab names and the tab open now (never switches tabs):
    /// cargo test --release --lib agent::tests::uia_reads_notepad -- --ignored --nocapture
    #[test]
    #[ignore] // reads this PC's windows and battery
    fn status_answers() {
        for ask in ["how many apps are opened now?", "what's the battery percentage", "what's in front", "pc status"] {
            println!("{ask}\n{}\n", status(ask));
        }
    }

    #[test]
    #[ignore] // SHEET_FILES=path;path… SHEET_OUT=out.jpg: draws a contact sheet to look at
    fn draws_a_sheet() {
        let items: Vec<(usize, Option<PathBuf>)> = std::env::var("SHEET_FILES").unwrap().split(';').enumerate().map(|(i, p)| (i + 1, Some(PathBuf::from(p)))).collect();
        let t = Instant::now();
        let jpg = contact_sheet(&items).unwrap();
        println!("{} KB in {:.2} s", jpg.len() / 1024, t.elapsed().as_secs_f32());
        std::fs::write(std::env::var("SHEET_OUT").unwrap(), jpg).unwrap();
    }

    #[test]
    #[ignore] // reads this PC's installed apps; opens nothing
    fn store_apps_resolve() {
        for ask in ["music", "my music app", "apple music", "whatsapp", "chrome", "notepad"] {
            println!("{ask:>14} → {:?}", resolve_open(ask));
        }
    }

    #[test]
    #[ignore]
    fn uia_reads_notepad() {
        let (hwnd, title) = app_windows(&app_exes("notepad")).into_iter().next().expect("open Notepad first");
        let tabs = uia::tabs(hwnd);
        eprintln!("{title:?}: {} tabs; open now: {:?}", tabs.len(), tabs.iter().find(|t| t.1).map(|t| tab_label(&t.0)));
        let text = uia::read(hwnd, None).unwrap();
        eprintln!("open tab has {} characters, starts {:?}", text.chars().count(), text.chars().take(25).collect::<String>());
        assert!(!tabs.is_empty());
    }

    /// Other tabs of a minimized Notepad read right, and it's left as it was (prints lengths only).
    #[test]
    #[ignore]
    fn uia_reads_minimized_tabs() {
        use windows::Win32::UI::WindowsAndMessaging::IsIconic;
        let (hwnd, _) = app_windows(&app_exes("notepad")).into_iter().next().expect("open Notepad first");
        let mini = || unsafe { IsIconic(windows::Win32::Foundation::HWND(hwnd as *mut _)).as_bool() };
        let tabs = uia::tabs(hwnd);
        let was = tabs.iter().position(|t| t.1);
        eprintln!("minimized at start: {}; {} tabs", mini(), tabs.len());
        for (i, (name, _)) in tabs.iter().enumerate().filter(|(_, t)| !t.1).take(3) {
            let t0 = Instant::now();
            let r = uia::read(hwnd, Some(name));
            eprintln!("tab #{i}: {} in {:.1} s; minimized after: {}", r.as_ref().map(|t| format!("{} characters", t.chars().count())).unwrap_or_else(|e| format!("ERROR {e}")), t0.elapsed().as_secs_f32(), mini());
            assert!(r.is_ok());
        }
        let now = uia::tabs(hwnd).iter().position(|t| t.1);
        eprintln!("same tab open as before: {}", now == was);
        assert_eq!(now, was);
    }

    /// Starts without the picture reader, gets it when something has to be looked at, and reads a
    /// made-up picture (no screen). AGENT_BRAIN_PORT=18483 … eyes_only_when_needed -- --ignored --nocapture
    #[test]
    #[ignore]
    fn eyes_only_when_needed() {
        assert!(std::env::var("AGENT_BRAIN_PORT").is_ok(), "beside the app's own");
        let mem = |what: &str| {
            std::thread::sleep(Duration::from_secs(1));
            println!("EYES {what}: {} MB free on the PC", super::super::engine::free_ram_mb());
        };
        let ask = || brain::chat_slot(&voice_request("it's way too loud in here"), brain::VOICE_SLOT).expect("model")["choices"][0]["message"]["content"].to_string();
        mem("before");
        println!("EYES {}", ask());
        mem("without");
        // asked while it starts again: it waits, and isn't cut off
        let other = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            brain::chat_slot(&voice_request("mute it"), brain::VOICE_SLOT).is_ok()
        });
        let t = Instant::now();
        assert!(brain::want_eyes(), "no picture reader, or no room for it");
        println!("EYES loaded in {:.1} s", t.elapsed().as_secs_f32());
        assert!(other.join().unwrap(), "the other request was cut off");
        mem("with");
        let img = image::RgbImage::from_fn(320, 240, |x, _| if x < 160 { image::Rgb([220, 20, 20]) } else { image::Rgb([20, 20, 220]) });
        let mut jpg = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 90).encode_image(&img).unwrap();
        let t = Instant::now();
        let said = super::super::doer::eyes::ask_image(jpg.get_ref(), "Which two colours is this picture?", 40, None).unwrap().to_lowercase();
        println!("EYES saw “{said}” in {:.1} s", t.elapsed().as_secs_f32());
        assert!(said.contains("red") && said.contains("blue"));
        let t = Instant::now();
        assert!(brain::want_eyes() && t.elapsed() < Duration::from_secs(3), "it's there already");
        println!("EYES {}", ask());
        brain::stop();
    }

    /// One ask, timed (prompt-cache tests): AGENT_PORT=8490 AGENT_ASK="hi" cargo test … time_one -- --ignored
    #[test]
    #[ignore]
    fn time_one() {
        use std::io::{Read, Write};
        let port: u16 = std::env::var("AGENT_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8490);
        let ask = std::env::var("AGENT_ASK").unwrap_or_else(|_| "hi".into());
        let body = model_request(&ask);
        let t0 = Instant::now();
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let b = out.split_once("\r\n\r\n").unwrap().1;
        let j: Value = serde_json::from_str(&b[b.find('{').unwrap()..=b.rfind('}').unwrap()]).unwrap();
        eprintln!("secs {:.1}: cached {} of {} prompt tokens → {}", t0.elapsed().as_secs_f32(), j["usage"]["prompt_tokens_details"]["cached_tokens"], j["usage"]["prompt_tokens"], j["choices"][0]["message"]["content"]);
    }

    #[test]
    fn minds_own_way_of_answering() {
        let p = |l: &str| Plan::from_line(l).unwrap();
        assert_eq!((p("open | app=Notepad").text, p("open Notepad").text), ("Notepad".into(), "Notepad".into()));
        assert_eq!((p("reply | text=Hello there.").say, p("reply Yes | no").say), ("Hello there.".into(), "Yes | no".into()));
        assert_eq!(p("find | name=invoice | kind=pdf").kind, "pdf");
    }
    #[test]
    fn looking_takes_eyes() {
        for t in ["look at my screen and tell me what's on it", "what's on my screen right now", "can you describe my screen", "Read the screen to me"] {
            assert!(wants_look(t), "{t}");
        }
        assert!(told_to_look("Look at my screen and tell me what's on it") && told_to_look("can you describe my screen") && told_to_look("what's on my screen right now") && !told_to_look("which screen am I on") && !told_to_look("why is my screen so dark"));
        for t in ["look at my screen and close everything", "read my screen then send it to Sam", "turn off the screen", "do the this way", "move chrome to the other screen", "can you lock the screen", "what's the capital of France", "look at that"] {
            assert!(!wants_look(t), "{t}");
        }
    }

    #[test]
    fn unsure_he_asks_first() {
        let p = |tool: &str, text: &str| Plan { text: text.into(), ..Plan::new(tool) };
        for (t, x) in [("media", "next"), ("media", "volume_up"), ("mic", "mute"), ("lock", ""), ("open", "notepad"), ("play", "lofi"), ("remind", "the oven at five"), ("control", "undo"), ("control", "close this")] {
            let q = match carry("Hey Billy, one side of it", p(t, x), true) {
                Voiced::Check(q, _) => q,
                _ => panic!("{t} {x}: did it unasked"),
            };
            assert!(q.starts_with("I heard “Hey Billy, one side of it”. ") && q.ends_with('?'), "{q}");
        }
        // what needs the doer, too
        assert!(matches!(carry("one side of it", p("pc", ""), true), Voiced::Check(..)));
        // an answer changes nothing
        let said = Plan { say: "Paris.".into(), ..Plan::new("reply") };
        assert!(matches!(carry("the capital of France", said, true), Voiced::Say(t) if t == "Paris."));
        assert!(changes(&p("status", ""), "how is my pc").is_none() && changes(&p("media", "next"), "is anything playing").is_none());
        // no app of that name: nothing to ask about
        assert!(changes(&p("open", "| app=zzqqy"), "one side of it").is_none());
        assert!(heard_as(&"é".repeat(200), "Lock the PC?").contains("é…”"));
    }

    #[test]
    fn questions_dont_change_things() {
        assert!(is_question("Which screen currently are in?"));
        assert!(is_question("is bluetooth on"));
        assert!(is_question("what's using my ram"));
        assert!(!is_question("can you turn on dark mode"));
        assert!(is_question("do I have any meetings") && !is_question("do the this way") && !is_question("do it again"));
        assert!(!is_question("minimize chrome"));
        assert!(!is_question("could you switch the whole thing to the dark look"));
        // 2026-12-16: "Uh can you see the screen" minimized every window
        for t in ["Can you see the screen", "Uh can you see the screen", "are you watching my screen", "hey buddy can you see what I'm doing", "can you still see my screen"] {
            assert!(is_question(t) && about_him(t) && sees_screen(t).is_some(), "{t}");
        }
        for t in ["see if chrome is minimized", "can you see if chrome is minimized", "check if bluetooth is on", "tell me if dark mode is on"] {
            assert!(is_question(t), "{t}");
        }
        for t in ["tell sam in this chat that I'm on my way", "tell me a joke", "check my mail", "can you mute it", "can you close chrome", "will you turn it down"] {
            assert!(!is_question(t), "{t}");
        }
        for t in ["can you see the error on my screen", "can you close the screen", "what's on my screen", "can you see if chrome is open", "show my desktop"] {
            assert!(sees_screen(t).is_none(), "{t}");
        }
        let all = super::super::control::Outcome::Run(super::super::control::Cmd::Win { op: super::super::control::WinOp::Minimize, hwnds: vec![], label: "every window".into() });
        assert!(too_much(&all, "can you see the screen") && too_much(&all, "what is this"));
        assert!(!too_much(&all, "i want to see my desktop") && !too_much(&all, "put everything away"));
        let r = |t: &str| rules(t, false).map(|p| (p.tool, p.text));
        assert_eq!(r("I didn’t asked you to maximize"), Some(("control".into(), "undo".into())));
        assert_eq!(r("put it back"), Some(("control".into(), "undo".into())));
    }

    #[test]
    fn tab_names_and_apps() {
        assert_eq!(tab_label("Questions for Sam. Modified."), "Questions for Sam");
        assert_eq!(tab_label("fix-test.txt"), "fix-test.txt");
        assert_eq!(app_exes("Notepad"), vec!["notepad.exe"]);
        assert_eq!(app_exes("vs code"), vec!["code.exe"]);
        assert_eq!(words_in("nightly build", "In the nightly build notes"), 2);
    }

    #[test]
    fn transcripts_lose_markers() {
        assert_eq!(clean_transcript(" [BLANK_AUDIO]\n"), "");
        assert_eq!(clean_transcript(" (music) Send me the last PDF.\n"), "Send me the last PDF.");
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("is_cancel", |t| { let _ = is_cancel(t); }),
            ("quick", |t| { let _ = quick(t); }),
            ("watch_rule", |t| { let _ = watch_rule(t); }),
            ("ordinal", |t| { let _ = ordinal(t); }),
            ("is_question", |t| { let _ = is_question(t); }),
            ("no_filler", |t| { let _ = no_filler(t); }),
            ("wants_look", |t| { let _ = wants_look(t); }),
            ("told_to_look", |t| { let _ = told_to_look(t); }),
            ("about_him", |t| { let _ = about_him(t); }),
            ("when_range", |t| { let _ = when_range(t); }),
            ("when_words", |t| { let _ = when_words(t); }),
            ("wants_newest", |t| { let _ = wants_newest(t); }),
            ("tab_label", |t| { let _ = tab_label(t); }),
            ("remind_words", |t| { let _ = remind_words(t); }),
            ("clean_transcript", |t| { let _ = clean_transcript(t); }),
            ("cant", |t| { let _ = cant(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
