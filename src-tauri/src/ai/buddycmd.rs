//! What you can ask of him himself, by voice: dance, go to sleep, the weather, a focus round, and
//! timers and reminders ("remind me to call the bank in twenty minutes").
use serde::{Deserialize, Serialize};
use serde_json::json;
use crate::sync::Mutex;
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
    /// at this time of day (24 h). `day`: how many days from today, or none for the next time the
    /// clock shows it
    At { day: Option<i64>, hour: u32, minute: u32, what: String },
    /// again and again, until you say stop
    Every { every: Every, what: String },
    /// the ones about this ("the water reminder")
    CancelOne { what: String },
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

/// How often: "every 2 hours", or on these days (bit 0 is Sunday) at that time.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Every {
    Secs(u64),
    Days { days: u8, hour: u32, minute: u32 },
}
const DAYS: &[&str] = &["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
impl Every {
    pub(super) fn next(&self, last: u64) -> u64 {
        match *self {
            Every::Secs(s) => {
                let s = s.max(60);
                // (the PC slept through some of them: the next one there still is)
                last + s * (unix().saturating_sub(last) / s + 1)
            }
            Every::Days { days, hour, minute } => {
                let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
                let d = days_to(days, (hour, minute), (t.wDayOfWeek as i64, t.wHour as u32, t.wMinute as u32));
                local_unix(&t, d, hour, minute)
            }
        }
    }
    pub(super) fn says(&self) -> String {
        match *self {
            Every::Secs(s) => format!("every {}", length(s).trim_start_matches("1 ")),
            Every::Days { days, hour, minute } => {
                let on = match days {
                    0x7F => "day".to_string(),
                    0x3E => "weekday".into(),
                    _ => (0..7).map(|i| (i + 1) % 7).filter(|i| days >> i & 1 == 1).map(|i| cap(DAYS[i])).collect::<Vec<_>>().join(" and "),
                };
                format!("every {on} at {}:{minute:02} {}", (hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" })
            }
        }
    }
}
/// Days until the next of those days at that time, from (weekday, hour, minute) now.
fn days_to(days: u8, at: (u32, u32), now: (i64, u32, u32)) -> i64 {
    (0..=7).find(|d| days >> ((now.0 + d) % 7) & 1 == 1 && (*d > 0 || at > (now.1, now.2))).unwrap_or(1)
}
/// "Every day", "every monday and friday", "on mondays", "every 2 hours", "daily": how often, and the
/// words without it. Err: something he can't do ("every month").
fn often<'a>(w: &[&'a str], now: (u32, u32), weekday: i64) -> Option<Result<(Every, Vec<&'a str>), ()>> {
    let day = |x: &str| DAYS.iter().position(|d| *d == x.strip_suffix('s').unwrap_or(x) && !x.is_empty());
    let cut = |a: usize, b: usize| w[..a].iter().chain(&w[b..]).copied().collect::<Vec<_>>();
    let mut part = "";
    let (mask, rest) = if let Some(i) = w.iter().position(|x| ["everyday", "daily"].contains(x)) {
        (0x7Fu8, cut(i, i + 1))
    } else if let Some(i) = (0..w.len()).find(|&i| ["every", "each"].contains(&w[i]) && w.get(i + 1).is_some_and(|x| ["day", "single", "other", "morning", "afternoon", "evening", "night", "week", "weekday", "month", "year", "hour", "minute", "half"].contains(x) || day(x).is_some() || number_at(w, i + 1).is_some())) {
        let at = if w[i + 1] == "single" { i + 2 } else { i + 1 };
        match *w.get(at)? {
            "day" => (0x7F, cut(i, at + 1)),
            "weekday" => {
                let more = w.get(at + 1).filter(|x| ["morning", "afternoon", "evening", "night"].contains(x));
                part = more.copied().unwrap_or("");
                (0x3E, cut(i, at + 1 + usize::from(more.is_some())))
            }
            x @ ("morning" | "afternoon" | "evening" | "night") => {
                part = x;
                (0x7F, cut(i, at + 1))
            }
            "week" => (1 << weekday, cut(i, at + 1)),
            x if day(x).is_some() => {
                let (mut m, mut j) = (0u8, at);
                while let Some(d) = w.get(j).and_then(|x| day(x)) {
                    m |= 1 << d;
                    j += 1;
                    if w.get(j) == Some(&"and") && w.get(j + 1).is_some_and(|x| day(x).is_some()) {
                        j += 1;
                    }
                }
                // "every friday evening at six"
                if let Some(x) = w.get(j).filter(|x| ["morning", "afternoon", "evening", "night"].contains(x)) {
                    part = x;
                    j += 1;
                }
                (m, cut(i, j))
            }
            // "every hour", "every 2 hours", "every half an hour"
            _ => {
                let one: Vec<&str> = if ["hour", "minute"].contains(&w[at]) { vec!["a", w[at]] } else if w[at] == "half" && w.get(at + 1) == Some(&"hour") { vec!["half", "an", "hour"] } else { w[at..].to_vec() };
                let used = match one[..] { ["a", ..] => 1, ["half", ..] if w.get(at + 1) == Some(&"hour") => 2, _ => 0 };
                return Some(match span(&one) {
                    Some((secs, 0, to)) if secs >= 60 => Ok((Every::Secs(secs), cut(i, at + if used > 0 { used } else { to }))),
                    _ => Err(()),
                });
            }
        }
    } else if let Some(i) = (1..w.len()).find(|&i| w[i - 1] == "on" && w[i].ends_with('s') && day(w[i]).is_some()) {
        (1 << day(w[i])?, cut(i - 1, i + 1))
    } else {
        return None;
    };
    let (mut hour, minute, a, b) = clock(&rest, now, true).or_else(|| part_of_day(&rest).map(|(h, a, b)| (h, 0, a, b))).unwrap_or((match part { "afternoon" => 14, "evening" => 18, "night" => 20, _ => 9 }, 0, rest.len(), rest.len()));
    // "every evening at eight"
    if part == "night" && hour == 12 {
        hour = 0;
    } else if ["afternoon", "evening", "night"].contains(&part) && hour < 12 {
        hour += 12;
    }
    Some(Ok((Every::Days { days: mask, hour, minute }, rest[..a].iter().chain(&rest[b..]).copied().collect())))
}

/// A time in these words, for automations (when.rs): when it is, and the words without it. Err: a time
/// he can't keep ("every month").
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Due {
    Again(Every),
    In(u64),
    On { day: Option<i64>, hour: u32, minute: u32 },
}
pub(super) fn due<'a>(w: &[&'a str], now: (u32, u32), weekday: i64) -> Option<Result<(Due, Vec<&'a str>), ()>> {
    match often(w, now, weekday) {
        Some(Ok((e, rest))) => return Some(Ok((Due::Again(e), rest))),
        Some(Err(())) => return Some(Err(())),
        None => {}
    }
    if let Some((secs, a, b)) = span(w).filter(|(_, a, _)| *a > 0 && w[a - 1] == "in") {
        return Some(Ok((Due::In(secs), w[..a - 1].iter().chain(&w[b..]).copied().collect())));
    }
    let (day, rest) = day_of(w, weekday);
    let cut = |a: usize, b: usize| rest[..a].iter().chain(&rest[b..]).copied().collect::<Vec<_>>();
    if let Some((hour, minute, a, b)) = clock(&rest, now, day.is_some()) {
        return Some(Ok((Due::On { day, hour, minute }, cut(a, b))));
    }
    if let Some((hour, a, b)) = part_of_day(&rest) {
        return Some(Ok((Due::On { day, hour, minute: 0 }, cut(a, b))));
    }
    day.map(|_| Ok((Due::On { day, hour: 9, minute: 0 }, rest)))
}
/// The time stamp of its next time, and whether it comes again after that.
pub(super) fn due_at(d: &Due) -> u64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    match *d {
        Due::Again(e) => e.next(unix()),
        Due::In(s) => unix() + s,
        Due::On { day, hour, minute } => {
            let past = day.is_none() && (hour, minute) <= (t.wHour as u32, t.wMinute as u32);
            local_unix(&t, day.unwrap_or(0) + i64::from(past), hour, minute)
        }
    }
}
/// The length of time those words say ("ten minutes").
pub(super) fn secs_in(t: &str) -> Option<u64> {
    let p = plain(t);
    span(&p.split(' ').collect::<Vec<_>>()).map(|s| s.0)
}

