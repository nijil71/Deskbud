mod backup;
mod beat;
mod calendar;
mod cc;
mod agents;
mod agentdesk;
mod desk;
mod ccnow;
mod clip;
mod convert;
mod crash;
mod dl;
mod estimate;
mod expand;
mod filedo;
mod form;
mod gh;
mod hush;
mod inbox;
mod insight;
mod input;
mod locks;
mod loose;
mod mcp;
mod media;
mod net;
mod notify;
mod reply;
mod sync;
mod ocr;
#[cfg(test)]
mod odd;
mod office;
mod picked;
mod pdf;
mod pin;
mod capture;
mod ports;
mod appicon;
mod apps;
mod bright;
mod hearing;
mod hotkeys;
mod sheet;
mod shelf;
mod trash;
mod update;
mod win;
mod skins;
mod characters;
mod ai;

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use crate::sync::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, Wry};

/// His version for logs and web requests. Local test builds name themselves here (scripts/release.mjs),
/// since their Cargo version stays the same.
pub(crate) const VERSION: &str = match option_env!("DESKBUD_TEST_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

// ------------------------------------------------------------------ shared state

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct KeepCfg {
    pub enabled: bool,
    pub threshold_s: u64,
    pub work_hours_only: bool,
    pub days: [bool; 7], // Sun..Sat
    pub start_min: u16,
    pub end_min: u16,
    pub pause_in_call: bool,
}
impl Default for KeepCfg {
    fn default() -> Self {
        KeepCfg {
            enabled: true,
            threshold_s: 210,
            work_hours_only: true,
            days: [false, true, true, true, true, true, false],
            start_min: 9 * 60,
            end_min: 18 * 60,
            pause_in_call: true,
        }
    }
}
impl KeepCfg {
    fn in_hours(&self) -> bool {
        if !self.work_hours_only {
            return true;
        }
        let (dow, h, m) = win::local_time();
        let now = h * 60 + m;
        self.days[dow as usize % 7]
            && if self.start_min <= self.end_min { now >= self.start_min && now < self.end_min } else { now >= self.start_min || now < self.end_min }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct HitRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Default)]
struct HitBox {
    /// him, and each bubble, button or list beside him: what's between them stays clickable
    rects: Vec<HitRect>,
    lock: bool, // force interactive (dragging, menu open)
    /// when the page last sent it (it resends every second). See HIT_STALE.
    at: Option<Instant>,
}

impl HitBox {
    fn takes(&self, x: f64, y: f64) -> bool {
        self.lock || self.rects.iter().any(|r| r.w > 0.0 && r.h > 0.0 && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h)
    }
}

/// With Smooth movement, the main window covers his whole screen. If the page stops sending its
/// hit box (stalled or crashed renderer, e.g. while Windows pages heavily on low memory), the last
/// box, possibly with `lock`, would keep catching every click on that screen. That's how the laptop
/// screen stopped taking clicks on 2026-12-08 while the external one kept working. Past this,
/// the window lets every click through until the page is back.
const HIT_STALE: Duration = Duration::from_secs(3);

pub struct Shared {
    keep: Mutex<KeepCfg>,
    hit: Mutex<HitBox>,
    nudge_pending: Mutex<Option<Instant>>,
    clip: Mutex<VecDeque<String>>,
    clip_skip_seq: AtomicU32,
    pins: Mutex<Vec<String>>,
    visible: AtomicBool,
    typing: AtomicBool, // count keystrokes for the type-along (setting)
    shelf_dragging: AtomicBool, // a shelf drag is running: leave the window mouse-through
    tray_keep: Mutex<Option<CheckMenuItem<Wry>>>,
    tray_dnd: Mutex<Option<CheckMenuItem<Wry>>>,
    tray_hide: Mutex<Option<MenuItem<Wry>>>,
}

type St<'a> = tauri::State<'a, Arc<Shared>>;

// ------------------------------------------------------------------ commands

/// Alerts on my phone (Telegram): see notify.rs.
#[tauri::command]
fn tg_status() -> notify::Status {
    notify::status()
}

#[tauri::command]
async fn tg_connect(token: String) -> Result<notify::Connect, String> {
    tauri::async_runtime::spawn_blocking(move || notify::connect(&token)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn tg_link_wait() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(notify::link_wait).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn tg_cancel() {
    notify::cancel_link();
}

#[tauri::command]
fn tg_set(opts: notify::Options) -> Result<(), String> {
    notify::set_options(opts)
}

/// Claude finished ("done") or needs you ("needs"): also to your phone while you're away.
#[tauri::command]
fn tg_claude(kind: String, project: String, dur: u64, message: String) {
    notify::claude(&kind, &project, dur, &message);
}

#[tauri::command]
async fn tg_test() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(notify::test).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn tg_unlink() -> Result<(), String> {
    notify::unlink()
}

/// Phone handoff, PC → phone: files (dropped on him) and text or links.
#[tauri::command]
async fn tg_send_files(paths: Vec<String>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || notify::send_files(&paths)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn tg_send_note(text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || notify::send_note(&text)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn tg_send_text_file(text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || notify::send_text_file(&text)).await.map_err(|e| e.to_string())?
}

/// The Windows "Open" dialog (several files), over the panel. Empty when cancelled.
#[tauri::command]
async fn pick_files(app: AppHandle, title: String) -> Vec<String> {
    let owner = app.get_webview_window("panel").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    // COM single-threaded on a thread of its own (pool threads may already be multithreaded)
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(win::pick_files(owner, &title));
    });
    tauri::async_runtime::spawn_blocking(move || rx.recv().unwrap_or_default()).await.unwrap_or_default()
}

#[derive(Serialize)]
struct FileInfo {
    path: String,
    name: String,
    size: u64,
    dir: bool,
    exists: bool,
}

/// Name, size and kind of each path (the Phone tab's list, before anything is sent).
#[tauri::command]
fn file_infos(paths: Vec<String>) -> Vec<FileInfo> {
    paths
        .into_iter()
        .map(|p| {
            let path = std::path::Path::new(&p);
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.clone());
            let md = std::fs::metadata(path).ok();
            FileInfo {
                size: md.as_ref().map(|m| m.len()).unwrap_or(0),
                dir: md.as_ref().is_some_and(|m| m.is_dir()),
                exists: md.is_some(),
                name,
                path: p,
            }
        })
        .collect()
}

/// Place the buddy window (screen physical px) in one SetWindowPos: position and size together.
#[tauri::command]
fn set_window_rect(app: AppHandle, x: i32, y: i32, w: i32, h: i32) -> bool {
    let Some(hwnd) = app.get_webview_window("main").and_then(|win| win.hwnd().ok()) else { return false };
    win::set_window_rect(hwnd.0 as isize, x, y, w, h)
}

#[tauri::command]
fn set_hitbox(st: St, x: f64, y: f64, w: f64, h: f64, lock: bool, more: Option<Vec<HitRect>>) {
    let mut rects = more.unwrap_or_default();
    rects.push(HitRect { x, y, w, h });
    *st.hit.lock().unwrap() = HitBox { rects, lock, at: Some(Instant::now()) };
}

#[tauri::command]
fn set_keepalive(app: AppHandle, st: St, cfg: KeepCfg) {
    if let Some(item) = st.tray_keep.lock().unwrap().as_ref() {
        let _ = item.set_checked(cfg.enabled);
    }
    *st.keep.lock().unwrap() = cfg;
    let _ = app.emit("keepalive-config", st.keep.lock().unwrap().clone());
}

#[tauri::command]
fn get_keepalive(st: St) -> KeepCfg {
    st.keep.lock().unwrap().clone()
}

/// Called by the buddy at the moment its hands "push" the cursor.
#[tauri::command]
fn do_nudge(st: St) {
    win::nudge_input();
    *st.nudge_pending.lock().unwrap() = None;
}

#[tauri::command]
fn get_monitors() -> Vec<win::Monitor> {
    win::monitors()
}

/// Save an image the panel rendered (the daily comic) into Pictures\Deskbud. Returns the full path.
#[tauri::command]
fn save_png(name: String, bytes: Vec<u8>) -> Result<String, String> {
    let dir = win::pictures_dir().join("Deskbud");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(60).collect();
    let path = dir.join(format!("{}.png", if safe.is_empty() { "deskbud-comic".to_string() } else { safe }));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// A text export (e.g. a timesheet CSV) into Documents\Deskbud. Returns the full path.
#[tauri::command]
fn save_text(name: String, ext: String, text: String) -> Result<String, String> {
    let dir = win::documents_dir().join("Deskbud");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(60).collect();
    let ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
    let path = dir.join(format!("{}.{}", if safe.is_empty() { "deskbud".to_string() } else { safe }, if ext.is_empty() { "txt".to_string() } else { ext }));
    // a UTF-8 BOM so Excel reads accented names correctly
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.as_bytes());
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
fn get_taskbars() -> Vec<win::Rect> {
    win::taskbars()
}

#[tauri::command]
fn get_windows() -> Vec<win::WinInfo> {
    win::windows()
}

#[tauri::command]
fn get_foreground() -> Option<win::WinInfo> {
    win::foreground()
}

#[tauri::command]
fn get_cursor() -> (i32, i32) {
    win::cursor_pos()
}

#[tauri::command]
fn clip_history(st: St) -> Vec<String> {
    st.clip.lock().unwrap().iter().cloned().collect()
}

#[tauri::command]
fn clip_set(st: St, text: String) -> Result<bool, String> {
    if !win::set_clipboard_text(&text) {
        return Err("Another app is using the clipboard".into());
    }
    // Don't re-record our own write as a new copy.
    st.clip_skip_seq.store(win::clipboard_seq(), Ordering::Relaxed);
    let mut c = st.clip.lock().unwrap();
    c.retain(|s| s != &text);
    c.push_front(text);
    c.truncate(30);
    Ok(true)
}

/// The Launcher's list: every app on the Start menu as (name, what opens it).
#[tauri::command]
async fn installed_apps() -> Vec<(String, String)> {
    tauri::async_runtime::spawn_blocking(ai::launcher_apps).await.unwrap_or_default()
}

/// The Launcher's pictures: what opens it → its own icon, as Windows shows it (appicon.rs).
#[tauri::command]
async fn app_icons(targets: Vec<String>) -> std::collections::HashMap<String, String> {
    tauri::async_runtime::spawn_blocking(move || appicon::of(targets)).await.unwrap_or_default()
}

/// A sum typed in the Launcher ("12*7", "15% of 80"), worked out; none when it isn't one.
#[tauri::command]
fn work_out(q: String) -> Option<String> {
    ai::work_out(&q)
}

/// A whole sentence typed in the Launcher, for Deskbud Mind: understood and done like a spoken one.
#[tauri::command]
fn typed_order(app: AppHandle, st: St, text: String) -> Result<(), String> {
    // (he answers, and may ask something: that needs him there)
    if !st.visible.load(Ordering::Relaxed) {
        apply_visibility(&app, &st, true);
    }
    ai::voice::typed(&text)
}
/// Whether sentences are understood here, the question of his that's still open, and whether the PC is
/// too low on memory for whole sentences now.
#[tauri::command]
fn typed_state() -> (bool, Option<String>, bool) {
    (ai::voice::takes_typing(), ai::voice::open_question(), ai::voice::short_of_memory())
}
#[tauri::command]
fn typing_soon() {
    ai::voice::typing_soon();
}

/// Smart clipboard's buttons: prettify / minify JSON, decode URL-encoded text, right on the clipboard.
#[tauri::command]
fn clip_transform(st: St, op: String) -> Result<(), String> {
    let (text, flags) = win::clipboard_text().ok_or("The clipboard has no text now")?;
    if clip::is_private(&text, flags) {
        return Err("That looks private, so I left it alone".into());
    }
    let out = insight::transform(&text, &op).ok_or("That doesn't work on what's on the clipboard now")?;
    if !win::set_clipboard_text(&out) {
        return Err("Couldn't write to the clipboard".into());
    }
    st.clip_skip_seq.store(win::clipboard_seq(), Ordering::Relaxed);
    let mut c = st.clip.lock().unwrap();
    c.retain(|s| s != &out);
    c.push_front(out);
    c.truncate(30);
    Ok(())
}

#[tauri::command]
fn clip_pins(st: St) -> Vec<String> {
    st.pins.lock().unwrap().clone()
}

/// Pin or unpin a clip; pins are saved (encrypted) right away.
#[tauri::command]
fn clip_pin(st: St, text: String, on: bool) -> Result<Vec<String>, String> {
    let mut p = st.pins.lock().unwrap();
    if !clip::toggle_pin(&mut p, &text, on) {
        return Err(if text.chars().count() > clip::MAX_PIN_CHARS { "That clip is too long to pin".into() } else { format!("You can pin up to {} clips", clip::MAX_PINS) });
    }
    clip::save_pins(&p)?;
    Ok(p.clone())
}

/// The plain-paste hotkey: put the clipboard's text back without its formatting, then paste it.
fn paste_plain(st: &Shared) {
    if win::remote_window(win::foreground_hwnd()) {
        return;
    }
    let Some((text, flags)) = win::clipboard_text_whole() else { return };
    // a password manager's copy stays out of Win+V and the cloud, as it asked
    if !(if flags.private() { win::set_clipboard_passing(&text) } else { win::set_clipboard_text(&text) }) {
        return;
    }
    st.clip_skip_seq.store(win::clipboard_seq(), Ordering::Relaxed);
    win::wait_keys_released(&hotkeys::held("paste"), Duration::from_millis(1500));
    win::send_ctrl_v();
}

/// Mute (true), unmute (false) or toggle (null) the microphone; returns the new state.
#[tauri::command]
async fn mic_mute(on: Option<bool>) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || win::mic_mute(on)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn mic_muted() -> Option<bool> {
    tauri::async_runtime::spawn_blocking(win::mic_muted).await.ok().flatten()
}

#[tauri::command]
fn clip_remove(st: St, text: Option<String>) {
    let mut c = st.clip.lock().unwrap();
    match text {
        Some(t) => c.retain(|s| s != &t),
        None => c.clear(),
    }
}

/// Put a clip back after Undo, at the index it had. Does not rewrite the OS clipboard.
#[tauri::command]
fn clip_restore(st: St, text: String, index: usize) {
    let mut c = st.clip.lock().unwrap();
    c.retain(|s| s != &text);
    let i = index.min(c.len());
    c.insert(i, text);
    c.truncate(30);
}

// async = runs off the main thread (ShellExecute can block briefly)
#[tauri::command]
async fn shell_open(target: String) -> bool {
    may_open(&target) && win::shell_open(&target)
}

/// A pin can be anything Win+R takes, so this only refuses links that carry code or a hidden search,
/// which are never a file, an app or a page.
fn may_open(target: &str) -> bool {
    let t = target.trim();
    if t.is_empty() || t.chars().any(char::is_control) {
        return false;
    }
    let kind = t.split_once(':').map(|(k, _)| k.to_ascii_lowercase()).unwrap_or_default();
    !["javascript", "vbscript", "data", "search-ms", "search", "ms-officecmd", "ms-appinstaller", "mhtml"].contains(&kind.as_str())
}

#[cfg(test)]
mod hit_tests {
    use super::*;

    #[test]
    fn only_him_and_his_bubble_take_clicks() {
        let r = |x: f64, y: f64, w: f64, h: f64| HitRect { x, y, w, h };
        let mut h = HitBox { rects: vec![r(0.0, 0.0, 100.0, 200.0), r(140.0, 20.0, 200.0, 40.0), r(500.0, 0.0, 0.0, 50.0)], ..Default::default() };
        assert!(h.takes(50.0, 150.0) && h.takes(200.0, 30.0));
        // the screen between them, and under the bubble, is yours
        assert!(!h.takes(120.0, 30.0) && !h.takes(200.0, 150.0));
        assert!(!h.takes(500.0, 10.0), "an empty box catches nothing");
        h.lock = true;
        assert!(h.takes(900.0, 900.0));
    }
}

#[cfg(test)]
mod door_tests {
    use super::*;

    #[test]
    fn what_opens() {
        for t in ["https://x.y", r"C:\a b\c.txt", "msteams:", "ms-settings:display", "ms-screenclip:", "shell:Downloads", "notepad", r"\\nas\films", "spotify:track:1", "mailto:a@b.c", r"C:\search\x"] {
            assert!(may_open(t), "{t}");
        }
        for t in ["", " ", "javascript:x", " JavaScript:x", "search-ms:query=x", "data:text/html,x", "ms-appinstaller:?source=x", "a\0b"] {
            assert!(!may_open(t), "{t}");
        }
    }

    #[test]
    fn small_windows_call_only_their_own() {
        for (w, c, ok) in [
            ("main", "shell_open", true), ("panel", "my_details", true), ("pin-3", "pin_data", true), ("studio", "capture_list", true), ("welcome", "gh_status", true),
            ("pin-3", "shell_open", false), ("studio", "my_details", false), ("welcome", "update_install", false), ("ai-fx", "shell_open", false), ("ai-organize", "file_do", false),
            ("studio2", "capture_list", false), ("", "shell_open", false), ("other", "clip_set", false),
        ] {
            assert_eq!(may_call(w, c), ok, "{w} {c}");
        }
    }
}

/// Which formats a dropped file can be converted to (and which engine is missing, if any).
#[tauri::command]
async fn convert_targets(path: String) -> convert::Targets {
    tauri::async_runtime::spawn_blocking(move || convert::targets(&path)).await.unwrap_or(convert::Targets { formats: vec![], missing: None })
}

/// Convert a file; the copy is written next to the original. Returns the new file's path.
#[tauri::command]
async fn convert_file(path: String, to: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || { let _awake = win::KeepAwake::new(); filedo::afresh(); convert::convert(&path, &to) }).await.map_err(|e| e.to_string())?
}

/// "Drop it, say it" (filedo.rs): one-click results for dropped files, which he now holds.
#[tauri::command]
fn file_ideas(paths: Vec<String>) -> Option<filedo::Ideas> {
    let i = filedo::ideas(&paths);
    filedo::hold(if i.is_some() { paths } else { vec![] });
    i
}
/// "Fill it in" on a dropped form (ai/forms.rs). False: the line is about something else.
#[tauri::command]
async fn form_say(paths: Vec<String>, text: String) -> bool {
    ai::due::dropped(&paths, &text) || ai::forms::dropped(paths, &text)
}
/// The date that matters in a new download (ai/due.rs), with when to remind you of it.
#[tauri::command]
async fn due_find(path: String) -> Option<ai::due::Offer> {
    ai::due::fresh(&path)
}
#[tauri::command]
fn due_remind(what: String, at: u64) {
    ai::due::remind(&what, at);
}
/// My details, for filling in forms: kept encrypted, on this PC.
#[tauri::command]
fn my_details() -> Vec<(String, String)> {
    ai::forms::details()
}
#[tauri::command]
fn my_details_keep(list: Vec<(String, String)>) -> Result<(), String> {
    ai::forms::keep(list)
}
#[tauri::command]
fn file_let_go() {
    filedo::hold(vec![]);
}
/// What a line about those files asks for: (the result, whether he's sure, in words). None: not understood.
#[tauri::command]
async fn file_say(paths: Vec<String>, text: String, exact: Option<bool>) -> Option<(filedo::Want, bool, String)> {
    tauri::async_runtime::spawn_blocking(move || {
        let kinds = filedo::kinds(&paths);
        if let Some(w) = filedo::understand(&text, &kinds) {
            let t = filedo::tell(&w, paths.len());
            return Some((w, true, t));
        }
        if exact == Some(true) {
            return None;
        }
        let what = match kinds.first()? { k if !kinds.iter().all(|x| x == k) => "file", filedo::Kind::Pdf => "PDF", filedo::Kind::Picture => "picture", filedo::Kind::Video => "video", filedo::Kind::Sound => "sound recording", _ => "document" };
        let files = format!("{} {what}{}", kinds.len(), if kinds.len() == 1 { "" } else { "s" });
        let w = filedo::from_model(&ai::mind::file_want(&text, &files)?, &text, &kinds)?;
        let t = filedo::tell(&w, paths.len());
        Some((w, false, t))
    }).await.ok()?
}
#[tauri::command]
async fn file_do(paths: Vec<String>, want: filedo::Want) -> Result<filedo::Out, String> {
    filedo::hold(vec![]);
    tauri::async_runtime::spawn_blocking(move || { let _awake = win::KeepAwake::new(); filedo::run(&paths, &want) }).await.map_err(|_| "Something in that file tripped me up".to_string())?
}
#[tauri::command]
fn file_stop() {
    filedo::stop();
}

/// A question about a dropped spreadsheet (sheet.rs), answered with the sums done in code.
#[tauri::command]
async fn table_ask(path: String, question: String, model: bool) -> Result<sheet::Answer, String> {
    tauri::async_runtime::spawn_blocking(move || ai::toolbox::ask_table(std::path::Path::new(&path), &question, model)).await.map_err(|_| "Something in that file tripped me up".to_string())?
}
/// Questions for this file as buttons (short, the line). None: not a spreadsheet he can read.
#[tauri::command]
async fn table_ideas(path: String) -> Option<Vec<(String, String)>> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = std::path::Path::new(&path);
        if !p.extension().is_some_and(|e| sheet::KINDS.contains(&e.to_string_lossy().to_lowercase().as_str())) || p.metadata().ok()?.len() > 60 << 20 {
            return None;
        }
        let t = sheet::load(p).ok()?;
        ai::toolbox::holds(p);
        Some(sheet::ideas(t.first()?))
    }).await.ok()?
}
/// The rows of an answer as a CSV next to the file. Its path.
#[tauri::command]
fn table_save(path: String, answer: sheet::Answer) -> Result<String, String> {
    let p = std::path::Path::new(&path);
    let dst = p.with_file_name(format!("{} answer.csv", p.file_stem().unwrap_or_default().to_string_lossy()));
    let dst = filedo::put(std::iter::repeat_with(|| filedo::free(dst.clone())), sheet::to_csv(&answer).as_ref())?;
    Ok(dst.to_string_lossy().to_string())
}

