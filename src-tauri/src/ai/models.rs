//! Deskbud's own models, downloaded when a feature that needs them is switched on: the switch is
//! the one click. Only what's missing comes down, in the background, from where each project
//! publishes it (models.json: pinned versions, sizes and SHA-256). Deskbud Mind is ours: it comes
//! from its Hugging Face page, with a copy on the GitHub release as the `mirror`.
//!
//! What's needed comes from the settings and the PC's RAM (`plan`, a pure function):
//!   writing help → the engine + Deskbud Mind;
//!   Tidy / Find / Phone on Deskbud's model → Mind + its picture reader (6 GB of RAM or more);
//!   "Hey buddy" → speech recognition of its own (ears.rs) + Mind (6 GB of RAM or more);
//!   Find → the search model; Phone → speech to text (whisper).
//! A model of your own (a file, a server, a cloud) needs nothing downloaded, except the engine to
//! run a file.
//!
//! Each file goes to `<name>.part` and resumes from there (HTTP Range) after a cut or a restart;
//! it's checked against its SHA-256 before it's moved into place, and zips are unpacked with
//! Windows' own tar.exe. Three tries, then an error and a Retry. Free disk space is checked first.
//! Turning a feature off keeps its files; `ai:dl-remove` frees them.
//!
//! Events: `ai:dl` (the state, to every window), `ai:ready` (everything switched on is here: the
//! buddy says so); asks: `ai:dl-get`, `ai:dl-retry`, `ai:dl-cancel` (until a setting changes or the
//! next start), `ai:dl-remove {id}`.
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use crate::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Listener};

use super::aicfg::{self, Cfg, Choice, Role};
use super::engine;

#[derive(Deserialize)]
struct Manifest {
    packs: Vec<Pack>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Pack {
    pub id: String,
    /// "the writing model": how the buddy names it
    pub title: String,
    pub source: String,
    pub license: String,
    pub files: Vec<FileSpec>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FileSpec {
    pub url: String,
    /// the same file elsewhere, tried when `url` keeps failing (the bytes and checksum are the same)
    #[serde(default)]
    pub mirror: Option<String>,
    pub sha256: String,
    pub size: u64,
    /// under %LOCALAPPDATA%\Deskbud: the file, or for a zip the folder it's unpacked into
    pub save: String,
    #[serde(default)]
    pub unzip: bool,
    /// folders to drop from the zip's paths (whisper's zip has everything in Release\)
    #[serde(default)]
    pub strip: u32,
    /// for a zip: the file that shows it's unpacked
    #[serde(default)]
    pub check: Option<String>,
}

impl Pack {
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

fn manifest() -> &'static [Pack] {
    static M: OnceLock<Vec<Pack>> = OnceLock::new();
    M.get_or_init(|| serde_json::from_str::<Manifest>(include_str!("models.json")).map(|m| m.packs).unwrap_or_default())
}

pub fn pack(id: &str) -> Option<&'static Pack> {
    manifest().iter().find(|p| p.id == id)
}

/// Total RAM Tidy, Find and Phone need: Mind and its picture reader take about 3 GB while they
/// work. A PC sold as 6 GB shows about 5.8; one sold as 4 GB is too tight.
pub const BRAIN_RAM_MB: u64 = 5500;
/// "Hey buddy" keeps about 0.9 GB for its ears for as long as it's on, and Mind beside them: not
/// on a 4 GB PC.
pub const EARS_RAM_MB: u64 = 5500;

/// What the settings need downloaded (in the order they come down: the engine, then the writing
/// model, so writing help works soonest), and the features this PC hasn't the RAM for.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub packs: Vec<&'static str>,
    pub too_small: Vec<&'static str>,
}

pub fn plan(c: &Cfg, total_ram_mb: u64) -> Plan {
    let mut p = Plan::default();
    if !c.on {
        return p;
    }
    let brain_ok = total_ram_mb >= BRAIN_RAM_MB;
    let mut engine = false;
    let mut packs: Vec<&'static str> = Vec::new();
    let mut add = |id: &'static str| {
        if !packs.contains(&id) {
            packs.push(id);
        }
    };
    if c.writing || c.fix_in_place {
        match c.models.writing {
            Choice::Default => {
                engine = true;
                add("mind");
            }
            Choice::File { .. } => engine = true,
            _ => {}
        }
    }
    let thinking: Vec<&'static str> = [("tidy", c.tidy), ("find", c.find), ("phone", c.phone)].into_iter().filter(|x| x.1).map(|x| x.0).collect();
    if !thinking.is_empty() {
        match c.models.brain {
            Choice::Default if brain_ok => {
                engine = true;
                add("mind");
                add("eyes");
            }
            Choice::Default => p.too_small = thinking,
            Choice::File { .. } => engine = true,
            _ => {}
        }
    }
    if c.find && !p.too_small.contains(&"find") {
        match c.models.embed {
            Choice::Default => {
                engine = true;
                add("search");
            }
            Choice::File { .. } => engine = true,
            _ => {}
        }
    }
    if c.phone && !p.too_small.contains(&"phone") {
        add("voice");
    }
    if c.talk {
        if total_ram_mb >= EARS_RAM_MB {
            add("ears");
            // what's said is understood by Mind (mind.rs); the rules and the order model work without it
            engine = true;
            add("mind");
        } else {
            p.too_small.push("talk");
        }
    }
    if engine {
        packs.insert(0, "engine");
    }
    p.packs = packs;
    p
}