/// The length of time in there, and where its words are: "an hour and a half", "1 hour 20 minutes".
fn span(w: &[&str]) -> Option<(u64, usize, usize)> {
    let unit = |x: &str| match x.trim_end_matches('s') {
        "second" | "sec" => Some(1u64),
        "minute" | "min" => Some(60),
        "hour" | "hr" => Some(3600),
        "day" => Some(86_400),
        "week" => Some(7 * 86_400),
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
/// Without am or pm it's the next time the clock shows that; on another day (`other_day`), one to six
/// are in the afternoon.
fn clock(w: &[&str], now: (u32, u32), other_day: bool) -> Option<(u32, u32, usize, usize)> {
    // "for" and "by" aren't always about the time: "a gift for mum at 5". Then "7 am" on its own.
    let words = (0..w.len()).filter(|&i| ["at", "for", "by"].contains(&w[i])).map(|i| (i, i + 1));
    let bare = (0..w.len()).filter(|&i| number_at(w, i).is_some_and(|(_, n)| (0..2).any(|k| w.get(i + n + k).is_some_and(|x| ["am", "pm"].contains(x))) || w.get(i + n) == Some(&"oclock")) || w[i].len() > 2 && w[i].strip_suffix("am").or(w[i].strip_suffix("pm")).is_some_and(|n| n.parse::<u32>().is_ok())).map(|i| (i, i));
    words.chain(bare).find_map(|(at, i)| clock_at(w, at, i, now, other_day))
}
fn clock_at(w: &[&str], at: usize, mut i: usize, now: (u32, u32), other_day: bool) -> Option<(u32, u32, usize, usize)> {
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
            // twelve at night is midnight
            let night = matches!(w[i], "tonight" | "at");
            h = if night && h == 12 { 0 } else { h % 12 + 12 };
            i += match w[i] { "pm" | "tonight" => 1, "p" | "at" => 2, _ => 3 };
        }
        _ if h <= 12 && other_day => h = if h < 7 { h + 12 } else { h },
        _ if h <= 12 => {
            let t = now.0 * 60 + now.1;
            let (a, b) = ((h % 12) * 60 + m, (h % 12 + 12) * 60 + m);
            h = if a > t || b <= t { a / 60 } else { b / 60 };
        }
        _ => {}
    }
    Some((h, m, at, i))
}

