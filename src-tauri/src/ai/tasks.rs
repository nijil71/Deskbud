//! What the small order model understood (orders.rs), done: one step at a time, at once, without the
//! big model. Wherever the rules know the thing already, the step is put in words they know ("close
//! chrome"), so it's checked and undone the same way; the rest is here and in filejobs.rs.
//! voice.rs runs the steps, waits for windows in between, and asks what has to be asked: turning the
//! PC off, throwing files away, force-closing and sending always are.
use super::control::{self, Cmd, Info, Outcome, WinOp};
use super::orders::Step;
use super::{agent, buddycmd, doer, edit, filejobs, goals, long, people, plugs, point, screen, toolbox, voicecmd};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub type Act = Box<dyn FnOnce() -> Did + Send>;

/// How a step ends up.
pub enum Did {
    Done(String),
    Cant(String),
    /// something's opening: the next step is for it
    Opened(String),
    /// the rules' words for it
    Say(String),
    Screen(screen::Act),
    Voice(voicecmd::Act),
    /// the writing model's: "rephrase this"
    Reword(String),
    /// a question, with what each answer does
    Choose(String, Vec<(String, Act)>),
    /// a question you answer in your own words ("what should I say to her?")
    Fill(String, Box<dyn FnOnce(String) -> Did + Send>),
    /// the big model's
    Model,
}

/// For other people (people.rs), and in one go on this PC (goals.rs).
#[cfg(test)]
const PEOPLE: &[&str] = &["message", "email", "reply", "forward", "share", "attach", "call", "meet", "mail"];
const GOALS: &[&str] = &["read_aloud", "is_on", "switch_on", "switch_off", "app_vol", "eject", "install", "uninstall", "unzip", "zip", "restore", "wallpaper", "tab_find", "tabs_others", "tab_out", "browser", "format", "event", "note", "paste_plain", "record_on", "record_off", "calc", "translate"];

pub fn yes_or_no(q: &str, f: impl FnOnce() -> Did + Send + 'static) -> Did {
    Did::Choose(q.into(), vec![("Yes".into(), Box::new(f)), ("No".into(), Box::new(|| Did::Cant("OK, I left it.".into())))])
}
/// control.rs's answer as one of ours.
fn outcome(o: Option<Outcome>) -> Did {
    match o {
        Some(Outcome::Run(c)) => Did::Done(c.run()),
        Some(Outcome::Confirm(c @ Cmd::Win { .. })) => {
            let t = c.run();
            Did::Done(if t.contains("Send “") { "It's asking whether to save first.".into() } else { t })
        }
        Some(Outcome::Confirm(c)) => yes_or_no(&format!("{}?", c.label()), move || Did::Done(c.run())),
        Some(Outcome::Choose(q, cs)) => Did::Choose(q, cs.into_iter().take(5).map(|c| (c.label(), Box::new(move || Did::Done(c.run())) as Act)).collect()),
        Some(Outcome::Say(t)) if t.starts_with("Nothing called") || t.starts_with("I ") || t.starts_with("There's no") => Did::Cant(t),
        Some(Outcome::Say(t)) => Did::Done(t),
        None => Did::Model,
    }
}

const ONES: &[&str] = &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
const TENS: &[&str] = &["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const NTH: &[&str] = &["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"];
/// "twenty five" → 25, "the third" → 3.
pub fn number(t: &str) -> Option<u32> {
    let p = t.to_lowercase().replace('-', " ");
    let (mut n, mut any) = (0u32, false);
    for w in p.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
        let digits = w.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let v = if let Ok(v) = digits.parse::<u32>() {
            v
        } else if let Some(i) = ONES.iter().position(|o| *o == w) {
            i as u32
        } else if let Some(i) = TENS.iter().position(|o| *o == w) {
            (i as u32 + 2) * 10
        } else if let Some(i) = NTH.iter().position(|o| *o == w) {
            i as u32 + 1
        } else if w == "hundred" {
            if any { n.min(10) * 100 } else { 100 }
        } else {
            continue;
        };
        n = if w == "hundred" { v } else { n.saturating_add(v) };
        any = true;
    }
    any.then_some(n)
}
/// A level: "forty", "max", "half".
pub fn level(t: &str) -> Option<u32> {
    let p = t.to_lowercase();
    let has = |l: &[&str]| p.split(' ').any(|w| l.contains(&w));
    number(&p).map(|n| n.min(100)).or_else(|| {
        if has(&["max", "maximum", "full", "highest", "all", "top"]) {
            Some(100)
        } else if has(&["half", "halfway", "middle"]) {
            Some(50)
        } else if has(&["quarter"]) {
            Some(25)
        } else if has(&["min", "minimum", "lowest", "none", "nothing"]) {
            Some(0)
        } else {
            None
        }
    })
}
/// "ten seconds", "a minute", "half a minute".
fn seconds(t: &str) -> Option<u64> {
    let p = t.to_lowercase();
    let half = p.contains("half");
    let n = number(&p).map(u64::from).unwrap_or(if p.contains("couple") { 2 } else if p.contains("few") { 3 } else { 1 });
    let unit = if p.contains("hour") { 3600 } else if p.contains("min") { 60 } else { 1 };
    Some(if half && number(&p).is_none() { unit / 2 } else if half { n * unit + unit / 2 } else { n * unit }).filter(|s| *s > 0)
}
/// "control shift s", "escape twice", "the down arrow three times" → the keys, as often as asked.
fn keys(q: &str) -> Option<String> {
    let p = format!(" {} ", q.to_lowercase().replace(['+', '-', ','], " ").split_whitespace().collect::<Vec<_>>().join(" "));
    let mut p = p.replace(" space bar ", " space ").replace(" page down ", " pagedown ").replace(" page up ", " pageup ").replace(" back space ", " backspace ").replace(" caps lock ", " capslock ");
    let mut times = 1;
    for (w, n) in [(" once ", 1), (" twice ", 2), (" two times ", 2), (" three times ", 3), (" four times ", 4), (" five times ", 5), (" six times ", 6), (" ten times ", 10)] {
        if p.contains(w) {
            (p, times) = (p.replace(w, " "), n);
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut f = false;
    for w in p.split_whitespace() {
        let k = match w {
            "the" | "key" | "keys" | "button" | "and" | "plus" | "arrow" | "press" | "hit" | "a" if w != "a" => continue,
            "control" | "ctrl" | "ctl" => "ctrl",
            "windows" | "win" => "win",
            "escape" | "esc" => "esc",
            "return" | "enter" => "enter",
            "spacebar" | "space" => "space",
            "del" | "delete" => "delete",
            "f" if !f => {
                f = true;
                continue;
            }
            w => w,
        };
        // "f five"
        if f {
            let n = number(k).filter(|n| (1..=12).contains(n))?;
            out.push(format!("f{n}"));
            f = false;
            continue;
        }
        out.push(match number(k) {
            Some(n) if n < 10 && k.len() > 1 => n.to_string(),
            _ => k.to_string(),
        });
    }
    if f {
        out.push("f".into());
    }
    const KNOWN: &[&str] = &["ctrl", "shift", "alt", "win", "enter", "esc", "tab", "space", "delete", "backspace", "up", "down", "left", "right", "home", "end", "pageup", "pagedown"];
    let good = |k: &String| KNOWN.contains(&k.as_str()) || k.len() == 1 || k.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n));
    // one key, with what's held down in front of it
    let held = |k: &String| ["ctrl", "shift", "alt", "win"].contains(&k.as_str());
    let (last, before) = out.split_last()?;
    (out.iter().all(good) && before.iter().all(held) && before.len() <= 3 && (!held(last) || last == "win")).then(|| vec![out.join("+"); times].join(" "))
}

