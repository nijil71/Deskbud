//! Auto-fix: obvious typos are corrected as you type ("how is teh day" → "the" when you press space).
//!
//! Keys come from the same Raw Input listener as the text shortcuts (input.rs → expand.rs's key-to-
//! character code). Only the last few characters are kept, in memory. When a word ends (space or
//! . , ? ! ; :), Windows' own spell checker looks at it, and it's replaced only when the fix is
//! nearly certain (rule "S" from the Dec 2026 offline test: about 60% of typos fixed, 0.4% wrong):
//!   • a lowercase word of 3+ letters, letters only (no code, names, ALL CAPS, slang like "pls")
//!   • the UK, US and Indian English dictionaries all reject it
//!   • exactly one real word is one keystroke away (a swap, an extra, a missing or a wrong letter)
//! Plus "i" → "I" and "i'm" → "I'm".
//!
//! Only in browsers (search bars, web forms); never in other apps, password boxes or Deskbud itself.
//! Backspace right after a fix puts your word back, just that once. Undo the same word twice and it's
//! never touched again (kept in %LOCALAPPDATA%\Deskbud\autofix-keep.txt; Writing help lists those
//! words and can drop one). Ctrl+Alt+Shift+F turns it on and off.
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use crate::sync::Mutex;
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// Bumped on every key and click, so a fix that's no longer at the caret is dropped.
static GEN: AtomicU64 = AtomicU64::new(0);

const VK_BACK: u16 = 0x08;
const STALE: Duration = Duration::from_secs(5);
const UNDO_WINDOW: Duration = Duration::from_secs(8);

/// Where it works: browsers. Teams (and the new Outlook, same engine) already auto-correct, and two
/// fixers on one word would fight.
const APPS: &[&str] = &["msedge.exe", "chrome.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "arc.exe"];

const SLANG: &str = "pls plz thx ty np btw idk imo imho lgtm wfh eod eta fyi asap tbh omg lol lmk brb afk ok okay ya yep yup nope \
gonna wanna gotta kinda sorta dunno ur api apis prs repo repos env envs prod dev devs config configs auth oauth async regex haha \
hahaha hmm ack nvm tmrw tmr mins secs pics docs dms qa figma postgres redis cron kubectl npm yarn pnpm vite";

enum Job {
    Word { word: String, boundary: char, cap: bool, fg: isize, gen: u64 },
    Undo { fixed: String, original: String, fg: isize, gen: u64 },
}

struct Undo {
    fixed: String,
    original: String,
    fg: isize,
    gen: u64,
    at: Instant,
}

struct State {
    buf: Vec<char>,
    fg: isize,
    last: Instant,
    tx: Option<mpsc::Sender<Job>>,
    undo: Option<Undo>,
}

fn st() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State { buf: Vec::new(), fg: 0, last: Instant::now(), tx: None, undo: None }))
}

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Deskbud")
}

pub fn enabled() -> bool {
    super::aicfg::has(super::aicfg::Feature::Autofix)
}

pub fn setup(app: &AppHandle) {
    let (tx, rx) = mpsc::channel::<Job>();
    st().lock().unwrap().tx = Some(tx);
    let a = app.clone();
    std::thread::spawn(move || worker(a, rx));
}

/// On or off, remembered in ai.json (Ctrl+Alt+Shift+F, Writing help, Settings).
pub fn set(app: &AppHandle, on: bool, tell: bool) {
    super::aicfg::update(app, &serde_json::json!({ "autofix": on }));
    if tell {
        say(app, if on { "Auto-fix is on. I'll fix obvious typos as you type in your browser." } else { "Auto-fix is off." });
    }
    super::textfx::emit_status(app);
}

fn say(app: &AppHandle, text: &str) {
    let _ = app.emit_to("main", "af:say", text);
}

pub fn on_click() {
    GEN.fetch_add(1, Ordering::Relaxed);
    if enabled() {
        let mut s = st().lock().unwrap();
        s.buf.clear();
        s.undo = None;
    }
}

fn is_boundary(c: char) -> bool {
    matches!(c, ' ' | '.' | ',' | '?' | '!' | ';' | ':')
}

