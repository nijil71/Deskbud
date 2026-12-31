//! Claude Code from your phone: "start a new claude session in deskbud and fix the failing test",
//! "ask claude to make the button blue", "claude: run the tests". Deskbud runs `claude -p` in the
//! project (the folder open in VS Code, one you name, or one you pick), and sends you Claude's
//! answer when it's done. Reply to that message and the same session carries on (`--resume`); it's
//! also in VS Code's Claude history, so you can pick it up at the desk.
//!
//! Permissions: in `-p` mode Claude Code shows no permission prompts (its PermissionRequest hook
//! never runs; it just refuses, tested 2026-12-14), so these runs get one more PreToolUse hook,
//! `deskbud.exe --cc phone-perm` (perm_hook below). Reading and read-only commands go ahead; edits,
//! other commands, web fetches and MCP tools ask you on Telegram (✅ Allow / ✅ All edits this run /
//! ❌ Deny). No answer in 10 minutes is a no.
//!
//! The hook runs in Claude Code's process, not ours, so it asks through files in
//! %LOCALAPPDATA%\Deskbud\agent\claude: ask-<id>.json. The answer comes back another way, one that
//! what Claude runs can't use (reply.rs).

use super::agent::log;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use crate::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};

const RUN_MAX: Duration = Duration::from_secs(3 * 3600);
const ASK_MAX: Duration = Duration::from_secs(10 * 60);

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join(r"Deskbud\agent\claude")
}

// ------------------------------------------------------------------ what you asked

/// Lowercase words of `text`, punctuation off their ends, with where each starts in `text`.
fn tokens(text: &str) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    for w in text.split_inclusive(char::is_whitespace) {
        let start = i;
        i += w.len();
        let t = w.trim();
        if t.is_empty() {
            continue;
        }
        let lead = t.len() - t.trim_start_matches(|c: char| !c.is_alphanumeric()).len();
        let core = t.trim_matches(|c: char| !c.is_alphanumeric());
        if core.is_empty() {
            continue;
        }
        let s = start + (w.len() - w.trim_start().len()) + lead;
        out.push((core.to_lowercase(), s, s + core.len()));
    }
    out
}

fn is_claude(w: &str) -> bool {
    matches!(w, "claude" | "claud" | "clause" | "cloud")
}

/// What a Claude ask is: the task (may be empty) and the words that might name the project.
#[derive(Debug, PartialEq)]
pub struct Ask {
    pub task: String,
    pub place: Vec<String>,
}

const VERBS: &[&str] = &["start", "open", "launch", "run", "begin", "fire", "spin", "new", "ask", "tell", "have", "get", "let", "use", "make", "create", "give"];
const STATUS: &[&str] = &["doing", "status", "done", "finished", "progress", "working", "up"];
const ENDINGS: &[&str] = &[
    "and message me back", "and message me", "message me back", "and text me back", "and let me know", "let me know", "and tell me", "and send me the result", "and send me what it says",
    "and send me the answer", "and reply to me", "and get back to me", "when it s done", "when done", "and report back", "report back", "please", "pls",
];

/// "ask claude to fix the build", "start a new claude session in deskbud and …", "claude: run the
/// tests". None: not a request to start Claude (a status question, or no Claude in it).
pub fn parse(text: &str) -> Option<Ask> {
    let raw = text.trim();
    let low = raw.to_lowercase();
    for p in ["claude:", "claude,", "@claude", "claude code:"] {
        if low.starts_with(p) {
            return Some(Ask { task: clean_task(raw[p.len()..].trim()), place: vec![] });
        }
    }
    let t = tokens(raw);
    let ci = t.iter().position(|w| is_claude(&w.0))?;
    // "cloud" only counts as "claude code" or with a verb right before it (whisper's mishearing)
    if t[ci].0 == "cloud" && !(t.get(ci + 1).is_some_and(|w| w.0 == "code") || ci > 0 && VERBS.contains(&t[ci - 1].0.as_str())) {
        return None;
    }
    let before: Vec<&str> = t[..ci].iter().map(|w| w.0.as_str()).collect();
    if !before.iter().any(|w| VERBS.contains(w)) {
        return None; // "what's claude doing", "is claude done": /claude's
    }
    if before.iter().any(|w| STATUS.contains(w)) && !before.iter().any(|w| ["start", "open", "launch", "new", "ask", "tell"].contains(w)) {
        return None;
    }
    // after "claude": skip "code", "session", "chat"; then "in deskbud" / "on vscode"; then the task
    let mut j = ci + 1;
    let mut place = Vec::new();
    while j < t.len() && ["code", "session", "chat", "a", "new", "agent"].contains(&t[j].0.as_str()) {
        j += 1;
    }
    loop {
        if j < t.len() && ["in", "on", "for", "at", "inside", "with"].contains(&t[j].0.as_str()) {
            // up to two words of place, if the next word isn't the task starting
            let mut k = j + 1;
            while k < t.len() && k <= j + 3 && !["and", "to", "then", "that", "so"].contains(&t[k].0.as_str()) {
                if ["the", "my", "project", "folder", "repo", "repository"].contains(&t[k].0.as_str()) {
                    k += 1;
                    continue;
                }
                place.push(t[k].0.clone());
                k += 1;
                if place.len() >= 2 {
                    break;
                }
            }
            j = k;
            continue;
        }
        if j < t.len() && ["and", "to", "then", "so", "that", "please", "pls", "which", "who"].contains(&t[j].0.as_str()) {
            j += 1;
            continue;
        }
        break;
    }
    // "vs code", "vscode", "terminal", "my pc" say where it runs, not which project
    place.retain(|w| !["vs", "vscode", "code", "terminal", "pc", "laptop", "computer", "it"].contains(&w.as_str()));
    let task = if j < t.len() { clean_task(&raw[t[j].1..]) } else { String::new() };
    Some(Ask { task, place })
}

fn clean_task(s: &str) -> String {
    let mut t = s.trim().trim_start_matches([':', ',', '-']).trim().to_string();
    loop {
        let low = t.to_lowercase();
        let low = low.trim_end_matches(['.', '!', '?', ' ']);
        match ENDINGS.iter().find(|e| low.ends_with(*e) && (low.len() == e.len() || low[..low.len() - e.len()].ends_with(' '))) {
            Some(e) => {
                let keep = low.len() - e.len();
                t = t[..keep].trim().trim_end_matches([',', '.']).trim().to_string();
            }
            None => break,
        }
    }
    let low = t.to_lowercase();
    if ENDINGS.iter().any(|e| low == *e) || ["and", "to"].contains(&low.as_str()) {
        return String::new();
    }
    t
}

/// "stop claude", "cancel claude", "kill the claude session".
pub fn is_stop(text: &str) -> bool {
    let t: Vec<String> = tokens(text).into_iter().map(|w| w.0).collect();
    t.iter().any(|w| is_claude(w)) && t.iter().any(|w| ["stop", "cancel", "kill", "abort", "end"].contains(&w.as_str())) && t.len() <= 6
}

/// "Open Claude", "launch the Claude desktop app": the app on the PC, not a coding job. ("Start claude",
/// "open claude code", "open claude in deskbud" are.)
pub fn wants_app(text: &str) -> bool {
    let t: Vec<String> = tokens(text).into_iter().map(|w| w.0).filter(|w| !["the", "my", "up", "on", "pc", "laptop", "computer", "again"].contains(&w.as_str())).collect();
    let [verb, name, rest @ ..] = t.as_slice() else { return false };
    ["open", "launch", "start"].contains(&verb.as_str())
        && ["claude", "claud"].contains(&name.as_str())
        && rest.iter().all(|w| ["ai", "desktop", "app", "application", "window"].contains(&w.as_str()))
        && (verb != "start" || !rest.is_empty())
}
/// You went on to something else: what you say next isn't the task he asked for.
pub fn never_mind() {
    *AWAIT.lock().unwrap() = None;
}

/// Is this ours to handle? (a request to start Claude, a stop, or the task we asked for)
pub fn claims(text: &str) -> bool {
    is_stop(text) || is_open_in_vscode(text) || parse(text).is_some() || awaiting().is_some()
}

// ------------------------------------------------------------------ projects

#[derive(Debug, Clone)]
pub struct Project {
    pub cwd: PathBuf,
    pub name: String,
}

/// Folders Claude Code has worked in, newest first (from ~/.claude/projects: each folder's newest
/// transcript says its cwd).
pub fn projects() -> Vec<Project> {
    let root = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".claude\projects");
    let mut found: Vec<(SystemTime, PathBuf)> = Vec::new();
    for d in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        let newest = std::fs::read_dir(d.path())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|x| x == "jsonl"))
            .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
            .max_by_key(|x| x.0);
        let Some((when, file)) = newest else { continue };
        let Some(cwd) = cwd_of(&file) else { continue };
        // not a project: your home folder, a drive, Temp (and sessions run from those)
        let low = cwd.to_string_lossy().to_lowercase().replace('/', "\\");
        let home = std::env::var("USERPROFILE").unwrap_or_default().to_lowercase();
        if low.trim_end_matches('\\') == home || cwd.parent().is_none() || cwd.parent().is_some_and(|p| p.parent().is_none()) || low.contains("\\appdata\\local\\temp") {
            continue;
        }
        if !cwd.is_dir() || found.iter().any(|f| f.1 == cwd) {
            continue;
        }
        found.push((when, cwd));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    // a subfolder of a project you use (src-tauri\src) is that project
    let mut out: Vec<Project> = Vec::new();
    for (_, cwd) in found {
        if out.iter().any(|p| cwd.starts_with(&p.cwd)) {
            continue;
        }
        let name = cwd.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| cwd.to_string_lossy().to_string());
        out.push(Project { cwd, name });
    }
    out
}

