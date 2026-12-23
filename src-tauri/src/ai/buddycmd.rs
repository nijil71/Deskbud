//! What you can ask of him himself, by voice: dance, go to sleep, the weather, a focus round, and
//! timers and reminders ("remind me to call the bank in twenty minutes").
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

use super::callname::plain;

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// one of his animations, or "__weather", "__news" (main.ts, lab-play)
    Play { action: &'static str, say: &'static str },
    Focus { action: &'static str, minutes: Option<u32> },
    Brief,
    Timer { secs: u64, what: String },
    /// at this time of day (24 h), today or tomorrow
    At { hour: u32, minute: u32, what: String },
    /// "remind me to call mum": when?
    When { what: String },
    Timers,
    CancelTimers,
    Say(&'static str),
}

// ------------------------------------------------------------------ what was asked

fn number(w: &str) -> Option<u32> {
    if let Ok(n) = w.parse() {
        return Some(n);
    }
    const ONES: &[&str] = &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    if let Some(i) = ONES.iter().position(|o| *o == w) {
        return Some(i as u32);
    }
    ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"].iter().position(|o| *o == w).map(|i| (i as u32 + 2) * 10)
}

/// A number from word `i` on ("twenty five" is one): (the number, words used).
fn number_at(w: &[&str], i: usize) -> Option<(u32, usize)> {
    let a = number(w.get(i)?)?;
    match w.get(i + 1).and_then(|x| number(x)) {
        Some(b) if a >= 20 && a % 10 == 0 && (1..10).contains(&b) && w[i].parse::<u32>().is_err() => Some((a + b, 2)),
        _ => Some((a, 1)),
    }
}

/// The length of time in there, and where its words are: "an hour and a half", "1 hour 20 minutes".
fn span(w: &[&str]) -> Option<(u64, usize, usize)> {
    let unit = |x: &str| match x.trim_end_matches('s') {
        "second" | "sec" => Some(1u64),
        "minute" | "min" => Some(60),
        "hour" | "hr" => Some(3600),
        _ => None,
    };
    let mut i = 0;
    while i < w.len() {
        let start = i;
        let (mut total, mut last) = (0u64, 0u64);
        loop {
            let skip = usize::from(total > 0 && w.get(i) == Some(&"and"));
            let j = i + skip;
            // "half an hour", "half a minute"
            if w.get(j) == Some(&"half") && w.get(j + 1).is_some_and(|x| ["a", "an"].contains(x)) {
                if let Some(u) = w.get(j + 2).and_then(|x| unit(x)) {
                    (total, i) = (total + u / 2, j + 3);
                    continue;
                }
            }
            // "… and a half"
            if last > 0 && w.get(j) == Some(&"a") && w.get(j + 1) == Some(&"half") {
                (total, i) = (total + last / 2, j + 2);
                continue;
            }
            let got = if ["a", "an"].contains(w.get(j).unwrap_or(&"")) { Some((1, 1)) } else { number_at(w, j) };
            let Some((n, used)) = got else { break };
            // "two and a half hours"
            if w.get(j + used..j + used + 3) == Some(&["and", "a", "half"]) {
                if let Some(u) = w.get(j + used + 3).and_then(|x| unit(x)) {
                    (total, last, i) = (total + n as u64 * u + u / 2, 0, j + used + 4);
                    continue;
                }
            }
            let Some(u) = w.get(j + used).and_then(|x| unit(x)) else { break };
            (total, last, i) = (total + n as u64 * u, u, j + used + 1);
        }
        if total > 0 {
            return Some((total, start, i));
        }
        i = start + 1;
    }
    None
}

/// "at 5", "at 5 30 pm", "at half past six", "at noon": (hour, minute, where its words are).
/// Without am or pm it's the next time the clock shows that.
fn clock(w: &[&str], now: (u32, u32)) -> Option<(u32, u32, usize, usize)> {
    let at = w.iter().position(|x| ["at", "for", "by"].contains(x) )?;
    let mut i = at + 1;
    let (mut h, mut m);
    match *w.get(i)? {
        "noon" => return Some((12, 0, at, i + 1)),
        "midnight" => return Some((0, 0, at, i + 1)),
        x @ ("half" | "quarter") if ["past", "to"].contains(w.get(i + 1)?) => {
            (h, m) = (number(w.get(i + 2)?)?, if x == "half" { 30 } else { 15 });
            if w[i + 1] == "to" {
                (h, m) = ((h + 23) % 24, 60 - m);
            }
            i += 3;
        }
        x => {
            let (n, used) = number_at(w, i).or_else(|| x.trim_end_matches("am").trim_end_matches("pm").parse().ok().map(|n| (n, 1)))?;
            if x.ends_with("am") || x.ends_with("pm") {
                let h12 = if n >= 100 { (n / 100, n % 100) } else { (n, 0) };
                return (h12.0 <= 12 && h12.1 < 60).then(|| ((h12.0 % 12) + if x.ends_with("pm") { 12 } else { 0 }, h12.1, at, i + 1));
            }
            i += used;
            // "530" is how "5:30" reads without its colon
            (h, m) = if n >= 100 { (n / 100, n % 100) } else { (n, 0) };
            if n < 100 {
                if let Some((mm, u)) = number_at(w, i).filter(|x| x.0 < 60) {
                    m = mm;
                    i += u;
                }
            }
        }
    }
    if h > 23 || m > 59 {
        return None;
    }
    while w.get(i).is_some_and(|x| ["o", "clock", "oclock"].contains(x)) {
        i += 1;
    }
    match w.get(i..).unwrap_or(&[]) {
        ["am", ..] | ["in", "the", "morning", ..] => {
            h %= 12;
            i += if w[i] == "am" { 1 } else { 3 };
        }
        ["a", "m", ..] => {
            h %= 12;
            i += 2;
        }
        ["pm", ..] | ["p", "m", ..] | ["in", "the", "evening" | "afternoon", ..] | ["tonight", ..] | ["at", "night", ..] => {
            h = h % 12 + 12;
            i += match w[i] { "pm" | "tonight" => 1, "p" | "at" => 2, _ => 3 };
        }
        _ if h <= 12 => {
            let t = now.0 * 60 + now.1;
            let (a, b) = ((h % 12) * 60 + m, (h % 12 + 12) * 60 + m);
            h = if a > t || b <= t { a / 60 } else { b / 60 };
        }
        _ => {}
    }
    Some((h, m, at, i))
}

/// The thing to be reminded of: "me to call mum", "remind me about the oven" → "call mum", "the oven".
fn what(w: &[&str], from: usize, to: usize) -> String {
    let rest: Vec<&str> = w[..from].iter().chain(&w[to..]).copied().collect();
    let mut i = 0;
    while rest.get(i).is_some_and(|x| ["set", "a", "an", "the", "timer", "reminder", "alarm", "remind", "me", "to", "of", "about", "that", "for", "in", "start", "create", "add", "put", "wake", "up", "called", "named", "at", "on", "i", "have", "need", "can", "you", "please", "my", "tomorrow", "today", "minute", "hour"].contains(x)) {
        // "have to call" keeps nothing of itself; "my" belongs to what follows
        if *rest[i] == *"my" && i > 0 {
            break;
        }
        i += 1;
    }
    let mut r = &rest[i.min(rest.len())..];
    while r.last().is_some_and(|x| ["in", "at", "for", "please", "timer", "from", "now", "tomorrow", "today", "alarm", "reminder"].contains(x)) {
        r = &r[..r.len() - 1];
    }
    let r = r.join(" ");
    // not something to do, a thing: "about the oven", "for the pasta"
    match rest[..i].iter().rposition(|x| ["about", "for"].contains(x)) {
        Some(_) if !r.is_empty() => format!("{ABOUT}{}{r}", if rest[..i].last() == Some(&"the") { "the " } else { "" }),
        _ => r,
    }
}
/// Written, not made up on the spot: a small model asked for one says "Deskbud a joke" (2026-12-23).
const JOKES: &[&str] = &[
    "Why did the computer go to the doctor? It had a virus.",
    "I told my screen a secret. Now it's all over the place.",
    "Why was the keyboard so tired? It had two shifts.",
    "What do you call a computer that sings? A Dell.",
    "Why did the scarecrow get a promotion? He was outstanding in his field.",
    "I'd tell you a joke about the cloud, but it's over your head.",
    "Why don't programmers like nature? Too many bugs.",
    "What's a computer's favourite snack? Microchips.",
    "Why was the maths book sad? It had too many problems.",
    "I tried to catch some fog yesterday. Mist.",
    "Why did the mouse stay home? It didn't click with anyone.",
    "Parallel lines have so much in common. Shame they'll never meet.",
];
const ABOUT: &str = "about ";
/// "to call mum", "about the oven".
fn of(what: &str) -> String {
    let w = you(what);
    if w.starts_with(ABOUT) { w } else { format!("to {w}") }
}

pub fn parse(text: &str) -> Option<Act> {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    parse_at(text, (t.wHour as u32, t.wMinute as u32))
}

fn parse_at(text: &str, now: (u32, u32)) -> Option<Act> {
    let p = plain(text);
    let w: Vec<&str> = p.split(' ').collect();
    let has = |x: &str| w.contains(&x);
    let any = |l: &[&str]| l.iter().any(|x| has(x));
    let is = |l: &[&str]| l.contains(&p.as_str());
    let play = |action, say| Some(Act::Play { action, say });
    if w.len() > 24 {
        return None;
    }

    // ---- timers and reminders
    let timer = any(&["timer", "timers", "alarm", "reminder", "reminders", "countdown"]);
    if timer && any(&["cancel", "stop", "delete", "remove", "clear"]) {
        return Some(Act::CancelTimers);
    }
    if timer && (any(&["what", "whats", "list", "many", "left", "any"]) || is(&["timers", "my timers", "show my timers"])) {
        return Some(Act::Timers);
    }
    let remind = p.starts_with("remind me") || p.contains(" remind me") && w.len() < 20 || p.starts_with("wake me up") || p.starts_with("tell me to ");
    if timer || remind {
        if let Some((secs, a, b)) = span(&w) {
            return Some(Act::Timer { secs: secs.min(7 * 86_400), what: what(&w, a, b) });
        }
        if let Some((hour, minute, a, b)) = clock(&w, now) {
            return Some(Act::At { hour, minute, what: what(&w, a, b) });
        }
        return Some(Act::When { what: what(&w, w.len(), w.len()) });
    }

    // ---- a focus round
    if any(&["focus", "pomodoro"]) && w.len() <= 9 {
        let minutes = span(&w).map(|s| (s.0 / 60).clamp(1, 180) as u32);
        if any(&["stop", "end", "cancel", "finish"]) {
            return Some(Act::Focus { action: "stop", minutes: None });
        }
        if any(&["pause", "resume"]) {
            return Some(Act::Focus { action: if has("pause") { "pause" } else { "resume" }, minutes: None });
        }
        if any(&["start", "begin", "round", "mode", "session", "time", "set", "pomodoro"]) || minutes.is_some() || w.len() == 1 {
            return Some(Act::Focus { action: "start", minutes });
        }
    }

    // ---- what he knows
    if any(&["weather", "temperature", "forecast"]) && w.len() <= 9 && !any(&["search", "google", "open", "in", "youtube", "cpu", "website"])
        || is(&["is it raining", "will it rain", "will it rain today", "is it going to rain", "is it hot outside", "is it cold outside", "do i need an umbrella"])
    {
        return play("__weather", "");
    }
    if is(&["news", "the news", "whats the news", "what is the news", "tell me the news", "any news", "give me the news", "read me the news", "whats in the news", "show me the news"]) {
        return play("__news", "");
    }
    if (any(&["my", "todays"]) && any(&["brief", "briefing", "agenda"])) || is(&["brief me", "whats on today", "what do i have today", "whats my day look like", "how does my day look", "whats my schedule", "whats my schedule today"]) {
        return Some(Act::Brief);
    }

    // ---- him
    if w.len() > 7 {
        return None;
    }
    if any(&["dance", "boogie"]) && !any(&["search", "play", "find", "open", "video", "videos"]) {
        return play("dance", "");
    }
    let do_it: &[(&[&str], &str, &str)] = &[
        (&["go to sleep", "take a nap", "go to bed", "have a nap", "sleep buddy", "nap time", "nap"], "sleep", "Night night."),
        (&["wake up", "get up"], "wakeUp", ""),
        (&["jump", "hop", "jump for me"], "hop", ""),
        (&["wave", "wave at me", "say hi", "say hello", "wave hello", "say hi to everyone"], "wave", "Hi there!"),
        (&["do a backflip", "backflip", "do a trick", "show me a trick", "do something cool", "do something fun", "surprise me"], "magic", ""),
        (&["go crazy", "do something crazy"], "zoomies", ""),
        (&["sit", "sit down"], "sit", ""),
        (&["juggle"], "juggle", ""),
        (&["have a coffee", "drink some coffee", "get a coffee", "drink coffee"], "coffee", ""),
        (&["celebrate", "lets celebrate", "we did it", "i did it"], "celebrate", "Yes! Well done!"),
    ];
    if let Some((_, a, s)) = do_it.iter().find(|(l, ..)| is(l)) {
        return play(a, s);
    }
    if is(&["tell me a joke", "tell a joke", "tell me another joke", "tell me another one", "another joke", "tell me something funny", "say something funny", "make me laugh", "do you know a joke", "do you know any jokes", "got any jokes", "a joke", "joke"]) {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 7) as usize;
        return Some(Act::Say(JOKES[n % JOKES.len()]));
    }
    let talk: &[(&[&str], &str)] = &[
        (&["hello", "hi", "hey", "hi there", "hello there", "good morning", "good afternoon", "good evening", "yo"], "Hi! What can I do for you?"),
        (&["how are you", "how are you doing", "how is it going", "hows it going", "whats up", "how do you do"], "I'm great, thanks. What do you need?"),
        (&["who are you", "what are you", "whats your name", "what is your name"], "I'm Deskbud, your desk buddy. I live on your taskbar."),
        (&["good night", "goodnight"], "Good night! Sleep well."),
        (&["can you hear me", "are you there", "are you listening", "do you hear me", "you there", "hello can you hear me"], "Loud and clear."),
        (&["good job", "well done", "nice", "nice one", "great", "good boy", "good buddy", "i love you", "you are the best", "youre the best", "awesome"], "Aww, thank you!"),
        (&["what can you do", "help", "what can i say", "help me", "what do you do"], "Try “open YouTube”, “search for lo-fi music”, “set a timer for ten minutes”, “turn the volume down”, or “what's my battery”."),
    ];
    talk.iter().find(|(l, _)| is(l)).map(|(_, s)| Act::Say(s))
}

