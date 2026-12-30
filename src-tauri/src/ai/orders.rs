//! The small order model (ml/orders): reads what you said and tells, in a few milliseconds, which
//! actions it comes to and which of your words belong to each. "Open Word, start a new document and
//! type hello" comes out as three steps. tasks.rs does them; what it isn't sure of goes to the big
//! model as before. It only reads words: hearing them is ears.rs's.
//! Its files are in %LOCALAPPDATA%\Deskbud\agent\orders: orders.onnx, vocab.txt and labels.json
//! (Deskbud doesn't download them yet). An empty file watch-only next to them: it only writes in the
//! word log what it would have done. It runs in the listener's process (ears.rs), on the ONNX
//! Runtime that's there for the speech models; `OrtApi` is a table of functions, only ever added
//! to at the end.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

pub fn dir() -> Option<PathBuf> {
    let d = super::engine::base_dir().join("agent").join("orders");
    (["orders.onnx", "vocab.txt", "labels.json"].iter().all(|f| d.join(f).exists())).then_some(d)
}
/// It may do things, not only tell what it would do.
pub fn acts() -> bool {
    !super::engine::base_dir().join("agent").join("orders").join("watch-only").exists()
}

// ------------------------------------------------------------------ ONNX Runtime

type Any = *mut c_void;
/// Where each function sits in OrtApi (onnxruntime_c_api.h; checked against v1.28.2).
mod at {
    pub const ERROR_MESSAGE: usize = 2;
    pub const CREATE_ENV: usize = 3;
    pub const NO_TELEMETRY: usize = 6;
    pub const CREATE_SESSION: usize = 7;
    pub const RUN: usize = 9;
    pub const CREATE_OPTIONS: usize = 10;
    pub const THREADS: usize = 24;
    pub const TENSOR: usize = 49;
    pub const TENSOR_DATA: usize = 51;
    pub const CPU_MEMORY: usize = 69;
    pub const FREE_STATUS: usize = 93;
    pub const FREE_VALUE: usize = 96;
}
const API_VERSION: u32 = 17;

/// A function of the table, as the type it has in the header.
macro_rules! f {
    ($s:expr, $i:ident, fn($($a:ty),*) $(-> $r:ty)?) => {
        std::mem::transmute::<*const c_void, unsafe extern "system" fn($($a),*) $(-> $r)?>(*$s.api.add(at::$i))
    };
}

/// Lives as long as its process, so nothing here is freed but what each run makes.
pub(super) struct Ort {
    api: *const *const c_void,
    session: Any,
    memory: Any,
}
impl Ort {
    unsafe fn ok(&self, status: Any) -> Result<(), String> {
        if status.is_null() {
            return Ok(());
        }
        let t = CStr::from_ptr(f!(self, ERROR_MESSAGE, fn(Any) -> *const c_char)(status)).to_string_lossy().to_string();
        f!(self, FREE_STATUS, fn(Any))(status);
        Err(t)
    }