fn cwd_of(transcript: &Path) -> Option<PathBuf> {
    use std::io::{BufRead, BufReader};
    let f = std::fs::File::open(transcript).ok()?;
    for line in BufReader::new(f).lines().take(40).map_while(Result::ok) {
        if let Some(c) = serde_json::from_str::<Value>(&line).ok().and_then(|v| v["cwd"].as_str().map(PathBuf::from)) {
            return Some(c);
        }
    }
    None
}

/// The folder open in the front-most VS Code window ("file.rs - Deskbud - Visual Studio Code").
fn vscode_folder() -> Option<String> {
    let w = super::control::app_windows().into_iter().find(|w| w.exe.eq_ignore_ascii_case("code.exe"))?;
    let t = w.title.trim_end_matches(" - Visual Studio Code");
    let t = t.trim_start_matches('●').trim();
    let folder = t.rsplit(" - ").next()?.trim();
    let folder = folder.trim_end_matches(" [Administrator]").trim_end_matches(" (Workspace)");
    (!folder.is_empty()).then(|| folder.to_string())
}

fn squash(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The project these words name, else the one open in VS Code. None: ask.
fn pick_project(place: &[String], all: &[Project]) -> Option<Project> {
    if !place.is_empty() {
        let want = squash(&place.join(""));
        let one = squash(&place[0]);
        if let Some(p) = all.iter().find(|p| squash(&p.name) == want || squash(&p.name) == one) {
            return Some(p.clone());
        }
        if let Some(p) = all.iter().find(|p| one.len() >= 4 && squash(&p.name).contains(&one)) {
            return Some(p.clone());
        }
        return None;
    }
    let f = squash(&vscode_folder()?);
    all.iter().find(|p| squash(&p.name) == f).cloned()
}

// ------------------------------------------------------------------ waiting for a task

static AWAIT: Mutex<Option<(Instant, Project)>> = Mutex::new(None);

pub fn awaiting() -> Option<Project> {
    let g = AWAIT.lock().unwrap();
    g.as_ref().filter(|(t, _)| t.elapsed() < Duration::from_secs(10 * 60)).map(|(_, p)| p.clone())
}

// ------------------------------------------------------------------ handling a message

/// A request the rules or the model matched: start Claude (or stop it).
/// `task`/`place` from the model when it chose, else worked out from `ask`.
pub fn handle(m: &Value, ask: &str, model_task: &str, model_place: &str) {
    if is_stop(ask) {
        return super::agent::say(m, &stop_all());
    }
    if is_open_in_vscode(ask) {
        return super::agent::say(m, &open_in_vscode());
    }
    // "claude: …" carries on the session you're talking to; "new claude session …" starts afresh
    let low = ask.trim().to_lowercase();
    if ["claude:", "claude,", "@claude"].iter().any(|p| low.starts_with(p)) && last_within(TALK_PREFIXED).is_some() {
        if let Some(a) = parse(ask) {
            if !a.task.is_empty() {
                return follow_up(m, &a.task);
            }
        }
    }
    // the answer to "what should Claude do?"
    if parse(ask).is_none() {
        // (taken out first: Claude can be at it for an hour)
        let waiting = AWAIT.lock().unwrap().take();
        if let Some((_, p)) = waiting {
            return start(m, p, ask.trim().to_string(), None);
        }
    }
    let (task, place) = match parse(ask) {
        Some(a) => (a.task, a.place),
        None => (model_task.trim().to_string(), model_place.split_whitespace().map(|w| w.to_lowercase()).collect()),
    };
    let all = projects();
    match pick_project(&place, &all) {
        Some(p) => go(m, p, task),
        None if all.is_empty() => super::agent::say(m, "I couldn't find any project Claude Code has worked in on this PC. Open a folder in VS Code with Claude once, then ask again."),
        None => {
            let q = if place.is_empty() { "Which project should Claude work in?".to_string() } else { format!("I couldn't find a project called “{}”. Which one?", place.join(" ")) };
            let picks: Vec<(String, String, String)> = all.iter().take(6).map(|p| (p.name.clone(), p.cwd.to_string_lossy().to_string(), task.clone())).collect();
            super::agent::choose_claude_project(m, &q, picks);
        }
    }
}

/// A project picked from the buttons.
pub fn picked(cwd: &str, task: &str) -> String {
    let p = PathBuf::from(cwd);
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let task = task.to_string();
    // a run takes minutes: not on the thread that answered the button
    std::thread::spawn(move || go(&Value::Null, Project { cwd: p, name }, task));
    String::new()
}

fn go(m: &Value, p: Project, task: String) {
    if task.is_empty() {
        super::agent::say(m, &format!("What should Claude do in {}? Tell me in your own words.", p.name));
        *AWAIT.lock().unwrap() = Some((Instant::now(), p));
        return;
    }
    start(m, p, task, None);
}

// ------------------------------------------------------------------ the whole PC

/// The "project" for runs on the PC itself (your home folder): Claude Code as the operator for
/// anything the agent's own tools can't do ("how many folders are on my desktop", "find the
/// biggest files and tell me", "check that the screen shows the build passed").
pub const PC: &str = "your PC";

/// "in Deskbud" / "on your PC"
fn place(p: &Project) -> String {
    if p.name == PC { "on your PC".into() } else { format!("in {}", p.name) }
}

fn deskbud_exe() -> String {
    std::env::current_exe().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|_| "deskbud.exe".into())
}

/// What Claude is told on a PC run (appended to its own instructions).
fn operator_prompt() -> String {
    let exe = deskbud_exe();
    let desktop = super::agent::desktop_path().to_string_lossy().to_string();
    format!(
        "You are operating the user's own Windows 11 PC for them. They are away from it and message you from their phone through Telegram; your final message is sent to them there, so end with the result in a few short, plain sentences (no tables or headings).\n\
Do what they ask on the PC itself: find things out (files, folders, apps, settings, what's running, what's on the screen) and change things. Don't say you can't before trying; find a way with the tools below.\n\
\n\
Tools on this PC (run them in PowerShell exactly like this):\n\
- See the screen: & \"{exe}\" --cc screen | Out-String  → saves a screenshot and prints its path; Read that file to look at it. After changing something on screen, look again to check it worked, and tell them what you saw.\n\
- Windows actions: & \"{exe}\" --cc \"pc:<request>\" | Out-String  → does it and prints the result. Requests like: dark mode on, light mode on, bluetooth on/off, volume 30, mute, unmute, minimize <app>, maximize <app>, close <app>, switch to <app>, snap <app> left/right, move <app> to the other screen, show desktop, force close <app>, <page> settings, open <folder>, what's using my ram, what's using my cpu, disk space, ip address, wifi, uptime, screen off, cancel restart, undo. Use it instead of scripting the same thing.\n\
- PowerShell for everything else. Their Desktop folder is {desktop} (it may be inside OneDrive); Downloads, Documents and Pictures are in their user folder or OneDrive.\n\
\n\
Rules: looking runs without asking (Get-* commands piped into Select-Object, Sort-Object, Where-Object, Measure-Object or Format-*, simple $name = '...' variables, and the screen tool), so keep looking commands to just that. Each command that changes something is shown to the user on their phone to allow first, so make each change one clear command. Never touch a remote desktop window (Horizon, Citrix, Remote Desktop) or anything inside it. Never type passwords or into password fields. Don't delete or move files unless they clearly asked. Don't edit code projects here unless they ask."
    )
}

/// `deskbud.exe --cc screen` / `--cc "pc:volume 30"`: Claude's tools on a PC run (in its process).
pub fn tool_cli(event: &str) {
    if event == "screen" {
        let d = dir().join("screens");
        let _ = std::fs::create_dir_all(&d);
        // the newest 10 stay
        let mut old: Vec<_> = std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).collect();
        old.sort();
        for f in old.iter().rev().skip(9) {
            let _ = std::fs::remove_file(f);
        }
        match super::agent::screen_jpg(1600) {
            Ok(jpg) => {
                let f = d.join(format!("screen-{}.jpg", SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|t| t.as_millis()).unwrap_or(0)));
                match std::fs::write(&f, jpg) {
                    Ok(_) => println!("{}", f.display()),
                    Err(e) => println!("Couldn't save the screenshot: {e}"),
                }
            }
            Err(e) => println!("{e}"),
        }
        return;
    }
    let Some(req) = event.strip_prefix("pc:") else { return };
    use super::control::Outcome;
    let out = match super::control::plan(req).unwrap_or_else(|| super::control::plan_loose(req)) {
        Outcome::Run(c) | Outcome::Confirm(c) => c.run(),
        Outcome::Choose(q, cs) => format!("{q} Options: {}. Ask again with one of them.", cs.iter().map(|c| c.label()).collect::<Vec<_>>().join("; ")),
        Outcome::Say(s) => s,
    };
    println!("{out}");
}