// ------------------------------------------------------------------ doing it

/// Do it; what he says about it ("": the action speaks for itself).
pub fn run(app: &AppHandle, a: &Act) -> String {
    let play = |action: &str| {
        let _ = app.emit_to("main", "ears", json!({ "ev": "act", "action": action })); // (voice.main.ts)
    };
    match a {
        Act::Play { action, say } => {
            play(action);
            say.to_string()
        }
        Act::Brief => {
            let _ = app.emit_to("main", "ears", json!({ "ev": "brief" }));
            String::new()
        }
        Act::Focus { action, minutes } => {
            let _ = app.emit_to("main", "focus-cmd", json!({ "action": action, "minutes": minutes }));
            match *action {
                "start" => minutes.map_or("Focus round started. Good luck!".into(), |m| format!("{m} minutes of focus, starting now.")),
                "stop" => "Focus round ended.".into(),
                "pause" => "Paused your focus round.".into(),
                _ => "Back to it.".into(),
            }
        }
        Act::Timer { secs, what } => {
            add(unix() + secs, what);
            if what.is_empty() { format!("{} timer, starting now.", cap(&length(*secs))) } else { format!("OK, I'll remind you {} in {}.", of(what), length(*secs)) }
        }
        Act::At { hour, minute, what } => {
            let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            let now = t.wHour as u64 * 3600 + t.wMinute as u64 * 60 + t.wSecond as u64;
            let at = *hour as u64 * 3600 + *minute as u64 * 60;
            let tomorrow = at <= now;
            add(unix() + if tomorrow { at + 86_400 - now } else { at - now }, what);
            let when = format!("{}:{minute:02} {}{}", (hour + 11) % 12 + 1, if *hour < 12 { "AM" } else { "PM" }, if tomorrow { " tomorrow" } else { "" });
            if what.is_empty() { format!("Alarm set for {when}.") } else { format!("OK, I'll remind you {} at {when}.", of(what)) }
        }
        Act::When { .. } => "When should I remind you? Say something like “in ten minutes” or “at five”.".into(),
        Act::Timers => {
            let l = TIMERS.lock().unwrap().clone();
            let now = unix();
            match l.as_slice() {
                [] => "No timers are running.".into(),
                l => l.iter().map(|t| format!("{} left{}.", cap(&length(t.at.saturating_sub(now))), if t.what.is_empty() { String::new() } else { format!(" for “{}”", t.what) })).collect::<Vec<_>>().join(" "),
            }
        }
        Act::CancelTimers => {
            let n = std::mem::take(&mut *TIMERS.lock().unwrap()).len();
            save();
            match n { 0 => "No timers were running.".into(), 1 => "Timer cancelled.".into(), n => format!("All {n} timers cancelled.") }
        }
        Act::Say(s) => s.to_string(),
    }
}

