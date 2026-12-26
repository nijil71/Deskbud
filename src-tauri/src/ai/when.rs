//! "When X happens, do Y", read from what you said or typed: which moment, what to do, and what's
//! only talk ("text Sam when you're home"). Plain rules, so it's the same every time and needs no
//! model; Deskbud Mind reads the moments these don't know (auto.rs puts the two together). The one
//! thing that must never happen: doing the second half now. Whatever sounds like "later" and isn't
//! understood is asked about. The moments, as people say them, are in moments.txt.
use super::buddycmd;
use super::tasks::number;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// One moment, as Deskbud Mind writes it too: `when | on=download | of=pdf`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Moment {
    pub on: String,
    pub of: String,
    pub app: String,
    pub folder: String,
    pub n: String,
    /// time: the words for when ("every day at nine")
    pub at: String,
    /// only then: "on weekdays", "after six in the evening"
    pub only: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rule {
    /// what to do right away, before any of it ("pause the music, and when my call ends…")
    pub now: String,
    pub when: Vec<Moment>,
    pub doing: String,
    /// "every time", "whenever": Some(true); "just once", "next time": Some(false)
    pub each: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// nothing about later in there
    No,
    /// a moment, and nothing to do ("when my call ends")
    Half(String),
    Rules(Vec<Rule>),
    /// for later, but not a moment he knows: the words for it, and what to do
    Unknown(String, String),
    /// it could be part of the words to send ("text Anna when my call ends")
    Either(Rule),
}

#[derive(Clone)]
struct T<'a> {
    raw: &'a str,
    w: String,
    /// a comma or a full stop after it
    stop: bool,
}
fn tokens(text: &str) -> Vec<T<'_>> {
    text.split_whitespace()
        .map(|raw| T { raw, w: raw.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect(), stop: raw.ends_with([',', ';', '.', ':', '!']) })
        .filter(|t| !t.w.is_empty())
        .map(|mut t| {
            if let Some(w) = typo(&t.w) {
                t.w = w.into();
            }
            t
        })
        .collect()
}
/// "Wehn", "whenevr", "evry": the words a later one hangs on, typed in a hurry. Missing one would do
/// it now.
fn typo(w: &str) -> Option<&'static str> {
    if ["hen", "wren", "even", "ever", "very", "every", "when", "whenever", "wherever", "whoever"].contains(&w) || !w.is_ascii() {
        return None;
    }
    let near = |of: &str, by: usize| w.starts_with(&of[..1]) && w.len().abs_diff(of.len()) <= by && edits(w.as_bytes(), of.as_bytes()) <= by;
    if w.len() >= 6 && near("whenever", 2) {
        Some("whenever")
    } else if (3..=5).contains(&w.len()) && near("when", 1) {
        Some("when")
    } else if (4..=6).contains(&w.len()) && near("every", 1) {
        Some("every")
    } else {
        None
    }
}
/// Letters added, missing, wrong or swapped.
fn edits(a: &[u8], b: &[u8]) -> usize {
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            d[i][j] = if i == 0 || j == 0 { i + j } else {
                let mut x = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    x = x.min(d[i - 2][j - 2] + 1);
                }
                x
            };
        }
    }
    d[a.len()][b.len()]
}
fn say(t: &[T]) -> String {
    t.iter().map(|x| x.raw).collect::<Vec<_>>().join(" ").trim_matches([',', ';', '.', ':', '!', ' ']).to_string()
}
fn at<'a>(t: &'a [T], i: usize) -> &'a str {
    t.get(i).map_or("", |x| &x.w)
}
/// These words, from the start.
fn begins(t: &[T], words: &str) -> bool {
    words.split(' ').count() <= t.len() && words.split(' ').zip(t).all(|(a, b)| a == b.w)
}
fn longest(t: &[T], of: &[&str]) -> usize {
    of.iter().filter(|w| begins(t, w)).map(|w| w.split(' ').count()).max().unwrap_or(0)
}

/// What orders start with: where the moment's words end and the doing begins.
const VERBS: &[&str] = &["merge", "combine", "compress", "shrink", "convert", "resize", "split", "rotate", "trim", "cut", "get", 
    "open", "close", "start", "launch", "run", "quit", "play", "pause", "resume", "stop", "mute", "unmute", "turn", "switch", "set", "put", "move", "copy", "rename", "delete", "remove", "send", "email", "text", "message", "tell", "remind", "show",
    "lock", "shut", "shutdown", "restart", "sleep", "hibernate", "save", "print", "zip", "unzip", "take", "make", "create", "bring", "minimize", "minimise", "maximize", "maximise", "hide", "snap", "empty", "clean", "tidy", "eject", "connect", "disconnect",
    "enable", "disable", "increase", "decrease", "lower", "raise", "dim", "brighten", "search", "google", "look", "find", "check", "read", "write", "type", "note", "add", "call", "ring", "join", "let", "give", "ping", "notify", "alert", "warn", "nag", "wake", "go", "do",
    "kill", "force", "record", "skip", "change", "use", "share", "forward", "attach", "log", "back", "keep", "please", "then", "just", "can", "could", "you", "want", "say", "press", "click", "refresh", "reload", "download", "install", "translate", "summarize", "summarise", "sort", "leave", "screenshot", "unplug", "wait", "reply", "paste",
];
const MARKS: &[&str] = &["whenever", "when ever", "every time", "each time", "any time", "anytime", "everytime", "the next time", "next time", "as soon as", "the moment", "the minute", "the second", "when", "once", "if", "after", "right after", "right before", "just before", "before"];

// ------------------------------------------------------------------ the moments

struct Said {
    groups: Vec<(&'static str, &'static str)>,
    /// the moment, and its words in parts
    ways: Vec<(&'static str, Vec<&'static str>)>,
}
fn known() -> &'static Said {
    static S: OnceLock<Said> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = Said { groups: Vec::new(), ways: Vec::new() };
        for l in include_str!("moments.txt").lines().map(str::trim).filter(|l| !l.starts_with('#')) {
            if let Some((g, w)) = l.strip_prefix("= ").and_then(|l| l.split_once(' ')) {
                s.groups.push((g, w));
            } else if let Some((on, p)) = l.split_once(": ") {
                s.ways.push((on, p.split(' ').collect()));
            }
        }
        s
    })
}