/// The day it's for ("tomorrow", "on friday", "next monday"), as days from today, and the words
/// without it. `weekday`: today's, Sunday is 0.
fn day_of<'a>(w: &[&'a str], weekday: i64) -> (Option<i64>, Vec<&'a str>) {
    let cut = |a: usize, b: usize| w[..a].iter().chain(&w[b..]).copied().collect::<Vec<_>>();
    for i in 0..w.len() {
        let before = |n: usize| if i >= n { w[i - n] } else { "" };
        if w[i] == "tomorrow" {
            // "prepare for tomorrow at 5": what it's about, not when
            if before(1) == "for" && !w[..i].iter().any(|x| ["alarm", "timer", "reminder"].contains(x)) && w.contains(&"at") {
                continue;
            }
            let after = before(1) == "after" && before(2) == "day";
            let mut a = if after { i - 2 } else { i };
            while a > 0 && ["the", "for", "on"].contains(&w[a - 1]) {
                a -= 1;
            }
            return (Some(1 + i64::from(after)), cut(a, i + 1));
        }
        if let Some(d) = DAYS.iter().position(|x| *x == w[i]) {
            let mut a = i;
            for part in [&["next", "this", "coming"][..], &["on", "for", "by"][..]] {
                if a > 0 && part.contains(&w[a - 1]) {
                    a -= 1;
                }
            }
            // "book the friday flight": not a day to be reminded on
            if a == i && !(before(1) == "me" || w.get(i + 1).is_none_or(|x| ["at", "morning", "afternoon", "evening", "night", "to"].contains(x))) {
                continue;
            }
            let mut on = (d as i64 - weekday).rem_euclid(7);
            if on == 0 || w[a..i].contains(&"next") && on < 3 {
                on += 7;
            }
            return (Some(on), cut(a, i + 1));
        }
    }
    (None, w.to_vec())
}

