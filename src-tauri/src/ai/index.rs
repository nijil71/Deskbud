//! What's *in* your pictures and documents, so the phone agent can find "the picture of a person
//! standing on a wall" or "the pdf about my rent agreement" when you don't know the file's name.
//!
//! While you're away from the PC (idle a few minutes, or locked; on power; not in a call) it looks
//! at one file at a time: a picture gets a one-or-two-sentence caption from the vision model plus
//! any text Windows OCR reads in it; a document gets its first page of text. Each is turned into
//! a meaning vector by a small embedding model, so a search matches on meaning ("puppy at the
//! sea" finds "a dog running on a beach"), not only on shared words. It stops the moment you're
//! back, or when a phone message needs the memory, and carries on later where it left off.
//!
//! Stored in %LOCALAPPDATA%\Deskbud\agent\index.json. Remote providers receive the content sent to them.

pub mod controls;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use crate::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::win;

const VISION_PORT: u16 = 8486;
const EMBED_PORT: u16 = 8488;
/// Qwen3-Embedding is trained to be cut short (Matryoshka): 512 of its 1024 numbers lose little.
const DIM: usize = 512;
/// You count as away after this long without touching the keyboard or mouse.
const AWAY: Duration = Duration::from_secs(4 * 60);
/// The vision model (Mind + its picture reader, ~2.4 GB while it reads) needs about this much memory free to run well.
const VISION_FREE_MB: u64 = 2500;
/// The same without its picture reader, which takes about 0.7 GB: enough for documents.
const TEXT_FREE_MB: u64 = 1800;
/// A phone message pauses indexing this long (the agent's own model wants the memory).
const YIELD_FOR: Duration = Duration::from_secs(10 * 60);
const EMBED_IDLE: Duration = Duration::from_secs(5 * 60);

const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif"];
const DOCS: &[&str] = &["pdf", "docx", "pptx", "xlsx", "txt", "md", "csv", "rtf"];
const SKIP_DIRS: &[&str] = &["node_modules", "target", "dist", "build", "venv", ".venv", "__pycache__", "appdata", "site-packages", "bin", "obj", "out", ".next", "vendor"];
const PROJECT_MARKS: &[&str] = &[".git", "package.json", "Cargo.toml", "pyproject.toml", "go.mod", "pom.xml", "build.gradle", "composer.json"];

const CAPTION_PROMPT: &str = "Describe this picture for a search index in 1 or 2 plain sentences (at most 50 words): who or what is in it, what they're doing, the place, and notable objects or colours. If it's a screenshot, say which app or site and what it shows. Don't guess people's names.";
const QUERY_INSTRUCT: &str = "Instruct: Given a description of a photo or document someone is looking for, find the matching file\nQuery: ";

// ------------------------------------------------------------------ the store

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Entry {
    path: String,
    size: u64,
    mtime: u64,
    /// "picture" or "document"
    kind: String,
    /// the caption (+ text read in it), or the document's first text
    text: String,
    /// the meaning vector, normalised and scaled to -127..127
    vec: Vec<i8>,
    /// a file that couldn't be read is remembered too, so it isn't tried every time
    #[serde(default)]
    failed: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Store {
    files: Vec<Entry>,
    /// which search model made the vectors (embed_sig); "" in files from before there was a choice
    #[serde(default)]
    embed: String,
    #[serde(default)]
    last_scan: u64,
}

/// The search model the stored vectors came from.
static STORE_SIG: Mutex<Option<String>> = Mutex::new(None);

/// The search model changed: the vectors go (the captions and text stay), and are made again
/// from that text (reembed_one), far quicker than reading every file again.
fn check_sig() -> Result<(), String> {
    let _ = store();
    let snapshot = super::modelstate::snapshot(Role::Embed)?;
    let generation = controls::epoch();
    super::modelstate::with_current(&[&snapshot], || { controls::commit_if_current(generation, || {
        let mut signature = STORE_SIG.lock().unwrap();
        if signature.as_deref() == Some(snapshot.signature.as_str()) { return; }
        log("the search model changed: making the vectors again");
        for entry in store().lock().unwrap().values_mut() { entry.vec.clear(); }
        *signature = Some(snapshot.signature.clone());
        drop(signature);
        save();
    }); })
}

/// One entry that has its text but no vector (the search model changed): give it one.
fn reembed_one() -> Option<Result<(), String>> {
    let generation = controls::epoch();
    let (path, text) = store().lock().unwrap().values().find(|entry| !entry.failed && entry.vec.is_empty() && !entry.text.is_empty()).map(|entry| (entry.path.clone(), entry.text.clone()))?;
    Some((|| {
        let snapshot = super::modelstate::snapshot(Role::Embed)?;
        check_sig()?;
        let name = Path::new(&path).file_name().unwrap_or_default().to_string_lossy().to_string();
        let vectors = embed_texts(&[format!("{name}. {text}")])?;
        super::modelstate::with_current(&[&snapshot], || { controls::commit_if_current(generation, || {
            if let Some(entry) = store().lock().unwrap().get_mut(&path) { entry.vec = quantize(&vectors[0]); }
            save();
        }); })
    })())
}

/// The brain can look at pictures: its own picture reader, or a model elsewhere that sees.
fn can_see() -> bool {
    match provider::remote(Role::Brain) {
        Some(r) => r.vision,
        None => vision_files().ok().flatten().is_some(),
    }
}

/// A request to the brain: the vision server here, or the model elsewhere.
fn ask_brain(body: &Value, timeout: Duration) -> Result<Value, String> {
    let snapshot = super::modelstate::snapshot(Role::Brain)?;
    let result = match provider::remote(Role::Brain) {
        Some(remote) => provider::chat(&remote, body, timeout),
        None => post(VISION_PORT, "/v1/chat/completions", body, timeout),
    }?;
    snapshot.current()?;
    Ok(result)
}

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join(r"Deskbud\agent")
}
fn store_path() -> PathBuf {
    dir().join("index.json")
}

