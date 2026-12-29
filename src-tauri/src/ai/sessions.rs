//! "/sessions" on your phone: your open Claude sessions as buttons. Tap one, write, and what you wrote
//! is sent in that session, in the Claude app on the PC.
//!
//! Only a *reply* to a message of ours that names a session is for that session; everything else you
//! send keeps meaning what it did. Those messages begin with `MARK`, so a reply to one from before a
//! restart is still known for what it is, and never taken for an order to the PC.
//!
//! Which sessions there are comes from Claude Code's own list (~/.claude/sessions, one small file per
//! session). That isn't a documented format: when it changes, he says he can't see any. Which one the
//! Claude app shows is read from its page address, which ends in the session's id: it's checked before
//! typing and again before Enter. (docs/AI.md)

use super::agent::{self, log};
use super::screen;
use crate::notify;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// In front of every button's data ("cs:<id>", "cs:r": look again).
pub const TAP: &str = "cs:";
/// What a message you can reply to begins with.
const MARK: &str = "💬 ";
const GONE: &str = "I've lost track of which session that was for, so I didn't send it. Send /sessions and pick it again.";
/// How many get a button.
const MOST: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// Claude Code's own id for it
    id: String,
    /// the Claude app's id for it ("local_…"); empty: it runs in a terminal or an editor
    host: String,
    name: String,
    project: String,
    state: State,
    seen: u64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Working,
    Idle,
    /// a permission or a question is open there
    Asks,
}

// ------------------------------------------------------------------ which there are

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".claude\sessions")
}

/// An id we'd put in a button and look for in an address: nothing but letters, digits, - and _.
fn id_ok(s: &str) -> bool {
    s.len() > 8 && s.len() <= 60 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// One session's file. None: not a session you talk to.
fn parse(v: &Value) -> Option<Session> {
    let s = |k: &str| v[k].as_str().unwrap_or_default().trim().to_string();
    if v["spare"] == true || v["kind"].as_str().is_some_and(|k| k != "interactive") || s("sessionId").is_empty() {
        return None;
    }
    let project = if s("cwd").is_empty() { String::new() } else { crate::cc::project_name(Path::new(&s("cwd"))) };
    let one = s("name").split_whitespace().collect::<Vec<_>>().join(" ");
    Some(Session {
        id: s("sessionId"),
        host: Some(s("hostSessionId")).filter(|h| id_ok(h) && s("entrypoint") == "claude-desktop").unwrap_or_default(),
        name: if !one.is_empty() { one } else if !project.is_empty() { project.clone() } else { "Untitled".into() },
        project,
        state: if v["waitingFor"].is_string() || s("status") == "waiting" { State::Asks } else if s("status") == "busy" { State::Working } else { State::Idle },
        seen: v["updatedAt"].as_u64().unwrap_or(0),
    })
}

/// All that run now, the last used first.
#[cfg(not(test))]
fn list() -> Vec<Session> {
    let mut l: Vec<Session> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        // (the .key files beside them are none of our business)
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| serde_json::from_slice::<Value>(&std::fs::read(p).ok()?).ok())
        // one that crashed leaves its file behind
        .filter(|v| v["pid"].as_u64().is_some_and(|p| ["claude", "node", "bun"].iter().any(|n| crate::win::process_name(p as u32).to_lowercase().starts_with(n))))
        .filter_map(|v| parse(&v))
        // (runs from the phone have their own answers)
        .filter(|s| !super::claude::ours(&s.id))
        .collect();
    tidy(&mut l);
    l
}
fn tidy(l: &mut Vec<Session>) {
    l.sort_by_key(|s| std::cmp::Reverse(s.seen));
    let mut had = std::collections::HashSet::new();
    l.retain(|s| had.insert(if s.host.is_empty() { s.id.clone() } else { s.host.clone() }));
}
/// A session of Claude Code's: (the Claude app's id for it, empty in a terminal or an editor; its name,
/// empty if it has none).
pub fn place(id: &str) -> Option<(String, String)> {
    place_in(&dir(), id)
}
fn place_in(dir: &Path, id: &str) -> Option<(String, String)> {
    if id.is_empty() {
        return None;
    }
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| serde_json::from_slice::<Value>(&std::fs::read(p).ok()?).ok())
        .filter(|v| v["sessionId"] == id)
        .filter_map(|v| Some((parse(&v)?, v["name"].as_str().is_some_and(|n| !n.trim().is_empty()), v["updatedAt"].as_u64())))
        // (one that crashed leaves its file behind)
        .max_by_key(|(_, _, at)| *at)
        .map(|(s, named, _)| (s.host, if named { clip(&s.name, 80) } else { String::new() }))
}
/// The address that opens this session in the Claude app. None: not an id of the app's.
pub fn link(host: &str) -> Option<String> {
    (host.starts_with("local_") && id_ok(host)).then(|| format!("claude://claude.ai/epitaxy/{host}"))
}
fn find(host: &str) -> Option<Session> {
    list().into_iter().find(|s| !s.host.is_empty() && s.host == host)
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n { s.chars().take(n - 1).collect::<String>() + "…" } else { s.into() }
}

