//! "Tell me when…": things you ask the phone agent to keep an eye on while you're away. The
//! model only reads your ask once; after that plain code checks every few seconds, so no model
//! stays loaded. Each watch tells you once, then ends; any left after a day end on their own.
//!
//! Kept in %LOCALAPPDATA%\Deskbud\agent\watches.json, so an update or restart doesn't lose them.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use crate::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::win;

/// What can be watched (the model's `text` for the watch tool).
pub const KINDS: &[&str] = &["download", "app_closes", "cpu_idle", "battery_low", "charged", "unplugged", "plugged_in", "call_ends", "activity", "screen", "screen_gone"];
const TICK: Duration = Duration::from_secs(5);
const LIFETIME: u64 = 24 * 3600;
const MAX: usize = 8;
const PARTIAL: &[&str] = &["crdownload", "part", "partial", "tmp", "download", "opdownload"];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Watch {
    pub id: u64,
    pub what: String,
    /// a file-name word (download), an app (app_closes), or "window > words" (screen, screen_gone)
    pub name: String,
    /// a file kind (download): image, pdf, video…
    pub kind: String,
    /// a battery percent
    pub count: u32,
    /// send the file / a screenshot when it happens
    pub send: bool,
    pub shot: bool,
    pub since: u64,
}

/// What a watch has seen so far (not saved: worked out again after a restart).
#[derive(Default)]
struct Seen {
    /// download: the files in Downloads when it started; a new one's size last tick
    before: Option<HashMap<String, u64>>,
    growing: HashMap<String, (u64, u32)>,
    /// cpu_idle: recent CPU samples, and whether it was ever busy
    cpu: Vec<f32>,
    busy: bool,
    ticks: u32,
    /// call_ends / app_closes: how many ticks in a row it's been gone
    gone: u32,
    /// activity: armed once you've been away a minute (or it's locked); unplugged / plugged_in:
    /// once the opposite has been seen
    armed: bool,
    was_locked: bool,
}

fn path() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join(r"Deskbud\agent\watches.json")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

static LIST: Mutex<Vec<Watch>> = Mutex::new(Vec::new());

fn save(list: &[Watch]) {
    let _ = std::fs::write(path(), serde_json::to_string(list).unwrap_or_default());
}

/// The everyday words for a watch ("the next download", "Chrome closing").
pub fn describe(w: &Watch) -> String {
    match w.what.as_str() {
        "download" => {
            let what = if w.kind.is_empty() || w.kind == "any" { "download".to_string() } else { format!("{} download", w.kind) };
            let named = if w.name.is_empty() { String::new() } else { format!(" with “{}” in its name", w.name) };
            format!("the next {what}{named} to finish{}", if w.send { " (I'll send it)" } else { "" })
        }
        "app_closes" => format!("{} to close", w.name),
        "cpu_idle" => "the PC to go quiet (whatever's running to finish)".into(),
        "battery_low" => format!("the battery to drop to {}%", w.count),
        "charged" => format!("the battery to reach {}%", w.count),
        "unplugged" => "the charger to be unplugged".into(),
        "plugged_in" => "the charger to be plugged in".into(),
        "call_ends" => "your call to end".into(),
        "activity" => "anyone using the PC".into(),
        "screen" => {
            let (win, words) = split_screen(&w.name);
            format!("{} to show “{}”", win, words.trim_matches('"'))
        }
        "screen_gone" => {
            let (win, words) = split_screen(&w.name);
            format!("“{}” to go away in {}", words.trim_matches('"'), win)
        }
        _ => w.what.clone(),
    }
}