/// A step in words the rules know, when they have words for all of it.
fn words(s: &Step) -> Option<String> {
    let of = |v: &str, name: &str, none: &str| if s.slot(name).is_empty() { none.to_string() } else { format!("{v} {}", s.slot(name)) };
    Some(match s.intent.as_str() {
        "volume_up" => "volume up".into(),
        "volume_down" => "volume down".into(),
        "bright_up" => "make the screen brighter".into(),
        "bright_down" => "make the screen dimmer".into(),
        "play" => format!("play {}", s.slot("q")),
        "win_close" => of("close", "app", if s.said.to_lowercase().contains("window") { "close this window" } else { "close this" }),
        "win_min" => of("minimize", "app", "minimize this window"),
        "win_max" => of("maximize", "app", "maximize this window"),
        "win_focus" if !s.slot("app").is_empty() => format!("switch to {}", s.slot("app")),
        "snap_left" => format!("snap {} left", if s.slot("app").is_empty() { "this window" } else { s.slot("app") }),
        "snap_right" => format!("snap {} right", if s.slot("app").is_empty() { "this window" } else { s.slot("app") }),
        "other_screen" => format!("move {} to the other screen", if s.slot("app").is_empty() { "this window" } else { s.slot("app") }),
        "show_desktop" => "minimize everything".into(),
        "settings" => if s.slot("page").is_empty() || s.slot("page").eq_ignore_ascii_case("settings") { "open settings".into() } else { format!("open {} settings", s.slot("page").trim_end_matches(" settings")) },
        "folder" => format!("open {}", s.slot("name")),
        "undo" => "undo".into(),
        "open" => format!("open {}{}", if super::voice::another(&s.said) && !super::voice::another(s.slot("app")) { "new " } else { "" }, s.slot("app")),
        "web" => {
            let (q, site) = (s.slot("q"), s.slot("site"));
            let at = format!("search {site} for {q}");
            // a site he doesn't know is a word to search for
            if site.is_empty() {
                format!("search google for {q}")
            } else if matches!(voicecmd::parse(&at, &voicecmd::ctx(None)), Some(voicecmd::Act::Search { query, .. }) if query.eq_ignore_ascii_case(q)) {
                at
            } else {
                format!("search google for {site} {q}")
            }
        }
        "screenshot" => "take a screenshot".into(),
        "type" => format!("type {}", s.slot("text")),
        "clear_text" => "clear all the text".into(),
        "delete_text" => format!("delete {}", s.slot("what")),
        "select_text" => of("select", "what", "select all"),
        "replace_text" => format!("replace {} with {}", if s.slot("old").is_empty() { "this word" } else { s.slot("old") }, s.slot("new")),
        "paste" => "paste".into(),
        // (it's on the screen, or it wouldn't be this: not something to look up)
        "where" => {
            let q = s.slot("q").trim_start_matches("the ");
            format!("where is the {q}{}", if point::NOUN.iter().any(|n| q.ends_with(n)) { "" } else { " button" })
        }
        "timers" => "show my timers".into(),
        "timers_stop" => "cancel my timers".into(),
        "weather" => weather_at(&s.said).map_or("what's the weather".into(), |w| format!("search google for {w}")),
        "clock" => {
            let t = s.said.to_lowercase();
            if ["date", "day", "month", "year"].iter().any(|w| t.contains(w)) { "what's the date".into() } else { "what time is it".into() }
        }
        "remind" => {
            let (what, when) = (s.slot("what"), s.slot("when"));
            let when = if when.is_empty() || ["in ", "at ", "for ", "on ", "after ", "by ", "tomorrow", "tonight", "every", "next ", "this ", "the day", "sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"].iter().any(|p| when.to_lowercase().starts_with(p)) {
                when.to_string()
            } else if ["second", "minute", "hour", "day", "week"].iter().any(|u| when.to_lowercase().contains(u)) {
                format!("in {when}")
            } else {
                format!("at {when}")
            };
            if what.is_empty() { format!("set a timer {}", when.replacen("in ", "for ", 1)) } else { format!("remind me to {} {when}", what.trim_start_matches("to ")) }
        }
        _ => return None,
    })
}