fn store() -> &'static Mutex<HashMap<String, Entry>> {
    static S: std::sync::OnceLock<Mutex<HashMap<String, Entry>>> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let s: Store = std::fs::read_to_string(store_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        controls::LAST_SCAN.store(s.last_scan, Ordering::Relaxed);
        *STORE_SIG.lock().unwrap() = Some(s.embed.clone());
        Mutex::new(s.files.into_iter().map(|e| (e.path.clone(), e)).collect())
    })
}

fn save() {
    let files: Vec<Entry> = store().lock().unwrap().values().cloned().collect();
    let embed = STORE_SIG.lock().unwrap().clone().unwrap_or_default();
    let result = serde_json::to_vec(&Store { files, embed, last_scan: controls::LAST_SCAN.load(Ordering::Relaxed) })
        .map_err(|error| error.to_string()).and_then(|bytes| controls::persist(&store_path(), &bytes));
    let mut error = controls::LAST_ERROR.lock().unwrap();
    *error = if result.is_ok() { String::new() } else { "Could not save the index. Check free disk space and access to the index folder, then resume or rebuild.".into() };
}

fn log(s: &str) {
    super::agent::log(&format!("index: {s}"));
}

// ------------------------------------------------------------------ which files

struct Found {
    path: PathBuf,
    size: u64,
    mtime: u64,
    kind: &'static str,
}

/// Downloads, Desktop, Documents and Pictures (screenshots included), 4 folders deep, without
/// code projects, hidden folders or files that are only in the cloud. Newest first.
fn files() -> Vec<Found> {
    let mut roots: Vec<PathBuf> = super::agent::folders("any").into_iter().map(|(_, p)| p).collect();
    roots.dedup();
    let mut out: Vec<Found> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut budget = 40_000usize;
    for r in roots {
        let mut stack = vec![(r, 0usize)];
        while let Some((d, depth)) = stack.pop() {
            if !seen.insert(d.clone()) {
                continue;
            }
            if depth > 0 && PROJECT_MARKS.iter().any(|m| d.join(m).exists()) {
                continue;
            }
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                budget = budget.saturating_sub(1);
                if budget == 0 {
                    break;
                }
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_lowercase();
                let Ok(md) = e.metadata() else { continue };
                use std::os::windows::fs::MetadataExt;
                let attrs = md.file_attributes();
                if attrs & 0x2 != 0 || name.starts_with('.') || name.starts_with('~') {
                    continue; // hidden, or Office's lock files
                }
                if md.is_dir() {
                    if depth < 4 && !SKIP_DIRS.contains(&name.as_str()) {
                        stack.push((p, depth + 1));
                    }
                    continue;
                }
                if secret_name(&name) {
                    continue; // "GitHub token.txt": never read
                }
                if attrs & (0x1000 | 0x40000 | 0x400000) != 0 {
                    continue; // only in the cloud: reading it would download it
                }
                let ext = name.rsplit_once('.').map(|x| x.1).unwrap_or("");
                let kind = if PICTURES.contains(&ext) && (15_000..40 << 20).contains(&md.len()) {
                    "picture"
                } else if DOCS.contains(&ext) && md.len() > 0 && md.len() < 100 << 20 {
                    "document"
                } else {
                    continue;
                };
                let mtime = md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                out.push(Found { path: p, size: md.len(), mtime, kind });
            }
        }
    }
    out.sort_by(|a, b| b.mtime.cmp(&a.mtime));
    out
}

// ------------------------------------------------------------------ when

static PAUSE_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
static DONE: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static WORKING: AtomicBool = AtomicBool::new(false);

/// A phone message came in: give the memory back to the agent's model, now, for a while.
pub fn yield_now() {
    *PAUSE_UNTIL.lock().unwrap() = Some(Instant::now() + YIELD_FOR);
    if vision().lock().unwrap().take().is_some() {
        log("paused for a phone message");
    }
}

fn paused() -> bool {
    PAUSE_UNTIL.lock().unwrap().is_some_and(|t| Instant::now() < t)
}

/// Away from the PC, and the PC can spare the work.
fn away() -> Result<(), &'static str> {
    if paused() {
        return Err("a phone message");
    }
    if !(win::is_locked() || win::your_idle_ms() >= AWAY.as_millis() as u64) {
        return Err("you're here");
    }
    let (has_battery, pct, charging) = win::battery();
    if has_battery && !charging && pct < 60 {
        return Err("on battery");
    }
    if win::mic_in_use() {
        return Err("in a call");
    }
    Ok(())
}

/// How far it's got: (files looked at, files there are, working right now).
pub fn progress() -> (usize, usize, bool) {
    (DONE.load(Ordering::Relaxed), TOTAL.load(Ordering::Relaxed), WORKING.load(Ordering::Relaxed))
}

