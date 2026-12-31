//! Deskbud Mind: a small model made for this (ml/mind) that reads the whole situation, not just the
//! words: the window in front, what else is open (a browser's tabs too), the controls in view, what
//! was said just before and his own open question. It answers with actions, one per line
//! ("win_close | app=Chrome"), in the same words as the order model (orders.rs), so tasks.rs does
//! them with the same checks, and what it's unsure of is asked or left to the big model.
//!
//! It's on when its model file is in %LOCALAPPDATA%\Deskbud\llm\mind\ (any .gguf), and off again
//! with an empty file called `off` next to it. Everything stays on the PC: the screen it reads goes
//! to its own server on localhost and nowhere else, and remote desktops are never read.
use super::control::{self, AppWin};
use super::doer::ui;
use super::engine;
use super::orders::Step;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use crate::sync::Mutex;
use std::time::{Duration, Instant};

pub const PORT: u16 = 8490;
/// What it was trained with (ml/mind/train.py ASK): the same words, or it answers worse.
const ASK: &str = "You run a Windows PC for someone who speaks to you. Speech recognition mishears. Answer with the actions only.";

pub fn dir() -> PathBuf {
    engine::llm_dir().join("mind")
}
fn file() -> Option<PathBuf> {
    newest(engine::ggufs(&dir()).into_iter().map(|x| x.0).collect())
}
/// The biggest model there; of our own rounds the newest, which can be the smaller file (r12 after r10).
fn newest(all: Vec<PathBuf>) -> Option<PathBuf> {
    let first = all.first()?;
    if super::models::round(first).is_none() {
        return Some(first.clone());
    }
    all.into_iter().max_by_key(|f| super::models::round(f))
}
/// Its model file is there, and it isn't switched off.
pub fn on() -> bool {
    !dir().join("off").exists() && file().is_some()
}
/// What the model was trained to read and do beyond the seven lines, from `<model>.json` next to it:
/// {"screens": true, "saved": true, "write": true}; "tools": it uses plugged-in tools, file jobs and
/// spreadsheets in one line (`use`, `make`, `table`). A model without the file gets only the seven.
pub fn can(what: &str) -> bool {
    let Some(f) = file() else { return false };
    std::fs::read_to_string(f.with_extension("json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).is_some_and(|v| v[what] == true)
}

/// The writing add-on for this Mind: small added weights (llm\mind-text\<model>-text.gguf) that are
/// switched on for text jobs only, so orders are read exactly as without it. Not in llm\mind, where
/// every .gguf counts as a model.
fn addon() -> Option<PathBuf> {
    let stem = file()?.file_stem()?.to_string_lossy().to_string();
    Some(engine::llm_dir().join("mind-text").join(format!("{stem}-text.gguf"))).filter(|p| p.exists())
}
/// The running server was started with it. (Asking for it on one without is an error.)
static WITH_ADDON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn has_addon() -> bool {
    WITH_ADDON.load(Ordering::SeqCst)
}
/// The text card's own requests can use it: it's in the running server, or will be when that starts.
pub fn addon_for_card() -> bool {
    if is_up() { has_addon() } else { addon().is_some() }
}
/// A text job's request, with the add-on switched on for it.
pub fn for_text(mut body: serde_json::Value) -> serde_json::Value {
    if has_addon() {
        body["lora"] = json!([{ "id": 0, "scale": 1.0 }]);
    }
    body
}

// ------------------------------------------------------------------ what you asked him to keep

/// %LOCALAPPDATA%\Deskbud\agent\memory.json: [{"name", "text"}]. On this PC only.
fn memory_file() -> PathBuf {
    engine::base_dir().join("agent").join("memory.json")
}
fn kept() -> Vec<(String, String)> {
    let t = std::fs::read_to_string(memory_file()).unwrap_or_default();
    serde_json::from_str::<Vec<serde_json::Value>>(&t).unwrap_or_default().iter().filter_map(|v| Some((v["name"].as_str()?.to_string(), v["text"].as_str()?.to_string()))).collect()
}
fn keep_all(v: &[(String, String)]) {
    let j: Vec<serde_json::Value> = v.iter().map(|(n, t)| json!({ "name": n, "text": t })).collect();
    let _ = std::fs::create_dir_all(memory_file().parent().unwrap());
    let _ = std::fs::write(memory_file(), serde_json::to_string_pretty(&j).unwrap_or_default());
}
/// Keep it (a newer one with the same name replaces the old).
pub fn remember(name: &str, text: &str) {
    let mut v = kept();
    v.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
    v.push((name.to_string(), text.to_string()));
    keep_all(&v);
}
pub fn recall(name: &str) -> Option<String> {
    let k = kept();
    let low = name.to_lowercase();
    k.iter().find(|(n, _)| n.to_lowercase() == low).or_else(|| k.iter().find(|(n, _)| n.to_lowercase().contains(&low) || low.contains(&n.to_lowercase()))).map(|x| x.1.clone())
}
pub fn forget(name: &str) -> bool {
    let mut v = kept();
    let n0 = v.len();
    v.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
    keep_all(&v);
    v.len() < n0
}
/// The three kept things nearest to what was said, for the `saved:` line.
fn nearest(heard: &str) -> Vec<(String, String)> {
    let w: Vec<String> = heard.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|x| x.len() > 2).map(String::from).collect();
    let mut k: Vec<(usize, (String, String))> = kept().into_iter().map(|x| (w.iter().filter(|t| x.0.to_lowercase().contains(t.as_str())).count(), x)).collect();
    k.sort_by(|a, b| b.0.cmp(&a.0));
    k.into_iter().take(3).map(|x| x.1).collect()
}

/// `screens:` with two monitors or more: "1: Brave, Teams; 2: VS Code" (the main one is 1, the
/// others left to right; the window in front of each first).
fn screens_line(ws: &[AppWin]) -> Option<String> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut m = crate::win::monitors();
    if m.len() < 2 {
        return None;
    }
    m.sort_by_key(|x| (!x.primary, x.bounds.x));
    let mut on: Vec<Vec<String>> = vec![Vec::new(); m.len()];
    for w in ws.iter().filter(|w| !w.minimized) {
        let mut r = RECT::default();
        if unsafe { GetWindowRect(HWND(w.hwnd as *mut _), &mut r) }.is_err() {
            continue;
        }
        let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        if let Some(i) = m.iter().position(|x| cx >= x.bounds.x && cx < x.bounds.x + x.bounds.w && cy >= x.bounds.y && cy < x.bounds.y + x.bounds.h) {
            let n = name(w);
            if !on[i].contains(&n) {
                on[i].push(n);
            }
        }
    }
    Some(on.iter().enumerate().filter(|(_, v)| !v.is_empty()).map(|(i, v)| format!("{}: {}", i + 1, v.join(", "))).collect::<Vec<_>>().join("; "))
}

static SERVER: Mutex<Option<engine::Server>> = Mutex::new(None);

/// Load it ahead (when he starts listening), so the first order doesn't wait for it.
pub fn warm() {
    if on() {
        std::thread::spawn(|| {
            up();
        });
    }
}
/// He stopped listening: its memory goes back (unless you're writing with it).
pub fn stop() {
    if WROTE.lock().unwrap().is_some_and(|t| t.elapsed() < WRITE_IDLE) {
        return;
    }
    *SERVER.lock().unwrap() = None;
}

/// Something in its place, for a test: is it left alone?
#[cfg(test)]
pub fn stand_in(c: Option<std::process::Child>) -> bool {
    let mut s = SERVER.lock().unwrap();
    match c {
        Some(c) => *s = Some(engine::Server(c)),
        None => return s.is_some(),
    }
    true
}

/// It also does the writing (Ctrl+Alt+R, Fix, rewording by voice: textfx.rs) when its model was
/// taught to: one model in memory instead of two.
pub fn writes() -> bool {
    on() && can("write")
}
static WROTE: Mutex<Option<Instant>> = Mutex::new(None);
/// Not used and not listening: it stops after this long (far longer than any one request may take).
const WRITE_IDLE: Duration = Duration::from_secs(10 * 60);
/// The last use of any kind: writing, a question about a file, a form, an order.
static USED: Mutex<Option<Instant>> = Mutex::new(None);
/// Up for a writing job or a Telegram message: starts it if needed, and counts as a use.
pub fn up_for_writing() -> bool {
    touch();
    up()
}
/// Still writing: keep it from the idle stop.
pub fn touch() {
    let now = Some(Instant::now());
    *WROTE.lock().unwrap() = now;
    *USED.lock().unwrap() = now;
}
fn unused(used: Option<Instant>, listening: bool, now: Instant) -> bool {
    !listening && used.is_some_and(|t| now.duration_since(t) >= WRITE_IDLE)
}
/// However it was started, it stops by itself. (Only writing used to set this off.)
fn stop_when_unused() {
    static IDLE: std::sync::Once = std::sync::Once::new();
    IDLE.call_once(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_secs(30));
            // held while deciding: `up` counts its use before it waits for this, so nobody is told
            // it's running just as it goes
            let mut s = SERVER.lock().unwrap();
            if s.is_some() && unused(*USED.lock().unwrap(), super::voice::listening(), Instant::now()) {
                *s = None;
            }
        });
    });
}
/// Running and answering.
/// free memory it takes to load it
pub const ROOM_MB: u64 = 1200;
pub fn is_up() -> bool {
    SERVER.lock().unwrap().is_some() && engine::healthy(PORT)
}

