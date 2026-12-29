//! Organise a folder, fully automatic (local only). Rules first (certain), then the model
//! (organize_ai.rs) for the rest: what it's sure of moves, and files with meaningless names get a
//! name from their own text. What it isn't sure of stays where it is. Nothing asks for review:
//! the buddy says what he did, with Undo, and "What moved" opens a report.
//!
//! Two ways in: Explorer's right-click "Organise with Deskbud" on a folder or a folder's background
//! (a per-user registry verb that runs `deskbud.exe --organize "<folder>"`), and the buddy's menu
//! "Organise this folder…", which uses the folder of the File Explorer window you used last (the
//! active tab on Windows 11).
//!
//! Safety, since nobody checks first: nothing is ever deleted (leftovers go to a "Leftovers"
//! folder); every move is written to a journal as it happens, so Undo puts it all back even after
//! a crash; code projects, whole drives and Windows or app folders are refused; files changed in
//! the last 2 minutes (still downloading, open) and cloud-only files are left alone; only the
//! folder's own files move, into its own subfolders.
//!
//! Rules (measured on the user's Downloads, 2026-12-10: 43/43 right): installers, screenshots,
//! AI-made images, empty files, byte-identical copies, and zips already unpacked next to themselves.
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use crate::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Listener, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "ai-organize";
pub const LEFTOVERS: &str = "Leftovers";

const ATTR_HIDDEN: u32 = 0x2;
const ATTR_SYSTEM: u32 = 0x4;
/// OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS: the bytes are in the cloud, reading downloads them
const ATTR_CLOUD: u32 = 0x1000 | 0x40000 | 0x400000;
/// A file changed this recently may still be downloading or open: left for next time.
const SETTLE_SECS: u64 = 120;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Move {
    pub i: usize,
    pub name: String,
    /// subfolder of the plan's folder it goes to
    pub folder: String,
    pub reason: String,
    pub rule: &'static str,
    pub size: u64,
    /// the subfolder doesn't exist yet
    pub new_folder: bool,
    /// how sure: 1 for a rule, the model's probability for "ai"
    pub p: f32,
    pub sure: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Skip {
    pub name: String,
    pub why: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Plan {
    pub id: u64,
    pub dir: String,
    pub moves: Vec<Move>,
    /// files no rule is sure about (the AI step sorts these)
    pub rest: Vec<String>,
    pub skipped: Vec<Skip>,
    pub refused: Option<String>,
    /// folders a file may be sent to by `over` in apply()
    pub options: Vec<String>,
}

#[derive(Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct Journal {
    pub id: u64,
    pub dir: String,
    pub at: u64,
    /// (from, to)
    pub moved: Vec<(String, String)>,
    pub created: Vec<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Failed {
    pub name: String,
    pub why: String,
}

/// One thing the tidy did.
#[derive(Serialize, Clone, Debug)]
pub struct Done {
    pub name: String,
    /// where it went: a subfolder path ("Work\Dashboards"), or "" when only renamed
    pub folder: String,
    pub renamed: Option<String>,
    pub why: String,
    /// "rule" or "ai"
    pub by: &'static str,
}

/// What a tidy did, for the report window and the buddy.
#[derive(Serialize, Clone, Debug, Default)]
pub struct Report {
    pub id: u64,
    pub dir: String,
    /// running | done | stopped | undone
    pub stage: String,
    pub total: usize,
    pub looked: usize,
    /// what the AI step is doing, or why it's off
    pub note: String,
    pub done: Vec<Done>,
    pub left: Vec<Skip>,
    pub skipped: Vec<Skip>,
    pub failed: Vec<Failed>,
}

struct St {
    report: Option<Report>,
    journal: Option<Journal>,
}
fn st() -> &'static Mutex<St> {
    static S: Mutex<St> = Mutex::new(St { report: None, journal: None });
    &S
}
static RUNNING: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn journal_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("com.deskbud.app").join("organize")
}

fn say(app: &AppHandle, text: &str) {
    let _ = app.emit_to("main", "org:say", text);
}

fn folder_name(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| dir.display().to_string())
}

// ---------------------------------------------------------------- setup and entry points

pub fn setup(app: &AppHandle) {
    std::thread::spawn(|| {
        if let Err(e) = register_verb() {
            eprintln!("organise: right-click menu: {e}");
        }
    });

    let a = app.clone();
    app.listen_any("org:open", move |e| {
        let path = serde_json::from_str::<Value>(e.payload())
            .ok()
            .and_then(|v| v.get("path").and_then(|p| p.as_str()).map(String::from))
            .filter(|p| !p.is_empty());
        let a = a.clone();
        std::thread::spawn(move || match path.map(PathBuf::from).or_else(explorer_folder) {
            Some(p) => open(&a, p, false),
            None => say(&a, "Open the folder in File Explorer first, then ask me again. Or right-click any folder → <b>Organise with Deskbud</b>."),
        });
    });

    // the report window asks for the report when it has loaded
    let a = app.clone();
    app.listen_any("org:hello", move |_| {
        let g = st().lock().unwrap();
        if let Some(r) = &g.report {
            let _ = a.emit_to(LABEL, "org:report", r);
        }
    });

    let a = app.clone();
    app.listen_any("org:report-open", move |_| {
        let has = st().lock().unwrap().report.is_some();
        if has {
            show(&a);
        }
    });

    app.listen_any("org:stop", move |_| super::organize_ai::stop());

    // the report's "Look at them again": the same folder, without the memory of unsure files
    let a = app.clone();
    app.listen_any("org:again", move |_| {
        let dir = st().lock().unwrap().report.as_ref().map(|r| PathBuf::from(&r.dir));
        if let Some(d) = dir {
            let a = a.clone();
            std::thread::spawn(move || open(&a, d, true));
        }
    });

    let a = app.clone();
    app.listen_any("org:undo", move |e| {
        let id = serde_json::from_str::<Value>(e.payload()).ok().and_then(|v| v.get("id").and_then(|x| x.as_u64())).unwrap_or(0);
        let a = a.clone();
        std::thread::spawn(move || undo_run(&a, id));
    });

    app.listen_any("org:show", move |e| {
        if let Some(p) = serde_json::from_str::<Value>(e.payload()).ok().and_then(|v| v.get("path").and_then(|x| x.as_str()).map(String::from)) {
            let _ = std::process::Command::new("explorer.exe").arg(p).spawn();
        }
    });

    let a = app.clone();
    app.listen_any("org:close", move |_| {
        if let Some(w) = a.get_webview_window(LABEL) {
            let _ = w.close();
        }
    });

    // started by the right-click menu while Deskbud wasn't running
    let args: Vec<String> = std::env::args().collect();
    on_args(app, &args);
}