/// A key went down (real keyboard). Called on the input thread: quick.
pub fn on_key(vk: u16, scan: u16) {
    let gen = GEN.fetch_add(1, Ordering::Relaxed) + 1;
    super::prewarm::on_key(vk); // pre-warm only counts keys (its own switch, separate from auto-fix)
    if !enabled() || crate::expand::is_modifier(vk) {
        return;
    }
    let fg = crate::win::foreground_hwnd();
    let mut s = st().lock().unwrap();
    if fg != s.fg || s.last.elapsed() > STALE {
        s.buf.clear();
        s.undo = None;
        s.fg = fg;
    }
    s.last = Instant::now();
    // the first key after a fix: Backspace undoes it, anything else keeps it
    if let Some(u) = s.undo.take() {
        if vk == VK_BACK && u.gen + 1 == gen && u.fg == fg && u.at.elapsed() < UNDO_WINDOW {
            s.buf.clear();
            s.buf.extend(u.original.chars());
            if let Some(tx) = &s.tx {
                let _ = tx.send(Job::Undo { fixed: u.fixed, original: u.original, fg, gen });
            }
            return;
        }
    }
    if vk == VK_BACK {
        s.buf.pop();
        return;
    }
    let shortcut = crate::expand::down(0x5B) || crate::expand::down(0x5C) || (crate::expand::down(0x12) && !crate::expand::down(0x11));
    let c = if shortcut { None } else { crate::expand::to_char(vk, scan, fg) };
    let Some(c) = c.filter(|c| !c.is_control()) else {
        s.buf.clear();
        return;
    };
    if is_boundary(c) {
        if let Some((word, cap)) = last_word(&s.buf) {
            if let Some(tx) = &s.tx {
                let _ = tx.send(Job::Word { word, boundary: c, cap, fg, gen });
            }
        }
    }
    s.buf.push(c);
    if s.buf.len() > 64 {
        let n = s.buf.len() - 64;
        s.buf.drain(..n);
    }
}

/// The word just finished, if it's only letters (and apostrophes) from a word start. `cap`: it may
/// be capitalised only because it starts a sentence.
fn last_word(buf: &[char]) -> Option<(String, bool)> {
    let start = buf.iter().rposition(|c| !(c.is_alphabetic() || *c == '\'')).map_or(0, |i| i + 1);
    let w = &buf[start..];
    if w.is_empty() {
        return None;
    }
    // something other than a space or punctuation before it ("a/teh", "x@teh", "foo-teh"): not a word start
    if start > 0 && !(buf[start - 1].is_whitespace() || matches!(buf[start - 1], '(' | '"')) {
        return None;
    }
    let before: String = buf[..start].iter().collect();
    let t = before.trim_end();
    // "for i in", "int i =": code, in a plain box
    if w == ['i'] && ["for", "int", "let", "var", "const", "while"].contains(&t.rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or("")) {
        return None;
    }
    let sentence_start = t.ends_with(['.', '?', '!']) && start > 0;
    Some((w.iter().collect(), sentence_start))
}

// ------------------------------------------------------------------ the rule

/// Restricted Damerau-Levenshtein (optimal string alignment) distance.
pub fn dist(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let c = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + c);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// What the spell checker said about a word.
pub enum Verdict {
    Fine,
    Replace(String),
    Suggest(Vec<String>),
}

/// Is `word` (as typed) safe to change, and to what? `check` asks the dictionaries.
pub fn decide(word: &str, cap: bool, keep: &HashSet<String>, check: impl Fn(&str) -> Verdict) -> Option<String> {
    let lower = word.to_lowercase();
    if word == "i" {
        return Some("I".into());
    }
    if let Some(rest) = lower.strip_prefix("i'") {
        if word.starts_with('i') && matches!(rest, "m" | "ll" | "ve" | "d") {
            return Some(format!("I'{rest}"));
        }
    }
    let n = word.chars().count();
    if n < 3 || !word.chars().all(|c| c.is_ascii_alphabetic() || c == '\'') {
        return None;
    }
    if word.chars().skip(1).any(|c| c.is_uppercase()) {
        return None; // camelCase, ALL CAPS
    }
    let first_upper = word.chars().next().is_some_and(|c| c.is_uppercase());
    if first_upper && !cap {
        return None; // a name
    }
    if keep.contains(&lower) || SLANG.split_whitespace().any(|s| s == lower) {
        return None;
    }
    let fixed = match check(&lower) {
        Verdict::Fine => return None,
        Verdict::Replace(r) => r,
        Verdict::Suggest(s) => {
            let first = s.first()?;
            if first.contains([' ', '-']) || first.chars().any(|c| c.is_uppercase()) || dist(&lower, &first.to_lowercase()) != 1 {
                return None;
            }
            // two words fit: don't guess. A name doesn't count as the other one: you typed in
            // lowercase ("abovr": "above", and "Abor", a place, left it unfixed; 2026-12-09)
            let name = |x: &str| x.chars().next().is_some_and(|c| c.is_uppercase());
            if s.iter().skip(1).any(|x| !x.contains(' ') && !name(x) && dist(&lower, &x.to_lowercase()) == 1) {
                return None;
            }
            first.clone()
        }
    };
    if fixed == lower || fixed.is_empty() {
        return None;
    }
    Some(if first_upper {
        let mut c = fixed.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or(fixed)
    } else {
        fixed
    })
}