fn up() -> bool {
    *USED.lock().unwrap() = Some(Instant::now());
    stop_when_unused();
    let mut s = SERVER.lock().unwrap();
    // (a test uses the app's, when that's running: two don't fit beside a day's work)
    if (s.is_some() || cfg!(test)) && engine::healthy(PORT) {
        return true;
    }
    let Some(m) = file() else { return false };
    let loading = s.as_mut().is_some_and(|x| matches!(x.0.try_wait(), Ok(None)));
    if !loading {
        if engine::free_ram_mb() < ROOM_MB {
            super::agent::log("mind: not enough free memory to load it");
            return false;
        }
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let mut args: Vec<String> = ["-m", &m.to_string_lossy(), "-c", "4096", "-np", "1", "-t", &(n / 2).max(2).to_string(), "-tb", &n.to_string()].iter().map(|x| x.to_string()).collect();
        args.extend(engine::CPU_FLAGS.iter().map(|x| x.to_string()));
        // (reads in smaller pieces: 32 MB less, and just as quick)
        args.extend(["-ub".to_string(), "256".to_string()]);
        let addon = addon();
        if let Some(a) = &addon {
            // (loaded, but off unless a request asks for it: for_text)
            args.extend(["--lora".to_string(), a.to_string_lossy().to_string(), "--lora-init-without-apply".to_string()]);
        }
        WITH_ADDON.store(addon.is_some(), Ordering::SeqCst);
        given(None);
        match engine::spawn(&engine::Launch { port: PORT, args: &args, background: false }) {
            Ok(c) => *s = Some(engine::Server(c)),
            Err(e) => {
                super::agent::log(&format!("mind: {e}"));
                return false;
            }
        }
    }
    let ok = engine::wait_healthy(PORT, &mut s.as_mut().unwrap().0, Duration::from_secs(60), || true);
    if let Err(e) = &ok {
        super::agent::log(&format!("mind: {e}"));
        *s = None;
    }
    ok.is_ok()
}

// ------------------------------------------------------------------ what it's told

/// The last few things said and what came of them: `you "open chrome" > opened Chrome`.
static BEFORE: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// What was just said, until it's known what came of it.
static SAID: Mutex<Option<String>> = Mutex::new(None);
/// His own open question, from the last answer.
static ASKED: Mutex<Option<String>> = Mutex::new(None);

/// Something was said to him (whoever ends up doing it).
pub fn said(heard: &str) {
    *SAID.lock().unwrap() = Some(heard.to_lowercase());
}
/// What it came to: "Closed Chrome.", "Nothing called Spotify is open."
pub fn came_to(t: &str) {
    let Some(h) = SAID.lock().unwrap().take() else { return };
    let t: String = t.trim().trim_end_matches('.').chars().take(60).collect();
    let mut b = BEFORE.lock().unwrap();
    b.push(format!("you \"{h}\" > {}", if t.is_empty() { "done".into() } else { t.to_lowercase() }));
    let n = b.len();
    if n > 4 {
        b.drain(..n - 4);
    }
    // what he did changed the screen: read it again once it has
    *AHEAD.lock().unwrap() = None;
    look_ahead(Duration::from_millis(900));
}
/// He asked this; the next thing said is the answer to it, or not.
pub fn asked(q: &str) {
    *ASKED.lock().unwrap() = Some(q.to_string());
}

/// How the apps are called: what people say, not "Google Chrome" or "msedge".
fn name(w: &AppWin) -> String {
    let e = w.exe.to_lowercase();
    let e = e.trim_end_matches(".exe");
    let known = [("chrome", "Chrome"), ("msedge", "Edge"), ("brave", "Brave"), ("firefox", "Firefox"), ("opera", "Opera"), ("vivaldi", "Vivaldi"), ("code", "VS Code"), ("ms-teams", "Teams"), ("notepad", "Notepad"), ("explorer", "File Explorer"), ("winword", "Word"), ("excel", "Excel"), ("powerpnt", "PowerPoint"), ("outlook", "Outlook"), ("olk", "Outlook"), ("spotify", "Spotify"), ("whatsapp", "WhatsApp"), ("whatsapp.root", "WhatsApp"), ("telegram", "Telegram"), ("slack", "Slack"), ("discord", "Discord"), ("systemsettings", "Settings"), ("windowsterminal", "Terminal"), ("vlc", "VLC"), ("zoom", "Zoom"), ("figma", "Figma"), ("notion", "Notion"), ("obsidian", "Obsidian"), ("calculatorapp", "Calculator")];
    known.iter().find(|k| k.0 == e).map(|k| k.1.to_string()).unwrap_or_else(|| w.app.clone())
}
fn browser(w: &AppWin) -> bool {
    ["chrome", "msedge", "brave", "firefox", "opera", "vivaldi", "arc"].contains(&w.exe.to_lowercase().trim_end_matches(".exe"))
}
/// A title as short as the ones it learned from: "(3) Inbox - Gmail - Google Chrome" → "Inbox - Gmail".
pub fn short(t: &str) -> String {
    let mut t = t.replace('\u{200b}', "");
    if t.starts_with('(') {
        if let Some(i) = t.find(") ").filter(|&i| t[1..i].chars().all(|c| c.is_ascii_digit())) {
            t = t[i + 2..].to_string();
        }
    }
    for s in [" - Google Chrome", " - Microsoft Edge", " - Brave", " - Mozilla Firefox", " - Opera", " - Visual Studio Code", " - Notepad", " - Microsoft Teams", " - Word", " - Excel", " - Outlook", " - PowerPoint", " - Pinned", " - Audio playing", " - Muted"] {
        if let Some(x) = t.strip_suffix(s) {
            t = x.to_string();
        }
    }
    // (Edge puts "Memory usage - 85 MB" after a tab's name)
    if let Some(i) = t.find(" - Memory usage") {
        t.truncate(i);
    }
    if let Some(i) = t.find(" and ").filter(|&i| t[i..].contains(" more page")) {
        t.truncate(i);
    }
    // Teams and others put your name and address after the first part
    if let Some(i) = t.find(" | ") {
        t.truncate(i);
    }
    let t = t.replace(',', "");
    let t = t.trim();
    if t.chars().count() <= 45 {
        return t.to_string();
    }
    let cut: String = t.chars().take(45).collect();
    cut.rsplit_once(' ').map(|x| x.0.to_string()).unwrap_or(cut)
}

/// The screen, read ahead (when he's called, and after he's done something): the order needn't wait
/// for it. It stops for the accurate recogniser (hold_off), and goes on where it was. (when, the window in front then, its lines, the controls that didn't fit in them)
static AHEAD: Mutex<Option<(Instant, isize, String, Vec<String>)>> = Mutex::new(None);
pub fn look_ahead(after: Duration) {
    if !on() {
        return;
    }
    let n = AHEAD_OF.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(after);
        let fg = crate::win::foreground_hwnd();
        // (stopped a moment ago: the same screen)
        let same = AHEAD.lock().unwrap().as_ref().filter(|(t, h, ..)| t.elapsed() < Duration::from_secs(4) && *h == fg).map(|x| x.2.clone());
        let new = || {
            let (s, more) = screen_lines()?;
            *AHEAD.lock().unwrap() = Some((Instant::now(), fg, s.clone(), more));
            Some(s)
        };
        if let Some(s) = same.or_else(new) {
            if super::voice::listening() {
                read_ahead(&s, n);
            }
        }
    });
}

/// The start of what it's told, the same whatever you say: the screen and what came before.
fn start(screen: &str) -> String {
    let before = BEFORE.lock().unwrap().join("; ");
    format!("{screen}\nbefore: {}\nlearned: -", if before.trim().is_empty() { "-" } else { &before })
}
fn prompt(s: &str) -> String {
    format!("<|im_start|>system\n{ASK}<|im_end|>\n<|im_start|>user\n{s}")
}
/// Goes up when something's asked, or the screen is read again: what was being read ahead is dropped.
static AHEAD_OF: AtomicU64 = AtomicU64::new(0);
/// What the model has read of a start: the text, and as many of its tokens as it was given. A shorter
/// piece than it has makes it forget the rest, so it goes on from here.
static HAS: Mutex<(String, Vec<serde_json::Value>)> = Mutex::new((String::new(), Vec::new()));
/// It's given something else to read (None: anything), and may not have that start any more.
fn given(prompt: Option<&str>) {
    let mut h = HAS.lock().unwrap();
    if prompt.is_none_or(|p| !p.starts_with(&h.0)) {
        *h = Default::default();
    }
}
/// How many of these it has already.
fn has(toks: &[serde_json::Value]) -> usize {
    HAS.lock().unwrap().1.iter().zip(toks).take_while(|(a, b)| a == b).count()
}
/// You've stopped talking, and the accurate recogniser is at it: the two together take a second longer
/// than one after the other, with fewer threads or a lower priority too (2026-12-31). What was read stays.
pub fn hold_off() {
    AHEAD_OF.fetch_add(1, Ordering::SeqCst);
}
/// What voice.rs does on the listener's events, on a made-up screen (another for every `i`). Gives how long the
/// order took, once it's heard. Only reads: nothing is done.
#[cfg(test)]
pub fn drill(ev: &str, i: usize, heard: &str) -> Option<Duration> {
    let screen = format!("front: Brave | Inbox - Gmail {i}\nopen: Brave (YouTube {i}, Docs, Calendar), Teams (General), Notepad, File Explorer (Downloads)\nview: button Compose | link Inbox | link Starred | link Sent | link Drafts | edit Search mail | button Settings | button Reply {i} | button Forward | link Invoice 2041 is overdue | link Lunch on Thursday | link Build failed on main | link Your boarding pass | button Archive | button Delete | tab Primary | tab Promotions | tab Social | link More | button Refresh page | check Select all | button Older | button Newer");
    match ev {
        "wake" | "unsure" => {
            let n = AHEAD_OF.fetch_add(1, Ordering::SeqCst) + 1;
            std::thread::spawn(move || read_ahead(&screen, n));
        }
        "hold" => hold_off(),
        "heard" => return ask(0.0, || Some(format!("{}\nasked: -\nheard: {}", start(&screen), heard.to_lowercase()))).map(|r| r.took),
        _ => {}
    }
    None
}
/// The model reads that start while you're still talking, and keeps it: then only your words are left
/// to read. (Reading was most of the 5 s an order took, 2026-12-23.) A piece at a time, since the model
/// finishes what it's given: an order never waits on more than a moment of an old screen.
fn read_ahead(screen: &str, n: u64) {
    if !up() {
        return;
    }
    let t = Instant::now();
    let whole = prompt(&start(screen));
    let text = json!({ "content": whole, "add_special": true, "parse_special": true }).to_string();
    let Ok(v) = engine::post_json(PORT, "/tokenize", &text, Duration::from_secs(5)) else { return };
    let Some(toks) = v["tokens"].as_array() else { return };
    // the last ones could join up with what comes after them, and it keeps only an exact start
    let all = toks.len().saturating_sub(2);
    let had = has(&toks[..all]);
    let (mut at, mut read) = (had, 0);
    while at < all && AHEAD_OF.load(Ordering::SeqCst) == n {
        at = (at + 24).min(all);
        let body = json!({ "prompt": toks[..at], "n_predict": 0, "temperature": 0, "cache_prompt": true }).to_string();
        match engine::post_json(PORT, "/completion", &body, Duration::from_secs(20)) {
            Ok(v) => {
                read += v["timings"]["prompt_n"].as_u64().unwrap_or(0);
                let mut h = HAS.lock().unwrap();
                // (stopped meanwhile: an order may be next in line, and this no longer what it has)
                if AHEAD_OF.load(Ordering::SeqCst) == n {
                    *h = (whole.clone(), toks[..at].to_vec());
                }
            }
            Err(e) => return super::agent::log(&format!("mind: reading ahead: {e}")),
        }
    }
    super::agent::log(&format!("mind: read the screen ahead, {at} of {all} tokens ({read} new) in {} ms", t.elapsed().as_millis()));
}