    /// `lib`: the onnxruntime.dll to use (the one that's loaded already, if it is).
    pub(super) fn open(lib: &Path, model: &Path, threads: i32) -> Result<Ort, String> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::{s, HSTRING};
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};
        unsafe {
            let h = LoadLibraryExW(&HSTRING::from(lib.as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH).map_err(|e| e.message())?;
            let base = GetProcAddress(h, s!("OrtGetApiBase")).ok_or("no OrtGetApiBase")?;
            let base: unsafe extern "system" fn() -> *const unsafe extern "system" fn(u32) -> *const *const c_void = std::mem::transmute(base);
            let api = (*base())(API_VERSION);
            if api.is_null() {
                return Err("this onnxruntime.dll is too old".into());
            }
            let mut o = Ort { api, session: null_mut(), memory: null_mut() };
            let (mut env, mut opt): (Any, Any) = (null_mut(), null_mut());
            o.ok(f!(o, CREATE_ENV, fn(i32, *const c_char, *mut Any) -> Any)(3, c"deskbud".as_ptr(), &mut env))?;
            o.ok(f!(o, NO_TELEMETRY, fn(Any) -> Any)(env))?;
            o.ok(f!(o, CREATE_OPTIONS, fn(*mut Any) -> Any)(&mut opt))?;
            o.ok(f!(o, THREADS, fn(Any, i32) -> Any)(opt, threads))?;
            let path: Vec<u16> = model.as_os_str().encode_wide().chain([0]).collect();
            let mut session = null_mut();
            o.ok(f!(o, CREATE_SESSION, fn(Any, *const u16, Any, *mut Any) -> Any)(env, path.as_ptr(), opt, &mut session))?;
            o.session = session;
            let mut memory = null_mut();
            o.ok(f!(o, CPU_MEMORY, fn(i32, i32, *mut Any) -> Any)(1, 0, &mut memory))?;
            o.memory = memory;
            Ok(o)
        }
    }

    /// `input`: each one's name, its numbers and its shape. `out`: each one's name and how many numbers it has.
    pub(super) fn run(&self, input: &mut [(&CStr, &mut Vec<i64>, [i64; 2])], out: &[(&CStr, usize)]) -> Result<Vec<Vec<f32>>, String> {
        unsafe {
            let (mut given, mut got): (Vec<Any>, Vec<Any>) = (vec![null_mut(); input.len()], vec![null_mut(); out.len()]);
            let mut go = || -> Result<Vec<Vec<f32>>, String> {
                for ((_, v, shape), g) in input.iter_mut().zip(&mut given) {
                    // (7: 64-bit whole numbers)
                    self.ok(f!(self, TENSOR, fn(Any, *mut i64, usize, *const i64, usize, i32, *mut Any) -> Any)(self.memory, v.as_mut_ptr(), v.len() * 8, shape.as_ptr(), 2, 7, g))?;
                }
                let (names, outs): (Vec<_>, Vec<_>) = (input.iter().map(|x| x.0.as_ptr()).collect(), out.iter().map(|x| x.0.as_ptr()).collect());
                self.ok(f!(self, RUN, fn(Any, *const c_void, *const *const c_char, *const Any, usize, *const *const c_char, usize, *mut Any) -> Any)(self.session, null(), names.as_ptr(), given.as_ptr(), names.len(), outs.as_ptr(), outs.len(), got.as_mut_ptr()))?;
                got.iter().zip(out).map(|(v, (_, n))| {
                    let mut p: *const f32 = null();
                    self.ok(f!(self, TENSOR_DATA, fn(Any, *mut *const f32) -> Any)(*v, &mut p))?;
                    Ok(std::slice::from_raw_parts(p, *n).to_vec())
                }).collect()
            };
            let r = go();
            for v in given.into_iter().chain(got).filter(|v| !v.is_null()) {
                f!(self, FREE_VALUE, fn(Any))(v);
            }
            r
        }
    }
}
// (the session is only ever read from; ONNX Runtime lets threads share it)
unsafe impl Send for Ort {}
unsafe impl Sync for Ort {}

// ------------------------------------------------------------------ words → what was asked (model.py's answer())

/// What small.py wrote down with the model.
#[derive(Deserialize)]
struct Labels {
    intents: Vec<String>,
    tags: Vec<String>,
    /// the slots an intent can have, the one it can't do without, and the intents that only look
    takes: HashMap<String, Vec<String>>,
    must: HashMap<String, String>,
    looks: Vec<String>,
    /// told, however it's put: "can you tell anna…" (he asks before any of these go anywhere)
    #[serde(default)]
    told: Vec<String>,
    /// which tag comes after which, one row a tag; the last row is the start, the last column the end (none in older models)
    #[serde(default)]
    flow: Vec<Vec<f32>>,
}

pub struct Small {
    ort: Ort,
    vocab: HashMap<String, i64>,
    l: Labels,
}

/// One action, read from your words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// the part of what you said that it is
    pub said: String,
    pub intent: String,
    /// in the order they were said, as you said them (capitals and all). `next`: an order of its own
    pub slots: Vec<(String, String)>,
    pub sure: f32,
}
impl Step {
    pub fn slot(&self, name: &str) -> &str {
        self.slots.iter().find(|s| s.0 == name).map_or("", |s| s.1.as_str())
    }
}

const LINK: &[&str] = &["and", "then", "after", "that", "also", "next", "now", "finally", "plus", "once", "done", "please", "thanks", "okay", "lastly", "so", "when"];

const MOST_WORDS: usize = 80;
const MOST_PIECES: usize = 128;
/// The words as the model knows them, and where each one is in the text.
fn words_at(t: &str) -> Vec<(String, std::ops::Range<usize>)> {
    let mut out: Vec<(String, std::ops::Range<usize>)> = Vec::new();
    let mut open = false;
    for (i, c) in t.char_indices() {
        let end = i + c.len_utf8();
        let l: String = c.to_lowercase().map(|c| if c == '’' { '\'' } else { c }).collect();
        if c == '%' {
            out.push(("%".into(), i..end));
            open = false;
        } else if l.chars().all(|c| c.is_ascii_alphanumeric() || c == '\'') {
            match out.last_mut().filter(|_| open) {
                Some(w) => {
                    w.0 += &l;
                    w.1.end = end;
                }
                None => out.push((l, i..end)),
            }
            open = true;
        } else {
            open = false;
        }
    }
    out
}
pub(super) fn words(t: &str) -> Vec<String> {
    words_at(t).into_iter().map(|w| w.0).collect()
}