// ------------------------------------------------------------------ worker

pub(super) struct Speller {
    main: windows::Win32::Globalization::ISpellChecker,
    others: Vec<windows::Win32::Globalization::ISpellChecker>,
}

impl Speller {
    pub(super) fn new() -> Option<Self> {
        use windows::core::HSTRING;
        use windows::Win32::Globalization::{ISpellCheckerFactory, SpellCheckerFactory};
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let f: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let make = |t: &str| -> Option<windows::Win32::Globalization::ISpellChecker> {
                let tag = HSTRING::from(t);
                if f.IsSupported(&tag).ok()?.as_bool() { f.CreateSpellChecker(&tag).ok() } else { None }
            };
            let mut all: Vec<_> = ["en-GB", "en-US", "en-IN"].iter().filter_map(|t| make(t)).collect();
            if all.is_empty() {
                return None;
            }
            let main = all.remove(0);
            Some(Speller { main, others: all })
        }
    }

    /// The first error the checker finds in `w`, if it covers the whole word.
    fn error(c: &windows::Win32::Globalization::ISpellChecker, w: &str) -> Option<windows::Win32::Globalization::ISpellingError> {
        use windows::core::HSTRING;
        unsafe {
            let en = c.Check(&HSTRING::from(w)).ok()?;
            let mut e = None;
            if en.Next(&mut e).is_err() {
                return None;
            }
            let e = e?;
            (e.StartIndex().ok()? == 0 && e.Length().ok()? as usize == w.encode_utf16().count()).then_some(e)
        }
    }

    pub(super) fn check(&self, w: &str) -> Verdict {
        use windows::core::{HSTRING, PWSTR};
        use windows::Win32::Globalization::{CORRECTIVE_ACTION_GET_SUGGESTIONS, CORRECTIVE_ACTION_REPLACE};
        use windows::Win32::System::Com::CoTaskMemFree;
        let Some(e) = Self::error(&self.main, w) else { return Verdict::Fine };
        if self.others.iter().any(|o| Self::error(o, w).is_none()) {
            return Verdict::Fine; // fine in US or Indian English
        }
        unsafe {
            let take = |p: PWSTR| -> String {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            };
            match e.CorrectiveAction() {
                Ok(a) if a == CORRECTIVE_ACTION_REPLACE => e.Replacement().map(take).map(Verdict::Replace).unwrap_or(Verdict::Fine),
                Ok(a) if a == CORRECTIVE_ACTION_GET_SUGGESTIONS => {
                    let mut out = Vec::new();
                    if let Ok(en) = self.main.Suggest(&HSTRING::from(w)) {
                        while out.len() < 5 {
                            let mut p = [PWSTR::null()];
                            let mut got = 0u32;
                            if en.Next(&mut p, Some(&mut got)).0 != 0 || got == 0 {
                                break;
                            }
                            out.push(take(p[0]));
                        }
                    }
                    Verdict::Suggest(out)
                }
                _ => Verdict::Fine,
            }
        }
    }
}

/// Words you undid twice: never fixed again. Shared by the worker and Writing help (af:forget).
fn keep() -> &'static Mutex<HashSet<String>> {
    static K: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    K.get_or_init(|| Mutex::new(load_keep()))
}

/// The words auto-fix leaves alone, sorted (for Writing help, and the words Fix keeps).
pub fn kept_words() -> Vec<String> {
    let mut v: Vec<String> = keep().lock().unwrap().iter().cloned().collect();
    v.sort();
    v
}

/// Fix this word again (Writing help's ×).
pub fn forget_word(app: &AppHandle, w: &str) {
    let mut k = keep().lock().unwrap();
    if k.remove(&w.to_lowercase()) {
        save_keep(&k);
    }
    drop(k);
    super::textfx::emit_status(app);
}

/// Undos of one word before it's left alone. The first only puts your word back that once: one
/// undo may mean "not here" or be a test (2026-12-09: one Backspace silently stopped "teh" being
/// fixed for good, and it looked broken). The second time, it learns.
const UNDOS_TO_LEARN: u8 = 2;