/// Start watching. Ok: what to tell you; Err: why it can't.
pub fn add(mut w: Watch) -> Result<String, String> {
    let mut pre: Option<String> = None;
    if !KINDS.contains(&w.what.as_str()) {
        return Err("I can't watch for that.".into());
    }
    match w.what.as_str() {
        "app_closes" => {
            if w.name.trim().is_empty() {
                return Err("Which app should I watch?".into());
            }
            let running = matching(&w.name);
            if running.is_empty() {
                return Err(format!("Nothing called “{}” is running on the PC.", w.name));
            }
            w.name = running[0].clone();
        }
        "call_ends" if !win::mic_in_use() => return Err("You're not in a call right now (nothing is using the mic).".into()),
        "screen" | "screen_gone" => {
            let (mut name, words) = split_screen(&w.name);
            if words.trim_matches('"').trim().is_empty() {
                return Err("What should I watch for? Tell me the words it will show, like “tell me when VS Code says build succeeded”.".into());
            }
            // no window named: the one in front when you asked
            if name.is_empty() {
                name = super::control::app_windows().into_iter().find(|x| !x.remote && !x.minimized).map(|x| x.app).unwrap_or_default();
            }
            let wins = screen_windows(&name);
            if wins.is_empty() {
                return Err(format!("Nothing called “{name}” is open on the PC, so there's nothing to watch."));
            }
            let now = wins.iter().take(3).any(|x| shows(&window_words(x), &words));
            let app = wins[0].app.clone();
            w.name = format!("{name} > {words}");
            if w.what == "screen_gone" && !now {
                return Err(format!("{app} doesn't show “{}” right now, so it's already gone.", words.trim_matches('"')));
            }
            if w.what == "screen" && now {
                pre = Some(format!("{app} already shows “{}”. I'll tell you the next time it does (after it goes away).", words.trim_matches('"')));
            }
        }
        "battery_low" => {
            let (has, pct, _) = win::battery();
            if !has {
                return Err("This PC has no battery.".into());
            }
            if w.count == 0 || w.count >= 100 {
                w.count = 20;
            }
            if pct <= w.count as u8 {
                return Err(format!("It's already at {pct}%."));
            }
        }
        "charged" => {
            let (has, pct, _) = win::battery();
            if !has {
                return Err("This PC has no battery.".into());
            }
            if w.count == 0 || w.count > 100 {
                w.count = 100;
            }
            if pct as u32 >= w.count.min(99) {
                return Err(format!("It's already at {pct}%."));
            }
        }
        "unplugged" | "plugged_in" => {
            let (has, pct, ac) = win::battery();
            if !has {
                return Err("This PC has no battery: it's always plugged in.".into());
            }
            // already so: watch for the next time (it fires only after the opposite has been seen)
            if (w.what == "unplugged" && !ac) || (w.what == "plugged_in" && ac) {
                let now = if ac { "plugged in" } else { "on battery" };
                let next = if w.what == "unplugged" { "unplugged (after it's plugged back in)" } else { "plugged in again (after it's unplugged)" };
                pre = Some(format!("It's {now} right now ({pct}%). I'll tell you the next time it's {next}."));
            }
        }
        _ => {}
    }
    let mut list = LIST.lock().unwrap();
    if list.len() >= MAX {
        return Err(format!("I'm already watching {MAX} things. Send /watches to see them and stop one."));
    }
    w.id = list.iter().map(|x| x.id).max().unwrap_or(0) + 1;
    w.since = now();
    let say = match pre {
        Some(p) => format!("👀 {p}"),
        None => format!("👀 Watching for {}. I'll message you here.", describe(&w)),
    };
    super::agent::log(&format!("watch {}: {:?}", w.id, w));
    list.push(w);
    save(&list);
    Ok(say)
}

pub fn list() -> Vec<Watch> {
    LIST.lock().unwrap().clone()
}

pub fn stop(id: u64) -> Option<Watch> {
    let mut list = LIST.lock().unwrap();
    let k = list.iter().position(|w| w.id == id)?;
    let w = list.remove(k);
    save(&list);
    Some(w)
}

/// "vs code > build succeeded" → ("vs code", "build succeeded"); no window → ("", words).
pub fn split_screen(name: &str) -> (String, String) {
    match name.split_once('>') {
        Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
        None => (String::new(), name.trim().to_string()),
    }
}

/// The windows a screen watch means (never a remote desktop's).
fn screen_windows(name: &str) -> Vec<super::control::AppWin> {
    let n = name.trim().to_lowercase();
    if n.is_empty() {
        return Vec::new();
    }
    super::control::app_windows().into_iter().filter(|w| !w.remote && (w.app.to_lowercase().contains(&n) || w.title.to_lowercase().contains(&n) || w.exe.to_lowercase().contains(&n))).collect()
}

/// Everything a window shows as words: its title and its controls' text (read, never logged).
fn window_words(w: &super::control::AppWin) -> String {
    format!("{}\n{}", w.title, super::doer::window_text(w.hwnd)).to_lowercase()
}

/// Words that say nothing about what to look for ("a message from Sunny" → "sunny").
const FILLER: &[&str] = &["a", "an", "the", "message", "messages", "from", "notification", "word", "words", "text", "saying", "says", "that", "with", "new", "any", "some", "to", "of", "is", "it", "in", "on", "me", "my"];