/// The seven lines it reads (ml/mind/SPEC.md). None when the window in front is a remote desktop.
fn situation(heard: &str, done: &str) -> Option<String> {
    let fg = crate::win::foreground_hwnd();
    let ahead = AHEAD.lock().unwrap().take().filter(|(t, h, ..)| t.elapsed() < Duration::from_secs(8) && *h == fg).map(|x| (x.2, x.3));
    let (screen, more) = match ahead {
        Some(s) => s,
        None => screen_lines()?,
    };
    let screen = bring(&screen, &more, heard);
    *SCREEN.lock().unwrap() = Some((Instant::now(), screen.clone()));
    let dash = |s: String| if s.trim().is_empty() { "-".to_string() } else { s };
    let asked = ASKED.lock().unwrap().take().unwrap_or_default();
    let saved = if can("saved") { nearest(heard).iter().map(|(n, t)| format!("{n} = {t}")).collect::<Vec<_>>().join("; ") } else { String::new() };
    let saved = if saved.is_empty() { String::new() } else { format!("\nsaved: {saved}") };
    let done = if done.is_empty() { String::new() } else { format!("\ndone: {done}") };
    // the plugged-in tools whose words you said (plugs.rs), for a model that learned to use them
    let tools = if can("tools") { super::plugs::shown(heard) } else { String::new() };
    let tools = if tools.is_empty() { String::new() } else { format!("\ntools: {tools}") };
    Some(format!("{}{saved}{done}{tools}\nasked: {}\nheard: {}", start(&screen), dash(asked), heard.to_lowercase().trim()))
}

/// How many controls the view line holds (as many as it learned with).
const VIEW: usize = 25;
/// The controls you named that didn't fit in the view, put in place of its last ones: "export as pdf"
/// is the 60th button of a full window, and he can't choose what he isn't shown. The start of the line
/// stays as it was, so what the model read ahead still counts.
fn bring(screen: &str, more: &[String], heard: &str) -> String {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).map(String::from).collect::<Vec<_>>();
    let (said, low) = (words(heard), heard.to_lowercase());
    let same = |a: &str, b: &str| a == b || a.chars().count() > 4 && b.chars().count() > 4 && (a.starts_with(b) || b.starts_with(a));
    // how much of its name you said, 0 for less than half ("button Export as PDF": the kind isn't its name)
    let named = |c: &str| {
        let n = c.split_once(' ').map_or(c, |x| x.1);
        let w = words(n);
        let hit = w.iter().filter(|x| said.iter().any(|s| same(s, x))).count();
        // (languages written without spaces)
        if w.is_empty() || hit * 2 < w.len() { if !n.is_ascii() && low.contains(&n.to_lowercase()) { 100 } else { 0 } } else { hit * 100 / w.len() }
    };
    let mut best: Vec<(usize, &String)> = more.iter().map(|c| (named(c), c)).filter(|x| x.0 > 0).collect();
    best.sort_by(|a, b| b.0.cmp(&a.0));
    best.truncate(5);
    let Some((head, view)) = screen.rsplit_once("\nview: ").filter(|_| !best.is_empty()) else { return screen.to_string() };
    let mut view: Vec<&str> = view.split(" | ").collect();
    for (_, c) in best.iter().rev() {
        // the last one you didn't name makes room
        let Some(i) = view.iter().rposition(|v| named(v) == 0) else { break };
        view.remove(i);
        view.push(c);
    }
    format!("{head}\nview: {}", view.join(" | "))
}

/// front, open and view; and the controls the view had no room for.
fn screen_lines() -> Option<(String, Vec<String>)> {
    let ws: Vec<AppWin> = control::app_windows().into_iter().filter(|w| !w.remote).collect();
    let fg = crate::win::foreground_hwnd();
    if control::app_windows().iter().any(|w| w.hwnd == fg && w.remote) {
        return None;
    }
    let front = ws.iter().find(|w| w.hwnd == fg && !w.minimized).or_else(|| ws.iter().find(|w| !w.minimized));
    let dash = |s: String| if s.trim().is_empty() { "-".to_string() } else { s };
    let front_line = front.map(|f| format!("{} | {}", name(f), short(&f.title))).unwrap_or_default();
    let mut view = front.map(|f| ui::view(f.hwnd, browser(f), VIEW)).unwrap_or_default();
    let more = view.split_off(view.len().min(VIEW));
    let view = view.join(" | ");
    // open: each app once, with its tabs (a browser) or its other windows
    let mut apps: Vec<String> = Vec::new();
    for w in &ws {
        let n = name(w);
        if !apps.contains(&n) {
            apps.push(n);
        }
    }
    let mut open = Vec::new();
    for a in apps {
        let members: Vec<&AppWin> = ws.iter().filter(|w| name(w) == a).collect();
        let mut parts: Vec<String> = Vec::new();
        for w in &members {
            let is_front = front.is_some_and(|f| f.hwnd == w.hwnd);
            let names = if browser(w) { ui::browser_tabs(w.hwnd) } else if is_front { Vec::new() } else { vec![w.title.clone()] };
            for n in names {
                let n = short(&n);
                if !n.is_empty() && n != a && !parts.contains(&n) && !(is_front && front.is_some_and(|f| short(&f.title) == n)) {
                    parts.push(n);
                }
            }
        }
        parts.truncate(6);
        let only_front = front.is_some_and(|f| name(f) == a) && members.len() == 1;
        if !parts.is_empty() {
            open.push(format!("{a} ({})", parts.join(", ")));
        } else if !only_front {
            open.push(a);
        }
    }
    let screens = if can("screens") { screens_line(&ws).map(|s| format!("\nscreens: {s}")).unwrap_or_default() } else { String::new() };
    Some((format!("front: {}\nopen: {}{screens}\nview: {}", dash(front_line), dash(open.join(", ")), dash(view)), more))
}