/// What each feature would need on its own (with the model choices now), so its switch can show
/// its download before it's on: {"writing": {"packs": [...], "too_small": bool}, ...}.
pub fn needs(c: &Cfg, total_ram_mb: u64) -> Value {
    let base = Cfg { on: true, writing: false, fix_in_place: false, autofix: false, tidy: false, find: false, phone: false, talk: false, prewarm: false, models: c.models.clone() };
    let one = |f: &str| {
        let mut x = base.clone();
        match f {
            "writing" => x.writing = true,
            "fix_in_place" => x.fix_in_place = true,
            "autofix" => x.autofix = true,
            "tidy" => x.tidy = true,
            "find" => x.find = true,
            "phone" => x.phone = true,
            _ => x.talk = true,
        }
        let p = plan(&x, total_ram_mb);
        let base = engine::base_dir();
        let missing: Vec<&FileSpec> = p.packs.iter().filter_map(|id| pack(id))
            .flat_map(|pack| pack.files.iter().filter(|file| !have(file))).collect();
        let (_, required) = storage_budget(&base, &missing);
        json!({ "packs": p.packs, "too_small": !p.too_small.is_empty(), "requiredBytes": required })
    };
    let mut o = serde_json::Map::new();
    for f in ["writing", "fix_in_place", "autofix", "tidy", "find", "phone", "talk"] {
        o.insert(f.into(), one(f));
    }
    Value::Object(o)
}

/// The plan for the settings now, on this PC.
pub fn plan_now() -> Plan {
    plan(&aicfg::get(), engine::total_ram_mb())
}

// ------------------------------------------------------------------ files on disk

fn at(base: &Path, rel: &str) -> PathBuf {
    base.join(rel.replace('/', "\\"))
}

/// The file is in place: a zip's marker file, or the file itself at its full size (not hashed:
/// that's done once, as it comes down).
fn have_in(base: &Path, f: &FileSpec) -> bool {
    match &f.check {
        Some(c) => at(base, c).exists(),
        None => at(base, &f.save).metadata().is_ok_and(|m| m.len() == f.size),
    }
}

fn have(f: &FileSpec) -> bool {
    have_in(&engine::base_dir(), f)
}

pub fn ready(id: &str) -> bool {
    pack(id).is_some_and(|p| p.files.iter().all(have))
}

/// It works now: after an update, the Mind you already had does until the newer one is down.
fn usable(id: &str) -> bool {
    ready(id) || id == "mind" && !engine::text_models().is_empty()
}

/// "deskbud-mind-r10.gguf" → 10
pub(super) fn round(f: &Path) -> Option<u32> {
    let n = f.file_name()?.to_string_lossy().to_string();
    let n = n.strip_prefix("deskbud-mind-r")?;
    n.strip_suffix(".gguf").or_else(|| n.strip_suffix(".json"))?.parse().ok()
}
/// Older rounds of Deskbud Mind (deskbud-mind-r9.gguf and .json), once the one this version asks for
/// is here. Only names we gave: a model of your own stays.
fn drop_old_minds(base: &Path) {
    let Some(p) = pack("mind").filter(|p| p.files.iter().all(|f| have_in(base, f))) else { return };
    let keep: Vec<PathBuf> = p.files.iter().map(|f| at(base, &f.save)).collect();
    let Some(Ok(rd)) = keep.first().and_then(|f| f.parent()).map(std::fs::read_dir) else { return };
    for f in rd.flatten().map(|e| e.path()) {
        // (a newer one than this version knows stays: an older Deskbud mustn't undo an update)
        if round(&f).zip(round(&keep[0])).is_some_and(|(this, ours)| this < ours) {
            let _ = std::fs::remove_file(&f); // (in use: next start)
        }
    }
}

/// What listened for his name up to 2.1.0 (Moonshine, 141 MB), once its successor is here. Only the
/// files we put there.
fn drop_old_ears(base: &Path) {
    if pack("ears").is_some_and(|p| p.files.iter().all(|f| have_in(base, f))) {
        for f in ["encoder_model.ort", "decoder_model_merged.ort", "tokens.txt", "cpu.cfg"] {
            let _ = std::fs::remove_file(at(base, "voice/fast").join(f)); // (in use: next start)
        }
    }
}

/// Where a file comes down to before it's checked.
fn part_in(base: &Path, f: &FileSpec) -> PathBuf {
    if f.unzip {
        let name = f.url.rsplit('/').next().unwrap_or("download.zip");
        base.join("downloads").join(format!("{name}.part"))
    } else {
        PathBuf::from(format!("{}.part", at(base, &f.save).display()))
    }
}

fn free_disk(dir: &Path) -> Option<u64> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut free = 0u64;
    let _ = std::fs::create_dir_all(dir);
    match unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir.as_os_str()), Some(&mut free), None, None) } {
        Ok(()) => Some(free),
        Err(_) => None,
    }
}

fn partial_bytes(base: &Path, file: &FileSpec) -> u64 {
    part_in(base, file).metadata().ok().map(|metadata| metadata.len())
        .filter(|bytes| *bytes <= file.size).unwrap_or(0)
}

const DISK_HEADROOM_BYTES: u64 = 1_000_000_000;
const ARCHIVE_EXPANSION_FACTOR: u64 = 3;