/// The window's words have it: a quoted phrase exactly, else every word that says something.
fn shows(text_low: &str, words: &str) -> bool {
    let w = words.trim().to_lowercase();
    if w.len() > 2 && w.starts_with('"') && w.ends_with('"') {
        return text_low.contains(w.trim_matches('"').trim());
    }
    let key: Vec<&str> = w.split(|c: char| !c.is_alphanumeric() && c != '%').filter(|x| !x.is_empty() && !FILLER.contains(x)).collect();
    if key.is_empty() {
        return !w.is_empty() && text_low.contains(&w);
    }
    let tw: std::collections::HashSet<&str> = text_low.split(|c: char| !c.is_alphanumeric() && c != '%').collect();
    key.iter().all(|k| tw.contains(k))
}

/// Does that window show these words (auto.rs)? None: it isn't open. "": the one in front.
pub fn screen_says(name: &str, words: &str) -> Option<bool> {
    let wins = if name.is_empty() {
        let f = win::foreground_hwnd();
        super::control::app_windows().into_iter().filter(|w| w.hwnd == f && !w.remote).collect()
    } else {
        screen_windows(name)
    };
    (!wins.is_empty()).then(|| wins.iter().take(3).any(|w| shows(&window_words(w), words)))
}

/// Process names (without .exe) of running programs whose name has this word.
fn matching(name: &str) -> Vec<String> {
    let want = name.trim().to_lowercase().replace(' ', "").trim_end_matches(".exe").to_string();
    let want = match want.as_str() {
        "vscode" | "visualstudiocode" => "code".to_string(),
        "teams" | "microsoftteams" => "ms-teams".to_string(),
        "word" => "winword".to_string(),
        "outlook" => "olk".to_string(),
        w => w.to_string(),
    };
    let mut out: Vec<String> = processes().into_iter().filter(|p| p.contains(&want)).collect();
    out.sort();
    out.dedup();
    out
}

fn processes() -> Vec<String> {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    let mut out = Vec::new();
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut e).is_ok();
            while ok {
                let n = String::from_utf16_lossy(&e.szExeFile[..e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0)]).to_lowercase();
                out.push(n.trim_end_matches(".exe").to_string());
                ok = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = windows::Win32::Foundation::CloseHandle(snap);
        }
    }
    out
}

fn downloads() -> HashMap<String, u64> {
    std::fs::read_dir(win::downloads_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let md = e.metadata().ok()?;
            md.is_file().then(|| (e.file_name().to_string_lossy().to_string(), md.len()))
        })
        .collect()
}

/// What happened: the message, and a file to send with it.
struct Fired {
    say: String,
    file: Option<PathBuf>,
}