/// Tools of other makers (ai/plugs.rs): the list, what you pasted, add, remove, on or off.
#[tauri::command]
fn plugs_list() -> Vec<ai::plugs::Plug> {
    ai::plugs::all()
}
#[tauri::command]
fn plugs_found() -> Vec<mcp::Server> {
    ai::plugs::found()
}
#[tauri::command]
fn plugs_read(text: String) -> Result<Vec<mcp::Server>, String> {
    mcp::read(&text)
}
#[tauri::command]
async fn plugs_add(server: mcp::Server) -> Result<ai::plugs::Plug, String> {
    tauri::async_runtime::spawn_blocking(move || ai::plugs::add(server)).await.map_err(|e| e.to_string())?
}
#[tauri::command]
async fn plugs_remove(id: u64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || ai::plugs::remove(id)).await.map_err(|e| e.to_string())?
}
#[tauri::command]
async fn plugs_switch(id: u64, on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || ai::plugs::switch(id, on)).await.map_err(|e| e.to_string())?
}
/// Install an optional helper tool (FFmpeg, yt-dlp, pandoc, LibreOffice) with winget.
#[tauri::command]
async fn install_tool(tool: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || { let _awake = win::KeepAwake::new(); convert::install_tool(&tool) }).await.map_err(|e| e.to_string())?
}

