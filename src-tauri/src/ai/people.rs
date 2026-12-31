//! Things for other people, said in one go: "text Dave that I'm stuck in traffic", "email Anna the
//! budget", "reply that Friday works", "call Mum on Teams". You say what you want; the steps are his:
//! the app, the person, the box, your words. He checks that the person he opened is the one you
//! named (two that fit: he asks which), and nothing ever goes out before your yes.
use super::callname::plain;
use super::orders::Step;
use super::screen::Front;
use super::tasks::{yes_or_no, Act, Did};
use super::voice::called_off;
use super::{agent, board, control, doer, doer::ui, filejobs, screen};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
fn enc(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~@".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

// ------------------------------------------------------------------ who

const DIGITS: &[&str] = &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
/// "ninety two" → "92", "four one two" → "412": the way people say a name's numbers.
fn digits(w: &[&str]) -> Option<(String, usize)> {
    const TEENS: &[&str] = &["ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: &[&str] = &["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let one = |x: &str| DIGITS.iter().position(|d| *d == x);
    if let Some(i) = TENS.iter().position(|d| *d == w[0]) {
        return Some(match w.get(1).and_then(|x| one(x)).filter(|n| *n > 0) {
            Some(n) => (format!("{}{n}", i + 2), 2),
            None => (format!("{}0", i + 2), 1),
        });
    }
    one(w[0]).map(|n| (n.to_string(), 1)).or_else(|| TEENS.iter().position(|d| *d == w[0]).map(|n| ((n + 10).to_string(), 1)))
}
/// Said letter for letter, joined: "sam dot lee at outlook dot com" → "sam.lee@outlook.com".
fn joined(t: &str) -> String {
    let low = t.to_lowercase();
    let w: Vec<&str> = low.split(|c: char| c.is_whitespace() || c == ',').map(|x| x.trim_end_matches(['.', '?', '!'])).filter(|x| !x.is_empty()).collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < w.len() {
        if let Some((d, n)) = digits(&w[i..]) {
            out += &d;
            i += n;
            continue;
        }
        out += match w[i] {
            "at" => "@",
            "dot" | "period" | "point" => ".",
            "underscore" => "_",
            "dash" | "hyphen" | "minus" => "-",
            "plus" => "+",
            x => x,
        };
        i += 1;
    }
    out
}
/// A spoken or written mail address; None: it isn't one.
pub fn address(t: &str) -> Option<String> {
    let a = joined(t);
    let (name, host) = a.split_once('@')?;
    let good = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c)) && !x.starts_with('.') && !x.ends_with('.');
    let end = host.rsplit('.').next().unwrap_or("");
    (good(name) && good(host) && host.contains('.') && (2..=12).contains(&end.len()) && end.chars().all(|c| c.is_ascii_alphabetic())).then_some(a)
}
/// "at rahul ninety two", "@rahul92" → "rahul92".
fn username(t: &str) -> Option<String> {
    let a = joined(t);
    let a = a.strip_prefix('@')?;
    (a.len() >= 3 && a.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then(|| a.to_string())
}

fn book_file() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Deskbud").join("agent").join("people.json")
}
/// Whose address is what, as you told him: {"boss": "kim@…"}. It stays on this PC.
fn book() -> BTreeMap<String, String> {
    std::fs::read_to_string(book_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
fn remember(who: &str, addr: &str) {
    let mut b = book();
    b.insert(plain(who), addr.to_string());
    let f = book_file();
    let _ = f.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(f, serde_json::to_string_pretty(&b).unwrap_or_default());
}
fn mail_of(who: &str) -> Option<String> {
    address(who).or_else(|| book().get(&plain(who)).cloned())
}
/// As a name: "mum" → "Mum".
fn named(who: &str) -> String {
    let who = who.trim_end_matches("'s").trim_end_matches("’s");
    if address(who).is_some() || who.starts_with('@') {
        return joined(who);
    }
    who.split_whitespace().map(|w| w[..w.chars().next().map_or(0, char::len_utf8)].to_uppercase() + &w[w.chars().next().map_or(0, char::len_utf8)..]).collect::<Vec<_>>().join(" ")
}

// ------------------------------------------------------------------ what to say

/// Your words, written the way you'd write them.
fn sentence(t: &str) -> String {
    let t = t.trim().trim_matches(['"', ',']).trim();
    if t.contains("://") || address(t).is_some() {
        return address(t).unwrap_or(t.into());
    }
    let w: Vec<String> = t.split_whitespace().map(|w| if w == "i" || w.starts_with("i'") || w.starts_with("i’") { format!("I{}", &w[1..]) } else { w.into() }).collect();
    let t = w.join(" ");
    let mut c = t.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// What you said ABOUT the message, turned into the message, when that's only a matter of he and you:
/// "if he's coming" → "Are you coming?", "to bring the keys" → "Please bring the keys", "she left her umbrella here" → "You left your umbrella here".
/// None: it has to be written.
fn asked(about: &str) -> Option<String> {
    let p = about.trim().trim_end_matches(['.', '?', '!']).replace('’', "'");
    let low = p.to_lowercase();
    if low.len() != p.len() {
        return None;
    }
    let cut = |w: &str| low.starts_with(w).then(|| p[w.len()..].trim().to_string());
    // his, her and their things are yours
    let yours = |t: &str| -> String {
        t.split(' ')
            .map(|w| match w.to_lowercase().as_str() {
                "his" | "her" | "their" => "your",
                "he" | "she" | "they" => "you",
                "he's" | "she's" | "they're" => "you're",
                "himself" | "herself" | "themselves" => "yourself",
                "him" | "them" => "you",
                _ => w,
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    /// What follows he or she, as it follows you. None: not sure how.
    fn verb(w: &str) -> Option<&str> {
        Some(match w {
            "is" => "are",
            "was" => "were",
            "isn't" => "aren't",
            "wasn't" => "weren't",
            "has" => "have",
            "hasn't" => "haven't",
            "does" => "do",
            "doesn't" => "don't",
            "needs" => "need",
            "wants" => "want",
            "owes" => "owe",
            "gets" => "get",
            "knows" => "know",
            "likes" => "like",
            "still" | "already" | "also" | "just" | "really" | "can" | "could" | "can't" | "will" | "won't" | "would" | "should" | "must" | "might" | "may" | "left" | "forgot" | "are" | "were" | "have" | "need" | "want" | "owe" | "got" | "won" | "passed" | "missed" | "dropped"
            | "didn't" | "did" | "do" | "don't" | "haven't" | "aren't" | "shouldn't" => w,
            _ => return None,
        })
    }
    // "he can have the tickets" → you, can have the tickets
    let clause = |t: &str| -> Option<(String, String)> {
        let l = t.to_lowercase();
        let w: Vec<&str> = l.split(' ').collect();
        let v = match *w.first()? {
            "he's" | "she's" | "they're" => return Some(("are".into(), yours(&t[w[0].len()..]).trim().to_string())),
            "he" | "she" | "they" => verb(w.get(1)?)?,
            _ => return None,
        };
        let mut rest: Vec<String> = t.split(' ').skip(2).map(str::to_string).collect();
        if matches!(v, "still" | "already" | "also" | "just" | "really") {
            let x = verb(w.get(2)?)?;
            rest[0] = x.to_string();
        }
        Some((v.to_string(), yours(&rest.join(" "))))
    };
    let end = |t: String| Some(t.trim().to_string());
    if let Some(q) = cut("if ").or_else(|| cut("whether ")).or_else(|| cut("asking if ")).or_else(|| cut("asking whether ")).or_else(|| cut("to ask if ")).or_else(|| cut("to ask whether ")) {
        for (from, to) in [("i can ", "Can I "), ("i could ", "Could I "), ("we can ", "Can we "), ("we could ", "Could we "), ("we're ", "Are we "), ("we are ", "Are we "), ("i should ", "Should I "), ("we should ", "Should we ")] {
            if q.to_lowercase().starts_with(from) {
                return end(format!("{to}{}?", yours(&q[from.len()..])));
            }
        }
        let (v, rest) = clause(&q)?;
        return end(match v.as_str() {
            "need" | "want" | "owe" | "get" | "know" | "like" | "have" if !rest.starts_with("been") => format!("Do you {v} {rest}?"),
            "still" | "already" | "really" => {
                let (a, b) = rest.split_once(' ').unwrap_or((&rest, ""));
                match a {
                    "need" | "want" | "have" | "owe" | "like" | "know" => format!("Do you {v} {a} {b}").trim_end().to_string() + "?",
                    _ => return None,
                }
            }
            "are" | "were" | "have" | "can" | "could" | "will" | "would" | "should" | "did" | "do" => format!("{} you {rest}?", super::edit::capital(&v)),
            _ => return None,
        });
    }
    for (from, to) in [
        ("where he is", "Where are you"), ("where she is", "Where are you"), ("where they are", "Where are you"), ("where he's ", "Where are you "), ("where she's ", "Where are you "),
        ("when he's ", "When are you "), ("when she's ", "When are you "), ("when they're ", "When are you "), ("what time he's ", "What time are you "), ("what time she's ", "What time are you "),
        ("how he's ", "How are you "), ("how she's ", "How are you "), ("how they're ", "How are you "), ("how he is", "How are you"), ("how she is", "How are you"),
    ] {
        if let Some(r) = cut(from) {
            return end(format!("{to}{}?", if r.is_empty() { r } else if to.ends_with(' ') { yours(&r) } else { format!(" {}", yours(&r)) }));
        }
    }
    if let Some(r) = cut("asking for ").or_else(|| cut("to ask for ")) {
        return end(format!("Could I have {}, please?", yours(&r)));
    }
    for f in ["saying sorry ", "to say sorry ", "apologising ", "apologizing ", "to apologise ", "to apologize "] {
        if let Some(r) = cut(f) {
            return end(format!("Sorry {}", yours(&r)));
        }
    }
    if let Some(r) = cut("to say ") {
        return end(r);
    }
    if let Some(r) = cut("not to ") {
        return end(format!("Please don't {}", yours(&r)));
    }
    if let Some(r) = cut("to ") {
        return end(format!("Please {}", yours(&r)));
    }
    let t = cut("that ").unwrap_or_else(|| p.clone());
    let l = t.to_lowercase();
    if let Some(w) = ["his ", "her ", "their "].iter().find(|w| l.starts_with(**w)) {
        return end(format!("Your {}", yours(&t[w.len()..])));
    }
    let (v, rest) = clause(&t)?;
    end(if v == "are" && l.split(' ').next().is_some_and(|w| w.contains('\'')) { format!("You're {rest}") } else { format!("You {v} {rest}") })
}
/// What the message says: your words, or written for you. Err: what to say instead.
fn words_of(s: &Step, what: &str) -> Result<Option<String>, String> {
    if !s.slot("text").is_empty() {
        return Ok(Some(sentence(s.slot("text"))));
    }
    let about = s.slot("about");
    if about.is_empty() {
        return Ok(None);
    }
    if let Some(q) = asked(about) {
        return Ok(Some(sentence(&q)));
    }
    super::voice::switching();
    let to = if s.slot("to").is_empty() { String::new() } else { format!(" to {}", s.slot("to")) };
    screen::compose(&format!("{what}{to}, as if I wrote it myself: {about}. No subject line, no signature")).map(Some)
}
/// Short enough to be asked aloud.
fn brief(t: &str) -> String {
    let c: String = t.chars().take(90).collect();
    if c.len() < t.len() { format!("{}…", c.trim_end()) } else { c }
}
fn fill(q: String, f: impl FnOnce(String) -> Did + Send + 'static) -> Did {
    Did::Fill(q, Box::new(f))
}
fn with(s: &Step, k: &str, v: &str) -> Step {
    let mut s = s.clone();
    s.slots.retain(|x| x.0 != k);
    s.slots.push((k.into(), v.into()));
    s
}

// ------------------------------------------------------------------ chat apps

struct Chat {
    label: &'static str,
    says: &'static [&'static str],
    exe: &'static [&'static str],
    /// its page, when the app isn't on this PC; "": it has none
    web: &'static str,
    /// the key that opens its "go to a person" box, when the box can't be found
    find: &'static str,
}
const CHATS: &[Chat] = &[
    Chat { label: "Teams", says: &["teams", "team", "microsoft teams"], exe: &["ms-teams", "teams"], web: "https://teams.microsoft.com/", find: "ctrl+e" },
    Chat { label: "WhatsApp", says: &["whatsapp", "whats app", "watsapp"], exe: &["whatsapp", "whatsapp.root"], web: "https://web.whatsapp.com/", find: "ctrl+f" },
    Chat { label: "Telegram", says: &["telegram"], exe: &["telegram"], web: "https://web.telegram.org/k/", find: "ctrl+k" },
    Chat { label: "Slack", says: &["slack"], exe: &["slack"], web: "", find: "ctrl+k" },
    Chat { label: "Discord", says: &["discord"], exe: &["discord"], web: "https://discord.com/channels/@me", find: "ctrl+k" },
    Chat { label: "Signal", says: &["signal"], exe: &["signal"], web: "", find: "ctrl+f" },
    Chat { label: "Messenger", says: &["messenger", "facebook messenger", "facebook"], exe: &["messenger"], web: "https://www.messenger.com/", find: "ctrl+k" },
    Chat { label: "Instagram", says: &["instagram", "insta"], exe: &["instagram"], web: "https://www.instagram.com/direct/inbox/", find: "" },
];
const MAILS: &[&str] = &["olk", "outlook", "hxoutlook", "thunderbird", "mailspring", "emclient"];

fn chat_named(app: &str) -> Option<&'static Chat> {
    let p = plain(app);
    CHATS.iter().find(|c| c.says.contains(&p.as_str()))
}
fn exe(w: &control::AppWin) -> String {
    w.exe.to_lowercase().trim_end_matches(".exe").to_string()
}
/// This window is a chat app's.
pub fn chat_app(h: isize) -> bool {
    control::app_windows().iter().find(|w| w.hwnd == h).is_some_and(|w| CHATS.iter().any(|c| c.exe.contains(&exe(w).as_str())))
}
fn is_mail(f: &Front) -> bool {
    MAILS.contains(&f.exe.as_str()) || f.browser() && ["gmail", "outlook", "proton mail", "yahoo mail"].iter().any(|m| f.title.to_lowercase().contains(m))
}
fn chat_in(f: &Front) -> Option<&'static Chat> {
    let t = f.title.to_lowercase();
    CHATS.iter().find(|c| c.exe.contains(&f.exe.as_str()) || f.browser() && t.contains(&c.label.to_lowercase()))
}
/// The app you meant: the one you said, the one in front, or the only one that's open.
fn which_chat(s: &Step) -> Result<&'static Chat, Did> {
    if !s.slot("app").is_empty() {
        return chat_named(s.slot("app")).ok_or_else(|| Did::Cant(format!("I can't send messages with {} yet.", named(s.slot("app")))));
    }
    if username(s.slot("to")).is_some() {
        return Ok(&CHATS[2]);
    }
    if let Some(c) = screen::front().as_ref().and_then(chat_in) {
        return Ok(c);
    }
    let ws = control::app_windows();
    let open: Vec<&Chat> = CHATS.iter().filter(|c| ws.iter().any(|w| !w.remote && c.exe.contains(&exe(w).as_str()))).collect();
    if let [one] = open.as_slice() {
        return Ok(one);
    }
    let mut l: Vec<&Chat> = if open.is_empty() { CHATS.iter().filter(|c| agent::resolve_open(c.says[0]).is_some_and(|t| !t.1.starts_with("http"))).collect() } else { open };
    if l.is_empty() {
        l = CHATS[..3].iter().collect();
    }
    if let [one] = l.as_slice() {
        return Ok(one);
    }
    let s = s.clone();
    Err(Did::Choose(
        format!("On which app should I write to {}?", named(s.slot("to"))),
        l.into_iter().take(4).map(|c| { let s = with(&s, "app", c.says[0]); (c.label.to_string(), Box::new(move || go(&s)) as Act) }).collect(),
    ))
}
/// The same order again, now that he knows more.
fn go(s: &Step) -> Did {
    match s.intent.as_str() {
        "call" => call(s),
        "share" => share(s),
        _ => message(s),
    }
}

/// Its window, up and in front.
fn bring(c: &Chat) -> Result<isize, String> {
    let ws = control::app_windows();
    let up = |h: isize| {
        if crate::win::foreground_hwnd() != h {
            control::focus(h);
            pause(450);
        }
        if crate::win::foreground_hwnd() == h { Ok(h) } else { Err(format!("{} wouldn't come to the front.", c.label)) }
    };
    if let Some(w) = ws.iter().find(|w| !w.remote && c.exe.contains(&exe(w).as_str())) {
        return up(w.hwnd);
    }
    // its page, when that's what you have open
    let f = |w: &control::AppWin| Front { exe: exe(w), title: w.title.clone(), ..Default::default() };
    if let Some(w) = ws.iter().find(|w| !w.remote && f(w).browser() && w.title.to_lowercase().contains(&c.label.to_lowercase())) {
        return up(w.hwnd);
    }
    let target = match agent::resolve_open(c.says[0]).map(|t| t.1).filter(|t| !t.starts_with("http")) {
        Some(t) => t,
        None if c.web.is_empty() => return Err(format!("{} isn't on this PC.", c.label)),
        None => c.web.to_string(),
    };
    if !crate::win::shell_open(&target) {
        return Err(format!("{} didn't open.", c.label));
    }
    // (an app that starts with Windows may be signing in: it gets a while)
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(20) && !called_off() {
        pause(400);
        if let Some(w) = control::app_windows().iter().find(|w| !w.remote && (c.exe.contains(&exe(w).as_str()) || f(w).browser() && w.title.to_lowercase().contains(&c.label.to_lowercase()))) {
            pause(1800);
            return up(w.hwnd);
        }
    }
    Err(format!("{} didn't come up in time.", c.label))
}

/// "Rahul Sharma, last message at 10:32, …" → "Rahul Sharma"
fn who_in(label: &str) -> String {
    let t = label.trim_start_matches("Chat ").trim_start_matches("Group chat ").trim_start_matches("Direct message with ");
    let cut = t.find([',', '\n', '(', '|', '·', ':']).unwrap_or(t.len());
    t[..cut].split_whitespace().take(5).collect::<Vec<_>>().join(" ")
}
/// The entries in the list that are really called that.
fn hits(all: &[(&str, &str)], who: &str) -> Vec<(usize, String)> {
    let want: Vec<String> = plain(who.trim_end_matches("'s").trim_end_matches("’s")).split(' ').filter(|w| !["the", "my", "group", "chat", "channel"].contains(w)).map(String::from).collect();
    let mut out: Vec<(usize, String)> = Vec::new();
    for (i, (k, n)) in all.iter().enumerate() {
        if !["list item", "tree item", "item", "button", "link", "tab", "option"].contains(k) || n.len() < 2 {
            continue;
        }
        let w = who_in(n);
        let p = plain(&w);
        let has: Vec<&str> = p.split(' ').collect();
        if !want.is_empty() && want.iter().all(|x| has.iter().any(|h| h == x)) && !["search", "find", "clear", "close", "results"].iter().any(|b| has.contains(b)) && !out.iter().any(|o| plain(&o.1) == p) {
            out.push((i, w));
        }
    }
    // the whole name is the one you mean
    let whole = want.join(" ");
    if out.iter().filter(|o| plain(&o.1) == whole).count() == 1 {
        out.retain(|o| plain(&o.1) == whole);
    }
    out
}
fn people_on(h: isize, who: &str) -> Vec<String> {
    let found = std::cell::RefCell::new(Vec::new());
    let _ = ui::spot(h, &|all| {
        *found.borrow_mut() = hits(all, who);
        None
    });
    found.into_inner().into_iter().map(|x| x.1).collect()
}
fn click_person(h: isize, who: &str) -> bool {
    let Some((r, _)) = ui::spot(h, &|all| hits(all, who).first().map(|x| x.0)) else { return false };
    ui::click_point(h, (r.0 + r.2) / 2, (r.1 + r.3) / 2)
}

enum Opened {
    /// the window, the name he sees there, and whether he's sure it's them
    Chat(isize, String, bool),
    Which(Vec<String>),
}
/// The conversation with them, open and in front.
fn open_chat(c: &Chat, to: &str) -> Result<Opened, String> {
    // a user name or an address has a link of its own, straight to the person
    let link = match (c.label, username(to), address(to)) {
        ("Telegram", Some(u), _) if registered("tg") => Some((format!("tg://resolve?domain={u}"), format!("@{u}"))),
        ("Telegram", Some(u), _) => Some((format!("https://web.telegram.org/k/#@{u}"), format!("@{u}"))),
        ("Teams", _, Some(a)) => Some((format!("https://teams.microsoft.com/l/chat/0/0?users={}", enc(&a)), a)),
        _ => None,
    };
    if let Some((l, who)) = link {
        if !crate::win::shell_open(&l) {
            return Err(format!("{} didn't open.", c.label));
        }
        pause(3500);
        let h = bring(c)?;
        let open = opens(h, who.trim_start_matches('@'));
        return Ok(Opened::Chat(h, who, open));
    }
    let h = bring(c)?;
    // on the screen already?
    let mut seen = people_on(h, to);
    if seen.is_empty() {
        if !ui::focus_kind(h, true) {
            if c.find.is_empty() || !ui::keys(c.find).starts_with("Pressed") {
                return Err(format!("I couldn't find where to search for people in {}.", c.label));
            }
            pause(500);
        }
        ui::press("ctrl+a");
        ui::words(&named(to)).map_err(|e| if e.contains("password") { format!("{} is asking for a password.", c.label) } else { e })?;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) && !called_off() {
            pause(500);
            seen = people_on(h, to);
            if !seen.is_empty() && t.elapsed() > Duration::from_millis(900) {
                break;
            }
        }
    }
    if called_off() {
        return Err(String::new());
    }
    if crate::win::foreground_hwnd() != h {
        return Err("Another window came to the front, so I stopped.".into());
    }
    match seen.len() {
        // the app doesn't say what's in its list: its first hit, and you look at the name yourself
        0 => {
            ui::press("enter");
            pause(1200);
            Ok(Opened::Chat(h, named(to), opens(h, to)))
        }
        1 => {
            if !click_person(h, &seen[0]) {
                ui::press("enter");
            }
            pause(500);
            let who = seen.remove(0);
            let open = opens(h, &who);
            Ok(Opened::Chat(h, who, open))
        }
        _ => Ok(Opened::Which(seen)),
    }
}
fn titled(h: isize, who: &str) -> bool {
    let t = control::app_windows().into_iter().find(|w| w.hwnd == h).map(|w| plain(&w.title)).unwrap_or_default();
    plain(who).split(' ').all(|w| t.split(' ').any(|x| x == w))
}
/// Is it really their chat that's open? Their name is in the window's title, or somewhere in it that
/// isn't a row of a list: at the top of the chat, or on the box ("Message Anna").
fn theirs(h: isize, who: &str) -> bool {
    titled(h, who) || board::view(h).is_ok_and(|v| named_outside_a_list(&v, who))
}
fn named_outside_a_list(v: &[board::Item], who: &str) -> bool {
    let want = plain(who);
    let want: Vec<&str> = want.split(' ').collect();
    v.iter().any(|i| {
        let n = plain(&i.name);
        let has: Vec<&str> = n.split(' ').collect();
        !i.row && !matches!(i.kind, "list item" | "tree item" | "item") && has.len() <= want.len() + 6 && !has.contains(&"search") && want.iter().all(|w| has.contains(w))
    })
}
/// It takes a moment to open.
fn opens(h: isize, who: &str) -> bool {
    (0..8).any(|i| { if i > 0 { pause(300) } theirs(h, who) })
}
fn registered(scheme: &str) -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CLASSES_ROOT).open_subkey(scheme).is_ok_and(|k| k.get_raw_value("URL Protocol").is_ok())
}
fn which_one(s: &Step, l: Vec<String>) -> Did {
    Did::Choose(format!("Which {}?", named(s.slot("to"))), l.into_iter().take(5).map(|n| { let s = with(s, "to", &n); (n, Box::new(move || go(&s)) as Act) }).collect())
}

