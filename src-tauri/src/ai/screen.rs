//! What you're looking at, for things asked by voice: "type this", "play this video", "click Save",
//! "send it", "close this". They all mean the window in front, so it's looked at first, and the work
//! is done there: nothing new is opened when the thing you mean is already on the screen.
//!
//! parse() is words and the window in front in, an Act out, so it's easy to measure; run() does it.
//! Never a remote desktop, never a password box, and Enter only when you said so. What was typed
//! never goes in the log.
use std::time::{Duration, Instant};

use super::board;
use super::callname::plain;
use super::careful;
use super::control;
use super::doer::{self, text, ui};
use super::edit::{self, Edit, Lead, Unit};
use super::reword::{self, How, On};
use super::textfx;

/// The window in front of you.
#[derive(Debug, Clone, Default)]
pub struct Front {
    pub hwnd: isize,
    /// "chrome", "code", "notepad"
    pub exe: String,
    pub app: String,
    pub title: String,
    pub remote: bool,
    /// it really has the keyboard: not the one behind him, the desktop or a menu
    pub exact: bool,
    /// the apps that are open, as words: "type hello in Obsidian" works in any of them
    pub open: Vec<String>,
}

const BROWSERS: &[&str] = &["brave", "chrome", "msedge", "firefox", "opera", "vivaldi", "arc"];

impl Front {
    pub fn browser(&self) -> bool {
        BROWSERS.contains(&self.exe.as_str())
    }
    pub fn youtube(&self) -> bool {
        is_youtube(&self.exe, &self.title)
    }
}
/// A browser window that shows YouTube.
pub fn is_youtube(exe: &str, title: &str) -> bool {
    BROWSERS.contains(&exe.to_lowercase().trim_end_matches(".exe")) && title.to_lowercase().contains("youtube")
}

/// The window in front; when that's him, the bare desktop or one that's just been minimized (Windows
/// can leave the keyboard with it), the one right behind.
pub fn front() -> Option<Front> {
    let ws = control::app_windows();
    let h = crate::win::foreground_hwnd();
    let w = ws.iter().find(|w| w.hwnd == h && !w.minimized).or_else(|| ws.iter().find(|w| !w.minimized && !w.exe.to_lowercase().starts_with("deskbud")))?;
    Some(Front { hwnd: w.hwnd, exe: w.exe.to_lowercase().trim_end_matches(".exe").into(), app: w.app.clone(), title: w.title.clone(), remote: w.remote, exact: w.hwnd == h, open: ws.iter().filter(|w| !w.remote).map(|w| plain(&w.app)).filter(|a| a.len() > 2).collect() })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// these words, where the cursor is, or in the app you named; `send`: then Enter
    Write { text: String, into: Option<String>, send: bool, lead: Lead },
    /// "clear all the text", "delete the last sentence"
    Edit { what: Edit, into: Option<String> },
    /// "rephrase this", "make it polite", "explain this": the text model does it (it takes a while)
    Reword { how: How, on: On, into: Option<String> },
    /// "write an email to John about the delay": the model writes it, then it's typed there
    Compose { ask: String, into: Option<String> },
    /// "type", and nothing to type
    WriteWhat(Lead),
    Keys { keys: String, say: &'static str },
    /// a button, link or anything else with words on it
    Click(String),
    Video(Pick),
    /// the nth result or link of a page of results
    Result(usize),
    /// "which app am I in?"
    Where,
    /// "close this", "close YouTube" when it's a tab
    CloseTab,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    /// "this video": the one under the mouse, else the first
    This,
    Nth(usize),
    About(String),
}

// ------------------------------------------------------------------ what was asked

fn cut<'a>(t: &'a str, l: &[&str]) -> Option<&'a str> {
    l.iter().find(|p| t.get(..p.len()).is_some_and(|x| x.eq_ignore_ascii_case(p)) && t[p.len()..].starts_with([' ', ',', ':'])).map(|p| t[p.len()..].trim_start_matches([' ', ',', ':']))
}
fn cut_end<'a>(t: &'a str, l: &[&str]) -> Option<&'a str> {
    let t = t.trim_end_matches(['.', '!', ',']);
    l.iter().find(|p| t.len() > p.len() && t.get(t.len() - p.len()..).is_some_and(|x| x.eq_ignore_ascii_case(p)) && t[..t.len() - p.len()].ends_with([' ', ',', '.'])).map(|p| t[..t.len() - p.len()].trim_end_matches([' ', ',']))
}

/// "… in Notepad", "… in the Claude Code session", "… here": where, and the words without it.
fn place<'a>(t: &'a str, open: &[String]) -> (&'a str, Option<String>) {
    if let Some(r) = cut_end(t, &["in here", "over here", "right here", "here", "in there", "in this window", "in this app", "in this page", "on this page", "in the text box", "in this box", "in the box", "where my cursor is", "at the cursor", "in it", "on it"]) {
        // "type I'm almost here": that "here" is yours
        let last = plain(r).rsplit(' ').next().unwrap_or_default().to_string();
        let bare = t.to_lowercase().trim_end_matches(['.', '!', ',']).len() <= r.len() + 6;
        if !bare || !["almost", "is", "are", "im", "am", "be", "was", "were", "get", "come", "came", "from", "not", "been", "still", "live", "work", "stay", "youre", "theyre", "hes", "shes", "its"].contains(&last.as_str()) {
            return (r, None);
        }
    }
    let low = t.to_lowercase();
    const FIXED: &[(&str, &str)] = &[
        ("chat box", CHAT), ("chat", CHAT), ("message box", CHAT), ("prompt box", CHAT), ("prompt", CHAT), ("input box", CHAT), ("chat window", CHAT), ("copilot chat", CHAT), ("copilot", CHAT), ("search box", SEARCH), ("search bar", SEARCH), ("search field", SEARCH),
        ("claude code session", "claude"), ("claude code chat", "claude"), ("claude code", "claude"), ("claude session", "claude"), ("claude chat", "claude"), ("claude", "claude"), ("claude code text box", "claude"), ("claude text box", "claude"), ("claude's text box", "claude"), ("claude code's text box", "claude"), ("claude code box", "claude"), ("claude's box", "claude"), ("claude box", "claude"), ("claude app", "claude"), ("claude window", "claude"), ("cloud code", "claude"), ("cloud code session", "claude"),
        ("notepad", "notepad"), ("vs code", "vs code"), ("visual studio code", "vs code"), ("the terminal", "terminal"), ("word", "word"), ("excel", "excel"), ("outlook", "outlook"), ("teams", "teams"), ("slack", "slack"),
        ("whatsapp", "whatsapp"), ("chrome", "chrome"), ("brave", "brave"), ("edge", "edge"), ("notion", "notion"), ("discord", "discord"), ("telegram", "telegram"),
    ];
    let more = open.iter().map(|a| (a.as_str(), a.as_str()));
    for (end, name) in FIXED.iter().copied().chain(more) {
        let low = low.trim_end_matches(['.', '!', ',']);
        for p in ["in ", "in the ", "in my ", "into ", "into the ", "on ", "on the ", "inside ", "to the "] {
            let tail = format!(" {p}{end}");
            // "type I work in Excel", "type see you in Teams": words, not a place
            let before = low.strip_suffix(&tail).and_then(|b| b.rsplit(' ').next()).unwrap_or_default();
            if ["work", "works", "working", "worked", "you", "me", "us", "meet", "meeting", "live", "is", "are", "was", "be"].contains(&before) {
                continue;
            }
            if low.ends_with(&tail) && low.len() == t.trim_end_matches(['.', '!', ',']).len() {
                return (t[..low.len() - tail.len()].trim_end_matches([' ', ',']), Some(name.into()));
            }
        }
    }
    (t, None)
}

/// Not an app but a box in the window in front.
const CHAT: &str = "the chat box";
const SEARCH: &str = "the search box";

/// The box you'd mean by "the text box", from your phone: you can't see where the cursor is.
const BOX: &str = "the text box";
/// In the window in front, not an app to bring up.
fn a_box(n: &str) -> bool {
    [CHAT, SEARCH, BOX].contains(&n)
}

/// How you say it should go off, too.
const SENDS: &[&str] = &["and send it", "and send", "and press enter", "and hit enter", "then press enter", "then hit enter", "then send it", "and enter", "and submit it", "and submit", "and send this", "and send the message"];

/// "Type yes and enter", "in the text box type yes", "type run the tests in Claude": a message from your
/// phone that is an order to type, whatever the words themselves say. None: something else, or typing
/// and then another job, which takes a plan.
pub fn typing_order(said: &str, open: &[String]) -> Option<Act> {
    let mut t = said.trim();
    while let Some(r) = cut(t, &["please", "can you", "could you", "ok", "okay", "hey", "buddy", "now", "just", "and", "then"]) {
        t = r;
    }
    const BOXES: &[&str] = &["text box", "textbox", "text field", "box", "input"];
    let named = |w: &str| -> Option<String> {
        let w = cut(w, &["the", "my", "this", "that"]).unwrap_or(w).trim_matches([',', ':', ' ']);
        if BOXES.iter().any(|b| w.eq_ignore_ascii_case(b)) {
            return Some(BOX.into());
        }
        let probe = format!("x in {w}");
        let (x, into) = place(&probe, open);
        into.filter(|_| x == "x")
    };
    // "in the text box type yes": where comes first
    let mut into = None;
    if let Some(r) = cut(t, &["in", "into", "on", "inside"]) {
        let at = r.to_ascii_lowercase().find(" type ").filter(|i| r[..*i].split_whitespace().count() <= 6)?;
        into = Some(named(&r[..at])?);
        t = &r[at + 1..];
    }
    let p = plain(t);
    if cut(t, &["type"]).is_none() && p != "type" || p.starts_with("type of ") || p.starts_with("type a blood") {
        return None;
    }
    // "type yes in the text box and enter", "type yes and enter in the text box"
    let (mut body, mut go) = (t.to_string(), false);
    for _ in 0..2 {
        if let Some(x) = cut_end(&body, SENDS).filter(|x| x.contains(' ')) {
            (body, go) = (x.to_string(), true);
        }
        let end = BOXES.iter().flat_map(|b| ["in the ", "in this ", "in ", "into the "].map(|p| format!("{p}{b}"))).find_map(|e| cut_end(&body, &[&e]).filter(|x| x.contains(' ')).map(str::to_string));
        if let Some(x) = end.filter(|_| into.is_none()) {
            (body, into) = (x, Some(BOX.into()));
        }
    }
    match writing(&body, open)? {
        Act::Write { mut text, into: own, mut send, lead } => {
            if let Some(x) = cut_end(&text, SENDS).map(str::to_string) {
                (text, send) = (x, true);
            }
            let into = own.or(into);
            // "type hello in Notepad and save it": two jobs (to Claude or a chat, it's all your words)
            let chat = into.as_deref().is_some_and(|n| n == "claude" || n == CHAT);
            let then = |t: &str| [" and ", " then "].iter().filter_map(|j| t.rfind(j).map(|i| i + j.len())).max().is_some_and(|i| {
                let w = plain(&t[i..]);
                w.split(' ').count() <= 5 && ["save", "close", "click", "press", "open", "minimize", "copy", "select", "delete"].contains(&w.split(' ').next().unwrap_or_default())
            });
            if !chat && then(&text) {
                return None;
            }
            Some(Act::Write { text, into, send: send || go, lead })
        }
        a @ Act::WriteWhat(_) => Some(a),
        _ => None,
    }
}

