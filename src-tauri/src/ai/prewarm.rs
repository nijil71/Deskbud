//! Pre-warm (Writing help → "Warm up while I type", off by default): start the text model while
//! you're writing a long message, so a Ctrl+Alt+F or Ctrl+Alt+R that follows doesn't wait for it to
//! load. Measured 2026-12-09 (4B, a 37-word Fix): a cold start adds ~2.5 s (fix done at ~10 s instead
//! of ~7.5 s); the 2B ~1.5 s. While loaded the 4B holds ~730 MB of its own (2.7 GB working set; the
//! rest is the weights file, mapped, which Windows can drop under pressure).
//!
//! It starts only when all of these hold:
//!   • you're typing a long message: LONG keys in one window with no pause over PAUSE (only keys are
//!     counted, from the same Raw Input feed as auto-fix; nothing you type is kept)
//!   • in an app where you've used text actions before (llm\used-apps.txt: exe names only)
//!   • the model fits in the RAM free right now (file size + 1300 MB, textfx pick_model)
//!   • on mains power, and not in a call (the microphone isn't in use)
//! The idle stop (3 min unused) stays; typing on after a pre-warm keeps it warm until you stop.
//!
//! A counter (llm\prewarm-stats.json) says whether it earns its RAM: warmed (pre-warms), used (a text
//! action came while it was still up), unused (stopped idle first), cold (a use that still had to
//! start the model).
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Listener};

use super::textfx;

/// Keys in one window, with no pause longer than PAUSE: a long message (about a dozen words).
const LONG: u32 = 60;
const PAUSE: Duration = Duration::from_secs(15);
/// While you type on after a pre-warm, keep the model up at most this often (a lock, not per key).
const KEEP_EVERY: Duration = Duration::from_secs(20);

fn on() -> bool {
    super::aicfg::has(super::aicfg::Feature::Prewarm)
}
/// A pre-warm is up and nothing has used it yet.
static PENDING: AtomicBool = AtomicBool::new(false);

struct Burst {
    fg: isize,
    keys: u32,
    last: Instant,
    fired: bool,
    kept: Instant,
}

fn burst() -> &'static Mutex<Burst> {
    static B: OnceLock<Mutex<Burst>> = OnceLock::new();
    B.get_or_init(|| Mutex::new(Burst { fg: 0, keys: 0, last: Instant::now(), fired: false, kept: Instant::now() }))
}

fn handle() -> &'static OnceLock<AppHandle> {
    static H: OnceLock<AppHandle> = OnceLock::new();
    &H
}

fn dir() -> PathBuf {
    super::engine::llm_dir()
}

pub fn setup(app: &AppHandle) {
    let _ = handle().set(app.clone());
    let a = app.clone();
    app.listen_any("fx:prewarm-set", move |e| {
        let on = serde_json::from_str::<Value>(e.payload()).ok().and_then(|v| v["on"].as_bool()).unwrap_or(false);
        super::aicfg::update(&a, &json!({ "prewarm": on }));
    });
}

// ------------------------------------------------------------------ typing

/// A real key went down (input thread, via autofix::on_key): quick, no I/O.
pub fn on_key(vk: u16) {
    if !on() || crate::expand::is_modifier(vk) {
        return;
    }
    let fg = crate::win::foreground_hwnd();
    let Ok(mut b) = burst().try_lock() else { return }; // never hold up your typing
    match step(&mut b, fg, Instant::now(), PENDING.load(Ordering::Relaxed)) {
        Step::Fire => {
            if let Some(app) = handle().get().cloned() {
                std::thread::spawn(move || check(&app, fg));
            }
        }
        Step::Keep => {
            std::thread::spawn(textfx::keep_warm);
        }
        Step::Nothing => {}
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    Nothing,
    /// a long message just started: see whether to pre-warm
    Fire,
    /// still typing after a pre-warm: keep the model up
    Keep,
}

/// One key in window `fg` at `now`. A new window or a pause over PAUSE starts a new message.
fn step(b: &mut Burst, fg: isize, now: Instant, pending: bool) -> Step {
    if fg != b.fg || now.duration_since(b.last) > PAUSE {
        *b = Burst { fg, keys: 0, last: now, fired: false, kept: now };
    }
    b.last = now;
    b.keys += 1;
    if b.keys >= LONG && !b.fired {
        b.fired = true;
        b.kept = now;
        Step::Fire
    } else if b.fired && pending && now.duration_since(b.kept) > KEEP_EVERY {
        b.kept = now;
        Step::Keep
    } else {
        Step::Nothing
    }
}

/// Why a pre-warm didn't start (None: it started). For the log and the tests' sake.
fn check(app: &AppHandle, fg: isize) -> Option<&'static str> {
    let why = blocked(fg);
    match why {
        None => {
            PENDING.store(true, Ordering::Relaxed);
            bump(|s| s.warmed += 1);
            eprintln!("pre-warm: starting the text model");
            textfx::prewarm_start(app);
        }
        Some(w) => eprintln!("pre-warm: not now ({w})"),
    }
    why
}