/// The steps the rules have words for, and those words: for the test that they do.
#[cfg(test)]
pub fn said_as(s: &Step) -> Option<String> {
    words(s)
}

/// In front of "Yes" and "No" when he isn't sure: "Close Chrome?"
pub fn question(s: &Step) -> Option<String> {
    if let Some(q) = people::question(s).or_else(|| goals::question(s)) {
        return Some(q);
    }
    let d = |k: &str| s.slot(k).to_string();
    let t = match s.intent.as_str() {
        "pc" | "chat" | "multi" | "watch" | "claude" | "reword" => return None,
        "volume_set" => format!("set the volume to {}", level(&d("n"))?),
        "bright_set" => format!("set the brightness to {}", level(&d("n"))?),
        "mute" => "mute the sound".into(),
        "unmute" => "turn the sound back on".into(),
        "win_close" | "win_min" if !d("but").is_empty() => format!("{} everything except {}", if s.intent == "win_close" { "close" } else { "minimize" }, d("but")),
        "win_focus" => format!("switch to {}", d("app")),
        "web" => format!("search the web for {}", d("q")),
        "where" => format!("show you where {} is", d("q")),
        "click" => format!("click {}", d("q")),
        "fill" => format!("put “{}” in {}", long::written(&d("text")), d("box")),
        "read" => format!("look for {}", d("q")),
        "weather" => "tell you the weather".into(),
        "clock" => "tell you the time".into(),
        "timers" => "show your timers".into(),
        "find" => format!("open the file {}", [d("when"), d("name"), d("kind")].join(" ")),
        "search" => format!("look for {}", d("q")),
        "file_new" => format!("make a folder called {}", d("name")),
        "file_trash" => format!("throw away {}", [d("when"), d("name"), d("kind")].join(" ")),
        "file_rename" => format!("rename {} to {}", [d("name"), d("kind")].join(" "), d("new")),
        "file_move" => format!("move {} to {}", [d("when"), d("name"), d("kind")].join(" "), d("to")),
        "file_copy" => format!("copy {} to {}", [d("when"), d("name"), d("kind")].join(" "), d("to")),
        "file_ask" => format!("look up {} for {}", d("ask"), [d("name"), d("kind"), d("folder")].join(" ")),
        "make" => format!("make {} into {}", [d("when"), d("n"), d("name"), d("kind")].join(" "), d("result")),
        "table" => format!("look in {} for {}", if d("name").is_empty() { "the spreadsheet".into() } else { d("name") }, d("q")),
        "use" => format!("use {}", d("tool").replace('/', ": ").replace(['_', '-'], " ")),
        "key" => format!("press {}", d("q")),
        "media_toggle" => "play or pause".into(),
        "media_next" => "skip to the next one".into(),
        "media_prev" => "go back to the one before".into(),
        "pick" => format!("open number {}", number(&d("n"))?),
        i => match words(s) {
            Some(w) => w.replace("this", "the").replace("my ", "your "),
            // "dark_on", "screen_off", "page_back"
            None => plain_name(i)?.into(),
        },
    };
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut c = t.chars();
    c.next().map(|f| format!("{}{}?", f.to_uppercase(), c.as_str()))
}
fn plain_name(i: &str) -> Option<&'static str> {
    Some(match i {
        "dark_on" => "turn on dark mode",
        "dark_off" => "turn on light mode",
        "bt_on" => "turn on Bluetooth",
        "bt_off" => "turn off Bluetooth",
        "wifi_on" => "turn on Wi-Fi",
        "wifi_off" => "turn off Wi-Fi",
        "mic_mute" => "mute your microphone",
        "mic_unmute" => "turn your microphone on",
        "empty_bin" => "empty the Recycle Bin",
        "screen_off" => "turn the screen off",
        "sleep" => "put the PC to sleep",
        "restart" => "restart the PC",
        "shutdown" => "shut the PC down",
        "signout" => "sign out",
        "lock" => "lock the PC",
        "kill" => "force it to close",
        "copy" => "copy what's selected",
        "cut" => "cut what's selected",
        "save" | "save_as" => "save it",
        "print" => "print it",
        "new_doc" => "start a new one",
        "send" => "send it",
        "full_screen" => "make it full screen",
        "tab_new" => "open a new tab",
        "tab_close" => "close the tab",
        "tab_reopen" => "open the tab you closed",
        "tab_next" | "tab_go" => "go to another tab",
        "tab_prev" => "go to the tab before",
        "page_back" => "go back a page",
        "page_forward" => "go forward a page",
        "refresh" => "refresh the page",
        "scroll_down" | "scroll_bottom" => "scroll down",
        "scroll_up" | "scroll_top" => "scroll up",
        "zoom_in" => "zoom in",
        "zoom_out" => "zoom out",
        "top" => "show what's using the PC",
        "summarize" => "sum this up",
        "explain" => "explain this",
        "fix_text" => "fix the spelling",
        _ => return None,
    })
}