const WRITES: &[&str] = &["type in", "type out", "type down", "type", "write down", "write", "enter the text", "dictate", "put in"];

/// Does it begin like dictation? Then all that follows is the words, "and" and all.
pub fn dictation(t: &str) -> bool {
    cut(t.trim(), WRITES).is_some() || edit::lead(t).is_some() || matches!(plain(t).as_str(), "type" | "write" | "type something" | "type this")
}

fn writing(t: &str, open: &[String]) -> Option<Act> {
    let p = plain(t);
    if ["type", "write", "type something", "write something", "type something here", "type here", "type in here", "type this", "type this sentence", "write this", "write this down", "type it", "can you type", "type for me", "write here",
        "start typing", "start dictation", "start dictating", "take dictation", "start writing", "keep typing", "continue typing", "type what i say", "write what i say", "type everything i say", "type what im saying", "dictation", "dictate", "take a note"].contains(&p.as_str()) {
        return Some(Act::WriteWhat(Lead::On));
    }
    let (mut lead, mut r) = match edit::lead(t) {
        Some(x) => x,
        None => (Lead::On, cut(t, WRITES)?),
    };
    let mut into = None;
    // "type in Notepad: hello", "write in here hello"
    let was_in = lead == Lead::On && (t.to_lowercase().starts_with("type in ") || t.to_lowercase().starts_with("write in "));
    if was_in || cut(r, &["in", "into"]).is_some() {
        let rest = cut(r, &["in", "into"]).unwrap_or(r);
        for (name, key) in [("the claude code session", "claude"), ("claude code session", "claude"), ("the claude code", "claude"), ("claude code", "claude"), ("claude", "claude"), ("notepad", "notepad"), ("the notepad", "notepad"), ("vs code", "vs code"), ("word", "word"), ("here", "")] {
            if let Some(x) = cut(rest, &[name]) {
                into = (!key.is_empty()).then(|| key.to_string());
                r = x;
                break;
            }
        }
    }
    let mut send = false;
    if let Some(x) = cut_end(r, SENDS) {
        (r, send) = (x, true);
    }
    if into.is_none() {
        (r, into) = place(r, open);
    }
    if lead == Lead::On {
        (r, lead) = edit::trailing(r);
    }
    if let Some(x) = cut(r, &["this sentence", "the sentence", "this text", "the text", "the words", "the following", "the word", "this message", "the message", "this", "saying", "that says"]) {
        // "type this is broken": all of it is yours
        let next = plain(x).split(' ').next().unwrap_or_default().to_string();
        if r[..r.len() - x.len()].contains([':', ',']) || !["is", "isnt", "was", "one", "will", "wont", "has", "can", "cant", "should", "does", "doesnt", "works", "needs", "means", "time", "week", "month", "year", "morning", "evening", "would", "could", "looks", "file", "bug", "code", "function", "page", "must", "may", "might"].contains(&next.as_str()) {
            r = x.trim_start_matches(['-', ' ']);
        }
    }
    let r = r.trim().trim_matches(['"', '“', '”']);
    if r.is_empty() {
        return Some(Act::WriteWhat(lead));
    }
    // something to make up, not to take down: "write an email to John saying I'm late"
    let w = plain(t);
    let makes = ["email", "mail", "message", "poem", "letter", "paragraph", "reply", "story", "summary", "essay", "joke", "comment", "post", "tweet", "caption", "description", "function", "script", "sentence", "response", "prompt", "bio", "speech", "song"];
    if w.starts_with("write ") && !w.starts_with("write down") {
        let q: Vec<&str> = w.split(' ').skip(1).skip_while(|x| ["me", "up"].contains(x)).take(5).collect();
        if q.first().is_some_and(|x| ["a", "an", "some", "another", "two", "three"].contains(x)) && q.iter().any(|x| makes.contains(x)) {
            return Some(Act::Compose { ask: r.to_string(), into });
        }
    }
    if edit::anything(r) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + std::process::id() as usize;
        return Some(Act::Write { text: edit::made_up(n).into(), into, send, lead });
    }
    Some(Act::Write { text: edit::spoken(r), into, send, lead })
}

const NTH: &[(&str, usize)] = &[("first", 1), ("1st", 1), ("top", 1), ("second", 2), ("2nd", 2), ("third", 3), ("3rd", 3), ("fourth", 4), ("4th", 4), ("fifth", 5), ("5th", 5), ("sixth", 6), ("seventh", 7), ("eighth", 8)];
fn nth(p: &str) -> Option<usize> {
    let w: Vec<&str> = p.split(' ').collect();
    // "the first one", "the second video", "the third": not "First Love"
    let thing = |x: Option<&&str>| x.is_none_or(|x| ["one", "video", "videos", "clip", "short", "result", "link", "website", "page", "on", "please", "in", "from"].contains(x));
    NTH.iter().find(|(n, _)| w.iter().position(|x| x == n).is_some_and(|i| thing(w.get(i + 1)))).map(|x| x.1).or_else(|| {
        let i = w.iter().rposition(|x| ["number", "video", "result", "link"].contains(x))?;
        ["one", "two", "three", "four", "five", "six", "seven", "eight"].iter().position(|n| w.get(i + 1) == Some(n)).map(|n| n + 1).or_else(|| w.get(i + 1)?.parse().ok().filter(|n| (1..=20).contains(n)))
    })
}

/// What sends a message here: in mail, Enter is only a new line.
fn sends(f: &Front) -> &'static str {
    let t = f.title.to_lowercase();
    if ["olk", "outlook"].contains(&f.exe.as_str()) || (f.browser() && (t.contains("gmail") || t.contains("outlook") || t.contains("- mail"))) { "ctrl+enter" } else { "enter" }
}

const SENT: &str = "Sent.";

/// You said the key yourself, so Enter in a chat isn't asked about: that was the yes. What a button
/// or a dialog is about, you may not have seen. ("Send it" on a Send button is no surprise either.)
fn needs_yes(w: &careful::Why, say: &str) -> bool {
    match w {
        careful::Why::Dialog(..) => true,
        careful::Why::Button(b) => say != SENT || final_word(b),
        careful::Why::Sends | careful::Why::MaySend(_) | careful::Why::Unknown => false,
    }
}

fn keys(p: &str, f: &Front) -> Option<Act> {
    let k = |keys: &str, say| Some(Act::Keys { keys: keys.into(), say });
    match p {
        "send" | "send it" | "send this" | "send that" | "send the message" | "send message" | "send this message" | "send the email" | "send the mail" | "send this email" | "submit" | "submit it" | "submit this" => return k(sends(f), SENT),
        "press enter" | "hit enter" | "click enter" | "enter" | "press return" => return k("enter", "Done."),
        "new line" | "next line" | "go to the next line" | "go to next line" | "add a new line" | "start a new line" => return k("shift+enter", "New line."),
        "select all" | "select everything" | "select all of it" | "select all the text" => return k("ctrl+a", "All selected."),
        "copy" | "copy this text" | "copy this" | "copy that" | "copy it" | "copy the selection" | "copy the selected text" => return k("ctrl+c", "Copied."),
        "copy everything" | "copy all text" | "copy the text" | "copy all" | "copy all of it" | "copy all the text" => return k("ctrl+a ctrl+c", "Copied all of it."),
        "cut this" | "cut that" | "cut it" => return k("ctrl+x", "Cut."),
        "paste" | "paste it" | "paste this" | "paste that" | "paste here" | "paste it here" | "paste it in" | "paste that here" => return k("ctrl+v", "Pasted."),
        "save" | "save it" | "save this" | "save that" | "save the file" | "save this file" | "save the document" => return k("ctrl+s", "Saved."),
        "redo" | "redo that" | "redo it" => return k("ctrl+y", "Redone."),
        "undo typing" | "undo the typing" | "delete what you typed" | "remove what you typed" | "delete that text" => return k("ctrl+z", "Undone."),
        "delete that" | "delete it" | "remove that" | "clear that" | "undo" | "undo that" | "undo it" if typed_lately(f.hwnd) => return k("ctrl+z", "Undone."),
        "bold" | "bold this" | "make it bold" | "make this bold" | "make that bold" | "bold it" | "bold that" | "bold the text" => return k("ctrl+b", "Done."),
        "italic" | "make it italic" | "make this italic" | "italicize this" | "italicize it" => return k("ctrl+i", "Done."),
        "underline" | "underline this" | "underline it" | "make it underlined" | "underline that" => return k("ctrl+u", "Done."),
        "save as" | "save it as" | "save this as" | "save as a new file" => return k("ctrl+shift+s", "Where should it go? Pick a place."),
        "new file" | "create a new file" | "make a new file" | "open a new file" | "create a new document" | "new document" | "open a new document" if !f.browser() => return k("ctrl+n", "Here's a new one."),
        "print" | "print this" | "print it" | "print this page" | "print the page" | "print the document" => return k("ctrl+p", "Here's the print window."),
        "switch window" | "switch windows" | "switch apps" | "switch app" | "switch to the other window" | "go to the other window" | "switch to the last window" => return k("alt+tab", "Switched."),
        "backspace" | "press backspace" => return k("backspace", "Done."),
        "press escape" | "escape" | "hit escape" | "press esc" => return k("esc", "Done."),
        "press space" | "hit space" | "press the space bar" | "press spacebar" => return k("space", "Done."),
        "press tab" | "hit tab" | "press the tab key" => return k("tab", "Done."),
        _ => {}
    }
    if f.youtube() && f.hwnd != 0 {
        match p {
            "full screen" | "fullscreen" | "make it full screen" | "make this full screen" | "make it fullscreen" | "go full screen" | "full screen the video" | "make the video full screen" | "exit full screen" | "exit fullscreen" => return k("f", "Done."),
            "next video" | "play the next video" | "skip this video" | "play next video" => return k("shift+n", "Next video."),
            "skip ad" | "skip the ad" | "skip ads" | "skip this ad" | "skip the ads" | "skip the advertisement" => return Some(Act::Click("skip".into())),
            "skip forward" | "go forward" | "forward" | "skip ahead" | "go ahead ten seconds" => return k("l", "Skipped ahead."),
            "rewind" | "skip back" | "go back ten seconds" | "go back 10 seconds" => return k("j", "Went back a bit."),
            "mute the video" | "unmute the video" | "mute this video" => return k("m", "Done."),
            _ => {}
        }
    }
    // "press control s", "press alt f4"
    let spec = p.strip_prefix("press ").or(p.strip_prefix("hit "))?;
    let spec = spec.trim_start_matches("the ").trim_end_matches(" key");
    let parts: Vec<&str> = spec.split(' ').filter(|w| !["and", "plus"].contains(w)).collect();
    let good = |w: &&str| w.len() == 1 || ["ctrl", "control", "shift", "alt", "win", "windows", "enter", "escape", "esc", "tab", "space", "delete", "backspace", "up", "down", "left", "right", "home", "end", "pageup", "pagedown"].contains(w) || (w.starts_with('f') && w[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)));
    (!parts.is_empty() && parts.len() <= 4 && parts.iter().all(good) && (parts.len() > 1 || parts[0].len() > 1)).then(|| Act::Keys { keys: parts.join("+"), say: "Done." })
}