/// What it read: its lines, and how sure it is of all of them together.
pub struct Read {
    pub lines: Vec<String>,
    pub sure: f32,
    /// How sure it is of the first action's name alone. A sentence of its own ("say | text=…") is many
    /// words, each with others that would do, so all of them together never look sure.
    pub pick: f32,
    pub took: Duration,
}
/// Under this nothing it says is done, or asked about (voice.rs, long.rs, answer_to).
pub const LEAST: f32 = 0.6;
pub fn read(heard: &str) -> Option<Read> {
    read_from(heard, LEAST)
}
/// …also what it's less sure of, where a guess is asked about and never just done.
pub fn read_from(heard: &str, least: f32) -> Option<Read> {
    read_with(heard, least, false)
}
/// …and what it would answer in its own words is written to the end (voice.rs: `chat`).
pub fn read_or_talk(heard: &str, least: f32) -> Option<Read> {
    read_with(heard, least, true)
}
fn read_with(heard: &str, least: f32, talks: bool) -> Option<Read> {
    let r = ask_from("", least, talks, || situation(heard, "")).or_else(|| plainly(heard).or_else(|| to_phone(polite(&super::callname::plain(heard)))).or_else(|| wont(heard)).or_else(|| did_i(heard)).map(|_| Read { lines: Vec::new(), sure: 0.0, pick: 0.0, took: Duration::ZERO }))?;
    as_said(heard, r)
}
/// What it says back to something that isn't an order, on the screen it has just read. No facts in it can
/// be trusted: it makes up the time (`fitting`).
pub fn talk_back(heard: &str) -> Option<String> {
    let r = ask_from(SAY, 0.0, true, || {
        // (the same screen as a moment ago: reading it again would take a second)
        if let Some(s) = SCREEN.lock().unwrap().take().filter(|s| s.0.elapsed() < Duration::from_secs(20)) {
            *AHEAD.lock().unwrap() = Some((Instant::now(), crate::win::foreground_hwnd(), s.1, Vec::new()));
        }
        situation(heard, "")
    })?;
    super::agent::log(&format!("mind: said something back in {} ms", r.took.as_millis()));
    said_by(&r)
}
/// The words of a `say`.
pub fn said_by(r: &Read) -> Option<String> {
    let t = r.lines.first()?.strip_prefix(SAY)?.trim();
    (!t.is_empty()).then(|| t.to_string())
}
const SAY: &str = "say | text=";
/// The screen the last answer was about.
static SCREEN: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// What came of what it said back, checked in code.
#[derive(Debug, PartialEq)]
pub enum Fits {
    Yes(String),
    /// It gives a time, which it can't know: the clock says that
    Time,
    /// It can't help, or says your words back.
    No,
    /// It tells you it did something, or will. It only talked.
    Claims,
}
/// Said instead of a claim like that.
pub const NOTHING_YET: &str = "I haven't done anything yet. Tell me what you'd like, in other words.";
/// "I left it as a PDF", "I've sent it", "It's done", "I'll remind you": nothing of the kind happened.
/// (`p`: plain. What he felt or thought is no claim: "I loved that one".)
const WILL: &[&str] = &["open", "close", "call", "send", "delete", "set", "remind", "play", "book", "order", "message", "email", "reply", "turn", "start", "add", "move", "search", "write", "save", "print", "rename", "convert", "copy", "cancel", "schedule", "create", "update", "change", "put"];
pub(super) fn claims(p: &str) -> bool {
    // (those that don't end in -ed)
    const DID: &[&str] = &["left", "sent", "made", "put", "did", "done", "wrote", "written", "set", "took", "taken", "ran", "cut", "kept", "found", "shut", "hid", "hidden", "built", "gave", "given", "brought", "told", "began", "begun"];
    const FELT: &[&str] = &["loved", "liked", "enjoyed", "wanted", "hoped", "missed", "wondered", "wished", "laughed", "guessed", "noticed", "learned", "agreed", "expected", "imagined", "used", "need", "feed", "indeed"];
    const DONE: &[&str] = &["done", "sent", "saved", "deleted", "booked", "ordered", "converted", "moved", "renamed", "printed", "copied"];
    let w: Vec<&str> = p.split(' ').collect();
    let did = |x: &str| DID.contains(&x) || x.len() > 3 && x.ends_with("ed") && !FELT.contains(&x);
    let small = |x: &str| ["just", "already", "also", "now", "have", "went", "ahead", "and"].contains(&x);
    (0..w.len()).any(|i| {
        let next = |mut k: usize| { while k < w.len() && k < i + 5 && small(w[k]) { k += 1 } w.get(k).copied().unwrap_or("") };
        match w[i] {
            "i" if w.get(i + 1) == Some(&"will") => WILL.contains(&next(i + 2)),
            "ill" => WILL.contains(&next(i + 1)),
            "i" | "ive" => did(next(i + 1)),
            "its" | "theyre" => DONE.contains(&next(i + 1)),
            _ => false,
        }
    }) || w[0] == "done" || ["all done", "all set", "it is done", "it has been"].iter().any(|x| p.starts_with(x))
}
/// What a model answered in words alone: "I've sent it" isn't said when nothing was.
pub(super) fn only_words(said: &str, heard: &str) -> String {
    if claims(&super::callname::plain(said)) && !asks_what_i_did(heard) { NOTHING_YET.into() } else { said.to_string() }
}
pub fn fitting(said: &str, heard: &str) -> Fits {
    let p = super::callname::plain(said);
    let w: Vec<&str> = p.split(' ').collect();
    let refuses = ["i cant", "i cannot", "im not able", "i am not able", "im unable", "i am unable"].iter().any(|x| format!(" {p} ").contains(&format!(" {x} ")));
    if p.is_empty() || p == super::callname::plain(heard) || refuses {
        return Fits::No;
    }
    // (what he did, from his own record: `did_i`)
    if claims(&p) && !asks_what_i_did(heard) {
        return Fits::Claims;
    }
    let low = said.to_lowercase();
    // "5:30", "at 6 pm", "10 hours left", "until midnight" (not "24 hours in a day")
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let clock = low.match_indices(':').any(|(i, _)| digit(low[..i].chars().last()) && digit(low[i + 1..].chars().next()));
    let hour = w.windows(2).any(|x| super::tasks::number(x[0]).is_some() && ["am", "pm", "oclock"].contains(&x[1])) || w.iter().any(|x| x.strip_suffix("pm").or(x.strip_suffix("am")).is_some_and(|n| n.parse::<u32>().is_ok()));
    let left = w.iter().any(|x| ["hour", "hours", "minute", "minutes"].contains(x)) && w.iter().any(|x| ["left", "until", "till"].contains(x));
    if clock || hour || left {
        return Fits::Time;
    }
    // two sentences are plenty to hear
    let mut end = said.len();
    let mut n = 0;
    for (i, c) in said.char_indices() {
        let i = i + c.len_utf8();
        if ".!?".contains(c) && said[i..].starts_with(' ') {
            n += 1;
            if n == 2 {
                end = i;
                break;
            }
        }
    }
    // (cut off in the middle: up to where the last sentence ended)
    let t = said[..end].trim();
    let whole = t.ends_with(['.', '!', '?', '"']);
    Fits::Yes(if whole { t.to_string() } else { t.rfind(['.', '!', '?']).map_or(format!("{}…", t.trim_end_matches(',')), |i| t[..=i].to_string()) })
}
/// "Close all windows but keep Notepad open", "minimize everything except the browser".
fn all_but(heard: &str) -> Option<String> {
    let p = super::callname::plain(heard);
    let w: Vec<&str> = p.split(' ').collect();
    let act = w.iter().take(6).find_map(|x| match *x { "close" | "quit" | "shut" | "exit" => Some("win_close"), "minimize" | "minimise" | "hide" => Some("win_min"), _ => None })?;
    if !w.iter().any(|x| ["all", "every", "everything", "other", "others"].contains(x)) || w.iter().any(|x| ["tab", "tabs", "file", "files"].contains(x)) {
        return None;
    }
    let t = format!(" {p} ");
    let keep = [" except for ", " except ", " apart from ", " other than ", " besides ", " but not ", " but keep ", " and keep ", " but leave ", " and leave ", " but "].iter().find_map(|k| t.split_once(k)).map(|x| x.1)?;
    if [" then ", " and open", " and play", " and send"].iter().any(|k| format!(" {keep}").contains(k)) {
        return None; // more to do than that: not this one's
    }
    let small = ["the", "my", "a", "open", "window", "windows", "app", "apps", "one", "running", "on", "up", "please", "as", "it", "is", "keep", "leave", "and", "where", "alone", "for", "me"];
    let names: Vec<&str> = keep.split(' ').filter(|x| !x.is_empty() && !small.contains(x)).collect();
    (1..=4).contains(&names.len()).then(|| format!("{act} | but={}", names.join(" ")))
}
/// "Convert 50 dollars to rupees", "how much is 5 miles in km": today's rate is on the web, and so is the rest.
/// "Read me the unread emails", "who sent me the last email": his inbox, in front of you.
fn looked_up(heard: &str) -> Option<String> {
    let p = heard.trim().trim_end_matches(['.', '?', '!']).to_lowercase();
    let w: Vec<&str> = p.split_whitespace().collect();
    let has = |l: &[&str]| w.iter().any(|x| l.contains(x));
    let number = |x: &&str| super::tasks::number(x).is_some();
    let from = w.iter().position(|x| *x == "convert").or_else(|| (p.starts_with("how much is ") || p.starts_with("how many ")).then_some(0));
    if let Some(i) = from.filter(|i| *i <= 3) {
        let to = w.iter().rposition(|x| ["to", "in", "into"].contains(x)).filter(|t| t + 1 < w.len() && w.len() - t <= 4)?;
        // (an amount and what it's in, straight after: not "how many files are in two folders")
        let amount = w[i..to].iter().position(number).map(|k| i + k)?;
        let unit = to - amount;
        return ((2..=4).contains(&unit) && !has(&["pdf", "file", "files", "video", "photo", "image", "picture", "this", "folder"]) && !number(&w[to + 1])).then(|| format!("web | q={}", w[i..].join(" ")));
    }
    let mail = has(&["email", "emails", "mail", "mails"]);
    let news = has(&["unread", "new", "last", "latest", "newest"]);
    let asks = w.first().is_some_and(|f| ["read", "show", "check", "who", "whos", "who's", "any", "do", "have", "did", "are"].contains(f));
    let does = has(&["write", "send", "reply", "forward", "delete", "draft", "to", "from", "this", "when", "if", "and", "then"]);
    (mail && news && asks && !does && w.len() <= 9).then(|| "mail".into())
}
fn plainly(heard: &str) -> Option<String> {
    all_but(heard).or_else(|| looked_up(heard))
}
/// "How do I take a screenshot": to be told, before anything is done.
pub(super) fn how_to(heard: &str) -> bool {
    let p = super::callname::plain(heard);
    ["how do i ", "how do you ", "how can i ", "how to ", "how would i "].iter().any(|n| polite(&p).starts_with(n))
}
/// …without the words before it that say nothing.
fn polite(t: &str) -> &str {
    ["please ", "no ", "ok ", "okay ", "wait ", "oh ", "hey ", "buddy ", "and ", "but "].iter().fold(t, |t, l| t.strip_prefix(l).unwrap_or(t))
}
/// "Did you send it?", "What did you just do?", "Is it done?": about him, and never an order to send or press.
/// ("Did you see the game" is talk.)
fn asks_what_i_did(heard: &str) -> bool {
    let p = super::callname::plain(heard);
    let w: Vec<&str> = polite(&p).split(' ').filter(|x| !["just", "already", "actually", "really", "even", "now", "yet"].contains(x)).collect();
    let act = |x: &str| {
        let is = |x: &str| x != "play" && WILL.contains(&x);
        is(x) || ["do", "done", "finish", "finished", "make", "made", "sent", "written", "wrote", "left", "taken"].contains(&x)
            || x.strip_suffix("ed").is_some_and(|s| is(s) || is(&format!("{s}e")) || s.strip_suffix('i').is_some_and(|s| is(&format!("{s}y"))) || s.len() > 2 && is(&s[..s.len() - 1]))
    };
    match w[..] {
        ["what", "did" | "have", "you", "do" | "done", ..] => true,
        ["did" | "have" | "didnt" | "havent", "you", x, ..] => act(x),
        ["is", "it" | "that", x] => act(x) || x == "ready",
        ["are", "you", "done" | "finished", ..] => w.len() <= 5,
        _ => false,
    }
}
/// The answer to that, from what he noted: the last thing you asked, and what came of it.
fn did_i(heard: &str) -> Option<String> {
    if !asks_what_i_did(heard) {
        return None;
    }
    let b = BEFORE.lock().unwrap();
    let last = b.iter().rev().filter_map(|x| x.strip_prefix("you \"")?.split_once("\" > ")).find(|x| !asks_what_i_did(x.0));
    Some(match last {
        Some((you, came)) => format!("say | text=The last thing you asked me was “{}”. What came of it: {}.", you.replace('|', "/"), came.replace('|', "/").trim_end_matches(['.', '?', '!'])),
        None => "say | text=I have nothing noted that I did just now. What would you like?".into(),
    })
}
/// "Don't close the notes": what comes after it is something he'd do, so the answer is that he won't.
fn wont(heard: &str) -> Option<String> {
    let p = super::callname::plain(heard);
    let rest = ["dont ", "don't ", "do not ", "never "].iter().find_map(|n| polite(&p).strip_prefix(n))?;
    (super::control::claims(rest) || super::voicecmd::parse(rest, &super::voicecmd::ctx(None)).is_some()).then(|| "say | text=OK, I won't.".into())
}
/// "Send me the zebra parade plan on my phone": the file it names. Only your own linked chat gets it.
fn to_phone(t: &str) -> Option<String> {
    let t = ["can you ", "could you ", "please "].iter().fold(t, |t, l| t.strip_prefix(l).unwrap_or(t));
    let rest = ["send me ", "send ", "share "].iter().find_map(|v| t.strip_prefix(v))?;
    let what = [" to my phone", " on my phone", " to my telegram", " on my telegram", " to me on telegram", " on telegram"].iter().find_map(|e| rest.strip_suffix(e))?;
    let w: Vec<&str> = what.split(' ').skip_while(|x| ["the", "my", "that", "a"].contains(x)).filter(|x| !["file", "document"].contains(x)).collect();
    let other = ["this", "it", "them", "me", "to", "and", "then", "when", "if", "in", "at", "saying", "that", "message", "text", "reminder", "notification", "screenshot", "screen", "link", "clipboard", "weather", "email", "from", "last", "latest", "newest", "photos", "pictures", "files"];
    ((1..=6).contains(&w.len()) && !w.iter().any(|x| other.contains(x))).then(|| format!("share | name={} | to=me", w.join(" ")))
}
/// What code knows better than the model: "don't close Teams" never closes Teams, and "how do I…" is a
/// question first.
fn as_said(heard: &str, r: Read) -> Option<Read> {
    if let Some(l) = did_i(heard) {
        return Some(Read { lines: vec![l], sure: 0.95, pick: 0.95, ..r });
    }
    if let Some(l) = plainly(heard) {
        return Some(Read { lines: vec![l], sure: 0.95, ..r });
    }
    let p = super::callname::plain(heard);
    let t = polite(&p);
    let not = ["dont ", "don't ", "do not ", "never "].iter().any(|n| t.starts_with(n));
    const COSTS: &[&str] = &["win_close", "tab_close", "tabs_others", "file_trash", "file_move", "file_rename", "empty_bin", "kill", "send", "share", "message", "email", "reply", "forward", "call", "shutdown", "restart", "signout", "sleep", "lock", "clear_text", "delete_text", "mail_trash"];
    if not && r.lines.iter().any(|l| COSTS.contains(&parse(l).0.as_str())) {
        return Some(Read { lines: vec!["say | text=OK, I won't.".into()], sure: 0.95, ..r });
    }
    if r.sure < 0.8 {
        if let Some(l) = wont(heard) {
            return Some(Read { lines: vec![l], sure: 0.95, ..r });
        }
        if let Some(l) = to_phone(t) {
            return Some(Read { lines: vec![l], sure: 0.7, ..r }); // (asked first)
        }
    }
    // "do I have any PDFs from last week" is a question, not "open one"
    if ["do i have any ", "do i have a ", "do we have any ", "are there any ", "is there a ", "is there any "].iter().any(|n| t.starts_with(n)) && r.lines.len() == 1 {
        if let Some(rest) = r.lines[0].strip_prefix("find").filter(|x| x.is_empty() || x.starts_with(' ')) {
            return Some(Read { lines: vec![format!("file_ask | ask=how many{rest}")], sure: r.sure.max(0.8), ..r });
        }
    }
    let r = held_back(heard, r);
    if how_to(heard) && !r.lines.iter().any(|l| talk(&parse(l).0) || ["where", "web", "look", "file_ask", "calc", "table", "use"].contains(&parse(l).0.as_str())) {
        // (typed: "Take a screenshot?")
        return Some(Read { sure: r.sure.min(0.55), ..r });
    }
    Some(r)
}
/// "Put four guests, don't book it yet" came with a press on Reserve at the end (2026-12-29): with a "don't"
/// further on in what you said, pressing or sending is asked about, however sure it is.
fn held_back(heard: &str, r: Read) -> Read {
    const OUT: &[&str] = &["click", "send", "share", "message", "email", "reply", "forward", "call"];
    let p = super::callname::plain(heard);
    let not = [" dont ", " don't ", " do not ", " never "].iter().any(|n| polite(&p).contains(n));
    if not && r.lines.iter().any(|l| OUT.contains(&parse(l).0.as_str())) { Read { sure: r.sure.min(0.7), ..r } } else { r }
}
/// In the middle of a long task (long.rs): the screen as it is now, and what was done so far.
pub fn read_on(heard: &str, done: &str) -> Option<Read> {
    *AHEAD.lock().unwrap() = None;
    ask(LEAST, || situation(heard, done)).map(|r| held_back(heard, r))
}
/// Which lines of a page answer a question (ml/mind/PAGES.md), from 1. None of them: empty.
pub fn which_lines(page: &str, lines: &[String], q: &str) -> Option<Vec<usize>> {
    which_lines_sure(page, lines, q).map(|x| x.0)
}
/// …and how sure it is of them.
pub fn which_lines_sure(page: &str, lines: &[String], q: &str) -> Option<(Vec<usize>, f32)> {
    let l = lines.iter().enumerate().map(|(i, l)| format!("{} {l}", i + 1)).collect::<Vec<_>>().join("\n");
    let r = ask(0.0, || Some(format!("page: {page}\n{l}\nquestion: {}", q.to_lowercase())))?;
    super::agent::log(&format!("mind: read a page of {} lines in {} ms, {:.0}% sure", lines.len(), r.took.as_millis(), r.sure * 100.0));
    if r.lines[0] == "all" {
        return Some(((1..=lines.len().min(6)).collect(), r.sure));
    }
    Some((runs(&r.lines[0]).into_iter().filter(|n| (1..=lines.len()).contains(n)).take(20).collect(), r.sure))
}
/// "4, 7-9" → 4 7 8 9
fn runs(t: &str) -> Vec<usize> {
    t.split(',').filter_map(|p| {
        let mut n = p.trim().split('-').map(|x| x.trim().parse::<usize>());
        let a = n.next()?.ok()?;
        let b = n.next().and_then(|x| x.ok()).unwrap_or(a);
        Some(a..=b.min(a + 40))
    }).flatten().collect()
}
/// Something done with a text (textfx.rs's layout, which it learned), told as it's written: `on` gets
/// each piece, false is enough.
pub fn tell(text: &str, task: &str, most: u32, on: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
    AHEAD_OF.fetch_add(1, Ordering::SeqCst);
    if !up() {
        return Err("Deskbud Mind isn't running".into());
    }
    given(None);
    let body = json!({ "messages": [{ "role": "system", "content": super::textfx::SYSTEM }, { "role": "user", "content": super::textfx::user_turn(text, task) }], "temperature": 0, "max_tokens": most, "stream": true, "chat_template_kwargs": { "enable_thinking": false } });
    // (a question about the text isn't one of the add-on's jobs)
    let body = if task == super::textfx::SUMMARY { for_text(body) } else { body }.to_string();
    engine::stream(PORT, "/v1/chat/completions", &body, Duration::from_secs(40), &mut |v| v["choices"][0]["delta"]["content"].as_str().is_none_or(&mut *on))
}
/// How files dropped on him should end up, in words the rules (filedo.rs) don't know. He asks before he
/// does it: it leaves details out at times.
pub fn file_want(text: &str, files: &str) -> Option<serde_json::Value> {
    let (yes, words, n) = (json!({ "type": "boolean", "enum": [true] }), json!({ "type": "string", "maxLength": 30 }), json!({ "type": "integer" }));
    let schema = json!({ "type": "object", "additionalProperties": false, "properties": {
        "no": yes, "one": yes, "pages": words, "without": yes, "split": yes, "turn": { "enum": [90, 180, 270] },
        "to": { "enum": ["pdf", "jpg", "png", "webp", "gif", "mp4", "mp3", "wav", "docx"] },
        "w": n, "h": n, "percent": n, "most": words, "least": words, "smaller": yes, "from": n, "until": n, "mute": yes } });
    form(include_str!("file_want.txt").trim(), &format!("{files}: {}", text.chars().take(300).collect::<String>()), schema, 90)
}
/// It fills in a form: the answer has the shape of `schema`. What's in it still has to be checked.
pub fn form(system: &str, user: &str, schema: serde_json::Value, most: u32) -> Option<serde_json::Value> {
    if !on() {
        return None;
    }
    AHEAD_OF.fetch_add(1, Ordering::SeqCst);
    if !up() {
        return None;
    }
    given(None);
    let body = json!({ "messages": [{ "role": "system", "content": system }, { "role": "user", "content": user }], "temperature": 0, "max_tokens": most, "chat_template_kwargs": { "enable_thinking": false },
        "response_format": { "type": "json_schema", "json_schema": { "name": "out", "schema": schema } } }).to_string();
    let v = engine::post_json(PORT, "/v1/chat/completions", &body, Duration::from_secs(45)).ok()?;
    serde_json::from_str(v["choices"][0]["message"]["content"].as_str()?).ok()
}
/// `least`: less sure than this, its answer isn't used. It only gets less sure as it writes, so then it
/// stops there (one went on for 5 s to come out 10% sure, 2026-12-23).
fn ask(least: f32, s: impl FnOnce() -> Option<String>) -> Option<Read> {
    ask_from("", least, false, s)
}
thread_local! {
    /// The last question on this thread got no answer: it couldn't be loaded, or took too long.
    static NO_ANSWER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// It was asked and didn't answer, which is something else than having nothing to do for it.
pub(super) fn no_answer() -> bool {
    NO_ANSWER.get()
}
pub(super) fn forget_no_answer() {
    NO_ANSWER.set(false);
}
/// `start`: its answer begins with this. `talks`: what it says in its own words is written to the end,
/// when it's sure that saying something is the answer.
fn ask_from(start: &str, least: f32, talks: bool, s: impl FnOnce() -> Option<String>) -> Option<Read> {
    forget_no_answer();
    if !on() {
        return None;
    }
    let t0 = Instant::now();
    AHEAD_OF.fetch_add(1, Ordering::SeqCst);
    if !up() {
        NO_ANSWER.set(true);
        return None;
    }
    let s = s()?;
    let prompt = format!("{}<|im_end|>\n<|im_start|>assistant\n{start}", prompt(&s));
    given(Some(&prompt));
    let body = json!({ "prompt": prompt, "n_predict": if can("long") { 240 } else { 120 }, "temperature": 0, "stop": ["<|im_end|>"], "n_probs": 1, "cache_prompt": true, "stream": true }).to_string();
    let (mut lp, mut text, mut n, mut end) = (0.0f64, start.to_string(), 0, json!({}));
    let mut pick = (!start.is_empty()).then_some(1.0f32);
    let (mut first, mut cut) = (None, false);
    let got = engine::stream(PORT, "/completion", &body, Duration::from_secs(20), &mut |v| {
        first.get_or_insert_with(|| t0.elapsed());
        text += v["content"].as_str().unwrap_or_default();
        for c in v["completion_probabilities"].as_array().into_iter().flatten() {
            lp += chance(c);
            n += 1;
        }
        if pick.is_none() && text.contains(['|', '\n']) {
            pick = Some(lp.exp() as f32);
        }
        if v["stop"] == true {
            end = v["timings"].clone();
            return false;
        }
        if talks && text.starts_with("say |") && pick.is_some_and(|p| p >= LEAST) {
            return text.len() < 260;
        }
        cut = (lp.exp() as f32) < least;
        !cut
    });
    if let Err(e) = got {
        super::agent::log(&format!("mind: {e}"));
        NO_ANSWER.set(true);
        return None;
    }
    let took = t0.elapsed();
    super::agent::log(&format!(
        "mind: {} tokens left to read, first word after {} ms; wrote {n} in {} ms{}",
        end["prompt_n"].as_u64().map_or("?".into(), |n| n.to_string()), first.unwrap_or(took).as_millis(), (took - first.unwrap_or(took)).as_millis(), if cut { ", too unsure to go on" } else { "" }
    ));
    let lines: Vec<String> = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).take(12).collect();
    if lines.is_empty() {
        return None;
    }
    let sure = lp.exp() as f32;
    Some(Read { lines, sure, pick: pick.unwrap_or(sure), took })
}

