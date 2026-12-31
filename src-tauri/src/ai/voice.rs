//! "Hey buddy": the app's side. Keeps the listener (ears.rs, a process of its own) running, and
//! does what it heard:
//!   1. the instant ones: the PC (control.rs), the web and the browser (voicecmd.rs), himself and
//!      timers (buddycmd.rs), opening apps. No model.
//!   2. what the small order model read for sure, long tasks of several steps too (orders.rs reads,
//!      tasks.rs and filejobs.rs do). Nearly sure: he asks first.
//!   3. the rest goes to the model on this PC, if you've got the phone assistant on (agent.rs): it
//!      answers, or works it out step by step (doer.rs).
//! Called once, he stays and listens for the next thing until it's been quiet for a while.
//! A sentence typed in the Launcher takes the same way (typed), microphone or not.
//! In a call the microphone is let go, and only holding Ctrl+Alt+B listens.
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use crate::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Listener, Manager};

use super::edit::{self, Lead};
use super::agent::{self, log, Voiced};
use super::callname::plain;
use super::control::{self, Cmd, Outcome};
use super::orders::Step;
use super::tasks::{self, Did};
use super::{buddycmd, filejobs, long, point, screen, voicecmd};

/// Its models are here (models.rs downloads them when you switch it on in Settings, AI).
fn installed() -> bool {
    super::models::ready("ears")
}
pub fn on() -> bool {
    super::aicfg::has(super::aicfg::Feature::Talk) && installed()
}
/// The listener is running and hearing.
pub fn listening() -> bool {
    READY.load(Ordering::SeqCst)
}

// ------------------------------------------------------------------ the listener process

struct Helper {
    child: Child,
    pipe: ChildStdin,
}
static APP: OnceLock<AppHandle> = OnceLock::new();
/// What he'd have shown, in a test.
#[cfg(test)]
static SHOWN: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static HELPER: Mutex<Option<Helper>> = Mutex::new(None);
static READY: AtomicBool = AtomicBool::new(false);
static HELD: AtomicBool = AtomicBool::new(false);

fn tell(cmd: &str) -> bool {
    HELPER.lock().unwrap().as_mut().is_some_and(|h| writeln!(h.pipe, "{cmd}").and_then(|_| h.pipe.flush()).is_ok())
}
/// Something was heard, and the listener hasn't been told yet that it's dealt with.
static OWES: AtomicBool = AtomicBool::new(false);
/// Dealt with: stay for what's next, this many seconds (0: the usual).
fn again(secs: u32) {
    OWES.store(false, Ordering::SeqCst);
    if by_hand() {
        return typed_over();
    }
    tell(&format!("again {secs}"));
}
fn alive() -> bool {
    HELPER.lock().unwrap().as_mut().is_some_and(|h| matches!(h.child.try_wait(), Ok(None)))
}
fn show(v: Value) {
    #[cfg(test)]
    SHOWN.lock().unwrap().push(v.clone());
    if let Some(app) = APP.get() {
        let _ = app.emit_to("main", "ears", v);
    }
}

pub fn app() -> Option<&'static AppHandle> {
    APP.get()
}

/// What's on the clipboard now is his doing: not for your clipboard history.
pub fn own_clip() {
    if let Some(s) = APP.get().and_then(|a| a.try_state::<std::sync::Arc<crate::Shared>>()) {
        s.clip_skip_seq.store(crate::win::clipboard_seq(), Ordering::Relaxed);
    }
}

/// Times it started and never got ready (too little memory for the speech models), and times the
/// microphone wouldn't open: told once, not every twenty seconds.
static FAILED: AtomicUsize = AtomicUsize::new(0);
static NO_MIC: AtomicUsize = AtomicUsize::new(0);

fn start() {
    use std::os::windows::process::CommandExt;
    READY.store(false, Ordering::SeqCst);
    let Ok(exe) = std::env::current_exe() else { return };
    let spawned = Command::new(exe).arg("--ears").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn();
    let Ok(mut child) = spawned else { return log("voice: the listener didn't start") };
    super::engine::kill_with_us(&child);
    let (Some(pipe), Some(out)) = (child.stdin.take(), child.stdout.take()) else { return };
    *HELPER.lock().unwrap() = Some(Helper { child, pipe });
    std::thread::spawn(move || {
        for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&l) {
                on_event(v);
            }
        }
        // it's gone (switched off, or it crashed: the loop in setup starts it again)
        if !READY.swap(false, Ordering::SeqCst) && on() && FAILED.fetch_add(1, Ordering::SeqCst) == 1 {
            log("voice: the listener keeps stopping before it's ready");
            show(json!({ "ev": "error", "text": "my ears won't start. The PC may be low on memory: close a few apps and I'll try again." }));
        }
        quieter(false);
        show(json!({ "ev": "bye" }));
    });
}

/// What the listener says. The log gets that you spoke, never what you said.
fn on_event(v: Value) {
    match v["ev"].as_str().unwrap_or_default() {
        "ready" => {
            READY.store(true, Ordering::SeqCst);
            FAILED.store(0, Ordering::SeqCst);
            log("voice: listening");
            // what's on the Start menu, before you ask for something on it
            std::thread::spawn(agent::start_apps);
            // Deskbud Mind loaded now, not when you've just asked for something
            super::mind::warm();
        }
        "wake" => {
            log(&format!("voice: called ({}; you {} dB, room {} dB)", if v["held"] == true { "the key" } else if v["hey"] == true { "hey buddy" } else { "buddy" }, v["db"], v["room"]));
            NO_MIC.store(0, Ordering::SeqCst);
            KEPT.store(false, Ordering::SeqCst);
            TALKING.store(true, Ordering::SeqCst);
            TYPED.store(false, Ordering::SeqCst);
            quieter(true);
            show(v);
            // what's on the screen, read while you're still saying what you want
            super::mind::look_ahead(Duration::ZERO);
            if super::aicfg::has(super::aicfg::Feature::Phone) {
                agent::brain::prewarm_voice(false);
            }
        }
        // the accurate recogniser needs the processor, or what you say needs no screen; and it's over
        "hold" => super::mind::hold_off(),
        "unsure" => super::mind::look_ahead(Duration::ZERO),
        "bye" => {
            TALKING.store(false, Ordering::SeqCst);
            OWES.store(false, Ordering::SeqCst);
            quieter(false);
            screen::dictated();
            *WAITING.lock().unwrap() = None;
            *REST.lock().unwrap() = None;
            refuse();
            show(v);
        }
        "heard" => {
            let h = Heard { text: v["text"].as_str().unwrap_or_default().into(), named: v["named"] == true, near: v["near"] == true, mark: v["mark"].as_str().and_then(|m| m.chars().next()), gen: GEN.load(Ordering::SeqCst), steps: serde_json::from_value(v["steps"].clone()).unwrap_or_default() };
            log(&format!("voice: heard {} words in {} ms{}{}", h.text.split_whitespace().count(), v["ms"], if h.named { "" } else { ", follow-up" }, if h.near { "" } else { ", far away" }));
            agent::keep_words(&format!("heard: {}", h.text));
            if !h.steps.is_empty() {
                agent::keep_words(&format!("  small model: {}", super::orders::written(&h.steps)));
            }
            OWES.store(true, Ordering::SeqCst);
            take(if super::orders::acts() { h } else { Heard { steps: Vec::new(), ..h } });
        }
        // the small order model couldn't start (orders.rs)
        "small" => agent::keep_words(&format!("  small model: {}", v["text"].as_str().unwrap_or_default())),
        "mic" => {
            let why = v["text"].as_str().unwrap_or_default();
            log(&format!("voice: microphone: {why}"));
            if NO_MIC.fetch_add(1, Ordering::SeqCst) == 3 {
                show(json!({ "ev": "error", "text": format!("the microphone won't open ({}). Is it plugged in, and allowed for desktop apps in Windows' privacy settings?", why.trim_end_matches('.')) }));
            }
        }
        "error" => {
            log(&format!("voice: error: {}", v["text"].as_str().unwrap_or_default()));
            show(v);
        }
        _ => show(v),
    }
}

/// Called over and over while "Hey buddy" is off, so Mind goes only when he really was listening:
/// it used to be stopped 1.5 s into a question about a file, and he said he didn't get it.
fn stop() {
    if READY.swap(false, Ordering::SeqCst) {
        super::mind::stop();
    }
    let last = HELPER.lock().unwrap().take();
    if let Some(mut h) = last {
        drop(h.pipe); // its input closing is its sign to leave
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            let _ = h.child.kill();
            let _ = h.child.wait();
        });
    }
}

/// The talk hotkey went down: listen for as long as its key is held.
pub fn hold() {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    if !on() || HELD.swap(true, Ordering::SeqCst) {
        return;
    }
    if READY.load(Ordering::SeqCst) && tell("hold") {
        let t = Instant::now();
        let key = crate::hotkeys::combo("talk").map_or(0x42, |c| c.vk) as i32;
        while unsafe { GetAsyncKeyState(key) } as u16 & 0x8000 != 0 && t.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(12));
        }
        tell("up");
        std::thread::sleep(Duration::from_millis(250)); // the key often comes up before the last word is out
        tell("release");
    } else {
        show(json!({ "ev": "loading" }));
    }
    HELD.store(false, Ordering::SeqCst);
}

/// You're talking with him (called, and he hasn't gone yet).
static TALKING: AtomicBool = AtomicBool::new(false);

/// Music and videos go quiet while you talk to him, so he hears you and not them: for the whole
/// conversation, or the next thing you say is said over them.
fn quieter(q: bool) {
    static WAS: Mutex<Option<(u32, u32)>> = Mutex::new(None);
    let mut was = WAS.lock().unwrap();
    match (q, *was) {
        (true, None) if control::audio::playing() => {
            if let Ok((v, false)) = control::audio::get() {
                let low = (v * 3 / 10).max(1);
                if v > 8 && control::audio::set(low).is_ok() {
                    *was = Some((v, low));
                }
            }
        }
        (false, Some((v, low))) => {
            *was = None;
            // unless you changed it yourself meanwhile
            if control::audio::get().is_ok_and(|(n, m)| !m && n.abs_diff(low) <= 1) {
                let _ = control::audio::set(v);
            }
        }
        _ => {}
    }
}

pub fn setup(app: &AppHandle) {
    let _ = APP.set(app.clone());
    buddycmd::setup(app);
    let is = || {
        if let Some(a) = APP.get() {
            let _ = a.emit("ears:is", json!({ "on": on(), "installed": installed() }));
        }
    };
    let a = app.clone();
    app.listen_any("ears:set", move |e| {
        let yes = e.payload().contains("true");
        super::aicfg::update(&a, &if yes { json!({ "on": true, "talk": true }) } else { json!({ "talk": false }) });
        is();
    });
    app.listen_any("ears:get", move |_| is());
    app.listen_any("ears:bye", |_| {
        leave();
    });
    // a button under his question
    app.listen_any("ears:pick", |e| {
        let i = serde_json::from_str::<Value>(e.payload()).ok().and_then(|v| v["i"].as_u64()).map_or(usize::MAX, |i| i as usize);
        std::thread::spawn(move || pick(i));
    });
    std::thread::spawn(move || {
        let (mut told, mut last): (Option<bool>, Option<Instant>) = (None, None);
        let mut was = (false, false);
        loop {
            // switched in Settings, or its models have just come down: the menu and the key follow
            let now = (on(), installed());
            if now != was {
                was = now;
                super::aicfg::resync_hotkeys();
                is();
            }
            if now.0 {
                if !alive() && last.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
                    last = Some(Instant::now());
                    start();
                    told = None;
                }
                // everything's done and nobody said so (a task that ended the moment it began): he'd
                // stand there listening for ever
                if OWES.load(Ordering::SeqCst) && PENDING.load(Ordering::SeqCst) == 0 && !super::doer::busy() {
                    again(0);
                }
                // a call has the microphone: let go of it (the key still works)
                let wake = !crate::win::mic_in_use();
                if told != Some(wake) && tell(if wake { "wake on" } else { "wake off" }) {
                    if told.is_some() {
                        log(if wake { "voice: listening again" } else { "voice: another app is using the microphone: not listening" });
                    }
                    told = Some(wake);
                }
            } else {
                stop();
                (told, last) = (None, None);
            }
            std::thread::sleep(Duration::from_millis(1000));
        }
    });
}

// ------------------------------------------------------------------ what was said

#[derive(Clone)]
struct Heard {
    text: String,
    /// his name was in it; else it's what you said next
    named: bool,
    /// as loud as you were when you called him
    near: bool,
    /// how it ended, as the recogniser heard it: '.', '?'
    mark: Option<char>,
    /// GEN when it was said
    gen: u64,
    /// what the small model makes of it (orders.rs)
    steps: Vec<Step>,
}

/// Goes up with every "stop": what was asked before it isn't done any more.
static GEN: AtomicU64 = AtomicU64::new(0);
/// Requests heard and not finished yet. While there are any, he doesn't go.
static PENDING: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static MINE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    static THINKS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}
/// "Stop" came since the request this thread is on was said.
pub fn called_off() -> bool {
    MINE.get().is_some_and(|g| g != GEN.load(Ordering::SeqCst)) || THINKS.get().is_some_and(|t| t != LAST_THINK.load(Ordering::SeqCst))
}
/// What the model was last asked for by voice. You say it again in other words when it takes long or
/// was heard wrong: then the one before isn't wanted any more, and mustn't keep you waiting.
static LAST_THINK: AtomicU64 = AtomicU64::new(0);
/// …and when.
static THOUGHT: Mutex<Option<Instant>> = Mutex::new(None);

/// Where a request ends up.
enum End {
    Done(String),
    /// couldn't, or didn't understand: said plainly
    Huh(String),
    /// he asked something back
    Asked,
    /// a longer task started: it tells when it's done (finished)
    Working,
    /// talk that wasn't for him
    NotMine,
    /// the model's on it
    Later,
    /// called off meanwhile
    Off,
}

type Do = Box<dyn FnOnce() -> String + Send>;

/// He asked something: what the answer does.
enum Wait {
    Pick(Vec<(String, Do)>),
    Query(voicecmd::Pending),
    /// "remind me to call mum": when?
    When(String),
    /// "type": what?
    Words(Lead),
    /// "what should I say to her?": your own words
    Fill(Box<dyn FnOnce(String) -> tasks::Did + Send>),
}
static WAITING: Mutex<Option<(Instant, Wait)>> = Mutex::new(None);

const NEVER_MIND: &[&str] = &["stop", "stop it", "stop that", "cancel", "cancel that", "never mind", "nevermind", "forget it", "leave it", "no nothing", "nothing"];
const BYE: &[&str] = &[
    "thanks", "thank you", "thank you so much", "thank you very much", "thanks a lot", "thats all", "thats it", "that is all", "thats all thanks", "bye", "bye bye", "goodbye", "go away", "you can go",
    "no thanks", "no thank you", "im done", "ok thanks", "okay thanks", "okay thank you", "ok thank you", "thats all thank you",
];

/// Two recognisers' words for the same sound: nearly the same consonants.
pub fn alike(a: &str, b: &str) -> bool {
    let (a, b) = (sound(a), sound(b));
    apart(&a, &b) * 2 <= a.len().max(b.len())
}

/// Parts of an order that come out wrong again and again ("tied hello" for "type hello"), measured
/// over 378 spoken commands (2026-12-16). Only where the rest of it makes no other sense.
fn half_heard(text: &str) -> String {
    let t = text.trim();
    let p = plain(t);
    let first = p.split(' ').next().unwrap_or_default();
    let rest = t.split_once(' ').map_or("", |x| x.1);
    let next = p.split(' ').nth(1).unwrap_or_default();
    let words = p.split(' ').count();
    let mut out = t.to_string();
    if words >= 2 && (["tied", "tide", "thy", "ty", "thai", "tie", "tight"].contains(&first) || ["time", "die", "dive", "tap"].contains(&first) && ["i", "hello", "my", "dear", "hi", "thanks", "thank"].contains(&next)) {
        out = format!("type {rest}");
    } else if words >= 2 && (["ripe", "rite"].contains(&first) || first == "right" && ["down", "a", "an", "hello", "my"].contains(&next)) {
        out = format!("write {rest}");
    } else if words >= 2 && ["clothes", "cloth"].contains(&first) {
        out = format!("close {rest}");
    } else if words >= 2 && first == "aries" {
        out = format!("erase {rest}");
    } else if words >= 2 && first == "based" && ["it", "this", "that"].contains(&next) {
        out = format!("paste {rest}");
    }
    // "up and crown", "hoping note pad": open, and an app that sounds like that
    if let Some(r) = ["up and ", "up in ", "upon ", "opening ", "hoping ", "oh been ", "oh pen "].iter().find_map(|b| p.strip_prefix(b)).filter(|r| r.split(' ').count() <= 2) {
        if let Some(app) = sounds_like(r) {
            out = format!("open {app}");
        }
    }
    // in the middle: "go to the next line and tied hello", "open you two"
    for (bad, good) in [
        ("next line and tied ", "next line and type "), ("next line and tide ", "next line and type "), ("next line and time ", "next line and type "), ("next line and take ", "next line and type "), ("next sentence and take ", "next sentence and type "), ("next sentence and tied ", "next sentence and type "), ("next sentence and time ", "next sentence and type "),
        ("type r ", "type I "), ("clear on the ", "clear all the "), ("clear or the ", "clear all the "), ("clear all the tax", "clear all the text"), ("versus code", "VS Code"), ("cloth code", "Claude Code"), ("clot code", "Claude Code"), ("loafing music", "lofi music"), ("loafy music", "lofi music"), ("my batter", "my battery"),
        ("close you two", "close YouTube"), ("close you cube", "close YouTube"), ("close uq", "close YouTube"), ("close wrong", "close Chrome"), ("close drawn", "close Chrome"), ("close grow", "close Chrome"), ("close not pan", "close Notepad"), ("close not pad", "close Notepad"), ("close the up", "close the app"), ("open by", "open Word"), ("open wood", "open Word"),
        ("close the stamp", "close this tab"), ("close all the dams", "close all the tabs"), ("in not time", "in Notepad"), ("in note time", "in Notepad"), ("in not pad", "in Notepad"), ("in note pad", "in Notepad"),
    ] {
        let low = out.to_ascii_lowercase();
        if let Some(i) = low.find(bad) {
            let end = low.as_bytes().get(i + bad.len()).is_none_or(|c| !c.is_ascii_alphanumeric()) || bad.ends_with(' ');
            let start = i == 0 || !low.as_bytes()[i - 1].is_ascii_alphanumeric();
            // the short ones only when that's all you said
            if start && end && (bad.len() > 12 || i == 0 || bad.starts_with("in ") || bad.contains("code") || bad.contains("music") || bad.contains("batter")) && (!["open by", "open wood", "close wrong", "close grow", "close drawn"].contains(&bad) || low.len() == bad.len()) {
                out.replace_range(i..i + bad.len(), good);
            }
        }
    }
    if out == t { text.to_string() } else { out }
}

/// You're done with him: "thanks", "okay, thank you for that", "stop listening". In the middle of
/// dictation only the plain ones: "thank you for your help" may be the end of your letter.
fn goodbye(t: &str, dictating: bool) -> bool {
    if BYE.contains(&t) {
        return true;
    }
    const FIRST: &[&str] = &["ok", "okay", "alright", "great", "perfect", "cool", "nice", "now", "please", "no", "you", "can", "just", "and", "buddy", "hey", "good", "awesome", "yeah", "so"];
    let w: Vec<&str> = t.split(' ').skip_while(|w| FIRST.contains(w)).collect();
    let r = w.join(" ");
    let r = r.trim_end_matches(" now").trim_end_matches(" please").trim_end_matches(" to me").trim_end_matches(" anymore");
    ["stop listening", "dont listen", "quit listening", "stop hearing", "leave me alone", "thats all for now", "thats it for now", "im done", "we are done", "were done", "stop listening buddy"].contains(&r)
        || BYE.contains(&r)
        || !dictating && w.len() <= 6 && (r.starts_with("thanks") || r.starts_with("thank you")) && !["can", "and", "then", "but", "open", "now"].iter().any(|x| w.contains(x))
}

/// "A poem in the north pad", "close the Gmail tab on Bravo": where an app's name belongs and there's
/// no app called that, it's the one that sounds like it. `open`: the apps that have a window now.
/// One ordinary word ("on point") only ever turns into an app that's open.
fn by_sound(text: &str, open: &[String]) -> String {
    const BEFORE: &[&str] = &["in", "on", "into", "onto", "inside", "to", "from", "close", "open", "launch", "quit", "minimize", "maximize"];
    const AFTER: &[&str] = &["and", "then", "window", "app", "tab"];
    let w: Vec<&str> = text.split_whitespace().collect();
    let all: Vec<(String, bool)> = open.iter().map(|n| (n.clone(), true)).chain(OFTEN.iter().map(|n| (n.to_string(), false))).collect();
    let joined = |t: &str| plain(t).replace(' ', "");
    let mut best: Option<(f32, usize, usize, String)> = None;
    for i in 1..w.len() {
        let mut from = i;
        if ["the", "my"].contains(&plain(w[i]).as_str()) {
            from += 1;
        }
        if !BEFORE.contains(&plain(w[i - 1]).as_str()) {
            continue;
        }
        for to in from + 1..=(from + 3).min(w.len()) {
            if to < w.len() && !AFTER.contains(&plain(w[to]).as_str()) {
                continue;
            }
            let said = joined(&w[from..to].join(" "));
            let s = sound(&said);
            if said.len() < 5 || all.iter().any(|(n, _)| joined(n).contains(&said)) {
                continue;
            }
            for (n, is_open) in &all {
                let (name, d) = (joined(n), sound(n));
                if name.len() < 5 || d.len() < 3 || said.starts_with(&name) || s.as_bytes().first() != d.as_bytes().first() || apart(&s, &d) > 1 || !(*is_open || to - from > 1) {
                    continue;
                }
                let like = 1.0 - apart(&said, &name) as f32 / said.len().max(name.len()) as f32;
                if like >= 0.7 && best.as_ref().is_none_or(|b| like > b.0) {
                    best = Some((like, i, to, n.clone()));
                }
            }
        }
    }
    let Some((_, from, to, name)) = best else { return text.to_string() };
    let end: String = w[to - 1].chars().rev().take_while(|c| ".,?!".contains(*c)).collect();
    let mut out: Vec<String> = w[..from].iter().map(|s| s.to_string()).collect();
    out.push(name + &end);
    out.extend(w[to..].iter().map(|s| s.to_string()));
    out.join(" ")
}

