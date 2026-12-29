//! Said, typed or sent from your phone, in one go: a file job on files you name ("merge the last two PDFs
//! in Downloads, under 2 MB"), a question about a spreadsheet ("what's the total by month in budget.xlsx"),
//! and the tools you plugged in (plugs.rs). The first two take no model, and only when every word is
//! known; anything else goes on to the rest of him.
use super::orders::Step;
use super::tasks::Did;
use super::{filejobs, mind, plugs};
use crate::filedo::{self, Want};
use crate::sheet;
use std::path::{Path, PathBuf};
use crate::sync::Mutex;
use std::time::{Duration, Instant};

/// The files a sentence names, and the sentence with "it" or "them" in their place.
#[derive(Debug, PartialEq)]
pub(super) struct Named {
    kind: String,
    name: String,
    folder: String,
    when: String,
    /// None: all of them
    count: Option<usize>,
    path: Option<PathBuf>,
    /// "merge a.pdf, b.pdf and c.pdf": the ones after the first
    also: Vec<PathBuf>,
    rest: String,
}
const NEW: &[&str] = &["last", "latest", "newest", "recent", "biggest", "largest", "smallest", "oldest"];
const STOP: &[&str] = &[
    "the", "my", "a", "an", "all", "these", "those", "this", "that", "in", "on", "of", "to", "into", "from", "and", "then", "please", "buddy", "hey", "merge", "join", "combine", "compress", "shrink", "split", "rotate", "turn", "convert", "make", "get", "take", "trim", "cut", "resize", "zip", "mute", "keep", "remove", "delete", "extract",
    "put", "just", "only", "is", "was", "what", "whats", "how", "much", "many", "total", "average", "for", "me", "with", "first", "one", "page", "pages", "each", "every", "both", "can", "could", "you", "sum", "count", "by", "per", "did", "i", "have", "are", "there", "it", "as", "under", "sound", "audio", "minute", "seconds", "size", "smaller", "save", "about", "at",
    "highest", "lowest", "does", "do", "we", "tell", "show", "list", "find", "which", "who", "s", "scale", "crop", "without", "or", "not", "play", "some", "open", "send", "move", "copy", "rename", "any", "no",
];
fn count_word(w: &str) -> Option<usize> {
    w.parse().ok().or_else(|| ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"].iter().position(|x| *x == w).map(|i| i + 1)).filter(|n| (1..=500).contains(n))
}

/// The files a sentence gives by path or by name with its ending, in quotes or not, and where they are in it.
fn full_names(text: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    let at = |s: &str| s.as_ptr() as usize - text.as_ptr() as usize;
    let mut v: Vec<&str> = Vec::new();
    for (i, part) in text.split(['"', '“', '”']).enumerate() {
        if i % 2 == 1 && Path::new(part).extension().is_some() { v.push(part); continue }
        v.extend(part.split_whitespace().map(|w| w.trim_matches(|c: char| ",?!:;()'".contains(c)).trim_end_matches('.')).filter(|w| {
            let p = Path::new(w);
            p.file_stem().is_some_and(|s| !s.is_empty()) && p.extension().is_some_and(|e| filedo::kind(p) != filedo::Kind::Other || sheet::KINDS.contains(&e.to_string_lossy().to_lowercase().as_str())) && w.contains('.') && !w.starts_with("http")
        }));
    }
    v.into_iter().map(|w| (at(w)..at(w) + w.len(), w)).collect()
}
/// "a.pdf, b.pdf and c.pdf", one after the other and nothing else between them. ("convert a.docx to b.pdf"
/// and "compress a.pdf and email b.pdf" aren't a list.)
fn listed(text: &str) -> Option<Named> {
    let v = full_names(text);
    if v.len() < 2 { return None }
    for w in v.windows(2) {
        let between = text[w[0].0.end..w[1].0.start].replace(['"', '“', '”'], " ").to_lowercase();
        if !between.contains([',', '&', '+']) && !between.contains("and") && !between.contains("with") { return None }
        if !between.replace([',', '&', '+'], " ").split_whitespace().all(|x| ["and", "with", "the", "my"].contains(&x)) { return None }
    }
    let rest = format!("{}them{}", &text[..v[0].0.start], &text[v[v.len() - 1].0.end..]).replace(['"', '“', '”'], "");
    let mut paths = v.iter().map(|x| PathBuf::from(x.1));
    let p = paths.next()?;
    Some(Named { kind: p.extension()?.to_string_lossy().to_string(), name: p.file_stem()?.to_string_lossy().to_string(), folder: String::new(), when: String::new(), count: Some(v.len()), path: Some(p), also: paths.collect(), rest })
}

pub(super) fn named(text: &str) -> Option<Named> {
    if let Some(n) = listed(text) { return Some(n) }
    let quoted = text.split(['"', '“', '”']).nth(1).filter(|q| Path::new(q).extension().is_some()).map(str::to_string);
    if let Some(q) = quoted.or_else(|| full_names(text).first().map(|x| x.1.to_string())) {
        let rest = text.replace(['"', '“', '”'], "").replacen(&q, "it", 1);
        // (a second one that isn't in a list with it: more than this reads)
        if rest.split_whitespace().any(|w| w.contains('.') && filedo::kind(Path::new(w.trim_matches(','))) != filedo::Kind::Other) { return None }
        let p = PathBuf::from(&q);
        let stem = p.file_stem()?.to_string_lossy().to_string();
        return Some(Named { kind: p.extension()?.to_string_lossy().to_string(), name: stem, folder: String::new(), when: String::new(), count: Some(1), path: Some(p), also: Vec::new(), rest });
    }
    let w: Vec<&str> = text.split_whitespace().collect();
    let l: Vec<String> = w.iter().map(|x| x.to_lowercase().replace(['\'', '’'], "").trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect();
    // the kind: "PDFs", "photo". What it should become ("into one pdf") isn't one
    // ("the last 4 scans": what scanners call their files, PDFs or pictures)
    // ("zip the last 3 photos": what to do, not what kind)
    let i = (0..l.len()).find(|&i| !(l[i] == "zip" && (i == 0 || ["and", "please", "you", "then"].contains(&l[i - 1].as_str()))) && (filejobs::is_kind(&l[i], "exe") == Some(false) || ["scan", "scans"].contains(&l[i].as_str())) && !(i > 0 && ["to", "into", "as", "one", "single", "a"].contains(&l[i - 1].as_str()))
        // ("the audio from the last video" is about the video)
        && !(["audio", "music"].contains(&l[i].as_str()) && l.get(i + 1).is_some_and(|x| ["from", "of", "out"].contains(&x.as_str()))))?;
    let many = l[i].ends_with('s');
    let (mut a, mut when, mut count, mut name) = (i, String::new(), None, Vec::new());
    while a > 0 {
        let x = l[a - 1].as_str();
        if NEW.contains(&x) { when = if x == "recent" || x == "last" { "latest".into() } else { x.into() } } else if x == "most" && when == "latest" {} else if let (Some(n), true) = (count_word(x), name.is_empty()) { count = Some(n) } else if x == "all" { count = None; when.clear(); a -= 1; break } else if when.is_empty() && count.is_none() && !STOP.contains(&x) && !x.is_empty() && name.len() < 4 { name.insert(0, x) } else { break }
        a -= 1;
    }
    let mut e = i + 1;
    let mut folder = String::new();
    // "called march report"
    if e < l.len() && ["called", "named"].contains(&l[e].as_str()) {
        let mut k = e + 1;
        while k < l.len() && !STOP.contains(&l[k].as_str()) && name.len() < 6 { name.push(&l[k]); k += 1; if w[k - 1].ends_with(',') { break } }
        e = k;
    }
    if e + 1 < l.len() && ["in", "from", "on"].contains(&l[e].as_str()) && !w[e - 1].ends_with(',') {
        let mut k = e + 1;
        while k < l.len() && ["my", "the"].contains(&l[k].as_str()) { k += 1 }
        // the longest run of words that is a folder of yours
        let most = (k..l.len()).take(4).take_while(|&j| j == k || !w[j - 1].ends_with([',', ':'])).count();
        if let Some(n) = (1..=most).rev().find(|n| filejobs::is_folder(&l[k..k + n].join(" "))) {
            folder = l[k..k + n].join(" ");
            e = k + n;
            if l.get(e).is_some_and(|x| x == "folder") { e += 1 }
        }
    }
    // "these PDFs" and "a PDF" name nothing
    if when.is_empty() && name.is_empty() && folder.is_empty() { return None }
    let all = many && count.is_none();
    if all && folder.is_empty() && name.is_empty() { return None }
    let it = if all || count.is_some_and(|c| c > 1) { "them" } else { "it" };
    let mut start = a;
    while start > 0 && ["the", "my", "all"].contains(&l[start - 1].as_str()) { start -= 1 }
    let comma = if w[e - 1].ends_with(',') { "," } else { "" };
    let rest = [w[..start].join(" "), format!("{it}{comma}"), w[e..].join(" ")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    // ("a voice recording" isn't called voice)
    let voice = name == ["voice"] && l[i].starts_with("recording");
    if voice { name.clear() }
    Some(Named { kind: if voice { l[i].replace("recording", "audio") } else { l[i].clone() }, name: name.join(" "), folder, when, count: if all { None } else { Some(count.unwrap_or(1)) }, path: None, also: Vec::new(), rest })
}

pub(super) fn files(n: &Named) -> Result<Vec<PathBuf>, String> {
    if !n.also.is_empty() {
        let mut v: Vec<PathBuf> = Vec::new();
        for p in n.path.iter().chain(&n.also) {
            let part = |x: Option<&std::ffi::OsStr>| x.map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            let one = Named { kind: part(p.extension()), name: part(p.file_stem()), folder: String::new(), when: String::new(), count: Some(1), path: Some(p.clone()), also: Vec::new(), rest: String::new() };
            for f in files(&one)? { if !v.contains(&f) { v.push(f) } }
        }
        return Ok(v);
    }
    if let Some(p) = n.path.as_ref().filter(|p| p.is_absolute()) {
        return if p.is_file() { Ok(vec![p.clone()]) } else { Err(format!("I can't find “{}”.", p.display())) };
    }
    let slots = [("kind", if n.path.is_some() { "" } else { &n.kind }), ("name", &n.name), ("folder", &n.folder), ("when", &n.when)];
    let s = Step { said: String::new(), intent: "file".into(), slots: slots.into_iter().filter(|x| !x.1.is_empty()).map(|x| (x.0.to_string(), x.1.to_string())).collect(), sure: 1.0 };
    let mut v = filejobs::several(&s, 2000)?;
    if n.path.is_some() { v.retain(|p| p.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(&n.kind))) }
    if v.is_empty() { return Err(format!("I can't find “{}.{}”.", n.name, n.kind)) }
    if let Some(c) = n.count {
        if v.len() < c { return Err(format!("I only found {} of those.", v.len())) }
        v.truncate(c);
    }
    Ok(v)
}

fn called(p: &str) -> String {
    Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}
/// The job itself, to its end: what to say, and the files it made.
fn work(from: &[String], w: &Want) -> (Did, Vec<PathBuf>) {
    let (d, made, _) = work_all(from, w);
    (d, made)
}
/// …and whether every file came out as you wanted it.
fn work_all(from: &[String], w: &Want) -> (Did, Vec<PathBuf>, bool) {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| filedo::run(from, w))).unwrap_or_else(|_| Err("Something in that file tripped me up".into()));
    let made = r.as_ref().map(|o| o.files.iter().map(PathBuf::from).collect()).unwrap_or_default();
    let well = r.as_ref().is_ok_and(|o| o.met && o.failed.is_empty());
    let d = match r {
        Err(e) if e == filedo::STOPPED => Did::Cant("Stopped. Nothing was changed.".into()),
        Err(e) => Did::Cant(match e.strip_prefix("need:") { Some(t) => format!("I need {t} for that, a free tool. Drop the file on me and I'll offer to install it."), None => format!("{e}.") }),
        Ok(o) if o.files.is_empty() => Did::Done(format!("{}.", o.notes.join(". "))),
        Ok(o) => {
            if let Some(f) = o.folder.as_ref().or(o.files.first()) { filejobs::note(Path::new(f)) }
            let what = match (&o.folder, o.files.len()) { (Some(d), n) => format!("{n} files in “{}”", called(d)), (None, 1) => format!("“{}”", called(&o.files[0])), (None, n) => format!("{n} files") };
            let of = if from.len() == 1 { format!(" from “{}”", called(&from[0])) } else { String::new() };
            let size = if (o.bytes as f64) < o.was as f64 * 0.97 { format!("{} (was {})", filedo::size(o.bytes), filedo::size(o.was)) } else { filedo::size(o.bytes) };
            let more = o.notes.iter().chain(o.failed.iter().take(3)).map(|n| format!(" {}.", n.trim_end_matches('.'))).collect::<String>();
            Did::Done(format!("{}{what}{of}, {size}, next to the original.{more}", if o.met { "Done: " } else { "" }))
        }
    };
    (d, made, well)
}
/// Done in the background; a long one says so and tells you when it's ready.
fn job(paths: Vec<PathBuf>, w: Want, phone: bool, send: bool) -> Did {
    let from: Vec<String> = paths.iter().map(|p| p.to_string_lossy().to_string()).collect();
    let (tx, rx) = std::sync::mpsc::channel();
    let late = std::sync::Arc::new(Mutex::new(false));
    let l = late.clone();
    std::thread::spawn(move || {
        let _awake = crate::win::KeepAwake::new();
        let (d, made) = work(&from, &w);
        if send && phone { for f in made.iter().take(10) { super::agent::send_path(f) } }
        // whoever still waits gets it; else he tells you himself
        let l = l.lock().unwrap();
        if !*l { let _ = tx.send(d); return }
        drop(l);
        if let Did::Done(t) | Did::Cant(t) = d { if phone { super::agent::tell(&t) } else { super::voice::finished(&t) } }
    });
    if let Ok(d) = rx.recv_timeout(Duration::from_secs(8)) { return d }
    let mut l = late.lock().unwrap();
    // (it came in the very last moment)
    if let Ok(d) = rx.try_recv() { return d }
    *l = true;
    Did::Done("On it. That takes a while: I'll tell you when it's done.".into())
}