pub fn setup() {
    if std::env::var("DESKBUD_NO_INDEX").is_ok() {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(90)); // after startup's own work
        let mut last_scan: Option<Instant> = None;
        let mut queue: Vec<Found> = Vec::new();
        let mut generation = controls::epoch();
        loop {
            if generation != controls::epoch() {
                generation = controls::epoch();
                queue.clear();
                last_scan = None;
            }
            controls::QUEUED.store(queue.len(), Ordering::Relaxed);
            if controls::paused() {
                WORKING.store(false, Ordering::Relaxed);
                vision().lock().unwrap().take();
                embed().lock().unwrap().take();
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            // stop what isn't needed
            if embed().lock().unwrap().as_ref().is_some_and(|s| s.1.elapsed() > EMBED_IDLE) {
                embed().lock().unwrap().take();
            }
            // Find anything off: nothing read, both models stopped
            if !super::aicfg::has(super::aicfg::Feature::Find) {
                vision().lock().unwrap().take();
                embed().lock().unwrap().take();
                WORKING.store(false, Ordering::Relaxed);
                std::thread::sleep(Duration::from_secs(30));
                continue;
            }
            let _ = store();
            if let Err(error) = check_sig() {
                log(&error);
                std::thread::sleep(Duration::from_secs(30));
                continue;
            }
            if let Err(why) = away() {
                if vision().lock().unwrap().take().is_some() {
                    log(&format!("stopped: {why}"));
                }
                WORKING.store(false, Ordering::Relaxed);
                std::thread::sleep(Duration::from_secs(30));
                continue;
            }
            // vectors to make again first (a new search model): quick, from text already read
            match reembed_one() {
                Some(Ok(())) => continue,
                Some(Err(why)) => {
                    log(&format!("later: {why}"));
                    *controls::LAST_ERROR.lock().unwrap() = format!("Model or resources unavailable: {why}. Check Settings → AI and retry when resources are available.");
                    WORKING.store(false, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_secs(30));
                    continue;
                }
                None => {}
            }
            if last_scan.is_none_or(|t| t.elapsed() > Duration::from_secs(30 * 60)) || queue.is_empty() && last_scan.is_some_and(|t| t.elapsed() > Duration::from_secs(5 * 60)) {
                if !controls::commit_if_current(generation, || {
                    queue = to_do();
                    controls::LAST_SCAN.store(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(), Ordering::Relaxed);
                    controls::QUEUED.store(queue.len(), Ordering::Relaxed);
                    save();
                }) { continue; }
                last_scan = Some(Instant::now());
            }
            let Some(f) = queue.first() else {
                WORKING.store(false, Ordering::Relaxed);
                vision().lock().unwrap().take();
                std::thread::sleep(Duration::from_secs(60));
                continue;
            };
            WORKING.store(true, Ordering::Relaxed);
            let t0 = Instant::now();
            let snapshots = (super::modelstate::snapshot(Role::Brain), super::modelstate::snapshot(Role::Embed));
            let (Ok(brain_snapshot), Ok(embed_snapshot)) = snapshots else {
                std::thread::sleep(Duration::from_secs(30));
                continue;
            };
            if let Err(error) = check_sig() { log(&error); continue; }
            match look_at(f) {
                Ok(e) => {
                    // the caption or summary only, not the document's own text
                    log(&format!("{} in {:.1} s: {}", f.path.display(), t0.elapsed().as_secs_f32(), clip(e.text.split(" — ").next().unwrap_or(""), 140)));
                    if let Err(error) = super::modelstate::with_current(&[&brain_snapshot, &embed_snapshot], || { controls::commit_if_current(generation, || {
                        store().lock().unwrap().insert(e.path.clone(), e);
                        DONE.fetch_add(1, Ordering::Relaxed);
                        save();
                    }); }) { log(&error); continue; }
                    queue.remove(0);
                }
                Err(Skip::Later(why)) => {
                    // the model stopped (you came back, a phone message) or memory is short
                    log(&format!("later: {why}"));
                    *controls::LAST_ERROR.lock().unwrap() = format!("Model or resources unavailable: {why}. Check Settings → AI and retry when resources are available.");
                    WORKING.store(false, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_secs(30));
                }
                Err(Skip::Never(why)) => {
                    log(&format!("can't read {}: {why}", f.path.display()));
                    let e = Entry { path: f.path.to_string_lossy().into(), size: f.size, mtime: f.mtime, kind: f.kind.into(), text: String::new(), vec: vec![], failed: true };
                    controls::commit_if_current(generation, || {
                        store().lock().unwrap().insert(e.path.clone(), e);
                        save();
                    });
                    queue.remove(0);
                }
            }
        }
    });
}

/// The files not looked at yet (or changed since), documents first (no picture reader needed),
/// newest first; entries for files that are gone are dropped.
fn to_do() -> Vec<Found> {
    let all = files();
    let mut s = store().lock().unwrap();
    let here: std::collections::HashSet<String> = all.iter().map(|f| f.path.to_string_lossy().to_string()).collect();
    let before = s.len();
    s.retain(|k, _| here.contains(k));
    let gone = before - s.len();
    // pictures wait while nothing can look at them (a model elsewhere that can't see)
    let sees = can_see();
    let mut todo: Vec<Found> = all.into_iter().filter(|f| sees || f.kind != "picture").filter(|f| s.get(&*f.path.to_string_lossy()).is_none_or(|e| e.size != f.size || e.mtime != f.mtime)).collect();
    documents_first(&mut todo);
    let (docs, pics) = (todo.iter().filter(|f| f.kind == "document").count(), todo.iter().filter(|f| f.kind == "picture").count());
    let done = s.values().filter(|e| !e.failed).count();
    drop(s);
    if gone > 0 {
        save();
    }
    TOTAL.store(done + todo.len(), Ordering::Relaxed);
    DONE.store(done, Ordering::Relaxed);
    log(&format!("{done} files indexed, {docs} documents and {pics} pictures to go"));
    todo
}

/// Documents before pictures, each still newest first: the picture reader's 0.7 GB is only taken once
/// there are pictures to look at, and it isn't started and stopped between them.
fn documents_first(todo: &mut [Found]) {
    todo.sort_by_key(|f| f.kind == "picture");
}