/// Words the recogniser gets wrong again and again, when they come as a whole order.
pub fn mend(text: &str) -> String {
    let open: Vec<String> = if cfg!(test) { Vec::new() } else { control::app_windows().into_iter().filter(|w| !w.remote).map(|w| w.app).collect() };
    let text = &by_sound(&half_heard(&edit::clean(text)), &open);
    let p = plain(text);
    let p = p.strip_prefix("and ").or(p.strip_prefix("then ")).or(p.strip_prefix("okay ")).or(p.strip_prefix("now ")).unwrap_or(&p);
    match p {
        "whats the music" | "wheres the music" | "hows the music" | "was the music" | "pass the music" | "paws the music" | "pose the music" | "cause the music" | "because the music" | "wants the music" | "fall the music" | "falls the music" | "pulse the music" | "course the music" => "pause the music".into(),
        "open ucu" | "open you cube" | "open u cube" | "open you two" | "open u two" | "open you tube" | "open u tube" | "open your tube" | "open you too" => "open YouTube".into(),
        "hoping no fact" | "open no fact" | "open note file" | "open not pad" | "open note bad" | "open not that" | "open note that" => "open Notepad".into(),
        "up and crown" | "up in crown" | "open crown" | "up and chrome" | "opening chrome" | "upon chrome" | "up in chrome" | "or control" | "open control" | "open chrom" | "open crome" | "open krom" | "open crumb" => "open Chrome".into(),
        "tanks" | "banks" | "franks" | "thank" | "thanx" => "thanks".into(),
        "close the step" | "close the star" | "close the stuff" | "close the staff" | "close the tap" | "close the stab" | "close the top" | "close this step" | "close this tap" | "close this time" | "close this stuff" | "close the steps" => "close this tab".into(),
        _ if p.len() < 60 && ["volume", "brightness"].iter().any(|w| p.contains(w)) => {
            // "volume to fifty five"
            const TENS: &[(&str, u32)] = &[("ten", 10), ("twenty", 20), ("thirty", 30), ("forty", 40), ("fifty", 50), ("sixty", 60), ("seventy", 70), ("eighty", 80), ("ninety", 90), ("hundred", 100), ("fifteen", 15)];
            let w: Vec<&str> = p.split(' ').collect();
            match w.iter().position(|x| TENS.iter().any(|t| t.0 == *x)) {
                Some(i) => {
                    let ones = w.get(i + 1).and_then(|x| ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine"].iter().position(|o| o == x)).map_or(0, |n| n + 1);
                    let n = TENS.iter().find(|t| t.0 == w[i]).map_or(0, |t| t.1) + ones as u32;
                    let what = if p.contains("volume") { "volume" } else { "brightness" };
                    let by = w.contains(&"by");
                    if by || ones > 0 && n > 100 { text.to_string() } else { format!("set the {what} to {n}") }
                }
                None => text.to_string(),
            }
        }
        _ => text.to_string(),
    }
}

/// Nothing that was asked is wanted any more.
fn call_off() {
    GEN.fetch_add(1, Ordering::SeqCst);
    super::doer::STOP.store(true, Ordering::SeqCst);
    *WAITING.lock().unwrap() = None;
    *REST.lock().unwrap() = None;
    refuse();
}

/// He's working out what you asked.
pub fn thinking() -> bool {
    PENDING.load(Ordering::SeqCst) > 0
}

/// Esc twice: whatever he's doing on the PC, he stops.
pub fn halt() {
    let busy = super::doer::busy();
    if !busy && !thinking() {
        return;
    }
    log("esc twice: stopping");
    call_off();
    if READY.load(Ordering::SeqCst) || by_hand() {
        show(json!({ "ev": "done", "text": "OK, stopping." }));
    }
}

/// "Stop" so far, to notice one that comes later.
pub fn stops() -> u64 {
    GEN.load(Ordering::SeqCst)
}

// ------------------------------------------------------------------ typed instead of said

/// What's being answered was typed in the Launcher, and nobody's talking to him.
static TYPED: AtomicBool = AtomicBool::new(false);
fn by_hand() -> bool {
    TYPED.load(Ordering::SeqCst) && !TALKING.load(Ordering::SeqCst)
}
/// The words of his question that's still open.
static QUESTION: Mutex<String> = Mutex::new(String::new());
/// How long a question waits for its button, or for you to type the answer.
const TYPED_WAIT: Duration = Duration::from_secs(60);
/// Typed, a guess costs nothing: he asks "Search the web for pasta recipes?" from this sure.
pub(super) const GUESS: f32 = 0.35;

/// Sentences typed in the Launcher are understood: AI is on, and Deskbud Mind is here.
pub fn takes_typing() -> bool {
    super::aicfg::get().on && super::mind::on()
}
/// Deskbud Mind isn't loaded and there's no room to: better said before you press Enter than after.
pub fn short_of_memory() -> bool {
    takes_typing() && super::engine::free_ram_mb() < super::mind::ROOM_MB && !super::mind::is_up()
}
/// The question he's waiting for an answer to, for the Launcher.
pub fn open_question() -> Option<String> {
    let w = WAITING.lock().unwrap();
    w.as_ref().filter(|w| w.0.elapsed() < TYPED_WAIT).map(|_| QUESTION.lock().unwrap().clone()).filter(|q| !q.is_empty())
}
/// You're typing a sentence: Deskbud Mind loads meanwhile.
pub fn typing_soon() {
    if takes_typing() && !super::mind::is_up() {
        std::thread::spawn(super::mind::up_for_writing);
    }
}
/// A whole sentence, typed: understood and done as if you'd said it. The Launcher has closed, or is
/// about to.
pub fn typed(text: &str) -> Result<(), String> {
    let text = text.trim().chars().take(600).collect::<String>();
    if text.is_empty() {
        return Err("There's nothing to do in that".into());
    }
    if !takes_typing() {
        return Err("Turn on Deskbud Mind first: Settings, AI".into());
    }
    std::thread::spawn(move || {
        let gen = GEN.load(Ordering::SeqCst);
        if !TALKING.load(Ordering::SeqCst) {
            TYPED.store(true, Ordering::SeqCst);
            show(json!({ "ev": "wake", "typed": true }));
        }
        show(json!({ "ev": "think" }));
        back_to_your_window();
        super::mind::up_for_writing();
        if gen != GEN.load(Ordering::SeqCst) {
            return again(0);
        }
        log(&format!("typed: {} words", text.split_whitespace().count()));
        agent::keep_words(&format!("typed: {text}"));
        let mark = text.chars().last().filter(|c| ".?!".contains(*c));
        take(Heard { text, named: true, near: true, mark, gen, steps: Vec::new() });
    });
    Ok(())
}
/// The Launcher was in front of what you mean by "this": wait until your window is back.
fn back_to_your_window() {
    let t = Instant::now();
    let theirs = || {
        let h = crate::win::foreground_hwnd();
        control::app_windows().iter().any(|w| w.hwnd == h && !w.exe.to_lowercase().starts_with("deskbud"))
    };
    while t.elapsed() < Duration::from_millis(900) {
        if theirs() {
            return;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    // (a remote desktop is never brought up)
    if let Some(w) = control::app_windows().iter().find(|w| !w.minimized && !w.exe.to_lowercase().starts_with("deskbud")).filter(|w| !w.remote) {
        control::focus(w.hwnd);
    }
}
/// What you typed is dealt with: he goes, unless he asked something. Then he waits for that.
fn typed_over() {
    let asked = WAITING.lock().unwrap().as_ref().map(|w| w.0);
    let Some(since) = asked else { return show(json!({ "ev": "bye" })) };
    std::thread::spawn(move || {
        std::thread::sleep(TYPED_WAIT);
        let still = by_hand() && WAITING.lock().unwrap().take_if(|w| w.0 == since).is_some();
        if still {
            *REST.lock().unwrap() = None;
            refuse();
            show(json!({ "ev": "bye" }));
        }
    });
}
/// He goes: the listener says so, or for something typed, he does himself.
fn leave() {
    if by_hand() { show(json!({ "ev": "bye" })) } else { tell("bye"); }
}
/// Nothing he can do with it: said plainly. Typed, he asks what you meant, and what you add is read
/// together with what you said first.
fn lost(text: &str, huh: &str) -> End {
    if !by_hand() {
        return End::Huh(huh.into());
    }
    let q = format!("search google for {}", text.trim_end_matches(['.', '?', '!']));
    let first = text.to_string();
    let end = ask("I'm not sure what you mean. Tell me a bit more, like which file or app it's about?", vec![
        ("Tell you more".into(), Box::new(move || {
            let q = super::mind::MORE;
            then(ask_for(q, Wait::Fill(Box::new(move |more| match super::mind::answer_to(&first, &more, q) {
                Did::Model => Did::Cant("I still can't work that one out, so I left it.".into()),
                d => d,
            }))))
        })),
        ("Search the web".into(), Box::new(move || then(quick(&q).unwrap_or_else(|| End::Huh("The browser didn't open.".into()))))),
        ("Never mind".into(), Box::new(|| "OK, I left it.".into())),
    ]);
    *UNCLEAR.lock().unwrap() = Some(text.to_string());
    end
}
/// What he asked you to say more about.
static UNCLEAR: Mutex<Option<String>> = Mutex::new(None);

/// He's asked something, and this isn't one of the buttons under it.
fn to_answer(t: &str) -> bool {
    matches!(&*WAITING.lock().unwrap(), Some((at, Wait::Pick(v))) if at.elapsed() < TYPED_WAIT && !v.iter().any(|x| plain(&x.0) == t))
}
fn take(h: Heard) {
    // (what's typed isn't misheard)
    let h = if by_hand() { h } else { Heard { text: mend(&h.text), ..h } };
    let t = plain(&h.text);
    let t = t.trim_end_matches(" buddy");
    let picking = matches!(*WAITING.lock().unwrap(), Some((_, Wait::Pick(_))));
    // "never mind" to a question of his ends it. (A plain "no" to a guess lets him try again, and the
    // doer has to hear its no)
    if NEVER_MIND.contains(&t) && to_answer(t) && PERM.lock().unwrap().is_none() {
        WAITING.lock().unwrap().take();
        *UNCLEAR.lock().unwrap() = None;
        show(json!({ "ev": "done", "text": "OK, I left it." }));
        return stay(0);
    }
    // these don't wait behind what he's doing
    let busy = super::doer::busy() || PENDING.load(Ordering::SeqCst) > 0;
    // (someone across the room said it: not to him. But when he's busy, stopping is always safe)
    let to_him = h.named || h.near;
    if NEVER_MIND.contains(&t) && !picking && (to_him || busy) {
        call_off();
        if busy {
            show(json!({ "ev": "done", "text": "OK, stopping." }));
            again(0);
        } else {
            leave();
        }
        return;
    }
    // (a "thanks" is often said much softer than an order: that's still him. At worst you call again)
    if (to_him || t.split(' ').count() <= 3) && !picking && goodbye(t, screen::dictating()) {
        // what he was still thinking about isn't wanted either (a task that's under way goes on, and
        // so does "rephrase this… thanks")
        if !REWORDING.load(Ordering::SeqCst) {
            LAST_THINK.fetch_add(1, Ordering::SeqCst);
        }
        show(json!({ "ev": "done", "text": if t.contains("thank") { "Anytime!" } else { "See you!" } }));
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(900));
            leave();
        });
        return;
    }
    static TX: OnceLock<Mutex<Sender<Heard>>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = channel::<Heard>();
        std::thread::spawn(move || {
            for h in rx {
                work(h.gen, || answer(&h));
            }
        });
        Mutex::new(tx)
    });
    PENDING.fetch_add(1, Ordering::SeqCst);
    let _ = tx.lock().unwrap().send(h);
}

/// One request, or the thinking part of one, to its end. `Later`: the thinking took it over.
fn work(gen: u64, f: impl FnOnce() -> End) {
    MINE.set(Some(gen));
    // one request going wrong must never be the end of him listening
    let end = if called_off() { End::Off } else { std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| End::Huh("I lost the thread there. Say it once more?".into())) };
    if matches!(end, End::Later) {
        return;
    }
    PENDING.fetch_sub(1, Ordering::SeqCst);
    finish(if called_off() { End::Off } else { end });
}

/// What needs the model (it takes a while) waits in a line of its own: "mute", said meanwhile,
/// doesn't wait behind it.
/// `unsure`: nothing before it could tell what you want (by_voice).
fn later(text: String, gen: u64, unsure: bool) -> End {
    static TX: OnceLock<Mutex<Sender<(String, u64, u64, bool)>>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = channel::<(String, u64, u64, bool)>();
        std::thread::spawn(move || {
            for (text, gen, n, unsure) in rx {
                THINKS.set(Some(n));
                work(gen, || think(&text, unsure));
            }
        });
        Mutex::new(tx)
    });
    // (a rewrite you asked for isn't dropped for the "mute" you say while it's being written)
    let rewords = orders(&text).first().is_some_and(|o| screen::rewords(o));
    // the slow one is never a surprise: he says so (and the word log counts how often)
    if super::aicfg::has(super::aicfg::Feature::Phone) || rewords {
        agent::keep_words("  switching to the bigger model");
        show(json!({ "ev": "think", "text": if rewords { "Let me write that…" } else { "This takes me a few seconds…" } }));
    } else {
        show(json!({ "ev": "think" }));
    }
    *THOUGHT.lock().unwrap() = (!rewords).then(Instant::now);
    if rewords {
        REWORDING.store(true, Ordering::SeqCst);
    }
    let _ = tx.lock().unwrap().send((text, gen, LAST_THINK.fetch_add(1, Ordering::SeqCst) + 1, unsure));
    End::Later
}

/// He has to have something written: the slow one does that, and he says so.
pub(super) fn switching() {
    agent::keep_words("  switching to the bigger model to write it");
    show(json!({ "ev": "think", "text": "Let me write that…" }));
}

/// The model is writing something for your text: "thanks" doesn't call that off.
static REWORDING: AtomicBool = AtomicBool::new(false);

/// He's done: he stays for the next thing, unless he's still on another.
fn stay(secs: u32) {
    if PENDING.load(Ordering::SeqCst) == 0 && !super::doer::busy() {
        again(secs);
    }
}

fn finish(end: End) {
    agent::keep_words(&match &end {
        End::Done(t) => format!("  did: {t}"),
        End::Huh(t) => format!("  couldn't: {t}"),
        End::Asked => "  asked back".into(),
        End::NotMine => "  took it as not for him".into(),
        End::Off => "  dropped: something newer was asked".into(),
        _ => "  working on it".into(),
    });
    if let End::Done(_) | End::Huh(_) = &end {
        *BEFORE.lock().unwrap() = Some((Instant::now(), matches!(end, End::Done(_))));
    }
    if let End::Done(t) | End::Huh(t) = &end {
        super::mind::came_to(t);
    }
    match end {
        End::Later => return,
        End::Off => return stay(0),
        End::Done(t) => show(json!({ "ev": "done", "text": t })),
        End::Huh(t) => {
            log("voice: couldn't do that one");
            show(json!({ "ev": "huh", "text": t }));
        }
        End::Asked => {
            log("voice: asked something back");
            again(20);
            return;
        }
        End::Working => return, // he shows the steps, and listens meanwhile ("stop")
        End::NotMine if by_hand() => {
            show(json!({ "ev": "huh", "text": "I didn't get that one. Try it in other words?" }));
        }
        End::NotMine => {
            log("voice: not for him");
            show(json!({ "ev": "hears", "text": "" })); // (what you were saying was on show)
            if PENDING.load(Ordering::SeqCst) == 0 && !super::doer::busy() {
                show(json!({ "ev": "listen" }));
            }
            // (his question is still open)
            return if WAITING.lock().unwrap().is_some() { again(20) } else { stay(4) };
        }
    }
    // you think about the next sentence for longer than about the next order
    stay(if screen::dictating() { 20 } else { 0 });
    // what he's just started playing would talk over you, too
    if TALKING.load(Ordering::SeqCst) && !LOUDNESS.swap(false, Ordering::SeqCst) {
        quieter(true);
    }
}

/// You were asking about the volume itself: it stays where you put it.
static LOUDNESS: AtomicBool = AtomicBool::new(false);
fn about_volume(text: &str) -> bool {
    let p = plain(text);
    p.split(' ').any(|w| ["volume", "louder", "quieter", "mute", "unmute", "loud", "sound", "softer"].contains(&w)) || ["turn it up", "turn it down", "turn up", "turn down"].iter().any(|x| p.contains(x))
}

/// What he'd do at once (no model): for telling an order from talk.
pub fn known(o: &str) -> bool {
    super::look::lists(o).is_some() || point::claims(o) || screen::claims(o) || control::claims(o) || voicecmd::claims(o) || buddycmd::parse(o).is_some() || glance(o).is_some()
}

/// He asked you something in his own words: what you say next is for him.
static ASKED: AtomicBool = AtomicBool::new(false);

/// How the last one ended, and when: said again right after it went wrong, or taken back, it's a
/// mistake to learn from. That's noted in the word log, if you keep it (ml/orders/README.md).
static BEFORE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
fn mistake(h: &Heard) {
    let Some((t, ok)) = *BEFORE.lock().unwrap() else { return };
    let p = plain(&h.text);
    let back = p == "undo" || ["undo ", "no ", "not that", "thats wrong", "wrong", "i said", "i meant", "put it back", "put that back"].iter().any(|w| format!("{p} ").starts_with(w));
    if t.elapsed() < Duration::from_secs(20) && (back || !ok) {
        agent::keep_words(if back { "  (takes the one before back)" } else { "  (said right after one that didn't work)" });
    }
}