/// `deskbud.exe --organize "<folder>"` (from the right-click menu). Called at startup and, through
/// the single-instance hook in lib.rs, when Deskbud is already running. True if it was ours.
pub fn on_args(app: &AppHandle, args: &[String]) -> bool {
    let Some(k) = args.iter().position(|a| a == "--organize") else { return false };
    if let Some(p) = args.get(k + 1) {
        let p = PathBuf::from(p.trim().trim_matches('"'));
        let a = app.clone();
        std::thread::spawn(move || open(&a, p, false));
    }
    true
}

fn open(app: &AppHandle, dir: PathBuf, fresh_look: bool) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        say(app, "I'm still tidying another folder. Press <b>Stop</b> on my bubble first, or wait for me to finish.");
        return;
    }
    tidy(app, &dir, fresh_look);
    RUNNING.store(false, Ordering::SeqCst);
}

// ---------------------------------------------------------------- the tidy

fn tidy(app: &AppHandle, dir: &Path, fresh_look: bool) {
    let plan = scan(dir);
    if let Some(why) = &plan.refused {
        say(app, &why.replace("<code>", "<b>").replace("</code>", "</b>"));
        return;
    }
    let id = plan.id;
    let name = folder_name(dir);
    {
        let mut g = st().lock().unwrap();
        g.report = Some(Report { id, dir: plan.dir.clone(), stage: "running".into(), total: plan.moves.len() + plan.rest.len(), skipped: plan.skipped.clone(), ..Default::default() });
        g.journal = Some(Journal { id, dir: plan.dir.clone(), at: now_ms(), ..Default::default() });
    }
    let _ = app.emit_to("main", "org:start", json!({ "id": id, "name": name, "total": plan.moves.len() + plan.rest.len() }));
    for m in &plan.moves {
        place(app, id, &m.name, &m.folder, None, &m.reason, "rule");
    }
    // files the model wasn't sure about last time, unchanged since: not asked again
    let seen = if fresh_look { HashMap::new() } else { seen_load() };
    let (again, fresh): (Vec<String>, Vec<String>) = plan.rest.iter().cloned().partition(|n| seen.contains_key(&seen_key(dir, n)));
    for n in &again {
        leave(app, id, n, SKIPPED_UNSURE);
    }
    // the model's step only with Tidy folders on (Settings → AI); else they stay where they are
    if !fresh.is_empty() && super::aicfg::has(super::aicfg::Feature::Tidy) {
        super::organize_ai::tidy(app, id, dir, &fresh);
    } else {
        for n in &fresh {
            leave(app, id, n, "no rule fits, and AI sorting is off");
        }
    }
    finish(app, id, &name);
}

/// Move (and maybe rename) one file, record it in the journal (saved at once) and the report.
/// `folder` "" keeps it where it is (a rename only).
/// Folder "" renames it in place: then the caller still calls leave(), which counts it. Returns
/// the file's name now.
pub(super) fn place(app: &AppHandle, id: u64, name: &str, folder: &str, new_name: Option<&str>, why: &str, by: &'static str) -> String {
    let mut g = st().lock().unwrap();
    let St { report, journal } = &mut *g;
    let (Some(rep), Some(j)) = (report.as_mut().filter(|r| r.id == id), journal.as_mut()) else { return name.into() };
    let dir = PathBuf::from(&rep.dir);
    let r = move_one(&dir, name, folder, new_name, j);
    // saved either way: a failed move may still have made a folder
    save_journal(j);
    let now = match r {
        Ok(final_name) => {
            let renamed = (final_name != name).then(|| final_name.clone());
            rep.done.push(Done { name: name.into(), folder: folder.into(), renamed, why: why.into(), by });
            final_name
        }
        Err(why) => {
            rep.failed.push(Failed { name: name.into(), why });
            name.into()
        }
    };
    if !folder.is_empty() {
        rep.looked += 1;
        progress(app, rep, name);
    }
    now
}

/// A file the tidy leaves where it is, and why.
pub(super) fn leave(app: &AppHandle, id: u64, name: &str, why: &str) {
    let mut g = st().lock().unwrap();
    let Some(rep) = g.report.as_mut().filter(|r| r.id == id) else { return };
    rep.left.push(Skip { name: name.into(), why: why.into() });
    rep.looked += 1;
    progress(app, rep, name);
}

/// What the AI step is doing ("Waking the model…"), or why it's off.
pub(super) fn note(app: &AppHandle, id: u64, text: &str) {
    let mut g = st().lock().unwrap();
    let Some(rep) = g.report.as_mut().filter(|r| r.id == id) else { return };
    rep.note = text.into();
    progress(app, rep, "");
}