/// The message with the buttons. Pure (unit-tested).
fn menu(all: &[Session]) -> (String, Value) {
    let (app, other): (Vec<_>, Vec<_>) = all.iter().partition(|s| !s.host.is_empty());
    let more = match other.len() {
        0 => String::new(),
        1 => "\n\n1 more runs in a terminal or an editor. I can't write to that one from here yet.".into(),
        n => format!("\n\n{n} more run in a terminal or an editor. I can't write to those from here yet."),
    };
    let again = json!([{ "text": "🔄 Refresh", "callback_data": format!("{TAP}r") }]);
    if app.is_empty() {
        return (format!("I can't see any Claude session running in the Claude app on your PC.{more}"), json!({ "inline_keyboard": [again] }));
    }
    let many = app.iter().any(|s| s.project != app[0].project);
    let twice = |s: &Session| app.iter().filter(|o| o.name == s.name).count() > 1;
    let mut rows: Vec<Value> = app
        .iter()
        .take(MOST)
        .map(|s| {
            let dot = match s.state { State::Working => "🟢", State::Idle => "⚪", State::Asks => "🟡" };
            let at = if many && !s.project.is_empty() && s.project != s.name { format!(" · {}", clip(&s.project, 20)) } else { String::new() };
            // two of the same name: the start of its id tells them apart
            let no = if twice(s) { format!(" #{}", s.host.trim_start_matches("local_").chars().take(4).collect::<String>()) } else { String::new() };
            json!([{ "text": format!("{dot} {}{no}{at}", clip(&s.name, 48)), "callback_data": format!("{TAP}{}", s.host) }])
        })
        .collect();
    rows.push(again);
    let left = if app.len() > MOST { format!("\n\n…and {} older ones.", app.len() - MOST) } else { String::new() };
    (format!("Your Claude sessions. Tap one to write to it.\n🟢 working · ⚪ idle · 🟡 needs you{left}{more}"), json!({ "inline_keyboard": rows }))
}

/// "/sessions", or just that in words.
pub fn asked(text: &str) -> bool {
    let t = text.trim().trim_end_matches(['?', '!', '.']).to_lowercase();
    matches!(t.split('@').next().unwrap_or_default().trim(), "/sessions" | "sessions" | "claude sessions" | "my sessions" | "my claude sessions" | "show sessions" | "show claude sessions" | "show my sessions" | "show my claude sessions" | "list sessions" | "list claude sessions")
}
pub fn show(m: &Value) {
    let (t, keys) = menu(&list());
    agent::say_with(m, &t, keys);
}

// ------------------------------------------------------------------ a tap, a reply

/// Our messages you can reply to: (message, the app's id for the session, its name).
static ASKED: Mutex<Vec<(i64, String, String)>> = Mutex::new(Vec::new());