// ------------------------------------------------------------------ sending

/// The same words, however the app spaces them.
fn squash(t: &str) -> String {
    t.replace(['\u{200b}', '\u{200e}', '\u{feff}'], "").split_whitespace().collect::<Vec<_>>().join(" ")
}
/// Your words are in there (a mail has a signature under them).
fn holds(v: &str, text: &str) -> bool {
    let flat = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let (f, s) = (flat(text), squash(text));
    if f.is_empty() { !s.is_empty() && squash(v).contains(&s) } else { flat(v).contains(&f) }
}
/// What goes out, all of it: you may be on your phone, where you can't see the box. `there`: what the
/// box holds. In a chat Enter sends that, an old draft in front of your words included.
fn shown(text: &str, there: Option<&str>, chat: bool) -> String {
    let t = there.filter(|v| chat && squash(v) != squash(text)).map_or(text.to_string(), squash);
    // (Telegram takes 4096, counted like this)
    let mut n = 0;
    let c: String = t.chars().take_while(|c| { n += c.len_utf16(); n <= 3600 }).collect();
    let left = t.chars().count() - c.chars().count();
    if left > 0 { format!("{c}… (and {left} more letters: read those on the PC before you say yes)") } else { c }
}
/// Is what's in the box now not what you say yes to? `then`: what it held when you were asked. None: he
/// couldn't read it then; if he can now, a chat has to hold your words and nothing more. (A mail's
/// signature can't be told from something added, so there it's only the first look that counts.)
fn drifted(then: Option<&str>, now: Option<&str>, text: &str, chat: bool) -> bool {
    match (then, now) {
        (Some(t), now) => now.is_none_or(|n| squash(n) != squash(t)),
        (None, Some(n)) => chat && holds(n, text) && squash(n) != squash(text),
        (None, None) => false,
    }
}
/// Your words are in the box: the last look is yours.
fn sure_then_send(h: isize, text: String, who: String, app: String, sure: bool, keys: &'static str) -> Did {
    // what you say yes to. None: this app doesn't let him read its box (or it's files that go)
    let then = (0..3).find_map(|i| { if i > 0 { pause(200) } ui::focused_value().filter(|v| holds(v, &text)) });
    let q = format!("Send “{}” to {who} on {app}?{}", shown(&text, then.as_deref(), keys == "enter"), if sure { "" } else { " I can't tell for sure who's open: check the name at the top." });
    let named = theirs(h, &who);
    Did::Choose(q, vec![
        ("Yes".into(), Box::new(move || {
            if crate::win::foreground_hwnd() != h {
                control::focus(h);
                pause(400);
            }
            if crate::win::foreground_hwnd() != h {
                return Did::Cant("That window isn't in front any more, so I didn't send it.".into());
            }
            // (the question may have taken the keyboard out of the box)
            if !ui::typing_spot() {
                ui::focus_kind(h, false);
            }
            if named && !theirs(h, &who) {
                return Did::Cant(format!("{who}'s chat isn't open any more, so I didn't send it."));
            }
            let holds = || ui::focused_value().is_some_and(|v| holds(&v, &text));
            // your yes was for those words, not for what somebody put there since
            if (0..5).all(|i| { if i > 0 { pause(150) } drifted(then.as_deref(), ui::focused_value().as_deref(), &text, keys == "enter") }) {
                return Did::Cant("What's in the box isn't what you said yes to any more, so I didn't send it.".into());
            }
            let there = then.is_some() || holds();
            if !ui::keys(keys).starts_with("Pressed") {
                return Did::Cant("It didn't take the key, so it isn't sent.".into());
            }
            // gone from the box: it went
            if there && (0..10).all(|_| { pause(300); crate::win::foreground_hwnd() == h && holds() }) {
                return Did::Cant(format!("I pressed send, but it's still in the box. It may not have gone to {who}."));
            }
            Did::Done(if there { format!("Sent to {who}.") } else { format!("I pressed send for {who}. I can't read that box, so have a look that it went.") })
        })),
        ("No".into(), Box::new(|| Did::Cant("OK, I left it there, not sent.".into()))),
    ])
}
fn put_in_chat(h: isize, c: &Chat, text: &str) -> Result<(), String> {
    if !ui::focus_kind(h, false) && !ui::typing_spot() {
        return Err(format!("The chat is open, but I can't find where to write in {}.", c.label));
    }
    // Enter sends in a chat: a line break would be gone before you said yes
    ui::words(&one_line(text)).map_err(|e| if e.contains("password") { "That's a password box, and I never type there.".into() } else { e })
}
fn one_line(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// "Tell her I'm late": whoever's chat is open.
fn pronoun(to: &str) -> bool {
    ["him", "her", "them", "he", "she", "they"].contains(&plain(to).as_str())
}

/// "Text Dave that I'm stuck in traffic."
pub fn message(s: &Step) -> Did {
    if s.slot("to").is_empty() {
        let s = s.clone();
        return fill("Who is it for?".into(), move |a| message(&with(&s, "to", &a)));
    }
    if pronoun(s.slot("to")) {
        let s = with(s, "to", "");
        return if screen::front().is_some_and(|f| !f.remote && (is_mail(&f) || chat_in(&f).is_some())) { reply(&s) } else { message(&s) };
    }
    if plain(s.slot("app")).contains("mail") || plain(s.slot("app")) == "outlook" || address(s.slot("to")).is_some() && s.slot("app").is_empty() {
        return email(s);
    }
    let c = match which_chat(s) {
        Ok(c) => c,
        Err(d) => return d,
    };
    let text = match words_of(s, "a short chat message") {
        Ok(Some(t)) => t,
        Ok(None) => {
            let s = s.clone();
            return fill(format!("What should I say to {}?", named(s.slot("to"))), move |a| message(&with(&s, "text", &a)));
        }
        Err(e) => return Did::Cant(e),
    };
    match open_chat(c, s.slot("to")) {
        // (what's written for you isn't written again)
        Ok(Opened::Which(l)) => which_one(&with(&with(s, "about", ""), "text", &text), l),
        Ok(Opened::Chat(h, who, sure)) => match put_in_chat(h, c, &text) {
            Ok(()) => sure_then_send(h, text, who, c.label.into(), sure, "enter"),
            Err(e) => Did::Cant(e),
        },
        Err(e) => Did::Cant(e),
    }
}

/// A subject when you gave none: what it starts with.
fn subject(text: &str) -> String {
    let t = text.split(['.', '?', '!', '\n']).next().unwrap_or("");
    let w: Vec<&str> = t.split_whitespace().take(7).collect();
    w.join(" ")
}
/// "Email my boss that I'm sick today."
pub fn email(s: &Step) -> Did {
    let to = s.slot("to").to_string();
    if to.is_empty() {
        let s = s.clone();
        return fill("Who is it for?".into(), move |a| email(&with(&s, "to", &a)));
    }
    if pronoun(&to) {
        return email(&with(s, "to", ""));
    }
    // asked once, then he knows it
    let skip = !s.slot("skip").is_empty();
    let Some(addr) = mail_of(&to).or(skip.then(String::new)) else {
        let s = s.clone();
        return fill(format!("What's {}'s email address? Say it, or say “skip”.", named(&to)), move |a| {
            if plain(&a).contains("skip") {
                return email(&with(&s, "skip", "1"));
            }
            match address(&a) {
                Some(x) => {
                    remember(s.slot("to"), &x);
                    email(&s)
                }
                None => Did::Cant(format!("That didn't sound like an address to me: “{a}”. Say the order again and we'll have another go.")),
            }
        });
    };
    let text = match words_of(s, "an email") {
        Ok(Some(t)) => t,
        Ok(None) => {
            let s = s.clone();
            return fill(format!("What should it say to {}?", named(&to)), move |a| email(&with(&s, "text", &a)));
        }
        Err(e) => return Did::Cant(e),
    };
    let subj = if s.slot("subject").is_empty() { subject(&text) } else { sentence(s.slot("subject")) };
    match compose_mail(&addr, &subj, &text, s.said.to_lowercase().contains("gmail")) {
        Err(e) => Did::Cant(e),
        Ok(_) if addr.is_empty() => Did::Opened(format!("It's written. Put in {}'s address, then tell me to send it.", named(&to))),
        Ok(h) => sure_then_send(h, text, addr, "email".into(), true, "ctrl+enter").renamed(" on email?", " by email?"),
    }
}
trait Renamed {
    fn renamed(self, a: &str, b: &str) -> Did;
}
impl Renamed for Did {
    fn renamed(self, a: &str, b: &str) -> Did {
        let Did::Choose(mut q, v) = self else { return self };
        // (the last one: the same words may be in your message)
        if let Some(i) = q.rfind(a) {
            q.replace_range(i..i + a.len(), b);
        }
        Did::Choose(q, v)
    }
}
/// The mail window, filled in. Through the app that writes your mail, or Gmail.
fn compose_mail(to: &str, subject: &str, text: &str, gmail: bool) -> Result<isize, String> {
    let before: Vec<isize> = control::app_windows().iter().map(|w| w.hwnd).collect();
    let front_gmail = screen::front().is_some_and(|f| f.browser() && f.title.to_lowercase().contains("gmail"));
    let url = if gmail || front_gmail || !registered("mailto") {
        format!("https://mail.google.com/mail/?view=cm&fs=1&to={}&su={}&body={}", enc(to), enc(subject), enc(text))
    } else {
        format!("mailto:{}?subject={}&body={}", enc(to), enc(subject), enc(&text.replace('\n', "\r\n")))
    };
    if !crate::win::shell_open(&url) {
        return Err("The mail didn't open.".into());
    }
    // a window of its own, or a page in the one that's there
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(12) && !called_off() {
        pause(400);
        let ws = control::app_windows();
        let mail = |w: &&control::AppWin| !w.remote && (MAILS.contains(&exe(w).as_str()) || ["gmail", "compose", "outlook"].iter().any(|x| w.title.to_lowercase().contains(x)));
        let new = ws.iter().filter(mail).find(|w| !before.contains(&w.hwnd));
        if let Some(w) = new.or_else(|| ws.iter().find(mail).filter(|_| t.elapsed() > Duration::from_secs(4))) {
            pause(1200);
            if crate::win::foreground_hwnd() != w.hwnd {
                control::focus(w.hwnd);
                pause(400);
            }
            return Ok(w.hwnd);
        }
    }
    Err("I asked for a new email, but no mail window came up.".into())
}

/// "Reply that Friday works for me": to what's open in front.
pub fn reply(s: &Step) -> Did {
    let Some(f) = screen::front() else { return Did::Cant("There's no message in front to answer.".into()) };
    if f.remote {
        return Did::Cant("That's a remote desktop, and I never touch those.".into());
    }
    let (mail, chat) = (is_mail(&f), chat_in(&f));
    // someone by name, and no mail in front: that's a message to them
    if !s.slot("to").is_empty() && !mail {
        return message(s);
    }
    if !mail && chat.is_none() {
        return Did::Cant("Open the message first, then tell me what to reply.".into());
    }
    let text = match words_of(s, "a reply") {
        Ok(Some(t)) => t,
        Ok(None) => {
            let s = s.clone();
            return fill("What should I reply?".into(), move |a| reply(&with(&s, "text", &a)));
        }
        Err(e) => return Did::Cant(e),
    };
    if let Some(c) = chat.filter(|_| !mail) {
        return match put_in_chat(f.hwnd, c, &text) {
            Ok(()) => sure_then_send(f.hwnd, text, "this chat".into(), c.label.into(), true, "enter"),
            Err(e) => Did::Cant(e),
        };
    }
    if !answer_mail(&f, "reply") {
        return Did::Cant("I can't find Reply in there. Open the email first.".into());
    }
    match ui::words(&text) {
        Ok(()) => sure_then_send(f.hwnd, text, "them".into(), "email".into(), true, "ctrl+enter").renamed(" to them on email?", " as your reply?"),
        Err(e) => Did::Cant(e),
    }
}
/// Opens the box for an answer, with the cursor in it.
fn answer_mail(f: &Front, what: &str) -> bool {
    if crate::win::foreground_hwnd() != f.hwnd {
        control::focus(f.hwnd);
        pause(300);
    }
    let ok = if f.browser() { ui::named(f.hwnd, what).is_some_and(|n| ui::click_n(n).starts_with("Clicked")) } else { ui::keys(if what == "reply" { "ctrl+r" } else { "ctrl+f" }).starts_with("Pressed") };
    pause(1300);
    ok && ui::typing_spot()
}
/// "Forward this to Dave."
pub fn forward(s: &Step) -> Did {
    let Some(f) = screen::front().filter(is_mail) else { return Did::Cant("Open the email you want to forward first.".into()) };
    if f.remote {
        return Did::Cant("That's a remote desktop, and I never touch those.".into());
    }
    let to = s.slot("to").to_string();
    if to.is_empty() {
        let s = s.clone();
        return fill("Who should it go to?".into(), move |a| forward(&with(&s, "to", &a)));
    }
    if !answer_mail(&f, "forward") {
        return Did::Cant("I can't find Forward in there.".into());
    }
    let addr = mail_of(&to).unwrap_or(named(&to));
    if let Err(e) = ui::words(&addr) {
        return Did::Cant(e);
    }
    pause(1200);
    ui::press("tab"); // takes the suggestion
    let h = f.hwnd;
    yes_or_no(&format!("Forward it to {addr}? Check that the name is right."), move || {
        if crate::win::foreground_hwnd() != h && !control::focus(h) {
            return Did::Cant("The email isn't in front any more, so I didn't send it.".into());
        }
        pause(250);
        if ui::keys("ctrl+enter").starts_with("Pressed") { Did::Done(format!("Forwarded to {}.", named(&to))) } else { Did::Cant("It didn't go.".into()) }
    })
}

// ------------------------------------------------------------------ files

/// A picture of the screen you're on, as a file.
fn shot() -> Result<PathBuf, String> {
    let (x, y) = crate::win::cursor_pos();
    let m = crate::win::monitors().into_iter().find(|m| x >= m.bounds.x && x < m.bounds.x + m.bounds.w && y >= m.bounds.y && y < m.bounds.y + m.bounds.h).ok_or("I couldn't take a picture of the screen.")?;
    let _px = control::RealPixels::new();
    let r = windows::Win32::Foundation::RECT { left: m.bounds.x, top: m.bounds.y, right: m.bounds.x + m.bounds.w, bottom: m.bounds.y + m.bounds.h };
    let img = doer::eyes::grab(r)?;
    let d = crate::win::screenshots_dir();
    let _ = std::fs::create_dir_all(&d);
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let p = d.join(format!("Screenshot {secs}.png"));
    img.save(&p).map_err(|e| format!("The screenshot wasn't saved: {e}"))?;
    Ok(p)
}
/// Puts the file in the box you're in, the way Ctrl+V does. Your own clipboard comes back.
fn paste_files(p: &[PathBuf]) -> Result<(), String> {
    let was = crate::win::clipboard_save();
    if !crate::win::set_clipboard_files(p) {
        return Err("The clipboard was busy: try again.".into());
    }
    pause(150);
    let ok = ui::keys("ctrl+v").starts_with("Pressed");
    pause(1800);
    if let Some(w) = was {
        crate::win::clipboard_restore(&w);
    }
    if ok { Ok(()) } else { Err("It wouldn't take the file.".into()) }
}
/// The files to send: the ones you've selected, or the one you named.
fn files_for(s: &Step, f: impl Fn(Vec<PathBuf>) -> Did + Send + Sync + 'static) -> Did {
    let v = filejobs::picked(s);
    if v.is_empty() { return file_for(s, move |p| f(vec![p])) }
    if v.iter().any(|p| p.is_dir()) { return Did::Cant("A folder can't be sent as it is. Tell me to zip this, then send the zip.".into()) }
    if v.len() > 20 { return Did::Cant(format!("You've selected {} files. That's a lot to send: zip them first.", v.len())) }
    f(v)
}
/// "plan.pdf", "3 files (plan.pdf, a.png, b.png)"
fn files_label(v: &[PathBuf]) -> String {
    if let [p] = v { return file_label(p) }
    format!("{} files ({}{})", v.len(), v.iter().take(3).map(|p| file_label(p)).collect::<Vec<_>>().join(", "), if v.len() > 3 { "…" } else { "" })
}
fn file_for(s: &Step, f: impl Fn(PathBuf) -> Did + Send + Sync + 'static) -> Did {
    if plain(s.slot("kind")).contains("screenshot") && s.slot("name").is_empty() && s.slot("when").is_empty() {
        return match shot() {
            Ok(p) => f(p),
            Err(e) => Did::Cant(e),
        };
    }
    filejobs::one(s, "Which one should I send?", std::sync::Arc::new(f))
}
fn file_label(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// "Send me the invoice": to you, not to someone called Me.
pub fn to_me(s: &Step) -> bool {
    s.intent == "share" && is_you(s.slot("to"))
}
/// "Me", "my phone": you, whatever your folders are called.
pub fn is_you(to: &str) -> bool {
    ["me", "myself", "my phone", "phone", "the phone", "telegram", "my telegram", "me on telegram"].contains(&plain(to).as_str())
}
/// Your own files, to your phone: the chat you linked in Telegram, and nowhere else.
/// `quiet`: you asked from there, so the file is the answer.
pub fn send_me(s: &Step, quiet: bool) -> Did {
    if crate::notify::linked_chat().is_none() {
        return Did::Cant("Your phone isn't linked yet. Link Telegram in Settings, Phone, and I can send you files.".into());
    }
    let send = move |p: &Path| agent::send_to_you(p).map(|_| if quiet { String::new() } else { format!("Sent {} to your phone.", file_label(p)) });
    let said = super::tasks::number(s.slot("n"));
    // ("the photos from yesterday": all of them, ten at most)
    let n = said.unwrap_or(if filejobs::plural(s) { 10 } else { 1 }).clamp(1, 10) as usize;
    let here = filejobs::picked(s);
    if here.len() < 2 && n == 1 {
        return file_for(s, move |p| send(&p).map_or_else(Did::Cant, Did::Done));
    }
    if here.len() > 10 { return Did::Cant(format!("You've selected {} files, and I send ten at most. Zip them first.", here.len())) }
    let here_n = !here.is_empty();
    let v = if here_n { here } else { match filejobs::several(s, n) {
        Ok(v) => v,
        Err(e) => return Did::Cant(e),
    } };
    let more = !here_n && said.is_none() && filejobs::several(s, 11).is_ok_and(|v| v.len() > 10);
    let mut bad = Vec::new();
    for p in &v {
        if let Err(e) = send(p) {
            bad.push(e);
        }
    }
    let sent = v.len() - bad.len();
    if !bad.is_empty() {
        return Did::Cant(format!("I sent {sent} of {}. {}", v.len(), bad.join(" ")));
    }
    Did::Done(if more { "Those are the 10 newest: there are more. Say which ones, and I'll send them.".into() } else if said.is_some() && v.len() < n { format!("That's all I found: {sent}.") } else if quiet { String::new() } else { format!("Sent {sent} files to your phone.") })
}

/// "Take a screenshot and send it to my phone", asked at the PC.
pub fn screen_to_me(s: &Step) -> bool {
    let t = format!(" {} ", plain(&s.said));
    s.intent == "screenshot" && ([" send me ", " send it to me ", " send to me "].iter().any(|w| t.contains(w)) || [" to my phone ", " on my phone ", " to phone "].iter().any(|w| t.contains(w))) && crate::notify::linked_chat().is_some()
}
pub fn send_screen() -> Did {
    match shot().and_then(|p| agent::send_to_you(&p)) {
        Ok(()) => Did::Done("Sent a screenshot to your phone.".into()),
        Err(e) => Did::Cant(e),
    }
}

/// "Send the budget sheet to Anna on Teams."
pub fn share(s: &Step) -> Did {
    if to_me(s) {
        return send_me(s, false);
    }
    if s.slot("to").is_empty() {
        let s = s.clone();
        return fill("Who should it go to?".into(), move |a| share(&with(&s, "to", &a)));
    }
    let app = plain(s.slot("app"));
    let mail = app.contains("mail") || app == "outlook" || s.said.to_lowercase().contains("email") || app.is_empty() && address(s.slot("to")).is_some();
    if mail {
        let addr = mail_of(s.slot("to")).unwrap_or_default();
        let who = named(s.slot("to"));
        return files_for(s, move |v| {
            let (name, p) = (files_label(&v), &v[0]);
            let h = match compose_mail(&addr, p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default().as_str(), if v.len() > 1 { "Here they are." } else { "Here it is." }, false) {
                Ok(h) => h,
                Err(e) => return Did::Cant(e),
            };
            ui::focus_main(h);
            if let Err(e) = paste_files(&v) {
                return Did::Cant(e);
            }
            if addr.is_empty() {
                return Did::Opened(format!("{name} is in an email. Put in {who}'s address, then tell me to send it."));
            }
            sure_then_send(h, name, addr.clone(), "email".into(), true, "ctrl+enter").renamed(" on email?", " by email?")
        });
    }
    let c = match which_chat(s) {
        Ok(c) => c,
        Err(d) => return d,
    };
    let s2 = s.clone();
    files_for(s, move |v| match open_chat(c, s2.slot("to")) {
        Ok(Opened::Which(l)) => Did::Choose(format!("Which {}?", named(s2.slot("to"))), l.into_iter().take(5).map(|n| { let s = with(&s2, "to", &n); (n, Box::new(move || share(&s)) as Act) }).collect()),
        Ok(Opened::Chat(h, who, sure)) => {
            if !ui::focus_kind(h, false) && !ui::typing_spot() {
                return Did::Cant(format!("The chat is open, but I can't find where to write in {}.", c.label));
            }
            match paste_files(&v) {
                Ok(()) => sure_then_send(h, files_label(&v), who, c.label.into(), sure, "enter"),
                Err(e) => Did::Cant(e),
            }
        }
        Err(e) => Did::Cant(e),
    })
}
/// "Attach my resume": to the mail or chat in front.
pub fn attach(s: &Step) -> Did {
    let Some(f) = screen::front() else { return Did::Cant("There's no email or chat in front.".into()) };
    if f.remote {
        return Did::Cant("That's a remote desktop, and I never touch those.".into());
    }
    if !is_mail(&f) && chat_in(&f).is_none() && !f.browser() {
        return Did::Cant(format!("{} isn't a mail or chat app. Open the email first.", f.app));
    }
    files_for(s, move |v| {
        if crate::win::foreground_hwnd() != f.hwnd {
            control::focus(f.hwnd);
            pause(400);
        }
        if !ui::typing_spot() && !ui::focus_kind(f.hwnd, false) {
            ui::focus_main(f.hwnd);
        }
        match paste_files(&v) {
            Ok(()) => Did::Done(format!("Attached {}.", files_label(&v))),
            Err(e) => Did::Cant(e),
        }
    })
}

// ------------------------------------------------------------------ calls and meetings

/// "Call Dave on Teams", "video call Mum".
pub fn call(s: &Step) -> Did {
    let to = s.slot("to").to_string();
    if to.is_empty() {
        let s = s.clone();
        return fill("Who should I call?".into(), move |a| call(&with(&s, "to", &a)));
    }
    if pronoun(&to) {
        return call(&with(s, "to", ""));
    }
    let number: String = joined(&to).chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
    if number.len() >= 6 && joined(&to).chars().all(|c| c.is_ascii_digit() || "+-".contains(c)) {
        return yes_or_no(&format!("Call {number}?"), move || if crate::win::shell_open(&format!("tel:{number}")) { Did::Done("Here's the call.".into()) } else { Did::Cant("No app here can call numbers.".into()) });
    }
    let video = plain(s.slot("how")).contains("video") || plain(&s.said).contains("video") || plain(&s.said).contains("facetime");
    let c = match which_chat(s) {
        Ok(c) => c,
        Err(d) => return d,
    };
    match open_chat(c, &to) {
        Ok(Opened::Which(l)) => which_one(s, l),
        Ok(Opened::Chat(h, who, sure)) => yes_or_no(&format!("{} {who} on {}?{}", if video { "Video call" } else { "Call" }, c.label, if sure { "" } else { " Check the name at the top first." }), move || {
            if crate::win::foreground_hwnd() != h && !control::focus(h) {
                return Did::Cant("The chat isn't in front any more, so I didn't call.".into());
            }
            pause(300);
            let names: &[&str] = if video { &["video call", "start video call", "start a video call", "video"] } else { &["audio call", "voice call", "start voice call", "start audio call", "start a voice call", "call", "audio"] };
            for n in names {
                if ui::named(h, n).is_some_and(|i| ui::click_n(i).starts_with("Clicked")) {
                    return Did::Done(format!("Calling {who}."));
                }
            }
            if c.label == "Teams" && ui::keys(if video { "alt+shift+v" } else { "alt+shift+a" }).starts_with("Pressed") {
                return Did::Done(format!("Calling {who}."));
            }
            Did::Cant(format!("The chat with {who} is open, but I can't find the call button."))
        }),
        Err(e) => Did::Cant(e),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Meet {
    Join,
    Leave,
    Camera,
    Hand,
    Share,
}
fn meeting_job(t: &str) -> Option<Meet> {
    let p = plain(t);
    let has = |l: &[&str]| p.split(' ').any(|w| l.contains(&w));
    // ("leave my camera on" is the camera, "join the video call" isn't)
    Some(if has(&["join", "rejoin", "enter", "into"]) {
        Meet::Join
    } else if has(&["camera", "cam", "webcam"]) || has(&["video"]) && has(&["on", "off", "start", "stop", "turn", "switch"]) {
        Meet::Camera
    } else if has(&["hand"]) {
        Meet::Hand
    } else if has(&["leave", "hang", "end", "exit", "drop", "quit", "out"]) {
        Meet::Leave
    } else if has(&["share", "present", "sharing", "presenting"]) {
        Meet::Share
    } else if has(&["in", "start", "pick", "answer", "accept"]) {
        Meet::Join
    } else {
        return None;
    })
}
/// (its window, Teams/Zoom/Meet): the meeting that's on.
fn meeting() -> Option<(isize, &'static str)> {
    let ws = control::app_windows();
    let kind = |w: &control::AppWin| {
        let (e, t) = (exe(w), w.title.to_lowercase());
        if w.remote {
            None
        } else if e == "zoom" {
            Some("zoom")
        } else if t.starts_with("meet") && (Front { exe: e.clone(), ..Default::default() }).browser() {
            Some("meet")
        } else if ["ms-teams", "teams"].contains(&e.as_str()) {
            Some("teams")
        } else {
            None
        }
    };
    let all: Vec<_> = ws.iter().filter_map(|w| kind(w).map(|k| (w, k))).collect();
    // (Teams has its own window for the meeting)
    all.iter().find(|(w, k)| *k != "teams" || ["meeting", "call"].iter().any(|x| w.title.to_lowercase().contains(x))).or(all.first()).map(|(w, k)| (w.hwnd, *k))
}
/// "Leave the call", "turn my camera off", "put my hand up", "join my next meeting".
pub fn meet(s: &Step) -> Did {
    let Some(job) = meeting_job(&format!("{} {}", s.slot("do"), s.said)) else { return Did::Model };
    let Some((h, app)) = meeting() else { return Did::Cant("I can't see a meeting open.".into()) };
    if !control::focus(h) && crate::win::foreground_hwnd() != h {
        return Did::Cant("The meeting window wouldn't come to the front.".into());
    }
    pause(450);
    if job == Meet::Join {
        for n in ["join now", "join", "join meeting", "join with computer audio", "ask to join", "rejoin", "accept", "answer"] {
            if ui::named(h, n).is_some_and(|i| ui::click_n(i).starts_with("Clicked")) {
                return Did::Done("Joining.".into());
            }
        }
        return Did::Cant("I can't see a Join button. Is the meeting on your calendar page?".into());
    }
    let key = match (app, job) {
        ("teams", Meet::Camera) => "ctrl+shift+o",
        ("teams", Meet::Hand) => "ctrl+shift+k",
        ("teams", Meet::Leave) => "ctrl+shift+h",
        ("teams", Meet::Share) => "ctrl+shift+e",
        ("zoom", Meet::Camera) => "alt+v",
        ("zoom", Meet::Hand) => "alt+y",
        ("zoom", Meet::Leave) => "alt+q",
        ("zoom", Meet::Share) => "alt+s",
        (_, Meet::Camera) => "ctrl+e",
        (_, Meet::Hand) => "ctrl+alt+h",
        (_, Meet::Leave) => "ctrl+w",
        (_, _) => return Did::Cant("Meet has no key for that: press Present now.".into()),
    };
    // the camera has one key for both ways: what its button says tells which way it is
    if job == Meet::Camera {
        let p = plain(&s.said);
        let off = p.split(' ').any(|w| ["off", "stop", "disable", "hide", "kill", "close"].contains(&w));
        let on_now = ["turn off camera", "turn camera off", "stop video", "stop my video", "camera on"].iter().any(|n| ui::named(h, n).is_some());
        let off_now = ["turn on camera", "turn camera on", "start video", "start my video", "camera off"].iter().any(|n| ui::named(h, n).is_some());
        if off && off_now || !off && on_now {
            return Did::Done(format!("Your camera is {} already.", if off { "off" } else { "on" }));
        }
    }
    if !ui::keys(key).starts_with("Pressed") {
        return Did::Cant("The meeting didn't take the key.".into());
    }
    Did::Done(match job {
        Meet::Leave => "You're out of the meeting.",
        Meet::Hand => "Done: your hand.",
        Meet::Share => "Pick what to share.",
        _ => "Done: your camera.",
    }.into())
}

/// "Any new mail?", "did Sam email me?": his inbox, in front of you.
pub fn mail(s: &Step) -> Did {
    let front = screen::front().filter(is_mail);
    let h = match front {
        Some(f) => f.hwnd,
        None => {
            let open = control::app_windows().into_iter().find(|w| !w.remote && is_mail(&Front { exe: exe(w), title: w.title.clone(), ..Default::default() }));
            match open {
                Some(w) if control::focus(w.hwnd) => w.hwnd,
                _ => {
                    let target = agent::resolve_open("outlook").map(|t| t.1).filter(|t| !t.starts_with("http")).unwrap_or("https://mail.google.com".into());
                    let before: Vec<isize> = control::app_windows().iter().map(|w| w.hwnd).collect();
                    if !crate::win::shell_open(&target) {
                        return Did::Cant("Your mail didn't open.".into());
                    }
                    match screen::arrived(&before, "mail") {
                        Some(h) => h,
                        None => return Did::Opened("Here's your mail.".into()),
                    }
                }
            }
        }
    };
    let from = s.slot("from");
    if from.is_empty() {
        return Did::Opened("Here's your inbox.".into());
    }
    pause(500);
    if !ui::focus_kind(h, true) {
        ui::keys("ctrl+e");
        pause(500);
    }
    ui::press("ctrl+a");
    match ui::words(&format!("from:{}", mail_of(from).unwrap_or(from.to_string()))) {
        Ok(()) => {
            ui::press("enter");
            Did::Opened(format!("Here's what {} sent you.", named(from)))
        }
        Err(e) => Did::Cant(e),
    }
}

/// What he'd ask when he's only nearly sure.
pub fn question(s: &Step) -> Option<String> {
    let to = if s.slot("to").is_empty() { String::new() } else { format!(" to {}", named(s.slot("to"))) };
    let app = if s.slot("app").is_empty() { String::new() } else { format!(" on {}", named(s.slot("app"))) };
    let t = if s.slot("text").is_empty() { String::new() } else { format!(": “{}”", brief(s.slot("text"))) };
    Some(match s.intent.as_str() {
        "message" => format!("Write a message{to}{app}{t}?"),
        "email" => format!("Write an email{to}{t}?"),
        "reply" => format!("Reply{t}?"),
        "forward" => format!("Forward this{to}?"),
        "share" if to_me(s) => format!("Send {} to your phone?", [s.slot("n"), s.slot("when"), s.slot("name"), s.slot("kind")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")),
        "share" => format!("Send {}{to}{app}?", if s.slot("name").is_empty() { s.slot("kind") } else { s.slot("name") }),
        "attach" => format!("Attach {}?", if s.slot("name").is_empty() { s.slot("kind") } else { s.slot("name") }),
        "call" => format!("Call {}{app}?", named(s.slot("to"))),
        "mail" => "Open your inbox?".into(),
        "meet" => format!("In your meeting: {}?", s.slot("do")),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn you_see_all_of_what_goes_out() {
        let long = "Grüße, see you at the station at nine 🚆 ".repeat(20);
        assert_eq!(shown(&long, None, true), long);
        // an app that spaces it differently, a signature under a mail: your words
        assert_eq!(shown("See you at nine", Some("See you\u{a0}at nine\u{200b}\r\n"), true), "See you at nine");
        assert_eq!(shown("See you at nine", Some("See you at nine\r\n\r\nKind regards, Asha"), false), "See you at nine");
        // an old draft goes out with them
        assert_eq!(shown("See you at nine", Some("I hate this. See you at nine"), true), "I hate this. See you at nine");
        // too long for a phone message: it says so
        let huge = shown(&"🚆a".repeat(3000), None, true);
        assert!(huge.encode_utf16().count() < 3800 && huge.contains("(and 3600 more letters"), "{}", &huge[huge.len() - 90..]);
    }
    #[test]
    fn his_words_are_in_the_box() {
        assert!(holds("Hi Asha,\r\nI'm late.\r\n-- \r\nBo", "Hi Asha, I'm late."));
        assert!(!holds("https://web.whatsapp.com/", "Hi Asha"));
        assert!(holds("👍", "👍") && !holds("👎", "👍") && !holds("anything", ""));
        assert_ne!(squash("Yes, send 100"), squash("Yes, send 1000"));
    }
    #[test]
    fn nothing_goes_that_you_didnt_say_yes_to() {
        let t = "See you at nine";
        // he could read it: it has to be the same
        assert!(!drifted(Some(t), Some("See you at nine\r\n"), t, true));
        assert!(drifted(Some(t), Some("See you at nine. Bring the money"), t, true) && drifted(Some(t), None, t, true));
        // he couldn't, and now he can
        assert!(drifted(None, Some("See you at nine. Bring the money"), t, true) && !drifted(None, Some(t), t, true));
        // still can't, or it's something else that has the cursor (a page's address): he says he couldn't check
        assert!(!drifted(None, None, t, true) && !drifted(None, Some("https://web.whatsapp.com/"), t, true));
        assert!(!drifted(None, Some("See you at nine\r\nKind regards, Asha"), t, false));
    }
    #[test]
    fn only_the_question_is_reworded() {
        let d = Did::Choose("Send “are you on email?” to a@b.c on email?".into(), vec![]).renamed(" on email?", " by email?");
        assert!(matches!(d, Did::Choose(q, _) if q == "Send “are you on email?” to a@b.c by email?"));
    }
    #[test]
    fn me_is_you() {
        let s = |to: &str, said: &str, intent: &str| Step { said: said.into(), intent: intent.into(), slots: vec![("name".into(), "invoice".into()), ("to".into(), to.into())], sure: 1.0 };
        for to in ["me", "My phone", "myself", "my telegram"] {
            assert!(to_me(&s(to, "", "share")), "{to}");
        }
        for to in ["", "Mehmet", "anna", "mum's phone"] {
            assert!(!to_me(&s(to, "", "share")), "{to}");
        }
        assert!(!to_me(&s("me", "", "message")));
        assert_eq!(question(&s("me", "", "share")).as_deref(), Some("Send invoice to your phone?"));
        // (a screenshot for someone else never goes to your phone as if it were for you)
        assert!(!screen_to_me(&s("", "take a screenshot and send it to anna", "screenshot")));
    }

    #[test]
    fn a_line_break_never_sends_it() {
        assert_eq!(one_line("Hi Anna,\nsee you\r\n at five\n"), "Hi Anna, see you at five");
        assert!(pronoun("her") && !pronoun("herbert"));
    }

    #[test]
    fn addresses_as_people_say_them() {
        for (t, a) in [
            ("anna at gmail dot com", "anna@gmail.com"),
            ("sam dot lee at outlook dot com", "sam.lee@outlook.com"),
            ("Sam.Lee@outlook.com", "sam.lee@outlook.com"),
            ("j underscore smith ninety two at work dot co dot uk", "j_smith92@work.co.uk"),
            ("info at green dash field dot org.", "info@green-field.org"),
            ("room four one two at hotel dot com", "room412@hotel.com"),
        ] {
            assert_eq!(address(t).as_deref(), Some(a), "{t}");
        }
        for t in ["anna", "lunch at one", "meet me at the station", "i'm at home dot", "look at this"] {
            assert_eq!(address(t), None, "{t}");
        }
        assert_eq!(username("at rahul ninety two").as_deref(), Some("rahul92"));
        assert_eq!(username("@rahul_k").as_deref(), Some("rahul_k"));
        assert_eq!(username("rahul"), None);
    }

    #[test]
    fn your_words_as_youd_write_them() {
        assert_eq!(sentence("i'm stuck in traffic and i think i'll be late"), "I'm stuck in traffic and I think I'll be late");
        assert_eq!(sentence("yes sounds good"), "Yes sounds good");
        assert_eq!(asked("if he's coming tonight").as_deref(), Some("Are you coming tonight?"));
        assert_eq!(asked("if she can bring her laptop").as_deref(), Some("Can you bring your laptop?"));
        assert_eq!(asked("where he is").as_deref(), Some("Where are you?"));
        assert_eq!(asked("for friday off"), None);
        assert_eq!(asked("to bring her drill on sunday").as_deref(), Some("Please bring your drill on sunday"));
        assert_eq!(asked("she left her umbrella here").as_deref(), Some("You left your umbrella here"));
        assert_eq!(asked("that her table is ready").as_deref(), Some("Your table is ready"));
        assert_eq!(asked("he can have the tickets").as_deref(), Some("You can have the tickets"));
        assert_eq!(asked("if she still needs the van").as_deref(), Some("Do you still need the van?"));
        assert_eq!(asked("if he has his keys").as_deref(), Some("Do you have your keys?"));
        assert_eq!(asked("asking for tomorrow morning off").as_deref(), Some("Could I have tomorrow morning off, please?"));
        assert_eq!(asked("saying sorry for shouting").as_deref(), Some("Sorry for shouting"));
        assert_eq!(asked("to apologise for the noise last night").as_deref(), Some("Sorry for the noise last night"));
        assert_eq!(asked("not to wait for me").as_deref(), Some("Please don't wait for me"));
        assert_eq!(asked("he's on the list").as_deref(), Some("You're on the list"));
        for x in ["funny excuse for missing the gym", "if it works", "she thinks so", "what size shoes she takes"] {
            assert_eq!(asked(x), None, "{x}");
        }
        assert_eq!(subject("The meeting moved to four. Bring the slides please"), "The meeting moved to four");
    }

    #[test]
    fn the_right_person() {
        let l = [("text", "Rahul Sharma"), ("list item", "Rahul Sharma, see you there, 10:32"), ("list item", "Rahul Verma, ok"), ("button", "Search for Rahul"), ("list item", "Anna (You)"), ("list item", "Anna Lee, hi")];
        let n = |w: &str| hits(&l, w).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(n("rahul"), ["Rahul Sharma", "Rahul Verma"]);
        assert_eq!(n("rahul verma"), ["Rahul Verma"]);
        assert_eq!(n("anna"), ["Anna"]); // the whole name wins
        assert_eq!(n("raul"), [""; 0]);
        assert_eq!(n("my group"), [""; 0]);
    }

    #[test]
    fn knows_whose_chat_is_open() {
        let it = |kind: &'static str, name: &str, row: bool| board::Item { kind, name: name.into(), help: String::new(), key: String::new(), id: String::new(), area: vec![], rect: (0, 0, 9, 9), on: None, open: None, greyed: false, hidden: false, page: false, row, password: false, el: None };
        // only in the list on the left: somebody else's chat is open
        let list = vec![it("list item", "Anna Berg, see you at five", false), it("text", "Anna Berg", true), it("box", "Search", false), it("text", "Dave Holt", false)];
        assert!(!named_outside_a_list(&list, "Anna Berg"));
        assert!(named_outside_a_list(&list, "Dave"));
        assert!(named_outside_a_list(&[it("box", "Message Anna Berg", false)], "Anna Berg"));
        assert!(!named_outside_a_list(&[it("box", "Message Anna Holt", false)], "Anna Berg"));
    }

    #[test]
    fn in_a_meeting() {
        for (t, m) in [("join my next meeting", Meet::Join), ("leave this call", Meet::Leave), ("hang up", Meet::Leave), ("turn my camera off in this meeting", Meet::Camera), ("put my hand up", Meet::Hand), ("share my screen", Meet::Share), ("join the video call", Meet::Join), ("leave the video call", Meet::Leave), ("leave my camera on", Meet::Camera), ("turn my video off", Meet::Camera), ("get me into the meeting", Meet::Join), ("pick up the call", Meet::Join)] {
            assert_eq!(meeting_job(t), Some(m), "{t}");
        }
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("enc", |t| { let _ = enc(t); }),
            ("joined", |t| { let _ = joined(t); }),
            ("address", |t| { let _ = address(t); }),
            ("username", |t| { let _ = username(t); }),
            ("sentence", |t| { let _ = sentence(t); }),
            ("brief", |t| { let _ = brief(t); }),
            ("who_in", |t| { let _ = who_in(t); }),
            ("one_line", |t| { let _ = one_line(t); }),
            ("pronoun", |t| { let _ = pronoun(t); }),
            ("subject", |t| { let _ = subject(t); }),
            ("meeting_job", |t| { let _ = meeting_job(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