fn answer(h: &Heard) -> End {
    MIND_KNEW.set(false);
    // "merge these", with files just dropped on him (filedo.rs): theirs, unless it answers what he asked
    let open = WAITING.lock().unwrap().as_ref().map(|(t, w)| (*t, may_answer(w, *t, &h.text)));
    if (h.named || h.near) && !open.is_some_and(|o| o.1) {
        // (a new request it is: his question is off the table)
        let instead = || {
            let mut w = WAITING.lock().unwrap();
            if open.is_some() && w.as_ref().map(|x| x.0) == open.map(|o| o.0) {
                *w = None;
                drop(w);
                *UNCLEAR.lock().unwrap() = None;
                *REST.lock().unwrap() = None;
                refuse();
            }
        };
        // "merge these and email it to Anna": before the first half is taken for all of it
        if let Some(d) = super::toolbox::chain(&bare(&h.text), false) {
            instead();
            show(json!({ "ev": "heard", "text": h.text }));
            return settle(d);
        }
        // "make these one PDF" with files selected in Explorer: those (toolbox.rs)
        let these = match crate::filedo::heard(&bare(&h.text)) {
            None => match super::toolbox::these(bare(&h.text).trim_end_matches(['.', '!', '?'])) { Some(Err(e)) => return settle(Did::Cant(e)), x => x.and_then(Result::ok) },
            x => x,
        };
        if let Some((paths, want)) = these {
            instead();
            if let Some(app) = APP.get().cloned() {
                std::thread::spawn(move || {
                    // (after his "On it", or that would cover the result of a quick one)
                    std::thread::sleep(Duration::from_millis(900));
                    let _ = app.emit_to("main", "file-said", json!({ "paths": paths, "want": want }));
                });
                return End::Done("On it.".into());
            }
        }
        // files by name, a spreadsheet question, a plugged-in tool (toolbox.rs)
        if let Some(d) = super::toolbox::hear(&bare(&h.text), false) {
            instead();
            show(json!({ "ev": "heard", "text": h.text }));
            return settle(d);
        }
    }
    mistake(h);
    super::mind::said(&h.text);
    let asked = ASKED.swap(false, Ordering::SeqCst);
    // an answer to what he asked
    let sure = h.named || h.near;
    let for_him = h.named || asked;
    let mut parts = orders(&h.text);
    let all_known = parts.iter().all(|p| quick_known(p));
    screen::heard_mark(h.mark);
    let sees = agent::sees_screen(&h.text);
    let (least, small) = (lowest(&h.steps), surest(&h.steps));
    let order = sure && (all_known || small || for_him || sees.is_some() || (h.text.split_whitespace().count() <= 22 && super::callname::asks(&h.text)));
    let waiting = WAITING.lock().unwrap().take().filter(|(t, _)| t.elapsed() < Duration::from_secs(60));
    let first = UNCLEAR.lock().unwrap().take();
    if let Some((since, w)) = waiting {
        // "I'm not sure what you mean", and you typed what you meant instead of pressing a button
        if let (Some(first), Wait::Pick(v), true, false) = (&first, &w, by_hand(), all_known) {
            if choice(&v.iter().map(|x| plain(&x.0)).collect::<Vec<_>>(), &h.text).is_none() {
                match super::mind::answer_to(first, &h.text, super::mind::MORE) {
                    Did::Model => {}
                    d => return go_on(settle(d)),
                }
            }
        }
        match w {
            // none of the answers: the question stands, unless it's a new order
            Wait::Pick(v) if !by_hand() && stands(&v.iter().map(|x| plain(&x.0)).collect::<Vec<_>>(), &h.text, h.named, sure && (all_known || small)) => {
                *WAITING.lock().unwrap() = Some((since, Wait::Pick(v)));
                return End::NotMine;
            }
            // "play the second video", said to "what should I search for?": an order of its own
            w if small && sure && !answers(&w, h) => {}
            w => {
                if let Some(end) = reply(w, &h.text) {
                    return go_on(end);
                }
            }
        }
        // something else: a new request
        *REST.lock().unwrap() = None;
        refuse();
    }
    // for later: nothing in it is done now
    if sure && (h.named || !screen::dictating()) {
        if let Some(e) = for_later(h, for_him) {
            return e;
        }
    }
    // you're dictating: what isn't an order goes into the text, "type" in front of it or not
    if sure && !h.named && screen::dictating() && !parts.iter().all(|p| firm(p)) {
        let p = plain(&h.text);
        if ["stop typing", "stop dictation", "stop dictating", "stop writing", "dont type that", "dont type", "done typing", "im done typing", "finish typing", "end dictation"].contains(&p.as_str()) {
            screen::dictated();
            return End::Done("OK, I've stopped typing.".into());
        }
        if p.split(' ').all(|w| JUST_TALK.contains(&w)) {
            return End::NotMine;
        }
        if !edit::about_text(&bare(&h.text)) {
            if let Some(f) = screen::front() {
                show(json!({ "ev": "heard", "text": h.text }));
                let e = on_screen(&screen::go_on(&h.text), &f, false);
                if matches!(e, End::Done(_)) {
                    log("voice: dictation went on");
                }
                return e;
            }
        }
    }
    // The next thing said near him isn't always for him: what he can't do may be talk, and what's
    // said across the room ("send it", "close it") isn't an order to him.
    if !order {
        // a follow-up the order model can't place ("no, the other button"): Deskbud Mind, which sees
        // what came before and what's on the screen, decides whether it's for him
        if sure && super::mind::on() && h.text.split_whitespace().count() >= 2 {
            if let Some(e) = mind_turn(h) {
                return e;
            }
        }
        return End::NotMine;
    }
    if let Some(t) = sees {
        show(json!({ "ev": "heard", "text": h.text }));
        return End::Done(t);
    }
    if about_volume(&h.text) {
        LOUDNESS.store(true, Ordering::SeqCst);
        quieter(false);
    }
    show(json!({ "ev": "heard", "text": h.text }));
    // said again right after he began to think about it: he'd heard the first one wrong
    if all_known && !about_volume(&h.text) && THOUGHT.lock().unwrap().take().is_some_and(|t| t.elapsed() < Duration::from_secs(12)) {
        LAST_THINK.fetch_add(1, Ordering::SeqCst);
    }
    // the rules first, when they know it for sure. Else the small model, which takes no time: what it's
    // sure of is done, what it's nearly sure of is asked, and only the rest is the big model's
    // "write a mail to Nijil" is to someone, not into the window in front, when it's sure of that
    let to_someone = small && h.steps.iter().any(|s| ["email", "message", "reply", "forward", "share", "call"].contains(&s.intent.as_str()));
    let mut minded = false;
    if !asked && super::orders::only_forbids(&h.text) {
        return End::Done("OK, I won't.".into());
    }
    // ("what can you do", "tell me a joke": his own words, whatever the small model made of it)
    let talk = matches!(&parts[..], [p] if super::look::lists(p).is_some() || matches!(buddycmd::parse(p), Some(buddycmd::Act::Say(_))));
    // the rules read a line from its start: "click A, no wait, B" and "click A, then B" are Mind's
    let back = super::mind::on() && super::orders::takes_back(&h.text) && !screen::dictation(&bare_start(&h.text));
    let mut list = false;
    if let [p] = &parts[..] {
        if !back && super::orders::click_list(p) && !one_button(p) {
            match each_a_button(p) {
                Some(v) => parts = v,
                None => list = super::mind::on(),
            }
        }
    }
    if back || list || !talk && !(all_known && !to_someone && parts.iter().all(|p| !weak(p)) && h.steps.len() <= parts.len() && h.steps.iter().all(|s| s.slot("which").is_empty())) {
        minded = true;
        if small && !asked && !back && clear(&h.steps) {
            log("voice: clear as it is: no need for Deskbud Mind");
        } else if let Some(e) = mind_turn(h) {
            return e;
        }
        // (nobody else reads what you took back: never the half you didn't want)
        if back {
            log("voice: a changed mind nobody could place: he asks");
            return lost(&h.text, "I lost track there. Say just what you want now?");
        }
        if small {
            log(&format!("voice: the small model knows it, {} step(s)", h.steps.len()));
            return run_steps(h.steps.clone(), Vec::new(), 0);
        }
        if least >= NEARLY {
            let mut steps = h.steps.clone();
            if let Some(q) = real_button(&mut steps, &h.text).and_then(|_| asking(&steps)) {
                let (text, gen) = (h.text.clone(), h.gen);
                return ask(&q, vec![
                    ("Yes".into(), Box::new(move || then(run_steps(steps, Vec::new(), 0)))),
                    // then it was something else: the big model works it out
                    ("No".into(), Box::new(move || then(if super::aicfg::has(super::aicfg::Feature::Phone) { later(text, gen, true) } else { End::Done("OK, I left it.".into()) }))),
                ]);
            }
        }
    }
    // the very words on a button in front of you ("Book a table")
    if minded && (2..=6).contains(&plain(&h.text).split(' ').count()) {
        if let Some((f, name)) = screen::front().filter(|f| !f.remote).and_then(|f| super::doer::ui::only(f.hwnd, &h.text).map(|n| (f, n))) {
            if screen::is_final(&name) {
                let n = name.clone();
                return ask(&format!("Click “{name}”?"), vec![("Yes".into(), Box::new(move || then(on_screen(&screen::Act::Click(n), &f, true)))), ("No".into(), Box::new(|| "OK, I left it.".into()))]);
            }
            return on_screen(&screen::Act::Click(name), &f, false);
        }
    }
    // "make it a pdf", and nobody knew how: a button in front of you may be for that. He only ever asks
    if minded && !all_known && by_hand() && may_be_a_button(&h.text) {
        if let Some((f, name)) = screen::front().filter(|f| !f.remote).and_then(|f| point::nearest(&f, bare(&h.text).trim_end_matches(['.', '!'])).map(|n| (f, n))) {
            if called_off() {
                return End::Off;
            }
            log("voice: nobody knew, but a button may do it: he asks");
            let n = name.clone();
            return ask(&format!("Click “{name}”?"), vec![("Yes".into(), Box::new(move || then(on_screen(&screen::Act::Click(n), &f, true)))), ("No".into(), Box::new(|| "OK, I left it.".into()))]);
        }
    }
    // a few words that aren't an order or a question ("up and crown"): heard wrong. The model can't
    // make sense of that either, and would take its time to say so
    if !all_known && plain(&h.text).split(' ').count() <= 3 && !super::callname::asks(&h.text) && !agent::is_question(&h.text) && !asked && !parts.iter().any(|p| edit::about_text(p) || voicecmd::parse(p, &voicecmd::ctx(None)).is_some()) {
        return lost(&h.text, &format!("I heard “{}”. Say that again?", h.text));
    }
    let mut said: Vec<String> = Vec::new();
    for (i, o) in parts.iter().enumerate() {
        if called_off() {
            return End::Off;
        }
        MORE.store(i + 1 < parts.len(), Ordering::SeqCst);
        match quick(o) {
            Some(End::Done(t)) => said.push(t),
            Some(End::Huh(t)) => {
                said.push(t);
                return End::Huh(join(&said));
            }
            Some(other) => return other,
            // the rules thought they knew it and don't: the small models do, so the big one needn't
            None if i == 0 && !minded && super::mind::on() => {
                if let Some(e) = mind_turn(h) {
                    return e;
                }
                if small {
                    return run_steps(h.steps.clone(), Vec::new(), 0);
                }
                if by_hand() && no_idea(&h.text, MIND_BLANK.get()) {
                    return lost(&h.text, "");
                }
                return later(h.text.clone(), h.gen, !MIND_KNEW.get());
            }
            None if i == 0 && small => return run_steps(h.steps.clone(), Vec::new(), 0),
            None if i == 0 && minded && by_hand() && !MIND_KNEW.get() && no_idea(&h.text, MIND_BLANK.get()) => {
                log("voice: nothing he can do with that: he asks");
                return lost(&h.text, "");
            }
            // (what came before it is done already)
            None => return later(if i == 0 { h.text.clone() } else { parts[i..].join(" and ") }, h.gen, !MIND_KNEW.get()),
        }
    }
    log(&format!("voice: done, {} order(s)", parts.len()));
    End::Done(join(&said))
}

// ------------------------------------------------------------------ Deskbud Mind (mind.rs)

/// This sure, and what Deskbud Mind read is done at once. On the user's own screens (2026-12-18), it
/// was right 45 times out of 45 at 80% or more.
const MIND_SURE: f32 = 0.8;

thread_local! {
    /// Deskbud Mind made sense of what's being answered now, even if it leaves the doing to others.
    static MIND_KNEW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// It read what you typed and had nothing to do for it, only something to say that wasn't true or no use.
    static MIND_BLANK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// "put flight in the search box" → "search": the box you named, at the end of what you said.
fn in_box(said: &str) -> Option<String> {
    let p = plain(said);
    let b = [" box", " field"].iter().find_map(|e| p.strip_suffix(e))?;
    let name = [" into the ", " in the "].iter().filter_map(|c| b.rfind(c).map(|i| &b[i + c.len()..])).min_by_key(|n| n.len())?;
    (!name.is_empty() && name.split(' ').count() <= 3 && !["text", "this", "same", "right"].contains(&name)).then(|| name.to_string())
}

/// Sure enough that what's picked for it after this is done unasked, as if it had picked it itself.
/// ("Do the this way", 60% sure it was about the screen, set off a task nobody asked for.)
fn knew(sure: f32, act: &str) -> bool {
    sure >= MIND_SURE && act != "none"
}

/// Deskbud Mind reads the screen and what was said before: what it's sure of is done, what it's
/// nearly sure of is asked, and None leaves the rest to the order model, the rules and the big model.
fn mind_turn(h: &Heard) -> Option<End> {
    super::mind::forget_no_answer();
    let e = mind_reads(h);
    // Only talk, and Mind couldn't answer: the bigger model picks a tool for anything ("what are you
    // doing" got the memory and the busiest apps, 2026-12-30), so he says what's the matter instead.
    if matches!(e, None | Some(End::NotMine)) && super::mind::no_answer() && spoken_to(h) && just_talk(&h.steps) && !orders(&h.text).iter().all(|p| quick_known(p)) {
        if called_off() {
            return Some(End::Off);
        }
        log("voice: only talk, and Deskbud Mind didn't answer: he says so");
        return Some(End::Huh(too_slow(super::engine::free_ram_mb()).into()));
    }
    e
}
/// The small model is sure there's nothing to do in it.
fn just_talk(steps: &[Step]) -> bool {
    !steps.is_empty() && steps.iter().all(|s| s.intent == "chat" && s.sure >= 0.9)
}
/// Said when Mind didn't answer. The memory is only blamed when there's little of it left.
fn too_slow(free_mb: u64) -> &'static str {
    if free_mb < 2 * super::mind::ROOM_MB {
        "I'm slow to think right now, because the PC is low on memory. Ask me again in a moment?"
    } else {
        "I'm slow to think right now. Ask me again in a moment?"
    }
}
fn mind_reads(h: &Heard) -> Option<End> {
    MIND_KNEW.set(false);
    MIND_BLANK.set(false);
    // it only knows the names of what's open: this takes eyes (agent::by_voice)
    if agent::told_to_look(&h.text) && super::aicfg::has(super::aicfg::Feature::Phone) {
        return None;
    }
    let least = if by_hand() { GUESS } else { NEARLY };
    let r = super::mind::read_or_talk(&h.text, least)?;
    if let Some(c) = chat(&r, &h.text, spoken_to(h), lowest(&h.steps) >= NEARLY) {
        log(&format!("voice: Deskbud Mind read it in {} ms: something to talk about ({:.0}% sure of that)", r.took.as_millis(), r.pick * 100.0));
        agent::keep_words(&format!("  mind (talk): {}", r.lines.join(" / ")));
        // (what's in front of you may say it: that's better than anything of his own)
        let page = (!matches!(c, Chat::Fact(_)) && agent::is_question(&h.text)).then(|| screen::front().and_then(|f| super::look::on_page(&h.text, &f))).flatten();
        // (he has words of his own for it, and the page only says yours back)
        let page = page.filter(|p| !matches!(c, Chat::Said) || super::look::adds(p, &h.text));
        if let Some(t) = page.or_else(|| answered(c, &r, &h.text)) {
            show(json!({ "ev": "heard", "text": h.text }));
            *TALKED.lock().unwrap() = Some(Instant::now());
            return Some(End::Done(t));
        }
        if called_off() {
            return Some(End::Off);
        }
    }
    MIND_BLANK.set(super::mind::parse(&r.lines[0]).0 == "say");
    let r = Some(r).filter(super::mind::worth_asking)?;
    log(&format!("voice: Deskbud Mind read it in {} ms, {:.0}% sure", r.took.as_millis(), r.sure * 100.0));
    agent::keep_words(&format!("  mind ({:.0}%): {}", r.sure * 100.0, r.lines.join(" / ")));
    let (act, slots) = super::mind::parse(&r.lines[0]);
    // "end" and nothing before it: no answer, however sure. ("What time is it, I have so much left to
    // do today" got the battery and the open windows from the bigger model, 2026-12-30)
    if act == "end" {
        MIND_BLANK.set(true);
        return told(&h.text).filter(|_| agent::is_question(&asked_and_why(&h.text).0)).map(End::Done);
    }
    MIND_KNEW.set(knew(r.sure, &act));
    match act.as_str() {
        // not for him: only when it's sure (it's quiet, and wrong is worse than asking)
        "none" if by_hand() => return None,
        "none" if r.sure >= MIND_SURE => return Some(End::NotMine),
        // his own question back: "Close which? 1. Gmail, 2. Outlook"
        "ask" if r.sure >= NEARLY => {
            let q = slots.iter().find(|s| s.0 == "q").map(|s| s.1.clone()).filter(|q| !q.is_empty())?;
            super::mind::asked(&q);
            let heard = h.text.clone();
            let q2 = q.clone();
            return Some(ask_for(&q, Wait::Fill(Box::new(move |reply| super::mind::answer_to(&heard, &reply, &q2)))));
        }
        _ => {}
    }
    let slot = |k: &str| slots.iter().find(|s| s.0 == k).map(|s| s.1.clone()).unwrap_or_default();
    // "who made this video" was "Click Mrwhosetheboss?": the right name, but you only wanted to know it
    let to_know = act == "click" && r.lines.len() == 1 && only_asks(&h.text) && !agent::names_it(&h.text, &slot("q"));
    // a question it can't place, or that's for its own knowledge: does what's in front of you say it?
    if (r.sure < NEARLY || to_know || super::mind::talk(&act) && act != "say") && agent::is_question(&h.text) {
        let f = screen::front();
        if let Some(t) = f.as_ref().and_then(|f| super::look::on_page(&h.text, f)).filter(|t| !to_know || super::look::adds(t, &h.text)) {
            log("voice: the window in front says it");
            show(json!({ "ev": "heard", "text": h.text }));
            return Some(End::Done(t));
        }
        if to_know {
            MIND_KNEW.set(false); // (it knew a button, not what you asked)
            let who = ["who", "whos"].contains(&plain(&h.text).split(' ').next().unwrap_or_default());
            let name = f.filter(|f| who && r.sure >= NEARLY && !f.remote).and_then(|f| there(f.hwnd, &slot("q")))?;
            log("voice: a name on the screen, said as a guess");
            show(json!({ "ev": "heard", "text": h.text }));
            return Some(End::Done(format!("I think it's {}.", super::doer::clip(&name, 60))));
        }
    }
    if r.sure >= NEARLY {
        match act.as_str() {
            // a few words of his own: "You're in Brave on screen 2."
            "say" if !slot("text").is_empty() => {
                return Some(End::Done(match super::mind::fitting(&slot("text"), &h.text) {
                    super::mind::Fits::Time => now_line(),
                    // (never "I've sent it" when nothing was)
                    super::mind::Fits::Claims => return Some(End::Huh(super::mind::NOTHING_YET.into())),
                    _ => slot("text"),
                }))
            }
            // "remember my locker code is 4471", or what's selected: kept on this PC only
            "remember" if !slot("name").is_empty() => {
                let mut t = slot("text");
                if t == "selection" || t.is_empty() {
                    t = app().map(super::textfx::selected).unwrap_or_default();
                    if t.trim().is_empty() {
                        return Some(End::Huh("Select what I should keep first, then ask me again.".into()));
                    }
                }
                super::mind::remember(&slot("name"), t.trim());
                return Some(End::Done(format!("Got it. I'll remember your {}.", slot("name"))));
            }
            // shown, and on the clipboard to paste
            "recall" => {
                return Some(match super::mind::recall(&slot("name")) {
                    Some(t) => {
                        crate::win::set_clipboard_text(&t);
                        End::Done(format!("Your {}: {t} (it's on the clipboard)", slot("name")))
                    }
                    None => End::Huh(format!("I don't have your {} saved. Say “remember my {} is…” and I'll keep it.", slot("name"), slot("name"))),
                });
            }
            "forget" => {
                return Some(if super::mind::forget(&slot("name")) { End::Done(format!("Forgotten: your {}.", slot("name"))) } else { End::Huh(format!("I didn't have your {} saved.", slot("name"))) });
            }
            _ => {}
        }
    }
    let mut steps = super::mind::steps(&r, &h.text);
    // (on its own too: it was dropped, and he said he didn't know, 2026-12-28)
    if long::on() {
        long::as_clicks(&mut steps);
    }
    if steps.iter().any(|s| super::mind::talk(&s.intent)) {
        return None;
    }
    // "put flight in the search box": in that box, wherever the cursor is
    if let [s] = &mut steps[..] {
        if let Some(b) = (s.intent == "type").then(|| in_box(&h.text)).flatten() {
            s.intent = "fill".into();
            s.slots.push(("box".into(), b));
        }
    }
    // "where do I save this" asks where: he shows you the button, and never presses it
    if point::claims(&h.text) && !matches!(&steps[..], [s] if s.intent == "settings") {
        let [s] = &steps[..] else { return None };
        if r.sure < NEARLY || !["click", "where"].contains(&s.intent.as_str()) {
            return None;
        }
        let f = screen::front()?;
        return match point::find(&point::Ask::Thing { name: s.slot("q").to_string(), sure: true }, Some(&f)) {
            point::Found::At(at, r, t) => Some(point_at(at, r, &t)),
            _ => None,
        };
    }
    let ask_first = real_button(&mut steps, &h.text)?;
    show(json!({ "ev": "heard", "text": h.text }));
    long::begin(&h.text);
    if !ask_first && !steps.iter().any(long::risky_click) && steps.iter().all(|s| r.sure >= if tasks::harmless(s) { NEARLY } else { MIND_SURE }) {
        log(&format!("voice: Deskbud Mind does it, {} step(s)", steps.len()));
        return Some(run_steps(steps, Vec::new(), 0));
    }
    if r.sure >= least {
        if let Some(q) = asking(&steps) {
            let (text, gen, guess) = (h.text.clone(), h.gen, r.sure < NEARLY);
            return Some(ask(&q, vec![
                ("Yes".into(), Box::new(move || {
                    // (that was the question: not another one about the same button)
                    screen::agreed(match &steps[..] { [s] if s.intent == "click" => s.slot("q"), _ => "" });
                    let e = run_steps(steps, Vec::new(), 0);
                    screen::agreed("");
                    then(e)
                })),
                // (a guess that was wrong: then it was something else)
                ("No".into(), Box::new(move || then(if guess { later(text, gen, true) } else { End::Done("OK, I left it.".into()) }))),
            ]));
        }
    }
    None
}

// ------------------------------------------------------------------ talking back

/// When he last just talked with you: "no, I mean the meetings", said next, is for him too.
static TALKED: Mutex<Option<Instant>> = Mutex::new(None);
/// It's him you're talking to, for certain: by his name, typed, or in the middle of a talk with him.
fn spoken_to(h: &Heard) -> bool {
    h.named || by_hand() || h.near && TALKED.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(25))
}

/// Something to answer, not to do.
#[derive(Debug, PartialEq)]
enum Chat {
    /// Deskbud Mind has said it already
    Said,
    /// …or still has to
    Reply,
    /// The time, the day or the battery: code knows those
    Fact(String),
}
/// Is it talk? Only what isn't sure to be an order: those go on as they were.
/// `known`: the small order model has a good idea of what to do.
fn chat(r: &super::mind::Read, text: &str, to_him: bool, known: bool) -> Option<Chat> {
    let (act, _) = super::mind::parse(r.lines.first()?);
    let picked = r.pick >= NEARLY;
    let words = plain(text).split(' ').count();
    match act.as_str() {
        "say" if picked && r.sure < NEARLY => (to_him || agent::is_question(text)).then_some(Chat::Said),
        "none" if to_him && words >= 3 => Some(Chat::Reply),
        // "what time is it, because I have to…": all that follows is why, whatever it made of it
        "clock" | "status" if picked && (r.lines.len() == 1 || r.sure < NEARLY) => told(text).map(Chat::Fact),
        a if !picked && to_him && !known && words >= 4 && !["look", "ask", "pick", "yes", "no", "answer"].contains(&a) => Some(Chat::Reply),
        _ => None,
    }
}
/// What you ask, and what you say around it: "what time is it right now" + "I have a lot to do today".
fn asked_and_why(text: &str) -> (String, String) {
    let low = text.to_ascii_lowercase();
    let cut = [", ", ". ", "? ", "! ", " because "].iter().filter_map(|c| low.find(c).map(|i| (i, i + c.len()))).min();
    let Some((a, b)) = cut else { return (text.to_string(), String::new()) };
    let (one, two) = (text[..a].trim(), text[b..].trim());
    let two = ["because ", "since ", "and ", "so ", "but "].iter().find_map(|w| two.get(..w.len()).filter(|x| x.eq_ignore_ascii_case(w)).map(|x| &two[x.len()..])).unwrap_or(two);
    if !agent::is_question(one) && agent::is_question(two) { (two.into(), one.into()) } else { (one.into(), two.into()) }
}
/// The answer code has to that. None: it isn't about the time, the day or the battery.
fn told(text: &str) -> Option<String> {
    let q = plain(&asked_and_why(text).0);
    let has = |l: &[&str]| q.split(' ').any(|w| l.contains(&w));
    if has(&["battery", "charge", "charged", "charging", "plugged"]) {
        return Some(agent::battery_line());
    }
    if has(&["until", "till"]) {
        let n = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        return Some(until(&q, n.wHour.into(), n.wMinute.into()).unwrap_or_else(now_line));
    }
    if has(&["enough", "late", "early", "left"]) {
        return Some(now_line());
    }
    if has(&["time"]) {
        // (with a day's plans behind it, how much of the day is left is what helps)
        return if plain(&asked_and_why(text).1).split(' ').count() >= 5 { Some(now_line()) } else { glance("what time is it") };
    }
    has(&["day", "date"]).then(|| glance("what day is it")).flatten()
}
/// "How long until five o'clock": "It's 2:45 PM, so 2 hours and 15 minutes until 5:00 PM." The next five
/// there is, unless it's said which. None: until something else (Christmas, lunch).
fn until(q: &str, h: u32, m: u32) -> Option<String> {
    let w: Vec<&str> = q.split(' ').collect();
    let i = w.iter().position(|x| ["until", "till"].contains(x))? + 1;
    let after = &w[i..];
    let (to, rest) = match *after.first()? {
        "noon" | "midday" => (12, 1),
        "midnight" => (0, 1),
        x => {
            let (n, half) = x.strip_suffix("pm").map(|n| (n, Some(12))).or(x.strip_suffix("am").map(|n| (n, Some(0)))).unwrap_or((x, None));
            let n = tasks::number(n).filter(|n| (1..=12).contains(n))? % 12;
            let next = after.get(1).copied().unwrap_or_default();
            let half = half.or(match next { "pm" => Some(12), "am" => Some(0), _ => None });
            // (the nearer of the two)
            let to = half.map_or_else(|| if (n + 12) * 60 > h * 60 + m && h * 60 + m >= n * 60 { n + 12 } else { n }, |x| n + x);
            (to, if ["am", "pm", "oclock"].contains(&next) { 2 } else { 1 })
        }
    };
    // ("five days", "five thirty")
    if after.get(rest).is_some_and(|x| !["today", "tonight", "tomorrow", "now", "then", "from"].contains(x)) {
        return None;
    }
    let left = (to * 60 + 24 * 60 - (h * 60 + m)) % (24 * 60);
    let at = match to { 0 => "midnight".into(), 12 => "noon".into(), t => clock_words(t, 0) };
    Some(if left == 0 { format!("It's {at} right now.") } else { format!("It's {}, so {} until {at}.", clock_words(h, m), span(left)) })
}
fn clock_words(h: u32, m: u32) -> String {
    format!("{}:{m:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" })
}
/// 320 → "5 hours and 20 minutes"
fn span(min: u32) -> String {
    let some = |n: u32, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    match (min / 60, min % 60) {
        (0, m) => some(m, "minute"),
        (h, 0) => some(h, "hour"),
        (h, m) => format!("{} and {}", some(h, "hour"), some(m, "minute")),
    }
}
/// "It's 6:40 PM, so 5 hours and 20 minutes until midnight."
fn now_line() -> String {
    let n = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    until_midnight(n.wHour.into(), n.wMinute.into())
}
fn until_midnight(h: u32, m: u32) -> String {
    let left = span(24 * 60 - (h * 60 + m).min(24 * 60 - 1));
    let time = format!("It's {}", clock_words(h, m));
    // (in the morning nobody counts to midnight)
    if h < 12 { format!("{time}.") } else { format!("{time}, so {left} until midnight.") }
}
/// What he says. None: nothing good came of it, and it goes on as an order he can't place.
fn answered(c: Chat, r: &super::mind::Read, text: &str) -> Option<String> {
    use super::mind::{fitting, said_by, talk_back, Fits};
    let said = match c {
        // (no word of Mind's about the rest: it took 5 s more, and most of them were no use, 2026-12-29)
        Chat::Fact(t) => return Some(t),
        Chat::Said => said_by(r)?,
        Chat::Reply => talk_back(text)?,
    };
    if called_off() {
        return None;
    }
    match fitting(&said, text) {
        Fits::Yes(t) => Some(t),
        Fits::Time => Some(now_line()),
        // (typed, he asks what you mean: lost)
        Fits::No | Fits::Claims if by_hand() => None,
        Fits::No | Fits::Claims => Some("I'm not sure how to help with that one, but I'm listening.".into()),
    }
}