fn progress(app: &AppHandle, rep: &Report, current: &str) {
    let moved = rep.done.iter().filter(|d| !d.folder.is_empty()).count();
    let _ = app.emit_to("main", "org:progress", json!({ "id": rep.id, "looked": rep.looked, "total": rep.total, "moved": moved, "current": current, "note": rep.note }));
    let _ = app.emit_to(LABEL, "org:report", rep);
}

fn finish(app: &AppHandle, id: u64, name: &str) {
    let mut g = st().lock().unwrap();
    let Some(rep) = g.report.as_mut().filter(|r| r.id == id) else { return };
    let stopped = rep.looked < rep.total;
    rep.stage = if stopped { "stopped" } else { "done" }.into();
    // remember the ones it looked at and found no folder for, so the next tidy of this folder
    // doesn't ask the model again. Not the ones it never looked at: AI sorting was off, or the PC
    // was low on memory, and they were skipped for good after that
    let dir = PathBuf::from(&rep.dir);
    let mut seen = seen_load();
    for l in rep.left.iter().filter(|l| l.why.ends_with(FITS_NOWHERE) || l.why == SKIPPED_UNSURE) {
        seen.insert(seen_key(&dir, &l.name), now_ms());
    }
    seen_save(&seen);
    let moved = rep.done.iter().filter(|d| !d.folder.is_empty()).count();
    let renamed = rep.done.iter().filter(|d| d.renamed.is_some()).count();
    let mut tops: Vec<&str> = rep.done.iter().filter(|d| !d.folder.is_empty()).map(|d| d.folder.split('\\').next().unwrap_or("")).collect();
    tops.sort();
    tops.dedup();
    let _ = app.emit_to(
        "main",
        "org:done",
        json!({ "id": id, "name": name, "dir": rep.dir, "moved": moved, "renamed": renamed, "folders": tops.len(), "left": rep.left.len(), "skipped_unsure": rep.left.iter().filter(|l| l.why == SKIPPED_UNSURE).count(), "failed": rep.failed.len(), "stopped": stopped, "note": rep.note }),
    );
    let _ = app.emit_to(LABEL, "org:report", &*rep);
}

fn save_journal(j: &Journal) {
    let _ = std::fs::create_dir_all(journal_dir());
    let _ = std::fs::write(journal_dir().join(format!("{}.json", j.id)), serde_json::to_string_pretty(j).unwrap_or_default());
}