/// How many files of this kind ("image", "pdf", "document", "any") it hasn't looked inside yet.
pub fn not_yet(kind: &str) -> usize {
    let all = files();
    let s = store().lock().unwrap();
    all.iter()
        .filter(|f| match kind {
            "image" => f.kind == "picture",
            "pdf" => f.path.extension().is_some_and(|x| x.eq_ignore_ascii_case("pdf")),
            "document" => f.kind == "document",
            _ => true,
        })
        .filter(|f| s.get(&*f.path.to_string_lossy()).is_none_or(|e| e.size != f.size || e.mtime != f.mtime))
        .count()
}

// ------------------------------------------------------------------ secrets stay out

/// A file whose name says it holds a secret: never opened, never indexed.
fn secret_name(name: &str) -> bool {
    let n = name.to_lowercase();
    const MARKS: &[&str] = &["token", "password", "passwd", "secret", "credential", "apikey", "api key", "api_key", "api-key", "private key", "privatekey", "recovery code", "backup code", "2fa", "seed phrase", "ghp_", "github_pat", "id_rsa", "id_ed25519"];
    MARKS.iter().any(|m| n.contains(m)) || [".env", ".pem", ".key", ".pfx", ".p12", ".kdbx"].iter().any(|x| n.ends_with(x)) || n == ".env" || n.starts_with(".env.")
}

/// The text with anything that looks like a key, token or password blanked out: known key
/// prefixes, long runs of letters and digits mixed, and whatever follows "password:".
pub fn redact(text: &str) -> String {
    const PREFIXES: &[&str] = &["ghp_", "gho_", "ghu_", "ghs_", "github_pat_", "sk-", "sk_live", "pk_live", "xoxb-", "xoxp-", "AKIA", "AIza", "eyJ", "glpat-", "hf_"];
    const LABELS: &[&str] = &["password", "passwd", "pwd", "pass", "secret", "token", "apikey", "api_key", "pin", "otp"];
    let mut out: Vec<String> = Vec::new();
    let mut hide_next = false;
    for w in text.split(' ') {
        let core = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-');
        let lower = core.to_lowercase();
        let letters = core.chars().filter(|c| c.is_ascii_alphabetic()).count();
        let digits = core.chars().filter(|c| c.is_ascii_digit()).count();
        // a file name ("Qwen3.5-9B-IQ4_XS.gguf", "Screenshot_20261210_1327.png") isn't a key
        let file = core.rsplit_once('.').is_some_and(|(_, x)| (2..=5).contains(&x.len()) && x.chars().all(|c| c.is_ascii_alphabetic()));
        let keyish = !file && (PREFIXES.iter().any(|p| core.starts_with(p) && core.len() >= p.len() + 8) || (core.len() >= 20 && letters >= 4 && digits >= 3 && !core.contains("--")));
        if keyish || (hide_next && !core.is_empty()) {
            out.push("[hidden]".into());
            hide_next = false;
            continue;
        }
        // "Password: x", "password=x", "Initial Password: x"
        if let Some((k, v)) = w.split_once([':', '=']) {
            if LABELS.contains(&k.trim().to_lowercase().as_str()) {
                if v.trim().is_empty() {
                    hide_next = true;
                    out.push(w.to_string());
                } else {
                    out.push(format!("{k}{}[hidden]", &w[k.len()..k.len() + 1]));
                }
                continue;
            }
        }
        hide_next = LABELS.contains(&lower.as_str()) && w.ends_with([':', '=']);
        out.push(w.to_string());
    }
    out.join(" ")
}

enum Skip {
    Later(String),
    Never(String),
}

fn look_at(f: &Found) -> Result<Entry, Skip> {
    let name = f.path.file_name().unwrap_or_default().to_string_lossy().to_string();
    let text = if f.kind == "picture" {
        let (w, h) = image::image_dimensions(&f.path).map_err(|e| Skip::Never(e.to_string()))?;
        if w.min(h) < 200 {
            return Err(Skip::Never("too small to be a photo or screenshot".into()));
        }
        let caption = caption(&f.path)?;
        let ocr = crate::ocr::ocr_file(&f.path.to_string_lossy()).unwrap_or_default();
        let ocr = ocr.split_whitespace().collect::<Vec<_>>().join(" ");
        if ocr.chars().filter(|c| c.is_alphanumeric()).count() >= 25 { format!("{caption} Text in it: {}", redact(&clip(&ocr, 400))) } else { caption }
    } else {
        let t = redact(&doc_text(&f.path).split_whitespace().collect::<Vec<_>>().join(" "));
        if t.chars().filter(|c| c.is_alphanumeric()).count() < 20 {
            return Err(Skip::Never("no text in it".into()));
        }
        let about = describe_doc(&name, &t)?;
        format!("{about} — {}", clip(&t, 1200))
    };
    // the name helps too ("Team pic with Alex.jpg"), unless it's camera noise
    let v = embed_texts(&[format!("{name}. {text}")]).map_err(Skip::Later)?;
    Ok(Entry { path: f.path.to_string_lossy().into(), size: f.size, mtime: f.mtime, kind: f.kind.into(), text, vec: quantize(&v[0]), failed: false })
}