/// User skins in the data folder's skins\ directory (sanitised packs only).
#[tauri::command]
fn skins_list() -> Vec<skins::SkinPack> {
    skins::list_skins()
}

/// Create the skins folder if needed and open it in Explorer.
#[tauri::command]
fn skins_open_folder() -> Result<bool, String> {
    let dir = skins::ensure_skins_dir()?;
    Ok(win::shell_open(&dir.to_string_lossy()))
}

/// Drop a documented example pack into skins\my-first-skin\ (kept if it is already there).
#[tauri::command]
fn skins_create_template() -> Result<String, String> {
    let dir = skins::create_starter()?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Write a customizer look into the skins folder so it can be shared.
#[tauri::command]
fn skins_save_pack(id: String, name: String, palette: serde_json::Value) -> Result<String, String> {
    let dir = skins::save_pack(&id, &name, &palette)?;
    Ok(dir.to_string_lossy().into_owned())
}

/// User character packs in the data folder's characters\ directory.
#[tauri::command]
fn characters_list() -> Vec<characters::CharacterPack> {
    characters::list_characters()
}

#[tauri::command]
fn characters_open_folder() -> Result<bool, String> {
    let dir = characters::ensure_characters_dir()?;
    Ok(win::shell_open(&dir.to_string_lossy()))
}

#[tauri::command]
fn characters_create_starter() -> Result<String, String> {
    let dir = characters::create_starter()?;
    Ok(dir.to_string_lossy().into_owned())
}

/// Import a dropped or picked folder, .zip, or skin .json.
#[tauri::command]
async fn characters_import(path: String, review: Option<String>) -> Result<characters::ImportResult, String> {
    tauri::async_runtime::spawn_blocking(move || characters::import_path(std::path::Path::new(&path), review.as_deref()))
        .await.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn characters_preview(path: String) -> Result<characters::PreviewResult, String> {
    tauri::async_runtime::spawn_blocking(move || characters::preview_path(std::path::Path::new(&path)))
        .await.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn characters_pick_folder(app: AppHandle) -> String {
    let owner = app.get_webview_window("panel").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(win::pick_folder(owner, "Import a character folder"));
    });
    tauri::async_runtime::spawn_blocking(move || rx.recv().unwrap_or_default()).await.unwrap_or_default()
}

#[tauri::command]
async fn characters_pick_zip(app: AppHandle) -> String {
    let owner = app.get_webview_window("panel").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(win::pick_one_file(owner, "Import a character .zip or skin .json"));
    });
    tauri::async_runtime::spawn_blocking(move || rx.recv().unwrap_or_default()).await.unwrap_or_default()
}

/// A newer installer built locally by `npm run release`, if there is one.
#[tauri::command]
fn local_update(app: AppHandle) -> Option<update::LocalUpdate> {
    update::find(&app.package_info().version.to_string())
}

/// Start the installer, then quit so it can replace us (it relaunches the new version).
#[tauri::command]
async fn install_local_update(app: AppHandle, path: String) -> Result<(), String> {
    update::launch_installer(&path)?;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        app.exit(0);
    });
    Ok(())
}

/// Read the text in an image file (Windows' built-in OCR).
#[tauri::command]
async fn ocr_file(path: String) -> Result<ocr::Reading, String> {
    tauri::async_runtime::spawn_blocking(move || ocr::read_file(&path)).await.map_err(|e| e.to_string())?
}