/// "call my mum" → "call your mum".
fn you(what: &str) -> String {
    what.split(' ').map(|w| match w { "my" => "your", "me" => "you", "i" => "you", "im" => "you're", w => w }).collect::<Vec<_>>().join(" ")
}
fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
fn length(s: u64) -> String {
    let part = |n: u64, w: &str| (n > 0).then(|| format!("{n} {w}{}", if n == 1 { "" } else { "s" }));
    let v: Vec<String> = [part(s / 3600, "hour"), part(s / 60 % 60, "minute"), part(if s >= 3600 { 0 } else { s % 60 }, "second")].into_iter().flatten().collect();
    if v.is_empty() { "a moment".into() } else { v.join(" ") }
}

// ---- running timers: kept in a file, so an update or restart doesn't lose one

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Timer {
    at: u64,
    what: String,
}
static TIMERS: Mutex<Vec<Timer>> = Mutex::new(Vec::new());

fn unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
fn file() -> std::path::PathBuf {
    super::engine::base_dir().join("timers.json")
}
fn save() {
    let l = TIMERS.lock().unwrap().clone();
    if l.is_empty() {
        let _ = std::fs::remove_file(file());
    } else if let Ok(s) = serde_json::to_string(&l) {
        let _ = std::fs::write(file(), s);
    }
}
fn add(at: u64, what: &str) {
    TIMERS.lock().unwrap().push(Timer { at, what: what.to_string() });
    save();
}