/// The first text of a document: PDF page 1 (read by Windows, scans too), Office files' own
/// text, plain text files as they are.
pub(super) fn doc_text(p: &Path) -> String {
    let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match ext.as_str() {
        "pdf" => {
            unsafe {
                use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            // Windows' PDF reader wants backslashes
            let p = PathBuf::from(p.to_string_lossy().replace('/', "\\"));
            match super::organize_ai::pdf_text(&p) {
                Ok(t) => t,
                Err(e) => {
                    log(&format!("pdf {}: {}", p.display(), e.message()));
                    String::new()
                }
            }
        }
        "docx" | "pptx" | "xlsx" => office_text(p),
        _ => {
            let mut b = vec![0u8; 8192];
            let n = std::fs::File::open(p).and_then(|mut f| f.read(&mut b)).unwrap_or(0);
            String::from_utf8_lossy(&b[..n]).to_string()
        }
    }
}

/// The words in a .docx/.pptx/.xlsx (they're zips of XML): .NET's zip reader, through PowerShell.
fn office_text(p: &Path) -> String {
    use std::os::windows::process::CommandExt;
    const PS: &str = r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.IO.Compression.FileSystem; $z=[IO.Compression.ZipFile]::OpenRead($env:DESKBUD_DOC); $t=''; foreach($e in $z.Entries){ if($e.FullName -match '^(word/document|ppt/slides/slide\d+|xl/sharedStrings)\.xml$'){ $r=New-Object IO.StreamReader($e.Open()); $t+=' '+($r.ReadToEnd() -replace '</w:p>|</a:p>|</si>',"`n" -replace '<[^>]+>',' '); $r.Close(); if($t.Length -gt 6000){break} } }; $z.Dispose(); $t"#;
    Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", PS])
        .env("DESKBUD_DOC", p)
        .creation_flags(0x0800_0000)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default()
}

// ------------------------------------------------------------------ the two models

use super::aicfg::Role;
use super::engine::{self, Server};
use super::provider;

/// The model that reads files, and whether its picture reader is loaded with it.
fn vision() -> &'static Mutex<Option<(Server, bool, String)>> {
    static V: Mutex<Option<(Server, bool, String)>> = Mutex::new(None);
    &V
}
fn embed() -> &'static Mutex<Option<(Server, Instant, String)>> {
    static E: Mutex<Option<(Server, Instant, String)>> = Mutex::new(None);
    &E
}

/// A settings change retires only obsolete servers; a concurrently started replacement survives.
pub(super) fn retire_old_models() {
    let brain = super::modelstate::snapshot(Role::Brain).ok();
    let search = super::modelstate::snapshot(Role::Embed).ok();
    let mut vision_server = vision().lock().unwrap();
    if vision_server.as_ref().is_some_and(|cached| brain.as_ref().is_none_or(|snapshot| cached.2 != snapshot.signature)) { vision_server.take(); }
    drop(vision_server);
    let mut embed_server = embed().lock().unwrap();
    if embed_server.as_ref().is_some_and(|cached| search.as_ref().is_none_or(|snapshot| cached.2 != snapshot.signature)) { embed_server.take(); }
}

fn llm() -> PathBuf {
    engine::llm_dir()
}

/// The model you picked (Settings → AI), else Deskbud Mind.
fn brain_file() -> Result<Option<PathBuf>, String> {
    if let Some(path) = super::modelstate::selected_file(Role::Brain)? { return Ok(Some(path)); }
    Ok(engine::text_models().into_iter().next().map(|model| model.0))
}

/// The vision model: that one, with its picture reader.
fn vision_files() -> Result<Option<(PathBuf, PathBuf)>, String> {
    let Some(model) = brain_file()? else { return Ok(None) };
    Ok(engine::mmproj_for(&model).map(|projector| (model, projector)))
}

fn embed_file() -> Option<PathBuf> {
    std::fs::read_dir(llm().join("embed")).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "gguf"))
}

fn spawn(args: &[String], port: u16, below_normal: bool) -> Result<Server, String> {
    let child = engine::spawn(&engine::Launch { port, args, background: below_normal }).map_err(|e| format!("couldn't start the model: {e}"))?;
    let mut s = Server(child);
    engine::wait_healthy(port, &mut s.0, Duration::from_secs(120), || true)?;
    Ok(s)
}

/// How the model that reads files is started, with its picture reader or without. The shared settings
/// matter here: without "-cram 0" it kept 41 MB for every picture it had looked at (2026-12-28).
fn brain_args(model: &Path, proj: Option<&Path>) -> Vec<String> {
    let mut args: Vec<String> = ["-m", &model.to_string_lossy(), "-c", "4096", "-np", "1", "-t", "6", "-tb", "10"].iter().map(|s| s.to_string()).collect();
    args.extend(engine::CPU_FLAGS.iter().map(|s| s.to_string()));
    if let Some(p) = proj {
        args.extend(["--mmproj", &p.to_string_lossy(), "--image-max-tokens", "256", "--no-mmproj-offload"].iter().map(|s| s.to_string()));
    }
    args
}

/// The model that reads files, running. `eyes`: with its picture reader (0.7 GB more), started again
/// for it if need be; for a document's text it's left out.
fn ensure_brain(eyes: bool) -> Result<(), Skip> {
    let snapshot = super::modelstate::snapshot(Role::Brain).map_err(Skip::Later)?;
    if provider::remote(Role::Brain).is_some() {
        vision().lock().unwrap().take();
        return snapshot.current().map_err(Skip::Later); // nothing to start: the model runs elsewhere
    }
    {
        let mut v = vision().lock().unwrap();
        if v.as_ref().is_none_or(|(_, sees, signature)| signature != &snapshot.signature || eyes && !sees) {
            let (model, proj) = if eyes {
                let (m, p) = vision_files().map_err(Skip::Later)?.ok_or_else(|| Skip::Later("no vision model (Deskbud Mind and its picture reader)".into()))?;
                (m, Some(p))
            } else {
                (brain_file().map_err(Skip::Later)?.ok_or_else(|| Skip::Later("no model to read with (Deskbud Mind)".into()))?, None)
            };
            v.take(); // the one without a picture reader makes room for the one with it
            let (free, need) = (engine::free_ram_mb(), if eyes { VISION_FREE_MB } else { TEXT_FREE_MB });
            if free < need {
                return Err(Skip::Later(format!("{:.1} GB free, {} need {:.1}", free as f64 / 1024.0, if eyes { "pictures" } else { "documents" }, need as f64 / 1024.0)));
            }
            let t0 = Instant::now();
            *v = Some((spawn(&brain_args(&model, proj.as_deref()), VISION_PORT, true).map_err(Skip::Later)?, eyes, snapshot.signature.clone()));
            log(&format!("model up in {:.1} s{}", t0.elapsed().as_secs_f32(), if eyes { ", with its picture reader" } else { "" }));
        }
    }
    Ok(())
}