/// Open the snipping overlay, wait for the snip, return the text in it.
#[tauri::command]
async fn ocr_snip() -> Result<ocr::Reading, String> {
    tauri::async_runtime::spawn_blocking(ocr::ocr_snip).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn ytdlp_available() -> bool {
    dl::ytdlp().is_some()
}

/// Download a video (or just its audio) from a link into Downloads. Returns the saved path.
#[tauri::command]
async fn download_media(app: AppHandle, url: String, audio: bool) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || { let _awake = win::KeepAwake::new(); dl::download(&app, &url, audio) }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn claude_hooks_status() -> bool {
    cc::hooks_installed()
}

/// Connect (or disconnect) Claude Code: adds our hooks to ~/.claude/settings.json.
#[tauri::command]
fn claude_hooks_set(on: bool) -> Result<bool, String> {
    cc::set_hooks(on)?;
    // "Reply to Claude from my phone" comes back with a reconnect
    notify::sync_reply_hook();
    Ok(cc::hooks_installed())
}

/// `deskbud.exe --cc <event>` from a Claude Code hook: record it and exit (see cc.rs).
/// `deskbud --ears` (main.rs).
pub fn ears_helper() {
    ai::ears::helper();
}

/// What the small windows may ask of the Rust side: only what they use, so a hole in one of them doesn't
/// reach your files, your phone or your details. The buddy and the panel use nearly all of it.
/// tests/windows.test.ts reads this table and checks it against what each page calls.
const WINDOW_COMMANDS: &[(&str, &[&str])] = &[
    ("studio", &["capture_add_bytes", "capture_clear", "capture_data", "capture_delete", "capture_list", "capture_pin", "capture_reveal", "capture_save_png", "clip_set", "clip_set_png", "ocr_boxes", "studio_drag", "studio_wallpaper"]),
    ("welcome", &["calendar_outlook", "characters_list", "claude_hooks_set", "claude_hooks_status", "claude_present", "do_nudge", "focus_me", "get_foreground", "get_monitors", "get_taskbars", "get_windows", "gh_sign_in", "gh_status", "install_tool", "set_hitbox", "set_window_rect", "skins_list", "tg_status"]),
    ("pin-", &["get_cursor", "get_monitors", "get_taskbars", "pin_data", "pin_save"]),
    ("ai-fx", &[]),
    ("ai-organize", &[]),
];

fn may_call(window: &str, command: &str) -> bool {
    matches!(window, "main" | "panel")
        || WINDOW_COMMANDS.iter().any(|(w, l)| if w.ends_with('-') { window.starts_with(w) } else { window == *w } && l.contains(&command))
}

fn only_its_own(all: impl Fn(tauri::ipc::Invoke<Wry>) -> bool + Send + Sync + 'static) -> impl Fn(tauri::ipc::Invoke<Wry>) -> bool + Send + Sync + 'static {
    move |i| {
        if may_call(i.message.webview_ref().label(), i.message.command()) {
            return all(i);
        }
        i.resolver.reject("This window can't do that");
        true
    }
}

/// `deskbud --page/--ask …` (main.rs). Returns the exit code.
pub fn inbox_cli(args: &[String]) -> i32 {
    inbox::cli_main(args)
}

/// The buddy answered a question from his inbox ("yes", "no", "dismiss", or "answers:{…}" to Claude's
/// own questions).
#[tauri::command]
fn inbox_answer(app: AppHandle, id: String, answer: String) -> Result<(), String> {
    if !matches!(answer.as_str(), "yes" | "no" | "dismiss") && !answer.starts_with("answers:{") {
        return Err("bad answer".into());
    }
    inbox::answer(&id, &answer)?;
    notify::answered_at_desk(&id, &answer);
    // answered in My day or the agents list: his bubble about it comes down too
    let _ = app.emit("inbox-answered", &id);
    Ok(())
}

#[tauri::command]
fn claude_approvals_status() -> bool {
    cc::approvals_installed()
}

/// Approve Claude Code permission requests from the bubble (adds/removes a PermissionRequest hook).
#[tauri::command]
fn claude_approvals_set(on: bool) -> Result<bool, String> {
    cc::set_approvals(on)?;
    Ok(cc::approvals_installed())
}

/// Claude plan usage from the status line: on/off, and the latest numbers.
#[tauri::command]
fn claude_usage_status() -> bool {
    cc::usage_installed()
}

#[tauri::command]
fn claude_usage_set(on: bool) -> Result<bool, String> {
    cc::set_usage(on)?;
    Ok(cc::usage_installed())
}

#[tauri::command]
fn claude_usage() -> Option<serde_json::Value> {
    cc::usage()
}

#[tauri::command]
fn claude_usage_seen() -> serde_json::Value {
    cc::usage_seen()
}

/// Can this copy update itself from GitHub (a per-user install made by the setup .exe)?
#[tauri::command]
fn update_can_install() -> bool {
    update::can_self_update()
}

/// Download the installer for a GitHub release and check its checksum. Returns where it is.
#[tauri::command]
async fn update_fetch(app: AppHandle, version: String) -> Result<String, String> {
    let current = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || update::fetch_release(&version, &current)).await.map_err(|e| e.to_string())?
}

/// Run a downloaded installer, then quit so it can replace us (it starts the new version after).
#[tauri::command]
async fn update_install(app: AppHandle, path: String, version: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || update::launch_fetched(&path, &version)).await.map_err(|e| e.to_string())??;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        app.exit(0);
    });
    Ok(())
}

/// Appointments from classic Outlook (only if it's already running).
#[tauri::command]
async fn calendar_outlook(days: u32) -> calendar::OutlookRead {
    tauri::async_runtime::spawn_blocking(move || calendar::outlook(days)).await
        .unwrap_or(calendar::OutlookRead { status: "error".into(), data: "Couldn't read Outlook".into() })
}

/// A published calendar (.ics link), as text.
#[tauri::command]
async fn calendar_fetch(url: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || calendar::fetch_ics(&url)).await.map_err(|e| e.to_string())?
}

/// Plan usage estimated from Claude Code's local logs (when the status line isn't available).
#[tauri::command]
async fn claude_usage_estimate() -> Result<estimate::Estimate, String> {
    let home = std::env::var("USERPROFILE").map(std::path::PathBuf::from).map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis() as i64;
    tauri::async_runtime::spawn_blocking(move || estimate::current(&home, now)).await.map_err(|e| e.to_string())
}

/// The full path of deskbud.exe, for the "page me from a script" command in Settings.
#[tauri::command]
fn exe_path() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn cc_hook(event: &str) {
    cc::hook_main(event);
}

/// `deskbud.exe --agent <codex|cursor|claude> <event>`: record it and exit (see agents.rs).
pub fn agent_hook(agent: &str, event: &str, extra: Option<&str>) {
    agents::hook_main(agent, event, extra);
}

#[tauri::command]
fn agent_hooks_status(agent: String) -> bool {
    match agent.as_str() {
        "codex" => agents::codex_installed(),
        "cursor" => agents::cursor_installed(),
        _ => false,
    }
}

#[tauri::command]
fn agent_hooks_set(agent: String, on: bool) -> Result<bool, String> {
    match agent.as_str() {
        "codex" => {
            agents::set_codex(on)?;
            Ok(agents::codex_installed())
        }
        "cursor" => {
            agents::set_cursor(on)?;
            Ok(agents::cursor_installed())
        }
        _ => Err("unknown agent".into()),
    }
}

#[tauri::command]
fn agent_approvals_status(agent: String) -> bool {
    match agent.as_str() {
        "codex" => agents::codex_approvals(),
        "cursor" => agents::cursor_approvals(),
        _ => false,
    }
}

#[tauri::command]
fn agent_approvals_set(agent: String, on: bool) -> Result<bool, String> {
    match agent.as_str() {
        "codex" => {
            agents::set_codex_approvals(on)?;
            Ok(agents::codex_approvals())
        }
        "cursor" => {
            agents::set_cursor_approvals(on)?;
            Ok(agents::cursor_approvals())
        }
        _ => Err("unknown agent".into()),
    }
}

#[tauri::command]
fn reveal_file(path: String) -> bool {
    convert::reveal(&path)
}

// ---------------------------------------------------------------- quick wins: locks, pins, on top

/// Programs listening on TCP ports (dev servers flagged), by port.
#[tauri::command]
async fn ports_list() -> Result<Vec<ports::Listener>, String> {
    tauri::async_runtime::spawn_blocking(ports::list).await.map_err(|e| e.to_string())
}

/// Stop the program on this port (only if it's still that program). Says what happened.
#[tauri::command]
async fn port_stop(pid: u32, port: u16) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || ports::stop(pid, port)).await.map_err(|e| e.to_string())?
}

/// Apps with an update waiting, from winget (a few seconds).
#[tauri::command]
async fn app_updates() -> Result<Vec<apps::AppUpdate>, String> {
    tauri::async_runtime::spawn_blocking(apps::list).await.map_err(|e| e.to_string())?
}

/// Update one app with winget, silently (its installer may ask for admin rights).
#[tauri::command]
async fn app_update(app: AppHandle, id: String) -> Result<(), String> {
    // "app-update-progress": the stage and how far along, as winget reports it
    tauri::async_runtime::spawn_blocking(move || apps::update(&id, |p| { let _ = app.emit("app-update-progress", p); }))
        .await
        .map_err(|e| e.to_string())?
}

/// Every screen's brightness: the laptop's own and external monitors (DDC/CI).
#[tauri::command]
async fn screens() -> Result<Vec<bright::Screen>, String> {
    tauri::async_runtime::spawn_blocking(bright::list).await.map_err(|e| e.to_string())
}

/// Set one screen ("builtin", "ddc:<n>") or "all" to a percentage.
#[tauri::command]
async fn screen_brightness(id: String, level: u32) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || bright::set(&id, level)).await.map_err(|e| e.to_string())?
}

/// The current song and where it is, for singing along in time.
#[tauri::command]
async fn song_time() -> Option<win::SongTime> {
    tauri::async_runtime::spawn_blocking(win::song_time).await.ok().flatten()
}