/// Does it ask, rather than tell? A question never changes anything.
fn question(w: &[String]) -> bool {
    let w: Vec<&str> = w.iter().map(String::as_str).skip_while(|w| ["hey", "um", "uh", "so", "ok", "okay", "buddy", "well", "and", "oh", "just", "actually", "then", "also"].contains(w)).collect();
    let t = w.join(" ");
    let is = |i: usize, any: &[&str]| w.get(i).is_some_and(|w| any.contains(w));
    if is(0, &["can", "could", "do", "did", "will", "would"]) && is(1, &["you", "we", "i"]) && is(2, &["see", "hear", "tell", "know", "always", "ever", "still", "really", "like", "think", "need", "believe", "feel"]) {
        let to = |v: &str| t.find(v).is_some_and(|i| format!("{} ", &t[i + v.len()..]).contains(" to "));
        return !(t.contains("so i can") || t.contains("so we can") || to("can you tell") || to("can you see to"));
    }
    if w.len() < 2 || !is(0, &["is", "are", "was", "were", "am", "did", "does", "do", "has", "have", "should", "why", "who", "when", "how", "what", "what's", "which", "where", "where's"]) {
        return false;
    }
    let order = ["how about", "what about", "when i", "when the", "when it", "do a", "do me", "have claude", "have a", "have it", "do it", "do not disturb"].iter().any(|p| format!("{t} ").starts_with(&format!("{p} ")));
    let does = w.windows(2).any(|p| ["turn", "unmute", "mute", "put", "bring", "switch", "skip", "play", "undo", "change", "make", "lower", "close"].contains(&p[0]) && ["it", "that", "me", "the", "my", "this", "up", "down"].contains(&p[1]));
    !order && !does
}
/// "Don't close the window", "never open that": all of it is something not to do. (Not "don't close it,
/// minimize it", "don't forget to call mum", or "don't restart", which stops a restart on its way.)
pub fn only_forbids(text: &str) -> bool {
    let w: Vec<String> = words(text).into_iter().map(|w| if w == "dont" { "don't".into() } else { w }).collect();
    let at = w.iter().position(|x| ["don't", "never", "not"].contains(&x.as_str())).unwrap_or(0);
    let rest: Vec<&str> = w[(at + 1).min(w.len())..].iter().map(String::as_str).collect();
    const NOT_ORDERS: &[&str] = &["let", "forget", "worry", "know", "care", "see", "think", "understand", "remember", "mind", "believe", "get", "feel", "tell", "restart", "reboot", "shutdown", "shut"];
    const GOES_ON: &[&str] = &["just", "only", "instead", "but", "and", "then", "close", "open", "minimize", "mute", "move", "put", "play", "pause", "save", "keep", "turn", "make", "type", "send", "delete", "click", "press", "until", "unless", "if"];
    w.len() <= 8 && forbids(&w) && rest.first().is_some_and(|v| !NOT_ORDERS.contains(v)) && !rest[1..].iter().any(|x| GOES_ON.contains(x))
}
/// "Close Paint and Chrome, no wait, keep Chrome", "3 minutes, sorry, make it 5": you changed your mind
/// halfway. The rules read a line from its start and would do what you took back.
pub fn takes_back(text: &str) -> bool {
    const CUES: &[&str] = &["no wait", "wait no", "actually no", "no actually", "no sorry", "sorry no", "i mean", "i meant", "scratch that", "or rather", "on second thought", "on second thoughts", "sorry make", "actually make", "no make", "no not"];
    // ("what do I mean by that" is a question)
    const ASKS: &[&str] = &["do", "did", "what", "if", "know"];
    let low = text.to_lowercase();
    // a word of its own between commas: "click soup, no, salad"
    let alone = [", no, ", ", sorry, ", ", wait, "].iter().any(|c| low.split_once(c).is_some_and(|(a, b)| a.split_whitespace().count() >= 2 && !b.trim().is_empty()));
    let p = super::callname::plain(text);
    let w: Vec<&str> = p.split(' ').collect();
    alone || CUES.iter().any(|c| {
        let c: Vec<&str> = c.split(' ').collect();
        w.windows(c.len()).enumerate().any(|(i, x)| x == c && i >= 2 && i + c.len() < w.len() && !(c[0] == "i" && ASKS.contains(&w[i - 1])))
    })
}
/// "Click garlic, then onions, then carrots": more than one thing to press, or one button called all that
/// ("Save and close"), which only the window can tell.
pub fn click_list(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    ["click ", "press ", "tap ", "hit "].iter().any(|v| low.starts_with(v)) && [" and ", " then ", ", "].iter().any(|j| low.contains(j))
}
/// The names in it: "click garlic, then the onions" → garlic, onions.
pub fn click_names(text: &str) -> Vec<String> {
    let verb = |t: &str| t.split_once(' ').filter(|(v, _)| ["click", "press", "tap", "hit"].iter().any(|x| v.eq_ignore_ascii_case(x))).map(|(_, r)| r.trim().to_string());
    let Some(rest) = verb(text.trim().trim_end_matches(['.', '!', '?'])) else { return Vec::new() };
    let mut w: Vec<String> = vec![String::new()];
    for x in rest.split_whitespace() {
        let end = x.ends_with(',');
        let x = x.trim_end_matches(',');
        if ["and", "then"].contains(&x.to_ascii_lowercase().as_str()) {
            w.push(String::new());
            continue;
        }
        let last = w.last_mut().unwrap();
        if !last.is_empty() {
            last.push(' ');
        }
        last.push_str(x);
        if end {
            w.push(String::new());
        }
    }
    w.iter().map(|n| verb(n).unwrap_or_else(|| n.clone())).map(|n| n.strip_prefix("the ").map_or(n.clone(), str::to_string)).filter(|n| !n.trim().is_empty()).collect()
}
/// "Don't close it" isn't "close it".
fn forbids(w: &[String]) -> bool {
    let w: Vec<&str> = w.iter().map(String::as_str).skip_while(|w| ["please", "hey", "no", "wait", "buddy", "and", "then", "but", "also", "so"].contains(w)).collect();
    let next = match w.as_slice() {
        ["don't" | "never", n, ..] | ["do", "not", n, ..] => n,
        _ => return false,
    };
    !["want", "need", "like", "have", "disturb"].iter().any(|p| next.starts_with(p))
}