/// One look at one watch. Some: it happened (or can't any more).
fn check(w: &Watch, s: &mut Seen, cpu: f32) -> Option<Fired> {
    s.ticks += 1;
    let say = |t: String| Some(Fired { say: t, file: None });
    match w.what.as_str() {
        "download" => {
            let now = downloads();
            let before = s.before.get_or_insert_with(|| now.clone());
            for (name, size) in &now {
                let ext = name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
                if before.contains_key(name) || *size == 0 || PARTIAL.contains(&ext.as_str()) {
                    continue;
                }
                let p = win::downloads_dir().join(name);
                if !super::agent::kind_matches(&w.kind, &p) || !super::agent::name_matches(&w.name, &p) {
                    continue;
                }
                // finished: the same size two looks running, and no partial file of it left
                let still = now.keys().any(|k| k.starts_with(name.as_str()) && k != name);
                let g = s.growing.entry(name.clone()).or_insert((*size, 0));
                if g.0 == *size && !still {
                    g.1 += 1;
                } else {
                    *g = (*size, 0);
                }
                if g.1 >= 2 {
                    return Some(Fired { say: format!("✅ {name} finished downloading ({}).", super::agent::size_words(*size)), file: w.send.then_some(p) });
                }
            }
            None
        }
        "app_closes" => {
            if processes().iter().any(|p| *p == w.name) {
                s.gone = 0;
                None
            } else {
                s.gone += 1;
                (s.gone >= 2).then(|| Fired { say: format!("✅ {} has closed.", w.name), file: None })
            }
        }
        "cpu_idle" => {
            // its own indexing would keep the PC busy: it waits while this one's on
            super::index::yield_now();
            s.cpu.push(cpu);
            if s.cpu.len() > 6 {
                s.cpu.remove(0);
            }
            if cpu >= 35.0 {
                s.busy = true;
            }
            let avg = s.cpu.iter().sum::<f32>() / s.cpu.len() as f32;
            if s.busy && s.cpu.len() == 6 && avg < 15.0 {
                return say(format!("✅ The PC has gone quiet (CPU {avg:.0}% for the last 30 s), so whatever was running looks finished."));
            }
            if !s.busy && s.ticks >= 24 {
                return say(format!("The PC hasn't been busy since you asked (CPU about {avg:.0}%), so there's nothing to wait for. I've stopped watching."));
            }
            None
        }
        "battery_low" => {
            let (_, pct, charging) = win::battery();
            (!charging && pct as u32 <= w.count).then(|| Fired { say: format!("🪫 The battery is down to {pct}% and it's not charging."), file: None })
        }
        "charged" => {
            let (_, pct, _) = win::battery();
            (pct as u32 >= w.count.min(99)).then(|| Fired { say: format!("🔋 The battery is at {pct}%."), file: None })
        }
        // a change, not a state: armed once the opposite is seen, so asking while it's already so
        // waits for the next time
        "unplugged" => {
            let (has, pct, ac) = win::battery();
            if ac {
                s.armed = true;
            }
            (has && s.armed && !ac).then(|| Fired { say: format!("🔌 The charger was unplugged (battery {pct}%)."), file: None })
        }
        "plugged_in" => {
            let (_, pct, ac) = win::battery();
            if !ac {
                s.armed = true;
            }
            (s.armed && ac).then(|| Fired { say: format!("🔌 The charger is plugged in (battery {pct}%)."), file: None })
        }
        // the window's words, every other tick (reading a big window takes a moment); a change, not a
        // state: "screen" fires once the words come after a look without them, "screen_gone" once
        // they leave after a look with them
        "screen" | "screen_gone" => {
            if s.ticks % 2 == 0 {
                return None;
            }
            let (name, words) = split_screen(&w.name);
            let wins = screen_windows(&name);
            if wins.is_empty() {
                s.gone += 1;
                return (s.gone >= 3).then(|| Fired { say: format!("{name} closed, so I stopped watching for {}.", describe(w)), file: None });
            }
            s.gone = 0;
            let now = wins.iter().take(3).any(|x| shows(&window_words(x), &words));
            let app = &wins[0].app;
            let shown = words.trim_matches('"');
            if w.what == "screen" {
                if !now {
                    s.armed = true;
                }
                (now && s.armed).then(|| Fired { say: format!("👀 {app} shows “{shown}” now."), file: None })
            } else {
                if now {
                    s.armed = true;
                }
                (!now && s.armed).then(|| Fired { say: format!("✅ “{shown}” is gone from {app}."), file: None })
            }
        }
        "call_ends" => {
            if win::mic_in_use() {
                s.gone = 0;
                None
            } else {
                s.gone += 1;
                (s.gone >= 2).then(|| Fired { say: "✅ Your call has ended (nothing is using the mic now).".into(), file: None })
            }
        }
        "activity" => {
            let locked = win::is_locked();
            let idle = win::your_idle_ms();
            if locked || idle >= 60_000 {
                s.armed = true;
            }
            let unlocked = s.was_locked && !locked;
            s.was_locked = locked;
            if s.armed && (unlocked || (!locked && idle < 10_000)) {
                let how = if unlocked { "it was just unlocked" } else { "the keyboard or mouse was just used" };
                return say(format!("👀 Someone is using your PC: {how}."));
            }
            None
        }
        _ => say(format!("I stopped watching for {}.", w.what)),
    }
}

