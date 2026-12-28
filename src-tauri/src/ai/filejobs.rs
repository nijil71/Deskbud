//! File orders done at once, with no model: "what's the biggest file in my downloads", "make a
//! folder called taxes on the desktop", "move the march invoice to it". tasks.rs sends what the small
//! order model read. Nothing is ever overwritten or deleted for good; a move, a new name, a copy and
//! a new folder can be undone, throwing away and doing it to many at once always asks first.
use super::orders::Step;
use super::tasks::{yes_or_no, Act, Did};
use super::{control, doer};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone)]
struct Hit {
    path: PathBuf,
    changed: SystemTime,
    /// None: a folder
    bytes: Option<u64>,
    /// right in the folder you named, not in one inside it
    top: bool,
}

/// The file or folder the last order was about: "…and open it", "rename it to final".
static LAST: Mutex<Option<(Instant, PathBuf)>> = Mutex::new(None);
pub fn note(p: &Path) {
    *LAST.lock().unwrap() = Some((Instant::now(), p.to_path_buf()));
}
/// Tests that do real jobs take turns: LAST is one for all of them, so "move it" would take another's file.
#[cfg(test)]
pub fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn last() -> Option<PathBuf> {
    LAST.lock().unwrap().clone().filter(|l| l.0.elapsed() < Duration::from_secs(180) && l.1.exists()).map(|l| l.1)
}

fn plain(t: &str) -> String {
    let t: String = t.to_lowercase().replace(['\'', '’'], "").chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn called(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().to_string())
}
fn stem(p: &Path) -> String {
    plain(&p.file_stem().unwrap_or_default().to_string_lossy())
}

// ------------------------------------------------------------------ which ones

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Any,
    Folder,
    Ext(&'static [&'static str]),
    /// not a kind he knows ("payslips"): a word of its name
    Word,
}
const PDF: &[&str] = &["pdf"];
const IMAGE: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp", "heic", "avif", "tif", "tiff"];
const VIDEO: &[&str] = &["mp4", "mkv", "mov", "avi", "webm", "m4v", "wmv"];
const AUDIO: &[&str] = &["mp3", "wav", "m4a", "ogg", "flac", "aac", "opus", "wma"];
/// a voice note, a screen or a meeting
const RECORDING: &[&str] = &["mp4", "mkv", "mov", "avi", "webm", "m4v", "wmv", "mp3", "wav", "m4a", "ogg", "flac", "aac", "opus", "wma"];
const SHEET: &[&str] = &["xls", "xlsx", "xlsm", "csv", "ods"];
const SLIDES: &[&str] = &["ppt", "pptx", "odp", "key"];
const WORD: &[&str] = &["doc", "docx", "odt", "rtf"];
const TEXT: &[&str] = &["txt", "md"];
const DOC: &[&str] = &["pdf", "doc", "docx", "xls", "xlsx", "xlsm", "ppt", "pptx", "txt", "csv", "md", "rtf", "odt", "ods", "odp"];
const ZIP: &[&str] = &["zip", "rar", "7z", "tar", "gz", "tgz"];
const APP: &[&str] = &["exe", "msi", "msix"];

fn kind(t: &str) -> Kind {
    let p = plain(t);
    if p.is_empty() {
        return Kind::Any;
    }
    const KINDS: &[(&[&str], Kind)] = &[
        (&["folder", "directory", "directorie"], Kind::Folder),
        (&["pdf"], Kind::Ext(PDF)),
        (&["photo", "picture", "pic", "image", "screenshot", "png", "jpg", "jpeg", "gif"], Kind::Ext(IMAGE)),
        (&["video", "movie", "clip", "film", "mp4"], Kind::Ext(VIDEO)),
        (&["recording"], Kind::Ext(RECORDING)),
        (&["song", "audio", "music", "mp3", "track"], Kind::Ext(AUDIO)),
        (&["spreadsheet", "excel", "sheet", "csv", "xlsx", "workbook"], Kind::Ext(SHEET)),
        (&["presentation", "slide", "powerpoint", "deck", "slideshow", "pptx"], Kind::Ext(SLIDES)),
        (&["word", "docx"], Kind::Ext(WORD)),
        (&["zip", "archive", "rar"], Kind::Ext(ZIP)),
        (&["installer", "exe"], Kind::Ext(APP)),
        (&["text", "txt"], Kind::Ext(TEXT)),
        (&["document", "doc"], Kind::Ext(DOC)),
        (&["file", "thing", "download", "item", "stuff", "everything", "one"], Kind::Any),
    ];
    let has = |l: &[&str]| p.split(' ').any(|w| l.contains(&w) || w.strip_suffix('s').is_some_and(|w| l.contains(&w)));
    KINDS.iter().find(|k| has(k.0)).map_or(Kind::Word, |k| k.1)
}