fn caption(p: &Path) -> Result<String, Skip> {
    let pic = super::organize_ai::picture(p).ok_or_else(|| Skip::Never("not a picture it can open".into()))?;
    ensure_brain(true)?;
    let body = json!({
        "messages": [{ "role": "user", "content": [
            { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{pic}") } },
            { "type": "text", "text": CAPTION_PROMPT },
        ] }],
        "max_tokens": 120, "temperature": 0, "chat_template_kwargs": { "enable_thinking": false },
    });
    let r = ask_brain(&body, Duration::from_secs(240)).map_err(Skip::Later)?;
    let t = r["choices"][0]["message"]["content"].as_str().unwrap_or_default().trim().to_string();
    if t.is_empty() {
        return Err(Skip::Later("an empty caption".into()));
    }
    // a caption cut off mid-sentence ends at its last full stop
    let t = if !t.ends_with(['.', '!', '?']) { t.rfind(". ").map(|k| t[..=k].to_string()).unwrap_or(t) } else { t };
    Ok(t)
}

/// One sentence on what a document is: its text often never says ("my cv" and a resume that
/// starts with a name and a phone number).
fn describe_doc(name: &str, text: &str) -> Result<String, Skip> {
    ensure_brain(false)?;
    let body = json!({
        "messages": [{ "role": "user", "content": format!("File name: {name}\nIts first text:\n{}\n\nIn one sentence of at most 30 words, say what kind of document this is and what it's about, using the everyday words someone would search with (like \"A resume (CV) of a full stack developer\" or \"A phone bill for March 2026\").", clip(text, 1500)) }],
        "max_tokens": 70, "temperature": 0, "chat_template_kwargs": { "enable_thinking": false },
    });
    let r = ask_brain(&body, Duration::from_secs(180)).map_err(Skip::Later)?;
    let t = r["choices"][0]["message"]["content"].as_str().unwrap_or_default().trim().to_string();
    if t.is_empty() {
        return Err(Skip::Later("an empty summary".into()));
    }
    Ok(t)
}

/// Meaning vectors for these texts, normalised, DIM long. Starts the small model if needed.
pub(super) fn embed_texts(texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
    let snapshot = super::modelstate::snapshot(Role::Embed)?;
    let input: Vec<String> = texts.iter().map(|t| t.chars().take(6000).collect()).collect();
    if let Some(r) = provider::remote(Role::Embed) {
        embed().lock().unwrap().take();
        // any length the model gives: cut or padded to DIM (the same for every vector of one model)
        let vs = provider::embed(&r, &input, Duration::from_secs(120))?;
        if vs.len() != texts.len() || vs.iter().any(|v| v.is_empty()) {
            return Err("the search model gave odd vectors".into());
        }
        snapshot.current()?;
        return Ok(vs.into_iter().map(|v| {
            let mut v: Vec<f32> = v.into_iter().take(DIM).collect();
            v.resize(DIM, 0.0);
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            v.iter_mut().for_each(|x| *x /= n);
            v
        }).collect());
    }
    {
        let mut e = embed().lock().unwrap();
        if e.as_ref().is_some_and(|cached| cached.2 != snapshot.signature) { e.take(); }
        match e.as_mut() {
            Some(s) => s.1 = Instant::now(),
            None => {
                let f = super::modelstate::selected_file(Role::Embed)?.or_else(embed_file).ok_or_else(|| super::models::waiting(Some(Role::Embed)).unwrap_or_else(|| "the search model isn't installed (llm\\embed)".into()))?;
                let args: Vec<String> = ["-m", &f.to_string_lossy(), "--embedding", "--pooling", "last", "-c", "2048", "-b", "2048", "-ub", "2048", "-np", "1", "-t", "4", "--device", "none", "-ngl", "0"].iter().map(|s| s.to_string()).collect();
                *e = Some((spawn(&args, EMBED_PORT, false)?, Instant::now(), snapshot.signature.clone()));
            }
        }
    }
    snapshot.current()?;
    let r = post(EMBED_PORT, "/v1/embeddings", &json!({ "input": input }), Duration::from_secs(120))?;
    let data = r["data"].as_array().ok_or("no vectors")?;
    let out: Vec<Vec<f32>> = data
        .iter()
        .map(|d| {
            let mut v: Vec<f32> = d["embedding"].as_array().map(|a| a.iter().take(DIM).filter_map(|x| x.as_f64()).map(|x| x as f32).collect()).unwrap_or_default();
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            v.iter_mut().for_each(|x| *x /= n);
            v
        })
        .collect();
    if out.len() != texts.len() || out.iter().any(|v| v.len() != DIM) {
        return Err("the search model gave odd vectors".into());
    }
    snapshot.current()?;
    Ok(out)
}

fn quantize(v: &[f32]) -> Vec<i8> {
    // a normalised 512-long vector rarely has a part beyond ±0.5: scale that to ±127
    v.iter().map(|x| (x * 254.0).round().clamp(-127.0, 127.0) as i8).collect()
}

fn post(port: u16, path: &str, body: &Value, timeout: Duration) -> Result<Value, String> {
    engine::post_json(port, path, &body.to_string(), timeout)
}

fn clip(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    match s.char_indices().nth(n) {
        Some((k, _)) => format!("{}…", &s[..k]),
        None => s,
    }
}

// ------------------------------------------------------------------ search

pub struct Hit {
    pub path: PathBuf,
    /// what's in it: the caption, or the document's first words
    pub text: String,
    pub score: f32,
    pub mtime: u64,
}

const STOP: &[&str] = &["a", "an", "the", "of", "in", "on", "at", "to", "with", "and", "or", "my", "me", "is", "it", "that", "this", "for", "from", "picture", "photo", "image", "pic", "file", "document", "doc", "pdf", "screenshot", "one", "some", "about", "where", "which", "showing", "shows"];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1 && !STOP.contains(w))
        .map(|w| w.trim_end_matches('s').to_string())
        .collect()
}