/// The same conservative estimate is displayed in Settings and enforced by the downloader.
fn storage_budget(base: &Path, files: &[&FileSpec]) -> (u64, u64) {
    let remaining = files.iter().map(|file| {
        let partial = partial_bytes(base, file);
        file.size.saturating_sub(partial)
    }).sum::<u64>();
    let unpacking = files.iter().filter(|file| file.unzip)
        .map(|file| file.size.saturating_mul(ARCHIVE_EXPANSION_FACTOR)).sum::<u64>();
    let required = if files.is_empty() { 0 } else { remaining.saturating_add(unpacking).saturating_add(DISK_HEADROOM_BYTES) };
    (remaining, required)
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn gb(b: u64) -> String {
    format!("{:.1} GB", b as f64 / 1e9)
}

// ------------------------------------------------------------------ SHA-256, a piece at a time

struct Sha256(windows::Win32::Security::Cryptography::BCRYPT_HASH_HANDLE);

impl Sha256 {
    fn new() -> Result<Self, String> {
        use windows::Win32::Security::Cryptography::{BCryptCreateHash, BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE};
        let mut h = BCRYPT_HASH_HANDLE::default();
        let s = unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut h, None, None, 0) };
        if s.is_ok() {
            Ok(Sha256(h))
        } else {
            Err("couldn't start a checksum".into())
        }
    }

    fn update(&mut self, d: &[u8]) {
        use windows::Win32::Security::Cryptography::BCryptHashData;
        let _ = unsafe { BCryptHashData(self.0, d, 0) };
    }

    fn hex(self) -> String {
        use windows::Win32::Security::Cryptography::BCryptFinishHash;
        let mut out = [0u8; 32];
        let _ = unsafe { BCryptFinishHash(self.0, &mut out, 0) };
        out.iter().map(|b| format!("{b:02x}")).collect()
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Security::Cryptography::BCryptDestroyHash(self.0) };
    }
}

// ------------------------------------------------------------------ one file

#[derive(Debug, PartialEq)]
pub enum Fail {
    /// cancelled, or no longer wanted: the .part stays for next time
    Stopped,
    Error(String),
}

/// Download one file into `base` (resuming its .part), check it, and put it in place.
/// `progress(bytes so far)` is called about twice a second; returning false stops it.
pub fn fetch(base: &Path, f: &FileSpec, progress: &mut dyn FnMut(u64) -> bool) -> Result<(), Fail> {
    fetch_from(base, f, &f.url, progress)
}

/// `fetch` from this address: `f.url` or its mirror. A half-done .part goes on from either (the
/// bytes are the same, and the checksum says so at the end).
fn fetch_from(base: &Path, f: &FileSpec, url: &str, progress: &mut dyn FnMut(u64) -> bool) -> Result<(), Fail> {
    let err = |s: String| Fail::Error(s);
    let part = part_in(base, f);
    let saved = part.metadata().map(|metadata| metadata.len()).unwrap_or(0).min(f.size);
    if !progress(saved) { return Err(Fail::Stopped); }
    if let Some(d) = part.parent() {
        std::fs::create_dir_all(d).map_err(|e| err(format!("couldn't make the folder ({e})")))?;
    }
    let mut have = part.metadata().map(|m| m.len()).unwrap_or(0);
    if have > f.size {
        let _ = std::fs::remove_file(&part);
        have = 0;
    }
    // what's already here goes into the checksum first
    let mut sum = Sha256::new().map_err(err)?;
    if have > 0 {
        let mut r = std::fs::File::open(&part).map_err(|e| err(e.to_string()))?;
        let mut buf = vec![0u8; 1 << 20];
        let mut read = 0u64;
        while read < have {
            let n = r.read(&mut buf).map_err(|e| err(e.to_string()))?;
            if n == 0 {
                break;
            }
            sum.update(&buf[..n]);
            read += n as u64;
        }
        if !progress(have) {
            return Err(Fail::Stopped);
        }
    }
    if have < f.size {
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&part).map_err(|e| err(format!("couldn't write the download ({e})")))?;
        let mut w = std::io::BufWriter::with_capacity(1 << 20, file);
        let range = format!("bytes={have}-");
        let headers: Vec<(&str, &str)> = if have > 0 { vec![("Range", range.as_str())] } else { Vec::new() };
        let code = std::cell::Cell::new(0u16);
        let mut first = true;
        let mut stopped = false;
        let mut io_err: Option<String> = None;
        let mut last = Instant::now();
        let r = crate::net::send_with(
            "GET",
            url,
            &headers,
            None,
            Duration::from_secs(45),
            true,
            &mut |c| {
                code.set(c);
                c == 200 || c == 206
            },
            &mut |d| {
                if first {
                    first = false;
                    // asked for the rest but got all of it: start the file again
                    if code.get() == 200 && have > 0 {
                        let _ = w.flush();
                        if let Err(e) = w.get_mut().set_len(0) {
                            io_err = Some(e.to_string());
                            return false;
                        }
                        have = 0;
                        match Sha256::new() {
                            Ok(s) => sum = s,
                            Err(e) => {
                                io_err = Some(e);
                                return false;
                            }
                        }
                    }
                }
                if have + d.len() as u64 > f.size {
                    io_err = Some("the server sent more than the file's size".into());
                    return false;
                }
                if let Err(e) = w.write_all(d) {
                    io_err = Some(e.to_string());
                    return false;
                }
                sum.update(d);
                have += d.len() as u64;
                if last.elapsed() >= Duration::from_millis(500) {
                    last = Instant::now();
                    if !progress(have) {
                        stopped = true;
                        return false;
                    }
                }
                true
            },
        );
        let flushed = w.flush();
        drop(w);
        if stopped {
            return Err(Fail::Stopped);
        }
        if let Some(e) = io_err {
            if e.contains("more than") {
                let _ = std::fs::remove_file(&part);
            }
            return Err(err(format!("couldn't save it ({e})")));
        }
        flushed.map_err(|e| err(format!("couldn't save it ({e})")))?;
        let c = r.map_err(|e| err(format!("the connection dropped ({e})")))?;
        if c == 416 {
            // nothing more to send: the .part is complete or wrong; the checksum decides
        } else if c != 200 && c != 206 {
            return Err(err(format!("the download server answered {c}")));
        }
        if have < f.size {
            return Err(err(format!("the connection dropped at {}%", have * 100 / f.size.max(1))));
        }
    }
    if !progress(have) { return Err(Fail::Stopped); }
    if sum.hex() != f.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(err("the file came down damaged (its checksum didn't match), so it was deleted".into()));
    }
    place(base, f, &part).map_err(err)
}