/// What a line asks for: ("win_close", [("app", "Chrome")]). A correction ("fix | …") is the order it corrects to.
pub fn parse(line: &str) -> (String, Vec<(String, String)>) {
    let l = line.strip_prefix("fix | ").unwrap_or(line);
    let mut parts = l.split(" | ");
    let act = parts.next().unwrap_or("").trim().to_string();
    (act, parts.filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect())
}
/// What one token of its answer had for a chance.
fn chance(c: &serde_json::Value) -> f64 {
    c["logprob"].as_f64().or_else(|| c["probs"][0]["prob"].as_f64().map(|p| p.max(1e-9).ln())).unwrap_or(0.0)
}

/// Its lines as steps for tasks.rs.
pub fn steps(r: &Read, heard: &str) -> Vec<Step> {
    r.lines.iter().map(|l| parse(l)).map(|(intent, slots)| Step { said: heard.to_string(), intent, slots, sure: r.sure }).collect()
}
/// Its answers that aren't something to do: they're about his question, or not for him.
pub fn talk(act: &str) -> bool {
    ["none", "think", "look", "ask", "yes", "no", "pick", "answer", "say", "remember", "recall", "forget"].contains(&act)
}

/// A guess worth asking about. "Click Archive?" or "Clear the text?" for "sort it out" isn't: what you
/// meant is the better question.
pub fn worth_asking(r: &Read) -> bool {
    r.sure >= 0.6 || !r.lines.iter().any(|l| ["click", "clear_text", "send", "fix_text", "fill", "type", "look", "shutdown", "restart", "signout", "empty_bin", "file_trash", "none"].contains(&parse(l).0.as_str()))
}