// ------------------------------------------------------------------ spreadsheets

/// The one you asked about last, for "and by month?"
static SHEET: Mutex<Option<(Instant, PathBuf)>> = Mutex::new(None);

/// A spreadsheet was just dropped on him: "total by month", said next, is about that one.
pub fn holds(p: &Path) {
    *SHEET.lock().unwrap() = Some((Instant::now(), p.to_path_buf()));
}

pub fn answer_text(a: &sheet::Answer) -> String {
    let mut t = a.text.clone();
    let wide = a.heads.len() > 2;
    if a.rows.len() > 1 || wide {
        for r in a.rows.iter().take(10) {
            t += "\n";
            t += &if wide { r.iter().filter(|c| !c.is_empty()).cloned().collect::<Vec<_>>().join(" · ") } else { r.join(": ") };
        }
        if a.rows.len() > 10 { t += &format!("\n… and {} more", a.rows.len() - 10) }
    }
    format!("{t}\n({})", a.how)
}
/// A question about this file. `model`: Deskbud Mind may say what's meant when the words don't.
pub fn ask_table(p: &Path, q: &str, model: bool) -> Result<sheet::Answer, String> {
    let all = sheet::load(p)?;
    // the sheet you name, else the biggest; else the first one that knows the words
    let low = q.to_lowercase();
    let first = all.iter().position(|t| all.len() > 1 && t.sheet.len() > 2 && low.contains(&t.sheet.to_lowercase()));
    let q = first.map_or(q.to_string(), |i| low.replace(&all[i].sheet.to_lowercase(), ""));
    let mut why = String::new();
    for t in first.map_or(&all[..], |i| &all[i..=i]).iter().take(12) {
        match sheet::understand(&q, t, sheet::today()) {
            Ok(a) => { *SHEET.lock().unwrap() = Some((Instant::now(), p.to_path_buf())); return Ok(sheet::run(&a, t)) }
            Err(e) => if why.is_empty() { why = e }
        }
    }
    let t = &all[first.unwrap_or(0)];
    if model && why.is_empty() {
        if let Some(a) = sheet_want(&q, t).and_then(|v| sheet::from_model(&v, t)) { *SHEET.lock().unwrap() = Some((Instant::now(), p.to_path_buf())); return Ok(sheet::run(&a, t)) }
    }
    Err(why)
}
fn sheet_want(q: &str, t: &sheet::Table) -> Option<serde_json::Value> {
    use serde_json::json;
    let names: Vec<&str> = t.cols.iter().map(|c| c.name.as_str()).take(30).collect();
    let v = mind::form("Say how to answer a question about a table. do: sum, average, max, min, count or list; \"no\" if the table can't answer it. column: the numbers it's about. by: the column to group by, only if they want one result per something. where and is: keep only rows where that column has that value, using words from the question. top: only if they want the biggest few. Leave out what the question doesn't ask for.",
        &format!("{}\n\nQuestion: {q}", serde_json::to_string(&sheet::outline(std::slice::from_ref(t))[0]["columns"]).ok()? + "\nFirst rows: " + &sheet::outline(std::slice::from_ref(t))[0]["first_rows"].to_string().chars().take(900).collect::<String>()),
        json!({ "type": "object", "properties": { "do": { "enum": ["sum", "average", "max", "min", "count", "list", "no"] }, "column": { "enum": names }, "by": { "enum": names }, "where": { "enum": names }, "is": { "type": "string", "maxLength": 40 }, "top": { "type": "integer" } }, "required": ["do"], "additionalProperties": false }), 90)?;
    Some(v)
}

// ------------------------------------------------------------------ all of it