pub(super) fn softmax(v: &[f32]) -> Vec<f32> {
    let top = v.iter().copied().fold(f32::MIN, f32::max);
    let e: Vec<f32> = v.iter().map(|x| (x - top).exp()).collect();
    let s: f32 = e.iter().sum();
    e.into_iter().map(|x| x / s).collect()
}
fn best(v: impl Iterator<Item = f32>) -> (usize, f32) {
    v.enumerate().fold((0, f32::MIN), |b, (i, x)| if x > b.1 { (i, x) } else { b })
}

/// ln(e^a + e^b + …)
fn log_sum(v: impl Iterator<Item = f32> + Clone) -> f32 {
    let m = v.clone().fold(f32::NEG_INFINITY, f32::max);
    if m.is_finite() { m + v.map(|x| (x - m).exp()).sum::<f32>().ln() } else { m }
}

/// The likeliest run of tags, not each word's by itself ("the" can't be all there is to a message), and how sure
/// of each. `e`: words × tags, the log of how likely; `go`: see Labels::flow. (model.py's flow())
fn run_of_tags(e: &[Vec<f32>], go: &[Vec<f32>]) -> Vec<(usize, f32)> {
    let n = go.len() - 1;
    let first: Vec<f32> = (0..n).map(|b| e[0][b] + go[n][b]).collect();
    // ahead: all the ways up to here; the best one, and where it came from
    let (mut ahead, mut top, mut from) = (vec![first.clone()], first, Vec::new());
    for x in &e[1..] {
        let last = ahead.last().unwrap();
        let all = (0..n).map(|b| x[b] + log_sum((0..n).map(|a| last[a] + go[a][b]))).collect();
        let b: Vec<(usize, f32)> = (0..n).map(|b| best((0..n).map(|a| top[a] + go[a][b]))).collect();
        top = (0..n).map(|k| b[k].1 + x[k]).collect();
        from.push(b);
        ahead.push(all);
    }
    let mut k = best((0..n).map(|a| top[a] + go[a][n])).0;
    let mut path = vec![k];
    for b in from.iter().rev() {
        k = b[k].0;
        path.push(k);
    }
    let mut after: Vec<f32> = (0..n).map(|a| go[a][n]).collect();
    let z = log_sum((0..n).map(|a| ahead[e.len() - 1][a] + after[a]));
    // (path is last word first, and so is this)
    let mut out: Vec<(usize, f32)> = Vec::new();
    for (i, k) in (0..e.len()).rev().zip(path) {
        out.push((k, (ahead[i][k] + after[k] - z).exp()));
        after = (0..n).map(|a| log_sum((0..n).map(|b| go[a][b] + e[i][b] + after[b]))).collect();
    }
    out.reverse();
    out
}