/// He can do it himself: not the big model's, and nothing missing.
pub fn mine(s: &Step) -> bool {
    !["pc", "chat", "multi", "watch", "claude"].contains(&s.intent.as_str())
}

/// It only looks, or moves the page: nothing to lose when it's the wrong thing.
pub fn harmless(s: &Step) -> bool {
    ["volume_ask", "top", "disk", "ip", "uptime", "wifi_info", "status", "timers", "clock", "weather", "file_ask", "is_on", "calc", "table", "where", "read", "next", "scroll_down", "scroll_up", "scroll_top", "scroll_bottom", "zoom_in", "zoom_out"].contains(&s.intent.as_str())
}
/// Done on what the quick recogniser heard, without the slower second one: you see at once what it
/// did, and it's as easily put back. Nothing that closes, deletes, sends, presses or writes something
/// belongs here, nor what you'd only find out later (a reminder at the wrong time, a microphone that's on).
pub fn at_once(s: &Step) -> bool {
    harmless(s)
        || [
            "volume_set", "volume_up", "volume_down", "mute", "unmute", "bright_set", "bright_up", "bright_down", "dark_on", "dark_off", "media_toggle", "media_next", "media_prev", "play", "win_min", "win_max", "win_focus", "snap_left",
            "snap_right", "other_screen", "show_desktop", "settings", "folder", "open", "find", "search", "web", "screenshot", "tab_new", "tab_next", "tab_prev", "tab_go", "tab_reopen", "page_back", "page_forward", "clipboard", "mic_mute", "screen_off", "bt_on", "wifi_on", "switch_on",
        ]
        .contains(&s.intent.as_str())
}
/// What it says is what you asked for.
pub fn tells(s: &Step) -> bool {
    ["volume_ask", "top", "disk", "ip", "uptime", "wifi_info", "status", "clipboard", "timers", "clock", "file_ask", "is_on", "calc", "table", "read"].contains(&s.intent.as_str())
}

/// "Turn off the PC in half an hour": how many minutes from now. None: now, or it's a reminder's time.
pub(super) fn in_minutes(said: &str) -> Option<u32> {
    let t = said.to_lowercase().replace(['.', ',', '?', '!'], " ").replace('-', " ");
    let w: Vec<&str> = t.split_whitespace().collect();
    if w.iter().any(|x| x.starts_with("remind") || ["timer", "alarm", "wake"].contains(x)) {
        return None;
    }
    let at = |x: &str| ["minute", "minutes", "min", "mins", "hour", "hours", "hr", "hrs"].contains(&x);
    w.iter().enumerate().filter(|(_, x)| ["in", "after"].contains(x)).find_map(|(i, _)| {
        let rest = &w[i + 1..];
        let u = rest.iter().take(5).position(|x| at(x))?;
        let n = &rest[..u];
        if !n.iter().all(|x| ["a", "an", "half", "another", "about", "couple", "few", "of", "the", "next", "and", "quarter"].contains(x) || number(x).is_some()) {
            return None;
        }
        let one = if rest[u].starts_with('h') { 60 } else { 1 };
        let many = number(&n.join(" ")).unwrap_or(if n.contains(&"few") { 3 } else if n.contains(&"couple") { 2 } else { 1 });
        let half = rest.get(u + 1..u + 4) == Some(&["and", "a", "half"]);
        Some(if n.contains(&"quarter") { one / 4 } else if n.contains(&"half") && number(&n.join(" ")).is_none() { one / 2 } else { many.saturating_mul(one) + if half || n.contains(&"half") { one / 2 } else { 0 } })
    }).filter(|m| (1..=24 * 60).contains(m))
}
fn span_words(m: u32) -> String {
    match (m / 60, m % 60) {
        (0, 1) => "1 minute".into(),
        (0, m) => format!("{m} minutes"),
        (1, 0) => "an hour".into(),
        (h, 0) => format!("{h} hours"),
        (h, m) => format!("{h} h {m} min"),
    }
}
/// "What's the weather in Kochi tomorrow": your own weather isn't that.
fn weather_at(said: &str) -> Option<String> {
    let t = said.to_lowercase().replace(['.', ',', '?', '!'], " ");
    let w: Vec<&str> = t.split_whitespace().collect();
    let i = w.iter().position(|x| ["weather", "forecast", "rain", "raining", "snow", "hot", "cold", "temperature"].contains(x))?;
    let p = i + w[i..].iter().position(|x| ["in", "at"].contains(x))?;
    let when = ["today", "tomorrow", "tonight", "now", "right", "and", "then", "this", "next", "on", "please", "like", "for", "open", "send", "so"];
    let place: Vec<&str> = w[p + 1..].iter().take_while(|x| !when.contains(x)).take(4).copied().collect();
    let not = ["the", "a", "an", "my", "here", "our", "few", "couple", "half", "morning", "evening", "home"];
    if place.is_empty() || not.contains(&place[0]) || number(place[0]).is_some() {
        return None;
    }
    let day = ["tomorrow", "tonight"].iter().find(|d| w.contains(d)).map(|d| format!(" {d}")).unwrap_or_default();
    Some(format!("weather in {}{day}", place.join(" ")))
}