/// Sing-along: one LRCLIB API request ("get?…" or "search?…", already URL-encoded). Only that site.
/// Returns the JSON text, or None when it has no lyrics for the song (404).
#[tauri::command]
async fn lrclib(query: String) -> Result<Option<String>, String> {
    if !(query.starts_with("get?") || query.starts_with("search?")) || query.contains(['/', '#', ' ']) {
        return Err("not an LRCLIB query".into());
    }
    tauri::async_runtime::spawn_blocking(move || match net::get(&format!("https://lrclib.net/api/{query}"), 2_000_000, std::time::Duration::from_secs(12)) {
        Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
        Err(e) if e.contains("404") => Ok(None),
        Err(e) => Err(e),
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Hearing safety: listen to the output meter (headphones only) or stop.
#[tauri::command]
fn hearing_set(on: bool) {
    hearing::set(on);
}

/// What went into the headphones since the last call: seconds and their average level.
#[tauri::command]
fn hearing_take() -> hearing::Taken {
    hearing::take()
}

/// "Turn it down": lower the output volume by a share of the slider. Returns the new setting (0–1).
#[tauri::command]
async fn hearing_turn_down(by: f32) -> Result<f32, String> {
    tauri::async_runtime::spawn_blocking(move || hearing::turn_down(by)).await.map_err(|e| e.to_string())?
}

/// Text shortcuts on or off, and the list. Returns how many are usable.
#[tauri::command]
fn snippets_set(on: bool, list: Vec<expand::Snippet>) -> usize {
    expand::configure(on, list)
}

/// Is the GitHub CLI installed, and who is it signed in as?
#[tauri::command]
async fn gh_status() -> Result<gh::GhStatus, String> {
    tauri::async_runtime::spawn_blocking(gh::status).await.map_err(|e| e.to_string())
}

/// Open GitHub's own sign-in in a console window.
#[tauri::command]
fn gh_sign_in() -> Result<(), String> {
    gh::sign_in()
}

/// One look at your pull requests, review requests and branch checks (see gh.rs).
#[tauri::command]
async fn gh_snapshot(folders: Vec<String>) -> Result<serde_json::Value, String> {
    let home = std::env::var("USERPROFILE").map(std::path::PathBuf::from).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || gh::snapshot(&home, &folders)).await.map_err(|e| e.to_string())?
}

/// Which programs have these files open (empty: nobody).
#[tauri::command]
async fn file_lockers(paths: Vec<String>) -> Result<Vec<locks::Locker>, String> {
    tauri::async_runtime::spawn_blocking(move || locks::lockers(&paths)).await.map_err(|e| e.to_string())?
}

/// Bring a program's window to the front.
#[tauri::command]
fn app_focus(pid: u32) -> bool {
    locks::focus(pid)
}

/// The window that had the keyboard before the right-click menu took it.
static MENU_PREV: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// The last window in front that isn't one of ours (kept up to date by cursor_worker).
static LAST_OTHER_FG: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// The right-click menu takes the keyboard while it's open (arrow keys, Enter, Esc, typing a
/// letter), like a Windows context menu, and gives it back to the window you were in when it
/// closes. The buddy's window otherwise never takes focus. Returns whether it has the keyboard.
#[tauri::command]
fn menu_focus(app: AppHandle, take: bool) -> bool {
    let Some(w) = app.get_webview_window("main") else { return false };
    let Ok(h) = w.hwnd() else { return false };
    let ours = h.0 as isize;
    if take {
        // the window you were in: usually still in front, but a click on the buddy can already have
        // brought his window forward, and then it's the last one before that
        let fg = win::foreground_hwnd();
        let prev = if fg != 0 && !win::is_own(fg) { fg } else { LAST_OTHER_FG.load(Ordering::Relaxed) };
        if prev != 0 {
            MENU_PREV.store(prev, Ordering::SeqCst);
        }
        win::focus_ours(&w);
        win::foreground_hwnd() == ours
    } else {
        let prev = MENU_PREV.swap(0, Ordering::SeqCst);
        prev != 0 && win::foreground_hwnd() == ours && locks::focus_window(prev)
    }
}

/// The calling window to the front with the keyboard (the panel when it opens). Not the JS
/// setFocus: that's tao's, which can tap a stray Alt into the app you were in (win::bring_to_front).
#[tauri::command]
fn focus_me(window: tauri::WebviewWindow) {
    win::focus_ours(&window);
}

/// Light or dark, for every window at once (his bubbles and menu, the panel, the ones opened later):
/// always light like him, or whatever Windows is set to. One switch, so no two windows ever differ.
#[tauri::command]
fn set_colours(app: AppHandle, windows: bool) {
    app.set_theme(if windows { None } else { Some(tauri::Theme::Light) });
}

/// Bring a window back to the front by its handle (focus guard: "Back to work").
#[tauri::command]
fn window_focus(id: isize) -> bool {
    locks::focus_window(id)
}

/// Recent Claude / Codex / Cursor hook events for the attention inbox.
#[tauri::command]
fn agent_events() -> Vec<serde_json::Value> {
    agentdesk::read_events()
}

/// Compact day log for the agent day card (survives events-file truncation).
#[tauri::command]
fn agent_day_events() -> Vec<serde_json::Value> {
    agentdesk::read_day_events()
}

/// Permission requests still waiting for Allow / Deny.
#[tauri::command]
fn inbox_pending() -> Vec<serde_json::Value> {
    agentdesk::pending_perms()
}

/// Go to a Claude / Codex / Cursor session: its terminal or editor, or the session in the Claude app.
// async = runs off the main thread (ShellExecute can block briefly)
#[tauri::command]
async fn agent_focus(win: isize, project: String, agent: String, host: Option<String>) -> Option<agentdesk::Went> {
    agentdesk::focus_agent(win, &project, &agent, host.as_deref().unwrap_or(""))
}

/// Copy a PNG (the day card) to the clipboard.
#[tauri::command]
fn clip_set_png(st: St, bytes: Vec<u8>) -> bool {
    let ok = win::set_clipboard_png(&bytes);
    if ok {
        st.clip_skip_seq.store(win::clipboard_seq(), Ordering::Relaxed);
    }
    ok
}

/// Save the day card: native dialog, or Downloads if the dialog can't open.
#[tauri::command]
async fn save_day_png(app: AppHandle, name: String, bytes: Vec<u8>) -> Result<String, String> {
    let owner = app.get_webview_window("panel").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(60).collect();
    let file = format!("{}.png", if safe.is_empty() { "deskbud-agents".into() } else { safe });
    let (tx, rx) = std::sync::mpsc::channel();
    let file2 = file.clone();
    std::thread::spawn(move || {
        let _ = tx.send(win::save_png_dialog(owner, &file2));
    });
    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv().unwrap_or(Err("dialog closed".into())))
        .await
        .unwrap_or(Err("dialog closed".into()));
    let path = match picked {
        Ok(Some(p)) => std::path::PathBuf::from(p),
        Ok(None) => return Ok(String::new()), // cancelled: save nothing
        Err(_) => win::downloads_dir().join(&file), // dialog couldn't open
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// Is the window you were in before a call or a break still open? ("He holds your place", src/buddy/place.ts)
#[tauri::command]
fn window_there(id: isize, exe: String) -> bool {
    win::window_there(id, &exe)
}

/// Drag files off the shelf into another app. Resolves when you let go: true if they were dropped
/// somewhere. The drag has to run on the UI thread: that's the thread whose window you pressed
/// the mouse on, so it's the one Windows sends the mouse moves to while you drag. (On a thread of
/// its own the drag never hears the mouse and just waits.)
#[tauri::command]
async fn shelf_drag(app: AppHandle, st: St<'_>, paths: Vec<String>) -> Result<bool, String> {
    drag_out(app, st.inner().clone(), paths).await
}

async fn drag_out(app: AppHandle, shared: Arc<Shared>, paths: Vec<String>) -> Result<bool, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize);
    app.run_on_main_thread(move || {
        // the buddy's window must not catch the drop it started (see win::MouseThrough)
        shared.shelf_dragging.store(true, Ordering::Relaxed);
        let through = hwnd.map(win::MouseThrough::new);
        let res = win::drag_files(&paths);
        drop(through);
        shared.shelf_dragging.store(false, Ordering::Relaxed);
        let _ = tx.send(res);
    })
    .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || rx.recv().map_err(|e| e.to_string())?).await.map_err(|e| e.to_string())?
}

/// Meeting hush: put the listed background programs into Efficiency mode for the call. Returns
/// the names of the programs now hushed. Called again every so often during the call.
#[tauri::command]
async fn hush_apply(list: Vec<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || hush::apply(&list)).await.map_err(|e| e.to_string())
}

/// The call is over: give every hushed program its usual priority back.
#[tauri::command]
async fn hush_release() -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(hush::release).await.map_err(|e| e.to_string())
}

/// A call started: pause the music and videos that are playing. Returns the apps paused.
#[tauri::command]
async fn media_pause_for_call() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(media::pause_for_call).await.map_err(|e| e.to_string())
}

/// The call ended (or "Resume now" from the menu): play again what we paused.
#[tauri::command]
async fn media_resume_after_call() -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(media::resume_after_call).await.map_err(|e| e.to_string())
}

/// A USB drive's Eject (desk.rs): Ok once Windows has let go of it.
#[tauri::command]
async fn drive_eject(letter: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || desk::eject(&letter)).await.map_err(|e| e.to_string())?
}

/// Recycle Bin size, and emptying it (Windows asks "permanently delete?" itself).
/// Zip files you copied, next to them (desk.rs).
#[tauri::command]
async fn zip_files(paths: Vec<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || desk::zip(&paths)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn bin_info() -> desk::Bin {
    desk::bin()
}
#[tauri::command]
async fn bin_empty() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(desk::empty_bin).await.map_err(|e| e.to_string())?
}

/// "Yeet": dropped files go to the Recycle Bin (see trash.rs). Returns how many went.
#[tauri::command]
async fn recycle_files(paths: Vec<String>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || trash::recycle(&paths)).await.map_err(|e| e.to_string())?
}

/// Your newest screenshot and newest download (the shelf's "just now" row).
#[tauri::command]
async fn recent_files() -> Result<Vec<shelf::Recent>, String> {
    tauri::async_runtime::spawn_blocking(shelf::recent).await.map_err(|e| e.to_string())
}

/// Dance to music: start / stop listening to the PC's sound output for the beat (see beat.rs).
#[tauri::command]
fn beat_listen(app: AppHandle, on: bool) {
    beat::listen(&app, on);
}

/// End-of-day loose ends: repos with uncommitted or unpushed work (see loose.rs).
#[tauri::command]
async fn loose_ends(folders: Vec<String>) -> Result<Vec<loose::Repo>, String> {
    let home = std::env::var("USERPROFILE").map(std::path::PathBuf::from).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || loose::scan(&home, &folders)).await.map_err(|e| e.to_string())
}

/// Which of these paths still exist (the shelf forgets files you've moved or deleted).
#[tauri::command]
fn paths_exist(paths: Vec<String>) -> Vec<bool> {
    paths.iter().map(|p| std::path::Path::new(p).exists()).collect()
}

/// Ask a program to close its windows (it can still offer to save). Returns how many were asked.
#[tauri::command]
fn app_close(pid: u32) -> usize {
    locks::ask_close(pid)
}

/// Snip an area of the screen and pin it on top of everything.
#[tauri::command]
async fn pin_snip(app: AppHandle) -> Result<(), String> {
    let path = tauri::async_runtime::spawn_blocking(pin::snip_to_file).await.map_err(|e| e.to_string())??;
    pin::open(&app, path, true)
}

/// Pin a picture file (e.g. one dropped on the buddy) on top of everything.
#[tauri::command]
fn pin_image(app: AppHandle, path: String) -> Result<(), String> {
    let p = std::path::PathBuf::from(&path);
    if !pin::is_image(&p) || !p.is_file() {
        return Err("I can only pin pictures (PNG, JPG, GIF, WebP or BMP)".into());
    }
    pin::open(&app, p, false)
}