/// Say something you can reply to with the next message for this session.
fn open_line(m: &Value, text: &str, s: &Session, ask: bool) {
    let mut b = json!({ "chat_id": notify::linked_chat().unwrap_or(0), "text": format!("{MARK}{text}"), "link_preview_options": { "is_disabled": true } });
    if ask {
        // (your phone opens the reply by itself)
        b["reply_markup"] = json!({ "force_reply": true, "input_field_placeholder": clip(&format!("To {}", s.name), 60) });
    }
    if !m["message_id"].is_null() {
        b["reply_parameters"] = json!({ "message_id": m["message_id"], "allow_sending_without_reply": true });
    }
    match notify::bot_call("sendMessage", b, 20) {
        Ok(r) => {
            let mut a = ASKED.lock().unwrap();
            a.push((r["message_id"].as_i64().unwrap_or(0), s.host.clone(), s.name.clone()));
            let n = a.len();
            if n > 200 {
                a.drain(..n - 200);
            }
        }
        Err(e) => log(&format!("sessions: send failed: {e}")),
    }
}

/// A tap on one of our buttons. true: it was one.
pub fn on_callback(q: &Value) -> bool {
    let Some(what) = q["data"].as_str().and_then(|d| d.strip_prefix(TAP)) else { return false };
    let say = |t: &str| {
        let _ = notify::bot_call("answerCallbackQuery", json!({ "callback_query_id": q["id"], "text": t }), 15);
    };
    if !on() {
        say("The phone assistant is off on the PC");
        return true;
    }
    if what == "r" {
        let (t, keys) = menu(&list());
        let r = notify::bot_call("editMessageText", json!({ "chat_id": notify::linked_chat().unwrap_or(0), "message_id": q["message"]["message_id"], "text": t, "reply_markup": keys }), 20);
        say(if r.is_ok() { "Updated" } else { "Nothing new yet" });
        return true;
    }
    match find(what) {
        None => say("That session isn't running any more. Tap Refresh."),
        Some(s) => {
            say("");
            log("sessions: one picked");
            let how = match s.state {
                State::Working => "\nIt's working: Claude gets it as soon as it can.",
                State::Asks => "\nIt's waiting for an answer from you there, so I can't send until that's done.",
                State::Idle => "",
            };
            open_line(&Value::Null, &format!("Message for “{}”?{how}\nReply to this with it, or with “cancel”.", s.name), &s, true);
        }
    }
    true
}

/// A message that replies to one of ours. true: it was one, and nothing else may have it.
pub fn on_reply(m: &Value) -> bool {
    let to = &m["reply_to_message"];
    let Some(id) = to["message_id"].as_i64() else { return false };
    let known = ASKED.lock().unwrap().iter().rev().find(|a| a.0 == id).cloned();
    if known.is_none() && !(to["from"]["is_bot"] == true && to["text"].as_str().is_some_and(|t| t.starts_with(MARK))) {
        return false;
    }
    let text = m["text"].as_str().unwrap_or_default().trim().to_string();
    // the bot's own commands stay commands, wherever you send them from
    let first = text.split(['@', ' ']).next().unwrap_or_default().to_lowercase();
    if ["/sessions", "/claude", "/status", "/screenshot", "/usage", "/pc", "/help", "/agent", "/watches", "/index", "/battery", "/lock", "/clipboard", "/start"].contains(&first.as_str()) {
        return false;
    }
    if !on() {
        agent::say(m, "The phone assistant is off on the PC, so I didn't send that.");
        return true;
    }
    if ["cancel", "/cancel", "never mind", "nevermind"].contains(&text.trim_end_matches(['.', '!']).to_lowercase().as_str()) {
        agent::say(m, "OK, nothing was sent.");
        return true;
    }
    if text.is_empty() {
        agent::say(m, "I can only send text to a session for now. Reply with it typed out.");
        return true;
    }
    if text.starts_with('/') {
        agent::say(m, "I don't send Claude's own “/” commands from here, so nothing was sent.");
        return true;
    }
    let Some((_, host, _)) = known else {
        agent::say(m, GONE);
        return true;
    };
    let m = m.clone();
    // after what he's doing on the PC now, never in the middle of it
    agent::in_turn(Box::new(move || match find(&host) {
        None => agent::say(&m, "That session isn't running any more, so I didn't send it. /sessions shows what is."),
        Some(s) => match deliver(&m, &s, &text) {
            Ok(()) => open_line(&m, &format!("Sent to “{}”.\nReply to this to send it another.", s.name), &s, false),
            Err(e) => open_line(&m, &format!("{e}\n\nFor “{}”: reply to this to try again.", s.name), &s, false),
        },
    }));
    true
}

