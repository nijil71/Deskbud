//! Fix keeps your own words. The model "corrects" names, jargon and Manglish it doesn't know
//! ("machane" → "Manche", "sprintly" → "Sprint.ly", 2026-12-09), and telling it which words to
//! leave alone made it worse (see the keep-list benchmark in local-llm-findings). So the prompt
//! stays as it is, and after the model answers, its words are lined up with yours. A word it
//! swapped for another is put back when:
//!   • you taught auto-fix to leave it alone, or it's in your Windows dictionary, or
//!   • Windows doesn't know your word, and the model's word isn't one of Windows' own
//!     suggestions for it (a real typo, "tomorow" → "tomorrow", stays fixed).
//! Words Windows knows are never put back: those are grammar fixes (their → they're).
//! Only one-for-one swaps are looked at, and only between similar words.
use super::autofix::{dist, Verdict};
use std::collections::HashSet;

/// The word inside a token, without the punctuation around it: `(byte start, byte end)` in `t`.
fn core(t: &str) -> (usize, usize) {
    let keep = |c: char| c.is_alphanumeric() || c == '\'' || c == '’';
    let s = t.find(keep).unwrap_or(t.len());
    let e = t.rfind(keep).map(|i| i + t[i..].chars().next().map_or(1, char::len_utf8)).unwrap_or(s);
    (s, e.max(s))
}

/// Whitespace-separated tokens of `s` as byte spans.
fn tokens(s: &str) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(b)) => {
                v.push((b, i));
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(b) = start {
        v.push((b, s.len()));
    }
    v
}

fn key(s: &str) -> String {
    s.to_lowercase().replace('’', "'")
}