pub fn run(s: &Step) -> Did {
    // done now, it would be done at the wrong time: he says so
    if let Some(m) = in_minutes(&s.said) {
        let off = s.intent == "shutdown";
        if off || s.intent == "restart" {
            return yes_or_no(&format!("{} the PC in {}?", if off { "Shut down" } else { "Restart" }, span_words(m)), move || Did::Done(control::power_in(!off, m, &span_words(m))));
        }
        if ["sleep", "signout", "lock", "mute", "unmute", "screen_off", "wifi_off", "bt_off", "dark_on", "dark_off", "mic_mute", "mic_unmute", "show_desktop", "media_toggle"].contains(&s.intent.as_str()) {
            let (now, what) = (Step { said: String::new(), ..s.clone() }, question(s).map_or("Do it now?".to_string(), |q| format!("{} now?", q.trim_end_matches('?'))));
            return yes_or_no(&format!("I can't do that later yet. {what}"), move || run(&now));
        }
    }
    use voicecmd::{Act as V, Key, Media};
    let key = |k| Did::Voice(V::Key(k));
    let press = |k: &str, say| Did::Screen(screen::Act::Keys { keys: k.into(), say });
    let cmd = |c: Cmd| Did::Done(c.run());
    let asks = |c: Cmd| yes_or_no(&format!("{}?", c.label()), move || Did::Done(c.run()));
    let it = |t: &str| ["it", "that", "this", "that folder", "the folder", "that file", "the file", "them"].contains(&t.to_lowercase().as_str());
    let front = screen::front();
    match s.intent.as_str() {
        "volume_set" => level(s.slot("n")).map_or(Did::Model, |n| cmd(Cmd::Volume(n))),
        // (an automation's step: your own words, which the rules know)
        "words" => Did::Say(s.said.clone()),
        "mute" => cmd(Cmd::Mute(true)),
        "unmute" => cmd(Cmd::Mute(false)),
        "volume_ask" => cmd(Cmd::Info(Info::Volume)),
        "dark_on" => cmd(Cmd::DarkMode(true)),
        "dark_off" => cmd(Cmd::DarkMode(false)),
        "bt_on" => cmd(Cmd::Radio { bt: true, on: true }),
        "bt_off" => cmd(Cmd::Radio { bt: true, on: false }),
        "wifi_on" => cmd(Cmd::Radio { bt: false, on: true }),
        "wifi_off" => cmd(Cmd::Radio { bt: false, on: false }),
        "bright_set" => level(s.slot("n")).map_or(Did::Model, |n| Did::Voice(V::Bright(voicecmd::Bright::To(n)))),
        "mic_mute" => Did::Voice(V::Mic(true)),
        "mic_unmute" => Did::Voice(V::Mic(false)),
        "media_toggle" => {
            let t = format!(" {} ", s.said.to_lowercase());
            let has = |l: &[&str]| l.iter().any(|w| t.contains(&format!(" {w} ")));
            match (has(&["pause", "stop", "quiet", "silence", "off"]), has(&["play", "resume", "continue", "start", "unpause", "on"])) {
                (true, false) => Did::Voice(V::Media(Media::Pause)),
                (false, true) => Did::Voice(V::Media(Media::Play)),
                _ => Did::Done(agent::play_or_pause(&s.said)),
            }
        }
        "media_next" => Did::Voice(V::Media(Media::Next)),
        "media_prev" => Did::Voice(V::Media(Media::Previous)),
        "win_close" | "win_min" if !s.slot("but").is_empty() => {
            let close = s.intent == "win_close";
            match control::others(if close { WinOp::Close } else { WinOp::Minimize }, s.slot("but")) {
                Err(e) => Did::Cant(e),
                Ok((c, names, kept)) if close => yes_or_no(&format!("Close {names}, and keep {kept}?"), move || Did::Done(c.run())),
                Ok((c, ..)) => cmd(c),
            }
        }
        "win_close" | "win_min" | "win_max" | "win_focus" | "snap_left" | "snap_right" | "other_screen" if !s.slot("which").is_empty() => {
            let op = match s.intent.as_str() {
                "win_close" => WinOp::Close,
                "win_min" => WinOp::Minimize,
                "win_max" => WinOp::Maximize,
                "win_focus" => WinOp::Focus,
                "snap_left" => WinOp::SnapLeft,
                "snap_right" => WinOp::SnapRight,
                _ => WinOp::OtherScreen,
            };
            outcome(Some(control::one_window(op, s.slot("app"), s.slot("which"))))
        }
        // "the edge that's open already": another of its windows, when one is in front
        "win_focus" if !s.slot("app").is_empty() => match control::another_window(s.slot("app")) {
            Some(o) => outcome(Some(o)),
            None => Did::Say(words(s).unwrap_or_default()),
        },
        "top" => cmd(Cmd::Info(Info::Top)),
        "disk" => cmd(Cmd::Info(Info::Disk)),
        "ip" => cmd(Cmd::Info(Info::Ip)),
        "uptime" => cmd(Cmd::Info(Info::Uptime)),
        "wifi_info" => cmd(Cmd::Info(Info::Wifi)),
        "status" => Did::Done(agent::status(&s.said)),
        "clipboard" => Did::Done(agent::copied()),
        "screen_off" => cmd(Cmd::ScreenOff),
        "lock" => Did::Voice(V::Lock),
        "empty_bin" => asks(Cmd::EmptyBin),
        "sleep" => asks(Cmd::Sleep),
        "restart" => asks(Cmd::Restart),
        "shutdown" => asks(Cmd::Shutdown),
        "signout" => asks(Cmd::SignOut),
        "kill" => if s.slot("app").is_empty() { Did::Model } else { outcome(control::plan(&format!("force close {}", s.slot("app")))) },
        "open" if it(s.slot("app")) => (match &filejobs::picked(&Step { slots: Vec::new(), ..s.clone() })[..] { [p] => Some(p.clone()), _ => filejobs::last() }).map_or(Did::Model, |p: PathBuf| filejobs::show(&p)),
        "find" => filejobs::open(s),
        "search" => filejobs::search(s),
        "file_ask" => filejobs::ask(s),
        "make" => toolbox::make(s),
        "table" => toolbox::table_step(s),
        "use" => plugs::used(s),
        "file_new" => filejobs::new_folder(s),
        "file_rename" => filejobs::rename(s),
        "file_move" => filejobs::carry(s, false),
        "file_copy" => filejobs::carry(s, true),
        "file_trash" => filejobs::trash(s),
        "tab_new" => key(Key::NewTab),
        "tab_close" if !s.slot("q").is_empty() => Did::Say(format!("close the {} tab", s.slot("q").trim_end_matches(" tab"))),
        "tab_close" => Did::Say("close this tab".into()),
        "tab_reopen" => key(Key::ReopenTab),
        "tab_next" => key(Key::NextTab),
        "tab_prev" => key(Key::PrevTab),
        "tab_go" => match number(s.slot("n")) {
            _ if s.slot("n").to_lowercase().contains("last") => key(Key::Tab(9)),
            Some(n @ 1..=8) => key(Key::Tab(n as u8)),
            _ => Did::Cant("I can go to tabs one to eight, or the last one.".into()),
        },
        "page_back" => key(Key::Back),
        "page_forward" => key(Key::Forward),
        "refresh" => key(Key::Refresh),
        "scroll_down" => key(Key::ScrollDown),
        "scroll_up" => key(Key::ScrollUp),
        "scroll_top" => key(Key::Top),
        "scroll_bottom" => key(Key::Bottom),
        "zoom_in" => key(Key::ZoomIn),
        "zoom_out" => key(Key::ZoomOut),
        "full_screen" => {
            let Some(f) = front else { return Did::Cant("There's no window in front.".into()) };
            if f.browser() {
                key(Key::FullScreen)
            } else if ["vlc", "mpc-hc64", "mpv", "media.player", "video.ui"].contains(&f.exe.as_str()) {
                press(if f.exe == "vlc" || f.exe == "mpv" { "f" } else { "f11" }, "Done.")
            } else {
                Did::Say("maximize this window".into())
            }
        }
        "click" => Did::Screen(screen::Act::Click(s.slot("q").to_string())),
        "pick" => {
            let Some(n) = number(s.slot("n")).filter(|n| (1..=20).contains(n)) else { return Did::Model };
            if front.is_some_and(|f| f.youtube()) { Did::Screen(screen::Act::Video(screen::Pick::Nth(n as usize))) } else { Did::Screen(screen::Act::Result(n as usize)) }
        }
        "send" => yes_or_no("Send it?", || Did::Say("send it".into())),
        "key" => match keys(s.slot("q")) {
            Some(k) if k == "win+l" => Did::Voice(V::Lock),
            // (screen.rs asks first when it would send, buy or delete)
            Some(k) => press(&k, "Done."),
            None => Did::Model,
        },
        "copy" => press("ctrl+c", "Copied."),
        "cut" => press("ctrl+x", "Cut."),
        "save" => press("ctrl+s", "Saved."),
        "print" => goals::print(s),
        "screenshot" if people::screen_to_me(s) => people::send_screen(),
        "message" => people::message(s),
        "email" => people::email(s),
        "reply" => people::reply(s),
        "forward" => people::forward(s),
        "share" => people::share(s),
        "attach" => people::attach(s),
        "call" => people::call(s),
        "meet" => people::meet(s),
        "mail" => people::mail(s),
        i if GOALS.contains(&i) => goals::go(s),
        // "type anna at gmail dot com": the address, not those words
        "type" if people::address(s.slot("text")).is_some() => Did::Say(format!("type {}", people::address(s.slot("text")).unwrap_or_default())),
        "new_doc" => if front.is_some_and(|f| f.browser()) { Did::Model } else { press("ctrl+n", "Here's a new one.") },
        "save_as" => save_as(s),
        "find_text" => find_text(s.slot("q")),
        "fill" => long::fill(s),
        "read" => long::read(s),
        "wait" => wait(s.slot("n")),
        "reword" | "fix_text" | "summarize" | "explain" => {
            let how = s.slot("how");
            let guesses = match s.intent.as_str() {
                "fix_text" => vec![s.said.clone(), "fix the spelling and grammar".into()],
                "summarize" => vec![s.said.clone(), "summarize this".into()],
                "explain" => vec![s.said.clone(), "explain this".into()],
                _ if how.is_empty() => vec![s.said.clone(), "rephrase this".into()],
                _ => vec![s.said.clone(), format!("make it {how}"), format!("translate this to {}", how.trim_start_matches("in ").trim_start_matches("into "))],
            };
            guesses.into_iter().find(|g| screen::rewords(g)).map_or(Did::Model, Did::Reword)
        }
        "replace_text" | "delete_text" if edit::parse(&words(s).unwrap_or_default()).is_none() => Did::Model,
        "where" if point::parse(&words(s).unwrap_or_default()).is_none() => Did::Model,
        // one of them, not all
        "timers_stop" if matches!(buddycmd::parse(&s.said), Some(buddycmd::Act::CancelOne { .. })) => Did::Say(s.said.clone()),
        // the way you said it, when his rules get a time out of that; else put plainly
        "remind" => match buddycmd::parse(&s.said) {
            Some(buddycmd::Act::Timer { .. } | buddycmd::Act::At { .. } | buddycmd::Act::Every { .. }) => Did::Say(s.said.clone()),
            _ => Did::Say(words(s).unwrap_or_default()),
        },
        _ => words(s).map_or(Did::Model, Did::Say),
    }
}