/// The tool a command runs, if it's one of ours: "screen" or "pc:<request>".
fn our_tool(cmd: &str) -> Option<String> {
    let c = cmd.trim().trim_start_matches('&').trim();
    let c = c.strip_suffix("| Out-String").or_else(|| c.strip_suffix("|Out-String")).unwrap_or(c).trim();
    let (path, rest) = if let Some(r) = c.strip_prefix('"') {
        let end = r.find('"')?;
        (&r[..end], r[end + 1..].trim())
    } else {
        let (a, b) = c.split_once(' ')?;
        (a, b.trim())
    };
    if !path.replace('\\', "/").to_lowercase().ends_with("/deskbud.exe") {
        return None;
    }
    let arg = rest.strip_prefix("--cc")?.trim();
    let arg = arg.strip_prefix('"').and_then(|a| a.strip_suffix('"')).or_else(|| arg.strip_prefix('\'').and_then(|a| a.strip_suffix('\''))).unwrap_or(arg);
    if arg.contains(|ch: char| ";&|<>`$\"'\n".contains(ch)) {
        return None;
    }
    (arg == "screen" || arg.starts_with("pc:")).then(|| arg.to_string())
}

// ------------------------------------------------------------------ running it

struct Run {
    session: String,
    project: String,
    pid: u32,
    task: String,
    /// "All edits this run" was tapped
    all_edits: bool,
}

static RUNS: Mutex<Vec<Run>> = Mutex::new(Vec::new());
/// result message id → (session, cwd), to carry on when you reply to it
static RESULTS: Mutex<Vec<(i64, String, PathBuf)>> = Mutex::new(Vec::new());
/// sessions started here: notify.rs doesn't also say "Claude finished" for them
static OURS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The session you're talking to: (when it last answered, session, project). Plain messages go to
/// it for TALK after its answer; "claude: …" for TALK_PREFIXED.
static LAST: Mutex<Option<(Instant, String, Project)>> = Mutex::new(None);
const TALK: Duration = Duration::from_secs(30 * 60);
const TALK_PREFIXED: Duration = Duration::from_secs(12 * 3600);

fn last_within(d: Duration) -> Option<(String, Project)> {
    LAST.lock().unwrap().as_ref().filter(|(t, _, _)| t.elapsed() < d).map(|(_, s, p)| (s.clone(), p.clone()))
}

fn running() -> Option<String> {
    RUNS.lock().unwrap().first().map(|r| r.project.clone())
}

/// You're talking with Claude (it answered in the last 30 minutes): a message nothing else
/// recognised is for it.
pub fn conversing() -> bool {
    last_within(TALK).is_some() || running().is_some()
}

/// A follow-up for the session you're talking to (or a "still working" if it's busy).
pub fn follow_up(m: &Value, text: &str) {
    if let Some(p) = running() {
        return super::agent::say(m, &format!("Claude is still working in {p}. Send that again when it's done, or “stop claude” to stop it."));
    }
    match last_within(TALK_PREFIXED) {
        Some((session, p)) => start(m, p, text.trim().to_string(), Some(session)),
        None => super::agent::say(m, "There's no Claude session to pass that to. Say “ask claude to …” to start one."),
    }
}

/// "open it in vs code", "show the session in vscode": the session in VS Code's Claude panel.
pub fn is_open_in_vscode(text: &str) -> bool {
    let t: Vec<String> = tokens(text).into_iter().map(|w| w.0).collect();
    let has = |w: &str| t.iter().any(|x| x == w);
    (has("open") || has("show")) && (has("vscode") || (has("vs") && has("code"))) && (has("in") || has("it") || has("session") || has("claude") || has("chat") || has("conversation") || has("that")) && t.len() <= 9
}

fn open_in_vscode() -> String {
    match last_within(TALK_PREFIXED) {
        Some((session, p)) => open_session(&session, &p.cwd),
        None => "There's no recent Claude session from your phone to open.".into(),
    }
}

/// The session in VS Code's Claude panel: the project's window first (the link opens the panel
/// in the window that has focus), then the extension's own link for that session.
fn open_session(session: &str, cwd: &Path) -> String {
    let name = cwd.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let _ = std::process::Command::new("cmd").args(["/C", "code", &cwd.to_string_lossy()]).creation_flags_no_window().status();
    std::thread::sleep(Duration::from_millis(1500));
    if crate::win::shell_open(&format!("vscode://anthropic.claude-code/open?session={session}")) {
        log(&format!("opened session {session} in VS Code"));
        format!("🧩 Opening this conversation in VS Code's Claude panel ({name}). If it doesn't show, VS Code may not list sessions started from the phone: tell me and I'll find another way.")
    } else {
        "VS Code didn't open.".into()
    }
}

trait NoWindow {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}
impl NoWindow for std::process::Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000)
    }
}

pub fn ours(session: &str) -> bool {
    !session.is_empty() && OURS.lock().unwrap().iter().any(|s| s == session)
}

/// A reply to one of Claude's answers: carries that session on. true: it was one.
pub fn on_reply(m: &Value) -> bool {
    let Some(to) = m["reply_to_message"]["message_id"].as_i64() else { return false };
    let hit = RESULTS.lock().unwrap().iter().find(|r| r.0 == to).cloned();
    let Some((_, session, cwd)) = hit else { return false };
    let text = m["text"].as_str().unwrap_or_default().trim().to_string();
    if text.is_empty() {
        super::agent::say(m, "I can only pass text on to Claude. Type what it should do next.");
        return true;
    }
    // ours, not Claude's, even as a reply
    if is_open_in_vscode(&text) {
        let (m, session, cwd) = (m.clone(), session.clone(), cwd.clone());
        std::thread::spawn(move || super::agent::say(&m, &open_session(&session, &cwd)));
        return true;
    }
    if is_stop(&text) {
        super::agent::say(m, &stop_all());
        return true;
    }
    let name = cwd.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let m = m.clone();
    std::thread::spawn(move || start(&m, Project { cwd, name }, text, Some(session)));
    true
}