fn undo_run(app: &AppHandle, id: u64) {
    if RUNNING.load(Ordering::SeqCst) {
        super::organize_ai::stop();
        // let the run finish the file it's on and write its journal
        let t0 = std::time::Instant::now();
        while RUNNING.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    let file = journal_dir().join(format!("{id}.json"));
    let Some(j) = std::fs::read_to_string(&file).ok().and_then(|s| serde_json::from_str::<Journal>(&s).ok()) else {
        say(app, "I can't find the record of that tidy, so I can't undo it.");
        return;
    };
    let (restored, failed) = undo(&j);
    let _ = std::fs::rename(&file, journal_dir().join(format!("{id}.undone.json")));
    let mut g = st().lock().unwrap();
    if let Some(rep) = g.report.as_mut().filter(|r| r.id == id) {
        rep.stage = "undone".into();
        rep.failed = failed.clone();
        let _ = app.emit_to(LABEL, "org:report", &*rep);
    }
    let _ = app.emit_to("main", "org:undone", json!({ "restored": restored, "failed": failed.len() }));
}

// files left as unsure, by folder + name + size + modified time: not asked again until they change

/// Bumped whenever the sorting changes: a better organizer should look at the files the old one
/// wasn't sure about (the memory made a re-test skip every file it had left before).
const SORTER_VERSION: u32 = 12;
fn seen_file() -> PathBuf {
    let old = journal_dir().join("unsure.json");
    if old.exists() {
        let _ = std::fs::remove_file(old);
    }
    journal_dir().join(format!("unsure-v{SORTER_VERSION}.json"))
}
/// How the reason ends for a file the model looked at and found no folder for.
pub const FITS_NOWHERE: &str = "fits no folder";
/// Words used for the files the memory skipped; the report offers to look at them again.
pub const SKIPPED_UNSURE: &str = "I wasn't sure last time either";
fn seen_key(dir: &Path, name: &str) -> String {
    let md = std::fs::metadata(dir.join(name)).ok();
    let mtime = md.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    format!("{}|{}|{}|{}", dir.display().to_string().to_lowercase(), name.to_lowercase(), md.map(|m| m.len()).unwrap_or(0), mtime)
}
fn seen_load() -> HashMap<String, u64> {
    std::fs::read_to_string(seen_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn seen_save(m: &HashMap<String, u64>) {
    // forget after 90 days
    let cut = now_ms().saturating_sub(90 * 86_400_000);
    let m: HashMap<&String, &u64> = m.iter().filter(|(_, t)| **t >= cut).collect();
    let _ = std::fs::create_dir_all(journal_dir());
    let _ = std::fs::write(seen_file(), serde_json::to_string(&m).unwrap_or_default());
}

fn show(app: &AppHandle) {
    let title = st().lock().unwrap().report.as_ref().map(|r| format!("What I tidied in {}", folder_name(Path::new(&r.dir)))).unwrap_or_default();
    let w = match app.get_webview_window(LABEL) {
        Some(w) => {
            let g = st().lock().unwrap();
            if let Some(r) = &g.report {
                let _ = app.emit_to(LABEL, "org:report", r);
            }
            w
        }
        None => match WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("organize.html".into()))
            .title(&title)
            .inner_size(760.0, 640.0)
            .min_inner_size(480.0, 400.0)
            .center()
            .focused(true)
            .build()
        {
            Ok(w) => w,
            Err(e) => {
                eprintln!("organise window: {e}");
                return;
            }
        },
    };
    let _ = w.set_title(&title);
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
}

// ---------------------------------------------------------------- scanning and rules

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Why this folder must not be rearranged, if it mustn't.
pub fn refuse(dir: &Path) -> Option<String> {
    if !dir.is_dir() {
        return Some("That isn't a folder I can open.".into());
    }
    if dir.parent().is_none() || dir.parent().is_some_and(|p| p.as_os_str().is_empty()) {
        return Some("That's a whole drive. Pick a folder inside it.".into());
    }
    const MARKERS: &[&str] = &[".git", "package.json", "Cargo.toml", "pyproject.toml", "go.mod", "pom.xml", "build.gradle", "CMakeLists.txt", "composer.json", "Gemfile"];
    if let Some(m) = MARKERS.iter().find(|m| dir.join(m).exists()) {
        return Some(format!("This looks like a code project (it has <code>{}</code>). Rearranging it would break it, so I'll leave it.", esc(m)));
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        if let Some(e) = rd.flatten().find(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.ends_with(".sln") || n.ends_with(".csproj")
        }) {
            return Some(format!("This looks like a code project (it has <code>{}</code>). Rearranging it would break it, so I'll leave it.", esc(&e.file_name().to_string_lossy())));
        }
    }
    let mut p = dir.parent();
    while let Some(d) = p {
        if d.join(".git").exists() {
            return Some(format!("This folder is inside a code project (<code>{}</code>). Rearranging it would break it, so I'll leave it.", esc(&d.display().to_string())));
        }
        p = d.parent();
    }
    let low = dir.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string();
    let under = |var: &str| std::env::var(var).ok().map(|v| v.to_lowercase().trim_end_matches('\\').to_string()).filter(|v| !v.is_empty()).is_some_and(|v| low == v || low.starts_with(&format!("{v}\\")));
    if ["WINDIR", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "LOCALAPPDATA", "APPDATA"].iter().any(|v| under(v)) {
        return Some("That's a Windows or app folder. Moving things there can break programs, so I'll leave it.".into());
    }
    if std::env::var("USERPROFILE").ok().is_some_and(|u| u.to_lowercase().trim_end_matches('\\') == low) {
        return Some("That's your whole user folder. Pick one inside it, like Downloads or Desktop.".into());
    }
    None
}

/// Files to leave alone without a word, or with a reason worth showing.
fn skip_reason(name: &str, attrs: u32) -> Option<&'static str> {
    let n = name.to_lowercase();
    if attrs & (ATTR_HIDDEN | ATTR_SYSTEM) != 0 || n.starts_with("~$") || n == "desktop.ini" || n == "thumbs.db" {
        return Some("");
    }
    if [".crdownload", ".part", ".partial", ".download", ".opdownload", ".ytdl", ".tmp"].iter().any(|e| n.ends_with(e)) {
        return Some("still downloading");
    }
    if n.ends_with(".lnk") || n.ends_with(".url") {
        return Some("shortcut");
    }
    // never read by the model or moved: a file that may hold a password or key (the model put
    // "GitHub token - ghp_….txt" in Code Projects, 99% sure)
    if looks_secret(&n) {
        return Some("may hold a password or key, so I didn't open or move it");
    }
    // parts of a program or a site that only make sense where they were put
    if n.starts_with('.') {
        return Some("a program's settings file");
    }
    if n.ends_with(".log") {
        return Some("a program's log");
    }
    if is_site_verification(&n) {
        return Some("a website verification file");
    }
    None
}

/// A name that says it holds a secret: a token, password or key, or a key file's type.
fn looks_secret(n: &str) -> bool {
    const WORDS: &[&str] = &[
        "token", "password", "passwd", "secret", "credential", "apikey", "api key", "api_key", "api-key", "private key", "private_key", "recovery code", "recovery-code",
        "backup code", "backup-code", "seed phrase",
    ];
    // a token's own start, only at the start of a word ("desk-notes" has "sk-" in it)
    const TOKENS: &[&str] = &["ghp_", "gho_", "github_pat_", "glpat-", "xoxb-", "xoxp-", "sk-", "akia"];
    const EXTS: &[&str] = &[".pem", ".key", ".pfx", ".p12", ".ppk", ".kdbx", ".keystore", ".jks", ".env", ".asc", ".gpg"];
    WORDS.iter().any(|w| n.contains(w))
        || n.split([' ', '(', ')', '[', ']', ',']).any(|part| TOKENS.iter().any(|t| part.starts_with(t)))
        || EXTS.iter().any(|e| n.ends_with(e))
        || n.starts_with("id_rsa")
        || n.starts_with("id_ed25519")
}

/// Files a site owner downloads to prove the site is theirs: google1a2b….html, BingSiteAuth.xml.
fn is_site_verification(n: &str) -> bool {
    let google = n.strip_prefix("google").and_then(|r| r.strip_suffix(".html")).is_some_and(|h| h.len() >= 12 && h.chars().all(|c| c.is_ascii_hexdigit()));
    google || n == "bingsiteauth.xml" || (n.starts_with("yandex_") && n.ends_with(".html"))
}

struct F {
    name: String,
    path: PathBuf,
    size: u64,
    cloud: bool,
    mtime: u64,
}

const IMAGE: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp", "heic", "avif"];
const INSTALLER: &[&str] = &["exe", "msi", "msix", "msixbundle", "appx", "appxbundle"];
const ARCHIVE: &[&str] = &["zip", "7z", "rar"];
const VIDEO: &[&str] = &["mp4", "mkv", "mov", "avi", "wmv", "webm", "m4v"];
const AUDIO: &[&str] = &["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma"];