fn blocked(fg: isize) -> Option<&'static str> {
    if crate::win::foreground_hwnd() != fg {
        return Some("you switched windows");
    }
    let exe = crate::win::foreground().map(|w| crate::win::process_name(w.pid)).unwrap_or_default();
    if exe.is_empty() || !used_apps().lock().unwrap().contains(&exe) {
        return Some("no text actions used in this app yet");
    }
    let (has_battery, _, ac) = crate::win::battery();
    if has_battery && !ac {
        return Some("on battery");
    }
    if crate::win::mic_in_use() {
        return Some("in a call");
    }
    if textfx::model_up() {
        return Some("already running");
    }
    if textfx::model_that_fits().is_none() {
        return Some("not enough free RAM");
    }
    None
}

// ------------------------------------------------------------------ apps you've used it in

fn used_apps() -> &'static Mutex<HashSet<String>> {
    static U: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    U.get_or_init(|| {
        Mutex::new(std::fs::read_to_string(dir().join("used-apps.txt")).map(|s| s.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect()).unwrap_or_default())
    })
}

/// A text action was used (Ctrl+Alt+R, Ctrl+Alt+F, a buddy offer) in `exe` ("" when not from an app).
pub fn used(app: &AppHandle, exe: &str) {
    if PENDING.swap(false, Ordering::Relaxed) {
        bump(|s| s.used += 1);
        textfx::emit_status(app);
    }
    let exe = exe.trim().to_lowercase();
    if exe.is_empty() {
        return;
    }
    let mut u = used_apps().lock().unwrap();
    if u.insert(exe) {
        let mut v: Vec<&String> = u.iter().collect();
        v.sort();
        let _ = std::fs::write(dir().join("used-apps.txt"), v.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
    }
}

/// A use had to start the model.
pub fn cold_start(_app: &AppHandle) {
    bump(|s| s.cold += 1);
}

/// The model stopped (idle, or the model choice changed).
pub fn stopped(_app: &AppHandle) {
    if PENDING.swap(false, Ordering::Relaxed) {
        bump(|s| s.unused += 1);
    }
}

// ------------------------------------------------------------------ the counter

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Stats {
    warmed: u32,
    used: u32,
    unused: u32,
    cold: u32,
}

fn stats_path() -> PathBuf {
    dir().join("prewarm-stats.json")
}

fn load() -> Stats {
    std::fs::read_to_string(stats_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn bump(f: impl FnOnce(&mut Stats)) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = load();
    f(&mut s);
    if let Ok(j) = serde_json::to_string(&s) {
        let _ = std::fs::write(stats_path(), j);
    }
}

/// For Writing help.
pub fn status() -> Value {
    let s = load();
    json!({ "on": on(), "warmed": s.warmed, "used": s.used, "unused": s.unused, "cold": s.cold })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_keys(b: &mut Burst, fg: isize, t: &mut Instant, n: u32, gap_ms: u64, pending: bool) -> Vec<Step> {
        (0..n).map(|_| { *t += Duration::from_millis(gap_ms); step(b, fg, *t, pending) }).collect()
    }

    #[test]
    fn a_long_message_fires_once() {
        let mut t = Instant::now();
        let mut b = Burst { fg: 0, keys: 0, last: t, fired: false, kept: t };
        let s = type_keys(&mut b, 7, &mut t, LONG - 1, 150, false);
        assert!(s.iter().all(|x| *x == Step::Nothing), "a short message doesn't");
        assert_eq!(type_keys(&mut b, 7, &mut t, 1, 150, false), vec![Step::Fire]);
        assert!(type_keys(&mut b, 7, &mut t, 200, 150, false).iter().all(|x| *x == Step::Nothing), "once per message");
    }

    #[test]
    fn a_pause_or_another_window_starts_over() {
        let mut t = Instant::now();
        let mut b = Burst { fg: 0, keys: 0, last: t, fired: false, kept: t };
        type_keys(&mut b, 7, &mut t, LONG - 5, 150, false);
        t += PAUSE + Duration::from_secs(1);
        assert!(type_keys(&mut b, 7, &mut t, 10, 150, false).iter().all(|x| *x == Step::Nothing), "the pause reset the count");
        type_keys(&mut b, 7, &mut t, LONG - 15, 150, false);
        assert!(type_keys(&mut b, 9, &mut t, 10, 150, false).iter().all(|x| *x == Step::Nothing), "another window reset it");
    }

    #[test]
    fn typing_on_keeps_a_prewarm_up() {
        let mut t = Instant::now();
        let mut b = Burst { fg: 0, keys: 0, last: t, fired: false, kept: t };
        type_keys(&mut b, 7, &mut t, LONG, 150, false);
        // 30 s more typing at 150 ms a key, with a pre-warm pending: kept up once (every 20 s)
        let s = type_keys(&mut b, 7, &mut t, 200, 150, true);
        assert_eq!(s.iter().filter(|x| **x == Step::Keep).count(), 1);
        // not pending (used, or never started): never
        let s = type_keys(&mut b, 7, &mut t, 200, 150, false);
        assert!(s.iter().all(|x| *x == Step::Nothing));
    }
}