fn load_keep() -> HashSet<String> {
    std::fs::read_to_string(dir().join("autofix-keep.txt"))
        .map(|s| s.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

fn save_keep(keep: &HashSet<String>) {
    let mut v: Vec<&String> = keep.iter().collect();
    v.sort();
    let _ = std::fs::create_dir_all(dir());
    let _ = std::fs::write(dir().join("autofix-keep.txt"), v.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
}

/// Is the window one we work in, and is the focused box not a password box?
fn allowed_here(fg: isize, cache: &mut (isize, bool)) -> bool {
    if crate::win::is_own(fg) {
        return false;
    }
    if cache.0 != fg {
        let exe = crate::win::foreground().map(|w| crate::win::process_name(w.pid)).unwrap_or_default();
        *cache = (fg, APPS.contains(&exe.as_str()));
    }
    // (a tab can turn into a remote desktop in the same window: looked at each time)
    cache.1 && !crate::win::remote_window(fg) && types_english(fg) && !hands_off_box()
}

/// The keyboard is set to English there: a German or French word isn't a typo.
fn types_english(fg: isize) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let lang = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(windows::Win32::Foundation::HWND(fg as *mut _), None)) }.0 as usize & 0x3FF;
    lang == 0x09
}

/// The code boxes of the web's editors (Monaco, CodeMirror, Ace), by the class of the box.
fn code_box(class: &str) -> bool {
    let c = class.to_lowercase();
    ["monaco", "inputarea", "native-edit-context", "cm-content", "codemirror", "ace_text-input"].iter().any(|k| c.contains(k))
}

/// A password, or code: not a place to fix words.
fn hands_off_box() -> bool {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
    unsafe {
        let Ok(auto) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else { return false };
        let Ok(el) = auto.GetFocusedElement() else { return false };
        el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(true) || el.CurrentClassName().is_ok_and(|c| code_box(&c.to_string()))
    }
}

fn backspaces(n: usize) -> Vec<windows::Win32::UI::Input::KeyboardAndMouse::INPUT> {
    (0..n).flat_map(|_| [crate::expand::vk(VK_BACK, false), crate::expand::vk(VK_BACK, true)]).collect()
}