/// A word in the pieces the model knows (WordPiece: the longest that fits, again and again).
pub(super) fn pieces(vocab: &HashMap<String, i64>, w: &str, out: &mut Vec<i64>) {
    let unknown = vocab.get("[UNK]").copied().unwrap_or(100);
    // (words() left nothing but ASCII)
    for run in w.split_inclusive(['\'', '%']).flat_map(|r| match r.strip_suffix(['\'', '%']) {
        Some(a) => [a, &r[a.len()..]],
        None => [r, ""],
    }) {
        let (start, mut i) = (out.len(), 0);
        while i < run.len() {
            let hit = (i + 1..=run.len()).rev().find_map(|j| vocab.get(&if i == 0 { run[..j].to_string() } else { format!("##{}", &run[i..j]) }).map(|v| (j, *v)));
            let Some((j, v)) = hit else {
                out.truncate(start);
                out.push(unknown);
                break;
            };
            out.push(v);
            i = j;
        }
    }
}

impl Small {
    pub fn open(dir: &Path, lib: &Path) -> Result<Small, String> {
        let read = |n: &str| std::fs::read_to_string(dir.join(n)).map_err(|e| format!("{n}: {e}"));
        let vocab = read("vocab.txt")?.lines().enumerate().map(|(i, w)| (w.to_string(), i as i64)).collect();
        let l = serde_json::from_str(&read("labels.json")?).map_err(|e| format!("labels.json: {e}"))?;
        Ok(Small { ort: Ort::open(lib, &dir.join("orders.onnx"), 1)?, vocab, l })
    }

    /// Everything it comes to, a step at a time; each part of a long order is read by itself.
    pub fn plan(&self, text: &str) -> Result<Vec<Step>, String> {
        // longer than it can read: half a task done is worse than none, so all of it is the big model's
        let at = words_at(text);
        if at.len() > MOST_WORDS {
            return Ok(vec![unread(text)]);
        }
        let whole = self.guess(text)?;
        let next: Vec<&str> = whole.slots.iter().filter(|s| s.0 == "next").map(|s| s.1.as_str()).collect();
        if whole.intent != "multi" || next.is_empty() {
            return Ok(vec![whole]);
        }
        let later: usize = next.iter().map(|n| words(n).len()).sum();
        // (all of it "a later order", and no first one: not read right)
        let Some(first) = before(text, &at, later) else { return Ok(vec![unread(text)]) };
        let mut steps = Vec::new();
        for part in [first].into_iter().chain(next) {
            let mut s = self.guess(part)?;
            s.sure = s.sure.min(whole.sure);
            // (a part that's several again: not read right)
            steps.push(if s.intent == "multi" { Step { intent: "pc".into(), slots: Vec::new(), sure: 0.0, ..s } } else { s });
        }
        if steps.iter().filter(|s| !aside(s)).count() > 1 {
            steps.retain(|s| !aside(s));
        }
        // "tell me when it's done and then shut down": the rest may be meant for then, not for now
        if steps[..steps.len() - 1].iter().any(|s| ["watch", "remind"].contains(&s.intent.as_str())) {
            return Ok(vec![unread(text)]);
        }
        Ok(steps)
    }