/// He had no idea what you meant, and asks.
pub const MORE: &str = "What would you like me to do?";
/// What you added to a sentence he couldn't place: on its own when that's an order, else the two
/// together ("the thing from yesterday" + "send it to my phone").
fn clarified(heard: &str, more: &str) -> super::tasks::Did {
    use super::tasks::{self, Did};
    let both = format!("{}, {more}", heard.trim_end_matches(['.', '?', '!']));
    let mut best: Option<(Read, &str)> = None;
    for t in [both.as_str(), more] {
        // (lower than for a first try: under 0.8 he asks before he does it anyway)
        let Some(r) = read_from(t, 0.2) else { continue };
        let real = r.lines.iter().all(|l| !talk(&parse(l).0) && !["next", "end"].contains(&parse(l).0.as_str()));
        if real && best.as_ref().is_none_or(|b| r.sure > b.0.sure) {
            best = Some((r, t));
        }
    }
    let Some((r, t)) = best else { return Did::Model };
    let (sure, steps) = (r.sure, steps(&r, t));
    let q: Option<Vec<String>> = steps.iter().map(|s| tasks::question(s).map(|q| q.trim_end_matches('?').to_string())).collect();
    let go = move || {
        let mut last = Did::Model;
        for s in &steps {
            last = tasks::run(s);
            if !matches!(last, Did::Done(_) | Did::Opened(_)) {
                break;
            }
        }
        last
    };
    match q {
        _ if sure >= 0.8 => go(),
        Some(q) => tasks::yes_or_no(&format!("{}?", q.join(", then ")), go),
        None => Did::Model,
    }
}

/// You answered his question ("Close which? 1. Gmail, 2. Outlook"): what that comes to.
pub fn answer_to(heard: &str, reply: &str, q: &str) -> super::tasks::Did {
    use super::tasks::Did;
    if q == MORE {
        return clarified(heard, reply);
    }
    asked(q);
    let Some(r) = read(reply) else { return Did::Model };
    if r.sure < 0.6 {
        return Did::Model;
    }
    let (act, slots) = parse(&r.lines[0]);
    let r = match act.as_str() {
        "no" | "none" => return Did::Cant("OK, I left it.".into()),
        // a choice: what was asked, with that one named
        "pick" => {
            let n: usize = slots.iter().find(|s| s.0 == "n").and_then(|s| s.1.trim().parse().ok()).unwrap_or(0);
            let Some(c) = choices(q).into_iter().nth(n.wrapping_sub(1)) else { return Did::Model };
            match read(&format!("{heard} {c}")) {
                Some(r) if r.sure >= 0.6 && !talk(&parse(&r.lines[0]).0) => r,
                _ => return Did::Model,
            }
        }
        a if talk(a) => return Did::Model,
        _ => r,
    };
    let mut last = Did::Model;
    for s in steps(&r, reply) {
        last = super::tasks::run(&s);
        if !matches!(last, Did::Done(_) | Did::Opened(_)) {
            break;
        }
    }
    last
}
/// "Close which? 1. Gmail, 2. Outlook" → ["Gmail", "Outlook"]
fn choices(q: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, part) in q.split(|c: char| c.is_ascii_digit()).enumerate().skip(1) {
        let p = part.trim_start_matches(['.', ')']).trim().trim_end_matches([',', '?', '.']).trim();
        if !p.is_empty() && i <= 9 {
            out.push(p.to_string());
        }
    }
    out
}