/// The model's answer `out` for your `original`, with the words `protect(yours, its)` says were
/// yours put back. Capitals the model added at a sentence start stay.
pub fn restore(original: &str, out: &str, protect: impl Fn(&str, &str) -> bool) -> (String, Vec<(String, String)>) {
    let a: Vec<&str> = tokens(original).into_iter().map(|(s, e)| &original[s..e]).collect();
    let bs = tokens(out);
    let ka: Vec<String> = a.iter().map(|t| { let (s, e) = core(t); key(&t[s..e]) }).collect();
    let kb: Vec<String> = bs.iter().map(|&(s, e)| { let t = &out[s..e]; let (x, y) = core(t); key(&t[x..y]) }).collect();
    // longest common subsequence of the words
    let (n, m) = (ka.len(), kb.len());
    let mut l = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            l[i][j] = if ka[i] == kb[j] { l[i + 1][j + 1] + 1 } else { l[i + 1][j].max(l[i][j + 1]) };
        }
    }
    let mut pairs = Vec::new(); // (your word index, its token index) for one-for-one swaps
    let (mut i, mut j, mut gi, mut gj) = (0, 0, 0, 0);
    let flush = |gi: usize, i: usize, gj: usize, j: usize, pairs: &mut Vec<(usize, usize)>| {
        if i - gi == j - gj {
            pairs.extend((gi..i).zip(gj..j));
        }
    };
    while i < n && j < m {
        if ka[i] == kb[j] {
            flush(gi, i, gj, j, &mut pairs);
            i += 1;
            j += 1;
            gi = i;
            gj = j;
        } else if l[i + 1][j] >= l[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    flush(gi, n, gj, m, &mut pairs);

    let mut fixes: Vec<(usize, usize, String)> = Vec::new();
    let mut put_back = Vec::new();
    for (ai, bi) in pairs {
        let (s, e) = core(a[ai]);
        let yours = &a[ai][s..e];
        let (bs0, be0) = bs[bi];
        let tok = &out[bs0..be0];
        let (x, y) = core(tok);
        let its = &tok[x..y];
        if yours.is_empty() || its.is_empty() || key(yours) == key(its) || !protect(yours, its) {
            continue;
        }
        let up = its.chars().next().is_some_and(char::is_uppercase) && yours.chars().next().is_some_and(char::is_lowercase);
        let word = if up {
            let mut c = yours.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        } else {
            yours.to_string()
        };
        put_back.push((its.to_string(), word.clone()));
        fixes.push((bs0 + x, bs0 + y, word));
    }
    let mut r = out.to_string();
    for (s, e, w) in fixes.into_iter().rev() {
        r.replace_range(s..e, &w);
    }
    (r, put_back)
}

/// Was `yours` yours, so the model's `its` should go? `keep` holds the words you keep (lowercase);
/// `check` asks Windows' dictionaries about a word.
pub fn is_yours(yours: &str, its: &str, keep: &HashSet<String>, check: impl Fn(&str) -> Verdict) -> bool {
    let (y, i) = (key(yours), key(its));
    let flat = |s: &str| s.chars().filter(|&c| c != '\'').collect::<String>();
    if flat(&y) == flat(&i) {
        return false; // dont → don't
    }
    if y.ends_with("nt") && i.ends_with("n't") {
        return false; // she dont → she doesn't
    }
    // a one-for-one pair that isn't a near-miss is the model rewording, not a fix of this word
    // (an expansion counts as a near-miss: repro → reproduce, infra → infrastructure)
    let n = y.chars().count();
    if dist(&y, &flat(&i)) > (n / 2).max(3) && !i.starts_with(&y) {
        return false;
    }
    if keep.contains(&y) {
        return true;
    }
    if !y.chars().all(|c| c.is_alphabetic() || c == '\'') {
        return true; // v2, kube-proxy, api_key: not the model's to spell
    }
    match check(&y) {
        Verdict::Fine => false,
        Verdict::Replace(r) => key(&r) != i,
        Verdict::Suggest(s) => !s.iter().any(|x| key(x) == i),
    }
}

/// Your words to keep: the ones auto-fix learned, and the ones you added to Windows' dictionary
/// ("Add to dictionary" anywhere, %APPDATA%\Microsoft\Spelling\*\default.dic).
pub fn kept() -> HashSet<String> {
    let mut k: HashSet<String> = super::autofix::kept_words().into_iter().collect();
    let root = std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Microsoft").join("Spelling");
    if let Ok(dirs) = std::fs::read_dir(root) {
        for d in dirs.flatten() {
            if let Ok(b) = std::fs::read(d.path().join("default.dic")) {
                // UTF-16 LE with a BOM, as Windows writes it, or plain UTF-8
                let s = if b.starts_with(&[0xFF, 0xFE]) {
                    String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
                } else {
                    String::from_utf8_lossy(&b).into_owned()
                };
                k.extend(s.lines().map(|l| key(l.trim().trim_start_matches('\u{feff}'))).filter(|l| !l.is_empty() && !l.starts_with('#')));
            }
        }
    }
    k
}

/// `out`, the model's fix of `original`, with your words put back. Without a spell checker it's
/// returned as it is. Runs on a thread of its own (the spell checker is COM).
pub fn keep_yours(original: &str, out: &str) -> (String, Vec<(String, String)>) {
    let (o, t) = (original.to_string(), out.to_string());
    std::thread::spawn(move || {
        let Some(sp) = super::autofix::Speller::new() else { return (t.clone(), Vec::new()) };
        let keep = kept();
        restore(&o, &t, |y, i| is_yours(y, i, &keep, |w| sp.check(w)))
    })
    .join()
    .unwrap_or_else(|_| (out.to_string(), Vec::new()))
}

/// The small words grammar is made of. Another one here, or one less, isn't another meaning. (English;
/// in other languages a fix may only change a word's form, or it's done the careful way.)
const SMALL: &[&str] = &[
    "a", "an", "the", "to", "too", "two", "of", "off", "for", "since", "from", "at", "on", "in", "by", "with", "about", "is", "are", "was", "were", "be", "been", "being", "am", "has", "have", "had", "do", "does", "did", "will", "would", "that", "which", "who", "whose", "who's", "whom", "it", "it's", "its",
    "there", "there's", "their", "they're", "theirs", "your", "you're", "yours", "than", "then", "i", "i'm", "i've", "me", "as", "so", "and", "go", "goes", "going", "gone", "went", "much", "many", "this", "these", "those",
];
fn plain_words(s: &str) -> Vec<String> {
    tokens(s).into_iter().map(|(a, b)| { let t = &s[a..b]; let (x, y) = core(t); key(&t[x..y]) }).filter(|w| !w.is_empty()).collect()
}
/// Did a fix of this sentence only mend it? Not when it says it in other words ("nothing was missing"
/// → "everything was in order"), or changes a number or a "not".
pub fn only_mended(yours: &str, its: &str) -> bool {
    let (a, b) = (plain_words(yours), plain_words(its));
    let numbers = |v: &[String]| { let mut n: Vec<String> = v.iter().filter(|w| w.chars().any(|c| c.is_ascii_digit())).cloned().collect(); n.sort(); n };
    let nots = |v: &[String]| v.iter().filter(|w| ["not", "no", "never", "none", "nothing", "nobody", "neither", "nor", "cannot", "without"].contains(&w.as_str()) || w.ends_with("n't") || ["dont", "cant", "wont", "didnt", "doesnt", "isnt", "arent", "wasnt", "werent", "havent", "hasnt", "hadnt", "wouldnt", "couldnt", "shouldnt"].contains(&w.as_str())).count();
    if numbers(&a) != numbers(&b) || nots(&a) != nots(&b) {
        return false;
    }
    // (a word moved is still there)
    let left = |v: &[String], other: &[String]| {
        let mut o = other.to_vec();
        v.iter().filter(|w| o.iter().position(|x| x == *w).map(|i| o.swap_remove(i)).is_none()).cloned().collect::<Vec<_>>()
    };
    let (gone, new) = (left(&a, &b), left(&b, &a));
    let near = |w: &String, in_: &[String]| in_.iter().any(|x| dist(w, x) <= (w.chars().count().max(x.chars().count()) / 2).clamp(1, 3) && w.chars().next() == x.chars().next());
    // ("buyed" → "bought", "teached" → "taught")
    let verb = |y: &str, i: &str| y.ends_with("ed") && !i.ends_with("ed") && y.chars().next() == i.chars().next();
    let near_new = |w: &String| near(w, &new) || new.iter().any(|i| verb(w, i));
    let near_gone = |w: &String| near(w, &gone) || gone.iter().any(|y| verb(y, w));
    gone.iter().all(|w| SMALL.contains(&w.as_str()) || near_new(w)) && new.iter().all(|w| SMALL.contains(&w.as_str()) || near_gone(w))
}
/// Its sentences, each with the space after it.
fn sentences(t: &str) -> Vec<&str> {
    let (mut v, mut from, mut ended) = (Vec::new(), 0, false);
    for (i, c) in t.char_indices() {
        if c.is_whitespace() {
            ended |= c == '\n' || t[..i].ends_with(['.', '!', '?']);
        } else if ended {
            v.push(&t[from..i]);
            (from, ended) = (i, false);
        }
    }
    if from < t.len() {
        v.push(&t[from..]);
    }
    v
}
/// A bold fix where it only mended, and the careful one (asked for only when it's needed) for the
/// sentences the bold one put in other words.
pub fn bold_or_careful(yours: &str, bold: &str, careful: impl FnOnce() -> Option<String>) -> Option<String> {
    let bold = bold.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
    let (y, b) = (sentences(yours), sentences(&bold));
    if y.len() != b.len() {
        return if only_mended(yours, &bold) { Some(bold) } else { careful() };
    }
    let good: Vec<bool> = y.iter().zip(&b).map(|(y, b)| only_mended(y, b)).collect();
    if good.iter().all(|g| *g) {
        return Some(bold);
    }
    let careful = careful()?;
    let c = sentences(&careful);
    if c.len() != b.len() {
        return Some(careful);
    }
    Some(good.iter().enumerate().map(|(i, g)| if *g { b[i] } else { c[i] }).collect::<String>().trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Deskbud Mind really wrote when it was asked boldly (Dec 24 2026).
    #[test]
    fn mended_or_in_other_words() {
        for (y, i) in [
            ("She have two childs and they goes to the same school", "She has two children and they go to the same school."),
            ("i has went to the shop yesterday", "I went to the shop yesterday."),
            ("He explained me the problem", "He explained the problem to me."),
            ("the match were cancelled", "The match was cancelled."),
            ("He dont likes coffee", "He doesn't like coffee."),
            ("If I would have knew", "If I had known"),
            ("he buyed some milk", "He bought some milk."),
            ("lol see you there", "lol, see you there"),
            ("The API docs is outdated.", "The API docs are outdated."),
        ] {
            assert!(only_mended(y, i), "{y} → {i}");
        }
        for (y, i) in [
            ("nothing was missing.", "everything was in order."),
            ("I'd rather we didn't discuss it now.", "I'd prefer we don't discuss it now."),
            ("Gonna grab lunch, want anything?", "I'll grab lunch, want anything?"),
            ("i can come at 5", "I can't come at 5."),
            ("i can come at 5", "I can come at 6."),
            ("he will call", "She will call."),
            ("Yesterday I have seen a movie", "Yesterday, I watched a movie"),
        ] {
            assert!(!only_mended(y, i), "{y} → {i}");
        }
    }

    #[test]
    fn each_sentence_the_better_way() {
        let y = "The docs is old. Gonna grab lunch, want anything?";
        assert_eq!(bold_or_careful(y, "The docs are old. I'll grab lunch, want anything?", || Some("The docs is old. Gonna grab lunch, want anything?".into())).as_deref(), Some("The docs are old. Gonna grab lunch, want anything?"));
        // nothing reworded: the careful one isn't asked for
        assert_eq!(bold_or_careful("it work\n\nBest,\nAnna", "It works\n\nBest,  \nAnna", || panic!("asked")).as_deref(), Some("It works\n\nBest,\nAnna"));
        assert_eq!(sentences("One. Two!\nthree 1.5 four"), vec!["One. ", "Two!\n", "three 1.5 four"]);
        crate::odd::each("bold_or_careful", &|t: &str| { let _ = bold_or_careful(t, "a. b", || Some(t.into())); let _ = bold_or_careful("a. b", t, || None); });
    }

    fn fake(w: &str) -> Verdict {
        match w {
            "tomorow" => Verdict::Suggest(vec!["tomorrow".into()]),
            "teh" => Verdict::Suggest(vec!["the".into(), "eh".into()]),
            "machane" => Verdict::Suggest(vec!["machine".into(), "Machine".into()]),
            "sprintly" => Verdict::Suggest(vec!["sprightly".into()]),
            "nite" => Verdict::Suggest(vec!["night".into(), "nice".into()]),
            "dont" => Verdict::Suggest(vec!["don't".into()]),
            _ => Verdict::Fine,
        }
    }
    fn fix(o: &str, out: &str, keep: &[&str]) -> String {
        let k: HashSet<String> = keep.iter().map(|s| s.to_string()).collect();
        restore(o, out, |y, i| is_yours(y, i, &k, fake)).0
    }

    #[test]
    fn puts_back_words_windows_doesnt_know() {
        assert_eq!(fix("machane, the build is green now", "Manche, the build is green now.", &[]), "Machane, the build is green now.");
        assert_eq!(fix("okk will do, thanks machane", "okk will do, thanks machan", &[]), "okk will do, thanks machane");
        assert_eq!(fix("sprintly board is updated", "Sprint.ly board is updated.", &[]), "Sprintly board is updated.");
    }

    #[test]
    fn keeps_real_fixes() {
        assert_eq!(fix("will check tomorow", "will check tomorrow.", &[]), "will check tomorrow.");
        assert_eq!(fix("before teh meeting", "before the meeting", &[]), "before the meeting");
        assert_eq!(fix("i dont think so", "I don't think so", &[]), "I don't think so");
        assert_eq!(fix("she dont know", "She doesn't know", &[]), "She doesn't know");
        assert_eq!(fix("their going home", "They're going home", &[]), "They're going home");
        assert_eq!(fix("ravi and priya has it", "Ravi and Priya have it", &[]), "Ravi and Priya have it");
        // a fix Windows also suggests stays, unless it's one of your words
        assert_eq!(fix("the nite build", "the night build", &[]), "the night build");
        assert_eq!(fix("the nite build", "the night build", &["nite"]), "the nite build");
    }

    #[test]
    fn leaves_rewording_alone() {
        // not a near-miss: the model changed the sentence, not the word
        assert_eq!(fix("thanks machane", "thanks buddy", &[]), "thanks buddy");
        assert_eq!(fix("can you repro it", "can you reproduce it", &["repro"]), "can you repro it");
        // words added or dropped around it: no one-for-one pair
        assert_eq!(fix("machane build green", "the build is green", &[]), "the build is green");
        assert_eq!(fix("", "", &[]), "");
    }

    #[test]
    fn keeps_line_breaks_and_spacing() {
        assert_eq!(fix("hi machane\r\nsee  you", "Hi Manche\r\nsee  you", &[]), "Hi Machane\r\nsee  you");
    }

    /// The saved 4B and 2B answers from the keep-list benchmark, with Windows' real dictionaries.
    /// `KEEP_BENCH=<folder> cargo test bench_saved_answers -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_saved_answers() {
        let dir = std::env::var("KEEP_BENCH").expect("KEEP_BENCH");
        let cases: &[(&str, &[&str], &[&str])] = &[
            ("can you repro the bug on staging, i cant see it on my machine", &["repro"], &["I", "can't"]),
            ("ravi said the infra change is done, will check tomorow", &["ravi", "infra"], &["tomorrow"]),
            ("okk, I'll dedupe the list before teh meeting", &["okk", "dedupe"], &["the"]),
            ("machane, the build is green now", &["machane"], &[]),
            ("priya's kubeconfig is out of date so the deploy failed", &["priya", "kubeconfig"], &[]),
            ("their going to dedupe the events in infra next week", &["dedupe", "infra"], &["they're"]),
            ("ravi and priya has the access, ask them", &["ravi", "priya"], &["have"]),
            ("okk will do, thanks machane", &["okk", "machane"], &[]),
            ("the repro is flaky, i will look at it after lunch", &["repro"], &["I"]),
            ("sprintly board is updated, pushing the fix to nite build", &["sprintly", "nite"], &[]),
            ("we should dedupe before sync, otherwise sprintly shows it twice", &["dedupe", "sprintly"], &[]),
            ("i dont think the kubeconfig was the problem, its the infra proxy", &["kubeconfig", "infra"], &["I", "don't", "it's"]),
        ];
        let sp = super::super::autofix::Speller::new().expect("spell checker");
        let list: HashSet<String> = ["repro", "infra", "ravi", "priya", "dedupe", "okk", "kubeconfig", "machane", "sprintly", "nite"].iter().map(|s| s.to_string()).collect();
        for none in [HashSet::new(), list] {
        println!("== keep list: {} words", none.len());
        let has = |t: &str, w: &str| t.split(|c: char| !(c.is_alphanumeric() || c == '\'')).any(|x| x.eq_ignore_ascii_case(w) || x.to_lowercase().starts_with(&format!("{}'", w.to_lowercase())));
        for f in ["bench-4b.txt", "bench-4b-b.txt", "bench-2b.txt", "bench-2b-b.txt"] {
            let Ok(s) = std::fs::read_to_string(format!("{dir}/{f}")) else { continue };
            let outs: Vec<&str> = s.lines().filter(|l| l.starts_with("plain d=")).filter_map(|l| l.split_once(" | ").map(|x| x.1)).collect();
            let (mut kb, mut ka, mut kn, mut fb, mut fa, mut fnn) = (0, 0, 0, 0, 0, 0);
            for (k, out) in outs.iter().enumerate() {
                let (inp, keep, toks) = cases[k % cases.len()];
                let (r, back) = restore(inp, out, |y, i| is_yours(y, i, &none, |w| sp.check(w)));
                for w in keep {
                    if !has(&r, w) {
                        println!("  {f}: lost {w:?} in {r}");
                    }
                    kn += 1;
                    kb += has(out, w) as i32;
                    ka += has(&r, w) as i32;
                }
                for t in toks {
                    fnn += 1;
                    fb += has(out, t) as i32;
                    fa += has(&r, t) as i32;
                }
                if !back.is_empty() {
                    println!("  {f}: {back:?}  →  {r}");
                }
            }
            println!("{f}: {} answers, words kept {kb}/{kn} → {ka}/{kn}, fixes {fb}/{fnn} → {fa}/{fnn}", outs.len());
        }
        }
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("core", |t| { let _ = core(t); }),
            ("tokens", |t| { let _ = tokens(t); }),
            ("key", |t| { let _ = key(t); }),
            ("restore", |t| { let t: String = t.chars().take(2500).collect(); let k = HashSet::new(); let _ = restore(&t, &t.chars().rev().collect::<String>(), |y, i| is_yours(y, i, &k, fake)); let _ = restore("Hello wörld 👋 machane", &t, |y, i| is_yours(y, i, &k, fake)); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