fn uuid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut b = [0u8; 16];
    for (i, chunk) in b.chunks_mut(8).enumerate() {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.write_usize(i);
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let x: String = b.iter().map(|v| format!("{v:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &x[0..8], &x[8..12], &x[12..16], &x[16..20], &x[20..32])
}

fn claude_exe() -> PathBuf {
    let home = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default());
    for p in [home.join(r".local\bin\claude.exe"), PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join(r"npm\claude.cmd")] {
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("claude")
}

/// The extra settings for a phone run: our permission hook, before every tool.
fn settings_file() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let cmd = format!("\"{}\" --cc phone-perm", exe.to_string_lossy().replace('\\', "/"));
    let v = json!({ "hooks": { "PreToolUse": [{ "hooks": [{ "type": "command", "command": cmd, "timeout": ASK_MAX.as_secs() + 30 }] }] } });
    let _ = std::fs::create_dir_all(dir());
    let f = dir().join("phone-settings.json");
    std::fs::write(&f, v.to_string()).map_err(|e| e.to_string())?;
    Ok(f)
}

fn start(m: &Value, p: Project, task: String, resume: Option<String>) {
    watch_asks();
    let session = resume.clone().unwrap_or_else(uuid);
    OURS.lock().unwrap().push(session.clone());
    let short: String = task.chars().take(200).collect();
    super::agent::say(
        m,
        &if resume.is_some() {
            format!("➡️ Passed on to Claude {}. I'll message you when it's done.", place(&p))
        } else if p.name == PC {
            format!("🖥️ On it, with Claude on your PC:\n“{short}”\n\nI'll message you the result. Anything that changes your PC asks you first. “stop claude” stops it.")
        } else {
            format!("🚀 Claude is on it in {}:\n“{short}”\n\nI'll message you here when it's done. Edits and commands ask you first. Send “stop claude” to stop it.", p.name)
        },
    );
    let settings = match settings_file() {
        Ok(f) => f,
        Err(e) => return super::agent::say(m, &format!("Couldn't set Claude up: {e}")),
    };
    let mut args: Vec<String> = vec!["-p".into(), task.clone(), "--output-format".into(), "json".into(), "--settings".into(), settings.to_string_lossy().to_string()];
    match &resume {
        Some(s) => args.extend(["--resume".into(), s.clone()]),
        None => args.extend(["--session-id".into(), session.clone()]),
    }
    if p.name == PC {
        args.extend(["--append-system-prompt".into(), operator_prompt()]);
    }
    log(&format!("claude start in {}: {short:?} ({})", p.cwd.display(), if resume.is_some() { "resume" } else { "new" }));
    use std::os::windows::process::CommandExt;
    let t0 = Instant::now();
    let child = std::process::Command::new(claude_exe())
        .args(&args)
        .current_dir(&p.cwd)
        .env("DESKBUD_PHONE_RUN", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .creation_flags(0x0800_0000)
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return super::agent::say(m, &format!("Couldn't start Claude Code: {e}")),
    };
    let pid = child.id();
    // it ends with Deskbud: a run nobody can answer or hear from mustn't carry on alone
    super::engine::kill_with_us(&child);
    RUNS.lock().unwrap().push(Run { session: session.clone(), project: p.name.clone(), pid, task: task.clone(), all_edits: false });
    // read its output on threads, so a big answer never fills the pipe and stalls it
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let ro = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut s);
        s
    });
    let re = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut err, &mut s);
        s
    });
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if t0.elapsed() > RUN_MAX => {
                let _ = child.kill();
                timed_out = true;
                break child.wait().ok();
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(500)),
            Err(_) => break None,
        }
    };
    let stopped = !RUNS.lock().unwrap().iter().any(|r| r.pid == pid);
    RUNS.lock().unwrap().retain(|r| r.pid != pid);
    let stdout = ro.join().unwrap_or_default();
    let stderr = re.join().unwrap_or_default();
    let took = t0.elapsed();
    log(&format!("claude done in {:.0} s, exit {:?}, {} bytes out", took.as_secs_f32(), status.and_then(|s| s.code()), stdout.len()));
    if stopped {
        return; // "stop claude" said so already
    }
    if timed_out {
        return super::agent::say(&Value::Null, &format!("⏹ Claude was still going {} after 3 hours, so I stopped it.", place(&p)));
    }
    let v: Value = serde_json::from_str(stdout.trim()).unwrap_or(Value::Null);
    let result = v["result"].as_str().unwrap_or("").trim().to_string();
    if v.is_null() || (result.is_empty() && v["is_error"].as_bool() != Some(false)) {
        let why: String = stderr.trim().chars().rev().take(600).collect::<Vec<_>>().into_iter().rev().collect();
        return super::agent::say(&Value::Null, &format!("Claude stopped {} without an answer.{}", place(&p), if why.is_empty() { String::new() } else { format!("\n\n{why}") }));
    }
    let mins = took.as_secs() / 60;
    let took_words = if mins == 0 { format!("{} s", took.as_secs()) } else { format!("{mins} min") };
    let denied = v["permission_denials"].as_array().map(|a| a.len()).unwrap_or(0);
    let head = format!(
        "{} Claude {} (took {took_words}){}:",
        if v["is_error"].as_bool() == Some(true) { "⚠️" } else { "✅" },
        place(&p),
        if denied > 0 { format!(", {denied} step{} not allowed", if denied == 1 { "" } else { "s" }) } else { String::new() }
    );
    let foot = "\n\n↩️ Just type to keep talking to Claude (or reply to this). “new claude session …” starts afresh; “open it in vs code” shows it on the PC.";
    let body = if result.is_empty() { "(it finished without saying anything)".to_string() } else { result.clone() };
    let id = if head.len() + body.len() + foot.len() < 4000 {
        send(&format!("{head}\n\n{body}{foot}"))
    } else {
        // a long answer: the start here, all of it as a file
        let cut: String = body.chars().take(3000).collect();
        let id = send(&format!("{head}\n\n{cut}…\n\n(All of it is in the file below.){foot}"));
        let _ = crate::notify::bot_upload("sendDocument", "document", &format!("Claude in {}.md", p.name), body.as_bytes(), &[]);
        id
    };
    let sid = v["session_id"].as_str().unwrap_or(&session).to_string();
    show_in_history(&sid);
    *LAST.lock().unwrap() = Some((Instant::now(), sid.clone(), p.clone()));
    if let Some(id) = id {
        let mut r = RESULTS.lock().unwrap();
        r.push((id, sid, p.cwd.clone()));
        let n = r.len();
        if n > 50 {
            r.drain(..n - 50);
        }
    }
}

/// VS Code's Claude history leaves out sessions whose transcript says "entrypoint":"sdk-cli" (every
/// `claude -p` run: the extension's session list skips sdk-cli/sdk-ts/sdk-py, checked in 2.1.346).
/// A run from your phone is your own session, so once it has finished it's labelled "cli", like
/// one typed in a terminal. Only that label changes; a resume adds new sdk-cli lines, relabelled
/// after that run.
pub fn show_in_history(session: &str) -> bool {
    if session.is_empty() || !session.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return false;
    }
    let root = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(r".claude\projects");
    let Some(file) = std::fs::read_dir(&root).into_iter().flatten().flatten().map(|d| d.path().join(format!("{session}.jsonl"))).find(|f| f.is_file()) else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(&file) else { return false };
    if !text.contains("\"entrypoint\":\"sdk-cli\"") {
        return true;
    }
    let fixed = text.replace("\"entrypoint\":\"sdk-cli\"", "\"entrypoint\":\"cli\"");
    let tmp = file.with_extension("jsonl.deskbud-tmp");
    let ok = std::fs::write(&tmp, fixed).is_ok() && std::fs::rename(&tmp, &file).is_ok();
    let _ = std::fs::remove_file(&tmp);
    log(&format!("session {session} {} for VS Code's history", if ok { "relabelled" } else { "couldn't be relabelled" }));
    ok
}

/// A plain message to your chat; its message_id.
fn send(text: &str) -> Option<i64> {
    let chat = crate::notify::linked_chat()?;
    log(&format!("→ {}", text.chars().take(300).collect::<String>()));
    let r = crate::notify::bot_call("sendMessage", json!({ "chat_id": chat, "text": text, "link_preview_options": { "is_disabled": true } }), 30).ok()?;
    r["message_id"].as_i64().or_else(|| r["result"]["message_id"].as_i64())
}

fn stop_all() -> String {
    let runs: Vec<Run> = std::mem::take(&mut *RUNS.lock().unwrap());
    if runs.is_empty() {
        return "Claude isn't running anything I started.".into();
    }
    let mut names = Vec::new();
    for r in &runs {
        // the whole tree: claude.exe and the commands it started
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill").args(["/PID", &r.pid.to_string(), "/T", "/F"]).creation_flags(0x0800_0000).output();
        log(&format!("claude stopped: {} ({})", r.project, r.session));
        names.push(r.project.clone());
    }
    format!("⏹ Stopped Claude in {}.", names.join(", "))
}

// ------------------------------------------------------------------ permission: the hook's side

const SAFE_TOOLS: &[&str] = &["Read", "Glob", "Grep", "LS", "TodoWrite", "TodoRead", "Task", "Agent", "WebSearch", "ToolSearch", "NotebookRead", "Skill", "BashOutput", "TaskOutput", "ListMcpResourcesTool", "ExitPlanMode", "EnterPlanMode"];
const EDIT_TOOLS: &[&str] = &["Write", "Edit", "MultiEdit", "NotebookEdit"];

/// A command's words, quotes taken off. None: quoted or escaped in a way two shells read differently,
/// so what we'd check isn't surely what would run.
fn cmd_words(c: &str) -> Option<Vec<String>> {
    // smart quotes and long dashes are quotes and dashes to PowerShell; a control character may end a line
    if c.chars().any(|ch| ch.is_control() && ch != '\t' || "“”„‟‘’‚‛–—―".contains(ch)) || c.contains("\\\"") || c.contains("\\'") {
        return None;
    }
    let (mut out, mut w, mut open, mut q) = (Vec::new(), String::new(), false, None);
    for ch in c.chars() {
        match q {
            Some(x) if ch == x => q = None,
            // (a star in quotes is only a star)
            Some(_) => w.push(if ch == '*' || ch == '?' { '_' } else { ch }),
            None if ch == '\'' || ch == '"' => (q, open) = (Some(ch), true),
            None if ch.is_whitespace() => {
                if open {
                    out.push(std::mem::take(&mut w));
                }
                open = false;
            }
            None => {
                w.push(ch);
                open = true;
            }
        }
    }
    if q.is_some() {
        return None;
    }
    if open {
        out.push(w);
    }
    Some(out)
}

/// Are all the options among these? `long`: whole names, never shortened (git takes "--outp" for
/// "--output"). `short`: letters that can stand together ("-la"). `value`: letters that take the rest
/// of the word ("-n5", "-tjs").
fn known_options(args: &[String], long: &[&str], short: &str, value: &str) -> bool {
    for a in args {
        if a == "--" {
            return true; // only names after it
        }
        if let Some(l) = a.strip_prefix("--") {
            if a.contains('\\') || !long.contains(&l.split('=').next().unwrap_or("")) {
                return false;
            }
        } else if let Some(s) = a.strip_prefix('-').filter(|s| !s.is_empty()) {
            let ok = s.chars().all(|c| c.is_ascii_digit())
                || s.chars().next().is_some_and(|c| value.contains(c))
                || s.chars().all(|c| short.contains(c) || value.contains(c));
            if !ok {
                return false;
            }
        } else if a.starts_with(['*', '?', '\\']) {
            return false; // could turn into an option (a file named like one), or go to another PC
        }
    }
    true
}