/// "Merge these", "make this small enough to email", "turn the selected photos into one PDF": the files
/// selected in the window you're in, and how they should end up. Err: said "selected", and nothing is.
pub fn these(text: &str) -> Option<Result<(Vec<String>, Want), String>> {
    let (text, sure) = pointed(text)?;
    // (only a file job on some kind of file: "close this" never gets as far as asking Explorer)
    use filedo::Kind::*;
    [Pdf, Picture, Video, Sound, Doc, Other].iter().any(|k| filedo::understand(&text, &[*k]).or_else(|| filedo::understand(&text, &[*k, *k])).is_some()).then_some(())?;
    let v = crate::picked::selected(super::screen::front().map(|f| f.hwnd)).unwrap_or_default();
    if v.is_empty() { return sure.then(|| Err("Nothing is selected. Select the files in File Explorer or on your desktop, then say it again.".into())) }
    let v: Vec<String> = v.iter().map(|p| p.to_string_lossy().to_string()).collect();
    let w = filedo::understand(&text, &filedo::kinds(&v))?;
    Some(Ok((v, w)))
}
/// The line without "selected", and whether it was said. None: it doesn't point at anything.
fn pointed(text: &str) -> Option<(String, bool)> {
    if text.len() > 300 { return None }
    let is = |w: &str, l: &[&str]| l.contains(&w.to_lowercase().trim_matches(|c: char| !c.is_alphanumeric()));
    const PICKED: &[&str] = &["selected", "highlighted"];
    let w: Vec<&str> = text.split_whitespace().collect();
    let sure = w.iter().any(|x| is(x, PICKED));
    if !sure && (!w.iter().any(|x| is(x, &["this", "these", "those"])) || named(text).is_some()) { return None }
    Some((w.into_iter().filter(|x| !is(x, PICKED)).collect::<Vec<_>>().join(" "), sure))
}
/// "How big are these?", with files or a folder selected: Mind isn't told what's selected, and read out how
/// the PC is doing instead. Nothing selected: Mind's turn, unless "selected" was said.
fn this_size(text: &str) -> Option<Did> {
    let (_, sure) = pointed(text)?;
    let kind = asks_size(text)?;
    let v = crate::picked::selected(super::screen::front().map(|f| f.hwnd)).unwrap_or_default();
    if v.is_empty() { return sure.then(|| Did::Cant("Nothing is selected. Select the files in File Explorer or on your desktop, then ask again.".into())) }
    // ("these photos", with a PDF among them: that isn't what's meant)
    let fits = |p: &PathBuf| match kind.as_str() {
        "" => true,
        "folder" => p.is_dir(),
        k => filejobs::is_kind(k, &p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()) != Some(false),
    };
    v.iter().all(fits).then(|| filejobs::sizes(&v))
}
/// Asks how big something is, and nothing else (every word has to be known). The kind of file it names, or "".
fn asks_size(text: &str) -> Option<String> {
    let p = super::callname::plain(text);
    if !["how big", "how large", "how heavy", "what size", "size of", "how much space"].iter().any(|x| p.contains(x)) { return None }
    const KNOWN: &[&str] = &["how", "big", "large", "heavy", "what", "whats", "s", "size", "sizes", "much", "space", "is", "are", "do", "does", "take", "takes", "up", "the", "of", "total", "together", "all", "in",
        "this", "these", "those", "selected", "highlighted", "file", "files", "tell", "me", "can", "could", "you", "please", "right", "now", "on", "disk"];
    let mut kind = String::new();
    for w in p.split(' ').filter(|w| !w.is_empty() && !KNOWN.contains(w)) {
        let one = w.trim_end_matches('s');
        if !kind.is_empty() || (one != "folder" && filejobs::is_kind(one, "exe") != Some(false)) { return None }
        kind = one.to_string();
    }
    Some(kind)
}
/// "How much is the total in this?", with a spreadsheet selected.
fn this_table(text: &str) -> Option<Did> {
    let (text, _) = pointed(text).filter(|p| asks_table(&p.0))?;
    let v = crate::picked::selected(super::screen::front().map(|f| f.hwnd))?;
    let [p] = &v[..] else { return None };
    p.extension().is_some_and(|e| sheet::KINDS.contains(&e.to_string_lossy().to_lowercase().as_str())).then(|| from_table(p, &text))
}
/// "Email this to Anna", "move these to Taxes", "print the selected files", with files selected: Mind isn't
/// told what's selected, and took "email this" for something to look up. Nothing selected: Mind's turn.
fn with_these(text: &str) -> Option<Did> {
    let s = this_step(text)?;
    if filejobs::picked(&s).is_empty() { return None }
    Some(super::tasks::run(&s))
}
fn this_step(text: &str) -> Option<Step> {
    step_with(text, &["this", "these", "those"], &["selected", "highlighted"])
}
/// `these`: the words that point at the files; `the`: the ones that do after "the".
fn step_with(text: &str, these: &[&str], the_words: &[&str]) -> Option<Step> {
    let all: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = all.iter().map(|w| super::callname::plain(w)).collect();
    let is = |i: usize, l: &[&str]| low.get(i).is_some_and(|w| l.contains(&w.as_str()));
    let mut i = 0;
    while is(i, &["please", "can", "could", "you", "just"]) { i += 1 }
    let verb = low.get(i)?.as_str();
    i += 1;
    let intent = match verb {
        "send" | "share" | "email" | "mail" => "share",
        "print" => "print",
        "move" | "put" => "file_move",
        "copy" => "file_copy",
        "delete" | "trash" | "remove" => "file_trash",
        "rename" => "file_rename",
        "open" => "open",
        _ => return None,
    };
    // "this", "these three photos", "the selected files"
    let the = is(i, &["the"]);
    if the { i += 1 }
    if !is(i, if the { the_words } else { these }) { return None }
    i += 1;
    while is(i, &["two", "three", "four", "five", "selected"]) { i += 1 }
    let mut kind = "";
    if is(i, &["file", "files", "one", "ones", "folder"]) { i += 1 } else if let Some(k) = low.get(i).filter(|k| filejobs::is_kind(k, "exe") == Some(false)) {
        kind = k;
        i += 1;
        // (the text, a slide or a sheet is something in a window, unless you say it's a file)
        if is(i, &["file", "files"]) { i += 1 } else if is(i - 1, &["text"]) || intent != "share" && is(i - 1, &["slide", "slides", "sheet", "sheets", "track", "clip"]) { return None }
    }
    let mut end = all.len();
    while end > i && is(end - 1, &["please", "now"]) { end -= 1 }
    // the rest, in your own spelling
    let words = |a: usize, b: usize| all[a..b].join(" ").trim_matches(|c: char| ",.!?".contains(c)).to_string();
    let mut slots: Vec<(String, String)> = vec![("name".into(), "this".into())];
    if !kind.is_empty() { slots.push(("kind".into(), kind.into())) }
    match intent {
        "share" => {
            let app = (i..end).rev().find(|&k| is(k, &["on", "via", "through", "by", "with"]) && end - k <= 3 && k + 1 < end);
            let to_end = app.unwrap_or(end);
            if i < to_end {
                if !is(i, &["to"]) || !(1..=5).contains(&(to_end - i - 1)) { return None }
                // ("to Documents" is a place, not a person; "my phone" is yours, even with a folder called Phone backup)
                let to = words(i + 1, to_end);
                if !super::people::is_you(&to) && filejobs::is_folder(&to) { return None }
                slots.push(("to".into(), to));
            }
            if let Some(k) = app { slots.push(("app".into(), words(k + 1, end))) } else if verb.ends_with("mail") { slots.push(("app".into(), "email".into())) }
        }
        "file_move" | "file_copy" | "file_rename" => {
            if !is(i, if intent == "file_rename" { &["to", "as"] } else { &["to", "into", "in", "onto", "on"] }) { return None }
            i += 1;
            if intent != "file_rename" { while is(i, &["the", "my"]) { i += 1 } }
            if i < end && is(end - 1, &["folder"]) && intent != "file_rename" && end - i > 1 { end -= 1 }
            if i >= end || end - i > 8 || is(i, &["my", "phone", "clipboard"]) || is(end - 1, &["clipboard", "phone", "screen"]) { return None }
            slots.push((if intent == "file_rename" { "new" } else { "to" }.into(), words(i, end)));
        }
        _ => if i < end { return None },
    }
    // ("move these to Taxes and email them to Anna" is more than one job: Mind's)
    if intent != "file_rename" && slots.iter().skip(1).any(|x| format!(" {} ", x.1.to_lowercase()).contains(" and ") || x.1.contains(',') || x.1.to_lowercase().contains(" then ")) && !slots.last().is_some_and(|x| filejobs::is_folder(&x.1)) { return None }
    if intent == "open" { slots[0].0 = "app".into() }
    Some(Step { said: text.into(), intent: intent.into(), slots, sure: 1.0 })
}
/// None: not one of these; the rest of him takes it.
pub fn hear(text: &str, phone: bool) -> Option<Did> {
    if text.len() > 400 { return None }
    let text = text.trim().trim_end_matches(['.', '!', '?']);
    if let Some(d) = super::forms::hear(text, phone).or_else(|| super::due::hear(text, phone)).or_else(|| chain(text, phone)).or_else(|| file_job(text, phone)).or_else(|| if phone { None } else { this_size(text).or_else(|| this_table(text)).or_else(|| with_these(text)) }).or_else(|| table(text)) { return Some(d) }
    // (a Mind that learned it picks the tool and fills it in along with everything else, in one line)
    if !mind::can("tools") && plugs::named(text) { return plugs::hear(text) }
    None
}

// ------------------------------------------------------------------ several jobs in one sentence