fn ext(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
fn stem(name: &str) -> String {
    Path::new(name).file_stem().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()
}
/// "report (1).pdf", "report - Copy.pdf", "Copy of report.pdf"
fn looks_like_copy(name: &str) -> bool {
    let s = stem(name).to_lowercase();
    s.starts_with("copy of ") || s.ends_with(" - copy") || {
        let t = s.trim_end();
        t.ends_with(')') && t.rfind(" (").is_some_and(|k| t[k + 2..t.len() - 1].chars().all(|c| c.is_ascii_digit()) && t.len() > k + 3)
    }
}

/// (target folder, reason, rule) for a file a rule is sure about.
fn rule(f: &F, subdirs: &[String], copy_of: Option<&str>) -> Option<(&'static str, String, &'static str)> {
    let n = f.name.to_lowercase();
    let e = ext(&f.name);
    if f.size == 0 && !f.cloud {
        return Some((LEFTOVERS, "empty file".into(), "empty"));
    }
    if let Some(o) = copy_of {
        return Some((LEFTOVERS, format!("same as {o}"), "copy"));
    }
    if ARCHIVE.contains(&e.as_str()) {
        let s = stem(&f.name);
        if let Some(d) = subdirs.iter().find(|d| d.eq_ignore_ascii_case(&s)) {
            return Some((LEFTOVERS, format!("already unpacked into {d}"), "unpacked"));
        }
    }
    if INSTALLER.contains(&e.as_str()) {
        return Some(("Installers", "setup program".into(), "installer"));
    }
    // the model has nothing to read in a video or a song, and guessed "Code Projects" for one
    if VIDEO.contains(&e.as_str()) {
        return Some(("Videos", "video".into(), "video"));
    }
    if AUDIO.contains(&e.as_str()) {
        return Some(("Music", "audio".into(), "audio"));
    }
    if IMAGE.contains(&e.as_str()) {
        if n.starts_with("screenshot") || n.starts_with("screencapture") || n.starts_with("screen shot") {
            return Some(("Screenshots", "screen capture".into(), "screenshot"));
        }
        if n.starts_with("chatgpt image") || n.starts_with("gemini_generated_image") || n.starts_with("dall·e") || n.starts_with("dall-e") {
            return Some(("AI images", "made by an AI image tool".into(), "ai-image"));
        }
    }
    None
}

fn same_bytes(a: &Path, b: &Path) -> bool {
    let (Ok(mut x), Ok(mut y)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    let (mut bx, mut by) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let (Ok(n), Ok(m)) = (x.read(&mut bx), y.read(&mut by)) else { return false };
        if n != m || bx[..n] != by[..m] {
            return false;
        }
        if n == 0 {
            return true;
        }
    }
}

/// copy index → the file it's a byte-identical copy of. The "original" is the one whose name
/// doesn't look like a copy, else the oldest. Cloud-only files are never read.
fn duplicates(files: &[F]) -> HashMap<usize, usize> {
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, f) in files.iter().enumerate() {
        if f.size > 0 && !f.cloud && f.size <= 2 << 30 {
            by_size.entry(f.size).or_default().push(i);
        }
    }
    let mut out = HashMap::new();
    for group in by_size.values().filter(|g| g.len() > 1) {
        let mut clusters: Vec<Vec<usize>> = Vec::new();
        for &i in group {
            match clusters.iter_mut().find(|c| same_bytes(&files[c[0]].path, &files[i].path)) {
                Some(c) => c.push(i),
                None => clusters.push(vec![i]),
            }
        }
        for c in clusters.into_iter().filter(|c| c.len() > 1) {
            let orig = *c.iter().min_by_key(|&&i| (looks_like_copy(&files[i].name), files[i].mtime, files[i].name.len())).unwrap();
            for &i in &c {
                if i != orig {
                    out.insert(i, orig);
                }
            }
        }
    }
    out
}

pub fn scan(dir: &Path) -> Plan {
    match refuse(dir) {
        Some(why) => Plan { refused: Some(why), ..empty(dir) },
        None => plan_for(dir),
    }
}

fn empty(dir: &Path) -> Plan {
    Plan { id: now_ms(), dir: dir.display().to_string(), moves: Vec::new(), rest: Vec::new(), skipped: Vec::new(), refused: None, options: Vec::new() }
}

/// The plan for a folder that may be rearranged (scan checks that first).
fn plan_for(dir: &Path) -> Plan {
    let mut plan = empty(dir);
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) => {
            plan.refused = Some(format!("I can't read this folder ({e})."));
            return plan;
        }
    };
    let (mut subdirs, mut files) = (Vec::new(), Vec::new());
    for e in rd.flatten() {
        let Ok(md) = e.metadata() else { continue };
        let name = e.file_name().to_string_lossy().to_string();
        let attrs = md.file_attributes();
        if md.is_dir() {
            if attrs & (ATTR_HIDDEN | ATTR_SYSTEM) == 0 {
                subdirs.push(name);
            }
            continue;
        }
        if let Some(why) = skip_reason(&name, attrs) {
            if !why.is_empty() {
                plan.skipped.push(Skip { name, why: why.into() });
            }
            continue;
        }
        let mtime = md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        if now_ms() / 1000 < mtime + SETTLE_SECS && !cfg!(test) {
            plan.skipped.push(Skip { name, why: "changed a moment ago (still downloading or open?)".into() });
            continue;
        }
        files.push(F { name, path: e.path(), size: md.len(), cloud: attrs & ATTR_CLOUD != 0, mtime });
    }
    files.sort_by_key(|f| f.name.to_lowercase());
    let dups = duplicates(&files);
    for (i, f) in files.iter().enumerate() {
        match rule(f, &subdirs, dups.get(&i).map(|&o| files[o].name.as_str())) {
            Some((target, reason, rule)) => {
                let existing = subdirs.iter().find(|s| s.eq_ignore_ascii_case(target)).cloned();
                plan.moves.push(Move {
                    i: plan.moves.len(),
                    name: f.name.clone(),
                    new_folder: existing.is_none(),
                    folder: existing.unwrap_or_else(|| target.to_string()),
                    reason,
                    rule,
                    size: f.size,
                    p: 1.0,
                    sure: true,
                });
            }
            None => plan.rest.push(f.name.clone()),
        }
    }
    plan
}