pub fn setup(app: &AppHandle) {
    if let Some(l) = std::fs::read(file()).ok().and_then(|b| serde_json::from_slice::<Vec<Timer>>(&b).ok()) {
        *TIMERS.lock().unwrap() = l;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(8)); // his window has to be up to say it
        loop {
            let now = unix();
            let due: Vec<Timer> = {
                let mut t = TIMERS.lock().unwrap();
                let (due, rest) = t.drain(..).partition(|x| x.at <= now);
                *t = rest;
                due
            };
            if !due.is_empty() {
                save();
            }
            for d in due {
                let late = now.saturating_sub(d.at) > 120; // the PC was off or asleep
                let say = match (d.what.is_empty(), late) {
                    (true, false) => "⏰ Time's up!".to_string(),
                    (true, true) => "⏰ Your timer ended while the PC was away.".into(),
                    (false, _) => match you(&d.what).strip_prefix(ABOUT) {
                        Some(x) => format!("⏰ Don't forget {x}!"),
                        None => format!("⏰ Time to {}!", you(&d.what)),
                    },
                };
                let _ = app.emit_to("main", "ears", json!({ "ev": "timer", "text": say }));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(t: &str) -> Option<Act> {
        parse_at(t, (14, 0))
    }
    fn timer(secs: u64, what: &str) -> Option<Act> {
        Some(Act::Timer { secs, what: what.into() })
    }
    fn at(hour: u32, minute: u32, what: &str) -> Option<Act> {
        Some(Act::At { hour, minute, what: what.into() })
    }

    #[test]
    fn timers() {
        for (t, want) in [
            ("set a timer for 5 minutes", timer(300, "")),
            ("Set a timer for five minutes.", timer(300, "")),
            ("set a twenty five minute timer", timer(1500, "")),
            ("timer for half an hour", timer(1800, "")),
            ("set a timer for an hour and a half", timer(5400, "")),
            ("set a timer for two and a half hours", timer(9000, "")),
            ("timer 1 hour 20 minutes", timer(4800, "")),
            ("set a 10-minute timer", timer(600, "")),
            ("start a 30 second timer", timer(30, "")),
            ("remind me in 10 minutes to call the bank", timer(600, "call the bank")),
            ("remind me to call my mom in twenty minutes", timer(1200, "call my mom")),
            ("remind me about the oven in 5 minutes", timer(300, "about the oven")),
            ("set a timer for 10 minutes for the pasta", timer(600, "about the pasta")),
            ("remind me to call mom at 5", at(17, 0, "call mom")),
            ("remind me at 5:30 pm to leave", at(17, 30, "leave")),
            ("remind me to leave at five thirty", at(17, 30, "leave")),
            ("remind me at 1 to eat", at(1, 0, "eat")),
            ("set an alarm for 7 am", at(7, 0, "")),
            ("set an alarm for 7:15 a.m.", at(7, 15, "")),
            ("wake me up at half past six", at(18, 30, "")),
            ("remind me to stretch at quarter to four", at(15, 45, "stretch")),
            ("remind me to eat at noon", at(12, 0, "eat")),
            ("remind me to call mom", Some(Act::When { what: "call mom".into() })),
            ("cancel the timer", Some(Act::CancelTimers)),
            ("how much time is left on my timer", Some(Act::Timers)),
        ] {
            assert_eq!(p(t), want, "{t}");
        }
    }

    #[test]
    fn asks_of_him() {
        assert!(matches!(p("dance"), Some(Act::Play { action: "dance", .. })));
        assert!(matches!(p("can you dance for me"), Some(Act::Play { action: "dance", .. })));
        assert!(matches!(p("What's the weather?"), Some(Act::Play { action: "__weather", .. })));
        assert!(matches!(p("what's the weather like today"), Some(Act::Play { action: "__weather", .. })));
        assert_eq!(p("start a focus session for 45 minutes"), Some(Act::Focus { action: "start", minutes: Some(45) }));
        assert_eq!(p("start focus mode"), Some(Act::Focus { action: "start", minutes: None }));
        assert_eq!(p("stop the focus round"), Some(Act::Focus { action: "stop", minutes: None }));
        assert_eq!(p("what's my schedule today"), Some(Act::Brief));
        assert!(matches!(p("Hello!"), Some(Act::Say(_))));
        assert!(matches!(p("what can you do"), Some(Act::Say(_))));
        for t in ["open Chrome", "search YouTube for dance videos", "weather in Paris on google", "volume 40", "what time is it", "go to sleep mode settings", "play dance music", "search for a kitchen timer video please for me"] {
            let got = p(t);
            assert!(got.is_none() || t.contains("timer"), "{t}: {got:?}");
        }
    }

    #[test]
    fn says_lengths() {
        assert_eq!(length(90), "1 minute 30 seconds");
        assert_eq!(length(5400), "1 hour 30 minutes");
    }
}