// ------------------------------------------------------------------ what the small model read, done

/// This sure, and it's done at once. Measured on orders it never saw: ml/orders/README.md.
const SURE: f32 = 0.95;
/// This sure, and he asks: "Close Chrome?"
const NEARLY: f32 = super::mind::LEAST;
/// What's in front of you, or was said before, can't make it mean something else: then the small model
/// is enough, and nobody waits for Deskbud Mind to read the screen. Only these: on orders it never saw
/// it had all 25 of them right (2026-12-23), but at 98% it still closes the window where you meant the
/// tab, calls the wrong Sam, or turns up the sound where you meant the screen.
fn clear(steps: &[Step]) -> bool {
    let [s] = steps else { return false };
    if s.sure < SURE {
        return false;
    }
    match s.intent.as_str() {
        "calc" | "weather" | "clock" | "timers" | "volume_ask" | "wifi_info" | "disk" | "ip" | "uptime" | "bt_on" | "bt_off" | "wifi_on" | "wifi_off" | "dark_on" | "dark_off" | "screenshot" => true,
        // (a name alone, or "and Spotify", goes on from what was said; a name heard wrong isn't an app's)
        "open" => {
            let app = plain(s.slot("app"));
            let said = plain(&s.said);
            !said.starts_with("and ") && said.split(' ').count() >= app.split(' ').count() + 2 && s.slots.len() == 1 && agent::resolve_open(&app).is_some_and(|(n, _)| plain(&n) == app)
        }
        _ => false,
    }
}

/// How sure it is of the step it's least sure of. 0: some of it isn't his to do.
fn lowest(steps: &[Step]) -> f32 {
    if steps.is_empty() || !steps.iter().all(tasks::mine) { 0.0 } else { steps.iter().map(|s| s.sure).fold(1.0, f32::min) }
}
/// Every step is sure enough to just do. (What only looks or scrolls can't do any harm.)
fn surest(steps: &[Step]) -> bool {
    lowest(steps) > 0.0 && steps.iter().all(|s| s.sure >= if tasks::harmless(s) { 0.8 } else { SURE })
}
/// His rules know the words, but not what they're about: "nothing called that is open", "I can't
/// find that on this PC", or only a search of the web for all of it.
fn weak(o: &str) -> bool {
    let b = bare(o);
    if super::look::lists(&b).is_some() || screen::claims(&b) || point::claims(&b) || buddycmd::parse(&b).is_some() || glance(&b).is_some() {
        return false;
    }
    match voicecmd::parse(&b, &voicecmd::ctx(None)) {
        Some(a) if voicecmd::is_fallback(&a) => return true,
        Some(_) => return false,
        None => {}
    }
    match control::plan(&b) {
        Some(Outcome::Say(t)) | Some(Outcome::Choose(t, _)) if ["Nothing called", "I can't", "I couldn't"].iter().any(|p| t.starts_with(p)) => true,
        // "is Bluetooth on": they know the word, but only how to change it (quick() won't, for a question)
        Some(Outcome::Choose(..) | Outcome::Confirm(_)) if agent::is_question(&b) => true,
        Some(Outcome::Run(c)) if agent::is_question(&b) && !matches!(c, Cmd::Info(_) | Cmd::Settings { .. } | Cmd::Folder { .. }) => true,
        Some(_) => false,
        None => opens(&b).is_none_or(|w| app_called(&w).is_none()),
    }
}
/// What you said fits his question; a new order doesn't.
fn answers(w: &Wait, h: &Heard) -> bool {
    let i = h.steps[0].intent.as_str();
    match w {
        Wait::Query(_) => ["web", "play", "search", "open", "find", "type"].contains(&i),
        Wait::Pick(_) => i == "pick" || h.text.split_whitespace().count() <= 3,
        _ => true,
    }
}
/// A short order about what's in front of you ("make it a pdf", "clean this up"), not a question.
fn may_be_a_button(text: &str) -> bool {
    let p = plain(text);
    let mut w = p.split(' ');
    (2..=8).contains(&p.split(' ').count()) && w.any(|x| ["it", "this", "that", "these", "here"].contains(&x)) && !agent::is_question(text)
}
/// Nobody knew what to do with this order, so the bigger model wouldn't either: it always picks something
/// ("clean this up a bit" got the battery and the open windows). `blank`: Deskbud Mind had nothing for it.
/// A question, something to look for, or a remark ("I'm so tired today") does go on to it.
fn no_idea(text: &str, blank: bool) -> bool {
    let p = plain(text);
    let first = p.split(' ').next().unwrap_or("");
    let remark = ["i", "im", "ive", "id", "ill", "we", "were", "you", "youre", "my", "our", "your", "the", "a", "an", "it", "its", "he", "she", "they", "that", "thats", "this", "there", "theres", "so", "well", "no", "yes", "not", "just", "today"].contains(&first);
    !p.is_empty() && !remark && !looks_for(&p) && !agent::is_question(text) && (blank || may_be_a_button(text))
}
/// Looking for a file. ("put it where it belongs" isn't; "where's that report" is)
fn looks_for(plain: &str) -> bool {
    plain.starts_with("where ") || plain.split(' ').any(|w| ["open", "find", "show", "wheres", "which", "get", "look", "search", "pull", "bring", "send", "file", "files", "document", "documents", "doc", "photo", "photos", "picture", "pictures", "folder"].contains(&w))
}
/// The button a click is about, when he worked that out himself.
#[derive(Debug, PartialEq)]
enum Button {
    /// you named it: it's looked for and pressed as before
    Yours,
    /// you didn't: by its real name, and only after a yes
    His(String),
    /// nothing in front of you is for that
    Nowhere,
}
/// `named`: its name is in what you said. `whole`: that's all you said ("make it a pdf" is no name).
/// `there`: what it's really called. `near`: the one that does it (Deskbud Mind looks, 1 to 2 s).
fn button(named: bool, whole: bool, there: Option<String>, near: impl FnOnce() -> Option<String>) -> Button {
    match there {
        Some(_) if named => Button::Yours,
        Some(l) => Button::His(l),
        None => match near() {
            Some(l) => Button::His(l.lines().next().unwrap_or_default().trim().to_string()),
            // (words he can only read off the screen: `screen::click` does that)
            None if named && !whole => Button::Yours,
            None => Button::Nowhere,
        },
    }
}
/// What the control he means is really called.
fn there(hwnd: isize, q: &str) -> Option<String> {
    if q.is_empty() {
        return None;
    }
    let l = super::doer::ui::named(hwnd, q).and_then(super::doer::ui::mark_label).or_else(|| super::board::in_view(hwnd, q))?;
    l.lines().map(str::trim).find(|l| !l.is_empty()).map(String::from)
}
/// You want to know something, and nothing pressed: "who made this", "how much is it". ("What do I
/// press to save" and "where's the share button" are about a button.)
fn only_asks(text: &str) -> bool {
    let p = plain(&bare(text));
    let w: Vec<&str> = p.split(' ').collect();
    let asks = match w[..] {
        ["who" | "whos" | "what" | "whats" | "when" | "whens" | "why" | "which" | "whose", ..] => true,
        ["how", x, ..] => ["much", "many", "long", "old", "far", "big", "often"].contains(&x),
        _ => false,
    };
    asks && !w.contains(&"i") && !point::claims(text)
}
/// "Put it where it belongs" isn't an order to press Sent, however sure Deskbud Mind is, and "Click make it a
/// pdf?" is no question. One click on its own gets the button's real name. true: he has to ask first.
/// None: there's no such button. (In a longer task he finds his own way: long.rs asks before what costs.)
fn real_button(steps: &mut [Step], said: &str) -> Option<bool> {
    let [s] = steps else { return Some(false) };
    if s.intent != "click" || screen::claims(&bare(said)) {
        return Some(false);
    }
    let Some(f) = screen::front().filter(|f| !f.remote) else { return Some(false) };
    let q = s.slot("q").to_string();
    let there = there(f.hwnd, &q);
    let whole = plain(&q).split(' ').count() > 2 && plain(said).ends_with(&plain(&q));
    match button(agent::names_it(said, &q), whole, there, || point::nearest(&f, if q.is_empty() { said } else { &q })) {
        Button::Yours => Some(false),
        Button::His(l) => {
            log("voice: a button you didn't name: he asks");
            s.slots.retain(|x| x.0 != "q");
            s.slots.push(("q".into(), l));
            Some(true)
        }
        Button::Nowhere => None,
    }
}
/// The question in front of it, or None: he wouldn't know how to put it.
fn asking(steps: &[Step]) -> Option<String> {
    let q: Vec<String> = steps.iter().filter(|s| s.intent != "next").map(tasks::question).collect::<Option<_>>()?;
    Some(match q.as_slice() {
        [one] => one.clone(),
        many => format!("{}. All of that?", many.iter().enumerate().map(|(i, q)| { let q = q.trim_end_matches('?'); if i == 0 { q.to_string() } else { format!("{}{}", q[..1].to_lowercase(), &q[1..]) } }).collect::<Vec<_>>().join(", then ").replacen(", then ", ", ", many.len().saturating_sub(2))),
    })
}

/// What comes after the step he asked about.
static REST: Mutex<Option<(Vec<Step>, Vec<String>, usize)>> = Mutex::new(None);
/// How an answer to his question really ended, when that's more than some words.
static NEXT: Mutex<Option<End>> = Mutex::new(None);
fn then(e: End) -> String {
    match e {
        End::Done(t) => t,
        e => {
            *NEXT.lock().unwrap() = Some(e);
            String::new()
        }
    }
}
fn after(t: String) -> End {
    NEXT.lock().unwrap().take().unwrap_or(End::Done(t))
}
/// His question is answered: on with the steps that waited for it.
fn go_on(e: End) -> End {
    let t = match e {
        End::Asked | End::Later => return e,
        End::Done(t) if !t.contains("OK, I left it") => t,
        e => {
            *REST.lock().unwrap() = None;
            return e;
        }
    };
    let rest = REST.lock().unwrap().take();
    match rest {
        Some((steps, mut said, done)) => {
            long::answered(&t);
            said.push(t);
            run_steps(steps, said, done + 1)
        }
        None => End::Done(t),
    }
}

/// One step after the other, each when the one before it is really there. The first that doesn't
/// work is the last: what comes after was meant for what it would have done.
fn run_steps(steps: Vec<Step>, mut said: Vec<String>, mut done: usize) -> End {
    let gen = MINE.get().unwrap_or_else(|| GEN.load(Ordering::SeqCst));
    let all = done + steps.iter().filter(|s| s.intent != "next").count();
    for (i, s) in steps.iter().enumerate() {
        if called_off() {
            return End::Off;
        }
        // what's left depends on what came of that: the model looks again
        if s.intent == "next" {
            return carry_on(&s.said, said, done, None);
        }
        let rest = &steps[i + 1..];
        MORE.store(!rest.is_empty(), Ordering::SeqCst);
        doing(&s.said);
        let before = windows();
        let end = match tasks::run(s) {
            // not his after all: the big model takes it from here
            Did::Model => {
                let left = steps[i..].iter().map(|s| s.said.as_str()).collect::<Vec<_>>().join(" ");
                return later(bare(&left), gen, false);
            }
            // (it takes a while: in its own line, so "mute" doesn't wait behind it)
            Did::Reword(t) if all == 1 => return later(t, gen, false),
            d => settle(d),
        };
        let end = match end {
            End::Done(t) => match long::closed(s, &t) {
                Some(Ok(t)) => End::Done(t),
                Some(Err(t)) => End::Huh(t),
                None => End::Done(t),
            },
            e => e,
        };
        let end = match end {
            End::Done(t) if !rest.is_empty() => match arrives(s, &before) {
                Ok(()) => End::Done(t),
                Err(e) => End::Huh(e),
            },
            e => e,
        };
        if all > 1 {
            agent::keep_words(&format!("    {} of {all}, {}: {}", done + 1, s.intent, match &end {
                End::Done(t) | End::Huh(t) => t.as_str(),
                End::Asked => "asked",
                _ => "…",
            }));
        }
        match &end {
            End::Done(t) => long::note(s, Ok(t)),
            End::Huh(t) => long::note(s, Err(t)),
            End::Asked => long::waits(s),
            _ => {}
        }
        match end {
            End::Done(t) => {
                // ten times "Done." is nobody's answer: only what you asked to hear
                if all <= 3 || tasks::tells(s) {
                    said.push(t);
                }
                done += 1;
            }
            End::Asked => {
                if !rest.is_empty() {
                    *REST.lock().unwrap() = Some((rest.to_vec(), said, done));
                }
                return End::Asked;
            }
            End::Huh(t) if all > 1 && !t.is_empty() => {
                // (every step of Deskbud Mind's has all your words: naming them says nothing)
                let far = if done == 0 || rest.iter().chain(&steps[..i]).any(|x| x.said == s.said) { String::new() } else { format!("I got as far as “{}”. ", bare(&s.said)) };
                let huh = format!("{far}{t}{}", if rest.is_empty() { "" } else { " I left the rest." });
                return carry_on(&s.said, said, done, Some(huh));
            }
            e => return e,
        }
    }
    log(&format!("voice: done, {all} step(s)"));
    let t = join(&said);
    End::Done(if all > 3 { format!("All {all} done. {t}").trim().to_string() } else { t })
}

/// Deskbud Mind looks at what came of the last steps, and what's on the screen now, and goes on
/// (long.rs). `failed`: what he says when it can't, after a step that didn't work.
fn carry_on(heard: &str, mut said: Vec<String>, done: usize, failed: Option<String>) -> End {
    if called_off() {
        return End::Off;
    }
    show(json!({ "ev": "think" }));
    match long::next(heard) {
        _ if called_off() => End::Off,
        long::Next::Do(steps, false) => run_steps(steps, said, done),
        long::Next::Do(steps, true) => match asking(&steps) {
            Some(q) => ask(&q, vec![
                ("Yes".into(), Box::new(move || then(run_steps(steps, said, done)))),
                ("No".into(), Box::new(|| then(End::Done("OK, I left it.".into())))),
            ]),
            None => End::Huh(failed.unwrap_or_else(|| "I got part of the way, but I'm not sure what comes next.".into())),
        },
        long::Next::Say(t) => {
            said.push(t);
            let t = join(&said);
            if failed.is_some() { End::Huh(t) } else { End::Done(t) }
        }
        long::Next::Done if failed.is_none() => End::Done(join(&said)),
        _ => {
            let why = failed.unwrap_or_else(|| "I got part of the way, but I'm not sure what comes next.".into());
            End::Huh(why)
        }
    }
}

/// What a step came to, as the end of a request.
fn settle(d: Did) -> End {
    match d {
        Did::Done(t) | Did::Opened(t) => End::Done(t),
        Did::Cant(t) if t.contains("OK, I left it") => End::Done(t),
        Did::Cant(t) => End::Huh(t),
        Did::Say(o) => quick(&o).unwrap_or_else(|| End::Huh(format!("I couldn't work out how to do “{o}”."))),
        Did::Screen(a) => {
            let Some(f) = screen::front() else { return End::Huh("There's no window in front to do that in.".into()) };
            on_screen(&a, &f, false)
        }
        Did::Voice(a) => web_do(&a),
        Did::Reword(t) => reword(&[t]).unwrap_or_else(|| End::Huh(screen::NONE_SELECTED.into())),
        Did::Fill(q, f) => ask_for(&q, Wait::Fill(f)),
        Did::Choose(q, v) => ask(&q, v.into_iter().map(|(n, f)| (n, Box::new(move || then(settle(f()))) as Do)).collect()),
        Did::Model => End::Huh("I couldn't work that one out.".into()),
    }
}

/// What a step opened has to be there before the next one: that's where it belongs.
fn arrives(s: &Step, before: &[isize]) -> Result<(), String> {
    let name = match s.intent.as_str() {
        "find" | "search" => String::new(),
        "open" if !["it", "that", "this"].contains(&plain(s.slot("app")).as_str()) => return Ok(()), // (quick() waited for it)
        "open" => String::new(),
        "folder" => plain(s.slot("name")),
        "settings" => "settings".into(),
        // the page or dialog a click brings up
        "click" | "pick" | "key" | "new_doc" | "send" => {
            std::thread::sleep(Duration::from_millis(700));
            return Ok(());
        }
        _ => return Ok(()),
    };
    let name = if name.is_empty() { filejobs::last().and_then(|p| p.file_stem().map(|n| plain(&n.to_string_lossy()))).unwrap_or_default() } else { name };
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(200));
        let ws = control::app_windows();
        let new = ws.iter().find(|w| !before.contains(&w.hwnd) && !w.remote);
        // in a window that was there already: its title says so
        let old = || ws.iter().find(|w| !w.remote && !name.is_empty() && plain(&w.title).contains(&name));
        if let Some(w) = new.or_else(|| old().filter(|_| t.elapsed() > Duration::from_millis(900))) {
            std::thread::sleep(Duration::from_millis(500));
            if crate::win::foreground_hwnd() == w.hwnd || control::focus(w.hwnd) {
                std::thread::sleep(Duration::from_millis(300));
                return Ok(());
            }
        }
    }
    Err("It didn't come to the front.".into())
}

/// His rules make something of these words.
#[cfg(test)]
pub fn knows(o: &str) -> bool {
    quick_known(o) || edit::about_text(o)
}

/// What people say between two things they dictate.
const JUST_TALK: &[&str] = &["ok", "okay", "nice", "good", "great", "perfect", "cool", "wow", "yes", "yeah", "yep", "no", "nope", "hmm", "oh", "ah", "um", "uh", "right", "alright", "fine", "awesome", "super", "done", "so", "well", "very", "buddy", "hey"];

/// Surely an order, not something to take down: "hit the road early" and "what's the plan?" could
/// be either, so while you dictate they're words.
fn firm(o: &str) -> bool {
    let b = bare(o);
    let p = plain(&b);
    let few = p.split(' ').count();
    if b.is_empty() {
        return false;
    }
    let pressing = ["hit ", "select ", "press ", "tap "].iter().any(|v| p.starts_with(v));
    (screen::claims(&b) && (!pressing || few <= 4) && !screen::tells(&b))
        || few <= 8 && (control::plan(&b).is_some_and(|o| !matches!(&o, Outcome::Say(t) if t.starts_with("Nothing called") || t.starts_with("I can't"))) || buddycmd::parse(&b).is_some() || glance(&b).is_some() || voicecmd::parse(&b, &voicecmd::ctx(None)).is_some_and(|a| !voicecmd::is_fallback(&a)))
        || few <= 5 && ["close ", "exit ", "quit "].iter().any(|v| p.starts_with(v))
        || few <= 5 && opens(&b).is_some_and(|w| app_called(&w).is_some())
}

fn join(v: &[String]) -> String {
    v.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ")
}