/// The image bytes for the pin window asking (only files opened as pins can be read).
#[tauri::command]
fn pin_data(app: AppHandle, window: tauri::WebviewWindow) -> Result<tauri::ipc::Response, String> {
    let path = pin::file_of(&app, window.label()).ok_or("Not a pin window")?;
    std::fs::read(&path).map(tauri::ipc::Response::new).map_err(|e| e.to_string())
}

/// Recent captures for the Capture Studio tray.
#[tauri::command(async)]
fn capture_list() -> Vec<capture::Meta> {
    capture::list()
}

#[tauri::command(async)]
fn capture_data(id: String) -> Result<tauri::ipc::Response, String> {
    capture::read(&id).map(tauri::ipc::Response::new)
}

#[tauri::command(async)]
fn capture_delete(id: String) -> Result<(), String> {
    capture::delete(&id)
}

#[tauri::command(async)]
fn capture_clear() {
    capture::clear()
}

/// Settings → My day → Keep my snips. Off also deletes the ones kept so far.
#[tauri::command(async)]
fn capture_keep(on: bool) {
    capture::set_keep(on)
}

/// The capture as it was, saved to Downloads and shown there (the kept one is encrypted).
#[tauri::command(async)]
fn capture_reveal(id: String) -> Result<bool, String> {
    let name = capture::list().into_iter().find(|m| m.id == id).map(|m| m.name).ok_or("That capture is gone")?;
    let path = capture_save_png(name, capture::read(&id)?)?;
    Ok(convert::reveal(&path))
}

#[tauri::command]
async fn capture_pin(app: AppHandle, id: String) -> Result<(), String> {
    let path = pin::temp_png(&capture::read(&id)?)?;
    pin::open(&app, path, true)
}

#[tauri::command(async)]
fn capture_add_bytes(bytes: Vec<u8>, app: String) -> Result<capture::Meta, String> {
    capture::ingest_png(&bytes, &app)
}

#[tauri::command]
async fn capture_add_path(path: String) -> Result<capture::Meta, String> {
    tauri::async_runtime::spawn_blocking(move || capture::ingest_path(std::path::Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
}

/// Snip an area, keep it in Recent captures, return the new entry.
#[tauri::command]
async fn capture_snip() -> Result<capture::Meta, String> {
    tauri::async_runtime::spawn_blocking(|| {
        // (a screenshot you took: the file Windows saves of it stays)
        ocr::wait_for_snip(true)?;
        capture::ingest_clipboard()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_studio(app: AppHandle, id: Option<String>) -> Result<(), String> {
    capture::open_studio(&app, id)
}

#[tauri::command]
async fn ocr_boxes(id: String) -> Result<Vec<Vec<ocr::OcrLine>>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = pin::temp_png(&capture::read(&id)?)?;
        let lines = ocr::ocr_boxes(&path.to_string_lossy());
        let _ = std::fs::remove_file(&path);
        lines
    })
        .await
        .map_err(|e| e.to_string())?
}

/// Drag the studio's finished picture into another app, as a file with its smart name. The bytes come raw (a big
/// picture as JSON would take longer than you hold the button). The app you drop it on may still be reading the file
/// after you let go, so it's deleted ten minutes later.
#[tauri::command]
async fn studio_drag(app: AppHandle, st: St<'_>, request: tauri::ipc::Request<'_>) -> Result<bool, String> {
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else { return Err("No picture came with it".into()) };
    let name = request.headers().get("name").and_then(|h| h.to_str().ok()).unwrap_or("");
    let path = pin::drag_png(png, name)?;
    let res = drag_out(app, st.inner().clone(), vec![path.to_string_lossy().into_owned()]).await;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(600));
        pin::drop_drag(&path);
    });
    res
}

/// The desktop's own picture, to put behind a snip. Err when the desktop is only a colour.
#[tauri::command(async)]
fn studio_wallpaper() -> Result<tauri::ipc::Response, String> {
    let p = win::wallpaper().ok_or("The desktop has no picture")?;
    // (one nobody could load into a page isn't worth reading)
    if std::fs::metadata(&p).map_err(|e| e.to_string())?.len() > 60 << 20 {
        return Err("That picture is too big".into());
    }
    std::fs::read(&p).map(tauri::ipc::Response::new).map_err(|e| e.to_string())
}

/// Save a studio PNG to Downloads under the smart name. Never overwrites.
#[tauri::command(async)]
fn capture_save_png(name: String, bytes: Vec<u8>) -> Result<String, String> {
    let dir = win::downloads_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe = capture::slug_app(name.trim_end_matches(".png"));
    let stem = if name.to_ascii_lowercase().ends_with(".png") {
        name[..name.len() - 4].chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(70).collect::<String>()
    } else {
        safe
    };
    let stem = if stem.is_empty() { "deskbud-capture".into() } else { stem };
    let path = filedo::put((1..).map(|n| dir.join(if n == 1 { format!("{stem}.png") } else { format!("{stem}-{n}.png") })), &bytes)?;
    Ok(path.to_string_lossy().into_owned())
}

/// Save a pinned image to Pictures\Deskbud. Returns the new file's path.
#[tauri::command]
fn pin_save(app: AppHandle, window: tauri::WebviewWindow) -> Result<String, String> {
    let path = pin::file_of(&app, window.label()).ok_or("Not a pin window")?;
    let dir = win::pictures_dir().join("Deskbud");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let out = dir.join(format!("pinned-{ms}.{ext}"));
    std::fs::copy(&path, &out).map_err(|e| e.to_string())?;
    Ok(out.to_string_lossy().into_owned())
}

/// The keep-on-top hotkey: the window you're in stays on top (or goes back to normal). The buddy says which.
fn toggle_pin_foreground(app: &AppHandle) {
    let v = match win::foreground() {
        None => serde_json::json!({ "error": "none" }),
        Some(w) => match pin::toggle_topmost(w.id) {
            Some(on) => serde_json::json!({ "on": on, "title": w.title, "exe": win::process_name(w.pid) }),
            None => serde_json::json!({ "error": "denied", "title": w.title }),
        },
    };
    let _ = app.emit_to("main", "pin-window", v);
}

// Must be async: creating a window from a sync command deadlocks WebView2 on Windows.
#[tauri::command]
async fn open_panel(app: AppHandle, tab: String) {
    open_panel_inner(&app, &tab);
}

/// The welcome window: first run, or "Set me up again" from Help. Shown by its page once it has
/// drawn (no white flash); like the panel, built on a worker thread so WebView2 can't deadlock.
#[tauri::command]
async fn open_welcome(app: AppHandle) {
    if let Some(w) = app.get_webview_window("welcome") {
        let _ = w.unminimize();
        let _ = w.show();
        win::focus_ours(&w);
        return;
    }
    static OPENING: AtomicBool = AtomicBool::new(false);
    if OPENING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let res = WebviewWindowBuilder::new(&app, "welcome", WebviewUrl::App("welcome.html".into()))
            .title("Welcome to Deskbud")
            .inner_size(860.0, 580.0)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .decorations(false)
            .shadow(true)
            .center()
            .visible(false)
            .build();
        if let Err(e) = res {
            eprintln!("welcome: {e}");
        }
        OPENING.store(false, Ordering::SeqCst);
    });
}

/// Is Claude Code set up on this PC (a ~/.claude folder)? The welcome window picks the Claude card for you then.
#[tauri::command]
fn claude_present() -> bool {
    std::env::var_os("USERPROFILE").is_some_and(|h| std::path::Path::new(&h).join(".claude").is_dir())
}

#[tauri::command]
fn set_buddy_visible(app: AppHandle, st: St, visible: bool) {
    apply_visibility(&app, &st, visible);
}

#[tauri::command]
fn set_dnd(st: St, on: bool) {
    if let Some(i) = st.tray_dnd.lock().unwrap().as_ref() {
        let _ = i.set_checked(on);
    }
}

/// Hide the buddy (and his bubbles and menu) from screen sharing and recordings.
#[tauri::command]
fn set_capture_hidden(app: AppHandle, hidden: bool) -> bool {
    app.get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .is_some_and(|h| win::set_capture_hidden(h.0 as isize, hidden))
}

#[tauri::command]
fn set_typing(st: St, on: bool) {
    st.typing.store(on, Ordering::Relaxed);
}

#[tauri::command]
fn quit(app: AppHandle) {
    quit_soon(&app);
}

/// Let the UI save its short-term memory ("before-quit"), then exit.
fn quit_soon(app: &AppHandle) {
    let _ = app.emit_to("main", "before-quit", ());
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        app.exit(0);
    });
}

// ------------------------------------------------------------------ helpers