/// Your own words in a moment: which, from where, to where.
type Caps = Vec<(&'static str, usize, usize)>;

/// How many words that is.
fn own(c: &Caps) -> usize {
    c.iter().map(|x| x.2 - x.1).sum()
}

/// How far `p` reaches into the words from `i` on: the longest way.
fn fits(t: &[T], i: usize, p: &[&'static str], c: &Caps, tail: bool) -> Option<(usize, Caps)> {
    let Some((&x, rest)) = p.split_first() else { return Some((i, c.clone())) };
    let mut best: Option<(usize, Caps)> = None;
    let mut keep = |r: Option<(usize, Caps)>| {
        if let Some(r) = r {
            if best.as_ref().is_none_or(|b| r.0 > b.0 || r.0 == b.0 && own(&r.1) < own(&b.1)) {
                best = Some(r);
            }
        }
    };
    let (x, or_not) = x.strip_suffix('?').map_or((x, false), |x| (x, true));
    if or_not {
        keep(fits(t, i, rest, c, tail));
    }
    // (what comes after a comma is something else)
    let cut = i > 0 && t[i - 1].stop;
    if let Some(k) = x.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
        for n in 1..=6 {
            if cut || i + n > t.len() || n > 1 && t[i + n - 2].stop || !tail && (n > 1 || ["app", "folder"].contains(&k)) && VERBS.contains(&at(t, i + n - 1)) {
                break;
            }
            let w: Vec<&str> = t[i..i + n].iter().map(|x| x.w.as_str()).collect();
            let ok = match k {
                "n" => n <= 3 && percent(&w).is_some(),
                "span" => span(&w),
                "home" => w == ["home"],
                "chat" => n == 1 && ["whatsapp", "telegram", "slack", "discord", "signal", "teams", "messenger", "instagram"].contains(&w[0]),
                "said" => true,
                "place" => n == 1 && ["home", "work", "office", "school", "library", "uni", "university", "studio", "gym", "campus", "cafe", "college", "lab", "shop", "hotel"].contains(&w[0]),
                "app" | "folder" => !["i", "it", "we", "you", "that", "this", "they", "something", "me", "he", "she", "home"].contains(&w[0]) && (n > 1 || !["the", "my", "a", "an"].contains(&w[0])),
                _ => !["i", "it", "we", "you", "they", "me", "im", "its", "there", "theres", "he", "she"].contains(&w[0]),
            };
            if ok {
                let mut c = c.clone();
                c.push((k, i, i + n));
                keep(fits(t, i + n, rest, &c, tail));
            }
        }
        return best;
    }
    let ways = x.strip_prefix('<').and_then(|x| x.strip_suffix('>')).and_then(|g| known().groups.iter().find(|y| y.0 == g)).map_or(x, |g| g.1);
    for way in ways.split('/') {
        let w = way.split('_').filter(|x| !x.is_empty());
        let n = w.clone().count();
        if i + n <= t.len() && w.zip(&t[i..]).all(|(a, b)| a == b.w) && (n == 0 || !cut && !t[i..i + n - 1].iter().any(|x| x.stop)) {
            keep(fits(t, i + n, rest, c, tail));
        }
    }
    best
}
fn percent(w: &[&str]) -> Option<u32> {
    let w = match w {
        [r @ .., "percent" | "percentage"] => r,
        [r @ .., "per", "cent"] => r,
        w => w,
    };
    if w == ["half"] {
        return Some(50);
    }
    (!w.is_empty()).then(|| number(&w.join(" "))).flatten().filter(|n| *n <= 100)
}
fn span(w: &[&str]) -> bool {
    let unit = |x: &str| ["second", "sec", "minute", "min", "hour", "hr"].contains(&x.trim_end_matches('s'));
    w.len() > 1 && unit(w[w.len() - 1]) && (["a", "an", "half"].contains(&w[0]) || number(w[0]).is_some()) && buddycmd::secs_in(&w.join(" ")).is_some()
}
fn spans(t: &[T]) -> bool {
    span(&t.iter().map(|x| x.w.as_str()).collect::<Vec<_>>())
}

/// The moment at the start of these words, and how many of them it takes. `tail`: nothing follows, so a
/// word like "open" in there is part of it.
fn moment(t: &[T], tail: bool) -> Option<(Moment, usize)> {
    let mut best: Option<(usize, &'static str, Caps)> = None;
    for (on, p) in &known().ways {
        if let Some((n, c)) = fits(t, 0, p, &Vec::new(), tail) {
            // "plug in my…" something else
            if *on == "plugged" && at(t, n - 1) == "in" && ["my", "the", "a", "an", "some"].contains(&at(t, n)) {
                continue;
            }
            // (as long: the one with fewer of your own words in it)
            if best.as_ref().is_none_or(|b| n > b.0 || n == b.0 && own(&c) < own(&b.2)) {
                best = Some((n, on, c));
            }
        }
    }
    let (n, on, c) = best?;
    let got = |k: &str| c.iter().find(|x| x.0 == k).map(|x| &t[x.1..x.2]);
    let words = |k: &str| got(k).map(|x| short(&say(x))).unwrap_or_default();
    let mut m = Moment { on: on.into(), of: words(if got("said").is_some() { "said" } else { "of" }), app: words(if got("chat").is_some() { "chat" } else { "app" }), folder: words("folder"), ..Default::default() };
    if let Some(x) = got("n") {
        m.n = percent(&x.iter().map(|x| x.w.as_str()).collect::<Vec<_>>())?.to_string();
    }
    if let Some(x) = got("span") {
        m.n = say(x);
    }
    match on {
        // (it doesn't drop to 80)
        "battery_low" if m.n.parse().unwrap_or(0) >= 50 && t[..n].iter().any(|x| x.w == "to") && t[..n].iter().any(|x| ["gets", "goes", "is", "runs"].contains(&x.w.as_str())) => m.on = "battery_full".into(),
        // "gets to 80" is on its way up, "gets to 10" on its way down
        "battery_at" => m.on = if m.n.parse().unwrap_or(0) >= 50 { "battery_full" } else { "battery_low" }.into(),
        "app_open" | "app_close" => m.of = std::mem::take(&mut m.app),
        "wifi" => {
            if let Some(x) = got("place").or(got("home")) {
                m.of = say(x);
            }
        }
        "file" if m.folder.is_empty() => m.folder = at(t, n - 1).to_string(),
        _ => {}
    }
    if ["file", "download"].contains(&on) {
        let kind = m.of.to_lowercase();
        let kind = ["file called ", "file named ", "new "].iter().find_map(|p| kind.strip_prefix(p)).unwrap_or(&kind);
        m.of = kind.trim_end_matches(" file").trim_end_matches(" files").to_string();
        if ["file", "files", "something", "anything", "something new", "anything new", "thing", "one", "stuff"].contains(&m.of.as_str()) {
            m.of.clear();
        }
        if m.on == "file" && ["downloads", "download"].contains(&m.folder.to_lowercase().as_str()) {
            (m.on, m.folder) = ("download".into(), String::new());
        }
    }
    // "when I open Chrome after ten pm": the time isn't part of its name
    if ["app_open", "app_close", "download", "file", "wifi"].contains(&on) {
        let part = if on == "file" && !m.folder.is_empty() { &mut m.folder } else { &mut m.of };
        let w: Vec<String> = part.split(' ').map(String::from).collect();
        if let Some(i) = (1..w.len()).find(|&i| ["after", "before", "between", "on", "during", "at", "in", "while", "from"].contains(&w[i].as_str()) && limits(&w[i..].join(" ")).is_some()) {
            let mut j = i;
            while j > 1 && ["and", "but", "only", "if", "it's", "its", "it", "is"].contains(&w[j - 1].as_str()) {
                j -= 1; // "when I close Steam and it's after midnight"
            }
            (*part, m.only) = (w[..j].join(" "), w[i..].join(" "));
        }
    }
    // "it starts", "everything closes": those aren't names
    const NO_APP: &[&str] = &["", "it", "that", "everything", "something", "someone", "file", "files", "folder", "app", "apps", "window", "tab", "door", "day", "rain", "music", "song", "video", "movie", "game", "show", "shop", "bus", "train", "timer", "bank", "house", "home", "work", "life", "business", "office", "school"];
    let hardware = m.of.to_lowercase().split(' ').any(|w| ["laptop", "lid", "pc", "computer", "machine"].contains(&w));
    if ["app_open", "app_close"].contains(&on) && (hardware || NO_APP.contains(&m.of.to_lowercase().as_str())) {
        return None;
    }
    Some((m, n))
}
/// "my boss" is saved as "boss".
fn short(t: &str) -> String {
    ["my ", "a ", "an ", "My "].iter().find_map(|p| t.strip_prefix(p)).unwrap_or(t).to_string()
}

/// "When you can", "if possible", "whenever you're ready": only politeness.
const POLITE: &[&str] = &[
    "you can", "you could", "you get a chance", "you get the chance", "you get a moment", "you get a minute", "you get time", "you have a moment", "you have a minute", "you have a second", "you have time", "you have a chance", "youre ready", "you are ready", "youre free", "youre done", "you are done", "youre finished", "you dont mind", "you would", "you want", "you like",
    "you feel like it", "you wouldnt mind", "you wish", "possible", "thats ok", "thats okay", "thats possible", "thats alright", "thats fine", "its ok", "its okay", "its possible", "its not too much trouble", "ready", "convenient", "you please", "you will", "you may", "necessary", "needed", "you know", "you have to", "you need to", "you must", "i may", "i can", "i could", "i ask",
];
/// Everything after these is somebody's words, a name to look for or a thing to look up.
const TELLS: &[&str] = &["text", "message", "tell", "email", "mail", "write", "type", "note", "remember", "search", "google", "look", "ask", "reply", "say", "dm", "whatsapp", "send", "post", "translate", "find", "play", "what", "remind", "wikipedia", "youtube", "let", "check", "show", "read"];
/// …and these are surely words, when the moment comes after them.
const WORDS: &[&str] = &["text", "message", "tell", "email", "mail", "write", "type", "note", "say", "dm", "whatsapp", "post", "ask", "reply", "remember", "search", "google", "translate", "what", "look"];
/// What a question starts with. ("can you…" is an order, once the politeness is off.)
const ASKS: &[&str] = &["what", "whats", "how", "hows", "why", "who", "whos", "where", "wheres", "which", "is", "are", "was", "were", "do", "does", "did", "should", "will", "would", "has", "have", "am", "can", "could"];
const BE: &[&str] = &["is", "are", "was", "were", "did", "does", "do", "will", "can", "should", "would", "s", "am", "to"];

/// The politeness in front of what to do.
fn lead(t: &[T]) -> usize {
    const L: &[&str] = &["then", "please", "can you please", "could you please", "can you", "could you", "would you", "will you", "you can", "you should", "you could", "i want you to", "id like you to", "i would like you to", "i need you to", "i want to", "you have to", "you need to", "go ahead and", "just", "make sure to", "be sure to", "automatically", "always", "and", "also", "buddy", "um", "uh", "to", "id like to", "ok", "okay", "kindly", "it should", "immediately", "you must", "do this", "youll", "you will"];
    let mut i = 0;
    loop {
        let n = longest(&t[i..], L);
        // (never all of it)
        if n == 0 || i + n >= t.len() {
            return i;
        }
        i += n;
    }
}

// ------------------------------------------------------------------ only then

/// A limit he can check by himself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Limit {
    /// days of the week (bit 0: Sunday)
    Days(u8),
    /// minutes of the day, from and to
    Between(u32, u32),
    Battery(bool),
    Call(bool),
}
impl Limit {
    /// `day`: 0 is Sunday. `min`: minutes since midnight.
    pub fn holds(&self, day: u32, min: u32, battery: bool, call: bool) -> bool {
        match *self {
            Limit::Days(m) => m >> (day % 7) & 1 == 1,
            Limit::Between(a, b) if a <= b => (a..b).contains(&min),
            Limit::Between(a, b) => min >= a || min < b,
            Limit::Battery(b) => b == battery,
            Limit::Call(c) => c == call,
        }
    }
}
/// "Only on weekdays", "but not at night", "unless I'm in a call": the limit, and whether it's the
/// opposite that's wanted. None: he can't tell.
pub fn limits(t: &str) -> Option<(Limit, bool)> {
    let p = super::callname::plain(t);
    let mut p = p.strip_suffix(" only").unwrap_or(&p);
    let mut not = false;
    while let Some((w, rest)) = p.split_once(' ').filter(|x| ["but", "and", "only", "just", "not"].contains(&x.0)) {
        not ^= w == "not";
        p = rest;
    }
    limit(p).map(|(l, n)| (l, n != not))
}
fn limit(p: &str) -> Option<(Limit, bool)> {
    let (unless, q) = p.strip_prefix("unless ").map_or((false, p), |q| (true, q));
    let q = ["if ", "when ", "while ", "as long as "].iter().find_map(|x| q.strip_prefix(x)).unwrap_or(q);
    let state = match q {
        "im on battery" | "its on battery" | "on battery" | "its not plugged in" | "im not plugged in" | "its unplugged" | "the laptop is on battery" | "running on battery" => Some((Limit::Battery(true), false)),
        "its plugged in" | "im plugged in" | "plugged in" | "its charging" | "the charger is in" | "im not on battery" => Some((Limit::Battery(false), false)),
        "im in a call" | "im on a call" | "im in a meeting" | "in a call" | "on a call" | "in a meeting" => Some((Limit::Call(true), false)),
        "im not in a call" | "im not on a call" | "im not in a meeting" | "not in a call" | "not in a meeting" => Some((Limit::Call(false), false)),
        _ => None,
    };
    if let Some((l, n)) = state {
        return Some((l, n != unless));
    }
    if unless || q != p && !q.starts_with("its ") {
        return None;
    }
    let q = q.strip_prefix("its ").unwrap_or(q);
    const DAYS: &[&str] = &["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
    let on = q.strip_prefix("on ").or(q.strip_prefix("during ")).unwrap_or(q);
    let between = |a: u32, b: u32| Some((Limit::Between(a * 60, b * 60), false));
    match on {
        "weekdays" | "a weekday" | "workdays" | "work days" | "the week" => return Some((Limit::Days(0x3E), false)),
        "weekends" | "the weekend" | "a weekend" | "the weekends" => return Some((Limit::Days(0x41), false)),
        "at night" | "the night" | "in the night" => return between(20, 6),
        "in the morning" | "the morning" | "in the mornings" | "mornings" => return between(5, 12),
        "in the afternoon" | "the afternoon" | "in the afternoons" => return between(12, 18),
        "in the evening" | "the evening" | "in the evenings" | "evenings" => return between(17, 24),
        "the day" | "in the daytime" => return between(7, 19),
        "work hours" | "working hours" | "office hours" | "my work hours" => return between(9, 17),
        _ => {}
    }
    if q.starts_with("on ") {
        let mut m = 0u8;
        for w in on.split(' ').filter(|w| !["and", "or"].contains(w)) {
            m |= 1 << DAYS.iter().position(|d| *d == w.trim_end_matches('s'))?;
        }
        return (m > 0).then_some((Limit::Days(m), false));
    }
    // (the hour, and nothing else)
    let time = |x: &str| {
        let x = format!("at {x}");
        match buddycmd::due(&x.split(' ').collect::<Vec<_>>(), (0, 0), 0)? {
            Ok((buddycmd::Due::On { day: None, hour, minute }, rest)) if rest.is_empty() => Some(hour * 60 + minute),
            _ => None,
        }
    };
    let bare = |x: &str| !["am", "pm", "morning", "evening", "afternoon", "night", "noon", "midnight"].iter().any(|e| x.ends_with(e));
    let noon = 12 * 60;
    if let Some(x) = ["after ", "past ", "later than "].iter().find_map(|p| q.strip_prefix(p)) {
        let mut a = time(x)?;
        if bare(x) && a < noon {
            a += noon; // "after six" is in the evening
        }
        return Some((Limit::Between(a % 1440, if a >= noon { 5 * 60 } else { noon }), false));
    }
    if let Some(x) = q.strip_prefix("before ") {
        let mut a = time(x)?;
        if bare(x) && a < 6 * 60 {
            a += noon;
        }
        return Some((Limit::Between(if a <= 5 * 60 { 0 } else { 5 * 60 }, a), false));
    }
    if let Some((a, b)) = q.strip_prefix("between ").and_then(|x| x.split_once(" and ")).or_else(|| q.strip_prefix("from ").and_then(|x| x.split_once(" to "))) {
        let (mut x, mut y) = (time(a)?, time(b)?);
        if bare(a) && x < 6 * 60 {
            x += noon;
        }
        if bare(b) && y <= x && y < noon {
            y += noon;
        }
        return Some((Limit::Between(x, y), false));
    }
    None
}
/// How many words from here on are a limit.
fn only(t: &[T]) -> usize {
    let end = t.iter().position(|x| x.stop).map_or(t.len(), |i| i + 1).min(10);
    (2..=end).rev().find(|&n| limits(&t[..n].iter().map(|x| x.w.as_str()).collect::<Vec<_>>().join(" ")).is_some()).unwrap_or(0)
}

// ------------------------------------------------------------------ the whole sentence

/// `now`: (hour, minute). `weekday`: Sunday is 0.
pub fn read(text: &str, now: (u32, u32), weekday: i64) -> Found {
    let all = tokens(text);
    // (a page's worth of text isn't an order)
    if all.is_empty() || all.len() > 90 {
        return Found::No;
    }
    let mut t = &all[..];
    while t.len() > 1 && ["hey", "ok", "okay", "buddy", "so", "um", "uh", "and", "please", "hi", "now", "well", "like", "yo"].contains(&at(t, 0)) {
        t = &t[1..];
    }
    let l = lead(t);
    t = &t[l..];
    if text.trim_end().ends_with('?') && l == 0 || ASKS.contains(&at(t, 0)) && !begins(t, "do that") && !begins(t, "do the same") {
        return Found::No;
    }
    // "unless it's raining, …": he can't look into that, and it isn't a plain "do it"
    if at(t, 0) == "unless" && t.len() > 3 {
        return Found::Unknown(say(t), "that".into());
    }
    match clauses(t, now, weekday, 0) {
        Found::No => timed(t, now, weekday),
        f => f,
    }
}
/// The same, with the clock as it is.
pub fn read_now(text: &str) -> Found {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    read(text, (t.wHour as u32, t.wMinute as u32), t.wDayOfWeek as i64)
}

fn each(m: &[T]) -> Option<bool> {
    match longest(m, &["whenever", "when ever", "every time", "each time", "any time", "anytime", "everytime"]) {
        0 if longest(m, &["the next time", "next time"]) > 0 => Some(false),
        0 => None,
        _ => Some(true),
    }
}

/// Where in the clock, and how deep in the sentence.
#[derive(Clone, Copy)]
struct Ctx {
    now: (u32, u32),
    weekday: i64,
    deep: usize,
}

fn clauses(t: &[T], now: (u32, u32), weekday: i64, deep: usize) -> Found {
    let cx = Ctx { now, weekday, deep };
    let span_at_end = |b: &[T]| (2..=5.min(b.len())).rev().find(|&s| spans(&b[b.len() - s..]));
    let mut lost: Option<(String, String)> = None;
    for i in 0..t.len() {
        // "five minutes before my meetings, open Teams"
        let k = if ["ahead"].contains(&at(t, i)) && at(t, i + 1) == "of" { 2 } else { longest(&t[i..], MARKS) };
        if k == 0 {
            continue;
        }
        let (before, rest) = (&t[..i], &t[i + k..]);
        let words_first = i > 0 && TELLS.contains(&at(t, 0)) && !tell_me(before);
        if ["before", "of"].contains(&at(t, i + k - 1)) {
            let Some(n) = meeting(rest) else { continue };
            let s = span_at_end(before).unwrap_or(0);
            let b = &before[..i - s];
            let m = Moment { on: "meeting".into(), n: say(&before[i - s..]), ..Default::default() };
            if !b.is_empty() && words_first {
                return Found::No;
            }
            return finish(vec![m], String::new(), if b.is_empty() { &rest[n..] } else { b }, &t[b.len()..i + k + n], None, cx);
        }
        if rest.is_empty() {
            continue;
        }
        let knows = moment(rest, true).is_some();
        if !knows && longest(rest, POLITE) > 0 {
            continue;
        }
        // "when is", "when did": asking. "after that", "once more": going on
        if !knows && BE.contains(&at(rest, 0)) {
            if i == 0 {
                return Found::No;
            }
            continue;
        }
        // ("whenever you notice them": never now, whatever it is)
        let often_word = each(&t[i..]).is_some() || begins(&t[i..], "as soon as");
        if !knows && ["that", "this", "more", "again", "not", "so", "you"].contains(&at(rest, 0)) && !(often_word && at(rest, 0) == "you" && !BE.contains(&at(rest, 1))) {
            continue;
        }
        // a sentence of its own words: "remember when…", "find out if…"
        if i > 0 && ["out", "know", "knows", "wonder", "remember", "see", "sure", "even", "as", "what", "about", "check", "ask"].contains(&at(t, i - 1)) {
            continue;
        }
        let front = i == 0;
        let and = i > 0 && ["and", "then", "but"].contains(&at(t, i - 1));
        let joined = and || i > 0 && t[i - 1].stop;

        // the moment, "or" another one, and its limit
        let (mut ms, mut used, mut limited): (Vec<Moment>, usize, String) = (Vec::new(), 0, String::new());
        while let Some((m, n)) = moment(&rest[used..], false).or_else(|| moment(&rest[used..], true)) {
            ms.push(m);
            used += n;
            let o = only(&rest[used..]);
            if o > 0 {
                limited = say(&rest[used..used + o]);
                used += o;
            }
            if at(rest, used) != "or" {
                break;
            }
            let j = used + 1 + longest(&rest[used + 1..], MARKS);
            if moment(&rest[j..], false).is_none() {
                // "when I lock the pc or walk away": the same one does it
                let again: Vec<T> = rest[..1].iter().chain(&rest[j..]).cloned().collect();
                let Some((m, n)) = (at(rest, 0) == "i").then(|| moment(&again, false).or_else(|| moment(&again, true))).flatten() else { break };
                ms.push(m);
                used = j + n - 1;
                break;
            }
            used = j;
        }
        for m in &mut ms {
            if !limited.is_empty() {
                m.only = limited.clone();
            }
        }
        if ms.is_empty() {
            // a moment he doesn't know: where it ends is a comma, or the next order
            const OWN: &[&str] = &["i", "im", "ive", "my", "the", "it", "its", "a", "an", "someone", "anyone", "somebody", "somethings", "something", "theres", "there", "we", "were", "this", "everyone", "nobody", "he", "she", "they", "sunset", "sunrise", "dark", "dawn", "dinner", "lunch", "breakfast", "work"];
            const STATE: &[&str] = &["is", "isnt", "are", "arent", "has", "hasnt", "not", "can", "cant"];
            // ("the file I got after lunch", "close it if it's open": about now)
            let now_word = !front && (["after", "right after", "once"].iter().any(|x| begins(&t[i..], x)) || begins(&t[i..], "if") && (at(rest, 0) == "its" || STATE.contains(&at(rest, 1)) || STATE.contains(&at(rest, 2))));
            if lost.is_some() || words_first || !front && !OWN.contains(&at(rest, 0)) && !often_word || now_word {
                continue;
            }
            let end = rest.iter().position(|x| x.stop).map(|p| p + 1).filter(|p| *p < rest.len()).or_else(|| (2..rest.len()).find(|&p| VERBS.contains(&at(rest, p))));
            lost = match end {
                Some(e) if front || joined => Some((say(&t[i..i + k + e]), say(&rest[e + lead(&rest[e..])..]))),
                _ if front => return Found::No,
                _ => Some((say(&t[i..]), say(before))),
            };
            continue;
        }
        let mut left = &rest[used..];
        if left.len() == 1 && ["please", "buddy", "thanks", "too", "again", "ok", "yeah"].contains(&at(left, 0)) {
            left = &[];
        }
        let often = each(&t[i..]);
        let when = &t[i..i + k + used];
        if front {
            return if left.is_empty() { Found::Half(say(when)) } else { finish(ms, String::new(), left, when, often, cx) };
        }
        if left.is_empty() {
            let r = finish(ms, String::new(), before, when, often, cx);
            // "text Anna when my call ends": to be sent then, or the words to send?
            return match r {
                Found::Rules(mut r) if words_first && r.len() == 1 && WORDS.contains(&at(t, 0)) => Found::Either(r.remove(0)),
                r => r,
            };
        }
        if joined {
            return finish(ms, say(&before[..i - usize::from(and)]), left, when, often, cx);
        }
        // "turn the volume down when I join a call and open my notes": all of it is for then
        if ["and", "then"].contains(&at(left, 0)) && !words_first {
            // "mute it when I lock the pc and unmute it when I unlock the pc"
            if let Found::Rules(more) = clauses(&left[1..], now, weekday, deep + 1) {
                if more[0].now.is_empty() {
                    let mut out = vec![Rule { now: String::new(), when: ms, doing: say(before), each: often }];
                    out.extend(more);
                    return Found::Rules(out);
                }
            }
            let mut r = finish(ms, String::new(), left, when, often, cx);
            if let Found::Rules(v) = &mut r {
                v[0].doing = format!("{} and {}", say(before), v[0].doing);
            }
            return r;
        }
    }
    lost.map_or(Found::No, |(a, b)| if b.is_empty() { Found::Half(a) } else { Found::Unknown(a, b) })
}
/// "Tell me when…", "remind me to eat when…": for you, not somebody's message.
fn tell_me(t: &[T]) -> bool {
    ["show", "read", "play", "find", "send", "let", "remind"].contains(&at(t, 0)) || at(t, 1) == "me"
}
/// "…my meetings": where it ends.
fn meeting(t: &[T]) -> Option<usize> {
    let mut j = 0;
    while ["my", "the", "a", "an", "any", "every", "each", "all", "next", "of", "our", "teams", "zoom"].contains(&at(t, j)) {
        j += 1;
    }
    ["meeting", "meetings", "calls", "call", "appointment", "appointments"].contains(&at(t, j)).then(|| if ["starts", "start", "begins", "begin"].contains(&at(t, j + 1)) { j + 2 } else { j + 1 })
}

/// The doing half: without its politeness, its own limit at the end, and another "…and when" in it.
fn finish(mut ms: Vec<Moment>, now: String, t: &[T], when: &[T], often: Option<bool>, cx: Ctx) -> Found {
    let mut t = &t[lead(t)..];
    let mut often = often;
    let words = TELLS.contains(&at(t, 0)) && !tell_me(t);
    for (w, e) in [("every time", true), ("each time", true), ("always", true), ("just once", false), ("only once", false), ("just this once", false), ("this time", false), ("one time", false)] {
        let n = w.split(' ').count();
        if !words && t.len() > n && begins(&t[t.len() - n..], w) {
            t = &t[..t.len() - n];
            often = Some(e);
        }
    }
    // "…, only on weekdays"
    if let Some(i) = (1..t.len()).find(|&i| (["only", "but", "unless", "if"].contains(&at(t, i)) || t[i - 1].stop && !words) && i + only(&t[i..]) == t.len()) {
        let o = say(&t[i..]);
        for m in ms.iter_mut().filter(|m| m.only.is_empty()) {
            m.only = o.clone();
        }
        t = &t[..i];
    }
    if t.is_empty() {
        return Found::Half(say(when));
    }
    // "mute when I lock and unmute when I unlock", "when I lock mute it, and when I unlock unmute it"
    for i in (1..t.len()).filter(|_| cx.deep < 3) {
        let and = ["and", "then"].contains(&at(t, i));
        if !and && !t[i - 1].stop {
            continue;
        }
        let mut r = &t[i + usize::from(and)..];
        if at(r, 0) == "then" {
            r = &r[1..];
        }
        let starts = longest(r, MARKS) > 0;
        if words && !starts || !(0..r.len()).any(|j| longest(&r[j..], MARKS) > 0) {
            continue;
        }
        if let Found::Rules(more) = clauses(r, cx.now, cx.weekday, cx.deep + 1) {
            if more[0].now.is_empty() {
                let mut out = vec![Rule { now, when: ms, doing: say(&t[..i]), each: often }];
                out.extend(more);
                return Found::Rules(out);
            }
        }
    }
    Found::Rules(vec![Rule { now, when: ms, doing: say(t), each: often }])
}

/// "Every weekday at nine open Outlook", "shut the pc down in twenty minutes".
fn timed(t: &[T], now: (u32, u32), weekday: i64) -> Found {
    let w: Vec<&str> = t.iter().map(|x| if x.w == "each" { "every" } else { x.w.as_str() }).collect();
    let has = |l: &[&str]| w.iter().any(|x| l.contains(x));
    // his reminders, timers and your calendar have times of their own
    if has(&["remind", "reminder", "reminders", "timer", "timers", "alarm", "alarms", "calendar", "schedule", "meeting", "meetings", "appointment", "event", "countdown", "snooze", "focus", "pomodoro", "book", "reschedule"]) || t.len() < 3 {
        return Found::No;
    }
    let (d, r) = match buddycmd::due(&w, now, weekday) {
        Some(Ok(x)) => x,
        // "every month": later for sure, and he can't
        Some(Err(())) => return if TELLS.contains(&w[0]) { Found::No } else { Found::Unknown(say(t), "this".into()) },
        None => return Found::No,
    };
    let left: Vec<usize> = r.iter().filter_map(|x| w.iter().position(|y| std::ptr::eq(y.as_ptr(), x.as_ptr()))).collect();
    // the time's words: together, in front or at the end
    let gone: Vec<usize> = (0..t.len()).filter(|i| !left.contains(i)).collect();
    let (Some(&a), Some(&b)) = (gone.first(), gone.last()) else { return Found::No };
    // (every time is never now, wherever it's said)
    let again = matches!(d, buddycmd::Due::Again(_)) && VERBS.contains(&at(t, b + 1));
    if a > 1 && b + 1 < t.len() && b - a + 1 == gone.len() && again && at(t, a - 1) == "and" {
        let m = Moment { on: "time".into(), at: say(&t[a..=b]), ..Default::default() };
        return finish(vec![m], say(&t[..a - 1]), &t[b + 1..], &t[a..=b], Some(true), Ctx { now, weekday, deep: 1 });
    }
    if b - a + 1 != gone.len() || left.is_empty() || a > 0 && b + 1 < t.len() {
        return if again && !TELLS.contains(&w[0]) { Found::Unknown(say(&t[a..=b]), say(&t[b + 1..])) } else { Found::No };
    }
    let time = &w[a..=b];
    let says = |l: &[&str]| time.iter().any(|x| l.contains(x));
    let repeats = matches!(d, buddycmd::Due::Again(_));
    let m = Moment { on: "time".into(), at: say(&t[a..=b]), ..Default::default() };
    // a day alone: "close the friday window", "open last night's photos"
    if !repeats && !says(&["at", "on", "tonight", "tomorrow", "this", "in", "next"]) && !time.iter().any(|x| x.ends_with("am") || x.ends_with("pm")) {
        return Found::No;
    }
    if a > 0 {
        // whose words are these? "text Sam dinner at eight", "what's on tomorrow", "weather on friday"
        let mine = TELLS.contains(&w[0]) && !tell_me(t);
        if mine && repeats && !["what", "search", "google", "remember", "note", "type", "write", "look"].contains(&w[0]) {
            return Found::Either(Rule { when: vec![m], doing: say(&t[..a]), ..Default::default() });
        }
        let named = ["weather", "news", "go", "flights", "watch", "list", "forecast", "add", "create", "new", "note", "open", "find", "show", "play", "send", "read"].contains(&w[0]) && !repeats && !says(&["at", "in", "tonight"]);
        // "set the volume at 30", "zoom in 10 percent"
        let level = time.len() == 2 && time[0] == "at" && !time[1].ends_with('m') && !t[b].raw.contains(':') && w[0] != "open" && has(&["volume", "brightness", "zoom", "percent", "speed", "level", "sound", "page", "line", "tab"]);
        if mine || named || level || ["weather", "news", "forecast"].iter().any(|x| w.contains(x)) && !repeats {
            return Found::No;
        }
        return finish(vec![m], String::new(), &t[..a], &t[a..=b], repeats.then_some(true), Ctx { now, weekday, deep: 1 });
    }
    let doing = &t[b + 1..];
    let doing = &doing[lead(doing)..];
    // "every day is a gift", "at noon the sun is up"
    if !VERBS.contains(&at(doing, 0)) {
        return if repeats { Found::Unknown(say(&t[a..=b]), say(doing)) } else { Found::No };
    }
    finish(vec![m], String::new(), doing, &t[a..=b], repeats.then_some(true), Ctx { now, weekday, deep: 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(t: &str) -> Found {
        read(t, (15, 0), 4)
    }
    /// "on of=… app=… // doing"
    fn line(t: &str) -> String {
        let m = |m: &Moment| {
            let mut s = m.on.clone();
            for (k, v) in [("of", &m.of), ("app", &m.app), ("folder", &m.folder), ("n", &m.n), ("at", &m.at), ("only", &m.only)] {
                if !v.is_empty() {
                    s += &format!(" {k}={v}");
                }
            }
            s
        };
        match go(t) {
            Found::No => "-".into(),
            Found::Half(w) => format!("half: {w}"),
            Found::Unknown(a, b) => format!("unknown: {a} // {b}"),
            Found::Either(r) => format!("either: {} // {}", r.when.iter().map(m).collect::<Vec<_>>().join(" | "), r.doing),
            Found::Rules(v) => v.iter().map(|r| format!("{}{} // {}", if r.now.is_empty() { String::new() } else { format!("{} >> ", r.now) }, r.when.iter().map(m).collect::<Vec<_>>().join(" | "), r.doing)).collect::<Vec<_>>().join(" ;; "),
        }
    }

    #[test]
    fn moments_people_say() {
        let mut bad: Vec<String> = Vec::new();
        for (t, want) in [
            ("when my call ends unmute the sound", "call_end // unmute the sound"),
            ("pause the music when i join a call", "call_start // pause the music"),
            ("When a PDF lands in Downloads, move it to Bills", "download of=pdf // move it to Bills"),
            ("when the download finishes shut down the pc", "download // shut down the pc"),
            ("shut down the pc when it's done downloading", "download // shut down the pc"),
            ("whenever a new file appears in the scans folder print it", "file folder=scans // print it"),
            ("if a photo shows up on my desktop move it to pictures", "file of=photo folder=desktop // move it to pictures"),
            ("when i open Spotify set the volume to 30", "app_open of=Spotify // set the volume to 30"),
            ("whenevr i plug in my headphones set volume 30", "headphones // set volume 30"),
            ("wehn my call ends mute the pc", "call_end // mute the pc"),
            ("when a usb stick goes in open it", "usb // open it"),
            ("when the charger goes in turn the brightness up", "plugged // turn the brightness up"),
            ("if the battery gets to 80 tell me to unplug it", "battery_full n=80 // tell me to unplug it"),
            ("if i get a whatsapp tell me", "message app=whatsapp // tell me"),
            ("after ten minutes away lock the pc", "away n=ten minutes // lock the pc"),
            ("when i get home text anna that i'm back", "wifi of=home // text anna that i'm back"),
            ("when i say i'm home turn on the wifi", "phrase of=i'm home // turn on the wifi"),
            ("mute the pc after Zoom closes", "app_close of=Zoom // mute the pc"),
            ("when the battery drops below 20 percent turn on battery saver", "battery_low n=20 // turn on battery saver"),
            ("when it's charged to eighty tell me", "battery_full n=80 // tell me"),
            ("tell me when the battery is full", "battery_full // tell me"),
            ("when i lock the pc pause the music", "lock // pause the music"),
            ("turn off bluetooth when i lock my laptop", "lock // turn off bluetooth"),
            ("when i plug in my headphones play some jazz", "headphones // play some jazz"),
            ("when i'm away for ten minutes lock the pc", "away n=ten minutes // lock the pc"),
            ("when i leave my desk lock the pc", "away // lock the pc"),
            ("when i get home open Netflix", "wifi of=home // open Netflix"),
            ("when i connect to the office wifi mute the sound", "wifi of=office // mute the sound"),
            ("when my boss emails me read it to me", "mail of=boss // read it to me"),
            ("if anna messages me on whatsapp read it out", "message of=anna app=whatsapp // read it out"),
            ("when Teams says you're next take a screenshot", "screen of=you're next app=Teams // take a screenshot"),
            ("tell me when this page says in stock", "screen of=in stock // tell me"),
            ("when i take a screenshot send it to raj", "screenshot // send it to raj"),
            ("whenever i copy a link save it as a note", "copy of=link // save it as a note"),
            ("when i say work mode open teams and outlook", "phrase of=work mode // open teams and outlook"),
            ("when claude is done lock the pc", "claude_done // lock the pc"),
            ("five minutes before my meetings open Teams", "meeting n=five minutes // open Teams"),
            ("open Teams ten minutes before every meeting", "meeting n=ten minutes // open Teams"),
            ("when windows starts open outlook", "startup // open outlook"),
            ("when i plug in a usb stick open it", "usb // open it"),
            ("when the internet drops turn on the hotspot", "offline // turn on the hotspot"),
            ("when the render is done save it and shut down", "quiet // save it and shut down"),
        ] {
            if line(t) != want {
                bad.push(format!("{t}\n   is   {}\n   want {want}", line(t)));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
    #[test]
    fn times_people_say() {
        let mut bad: Vec<String> = Vec::new();
        for (t, want) in [
            ("open zoom at nine", "time at=at nine // open zoom"),
            ("each friday evening at six zip my reports folder", "time at=each friday evening at six // zip my reports folder"),
            ("lock the pc and every night at eleven turn off wifi", "lock the pc >> time at=every night at eleven // turn off wifi"),
            ("every weekday at nine open outlook", "time at=every weekday at nine // open outlook"),
            ("Every Monday at 9:30, open Teams and Outlook.", "time at=Every Monday at 9:30 // open Teams and Outlook"),
            ("open spotify every morning at eight", "time at=every morning at eight // open spotify"),
            ("shut down the pc in twenty minutes", "time at=in twenty minutes // shut down the pc"),
            ("in ten minutes close chrome", "time at=in ten minutes // close chrome"),
            ("at 6 pm turn on dark mode", "time at=at 6 pm // turn on dark mode"),
            ("tomorrow at nine open teams", "time at=tomorrow at nine // open teams"),
            ("empty the recycle bin every friday", "time at=every friday // empty the recycle bin"),
        ] {
            if line(t) != want {
                bad.push(format!("{t}\n   is   {}\n   want {want}", line(t)));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
    #[test]
    fn more_than_one() {
        let mut bad: Vec<String> = Vec::new();
        for (t, want) in [
            ("when i lock the pc or walk away pause spotify", "lock | away // pause spotify"),
            ("mute my mic when i lock the pc and unmute it when i unlock the pc", "lock // mute my mic ;; unlock // unmute it"),
            ("when i join a call pause the music and when my call ends play it", "call_start // pause the music ;; call_end // play it"),
            ("pause the music and when my call ends play it", "pause the music >> call_end // play it"),
            ("when i open chrome after ten pm turn on night light", "app_open of=chrome only=after ten pm // turn on night light"),
            ("when i plug in my headphones play lofi, but only on weekdays", "headphones only=but only on weekdays // play lofi"),
            ("when i lock the pc turn off wifi unless i'm in a call", "lock only=unless i'm in a call // turn off wifi"),
        ] {
            if line(t) != want {
                bad.push(format!("{t}\n   is   {}\n   want {want}", line(t)));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
    /// None of these may wait for something that isn't meant.
    #[test]
    fn not_for_later() {
        let mut bad: Vec<String> = Vec::new();
        for t in [
            "open chrome", "lock the pc when you can", "mute it when you get a chance", "open chrome if you can", "whenever you're ready lock the pc", "if possible turn the volume down", "when is my next meeting", "when did i last restart", "how do i lock the pc when i leave",
            "what happens when i lock the pc", "remind me to call the plumber at five", "set a timer for ten minutes", "set an alarm for seven", "what's the weather tomorrow", "set the volume at 30", "text sam dinner at eight", "message mum i'll be home at six", "search for flights on friday",
            "put dentist on tuesday at three in my calendar", "tell sam i'll call when you're free", "find out when the train leaves", "play once in a lifetime", "open the report from friday", "undo that", "after that open word", "close every window", "type every day is a gift", "is it going to rain tomorrow", "send it", "",
        ] {
            if line(t) != "-" {
                bad.push(format!("{t}\n   is   {}", line(t)));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
    /// For later, and he says so instead of doing it now.
    #[test]
    fn asked_about() {
        let mut bad: Vec<String> = Vec::new();
        for (t, want) in [
            ("when it rains close the windows app", "unknown: when it rains // close the windows app"),
            ("pause the music when the pizza arrives", "unknown: when the pizza arrives // pause the music"),
            ("when my call ends", "half: when my call ends"),
            ("text anna when my call ends", "either: call_end // text anna"),
            ("message mum good morning every day at seven", "either: time at=every day at seven // message mum good morning"),
        ] {
            if line(t) != want {
                bad.push(format!("{t}\n   is   {}\n   want {want}", line(t)));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        assert!(line("back up my photos every month").starts_with("unknown"));
    }
    #[test]
    fn only_then() {
        let l = |t: &str| limits(t).unwrap_or_else(|| panic!("{t}"));
        assert_eq!(l("on weekdays"), (Limit::Days(0x3E), false));
        assert_eq!(l("but not on weekends"), (Limit::Days(0x41), true));
        assert_eq!(l("only on mondays and fridays"), (Limit::Days(0b100010), false));
        assert_eq!(l("after six in the evening"), (Limit::Between(18 * 60, 5 * 60), false));
        assert_eq!(l("after six"), (Limit::Between(18 * 60, 5 * 60), false));
        assert_eq!(l("before nine"), (Limit::Between(5 * 60, 9 * 60), false));
        assert_eq!(l("between nine and five"), (Limit::Between(9 * 60, 17 * 60), false));
        assert_eq!(l("unless i'm in a call"), (Limit::Call(true), true));
        assert_eq!(l("if i'm on battery"), (Limit::Battery(true), false));
        assert_eq!(limits("if it rains"), None);
        assert!(Limit::Between(18 * 60, 5 * 60).holds(1, 23 * 60, false, false) && !Limit::Between(18 * 60, 5 * 60).holds(1, 12 * 60, false, false));
    }
    /// Every line of moments.txt is one the rest knows, and its groups are there.
    #[test]
    fn the_list_is_whole() {
        for (on, p) in &known().ways {
            assert!(*on == "battery_at" || super::super::happens::KINDS.contains(on), "{on}");
            for x in p.iter().map(|x| x.trim_end_matches('?')) {
                assert!(!x.starts_with('<') || known().groups.iter().any(|g| x == format!("<{}>", g.0)), "{x}");
            }
        }
    }
    /// WHEN_ORDERS: a file with a sentence on each line. Prints what each comes to.
    #[test]
    #[ignore]
    fn reads_a_file() {
        for l in std::fs::read_to_string(std::env::var("WHEN_ORDERS").unwrap()).unwrap().lines() {
            println!("{l}\n    {}", line(l));
        }
    }
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("read", |t| { let _ = go(t); }),
            ("a moment", |t| { let _ = go(&format!("when {t} mute it")); let _ = go(&format!("mute it when i {t}")); }),
            ("a time", |t| { let _ = go(&format!("every {t} open word")); }),
            ("limits", |t| { let _ = limits(t); let _ = limits(&format!("between {t} and {t}")); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