/// The score a file gets: how close its meaning is, plus a little for each of your words that's
/// in its name or text. Pure (unit-tested).
fn score(q: &[f32], qwords: &[String], e: &Entry) -> f32 {
    let cos: f32 = q.iter().zip(&e.vec).map(|(a, b)| a * (*b as f32 / 254.0)).sum();
    let hay = words(&format!("{} {}", Path::new(&e.path).file_name().unwrap_or_default().to_string_lossy(), e.text));
    let hits = qwords.iter().filter(|w| hay.contains(w)).count();
    let lex = if qwords.is_empty() { 0.0 } else { hits as f32 / qwords.len() as f32 };
    // small: "standing" and "walls" in a team photo's caption once lifted it to the top
    cos + 0.05 * lex
}

/// Files whose content matches what you described, best first. kind: "image", "pdf",
/// "document" or "any"; during: only files changed in that time.
pub fn search(query: &str, kind: &str, during: Option<(SystemTime, SystemTime)>) -> Result<Vec<Hit>, String> {
    let snapshot = super::modelstate::snapshot(Role::Embed)?;
    check_sig()?;
    let s = store().lock().unwrap().values().filter(|e| !e.failed && !e.vec.is_empty()).cloned().collect::<Vec<_>>();
    if s.is_empty() {
        return Ok(vec![]);
    }
    let q = embed_texts(&[format!("{QUERY_INSTRUCT}{query}")])?.remove(0);
    let qw = words(query);
    let secs = |t: SystemTime| t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (from, to) = during.map(|(a, b)| (secs(a), secs(b))).unwrap_or((0, u64::MAX));
    let mut hits: Vec<Hit> = s
        .iter()
        .filter(|e| match kind {
            "image" => e.kind == "picture",
            "pdf" => e.path.to_lowercase().ends_with(".pdf"),
            "document" => e.kind == "document",
            _ => true,
        })
        .filter(|e| (from..to).contains(&e.mtime) && Path::new(&e.path).exists())
        .map(|e| Hit { path: PathBuf::from(&e.path), text: e.text.clone(), score: score(&q, &qw, e), mtime: e.mtime })
        .collect();
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    snapshot.current()?;
    Ok(close_ones(hits))
}

/// Of the ranked hits, the ones worth showing: near the best, and not just noise.
fn close_ones(hits: Vec<Hit>) -> Vec<Hit> {
    let best = hits.first().map(|h| h.score).unwrap_or(0.0);
    hits.into_iter().take_while(|h| h.score >= 0.42 && h.score >= best - 0.12).take(12).collect()
}

/// For the agent's reply: is the best one clearly it?
pub fn clear_winner(hits: &[Hit]) -> bool {
    match hits {
        [one] => one.score >= 0.55,
        // well ahead of the rest counts too ("my cv": the resume 0.48, the next 0.35)
        [a, b, ..] => (a.score >= 0.6 && a.score - b.score >= 0.1) || (a.score >= 0.45 && a.score - b.score >= 0.12),
        [] => false,
    }
}

/// A match this good is surely it; below, it's only the closest there is.
pub fn sure(h: &Hit) -> bool {
    h.score >= 0.6
}

/// Indexing progress, for the agent: "I've looked at 120 of 410 files".
pub fn status_line() -> String {
    let (done, total, working) = progress();
    let (pics, docs) = {
        let s = store().lock().unwrap();
        (s.values().filter(|e| !e.failed && e.kind == "picture").count(), s.values().filter(|e| !e.failed && e.kind == "document").count())
    };
    if total == 0 && done == 0 {
        return format!("I've looked inside {pics} pictures and {docs} documents so far; I do it while you're away from the PC.");
    }
    let left = total.saturating_sub(done);
    let now = if working { " (working on it now)" } else { "" };
    if left == 0 {
        format!("I've looked inside all your files: {pics} pictures and {docs} documents.")
    } else {
        format!("I've looked inside {pics} pictures and {docs} documents; {left} files to go{now}. I do it while you're away from the PC.")
    }
}

/// Whether there's anything to search yet.
/// What a file is, in a sentence: the index's own note if it has looked at it already (instant),
/// else the picture model looks now (a caption, or a document's first text summed up).
pub fn about(p: &Path) -> Result<String, String> {
    let key = p.to_string_lossy().to_lowercase().replace('/', "\\");
    if let Some(e) = store().lock().unwrap().values().find(|e| !e.failed && !e.text.is_empty() && e.path.to_lowercase().replace('/', "\\") == key) {
        return Ok(e.text.clone());
    }
    let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let skip = |s: Skip| match s {
        Skip::Later(e) | Skip::Never(e) => e,
    };
    if PICTURES.contains(&ext.as_str()) {
        if !can_see() {
            return Err("the model in use can't look at pictures (Settings → AI)".into());
        }
        return caption(p).map_err(skip);
    }
    if !DOCS.contains(&ext.as_str()) {
        return Err("I can only read pictures and documents".into());
    }
    let text = doc_text(p);
    if text.trim().is_empty() {
        return Err("there's no text in it I can read".into());
    }
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
    describe_doc(&name, &text).map_err(skip)
}