fn apply_visibility(app: &AppHandle, st: &Shared, visible: bool) {
    st.visible.store(visible, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window("main") {
        if visible {
            let _ = w.show();
            if let Ok(h) = w.hwnd() {
                win::make_frameless(h.0 as isize);
            }
        } else {
            let _ = w.hide();
        }
    }
    if let Some(i) = st.tray_hide.lock().unwrap().as_ref() {
        let _ = i.set_text(if visible { "Hide buddy" } else { "Show buddy" });
    }
    let _ = app.emit("visibility", visible);
}

fn open_panel_inner(app: &AppHandle, tab: &str) {
    if let Some(w) = app.get_webview_window("panel") {
        let _ = app.emit_to("panel", "tab", tab.to_string());
        let _ = w.unminimize();
        let _ = w.show();
        win::focus_ours(&w);
        return;
    }
    // Build on a worker thread: from the tray/hotkey handlers (main thread) or a
    // command, building the WebView2 window synchronously can deadlock on Windows.
    static OPENING: AtomicBool = AtomicBool::new(false);
    if OPENING.swap(true, Ordering::SeqCst) {
        return; // a panel is already being created (double click)
    }
    let app = app.clone();
    let url = format!("panel.html#{tab}");
    std::thread::spawn(move || {
        let res = WebviewWindowBuilder::new(&app, "panel", WebviewUrl::App(url.into()))
            .title("Deskbud")
            // room for Settings' section list beside the section itself; narrower, the list moves on top
            .inner_size(820.0, 700.0)
            .min_inner_size(360.0, 420.0)
            .decorations(false)
            .shadow(true)
            .center()
            .always_on_top(false)
            .visible(false)
            .build();
        match res {
            // closed with him in it: he's back on the taskbar at once (the page is gone before it can say so)
            Ok(w) => {
                let app = app.clone();
                w.on_window_event(move |e| {
                    if matches!(e, tauri::WindowEvent::Destroyed) {
                        let _ = app.emit("him-here", false);
                    }
                });
            }
            Err(e) => eprintln!("panel: {e}"),
        }
        OPENING.store(false, Ordering::SeqCst);
    });
}

// ------------------------------------------------------------------ background workers

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Presence {
    idle_ms: u64,
    /// like idle_ms, but keep-alive's own nudges don't reset it (only the phone features use it)
    you_idle_ms: u64,
    locked: bool,
    fullscreen: bool,
    in_call: bool,
    keepalive: bool,
    in_hours: bool,
}

/// Idle / lock / fullscreen / call detection + keep-alive scheduling.
fn presence_worker(app: AppHandle, st: Arc<Shared>) {
    std::thread::spawn(move || {
        let mut tick: u64 = 0;
        let mut last_call = false;
        loop {
            // 1s cadence while a nudge is pending, otherwise 5s.
            let pending = *st.nudge_pending.lock().unwrap();
            std::thread::sleep(Duration::from_secs(if pending.is_some() { 1 } else { 5 }));
            tick += 1;

            let idle_ms = win::idle_ms();
            // the same, minus keep-alive's own nudges: for the phone alerts' "away" only
            let you_idle_ms = win::your_idle_ms();
            let locked = win::is_locked();
            notify::set_presence(you_idle_ms, locked);
            let fullscreen = !locked && win::is_fullscreen_busy();
            // Registry scan is cheap but no need every second.
            let in_call = if pending.is_none() || tick % 5 == 0 { win::mic_in_use() } else { last_call };
            last_call = in_call;
            let cfg = st.keep.lock().unwrap().clone();
            let in_hours = cfg.in_hours();

            let _ = app.emit(
                "presence",
                Presence { idle_ms, you_idle_ms, locked, fullscreen, in_call, keepalive: cfg.enabled, in_hours },
            );

            let should = cfg.enabled
                && in_hours
                && !locked
                && !(cfg.pause_in_call && in_call)
                && idle_ms >= cfg.threshold_s * 1000;

            let mut p = st.nudge_pending.lock().unwrap();
            if !should {
                *p = None;
                continue;
            }
            match *p {
                None => {
                    *p = Some(Instant::now());
                    // Ask the buddy to do it with an animation. If it's hidden,
                    // busy, or doesn't answer in time, we do it silently below.
                    if st.visible.load(Ordering::Relaxed) && !fullscreen {
                        let _ = app.emit_to("main", "nudge-request", ());
                    }
                }
                Some(t) if t.elapsed() > Duration::from_secs(12) || !st.visible.load(Ordering::Relaxed) || fullscreen => {
                    win::nudge_input();
                    *p = None;
                    let _ = app.emit("nudge-done", true);
                }
                _ => {}
            }
        }
    });
}

/// Cursor position for eye tracking + click-through toggling.
fn cursor_worker(app: AppHandle, st: Arc<Shared>) {
    std::thread::spawn(move || {
        let mut last = (i32::MIN, i32::MIN);
        let mut ignoring: Option<bool> = None;
        let mut n: u32 = 0;
        let mut bars = String::new();
        let mut fg_seen = 0isize;
        loop {
            let visible = st.visible.load(Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(if visible { 40 } else { 500 }));
            if !visible {
                continue;
            }
            let fg = win::foreground_hwnd();
            if fg != fg_seen {
                fg_seen = fg;
                if fg != 0 && !win::is_own(fg) {
                    LAST_OTHER_FG.store(fg, Ordering::Relaxed);
                }
            }
            let (x, y) = win::cursor_pos();
            if st.shelf_dragging.load(Ordering::Relaxed) {
                ignoring = None; // re-apply the real state once the drag is over
                continue;
            }
            let inside = {
                let h = st.hit.lock().unwrap();
                let fresh = h.at.is_some_and(|t| t.elapsed() < HIT_STALE);
                fresh && h.takes(x as f64, y as f64)
            };
            if ignoring != Some(!inside) {
                if let Some(w) = app.get_webview_window("main") {
                    if w.set_ignore_cursor_events(!inside).is_ok() {
                        ignoring = Some(!inside);
                    }
                }
            }
            if (x, y) != last {
                last = (x, y);
                let _ = app.emit_to("main", "cursor", (x, y));
            }
            // auto-hide taskbars slide in and out: tell the buddy so it can hop on / drop down
            n = n.wrapping_add(1);
            if n % 3 == 0 {
                let tb = win::taskbars();
                let key = format!("{:?}", tb);
                if key != bars {
                    bars = key;
                    let _ = app.emit_to("main", "taskbars", tb);
                }
            }
        }
    });
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SysStats {
    cpu: f32,
    mem: u32,
    has_battery: bool,
    battery: u8,
    charging: bool,
}

fn sysmon_worker(app: AppHandle) {
    std::thread::spawn(move || {
        let mut cpu = win::CpuSampler::new();
        cpu.sample();
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let (has_battery, battery, charging) = win::battery();
            notify::battery_tick(has_battery, battery, charging);
            let _ = app.emit(
                "sysmon",
                SysStats { cpu: cpu.sample(), mem: win::mem_load(), has_battery, battery, charging },
            );
        }
    });
}

#[derive(Serialize, Clone)]
struct FgApp {
    exe: String,
    title: String,
}

#[derive(Serialize, Clone)]
struct Foreground {
    id: isize,
    title: String,
    exe: String,
    rect: win::Rect,
}

/// What you're doing: foreground app (+ its rect, so the buddy can glance at it or notice
/// when a window lands on top of it) every 0.7s, and the media session every 5s.
/// Events are only emitted on change.
fn awareness_worker(app: AppHandle, st: Arc<Shared>) {
    std::thread::spawn(move || {
        let mut last_fg: Option<Foreground> = None;
        let mut exe_cache: (isize, String) = (0, String::new());
        let mut last_media: Option<win::NowPlaying> = None;
        let mut tick: u32 = 0;
        let mut app_cache: (isize, String) = (0, String::new());
        let mut last_app: Option<(String, String)> = None;
        loop {
            std::thread::sleep(Duration::from_millis(700));
            tick = tick.wrapping_add(1);
            // the app you're in, for My day: every window, and even while he's hidden
            let now_app = win::foreground_app(&mut app_cache);
            if now_app != last_app {
                if let Some((exe, title)) = &now_app {
                    let _ = app.emit_to("main", "fg-app", FgApp { exe: exe.clone(), title: title.clone() });
                }
                last_app = now_app;
            }
            if !st.visible.load(Ordering::Relaxed) {
                continue;
            }
            let fg = win::foreground().map(|w| {
                if exe_cache.0 != w.id {
                    exe_cache = (w.id, win::process_name(w.pid));
                }
                Foreground { id: w.id, title: w.title, exe: exe_cache.1.clone(), rect: w.rect }
            });
            let changed = match (&fg, &last_fg) {
                (Some(a), Some(b)) => {
                    a.id != b.id || a.title != b.title || (a.rect.x, a.rect.y, a.rect.w, a.rect.h) != (b.rect.x, b.rect.y, b.rect.w, b.rect.h)
                }
                (None, None) => false,
                _ => true,
            };
            if changed {
                if let Some(f) = &fg {
                    let _ = app.emit_to("main", "fg", f.clone());
                }
                last_fg = fg;
            }
            if tick % 7 == 0 {
                let m = win::now_playing();
                if m != last_media {
                    let _ = app.emit_to("main", "media", m.clone());
                    last_media = m;
                }
            }
        }
    });
}

fn clipboard_worker(app: AppHandle, st: Arc<Shared>) {
    std::thread::spawn(move || {
        let mut last = win::clipboard_seq();
        loop {
            std::thread::sleep(Duration::from_millis(700));
            let seq = win::clipboard_seq();
            if seq == last {
                continue;
            }
            last = seq;
            if st.clip_skip_seq.load(Ordering::Relaxed) == seq {
                continue;
            }
            // files or folders copied / cut in Explorer: he grabs them (desk.rs)
            if let Some(f) = desk::clipboard_files() {
                let _ = app.emit_to("main", "clip-files", f);
                continue;
            }
            let Some((text, flags)) = win::clipboard_text() else { continue };
            if text.trim().is_empty() {
                continue;
            }
            // Smart clipboard: what it is (a JWT's times, a timestamp, a colour, JSON…), never from a
            // password manager. A credential-looking copy can only say a JWT's times (insight.rs).
            if !flags.private() {
                if let Some(i) = insight::analyze(&text, clip::looks_secret(&text)) {
                    let _ = app.emit_to("main", "clipboard-insight", i);
                }
            }
            // Passwords and keys: not in history, no reaction, no download offer. Don't log it either.
            if clip::is_private(&text, flags) {
                continue;
            }
            {
                let mut c = st.clip.lock().unwrap();
                c.retain(|s| s != &text);
                c.push_front(text.clone());
                c.truncate(30);
            }
            let preview: String = text.chars().take(80).collect();
            let _ = app.emit("clipboard", preview);
            ai::auto::copied(&text);
            // A single copied link (full, untruncated): the UI may offer to download it.
            let t = text.trim();
            if (t.starts_with("https://") || t.starts_with("http://")) && t.len() < 2048 && !t.contains(char::is_whitespace) {
                let _ = app.emit_to("main", "clipboard-link", t.to_string());
            }
        }
    });
}

// ------------------------------------------------------------------ tray

fn build_tray(app: &AppHandle, st: &Arc<Shared>) -> tauri::Result<()> {
    let keep = CheckMenuItem::with_id(app, "keep", "Keep Teams green", true, true, None::<&str>)?;
    // the same Quiet as the mode picker in his menu (it used to be a separate "Do not disturb")
    let dnd = CheckMenuItem::with_id(app, "dnd", "Don't disturb me", true, false, None::<&str>)?;
    let hide = MenuItem::with_id(app, "hide", "Hide buddy", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &keep,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "focus", "Focus timer", true, None::<&str>)?,
            &MenuItem::with_id(app, "reminders", "Reminders", true, None::<&str>)?,
            &MenuItem::with_id(app, "notes", "Notes", true, None::<&str>)?,
            &MenuItem::with_id(app, "clipboard", "Clipboard history", true, None::<&str>)?,
            &MenuItem::with_id(app, "launcher", "Ask or find anything", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &hide,
            &dnd,
            &MenuItem::with_id(app, "shh", "Quiet for 1 hour", true, None::<&str>)?,
            &MenuItem::with_id(app, "settings", "Settings && looks", true, None::<&str>)?,
            &MenuItem::with_id(app, "help", "Help && setup", true, None::<&str>)?,
            &MenuItem::with_id(app, "lab", "Animation lab", true, None::<&str>)?,
            &MenuItem::with_id(app, "update", &format!("Check for updates (v{})", app.package_info().version), true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", "Quit Deskbud", true, None::<&str>)?,
        ],
    )?;
    *st.tray_keep.lock().unwrap() = Some(keep);
    *st.tray_dnd.lock().unwrap() = Some(dnd);
    *st.tray_hide.lock().unwrap() = Some(hide);

    let st2 = st.clone();
    TrayIconBuilder::with_id("deskbud")
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("Deskbud")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, ev| {
            let id = ev.id().as_ref();
            match id {
                "quit" => quit_soon(app),
                "hide" => {
                    let v = !st2.visible.load(Ordering::Relaxed);
                    apply_visibility(app, &st2, v);
                }
                "keep" => {
                    let enabled = {
                        let mut k = st2.keep.lock().unwrap();
                        k.enabled = !k.enabled;
                        k.enabled
                    };
                    let _ = app.emit("keepalive-toggled", enabled);
                }
                "dnd" | "shh" | "update" => {
                    let _ = app.emit("tray", id);
                }
                // the box in his menu; hidden, he has no menu to open
                "launcher" if st2.visible.load(Ordering::Relaxed) => drop(app.emit_to("main", "launcher-key", ())),
                "focus" | "reminders" | "notes" | "clipboard" | "launcher" | "settings" | "help" | "lab" => {
                    open_panel_inner(app, id)
                }
                _ => {}
            }
        })
        .on_tray_icon_event(move |tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                let app = tray.app_handle();
                let st = app.state::<Arc<Shared>>();
                if !st.visible.load(Ordering::Relaxed) {
                    apply_visibility(app, &st, true);
                }
                let _ = app.emit_to("main", "tray", "summon");
            }
        })
        .build(app)?;
    Ok(())
}