fn rewording(t: &str, open: &[String]) -> Option<Act> {
    let (r, into) = place(t, open);
    let whole = || reword::parse(t).map(|(how, on)| Act::Reword { how, on, into: None });
    reword::parse(r).map(|(how, on)| Act::Reword { how, on, into }).or_else(whole)
}
/// "Rephrase this" and the like: they wait in line for the model.
pub fn rewords(said: &str) -> bool {
    rewording(said.trim(), &[]).is_some()
}
/// …that only tell you something. While you dictate, "explain this" is more likely yours to type.
pub fn tells(said: &str) -> bool {
    matches!(rewording(said.trim(), &[]), Some(Act::Reword { how, .. }) if how.tells())
}

/// What to do about it, or None: not about the window in front.
pub fn parse(said: &str, f: &Front) -> Option<Act> {
    let t = said.trim();
    // (before typing: "write this in a better way")
    if let Some(a) = rewording(t, &f.open) {
        return Some(a);
    }
    if let Some(a) = writing(t, &f.open) {
        return Some(a);
    }
    let p = plain(t);
    if let Some(a) = keys(&p, f) {
        return Some(a);
    }
    // "clear all the text", "delete the last word in the Claude chat"
    let (r, into) = place(t, &f.open);
    if into.is_some() && ["paste", "paste it", "paste this", "paste that", "paste the text", "paste them", "paste everything"].contains(&plain(r).as_str()) {
        return Some(Act::Edit { what: Edit::Paste, into });
    }
    if let Some(what) = edit::parse(r).or_else(|| edit::parse(t)) {
        return Some(Act::Edit { what, into });
    }
    if ["which app is this", "what app is this", "which app am i in", "what app am i in", "what am i looking at", "where am i", "which window is this", "what window is this", "which screen am i in", "what screen is this", "which page is this", "what page is this", "what page am i on"].contains(&p.as_str()) {
        return Some(Act::Where);
    }
    // ---- videos: on YouTube, or said to be a video
    let verb = ["play", "start", "open", "click", "click on", "watch", "put on", "select"].iter().filter_map(|v| p.strip_prefix(v).and_then(|r| r.strip_prefix(' '))).min_by_key(|r| r.len());
    if let (Some(r), true) = (verb, f.browser()) {
        let w: Vec<&str> = r.split(' ').collect();
        let video = w.iter().any(|x| ["video", "videos", "clip", "short"].contains(x));
        let this = ["this", "that", "it", "this one", "that one", "this video", "that video", "the video", "this clip", "video", "this song", "this video please"].contains(&r);
        if f.youtube() || video {
            if this {
                return Some(Act::Video(Pick::This));
            }
            if let Some(n) = nth(r).filter(|_| w.len() <= 5) {
                return Some(Act::Video(Pick::Nth(n)));
            }
            for a in ["the video about ", "the video on ", "the video called ", "the video named ", "the video by ", "the video from ", "the one about ", "the one called ", "the one by ", "the one from ", "video about "] {
                if let Some(q) = r.strip_prefix(a) {
                    return Some(Act::Video(Pick::About(q.into())));
                }
            }
        }
        if let (Some(n), true) = (nth(r), w.iter().any(|x| ["result", "link", "one", "website", "page"].contains(x)) && w.len() <= 5) {
            return Some(Act::Result(n));
        }
    }
    // ---- click something by the words on it
    let c = cut(t, &["click on", "click", "tap on", "tap", "press on", "press", "hit", "select"])?;
    let c = cut(c, &["the", "that", "this"]).unwrap_or(c);
    let c = c.trim_end_matches(['.', '!', '?']);
    // "the message icon on reddit": where it is, when that's what's in front
    let c = [" on ", " in "].iter().filter_map(|x| c.rfind(x).map(|i| (i, x.len()))).max().filter(|(i, n)| {
        let at = plain(&c[i + n..]);
        let at = at.strip_prefix("the ").unwrap_or(&at);
        at.len() > 2 && (plain(&f.app).contains(at) || format!(" {} ", plain(&f.title)).contains(&format!(" {at} ")))
    }).map_or(c, |(i, _)| c[..i].trim());
    let bare = cut_end(c, &["button", "link", "tab", "icon", "option", "menu"]).unwrap_or(c).trim();
    (!bare.is_empty() && bare.split(' ').count() <= 7 && !["it", "this", "that", "here", "there"].contains(&plain(bare).as_str())).then(|| Act::Click(bare.to_string()))
}

/// Would it know this, whatever is in front? (for telling an order from talk)
pub fn claims(said: &str) -> bool {
    let t = said.trim();
    // "type of person", "write off": talk
    let p = plain(t);
    if ["type of", "type a blood", "write off", "select few", "press release"].iter().any(|x| p.starts_with(x)) {
        return false;
    }
    let yt = Front { exe: "chrome".into(), title: "YouTube".into(), ..Default::default() };
    parse(t, &yt).is_some()
}

/// "this", "here", "it": about what's in front, so it isn't for a planner that can't see it.
pub fn points(said: &str) -> bool {
    let p = plain(said);
    let w: Vec<&str> = p.split(' ').collect();
    ["this", "here", "screen", "page", "window", "selected", "above", "below"].iter().any(|x| w.contains(x))
}

// ------------------------------------------------------------------ doing it

pub enum Did {
    Done(String),
    Cant(String),
    /// what should I type?
    What(Lead),
    /// this one first: it can't be taken back
    Sure(String, Act),
}

/// When he last typed, and in which window: "undo that" means there.
static TYPED: crate::sync::Mutex<Option<Typed>> = crate::sync::Mutex::new(None);
#[derive(Clone, Default)]
struct Typed {
    at: Option<Instant>,
    hwnd: isize,
    /// all he's typed there, the cursor right after it
    text: String,
    /// …and before the last thing he did
    before: String,
    /// how you ended it: "." or "?"
    mark: Option<char>,
    /// you're dictating: what you say next goes there too
    on: bool,
    /// in Claude Code's box, not in a file in the same window
    claude: bool,
}
fn typed(h: isize) -> Option<Typed> {
    TYPED.lock().unwrap().clone().filter(|t| t.hwnd == h && t.at.is_some_and(|a| a.elapsed() < Duration::from_secs(600)) && (!EDITORS.contains(&exe_of(h).as_str()) || t.claude == ui::focus_is("Message input")))
}
fn typed_lately(h: isize) -> bool {
    typed(h).is_some_and(|t| t.at.is_some_and(|a| a.elapsed() < Duration::from_secs(120)))
}
fn now_typed(h: isize, text: String, mark: Option<char>, on: bool) {
    let claude = ui::focus_is("Message input");
    let mut t = TYPED.lock().unwrap();
    let before = t.take().filter(|t| t.hwnd == h).map(|t| t.text).unwrap_or_default();
    *t = Some(Typed { at: Some(Instant::now()), hwnd: h, text, before, mark, on, claude });
}
/// How you ended what you just said (the recogniser hears it): for what comes after it.
static MARK: crate::sync::Mutex<Option<char>> = crate::sync::Mutex::new(None);
pub fn heard_mark(c: Option<char>) {
    *MARK.lock().unwrap() = c;
}

/// You're dictating into this window: you had him type there a moment ago, and the cursor is still
/// in a text box. What you say next goes there too, without "type" in front of it.
pub fn dictating() -> bool {
    let h = crate::win::foreground_hwnd();
    typed_lately(h) && typed(h).is_some_and(|t| t.on) && !control::remote_in_front()
}
/// "Stop typing", or he's gone.
pub fn dictated() {
    if let Some(t) = TYPED.lock().unwrap().as_mut() {
        t.on = false;
    }
}
/// The next thing you dictate, as you said it.
pub fn go_on(said: &str) -> Act {
    let t = cut(said.trim(), &["and also add", "also add", "and add", "add", "and also type", "also type", "and type", "also write", "and write", "append"]).unwrap_or(said.trim());
    Act::Write { text: edit::spoken(t), into: None, send: false, lead: Lead::On }
}

/// The open window you named, in front; opened if there's none.
fn bring(name: &str) -> Result<isize, String> {
    let names: &[&str] = match name {
        "claude" => &["claude", "code", "code - insiders", "vscodium", "cursor", "windsurf"],
        "vs code" => &["code", "code - insiders", "vscodium", "cursor", "windsurf"],
        "terminal" => &["windowsterminal", "wt", "powershell", "cmd"],
        "word" => &["winword"],
        "edge" => &["msedge"],
        "teams" => &["ms-teams", "teams"],
        "outlook" => &["olk", "outlook"],
        _ => &[],
    };
    let one = [name];
    let names = if names.is_empty() { &one[..] } else { names };
    let ws: Vec<_> = control::app_windows().into_iter().filter(|w| !w.remote).collect();
    let exe = |w: &control::AppWin| w.exe.to_lowercase().trim_end_matches(".exe").to_string();
    // the one in front wins when it fits
    let fg = crate::win::foreground_hwnd();
    let hit = ws.iter().find(|w| w.hwnd == fg && names.contains(&exe(w).as_str())).or_else(|| names.iter().find_map(|n| ws.iter().find(|w| exe(w) == *n || plain(&w.app) == plain(n))));
    if let Some(w) = hit {
        if w.hwnd != fg {
            control::focus(w.hwnd);
            std::thread::sleep(Duration::from_millis(400));
        }
        return if crate::win::foreground_hwnd() == w.hwnd { Ok(w.hwnd) } else { Err(format!("{} wouldn't come to the front.", w.app)) };
    }
    if name == "claude" {
        return Err("I can't see Claude Code open.".into());
    }
    let Some((label, target)) = super::agent::resolve_open(name) else { return Err(format!("I can't find {name} on this PC.")) };
    let before: Vec<isize> = ws.iter().map(|w| w.hwnd).collect();
    if !crate::win::shell_open(&target) {
        return Err(format!("{label} didn't open."));
    }
    arrived(&before, &label).ok_or(format!("{label} didn't come up in time."))
}