/// Could this be the answer to his open question? His buttons know theirs; what he asked in his own words
/// takes any. (One you left for a minute has none any more.)
fn may_answer(w: &Wait, asked: Instant, text: &str) -> bool {
    asked.elapsed() < Duration::from_secs(60)
        && match w {
            Wait::Pick(v) => choice(&v.iter().map(|x| plain(&x.0)).collect::<Vec<_>>(), text).is_some(),
            _ => true,
        }
}
/// The answer to his question; None: it wasn't one.
fn reply(w: Wait, text: &str) -> Option<End> {
    match w {
        Wait::Query(p) => {
            // ("actually, open Chrome" is a new order: it knows, and says None)
            let a = voicecmd::parse(text, &voicecmd::ctx(Some(p)))?;
            show(json!({ "ev": "heard", "text": text }));
            doing(text);
            Some(web_do(&a))
        }
        Wait::Fill(f) => {
            show(json!({ "ev": "heard", "text": text }));
            Some(settle(f(text.trim().trim_end_matches('.').to_string())))
        }
        Wait::Words(lead) => {
            show(json!({ "ev": "heard", "text": text }));
            let t = if screen::dictation(text) { text.to_string() } else { format!("type {text}") };
            let Some(f) = screen::front() else { return Some(End::Huh("There's no window in front to type in.".into())) };
            let mut a = screen::parse(&t, &f)?;
            if let screen::Act::Write { lead: l, .. } = &mut a {
                if *l == Lead::On {
                    *l = lead;
                }
            }
            Some(on_screen(&a, &f, false))
        }
        Wait::When(what) => {
            let t = plain(text);
            let full = if t.starts_with("in ") || t.starts_with("at ") {
                format!("remind me to {what} {text}")
            } else if ["minute", "hour", "second"].iter().any(|u| t.contains(u)) {
                format!("remind me to {what} in {text}")
            } else {
                format!("remind me to {what} at {text}")
            };
            match buddycmd::parse(&full)? {
                a @ (buddycmd::Act::Timer { .. } | buddycmd::Act::At { .. } | buddycmd::Act::Every { .. }) => Some(End::Done(buddycmd::run(APP.get()?, &a))),
                _ => None,
            }
        }
        Wait::Pick(mut v) => {
            let labels: Vec<String> = v.iter().map(|x| plain(&x.0)).collect();
            Some(after(v.swap_remove(choice(&labels, text)?).1()))
        }
    }
}

/// What was said over his question is neither an answer nor for him, so he goes on waiting. Said with
/// his name, or an order he knows, it's something new ("Hey buddy, who made this video?").
fn stands(labels: &[String], text: &str, named: bool, order: bool) -> bool {
    !named && !order && choice(labels, text).is_none()
}

/// Which of the answers was that? "yes", "the second one", "two", or its name.
fn choice(labels: &[String], text: &str) -> Option<usize> {
    let t = plain(text);
    let w: Vec<&str> = t.split(' ').collect();
    if labels == ["yes", "no"] {
        // ("do not", and "please compress cv.pdf": a no, and an order of its own)
        if t.starts_with("do not") {
            return Some(1);
        }
        let soft = w.len() == 1 || ["ahead", "on", "do", "go", "so", "yes"].contains(&w[1]) || w.len() <= 5 && w.iter().any(|x| ["it", "that", "them", "this", "both", "all"].contains(x));
        if ["go", "do", "please"].contains(&w[0]) && !soft {
            return None;
        }
        return if ["yes", "yeah", "yep", "yup", "sure", "ok", "okay", "go", "do", "please", "confirm", "allow", "right", "correct", "definitely"].contains(&w[0]) {
            Some(0)
        } else if ["no", "nope", "nah", "dont", "stop", "cancel", "never", "deny", "leave"].contains(&w[0]) {
            Some(1)
        } else {
            None
        };
    }
    let said = |o: &&str| t == **o || t == format!("number {o}") || t == format!("option {o}");
    let i = (["first", "second", "third", "fourth", "fifth"].iter().position(|o| w.contains(o)))
        .or_else(|| ["one", "two", "three", "four", "five"].iter().position(|o| said(&o)))
        .or_else(|| ["1", "2", "3", "4", "5"].iter().position(|o| said(&o)))
        .or_else(|| labels.iter().position(|l| t.len() > 2 && (l.contains(&t) || t.contains(l.as_str()))))?;
    (i < labels.len()).then_some(i)
}

/// A button under his question was pressed.
fn pick(i: usize) {
    let w = WAITING.lock().unwrap().take();
    if let Some((_, Wait::Pick(mut v))) = w {
        if i < v.len() {
            // (a few steps may follow: not on the thread the window's messages come in on)
            let f = v.swap_remove(i).1;
            PENDING.fetch_add(1, Ordering::SeqCst);
            let gen = GEN.load(Ordering::SeqCst);
            std::thread::spawn(move || work(gen, || go_on(after(f()))));
        }
    }
}

thread_local! {
    /// The order came from your phone: what he asks goes there, not to a screen nobody's looking at.
    /// Some(None): nothing asked so far.
    static PHONE: std::cell::RefCell<Option<Option<(String, Wait)>>> = const { std::cell::RefCell::new(None) };
}
fn ask_away(q: &str, w: Wait) -> Option<Wait> {
    PHONE.with(|a| {
        let mut a = a.borrow_mut();
        if a.is_none() {
            return Some(w);
        }
        *a = Some(Some((q.to_string(), w)));
        None
    })
}
/// A step for your phone: done, or not, or a question with what each answer does.
/// What's being done now was asked from your phone.
pub(super) fn for_phone() -> bool {
    PHONE.with(|p| p.borrow().is_some())
}
pub(super) fn from_phone(d: Did) -> Did {
    away(Box::new(move || settle(d)))
}
fn away(f: Box<dyn FnOnce() -> End>) -> Did {
    let was = PHONE.replace(Some(None));
    let e = f();
    let asked = PHONE.replace(was).flatten();
    match (e, asked) {
        (End::Asked, Some((q, Wait::Pick(v)))) => Did::Choose(q, v.into_iter().map(|(n, f)| (n, Box::new(move || away(Box::new(move || after(f())))) as tasks::Act)).collect()),
        (End::Asked, Some((q, Wait::Fill(f)))) => Did::Fill(q, f),
        (End::Asked, Some((q, w))) => Did::Fill(q, Box::new(move |t| away(Box::new(move || reply(w, &t).unwrap_or_else(|| End::Huh("I didn't get that, so I left it.".into())))))),
        (End::Asked, None) => Did::Cant("I asked about that on the PC's screen.".into()),
        (End::Done(t), _) => Did::Done(t),
        (End::Huh(t), _) => Did::Cant(t),
        (End::Working, _) => Did::Done("On it: I'll say when it's done.".into()),
        (End::Off, _) => Did::Cant("Stopped.".into()),
        (End::NotMine | End::Later, _) => Did::Done(String::new()),
    }
}

// ------------------------------------------------------------------ for automations (auto.rs)

/// He knows this one for sure, without a model.
pub(super) fn known_order(o: &str) -> bool {
    quick_known(o) && !weak(o)
}
/// One saved step, done to its end. `more`: another one follows, so what it opens has to be there.
pub(super) fn one_step(s: &Step, more: bool) -> Did {
    let before = windows();
    match from_phone(tasks::run(s)) {
        Did::Done(t) if more => match arrives(s, &before) {
            Ok(()) => Did::Done(t),
            Err(e) => Did::Cant(e),
        },
        d => d,
    }
}
/// What this thread does from here on ends when you say "stop".
pub(super) fn stoppable() {
    MINE.set(Some(GEN.load(Ordering::SeqCst)));
}
/// He's on something you asked, or waiting for your answer.
pub(super) fn occupied() -> bool {
    PENDING.load(Ordering::SeqCst) > 0 || WAITING.lock().unwrap().as_ref().is_some_and(|w| w.0.elapsed() < Duration::from_secs(22))
}
pub(super) fn bubble(ev: &str, text: &str) {
    show(json!({ "ev": ev, "text": text }));
}
/// A question of his own, nothing you'd just said.
/// What came of something you did with the mouse (a button on his bubble): his question, or how it went.
pub fn shown(d: Did) {
    match d {
        Did::Choose(q, v) => put(&q, v, 120_000),
        Did::Done(t) | Did::Cant(t) | Did::Opened(t) => finished(&t),
        _ => {}
    }
}
pub(super) fn put(q: &str, v: Vec<(String, tasks::Act)>, ms: u64) {
    let v = v.into_iter().map(|(n, f)| (n, Box::new(move || then(settle(f()))) as Do)).collect();
    ask_ms(q, v, ms);
}
thread_local! {
    /// You said "now" to "now, or when…?": not asked again.
    static NOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// "When my call ends, unmute the sound": the card, before anything in it could be done at once.
fn for_later(h: &Heard, for_him: bool) -> Option<End> {
    if NOW.take() {
        return None;
    }
    let again = h.clone();
    let now = Box::new(move || {
        away(Box::new(move || {
            NOW.set(true);
            let e = answer(&again);
            NOW.set(false);
            if matches!(e, End::Later) {
                PENDING.fetch_add(1, Ordering::SeqCst); // (it counts for itself there)
                return End::Done(String::new());
            }
            e
        }))
    });
    let d = super::auto::hear(&h.text, false, now)?;
    // (talk near him: "when I get home I'll cook" isn't his to refuse)
    if !for_him && matches!(d, Did::Cant(_) | Did::Fill(..)) {
        return Some(End::NotMine);
    }
    show(json!({ "ev": "heard", "text": h.text }));
    Some(match d {
        // (more to read than "which one?")
        Did::Choose(q, v) => ask_ms(&q, v.into_iter().map(|(n, f)| (n, Box::new(move || then(settle(f()))) as Do)).collect(), 60_000),
        d => settle(d),
    })
}

/// Ask, with a button for each answer; saying it works too.
fn ask(q: &str, v: Vec<(String, Do)>) -> End {
    // (a task on the PC waits a minute for its answer: so does the question)
    let ms = if PERM.lock().unwrap().is_some() || by_hand() { 60_000 } else { 22_000 };
    ask_ms(q, v, ms)
}
fn ask_ms(q: &str, v: Vec<(String, Do)>, ms: u64) -> End {
    // (a whole form to check takes longer to read than "Print it?")
    let ms = ms.max(q.chars().count() as u64 * 250).min(180_000);
    let Some(Wait::Pick(v)) = ask_away(q, Wait::Pick(v)) else { return End::Asked };
    *QUESTION.lock().unwrap() = q.to_string();
    show(json!({ "ev": "ask", "text": q, "options": v.iter().map(|x| &x.0).collect::<Vec<_>>(), "ms": ms }));
    *WAITING.lock().unwrap() = Some((Instant::now(), Wait::Pick(v)));
    End::Asked
}
fn ask_for(q: &str, w: Wait) -> End {
    let Some(w) = ask_away(q, w) else { return End::Asked };
    *QUESTION.lock().unwrap() = q.to_string();
    show(if by_hand() { json!({ "ev": "ask", "text": q, "options": [], "typed": true, "ms": 60_000 }) } else { json!({ "ev": "ask", "text": q, "options": [] }) });
    *WAITING.lock().unwrap() = Some((Instant::now(), w));
    End::Asked
}

/// An order without its politeness: "Can you please open Chrome for me?" → "open Chrome".
pub fn bare(text: &str) -> String {
    const BEFORE: &[&str] = &[
        "please", "can you", "could you", "would you", "will you", "uh", "um", "so", "okay", "ok", "now", "just", "and", "and then", "then", "also", "i want you to", "i need you to", "i'd like you to",
        "i would like you to", "go ahead and", "yeah", "yes", "alright", "hey", "buddy", "quickly", "try to", "actually", "no",
    ];
    const AFTER: &[&str] = &["please", "for me", "buddy", "right now", "now", "thanks", "thank you"];
    let mut t = text.trim().trim_end_matches(['.', '!', '?', ',']).trim();
    // (`get`: the text can hold letters of more than one byte)
    'before: loop {
        for p in BEFORE {
            if t.get(..p.len()).is_some_and(|x| x.eq_ignore_ascii_case(p)) {
                let rest = &t[p.len()..];
                if rest.starts_with([' ', ',']) {
                    t = rest.trim_start_matches([' ', ',']);
                    continue 'before;
                }
            }
        }
        break;
    }
    for p in AFTER {
        if t.len() > p.len() + 1 && t.get(t.len() - p.len()..).is_some_and(|x| x.eq_ignore_ascii_case(p)) {
            let rest = &t[..t.len() - p.len()];
            if rest.ends_with([' ', ',']) {
                t = rest.trim_end_matches([' ', ',']);
            }
        }
    }
    t.to_string()
}

/// The politeness in front only: the end of what you dictate stays as it is.
fn bare_start(text: &str) -> String {
    let b = bare(&format!("{} §", text.trim().trim_end_matches('.')));
    b.trim_end_matches('§').trim().to_string()
}

/// "open the calculator" → "calculator".
pub fn opens(t: &str) -> Option<String> {
    let after = |t: &str, l: &[&str]| l.iter().find(|p| t.get(..p.len()).is_some_and(|x| x.eq_ignore_ascii_case(p))).map(|p| t[p.len()..].trim().to_string());
    let what = after(t.trim(), &["open up ", "open ", "launch ", "start up ", "start ", "run ", "bring up ", "go back to ", "switch back to ", "go to ", "switch to "])?;
    let what = after(&what, &["the ", "my ", "a ", "up "]).unwrap_or(what);
    // "the already opened Edge", "a new Chrome window": which one is another() and up_already()'s to see
    let mut what = what;
    while let Some(w) = after(&what, &["already ", "opened ", "open ", "existing ", "currently ", "current ", "running ", "new ", "another "]).filter(|w| !w.is_empty()) {
        what = w;
    }
    let low = what.to_ascii_lowercase();
    let what = [" app", " application", " browser", " program", " window"].iter().find(|e| low.ends_with(**e)).map_or(what.as_str(), |e| &what[..what.len() - e.len()]);
    (!what.is_empty() && what.split(' ').count() <= 4).then(|| what.to_string())
}

/// "open crop", "open not tap": the app whose name sounds like that.
const OFTEN: &[&str] = &["chrome", "notepad", "teams", "outlook", "excel", "word", "powerpoint", "spotify", "settings", "calculator", "brave", "edge", "firefox", "slack", "discord", "whatsapp", "paint", "terminal", "zoom", "vs code"];
fn sounds_like(what: &str) -> Option<String> {
    let s = sound(what);
    if s.len() < 3 {
        return None;
    }
    let near = |n: &str| {
        let d = sound(n);
        (d.len() >= 3 && d.as_bytes()[0] == s.as_bytes()[0]).then(|| apart(&s, &d)).filter(|x| *x * 3 <= d.len())
    };
    let best = |l: &mut dyn Iterator<Item = String>| l.filter_map(|n| near(&n).map(|d| (d, n))).min_by_key(|x| x.0).map(|x| x.1);
    best(&mut OFTEN.iter().map(|s| s.to_string())).or_else(|| best(&mut agent::start_apps().into_iter().map(|a| a.0)))
}
/// A word as its consonants, the ones that get mixed up written the same.
pub(super) fn sound(t: &str) -> String {
    let t = plain(t).replace(' ', "").replace("kn", "n").replace("ch", "k").replace("ph", "f").replace("ck", "k").replace("th", "t");
    let mut out = String::new();
    for c in t.chars() {
        let c = match c {
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'h' | 'w' => continue,
            'c' | 'q' | 'g' => 'k',
            'b' => 'p',
            'd' => 't',
            'z' => 's',
            'v' => 'f',
            c => c,
        };
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}
/// Letters to change to get from one to the other.
fn apart(a: &str, b: &str) -> usize {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 0..a.len() {
        let mut last = row[0];
        row[0] = i + 1;
        for j in 0..b.len() {
            let cur = row[j + 1];
            row[j + 1] = (last + usize::from(a[i] != b[j])).min(cur + 1).min(row[j] + 1);
            last = cur;
        }
    }
    row[b.len()]
}

/// All of it is said: nobody goes on after "mute" or "open Chrome" (ears.rs waits less then).
pub fn whole(text: &str) -> bool {
    let p = plain(text);
    if NEVER_MIND.contains(&p.as_str()) || goodbye(&p, true) || ["yes", "yeah", "yes please", "sure", "ok", "okay", "no"].contains(&p.as_str()) {
        return true;
    }
    let b = bare(text);
    !screen::dictation(&b) && !voicecmd::parse(&b, &voicecmd::ctx(None)).is_some_and(|a| voicecmd::is_fallback(&a) || matches!(a, voicecmd::Act::NoQuery { .. })) && known(&b)
}

fn quick_known(o: &str) -> bool {
    let o = bare(o);
    if ["reopen the window", "open the window again", "bring the window back", "reopen it", "show the window again"].contains(&plain(&o).as_str()) {
        return true;
    }
    known(&o) || opens(&o).is_some_and(|w| plain(&o).starts_with("open") || plain(&o).starts_with("launch") || app_called(&w).is_some())
}
/// The app, site or folder you mean, its name heard a little wrong or not.
fn app_called(what: &str) -> Option<(String, String)> {
    agent::resolve_open(what).or_else(|| sounds_like(what).and_then(|n| agent::resolve_open(&n)))
}

/// "Open Chrome and search YouTube for cats" is two orders; "search for salt and pepper" is one.
fn orders(text: &str) -> Vec<String> {
    // what you dictate is yours: its "and"s and full stops aren't new orders
    if screen::dictation(&bare_start(text)) {
        return vec![bare_start(text)];
    }
    let low = text.to_ascii_lowercase();
    for cut in [" and then type ", " and type ", " then type ", ". type ", " and write ", " and then write "] {
        if let Some(i) = low.find(cut) {
            let verb = cut.trim().rsplit(' ').next().unwrap_or("type");
            let first = orders(&text[..i]);
            if first.iter().all(|p| quick_known(p)) {
                return first.into_iter().chain([format!("{verb} {}", text[i + cut.len()..].trim())]).collect();
            }
        }
    }
    let mut flat = text.to_string();
    for s in [". ", "? ", "! ", ", and then ", " and then ", ", then ", " then ", ", and "] {
        flat = flat.replace(s, " and ");
    }
    let mut parts: Vec<String> = flat.split(" and ").map(bare).filter(|s| !s.is_empty()).collect();
    // "open Chrome and search YouTube for cats" is one thing to do, in one tab
    let mut i = 0;
    while i + 1 < parts.len() {
        let both = format!("{} and {}", parts[i], parts[i + 1]);
        if voicecmd::as_one(&both) {
            parts.splice(i..=i + 1, [both]);
        }
        i += 1;
    }
    if (2..=4).contains(&parts.len()) && parts.iter().all(|p| quick_known(p)) { parts } else { vec![bare(text)] }
}

/// Windows doesn't let an app that isn't in front put another one there: what he opens for you can
/// come up behind what you're looking at, and look like nothing happened. So once it's up, it's
/// brought forward. `before`: the windows there already were.
fn forward(before: Vec<isize>, what: String) {
    std::thread::spawn(move || {
        let t = Instant::now();
        let first = crate::win::foreground_hwnd();
        while t.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(200));
            // you went on to something else, or it's in front already
            if control::remote_in_front() || crate::win::foreground_hwnd() != first {
                return;
            }
            let ws = control::app_windows();
            let new = ws.iter().find(|w| !w.remote && !before.contains(&w.hwnd));
            // no window of its own: it was open already (a new tab, an app that keeps one window)
            let old = || ws.iter().find(|w| !w.remote && is_it(&what, &w.app, &w.exe)).filter(|_| t.elapsed() > Duration::from_millis(1400));
            if let Some(w) = new.or_else(old) {
                if w.hwnd != first {
                    control::focus(w.hwnd);
                }
                return;
            }
        }
    });
}
/// Is this window the thing that was opened? "": the web, so any browser.
pub(super) fn is_it(what: &str, app: &str, exe: &str) -> bool {
    let exe = plain(exe.trim_end_matches(".exe"));
    if what.is_empty() {
        return ["chrome", "msedge", "brave", "firefox", "opera", "vivaldi", "arc"].contains(&exe.as_str());
    }
    let (what, app) = (plain(what), plain(app));
    !app.is_empty() && (what == app || what.contains(&app) || app.contains(&what) || what == exe)
}
/// "Open a new Chrome window": one more, even if it's open.
pub(super) fn another(o: &str) -> bool {
    plain(o).split(' ').any(|x| ["new", "another", "second"].contains(&x))
}
/// An app that has a window already: that one comes up instead of another. None: it hasn't (or it's
/// a web page, or what's open is a remote desktop).
pub(super) fn up_already(label: &str, target: &str) -> Option<Result<String, String>> {
    if target.starts_with("http") {
        return None;
    }
    let h = control::app_windows().iter().find(|w| !w.remote && is_it(label, &w.app, &w.exe))?.hwnd;
    // (never a second one just because Windows won't let this one come forward)
    Some(if control::focus(h) || crate::win::foreground_hwnd() == h { Ok(format!("Here's {label}.")) } else { Err(format!("{label} is open already, but I couldn't bring it to the front.")) })
}
fn windows() -> Vec<isize> {
    control::app_windows().iter().map(|w| w.hwnd).collect()
}

fn doing(o: &str) {
    show(json!({ "ev": "doing", "text": o }));
}

/// The window he last put away for you: "reopen the window" means that one.
static AWAY: Mutex<Option<(Instant, Vec<isize>, String)>> = Mutex::new(None);
fn went_away(c: &Cmd) {
    if let Cmd::Win { op: control::WinOp::Minimize | control::WinOp::Close, hwnds, label } = c {
        *AWAY.lock().unwrap() = Some((Instant::now(), hwnds.clone(), label.clone()));
    }
}
fn back_again(o: &str) -> Option<End> {
    let p = plain(o);
    let w: Vec<&str> = p.split(' ').filter(|x| !["the", "that", "this", "my", "last", "just", "please", "up", "a"].contains(x)).collect();
    let yes = matches!(w[..], ["reopen" | "unminimize" | "restore"] | ["reopen" | "unminimize" | "restore", "window" | "it" | "app" | "one"] | ["open" | "bring" | "show" | "get" | "put" | "take" | "maximize", "window" | "it" | "app" | "one", "again" | "back"] | ["open" | "bring" | "show" | "get", "back", "window" | "it" | "app"])
        || ["bring that back", "open that again", "show that again", "open this again"].contains(&p.as_str());
    if !yes {
        return None;
    }
    let (_, hwnds, label) = AWAY.lock().unwrap().clone().filter(|a| a.0.elapsed() < Duration::from_secs(900))?;
    let there: Vec<isize> = windows().into_iter().filter(|h| hwnds.contains(h)).collect();
    if there.is_empty() {
        // it was closed: the app again
        return quick(&format!("open {label}"));
    }
    let ok = there.iter().rev().all(|h| control::focus(*h));
    Some(if ok { End::Done(format!("Here's {label} again.")) } else { End::Huh(format!("{label} wouldn't come back up.")) })
}

/// He goes there and points. (the words are on the sign at the spot, not in his bubble)
fn point_at(h: isize, r: point::Rect, t: &str) -> End {
    log("voice: pointing");
    point::go(h, r, t, show);
    End::Done(String::new())
}