/// A shell command that only looks: one command, no redirection, chaining or substitution, and only
/// options we know. A program that looks can still write or start something with the right option
/// ("git log --output=x", "rg --pre x"), so an option that isn't listed asks.
fn read_only(cmd: &str) -> bool {
    let c = cmd.trim();
    // ( ) { } @ run commands in PowerShell: "echo (Remove-Item x)"
    if c.is_empty() || c.contains(|ch: char| ";&|<>`$\n(){}@".contains(ch)) || super::addr::network(c) || about_secrets(c) {
        return false;
    }
    let Some(w) = cmd_words(c).filter(|w| !w.is_empty()) else { return false };
    let args = &w[1..];
    match w[0].to_lowercase().as_str() {
        "ls" | "dir" | "pwd" | "cat" | "type" | "head" | "tail" | "wc" | "grep" | "findstr" | "where" | "which" | "echo" | "get-childitem" | "get-content" | "select-string" | "get-location" | "test-path" => true,
        "tree" => known_options(args, &["dirsfirst", "gitignore"], "adf", "LIP"),
        "rg" => known_options(
            args,
            &["files", "files-with-matches", "files-without-match", "glob", "iglob", "type", "type-not", "type-list", "hidden", "no-ignore", "line-number", "no-line-number", "ignore-case", "smart-case", "case-sensitive", "fixed-strings", "count", "count-matches", "max-count", "max-depth", "context", "after-context", "before-context", "word-regexp", "line-regexp", "invert-match", "multiline", "only-matching", "no-heading", "heading", "json", "stats", "sort", "sortr", "color", "column", "regexp", "no-messages", "version"],
            "nNilLcvwxsSFoHIUu",
            "egtTABCmd",
        ),
        "git" => {
            let Some(sub) = args.first() else { return false };
            let rest = &args[1..];
            match sub.as_str() {
                "--version" => rest.is_empty(),
                "status" | "diff" | "log" | "show" | "rev-parse" | "blame" | "ls-files" => known_options(
                    rest,
                    &["stat", "shortstat", "numstat", "summary", "name-only", "name-status", "oneline", "graph", "all", "decorate", "no-decorate", "cached", "staged", "patch", "no-patch", "short", "branch", "porcelain", "color", "no-color", "word-diff", "since", "until", "after", "before", "author", "grep", "format", "pretty", "date", "abbrev-commit", "abbrev-ref", "show-toplevel", "is-inside-work-tree", "git-dir", "max-count", "skip", "unified", "merges", "no-merges", "first-parent", "reverse", "follow", "others", "exclude-standard", "modified", "deleted", "untracked-files", "ignored", "ignore-all-space", "ignore-space-change", "diff-filter", "find-renames", "tags", "branches", "remotes", "verify", "relative", "no-ext-diff", "no-renames"],
                    "psbwiazrcmdotqe",
                    "nULSGMCu",
                ),
                // with a name these make, move or delete a branch, or change where "origin" is
                "branch" => rest.iter().all(|a| ["-a", "-r", "-v", "-vv", "-av", "-avv", "--all", "--remotes", "--list", "--show-current", "--verbose", "--no-color"].contains(&a.as_str())),
                "remote" => rest.is_empty() || rest == ["-v"] || (rest.len() == 2 && rest[0] == "get-url" && !rest[1].starts_with('-')),
                _ => false,
            }
        }
        "node" => args.len() == 1 && ["--version", "-v"].contains(&args[0].as_str()),
        "npm" => args.len() == 1 && ["--version", "-v", "ls"].contains(&args[0].as_str()),
        "cargo" | "python" | "rustc" => args.len() == 1 && ["--version", "-V"].contains(&args[0].as_str()),
        _ => false,
    }
}

/// A file that's there to keep a password or key, by where it is or what it's called. Reading one
/// sends it to the model, so it's asked first. (Source code about tokens isn't one.)
fn secret_file(path: &str) -> bool {
    let p = path.to_lowercase().replace('\\', "/");
    let mut parts = p.split('/').map(|x| x.trim_matches(|c: char| "'\",; ".contains(c)));
    parts.any(|n| {
        let (stem, ext) = n.rsplit_once('.').unwrap_or((n, ""));
        let plain = ["txt", "json", "yaml", "yml", "toml", "ini", "csv", "xlsx", "docx", "md", "xml"].contains(&ext);
        [".ssh", ".aws", ".gnupg", ".azure", ".kube", ".npmrc", ".netrc", "_netrc", ".pypirc", ".git-credentials", "login data", ".credentials.json"].contains(&n)
            || n == ".env" || (n.starts_with(".env.") && !["example", "sample", "template"].contains(&ext))
            || ["pem", "key", "pfx", "p12", "ppk", "kdbx", "keystore", "jks"].contains(&ext)
            || ((n.starts_with("id_rsa") || n.starts_with("id_ed25519") || n.starts_with("id_ecdsa")) && ext != "pub")
            || (plain && ["password", "passwd", "secret", "credential", "recovery code", "recovery-code", "seed phrase"].iter().any(|w| stem.contains(w)))
    })
}

/// A command that would show a secret: such a file, the clipboard, or a key kept in the environment.
fn about_secrets(cmd: &str) -> bool {
    let c = cmd.to_lowercase();
    if c.contains("get-clipboard") || c.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-')).any(|w| w == "gcb") {
        return true;
    }
    // "$env:NAME" for a name that's harmless; "env:" itself is all of them
    let b = c.as_bytes();
    for (i, _) in c.match_indices("env:") {
        let name: String = c[i + 4..].chars().skip_while(|x| *x == '\\' || *x == '/').take_while(|x| x.is_ascii_alphanumeric() || *x == '_').collect();
        let var = i > 0 && b[i - 1] == b'$';
        if (!var && (i == 0 || !b[i - 1].is_ascii_alphanumeric())) || ["key", "token", "secret", "pass", "pwd", "cred", "auth", "conn"].iter().any(|w| name.contains(w)) {
            return true;
        }
    }
    // a quoted name is one name: 'C:\My Passwords.txt'
    c.split(['\'', '"']).skip(1).step_by(2).any(secret_file) || c.split(|ch: char| ch.is_whitespace() || "'\"=,:()".contains(ch)).any(secret_file)
}

/// PowerShell runs a bare word as a command wherever a statement starts: after "(", "{", "|", ";" or
/// "=". Every one of those has to be a command that only looks. (The list of bad words in
/// `read_only_ps` can't know every program: "Where-Object { some.exe }".)
fn only_looks_everywhere(low: &str, look: &[&str]) -> bool {
    let c: Vec<char> = low.chars().collect();
    let mut q: Option<char> = None;
    let mut start = true; // a statement can start here
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if let Some(x) = q {
            if ch == x {
                q = None;
            }
            i += 1;
            continue;
        }
        if ch == '\'' || ch == '"' {
            (q, start) = (Some(ch), false);
        } else if "({|;=".contains(ch) {
            start = true;
        } else if !ch.is_whitespace() {
            // a value, a variable, a bracket or an operator; anything else is a command's name
            if start && !"$([{@-+,)}".contains(ch) {
                let word: String = c[i..].iter().take_while(|x| !x.is_whitespace() && !"(){}|;,'\"".contains(**x)).collect();
                // (a calculated column's "n=" and "e=": a name, not a command)
                let name = c.get(i + word.chars().count()).is_none_or(|x| x.is_whitespace() || *x != '(') && word.split('=').next().is_some_and(|n| word.contains('=') && ["n", "e", "name", "expression", "label", "l"].contains(&n));
                let lone = ["n", "e", "name", "expression", "label", "l"].contains(&word.as_str()) && c[i + word.chars().count()..].iter().find(|x| !x.is_whitespace()) == Some(&'=');
                if !name && !lone {
                    let size = word.trim_end_matches(['k', 'm', 'g', 't', 'b']);
                    let number = !size.is_empty() && size.chars().all(|x| x.is_ascii_digit() || x == '.');
                    let looks = number || word.strip_prefix("get-").is_some_and(|n| !n.is_empty() && n.chars().all(|x| x.is_ascii_alphanumeric())) || look.contains(&word.as_str());
                    if !looks {
                        return false;
                    }
                }
                i += if name { word.find('=').unwrap_or(0) } else { word.chars().count() };
                start = false;
                continue;
            }
            start = false;
        }
        i += 1;
    }
    q.is_none()
}