/// The checked file into place: moved, or a zip unpacked (and then deleted).
fn place(base: &Path, f: &FileSpec, part: &Path) -> Result<(), String> {
    let dest = at(base, &f.save);
    if !f.unzip {
        return std::fs::rename(part, &dest).map_err(|e| format!("couldn't move it into place ({e})"));
    }
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let tar = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join(r"System32\tar.exe");
    let mut cmd = std::process::Command::new(tar);
    cmd.arg("-xf").arg(part).arg("-C").arg(&dest);
    if f.strip > 0 {
        cmd.arg(format!("--strip-components={}", f.strip));
    }
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().map_err(|e| format!("couldn't unpack it ({e})"))?;
    if !out.status.success() {
        return Err(format!("couldn't unpack it ({})", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let _ = std::fs::remove_file(part);
    if have_in(base, f) {
        Ok(())
    } else {
        Err("the download unpacked, but what's needed wasn't in it".into())
    }
}

// ------------------------------------------------------------------ the background download

#[derive(Default)]
struct St {
    running: bool,
    /// the pack coming down, and the bytes of its file in progress
    current: Option<&'static str>,
    file_done: u64,
    current_file: Option<&'static str>,
    /// the pack that failed, and why
    error: Option<(&'static str, String)>,
    /// Cancel was pressed: nothing more until a setting changes or the next start
    paused: bool,
}

fn st() -> &'static Mutex<St> {
    static S: OnceLock<Mutex<St>> = OnceLock::new();
    S.get_or_init(Default::default)
}

static CANCEL: AtomicBool = AtomicBool::new(false);

/// Bytes of a pack that are here (files in place, and the one coming down).
fn pack_done(pack: &Pack, state: &St) -> u64 {
    pack_done_in(&engine::base_dir(), pack, state)
}

fn pack_done_in(base: &Path, pack: &Pack, state: &St) -> u64 {
    pack.files.iter().map(|file| {
        if have_in(base, file) { return file.size; }
        if state.current == Some(pack.id.as_str()) && state.current_file == Some(file.save.as_str()) {
            return state.file_done.min(file.size);
        }
        partial_bytes(base, file)
    }).sum()
}

/// The state for the windows: every pack, whether it's needed, and how far along.
pub fn status() -> Value {
    let plan = plan_now();
    let g = st().lock().unwrap();
    let packs: Vec<Value> = manifest()
        .iter()
        .map(|p| {
            let id = p.id.as_str();
            let ready = p.files.iter().all(have);
            let state = if ready {
                "ready"
            } else if g.current == Some(id) {
                "downloading"
            } else if g.error.as_ref().is_some_and(|e| e.0 == id) {
                "error"
            } else if plan.packs.contains(&id) {
                if g.paused { "paused" } else { "waiting" }
            } else {
                "missing"
            };
            json!({
                "id": id, "title": p.title, "source": p.source, "license": p.license, "size": p.size(),
                "done": pack_done(p, &g),
                "state": state, "needed": plan.packs.contains(&id),
                "error": g.error.as_ref().filter(|e| e.0 == id).map(|e| e.1.clone()),
            })
        })
        .collect();
    let (done, total) = needed_progress(&plan, &g);
    let base = engine::base_dir();
    let missing: Vec<&FileSpec> = plan.packs.iter().filter_map(|id| pack(id))
        .flat_map(|pack| pack.files.iter().filter(|file| !have(file))).collect();
    let (remaining, required) = storage_budget(&base, &missing);
    json!({
        "busy": g.running, "paused": g.paused, "done": done, "total": total,
        "packs": packs, "too_small": plan.too_small, "ram_mb": engine::total_ram_mb(),
        "needs": needs(&aicfg::get(), engine::total_ram_mb()),
        "storage": { "freeBytes": free_disk(&base), "requiredBytes": required,
            "remainingBytes": remaining, "directory": base.to_string_lossy() },
    })
}

/// Bytes here and bytes in all of the needed packs.
fn needed_progress(plan: &Plan, g: &St) -> (u64, u64) {
    plan.packs.iter().filter_map(|id| pack(id)).fold((0, 0), |(d, t), p| (d + pack_done(p, g), t + p.size()))
}

fn send(app: &AppHandle) {
    let _ = app.emit("ai:dl", status());
}

/// Why a kind of work can't run on Deskbud's model yet, in the buddy's words: None when its files
/// are here (or it runs on a model of yours). `role`: None for speech to text.
pub fn waiting(role: Option<Role>) -> Option<String> {
    let c = aicfg::get();
    let want = plan(&c, engine::total_ram_mb());
    let ids: Vec<&str> = match role {
        Some(Role::Writing) => vec!["engine", "mind"],
        Some(Role::Brain) => vec!["engine", "mind", "eyes"],
        Some(Role::Embed) => vec!["engine", "search"],
        None => vec!["voice"],
    };
    let ids: Vec<&str> = ids.into_iter().filter(|id| want.packs.contains(id) && !usable(id)).collect();
    if ids.is_empty() {
        let feature = match role {
            Some(Role::Writing) => None,
            Some(Role::Brain) => want.too_small.first().copied(),
            Some(Role::Embed) => want.too_small.contains(&"find").then_some("find"),
            None => want.too_small.contains(&"phone").then_some("phone"),
        };
        return feature.map(|_| "That needs a PC with 6 GB of RAM or more, or a model of your own: Settings → AI.".into());
    }
    let g = st().lock().unwrap();
    if let Some((id, e)) = &g.error {
        if ids.contains(id) {
            let t = pack(id).map(|p| p.title.as_str()).unwrap_or("the model");
            return Some(format!("I couldn't download {t}: {e}. Settings → AI → Retry."));
        }
    }
    let packs: Vec<&Pack> = ids.iter().filter_map(|id| pack(id)).collect();
    let (d, t) = packs.iter().fold((0, 0), |(d, t), p| (d + pack_done(p, &g), t + p.size()));
    let pct = d * 100 / t.max(1);
    let title = &packs.last().map(|p| p.title.clone()).unwrap_or_default();
    Some(if g.running {
        format!("Still downloading {title} ({pct}%). I'll tell you when it's ready.")
    } else if g.paused {
        format!("The download of {title} is paused ({pct}%): Settings → AI.")
    } else {
        format!("{} isn't downloaded yet: Settings → AI.", cap(title))
    })
}

/// Start downloading whatever the settings need and isn't here (nothing if it all is). `resume`:
/// a person asked (a setting changed, Retry), so a cancel or an error is forgotten.
pub fn ensure(app: &AppHandle, resume: bool) {
    {
        let mut g = st().lock().unwrap();
        if resume && !g.running {
            g.paused = false;
            g.error = None;
        }
        let missing = plan_now().packs.iter().any(|id| !ready(id));
        if g.running || g.paused || g.error.is_some() || !missing {
            drop(g);
            send(app);
            return;
        }
        CANCEL.store(false, Ordering::SeqCst);
        g.running = true;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let fetched = run(&app);
        drop_old_minds(&engine::base_dir());
        drop_old_ears(&engine::base_dir());
        {
            let mut g = st().lock().unwrap();
            g.running = false;
            g.current = None;
            g.current_file = None;
            g.file_done = 0;
        }
        send(&app);
        let want = plan_now();
        if fetched && !want.packs.is_empty() && want.packs.iter().all(|id| ready(id)) {
            let _ = app.emit("ai:ready", json!({ "packs": want.packs }));
        }
    });
}

/// The download loop: the next missing file of the plan, until there's none (true if any came).
fn run(app: &AppHandle) -> bool {
    let base = engine::base_dir();
    let mut fetched = false;
    loop {
        if CANCEL.load(Ordering::SeqCst) { return fetched; }
        let want = plan_now();
        let missing: Vec<(&'static Pack, &'static FileSpec)> = want.packs.iter().filter_map(|id| pack(id)).flat_map(|p| p.files.iter().filter(|f| !have(f)).map(move |f| (p, f))).collect();
        let Some(&(p, f)) = missing.first() else { return fetched };
        let id = p.id.as_str();
        // room for what's left, the zips unpacked beside them, and 1 GB to spare
        let files: Vec<&FileSpec> = missing.iter().map(|(_, file)| *file).collect();
        let (_, required) = storage_budget(&base, &files);
        if let Some(free) = free_disk(&base).filter(|free| *free < required) {
            st().lock().unwrap().error = Some((id, format!("it needs {} free on the disk, and there's {}", gb(required), gb(free))));
            return fetched;
        }
        {
            let mut g = st().lock().unwrap();
            g.current = Some(id);
            g.current_file = Some(f.save.as_str());
            g.file_done = partial_bytes(&base, f);
        }
        send(app);
        let mut tries = 0;
        let r = loop {
            let mut progress = |n: u64| {
                st().lock().unwrap().file_done = n;
                send(app);
                !CANCEL.load(Ordering::SeqCst) && plan_now().packs.contains(&id)
            };
            // the first try from where it's published, the others from its mirror if it has one
            let url = if tries > 0 { f.mirror.as_deref().unwrap_or(&f.url) } else { &f.url };
            match fetch_from(&base, f, url, &mut progress) {
                Err(Fail::Error(e)) if tries < 2 => {
                    tries += 1;
                    eprintln!("download {id}: {e} (trying again)");
                    let until = Instant::now() + Duration::from_secs(if tries == 1 { 3 } else { 15 });
                    while Instant::now() < until && !CANCEL.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    if CANCEL.load(Ordering::SeqCst) {
                        break Err(Fail::Stopped);
                    }
                }
                r => break r,
            }
        };
        match r {
            Ok(()) => fetched = true,
            Err(Fail::Stopped) => {
                if CANCEL.load(Ordering::SeqCst) {
                    return fetched;
                }
                // no longer wanted (a feature went off): on to whatever is
            }
            Err(Fail::Error(e)) => {
                st().lock().unwrap().error = Some((id, e));
                return fetched;
            }
        }
    }
}

/// Delete a pack's files (and any half-downloaded part). Not while a feature that's on uses it.
fn remove(id: &str) -> Result<(), String> {
    let p = pack(id).ok_or("no such download")?;
    if plan_now().packs.contains(&p.id.as_str()) {
        return Err(format!("{} is in use: turn off what uses it first", p.title));
    }
    if st().lock().unwrap().current == Some(p.id.as_str()) {
        return Err("it's downloading".into());
    }
    let base = engine::base_dir();
    for f in &p.files {
        let _ = std::fs::remove_file(part_in(&base, f));
        let target = at(&base, &f.save);
        let r = if f.unzip { if target.exists() { std::fs::remove_dir_all(&target) } else { Ok(()) } } else if target.exists() { std::fs::remove_file(&target) } else { Ok(()) };
        r.map_err(|_| format!("{} is still open (a model stops a few minutes after its last use): try again soon", p.title))?;
    }
    Ok(())
}

pub fn setup(app: &AppHandle) {
    let a = app.clone();
    app.listen_any("ai:dl-get", move |_| send(&a));
    let a = app.clone();
    app.listen_any("ai:dl-retry", move |_| ensure(&a, true));
    let a = app.clone();
    app.listen_any("ai:dl-cancel", move |_| {
        {
            let mut state = st().lock().unwrap();
            state.paused = true;
            CANCEL.store(true, Ordering::SeqCst);
        }
        send(&a);
    });
    let a = app.clone();
    app.listen_any("ai:dl-remove", move |e| {
        let id = serde_json::from_str::<Value>(e.payload()).ok().and_then(|v| v["id"].as_str().map(str::to_string)).unwrap_or_default();
        let r = remove(&id);
        let _ = a.emit("ai:dl-removed", json!({ "id": id, "error": r.err() }));
        send(&a);
    });
    // a download cut off last time carries on, once the start's busy minute is over
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(30));
        drop_old_minds(&engine::base_dir());
        drop_old_ears(&engine::base_dir());
        ensure(&a, false);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::aicfg::Models;

    const GB8: u64 = 7800;
    const GB4: u64 = 3900;

    fn on() -> Cfg {
        Cfg { on: true, ..Default::default() }
    }

    #[test]
    fn disk_budget_counts_partial_files_and_archive_headroom() {
        let base = std::env::temp_dir().join(format!("deskbud-model-space-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut file = pack("mind").unwrap().files[0].clone();
        file.size = 1000;
        file.save = "budget-model.gguf".into();
        let part = part_in(&base, &file);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(&part, vec![0; 400]).unwrap();
        assert_eq!(storage_budget(&base, &[&file]), (600, DISK_HEADROOM_BYTES + 600));
        std::fs::write(&part, vec![0; 1500]).unwrap();
        assert_eq!(storage_budget(&base, &[&file]), (1000, DISK_HEADROOM_BYTES + 1000));
        file.unzip = true;
        file.check = Some("budget-model/marker.exe".into());
        assert_eq!(storage_budget(&base, &[&file]), (1000, DISK_HEADROOM_BYTES + 4000));
        assert_eq!(storage_budget(&base, &[]), (0, 0));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn cancellation_stops_before_network_and_before_installation() {
        let base = std::env::temp_dir().join(format!("deskbud-model-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut file = pack("mind").unwrap().files[0].clone();
        file.size = 4;
        file.save = "cancel-model.gguf".into();
        assert_eq!(fetch(&base, &file, &mut |_| false), Err(Fail::Stopped));
        assert!(!base.exists(), "cancelling must not create a download or contact the network");
        std::fs::create_dir_all(&base).unwrap();
        let part = part_in(&base, &file);
        std::fs::write(&part, b"test").unwrap();
        let mut updates = 0;
        assert_eq!(fetch(&base, &file, &mut |_| { updates += 1; updates < 3 }), Err(Fail::Stopped));
        assert!(part.exists() && !at(&base, &file.save).exists(), "cancelled complete parts stay resumable and are not installed");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn pack_progress_includes_resumable_parts_without_counting_installed_files_twice() {
        let base = std::env::temp_dir().join(format!("deskbud-model-progress-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let mut pack = pack("mind").unwrap().clone();
        pack.files.truncate(1);
        pack.files[0].size = 100;
        pack.files[0].save = "progress-model.gguf".into();
        std::fs::write(part_in(&base, &pack.files[0]), vec![0; 50]).unwrap();
        assert_eq!(pack_done_in(&base, &pack, &St::default()), 50);
        std::fs::write(at(&base, &pack.files[0].save), vec![0; 100]).unwrap();
        assert_eq!(pack_done_in(&base, &pack, &St { current: Some("mind"), current_file: Some("progress-model.gguf"), file_done: 100, ..Default::default() }), 100);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn the_manifest_reads() {
        let ids: Vec<&str> = manifest().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["engine", "mind", "eyes", "search", "voice", "ears"]);
        for p in manifest() {
            for f in &p.files {
                assert_eq!(f.sha256.len(), 64, "{}", p.id);
                assert!(f.url.starts_with("https://") && f.size > 0, "{}", p.id);
                assert!(f.mirror.as_deref().is_none_or(|m| m.starts_with("https://")), "{}", p.id);
                assert_eq!(f.unzip, f.check.is_some(), "{}", p.id);
            }
        }
    }

    #[test]
    fn the_old_ears_go_once_the_new_ones_are_here() {
        let base = std::env::temp_dir().join(format!("deskbud-ears-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let fast = at(&base, "voice/fast");
        std::fs::create_dir_all(&fast).unwrap();
        for n in ["encoder_model.ort", "decoder_model_merged.ort", "tokens.txt", "cpu.cfg", "mine.txt"] {
            std::fs::write(fast.join(n), "x").unwrap();
        }
        drop_old_ears(&base);
        assert!(fast.join("encoder_model.ort").exists(), "the new one isn't here yet");
        for f in &pack("ears").unwrap().files {
            let p = at(&base, f.check.as_ref().unwrap_or(&f.save));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::File::create(p).unwrap().set_len(f.size).unwrap();
        }
        drop_old_ears(&base);
        let mut left: Vec<String> = std::fs::read_dir(&fast).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        // (the accurate one's own tokens.txt is in another folder)
        let good = at(&base, "voice/good/tokens.txt").exists();
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(left, ["en-es-it-pt.tzf.gz", "mine.txt"]);
        assert!(good);
    }

    #[test]
    fn an_older_mind_goes_once_the_new_one_is_here() {
        let base = std::env::temp_dir().join(format!("deskbud-minds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let files = &pack("mind").unwrap().files;
        let dir = at(&base, &files[0].save).parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        for f in files {
            std::fs::create_dir_all(at(&base, &f.save).parent().unwrap()).unwrap();
        }
        for n in ["deskbud-mind-r1.gguf", "deskbud-mind-r1.json", "deskbud-mind-r999.gguf", "deskbud-mind-mine.gguf", "my-own.gguf", "off"] {
            std::fs::write(dir.join(n), "x").unwrap();
        }
        drop_old_minds(&base);
        assert!(dir.join("deskbud-mind-r1.gguf").exists(), "the new one isn't here yet");
        for f in files {
            std::fs::File::create(at(&base, &f.save)).unwrap().set_len(f.size).unwrap();
        }
        drop_old_minds(&base);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        // (its writing add-on has a folder of its own)
        let mut want: Vec<String> = files.iter().filter(|f| f.save.starts_with("llm/mind/")).map(|f| f.save.rsplit('/').next().unwrap().to_string()).chain(["deskbud-mind-r999.gguf", "deskbud-mind-mine.gguf", "my-own.gguf", "off"].map(String::from)).collect();
        want.sort();
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(left, want);
    }

    #[test]
    fn hey_buddy_needs_its_ears_and_mind() {
        assert_eq!(plan(&Cfg { talk: true, ..on() }, GB8).packs, ["engine", "ears", "mind"]);
        let p = plan(&Cfg { talk: true, ..on() }, GB4);
        assert!(p.packs.is_empty() && p.too_small == ["talk"]);
    }

    /// A pack from nothing, really downloaded: DL_PACK=ears DL_TO=<an empty folder>
    #[test]
    #[ignore]
    fn downloads_a_pack() {
        let base = PathBuf::from(std::env::var("DL_TO").unwrap());
        for f in &pack(&std::env::var("DL_PACK").unwrap()).unwrap().files {
            let t = Instant::now();
            let r = fetch(&base, f, &mut |_| true);
            assert!(r.is_ok(), "{}: {:?}", f.url, r);
            assert!(have_in(&base, f), "{}", f.save);
            eprintln!("{} ({:.0} s)", f.save, t.elapsed().as_secs_f32());
        }
    }

    #[test]
    fn off_downloads_nothing() {
        let c = Cfg { on: false, writing: true, tidy: true, find: true, phone: true, ..Default::default() };
        assert_eq!(plan(&c, GB8), Plan::default());
        assert_eq!(plan(&on(), GB8), Plan::default());
        // auto-fix uses Windows' spell checker: no model
        assert_eq!(plan(&Cfg { autofix: true, ..on() }, GB8), Plan::default());
    }

    #[test]
    fn writing_alone_is_the_engine_and_mind() {
        assert_eq!(plan(&Cfg { writing: true, ..on() }, GB8).packs, ["engine", "mind"]);
        assert_eq!(plan(&Cfg { fix_in_place: true, ..on() }, GB4).packs, ["engine", "mind"]);
    }

    #[test]
    fn the_bigger_features_add_the_picture_reader() {
        assert_eq!(plan(&Cfg { tidy: true, ..on() }, GB8).packs, ["engine", "mind", "eyes"]);
        assert_eq!(plan(&Cfg { find: true, ..on() }, GB8).packs, ["engine", "mind", "eyes", "search"]);
        assert_eq!(plan(&Cfg { phone: true, ..on() }, GB8).packs, ["engine", "mind", "eyes", "voice"]);
        // one model serves them all
        let all = Cfg { writing: true, fix_in_place: true, tidy: true, find: true, phone: true, ..on() };
        assert_eq!(plan(&all, GB8).packs, ["engine", "mind", "eyes", "search", "voice"]);
    }

    #[test]
    fn each_switch_knows_its_download() {
        let n = needs(&Cfg::default(), GB8);
        assert_eq!(n["writing"]["packs"], json!(["engine", "mind"]));
        assert_eq!(n["autofix"]["packs"], json!([]));
        assert_eq!(n["find"]["packs"], json!(["engine", "mind", "eyes", "search"]));
        assert_eq!(n["talk"]["packs"], json!(["engine", "ears", "mind"]));
        let n = needs(&Cfg::default(), GB4);
        assert_eq!(n["tidy"]["too_small"], json!(true));
        assert_eq!(n["writing"]["too_small"], json!(false));
    }

    #[test]
    fn under_6_gb_the_seeing_features_wait() {
        let all = Cfg { writing: true, tidy: true, find: true, phone: true, ..on() };
        let p = plan(&all, GB4);
        assert_eq!(p.packs, ["engine", "mind"]);
        assert_eq!(p.too_small, ["tidy", "find", "phone"]);
    }

    #[test]
    fn a_model_of_your_own_downloads_nothing() {
        let server = Choice::Local { url: "http://localhost:11434/v1".into(), model: "m".into(), vision: true };
        let models = Models { writing: server.clone(), brain: server.clone(), embed: server.clone() };
        let c = Cfg { writing: true, tidy: true, find: true, models, ..on() };
        assert_eq!(plan(&c, GB4), Plan::default());
        // a file of yours still runs on Deskbud's engine
        let file = Choice::File { path: "C:\\m.gguf".into() };
        let c = Cfg { writing: true, models: Models { writing: file, ..Default::default() }, ..on() };
        assert_eq!(plan(&c, GB4).packs, ["engine"]);
        // the phone's voice is always on this PC
        let c = Cfg { phone: true, models: Models { brain: server, ..Default::default() }, ..on() };
        assert_eq!(plan(&c, GB4).packs, ["voice"]);
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("deskbud-models-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_file_is_there_at_its_full_size_only() {
        let base = scratch("have");
        let f = FileSpec { url: "https://x/y.bin".into(), mirror: None, sha256: "0".repeat(64), size: 5, save: "m/y.bin".into(), unzip: false, strip: 0, check: None };
        assert!(!have_in(&base, &f));
        std::fs::create_dir_all(base.join("m")).unwrap();
        std::fs::write(base.join("m\\y.bin"), b"abc").unwrap();
        assert!(!have_in(&base, &f));
        std::fs::write(base.join("m\\y.bin"), b"abcde").unwrap();
        assert!(have_in(&base, &f));
        assert_eq!(part_in(&base, &f), base.join("m\\y.bin.part"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_checksum_comes_in_pieces() {
        let mut s = Sha256::new().unwrap();
        s.update(b"a");
        s.update(b"bc");
        assert_eq!(s.hex(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    /// What this PC's settings need and what's here. `cargo test --lib local::models::tests::here -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn here() {
        let v = status();
        println!("plan {:?}", plan_now());
        for p in v["packs"].as_array().unwrap() {
            println!("{} {} needed={} {}/{}", p["id"], p["state"], p["needed"], p["done"], p["size"]);
        }
        println!("ram {} MB, writing: {:?}, brain: {:?}, voice: {:?}", v["ram_mb"], waiting(Some(Role::Writing)), waiting(Some(Role::Brain)), waiting(None));
    }

    /// How fast a download comes (the first 50 MB of the search model).
    /// `cargo test --lib local::models::tests::speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        let f = &pack("search").unwrap().files[0];
        let t = Instant::now();
        let mut n = 0u64;
        crate::net::send_with("GET", &f.url, &[("Range", "bytes=0-52428799")], None, Duration::from_secs(45), true, &mut |c| c == 206, &mut |d| {
            n += d.len() as u64;
            true
        })
        .unwrap();
        let s = t.elapsed().as_secs_f64();
        println!("{} MB in {s:.1} s: {:.2} MB/s", n >> 20, n as f64 / 1e6 / s);
    }

    /// Downloads whisper's zip (9 MB) for real: stopped partway, resumed from its .part, checked,
    /// unpacked. `cargo test --lib local::models -- --ignored`
    #[test]
    #[ignore]
    fn downloads_resumes_and_unpacks() {
        let base = scratch("live");
        let f = pack("voice").unwrap().files[0].clone();
        // stop after the first progress report
        let r = fetch(&base, &f, &mut |n| n == 0);
        assert_eq!(r, Err(Fail::Stopped));
        let part = part_in(&base, &f).metadata().unwrap().len();
        assert!(part > 0 && part < f.size, "{part}");
        let mut seen = Vec::new();
        fetch(&base, &f, &mut |n| {
            seen.push(n);
            true
        })
        .unwrap();
        // the second run started where the first stopped
        assert_eq!(seen.first(), Some(&part), "{seen:?}");
        assert!(have_in(&base, &f) && base.join("whisper\\bin\\whisper.dll").exists());
        assert!(!part_in(&base, &f).exists());
        // a damaged part is thrown away
        let mut bad = f.clone();
        bad.sha256 = "0".repeat(64);
        bad.check = Some("nowhere".into());
        assert!(matches!(fetch(&base, &bad, &mut |_| true), Err(Fail::Error(e)) if e.contains("checksum")));
        assert!(!part_in(&base, &bad).exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