/// "search on claude": what to click, and which of these open windows it's in, when you named an app.
fn click_in(name: &str, ws: &[control::AppWin]) -> Option<(String, usize)> {
    let (i, n) = [" on ", " in "].iter().filter_map(|x| name.rfind(x).map(|i| (i, x.len()))).max()?;
    let (what, at) = (name[..i].trim(), plain(&name[i + n..]));
    let at = at.strip_prefix("the ").unwrap_or(&at);
    let at = [" app", " window"].iter().find_map(|e| at.strip_suffix(e)).unwrap_or(at);
    if what.is_empty() || at.len() < 3 {
        return None;
    }
    let short = at.replace(' ', "");
    ws.iter()
        .position(|w| {
            let (app, exe) = (plain(&w.app), w.exe.to_lowercase());
            !w.remote && !exe.starts_with("deskbud") && (format!(" {app} ").contains(&format!(" {at} ")) || exe.trim_end_matches(".exe") == at || agent::shortens(&short, &app))
        })
        .map(|k| (what.to_string(), k))
}
/// A click in an app that isn't in front: that one comes up first. None: it's about what's in front.
fn click_there(name: &str, f: &screen::Front) -> Option<End> {
    let ws = control::app_windows();
    let (what, k) = click_in(name, &ws)?;
    let w = &ws[k];
    // (a button may be called exactly that: "Open in VS Code")
    if w.hwnd == f.hwnd || !f.remote && super::doer::ui::named(f.hwnd, name).is_some() {
        return None;
    }
    log(&format!("voice: {} comes up first", w.app));
    let up = control::focus(w.hwnd).then(|| {
        std::thread::sleep(Duration::from_millis(450));
        screen::front().filter(|n| n.hwnd == w.hwnd && n.exact)
    });
    let Some(there) = up.flatten() else {
        return Some(End::Huh(format!("I couldn't bring {} to the front, so I clicked nothing.", w.app)));
    };
    let a = screen::parse(&format!("click {what}"), &there).unwrap_or(screen::Act::Click(what));
    Some(on_screen(&a, &there, false))
}

/// "Click save and close": a button in front of you is called exactly that.
fn one_button(o: &str) -> bool {
    let name = o.trim().split_once(' ').map_or("", |x| x.1).trim_end_matches(['.', '!', '?']);
    screen::front().is_some_and(|f| f.remote || super::doer::ui::named(f.hwnd, name).is_some())
}
/// "Click garlic, then onions and carrots", and each is a button in front of you: one order for each.
fn each_a_button(o: &str) -> Option<Vec<String>> {
    let v = super::orders::click_names(o);
    let f = screen::front().filter(|f| !f.remote)?;
    (v.len() >= 2 && v.iter().all(|n| super::doer::ui::named(f.hwnd, n).is_some())).then(|| v.iter().map(|n| format!("click {n}")).collect())
}
/// The ones that need no thinking. None: not one of those.
fn quick(o: &str) -> Option<End> {
    if let Some(end) = back_again(o) {
        return Some(end);
    }
    // what's in front of you comes first: "this", "here" and "it" are there
    if let Some(f) = screen::front() {
        // his own window, the desktop or a menu has the keyboard: never close what's behind it
        let p = plain(o);
        if !f.exact && ["close", "exit", "quit"].iter().any(|v| p.starts_with(v)) && ["this", "it", "that", "window", "app", "tab"].iter().any(|w| p.ends_with(w)) && p.split(' ').count() <= 4 {
            return Some(End::Huh("I'm not sure which window you mean. Click on it, then tell me to close it.".into()));
        }
        if let Some(a) = screen::parse(o, &f) {
            if matches!(a, screen::Act::Reword { .. }) {
                return None; // the model's, in its own line: think()
            }
            doing(o);
            if let screen::Act::Click(name) = &a {
                if let Some(end) = click_there(name, &f) {
                    return Some(end);
                }
            }
            return Some(on_screen(&a, &f, false));
        }
        if let Some(end) = closing(o, &f) {
            doing(o);
            return Some(end);
        }
    }
    if let Some(a) = point::parse(o) {
        let f = screen::front();
        match point::find(&a, f.as_ref()) {
            point::Found::At(h, r, t) => return Some(point_at(h, r, &t)),
            point::Found::Say(t) => return Some(End::Done(t)),
            point::Found::Cant(t) => return Some(End::Huh(t)),
            // (the model's, in its own line: think())
            point::Found::Unsure if super::aicfg::has(super::aicfg::Feature::Phone) => return None,
            point::Found::Unsure => return Some(End::Huh(format!("I can't see that in {}.", f.map(|f| f.app).unwrap_or("this window".into())))),
            point::Found::No => {}
        }
    }
    if let Some(a) = glance(o) {
        return Some(End::Done(a));
    }
    if let Some(l) = super::look::lists(o) {
        return Some(super::look::listed(l).map_or_else(End::Huh, End::Done));
    }
    if let Some(a) = buddycmd::parse(o) {
        if let buddycmd::Act::Say(t) = &a {
            return Some(End::Done(t.to_string()));
        }
        let app = APP.get()?;
        if let buddycmd::Act::When { what } = &a {
            return Some(ask_for(&buddycmd::run(app, &a), Wait::When(what.clone())));
        }
        doing(o);
        return Some(End::Done(buddycmd::run(app, &a)));
    }
    let question = agent::is_question(o);
    let web = voicecmd::parse(o, &voicecmd::ctx(None));
    if let Some(a) = web.as_ref().filter(|a| !voicecmd::is_fallback(a)) {
        doing(o);
        return Some(web_do(a));
    }
    match control::plan(o) {
        // a question only ever looks something up
        Some(Outcome::Run(c)) if { went_away(&c); !question } || matches!(c, Cmd::Info(_) | Cmd::Settings { .. } | Cmd::Folder { .. }) => {
            doing(o);
            return Some(End::Done(c.run()));
        }
        // closing a window asks about unsaved work by itself: you said close, so it closes
        Some(Outcome::Confirm(c @ Cmd::Win { .. })) if !question => {
            doing(o);
            went_away(&c);
            let t = c.run();
            return Some(End::Done(if t.contains("Send “") { "It's asking whether to save first.".into() } else { t }));
        }
        Some(Outcome::Confirm(c)) if !question => return Some(ask(&format!("{}?", c.label()), vec![("Yes".into(), Box::new(move || c.run())), ("No".into(), Box::new(|| "OK, I left it.".into()))])),
        Some(Outcome::Choose(q, cs)) if !question => return Some(ask(&q, cs.into_iter().take(5).map(|c| (c.label(), Box::new(move || c.run()) as Do)).collect())),
        Some(Outcome::Say(t)) if !t.starts_with("I can't") => return Some(End::Done(t)),
        _ => {}
    }
    if let Some(w) = opens(o) {
        let Some((label, target)) = app_called(&w) else {
            // "start the report", "go to the part about…": not an app at all
            return if plain(o).starts_with("open") || plain(o).starts_with("launch") { Some(End::Huh(format!("I can't find “{w}” on this PC."))) } else { None };
        };
        doing(o);
        // open already: that one comes up, not another
        if let Some(up) = (!another(o)).then(|| up_already(&label, &target)).flatten() {
            voicecmd::note_opened(&label);
            return Some(match up {
                Ok(t) => End::Done(t),
                Err(t) => End::Huh(t),
            });
        }
        let before = windows();
        if !crate::win::shell_open(&target) {
            return Some(End::Huh(format!("{label} didn't open.")));
        }
        voicecmd::note_opened(&label);
        // "open Notepad and type…": the next order is for it, so it has to be up first
        if MORE.load(Ordering::SeqCst) {
            if screen::arrived(&before, &label).is_none() {
                return Some(End::Huh(format!("{label} didn't come to the front, so I left the rest.")));
            }
        } else {
            forward(before, label.clone());
        }
        return Some(End::Done(format!("Opening {label}.")));
    }
    if edit::about_text(o) {
        return Some(End::Huh("I didn't catch that edit. Try “clear all the text”, “delete the last sentence” or “change this word to that”.".into()));
    }
    // "who wrote Dune": the web knows better than a small model does
    let a = web?;
    doing(o);
    Some(web_do(&a))
}

/// Bigger, smaller or back to normal in an app that isn't a browser: by its own button, else by keys where
/// those are sure to mean that, else he asks about the button that looks right (in any language).
fn zoom_here(k: voicecmd::Key) -> Option<End> {
    use voicecmd::Key::*;
    let f = screen::front().filter(|f| !f.remote && !f.browser())?;
    let (names, want, say): (&[&str], _, _) = match k {
        ZoomIn => (&["zoom in", "increase zoom", "increase zoom level", "zoom +"], "button that zooms in", "Zooming in."),
        ZoomOut => (&["zoom out", "decrease zoom", "decrease zoom level", "zoom -"], "button that zooms out", "Zooming out."),
        ZoomReset => (&["reset zoom", "actual size", "zoom to 100%", "zoom to 100", "100%"], "button that resets the zoom", "Back to normal size."),
        _ => return None,
    };
    if super::doer::ui::press_called(f.hwnd, names).is_some() {
        log("voice: zoomed by the app's own button");
        return Some(End::Done(say.into()));
    }
    if voicecmd::zooms_by_keys(&f.exe) {
        return None;
    }
    Some(match point::nearest(&f, want) {
        _ if called_off() => End::Off,
        Some(name) => {
            let n = name.clone();
            ask(&format!("Click “{name}”?"), vec![("Yes".into(), Box::new(move || then(on_screen(&screen::Act::Click(n), &f, true)))), ("No".into(), Box::new(|| "OK, I left it.".into()))])
        }
        None => End::Huh(format!("I can't find a zoom button in {}.", if f.app.is_empty() { "this window" } else { &f.app })),
    })
}

/// voicecmd.rs's work, and the page it opened in front.
fn web_do(a: &voicecmd::Act) -> End {
    use voicecmd::Act::*;
    if let Key(k) = a {
        if let Some(e) = Some(*k).filter(|k| voicecmd::zoom(*k)).and_then(zoom_here) {
            return e;
        }
    }
    let page = matches!(a, Search { .. } | Play { .. } | NoQuery { .. } | Site { .. } | Address { .. } | Browser | Route(_) | Web(_));
    let before = if page { windows() } else { Vec::new() };
    let d = voicecmd::run(a);
    if page && !matches!(d, voicecmd::Did::Cant(_)) {
        let was = screen::front().map(|f| (f.hwnd, f.title));
        forward(before, String::new());
        // "…and play the first one": on the page that's coming, not the one that was there
        if MORE.load(Ordering::SeqCst) {
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(9) {
                std::thread::sleep(Duration::from_millis(250));
                let now = screen::front().filter(|f| f.exact && f.browser());
                if now.is_some_and(|f| { let l = f.title.to_lowercase(); Some((f.hwnd, f.title)) != was && !l.starts_with("new tab") && !l.starts_with("untitled") }) {
                    std::thread::sleep(Duration::from_millis(900));
                    break;
                }
            }
        }
    }
    did(d)
}

/// Another order comes right after this one.
static MORE: AtomicBool = AtomicBool::new(false);

/// He's told you that he goes on typing.
static KEPT: AtomicBool = AtomicBool::new(false);

/// screen.rs's work, and what came of it.
fn on_screen(a: &screen::Act, f: &screen::Front, sure: bool) -> End {
    match screen::run(a, f, sure) {
        screen::Did::Done(t) => {
            // once in a conversation: "type" isn't needed again
            let more = matches!(a, screen::Act::Write { send: false, .. }) && !for_phone() && screen::dictating() && !KEPT.swap(true, Ordering::SeqCst);
            End::Done(if more { format!("{t} Keep talking and I'll keep typing.") } else { t })
        }
        screen::Did::Cant(t) => End::Huh(t),
        screen::Did::What(l) => ask_for("What should I type?", Wait::Words(l)),
        screen::Did::Sure(q, a) => {
            let f = f.clone();
            ask(&q, vec![
                ("Yes".into(), Box::new(move || match screen::run(&a, &f, true) {
                    screen::Did::Done(t) | screen::Did::Cant(t) => t,
                    _ => String::new(),
                })),
                ("No".into(), Box::new(|| "OK, I left it.".into())),
            ])
        }
    }
}

/// "Close this", "close YouTube". In a browser that's the tab, not the window with all the others.
fn closing(o: &str, f: &screen::Front) -> Option<End> {
    let p = plain(o);
    let what = ["close ", "exit ", "quit ", "shut "].iter().find_map(|v| p.strip_prefix(v))?;
    let what = ["the ", "my "].iter().find_map(|v| what.strip_prefix(v)).unwrap_or(what);
    // "the Gmail tab in Brave"
    let what = what.split_once(" tab ").filter(|x| x.1.starts_with("in ") || x.1.starts_with("on ")).map_or(what, |x| x.0);
    let what = what.trim_end_matches(" tab").trim_end_matches(" page").trim_end_matches(" website");
    let tab = p.split(' ').any(|w| w == "tab");
    // "close this tab" in Notepad or VS Code
    let tabs = p.ends_with(" tab") && ["notepad", "code", "cursor"].contains(&f.exe.as_str());
    // ("wallpaper" isn't "all")
    if what.split(' ').any(|w| ["window", "windows", "all"].contains(&w)) {
        return None;
    }
    let this = ["this", "it", "that", "this one", "that one", "this video", "video", "tab", "current", "the current"].contains(&what);
    // "that sound booster tab": the one called that
    let what = if this { what } else { ["this ", "that ", "current "].iter().find_map(|v| what.strip_prefix(v)).unwrap_or(what) };
    // the browser by its own name is the browser
    let named = !is_it(what, &f.app, &f.exe) && format!(" {} ", plain(&f.title)).contains(&format!(" {what} ")) && what.len() > 2 && what != "browser";
    if (f.browser() || tabs) && (this || named) {
        return Some(on_screen(&screen::Act::CloseTab, f, false));
    }
    // you said a tab: whatever happens from here, a whole window never closes for it
    let no_tab = |t: String| if tab { Some(End::Huh(t)) } else { None };
    // "close the Brave tab": the one that's open in Brave
    if tab && !this && f.browser() && is_it(what, &f.app, &f.exe) {
        return Some(on_screen(&screen::Act::CloseTab, f, false));
    }
    // another tab, or a browser behind this window: never the whole browser because one of its tabs
    // is called that (it nearly closed Brave for "close Gmail", 2026-12-17)
    let ws = control::app_windows();
    if this || what.len() < 3 || what == "browser" || ws.iter().any(|w| is_it(what, &w.app, &w.exe)) {
        let browser = ws.iter().find(|w| tab && !this && !w.remote && !w.minimized && is_it("", &w.app, &w.exe) && (what == "browser" || is_it(what, &w.app, &w.exe)));
        let up = browser.filter(|w| control::focus(w.hwnd)).and_then(|w| {
            std::thread::sleep(Duration::from_millis(350));
            screen::front().filter(|f| f.hwnd == w.hwnd && f.browser())
        });
        return match up {
            Some(f) => Some(on_screen(&screen::Act::CloseTab, &f, false)),
            None => no_tab("I'm not sure which tab you mean, so I closed nothing. Tell me a word from its title.".into()),
        };
    }
    let bs: Vec<(isize, String)> = ws.iter().filter(|w| !w.remote && is_it("", &w.app, &w.exe)).map(|w| (w.hwnd, w.app.clone())).collect();
    if bs.is_empty() {
        return no_tab("There's no browser open, so there's no tab to close.".into());
    }
    let has = |t: &str| format!(" {} ", plain(t)).contains(&format!(" {what} "));
    // a window of something else is called that: control.rs's
    if !tab && ws.iter().any(|w| !bs.iter().any(|b| b.0 == w.hwnd) && has(&w.title)) {
        return None;
    }
    let h = match super::doer::ui::pick_tab(&bs, what) {
        Ok((h, _)) => h,
        Err(e) if e.contains("tabs have") => return Some(End::Huh(format!("There's more than one {what} tab, so I closed nothing. Go to the one you mean and say “close this tab”."))),
        // (the browser it's in isn't what you asked to close)
        Err(_) if ws.iter().any(|w| bs.iter().any(|b| b.0 == w.hwnd) && has(&w.title)) => return Some(End::Huh(format!("I couldn't get to the {what} tab, so I closed nothing."))),
        Err(_) => return no_tab(format!("I can't see a {what} tab, so I closed nothing.")),
    };
    control::focus(h);
    std::thread::sleep(Duration::from_millis(350));
    match screen::front().filter(|f| f.hwnd == h && f.browser() && has(&f.title)) {
        Some(f) => Some(on_screen(&screen::Act::CloseTab, &f, false)),
        None => Some(End::Huh(format!("I couldn't get to the {what} tab, so I closed nothing."))),
    }
}

fn did(d: voicecmd::Did) -> End {
    match d {
        voicecmd::Did::Done(t) => End::Done(t),
        voicecmd::Did::Cant(t) => End::Huh(t),
        voicecmd::Did::Ask { say, then } => ask_for(&say, Wait::Query(then)),
    }
}

/// What you'd ask a watch: the battery, the time, the day.
fn glance(o: &str) -> Option<String> {
    let t = plain(o);
    let w: Vec<&str> = t.split(' ').collect();
    let any = |l: &[&str]| l.iter().any(|x| w.contains(x));
    if w.len() > 8 {
        return None;
    }
    if let Some(t) = super::goals::asked_sum(o).or_else(|| super::goals::asked_open(o)) {
        return Some(t);
    }
    if any(&["battery"]) && !any(&["settings", "when", "if", "search", "remind", "saver", "buy", "for"]) {
        return Some(agent::battery_line());
    }
    let asks = t.starts_with("what") || t.starts_with("tell me") || t.starts_with("do you know") || ["time", "the time", "date", "the date"].contains(&t.as_str());
    if !asks || !any(&["time", "day", "date"]) || any(&["meeting", "left", "next", "holiday", "in", "zone", "timer", "birthday", "movie", "does", "my"]) {
        return None;
    }
    let n = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    if any(&["time"]) {
        return Some(format!("It's {}:{:02} {}.", (n.wHour + 11) % 12 + 1, n.wMinute, if n.wHour < 12 { "AM" } else { "PM" }));
    }
    let d = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][n.wDayOfWeek as usize % 7];
    let m = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][(n.wMonth as usize).clamp(1, 12) - 1];
    Some(format!("It's {d}, {} {m}.", n.wDay))
}

// ------------------------------------------------------------------ the model on this PC

/// "Rephrase this and send it": the model writes it, and what comes after waits for that. None:
/// "explain this", and nothing is selected to explain.
fn reword(parts: &[String]) -> Option<End> {
    let mut said: Vec<String> = Vec::new();
    for (i, o) in parts.iter().enumerate() {
        if called_off() {
            return Some(End::Off);
        }
        MORE.store(i + 1 < parts.len(), Ordering::SeqCst);
        let end = if screen::rewords(o) {
            let Some(f) = screen::front() else { return Some(End::Huh("There's no window in front to do that in.".into())) };
            let a = screen::parse(o, &f)?;
            match on_screen(&a, &f, false) {
                End::Huh(t) if t == screen::NONE_SELECTED && screen::tells(o) && i == 0 => return None,
                e => e,
            }
        } else {
            quick(o).unwrap_or_else(|| End::Huh(format!("I didn't get “{o}”, so I left that.")))
        };
        match end {
            End::Done(t) => said.push(t),
            End::Huh(t) => {
                said.push(t);
                return Some(End::Huh(join(&said)));
            }
            other => return Some(other),
        }
    }
    Some(End::Done(join(&said)))
}