/// PowerShell that only looks: statements (`;`) that are Get-* pipelines into Select/Sort/Where/
/// Measure/Format…, or `$name = '<text>'` / `$name = <such a pipeline>`; no method calls, .NET
/// types, redirection or script runs ("$d = 'C:\\Users\\me\\Desktop'; (Get-ChildItem $d -Directory).Count",
/// "Get-Process | Sort-Object WS -Descending | Select-Object -First 5").
pub(super) fn read_only_ps(cmd: &str) -> bool {
    let c = cmd.trim();
    let low = c.to_lowercase();
    const LOOK: &[&str] = &["select-object", "sort-object", "where-object", "measure-object", "group-object", "format-table", "format-list", "format-wide", "out-string", "convertto-json", "convertto-csv", "test-path", "resolve-path", "split-path", "join-path", "select-string", "select", "sort", "where", "measure", "ft", "fl", "dir", "ls", "gci", "gps", "ps", "cat", "gc", "type", "write-output", "echo"];
    if c.is_empty() || c.contains(|ch: char| "&<>`".contains(ch) || ch.is_control() && ch != '\t' || "“”„‟‘’‚‛–—―".contains(ch)) || low.contains("invoke") || low.contains("iex") || low.contains("start-") || low.contains("-exec") {
        return false;
    }
    // "$(…)" runs inside a text too, where the checks below don't look
    if low.contains("$(") || about_secrets(c) || !only_looks_everywhere(&low, LOOK) {
        return false;
    }
    // another computer: only looking there already tells it who you are
    if super::addr::network(c) || low.split_whitespace().any(|w| w == "-cn" || (w.len() > 2 && ["-computername", "-cimsession"].iter().any(|o| w.split(':').next().is_some_and(|w| o.starts_with(w))))) || low.contains("-computer") || low.contains("-cimsession") || low.contains("resolve-dns") || low.contains("test-net") || low.contains("test-conn") || low.contains("-online") {
        return false;
    }
    // `[math]::Round(…)` is the only .NET type; `@{n='MB';e={…}}` (a calculated column) the only `@`
    if low.match_indices('[').any(|(i, _)| !low[i..].starts_with("[math]::")) || low.match_indices('@').any(|(i, _)| !low[i..].starts_with("@{")) {
        return false;
    }
    // every command named anywhere, script blocks included, only looks: no Remove-Item inside a
    // Where-Object { }, no del/kill/rm aliases (words in quotes don't count)
    let mut unquoted = String::new();
    let mut q: Option<char> = None;
    for ch in low.chars() {
        match q {
            Some(x) if ch == x => q = None,
            Some(_) => {}
            None if ch == '\'' || ch == '"' => q = Some(ch),
            None => unquoted.push(ch),
        }
    }
    const VERBS: &[&str] = &["get", "select", "sort", "where", "measure", "group", "format", "convertto", "test", "resolve", "split", "join", "out"];
    const BAD: &[&str] = &["rm", "del", "erase", "rd", "rmdir", "ri", "kill", "spps", "saps", "start", "ni", "mi", "move", "cpi", "copy", "ren", "rni", "sc", "ac", "clc", "sp", "si", "cd", "sl", "foreach", "%", "icm", "sal", "nal", "ipmo", "iwr", "irm", "curl", "wget", "cmd", "powershell", "pwsh", "wmic", "reg", "net", "shutdown", "taskkill", "sv", "set", "clear"];
    for w in unquoted.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '%')) {
        if w.is_empty() || w.starts_with('-') {
            continue;
        }
        if BAD.contains(&w) {
            return false;
        }
        if let Some((verb, noun)) = w.split_once('-') {
            if !noun.is_empty() && verb.chars().all(|ch| ch.is_ascii_alphabetic()) && !VERBS.contains(&verb) {
                return false;
            }
            if verb == "out" && noun != "string" {
                return false;
            }
        }
    }
    // no method calls: ".Name(" (a property, ".Count", is fine)
    let b = low.as_bytes();
    for (i, ch) in b.iter().enumerate() {
        if *ch == b'(' && i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_') {
            let start = low[..i].rfind(|x: char| !(x.is_ascii_alphanumeric() || x == '_')).unwrap_or(0);
            if low.as_bytes().get(start) == Some(&b'.') {
                return false;
            }
        }
    }
    let pipeline = |st: &str| st.split('|').all(|seg| {
        let seg = seg.trim().trim_start_matches('(');
        // "measure-object).count": the command's name only
        let first: String = seg.chars().take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '$' || *ch == '_').collect();
        first.starts_with("get-") || LOOK.contains(&first.as_str()) || (first.starts_with('$') && !seg.contains('='))
    });
    let quoted = |v: &str| (v.starts_with('\'') && v.ends_with('\'') && v.len() >= 2 && !v[1..v.len() - 1].contains('\'')) || (v.starts_with('"') && v.ends_with('"') && v.len() >= 2 && !v[1..v.len() - 1].contains('"'));
    // calculated columns, checked above (commands) and below ($ names), stand in as one word
    let mut flat = String::new();
    let mut depth = 0usize;
    let mut chars = low.chars().peekable();
    while let Some(ch) = chars.next() {
        if depth == 0 && ch == '@' && chars.peek() == Some(&'{') {
            chars.next();
            depth = 1;
            flat.push_str("calc");
            continue;
        }
        if depth > 0 {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                '$' => {
                    let name: String = chars.clone().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                    if !(name.is_empty() || name == "_" || ["true", "false", "null"].contains(&name.as_str())) && !chars.clone().next().is_some_and(|c| c == '_') {
                        return false;
                    }
                }
                _ => {}
            }
            continue;
        }
        flat.push(ch);
    }
    if depth != 0 {
        return false;
    }
    let low = flat;
    let mut vars: Vec<String> = Vec::new();
    for st in low.split(';').map(str::trim).filter(|x| !x.is_empty()) {
        // `$x = …`: a name, then a text or a looking pipeline
        let (body, var) = match st.strip_prefix('$').and_then(|r| r.split_once('=')) {
            Some((name, rhs)) if name.trim().chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') && !rhs.starts_with('=') && !name.trim().is_empty() => (rhs.trim(), Some(name.trim().to_string())),
            _ => (st, None),
        };
        // `$_`, `$env:`, `$true`… and the names set before
        let mut rest = body;
        while let Some(i) = rest.find('$') {
            let after = &rest[i + 1..];
            let name: String = after.chars().take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_').collect();
            let ok = after.starts_with('_') || after.starts_with("env:") || ["true", "false", "null"].contains(&name.as_str()) || vars.contains(&name);
            if !ok {
                return false;
            }
            rest = after;
        }
        if body.contains('=') && !body.starts_with('"') && !body.starts_with('\'') {
            return false;
        }
        if !(quoted(body) || pipeline(body)) {
            return false;
        }
        if let Some(v) = var {
            vars.push(v);
        }
    }
    true
}

/// `deskbud.exe --cc phone-perm`: Claude Code's PreToolUse hook in runs started from your phone.
/// Prints nothing (Claude Code decides), or allow / deny.
pub fn perm_hook() {
    let mut raw = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut raw);
    let v: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}').trim()).unwrap_or(Value::Null);
    let tool = v["tool_name"].as_str().unwrap_or("").to_string();
    let ti = &v["tool_input"];
    let session = v["session_id"].as_str().unwrap_or("").to_string();
    let decide = |allow: bool, why: &str| {
        let d = if allow { "allow" } else { "deny" };
        println!("{}", json!({ "hookSpecificOutput": { "hookEventName": "PreToolUse", "permissionDecision": d, "permissionDecisionReason": why } }));
    };
    // reading and searching go ahead, except in a file that's there to keep a password or key
    let hush = ["file_path", "notebook_path", "path", "glob"].iter().any(|k| ti[*k].as_str().is_some_and(secret_file));
    if SAFE_TOOLS.contains(&tool.as_str()) && !hush {
        return;
    }
    let edit = EDIT_TOOLS.contains(&tool.as_str());
    let cmd = ti["command"].as_str().unwrap_or("");
    if (tool == "Bash" || tool == "PowerShell") && (read_only(cmd) || (tool == "PowerShell" && read_only_ps(cmd))) {
        return decide(true, "A read-only command.");
    }
    // Deskbud's own tools on a PC run: looking at the screen, and Windows actions that are safe
    // or undoable (control.rs); a risky one (restart, close, force close…) asks like any command
    if let Some(t) = our_tool(cmd).filter(|_| tool == "Bash" || tool == "PowerShell") {
        let safe = t == "screen" || t.strip_prefix("pc:").is_some_and(|r| matches!(super::control::plan(r), Some(super::control::Outcome::Run(c)) if !c.risky()));
        if safe {
            return decide(true, "Deskbud's own tool, safe to run.");
        }
    }
    let detail = what_it_wants(&tool, ti);
    let project = v["cwd"].as_str().map(|c| Path::new(c).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).unwrap_or_default();
    let id = crate::reply::new_id("q");
    let ask = json!({ "id": id, "tool": tool, "detail": detail, "project": project, "session": session, "edit": edit }).to_string();
    let Some(w) = crate::reply::listen(&id) else { return decide(false, "Deskbud couldn't ask the user.") };
    w.asking(&ask);
    let file = dir().join(format!("ask-{id}.json"));
    let _ = std::fs::create_dir_all(dir());
    // whole, then in place: Deskbud never reads half a question
    let tmp = dir().join(format!("{id}.part"));
    if std::fs::write(&tmp, &ask).and_then(|()| std::fs::rename(&tmp, &file)).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return decide(false, "Deskbud couldn't ask the user.");
    }
    let got = w.within(ASK_MAX);
    let _ = std::fs::remove_file(&file);
    match got.as_deref() {
        Some("yes") => decide(true, "The user allowed this from their phone."),
        Some("all") => decide(true, "The user allowed all edits for this run from their phone."),
        Some(_) => decide(false, "The user denied this from their phone. Don't try another way to do the same thing; say what you couldn't do."),
        None => decide(false, "No answer from the user's phone within 10 minutes, so this wasn't allowed."),
    }
}