/// "in the morning", "this evening", "tonight" with no time: when that is, and its words.
fn part_of_day(w: &[&str]) -> Option<(u32, usize, usize)> {
    let i = w.iter().position(|x| ["morning", "afternoon", "evening", "tonight", "night"].contains(x))?;
    let hour = match w[i] { "morning" => 9, "afternoon" => 14, "evening" => 18, _ => 20 };
    let mut a = i;
    while a > 0 && ["in", "the", "this", "at"].contains(&w[a - 1]) {
        a -= 1;
    }
    // "watch the evening news": about something else
    (w[a..i].iter().any(|x| *x != "the") || w[i] == "tonight" || i + 1 == w.len() || a > 0 && w[a - 1] == "me").then_some((hour, a, i + 1))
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
    while r.last().is_some_and(|x| ["in", "at", "for", "please", "timer", "from", "now", "today", "alarm", "reminder"].contains(x)) {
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
    parse_at(text, (t.wHour as u32, t.wMinute as u32), t.wDayOfWeek as i64)
}

fn parse_at(text: &str, now: (u32, u32), weekday: i64) -> Option<Act> {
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
        const ALL: &[&str] = &["cancel", "stop", "delete", "remove", "clear", "timer", "timers", "alarm", "alarms", "reminder", "reminders", "countdown", "the", "my", "all", "of", "a", "that", "this", "every", "please", "for", "to", "about", "me", "running", "current"];
        let what: Vec<&str> = w.iter().filter(|x| !ALL.contains(x)).copied().collect();
        return Some(if what.is_empty() { Act::CancelTimers } else { Act::CancelOne { what: what.join(" ") } });
    }
    if let Some(x) = p.split_once("stop reminding me").map(|x| x.1.trim().trim_start_matches("to ").trim_start_matches("about ")) {
        return Some(if x.is_empty() { Act::CancelTimers } else { Act::CancelOne { what: x.into() } });
    }
    if timer && (any(&["what", "whats", "list", "many", "left", "any"]) || is(&["timers", "my timers", "show my timers"])) {
        return Some(Act::Timers);
    }
    let remind = p.starts_with("remind me") || p.contains(" remind me") && w.len() < 20 || p.starts_with("wake me up") || p.starts_with("tell me to ");
    if timer || remind {
        match often(&w, now, weekday) {
            Some(Ok((every, w))) => return Some(Act::Every { every, what: what(&w, w.len(), w.len()) }),
            Some(Err(())) => return Some(Act::Say("I can repeat it every day, on days of the week, or every few minutes or hours.")),
            None => {}
        }
        if let Some((secs, a, b)) = span(&w) {
            return Some(Act::Timer { secs: secs.min(366 * 86_400), what: what(&w, a, b) });
        }
        let (day, w) = day_of(&w, weekday);
        if let Some((hour, minute, a, b)) = clock(&w, now, day.is_some()) {
            return Some(Act::At { day, hour, minute, what: what(&w, a, b) });
        }
        // "tomorrow morning", "tonight"; a day alone means the morning of it
        match (day, part_of_day(&w)) {
            (Some(_), Some((hour, a, b))) => return Some(Act::At { day, hour, minute: 0, what: what(&w, a, b) }),
            (Some(_), None) => return Some(Act::At { day, hour: 9, minute: 0, what: what(&w, w.len(), w.len()) }),
            (None, Some((hour, a, b))) if hour > now.0 || w.contains(&"morning") => return Some(Act::At { day, hour, minute: 0, what: what(&w, a, b) }),
            _ => {}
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
        Act::At { day, hour, minute, what } => {
            let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            let days = day.unwrap_or(i64::from((*hour, *minute) <= (t.wHour as u32, t.wMinute as u32)));
            add(local_unix(&t, days, *hour, *minute), what);
            let on = match days {
                0 => String::new(),
                1 => " tomorrow".into(),
                d => format!(" on {}{}", if d > 6 { "next " } else { "" }, cap(DAYS[((t.wDayOfWeek as i64 + d) % 7) as usize])),
            };
            let when = format!("{}:{minute:02} {}{on}", (hour + 11) % 12 + 1, if *hour < 12 { "AM" } else { "PM" });
            if what.is_empty() { format!("Alarm set for {when}.") } else { format!("OK, I'll remind you {} at {when}.", of(what)) }
        }
        Act::Every { every, what } => {
            TIMERS.lock().unwrap().push(Timer { at: every.next(unix()), what: what.clone(), every: Some(*every) });
            save();
            if what.is_empty() { format!("Alarm set for {}. Say “cancel the alarm” to stop it.", every.says()) } else { format!("OK, I'll remind you {} {}. Say “cancel the reminder” to stop it.", of(what), every.says()) }
        }
        Act::CancelOne { what } => {
            let mut t = TIMERS.lock().unwrap();
            let words: Vec<&str> = what.split(' ').filter(|w| w.len() > 2 || !w.is_ascii()).collect();
            let is = |x: &Timer| !words.is_empty() && { let has: Vec<&str> = x.what.split(' ').collect(); words.iter().all(|w| has.contains(w)) };
            let gone: Vec<Timer> = t.iter().filter(|x| is(x)).cloned().collect();
            t.retain(|x| !is(x));
            drop(t);
            save();
            match gone.as_slice() { [] => format!("I have no reminder about “{what}”."), [x] => format!("Cancelled: “{}”.", x.what.trim_start_matches(ABOUT)), l => format!("Cancelled {} reminders about “{what}”.", l.len()) }
        }
        Act::When { .. } => "When should I remind you? Say something like “in ten minutes” or “at five”.".into(),
        Act::Timers => {
            let l = TIMERS.lock().unwrap().clone();
            let now = unix();
            match l.as_slice() {
                [] => "No timers are running.".into(),
                l => l.iter().map(|t| if let Some(e) = &t.every { format!("{} {}.", if t.what.is_empty() { "Alarm".into() } else { format!("“{}”", t.what.trim_start_matches(ABOUT)) }, e.says()) } else { format!("{} left{}.", cap(&length(t.at.saturating_sub(now))), if t.what.is_empty() { String::new() } else { format!(" for “{}”", t.what.trim_start_matches(ABOUT)) }) }).collect::<Vec<_>>().join(" "),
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
/// That time of day, `days` from today, as a time stamp: by the calendar, so the night the clocks
/// change doesn't shift it by an hour.
fn local_unix(today: &windows::Win32::Foundation::SYSTEMTIME, days: i64, hour: u32, minute: u32) -> u64 {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
    let (y, m, d) = super::goals::date_of(super::goals::day_number(today.wYear as i64, today.wMonth as i64, today.wDay as i64) + days);
    let local = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: d as u16, wHour: hour as u16, wMinute: minute as u16, ..Default::default() };
    let (mut utc, mut f) = (SYSTEMTIME::default(), FILETIME::default());
    if unsafe { TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).is_ok() && SystemTimeToFileTime(&utc, &mut f).is_ok() } {
        return ((((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64) / 10_000_000).saturating_sub(11_644_473_600);
    }
    let now = today.wHour as i64 * 3600 + today.wMinute as i64 * 60 + today.wSecond as i64;
    (unix() as i64 + days * 86_400 + hour as i64 * 3600 + minute as i64 * 60 - now).max(0) as u64
}
fn length(s: u64) -> String {
    let part = |n: u64, w: &str| (n > 0).then(|| format!("{n} {w}{}", if n == 1 { "" } else { "s" }));
    let v: Vec<String> = [part(s / 86_400, "day"), part(s / 3600 % 24, "hour"), part(s / 60 % 60, "minute"), part(if s >= 3600 { 0 } else { s % 60 }, "second")].into_iter().flatten().collect();
    if v.is_empty() { "a moment".into() } else { v.join(" ") }
}

// ---- running timers: kept in a file, so an update or restart doesn't lose one

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Timer {
    at: u64,
    what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    every: Option<Every>,
}
static TIMERS: Mutex<Vec<Timer>> = Mutex::new(Vec::new());

pub(super) fn unix() -> u64 {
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
pub(super) fn add(at: u64, what: &str) {
    TIMERS.lock().unwrap().push(Timer { at, what: what.to_string(), every: None });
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
                // the next time for the ones that repeat
                t.extend(due.iter().filter_map(|d| d.every.map(|e| Timer { at: e.next(d.at), ..d.clone() })));
                due
            };
            if !due.is_empty() {
                save();
            }
            for d in due {
                let late = now.saturating_sub(d.at) > 120; // the PC was off or asleep
                // one that comes again isn't worth waking up to
                if late && matches!(d.every, Some(Every::Secs(_))) {
                    continue;
                }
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
        parse_at(t, (14, 0), 4) // a Thursday
    }
    fn timer(secs: u64, what: &str) -> Option<Act> {
        Some(Act::Timer { secs, what: what.into() })
    }
    fn at(hour: u32, minute: u32, what: &str) -> Option<Act> {
        Some(Act::At { day: None, hour, minute, what: what.into() })
    }
    fn on(day: i64, hour: u32, minute: u32, what: &str) -> Option<Act> {
        Some(Act::At { day: Some(day), hour, minute, what: what.into() })
    }

    #[test]
    fn reminders_on_other_days() {
        for (t, want) in [
            ("remind me tomorrow at 9 am to call mum", on(1, 9, 0, "call mum")),
            ("remind me tomorrow at 9 to call mum", on(1, 9, 0, "call mum")),
            ("remind me to call mum tomorrow at three", on(1, 15, 0, "call mum")),
            ("remind me to call mum at 5 tomorrow", on(1, 17, 0, "call mum")),
            ("set an alarm for tomorrow at 7 am", on(1, 7, 0, "")),
            ("set an alarm for 7 am tomorrow", on(1, 7, 0, "")),
            ("remind me on friday at 3 pm to send the report", on(1, 15, 0, "send the report")),
            ("remind me next monday at ten to book the flight", on(4, 10, 0, "book the flight")),
            ("remind me on thursday at 9 to water the plants", on(7, 9, 0, "water the plants")),
            ("remind me the day after tomorrow at noon to pay rent", on(2, 12, 0, "pay rent")),
            ("remind me tomorrow to call mum", on(1, 9, 0, "call mum")),
            ("remind me to call mum tomorrow", on(1, 9, 0, "call mum")),
            ("remind me tomorrow morning to stretch", on(1, 9, 0, "stretch")),
            ("remind me tomorrow evening to call dad", on(1, 18, 0, "call dad")),
            ("remind me tonight to take out the bins", at(20, 0, "take out the bins")),
            ("remind me in the morning to water the plants", at(9, 0, "water the plants")),
            ("remind me to buy a gift for mum at 5 pm", at(17, 0, "buy a gift for mum")),
            ("remind me to finish this by friday", on(1, 9, 0, "finish this")),
            ("remind me 7 pm to eat", at(19, 0, "eat")),
            ("remind me to prepare for tomorrow at 5", at(17, 0, "prepare for tomorrow")),
            ("remind me to book the friday flight at 5", at(17, 0, "book the friday flight")),
            ("remind me at 10 at night to lock the door", at(22, 0, "lock the door")),
            ("set an alarm for 12 at night", at(0, 0, "")),
            ("remind me in 3 days to renew the pass", timer(3 * 86_400, "renew the pass")),
            ("remind me in two weeks to call the dentist", timer(14 * 86_400, "call the dentist")),
        ] {
            assert_eq!(p(t), want, "{t}");
        }
    }

    #[test]
    fn reminders_that_repeat() {
        let days = |days: u8, hour: u32, minute: u32, what: &str| Some(Act::Every { every: Every::Days { days, hour, minute }, what: what.into() });
        let secs = |s: u64, what: &str| Some(Act::Every { every: Every::Secs(s), what: what.into() });
        for (t, want) in [
            ("remind me every day at 9 to stand up", days(0x7F, 9, 0, "stand up")),
            ("remind me to take my pills every day at 8 pm", days(0x7F, 20, 0, "take my pills")),
            ("remind me daily at five thirty to leave", days(0x7F, 17, 30, "leave")),
            ("remind me every friday at 4 to send the report", days(1 << 5, 16, 0, "send the report")),
            ("remind me every monday and thursday at 10 to call the bank", days(1 << 1 | 1 << 4, 10, 0, "call the bank")),
            ("remind me on mondays at 9 to water the plants", days(1 << 1, 9, 0, "water the plants")),
            ("wake me up every weekday at 7", days(0x3E, 7, 0, "")),
            ("set an alarm for 7 am every day", days(0x7F, 7, 0, "")),
            ("remind me every morning to stretch", days(0x7F, 9, 0, "stretch")),
            ("remind me every evening at 8 to call dad", days(0x7F, 20, 0, "call dad")),
            ("remind me every week to back up", days(1 << 4, 9, 0, "back up")),
            ("remind me every 2 hours to drink water", secs(7200, "drink water")),
            ("remind me every two hours to drink water", secs(7200, "drink water")),
            ("remind me to drink water every hour", secs(3600, "drink water")),
            ("remind me every half an hour to blink", secs(1800, "blink")),
            ("remind me every 45 minutes to look away", secs(2700, "look away")),
            ("remind me to water every plant at 5", at(17, 0, "water every plant")),
            ("stop reminding me to drink water", Some(Act::CancelOne { what: "drink water".into() })),
            ("cancel the water reminder", Some(Act::CancelOne { what: "water".into() })),
            ("cancel all my reminders", Some(Act::CancelTimers)),
        ] {
            assert_eq!(p(t), want, "{t}");
        }
        assert!(matches!(p("remind me every month to pay rent"), Some(Act::Say(_))));
        assert_eq!(Every::Days { days: 0x7F, hour: 9, minute: 0 }.says(), "every day at 9:00 AM");
        assert_eq!(Every::Days { days: 1 << 1 | 1 << 4, hour: 0, minute: 5 }.says(), "every Monday and Thursday at 12:05 AM");
        assert_eq!((Every::Secs(3600).says(), Every::Secs(7200).says()), ("every hour".into(), "every 2 hours".into()));
        // Thursday, 14:00
        let now = (4, 14, 0);
        assert_eq!((days_to(0x7F, (15, 0), now), days_to(0x7F, (14, 0), now), days_to(1 << 4, (9, 0), now), days_to(1 << 1, (9, 0), now)), (0, 1, 7, 4));
        // the PC slept through three of them
        let n = Every::Secs(3600).next(unix() - 3 * 3600 - 100);
        assert!(n > unix() && n <= unix() + 3600);
        // one saved by an older version still loads
        assert!(serde_json::from_str::<Vec<Timer>>(r#"[{"at":1,"what":"x"}]"#).is_ok_and(|t| t[0].every.is_none()));
    }

    /// The stamp is that time on this PC's clock.
    #[test]
    fn a_day_from_now() {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let in_a_day = local_unix(&t, 1, t.wHour as u32, t.wMinute as u32) as i64 - unix() as i64;
        assert!((in_a_day - 86_400).abs() <= 3660, "{in_a_day}");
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
        assert_eq!(length(3 * 86_400), "3 days");
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("number", |t| { let _ = number(t); }),
            ("parse", |t| { let _ = parse(t); }),
            ("you", |t| { let _ = you(t); }),
            ("cap", |t| { let _ = cap(t); }),
            ("reminders", |t| { let _ = parse_at(&format!("remind me {t}"), (23, 59), 6); let _ = parse_at(&format!("set an alarm for {t}"), (0, 0), 0); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