/// Anything else: the model works out what you want (agent.rs).
fn think(text: &str, unsure: bool) -> End {
    let parts = orders(text);
    if parts.first().is_some_and(|o| screen::rewords(o)) {
        let end = reword(&parts);
        REWORDING.store(false, Ordering::SeqCst);
        if let Some(end) = end {
            return end;
        }
        if !super::aicfg::has(super::aicfg::Feature::Phone) {
            return End::Huh(screen::NONE_SELECTED.into());
        }
    }
    if !super::aicfg::has(super::aicfg::Feature::Phone) {
        return lost(text, &format!("I heard “{text}”, but I don't know how to do that yet."));
    }
    // (you want to be told how: not one of your files opened because it's called that)
    if by_hand() && unsure && super::mind::how_to(text) {
        let q = format!("search google for {}", text.trim_end_matches(['.', '?', '!']));
        return ask("I'm not sure how. Shall I look it up on the web?", vec![
            ("Yes".into(), Box::new(move || then(quick(&q).unwrap_or_else(|| End::Huh("The browser didn't open.".into()))))),
            ("No".into(), Box::new(|| "OK, I left it.".into())),
        ]);
    }
    // about what you're looking at: the one that can look at it. ("It's too loud in here" isn't:
    // the model here tells which, in about a second)
    if !agent::quick_to_sort() && screen::points(text) && !agent::is_question(text) {
        let go = {
            let text = text.to_string();
            move || {
                super::doer::run_here(&text);
                Voiced::Working
            }
        };
        return came(if unsure { Voiced::Check(agent::heard_as(text, "Shall I do that?"), Box::new(go)) } else { go() }, text);
    }
    if let Some(a) = point::parse(text).filter(|_| point::claims(text)) {
        let Some(f) = screen::front() else { return End::Huh("There's no window in front to look in.".into()) };
        return match point::by_model(&a, &f) {
            Ok((r, t)) if !called_off() => point_at(f.hwnd, r, &t),
            Ok(_) => End::Off,
            Err(t) => End::Huh(t),
        };
    }
    came(agent::by_voice(text, unsure), text)
}
/// "Open Zebra parade plan.txt?" for "sort out that thing": a file with nothing of what you typed in its name.
fn out_of_nowhere(q: &str, text: &str) -> bool {
    let Some(name) = q.rsplit("”. ").next().and_then(|q| q.strip_prefix("Open ")).and_then(|q| q.strip_suffix('?')) else { return false };
    let Some((name, ext)) = name.rsplit_once('.').filter(|x| (2..=5).contains(&x.1.chars().count()) && !x.1.contains(' ')) else { return false };
    let (name, text) = (plain(name), plain(text));
    let end = |w: &str| w.trim_end_matches('s').to_string();
    !text.split(' ').filter(|w| w.chars().count() > 2 || w.chars().all(|c| c.is_ascii_digit())).any(|w| name.contains(&end(w)) || end(w) == ext.to_lowercase() && looks_for(&text))
}
/// A reply that gives you nothing: your own words back ("Did you mean “clean this up a bit”?"), a question
/// with nothing in it ("What should I do?"), or the music when you said nothing about sound.
fn says_nothing(reply: &str, text: &str) -> bool {
    let q = reply.split_once("”. ").map_or(reply, |x| x.1).trim();
    if !q.ends_with('?') {
        return false;
    }
    let (said, asks) = (plain(text), plain(q));
    let has = |t: &str, any: &[&str]| t.split(' ').any(|w| any.contains(&w));
    if q.split_once('“').and_then(|x| x.1.split_once('”')).is_some_and(|x| plain(x.0) == said) {
        return true;
    }
    const NOTHING: [&str; 38] = ["what", "should", "i", "do", "would", "you", "like", "me", "to", "can", "could", "tell", "a", "bit", "more", "about", "it", "that", "this", "with", "want", "need", "is", "the", "how", "help", "please", "mean", "exactly", "for", "your", "task", "be", "done", "did", "in", "sure", "which"];
    if asks.split(' ').all(|w| NOTHING.contains(&w)) {
        return true;
    }
    const SOUND: [&str; 34] = ["play", "playing", "pause", "resume", "music", "song", "songs", "track", "tune", "video", "movie", "podcast", "sound", "sounds", "audio", "volume", "loud", "louder", "quiet", "quieter", "noise", "noisy", "silence", "mute", "unmute", "skip", "next", "previous", "back", "hear", "listen", "shut", "spotify", "youtube"];
    ["play or pause what", "skip to the next track", "go back a track", "mute or unmute the sound", "turn the volume"].iter().any(|m| asks.starts_with(m)) && !has(&said, &SOUND)
}
/// "Which one should I open?" over files that have nothing to do with what you typed, when it wasn't a file you wanted.
fn wrong_files<'a>(mut names: impl Iterator<Item = &'a str>, text: &str) -> bool {
    !looks_for(&plain(text)) && names.all(|n| out_of_nowhere(&format!("Open {n}?"), text))
}
/// What the model made of it.
fn came(v: Voiced, text: &str) -> End {
    match v {
        Voiced::Say(t) if by_hand() && says_nothing(&t, text) => lost(text, ""),
        Voiced::Check(q, _) if by_hand() && says_nothing(&q, text) => lost(text, ""),
        Voiced::Pick(q, v) if by_hand() && q.starts_with("Which one should I open") && wrong_files(v.iter().map(|x| x.0.as_str()), text) => lost(text, ""),
        // his own words back: it doesn't know. The web does
        Voiced::Say(t) if plain(&t) == plain(text) => {
            let web = voicecmd::parse(text, &voicecmd::ctx(None)).filter(|_| agent::is_question(text));
            web.map_or_else(|| lost(text, &format!("I heard “{text}”, but I couldn't work out what to do with it.")), |a| web_do(&a))
        }
        Voiced::Say(t) => {
            ASKED.store(t.trim_end().ends_with('?'), Ordering::SeqCst);
            End::Done(t)
        }
        Voiced::Cant(t) if t == agent::LOST => lost(text, &t),
        Voiced::Cant(t) => End::Huh(t),
        Voiced::Pick(q, v) => ask(&q, v),
        // typed, "Shall I do that?" asks nothing: he doesn't know what "that" is
        Voiced::Check(q, _) if by_hand() && (q.ends_with("Shall I do that?") || out_of_nowhere(&q, text)) => lost(text, ""),
        Voiced::Check(q, yes) => {
            // (what you typed is right there: only what's heard is said back)
            let q = if by_hand() { q.split_once("”. ").map_or(q.clone(), |x| x.1.to_string()) } else { q };
            let text = text.to_string();
            ask(&q, vec![("Yes".into(), Box::new(move || then(came(yes(), &text)))), ("No".into(), Box::new(|| "OK, I left it.".into()))])
        }
        Voiced::Working => End::Working,
        Voiced::Again(o) => quick(&o).unwrap_or_else(|| lost(text, &format!("I heard “{text}”, but I couldn't work out how to do it."))),
    }
}