/// Wait for what was just opened to be up and in front, ready for keys.
pub fn arrived(before: &[isize], _label: &str) -> Option<isize> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(7) {
        std::thread::sleep(Duration::from_millis(200));
        if let Some(w) = control::app_windows().into_iter().find(|w| !before.contains(&w.hwnd) && !w.remote && !w.exe.to_lowercase().starts_with("deskbud")) {
            std::thread::sleep(Duration::from_millis(500));
            if crate::win::foreground_hwnd() != w.hwnd {
                control::focus(w.hwnd);
                std::thread::sleep(Duration::from_millis(400));
            }
            return (crate::win::foreground_hwnd() == w.hwnd).then_some(w.hwnd);
        }
    }
    None
}

/// Where in the window the words go.
#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Cursor,
    Claude,
    Chat,
    Search,
    /// the message box beside your code, else where the cursor is
    Box,
}

/// Put words where the cursor is. `claude`: in Claude Code's own box, wherever the cursor was.
fn write(h: isize, words: &str, send: bool, spot: Spot, lead: Lead) -> Did {
    if let Err(e) = enter(h, spot) {
        return Did::Cant(e);
    }
    // it goes after what he typed there before, with a space or a full stop between them
    let (was, sure) = there_now(h);
    let mark = MARK.lock().unwrap().take();
    let exe = exe_of(h);
    let line = ui::TERMINALS.contains(&exe.as_str()) || exe == "excel" || spot == Spot::Search;
    let all = match typed(h) {
        Some(t) if !was.is_empty() => edit::join(&was, if line { None } else { t.mark }, words, lead),
        _ if sure && was.is_empty() => words.to_string(),
        // there's something there already that he didn't type, and the cursor may be anywhere in it
        _ if lead == Lead::On || lead == Lead::Sentence => words.to_string(),
        _ => edit::join("x", None, words, lead),
    };
    if let Err(e) = ui::words(&all) {
        return Did::Cant(if e.contains("password") { "That's a password box, and I never type there.".into() } else { e });
    }
    now_typed(h, if typed(h).is_some() { format!("{was}{}", all.replace("\r\n", "\n")) } else { all.replace("\r\n", "\n") }, mark, !send && spot != Spot::Search);
    std::thread::sleep(Duration::from_millis(150));
    // what the box shows now (some apps don't say: then it's taken as typed)
    let wrong = exe != "excel" && !ui::TERMINALS.contains(&exe.as_str()) && ui::focused_value().is_some_and(|v| !flat(&v).contains(&flat(words)) && v.chars().count() < 4000);
    if wrong {
        return Did::Cant(if send { "I typed it, but the box doesn't show it right, so I didn't send it. Have a look?" } else { "I typed it, but the box doesn't show it the way you said it. Have a look?" }.into());
    }
    if send {
        // still there: a message never goes out from another window
        if crate::win::foreground_hwnd() != h {
            return Did::Cant("I typed it, but the window changed, so I didn't send it.".into());
        }
        let f = control::app_windows().into_iter().find(|w| w.hwnd == h).map(|w| Front { exe: exe.clone(), title: w.title, ..Default::default() }).unwrap_or_default();
        ui::keys(sends(&f));
        *TYPED.lock().unwrap() = None;
        return Did::Done("Typed and sent.".into());
    }
    Did::Done("Typed it.".into())
}