/// For voice.rs's test: what it makes of `heard` on a made-up screen. `before`: "said > what came of it".
#[cfg(test)]
pub fn on_a_test_screen(heard: &str, before: &str) -> Option<Read> {
    *BEFORE.lock().unwrap() = before.split_once(" > ").map(|(y, c)| format!("you \"{y}\" > {c}")).into_iter().collect();
    let screen = std::env::var("SCREEN").unwrap_or("front: Brave | Inbox - Gmail\nopen: Brave (YouTube, Docs, Calendar), Teams (General), Notepad (notes.txt), File Explorer (Downloads)\nview: button Compose | link Inbox | link Sent | link Drafts | edit Search mail | button Settings | button Reply | button Forward | button Archive | button Delete | tab Primary | tab Promotions | button Refresh page".into());
    *AHEAD.lock().unwrap() = Some((Instant::now(), crate::win::foreground_hwnd(), screen, Vec::new()));
    read_or_talk(heard, LEAST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_when_unused() {
        let t = Instant::now();
        let later = t + WRITE_IDLE;
        assert!(unused(Some(t), false, later));
        assert!(!unused(Some(t), true, later)); // he's listening: it has to be there
        assert!(!unused(Some(t), false, later - Duration::from_secs(1)));
        assert!(!unused(None, false, later));
    }

    #[test]
    fn the_newest_round_answers() {
        let f = |v: &[&str]| newest(v.iter().map(PathBuf::from).collect()).map(|p| p.to_string_lossy().to_string());
        assert_eq!(f(&["deskbud-mind-r10.gguf", "deskbud-mind-r12.gguf"]).as_deref(), Some("deskbud-mind-r12.gguf"));
        assert_eq!(f(&["my-own.gguf", "deskbud-mind-r12.gguf"]).as_deref(), Some("my-own.gguf"));
        assert_eq!(f(&[]), None);
    }

    /// What you name is shown to him, wherever it is in the window; the rest of the view stays put.
    #[test]
    fn named_controls_come_into_view() {
        let v: Vec<String> = (1..=25).map(|i| format!("button Item {i}")).collect();
        let s = format!("front: Word | Report\nopen: -\nview: {}", v.join(" | "));
        let more: Vec<String> = ["button Export as PDF", "menu item Print Preview", "link Terms of Service", "button 共有"].map(String::from).to_vec();
        let got = bring(&s, &more, "can you export this as a pdf");
        assert!(got.ends_with("button Item 24 | button Export as PDF") && got.starts_with(&s[..s.len() - 20]), "{got}");
        assert_eq!(got.split(" | ").count(), s.split(" | ").count());
        // nothing named, or nothing left over: as it was
        assert_eq!(bring(&s, &more, "turn it up a bit"), s);
        assert_eq!(bring(&s, &[], "export as pdf"), s);
        assert!(bring(&s, &more, "これを共有して").ends_with("button 共有"));
        // one you named that's in view already isn't pushed out
        assert!(bring(&s, &more, "item 25 or the print preview").contains("button Item 25"));
    }

    /// Stopping once it's too unsure changes nothing that's done. Only reads: nothing is done.
    /// Needs a Mind: cargo test ... stops_early -- --ignored --nocapture
    #[test]
    #[ignore]
    fn stops_early() {
        let all = std::fs::read_to_string("../ml/mind/r10_test.txt").unwrap().replace("\r\n", "\n");
        let cases: Vec<String> = all.split("\n\n").filter_map(|b| Some(b.split_once("\n=> ")?.0.lines().filter(|l| !l.starts_with('#')).collect::<Vec<_>>().join("\n"))).collect();
        let (mut full, mut cut, mut stopped, mut wrong) = (0, 0, 0, 0);
        for c in cases.iter().step_by((cases.len() / 40).max(1)) {
            ask(0.0, || Some(c.clone())); // (read already, so only the writing is compared)
            let a = ask(0.0, || Some(c.clone())).unwrap();
            let b = ask(LEAST, || Some(c.clone()));
            let same = if a.sure >= LEAST { b.as_ref().is_some_and(|b| b.lines == a.lines && (b.sure - a.sure).abs() < 0.02) } else { b.as_ref().is_none_or(|b| b.sure < LEAST) };
            wrong += usize::from(!same);
            if a.sure < LEAST {
                stopped += 1;
                full += a.took.as_millis();
                cut += b.as_ref().map_or(0, |b| b.took.as_millis());
                println!("EARLY {:.0}% {} ms → {} ms {:?}", a.sure * 100.0, a.took.as_millis(), b.map_or(0, |b| b.took.as_millis()), a.lines);
            } else if !same {
                println!("EARLY DIFFERENT {:?} {:?}", a.lines, b.map(|b| b.lines));
            }
        }
        println!("EARLY {stopped} unsure: {full} → {cut} ms in all; {wrong} came out different");
        assert_eq!(wrong, 0);
    }

    /// How long it takes to understand what's said, without and with the screen read ahead. Only reads:
    /// nothing is done. Needs a Mind: cargo test ... ahead_or_not -- --ignored --nocapture
    #[test]
    #[ignore]
    fn ahead_or_not() {
        let said = ["which apps do i have open", "get me the calculator", "close the browser", "make it a bit louder", "what tabs have i got open", "open my downloads folder"];
        let screen = |i: usize| format!("front: Brave | Inbox - Gmail {i}\nopen: Brave (YouTube {i}, Docs, Calendar), Teams (General), Notepad, File Explorer (Downloads)\nview: button Compose | link Inbox | link Starred | link Sent | link Drafts | edit Search mail | button Settings | button Reply {i} | button Forward | link Invoice 2041 is overdue | link Lunch on Thursday | link Build failed on main | link Your boarding pass | button Archive | button Delete | tab Primary | tab Promotions | tab Social | link More | button Refresh page | check Select all | button Older | button Newer");
        let mut same = 0;
        for (i, t) in said.iter().enumerate() {
            let full = |s: &str| format!("{}\nasked: -\nheard: {t}", start(s));
            // (the first lines too, or the second go would find them read)
            let other = ask(0.0, || Some(full(&format!("front: Notepad | {i}\nopen: -\nview: -")))).unwrap();
            drop(other);
            let cold = ask(0.0, || Some(full(&screen(i)))).unwrap();
            ask(0.0, || Some(full(&format!("front: Word | {i}\nopen: -\nview: -")))).unwrap();
            let n = AHEAD_OF.fetch_add(1, Ordering::SeqCst) + 1;
            let a = Instant::now();
            read_ahead(&screen(i), n);
            let a = a.elapsed();
            let warm = ask(0.0, || Some(full(&screen(i)))).unwrap();
            same += usize::from(cold.lines == warm.lines);
            println!("AHEAD {t}: {} ms → {} ms ({} ms ahead); {:?} {:.0}% / {:?} {:.0}%", cold.took.as_millis(), warm.took.as_millis(), a.as_millis(), cold.lines, cold.sure * 100.0, warm.lines, warm.sure * 100.0);
        }
        println!("AHEAD the same answer {same} of {}", said.len());
        // the screen changes while it's being read: the order doesn't wait for the old one
        let n = AHEAD_OF.fetch_add(1, Ordering::SeqCst) + 1;
        let h = std::thread::spawn(move || read_ahead(&screen(77), n));
        std::thread::sleep(Duration::from_millis(400));
        let r = ask(0.0, || Some("front: Notepad | notes\nopen: -\nview: button File\nbefore: -\nlearned: -\nasked: -\nheard: close it".into())).unwrap();
        println!("AHEAD changed screen: {} ms {:?}", r.took.as_millis(), r.lines);
        h.join().unwrap();
        // stopped halfway, and on again: nothing is read twice; nor after an order on the same screen
        let go = move |i: usize| {
            let n = AHEAD_OF.fetch_add(1, Ordering::SeqCst) + 1;
            let t = Instant::now();
            read_ahead(&screen(i), n);
            t.elapsed().as_millis()
        };
        let h = std::thread::spawn(move || go(78));
        std::thread::sleep(Duration::from_millis(1500));
        hold_off();
        let first = h.join().unwrap();
        let (rest, again) = (go(78), go(78));
        let r = ask(0.0, || Some(format!("{}\nasked: -\nheard: close the browser", start(&screen(78))))).unwrap();
        println!("AHEAD stopped after {first} ms, the rest {rest} ms, once more {again} ms, the order {} ms, after it {} ms", r.took.as_millis(), go(78));
    }

    /// What he makes of many orders on a made-up screen. Only reads: nothing is done. MIND_ORDERS: a file
    /// of `what's said <TAB> regex-free start of the first line, or several with "/"`.
    /// Needs a Mind: cargo test ... reads_orders -- --ignored --nocapture
    #[test]
    #[ignore]
    fn reads_orders() {
        let screen = "front: Brave | Inbox - Gmail\nopen: Brave (YouTube, Docs, Calendar), Teams (General), Notepad (notes.txt), File Explorer (Downloads)\nview: button Compose | link Inbox | link Sent | link Drafts | edit Search mail | button Settings | button Reply | button Forward | button Archive | button Delete | tab Primary | tab Promotions | button Refresh page";
        let other = std::env::var("MIND_SCREEN").map(|s| s.replace(" / ", "\n")).ok(); // ("front: File Explorer | Taxes / open: - / view: -")
        let screen = other.as_deref().unwrap_or(screen);
        let (mut right, mut all, mut unsure) = (0, 0, 0);
        for l in std::fs::read_to_string(std::env::var("MIND_ORDERS").unwrap()).unwrap().lines() {
            let Some((t, want)) = l.split_once('\t') else { continue };
            let Some(r) = ask(0.0, || Some(format!("{}\nasked: -\nheard: {t}", start(screen)))) else { println!("ORDER none\t{t}"); continue };
            let got = r.lines.join(" // ");
            let ok = want.split('/').any(|w| w.split('+').all(|p| got.contains(p.trim())));
            all += 1;
            right += usize::from(ok);
            unsure += usize::from(r.sure < LEAST);
            println!("ORDER {}\t{:.0}%\t{} ms\t{t}\t{got}\t{}", if ok { "ok" } else if r.sure < LEAST { "unsure" } else { "WRONG" }, r.sure * 100.0, r.took.as_millis(), if ok { "" } else { want });
        }
        println!("ORDER {right} of {all} right, {unsure} unsure");
        stop();
    }

    #[test]
    fn a_dont_further_on_asks_first() {
        let sure = |t: &str, l: &[&str]| as_said(t, Read { lines: l.iter().map(|x| x.to_string()).collect(), sure: 0.95, pick: 0.95, took: Duration::ZERO }).unwrap().sure;
        assert!(sure("put four guests, and don't book it yet", &["fill | box=Guests | text=4", "click | q=Reserve"]) < 0.8);
        assert!(sure("write i'm late to anna but do not send it", &["message | to=Anna | text=i'm late"]) < 0.8);
        assert!(sure("put four guests, and don't book it yet", &["fill | box=Guests | text=4"]) > 0.9);
        assert!(sure("close notepad and don't save it", &["win_close | app=Notepad | save=no"]) > 0.9);
        assert!(sure("put four guests and reserve it", &["fill | box=Guests | text=4", "click | q=Reserve"]) > 0.9);
    }
    #[test]
    fn never_the_opposite() {
        let r = |l: &str, sure: f32| Read { lines: vec![l.into()], sure, pick: sure, took: Duration::ZERO };
        let said = |t: &str, l: &str| as_said(t, r(l, 0.9)).unwrap().lines[0].clone();
        for (t, l, w) in [
            ("don't close teams", "win_close | app=Teams", "say | text=OK, I won't."),
            ("No, do not send it yet.", "send", "say | text=OK, I won't."),
            ("Close all windows but keep Notepad open", "win_close | app=notepad", "win_close | but=notepad"),
            ("minimize everything except the browser please", "show_desktop", "win_min | but=browser"),
            ("close every window except word and excel", "win_close", "win_close | but=word excel"),
            // these stay
            ("close teams", "win_close | app=Teams", "win_close | app=Teams"),
            ("don't disturb me", "switch_on | what=do not disturb", "switch_on | what=do not disturb"),
            ("close all tabs except this one", "tabs_others", "tabs_others"),
            ("close all chrome windows", "win_close | app=chrome", "win_close | app=chrome"),
        ] {
            assert_eq!(said(t, l), w, "{t}");
        }
        for (t, w) in [
            ("convert 50 dollars to rupees", Some("web | q=convert 50 dollars to rupees")), ("Can you convert 12 miles into km?", Some("web | q=convert 12 miles into km")), ("how much is 200 euros in dollars", Some("web | q=how much is 200 euros in dollars")),
            ("read me the unread emails", Some("mail")), ("who sent me the last email", Some("mail")), ("any new mail?", Some("mail")),
            ("convert this pdf to word", None), ("convert 3 files to pdf", None), ("how much is left on my disk", None), ("how many files are in downloads", None), ("send the last email to anna", None), ("write a new email", None), ("read the last email from sam", None), ("show me the new photos", None),
        ] {
            assert_eq!(looked_up(t).as_deref(), w, "{t}");
        }
        crate::odd::each("looked_up", &|t: &str| { let _ = looked_up(t); let _ = looked_up(&format!("convert 5 {t} to")); });
        assert!(as_said("how do i take a screenshot", r("screenshot", 0.95)).unwrap().sure < LEAST);
        assert!(as_said("how do i turn it up", r("where | q=volume", 0.95)).unwrap().sure > LEAST);
        crate::odd::each("all_but", &|t: &str| { let _ = all_but(&format!("close all but {t}")); });
    }
    /// What the live test of 2026-12-24 got wrong.
    #[test]
    fn a_dont_he_isnt_sure_of() {
        for (t, w) in [("don't close the scratch test box", true), ("Please do not mute it", true), ("never lock the pc", true), ("don't know what to do", false), ("do not disturb", false), ("close teams", false)] {
            assert_eq!(wont(t).is_some(), w, "{t}");
        }
        crate::odd::each("wont", &|t: &str| { let _ = wont(&format!("don't {t}")); });
    }
    #[test]
    fn to_your_phone_and_do_i_have() {
        let weak = |l: &str| Read { lines: vec![l.into()], sure: 0.36, pick: 0.36, took: Duration::ZERO };
        for (t, w) in [("send me the zebra parade plan on my phone", Some("share | name=zebra parade plan | to=me")), ("Can you send my invoice file to my phone?", Some("share | name=invoice | to=me")), ("send this to my phone", None), ("send the last screenshot to my phone", None), ("send me a reminder on my phone", None), ("send the plan to anna", None)] {
            let r = as_said(t, weak("find | name=x")).unwrap();
            assert_eq!(r.lines[0].strip_prefix("find").is_none().then_some(r.lines[0].as_str()), w, "{t}");
            assert!(r.sure < 0.8, "{t}");
        }
        assert_eq!(as_said("send me the plan on my phone", Read { sure: 0.9, ..weak("share | name=plan | to=me | kind=pdf") }).unwrap().lines[0], "share | name=plan | to=me | kind=pdf");
        assert_eq!(as_said("do i have any pdfs from last week", weak("find | kind=pdf | when=last week")).unwrap().lines[0], "file_ask | ask=how many | kind=pdf | when=last week");
        assert_eq!(as_said("open the pdf from last week", weak("find | kind=pdf")).unwrap().lines[0], "find | kind=pdf");
        assert!(how_to("How do I take a screenshot?") && how_to("ok how do i mute") && !how_to("show me how to vote pdf in my folder"));
        crate::odd::each("to_phone", &|t: &str| { let _ = to_phone(&format!("send {t} to my phone")); let _ = how_to(t); });
    }

    #[test]
    fn what_he_did_is_from_his_record() {
        for t in ["did you do it", "Did you send it?", "did you already save my file", "have you saved my notes", "have you copied it", "have you replied to anna", "what did you just do", "what have you done", "is it done", "is it ready yet", "are you done", "ok did you delete my file", "didn't you print it"] {
            assert!(asks_what_i_did(t), "{t}");
        }
        for t in ["did you see the game", "did you hear what i said", "have you played chess", "have you eaten", "did you know that", "is it raining", "is it done by hand in japan", "send it", "what do you do", "what did anna do", "are you there", "save it", "did you", ""] {
            assert!(!asks_what_i_did(t), "{t}");
        }
        // never a press on "Sent", and what he says of himself isn't taken for a made-up claim
        let r = as_said("did you send it", Read { lines: vec!["click | q=Sent".into()], sure: 0.95, pick: 0.95, took: Duration::ZERO }).unwrap();
        let t = r.lines[0].strip_prefix(SAY).unwrap().to_string();
        assert!(matches!(fitting(&t, "did you send it"), Fits::Yes(_)), "{t}");
        assert!(matches!(fitting("The last thing you asked me was “x”. What came of it: i sent it.", "is it done"), Fits::Yes(_)));
        crate::odd::each("asks_what_i_did", &|t: &str| { let _ = asks_what_i_did(&format!("did you {t}")); let _ = did_i(&format!("have you {t}")); });
    }
    /// What round 10 really wrote (2026-12-29), and what may be said of it.
    #[test]
    fn only_what_it_can_know() {
        let yes = |t: &str| Fits::Yes(t.into());
        for (said, heard, w) in [
            ("That's exciting!", "i just got the job", yes("That's exciting!")),
            ("That's okay, I'll wait.", "i was going to send that email to sam but i think i'll wait", yes("That's okay, I'll wait.")),
            ("There are 24 hours in a day, and each hour has 60 minutes. So 24 × 60 = 1440 minutes total.", "how many minutes are there in a day", yes("There are 24 hours in a day, and each hour has 60 minutes. So 24 × 60 = 1440 minutes total.")),
            ("One. Two. Three.", "x", yes("One. Two.")),
            ("Octopuses have three hearts. When they swim, the m", "x", yes("Octopuses have three hearts.")),
            ("It's 5:30 PM now.", "what time is it", Fits::Time),
            ("You have about 10 hours left until midnight.", "can i finish a film", Fits::Time),
            ("Be there by 6 pm.", "x", Fits::Time),
            ("I'm sorry, but I can't help with that.", "x", Fits::No),
            ("I'll remind you tomorrow.", "x", Fits::Claims),
            ("I've sent the invoices.", "x", Fits::Claims),
            // (live, 2026-12-29: he had done nothing)
            ("I left it as a PDF, so do you need anything else?", "make it a pdf", Fits::Claims),
            ("I sent it to Anna.", "x", Fits::Claims),
            ("Okay, I just saved that for you.", "x", Fits::Claims),
            ("I've already converted the file.", "x", Fits::Claims),
            ("It's done!", "x", Fits::Claims),
            ("Done. Anything else?", "x", Fits::Claims),
            ("OK, I won't.", "x", yes("OK, I won't.")),
            ("I loved that film too!", "x", yes("I loved that film too!")),
            ("I need a nap as well.", "x", yes("I need a nap as well.")),
            ("I'm excited for you!", "x", yes("I'm excited for you!")),
            ("You're in Brave on screen 2.", "where am i", yes("You're in Brave on screen 2.")),
            ("It's closed on Sundays.", "x", yes("It's closed on Sundays.")),
            ("I paid way too much for these shoes.", "i paid way too much for these shoes", Fits::No),
            ("", "x", Fits::No),
        ] {
            assert_eq!(fitting(said, heard), w, "{said}");
        }
        crate::odd::each("fitting", &|t: &str| { let _ = fitting(t, "x"); });
    }
    #[test]
    fn a_weak_guess_isnt_asked_about() {
        let r = |sure: f32, l: &[&str]| Read { lines: l.iter().map(|x| x.to_string()).collect(), sure, pick: sure, took: Duration::ZERO };
        assert!(worth_asking(&r(0.4, &["play | q=jazz"])) && worth_asking(&r(0.7, &["click | q=Archive"])));
        assert!(!worth_asking(&r(0.45, &["click | q=Archive"])) && !worth_asking(&r(0.5, &["open | app=Word", "clear_text"])));
    }
    #[test]
    fn titles_are_short() {
        assert_eq!(short("(3) Inbox - Gmail - Google Chrome"), "Inbox - Gmail");
        assert_eq!(short("Chat | General | Contoso | someone@example.com"), "Chat");
        assert_eq!(short("YouTube - Brave"), "YouTube");
    }
    #[test]
    fn lines_are_steps() {
        assert_eq!(parse("fix | tab_close | q=Outlook"), ("tab_close".into(), vec![("q".into(), "Outlook".into())]));
        assert_eq!(parse("remind | what=call mum | when=at 6"), ("remind".into(), vec![("what".into(), "call mum".into()), ("when".into(), "at 6".into())]));
        assert_eq!(parse("mute").0, "mute");
        assert_eq!((runs("4, 7-9"), runs("none"), runs("6")), (vec![4, 7, 8, 9], vec![], vec![6]));
        assert_eq!(choices("Close which? 1. Gmail, 2. Outlook"), vec!["Gmail", "Outlook"]);
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("short", |t| { let _ = short(t); }),
            ("runs", |t| { let _ = runs(t); }),
            ("parse", |t| { let _ = parse(t); }),
            ("talk", |t| { let _ = talk(t); }),
            ("choices", |t| { let _ = choices(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}

#[cfg(test)]
mod live {
    /// Reads the real screen (never clicks or types) and asks the model: cargo test --lib mind::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn reads_this_screen() {
        for heard in ["close this tab", "open notepad", "scroll down", "mute"] {
            let t = std::time::Instant::now();
            let (s, _) = super::screen_lines().expect("front is a remote desktop");
            let took = t.elapsed();
            let count = |k: &str| s.lines().find(|l| l.starts_with(k)).map_or(0, |l| l.matches(" | ").count() + 1);
            let r = super::read(heard).expect("no answer");
            println!("{heard:?}: screen {} ms, view {} items, open {} chars; answer {} ({:.0}% sure) in {} ms", took.as_millis(), count("view:"), s.lines().nth(1).map_or(0, |l| l.len()), r.lines.iter().map(|l| super::parse(l).0).collect::<Vec<_>>().join("+"), r.sure * 100.0, r.took.as_millis());
        }
        super::stop();
    }
}
#[cfg(test)]
mod timing {
    #[test]
    #[ignore]
    fn where_the_time_goes() {
        let t = std::time::Instant::now();
        let ws = super::control::app_windows();
        println!("windows {} ms ({} of them)", t.elapsed().as_millis(), ws.len());
        for w in ws.iter().filter(|w| !w.remote) {
            let t = std::time::Instant::now();
            let n = if super::browser(w) { super::ui::browser_tabs(w.hwnd).len() } else { 0 };
            let t1 = t.elapsed();
            let v = super::ui::view(w.hwnd, super::browser(w), 25).len();
            println!("{}: tabs {n} in {} ms, view {v} in {} ms", super::name(w), t1.as_millis(), (t.elapsed() - t1).as_millis());
        }
    }
}