/// The doer, working on something asked by voice (doer.rs): a step, a question, the end.
pub fn step(what: &str) {
    show(json!({ "ev": "doing", "text": what, "step": true }));
}
pub fn allow(id: u64, q: &str) {
    *PERM.lock().unwrap() = Some(id);
    ask(q, vec![("Yes".into(), Box::new(move || super::doer::answer(id, true))), ("No".into(), Box::new(move || super::doer::answer(id, false)))]);
    again(40);
}
/// The doer's question that's waiting for a yes.
static PERM: Mutex<Option<u64>> = Mutex::new(None);
/// It won't get an answer any more: that's a no, or the doer would wait on it for ten minutes.
fn refuse() {
    if let Some(id) = PERM.lock().unwrap().take() {
        super::doer::answer(id, false);
    }
}
/// (it still counts as busy while it's saying this)
pub fn finished(t: &str) {
    agent::keep_words(&format!("  the bigger model: {t}"));
    *PERM.lock().unwrap() = None;
    show(json!({ "ev": "done", "text": t }));
    if PENDING.load(Ordering::SeqCst) == 0 {
        again(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With "Hey buddy" off, Mind can answer about a file: it only goes when he stops listening.
    #[test]
    fn mind_is_left_alone_while_voice_is_off() {
        use std::os::windows::process::CommandExt;
        let c = Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap();
        super::super::mind::stand_in(Some(c));
        stop();
        assert!(super::super::mind::stand_in(None), "stopped while he wasn't listening");
        READY.store(true, Ordering::SeqCst);
        stop();
        assert!(!super::super::mind::stand_in(None), "kept after he stopped listening");
    }

    #[test]
    fn a_click_in_the_app_you_named() {
        let w = |app: &str, exe: &str, remote| control::AppWin { hwnd: 1, pid: 1, exe: exe.into(), app: app.into(), title: String::new(), minimized: false, remote };
        let ws = [w("Brave", "brave.exe", false), w("Claude", "claude.exe", false), w("Visual Studio Code", "Code.exe", false), w("Omnissa Horizon Client", "horizon-client.exe", true)];
        let at = |t: &str| click_in(t, &ws);
        assert_eq!(at("search on claude"), Some(("search".into(), 1)));
        assert_eq!(at("New chat in the Claude app"), Some(("New chat".into(), 1)));
        assert_eq!(at("run in vs code"), Some(("run".into(), 2)));
        for t in ["search", "sign in", "log in with google", "save on photoshop", "ok on horizon", " on claude", ""] {
            assert_eq!(at(t), None, "{t}");
        }
    }

    /// None of the quick ways, tried before Deskbud Mind, takes a "don't" or an "except" for the order in it.
    #[test]
    fn a_dont_isnt_a_do() {
        for t in ["don't close teams", "do not close teams", "dont close this tab", "never delete that file", "don't send it", "please don't mute it", "close everything except notepad", "close all windows but keep notepad open", "minimize everything except the browser", "don't lock the pc", "don't turn off the wifi", "do not mute", "don't open chrome", "don't call mum"] {
            assert!(!orders(t).iter().any(|p| quick_known(p)) && !control::claims(t) && voicecmd::parse(t, &voicecmd::ctx(None)).is_none(), "{t}");
        }
        assert!(matches!(control::plan("do not restart"), Some(control::Outcome::Run(control::Cmd::CancelShutdown))));
        assert!(control::claims("turn on do not disturb") == control::claims("turn off do not disturb"));
    }

    #[test]
    fn a_file_out_of_nowhere_isnt_offered() {
        assert!(out_of_nowhere("I heard “sort out that thing for me”. Open Zebra parade plan.txt?", "sort out that thing for me"));
        assert!(!out_of_nowhere("Open Zebra parade plan.txt?", "where's my parade thing") && !out_of_nowhere("Open Scan 12.pdf?", "get me the pdfs") && !out_of_nowhere("Open Notepad?", "that writing app") && !out_of_nowhere("Play jazz?", "some music"));
        crate::odd::each("out_of_nowhere", &|t: &str| { let _ = out_of_nowhere(&format!("Open {t}.txt?"), t); });
    }

    #[test]
    fn politeness_isnt_part_of_the_order() {
        assert_eq!(bare("Can you please open Chrome for me?"), "open Chrome");
        assert_eq!(bare("Um, mute, please."), "mute");
        assert_eq!(bare("Okay, now search YouTube."), "search YouTube");
        assert_eq!(bare("notepad"), "notepad");
        assert_eq!(bare("é"), "é");
        assert_eq!(opens("Open the calculator app").as_deref(), Some("calculator"));
        assert_eq!(opens("opened it"), None);
        for t in ["open the already opened brave", "open brave", "open a new brave window", "open the existing brave browser", "open another brave"] {
            assert_eq!(opens(t).as_deref(), Some("brave"), "{t}");
        }
        assert!(another("Open a new Brave window") && !another("open the already opened Brave"));
        assert!(is_it("Brave", "Brave Browser", "brave.exe") && is_it("Microsoft Edge", "Microsoft Edge", "msedge.exe") && is_it("Google Chrome", "Chrome", "chrome.exe"));
        assert!(!is_it("Brave", "Microsoft Edge", "msedge.exe"));
    }

    #[test]
    fn splits_orders_only_when_it_knows_both() {
        assert_eq!(orders("Open Chrome and mute."), ["Open Chrome", "mute"]);
        assert_eq!(orders("Open Chrome and search YouTube for cats."), ["open Chrome and search YouTube for cats".replacen('o', "O", 1)]);
        assert_eq!(orders("Open Chrome. Then search YouTube for lofi.").len(), 1);
        assert_eq!(orders("Go to YouTube and search cats.").len(), 1);
        assert_eq!(orders("Search YouTube for cats and play the first one.").len(), 2);
        assert_eq!(orders("Open Chrome and search YouTube for cats and play the first one.").len(), 2);
        assert_eq!(orders("search for salt and pepper").len(), 1);
    }

    fn read(l: &[(&str, &str, &str, f32)]) -> Vec<Step> {
        l.iter().map(|(said, i, slots, sure)| Step { said: said.to_string(), intent: i.to_string(), slots: slots.split('|').filter_map(|s| s.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect(), sure: *sure }).collect()
    }

    #[test]
    fn when_the_small_model_acts() {
        assert!(surest(&read(&[("open word", "open", "app=word", 0.97), ("and type hi", "type", "text=hi", 0.96)])));
        // one step he isn't sure of, and none of it just happens
        assert!(!surest(&read(&[("open word", "open", "app=word", 0.99), ("and close it", "win_close", "", 0.8)])));
        assert!(!surest(&read(&[("open word", "open", "app=word", 0.94)])) && surest(&read(&[("open word", "open", "app=word", 0.95)])));
        assert!(surest(&read(&[("how much space is left", "disk", "", 0.85)])));
        // a part for the big model: all of it is
        assert_eq!(lowest(&read(&[("open word", "open", "app=word", 0.99), ("and write to anna", "pc", "", 0.99)])), 0.0);
        assert_eq!(lowest(&[]), 0.0);
        assert!(!surest(&[]));
        assert_eq!(asking(&read(&[("close it", "win_close", "app=chrome", 0.8)])).as_deref(), Some("Close chrome?"));
        assert_eq!(asking(&read(&[("a", "open", "app=word", 0.8), ("b", "new_doc", "", 0.8), ("c", "type", "text=hi", 0.8)])).as_deref(), Some("Open word, start a new one, then type hi. All of that?"));
        // the rules' own "I don't know that one" isn't knowing it
        assert!(weak("close the zzqqy window") && weak("who wrote the book about zzqqy") && !weak("mute") && !weak("volume 40") && !weak("new tab"));
    }

    #[test]
    fn how_sure_is_sure() {
        assert!(!knew(0.6, "look") && !knew(0.06, "click") && !knew(0.99, "none") && knew(0.8, "think"));
    }

    /// "What are you doing", with Mind too slow to answer, got a list of the busiest apps (2026-12-30).
    #[test]
    fn talk_stays_talk_when_mind_is_slow() {
        let s = |intent: &str, sure: f32| Step { said: String::new(), intent: intent.into(), slots: Vec::new(), sure };
        assert!(just_talk(&[s("chat", 0.99)]));
        // unsure, something to do, or nobody read it: as before
        assert!(!just_talk(&[s("chat", 0.6)]) && !just_talk(&[s("pc", 0.99)]) && !just_talk(&[s("chat", 0.99), s("open", 0.99)]) && !just_talk(&[]));
        assert!(too_slow(1400).contains("memory") && !too_slow(8000).contains("memory"));
    }

    /// "What's my battery", heard as "Hey Billy, one side of it", once pressed a media key.
    /// Talk is answered, orders are left alone. (What round 10 read, 2026-12-29.)
    #[test]
    fn talk_or_an_order() {
        let r = |pick: f32, sure: f32, l: &[&str]| super::super::mind::Read { lines: l.iter().map(|x| x.to_string()).collect(), sure, pick, took: Duration::ZERO };
        let long = "what time is it right now, because i have a lot to do today and i want to finish my work, call my friend, answer all my messages and go to bed early";
        assert!(matches!(chat(&r(1.0, 0.26, &["clock", "call"]), long, true, false), Some(Chat::Fact(t)) if t == now_line()));
        assert_eq!(asked_and_why(long).0, "what time is it right now");
        assert!(asked_and_why(long).1.starts_with("i have a lot"));
        assert_eq!(asked_and_why("I have to catch a train in an hour, how much battery do I have left").0, "how much battery do I have left");
        assert_eq!(chat(&r(0.99, 0.0, &["say | text=Sunlight scatters."]), "why is the sky blue", false, false), Some(Chat::Said));
        assert_eq!(chat(&r(0.97, 0.94, &["none"]), "i'm so tired today", true, false), Some(Chat::Reply));
        assert_eq!(chat(&r(0.34, 0.02, &["when | on=quiet"]), "i want to finish work early today, go to the gym", true, false), Some(Chat::Reply));
        // not to him, or an order
        assert_eq!(chat(&r(0.97, 0.94, &["none"]), "i'm so tired today", false, false), None);
        assert_eq!(chat(&r(0.99, 0.0, &["say | text=Nice."]), "we should go there", false, false), None);
        assert_eq!(chat(&r(1.0, 0.98, &["open | app=Excel"]), "my brother said to check my budget, so open excel", true, false), None);
        assert_eq!(chat(&r(1.0, 0.24, &["remind | what=pizza"]), "set a timer for that pizza please", true, false), None);
        assert_eq!(chat(&r(1.0, 0.95, &["clock", "open | app=Spotify"]), "what time is it and open spotify", true, false), None);
        assert_eq!(chat(&r(0.4, 0.3, &["open | app=Word"]), "could you get word up for me", true, true), None);
        assert_eq!(chat(&r(0.9, 0.8, &["status"]), "which apps are running at the moment", true, false), None);
        assert_eq!((until_midnight(18, 40).as_str(), until_midnight(23, 0).as_str(), until_midnight(9, 5).as_str()), ("It's 6:40 PM, so 5 hours and 20 minutes until midnight.", "It's 11:00 PM, so 1 hour until midnight.", "It's 9:05 AM."));
        for (q, h, m, w) in [
            ("how long is it until five oclock", 14, 45, Some("It's 2:45 PM, so 2 hours and 15 minutes until 5:00 PM.")),
            ("how long until 5", 18, 0, Some("It's 6:00 PM, so 11 hours until 5:00 AM.")),
            ("how long until 5 pm", 3, 0, Some("It's 3:00 AM, so 14 hours until 5:00 PM.")),
            ("how long until 9", 7, 30, Some("It's 7:30 AM, so 1 hour and 30 minutes until 9:00 AM.")),
            ("how long until noon", 11, 59, Some("It's 11:59 AM, so 1 minute until noon.")),
            ("how long until midnight", 23, 0, Some("It's 11:00 PM, so 1 hour until midnight.")),
            ("how long until christmas", 9, 0, None), ("how long until five thirty", 9, 0, None), ("until", 9, 0, None),
        ] {
            assert_eq!(until(q, h, m).as_deref(), w, "{q} at {h}:{m}");
        }
        crate::odd::each("until", &|t: &str| { let _ = until(&plain(&format!("until {t}")), 9, 0); });
        crate::odd::each("asked_and_why", &|t: &str| { let _ = asked_and_why(t); let _ = told(t); });
    }

    #[test]
    fn a_changed_mind_is_minds() {
        use super::super::orders::{click_list, only_forbids, takes_back};
        for t in ["close paint and calculator, no wait, keep the calculator", "click export, actually no, click zoom in", "set a timer for 3 minutes, sorry, make it 5",
            "Set a timer for 3 minutes sorry make it 5", "open paint, no sorry, i meant calculator", "click soup, no, salad", "send it to Anna, I mean Sam", "turn it up, scratch that, mute it"] {
            assert!(takes_back(t), "{t}");
        }
        for t in ["no wait", "wait", "what do I mean by that", "you know what i mean", "open paint and calculator", "remind me to say sorry", "no, make it 5", "sorry", "play sorry by justin bieber", "click no", "search for what does i mean", ""] {
            assert!(!takes_back(t), "{t}");
        }
        assert!(click_list("click garlic, then onions, then carrots") && click_list("Press save and close") && !click_list("click zoom in") && !click_list("open paint and calculator"));
        let names = |t: &str| super::super::orders::click_names(t).join("|");
        assert_eq!(names("Click Garlic, then onions, and click carrots."), "Garlic|onions|carrots");
        assert_eq!(names("press the soup and then the salad"), "soup|salad");
        assert_eq!((names("click"), names("click and")), (String::new(), String::new()));
        assert!(only_forbids("don't click export") && !only_forbids("dont click export, click print shopping list"));
        crate::odd::each("takes_back", &|t: &str| { let _ = (takes_back(t), click_list(t), only_forbids(t), names(t), names(&format!("click {t} and {t}"))); });
    }

    /// What he'd say or do for whole sentences, on a made-up screen: nothing is done. TALK: a file of
    /// `kind|want|said|before`. Needs a Mind: cargo test ... whole_sentences -- --ignored --nocapture
    #[test]
    #[ignore]
    fn whole_sentences() {
        for l in std::fs::read_to_string(std::env::var("TALK").unwrap()).unwrap().lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let v: Vec<&str> = l.split('|').collect();
            let t = Instant::now();
            let Some(r) = super::super::mind::on_a_test_screen(v[2], v[3]) else { println!("TALK none\t{}", v[2]); continue };
            let first = t.elapsed().as_millis();
            let c = chat(&r, v[2], true, false);
            let what = match c {
                Some(c) => format!("SAYS {}", answered(c, &r, v[2]).unwrap_or("(nothing)".into())),
                None => format!("as before{}: {} ({:.0}%)", if quick_known(v[2]) { " (rules know it too)" } else { "" }, r.lines.join(" // "), r.sure * 100.0),
            };
            println!("TALK {}\t{first} + {} ms\t{}\t{what}", v[0], t.elapsed().as_millis() - first, v[2]);
        }
    }

    #[test]
    fn a_reply_that_says_nothing() {
        // (all of these were real answers)
        assert!(says_nothing("What should I do?", "make it a pdf"));
        assert!(says_nothing("I heard “clean this up a bit”. Did you mean “clean this up a bit”?", "clean this up a bit"));
        assert!(says_nothing("I heard “finish the report i started”. Play or pause what's on?", "finish the report i started"));
        assert!(says_nothing("Can you tell me a bit more about what you need?", "sort it"));
        assert!(!says_nothing("Play or pause what's on?", "stop the music") && !says_nothing("Turn the volume down?", "it's too loud in here"));
        assert!(!says_nothing("Set the brightness to 40%?", "make it easier on my eyes") && !says_nothing("Which folder should the photos go in?", "put them away"));
        assert!(!says_nothing("Did you mean “close this window”?", "get rid of this") && !says_nothing("It's ten past four.", "what time is it"));
        // "make it a pdf" isn't asking for one of your PDFs
        assert!(out_of_nowhere("Open CrystalReport.pdf?", "make it a pdf") && !out_of_nowhere("Open Scan 12.pdf?", "get me the pdf"));
        // the bigger model isn't asked to guess
        assert!(no_idea("clean this up a bit", false) && no_idea("finish the report i started", true) && no_idea("put it where it belongs", true));
        assert!(!no_idea("i'm so tired today", true) && !no_idea("what is this", true) && !no_idea("find my lease", true) && !no_idea("finish the report i started", false) && !no_idea("", true));
        let v = ["report.test.ts", "reporting.py"];
        assert!(wrong_files(v.into_iter(), "put it where it belongs"));
        assert!(!wrong_files(v.into_iter(), "finish the report") && !wrong_files(v.into_iter(), "open that thing from monday") && !wrong_files(v.into_iter(), "where is that thing"));
        crate::odd::each("says_nothing", &|t: &str| { let _ = (says_nothing(t, t), says_nothing(&format!("Did you mean “{t}”?"), t), wrong_files([t].into_iter(), t)); });
    }

    #[test]
    fn zooms_only_by_keys_that_mean_it() {
        assert!(voicecmd::zooms_by_keys("Code.exe") && voicecmd::zooms_by_keys("notepad"));
        // (Ctrl and = is subscript in Word)
        assert!(!voicecmd::zooms_by_keys("winword") && !voicecmd::zooms_by_keys("powershell.exe") && !voicecmd::zooms_by_keys(""));
        assert!(voicecmd::zoom(voicecmd::Key::ZoomReset) && !voicecmd::zoom(voicecmd::Key::CloseTab));
    }
    #[test]
    fn a_button_you_did_not_name() {
        let l = |t: &str| Some(t.to_string());
        let no = || -> Option<String> { panic!("no need to look") };
        // "press save": there it is
        assert_eq!(button(true, false, l("Save (Ctrl+S)"), no), Button::Yours);
        // "put it where it belongs" → Sent; "make it a pdf" → Save as PDF
        assert_eq!(button(false, false, l("Sent"), no), Button::His("Sent".into()));
        for t in ["who made this video", "Who's the author?", "what's the price of this", "how much is it", "when was this posted"] {
            assert!(only_asks(t), "{t}");
        }
        for t in ["what do I press to save", "where's the share button", "how do I share this", "make it a pdf", "can you like this video", "put it where it belongs"] {
            assert!(!only_asks(t), "{t}");
        }
        assert_eq!(button(true, true, None, || l("Export")), Button::His("Export".into()));
        // nothing for that: never "Click make it a pdf?"
        assert_eq!(button(true, true, None, || None), Button::Nowhere);
        assert_eq!(button(false, false, None, || None), Button::Nowhere);
        // named, but only written on the screen
        assert_eq!(button(true, false, None, || None), Button::Yours);
        assert!(may_be_a_button("make it a pdf") && may_be_a_button("clean this up a bit"));
        assert!(!may_be_a_button("what is this") && !may_be_a_button("play some jazz") && !may_be_a_button("this"));
        // (an order to click goes on as it was, and so does a longer task)
        let click = |q: &str| Step { said: String::new(), intent: "click".into(), slots: vec![("q".into(), q.into())], sure: 0.95 };
        assert_eq!(real_button(&mut [click("Export")], "press export"), Some(false));
        assert_eq!(real_button(&mut [click("Reserve"), click("Next")], "book it for four"), Some(false));
    }

    #[test]
    fn asks_before_a_guess() {
        let _g = NEXT_TEST.lock().unwrap();
        let _ = NEXT.lock().unwrap().take();
        let ran = std::sync::Arc::new(AtomicBool::new(false));
        let check = || {
            let ran = ran.clone();
            came(Voiced::Check("Skip to the next track?".into(), Box::new(move || { ran.store(true, Ordering::SeqCst); Voiced::Cant("nothing's playing".into()) })), "one side of it")
        };
        let options = || match WAITING.lock().unwrap().take() {
            Some((_, Wait::Pick(v))) => v,
            _ => panic!("he didn't ask"),
        };
        assert!(matches!(check(), End::Asked) && !ran.load(Ordering::SeqCst));
        let no = options().pop().unwrap();
        assert!(no.0 == "No" && no.1().starts_with("OK, I left it") && !ran.load(Ordering::SeqCst));
        assert!(matches!(check(), End::Asked));
        let yes = options().remove(0);
        let t = yes.1();
        assert!(yes.0 == "Yes" && ran.load(Ordering::SeqCst));
        // how it ended isn't lost behind the yes
        assert!(matches!(after(t), End::Huh(t) if t == "nothing's playing"));
    }
    /// These two share NEXT.
    static NEXT_TEST: Mutex<()> = Mutex::new(());

    #[test]
    fn steps_after_a_question() {
        let _g = NEXT_TEST.lock().unwrap();
        let _ = NEXT.lock().unwrap().take();
        assert!(matches!(after("ok".into()), End::Done(t) if t == "ok"));
        let t = then(End::Huh("no such file".into()));
        assert!(matches!(after(t), End::Huh(t) if t == "no such file"));
        // "no" ends it, and what waited behind it
        *REST.lock().unwrap() = Some((read(&[("mute", "mute", "", 1.0)]), Vec::new(), 0));
        assert!(matches!(go_on(End::Done("OK, I left it.".into())), End::Done(_)) && REST.lock().unwrap().is_none());
    }

    #[test]
    fn saying_goodbye() {
        for t in ["thanks", "stop listening", "okay stop listening", "you can stop listening now", "please stop listening", "thanks for that", "okay thank you for your help", "thats all", "great thanks", "im done"] {
            assert!(goodbye(t, false), "{t}");
        }
        for t in ["stop the music", "open chrome", "thanks now open chrome", "stop typing", "what does thanks mean", "good", "now", "go to sleep"] {
            assert!(!goodbye(t, false), "{t}");
        }
        assert!(goodbye("stop listening", true) && goodbye("thanks", true) && !goodbye("thank you for your help", true));
    }

    #[test]
    fn rewording_waits_for_the_model_and_the_rest_for_it() {
        for t in ["rephrase this", "make it more polite", "fix the grammar", "translate this to Spanish", "explain this"] {
            assert!(quick_known(t) && screen::rewords(t), "{t}");
        }
        assert_eq!(orders("Rephrase this and send it."), ["Rephrase this", "send it"]);
        assert_eq!(orders("Make it shorter and more polite."), ["Make it shorter and more polite"]);
        assert_eq!(orders("Type hello there and make it polite"), ["Type hello there and make it polite"]);
        for t in ["make it more polite", "rephrase that", "fix the spelling", "make it shorter"] {
            assert!(firm(t), "{t}");
        }
        // dictated to a chat with an AI, as often as not
        for t in ["explain this", "summarize the text", "what does this mean", "make it work", "fix this"] {
            assert!(!firm(t), "{t}");
        }
        assert!(!screen::rewords("make it louder") && !screen::rewords("type rephrase this"));
    }

    #[test]
    fn names_go_by_their_sound() {
        let open = ["Brave", "Discord", "Visual Studio Code", "Microsoft Teams"].map(String::from);
        for (a, b) in [
            ("Write a short poem about rain in the north pad", "Write a short poem about rain in notepad"), ("type hello in north pad.", "type hello in notepad."), ("Close the Gmail tab on Bravo", "Close the Gmail tab on Brave"), ("put it in the note bad and save it", "put it in notepad and save it"),
            ("open spot if I", "open spotify"), ("make a chart in power paint", "make a chart in powerpoint"),
            // these are what they say
            ("write that he is right on point", "write that he is right on point"), ("type I was born in the north", "type I was born in the north"), ("put it in the notebook", "put it in the notebook"), ("open Notepad and type hello", "open Notepad and type hello"), ("move it to the desktop", "move it to the desktop"),
            ("switch to Teams", "switch to Teams"), ("go to settings", "go to settings"), ("save it in the report folder", "save it in the report folder"), ("send it to my brother", "send it to my brother"),
        ] {
            assert_eq!(by_sound(a, &open), b);
        }
        assert_eq!(by_sound("the tab on Bravo", &[]), "the tab on Bravo");
    }

    #[test]
    fn misheard_names() {
        for (t, n) in [("crop", "chrome"), ("crawl", "chrome"), ("not tap", "notepad"), ("not bath", "notepad"), ("no pad", "notepad"), ("knot pan", "notepad")] {
            assert_eq!(sounds_like(t).as_deref(), Some(n), "{t} {}", sound(t));
        }
        assert_eq!(mend("What's the music?"), "pause the music");
        assert_eq!(mend("Close the step."), "close this tab");
        assert_eq!(mend("Close this app."), "Close this app.");
        for (a, b) in [("Tied hello there", "type hello there"), ("Time I will be late", "type I will be late"), ("Go to the next line and tied hello", "Go to the next line and type hello"), ("Clear on the text", "clear all the text"), ("clothes Chrome", "close Chrome"), ("Open versus code", "Open VS Code"), ("ripe milk and eggs", "write milk and eggs"), ("close uq", "close YouTube"), ("time", "time"), ("what time is it", "what time is it"), ("Type this is wrong", "Type this is wrong"), ("tap the first one", "tap the first one"), ("take a screenshot", "take a screenshot"), ("open by five", "open by five"), ("type hello in not time", "type hello in Notepad")] {
            assert_eq!(mend(a), b);
        }
        assert!(alike("close Chrome", "clothes drone") && !alike("open Chrome", "play some jazz"));
        assert_eq!(mend("Up and crown"), "open chrome");
        assert_eq!(mend("Hoping note pad"), "open notepad");
        assert_eq!(mend("up and running"), "up and running");
        assert_eq!(mend("Volume to fifty five."), "set the volume to 55");
        assert_eq!(mend("Increase the volume by ten."), "Increase the volume by ten.");
    }

    #[test]
    fn picks_by_voice() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let yn = l(&["yes", "no"]);
        assert_eq!(choice(&yn, "Yes, please."), Some(0));
        assert_eq!(choice(&yn, "No."), Some(1));
        assert_eq!(choice(&yn, "open Chrome"), None);
        assert_eq!(choice(&yn, "please do"), Some(0));
        assert_eq!(choice(&yn, "do not do it"), Some(1));
        assert_eq!((choice(&yn, "please delete it"), choice(&yn, "go ahead")), (Some(0), Some(0)));
        for t in ["please compress cv.pdf", "please convert the last two photos to pdf", "go to settings"] {
            assert_eq!(choice(&yn, t), None, "{t}");
        }
        // talk near him leaves his question open; called by name, or a known order, it's a new one
        assert!(stands(&yn, "who made this video", false, false));
        assert!(!stands(&yn, "who made this video", true, false) && !stands(&yn, "open Chrome", false, true) && !stands(&yn, "yes", false, false));
        // a new request isn't the answer to "Shall I remind you?", and a question left for a minute has none
        let pick = Wait::Pick(vec![("Yes".into(), Box::new(String::new) as Do), ("No".into(), Box::new(String::new) as Do)]);
        let now = Instant::now();
        assert!(may_answer(&pick, now, "yes please") && !may_answer(&pick, now, "how much is food in budget.xlsx") && !may_answer(&pick, now, "merge a.pdf and b.pdf"));
        assert!(may_answer(&Wait::When("call mum".into()), now, "at five"));
        assert!(now.checked_sub(Duration::from_secs(61)).is_none_or(|t| !may_answer(&pick, t, "yes")));
        let files = l(&["invoice march pdf", "invoice april pdf"]);
        assert_eq!(choice(&files, "the second one"), Some(1));
        assert_eq!(choice(&files, "one"), Some(0));
        assert_eq!(choice(&files, "the fifth"), None);
    }

    #[test]
    fn clear_without_the_screen() {
        let s = |said: &str, intent: &str, slots: &[(&str, &str)], sure| Step { said: said.into(), intent: intent.into(), slots: slots.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), sure };
        assert!(clear(&[s("fifty into fifty", "calc", &[("q", "fifty into fifty")], 0.98)]));
        assert!(clear(&[s("get me the calculator", "open", &[("app", "calculator")], 0.99)]));
        for x in [
            s("turn off bluetooth", "bt_off", &[], 0.9),
            s("open north pad", "open", &[("app", "north pad")], 0.99),
            s("notepad please", "open", &[("app", "notepad")], 0.99),
            s("and also notepad", "open", &[("app", "notepad")], 0.99),
            s("close it", "win_close", &[], 1.0),
            s("turn it up", "volume_up", &[], 1.0),
            s("call sam", "call", &[("to", "sam")], 1.0),
        ] {
            assert!(!clear(&[x.clone()]), "{}", x.said);
        }
        assert!(!clear(&[s("a", "bt_on", &[], 1.0), s("b", "bt_off", &[], 1.0)]));
    }

    #[test]
    fn the_box_you_named() {
        assert_eq!(in_box("Put flight in the search box").as_deref(), Some("search"));
        assert_eq!(in_box("type Rivera into the last name field.").as_deref(), Some("last name"));
        assert_eq!(in_box("type the cat sat in the box"), None);
        assert_eq!(in_box("type hello"), None);
    }
    #[test]
    fn small_talk_needs_no_model() {
        for t in ["what can you do", "Tell me a joke", "What tabs are open here?", "what buttons are on this window", "can you see all the buttons here"] {
            assert!(quick_known(&bare(t)) && !weak(&bare(t)), "{t}");
        }
        for t in ["close all my tabs", "how do i close tabs", "what do these buttons do", "press all the buttons"] {
            assert_eq!(super::super::look::lists(t), None, "{t}");
        }
    }
    #[test]
    fn glances() {
        assert!(glance("what's my battery").is_some());
        assert!(glance("What time is it?").unwrap().contains(':'));
        assert!(glance("what's the date today").is_some());
        assert_eq!(glance("What is fifty into fifty?").as_deref(), Some("50 × 50 is 2500."));
        for t in ["what time is my next meeting", "what time is it in London", "open battery settings", "what day does it ship"] {
            assert_eq!(glance(t), None, "{t}");
        }
    }

    #[test]
    fn dictation_stays_whole() {
        assert_eq!(orders("Type milk and eggs."), ["Type milk and eggs"]);
        assert_eq!(orders("Open Notepad and type milk and eggs."), ["Open Notepad", "type milk and eggs."]);
        assert_eq!(orders("Can you type hello for me"), ["type hello for me"]);
    }

    /// Really does it, in the one window whose title has ONLY in it and in no other: SAY="type hello|save this"
    #[test]
    #[ignore]
    fn live() {
        let only = std::env::var("ONLY").expect("ONLY").to_lowercase();
        let mine = |h: isize| control::app_windows().into_iter().find(|w| w.hwnd == h && !w.remote && w.title.to_lowercase().contains(&only));
        for said in std::env::var("SAY").expect("SAY").split('|') {
            let Some(w) = control::app_windows().into_iter().find(|w| !w.remote && w.title.to_lowercase().contains(&only)) else { return eprintln!("no such window: stopped") };
            if crate::win::foreground_hwnd() != w.hwnd {
                control::focus(w.hwnd);
                std::thread::sleep(Duration::from_millis(600));
            }
            for o in [said] {
                if mine(crate::win::foreground_hwnd()).is_none() {
                    return eprintln!("another window is in front: stopped");
                }
                // (never the model from here)
                if !screen::dictating() && !orders(&mend(said)).iter().all(|p| quick_known(p) || edit::about_text(p)) {
                    return eprintln!("“{o}” → would go to the model: stopped");
                }
                let mark = said.trim().chars().last().filter(|c| ".?!".contains(*c));
                let h = Heard { text: mend(said.trim().trim_end_matches(['.', '?', '!'])), named: false, near: true, mark, gen: GEN.load(Ordering::SeqCst), steps: Vec::new() };
                let t = Instant::now();
                let r = match Some(answer(&h)) {
                    Some(End::Done(t)) => format!("DONE {t}"),
                    Some(End::Huh(t)) => format!("CANT {t}"),
                    Some(_) => "asks or works on it".into(),
                    None => "NOT QUICK".into(),
                };
                let ms = t.elapsed().as_millis();
                std::thread::sleep(Duration::from_millis(1800));
                let now = mine(crate::win::foreground_hwnd());
                eprintln!("“{o}” → {r} ({ms} ms) | in front: {}", now.as_ref().map_or("(not the test window)", |w| w.title.as_str()));
                if now.is_some() {
                    eprintln!("    cursor: {} | box: {:?}", super::super::doer::ui::focus_words(), super::super::doer::ui::focused_value().map(|v| v.chars().take(200).collect::<String>()));
                }
            }
        }
    }

    /// From sound to what he does: each .wav in E2E goes through the listener, Deskbud Mind and the
    /// rest, and really is done, so only harmless things belong there. A question he asks is never
    /// answered. "look" in a file's name: what he saw stays out of the output.
    /// E2E=folder AGENT_BRAIN_PORT=18483 cargo test ... end_to_end -- --ignored --nocapture
    #[test]
    #[ignore]
    fn end_to_end() {
        assert!(std::env::var("AGENT_BRAIN_PORT").is_ok(), "beside the app's own");
        let mut files: Vec<_> = std::fs::read_dir(std::env::var("E2E").unwrap()).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
        files.sort();
        let heard = super::super::ears::hear_files(&files);
        // E2E_HEAR: only what he hears, nothing is done
        if std::env::var("E2E_HEAR").is_ok() {
            for (f, v) in files.iter().zip(heard) {
                println!("E2E {}: {}", f.file_stem().unwrap().to_string_lossy(), v.map_or("(not called)".to_string(), |v| v["text"].as_str().unwrap_or_default().to_string()));
            }
            return;
        }
        let mut held = 0isize;
        for (f, v) in files.iter().zip(heard) {
            let name = f.file_stem().unwrap().to_string_lossy().to_string();
            let Some(v) = v else {
                println!("E2E {name}: not called, or nothing heard");
                continue;
            };
            if control::app_windows().iter().any(|w| w.remote && w.hwnd == crate::win::foreground_hwnd()) {
                return println!("E2E a remote desktop is in front: stopped");
            }
            // E2E_FRONT: a throwaway window's title. It's in front for each one, or nothing is done
            let front = std::env::var("E2E_FRONT").unwrap_or_default().to_lowercase();
            let title = || control::app_windows().into_iter().find(|w| w.hwnd == crate::win::foreground_hwnd()).map_or(String::new(), |w| w.title);
            if !front.is_empty() {
                let ws = control::app_windows();
                if !ws.iter().any(|w| w.hwnd == held) {
                    let Some(w) = ws.iter().find(|w| held == 0 && !w.remote && w.title.to_lowercase().contains(&front)) else { return println!("E2E no test window: stopped before {name}") };
                    held = w.hwnd;
                }
                if crate::win::foreground_hwnd() != held {
                    control::focus(held);
                    std::thread::sleep(Duration::from_millis(900));
                }
                if crate::win::foreground_hwnd() != held {
                    return println!("E2E another window stays in front ({}): stopped before {name}", title());
                }
            }
            SHOWN.lock().unwrap().clear();
            *WAITING.lock().unwrap() = None;
            // he's called, and it takes you about this long to say it and him to hear it
            // (AHEAD=0: without reading the screen meanwhile)
            if !std::env::var("AHEAD").is_ok_and(|v| v == "0") {
                READY.store(true, Ordering::SeqCst);
                super::super::mind::look_ahead(Duration::ZERO);
                std::thread::sleep(Duration::from_millis(2500));
            }
            let t = Instant::now();
            take(Heard { text: v["text"].as_str().unwrap_or_default().into(), named: v["named"] == true, near: v["near"] == true, mark: None, gen: GEN.load(Ordering::SeqCst), steps: serde_json::from_value(v["steps"].clone()).unwrap_or_default() });
            let end = loop {
                std::thread::sleep(Duration::from_millis(50));
                let last = SHOWN.lock().unwrap().iter().rev().find(|e| ["done", "huh", "ask"].contains(&e["ev"].as_str().unwrap_or_default())).cloned();
                if last.is_some() && !thinking() && !super::super::doer::busy() {
                    break last;
                }
                if last.as_ref().is_some_and(|e| e["ev"] == "ask") {
                    break last;
                }
                if t.elapsed() > Duration::from_secs(std::env::var("E2E_MOST").ok().and_then(|n| n.parse().ok()).unwrap_or(120)) || (t.elapsed() > Duration::from_secs(2) && last.is_none() && !thinking() && !super::super::doer::busy()) {
                    break None;
                }
            };
            let said = end.as_ref().map_or("(nothing)".to_string(), |e| {
                let t = e["text"].as_str().unwrap_or_default();
                if name.contains("look") && std::env::var("E2E_FRONT").is_err() { format!("{}: {} letters", e["ev"], t.chars().count()) } else { format!("{}: {t}", e["ev"]) }
            });
            println!("E2E {name}: heard “{}” → {said} ({:.1} s)", v["text"].as_str().unwrap_or_default(), t.elapsed().as_secs_f32());
            // "…-yes": and you say yes to what he asks
            if name.ends_with("-yes") && end.as_ref().is_some_and(|e| e["ev"] == "ask") {
                SHOWN.lock().unwrap().clear();
                take(Heard { text: "yes".into(), named: false, near: true, mark: None, gen: GEN.load(Ordering::SeqCst), steps: Vec::new() });
                std::thread::sleep(Duration::from_secs(4));
                println!("E2E   yes → {:?}", SHOWN.lock().unwrap().iter().filter(|e| e["ev"] != "heard").map(|e| format!("{}: {}", e["ev"], e["text"])).collect::<Vec<_>>());
            } else if end.is_none_or(|e| e["ev"] == "ask") {
                call_off();
                std::thread::sleep(Duration::from_secs(1));
            }
            if !front.is_empty() {
                std::thread::sleep(Duration::from_millis(700));
                println!("E2E   in front: {}", title().chars().take(60).collect::<String>());
            }
        }
        agent::brain::stop();
    }

    /// What people might well say, and what he'd do with it: cargo test ... coverage -- --ignored --nocapture
    #[test]
    #[ignore]
    fn coverage() {
        for t in std::fs::read_to_string(std::env::var("PHRASES").unwrap()).unwrap().lines().filter(|l| !l.is_empty()) {
            let o = orders(&mend(t));
            let all = o.iter().all(|p| quick_known(p) || edit::about_text(p));
            let web: Vec<bool> = o.iter().map(|p| voicecmd::parse(p, &voicecmd::ctx(None)).is_some_and(|a| voicecmd::is_fallback(&a))).collect();
            println!("{}\t{t}\t{:?}\twhole={} firm={} web={web:?} his={}\tdoes={:?}", if all { "quick" } else { "MODEL" }, o, whole(t), o.iter().all(|p| firm(p)), agent::sees_screen(t).is_some() || agent::about_him(t),
                o.iter().map(|p| format!("{:?} {:?} {:?} {}", buddycmd::parse(p), voicecmd::parse(p, &voicecmd::ctx(None)), control::plan(p), if screen::claims(p) { "screen" } else { "" })).collect::<Vec<_>>());
        }
    }

    #[test]
    fn dictation_or_an_order() {
        for t in ["open Chrome", "mute", "clear all the text", "delete the last sentence", "new line", "send it", "undo typing", "close this tab", "volume 40", "scroll down", "pause the music"] {
            assert!(firm(t), "{t}");
        }
        for t in ["I will be there at five", "can you come tomorrow", "hit the road early in the morning", "I want to meet you for lunch", "we should open the new office next week", "how are you doing today", "thank you so much for your help", "select a good place for the two of us", "and bring your laptop", "add and bring your laptop", "move the meeting to Friday",  "open to any suggestions you have for me"] {
            assert!(!firm(t), "{t}");
        }
    }

    /// Everything he should do at once, not leave to the model.
    #[test]
    fn at_once() {
        for t in [
            "open Chrome", "open YouTube", "search YouTube", "search YouTube for lofi music", "search for cats on YouTube", "google the weather in Mumbai", "what's my battery", "what time is it", "turn the volume down",
            "volume 40", "mute", "pause the music", "next song", "close this tab", "open a new tab", "scroll down", "minimize everything", "set a timer for 5 minutes", "dance", "what's the weather", "lock my PC",
            "take a screenshot", "turn on dark mode", "clear all the text", "delete everything", "go to the next sentence and type I am going home", "replace cat with dog", "switch to the next tab",  "open downloads", "go to github.com", "play some jazz on YouTube",
        ] {
            assert!(quick_known(t), "{t}");
        }
        for t in ["I think we should ship it on Friday", "did you see the game last night", "she said the report is late"] {
            assert!(!quick_known(t), "{t}");
        }
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("tell", |t| { let _ = tell(t); }),
            ("half_heard", |t| { let _ = half_heard(t); }),
            ("mend", |t| { let _ = mend(t); }),
            ("about_volume", |t| { let _ = about_volume(t); }),
            ("weak", |t| { let _ = weak(t); }),
            ("firm", |t| { let _ = firm(t); }),
            ("bare", |t| { let _ = bare(t); }),
            ("bare_start", |t| { let _ = bare_start(t); }),
            ("opens", |t| { let _ = opens(t); }),
            ("sound", |t| { let _ = sound(t); }),
            ("whole", |t| { let _ = whole(t); }),
            ("orders", |t| { let _ = orders(t); }),
            ("another", |t| { let _ = another(t); }),
        ];
        let _ = agent::resolve_open("warm it up"); // (the PC's list of apps takes seconds to load, once)
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