fn worker(app: AppHandle, rx: mpsc::Receiver<Job>) {
    let Some(sp) = Speller::new() else { return };
    let mut undos: std::collections::HashMap<String, u8> = std::collections::HashMap::new();
    let mut cache = (0isize, false);
    while let Ok(job) = rx.recv() {
        match job {
            Job::Word { word, boundary, cap, fg, gen } => {
                let Some(fixed) = decide(&word, cap, &keep().lock().unwrap(), |w| sp.check(w)) else { continue };
                if !allowed_here(fg, &mut cache) {
                    continue;
                }
                // the boundary key may have needed Shift (? ! :)
                crate::win::wait_keys_released(&[0x10, 0x11, 0x12], Duration::from_millis(300));
                let mut s = st().lock().unwrap();
                // typed on, clicked, or switched windows since: the word isn't at the caret any more
                if GEN.load(Ordering::Relaxed) != gen || crate::win::foreground_hwnd() != fg {
                    continue;
                }
                let mut seq = backspaces(word.chars().count() + 1);
                seq.extend(crate::expand::typed(&format!("{fixed}{boundary}")));
                crate::expand::send(&seq);
                let n = s.buf.len();
                let w = word.chars().count() + 1;
                if n >= w {
                    s.buf.truncate(n - w);
                    s.buf.extend(fixed.chars());
                    s.buf.push(boundary);
                }
                s.undo = Some(Undo { fixed: fixed.clone(), original: word.clone(), fg, gen, at: Instant::now() });
                drop(s);
                super::textfx::count(&app, 0, 1);
                say(&app, &format!("{word} → {fixed}  ·  Backspace puts it back"));
            }
            Job::Undo { fixed, original, fg, gen } => {
                // let your Backspace remove the space first
                std::thread::sleep(Duration::from_millis(40));
                if GEN.load(Ordering::Relaxed) != gen || crate::win::foreground_hwnd() != fg {
                    continue;
                }
                let mut seq = backspaces(fixed.chars().count());
                seq.extend(crate::expand::typed(&original));
                crate::expand::send(&seq);
                super::textfx::count(&app, 0, -1); // that fix didn't count
                let lower = original.to_lowercase();
                let n = undos.entry(lower.clone()).or_insert(0);
                *n += 1;
                if *n >= UNDOS_TO_LEARN {
                    let mut k = keep().lock().unwrap();
                    if k.insert(lower) {
                        save_keep(&k);
                    }
                    drop(k);
                    super::textfx::emit_status(&app);
                    say(&app, &format!("Okay, I'll leave \"{original}\" alone from now on. Writing help can change that."));
                } else {
                    say(&app, &format!("Put back \"{original}\", just this once."));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(w: &str) -> Verdict {
        match w {
            "teh" => Verdict::Suggest(vec!["the".into(), "teeth".into()]),
            "chekc" => Verdict::Suggest(vec!["check".into(), "checks".into()]),
            "rety" => Verdict::Suggest(vec!["retry".into(), "rely".into()]),
            "figmaa" => Verdict::Suggest(vec!["Figma".into()]),
            "adres" => Verdict::Suggest(vec!["dares".into(), "address".into()]),
            "abovr" => Verdict::Suggest(vec!["above".into(), "abort".into(), "Abor".into()]),
            _ => Verdict::Fine,
        }
    }

    #[test]
    fn fixes_only_sure_typos() {
        let k = HashSet::new();
        assert_eq!(decide("teh", false, &k, fake).as_deref(), Some("the"));
        assert_eq!(decide("chekc", false, &k, fake).as_deref(), Some("check"));
        assert_eq!(decide("rety", false, &k, fake), None, "retry and rely both fit");
        assert_eq!(decide("abovr", false, &k, fake).as_deref(), Some("above"), "a name one letter off isn't a rival");
        assert_eq!(decide("figmaa", false, &k, fake), None, "suggestion is a name");
        assert_eq!(decide("Teh", false, &k, fake), None, "capitalised mid-sentence: a name");
        assert_eq!(decide("Teh", true, &k, fake).as_deref(), Some("The"), "sentence start");
        assert_eq!(decide("tEh", false, &k, fake), None);
        assert_eq!(decide("pls", false, &k, fake), None);
        assert_eq!(decide("i", false, &k, fake).as_deref(), Some("I"));
        assert_eq!(decide("i'm", false, &k, fake).as_deref(), Some("I'm"));
        let k: HashSet<String> = ["teh".to_string()].into();
        assert_eq!(decide("teh", false, &k, fake), None, "undone once, left alone");
    }

    #[test]
    fn finds_the_word_just_typed() {
        let b = |s: &str| s.chars().collect::<Vec<_>>();
        assert_eq!(last_word(&b("how is teh")), Some(("teh".into(), false)));
        assert_eq!(last_word(&b("done. Teh")), Some(("Teh".into(), true)));
        assert_eq!(last_word(&b("teh")), Some(("teh".into(), false)));
        assert_eq!(last_word(&b("see a/teh")), None);
        assert_eq!(last_word(&b("v2teh")), None);
        assert_eq!(last_word(&b("hi ")), None);
        assert_eq!(last_word(&b("so i")), Some(("i".into(), false)));
        assert_eq!(last_word(&b("for i")), None);
        assert_eq!(last_word(&b("for (let i")), None);
        assert!(code_box("inputarea monaco-mouse-cursor-text") && code_box("cm-content") && !code_box("editable") && !code_box(""));
    }

    #[test]
    fn edit_distance() {
        assert_eq!(dist("teh", "the"), 1);
        assert_eq!(dist("tomorow", "tomorrow"), 1);
        assert_eq!(dist("adres", "address"), 2);
    }

    /// Needs Windows' English dictionaries (a desktop PC; CI's server image doesn't have them):
    /// `cargo test --lib ai::autofix::tests::real_dictionaries -- --ignored`
    #[test]
    #[ignore]
    fn real_dictionaries_agree_with_the_offline_test() {
        let Some(sp) = Speller::new() else { return };
        let k = HashSet::new();
        let d = |w: &str| decide(w, false, &k, |x| sp.check(x));
        assert_eq!(d("teh").as_deref(), Some("the"));
        assert_eq!(d("adn").as_deref(), Some("and"));
        assert_eq!(d("tomorow").as_deref(), Some("tomorrow"));
        assert_eq!(d("abovr").as_deref(), Some("above"));
        assert_eq!(d("atlst"), None, "\"at least\" is too far to guess");
        assert_eq!(d("colour"), None, "British spelling is fine");
        assert_eq!(d("recognise"), None);
        assert_eq!(d("api"), None);
        assert_eq!(d("standup"), None);
    }
}