// ---------------------------------------------------------------- moving and undoing

/// `path`, or "name (2).ext", "name (3).ext"… if that's taken.
pub fn unique(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let dir = path.parent().unwrap_or(Path::new(""));
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let (s, e) = match name.rfind('.') {
        Some(k) if k > 0 => (name[..k].to_string(), name[k..].to_string()),
        _ => (name.clone(), String::new()),
    };
    for n in 2..10_000 {
        let p = dir.join(format!("{s} ({n}){e}"));
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{s} ({}){e}", now_ms()))
}

fn friendly(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(32) | Some(33) => "it's open in another app".into(),
        Some(5) => "Windows didn't allow it".into(),
        _ if e.kind() == std::io::ErrorKind::NotFound => "it isn't there any more".into(),
        _ => e.to_string(),
    }
}

/// Move the picked files. Only names from the plan are used, and only into subfolders of its folder.
/// `over`: a different folder you chose for a file (one of the plan's options).
pub fn apply(plan: &Plan, pick: &[usize], over: &HashMap<usize, String>) -> (Journal, Vec<Failed>) {
    let dir = PathBuf::from(&plan.dir);
    let mut j = Journal { id: plan.id, dir: plan.dir.clone(), at: now_ms(), ..Default::default() };
    let mut failed = Vec::new();
    for m in plan.moves.iter().filter(|m| pick.contains(&m.i)) {
        let target = over.get(&m.i).filter(|f| plan.options.contains(f)).unwrap_or(&m.folder);
        if let Err(why) = move_one(&dir, &m.name, target, None, &mut j) {
            failed.push(Failed { name: m.name.clone(), why });
        }
    }
    (j, failed)
}

/// Move `name` (a file directly in `dir`) into the subfolder `folder` ("" = stay), as `new_name`
/// (+ its own extension) if given, never over another file. Folders it makes and the move are
/// recorded in `j`. The final name, or why not.
pub fn move_one(dir: &Path, name: &str, folder: &str, new_name: Option<&str>, j: &mut Journal) -> Result<String, String> {
    if name.contains(['\\', '/']) || name == ".." {
        return Err("not a file in this folder".into());
    }
    let target = if folder.is_empty() {
        String::new()
    } else {
        super::organize_ai::clean_path(folder).filter(|t| t != super::organize_ai::LEAVE).ok_or_else(|| format!("\"{folder}\" isn't a folder name I can use"))?
    };
    let file_name = match new_name.and_then(super::organize_ai::file_words) {
        Some(n) => match Path::new(name).extension() {
            Some(e) => format!("{n}.{}", e.to_string_lossy()),
            None => n,
        },
        None => name.to_string(),
    };
    if target.is_empty() && file_name == name {
        return Ok(file_name);
    }
    let from = dir.join(name);
    // "Work\Dashboards" may need both levels; each one made is recorded for Undo
    let mut level = dir.to_path_buf();
    for part in target.split('\\').filter(|p| !p.is_empty()) {
        level = level.join(part);
        if !level.is_dir() {
            std::fs::create_dir(&level).map_err(|e| format!("couldn't make the folder {} ({})", target.replace('\\', " › "), friendly(&e)))?;
            j.created.push(level.display().to_string());
        }
    }
    let to = unique(&level.join(&file_name));
    std::fs::rename(&from, &to).map_err(|e| friendly(&e))?;
    j.moved.push((from.display().to_string(), to.display().to_string()));
    Ok(to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(file_name))
}

/// Put everything back where it was. A file you've since moved or deleted is skipped; if its old
/// place is taken it comes back as "name (2).ext". Folders the tidy made go if they're empty.
pub fn undo(j: &Journal) -> (usize, Vec<Failed>) {
    let mut restored = 0;
    let mut failed = Vec::new();
    for (from, to) in j.moved.iter().rev() {
        let (from, to) = (PathBuf::from(from), PathBuf::from(to));
        let name = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !to.exists() {
            failed.push(Failed { name, why: "it was moved or deleted since".into() });
            continue;
        }
        match std::fs::rename(&to, unique(&from)) {
            Ok(()) => restored += 1,
            Err(e) => failed.push(Failed { name, why: friendly(&e) }),
        }
    }
    for d in j.created.iter().rev() {
        let _ = std::fs::remove_dir(d); // only succeeds when empty; inner folders go first
    }
    (restored, failed)
}

// ---------------------------------------------------------------- File Explorer

/// "file:///C:/Users/me/My%20Files" → C:\Users\me\My Files (and file://server/share → \\server\share).
fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let rest = if let Some(r) = url.strip_prefix("file:///") {
        r.to_string()
    } else if let Some(r) = url.strip_prefix("file://") {
        format!("//{r}")
    } else {
        return None;
    };
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    let s = String::from_utf8(out).ok()?.replace('/', "\\");
    (!s.is_empty()).then(|| PathBuf::from(s))
}