    /// The whole of it as one action.
    fn guess(&self, text: &str) -> Result<Step, String> {
        let at = words_at(text);
        let mut w: Vec<String> = at.iter().map(|w| w.0.clone()).collect();
        if w.is_empty() {
            w.push("um".into());
        }
        let id = |n: &str| self.vocab.get(n).copied().ok_or(format!("vocab.txt has no {n}"));
        let (mut ids, mut starts) = (vec![id("[CLS]")?], Vec::new());
        for x in &w {
            starts.push(ids.len() as i64);
            pieces(&self.vocab, x, &mut ids);
        }
        // (few words, but long or strange ones: the last of them wouldn't be read)
        if ids.len() > MOST_PIECES + 1 {
            return Ok(unread(text));
        }
        ids.push(id("[SEP]")?);
        let (t, n) = (ids.len() as i64, starts.len());
        let mut r = self.ort.run(&mut [(c"ids", &mut ids, [1, t]), (c"mask", &mut vec![1; t as usize], [1, t]), (c"at", &mut starts, [1, n as i64])], &[(c"intent", self.l.intents.len()), (c"tags", n * self.l.tags.len())])?;
        let (b, a) = (r.remove(1), r.remove(0));
        let (i, c) = best(softmax(&a).into_iter());
        let intent = self.l.intents[i].clone();
        let none = Vec::new();
        let takes = self.l.takes.get(&intent).unwrap_or(&none);
        // (which slot, its first word, its last)
        let (mut least, mut runs): (f32, Vec<(&str, usize, usize)>) = (1.0, Vec::new());
        let mut last = "";
        let can: Vec<bool> = self.l.tags.iter().map(|t| t == "O" || takes.iter().any(|s| *s == t[2..])).collect();
        let odds = b.chunks(self.l.tags.len()).map(softmax);
        let tags: Vec<(usize, f32)> = if self.l.flow.len() == can.len() + 1 {
            run_of_tags(&odds.map(|t| t.iter().zip(&can).map(|(p, c)| if *c { p.max(1e-30).ln() } else { -1e4 }).collect()).collect::<Vec<_>>(), &self.l.flow)
        } else {
            odds.map(|t| best(t.iter().zip(&can).map(|(p, c)| if *c { *p } else { 0.0 }))).collect()
        };
        for (k, (j, p)) in tags.into_iter().enumerate() {
            // which side of a cut "and then" is on changes nothing
            if intent != "multi" || !LINK.contains(&w[k].as_str()) {
                least = least.min(p);
            }
            match self.l.tags[j].split_once('-') {
                Some(("I", s)) if s == last => runs.last_mut().unwrap().2 = k,
                Some((_, s)) => {
                    runs.push((s, k, k));
                    last = s;
                }
                None => last = "",
            }
        }
        // a slot said in two places: the longest. (every later order is one of its own)
        let mut slots: Vec<(String, String)> = Vec::new();
        for (s, a, z) in &runs {
            let longest = runs.iter().filter(|r| r.0 == *s).map(|r| r.2 - r.1).max() == Some(z - a);
            if *s == "next" || longest && !slots.iter().any(|x| x.0 == *s) {
                slots.push((s.to_string(), at.get(*a).zip(at.get(*z)).map_or(String::new(), |(a, z)| text[a.1.start..z.1.end].to_string())));
            }
        }
        let looks = self.l.looks.contains(&intent);
        let mut g = Step { said: text.to_string(), sure: if intent == "pc" || intent == "chat" { c } else { c * least }, slots, intent };
        if !looks && (!["remind", "watch", "multi"].contains(&g.intent.as_str()) && !self.l.told.contains(&g.intent) && question(&w) || !["remind", "type", "multi"].contains(&g.intent.as_str()) && forbids(&w)) {
            g = Step { intent: "pc".into(), slots: Vec::new(), sure: 0.0, ..g };
        }
        if self.l.must.get(&g.intent).is_some_and(|m| !g.slots.iter().any(|s| s.0 == *m)) {
            g.sure = 0.0;
        }
        Ok(g)
    }
}

/// Not his to do: the big model reads it.
fn unread(text: &str) -> Step {
    Step { said: text.to_string(), intent: "pc".into(), slots: Vec::new(), sure: 0.0 }
}

/// The text without its last `later` words. None: nothing would be left.
fn before<'a>(text: &'a str, at: &[(String, std::ops::Range<usize>)], later: usize) -> Option<&'a str> {
    let last = at.len().checked_sub(later + 1)?;
    Some(&text[at[0].1.start..at[last].1.end])
}

/// Not something to do, in the middle of a task: "I'll do the essay tomorrow". A question is never one, nor a change of mind.
fn aside(s: &Step) -> bool {
    const NOT: &[&str] = &[
        "tell", "what", "who", "why", "how", "when", "where", "explain", "joke", "story", "write", "say", "send", "ask", "don't", "not", "no", "never", "cancel", "stop", "wait", "instead", "only", "if", "unless", "until",
        "except", "but",
    ];
    let w = words(&s.said);
    s.intent == "chat" && !question(&w) && !w.iter().any(|x| NOT.contains(&x.as_str()))
}