// ------------------------------------------------------------------ entry

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    crash::watch();
    backup::run(); // before the store plugin reads deskbud.json
    let shared = Arc::new(Shared {
        keep: Mutex::new(KeepCfg::default()),
        hit: Mutex::new(HitBox::default()),
        nudge_pending: Mutex::new(None),
        clip: Mutex::new(VecDeque::new()),
        clip_skip_seq: AtomicU32::new(0),
        pins: Mutex::new(clip::load_pins()),
        visible: AtomicBool::new(true),
        typing: AtomicBool::new(false),
        shelf_dragging: AtomicBool::new(false),
        tray_keep: Mutex::new(None),
        tray_dnd: Mutex::new(None),
        tray_hide: Mutex::new(None),
    });

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if ai::organize::on_args(app, &_args) { return; }
            // opened again while he's hidden: you want him back
            let st = app.state::<Arc<Shared>>();
            if !st.visible.load(Ordering::Relaxed) {
                apply_visibility(app, &st, true);
            }
            let _ = app.emit_to("main", "tray", "summon");
        }))
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .manage(shared.clone())
        .manage(pin::Pins::default())
        .invoke_handler(only_its_own(tauri::generate_handler![
            focus_me,
            set_colours,
            installed_apps,
            app_icons,
            work_out,
            typed_order,
            typed_state,
            typing_soon,
            tg_status,
            tg_connect,
            tg_link_wait,
            tg_cancel,
            tg_set,
            tg_claude,
            tg_test,
            tg_unlink,
            tg_send_files,
            tg_send_note,
            tg_send_text_file,
            pick_files,
            file_infos,
            ports_list,
            port_stop,
            app_updates,
            app_update,
            screens,
            screen_brightness,
            song_time,
            lrclib,
            hearing_set,
            hearing_take,
            hearing_turn_down,
            snippets_set,
            gh_status,
            gh_sign_in,
            gh_snapshot,
            file_lockers,
            app_focus,
            window_focus,
            window_there,
            agent_events,
            agent_day_events,
            inbox_pending,
            agent_focus,
            clip_set_png,
            save_day_png,
            menu_focus,
            shelf_drag,
            paths_exist,
            recent_files,
            recycle_files,
            drive_eject,
            bin_info,
            zip_files,
            bin_empty,
            beat_listen,
            loose_ends,
            claude_usage_status,
            claude_usage_set,
            claude_usage,
            claude_usage_seen,
            claude_usage_estimate,
            hush_apply,
            hush_release,
            media_pause_for_call,
            media_resume_after_call,
            app_close,
            pin_snip,
            pin_image,
            pin_data,
            pin_save,
            capture_list,
            capture_data,
            capture_delete,
            capture_reveal,
            capture_pin,
            capture_add_bytes,
            capture_add_path,
            capture_snip,
            open_studio,
            ocr_boxes,
            capture_clear,
            capture_keep,
            capture_save_png,
            studio_wallpaper,
            studio_drag,
            hotkeys::hotkeys_set,
            hotkeys::hotkeys_status,
            hotkeys::hotkeys_pause,
            hotkeys::hotkey_check,
            ai::ads::skip_ads_set,
            ai::index::controls::index_status,
            ai::index::controls::index_control,
            ai::auto::auto_list,
            ai::auto::auto_draft,
            ai::auto::auto_save,
            ai::auto::auto_set,
            ai::auto::auto_delete,
            ai::auto::auto_try,
            ai::auto::experience::auto_review,
            ai::auto::experience::auto_preview,
            ai::auto::experience::auto_history,
            ai::auto::experience::auto_screen_access,
            ai::auto::experience::auto_run_review,
            set_hitbox,
            set_keepalive,
            get_keepalive,
            do_nudge,
            get_monitors,
            get_taskbars,
            save_png,
            save_text,
            get_windows,
            get_foreground,
            get_cursor,
            clip_history,
            clip_pins,
            clip_pin,
            set_window_rect,
            open_welcome,
            claude_present,
            mic_mute,
            mic_muted,
            clip_set,
            clip_transform,
            clip_remove,
            clip_restore,
            shell_open,
            convert_targets,
            convert_file,
            file_ideas,
            file_let_go,
            form_say,
            due_find,
            due_remind,
            my_details,
            my_details_keep,
            file_say,
            file_do,
            file_stop,
            table_ask,
            table_ideas,
            table_save,
            plugs_list,
            plugs_found,
            plugs_read,
            plugs_add,
            plugs_remove,
            plugs_switch,
            install_tool,
            reveal_file,
            ocr_file,
            ocr_snip,
            ytdlp_available,
            download_media,
            claude_hooks_status,
            claude_approvals_status,
            claude_approvals_set,
            inbox_answer,
            exe_path,
            claude_hooks_set,
            agent_hooks_status,
            agent_hooks_set,
            agent_approvals_status,
            agent_approvals_set,
            skins_list,
            skins_open_folder,
            skins_create_template,
            skins_save_pack,
            characters_list,
            characters_open_folder,
            characters_create_starter,
            characters_import,
            characters_preview,
            characters_pick_folder,
            characters_pick_zip,
            local_update,
            install_local_update,
            update_can_install,
            update_fetch,
            update_install,
            calendar_outlook,
            calendar_fetch,
            open_panel,
            set_buddy_visible,
            set_dnd,
            set_typing,
            set_capture_hidden,
            quit
        ]))
        .setup(move |app| {
            let handle = app.handle().clone();

            if let Some(w) = app.get_webview_window("main") {
                if let Ok(h) = w.hwnd() {
                    win::make_noactivate(h.0 as isize);
                    win::make_frameless(h.0 as isize);
                }
            }

            // until his settings are read (main.ts → set_colours)
            handle.set_theme(Some(tauri::Theme::Light));

            hotkeys::start(handle.clone());

            build_tray(&handle, &shared)?;
            std::thread::spawn(pin::clean_temp);
            std::thread::spawn(hush::recover); // he crashed mid-call last time
            presence_worker(handle.clone(), shared.clone());
            cursor_worker(handle.clone(), shared.clone());
            sysmon_worker(handle.clone());
            clipboard_worker(handle.clone(), shared.clone());
            desk::worker(handle.clone(), shared.clone());
            awareness_worker(handle.clone(), shared.clone());
            expand::init(shared.clone());
            input::typing_worker(handle.clone(), shared.clone());
            input::hook_drop_paths(&handle);
            cc::upgrade_hooks();
            cc::worker(handle.clone());
            notify::start(handle.clone());
            inbox::worker(handle.clone());
            ai::setup(&handle);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building deskbud")
        .run(|_, event| {
            // quitting mid-call: don't leave anyone turned down
            if let tauri::RunEvent::Exit = event {
                hush::release();
                media::forget();
                beat::listen_stop();
            }
        });
}