/// What to do with the files a job made, in order.
#[derive(Debug, Clone, PartialEq)]
enum Next {
    /// "email it to Anna", "move them to Taxes", "print it"
    With(Step),
    /// "delete the original"
    Originals,
}
/// "Merge the last two PDFs and email it to Anna", "turn these into one PDF, move it to Taxes and delete the
/// originals": the job, then the rest with what came out of it. Every word has to be known, or it's Mind's.
pub fn chain(text: &str, phone: bool) -> Option<Did> {
    if text.len() > 400 { return None }
    let text = text.trim().trim_end_matches(['.', '!', '?']);
    for (a, b) in breaks(text) {
        let Some(next) = nexts(&text[b..]) else { continue };
        let head = text[..a].trim();
        let (v, w) = match begins(head, phone) { None => continue, Some(Err(e)) => return Some(Did::Cant(e)), Some(Ok(x)) => x };
        if w.one && v.len() < 2 && filedo::kinds(&v)[0] == filedo::Kind::Pdf { return Some(Did::Cant("I only found one of those, so there's nothing to join.".into())) }
        if v.len() > 5 && named(head).is_some() {
            let q = format!("{} files: {}?", v.len(), filedo::tell(&w, v.len()));
            return Some(super::tasks::yes_or_no(&q, move || run_chain(v, w, next, phone)));
        }
        return Some(run_chain(v, w, next, phone));
    }
    None
}
/// Where one part may end and the next begin: (end, start).
fn breaks(text: &str) -> Vec<(usize, usize)> {
    let mut v: Vec<(usize, usize)> = [", ", " and ", " then "].iter().flat_map(|s| text.match_indices(s).map(|(i, m)| (i, i + m.len())).collect::<Vec<_>>()).collect();
    v.sort();
    v
}
/// The files the first part is about, and how they should end up.
fn begins(head: &str, phone: bool) -> Option<Result<(Vec<String>, Want), String>> {
    if !phone {
        if let Some(x) = filedo::heard(head) { return Some(Ok(x)) }
        if let Some(x) = these(head) { return Some(x) }
    }
    let n = named(head)?;
    let w = filedo::understand(&n.rest, &kinds_of(&n))?;
    Some(files(&n).map(|v| {
        let v: Vec<String> = v.iter().map(|p| p.to_string_lossy().to_string()).collect();
        let w = filedo::understand(&n.rest, &filedo::kinds(&v)).unwrap_or(w);
        (v, w)
    }))
}
fn nexts(text: &str) -> Option<Vec<Next>> {
    if text.len() > 400 { return None }
    let mut t = text.trim();
    while let Some(r) = ["and ", "then ", "also ", "after that ", "afterwards "].iter().find_map(|w| t.get(..w.len()).filter(|x| x.eq_ignore_ascii_case(w)).map(|_| &t[w.len()..])) { t = r.trim_start() }
    // (apart first: "rename it to Final and email it to Anna"; "Black and White" doesn't come apart)
    for (a, b) in breaks(t) {
        if let (Some(x), Some(mut rest)) = (next(&t[..a]), nexts(&t[b..])) { rest.insert(0, x); return Some(rest) }
    }
    next(t).map(|x| vec![x])
}
fn next(text: &str) -> Option<Next> {
    let p = super::callname::plain(text);
    let old = ["the original", "the originals", "the original file", "the original files", "the old one", "the old ones", "the old file", "the old files"];
    if ["delete ", "remove ", "trash ", "throw away "].iter().any(|v| p.strip_prefix(v).is_some_and(|r| old.contains(&r))) { return Some(Next::Originals) }
    const IT: &[&str] = &["it", "them", "that"];
    const RESULT: &[&str] = &["result", "results", "file", "files", "pdf", "pdfs", "zip", "copy", "copies"];
    // "…and send to Anna"
    let bare = ["send to ", "email to ", "mail to "].iter().find(|v| p.starts_with(**v)).and_then(|_| text.trim().split_once(' ')).map(|(v, r)| format!("{v} it {r}"));
    let s = step_with(bare.as_deref().unwrap_or(text), IT, RESULT)?;
    // ("compress the video and delete it": which one? Not a thing to guess)
    (s.intent != "file_trash").then_some(Next::With(s))
}
fn run_chain(from: Vec<String>, w: Want, next: Vec<Next>, phone: bool) -> Did {
    let (tx, rx) = std::sync::mpsc::channel();
    let late = std::sync::Arc::new(Mutex::new(false));
    let l = late.clone();
    let (from2, next2) = (from.clone(), next.clone());
    std::thread::spawn(move || {
        let _awake = crate::win::KeepAwake::new();
        let r = work_all(&from2, &w);
        let l = l.lock().unwrap();
        if !*l { let _ = tx.send(r); return }
        drop(l);
        // you're in the middle of something else by now: he asks before he opens a window
        let quiet = phone && matches!(&next2[..], [Next::With(s)] if super::people::to_me(s));
        match (job_done(from2, r, next2, phone, !quiet), phone) {
            (Did::Choose(q, v), false) => super::voice::put(&q, v, 120_000),
            (Did::Choose(q, _), true) => super::agent::tell(&format!("{} Ask me for the rest when you're ready.", q.split('\n').next().unwrap_or_default())),
            (Did::Done(t) | Did::Opened(t) | Did::Cant(t), true) => if !t.is_empty() { super::agent::tell(&t) },
            (Did::Done(t) | Did::Opened(t) | Did::Cant(t), false) => super::voice::finished(&t),
            _ => {}
        }
    });
    if let Ok(r) = rx.recv_timeout(Duration::from_secs(8)) { return job_done(from, r, next, phone, false) }
    let mut l = late.lock().unwrap();
    if let Ok(r) = rx.try_recv() { return job_done(from, r, next, phone, false) }
    *l = true;
    Did::Done("On it. That takes a while: I'll tell you when it's ready for the rest.".into())
}
/// The job is over: on with the rest, or a question first when it isn't quite what you wanted.
fn job_done(from: Vec<String>, r: (Did, Vec<PathBuf>, bool), next: Vec<Next>, phone: bool, ask: bool) -> Did {
    let (d, made, well) = r;
    let Did::Done(told) = d else { return d };
    let now = results(&from, made, &told);
    if well && !ask { return on_with(from, now, next, phone, Vec::new()) }
    let q = format!("{told}\n{}?", tell_next(&next));
    super::tasks::yes_or_no(&q, move || on_with(from, now, next, phone, Vec::new()))
}
/// What he made, and the ones that were fine already: "make these under 1 MB and email them" sends all three.
fn results(from: &[String], made: Vec<PathBuf>, told: &str) -> Vec<PathBuf> {
    if made.is_empty() { return from.iter().map(PathBuf::from).collect() }
    from.iter().filter(|f| told.contains(&format!("“{}” is already ", called(f)))).map(PathBuf::from).chain(made).collect()
}
fn tell_next(next: &[Next]) -> String {
    let one = |n: &Next| match n { Next::Originals => "delete the originals".to_string(), Next::With(s) => s.said.trim().to_string() };
    let t = next.iter().map(one).collect::<Vec<_>>().join(", then ");
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
/// One after the other. The first that doesn't work, or that you say no to, is the last.
fn on_with(from: Vec<String>, now: Vec<PathBuf>, mut next: Vec<Next>, phone: bool, mut said: Vec<String>) -> Did {
    if next.is_empty() { return Did::Done(said.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")) }
    let n = next.remove(0);
    let moved = matches!(&n, Next::With(s) if ["file_move", "file_rename"].contains(&s.intent.as_str())).then(|| now.iter().map(|p| print_of(p)).collect::<Vec<_>>());
    let step = |intent: &str, v: &[PathBuf]| Step { said: "delete the originals".into(), intent: intent.into(), slots: vec![(filejobs::PATHS.into(), filejobs::as_paths(v))], sure: 1.0 };
    let d = match &n {
        Next::Originals => {
            // (one that was fine as it was is a result, too)
            let v: Vec<PathBuf> = from.iter().map(PathBuf::from).filter(|p| p.exists() && !now.contains(p)).collect();
            if v.is_empty() { Did::Done(String::new()) } else { super::tasks::run(&step("file_trash", &v)) }
        }
        Next::With(s) => {
            let mut s = s.clone();
            s.slots.push((filejobs::PATHS.into(), filejobs::as_paths(&now)));
            match s.intent.as_str() {
                "open" => filejobs::show(if now.len() == 1 { &now[0] } else { now[0].parent().unwrap_or(&now[0]) }),
                _ if super::people::to_me(&s) => super::people::send_me(&s, phone),
                _ => super::tasks::run(&s),
            }
        }
    };
    carry_on(d, moved, from, now, next, phone, std::mem::take(&mut said))
}
/// What tells a file from another, wherever it goes.
type Print = Option<(u64, std::time::SystemTime)>;
fn print_of(p: &Path) -> Print {
    let m = p.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}
/// `moved`: the files as they were, if this step gave them a new place or name.
fn carry_on(d: Did, moved: Option<Vec<Print>>, from: Vec<String>, now: Vec<PathBuf>, next: Vec<Next>, phone: bool, mut said: Vec<String>) -> Did {
    match d {
        Did::Done(t) => {
            // where they are now
            said.push(t);
            let now = match &moved {
                None => now,
                Some(was) => {
                    let p = filejobs::last();
                    let one = now.len() == 1;
                    let v: Vec<PathBuf> = now.into_iter().map(|f| match (f.exists(), &p) { (false, Some(p)) if one => p.clone(), (false, Some(p)) => p.parent().zip(f.file_name()).map(|(d, n)| d.join(n)).unwrap_or(f), _ => f }).collect();
                    // (another job may have finished in between: only ever the very same files)
                    if !next.is_empty() && !v.iter().zip(was).all(|(p, w)| w.is_some() && print_of(p) == *w) { return Did::Cant(format!("{} I lost track of where that went, so I haven't done the rest: {}.", said.join(" "), tell_next(&next).to_lowercase())) }
                    v
                }
            };
            on_with(from, now, next, phone, said)
        }
        Did::Opened(t) if next.is_empty() => { said.push(t); Did::Opened(said.join(" ")) }
        // (an email that still needs its address: not finished, so what comes after waits for you)
        Did::Opened(t) => Did::Opened(format!("{t} I haven't done the rest: {}.", tell_next(&next).to_lowercase())),
        Did::Choose(q, v) => Did::Choose(q, v.into_iter().map(|(l, f)| {
            let (from, now, next, said) = (from.clone(), now.clone(), next.clone(), said.clone());
            let moved = moved.clone();
            (l, Box::new(move || carry_on(f(), moved, from, now, next, phone, said)) as super::tasks::Act)
        }).collect()),
        // (stopped here, by your no or because it didn't work: what's done already is said, too)
        Did::Cant(t) => { said.push(t); Did::Cant(said.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")) }
        Did::Fill(q, f) => Did::Fill(q, Box::new(move |t| carry_on(f(t), moved, from, now, next, phone, said))),
        d => d,
    }
}

fn file_job(text: &str, phone: bool) -> Option<Did> {
    // "…and send it to me"
    let low = text.to_lowercase();
    let (text, send) = [" and send it to me", " and send them to me", " and send it to my phone", " and send it", " and send me the result", ", send it to me"].iter().find(|s| phone && low.ends_with(**s) && low.len() == text.len()).map_or((text, false), |s| (&text[..text.len() - s.len()], true));
    let n = named(text);
    if let Some(n) = &n {
        // (only a file job if what's left is one, whatever files there are)
        let kinds = kinds_of(n);
        let w = filedo::understand(&n.rest, &kinds)?;
        let v = match files(n) { Ok(v) => v, Err(e) => return Some(Did::Cant(e)) };
        // what the files really are ("documents" may be PDFs): the line has to fit those, too
        let w = filedo::understand(&n.rest, &filedo::kinds(&v.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>())).unwrap_or(w);
        if w.one && v.len() < 2 { return Some(Did::Cant("I only found one of those, so there's nothing to join.".into())) }
        if v.len() > 5 {
            let q = format!("{} files: {}?", v.len(), filedo::tell(&w, v.len()));
            return Some(super::tasks::yes_or_no(&q, move || job(v, w, phone, send)));
        }
        return Some(job(v, w, phone, send));
    }
    // "make it under 1 MB", about the file he just made or found
    let p = filejobs::last().filter(|p| p.is_file())?;
    if !low.split(|c: char| !c.is_alphanumeric()).any(|w| w == "it" || w == "that") { return None }
    let w = filedo::understand(text, &[filedo::kind(&p)])?;
    // ("turn it up", "make it smaller" may be about the music or a window: only what can't be)
    let sure = w.most > 0 || w.w > 0 || !w.pages.is_empty() || !w.to.is_empty() || w.split;
    sure.then(|| job(vec![p], w, phone, send))
}
fn kinds_of(n: &Named) -> Vec<filedo::Kind> {
    let ext = match n.path { Some(_) => n.kind.as_str(), None => ["pdf", "jpg", "mp4", "mp3", "docx", "xlsx", "pptx"].into_iter().find(|e| filejobs::is_kind(&n.kind, e) == Some(true)).unwrap_or(if n.kind.starts_with("scan") { "jpg" } else { "bin" }) };
    vec![filedo::kind(Path::new(&format!("a.{ext}"))); n.count.unwrap_or(2).clamp(1, 2)]
}
fn asks_table(text: &str) -> bool {
    let words = format!(" {} ", super::callname::plain(text));
    ["how much", "how many", "total", "sum", "average", "highest", "lowest", "biggest", "top", "count", "most", "least"].iter().any(|w| words.contains(&format!(" {w} "))) || {
        // "everything over 100"
        let w: Vec<&str> = words.split_whitespace().collect();
        w.windows(2).any(|p| ["over", "above", "under", "below", "than"].contains(&p[0]) && p[1].starts_with(|c: char| c.is_ascii_digit()))
    }
}
fn a_sheet(n: &Named) -> bool {
    sheet::KINDS.contains(&n.kind.as_str()) || filejobs::is_kind(&n.kind, "xlsx") == Some(true) && filejobs::is_kind(&n.kind, "pdf") == Some(false)
}
fn table(text: &str) -> Option<Did> {
    let is = |p: &Path| p.extension().is_some_and(|e| sheet::KINDS.contains(&e.to_string_lossy().to_lowercase().as_str()));
    let words = format!(" {} ", super::callname::plain(text));
    let asks = asks_table(text);
    if let Some(n) = named(text).filter(|n| n.count == Some(1) && a_sheet(n)) {
        if !asks { return None }
        let p = match files(&n) { Ok(v) => v.into_iter().find(|p| is(p))?, Err(e) => return Some(Did::Cant(e)) };
        return Some(from_table(&p, &n.rest));
    }
    // "and by month?" right after one
    let p = SHEET.lock().unwrap().clone().filter(|s| s.0.elapsed() < Duration::from_secs(180))?.1;
    if !asks && !["and ", "by ", "what about ", "per "].iter().any(|w| words[1..].starts_with(w)) { return None }
    ask_table(&p, text, false).ok().map(|a| Did::Done(answer_text(&a)))
}

fn from_table(p: &Path, q: &str) -> Did {
    match ask_table(p, q, true) {
        Ok(a) => Did::Done(format!("{}\nFrom “{}”.", answer_text(&a), called(&p.to_string_lossy()))),
        Err(e) if e.is_empty() => Did::Cant(format!("I couldn't work that out from “{}”. Try it with its column names.", called(&p.to_string_lossy()))),
        Err(e) => Did::Cant(e),
    }
}

// ------------------------------------------------------------------ as Deskbud Mind writes them

/// `make | name=lease | result=one pdf, under 5 MB`: the model says which file and how it should end up,
/// filedo.rs does it. The original always stays. A number that isn't in what you said, or one of yours
/// that's missing, is asked about first.
pub fn make(s: &Step) -> Did {
    let want = into(s.slot("result"));
    if want.is_empty() { return Did::Model }
    let phone = super::voice::for_phone();
    let same = same_numbers(s);
    // (to your phone only when you said so)
    let send = format!(" {} ", super::callname::plain(&s.said)).contains(" send ");
    let go = move |v: Vec<PathBuf>| {
        let kinds = filedo::kinds(&v.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>());
        if let ([p], Some(e)) = (&v[..], want.strip_prefix("to ")) {
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case(e) || e == "jpg" && x.eq_ignore_ascii_case("jpeg")) { return Did::Cant(format!("“{}” is a {} already.", called(&p.to_string_lossy()), e.to_uppercase())) }
        }
        let Some(w) = filedo::understand(&want, &kinds) else { return Did::Cant(format!("I can't make “{want}” out of {}.", if v.len() == 1 { format!("“{}”", called(&v[0].to_string_lossy())) } else { "those".into() })) };
        if w.one && v.len() < 2 && w.to.is_empty() && kinds[0] == filedo::Kind::Pdf && w.most == 0 { return Did::Cant("I only found one of those, so there's nothing to join.".into()) }
        if same && v.len() <= 5 { return job(v, w, phone, send) }
        let q = format!("{}: {}?", if v.len() == 1 { format!("“{}”", called(&v[0].to_string_lossy())) } else { format!("{} files", v.len()) }, filedo::tell(&w, v.len()));
        super::tasks::yes_or_no(&q, move || job(v, w, phone, send))
    };
    let n = s.slot("n").parse::<usize>().ok().filter(|n| *n > 1);
    if n.is_some() || filejobs::plural(s) {
        return match filejobs::several(s, n.unwrap_or(2000)) {
            Err(e) => Did::Cant(e),
            Ok(v) if n.is_some_and(|n| v.len() < n) => Did::Cant(format!("I only found {} of those.", v.len())),
            Ok(v) => go(v),
        };
    }
    filejobs::one(s, "Which one?", std::sync::Arc::new(move |p| go(vec![p])))
}
/// "jpg, under 2 MB" is "to jpg, under 2 MB": a format on its own is what it should become.
fn into(result: &str) -> String {
    let is = |p: &str| ["pdf", "jpg", "jpeg", "png", "webp", "gif", "bmp", "tiff", "mp4", "mov", "mkv", "webm", "avi", "mp3", "wav", "m4a", "flac", "ogg", "docx", "txt"].contains(&p.to_lowercase().as_str());
    result.split(',').map(str::trim).filter(|p| !p.is_empty()).map(|p| if is(p) { format!("to {}", p.to_lowercase()) } else { p.to_string() }).collect::<Vec<_>>().join(", ")
}
/// "Merge the last two PDFs in Scans, under 2 MB", "how much is food in budget.xlsx", "create an issue in
/// GitHub …" as a step to keep for later (auto.rs), if every word of it is known.
pub fn as_step(text: &str) -> Option<Step> {
    let text = text.trim().trim_end_matches(['.', '!', '?']);
    if text.is_empty() || text.len() > 400 { return None }
    let step = |intent: &str, l: &[(&str, &str)]| Step { said: text.into(), intent: intent.into(), slots: l.iter().filter(|x| !x.1.is_empty()).map(|x| (x.0.to_string(), x.1.to_string())).collect(), sure: 1.0 };
    // (a step holds one file, or some of a kind: not a list of names)
    if let Some(n) = named(text).filter(|n| n.also.is_empty()) {
        let path = n.path.as_ref().map(|p| p.to_string_lossy().to_string());
        let name = path.clone().unwrap_or(n.name.clone());
        let count = n.count.filter(|c| *c > 1).map(|c| c.to_string()).unwrap_or_default();
        let kind = if path.is_some() { "" } else { n.kind.as_str() };
        let place = [("name", name.as_str()), ("kind", kind), ("folder", &n.folder), ("when", &n.when), ("n", &count)];
        if filedo::understand(&n.rest, &kinds_of(&n)).is_some() { return Some(step("make", &[&place[..], &[("result", n.rest.as_str())]].concat())) }
        if n.count == Some(1) && a_sheet(&n) && asks_table(text) { return Some(step("table", &[&place[..], &[("q", n.rest.as_str())]].concat())) }
    }
    plugs::named(text).then(|| step("use", &[]))
}
/// "Make it under 1 MB", about a file that's still to come. `kind`: what it will be, if that's known.
pub fn as_step_for(text: &str, kind: &str) -> Option<Step> {
    use filedo::Kind::*;
    let text = text.trim().trim_end_matches(['.', '!', '?']);
    if !super::callname::plain(text).split(' ').any(|w| ["it", "that", "them"].contains(&w)) { return None }
    let l: Vec<filedo::Kind> = [("pdf", Pdf), ("jpg", Picture), ("mp4", Video), ("mp3", Sound), ("docx", Doc)].into_iter().filter(|x| !kind.split(' ').any(|k| filejobs::is_kind(k, x.0) == Some(false)) || kind.is_empty()).map(|x| x.1).collect();
    // ("mute it" and "turn it up" are about the sound)
    let sure = l.iter().filter_map(|k| filedo::understand(text, &[*k])).any(|w| w.most > 0 || w.w > 0 || w.h > 0 || !w.pages.is_empty() || !w.to.is_empty() || w.split || w.smaller || w.from != 0.0 || w.until != 0.0);
    sure.then(|| Step { said: text.into(), intent: "make".into(), slots: vec![("name".into(), "it".into()), ("result".into(), text.into())], sure: 1.0 })
}
/// A `make` step with nobody there: to its end, never a question. Two files that fit: the newest.
/// `not`: files that came out of such a job before, so "all the PDFs in Scans" isn't last week's result, too.
pub fn make_now(s: &Step, it: Option<&Path>, not: &[PathBuf]) -> (Did, Vec<PathBuf>) {
    let cant = |t: String| (Did::Cant(t), Vec::new());
    let name = s.slot("name");
    let n = s.slot("n").parse::<usize>().ok().filter(|n| *n > 1);
    let v = if let (true, Some(f)) = (name == "it", it) { vec![f.to_path_buf()] } else if Path::new(name).is_absolute() { vec![PathBuf::from(name)] } else {
        let mut v = match filejobs::several(s, 2000) { Ok(v) => v, Err(e) => return cant(e) };
        v.retain(|p| !not.contains(p));
        if n.is_some() || !filejobs::plural(s) { v.truncate(n.unwrap_or(1)) }
        if v.len() < n.unwrap_or(1) { return cant(format!("I only found {} of those.", v.len())) }
        v
    };
    let from: Vec<String> = v.iter().map(|p| p.to_string_lossy().to_string()).collect();
    let Some(w) = filedo::understand(&into(s.slot("result")), &filedo::kinds(&from)) else { return cant(format!("That doesn't work with “{}”.", called(&from[0]))) };
    if w.one && v.len() < 2 { return cant("There was only one of those, so there was nothing to join.".into()) }
    let _awake = crate::win::KeepAwake::new();
    // (he may be on another file job right now)
    for _ in 0..600 {
        let r = work(&from, &w);
        if !matches!(&r.0, Did::Cant(t) if t.starts_with(filedo::WAIT)) { return r }
        std::thread::sleep(Duration::from_secs(1));
    }
    cant(format!("{}.", filedo::WAIT))
}
/// Every number of the result was said, and every number said is in the line somewhere.
fn same_numbers(s: &Step) -> bool {
    let nums = |t: &str| -> Vec<u32> { t.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect() };
    let said = nums(&s.said);
    // "six hundred by six hundred": in words, each run of them is one number
    let mut words: Vec<u32> = Vec::new();
    let p = super::callname::plain(&s.said);
    let w: Vec<&str> = p.split(' ').collect();
    let mut i = 0;
    while i < w.len() {
        let mut k = i;
        while k < w.len() && !w[k].is_empty() && !w[k].starts_with(|c: char| c.is_ascii_digit()) && super::tasks::number(w[k]).is_some() { k += 1 }
        // (the longest run that reads as a number; "four to nine" is two of them)
        if k > i { words.extend(super::tasks::number(&w[i..k].join(" "))); i = k } else { i += 1 }
    }
    let line: Vec<u32> = s.slots.iter().flat_map(|x| nums(&x.1)).collect();
    // ("one pdf" and "just the first" aren't amounts)
    nums(s.slot("result")).iter().all(|n| *n == 1 || said.contains(n) || words.contains(n)) && said.iter().all(|n| line.contains(n)) && words.iter().filter(|n| **n > 1).all(|n| line.contains(n))
}
/// `table | name=expenses.csv | q=how much on groceries in march`
pub fn table_step(s: &Step) -> Did {
    let q = s.slot("q").to_string();
    if q.is_empty() { return Did::Model }
    let mut s = s.clone();
    if Path::new(s.slot("name")).is_absolute() { return from_table(Path::new(s.slot("name")), &q) }
    let sheet = |k: &str| sheet::KINDS.iter().any(|e| filejobs::is_kind(k, e) == Some(true));
    if s.slot("name").is_empty() && s.slot("folder").is_empty() && s.slot("when").is_empty() {
        // the one you asked about just now
        let p = SHEET.lock().unwrap().clone().filter(|s| s.0.elapsed() < Duration::from_secs(600)).map(|s| s.1);
        return p.map_or(Did::Cant("Which spreadsheet? Tell me its name.".into()), |p| from_table(&p, &q));
    }
    if !sheet(s.slot("kind")) {
        s.slots.retain(|x| x.0 != "kind");
        s.slots.push(("kind".into(), "spreadsheet".into()));
    }
    filejobs::one(&s, "Which one?", std::sync::Arc::new(move |p| from_table(&p, &q)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_about_the_size_of_what_is_selected() {
        for (t, kind) in [("how big are these", ""), ("How big are these files?", ""), ("what size are the selected files", ""), ("what's the size of these", ""), ("how big is this folder", "folder"),
            ("how large are these photos", "photo"), ("how much space do these pdfs take up", "pdf"), ("can you tell me how big this is", "")] {
            assert_eq!(asks_size(t).as_deref(), Some(kind), "{t}");
            assert!(pointed(t).is_some(), "{t} points at them");
        }
        for t in ["how big is this town", "how big is the moon", "make these smaller", "how much is this", "how big is this and email it to Anna", "what size shoes are these", ""] {
            assert_eq!(asks_size(t), None, "{t}");
        }
        // about no file in particular
        for t in ["how big is my downloads folder", "how big is report.pdf"] { assert!(pointed(t).is_none(), "{t}"); }
        assert!(hear("how big are these", true).is_none(), "nothing is selected on a phone");
    }

    #[test]
    fn which_files_and_whats_left() {
        let f = |t: &str| named(t).map(|n| format!("{}|{}|{}|{}|{}|{}", n.kind, n.name, n.folder, n.when, n.count.map_or("all".into(), |c| c.to_string()), n.rest));
        for (t, want) in [
            ("merge the last two PDFs in Downloads, under 2 MB", "pdfs|||latest|2|merge them in Downloads, under 2 MB"),
            ("compress the newest video", "video|||newest|1|compress it"),
            ("resize the vacation photo to 800x600", "photo|vacation|||1|resize it to 800x600"),
            ("convert resume.docx to pdf", "docx|resume|||1|convert it to pdf"),
            ("just pages 3 to 5 of \"march report.pdf\"", "pdf|march report|||1|just pages 3 to 5 of it"),
            ("merge alpha.pdf and beta.pdf", "pdf|alpha|||2|merge them"),
            ("merge alpha.pdf, \"march report.pdf\" and my gamma.pdf, under 2 MB", "pdf|alpha|||3|merge them, under 2 MB"),
            ("convert a.docx & b.docx to pdf", "docx|a|||2|convert them to pdf"),
            ("turn the photos called trip into one pdf", "photos|trip|||all|turn them into one pdf"),
            ("make a pdf of the last 4 scans", "scans|||latest|4|make a pdf of them"),
        ] {
            let got = f(t).unwrap_or_default();
            // (whether "Downloads" is a folder depends on the PC the test runs on)
            assert!(got == want || got.replace("|downloads|", "||") == want.replace(" in Downloads,", ","), "{t}\n  got  {got}\n  want {want}");
        }
        for t in ["merge these pdfs", "turn it into a pdf", "play some music", "open chrome", "make a video", "what's the time", "", "send an email to bob", "convert a.docx to b.pdf", "compress a.pdf and email b.pdf to anna", "merge a.pdf b.pdf"] { assert_eq!(f(t), None, "{t}"); }
    }

    #[test]
    fn what_to_do_with_these() {
        let f = |t: &str| this_step(t).map(|s| std::iter::once(s.intent.clone()).chain(s.slots.iter().skip(1).map(|x| format!("{}={}", x.0, x.1))).collect::<Vec<_>>().join(" | "));
        for (t, w) in [
            ("send this to Anna", "share | to=Anna"),
            ("email these to my accountant please", "share | to=my accountant | app=email"),
            ("email this", "share | app=email"),
            ("Send these photos to Sam on Teams", "share | kind=photos | to=Sam | app=Teams"),
            ("send the selected files to mum on whatsapp", "share | to=mum | app=whatsapp"),
            ("send this to my phone", "share | to=my phone"),
            ("send this pdf to anna by email", "share | kind=pdf | to=anna | app=email"),
            ("can you print these", "print"),
            ("move these to the Taxes folder", "file_move | to=Taxes"),
            ("copy this file to my desktop", "file_copy | to=desktop"),
            ("delete these", "file_trash"),
            ("delete these text files", "file_trash | kind=text"),
            ("rename this to Final report 2", "file_rename | new=Final report 2"),
            ("open this", "open"),
        ] { assert_eq!(f(t).as_deref(), Some(w), "{t}") }
        for t in ["copy this", "delete this line", "remove this from the list", "send this message to anna", "move this window to the left screen", "open this in chrome", "print this page", "send anna this", "put this on hold for now and then call me", "copy this to the clipboard", "share this screen", "send this week's report to anna", "email anna", "move these to taxes and email them to anna", "delete the selected text", "delete these slides", "copy this text to notepad", ""] { assert_eq!(f(t), None, "{t}") }
        crate::odd::each("this_step", &|t: &str| { let _ = this_step(t); let _ = this_step(&format!("send this to {t}")); let _ = this_step(&format!("move these {t}")); });
    }
    /// With a real folder that has "phone" in its name, "my phone" is still your phone.
    #[test]
    fn my_phone_is_not_a_folder() {
        let d = PathBuf::from(super::super::doer::user_folder("Desktop")).join(format!("deskbud phone backup {}", std::process::id()));
        struct Gone(PathBuf);
        impl Drop for Gone { fn drop(&mut self) { let _ = std::fs::remove_dir(&self.0); filejobs::new_names(); } }
        let _gone = Gone(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        filejobs::new_names();
        assert!(filejobs::is_folder("my phone"));
        let to = |s: Step| s.slot("to").to_string();
        assert_eq!(this_step("send this to my phone").map(to).as_deref(), Some("my phone"));
        assert_eq!(this_step("send these photos to phone").map(to).as_deref(), Some("phone"));
        assert!(matches!(&nexts("and send them to my phone").unwrap()[..], [Next::With(s)] if super::super::people::to_me(s)));
        // (a folder you name in full is still a place)
        assert!(this_step("send this to phone backup").is_none());
    }
    #[test]
    fn several_jobs_in_one_sentence() {
        let f = |t: &str| breaks(t).into_iter().find_map(|(a, b)| {
            let n = nexts(&t[b..])?;
            let h = named(&t[..a]).filter(|n| filedo::understand(&n.rest, &kinds_of(n)).is_some()).map(|n| n.rest).or_else(|| pointed(&t[..a]).filter(|p| filedo::understand(&p.0, &[filedo::Kind::Pdf, filedo::Kind::Pdf]).is_some()).map(|p| p.0))?;
            Some(std::iter::once(h).chain(n.iter().map(|x| match x { Next::Originals => "originals".into(), Next::With(s) => std::iter::once(s.intent.clone()).chain(s.slots.iter().skip(1).map(|x| x.1.clone())).collect::<Vec<_>>().join(" ") })).collect::<Vec<_>>().join(" | "))
        });
        for (t, w) in [
            ("merge the last two pdfs and email it to Anna", "merge them | share Anna email"),
            ("merge these, under 2 MB, and send it to Sam on Teams", "merge these, under 2 MB | share Sam Teams"),
            ("convert cv.docx to pdf and then rename it to Black and White", "convert it to pdf | file_rename Black and White"),
            ("convert cv.docx to pdf, rename it to Final CV and email it to Anna", "convert it to pdf | file_rename Final CV | share Anna email"),
            ("compress the latest video, move it to my Documents folder and delete the original", "compress it | file_move Documents | originals"),
            ("zip the last 3 photos and send them to my phone", "zip them | share my phone"),
            ("turn the last 4 scans into one pdf and print it", "turn them into one pdf | print"),
            ("merge the selected files and send to my accountant by email", "merge the files | share my accountant email"),
            ("merge alpha.pdf and beta.pdf and email it to Anna", "merge them | share Anna email"),
            ("just page 2 of lease.pdf and open the result", "just page 2 of it | open"),
        ] { assert_eq!(f(t).as_deref(), Some(w), "{t}") }
        for t in ["compress the last video and delete it", "merge the last two pdfs", "open chrome and email anna", "merge these and tell me a joke", "convert cv.docx to pdf and make it under 2 MB", "email it to anna and print it", "play music, then send this to anna", ""] { assert_eq!(f(t), None, "{t}") }
        crate::odd::each("nexts", &|t: &str| { let _ = nexts(t); let _ = nexts(&format!("and {t} it, {t} and email it to {t}")); });
    }
    /// For real, in a folder of its own: a job, a new name, a move, and the original goes only after a yes.
    #[test]
    fn a_chain_to_its_end() {
        let _turn = filejobs::one_at_a_time();
        let d = PathBuf::from(super::super::doer::user_folder("Desktop")).join(format!("deskbud-chain-{}", std::process::id()));
        struct Gone(PathBuf);
        impl Drop for Gone { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let _gone = Gone(d.clone());
        std::fs::create_dir_all(&d).unwrap();
        let (p, small) = (d.join("trip.png"), d.join("tiny.jpg"));
        let img = image::RgbImage::from_fn(900, 600, |x, y| image::Rgb([(x % 251) as u8, (y % 241) as u8, ((x * y) % 239) as u8]));
        img.save(&p).unwrap();
        image::RgbImage::new(20, 20).save(&small).unwrap();
        let from = |v: &[&PathBuf]| v.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>();
        let w = |t: &str| filedo::understand(t, &[filedo::Kind::Picture]).unwrap();
        // (one job at a time, and other tests have some, too)
        let turn = |v: &[String], w: &Want| loop {
            let r = work_all(v, w);
            if !matches!(&r.0, Did::Cant(t) if t.contains("still on the last one")) { return r }
            std::thread::sleep(Duration::from_millis(200));
        };
        let go = |v: Vec<String>, t: &str, n: &str| { let w = w(t); let r = turn(&v, &w); job_done(v, r, nexts(n).unwrap(), false, false) };
        // a new name, then a question about the original; "No" leaves it
        let (q, mut v) = match go(from(&[&p]), "to jpg", "rename it to Beach and delete the original") { Did::Choose(q, v) => (q, v), Did::Done(t) | Did::Cant(t) | Did::Opened(t) => panic!("no question: {t}"), _ => panic!("no question") };
        assert!(q.contains("trip.png") && d.join("Beach.jpg").exists(), "{q}");
        // (and says what he did make)
        assert!(matches!(v.remove(1).1(), Did::Cant(t) if t.contains("Beach.jpg")) && p.exists());
        // the one that was small enough comes along
        let r = turn(&from(&[&p, &small]), &w("under 60 KB"));
        let Did::Done(told) = &r.0 else { panic!() };
        let all = results(&from(&[&p, &small]), r.1.clone(), told);
        assert!(all.len() == 2 && all.contains(&small) && !all.contains(&p), "{all:?}");
        // a size that can't be reached: asked before it goes on
        let Did::Choose(q, _) = go(from(&[&p]), "4000x4000, under 5 KB", "rename it to Never") else { panic!() };
        assert!(q.ends_with("Rename it to Never?") && !d.join("Never.jpg").exists(), "{q}");
        // another job finished in between: he doesn't take its file for yours
        let was = Some(vec![print_of(&p)]);
        filejobs::note(&small);
        assert!(matches!(carry_on(Did::Done("Moved.".into()), was, Vec::new(), vec![d.join("moved.png")], nexts("rename it to Never").unwrap(), false, Vec::new()), Did::Cant(t) if t.contains("lost track")) && small.exists());
        // a file that's gone: said, and nothing after it
        assert!(matches!(go(from(&[&d.join("gone.png")]), "to jpg", "rename it to Never"), Did::Cant(_)));
    }
    #[test]
    fn what_this_points_at() {
        assert_eq!(pointed("merge the selected files"), Some(("merge the files".into(), true)));
        assert_eq!(pointed("make this smaller"), Some(("make this smaller".into(), false)));
        for t in ["compress the last video", "convert cv.docx to pdf, this is urgent", "make it smaller"] { assert_eq!(pointed(t), None, "{t}") }
        for t in ["close this", "read this", "what is this", "turn this up", "send this to anna", "translate this", "make this polite", "rephrase this", "open this"] { assert!(these(t).is_none(), "{t}") }
    }
    #[test]
    fn leaves_the_rest_alone() {
        for t in ["open the latest spreadsheet", "delete the last two pdfs in downloads", "send the newest photo to mom", "play the last video", "move the newest pdf to documents", "don't merge the last two pdfs", "rename the newest photo to beach", "how many photos are in downloads", "what's in the latest pdf"] {
            let n = named(t);
            assert!(n.as_ref().is_none_or(|n| filedo::understand(&n.rest, &kinds_of(n)).is_none()), "{t}: {n:?}");
        }
    }

    /// Results as ml/mind/gen_tools.py teaches them: each is one filedo.rs knows, for the file it's about.
    #[test]
    fn what_mind_writes_is_understood() {
        use crate::filedo::Kind::*;
        for (k, l) in [
            (Pdf, "just pages 3 to 5|just page 4|without page 2|without the last page|split|under 2 MB|rotate left|rotate right|turn upside down|under 300 KB"),
            (Doc, "pdf|pdf, under 5 MB|just pages 4 to 9"),
            (Picture, "600x600, under 240 KB|800x450, jpg|under 100 KB|jpg|png|webp|pdf|rotate left|turn upside down|512x512, jpg, under 50 KB"),
            (Video, "first 30 seconds|without the first 10 seconds|without the first 2 minutes|last 20 seconds|no sound|just the sound|just the sound, mp3|first 15 seconds, no sound|mp4|gif|under 25 MB"),
            (Sound, "mp3|first 30 seconds|last 45 seconds|without the first 10 seconds|under 5 MB"),
        ] {
            for r in l.split('|') { assert!(filedo::understand(&into(r), &[k]).is_some(), "{k:?}: {r}"); }
        }
        for r in ["one pdf", "one pdf, under 8 MB"] { for k in [Pdf, Picture] { assert!(filedo::understand(&into(r), &[k, k]).is_some_and(|w| w.one), "{r}"); } }
        let w = filedo::understand("without the first 2 minutes", &[Video]).unwrap();
        assert!(w.from == 120.0 && w.until == 0.0, "{w:?}");
        let w = filedo::understand("without the last page", &[Pdf]).unwrap();
        assert!(w.pages == "last" && w.without, "{w:?}");
    }
    /// Everything gen_tools.py teaches, through the same reading: a tab-separated file of kind, how many,
    /// result, what was said, the line. `DESKBUD_RESULTS=… cargo test --release every_result -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn every_result_taught_is_understood() {
        use crate::filedo::Kind::*;
        let t = std::fs::read_to_string(std::env::var("DESKBUD_RESULTS").unwrap()).unwrap();
        let (mut n, mut bad, mut asks) = (0, 0, 0);
        for l in t.lines() {
            let c: Vec<&str> = l.split('\t').collect();
            let k = match c[0] { "Pdf" => Pdf, "Doc" => Doc, "Picture" => Picture, "Video" => Video, _ => Sound };
            n += 1;
            if filedo::understand(&into(c[2]), &vec![k; c[1].parse().unwrap()]).is_none() && !(k == Pdf && c[2] == "pdf") { bad += 1; if bad < 40 { println!("not understood: {} | {}", c[0], c[2]) } }
            let (intent, slots) = mind::parse(c[4]);
            if !same_numbers(&Step { said: c[3].into(), intent, slots, sure: 1.0 }) { asks += 1; if asks < 25 { println!("would ask: {} => {}", c[3], c[4]) } }
        }
        println!("{n} results, {bad} not understood, {asks} asked about because of a number");
    }
    #[test]
    fn numbers_have_to_be_the_ones_said() {
        let s = |said: &str, slots: &[(&str, &str)]| same_numbers(&Step { said: said.into(), intent: "make".into(), slots: slots.iter().map(|x| (x.0.to_string(), x.1.to_string())).collect(), sure: 1.0 });
        assert!(s("just pages 3 to 5 of the lease", &[("name", "lease"), ("result", "just pages 3 to 5")]));
        assert!(s("i only need pages four to nine of the handout", &[("name", "handout"), ("result", "just pages 4 to 9")]));
        assert!(s("my photo six hundred by six hundred and under 240 kb", &[("name", "my photo"), ("result", "600x600, under 240 KB")]));
        assert!(s("stick the three newest photos into one pdf", &[("n", "3"), ("result", "one pdf")]));
        assert!(!s("get the video under 25 megabytes", &[("name", "video"), ("result", "under 20 MB")]));
        assert!(!s("my photo 600 by 600 and under 240 kb", &[("name", "my photo"), ("result", "600x600")]));
    }

    /// Which of these lines he knows without a model, and as what: DESKBUD_LINES=… cargo test --release which_lines -- --ignored --nocapture
    #[test]
    #[ignore]
    fn which_lines_he_knows() {
        let (mut n, mut no) = (0, 0);
        for l in std::fs::read_to_string(std::env::var("DESKBUD_LINES").unwrap()).unwrap().lines().filter(|l| !l.trim().is_empty()) {
            n += 1;
            let what = match as_step(l) {
                Some(s) if s.intent == "make" => named(l).and_then(|x| filedo::understand(&x.rest, &kinds_of(&x)).map(|w| format!("make {}{} {}: {}", s.slot("name"), s.slot("kind"), s.slot("n"), filedo::tell(&w, x.count.unwrap_or(2))))),
                Some(s) => Some(format!("{} {:?}", s.intent, s.slots)),
                None => None,
            };
            if what.is_none() { no += 1 }
            println!("{} {l}   → {}", if what.is_some() { "ok" } else { "NO" }, what.unwrap_or_else(|| format!("{:?}", named(l).map(|x| (x.kind, x.rest)))));
        }
        println!("{no} of {n} not known");
    }
    #[test]
    fn kept_for_later() {
        let f = |t: &str| as_step(t).map(|s| format!("{}|{}|{}|{}|{}", s.intent, s.slot("name"), s.slot("kind"), s.slot("when"), s.slot("n"))).unwrap_or_default();
        assert_eq!(f("merge the last two PDFs, under 2 MB"), "make||pdfs|latest|2");
        assert_eq!(f("convert resume.docx to pdf"), "make|resume.docx|||");
        assert_eq!(f("how much is food in budget.xlsx"), "table|budget.xlsx|||");
        assert_eq!(f("show me everything over 100 in budget.xlsx"), "table|budget.xlsx|||");
        assert_eq!(f("make a pdf of the last 4 scans"), "make||scans|latest|4");
        for t in ["open chrome", "delete the last two pdfs", "tell me the time", ""] { assert_eq!(f(t), "", "{t}"); }
        for (t, k, yes) in [("make it under 1 MB", "", true), ("turn it into a jpg", "png", true), ("mute it", "video", false), ("turn it up", "", false), ("open it", "pdf", false), ("make it smaller", "video", true)] { assert_eq!(as_step_for(t, k).is_some(), yes, "{t}"); }
    }
    #[test]
    fn a_job_with_nobody_there() {
        let _turn = filejobs::one_at_a_time();
        let d = std::env::temp_dir().join(format!("deskbud-later-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("shot.png");
        image::RgbImage::from_fn(900, 600, |x, y| image::Rgb([(x % 251) as u8, (y % 241) as u8, ((x * y) % 239) as u8])).save(&p).unwrap();
        let s = as_step_for("turn it into a jpg, under 60 KB", "").unwrap();
        let (r, made) = make_now(&s, Some(&p), &[]);
        assert!(matches!(r, Did::Done(_)) && made.len() == 1 && p.exists());
        assert!(made[0].extension().is_some_and(|e| e == "jpg") && std::fs::metadata(&made[0]).unwrap().len() <= 60_000);
        assert!(matches!(make_now(&s, Some(&d.join("gone.png")), &[]).0, Did::Cant(_)));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_table_by_its_path() {
        let p = std::env::temp_dir().join(format!("deskbud-toolbox-{}.csv", std::process::id()));
        std::fs::write(&p, "Date,Category,Amount\n2026-03-01,Food,12.50\n2026-03-04,Food,7.50\n2026-04-01,Rent,900\n").unwrap();
        let Some(Did::Done(t)) = table(&format!("how much is food in \"{}\"", p.display())) else { panic!() };
        assert!(t.starts_with("20.00\n(Sum of Amount, Category is Food, 2 rows)"), "{t}");
        let Some(Did::Done(t)) = table("and by month") else { panic!() };
        assert!(t.contains("Mar 2026: 20.00\nApr 2026: 900.00"), "{t}");
        assert!(table("play some music").is_none());
        std::fs::remove_file(&p).unwrap();
    }
}