fn on() -> bool {
    cfg!(test) || agent::active()
}

// ------------------------------------------------------------------ sending it

/// Your words, sent in that session. An error says what happened to them.
fn deliver(m: &Value, s: &Session, text: &str) -> Result<(), String> {
    if s.state == State::Asks {
        return Err("Claude is waiting for an answer from you in that session, so I didn't send it. Answer that first.".into());
    }
    // it stopped and waits for your phone (notify.rs): that way works with the PC locked, too
    if let Some(ok) = notify::reply_to_session(m, &s.id, text) {
        return if ok { Ok(()) } else { Err("That didn't reach Claude.".into()) };
    }
    #[cfg(test)]
    return tests::typed(s, text);
    #[cfg(not(test))]
    type_it(s, text)
}

/// Shown on the page with this address? It ends in the session's id.
fn shows(address: &str, host: &str) -> bool {
    address.starts_with("https://claude.ai/") && address.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/').rsplit('/').next() == Some(host)
}
/// A row in the app's list: its name, with how it's doing after it ("Fix login Running").
fn is_row(row: &str, name: &str) -> bool {
    let row = row.split_whitespace().collect::<Vec<_>>().join(" ");
    row.strip_prefix(name).is_some_and(|r| r.is_empty() || r.starts_with(' '))
}