fn save_as(s: &Step) -> Did {
    let Some(f) = screen::front() else { return Did::Cant("There's no window in front to save.".into()) };
    if f.remote {
        return Did::Cant("That's a remote desktop, and I never touch those.".into());
    }
    if s.slot("name").is_empty() {
        return Did::Screen(screen::Act::Keys { keys: "ctrl+shift+s".into(), say: "Where should it go? Pick a place." });
    }
    let mut name = match filejobs::file_name(s.slot("name")) {
        Ok(n) => n,
        Err(e) => return Did::Cant(e),
    };
    let Some(d) = filejobs::place_for(s.slot("folder")) else { return Did::Cant(format!("I can't find a folder called “{}”.", s.slot("folder"))) };
    // what that app writes, when you didn't say
    if !name.contains('.') {
        name += match f.exe.as_str() {
            "notepad" => ".txt",
            "winword" => ".docx",
            "excel" => ".xlsx",
            "powerpnt" => ".pptx",
            "mspaint" => ".png",
            _ => "",
        };
    }
    let p = d.join(&name);
    let place = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let go = move || {
        let out = doer::ui::save_as(f.hwnd, &p.to_string_lossy());
        // (an app that adds its own ending: report → report.md)
        let fresh = |q: &std::path::Path| std::fs::metadata(q).and_then(|m| m.modified()).is_ok_and(|m| m.elapsed().is_ok_and(|e| e < Duration::from_secs(20)));
        let there = out.starts_with("Saved it") || std::fs::read_dir(&d).is_ok_and(|r| r.flatten().any(|e| e.path().file_stem() == p.file_stem() && fresh(&e.path())));
        if there { Did::Done(format!("Saved as {name} in {place}.")) } else { Did::Cant("It didn't save. Have a look at what it's asking.".into()) }
    };
    let taken = filejobs::place_for(s.slot("folder")).is_some_and(|d| d.join(&p_name(s, &d)).exists());
    if taken { yes_or_no("There's one with that name already. Replace it?", go) } else { go() }
}
/// The name it would get, with an ending that's there already.
fn p_name(s: &Step, d: &std::path::Path) -> String {
    let n = filejobs::file_name(s.slot("name")).unwrap_or_default();
    std::fs::read_dir(d)
        .ok()
        .and_then(|r| r.flatten().map(|e| e.path()).find(|p| p.is_file() && (p.file_name().is_some_and(|x| x.eq_ignore_ascii_case(&n)) || p.file_stem().is_some_and(|x| x.eq_ignore_ascii_case(&n)))))
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| format!("{n}\u{1}"))
}