/// The folder shown in the File Explorer window you used last (its active tab), if there is one.
fn explorer_folder() -> Option<PathBuf> {
    use windows::core::{Interface, BOOL};
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, IServiceProvider, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{IShellBrowser, IShellWindows, IWebBrowser2, ShellWindows, SID_STopLevelBrowser};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, FindWindowExW, GetClassNameW, IsWindowVisible};

    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let v = unsafe { &mut *(l.0 as *mut Vec<isize>) };
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
        if String::from_utf16_lossy(&buf[..n]) == "CabinetWClass" && unsafe { IsWindowVisible(h) }.as_bool() {
            v.push(h.0 as isize);
        }
        true.into()
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let found = (|| -> Option<PathBuf> {
            // Explorer windows, top of the z-order (used last) first
            let mut order: Vec<isize> = Vec::new();
            let _ = EnumWindows(Some(each), LPARAM(&mut order as *mut _ as isize));
            let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
            let mut tabs: Vec<(isize, isize, PathBuf)> = Vec::new();
            for i in 0..sw.Count().ok()? {
                let Ok(d) = sw.Item(&VARIANT::from(i)) else { continue };
                let Ok(wb) = d.cast::<IWebBrowser2>() else { continue };
                let Ok(top) = wb.HWND() else { continue };
                let Some(path) = wb.LocationURL().ok().and_then(|u| file_url_to_path(&u.to_string())) else { continue };
                let tab = wb
                    .cast::<IServiceProvider>()
                    .ok()
                    .and_then(|sp| sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser).ok())
                    .and_then(|sb| sb.GetWindow().ok())
                    .map(|h| h.0 as isize)
                    .unwrap_or(0);
                tabs.push((top.0, tab, path));
            }
            for top in order {
                let mine: Vec<&(isize, isize, PathBuf)> = tabs.iter().filter(|t| t.0 == top).collect();
                if mine.is_empty() {
                    continue;
                }
                // Windows 11 tabs: the active one is the first ShellTabWindowClass child
                let active = FindWindowExW(Some(HWND(top as _)), None, windows::core::w!("ShellTabWindowClass"), None).map(|h| h.0 as isize).unwrap_or(0);
                return Some(mine.iter().find(|t| t.1 != 0 && t.1 == active).unwrap_or(&mine[0]).2.clone());
            }
            None
        })();
        CoUninitialize();
        found
    }
}