/// The way model.py writes it, to compare.
impl std::fmt::Display for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:.2} {}", self.sure, self.intent)?;
        self.slots.iter().try_for_each(|(k, v)| write!(f, " | {k}={}", words(v).join(" ")))
    }
}

/// For the word log: "0.99 open | app=word + 0.98 new_doc".
pub fn written(steps: &[Step]) -> String {
    steps.iter().map(Step::to_string).collect::<Vec<_>>().join(" + ")
}

/// In the listener's process: the model, once it's loaded (a moment, on a thread of its own).
static READER: std::sync::OnceLock<Small> = std::sync::OnceLock::new();
/// `tell`: how the app hears that it couldn't start (it goes in the word log).
pub fn start(tell: fn(serde_json::Value)) {
    let Some(d) = dir() else { return };
    std::thread::spawn(move || match Small::open(&d, &super::ears::dir().join("bin").join("onnxruntime.dll")) {
        Ok(m) => {
            let _ = m.plan("open notepad and type hello");
            let _ = READER.set(m);
        }
        Err(e) => tell(serde_json::json!({ "ev": "small", "text": format!("didn't start: {e}") })),
    });
}
/// What these words come to. Empty: it isn't here, or not loaded yet.
pub fn read(text: &str) -> Vec<Step> {
    READER.get().and_then(|m| m.plan(&super::voice::mend(text)).ok()).unwrap_or_default()
}
/// He'd do something for this at once, and it's more than a look: worth hearing twice.
pub fn would_act(text: &str) -> bool {
    let s = read(text);
    !s.is_empty() && s.iter().all(super::tasks::mine) && !s.iter().all(super::tasks::harmless)
}
/// The second hearing came to something else: no longer sure enough to just do it, so he asks. (Not
/// where he has no words to ask it in: that would only hand it to the big model.)
pub fn doubt(steps: &mut [Step], other: &[Step]) {
    let same = |a: &str, b: &str| {
        use super::{callname::plain, tasks::number};
        plain(a) == plain(b) || number(a).is_some_and(|n| number(b) == Some(n))
    };
    let agree = steps.len() == other.len() && steps.iter().zip(other).all(|(a, b)| a.intent == b.intent && a.slots.len() == b.slots.len() && a.slots.iter().zip(&b.slots).all(|(x, y)| x.0 == y.0 && same(&x.1, &y.1)));
    if !agree && steps.iter().all(|s| super::tasks::question(s).is_some()) {
        for s in steps.iter_mut() {
            s.sure = s.sure.min(0.9);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(t: &str) -> Vec<String> {
        words(t)
    }

    #[test]
    fn two_hearings_that_differ_are_asked_about() {
        let s = |i: &str, k: &str, v: &str| vec![Step { said: String::new(), intent: i.into(), slots: if k.is_empty() { vec![] } else { vec![(k.into(), v.into())] }, sure: 0.99 }];
        let after = |mut a: Vec<Step>, b: Vec<Step>| {
            doubt(&mut a, &b);
            a[0].sure
        };
        assert_eq!(after(s("volume_set", "n", "30"), s("volume_set", "n", "thirty")), 0.99);
        assert_eq!(after(s("win_close", "app", "Chrome"), s("win_close", "app", "chrome")), 0.99);
        assert_eq!(after(s("win_close", "app", "chrome"), s("win_close", "app", "word")), 0.9);
        assert_eq!(after(s("win_close", "app", "chrome"), s("open", "app", "chrome")), 0.9);
        assert_eq!(after(s("win_close", "app", "chrome"), Vec::new()), 0.9);
    }

    #[test]
    fn the_run_of_tags_is_the_likeliest_of_all_runs() {
        let mut seed = 7u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as f32 % 1000.0 / 300.0 - 2.0
        };
        const N: usize = 4;
        for words in 1..5usize {
            let e: Vec<Vec<f32>> = (0..words).map(|_| (0..N).map(|_| rnd()).collect()).collect();
            let go: Vec<Vec<f32>> = (0..=N).map(|_| (0..=N).map(|_| rnd()).collect()).collect();
            let all: Vec<(Vec<usize>, f32)> = (0..N.pow(words as u32))
                .map(|mut x| (0..words).map(|_| { let d = x % N; x /= N; d }).collect::<Vec<_>>())
                .map(|p| { let s = go[N][p[0]] + go[p[words - 1]][N] + (0..words).map(|i| e[i][p[i]]).sum::<f32>() + p.windows(2).map(|w| go[w[0]][w[1]]).sum::<f32>(); (p, s.exp()) })
                .collect();
            let sum: f32 = all.iter().map(|x| x.1).sum();
            let top = all.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
            for (i, (k, p)) in run_of_tags(&e, &go).into_iter().enumerate() {
                assert_eq!(k, top.0[i]);
                let want: f32 = all.iter().filter(|x| x.0[i] == k).map(|x| x.1).sum::<f32>() / sum;
                assert!((p - want).abs() < 1e-3, "{p} {want}");
            }
        }
    }

    #[test]
    fn asking_and_forbidding_arent_ordering() {
        for t in ["is bluetooth on", "so what's using my ram", "can you hear me", "how do i change a font"] {
            assert!(question(&w(t)), "{t}");
        }
        for t in ["can you mute it", "when it finishes tell me", "why don't you turn it off", "close chrome", "what"] {
            assert!(!question(&w(t)), "{t}");
        }
        assert!(forbids(&w("no don't close it")) && forbids(&w("Please do not restart")));
        for t in ["don't close the window", "Do not close Chrome.", "never close this", "don't mute", "dont mute", "please don't turn off bluetooth", "no don't close it", "don't set a timer", "don't send it"] {
            assert!(only_forbids(t), "{t}");
        }
        for t in ["don't close it minimize it", "don't forget to call mum", "don't let me forget the oven", "don't restart", "don't disturb me", "don't want that", "I don't know", "why don't you mute it", "close the window", "don't mute it just turn it down", "not", "don't", ""] {
            assert!(!only_forbids(t), "{t}");
        }
        assert!(!forbids(&w("don't want them to hear this mute my mic")) && !forbids(&w("don't")) && !forbids(&w("close it")));
        assert_eq!(w("It’s 50% – OK?"), ["it's", "50", "%", "ok"]);
        let t = "Type Dear Anna, é ok";
        assert_eq!(words_at(t).iter().map(|w| &t[w.1.clone()]).collect::<Vec<_>>(), ["Type", "Dear", "Anna", "ok"]);
    }

    #[test]
    fn a_bad_split_or_a_long_order_is_safe() {
        let t = "Open Word and type hi";
        let at = words_at(t);
        assert_eq!(before(t, &at, 3), Some("Open Word"));
        assert_eq!(before(t, &at, 5), None);
        assert_eq!(before(t, &at, 9), None);
        assert_eq!(before("", &[], 0), None);
        assert_eq!(words(&"word ".repeat(120)).len(), 120);
    }

    #[test]
    fn asides_arent_steps() {
        let s = |t: &str, i: &str| Step { said: t.into(), intent: i.into(), slots: Vec::new(), sure: 0.9 };
        for t in ["I'll do the essay tomorrow", "now", "and let's start learning", "for me"] {
            assert!(aside(&s(t, "chat")), "{t}");
        }
        // a question, something to say, a change of mind: those he mustn't pass over
        for t in ["what's the capital of France", "and tell me a joke", "no don't", "but only if it's raining", "actually wait"] {
            assert!(!aside(&s(t, "chat")), "{t}");
        }
        assert!(!aside(&s("mute it", "mute")));
    }

    /// Says the same as model.py? ORDERS_DIR: the model's folder, ORT_DLL: onnxruntime.dll,
    /// ORDERS_IN: an order a line, ORDERS_OUT: where the answers go. ml/orders/README.md.
    #[test]
    #[ignore]
    fn same_as_python() {
        let v = |n: &str| PathBuf::from(std::env::var(n).unwrap());
        let m = Small::open(&v("ORDERS_DIR"), &v("ORT_DLL")).unwrap();
        let t = std::time::Instant::now();
        let (mut out, mut n) = (String::new(), 0);
        for l in std::fs::read_to_string(v("ORDERS_IN")).unwrap().lines() {
            out += &format!("{}\n", written(&m.plan(l).unwrap()));
            n += 1;
        }
        println!("{n} orders, {:.1} ms each", t.elapsed().as_secs_f32() * 1000.0 / n as f32);
        std::fs::write(v("ORDERS_OUT"), out).unwrap();
        // too long for it: none of it, not its first 80 words
        let long = format!("open notepad and type {} and then close it", "hello ".repeat(90));
        let got = m.plan(&long).unwrap();
        assert!(got.len() == 1 && got[0].sure == 0.0 && got[0].said == long);
        assert_eq!(m.plan(&"supercalifragilistic ".repeat(40)).unwrap()[0].sure, 0.0);
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("words_at", |t| { let _ = words_at(t); }),
            ("words", |t| { let _ = words(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