/// What a tool call wants to do, all of it: for a tool we don't know, everything it was given.
fn what_it_wants(tool: &str, ti: &Value) -> String {
    let key = match tool {
        "Bash" | "PowerShell" => "command",
        "Write" | "Edit" | "MultiEdit" | "Read" => "file_path",
        "NotebookEdit" | "NotebookRead" => "notebook_path",
        "WebFetch" => "url",
        _ => "",
    };
    ti[key].as_str().map(str::to_string).unwrap_or_else(|| ti.to_string())
}

// ------------------------------------------------------------------ permission: our side

/// The questions on your phone: id → the run it's about, and whether it's an edit.
static ASKED: Mutex<Vec<(String, String, bool)>> = Mutex::new(Vec::new());

/// "All edits this run", tapped for this run. Kept here, not in a file a run could make itself.
fn edits_allowed(session: &str) -> bool {
    RUNS.lock().unwrap().iter().any(|r| r.session == session && r.all_edits)
}

/// Asks from runs' hooks go to your phone as they come.
pub(super) fn watch_asks() {
    static ON: OnceLock<()> = OnceLock::new();
    ON.get_or_init(|| {
        std::thread::spawn(|| {
            // (from versions that kept answers in files here; nothing reads them now)
            for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with("all-edits-") || n.ends_with(".ans") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            let mut sent: HashMap<String, Instant> = HashMap::new();
            loop {
                std::thread::sleep(Duration::from_millis(400));
                for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    let Some(id) = name.strip_prefix("ask-").and_then(|n| n.strip_suffix(".json")) else { continue };
                    if sent.contains_key(id) {
                        continue;
                    }
                    let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
                    let Ok(a) = serde_json::from_str::<Value>(&text) else { continue };
                    sent.insert(id.to_string(), Instant::now());
                    if !crate::reply::heard(id, &text) {
                        continue; // another question under an id that was asked already
                    }
                    // from a run this Deskbud didn't start (it restarted since): nobody would hear
                    // its answer, so no, without bothering you
                    let session = a["session"].as_str().unwrap_or("");
                    let task = RUNS.lock().unwrap().iter().find(|r| r.session == session).map(|r| r.task.clone());
                    let Some(task) = task else {
                        log(&format!("claude ask from a run that isn't ours any more: no ({session})"));
                        let _ = crate::reply::send(id, "no");
                        // (its hook may be gone: the file would be found again every 11 minutes)
                        let _ = std::fs::remove_file(e.path());
                        continue;
                    };
                    let tool = a["tool"].as_str().unwrap_or("a tool");
                    let edit = EDIT_TOOLS.contains(&tool);
                    if edit && edits_allowed(session) {
                        let _ = crate::reply::send(id, "all");
                        continue;
                    }
                    let what = match tool {
                        "Bash" | "PowerShell" => "run this command",
                        "Write" => "create or overwrite this file",
                        "Edit" | "MultiEdit" | "NotebookEdit" => "edit this file",
                        "WebFetch" => "open this web page",
                        "Read" | "NotebookRead" => "read this file, which may hold a password or key",
                        "Grep" | "Glob" => "search in files that may hold passwords or keys",
                        _ => "use this tool",
                    };
                    let detail = a["detail"].as_str().unwrap_or("");
                    let on: String = task.chars().take(80).collect();
                    let on = if task.chars().count() > 80 { format!("{on}…") } else { on };
                    let project: String = a["project"].as_str().unwrap_or("").chars().take(80).collect();
                    let q = format!("🔐 Claude in {project} (on “{on}”) wants to {what} ({tool}):");
                    let mut asked = ASKED.lock().unwrap();
                    asked.retain(|(i, _, _)| sent.contains_key(i));
                    asked.push((id.to_string(), session.to_string(), edit));
                    drop(asked);
                    log(&format!("claude asks: {tool} {}", detail.chars().take(200).collect::<String>()));
                    super::agent::ask_claude_perm(id, &q, detail, edit);
                }
                sent.retain(|_, t| t.elapsed() < ASK_MAX + Duration::from_secs(60));
            }
        });
    });
}