/// Explorer's right-click "Organise with Deskbud" on folders and folder backgrounds, for this user
/// only (no admin). On Windows 11 it's under "Show more options". Not registered from dev builds,
/// so a test exe never takes over the menu.
fn register_verb() -> std::io::Result<()> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let exe = std::env::current_exe()?.display().to_string();
    if exe.to_lowercase().contains("cargo-target") || exe.to_lowercase().contains("\\target\\") {
        return Ok(());
    }
    let hk = RegKey::predef(HKEY_CURRENT_USER);
    for (base, arg) in [(r"Software\Classes\Directory\shell\DeskbudOrganize", "%1"), (r"Software\Classes\Directory\Background\shell\DeskbudOrganize", "%V")] {
        let (k, _) = hk.create_subkey(base)?;
        k.set_value("", &"Organise with Deskbud")?;
        k.set_value("Icon", &format!("\"{exe}\",0"))?;
        let (c, _) = hk.create_subkey(format!(r"{base}\command"))?;
        c.set_value("", &format!("\"{exe}\" --organize \"{arg}\""))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("deskbud-org-{tag}-{}", now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn nested_folders_overrides_and_bad_paths() {
        let d = tmp("nested");
        for n in ["a.twbx", "b.pdf", "c.txt"] {
            std::fs::write(d.join(n), n).unwrap();
        }
        let mv = |i: usize, name: &str, folder: &str| Move { i, name: name.into(), folder: folder.into(), reason: String::new(), rule: "ai", size: 1, new_folder: true, p: 0.95, sure: true };
        let mut p = empty(&d);
        p.moves = vec![mv(0, "a.twbx", "Work\\Dashboards"), mv(1, "b.pdf", "Money & Taxes"), mv(2, "c.txt", "..\\outside")];
        p.options = vec!["Work\\Dashboards".into(), "Money & Taxes".into(), "Study".into()];
        // your pick of another folder is used when it's one of the plan's; anything else is ignored
        let over: HashMap<usize, String> = [(1, "Study".to_string()), (0, "C:\\Windows".to_string())].into();
        let (j, failed) = apply(&p, &[0, 1, 2], &over);
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert_eq!(failed[0].name, "c.txt");
        assert!(d.join("Work\\Dashboards\\a.twbx").exists() && d.join("Study\\b.pdf").exists() && d.join("c.txt").exists());
        assert_eq!(j.created.len(), 3, "Work, Work\\Dashboards, Study");
        let (restored, failed) = undo(&j);
        assert_eq!((restored, failed.len()), (2, 0));
        assert!(!d.join("Work").exists() && !d.join("Study").exists());
        assert!(d.join("a.twbx").exists() && d.join("b.pdf").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn leaves_secrets_and_program_files() {
        let left = |n: &str| skip_reason(n, 0).is_some();
        // secrets: never read, never moved
        assert!(left("GitHub token - ghp_EXAMPLEabc123.txt"));
        assert!(left("ghp_abc123.txt") && left("sk-proj-abc.txt") && left("My passwords.xlsx") && left("server.pem") && left("id_rsa") && left("aws api key.txt"));
        // "sk-" inside a word is not a key; ordinary files go on to the rules and the model
        assert!(!left("desk-notes.pdf") && !left("task-list.xlsx") && !left("Form16.pdf") && !left("Keynote talk.pdf"));
        // a program's or a site's own files
        assert!(left(".gitignore") && left(".env") && left("dev_rfc.log"));
        assert!(left("google44c383da65616c83.html") && left("BingSiteAuth.xml"));
        assert!(!left("google maps directions.html") && !left("googleplay.html"));
    }

    #[test]
    fn rules_and_moves_and_undo() {
        let d = tmp("rules");
        let w = |n: &str, b: &[u8]| std::fs::write(d.join(n), b).unwrap();
        w("setup.exe", b"MZ");
        w("snapclean.mp4", b"vid");
        w("song.MP3", b"mp3");
        w("Screenshot 2026-06-10 223842.png", b"png");
        w("ChatGPT Image Jul 31, 2026.png", b"png2");
        w("empty.txt", b"");
        w("site.zip", b"PK");
        std::fs::create_dir(d.join("site")).unwrap();
        w("report.pdf", b"same bytes");
        w("report (1).pdf", b"same bytes");
        w("other.pdf", b"different!");
        w("notes.docx", b"doc");
        w("half.pdf.crdownload", b"x");
        std::fs::create_dir(d.join("screenshots")).unwrap(); // existing folder, other case

        let p = plan_for(&d); // %TEMP% is under AppData, which scan() rightly refuses
        assert!(p.refused.is_none());
        let get = |n: &str| p.moves.iter().find(|m| m.name == n).map(|m| (m.folder.as_str(), m.rule));
        assert_eq!(get("setup.exe"), Some(("Installers", "installer")));
        assert_eq!(get("snapclean.mp4"), Some(("Videos", "video")));
        assert_eq!(get("song.MP3"), Some(("Music", "audio")));
        assert_eq!(get("Screenshot 2026-06-10 223842.png"), Some(("screenshots", "screenshot")));
        assert_eq!(get("ChatGPT Image Jul 31, 2026.png"), Some(("AI images", "ai-image")));
        assert_eq!(get("empty.txt"), Some((LEFTOVERS, "empty")));
        assert_eq!(get("site.zip"), Some((LEFTOVERS, "unpacked")));
        assert_eq!(get("report (1).pdf"), Some((LEFTOVERS, "copy")));
        assert_eq!(get("report.pdf"), None);
        assert!(p.rest.contains(&"other.pdf".to_string()) && p.rest.contains(&"notes.docx".to_string()));
        assert!(p.skipped.iter().any(|s| s.name == "half.pdf.crdownload"));
        assert!(!p.moves.iter().find(|m| m.name.starts_with("Screenshot")).unwrap().new_folder);

        // a file already at the destination gets a "(2)" name
        std::fs::create_dir(d.join("Installers")).unwrap();
        w("Installers\\setup.exe", b"older");
        let all: Vec<usize> = p.moves.iter().map(|m| m.i).collect();
        let (j, failed) = apply(&p, &all, &HashMap::new());
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(j.moved.len(), p.moves.len());
        assert!(d.join("Installers\\setup (2).exe").exists() && d.join("AI images").is_dir());
        assert!(!d.join("setup.exe").exists());

        let (restored, failed) = undo(&j);
        assert_eq!(restored, p.moves.len());
        assert!(failed.is_empty());
        assert!(d.join("setup.exe").exists() && d.join("report (1).pdf").exists());
        assert!(!d.join("AI images").exists(), "made by the tidy, now empty: removed");
        assert!(d.join("Installers").exists(), "was there before: kept");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn refuses_code_projects_and_system_folders() {
        let d = tmp("code");
        std::fs::write(d.join("package.json"), "{}").unwrap();
        assert!(refuse(&d).unwrap().contains("code project"));
        let sub = d.join("src");
        std::fs::create_dir(&sub).unwrap();
        let _ = std::fs::remove_file(d.join("package.json"));
        std::fs::create_dir(d.join(".git")).unwrap();
        assert!(refuse(&sub).unwrap().contains("inside a code project"));
        assert!(refuse(Path::new("C:\\")).unwrap().contains("drive"));
        assert!(refuse(Path::new(&std::env::var("WINDIR").unwrap())).is_some());
        let _ = std::fs::remove_dir_all(&d);
        let ok = tmp("plain");
        // temp usually lives under LOCALAPPDATA, which is refused as an app folder (CI keeps it elsewhere)
        let in_appdata = std::env::var("LOCALAPPDATA").is_ok_and(|l| ok.to_string_lossy().to_lowercase().starts_with(&l.to_lowercase()));
        if in_appdata {
            assert!(refuse(&ok).is_some_and(|r| r.contains("app folder")));
        }
        let _ = std::fs::remove_dir_all(&ok);
    }

    #[test]
    fn copies_urls_and_unique_names() {
        assert!(looks_like_copy("report (1).pdf") && looks_like_copy("a - Copy.txt") && looks_like_copy("Copy of a.txt"));
        assert!(!looks_like_copy("Superstore Sales (Q1).twbx") && !looks_like_copy("report.pdf"));
        assert_eq!(file_url_to_path("file:///C:/Users/me/My%20Files").unwrap(), PathBuf::from(r"C:\Users\me\My Files"));
        assert_eq!(file_url_to_path("file://server/share/x").unwrap(), PathBuf::from(r"\\server\share\x"));
        assert!(file_url_to_path("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}").is_none());
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("esc", |t| { let _ = esc(t); }),
            ("looks_secret", |t| { let _ = looks_secret(t); }),
            ("is_site_verification", |t| { let _ = is_site_verification(t); }),
            ("ext", |t| { let _ = ext(t); }),
            ("stem", |t| { let _ = stem(t); }),
            ("looks_like_copy", |t| { let _ = looks_like_copy(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