/// Bring this window up, for another part of the phone assistant.
pub(super) fn to_front(h: isize) -> Result<(), String> {
    in_front(h).map_err(|e| format!("{e} Nothing was sent."))
}
/// Words sent in the Claude app's message box, all or nothing: only into an empty box, and Enter only
/// while `still` says it's the same session. An error says what happened to them.
pub(super) fn send_in_claude(h: isize, words: &str, still: &dyn Fn() -> bool) -> Result<(), String> {
    // two sessions side by side: which box is whose can't be told
    if ui::boxes_named(h, "Prompt") > 1 {
        return Err("The Claude app shows more than one session side by side, so I can't tell which box is the right one. Nothing was sent.".into());
    }
    enter(h, Spot::Claude).map_err(|e| format!("{e} Nothing was sent."))?;
    if ui::focused_value().is_some_and(|v| !v.trim().is_empty()) {
        return Err("There's something in that session's message box already, so I left it alone. Nothing was sent.".into());
    }
    if !still() {
        return Err("The Claude app went to another session just now. Nothing was sent.".into());
    }
    // (a last word like @name or /name opens a list, and Enter would pick from it: a space closes it)
    let last = words.split_whitespace().last().unwrap_or_default();
    let all = if last.starts_with(['@', '/']) { format!("{words} ") } else { words.to_string() };
    ui::words(&all).map_err(|e| format!("I couldn't type it: {e}"))?;
    std::thread::sleep(Duration::from_millis(250));
    let shows = |v: String| if flat(words).is_empty() { v.contains(words.trim()) } else { flat(&v).contains(&flat(words)) };
    if !ui::focused_value().is_some_and(shows) {
        return Err("I typed it, but the box doesn't show it right, so I didn't send it. It's still in the box.".into());
    }
    if crate::win::foreground_hwnd() != h || !still() {
        return Err("I typed it, but the window changed, so I didn't send it. It's still in the box.".into());
    }
    ui::keys("enter");
    *TYPED.lock().unwrap() = None;
    // it's gone from the box once it's sent
    for _ in 0..12 {
        if ui::focused_value().is_none_or(|v| v.trim().is_empty()) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err("I typed it and pressed Enter, but it's still in the box, so it may not have gone. Have a look?".into())
}

fn flat(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

/// What's in the box up to the cursor, as far as can be told: what it says it holds when that ends
/// with what he typed, else what he typed. true: the box said so itself.
fn there_now(h: isize) -> (String, bool) {
    let mine = typed(h).map(|t| t.text);
    // an editor's box holds only the line or two it's on, or "not accessible"
    let editor = EDITORS.contains(&exe_of(h).as_str()) && !ui::focus_is("Message input");
    let v = ui::focused_value().filter(|_| !editor).map(|v| v.replace("\r\n", "\n").replace('\r', "\n"));
    match (v, mine) {
        // (some boxes say there's one more line at the end than you see)
        (Some(v), Some(m)) if flat(&v).ends_with(&flat(&m)) => (if m.ends_with('\n') { v } else { v.trim_end_matches('\n').to_string() }, true),
        (Some(v), Some(m)) if !flat(&m).is_empty() && flat(&v).contains(&flat(&m)) => (m, false),
        // sent, cleared or changed by you since
        (Some(v), _) => (v.trim_end_matches('\n').to_string(), true),
        (None, Some(m)) => (m, false),
        (None, None) => (String::new(), false),
    }
}
const EDITORS: &[&str] = &["code", "code - insiders", "vscodium", "cursor", "windsurf"];

/// Change what's there: nothing here is for good, Ctrl+Z brings it back.
fn change(h: isize, what: &Edit, spot: Spot, sure: bool, title: &str) -> Did {
    if let Err(e) = enter(h, spot) {
        return Did::Cant(e);
    }
    let exe = exe_of(h);
    let terminal = ui::TERMINALS.contains(&exe.as_str());
    if exe == "excel" {
        return Did::Cant("I only do that in text, not in a sheet.".into());
    }
    let (was, all) = there_now(h);
    let undo = " Say “undo” to bring it back.";
    let back = |n: usize| was.chars().take(was.chars().count().saturating_sub(n)).collect::<String>();
    // what he counts from is the end of the text: that's where the cursor has to be
    let end = || if all && !terminal { ui::press("ctrl+end") } else { true };
    let gone = "That window wouldn't take the keys.";
    let ok = match what {
        Edit::Go(end) => return if ui::press(if *end { "ctrl+end" } else { "ctrl+home" }) { Did::Done("Done.".into()) } else { Did::Cant(gone.into()) },
        Edit::Clear if terminal => ui::press("esc"),
        Edit::Clear => {
            // a whole file of yours, not a box he typed in: you get to see which one
            if EDITORS.contains(&exe.as_str()) && !ui::focus_is("Message input") && !sure && typed(h).is_none() {
                return Did::Sure(format!("Clear all of “{}”?", title.split(" - ").next().unwrap_or(title).trim_start_matches(['●', ' '])), Act::Edit { what: what.clone(), into: None });
            }
            if all && was.trim().is_empty() {
                return Did::Done("It's empty already.".into());
            }
            let ok = ui::press("ctrl+a") && ui::press("backspace");
            std::thread::sleep(Duration::from_millis(120));
            if ok && all && was.chars().count() > 3 && ui::focused_value().is_some_and(|v| flat(&v) == flat(&was)) {
                return Did::Cant("I tried, but the text is still there.".into());
            }
            if ok {
                now_typed(h, String::new(), None, true);
                return Did::Done(format!("Cleared.{undo}"));
            }
            false
        }
        Edit::Selected => ui::press("backspace"),
        Edit::Paste => {
            let ok = ui::press("ctrl+v");
            if ok {
                *TYPED.lock().unwrap() = None;
                return Did::Done("Pasted.".into());
            }
            false
        }
        Edit::Replace(old, new) => {
            let Some((n, put)) = edit::swap(&was, old, new) else { return Did::Cant(format!("I can't find “{old}” in what's there.")) };
            if n > 1500 {
                return Did::Cant("That's too far back for me to change.".into());
            }
            let ok = end() && ui::select_back(h, n) && ui::words(&put).is_ok();
            if ok {
                now_typed(h, back(n) + &put, None, typed(h).is_some_and(|t| t.on));
                return Did::Done(format!("Changed “{old}” to “{new}”."));
            }
            false
        }
        Edit::Drop(u, n) | Edit::Select(u, n) => {
            let drop = matches!(what, Edit::Drop(..));
            let (ok, left) = if was.is_empty() {
                // it won't say what's there: the keys every text box has
                let ok = match u {
                    _ if all => return Did::Done("There's nothing there.".into()),
                    Unit::Char => (0..*n).all(|_| ui::press("shift+left")),
                    Unit::Word => (0..*n).all(|_| ui::press("ctrl+shift+left")),
                    Unit::Line if *n == 1 => ui::press("end") && ui::press("shift+home"),
                    _ => return Did::Cant("I can't see the text there, so I can't tell where that starts.".into()),
                };
                (ok, String::new())
            } else {
                let k = edit::tail(&was, *u, *n);
                if k > 1500 {
                    return Did::Cant("That's too much for me to take out at once.".into());
                }
                (end() && ui::select_back(h, k), back(k))
            };
            if ok && !drop {
                return Did::Done("Selected.".into());
            }
            let ok = ok && ui::press("backspace");
            if ok {
                now_typed(h, left, None, typed(h).is_some_and(|t| t.on));
            }
            ok
        }
    };
    if ok { Did::Done(format!("Done.{undo}")) } else { Did::Cant(gone.into()) }
}

/// Nothing is selected, and there's only guessing what "explain this" is about: for the model that
/// can look at the screen.
pub const NONE_SELECTED: &str = "Select the text first, then ask me again.";

/// "Rephrase this": what's selected, else what he typed for you, else all that's in the box. The
/// model rewrites it, and it goes in its place. Ctrl+Z brings yours back.
fn reword(h: isize, how: &How, on: &On, spot: Spot) -> Did {
    let Some(app) = super::voice::app() else { return Did::Cant("I'm not ready yet.".into()) };
    if let Err(e) = if spot == Spot::Cursor { in_front(h) } else { enter(h, spot) } {
        return Did::Cant(e);
    }
    let exe = exe_of(h);
    let terminal = ui::TERMINALS.contains(&exe.as_str());
    if exe == "excel" && !how.tells() {
        return Did::Cant("I only do that in text, not in a sheet.".into());
    }
    let mut text = if *on == On::All { String::new() } else { textfx::selected(app) };
    let yours = !text.trim().is_empty();
    // what's in front of the part he took himself
    let mut before = String::new();
    // (nothing stays selected by him: the next thing you dictate would go over it)
    let let_go = || {
        if !yours && crate::win::foreground_hwnd() == h {
            ui::press("right");
        }
    };
    if !yours {
        if how.tells() || terminal {
            return Did::Cant(NONE_SELECTED.into());
        }
        if let Err(e) = enter(h, spot) {
            return Did::Cant(e);
        }
        let (was, all) = there_now(h);
        let len = was.chars().count();
        // how much of the end it is; None: all of it
        let part = match on {
            On::Last(u, n) if !was.trim().is_empty() => Some(edit::tail(&was, *u, *n)),
            On::Last(..) => return Did::Cant("I can't see the text there. Select the part you mean and ask me again.".into()),
            On::All => None,
            On::This => typed(h).map(|t| t.text).filter(|m| !flat(m).is_empty() && flat(&was).ends_with(&flat(m)) && !(all && flat(&was) == flat(m))).map(|m| m.chars().count().min(len)),
        };
        match part {
            Some(n) => {
                let end: String = was.chars().skip(len - n).collect();
                let want = end.trim_start();
                let n = want.chars().count();
                if n > 1500 {
                    return Did::Cant("That's too much for me to take at once. Select the part you mean.".into());
                }
                before = was.chars().take(len - n).collect();
                if !((!all || ui::press("ctrl+end")) && ui::select_back(h, n)) {
                    return Did::Cant("That window wouldn't take the keys.".into());
                }
                text = textfx::selected(app);
                if flat(&text) != flat(want) {
                    let_go();
                    return Did::Cant("I couldn't get hold of just that part. Select it and ask me again.".into());
                }
            }
            None => {
                // never a whole file of yours
                if EDITORS.contains(&exe.as_str()) && !ui::focus_is("Message input") {
                    return Did::Cant("Select the text first. In an editor I won't take the whole file.".into());
                }
                if !ui::press("ctrl+a") {
                    return Did::Cant("That window wouldn't take the keys.".into());
                }
                std::thread::sleep(Duration::from_millis(80));
                text = textfx::selected(app);
                if text.trim().is_empty() {
                    let_go();
                    return Did::Cant("There's no text there yet.".into());
                }
            }
        }
    }
    // text on a web page or in a terminal can be selected, not changed
    let fixed = !how.tells() && yours && (terminal || !ui::typing_spot() && { std::thread::sleep(Duration::from_millis(350)); !ui::typing_spot() });
    super::voice::step(how.doing());
    let new = match textfx::reword(app, how, &text) {
        Ok(t) => t,
        Err(e) => {
            let_go();
            return Did::Cant(e);
        }
    };
    // ("stop", or another way of saying it, came meanwhile)
    if super::voice::called_off() {
        let_go();
        return Did::Cant("OK, I left it.".into());
    }
    if how.tells() {
        return Did::Done(new);
    }
    if new.split_whitespace().eq(text.split_whitespace()) {
        let_go();
        return Did::Done("That's fine as it is, so I left it.".into());
    }
    if fixed {
        textfx::to_clipboard(app, &new);
        return Did::Cant("I can't change text there, so the new version is on your clipboard.".into());
    }
    if !textfx::swap_selection(app, h, &text, &new, how) {
        return Did::Cant("Something changed there while I worked, so the new version is on your clipboard.".into());
    }
    now_typed(h, before + &new.replace("\r\n", "\n"), None, typed(h).is_some_and(|t| t.on));
    Did::Done(format!("{} Say “undo” to get yours back.", how.done()))
}

/// The window in front, and no remote desktop.
fn in_front(h: isize) -> Result<(), String> {
    if control::remote_in_front() || doer::is_remote_win(h) {
        return Err("That's a remote desktop, and I never type there.".into());
    }
    if crate::win::foreground_hwnd() != h {
        control::focus(h);
        std::thread::sleep(Duration::from_millis(350));
        if crate::win::foreground_hwnd() != h {
            return Err("That window wouldn't come to the front, so I left it.".into());
        }
    }
    Ok(())
}

/// The window in front, and the cursor in the right box of it.
fn enter(h: isize, spot: Spot) -> Result<(), String> {
    in_front(h)?;
    let there = match spot {
        Spot::Claude => claude_box(h),
        Spot::Chat => ui::focus_kind(h, false),
        Spot::Search => ui::focus_kind(h, true),
        Spot::Box => code_editor(h) && ui::focus_kind(h, false) || ready_to_type(h),
        Spot::Cursor => true,
    };
    if !there {
        return Err(format!("I can't find {}. Click in it once and ask me again.", match spot { Spot::Claude => "Claude's message box", Spot::Search => "a search box here", Spot::Box => "a text box here", _ => "a message box here" }));
    }
    if spot == Spot::Cursor && !ready_to_type(h) {
        return Err("Your cursor isn't in a text box. Click where you want it and ask me again.".into());
    }
    Ok(())
}

fn title_of(h: isize) -> Option<String> {
    control::app_windows().into_iter().find(|w| w.hwnd == h).map(|w| w.title)
}
/// The window's title says there's something in it that isn't saved.
fn unsaved(h: isize) -> bool {
    title_of(h).is_some_and(|t| t.starts_with(['*', '●']))
}

pub fn is_browser(h: isize) -> bool {
    BROWSERS.contains(&exe_of(h).as_str())
}
pub fn code_editor(h: isize) -> bool {
    EDITORS.contains(&exe_of(h).as_str())
}
fn exe_of(h: isize) -> String {
    control::app_windows().into_iter().find(|w| w.hwnd == h).map(|w| w.exe.to_lowercase().trim_end_matches(".exe").to_string()).unwrap_or_default()
}

/// Is the cursor somewhere that takes text? In Notepad or Word it's put there; on a web page it
/// isn't guessed: letters on a page with no box are its shortcuts.
fn ready_to_type(h: isize) -> bool {
    let exe = exe_of(h);
    // terminals and Excel's cells take typing without saying so
    if ui::on_a_button().is_none() && (ui::TERMINALS.contains(&exe.as_str()) || exe == "excel") {
        return true;
    }
    if ui::typing_spot() {
        return true;
    }
    // an app made of web pages wakes up when it's first asked, and answers the second time
    std::thread::sleep(Duration::from_millis(350));
    // an editor's page, or the one place to write in a chat ("type hello" in ChatGPT, WhatsApp…)
    ui::typing_spot() || (["notepad", "winword", "wordpad", "notepad++", "soffice.bin", "soffice"].contains(&exe.as_str()) && ui::focus_main(h)) || ui::focus_kind(h, false)
}

/// For the step-by-step worker: type where the cursor is, in the window it's working in (you may
/// have gone on to another while it was thinking).
pub fn type_here(h: Option<isize>, words: &str) -> String {
    let Some(h) = h.or_else(|| front().map(|f| f.hwnd)) else { return "Not typed: there's no window in front.".into() };
    match write(h, words, false, Spot::Cursor, Lead::On) {
        Did::Done(_) => "Typed it where their cursor is.".into(),
        Did::Cant(t) => format!("Not typed: {t}"),
        _ => "Not typed.".into(),
    }
}

/// The cursor in Claude's message box: it has a name of its own, and in VS Code a command puts the
/// cursor there (its shortcut takes it out again when it's there already, the command doesn't).
fn claude_box(h: isize) -> bool {
    // the Claude app calls it "Prompt", and has no other box to mistake for it
    if exe_of(h) == "claude" {
        return ui::focus_kind(h, false);
    }
    if ui::focus_box(h, "Message input") {
        return true;
    }
    if !["code", "code - insiders", "vscodium", "cursor", "windsurf"].contains(&exe_of(h).as_str()) {
        return false;
    }
    // (a selection in your file would be added to the message: let go of it first)
    if ui::typing_spot() {
        ui::keys("right");
    }
    ui::keys("f1");
    std::thread::sleep(Duration::from_millis(300));
    // only into the command box: these words mustn't end up in your file
    if !ui::focus_named(&["command", "type"]) {
        ui::keys("esc");
        return false;
    }
    ui::keys("text:Claude Code: Focus Input");
    std::thread::sleep(Duration::from_millis(350));
    ui::keys("enter");
    ui::focus_box(h, "Message input")
}

pub(super) fn compose(ask: &str) -> Result<String, String> {
    if !super::aicfg::has(super::aicfg::Feature::Phone) {
        return Err("I need the AI model on this PC to write that. Turn on the phone assistant in Settings, AI.".into());
    }
    let body = serde_json::json!({
        "messages": [
            { "role": "system", "content": "You write exactly what is asked for, ready to be typed into the user's document or chat. Reply with only the text itself: no introduction, no quotes, no notes, no markdown, no placeholders in brackets. Keep it short unless asked otherwise." },
            { "role": "user", "content": format!("Write {ask}") },
        ],
        "temperature": 0.4, "max_tokens": 400, "chat_template_kwargs": { "enable_thinking": false },
    });
    let j = super::agent::brain::chat_slot(&body.to_string(), 2).map_err(|e| if e.contains("low on memory") || e.contains("GB free") { "The PC is almost out of memory, so I can't write that right now.".to_string() } else { "The model didn't answer.".into() })?;
    let t = j["choices"][0]["message"]["content"].as_str().unwrap_or_default().trim().to_string();
    if t.is_empty() { Err("I came up empty on that one.".into()) } else { Ok(t) }
}

thread_local! {
    /// The button you just said yes to: he doesn't ask about the same one twice.
    static AGREED: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}
pub fn agreed(name: &str) {
    AGREED.with(|a| *a.borrow_mut() = name.to_string());
}
/// What a button like this does can't be taken back.
pub fn is_final(name: &str) -> bool {
    final_word(name) || doer::commits(name)
}
/// Clicking these can't be taken back.
fn final_word(name: &str) -> bool {
    let n = name.to_lowercase();
    doer::costs(name) || ["delete", "remove", "uninstall", "erase", "format", "empty", "permanently", "reset", "discard", "don't save"].iter().any(|w| n.contains(w))
}

pub fn run(a: &Act, f: &Front, sure: bool) -> Did {
    super::agent::log(&format!("voice: in {}: {}", f.exe, match a {
        Act::Write { .. } => "type",
        Act::Compose { .. } => "write",
        Act::WriteWhat(_) => "type what?",
        Act::Edit { .. } => "edit",
        Act::Reword { .. } => "reword",
        Act::Keys { .. } => "keys",
        Act::Click(_) => "click",
        Act::Video(_) => "video",
        Act::Result(_) => "result",
        Act::Where => "where",
        Act::CloseTab => "close tab",
    }));
    if f.remote && !(matches!(a, Act::Where | Act::WriteWhat(_)) || matches!(a, Act::Write { into: Some(n), .. } | Act::Compose { into: Some(n), .. } | Act::Edit { into: Some(n), .. } | Act::Reword { into: Some(n), .. } if !a_box(n))) {
        return Did::Cant("That's a remote desktop, and I never touch those.".into());
    }
    let at = |into: &Option<String>| match into {
        Some(n) if n == CHAT => Ok((f.hwnd, Spot::Chat)),
        Some(n) if n == SEARCH => Ok((f.hwnd, Spot::Search)),
        Some(n) if n == BOX => Ok((f.hwnd, Spot::Box)),
        Some(n) => bring(n).map(|h| (h, if n == "claude" { Spot::Claude } else { Spot::Cursor })),
        None => Ok((f.hwnd, Spot::Cursor)),
    };
    match a {
        Act::WriteWhat(l) => Did::What(*l),
        // a message to whatever chat happens to be open there: you get to see which one first
        Act::Write { into: Some(n), send: true, text, .. } if !sure && n != "claude" && !a_box(n) && !f.exe.contains(n.as_str()) && !f.app.to_lowercase().contains(n.as_str()) => {
            Did::Sure(format!("Type “{}” in {n} and send it?", text.chars().take(80).collect::<String>()), a.clone())
        }
        Act::Write { text, into, send, lead } => match at(into) {
            Ok((h, spot)) => write(h, text, *send, spot, *lead),
            Err(e) => Did::Cant(e),
        },
        Act::Edit { what, into } => match at(into) {
            Ok((h, spot)) => change(h, what, spot, sure, if h == f.hwnd { &f.title } else { "that file" }),
            Err(e) => Did::Cant(e),
        },
        Act::Reword { how, on, into } => match at(into) {
            Ok((h, spot)) => reword(h, how, on, spot),
            Err(e) => Did::Cant(e),
        },
        Act::Compose { ask, into } => {
            let (h, claude) = match at(into) {
                Ok(x) => x,
                Err(e) => return Did::Cant(e),
            };
            match compose(ask) {
                Ok(t) => write(h, &t, false, claude, Lead::On),
                Err(e) => Did::Cant(e),
            }
        }
        Act::Keys { keys, say } => {
            if crate::win::foreground_hwnd() != f.hwnd && !control::focus(f.hwnd) {
                return Did::Cant("That window wouldn't come to the front.".into());
            }
            // YouTube's Shorts have their own "next"
            let was = if keys == "shift+n" { ui::url(f.hwnd) } else { None };
            // Shift+Enter runs the line in some editors, and a message box sends on a plain Enter
            let editor = || EDITORS.contains(&f.exe.as_str()) && !ui::focus_is("Message input");
            let keys = if was.as_ref().is_some_and(|u| u.contains("/shorts/")) { "down" } else if *say == "New line." && editor() { "enter" } else { keys.as_str() };
            for (i, k) in keys.split(' ').enumerate() {
                // Enter on the OK of "Delete this?"
                let why = if sure { None } else { careful::key(k, f.hwnd) };
                if let Some(w) = why.filter(|w| needs_yes(w, say)) {
                    let name = if k == "enter" { "Enter" } else { k };
                    return Did::Sure(w.question(name, &f.title), Act::Keys { keys: keys.split(' ').skip(i).collect::<Vec<_>>().join(" "), say });
                }
                let r = ui::keys(k);
                if !r.starts_with("Pressed") {
                    return Did::Cant(r);
                }
            }
            if was.is_some() {
                let t = Instant::now();
                while ui::url(f.hwnd) == was {
                    if t.elapsed() > Duration::from_millis(2500) {
                        return Did::Cant("YouTube didn't go to another one.".into());
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
            // it may ask something first ("save as Markdown or text?"), and then it isn't saved yet
            if *say == "Saved." && unsaved(f.hwnd) {
                std::thread::sleep(Duration::from_millis(700));
                if unsaved(f.hwnd) {
                    return Did::Cant("It's asking how or where to save it. Pick one and it's done.".into());
                }
            }
            // what he remembers of the text follows along
            if let Some(t) = typed(f.hwnd) {
                match *say {
                    "New line." => now_typed(f.hwnd, t.text + "\n", None, t.on),
                    "Undone." => now_typed(f.hwnd, t.before, None, t.on),
                    "Where should it go? Pick a place." | "All selected." | "Copied." | "Copied all of it." | "Saved." => {}
                    _ => *TYPED.lock().unwrap() = None,
                }
            }
            Did::Done(say.to_string())
        }
        Act::Click(name) => {
            if (final_word(name) || super::doer::costs(name) || super::doer::commits(name)) && !sure && AGREED.with(|a| plain(&a.borrow()) != plain(name)) {
                return Did::Sure(format!("Click “{name}”?"), a.clone());
            }
            click(f, name, sure)
        }
        Act::Video(p) => video(f, p),
        Act::Result(n) => match ui::page_links(f.hwnd, *n, &|u| leads_away(u, "")) {
            Ok(l) => {
                let mine = host(&ui::url(f.hwnd).unwrap_or_default());
                let mut seen: Vec<String> = Vec::new();
                let l: Vec<_> = l.into_iter().filter(|x| {
                    // a page's results lead away from it, each with a link or two to the same place
                    let to = goes_to(&x.1);
                    leads_away(&x.1, &mine) && x.0.len() > 8 && !seen.contains(&to) && { seen.push(to); true }
                }).collect();
                match l.get(n - 1) {
                    Some(x) => open_link(f.hwnd, x),
                    None => Did::Cant("I can't find that many results on this page.".into()),
                }
            }
            Err(e) => Did::Cant(e),
        },
        Act::Where => Did::Done(if f.browser() { format!("You're in {}, on “{}”.", f.app, page_title(&f.title)) } else if f.title.is_empty() || f.title == f.app { format!("You're in {}.", f.app) } else { format!("You're in {}: “{}”.", f.app, f.title.chars().take(70).collect::<String>()) }),
        Act::CloseTab => {
            if crate::win::foreground_hwnd() != f.hwnd {
                control::focus(f.hwnd);
                std::thread::sleep(Duration::from_millis(300));
            }
            if crate::win::foreground_hwnd() == f.hwnd && ui::keys("ctrl+w").starts_with("Pressed") {
                // with something unsaved in it, it asks first
                let still = unsaved(f.hwnd) && title_of(f.hwnd) == Some(f.title.clone());
                if still { Did::Cant("It's asking whether to save first.".into()) } else { Did::Done("Closed the tab.".into()) }
            } else { Did::Cant("I couldn't close that tab.".into()) }
        }
    }
}

/// "lofi hip hop - YouTube - Google Chrome" → "lofi hip hop - YouTube"
fn page_title(t: &str) -> String {
    let t = [" - Google Chrome", " - Brave", " - Microsoft\u{200b} Edge", " - Microsoft Edge", " — Mozilla Firefox", " - Opera", " - Vivaldi"].iter().find_map(|e| t.strip_suffix(e)).unwrap_or(t);
    t.chars().take(70).collect()
}

fn host(u: &str) -> String {
    u.split("://").last().unwrap_or(u).split(['/', '?']).next().unwrap_or_default().trim_start_matches("www.").to_lowercase()
}

/// Where a search engine's own redirect goes ("bing.com/ck/a?…&u=a1aHR0…"): its code for the
/// place is enough to tell two apart. Other links are what they are.
fn goes_to(u: &str) -> String {
    let coded = u.contains("bing.com/ck/") || u.contains("duckduckgo.com/l/?") || (u.contains("google.") && u.contains("/url?"));
    let key = coded.then(|| ["&u=", "?u=", "&uddg=", "?uddg=", "&url=", "?url=", "&q=", "?q="].iter().find_map(|p| u.split_once(p))).flatten().map(|x| x.1.split('&').next().unwrap_or_default());
    key.unwrap_or(u).split('#').next().unwrap_or_default().trim_end_matches('/').to_string()
}
/// A link to another site than this one and the search engines' own pages.
fn leads_away(u: &str, mine: &str) -> bool {
    let h = host(u);
    if h.is_empty() {
        return false;
    }
    if goes_to(u) != u.split('#').next().unwrap_or_default().trim_end_matches('/') {
        return true;
    }
    let google = h.split_once("google.").is_some_and(|(sub, _)| ["", "www.", "accounts.", "support.", "policies.", "maps.", "myaccount."].contains(&sub));
    h != mine && !google && !["bing.com", "duckduckgo.com", "search.brave.com", "ecosia.org", "startpage.com", "search.yahoo.com"].iter().any(|s| h == *s || h.ends_with(&format!(".{s}")))
}

/// He pressed it: did it do anything?
fn clicked(name: &str, c: Option<board::Change>) -> Did {
    Did::Done(if c == Some(board::Change::Nothing) { format!("I pressed “{name}”, but I can't see that anything changed.") } else { format!("Clicked {name}.") })
}

fn click(f: &Front, name: &str, sure: bool) -> Did {
    if crate::win::foreground_hwnd() != f.hwnd {
        control::focus(f.hwnd);
        std::thread::sleep(Duration::from_millis(300));
    }
    // "the textbox": nothing is called that, but there's only one place to type
    if ["textbox", "text box", "text field", "input", "input box", "input field", "message box", "chat box", "typing box", "box"].contains(&plain(name).as_str()) && ui::focus_main(f.hwnd) {
        return Did::Done("The cursor is in the text box.".into());
    }
    // a control with that name, else the words as they're written on the screen (twice: a browser
    // shows what's on its page only a moment after it's first asked)
    for again in [false, true] {
        if again {
            std::thread::sleep(Duration::from_millis(600));
        }
        if let Some(n) = ui::named(f.hwnd, name).or_else(|| ui::link(f.hwnd, name).ok().map(|l| l.1)) {
            let label = ui::mark_label(n).unwrap_or_default();
            if let Some(d) = (!sure).then(|| careful::agrees(&label, ui::mark_dialog(n))).flatten() {
                return Did::Sure(format!("Click “{label}”?{}", careful::says(&d)), Act::Click(name.into()));
            }
            let (r, c) = board::watch(f.hwnd, || ui::click_n(n));
            if r.starts_with("Clicked") {
                return clicked(name, c);
            }
        }
    }
    // …else the one whose name has those words in it, or that's behind a menu he knows
    if let Some((v, i, surely)) = board::find(f.hwnd, &f.exe, name) {
        let it = &v[i];
        let agreed = AGREED.with(|a| plain(&a.borrow()) == plain(&it.name));
        if !sure && !agreed && (!surely || final_word(&it.name) || doer::commits(&it.name)) {
            return Did::Sure(format!("Click “{}”?", it.name), Act::Click(it.name.clone()));
        }
        if let Some(d) = it.el.as_ref().filter(|_| !sure).and_then(|e| careful::agrees(&it.name, ui::dialog_of(it.kind, e))) {
            return Did::Sure(format!("Click “{}”?{}", it.name, careful::says(&d)), Act::Click(it.name.clone()));
        }
        return match board::press(f.hwnd, &f.exe, &v, it) {
            Ok(c) => clicked(&it.name, Some(c)),
            Err(e) => Did::Cant(e),
        };
    }
    match text::words(f.hwnd).and_then(|w| text::find(&w, name)) {
        Ok((x, y, seen)) => {
            if let Some(d) = (!sure).then(|| careful::agrees(&seen, ui::dialog_at(x, y))).flatten() {
                return Did::Sure(format!("Click “{seen}”?{}", careful::says(&d)), Act::Click(name.into()));
            }
            let (r, c) = board::watch(f.hwnd, || if ui::click_point(f.hwnd, x, y) { "Clicked".into() } else { String::new() });
            if r.is_empty() { Did::Cant(format!("I can see “{seen}”, but something covers it.")) } else { clicked(&seen, c) }
        }
        Err(e) if e.contains("places") => Did::Cant(format!("“{name}” is there more than once. Which one? Say a few more of the words on it.")),
        // nothing is called that: Deskbud Mind picks the control it's for ("make this a PDF" → Export),
        // and he always asks before pressing one you didn't name
        Err(_) => match (!sure).then(|| super::point::nearest(f, name)).flatten() {
            Some(label) => Did::Sure(format!("I can't see “{name}”. Click “{}”?", super::point::short(&label)), Act::Click(label)),
            None => Did::Cant(format!("I can't see “{name}” in {}.", f.app)),
        },
    }
}

/// Click a link found on the page; failing that, go to its address.
fn open_link(h: isize, x: &(String, String, usize)) -> Did {
    let short: String = x.0.chars().take(60).collect();
    let (r, c) = board::watch(h, || ui::click_n(x.2));
    if c == Some(board::Change::Nothing) { return clicked(&short, c); }
    if r.starts_with("Clicked") { Did::Done(format!("Opening “{short}”.")) } else if x.1.starts_with("http") && !ui::go(h, &x.1).starts_with("Not") { Did::Done(format!("Opening “{short}”.")) } else { Did::Cant("That one wouldn't open.".into()) }
}

fn video(f: &Front, p: &Pick) -> Did {
    let url = ui::url(f.hwnd).unwrap_or_default().to_lowercase();
    let watching = vid(&url).is_some();
    // (an open video is what "this" means, unless the mouse is on another)
    let under = if *p == Pick::This { ui::link_under_mouse(f.hwnd).and_then(|u| vid(&u)) } else { None };
    if watching && *p == Pick::This && under.as_ref().is_none_or(|u| url.contains(&u.to_lowercase())) {
        if crate::win::now_playing().is_some_and(|n| n.playing) {
            return Did::Done("It's playing already.".into());
        }
        // (k is YouTube's own key for play, and it's a switch)
        let k = f.youtube() && crate::win::foreground_hwnd() == f.hwnd && !ui::typing_spot() && ui::keys("k").starts_with("Pressed");
        return Did::Done(if k { "There you go.".into() } else { super::agent::play_or_pause("play") });
    }
    let enough = if let Pick::Nth(n) = p { *n } else { 1 };
    let links = match ui::page_links(f.hwnd, enough, &|u| vid(u).is_some()) {
        Ok(l) => l,
        Err(e) => return Did::Cant(e),
    };
    // a video's picture and its title are two links to the same place: keep the one with words
    let vids = videos(links, &url);
    if vids.is_empty() {
        // a page with its own player (a course, a news site): play what's on it
        return if *p == Pick::This && crate::win::now_playing().is_some_and(|n| !n.playing) { Did::Done(super::agent::play_or_pause("play")) } else { Did::Cant("I can't see a video on this page.".into()) };
    }
    let i = match p {
        Pick::Nth(n) => n - 1,
        Pick::This => under.and_then(|u| vids.iter().position(|v| vid(&v.1).as_deref() == Some(u.as_str()))).or_else(|| nearest(f.hwnd, &vids)).unwrap_or(0),
        Pick::About(q) => match best(q, &vids) {
            Some(i) => i,
            None => return Did::Cant(format!("I can't see a video about “{q}” on this page.")),
        },
    };
    match vids.get(i) {
        Some(v) => open_link(f.hwnd, v),
        None => Did::Cant(format!("I can only see {} videos on this page.", vids.len())),
    }
}

/// A YouTube video is open in this window. (In full screen there's no address to read: then it is.)
pub fn on_a_video(h: isize) -> bool {
    front().is_some_and(|f| f.hwnd == h && f.youtube()) && ui::url(h).is_none_or(|u| u.trim().is_empty() || vid(&u.to_lowercase()).is_some())
}
/// Which video an address is: "YTD5qIUjHZk". None: not a video (the Shorts page in the menu).
fn vid(u: &str) -> Option<String> {
    // (YouTube; Vimeo, Twitch, Dailymotion, TikTok, Netflix and the many that name it like them)
    let id = ["/watch?v=", "&v=", "?v=", "/shorts/", "vimeo.com/", "/videos/", "/video/", "/watch/", "/reel/"].iter().find_map(|p| u.split_once(p)).map(|x| x.1.split(['&', '?', '/', '#']).next().unwrap_or_default())?;
    (id.len() >= 6).then(|| id.to_string())
}
/// The videos among the links, as you'd count them: each once, not the one that's open, and not
/// the songs a mix shows under its own title.
fn videos(links: Vec<(String, String, usize)>, open: &str) -> Vec<(String, String, usize)> {
    let list = |u: &str| if u.contains("index=") { None } else { u.split_once("list=").map(|x| x.1.split('&').next().unwrap_or_default().to_string()) };
    let mut vids: Vec<(String, String, usize)> = Vec::new();
    for l in links {
        let Some(id) = vid(&l.1).filter(|i| !open.to_lowercase().contains(&i.to_lowercase())) else { continue };
        // its picture and its title are two links to the same place: keep the one with words
        if let Some(v) = vids.iter_mut().find(|v| vid(&v.1).as_ref() == Some(&id)) {
            if l.0.len() > v.0.len() {
                *v = l;
            }
        } else if list(&l.1).is_none_or(|x| !vids.iter().any(|v| list(&v.1).as_ref() == Some(&x))) {
            vids.push(l);
        }
    }
    vids
}
/// The video the mouse is next to: its picture doesn't always say that it's a link.
fn nearest(h: isize, vids: &[(String, String, usize)]) -> Option<usize> {
    let (x, y) = ui::mouse_in(h)?;
    let far = |r: (i32, i32, i32, i32)| ((r.0 - x).max(x - r.2).max(0) as i64).pow(2) + ((r.1 - y).max(y - r.3).max(0) as i64).pow(2);
    vids.iter().enumerate().filter_map(|(i, v)| ui::mark_rect(v.2).map(|r| (far(r), i))).min().filter(|d| d.0 < 350 * 350).map(|d| d.1)
}

/// The video whose title has the most of those words (at least half of them).
fn best(q: &str, vids: &[(String, String, usize)]) -> Option<usize> {
    let q = plain(q);
    let q: Vec<&str> = q.split(' ').filter(|w| w.len() > 2 && !["the", "and", "with", "from", "video"].contains(w)).collect();
    let score = |t: &str| {
        let t = plain(t);
        q.iter().filter(|w| t.contains(**w)).count()
    };
    let (i, n) = vids.iter().enumerate().map(|(i, v)| (i, score(&v.0))).rev().max_by_key(|x| x.1)?;
    (n > 0 && n * 2 >= q.len()).then_some(i)
}

/// For the step-by-step worker: what they're looking at, in words.
pub fn describe(f: &Front) -> String {
    let url = if f.browser() { ui::url(f.hwnd).map(|u| format!(", at {}", u.chars().take(120).collect::<String>())).unwrap_or_default() } else { String::new() };
    let others: Vec<String> = control::app_windows().into_iter().filter(|w| w.hwnd != f.hwnd && !w.remote && !w.exe.to_lowercase().starts_with("deskbud")).take(5).map(|w| w.app).collect();
    format!(
        "They asked this aloud and are AT the PC now, not on their phone.\nIn front: {} — “{}”{url}\nTheir cursor is in: {}\nAlso open: {}\n“This”, “here” and “it” mean the window in front: work in it, and don't open another one for something that's already open. To type where their cursor is, use type with “here > text”.",
        f.app,
        f.title.chars().take(120).collect::<String>(),
        ui::focus_words(),
        if others.is_empty() { "nothing".into() } else { others.join(", ") },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn on(exe: &str, title: &str) -> Front {
        Front { exe: exe.into(), title: title.into(), ..Default::default() }
    }
    fn w(text: &str, into: Option<&str>, send: bool) -> Option<Act> {
        Some(Act::Write { text: text.into(), into: into.map(str::to_string), send, lead: Lead::On })
    }

    #[test]
    fn typing() {
        let code = on("code", "voice.rs - Deskbud - Visual Studio Code");
        for (t, want) in [
            ("type hello world", w("hello world", None, false)),
            ("Type this sentence: the build is green", w("the build is green", None, false)),
            ("type hello and goodbye", w("hello and goodbye", None, false)),
            ("type fix the login bug in the Claude Code session", w("fix the login bug", Some("claude"), false)),
            ("Type run the tests in Claude Code and send it", w("run the tests", Some("claude"), true)),
            ("write milk and eggs in Notepad", w("milk and eggs", Some("notepad"), false)),
            ("type in Notepad hello there", w("hello there", Some("notepad"), false)),
            ("type hello here", w("hello", None, false)),
            ("type I'm almost here", w("I'm almost here", None, false)),
            ("type this is broken", w("this is broken", None, false)),
            ("type this: is it broken", w("is it broken", None, false)),
            ("type I work in Excel", w("I work in Excel", None, false)),
            ("type hello in the chat box", w("hello", Some(CHAT), false)),
            ("type summarize this page in Copilot chat and send it", w("summarize this page", Some(CHAT), true)),
            ("type cats in the search box", w("cats", Some(SEARCH), false)),
            ("type yes and press enter", w("yes", None, true)),
            ("write down call the bank", w("call the bank", None, false)),
            ("type", Some(Act::WriteWhat(Lead::On))),
            ("type something", Some(Act::WriteWhat(Lead::On))),
            ("go to the next line and type see you", Some(Act::Write { text: "see you".into(), into: None, send: false, lead: Lead::Line })),
            ("type see you in the next sentence", Some(Act::Write { text: "see you".into(), into: None, send: false, lead: Lead::Sentence })),
            ("clear all the text", Some(Act::Edit { what: Edit::Clear, into: None })),
            ("clear all the text in the chat box", Some(Act::Edit { what: Edit::Clear, into: Some(CHAT.into()) })),
            ("delete the last word in Notepad", Some(Act::Edit { what: Edit::Drop(Unit::Word, 1), into: Some("notepad".into()) })),
            ("write an email to John saying I'm late", Some(Act::Compose { ask: "an email to John saying I'm late".into(), into: None })),
            ("write a poem about rain in Notepad", Some(Act::Compose { ask: "a poem about rain".into(), into: Some("notepad".into()) })),
        ] {
            assert_eq!(parse(t, &code), want, "{t}");
        }
    }

    #[test]
    fn typing_from_the_phone() {
        let o = |t: &str| typing_order(t, &["figma".into()]);
        for (t, want) in [
            ("Type yes", w("yes", None, false)),
            ("type yes and enter", w("yes", None, true)),
            ("In the text box type yes and enter", w("yes", Some(BOX), true)),
            ("in the text box, type yes", w("yes", Some(BOX), false)),
            ("type yes in the text box and enter", w("yes", Some(BOX), true)),
            ("type yes and enter in the text box", w("yes", Some(BOX), true)),
            ("please type run the tests in claude", w("run the tests", Some("claude"), false)),
            ("In the Claude Code text box type fix it and open a PR and send it", w("fix it and open a PR", Some("claude"), true)),
            ("type make it blue in claude and press enter", w("make it blue", Some("claude"), true)),
            ("in figma type hello", w("hello", Some("figma"), false)),
            ("type see you now", w("see you now", None, false)),
            ("type is it done?", w("is it done?", None, false)),
            ("type", Some(Act::WriteWhat(Lead::On))),
            // another job after it, a place he doesn't know, or no order to type
            ("type hello in notepad and save it", None),
            ("type hello and open chrome", None),
            ("in the morning type hello", None),
            ("in downloads find the invoice", None),
            ("type of file I sent", None),
            ("what did you type", None),
            ("write a test for the login", None),
            ("ask claude to type the names", None),
            ("in größe type 5", None),
        ] {
            assert_eq!(o(t), want, "{t}");
        }
    }

    #[test]
    fn videos_and_results() {
        let yt = on("brave", "lofi - YouTube - Brave");
        let v = |p| Some(Act::Video(p));
        for (t, want) in [
            ("play this video", v(Pick::This)),
            ("play it", v(Pick::This)),
            ("play the first video", v(Pick::Nth(1))),
            ("Play the second one.", v(Pick::Nth(2))),
            ("open the third video", v(Pick::Nth(3))),
            ("play video number four", v(Pick::Nth(4))),
            ("play the video about jazz piano", v(Pick::About("jazz piano".into()))),
        ] {
            assert_eq!(parse(t, &yt), want, "{t}");
        }
        assert_eq!(parse("open the first result", &on("chrome", "cats - Google Search")), Some(Act::Result(1)));
        // a song by name is for the search, and Notepad has no videos
        assert_eq!(parse("play Believer", &yt), None);
        assert_eq!(parse("play First Love", &yt), None);
        assert_eq!(parse("play this video", &on("notepad", "Untitled")), None);
    }

    #[test]
    fn keys_and_clicks() {
        let f = on("chrome", "Inbox - Gmail");
        let key = |t: &str| match parse(t, &f) {
            Some(Act::Keys { keys, .. }) => keys,
            x => format!("{x:?}"),
        };
        assert_eq!(key("send it"), "ctrl+enter");
        assert_eq!(parse("send it", &on("slack", "general")), Some(Act::Keys { keys: "enter".into(), say: SENT }));
        // your own "press enter" or "send it" in a chat is never asked about; a dialog is
        use careful::Why;
        for say in ["Done.", SENT] {
            assert!(!needs_yes(&Why::MaySend("Message".into()), say) && !needs_yes(&Why::Sends, say) && !needs_yes(&Why::Unknown, say));
            assert!(needs_yes(&Why::Dialog("Delete it?".into(), "OK".into()), say) && needs_yes(&Why::Button("Delete".into()), say));
        }
        assert!(needs_yes(&Why::Button("Send".into()), "Done.") && !needs_yes(&Why::Button("Send".into()), SENT));
        assert_eq!(key("press control s"), "control+s");
        assert_eq!(key("save this"), "ctrl+s");
        assert_eq!(key("paste it here"), "ctrl+v");
        assert_eq!(key("press alt f4"), "alt+f4");
        assert_eq!(parse("click on the Compose button", &f), Some(Act::Click("Compose".into())));
        assert_eq!(parse("click sign in", &f), Some(Act::Click("sign in".into())));
        for t in ["open Chrome", "what's the weather", "turn the volume down", "close this tab", "search for cats", "play some jazz", "click here"] {
            assert_eq!(parse(t, &f), None, "{t}");
        }
        assert!(!claims("type of person who does that"));
    }

    /// Any app that's open, not only the ones he knows by name.
    #[test]
    fn types_into_any_open_app() {
        let f = Front { exe: "brave".into(), title: "x".into(), open: vec!["obsidian".into(), "libreoffice writer".into()], ..Default::default() };
        assert_eq!(parse("type buy milk in Obsidian", &f), w("buy milk", Some("obsidian"), false));
        assert_eq!(parse("type dear Ana in LibreOffice Writer", &f), w("dear Ana", Some("libreoffice writer"), false));
        assert_eq!(parse("type I believe in magic", &f), w("I believe in magic", None, false));
    }

    #[test]
    fn results_in_every_search_engine() {
        for u in ["https://www.proprofs.com/quiz", "https://www.bing.com/ck/a?!&&p=1&u=a1aHR0cHM6Ly9h&ntb=1", "https://play.google.com/store/apps", "https://docs.google.com/x"] {
            assert!(leads_away(u, "bing.com"), "{u}");
        }
        for u in ["https://www.bing.com/images/search?q=x", "https://www.google.co.in/search?q=x", "https://rewards.bing.com/a", "https://accounts.google.com/x", "https://duckduckgo.com/?q=x"] {
            assert!(!leads_away(u, "x.com"), "{u}");
        }
        assert_eq!(goes_to("https://www.bing.com/ck/a?p=1&u=a1aHR0&ntb=1"), goes_to("https://www.bing.com/ck/a?p=2&u=a1aHR0&ntb=1"));
    }

    /// As YouTube's own search page lists them (2026-12-16).
    #[test]
    fn counts_videos_as_you_would() {
        let l: Vec<(String, String, usize)> = [
            ("Shorts", "https://www.youtube.com/shorts/"),
            ("Mix", "https://www.youtube.com/watch?v=YTD5qIUjHZk&list=RDEM1&start_radio=1"),
            ("Mix - Lo Fi Hip Hop", "https://www.youtube.com/watch?v=YTD5qIUjHZk&list=RDEM1&start_radio=1"),
            ("a song in that mix", "https://www.youtube.com/watch?v=oX0TveGS5SU&list=RDEM1&start_radio=1"),
            ("Music For Lo Fi Gaming", "https://www.youtube.com/watch?v=YXldjL9Ll-k&list=RDYX&start_radio=1"),
        ].iter().enumerate().map(|(i, x)| (x.0.to_string(), x.1.to_string(), i)).collect();
        let v = videos(l.clone(), "youtube.com/results?search_query=lofi");
        assert_eq!(v.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Mix - Lo Fi Hip Hop", "Music For Lo Fi Gaming"]);
        assert_eq!(videos(l, "youtube.com/watch?v=ytd5qiujhzk")[0].0, "a song in that mix");
    }

    #[test]
    fn picks_the_right_video() {
        let v: Vec<(String, String, usize)> = ["Relaxing Jazz Piano 3 hours", "Rust in 100 seconds", "Jazz for work"].iter().map(|s| (s.to_string(), String::new(), 0)).collect();
        assert_eq!(best("jazz piano", &v), Some(0));
        assert_eq!(best("rust", &v), Some(1));
        assert_eq!(best("cooking pasta", &v), None);
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("dictation", |t| { let _ = dictation(t); }),
            ("nth", |t| { let _ = nth(t); }),
            ("rewords", |t| { let _ = rewords(t); }),
            ("tells", |t| { let _ = tells(t); }),
            ("claims", |t| { let _ = claims(t); }),
            ("points", |t| { let _ = points(t); }),
            ("flat", |t| { let _ = flat(t); }),
            ("is_final", |t| { let _ = is_final(t); }),
            ("final_word", |t| { let _ = final_word(t); }),
            ("page_title", |t| { let _ = page_title(t); }),
            ("host", |t| { let _ = host(t); }),
            ("goes_to", |t| { let _ = goes_to(t); }),
            ("vid", |t| { let _ = vid(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