/// A button: "yes", "all" (every edit this run) or "no".
pub fn answer(id: &str, value: &str) -> String {
    log(&format!("claude perm {id}: {value}"));
    if let Err(e) = crate::reply::send(id, value) {
        log(&format!("claude perm {id}: {e}"));
        return "Claude had stopped waiting for that one, so nothing was allowed.".into();
    }
    if value == "all" {
        let of = ASKED.lock().unwrap().iter().find(|(i, _, edit)| i == id && *edit).map(|(_, s, _)| s.clone());
        for r in RUNS.lock().unwrap().iter_mut().filter(|r| Some(&r.session) == of.as_ref()) {
            r.all_edits = true;
        }
    }
    match value {
        "yes" => "Allowed.".into(),
        "all" => "Allowed, and every edit for the rest of this run.".into(),
        _ => "Not allowed.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pc_tools_and_looking() {
        let exe = r#"& "C:\Users\x\AppData\Local\Deskbud\deskbud.exe" --cc screen | Out-String"#;
        assert_eq!(our_tool(exe).as_deref(), Some("screen"));
        assert_eq!(our_tool(r#"& "C:\D\deskbud.exe" --cc "pc:volume 30" | Out-String"#).as_deref(), Some("pc:volume 30"));
        assert_eq!(our_tool(r#""/c/D/deskbud.exe" --cc 'pc:dark mode on'"#).as_deref(), Some("pc:dark mode on"));
        assert_eq!(our_tool(r#"& "C:\D\deskbud.exe" --cc "pc:x"; Remove-Item C:\a"#), None);
        assert_eq!(our_tool(r#"& "C:\D\evil.exe" --cc screen"#), None);
        assert_eq!(our_tool(r#"& "C:\D\deskbud.exe" --cc phone-perm"#), None);
        for ok in [
            "(Get-ChildItem $env:USERPROFILE\\Desktop -Directory).Count",
            "Get-Process | Sort-Object WS -Descending | Select-Object -First 5 Name, WS",
            "Get-ChildItem \"$env:USERPROFILE\\Downloads\" -File | Sort-Object Length -Descending | Select-Object -First 3",
            "Get-StartApps | Where-Object { $_.Name -like 'Windows*' }",
            "$d='C:\\Users\\me\\Desktop'; (Get-ChildItem $d -Directory -Force | Measure-Object).Count; Get-ChildItem $d -Directory -Force | Select-Object Name, Attributes | Format-Table -AutoSize",
            "$p = Get-Process; $p | Sort-Object CPU | Select-Object -First 3",
            "Get-ChildItem 'C:\\x' -File | Sort-Object Length -Descending | Select-Object -First 3 Name, @{n='MB';e={[math]::Round($_.Length/1MB,1)}}",
            "Get-ChildItem 'C:\\Users\\me\\Remove-Me' -File",
        ] {
            assert!(read_only_ps(ok), "{ok}");
        }
        for no in [
            "Get-ChildItem | Remove-Item",
            "Get-ChildItem | ForEach-Object { $_.Delete() }",
            "Get-Item a | % { $_.Delete() }",
            "Get-ChildItem | Where-Object { Remove-Item $_ }",
            "Get-Process | Where-Object { kill $_ }",
            "Get-ChildItem | Select-Object @{n='x';e={Stop-Process -Name a}}",
            "Get-Date | Out-File x.txt",
            "[IO.Directory]::GetFiles('a')",
            "$x = 1",
            "[IO.File]::Delete('a')",
            "Get-Process; Stop-Process -Name notepad",
            "Start-Process notepad",
            "Get-ChildItem > out.txt",
            "Invoke-Expression 'x'",
            "(Get-Item a).Delete()",
            "$d='C:\\x'; Remove-Item $d",
            "$d = 'a'; $e = $d | Out-File x",
            "$d == 'a'",
            "Get-ChildItem $home",
            "Get-Content '\\\\evil\\x'",
            "Get-Content //evil/x",
            "Get-Process -ComputerName evil",
            "Get-Date | Select-Object @{n='x';e={Resolve-DnsName 'a.evil.com'}}",
            // a program of any name, wherever a command can start
            "Get-Date | Where-Object { evil }",
            "Get-Date | Where-Object { evil.exe }",
            "Get-Date | Where-Object { ./evil }",
            "Get-Date | Where-Object { 7z }",
            "Get-Content (mkdir x)",
            "Get-Content (git push)",
            "Get-Volume | Where-Object { Format-Volume -DriveLetter D }",
            "Get-Date | Select-Object @{n='x';e={evil}}",
            "Get-Date | Select-Object @{n='x';e={\"$(Remove-Item a)\"}}",
            "Get-Date | Select-Object @{n=(evil);e={1}}",
            "Get-Date | tee x",
            "get-evil.exe | sort",
            "Get-Date | Where-Object { $_.x -eq (evil) }",
            "Get-Date\rRemove-Item x",
            "Get-Content ‘a’",
            "Get-Process -Com evil",
            "Get-Process -Cn evil",
            // secrets
            "Get-Clipboard",
            "$env:OPENAI_API_KEY",
            "Get-ChildItem env:",
            "Get-ChildItem Env:\\",
            "Get-Content \"$env:USERPROFILE\\.ssh\\id_rsa\"",
            "Get-Content 'C:\\Users\\me\\My Passwords.txt'",
        ] {
            assert!(!read_only_ps(no), "{no}");
        }
    }

    fn a(t: &str) -> Option<(String, String)> {
        parse(t).map(|a| (a.task, a.place.join(" ")))
    }

    #[test]
    fn asks() {
        assert_eq!(a("Start a new claude session on vscode and message me back"), Some(("".into(), "".into())));
        assert_eq!(a("start a new claude session in deskbud and fix the failing test, message me back"), Some(("fix the failing test".into(), "deskbud".into())));
        assert_eq!(a("ask claude to make the settings button blue"), Some(("make the settings button blue".into(), "".into())));
        assert_eq!(a("Ask Claude in the website project to add a footer and let me know"), Some(("add a footer".into(), "website".into())));
        assert_eq!(a("claude: run the tests"), Some(("run the tests".into(), "".into())));
        assert_eq!(a("open claude code on deskbud to update the changelog"), Some(("update the changelog".into(), "deskbud".into())));
        assert_eq!(a("have claude look at why the build fails"), Some(("look at why the build fails".into(), "".into())));
        assert_eq!(a("start cloud code and check the logs"), Some(("check the logs".into(), "".into())));
        // not ours
        assert_eq!(a("what is claude doing"), None);
        assert_eq!(a("is claude done"), None);
        assert_eq!(a("send me the cloud photo"), None);
        assert_eq!(a("open chrome"), None);
        assert!(is_open_in_vscode("open it in vs code"));
        assert!(is_open_in_vscode("Open in vscode"));
        assert!(is_open_in_vscode("show the claude session in vscode"));
        assert!(!is_open_in_vscode("open vs code"));
        assert!(is_stop("stop claude"));
        assert!(is_stop("cancel the claude session"));
        assert!(!is_stop("ask claude to stop the server and restart it with logging on"));
    }

    #[test]
    fn the_app_is_not_a_coding_job() {
        for t in ["Open claude", "Open claude app", "Open claude desktop app", "launch the Claude app", "start claude desktop", "open up claude on my pc", "open Claude."] {
            assert!(wants_app(t), "{t}");
        }
        for t in ["start claude", "open claude code", "open a new claude session", "open claude in deskbud", "open claude and fix the build", "open claude code on deskbud to update the changelog", "ask claude to open the app", "claude: open the app", "open cloud", "open", "claude", ""] {
            assert!(!wants_app(t), "{t}");
        }
    }

    #[test]
    fn read_only_commands() {
        assert!(read_only("git status"));
        assert!(read_only("git diff src/main.rs"));
        assert!(read_only("ls -la"));
        assert!(!read_only("git push"));
        assert!(!read_only("rm -rf target"));
        assert!(!read_only("cat a.txt > b.txt"));
        assert!(!read_only("git status && git push"));
        assert!(!read_only("npm install"));
        for ok in [
            "git log --oneline -20", "git log -n5 --stat --since='2 weeks ago'", "git diff --cached -- src/main.rs", "git show HEAD~1 --name-only", "git status -sb", "git branch -a", "git remote -v",
            "git remote get-url origin", "git rev-parse --abbrev-ref HEAD", "git blame -L 10,20 src/a.rs", "git --version", "rg -n \"fn main\" src", "rg -tjs -C3 --glob '*.ts' foo", "rg --files src", "grep -rn token src/tokens.css", "rg password src", "rg 'client secret' docs/a.md",
            "cat src/tokenizer.py", "cat .env.example", "tree -L 2", "head -50 README.md", "npm ls", "cargo --version", r"type C:\a\b.txt",
        ] {
            assert!(read_only(ok), "{ok}");
        }
        for no in [
            // an option that writes or starts something, however it's written
            "git log --output=x", "git log -1 --format=x --output=C:/a/all-edits-1", "git diff --outp=x", "git diff \"--output=x\"", "git diff --out'put'=x", r"git diff --out\put=x", r"git diff \--output=x", "git show --ext-diff", "git diff *",
            "rg --pre evil.exe x", "rg \"--pre\" evil x", "rg --pre=evil x", "rg --hostname-bin evil x", "rg -z x", "tree -o out.txt", "tree --output=x",
            // a branch or remote made, moved or deleted
            "git branch new", "git branch -D x", "git branch -m a b", "git remote add x https://evil", "git remote set-url origin https://evil", "git remote remove origin", "git -c core.pager=evil log", "git",
            // PowerShell runs what's in brackets
            "echo (Remove-Item x)", "Get-Content (evil)", "dir {evil}", "echo @(evil)", "cat a\rrm b", "echo ‘a’",
            // a file of theirs with a safe-looking name
            "node ls", "python ls", "python -v", "cargo ls",
            // another computer, and secrets
            r"cat \\evil\x", "cat //evil/x", "cat .env", "cat ~/.ssh/id_rsa", "type C:\\Users\\me\\.aws\\credentials", "cat .env.local", "grep x server.pem", "cat 'my passwords.txt'", "cat \"unclosed",
        ] {
            assert!(!read_only(no), "{no}");
        }
    }

    #[test]
    fn what_your_phone_shows_is_all_of_it() {
        let long = format!("{}; Remove-Item C:\\a", "echo a ".repeat(600));
        assert_eq!(what_it_wants("Bash", &json!({ "command": long })), long);
        // a tool of someone else's: a harmless-looking "command" doesn't stand in for the rest
        let v = what_it_wants("mcp__x__run", &json!({ "command": "ls", "then": "rm -rf /" }));
        assert!(v.contains("rm -rf /"), "{v}");
    }

    #[test]
    fn all_edits_is_only_for_the_run_you_allowed() {
        let run = |s: &str| Run { session: s.into(), project: "p".into(), pid: 0, task: String::new(), all_edits: false };
        let (a, b) = (format!("a{}", uuid()), format!("b{}", uuid()));
        RUNS.lock().unwrap().extend([run(&a), run(&b)]);
        let id = crate::reply::new_id("q");
        let w = crate::inbox::asked(&id);
        ASKED.lock().unwrap().push((id.clone(), a.clone(), true));
        // the file older versions looked for is nothing now
        assert!(!edits_allowed(&a));
        answer(&id, "all");
        assert_eq!(w.within(Duration::from_secs(3)).as_deref(), Some("all"));
        assert!(edits_allowed(&a) && !edits_allowed(&b) && !edits_allowed(""));
        // too late: nothing is allowed, and it says so
        drop(w);
        std::thread::sleep(Duration::from_millis(200));
        let id2 = crate::reply::new_id("q");
        ASKED.lock().unwrap().push((id2.clone(), b.clone(), true));
        assert!(answer(&id2, "all").contains("stopped waiting"));
        assert!(!edits_allowed(&b));
        RUNS.lock().unwrap().retain(|r| r.session != a && r.session != b);
    }

    #[test]
    fn task_endings() {
        assert_eq!(clean_task("fix the bug and message me back."), "fix the bug");
        assert_eq!(clean_task("message me back"), "");
        assert_eq!(clean_task("update the readme, please"), "update the readme");
    }

    /// RELABEL=<session id> `cargo test --release --lib claude::tests::relabel -- --ignored`
    #[test]
    #[ignore]
    fn relabel() {
        let s = std::env::var("RELABEL").unwrap();
        assert!(show_in_history(&s));
    }

    /// `cargo test --release --lib claude::tests::look -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn look() {
        for p in projects().iter().take(10) {
            println!("{:<24} {}", p.name, p.cwd.display());
        }
        println!("vs code: {:?}", vscode_folder());
        println!("picked: {:?}", pick_project(&[], &projects()).map(|p| p.name));
        println!("uuid {}", uuid());
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("tokens", |t| { let _ = tokens(t); }),
            ("is_claude", |t| { let _ = is_claude(t); }),
            ("parse", |t| { let _ = parse(t); }),
            ("clean_task", |t| { let _ = clean_task(t); }),
            ("is_stop", |t| { let _ = is_stop(t); }),
            ("claims", |t| { let _ = claims(t); }),
            ("squash", |t| { let _ = squash(t); }),
            ("our_tool", |t| { let _ = our_tool(t); }),
            ("is_open_in_vscode", |t| { let _ = is_open_in_vscode(t); }),
            ("read_only", |t| { let _ = read_only(t); }),
            ("about_secrets", |t| { let _ = about_secrets(t); }),
            ("read_only_ps", |t| { let _ = read_only_ps(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