pub fn setup() {
    let saved: Vec<Watch> = std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    *LIST.lock().unwrap() = saved.into_iter().filter(|w| now().saturating_sub(w.since) < LIFETIME).collect();
    std::thread::spawn(|| {
        let mut seen: HashMap<u64, Seen> = HashMap::new();
        let mut sampler = win::CpuSampler::new();
        loop {
            std::thread::sleep(TICK);
            let list = list();
            if list.is_empty() {
                seen.clear();
                continue;
            }
            let cpu = if list.iter().any(|w| w.what == "cpu_idle") { sampler.sample() } else { 0.0 };
            for w in list {
                if now().saturating_sub(w.since) >= LIFETIME {
                    stop(w.id);
                    super::agent::tell(&format!("⌛ I stopped watching for {} after a day.", describe(&w)));
                    continue;
                }
                let s = seen.entry(w.id).or_default();
                let Some(f) = check(&w, s, cpu) else { continue };
                stop(w.id);
                seen.remove(&w.id);
                super::agent::log(&format!("watch {} fired: {}", w.id, f.say));
                super::agent::tell(&f.say);
                if let Some(p) = f.file {
                    super::agent::send_path(&p);
                }
                if w.shot {
                    super::agent::send_screen();
                }
                if w.what == "activity" {
                    super::agent::offer_lock();
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(what: &str) -> Watch {
        Watch { id: 0, what: what.into(), name: String::new(), kind: String::new(), count: 0, send: false, shot: false, since: 0 }
    }

    /// How long reading each open window's words takes (prints times and sizes only, no words).
    #[test]
    #[ignore]
    fn screen_read_speed() {
        for w in super::super::control::app_windows().into_iter().filter(|w| !w.remote) {
            let t0 = std::time::Instant::now();
            let n = window_words(&w).chars().count();
            eprintln!("{:20} minimized={:5} {:6} chars in {:.2} s", w.app, w.minimized, n, t0.elapsed().as_secs_f32());
        }
    }

    /// A screen watch for real, on the checks the app runs: WATCH_KIND=screen|screen_gone
    /// WATCH_NAME="window > words". Prints what it would message (at most 3 min).
    #[test]
    #[ignore]
    fn screen_live() {
        let x = Watch { name: std::env::var("WATCH_NAME").unwrap(), ..w(&std::env::var("WATCH_KIND").unwrap()) };
        let mut s = Seen::default();
        let t0 = std::time::Instant::now();
        while t0.elapsed() < std::time::Duration::from_secs(180) {
            if let Some(f) = check(&x, &mut s, 0.0) {
                eprintln!("FIRED after {:.0} s: {}", t0.elapsed().as_secs_f32(), f.say);
                return;
            }
            std::thread::sleep(TICK);
        }
        panic!("never fired");
    }

    #[test]
    fn screen_words() {
        assert_eq!(split_screen("vs code > build succeeded"), ("vs code".into(), "build succeeded".into()));
        assert_eq!(split_screen("done"), ("".into(), "done".into()));
        let page = "teams\nchat\nsunny: are you free?\nbuild succeeded in 4.2 s";
        assert!(shows(page, "a message from Sunny"));
        assert!(shows(page, "build succeeded"));
        assert!(!shows(page, "build failed"));
        assert!(shows(page, "\"succeeded in 4.2\""));
        assert!(!shows(page, "\"succeeded in 5\""));
        // whole words, not parts of them
        assert!(!shows("rebuilding", "build"));
        assert_eq!(describe(&Watch { name: "chrome > \"Uploading\"".into(), ..w("screen_gone") }), "“Uploading” to go away in chrome");
        assert_eq!(describe(&Watch { name: "vs code > build succeeded".into(), ..w("screen") }), "vs code to show “build succeeded”");
    }

    #[test]
    fn words_for_watches() {
        assert_eq!(describe(&Watch { send: true, kind: "archive".into(), ..w("download") }), "the next archive download to finish (I'll send it)");
        assert_eq!(describe(&Watch { name: "chrome".into(), ..w("app_closes") }), "chrome to close");
        assert_eq!(describe(&Watch { count: 20, ..w("battery_low") }), "the battery to drop to 20%");
    }

    #[test]
    fn quiet_after_busy_fires() {
        let mut s = Seen::default();
        let x = w("cpu_idle");
        for c in [80.0, 70.0, 60.0] {
            assert!(check(&x, &mut s, c).is_none());
        }
        let mut fired = false;
        for _ in 0..6 {
            fired |= check(&x, &mut s, 5.0).is_some();
        }
        assert!(fired);
    }

    #[test]
    fn never_busy_gives_up() {
        let mut s = Seen::default();
        let x = w("cpu_idle");
        let mut out = None;
        for _ in 0..24 {
            out = out.or(check(&x, &mut s, 4.0));
        }
        assert!(out.unwrap().say.contains("nothing to wait for"));
    }

    #[test]
    fn unknown_kinds_are_refused() {
        assert!(add(w("format_disk")).is_err());
    }
}