fn find_text(q: &str) -> Did {
    let Some(f) = screen::front() else { return Did::Cant("There's no window in front to look in.".into()) };
    if f.remote {
        return Did::Cant("That's a remote desktop, and I never touch those.".into());
    }
    if crate::win::foreground_hwnd() != f.hwnd && !control::focus(f.hwnd) {
        return Did::Cant("That window wouldn't come to the front.".into());
    }
    if !doer::ui::keys("ctrl+f").starts_with("Pressed") {
        return Did::Cant("I couldn't open the search in there.".into());
    }
    // what was in the box from last time goes first
    doer::ui::press("ctrl+a");
    match doer::ui::words(q) {
        Ok(()) => {
            doer::ui::press("enter");
            Did::Done(format!("Looking for “{q}” in {}.", f.app))
        }
        Err(e) => Did::Cant(e),
    }
}

fn wait(n: &str) -> Did {
    let Some(s) = seconds(n).filter(|s| *s <= 600) else { return Did::Cant("I can wait up to ten minutes.".into()) };
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(s) {
        if super::voice::called_off() {
            return Did::Cant(String::new());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Did::Done(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cant_be_put_back_is_heard_twice() {
        let s = |i: &str| Step { said: String::new(), intent: i.into(), slots: vec![], sure: 0.99 };
        for i in ["win_close", "tab_close", "kill", "file_trash", "file_move", "file_rename", "empty_bin", "clear_text", "delete_text", "send", "message", "email", "reply", "forward", "share", "call", "click", "key", "type", "paste", "remind", "timers_stop", "mic_unmute", "wifi_off", "bt_off", "shutdown", "restart", "signout", "sleep", "lock", "install", "use", "pc", "chat", "multi", "claude", "watch", "some_new_one"] {
            assert!(!at_once(&s(i)), "{i}");
        }
        assert!(at_once(&s("open")) && at_once(&s("volume_up")) && at_once(&s("weather")));
    }

    fn step(intent: &str, slots: &str) -> Step {
        let slots = slots.split('|').filter_map(|s| s.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
        Step { said: String::new(), intent: intent.into(), slots, sure: 1.0 }
    }

    #[test]
    fn later_isnt_now() {
        for (t, m) in [("turn off the pc in half an hour", Some(30)), ("shut down in 45 minutes please", Some(45)), ("restart after two hours", Some(120)), ("shut it down in an hour", Some(60)), ("sleep in an hour and a half", Some(90)), ("in a few minutes, lock the pc", Some(3)), ("shut down in one and a half hours", Some(90)), ("turn off the pc in a quarter of an hour", Some(15)),
            ("turn off the pc", None), ("remind me in 10 minutes and mute", None), ("mute, i'm in a meeting for an hour", None), ("lock it, back in the office at five", None), ("shut down everything in the background", None)] {
            assert_eq!(in_minutes(t), m, "{t}");
        }
        let s = |i: &str, said: &str| Step { said: said.into(), ..step(i, "") };
        for (i, t, q) in [("shutdown", "turn off the pc in half an hour", "Shut down the PC in 30 minutes?"), ("restart", "restart in 2 hours", "Restart the PC in 2 hours?")] {
            let Did::Choose(got, _) = run(&s(i, t)) else { panic!("{t}") };
            assert_eq!(got, q);
        }
        assert!(matches!(run(&s("lock", "lock the pc in ten minutes")), Did::Choose(q, _) if q.starts_with("I can't do that later yet.") && q.ends_with("now?")));
    }
    #[test]
    fn the_weather_somewhere_else() {
        for (t, w) in [("what's the weather like tomorrow in kochi", Some("weather in kochi tomorrow")), ("weather in new york today?", Some("weather in new york")), ("is it cold in paris right now", Some("weather in paris")),
            ("what's the weather", None), ("will it rain in the evening", None), ("is it going to rain in 2 hours", None), ("weather in my area", None)] {
            assert_eq!(weather_at(t).as_deref(), w, "{t}");
        }
    }
    #[test]
    fn numbers_and_keys() {
        assert_eq!((level("forty five"), level("max"), level("half"), level("a hundred"), level("30 percent"), level("loud")), (Some(45), Some(100), Some(50), Some(100), Some(30), None));
        assert_eq!((number("the third"), number("2nd"), number("seventh")), (Some(3), Some(2), Some(7)));
        assert_eq!((seconds("ten seconds"), seconds("a minute"), seconds("half a minute"), seconds("two minutes"), seconds("5")), (Some(10), Some(60), Some(30), Some(120), Some(5)));
        for (q, k) in [("enter", "enter"), ("control s", "ctrl+s"), ("escape twice", "esc esc"), ("the down arrow three times", "down down down"), ("control shift t", "ctrl+shift+t"), ("f five", "f5"), ("alt f4", "alt+f4"), ("control and a", "ctrl+a"), ("windows d", "win+d"), ("page down", "pagedown"), ("tab key", "tab"), ("control f", "ctrl+f")] {
            assert_eq!(keys(q).as_deref(), Some(k), "{q}");
        }
        for q in ["the save button", "enter tab", "any key", "control", ""] {
            assert_eq!(keys(q), None, "{q}");
        }
    }

    /// Everything he says in his rules' words, they understand.
    #[test]
    fn the_rules_know_these_words() {
        for (i, s) in [
            ("volume_up", ""), ("volume_down", ""), ("bright_up", ""), ("bright_down", ""), ("play", "q=some jazz"), ("win_close", ""), ("win_close", "app=chrome"), ("win_min", ""), ("win_min", "app=notepad"), ("win_max", ""), ("win_max", "app=excel"),
            ("win_focus", "app=word"), ("snap_left", ""), ("snap_left", "app=chrome"), ("snap_right", "app=vs code"), ("snap_right", ""), ("other_screen", ""), ("other_screen", "app=edge"), ("show_desktop", ""), ("settings", "page=bluetooth"), ("settings", "page=display settings"), ("settings", ""),
            ("folder", "name=downloads"), ("folder", "name=recycle bin"), ("undo", ""), ("open", "app=calculator"), ("web", "q=cat videos | site=youtube"), ("web", "q=pasta recipe"), ("web", "q=shoes | site=amazon"), ("screenshot", ""), ("type", "text=Dear Anna"), ("clear_text", ""), ("delete_text", "what=the last sentence"),
            ("delete_text", "what=last word"), ("select_text", ""), ("select_text", "what=the last line"), ("replace_text", "old=monday | new=friday"), ("paste", ""), ("where", "q=save button"), ("timers", ""), ("timers_stop", ""), ("weather", ""), ("clock", ""),
            ("remind", "what=call mum | when=at five"), ("remind", "what=check the oven | when=ten minutes"), ("remind", "when=five minutes"), ("remind", "what=to stretch | when=in an hour"),
        ] {
            let t = said_as(&step(i, s)).unwrap_or_else(|| panic!("{i}: no words"));
            assert!(super::super::voice::knows(&t), "{i} {s}: “{t}”");
        }
        assert_eq!(words(&step("web", "q=shoes | site=zarnia")).as_deref(), Some("search google for zarnia shoes"));
        assert_eq!(words(&step("remind", "when=five minutes")).as_deref(), Some("set a timer for five minutes"));
        assert_eq!(words(&step("remind", "what=call mum | when=friday at 3")).as_deref(), Some("remind me to call mum friday at 3"));
        assert_eq!(words(&step("remind", "what=call mum | when=two days")).as_deref(), Some("remind me to call mum in two days"));
    }

    #[test]
    fn what_he_asks() {
        assert_eq!(question(&step("win_close", "app=chrome")).as_deref(), Some("Close chrome?"));
        assert_eq!(question(&step("file_move", "name=invoice | to=taxes")).as_deref(), Some("Move invoice to taxes?"));
        assert_eq!(question(&step("dark_on", "")).as_deref(), Some("Turn on dark mode?"));
        assert_eq!(question(&step("pc", "")), None);
    }

    /// The ones that can cost you something never just happen.
    #[test]
    fn these_always_ask() {
        for i in ["empty_bin", "sleep", "restart", "shutdown", "signout", "send"] {
            assert!(matches!(run(&step(i, "")), Did::Choose(..)), "{i}");
        }
        for i in PEOPLE.iter().chain(GOALS) {
            assert!(question(&step(i, "")).is_some(), "{i}: he can't ask about it");
        }
        for i in ["pc", "chat", "watch", "claude", "multi"] {
            assert!(!mine(&step(i, "")), "{i}");
        }
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("number", |t| { let _ = number(t); }),
            ("level", |t| { let _ = level(t); }),
            ("seconds", |t| { let _ = seconds(t); }),
            ("keys", |t| { let _ = keys(t); }),
            ("plain_name", |t| { let _ = plain_name(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