/// Ask until it's so, for this long at most.
fn until(ms: u64, so: impl Fn() -> bool) -> bool {
    let t = std::time::Instant::now();
    loop {
        if so() {
            return true;
        }
        if t.elapsed() >= Duration::from_millis(ms) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg_attr(test, allow(dead_code))]
fn type_it(s: &Session, text: &str) -> Result<(), String> {
    let h = open(s)?;
    screen::send_in_claude(h, text, &|| here(h, s))
}
/// Is this session the one that window shows?
fn here(h: isize, s: &Session) -> bool {
    super::doer::ui::addresses(h).iter().any(|a| shows(a, &s.host))
}
/// The Claude app's window, in front and with this session open.
fn open(s: &Session) -> Result<isize, String> {
    use super::{control, doer::ui};
    if crate::win::is_locked() {
        return Err("The PC is locked, so I couldn't send it.".into());
    }
    if super::doer::busy() {
        return Err("I'm in the middle of something else on the PC, so I didn't send it. Try again when that's done.".into());
    }
    let wins: Vec<isize> = control::app_windows().into_iter().filter(|w| !w.remote && w.exe.to_lowercase().trim_end_matches(".exe") == "claude").map(|w| w.hwnd).collect();
    if wins.is_empty() {
        return Err("The Claude app's window isn't open on the PC, so I didn't send it.".into());
    }
    // (the app shows nothing of its page the first time it's asked after it starts, and all of it a moment later)
    for h in &wins {
        until(3000, || !ui::addresses(*h).is_empty());
    }
    let here = |h: isize| here(h, s);
    let h = wins.iter().copied().find(|h| here(*h)).unwrap_or(wins[0]);
    screen::to_front(h)?;
    if !here(h) {
        // same name, or one name inside another: press them until the address is the right one
        for n in 0..5 {
            // (the list may still be coming in)
            if !until(if n == 0 { 2500 } else { 0 }, || ui::press_link(h, n, &|row, to| is_row(row, &s.name) && (to.is_empty() || to.starts_with("https://claude.ai/")))) {
                break;
            }
            if until(4000, || here(h)) {
                break;
            }
        }
        if !here(h) {
            return Err("I couldn't open that session in the Claude app, so I didn't send it. Is its list of sessions showing?".into());
        }
        // (its own message box, and any draft in it, come a moment after)
        std::thread::sleep(Duration::from_millis(900));
    }
    Ok(h)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    static NOW: Mutex<Vec<Session>> = Mutex::new(Vec::new());
    static TYPED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    pub fn now() -> Vec<Session> {
        NOW.lock().unwrap().clone()
    }
    pub fn typed(s: &Session, t: &str) -> Result<(), String> {
        TYPED.lock().unwrap().push((s.host.clone(), t.into()));
        Ok(())
    }
    fn s(host: &str, name: &str, state: State) -> Session {
        Session { id: format!("id-{host}"), host: host.into(), name: name.into(), project: "demo".into(), state, seen: 1 }
    }
    const A: &str = "local_aaaa-1111";
    const B: &str = "local_bbbb-2222";

    #[test]
    fn reads_claudes_list() {
        let v = json!({ "pid": 1, "sessionId": "x", "hostSessionId": A, "entrypoint": "claude-desktop", "kind": "interactive", "cwd": r"C:\code\shop", "name": "Fix  the\nlogin", "status": "busy", "updatedAt": 5 });
        let p = parse(&v).unwrap();
        assert_eq!((p.host.as_str(), p.name.as_str(), p.project.as_str(), p.state), (A, "Fix the login", "shop", State::Working));
        let with = |k: &str, x: Value| { let mut v = v.clone(); v[k] = x; parse(&v) };
        assert_eq!(with("waitingFor", json!("permission")).unwrap().state, State::Asks);
        assert_eq!(with("status", json!("idle")).unwrap().state, State::Idle);
        assert_eq!(with("name", Value::Null).unwrap().name, "shop");
        // a terminal's or an editor's, or an id that isn't one: no button for it
        assert_eq!(with("entrypoint", json!("cli")).unwrap().host, "");
        assert_eq!(link(A), Some(format!("claude://claude.ai/epitaxy/{A}")));
        for no in ["", "local_", "session_01234567", "local_1234/../../new", "local_1234567?x=1", "local_1234567 --flag"] {
            assert_eq!(link(no), None, "{no}");
        }
        // looked up by Claude Code's own id
        let d = std::env::temp_dir().join(format!("deskbud-place-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let put = |f: &str, v: Value| std::fs::write(d.join(f), v.to_string()).unwrap();
        put("1.json", v.clone());
        put("2.json", json!({ "sessionId": "term", "entrypoint": "cli", "kind": "interactive", "cwd": r"C:\code\shop" }));
        put("3.json", json!({ "sessionId": "x", "entrypoint": "cli", "name": "left behind", "updatedAt": 1 }));
        std::fs::write(d.join("4.json"), "not json").unwrap();
        let got = ["x", "term", "gone", ""].map(|id| place_in(&d, id));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(got, [Some((A.to_string(), "Fix the login".to_string())), Some((String::new(), String::new())), None, None]);
        assert_eq!(with("hostSessionId", json!("a/../b c d e")).unwrap().host, "");
        assert!(with("spare", json!(true)).is_none() && with("kind", json!("print")).is_none() && with("sessionId", Value::Null).is_none());
        for odd in [json!(null), json!([]), json!("x"), json!({})] {
            assert!(parse(&odd).is_none());
        }
    }

    #[test]
    fn a_button_each() {
        let long = s(A, &"é".repeat(200), State::Idle);
        let (_, k) = menu(&[long, s(B, "Two", State::Asks), s("", "In a terminal", State::Idle)]);
        let rows = k["inline_keyboard"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1][0], json!({ "text": "🟡 Two", "callback_data": format!("cs:{B}") }));
        // Telegram's limit for a button's data
        assert!(rows.iter().all(|r| r[0]["callback_data"].as_str().unwrap().len() <= 64));
        assert!(id_ok("local_739c7174-e65c-4259-85ec-68a861187a34") && "cs:local_739c7174-e65c-4259-85ec-68a861187a34".len() <= 64);
        let (t, _) = menu(&[s(A, "One", State::Idle), s("", "x", State::Idle)]);
        assert!(t.contains("1 more runs in a terminal"), "{t}");
        let (_, k) = menu(&[s(A, "Same", State::Idle), s(B, "Same", State::Idle)]);
        assert_eq!((k["inline_keyboard"][0][0]["text"].as_str().unwrap(), k["inline_keyboard"][1][0]["text"].as_str().unwrap()), ("⚪ Same #aaaa", "⚪ Same #bbbb"));
        assert!(menu(&[]).0.contains("can't see any"));
    }

    #[test]
    fn only_the_right_page_and_row() {
        assert!(shows(&format!("https://claude.ai/epitaxy/{A}"), A) && shows(&format!("https://claude.ai/epitaxy/{A}/?x=1#y"), A));
        for no in [format!("https://claude.ai/epitaxy/{B}"), format!("https://evil.example/{A}"), format!("https://claude.ai/epitaxy/{A}x"), format!("https://claude.ai/new?next=/{A}"), String::new()] {
            assert!(!shows(&no, A), "{no}");
        }
        assert!(is_row("Fix login Running", "Fix login") && is_row("Fix login", "Fix login"));
        assert!(!is_row("Fix logins", "Fix login") && !is_row("More options for Fix login", "Fix login"));
    }

    #[test]
    fn asks_again_until_its_there() {
        let n = std::cell::Cell::new(0);
        assert!(until(2000, || { n.set(n.get() + 1); n.get() == 2 }), "nothing at first, then there");
        assert!(!until(0, || { n.set(n.get() + 1); false }));
        assert_eq!(n.get(), 3, "once is enough when there's no time");
    }

    #[test]
    fn asked_for_by_name_only() {
        for t in ["/sessions", "/sessions@my_bot", "Sessions", "show my claude sessions."] {
            assert!(asked(t), "{t}");
        }
        for t in ["/claude", "claude", "new claude session in deskbud", "open it in vs code", "how many sessions did I have", "/session x", ""] {
            assert!(!asked(t), "{t}");
        }
    }

    /// The whole way on the phone, and nothing that isn't a reply to it is touched.
    #[test]
    fn a_reply_goes_to_its_session_and_nothing_else_does() {
        let _one = notify::fake::ONE.lock().unwrap_or_else(|e| e.into_inner());
        notify::fake::take();
        *NOW.lock().unwrap() = vec![s(A, "One", State::Idle), s(B, "Two", State::Working)];
        let got = || std::mem::take(&mut *TYPED.lock().unwrap());
        let pick = |host: &str| {
            assert!(on_callback(&json!({ "id": "1", "data": format!("cs:{host}"), "message": { "message_id": 3 } })));
            assert!(notify::fake::take().iter().any(|(_, b)| b["reply_markup"]["force_reply"] == true && b["text"].as_str().unwrap().starts_with(MARK)));
            ASKED.lock().unwrap().last().unwrap().0
        };
        // (its number is the test's own: the fake Telegram starts counting again)
        let as_no = |n: i64| { let mut a = ASKED.lock().unwrap(); a.last_mut().unwrap().0 = n; n };
        pick(A);
        let a = as_no(900_001);
        pick(B);
        let b = as_no(900_002);
        let re = |to: i64, t: &str| json!({ "message_id": 9, "text": t, "reply_to_message": { "message_id": to, "from": { "is_bot": true }, "text": "💬 Message for “One”?" } });
        // words that mean something to him elsewhere are the session's here
        for t in ["yes", "stop", "open chrome", "claude: run the tests", "status", "2"] {
            assert!(on_reply(&re(a, t)), "{t}");
            assert_eq!(got(), [(A.to_string(), t.to_string())]);
        }
        assert!(on_reply(&re(b, "line one\nline two")));
        assert_eq!(got(), [(B.to_string(), "line one\nline two".to_string())]);
        // not sent: cancelled, Claude's commands, a photo
        for t in ["Cancel", "/cancel", "/compact", ""] {
            assert!(on_reply(&re(a, t)), "{t}");
        }
        // his own commands stay his
        assert!(!on_reply(&re(a, "/sessions")) && !on_reply(&re(a, "/claude")) && !on_reply(&re(a, "/screenshot")));
        // from before a restart: known, and never an order for the PC
        notify::fake::take();
        assert!(on_reply(&re(900_009, "delete the old files")));
        assert!(notify::fake::take()[0].1["text"].as_str().unwrap().contains("lost track"));
        // not ours: a plain message, a reply to something else, or to your own words
        assert!(!on_reply(&json!({ "message_id": 9, "text": "yes" })));
        assert!(!on_reply(&json!({ "message_id": 9, "text": "yes", "reply_to_message": { "message_id": 900_010, "from": { "is_bot": true }, "text": "✅ Claude finished" } })));
        assert!(!on_reply(&json!({ "message_id": 9, "text": "yes", "reply_to_message": { "message_id": 900_011, "from": { "is_bot": false }, "text": "💬 hi" } })));
        assert!(got().is_empty());
        // it asks you something, or it's gone: not typed
        NOW.lock().unwrap()[0].state = State::Asks;
        assert!(on_reply(&re(a, "go on")));
        assert!(notify::fake::take().iter().any(|(_, b)| b["text"].as_str().unwrap().contains("waiting for an answer")));
        NOW.lock().unwrap().remove(0);
        assert!(on_reply(&re(a, "go on")));
        assert!(notify::fake::take().iter().any(|(_, b)| b["text"].as_str().unwrap().contains("isn't running any more")));
        assert!(got().is_empty());
        // other buttons aren't ours
        for d in ["ag:y:1", "y:p1", "q0.1:p1", "t:x", ""] {
            assert!(!on_callback(&json!({ "id": "1", "data": d })), "{d}");
        }
        NOW.lock().unwrap().clear();
    }

    /// Lists your sessions here; opens and types nothing.
    #[test]
    #[ignore]
    fn look() {
        for f in std::fs::read_dir(dir()).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "json")) {
            println!("{:?}", parse(&serde_json::from_slice(&std::fs::read(f.path()).unwrap()).unwrap()));
        }
    }

    /// Really sends SAY in the session called exactly SESSION, after opening the one called FROM (so it
    /// has to switch). Only with a throwaway one.
    #[test]
    #[ignore]
    fn live() {
        let (name, say) = (std::env::var("SESSION").expect("SESSION"), std::env::var("SAY").expect("SAY"));
        let every: Vec<Session> = std::fs::read_dir(dir()).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "json")).filter_map(|f| parse(&serde_json::from_slice(&std::fs::read(f.path()).ok()?).ok()?)).filter(|s| !s.host.is_empty()).collect();
        let one = |n: &str| { let l: Vec<_> = every.iter().filter(|s| s.name == n).collect(); assert_eq!(l.len(), 1, "exactly one session called {n}"); l[0] };
        let to = one(&name);
        if let Ok(f) = std::env::var("FROM") {
            println!("from: {:?}", open(one(&f)).map(|h| here(h, to)));
        }
        println!("{:?}", type_it(to, &say));
    }
}
#[cfg(test)]
fn list() -> Vec<Session> {
    let mut l = tests::now();
    tidy(&mut l);
    l
}