/// "photo", "spreadsheet": is that what files ending like this are? None: not a kind he knows.
pub fn is_kind(word: &str, ext: &str) -> Option<bool> {
    match kind(word) {
        Kind::Ext(l) => Some(l.contains(&ext)),
        Kind::Any => Some(true),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum First {
    Newest,
    Oldest,
    Biggest,
    Smallest,
}
fn first(t: &str) -> Option<First> {
    let p = plain(t);
    let has = |l: &[&str]| p.split(' ').any(|w| l.contains(&w));
    if has(&["newest", "latest", "recent", "recently", "last"]) && !has(&["week", "weekend", "evening", "hour", "hours", "day", "days", "month", "year", "night", "minutes", "weeks", "months", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"]) {
        Some(First::Newest)
    } else if has(&["oldest", "earliest", "first"]) {
        Some(First::Oldest)
    } else if has(&["biggest", "largest", "heaviest", "bigger", "most", "taking"]) {
        Some(First::Biggest)
    } else if has(&["smallest", "tiniest", "lightest"]) {
        Some(First::Smallest)
    } else {
        None
    }
}

/// Days since 1970 of a date.
fn day_number(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
/// "yesterday", "last week", "march", "2024" → from when to when.
fn span(when: &str) -> Option<(SystemTime, SystemTime)> {
    let p = plain(when);
    let mut p = p.as_str();
    for lead in ["from ", "in ", "on ", "the "] {
        p = p.strip_prefix(lead).unwrap_or(p);
    }
    let p = match p {
        "todays" | "this morning" | "this afternoon" | "this evening" | "today evening" | "earlier" | "earlier today" | "just now" | "tonight" => "today",
        "yesterdays" | "last night" | "last evening" | "yesterday morning" | "yesterday afternoon" | "yesterday evening" | "yesterday night" => "yesterday",
        "this weeks" | "week" => "this week",
        "last weeks" | "past week" => "last week",
        "this months" => "this month",
        "last months" | "past month" => "last month",
        p => p,
    };
    if let Some(r) = super::agent::when_range(&p.replace(' ', "_")).filter(|_| p != "older") {
        return Some(r);
    }
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let (y, m) = (t.wYear as i64, t.wMonth as i64);
    let today = day_number(y, m, t.wDay as i64);
    let midnight = SystemTime::now() - Duration::from_secs(t.wHour as u64 * 3600 + t.wMinute as u64 * 60 + t.wSecond as u64);
    let at = |day: i64| if day <= today { midnight - Duration::from_secs((today - day) as u64 * 86_400) } else { midnight + Duration::from_secs((day - today) as u64 * 86_400) };
    // "2 days ago" (that day), "an hour ago" (since then, and a little before)
    if let Some(ago) = p.strip_suffix(" ago") {
        let n = super::tasks::number(ago).unwrap_or(if ago.contains("few") { 3 } else if ago.contains("couple") { 2 } else { 1 }) as i64;
        let since = |s: i64| Some((SystemTime::now() - Duration::from_secs((s.clamp(60, 86_400 * 3650) * 3 / 2) as u64), SystemTime::now() + Duration::from_secs(60)));
        return if ago.contains("min") {
            since(n * 60)
        } else if ago.contains("hour") {
            since(n * 3600)
        } else if ago.contains("day") && n < 3650 {
            Some((at(today - n), at(today - n + 1)))
        } else if ago.contains("week") && n < 500 {
            Some((at(today - n * 7 - 3), at(today - n * 7 + 4)))
        } else if ago.contains("month") && n < 1200 {
            let k = y * 12 + m - 1 - n;
            let start = |k: i64| day_number(k.div_euclid(12), k.rem_euclid(12) + 1, 1);
            Some((at(start(k)), at(start(k + 1))))
        } else if ago.contains("year") && n < 100 {
            Some((at(day_number(y - n, 1, 1)), at(day_number(y - n + 1, 1, 1))))
        } else {
            None
        };
    }
    // "the last 2 days", "past few hours": from then until now
    if let Some(d) = ["last ", "past ", "previous "].iter().find_map(|l| p.strip_prefix(l)) {
        let n = super::tasks::number(d).or(if d.contains("few") { Some(3) } else if d.contains("couple") { Some(2) } else { None });
        let one = ["minutes", "hour", "hours", "day", "days", "weeks", "months"].contains(&d);
        if let Some(n) = n.or(one.then_some(if d.ends_with('s') { 3 } else { 1 })).map(|n| n as i64) {
            let now = SystemTime::now() + Duration::from_secs(60);
            let back = |s: i64| Some((SystemTime::now() - Duration::from_secs(s.clamp(60, 86_400 * 3650) as u64), now));
            match d.rsplit(' ').next().unwrap_or("").trim_end_matches('s') {
                "minute" | "min" => return back(n * 60),
                "hour" => return back(n * 3600),
                "day" if n < 3650 => return Some((at(today - n), now)),
                "week" if n < 500 => return Some((at(today - n * 7), now)),
                "month" if n < 120 => return Some((at(today - n * 30), now)),
                _ => {}
            }
        }
    }
    // the Saturday and Sunday before this week's, or these when they've begun
    if ["last weekend", "the weekend", "weekend", "this weekend"].contains(&p) {
        let sat = today - (t.wDayOfWeek as i64 + 1) % 7;
        let sat = if p == "last weekend" && today - sat < 2 { sat - 7 } else { sat };
        return Some((at(sat), at(sat + 2)));
    }
    const MONTHS: &[&str] = &["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    const DAYS: &[&str] = &["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
    let last = p.starts_with("last ");
    let w = p.trim_start_matches("last ").trim_end_matches('s');
    if let Some(i) = MONTHS.iter().position(|x| *x == w || w.len() >= 3 && x.starts_with(w) && w.len() <= 4) {
        let i = i as i64 + 1;
        let y = if i > m { y - 1 } else { y };
        return Some((at(day_number(y, i, 1)), at(if i == 12 { day_number(y + 1, 1, 1) } else { day_number(y, i + 1, 1) })));
    }
    if let Some(i) = DAYS.iter().position(|x| *x == w) {
        let back = (t.wDayOfWeek as i64 - i as i64).rem_euclid(7);
        let back = if back == 0 && last { 7 } else { back };
        return Some((at(today - back), at(today - back + 1)));
    }
    let year = match p {
        "this year" => y,
        "last year" => y - 1,
        p => p.parse::<i64>().ok().filter(|y| (1990..2100).contains(y))?,
    };
    Some((at(day_number(year, 1, 1)), at(day_number(year + 1, 1, 1))))
}

/// What a folder is called, without the words around it.
fn bare(name: &str) -> String {
    plain(name).trim_start_matches("my ").trim_start_matches("the ").trim_end_matches(" folder").trim().to_string()
}
/// A folder by what you call it.
fn folder(name: &str) -> Option<PathBuf> {
    let p = bare(name);
    known(&p).unwrap_or_else(|| look_for(&p))
}
/// The ones he knows without looking. None: he has to look.
fn known(p: &str) -> Option<Option<PathBuf>> {
    let real = |n: &str| Some(PathBuf::from(doer::user_folder(n))).filter(|d| d.is_dir());
    let special = match p {
        "desktop" => real("Desktop"),
        "download" | "downloads" => real("Downloads"),
        "document" | "documents" | "docs" => real("Documents"),
        "picture" | "pictures" | "photos" | "images" => real("Pictures"),
        "video" | "videos" => real("Videos"),
        "music" => real("Music"),
        "screenshots" | "screenshot" => super::agent::folders("screenshots").into_iter().map(|f| f.1).find(|d| d.is_dir()),
        _ => None,
    };
    if special.is_some() {
        return Some(special);
    }
    if let Some(d) = p.strip_suffix(" drive").filter(|d| d.len() == 1 && d.chars().all(|c| c.is_ascii_alphabetic())) {
        return Some(Some(PathBuf::from(format!("{}:\\", d.to_uppercase()))).filter(|d| d.is_dir()));
    }
    if ["it", "that", "there", "this", "here"].contains(&p) {
        return Some(last().and_then(|l| if l.is_dir() { Some(l) } else { l.parent().map(Path::to_path_buf) }));
    }
    p.is_empty().then_some(None)
}
fn is_called(n: &str, p: &str) -> bool {
    n == p || format!(" {n} ").contains(&format!(" {p} "))
}
fn look_for(p: &str) -> Option<PathBuf> {
    let mut best: Option<(bool, SystemTime, PathBuf)> = None;
    each(&mut |f, md| {
        let n = if md.is_dir() { plain(&called(f)) } else { return };
        if is_called(&n, p) {
            let x = (n == p, md.modified().unwrap_or(SystemTime::UNIX_EPOCH), f.to_path_buf());
            if best.as_ref().is_none_or(|b| (x.0, x.1) > (b.0, b.1)) {
                best = Some(x);
            }
        }
    });
    best.map(|b| b.2)
}

pub fn is_folder(name: &str) -> bool {
    // (looking takes a walk through your folders: not for half a page of text)
    if name.len() > 80 || name.split_whitespace().count() > 8 { return false }
    let p = bare(name);
    if let Some(k) = known(&p) { return k.is_some() }
    // (one sentence asks about many of its words: he looks through your folders once for all of them)
    let mut n = NAMES.lock().unwrap();
    if n.as_ref().is_none_or(|n| n.0.elapsed() > std::time::Duration::from_secs(5)) {
        let mut v = std::collections::HashSet::new();
        each(&mut |f, md| if md.is_dir() { v.insert(plain(&called(f))); });
        *n = Some((std::time::Instant::now(), v));
    }
    n.as_ref().is_some_and(|n| n.1.iter().any(|x| is_called(x, &p)))
}
/// The names of your folders, for a few seconds.
static NAMES: std::sync::Mutex<Option<(std::time::Instant, std::collections::HashSet<String>)>> = std::sync::Mutex::new(None);
/// There's a new folder: look again.
pub fn new_names() {
    *NAMES.lock().unwrap() = None;
}

/// Everything in your own folders, a few folders deep.
fn each(f: &mut dyn FnMut(&Path, &std::fs::Metadata)) {
    for (i, r) in doer::roots().iter().enumerate() {
        // (your user folder itself only shallowly: the folders in it had their turn)
        doer::walk(Path::new(r), if i == 4 { 1 } else { 4 }, f);
    }
}

fn fits(p: &Path, dir: bool, k: Kind, words: &[String], shots: bool) -> bool {
    let name = called(p).to_lowercase();
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ["crdownload", "part", "tmp", "partial", "ini", "lnk", "url"].contains(&ext.as_str()) || name.starts_with(['~', '.']) {
        return false;
    }
    (match k {
        Kind::Folder => dir,
        Kind::Ext(l) => !dir && l.contains(&ext.as_str()),
        _ => true,
    }) && (!shots || name.contains("screenshot") || p.parent().is_some_and(|d| called(d).to_lowercase() == "screenshots"))
        && words.iter().all(|w| doer::near(&name, w))
}

/// What the order is about, newest first. Err: what to say.
fn look(s: &Step) -> Result<Vec<Hit>, String> {
    let k = kind(s.slot("kind"));
    let mut name = plain(s.slot("name")).replace(" dot ", " ");
    if k == Kind::Word {
        name = format!("{name} {}", plain(s.slot("kind")));
    }
    let words: Vec<String> = name
        .split_whitespace()
        .filter(|w| !["the", "my", "a", "of", "file", "called", "named", "for", "about"].contains(w))
        .map(|w| if w.len() > 4 && k == Kind::Word { w.trim_end_matches('s').to_string() } else { w.to_string() })
        .collect();
    let shots = plain(s.slot("kind")).contains("screenshot");
    let when = s.slot("when");
    let range = if when.is_empty() || first(when).is_some() { None } else { Some(span(when).ok_or_else(|| format!("I don't know when “{when}” is."))?) };
    let mut out: Vec<Hit> = Vec::new();
    let mut add = |p: &Path, md: &std::fs::Metadata, root: Option<&Path>| {
        let changed = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if range.is_none_or(|(a, b)| changed >= a && changed < b) && fits(p, md.is_dir(), k, &words, shots) && !out.iter().any(|h| h.path == p) {
            out.push(Hit { path: p.to_path_buf(), changed, bytes: md.is_file().then(|| md.len()), top: root.is_none_or(|r| p.parent() == Some(r)) });
        }
    };
    let place = s.slot("folder");
    if place.is_empty() {
        each(&mut |p, md| add(p, md, None));
    } else {
        let d = folder(place).ok_or_else(|| format!("I can't find a folder called “{place}”."))?;
        doer::walk(&d, 3, &mut |p, md| add(p, md, Some(&d)));
    }
    // a file, unless only a folder is called that (or "folder" is what you said: `kind`)
    if k != Kind::Folder && out.iter().any(|h| h.bytes.is_some()) {
        out.retain(|h| h.bytes.is_some());
    }
    out.sort_by(|a, b| b.changed.cmp(&a.changed));
    // the whole name is the one you mean: "draft" is draft.docx, not "first draft (old).docx"
    if !words.is_empty() {
        let whole = words.join(" ");
        if out.iter().any(|h| stem(&h.path) == whole) {
            out.retain(|h| stem(&h.path) == whole);
        }
    }
    Ok(out)
}
fn sort(v: &mut [Hit], f: First) {
    match f {
        First::Newest => v.sort_by(|a, b| b.changed.cmp(&a.changed)),
        First::Oldest => v.sort_by(|a, b| a.changed.cmp(&b.changed)),
        First::Biggest => v.sort_by(|a, b| b.bytes.unwrap_or(0).cmp(&a.bytes.unwrap_or(0))),
        First::Smallest => v.sort_by(|a, b| a.bytes.unwrap_or(u64::MAX).cmp(&b.bytes.unwrap_or(u64::MAX))),
    }
}
/// What you called it, for what he says.
fn words_for(s: &Step) -> String {
    let t: Vec<&str> = [s.slot("when"), s.slot("name"), s.slot("kind")].into_iter().filter(|x| !x.is_empty()).collect();
    let place = s.slot("folder");
    format!("{}{}", if t.is_empty() { "anything like that".into() } else { format!("“{}”", t.join(" ")) }, if place.is_empty() { String::new() } else { format!(" in {place}") })
}
fn no_folder(n: &str) -> Did {
    Did::Cant(format!("I can't find a folder called “{n}”."))
}

// ------------------------------------------------------------------ the jobs

/// "Open my resume", "show me the newest photo".
pub fn open(s: &Step) -> Did {
    if let [p] = &picked(s)[..] { return show(p) }
    if let (true, Some(p)) = (names_nothing(s), last()) {
        return show(&p);
    }
    let mut v = match look(s) {
        Ok(v) => v,
        Err(e) => return Did::Cant(e),
    };
    if v.is_empty() {
        // by what's in it, if he reads your files
        let found = super::agent::about(format!("{} {}", s.slot("name"), s.slot("kind")).trim(), "");
        return match found.as_slice() {
            [] => Did::Cant(format!("I couldn't find {}.", words_for(s))),
            [p] => show(p),
            _ => which(found),
        };
    }
    if let Some(f) = first(s.slot("when")) {
        sort(&mut v, f);
        v.truncate(1);
    } else if s.slot("name").is_empty() && kind(s.slot("kind")) != Kind::Word {
        v.truncate(1); // "open a photo": the newest
    }
    match v.as_slice() {
        [h] => show(&h.path),
        _ => which(v.into_iter().map(|h| h.path).collect()),
    }
}
/// "The picture with the beach": by what it shows or is about.
pub fn search(s: &Step) -> Did {
    let found = super::agent::about(s.slot("q"), s.slot("kind"));
    match found.as_slice() {
        [] => Did::Model,
        [p] => show(p),
        _ => which(found),
    }
}
pub fn show(p: &Path) -> Did {
    note(p);
    if crate::win::shell_open(&p.to_string_lossy()) { Did::Opened(format!("Opening {}.", called(p))) } else { Did::Cant(format!("{} didn't open.", called(p))) }
}
/// "Send this to Anna", "move these to Taxes": the files selected in the window you're in (picked.rs).
/// Empty: nothing is, or that's not what was said. Never from the phone or in an automation.
pub fn picked(s: &Step) -> Vec<PathBuf> {
    // what the job before it made (toolbox.rs)
    let own = s.slot(PATHS);
    if !own.is_empty() { return own.lines().map(PathBuf::from).filter(|p| p.exists()).collect() }
    if super::voice::for_phone() || !points(s) { return Vec::new() }
    let v = crate::picked::selected(super::screen::front().map(|f| f.hwnd)).unwrap_or_default();
    // ("send these photos": with a PDF among them, that isn't what's meant)
    let k = s.slot("kind").trim_end_matches('s').to_string();
    let fits = |p: &PathBuf| is_kind(&k, &p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()) != Some(false);
    if k.is_empty() || v.iter().all(fits) { v } else { Vec::new() }
}
/// The exact files a step is about, set by code. (A model's `key=value` can't have a "=" in its key.)
pub const PATHS: &str = "=paths";
pub fn as_paths(v: &[PathBuf]) -> String {
    v.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n")
}
const POINTS: &[&str] = &["this", "these", "those", "selected", "highlighted"];
fn points(s: &Step) -> bool {
    let name = plain(s.slot("name"));
    let said = plain(&s.said);
    s.slot("folder").is_empty() && s.slot("when").is_empty()
        && name.split(' ').all(|w| POINTS.contains(&w) || ["", "it", "that", "them", "the", "file", "files"].contains(&w) || is_kind(w, "exe") == Some(false))
        && (said.split(' ').chain(name.split(' ')).any(|w| POINTS.contains(&w)))
        // ("move the pdf to this folder" points at the folder)
        && ![" this folder", " this week", " this month", " this year"].iter().any(|x| said.contains(x))
}
fn names_nothing(s: &Step) -> bool {
    s.slot("name").is_empty() && s.slot("kind").is_empty() && s.slot("when").is_empty() || ["it", "that", "this"].contains(&plain(s.slot("name")).as_str())
}
/// Which one to open: a button for each of the first four.
fn which(v: Vec<PathBuf>) -> Did {
    Did::Choose("Which one should I open?".into(), v.into_iter().take(4).map(|p| (called(&p), Box::new(move || show(&p)) as Act)).collect())
}

/// The one file you mean, and then `f` with it. Several fit: he asks which.
pub fn one(s: &Step, q: &str, f: std::sync::Arc<dyn Fn(PathBuf) -> Did + Send + Sync>) -> Did {
    let go = |p: PathBuf| {
        note(&p);
        f(p)
    };
    match &picked(s)[..] {
        [] => {}
        [p] => return go(p.clone()),
        v => return Did::Cant(format!("You've selected {} files, and I do that with one at a time.", v.len())),
    }
    if let (true, Some(p)) = (names_nothing(s), last()) {
        return go(p);
    }
    let mut v = match look(s) {
        Ok(v) => v,
        Err(e) => return Did::Cant(e),
    };
    let found: Vec<PathBuf> = if v.is_empty() {
        super::agent::about(format!("{} {}", s.slot("name"), s.slot("kind")).trim(), "")
    } else {
        if let Some(o) = first(s.slot("when")) {
            sort(&mut v, o);
            v.truncate(1);
        } else if s.slot("name").is_empty() && kind(s.slot("kind")) != Kind::Word {
            v.truncate(1);
        }
        v.into_iter().map(|h| h.path).collect()
    };
    match found.as_slice() {
        [] => Did::Cant(format!("I couldn't find {}.", words_for(s))),
        [p] => go(p.clone()),
        _ => Did::Choose(q.into(), found.into_iter().take(4).map(|p| { let f = f.clone(); (called(&p), Box::new(move || { note(&p); f(p) }) as Act) }).collect()),
    }
}

/// More than one of them: "the photos from the trip", "all my invoices", "everything in taxes".
pub fn plural(s: &Step) -> bool {
    let k = plain(s.slot("kind"));
    let said = format!(" {} ", plain(&s.said));
    k.ends_with('s') && !k.ends_with("ss") || [" all ", " every ", " everything ", " files "].iter().any(|w| said.contains(w)) && first(s.slot("when")).is_none()
}
/// "My last three screenshots": that many of them, newest first unless you said otherwise.
pub fn several(s: &Step, n: usize) -> Result<Vec<PathBuf>, String> {
    let mut v = look(s)?;
    v.retain(|h| h.bytes.is_some());
    if let Some(f) = first(s.slot("when")) {
        sort(&mut v, f);
    }
    v.truncate(n);
    if v.is_empty() { Err(format!("I couldn't find {}.", words_for(s))) } else { Ok(v.into_iter().map(|h| h.path).collect()) }
}

fn bytes_of(p: &Path) -> u64 {
    let mut n = std::fs::metadata(p).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0);
    if p.is_dir() {
        doer::walk(p, 12, &mut |_, md| n += if md.is_file() { md.len() } else { 0 });
    }
    n
}

/// How big these are: each of them, and together.
pub fn sizes(v: &[PathBuf]) -> Did {
    if let [p] = v {
        note(p);
        return Did::Done(format!("{} is {}.", called(p), doer::size_text(bytes_of(p))));
    }
    let all: Vec<u64> = v.iter().map(|p| bytes_of(p)).collect();
    let l = v.iter().zip(&all).take(5).map(|(p, n)| format!("{}: {}", called(p), doer::size_text(*n))).collect::<Vec<_>>().join("\n");
    let more = if v.len() > 5 { format!("\n… and {} more", v.len() - 5) } else { String::new() };
    Did::Done(format!("Those {} are {} together.\n{l}{more}", v.len(), doer::size_text(all.iter().sum())))
}

pub fn ask(s: &Step) -> Did {
    let q = plain(s.slot("ask"));
    let (name, place) = (s.slot("name"), s.slot("folder"));
    let sized = ["how big", "what size", "how large", "how much", "size", "how heavy"].iter().any(|x| q.contains(x));
    let whole_folder = name.is_empty() && !place.is_empty() && s.slot("kind").is_empty() && s.slot("when").is_empty();
    // "how big are these": the ones you've selected, not the last file he worked on
    let v = if sized { picked(s) } else { Vec::new() };
    if !v.is_empty() { return sizes(&v) }
    if sized && whole_folder {
        let Some(d) = folder(place) else { return no_folder(place) };
        note(&d);
        return Did::Done(format!("{} is {}.", called(&d), doer::size_text(bytes_of(&d))));
    }
    if q.contains("longest") {
        return Did::Model;
    }
    let mut v = match look(s) {
        Ok(v) => v,
        Err(e) => return Did::Cant(e),
    };
    if q.contains("how many") || q.contains("count") || q.contains("number of") {
        if kind(s.slot("kind")) != Kind::Folder {
            v.retain(|h| h.bytes.is_some());
        }
        let what = format!(
            "{}{}{}{}",
            if s.slot("kind").is_empty() { "files" } else { s.slot("kind") },
            if name.is_empty() { String::new() } else { format!(" with “{name}” in the name") },
            if s.slot("when").is_empty() { String::new() } else { format!(" from {}", s.slot("when")) },
            if place.is_empty() { " in your folders".into() } else { format!(" in {place}") }
        );
        let there = |n: usize| format!("There {} {n} {what}", if n == 1 { "is" } else { "are" });
        let (top, n) = (v.iter().filter(|h| h.top).count(), v.len());
        return Did::Done(if place.is_empty() || top == n { format!("{}.", there(n)) } else { format!("{}, and {n} with the folders inside it.", there(top)) });
    }
    let Some(h) = v.first().cloned() else { return Did::Cant(format!("I couldn't find {}.", words_for(s))) };
    if sized {
        note(&h.path);
        return Did::Done(format!("{} is {}.", called(&h.path), doer::size_text(bytes_of(&h.path))));
    }
    if q.starts_with("when") || q.starts_with("what day") {
        note(&h.path);
        return Did::Done(format!("{} was last changed {}.", called(&h.path), doer::ago(h.changed)));
    }
    if q.starts_with("where") {
        note(&h.path);
        return Did::Done(format!("{} is in {}.", called(&h.path), h.path.parent().map(called).unwrap_or_default()));
    }
    if let Some(f) = first(&q) {
        sort(&mut v, f);
        let h = &v[0];
        note(&h.path);
        let tail = if matches!(f, First::Biggest | First::Smallest) { doer::size_text(h.bytes.unwrap_or(0)) } else { doer::ago(h.changed) };
        return Did::Done(format!("{} ({tail}).", called(&h.path)));
    }
    // "what's in my downloads", "which files did I save yesterday"
    let l: Vec<&Hit> = v.iter().filter(|h| h.top).collect();
    if l.is_empty() {
        return Did::Done("There are only folders in it.".into());
    }
    let names = l.iter().take(4).map(|h| called(&h.path)).collect::<Vec<_>>().join(", ");
    Did::Done(if l.len() > 4 { format!("{} of them. The newest: {names}.", l.len()) } else { format!("{names}.") })
}

/// doer.rs's file tool: it checks the paths first and never writes over anything.
fn job(verb: &str, from: &Path, to: &str) -> Result<PathBuf, String> {
    let out = doer::files(&if to.is_empty() { format!("{verb} {}", from.display()) } else { format!("{verb} {} > {to}", from.display()) });
    if out.starts_with("Made the folder") {
        return Ok(from.to_path_buf());
    }
    match out.split_once(" it: ") {
        Some((v, p)) if ["Moved", "Copied", "Renamed"].contains(&v) => Ok(PathBuf::from(p.trim())),
        _ => match out.strip_prefix("Not done: ").and_then(|o| o.strip_suffix(" already exists.")) {
            Some(p) => Err(format!("There's a {} there already, so I left it.", called(Path::new(p)))),
            None => Err(out),
        },
    }
}
/// A name as it's written: "report dot pdf" → "report.pdf". Err: it can't be one.
pub fn file_name(n: &str) -> Result<String, String> {
    let n = n.trim().trim_matches(['"', '“', '”', '.', ',', ' ']).replace(" dot ", ".").replace(" underscore ", "_").replace(" dash ", "-");
    if n.is_empty() || n.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || n.contains("..") { Err(format!("I can't call it “{n}”.")) } else { Ok(n) }
}
/// Where "save it as … on the desktop" puts it.
pub fn place_for(name: &str) -> Option<PathBuf> {
    folder(if name.is_empty() { "documents" } else { name })
}
fn undo_as(list: Vec<(PathBuf, Option<PathBuf>)>, label: &str, what: &str) {
    control::remember_undo(control::Cmd::PutBack { list, label: label.to_string() }, what);
}

pub fn new_folder(s: &Step) -> Did {
    let name = match file_name(s.slot("name")) {
        Ok(n) => n,
        Err(e) => return Did::Cant(e),
    };
    let place = s.slot("folder");
    let Some(d) = folder(if place.is_empty() { "desktop" } else { place }) else { return no_folder(place) };
    let p = d.join(&name);
    if p.exists() {
        note(&p);
        return Did::Done(format!("There's a {name} in {} already.", called(&d)));
    }
    match job("mkdir", &p, "") {
        Ok(_) => {
            note(&p);
            new_names();
            undo_as(vec![(p, None)], &name, "the new folder");
            Did::Done(format!("Made {name} in {}.", called(&d)))
        }
        Err(e) => Did::Cant(e),
    }
}

enum Chosen {
    These(Vec<PathBuf>),
    OneOf(Vec<PathBuf>),
    No(Did),
}
/// The files an order is about: one, the newest, or all of them.
fn chosen(s: &Step) -> Chosen {
    let v = picked(s);
    if !v.is_empty() { return Chosen::These(v) }
    if names_nothing(s) && s.slot("folder").is_empty() {
        return last().map_or(Chosen::No(Did::Model), |p| Chosen::These(vec![p]));
    }
    let mut v = match look(s) {
        Ok(v) => v,
        Err(e) => return Chosen::No(Did::Cant(e)),
    };
    let many = [" all ", " every ", " everything "].iter().any(|w| format!(" {} ", plain(&s.said)).contains(w)) || s.slot("name").is_empty() && plain(s.slot("kind")).ends_with('s');
    if let Some(f) = first(s.slot("when")) {
        sort(&mut v, f);
        v.truncate(1);
    } else if many && !s.slot("folder").is_empty() && v.iter().any(|h| h.top) {
        v.retain(|h| h.top); // "all the pictures in downloads": the ones you see there
    }
    if v.is_empty() {
        return Chosen::No(Did::Cant(format!("I couldn't find {}.", words_for(s))));
    }
    if many && v.len() > 300 {
        return Chosen::No(Did::Cant(format!("That's {} files. Tell me more exactly which ones.", v.len())));
    }
    let one = many || v.len() == 1;
    let v = v.into_iter().map(|h| h.path).collect();
    if one { Chosen::These(v) } else { Chosen::OneOf(v) }
}
/// Do `f` to what was meant: asks which when several fit, and first when it's many at once.
fn with(s: &Step, verb: &str, always_ask: bool, f: impl Fn(Vec<PathBuf>) -> Did + Clone + Send + 'static) -> Did {
    match chosen(s) {
        Chosen::These(v) if always_ask || v.len() > 1 => {
            let what = if v.len() == 1 { called(&v[0]) } else { format!("{} files ({}…)", v.len(), v.iter().take(2).map(|p| called(p)).collect::<Vec<_>>().join(", ")) };
            yes_or_no(&format!("{verb} {what}?"), move || f(v))
        }
        Chosen::These(v) => f(v),
        Chosen::OneOf(v) => Did::Choose(
            format!("{verb} which one?"),
            v.into_iter()
                .take(4)
                .map(|p| {
                    let f = f.clone();
                    (called(&p), Box::new(move || f(vec![p])) as Act)
                })
                .collect(),
        ),
        Chosen::No(d) => d,
    }
}

pub fn rename(s: &Step) -> Did {
    let new = match file_name(s.slot("new")) {
        Ok(n) => n,
        Err(e) => return Did::Cant(e),
    };
    with(s, "Rename", false, move |v| {
        let [p] = v.as_slice() else { return Did::Cant("I can only give a new name to one at a time.".into()) };
        // it stays the kind of file it is
        let ext = p.extension().filter(|_| p.is_file()).map(|e| e.to_string_lossy().to_string());
        let to = match &ext {
            Some(e) if !new.to_lowercase().ends_with(&format!(".{}", e.to_lowercase())) => format!("{new}.{e}"),
            _ => new.clone(),
        };
        match job("rename", p, &to) {
            Ok(now) => {
                note(&now);
                let said = format!("{} is now called {}.", called(p), called(&now));
                undo_as(vec![(now, Some(p.clone()))], &called(p), "the new name");
                Did::Done(said)
            }
            Err(e) => Did::Cant(e),
        }
    })
}

/// Put these in that folder.
fn put(v: Vec<PathBuf>, d: &Path, copy: bool) -> Did {
    let (mut done, mut bad): (Vec<(PathBuf, Option<PathBuf>)>, Option<String>) = (Vec::new(), None);
    for p in &v {
        if p.parent() == Some(d) && !copy {
            bad = Some(format!("{} is in {} already.", called(p), called(d)));
            continue;
        }
        match job(if copy { "copy" } else { "move" }, p, &d.to_string_lossy()) {
            Ok(now) => {
                note(&now);
                done.push((now, (!copy).then(|| p.clone())));
            }
            Err(e) => bad = Some(e),
        }
    }
    let n = done.len();
    if n == 0 {
        return Did::Cant(bad.unwrap_or_else(|| "There was nothing to do.".into()));
    }
    let what = if v.len() == 1 { called(&v[0]) } else { format!("{n} files") };
    undo_as(done, &what, if copy { "the copy" } else { "the move" });
    let said = format!("{} {what} to {}.", if copy { "Copied" } else { "Moved" }, called(d));
    Did::Done(match bad {
        Some(b) => format!("{said} {} stayed: {b}", v.len() - n),
        None => said,
    })
}
pub fn carry(s: &Step, copy: bool) -> Did {
    let to = s.slot("to");
    let verb = if copy { "Copy" } else { "Move" };
    if let Some(d) = folder(to) {
        return with(s, verb, false, move |v| put(v, &d, copy));
    }
    // it isn't there yet: on the desktop, if you want
    let (Ok(name), Some(desk)) = (file_name(to), folder("desktop")) else { return no_folder(to) };
    let s = s.clone();
    yes_or_no(&format!("There's no folder called {name}. Make it on the desktop?"), move || {
        let d = desk.join(&name);
        match job("mkdir", &d, "") {
            Ok(_) => with(&s, verb, false, move |v| put(v, &d, copy)),
            Err(e) => Did::Cant(e),
        }
    })
}

pub fn trash(s: &Step) -> Did {
    with(s, "Throw away", true, |v| {
        let l: Vec<String> = v.iter().filter(|p| !doer::protected(p)).map(|p| p.to_string_lossy().to_string()).collect();
        match crate::trash::recycle(&l) {
            Ok(1) => Did::Done(format!("{} is in the Recycle Bin.", called(&v[0]))),
            Ok(n) => Did::Done(format!("{n} files are in the Recycle Bin.")),
            Err(e) => Did::Cant(format!("{e}.")),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_points_at_a_file() {
        let s = |said: &str, slots: &[(&str, &str)]| Step { said: said.into(), intent: "share".into(), slots: slots.iter().map(|x| (x.0.into(), x.1.into())).collect(), sure: 1.0 };
        for (t, l) in [("send this to anna", vec![]), ("email this to anna", vec![("name", "this")]), ("send these photos to mum", vec![("kind", "photos")]), ("move the selected files to taxes", vec![("name", "selected files")]), ("print this pdf", vec![("name", "it"), ("kind", "pdf")])] { assert!(points(&s(t, &l)), "{t}") }
        for (t, l) in [("send it to anna", vec![("name", "it")]), ("send the budget to anna, this is urgent", vec![("name", "budget")]), ("move the report to this folder", vec![]), ("send the photos from this week to anna", vec![("kind", "photos")]), ("send this week's report", vec![("when", "this week")])] { assert!(!points(&s(t, &l)), "{t}") }
    }

    fn step(intent: &str, slots: &[(&str, &str)]) -> Step {
        Step { said: String::new(), intent: intent.into(), slots: slots.iter().map(|s| (s.0.to_string(), s.1.to_string())).collect(), sure: 1.0 }
    }

    #[test]
    fn kinds_and_times() {
        assert_eq!(kind("pdfs"), Kind::Ext(PDF));
        assert_eq!(kind("excel files"), Kind::Ext(SHEET));
        assert_eq!(kind("photos"), Kind::Ext(IMAGE));
        assert_eq!(kind("files"), Kind::Any);
        assert_eq!(kind("payslips"), Kind::Word);
        assert_eq!(kind("folder"), Kind::Folder);
        assert_eq!(first("most recent"), Some(First::Newest));
        assert_eq!((first("last week"), first("last"), first("largest")), (None, Some(First::Newest), Some(First::Biggest)));
        assert_eq!((day_number(1970, 1, 1), day_number(2000, 3, 1)), (0, 11_017));
        for w in ["yesterday", "yesterday's", "last week", "this month", "march", "last year", "2019", "monday", "from today"] {
            let (a, b) = span(w).unwrap_or_else(|| panic!("{w}"));
            assert!(a < b && a < SystemTime::now(), "{w}");
        }
        assert_eq!(span("christmas"), None);
        assert_eq!(file_name("report dot pdf").as_deref(), Ok("report.pdf"));
        assert!(file_name("a/b").is_err() && file_name("..").is_err());
    }

    #[test]
    fn times_people_say() {
        let hour = Duration::from_secs(3600);
        let now = SystemTime::now();
        for w in ["2 days ago", "an hour ago", "a few minutes ago", "last weekend", "the last 2 days", "past few hours", "last 24 hours", "2 months ago", "a year ago", "last evening", "yesterday morning", "sept", "a week ago", "last three weeks"] {
            let (a, b) = span(w).unwrap_or_else(|| panic!("{w}"));
            assert!(a < b && a < now, "{w}");
            assert_eq!(first(w), None, "{w}");
        }
        let long = |w: &str| { let (a, b) = span(w).unwrap(); b.duration_since(a).unwrap() };
        assert!(long("2 days ago") <= hour * 25 && long("last weekend") <= hour * 49 && long("2 months ago") >= hour * 24 * 28);
        assert!(span("2 days ago").unwrap().1 < now && span("the last 2 days").unwrap().1 > now && span("last weekend").unwrap().1 <= now);
        for w in ["recent", "recently", "latest", "last", "the last 2"] {
            assert_eq!(first(w), Some(First::Newest), "{w}");
            assert_eq!(span(w), None, "{w}");
        }
    }

    #[test]
    fn one_file_or_all_of_them() {
        for k in ["photos", "pdfs", "screenshots"] {
            assert!(plural(&step("share", &[("kind", k)])), "{k}");
        }
        for s in [&[("kind", "pdf")][..], &[("name", "invoice")], &[("name", "business"), ("kind", "doc")]] {
            assert!(!plural(&step("share", s)), "{s:?}");
        }
    }

    /// In a folder of its own on the desktop, gone again after: real moves, names and undo.
    #[test]
    fn jobs_for_real() {
        let _turn = one_at_a_time();
        let Some(desk) = folder("desktop") else { return };
        let name = format!("deskbudtest{}", std::process::id());
        let d = desk.join(&name);
        std::fs::create_dir_all(d.join("zzinner")).unwrap();
        struct Gone(PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _gone = Gone(d.clone());
        std::fs::write(d.join("zzdraft.txt"), "hello").unwrap();
        std::fs::write(d.join("zzbig.pdf"), vec![0u8; 5000]).unwrap();
        let done = |x: Did| match x {
            Did::Done(t) => t,
            Did::Cant(t) => panic!("couldn't: {t}"),
            _ => panic!("asked"),
        };
        let at = ("folder", name.as_str());
        assert!(done(ask(&step("file_ask", &[("ask", "how many"), ("kind", "files"), at]))).starts_with("There are 2 files"));
        assert!(done(ask(&step("file_ask", &[("ask", "biggest"), ("kind", "file"), at]))).starts_with("zzbig.pdf (4 KB"));
        assert!(done(rename(&step("file_rename", &[("name", "zzdraft"), at, ("new", "zz final report")]))).contains("zz final report.txt"));
        assert!(d.join("zz final report.txt").exists());
        // "…and move it to zzinner"
        assert!(done(carry(&step("file_move", &[("to", "zzinner")]), false)).contains("zzinner"));
        assert!(d.join("zzinner").join("zz final report.txt").exists());
        assert!(control::Cmd::Undo.run().contains("the move") && d.join("zz final report.txt").exists());
        // a name that's taken stays as it is
        std::fs::write(d.join("zzinner").join("zzbig.pdf"), "other").unwrap();
        assert!(matches!(put(vec![d.join("zzbig.pdf")], &d.join("zzinner"), false), Did::Cant(_)));
        assert_eq!(std::fs::read(d.join("zzinner").join("zzbig.pdf")).unwrap(), b"other");
        // throwing away never goes without a yes
        assert!(matches!(trash(&step("file_trash", &[("name", "zz final report"), at])), Did::Choose(..)));
        assert!(d.join("zz final report.txt").exists());
        assert!(matches!(rename(&step("file_rename", &[("name", "zznothinglikeit"), at, ("new", "x")])), Did::Cant(_)));
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("plain", |t| { let _ = plain(t); }),
            ("kind", |t| { let _ = kind(t); }),
            ("first", |t| { let _ = first(t); }),
            ("span", |t| { let _ = span(t); }),
            ("file_name", |t| { let _ = file_name(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