pub fn ready() -> bool {
    store().lock().unwrap().values().any(|e| !e.failed && !e.vec.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, text: &str, vec: &[f32]) -> Entry {
        Entry { path: path.into(), size: 1, mtime: 1, kind: "picture".into(), text: text.into(), vec: quantize(vec), failed: false }
    }

    #[test]
    fn secrets_are_hidden() {
        assert!(secret_name("GitHub token - ghp_abc.txt"));
        assert!(secret_name(".env.local"));
        assert!(secret_name("passwords.xlsx"));
        assert!(!secret_name("Phone Sim.pdf"));
        assert!(!secret_name("Team pic with Alex.jpg"));
        assert_eq!(redact("token ghp_EXAMPLEnotARealToken0000000000000 here"), "token [hidden] here");
        assert_eq!(redact("Login ID: nmn Initial Password: Nydfwbsxrji3nh&pe Account"), "Login ID: nmn Initial Password: [hidden] Account");
        assert_eq!(redact("password=hunter2 ok"), "password=[hidden] ok");
        assert_eq!(redact("Change Request Form, Springfield 62704, Illinois"), "Change Request Form, Springfield 62704, Illinois");
        assert_eq!(redact("CIN: U72900GJ2007PLC105869 x"), "CIN: [hidden] x");
        assert_eq!(redact("starting: Qwen3.5-9B-IQ4_XS.gguf"), "starting: Qwen3.5-9B-IQ4_XS.gguf");
    }

    #[test]
    fn documents_come_before_pictures() {
        let f = |name: &str, kind| Found { path: name.into(), size: 1, mtime: 0, kind };
        let mut v = vec![f("new.jpg", "picture"), f("new.pdf", "document"), f("old.jpg", "picture"), f("old.txt", "document")];
        documents_first(&mut v);
        assert_eq!(v.iter().map(|x| x.path.to_string_lossy().to_string()).collect::<Vec<_>>(), ["new.pdf", "old.txt", "new.jpg", "old.jpg"]);
    }

    /// Nothing is kept for each picture, and a document's text doesn't bring the picture reader in.
    #[test]
    fn started_without_a_growing_cache() {
        let (m, p) = (Path::new("mind.gguf"), Path::new("eyes.gguf"));
        for proj in [None, Some(p)] {
            let a = brain_args(m, proj);
            assert!(a.windows(2).any(|w| w == ["-cram", "0"]), "{a:?}");
            assert_eq!(a.iter().any(|x| x == "--mmproj"), proj.is_some());
        }
    }

    #[test]
    fn words_skip_filler_and_plurals() {
        assert_eq!(words("a picture of a person standing on the walls"), vec!["person", "standing", "wall"]);
    }

    #[test]
    fn scores_favour_meaning_then_words() {
        let q = vec![1.0, 0.0];
        let a = entry("a.jpg", "a man on a wall", &[0.45, 0.0]);
        let b = entry("b.jpg", "a dog", &[0.2, 0.0]);
        let qw = words("person on a wall");
        assert!(score(&q, &qw, &a) > score(&q, &qw, &b));
    }

    #[test]
    fn only_close_hits_are_shown() {
        let h = |s: f32| Hit { path: PathBuf::new(), text: String::new(), score: s, mtime: 0 };
        assert_eq!(close_ones(vec![h(0.7), h(0.62), h(0.5), h(0.3)]).len(), 2);
        assert!(close_ones(vec![h(0.4)]).is_empty());
        assert!(clear_winner(&[h(0.7), h(0.5)]));
        assert!(!clear_winner(&[h(0.52)]));
        assert!(clear_winner(&[h(0.48), h(0.35)]));
        assert!(!clear_winner(&[h(0.47), h(0.39)]));
        assert!(!clear_winner(&[h(0.6), h(0.58)]));
    }

    /// Index a few real files and search them: INDEX_FILES=path;path INDEX_ASK="…"
    /// (needs the models in %LOCALAPPDATA%\Deskbud\llm; writes nothing to the real index).
    #[test]
    #[ignore]
    fn index_and_search() {
        let paths = std::env::var("INDEX_FILES").unwrap();
        let mut entries = vec![];
        for p in paths.split(';') {
            let p = PathBuf::from(p);
            let md = std::fs::metadata(&p).unwrap();
            let ext = p.extension().unwrap().to_string_lossy().to_lowercase();
            let kind = if PICTURES.contains(&ext.as_str()) { "picture" } else { "document" };
            let t = Instant::now();
            match look_at(&Found { path: p.clone(), size: md.len(), mtime: 0, kind }) {
                Ok(e) => {
                    println!("{:.1} s {} → {}", t.elapsed().as_secs_f32(), p.display(), clip(&e.text, 200));
                    entries.push(e);
                }
                Err(Skip::Later(w)) | Err(Skip::Never(w)) => println!("skipped {}: {w}", p.display()),
            }
        }
        for ask in std::env::var("INDEX_ASK").unwrap_or_default().split(';').filter(|a| !a.is_empty()) {
            let q = embed_texts(&[format!("{QUERY_INSTRUCT}{ask}")]).unwrap().remove(0);
            let qw = words(ask);
            let mut s: Vec<(f32, &str)> = entries.iter().map(|e| (score(&q, &qw, e), e.path.as_str())).collect();
            s.sort_by(|a, b| b.0.total_cmp(&a.0));
            println!("{ask:>32} → {:.2} {}   next {:.2}", s[0].0, s[0].1, s.get(1).map(|x| x.0).unwrap_or(0.0));
        }
        vision().lock().unwrap().take();
        embed().lock().unwrap().take();
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("secret_name", |t| { let _ = secret_name(t); }),
            ("redact", |t| { let _ = redact(t); }),
            ("words", |t| { let _ = words(t); }),
            ("clip", |t| { let _ = clip(t, 7); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
