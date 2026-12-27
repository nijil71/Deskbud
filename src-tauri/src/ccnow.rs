//! What each Claude Code session is doing right now, in words, for "/claude" on your phone (notify.rs).
//!
//! Optional (Settings → Alerts on my phone → "Answer /claude…"). Only while that's on (the `.on`
//! file below), the hooks (`deskbud --cc …`, cc.rs) keep one small file per session: the task you
//! gave it, the step it's on (the command it runs, with passwords and tokens masked; the file it
//! edits; what it searches for), its last few steps and its plan. Each file is overwritten as the
//! session goes, deleted when it ends, and all of them when the switch goes off.
//!
//! Two extras come from Claude Code's own transcript, read only when you ask: the session's title
//! and the last thing Claude said. That format isn't documented, so they quietly drop out if it
//! changes; everything else uses documented hook fields only.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("com.deskbud.app").join("claude-now")
}

fn on_flag() -> PathBuf {
    dir().join(".on")
}

/// Switched on in Settings? (The hook process can't read the encrypted Telegram settings, so the
/// switch leaves this file for it.)
pub fn enabled() -> bool {
    on_flag().exists()
}

/// On: start recording. Off: stop, and delete what was kept.
pub fn set_enabled(on: bool) {
    if on {
        let _ = std::fs::create_dir_all(dir());
        let _ = std::fs::write(on_flag(), b"");
    } else {
        let _ = std::fs::remove_dir_all(dir());
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ------------------------------------------------------------------ the record (pure)

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Step {
    pub text: String,
    /// the command, masked (shell steps only)
    pub detail: String,
    pub at: u64,
    /// 0 while it runs
    pub done: u64,
    /// Claude Code's tool_use_id: matches a step's start (PreToolUse) to its end (PostToolUse)
    pub id: String,
    /// run by an agent Claude started, not by the session itself
    pub agent: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Todo {
    pub id: String,
    pub text: String,
    /// pending | in_progress | completed
    pub status: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Session {
    pub session: String,
    pub project: String,
    pub cwd: String,
    pub transcript: String,
    /// working | waiting | done
    pub state: String,
    pub prompt: String,
    pub started: u64,
    pub stopped: u64,
    pub wait_msg: String,
    pub wait_at: u64,
    pub step: Option<Step>,
    /// finished steps, newest first
    pub recent: Vec<Step>,
    pub todos: Vec<Todo>,
    pub seen: u64,
    /// TaskCreate numbers its tasks 1, 2, 3… per session
    pub next_task: u32,
}

const RECENT: usize = 6;

/// Whitespace (newlines too) as single spaces.
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n.saturating_sub(1)).collect::<String>().trim_end())
    }
}

/// A path as you'd say it: relative to the session's folder when it's inside it.
fn rel_path(p: &str, cwd: &str) -> String {
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_string();
    let (p, c) = (norm(p), norm(cwd));
    if !c.is_empty() && p.len() > c.len() && p.get(..c.len()).is_some_and(|s| s.eq_ignore_ascii_case(&c)) && p.as_bytes()[c.len()] == b'/' {
        return p[c.len() + 1..].to_string();
    }
    // elsewhere: its last two parts are enough to recognise it
    let parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() > 3 {
        format!("…/{}", parts[parts.len() - 2..].join("/"))
    } else {
        p
    }
}

/// Names whose value is a secret: `GITHUB_TOKEN=…`, `--password …`, `api_key=…`.
fn secret_name(name: &str) -> bool {
    let n = name.trim_start_matches('-').to_ascii_lowercase().replace('-', "_");
    ["token", "secret", "password", "passwd", "pwd", "apikey", "api_key", "auth", "credential", "private_key", "access_key", "client_secret"]
        .iter()
        .any(|w| n.contains(w))
        || n == "key"
        || n.ends_with("_key")
}

/// Looks like a token on its own: known prefixes, JWTs, or a long run of letters and digits.
fn secret_value(v: &str) -> bool {
    let v = v.trim_matches(|c: char| "\"'`,;()[]{}".contains(c));
    let prefixed = ["ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "sk-", "sk_live_", "pk_live_", "xoxb-", "xoxp-", "AKIA", "eyJ", "glpat-", "npm_"]
        .iter()
        .any(|p| v.starts_with(p) && v.len() >= p.len() + 12);
    let long = v.len() >= 32
        && v.chars().all(|c| c.is_ascii_alphanumeric() || "-_+=/.".contains(c))
        && !v.contains("//")
        && v.chars().filter(|c| *c == '/').count() <= 1
        && v.chars().any(|c| c.is_ascii_digit())
        && v.chars().any(|c| c.is_ascii_alphabetic());
    prefixed || long
}

const MASK: &str = "•••";

/// A shell command with what looks secret masked: best effort, word by word. Pure (unit-tested).
pub fn redact(cmd: &str) -> String {
    let mut out = String::with_capacity(cmd.len());
    let mut mask_next = false;
    for (i, w) in cmd.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if w.is_empty() {
            continue;
        }
        if mask_next {
            mask_next = false;
            out.push_str(MASK);
            continue;
        }
        let lower = w.to_ascii_lowercase();
        // user:password@ in a URL
        if let Some(s) = w.find("://") {
            if let Some(at) = w[s + 3..].find('@') {
                if w[s + 3..s + 3 + at].contains(':') {
                    out.push_str(&format!("{}{MASK}{}", &w[..s + 3], &w[s + 3 + at..]));
                    continue;
                }
            }
        }
        // NAME=value, --name=value, "Authorization: Bearer …"
        if let Some((k, _)) = w.split_once('=') {
            if secret_name(k.trim_matches(|c: char| c == '"' || c == '\'')) {
                out.push_str(&format!("{k}={MASK}"));
                continue;
            }
        }
        if lower.trim_matches(|c: char| c == '"' || c == '\'') == "bearer" {
            out.push_str(w);
            mask_next = true;
            continue;
        }
        // --password value, -p value, --token value
        if w.starts_with('-') && !w.contains('=') && secret_name(w) && w.len() > 1 {
            out.push_str(w);
            mask_next = true;
            continue;
        }
        if secret_value(w) {
            out.push_str(MASK);
            continue;
        }
        out.push_str(w);
    }
    out
}

fn id_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// A tool call in words: (what it's doing, the command if it's a shell step). Pure (unit-tested).
pub fn step_text(tool: &str, input: &Value, cwd: &str) -> (String, String) {
    let s = |k: &str| input[k].as_str().unwrap_or("").trim().to_string();
    let path = |k: &str| rel_path(&s(k), cwd);
    let text = match tool {
        "Bash" | "PowerShell" => {
            let cmd = clip(&redact(&one_line(&s("command"))), 300);
            let d = one_line(&s("description"));
            let what = if d.is_empty() { "Running a command".to_string() } else { clip(&d, 140) };
            return (what, cmd);
        }
        "Read" => format!("Reading {}", path("file_path")),
        "NotebookRead" => format!("Reading {}", path("notebook_path")),
        "Edit" | "MultiEdit" => format!("Editing {}", path("file_path")),
        "Write" => format!("Writing {}", path("file_path")),
        "NotebookEdit" => format!("Editing {}", path("notebook_path")),
        "Grep" => {
            let mut t = format!("Searching for “{}”", clip(&s("pattern"), 80));
            if !s("path").is_empty() {
                t += &format!(" in {}", path("path"));
            }
            if !s("glob").is_empty() {
                t += &format!(" ({})", clip(&s("glob"), 40));
            }
            t
        }
        "Glob" => {
            let mut t = format!("Looking for files: {}", clip(&s("pattern"), 80));
            if !s("path").is_empty() {
                t += &format!(" in {}", path("path"));
            }
            t
        }
        "LS" => format!("Listing {}", path("path")),
        "WebSearch" => format!("Searching the web for “{}”", clip(&s("query"), 100)),
        "WebFetch" => {
            let u = s("url");
            let u = u.split_once("://").map(|(_, r)| r.to_string()).unwrap_or(u);
            format!("Reading {}", clip(u.split(['?', '#']).next().unwrap_or(""), 80))
        }
        "Task" | "Agent" => {
            let d = one_line(&s("description"));
            let kind = s("subagent_type");
            match (d.is_empty(), kind.is_empty() || kind == "general-purpose") {
                (true, _) => "Started an agent".to_string(),
                (false, true) => format!("Agent: {}", clip(&d, 120)),
                (false, false) => format!("Agent ({}): {}", clip(&kind, 30), clip(&d, 110)),
            }
        }
        "TodoWrite" | "TaskCreate" | "TaskUpdate" => "Updating its plan".to_string(),
        "TaskList" | "TaskGet" => "Checking its plan".to_string(),
        "EnterPlanMode" => "Planning".to_string(),
        "ExitPlanMode" => "Showing you its plan".to_string(),
        "AskUserQuestion" => {
            let q = input["questions"][0]["question"].as_str().map(one_line).unwrap_or_default();
            if q.is_empty() { "Asking you a question".to_string() } else { format!("Asking you: {}", clip(&q, 140)) }
        }
        "Skill" => format!("Using the {} skill", clip(&s("skill"), 40)),
        t if t.starts_with("mcp__") => {
            let mut parts = t.splitn(3, "__").skip(1);
            let server = parts.next().unwrap_or("");
            let name = parts.next().unwrap_or("").replace('_', " ");
            format!("Using {} ({})", clip(&name, 50), clip(server, 40))
        }
        "" => "Using a tool".to_string(),
        t => format!("Using {}", clip(t, 50)),
    };
    (text, String::new())
}

/// Its plan, from the plan tools' input: TodoWrite gives the whole list; TaskCreate / TaskUpdate one
/// task at a time (best effort: their ids are 1, 2, 3… in order).
fn update_plan(s: &mut Session, tool: &str, input: &Value) {
    match tool {
        "TodoWrite" => {
            if let Some(list) = input["todos"].as_array() {
                s.todos = list
                    .iter()
                    .enumerate()
                    .map(|(i, t)| Todo {
                        id: (i + 1).to_string(),
                        text: clip(&one_line(t["content"].as_str().or(t["activeForm"].as_str()).unwrap_or("")), 120),
                        status: t["status"].as_str().unwrap_or("pending").to_string(),
                    })
                    .filter(|t| !t.text.is_empty())
                    .collect();
            }
        }
        "TaskCreate" => {
            let text = one_line(input["subject"].as_str().or(input["description"].as_str()).unwrap_or(""));
            if !text.is_empty() {
                s.next_task += 1;
                s.todos.push(Todo { id: s.next_task.to_string(), text: clip(&text, 120), status: "pending".into() });
            }
        }
        "TaskUpdate" => {
            let id = id_of(&input["taskId"]);
            if let Some(i) = s.todos.iter().position(|t| t.id == id) {
                match input["status"].as_str() {
                    Some("deleted") => {
                        s.todos.remove(i);
                        return;
                    }
                    Some(st) => s.todos[i].status = st.to_string(),
                    None => {}
                }
                if let Some(sub) = input["subject"].as_str().filter(|x| !x.trim().is_empty()) {
                    s.todos[i].text = clip(&one_line(sub), 120);
                }
            }
        }
        _ => {}
    }
}

fn push_recent(s: &mut Session, st: Step) {
    if !st.id.is_empty() && s.recent.iter().any(|r| r.id == st.id) {
        return;
    }
    s.recent.insert(0, st);
    s.recent.truncate(RECENT);
}

/// One hook event into the session's record. Pure (unit-tested).
pub fn apply(s: &mut Session, event: &str, v: &Value, ts: u64) {
    let str_ = |k: &str| v[k].as_str().unwrap_or("").to_string();
    if s.session.is_empty() {
        s.session = str_("session_id");
    }
    if let Some(c) = v["cwd"].as_str().filter(|c| !c.is_empty()) {
        if s.cwd.is_empty() || event == "prompt" {
            s.cwd = c.to_string();
            s.project = crate::cc::project_name(Path::new(c));
        }
    }
    if let Some(t) = v["transcript_path"].as_str().filter(|t| !t.is_empty()) {
        s.transcript = t.to_string();
    }
    s.seen = s.seen.max(ts);
    let busy = s.state == "working" || s.state == "waiting";
    let tool = str_("tool_name");
    let id = str_("tool_use_id");
    let agent = v.get("agent_id").is_some_and(|a| !a.is_null());
    match event {
        "prompt" => {
            // a follow-up typed while it works is part of the same task
            if !busy {
                s.started = ts;
                s.step = None;
                s.recent.clear();
                s.todos.clear();
                s.next_task = 0;
            }
            s.state = "working".into();
            s.prompt = clip(&one_line(&str_("prompt")), 500);
            s.wait_msg.clear();
        }
        "pre" => {
            // the pre-tool hook runs in the background: its line can land after the step's end, or
            // after a later step's start; neither may bring an old step back
            if !id.is_empty() && s.recent.iter().any(|r| r.id == id) {
                return;
            }
            if s.step.as_ref().is_some_and(|st| ts < st.at) {
                return;
            }
            if !busy {
                if s.started == 0 || s.state == "done" {
                    s.started = ts;
                }
                s.state = "working".into();
            }
            if s.state == "waiting" {
                s.state = "working".into();
                s.wait_msg.clear();
            }
            update_plan(s, &tool, &v["tool_input"]);
            let (text, detail) = step_text(&tool, &v["tool_input"], &s.cwd);
            if let Some(mut prev) = s.step.take() {
                if prev.done == 0 {
                    prev.done = ts; // never heard it end (denied, or failed)
                }
                push_recent(s, prev);
            }
            s.step = Some(Step { text, detail, at: ts, done: 0, id, agent });
        }
        "tool" => {
            if s.state == "waiting" {
                s.state = "working".into();
                s.wait_msg.clear();
            }
            if let Some(st) = s.step.as_mut().filter(|st| !id.is_empty() && st.id == id) {
                st.done = ts;
            } else if let Some(r) = s.recent.iter_mut().find(|r| !id.is_empty() && r.id == id) {
                r.done = ts;
            } else {
                // its start never arrived: keep the end, so the list still has it
                update_plan(s, &tool, &v["tool_input"]);
                let (text, detail) = step_text(&tool, &v["tool_input"], &s.cwd);
                push_recent(s, Step { text, detail, at: ts, done: ts, id, agent });
            }
            // TaskCreate says which id it gave
            if tool == "TaskCreate" {
                let got = id_of(&v["tool_response"]["task"]["id"]);
                if !got.is_empty() {
                    let subject = one_line(v["tool_input"]["subject"].as_str().unwrap_or(""));
                    if let Some(t) = s.todos.iter_mut().rev().find(|t| t.text == clip(&subject, 120)) {
                        t.id = got;
                    }
                }
            }
        }
        "notify" => {
            let m = one_line(&str_("message"));
            // the idle reminder a minute after it stopped isn't something new
            if m.to_ascii_lowercase().contains("waiting for your input") {
                return;
            }
            s.state = "waiting".into();
            s.wait_msg = clip(&m, 300);
            s.wait_at = ts;
        }
        "stop" => {
            s.state = "done".into();
            s.stopped = ts;
            s.wait_msg.clear();
            if let Some(st) = s.step.as_mut() {
                if st.done == 0 {
                    st.done = ts;
                }
            }
        }
        _ => {}
    }
}

// ------------------------------------------------------------------ hook side

fn file_for(session: &str) -> Option<PathBuf> {
    let id: String = session.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(80).collect();
    (!id.is_empty()).then(|| dir().join(format!("{id}.json")))
}

/// Only one hook process changes a session's file at a time (the pre-tool hook runs in the
/// background, so the next step's start can race the last step's end).
struct Lock(PathBuf);

impl Lock {
    fn take(file: &Path) -> Option<Lock> {
        let p = file.with_extension("lock");
        for _ in 0..40 {
            if std::fs::OpenOptions::new().write(true).create_new(true).open(&p).is_ok() {
                return Some(Lock(p));
            }
            // left behind by a hook that was killed
            let old = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e > Duration::from_secs(3));
            if old {
                let _ = std::fs::remove_file(&p);
                continue;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        None
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// From the hook process (cc.rs hook_main), for prompt / pre / tool / notify / stop / end.
pub fn record(event: &str, input: &str) {
    if !enabled() {
        return;
    }
    let v: Value = serde_json::from_str(input.trim_start_matches('\u{feff}').trim()).unwrap_or(Value::Null);
    let Some(path) = file_for(v["session_id"].as_str().unwrap_or("")) else { return };
    if event == "end" {
        let _ = std::fs::remove_file(&path);
        return;
    }
    let Some(_lock) = Lock::take(&path) else { return };
    let mut s: Session = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    apply(&mut s, event, &v, now_ms());
    let Ok(json) = serde_json::to_vec(&s) else { return };
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

// ------------------------------------------------------------------ the report

/// From the transcript's last MB: (the session's title, the last thing Claude said). Undocumented
/// format: anything unexpected is simply left out.
fn transcript_extras(path: &str) -> (String, String) {
    let (mut title, mut said) = (String::new(), String::new());
    if path.is_empty() {
        return (title, said);
    }
    let Ok(mut f) = std::fs::File::open(path) else { return (title, said) };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let from = len.saturating_sub(1 << 20);
    if f.seek(SeekFrom::Start(from)).is_err() {
        return (title, said);
    }
    let mut buf = Vec::new();
    if f.take(1 << 20).read_to_end(&mut buf).is_err() {
        return (title, said);
    }
    let text = String::from_utf8_lossy(&buf);
    for line in text.lines().rev() {
        if !title.is_empty() && !said.is_empty() {
            break;
        }
        let Ok(r) = serde_json::from_str::<Value>(line) else { continue };
        match r["type"].as_str() {
            Some("ai-title") if title.is_empty() => title = one_line(r["aiTitle"].as_str().unwrap_or("")),
            Some("summary") if title.is_empty() => title = one_line(r["summary"].as_str().unwrap_or("")),
            Some("assistant") if said.is_empty() && r["isSidechain"].as_bool() != Some(true) => {
                let t: Vec<&str> = r["message"]["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|b| b["type"] == "text")
                    .filter_map(|b| b["text"].as_str())
                    .filter(|t| !t.trim().is_empty())
                    .collect();
                said = one_line(&t.join(" "));
            }
            _ => {}
        }
    }
    (title, said)
}

/// The last thing Claude said in the session, whole, line breaks kept (for "reply from my phone",
/// cc.rs, when Claude Code didn't send it with the hook). Same undocumented format: "" if unsure.
pub fn last_said(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if f.seek(SeekFrom::Start(len.saturating_sub(1 << 20))).is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    if f.take(1 << 20).read_to_end(&mut buf).is_err() {
        return String::new();
    }
    for line in String::from_utf8_lossy(&buf).lines().rev() {
        let Ok(r) = serde_json::from_str::<Value>(line) else { continue };
        if r["type"] != "assistant" || r["isSidechain"].as_bool() == Some(true) {
            continue;
        }
        let t: Vec<&str> = r["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
        if !t.is_empty() {
            return t.join("\n\n");
        }
    }
    String::new()
}

fn h(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn dur(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m {}s", s / 60, s % 60),
        _ => format!("{}h {}m", s / 3600, s % 3600 / 60),
    }
}

fn ago(ms: u64) -> String {
    let m = ms / 60_000;
    match m {
        0 => "just now".into(),
        1..=59 => format!("{m} min ago"),
        _ => format!("{}h {}m ago", m / 60, m % 60),
    }
}

/// Live sessions heard from this recently count; older ones were probably closed without a word.
const STALE_MS: u64 = 3 * 3600_000;
/// Finished ones show this long.
const DONE_MS: u64 = 2 * 3600_000;
/// Telegram allows 4096 characters a message; tags count against this budget too, so it's safe.
const BUDGET: usize = 3700;

/// Which sessions to show, waiting ones first, then working, then the two latest finished.
pub fn pick(all: &[Session], now: u64) -> Vec<Session> {
    let mut live: Vec<Session> = all.iter().filter(|s| (s.state == "working" || s.state == "waiting") && now.saturating_sub(s.seen) < STALE_MS).cloned().collect();
    live.sort_by_key(|s| (s.state != "waiting", std::cmp::Reverse(s.seen)));
    let mut done: Vec<Session> = all.iter().filter(|s| s.state == "done" && now.saturating_sub(s.stopped) < DONE_MS).cloned().collect();
    done.sort_by_key(|s| std::cmp::Reverse(s.stopped));
    live.extend(done.into_iter().take(2));
    live
}

/// Claude's words on one line, its `code` and **bold** shown as such (only where they pair up).
fn md_line(s: &str) -> String {
    let bold = |x: &str| {
        let p: Vec<&str> = x.split("**").collect();
        if p.len() % 2 == 0 { h(x) } else { p.iter().enumerate().map(|(i, t)| if i % 2 == 1 && !t.is_empty() { format!("<b>{}</b>", h(t)) } else { h(t) }).collect() }
    };
    let p: Vec<&str> = s.split('`').collect();
    if p.len() % 2 == 0 {
        return bold(s);
    }
    p.iter().enumerate().map(|(i, t)| if i % 2 == 1 && !t.is_empty() { format!("<code>{}</code>", h(t)) } else { bold(t) }).collect()
}

/// A command's first line, short; "…" when there's more.
fn short_cmd(d: &str) -> String {
    let lines: Vec<&str> = d.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let first = lines.first().copied().unwrap_or("");
    let c = clip(first, 80);
    if lines.len() > 1 && !c.ends_with('…') { format!("{c} …") } else { c }
}

/// "(3s)", or nothing for a step quicker than a second.
fn took(ms: u64) -> String {
    if ms < 1000 { String::new() } else { format!(" ({})", dur(ms)) }
}

/// One session, as HTML: what you asked and what Claude last said fold open on a tap. Pure
/// (unit-tested).
pub fn format_session(s: &Session, label: &str, title: &str, said: &str, now: u64) -> String {
    let mut out = match s.state.as_str() {
        "waiting" => format!("⏸ <b>{}</b> · needs you · {}", h(label), ago(now.saturating_sub(s.wait_at))),
        "working" => format!("▶️ <b>{}</b> · working{}", h(label), if s.started > 0 { format!(" · {}", dur(now.saturating_sub(s.started))) } else { String::new() }),
        _ => format!(
            "✅ <b>{}</b> · finished {}{}",
            h(label),
            ago(now.saturating_sub(s.stopped)),
            if s.started > 0 && s.stopped > s.started { format!(" · took {}", dur(s.stopped - s.started)) } else { String::new() }
        ),
    };
    if !title.is_empty() {
        out += &format!("\n<i>{}</i>", h(&clip(title, 90)));
    }
    if !s.prompt.is_empty() {
        out += &format!("\n\n💬 <b>You asked</b>\n<blockquote expandable>{}</blockquote>", h(&clip(&s.prompt, 600)));
    }
    let step_line = |st: &Step| {
        let l = h(&st.text);
        if st.agent { format!("[agent] {l}") } else { l }
    };
    let detail = |st: &Step| if st.detail.is_empty() { String::new() } else { format!("\n<code>{}</code>", h(&short_cmd(&st.detail))) };
    match s.state.as_str() {
        "waiting" => {
            out += &format!("\n\n✋ <b>Waiting for you</b>\n{}", h(&s.wait_msg));
            if let Some(st) = s.step.as_ref().filter(|st| st.done == 0) {
                out += &format!("\nWants to: {}{}", step_line(st), detail(st));
            }
        }
        "working" => match s.step.as_ref() {
            Some(st) if st.done == 0 => out += &format!("\n\n⚙️ <b>Now</b>{}\n{}{}", took(now.saturating_sub(st.at)), step_line(st), detail(st)),
            Some(st) => out += &format!("\n\n⚙️ <b>Now</b>{}\nThinking about the next step", took(now.saturating_sub(st.done))),
            None => out += "\n\n⚙️ <b>Now</b>\nThinking",
        },
        _ => {}
    }
    // the steps before this one (the finished current step heads the list once it's done)
    let mut before: Vec<&Step> = Vec::new();
    if let Some(st) = s.step.as_ref().filter(|st| st.done > 0) {
        before.push(st);
    }
    before.extend(s.recent.iter());
    if !before.is_empty() {
        out += if s.state == "done" { "\n\n🕘 <b>Last steps</b>" } else { "\n\n🕘 <b>Before that</b>" };
        for st in before.iter().take(4) {
            out += &format!("\n• {}{}", step_line(st), if st.done > st.at { took(st.done - st.at) } else { String::new() });
        }
    }
    if !s.todos.is_empty() {
        let done = s.todos.iter().filter(|t| t.status == "completed").count();
        out += &format!("\n\n📋 <b>Plan</b> · {done} of {} done", s.todos.len());
        // around the first unfinished one, six at most
        let first = s.todos.iter().position(|t| t.status != "completed").unwrap_or(s.todos.len());
        let start = first.saturating_sub(1).min(s.todos.len().saturating_sub(6));
        for t in s.todos.iter().skip(start).take(6) {
            let mark = match t.status.as_str() {
                "completed" => "✅",
                "in_progress" => "▶️",
                _ => "◻️",
            };
            out += &format!("\n{mark} {}", h(&clip(&t.text, 90)));
        }
    }
    if !said.is_empty() {
        out += &format!("\n\n🗨 <b>Claude said</b>\n<blockquote expandable>{}</blockquote>", md_line(&clip(said, 700)));
    }
    out
}

/// Several sessions of one project are told apart by their id's start.
fn labels(list: &[Session]) -> Vec<String> {
    list.iter()
        .map(|s| {
            let p = if s.project.is_empty() { "Claude".to_string() } else { s.project.clone() };
            if list.iter().filter(|o| o.project == s.project).count() > 1 {
                format!("{p} #{}", s.session.chars().take(4).collect::<String>())
            } else {
                p
            }
        })
        .collect()
}

/// The whole reply, from these sessions, under Telegram's limit. Pure (unit-tested).
pub fn format_report(list: &[Session], extras: &dyn Fn(&Session) -> (String, String), now: u64, clock: &str) -> String {
    if list.is_empty() {
        return format!("💤 No Claude Code sessions in the last 2 hours.\n<i>Updated {clock}</i>");
    }
    let live = list.iter().filter(|s| s.state != "done").count();
    let mut out = match live {
        0 => "<b>Claude</b>: nothing running right now".to_string(),
        1 => "<b>Claude</b>: 1 session".to_string(),
        n => format!("<b>Claude</b>: {n} sessions"),
    };
    let names = labels(list);
    let mut left = 0;
    for (i, s) in list.iter().enumerate() {
        let (title, said) = extras(s);
        let block = format_session(s, &names[i], &title, &said, now);
        if out.chars().count() + block.chars().count() + 2 > BUDGET {
            left = list.len() - i;
            break;
        }
        out += if i == 0 { "\n\n" } else { "\n\n──────────\n\n" };
        out += &block;
    }
    if left > 0 {
        out += &format!("\n\n…and {left} more");
    }
    out += &format!("\n\n<i>Updated {clock}</i>");
    out
}

fn clock() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

/// What "/claude" answers (HTML). Also tidies away files of sessions gone for a day.
pub fn report() -> String {
    let now = now_ms();
    let mut all = Vec::new();
    for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        match std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Session>(&b).ok()) {
            Some(s) if now.saturating_sub(s.seen) < 24 * 3600_000 => all.push(s),
            _ => {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    let list = pick(&all, now);
    let mut out = format_report(&list, &|s| transcript_extras(&s.transcript), now, &clock());
    if list.is_empty() && !crate::cc::hooks_installed() {
        out += "\n\nClaude Code isn't connected yet: on the PC, Settings → Claude Code.";
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn steps_read_like_a_sentence() {
        // a letter of two bytes just where the project folder's name would end
        assert!(rel_path("C:\\x\\Desé\\a.rs", "C:\\x\\Desk").ends_with("a.rs"));
        let cwd = "C:\\x\\Deskbud";
        assert_eq!(step_text("Read", &json!({"file_path":"C:\\x\\Deskbud\\src\\main.ts"}), cwd).0, "Reading src/main.ts");
        assert_eq!(step_text("Edit", &json!({"file_path":"c:/x/deskbud/src/panel/panel.ts"}), cwd).0, "Editing src/panel/panel.ts");
        assert_eq!(step_text("Write", &json!({"file_path":"D:\\other\\deep\\dir\\notes.md"}), cwd).0, "Writing …/dir/notes.md");
        assert_eq!(step_text("Grep", &json!({"pattern":"phoneReady","path":"C:\\x\\Deskbud\\src","glob":"*.ts"}), cwd).0, "Searching for “phoneReady” in src (*.ts)");
        assert_eq!(step_text("WebSearch", &json!({"query":"telegram bot api limits"}), cwd).0, "Searching the web for “telegram bot api limits”");
        assert_eq!(step_text("WebFetch", &json!({"url":"https://core.telegram.org/bots/api?x=1#send"}), cwd).0, "Reading core.telegram.org/bots/api");
        assert_eq!(step_text("Agent", &json!({"description":"Find the drop code","subagent_type":"Explore"}), cwd).0, "Agent (Explore): Find the drop code");
        assert_eq!(step_text("mcp__github__create_issue", &json!({}), cwd).0, "Using create issue (github)");
        let (t, d) = step_text("Bash", &json!({"command":"npm run release -- test\n  && echo ok","description":"Run local test release build"}), cwd);
        assert_eq!((t.as_str(), d.as_str()), ("Run local test release build", "npm run release -- test && echo ok"));
        assert_eq!(step_text("Bash", &json!({"command":"ls"}), cwd).0, "Running a command");
    }

    #[test]
    fn secrets_in_commands_are_masked() {
        assert_eq!(redact("curl -H \"Authorization: Bearer abc.def.ghi\" https://x"), "curl -H \"Authorization: Bearer ••• https://x");
        assert_eq!(redact("GITHUB_TOKEN=ghp_abcdefghijklmnop1234 gh pr list"), "GITHUB_TOKEN=••• gh pr list");
        assert_eq!(redact("mysql -u root --password hunter2 db"), "mysql -u root --password ••• db");
        assert_eq!(redact("tool --api-key=s3cr3t run"), "tool --api-key=••• run");
        assert_eq!(redact("git clone https://me:pw@github.com/a/b"), "git clone https://•••@github.com/a/b");
        assert_eq!(redact("echo sk-proj1234567890abcdef"), "echo •••");
        assert_eq!(redact("export X=1 && aZ09aZ09aZ09aZ09aZ09aZ09aZ09aZ09xx"), "export X=1 && •••");
        // ordinary things stay
        assert_eq!(redact("npm run release -- test"), "npm run release -- test");
        assert_eq!(redact("cargo test --manifest-path src-tauri/Cargo.toml -p deskbud"), "cargo test --manifest-path src-tauri/Cargo.toml -p deskbud");
        assert_eq!(redact("ls C:/Users/me/Projects/Deskbud/src"), "ls C:/Users/me/Projects/Deskbud/src");
    }

    fn ev(extra: Value) -> Value {
        let mut v = json!({"session_id":"abcd1234","cwd":"C:\\x\\Deskbud","transcript_path":"T"});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    }

    #[test]
    fn follows_a_task_step_by_step() {
        let mut s = Session::default();
        apply(&mut s, "prompt", &ev(json!({"prompt":"add a   phone tab\nplease"})), 1000);
        assert_eq!((s.state.as_str(), s.prompt.as_str(), s.project.as_str(), s.started), ("working", "add a phone tab please", "Deskbud", 1000));
        apply(&mut s, "pre", &ev(json!({"tool_name":"Read","tool_use_id":"t1","tool_input":{"file_path":"C:\\x\\Deskbud\\a.ts"}})), 2000);
        assert_eq!(s.step.as_ref().unwrap().text, "Reading a.ts");
        apply(&mut s, "tool", &ev(json!({"tool_name":"Read","tool_use_id":"t1","tool_input":{"file_path":"C:\\x\\Deskbud\\a.ts"}})), 2500);
        assert_eq!(s.step.as_ref().unwrap().done, 2500);
        apply(&mut s, "pre", &ev(json!({"tool_name":"Bash","tool_use_id":"t2","tool_input":{"command":"npm test","description":"Run tests"}})), 3000);
        assert_eq!(s.recent.len(), 1);
        assert_eq!(s.step.as_ref().unwrap().detail, "npm test");
        // a follow-up typed while it works doesn't start a new task
        apply(&mut s, "prompt", &ev(json!({"prompt":"also the docs"})), 3500);
        assert_eq!((s.started, s.recent.len()), (1000, 1));
        // the permission prompt for t2, then you allow it
        apply(&mut s, "notify", &ev(json!({"message":"Claude needs your permission to use Bash"})), 4000);
        assert_eq!(s.state, "waiting");
        apply(&mut s, "tool", &ev(json!({"tool_name":"Bash","tool_use_id":"t2","tool_input":{"command":"npm test"}})), 9000);
        assert_eq!(s.state, "working");
        // a late start of an earlier step never brings it back
        apply(&mut s, "pre", &ev(json!({"tool_name":"Read","tool_use_id":"t1","tool_input":{}})), 9500);
        assert_eq!(s.step.as_ref().unwrap().id, "t2");
        apply(&mut s, "stop", &ev(json!({})), 10_000);
        assert_eq!((s.state.as_str(), s.stopped), ("done", 10_000));
        // the idle reminder after it stopped changes nothing
        apply(&mut s, "notify", &ev(json!({"message":"Claude is waiting for your input"})), 70_000);
        assert_eq!(s.state, "done");
        // the next task starts clean
        apply(&mut s, "prompt", &ev(json!({"prompt":"next"})), 80_000);
        assert_eq!((s.started, s.recent.len(), s.step.is_none()), (80_000, 0, true));
    }

    #[test]
    fn keeps_its_plan() {
        let mut s = Session::default();
        apply(&mut s, "pre", &ev(json!({"tool_name":"TodoWrite","tool_use_id":"a","tool_input":{"todos":[
            {"content":"Write the code","status":"completed","activeForm":"Writing"},
            {"content":"Test it","status":"in_progress","activeForm":"Testing"},
            {"content":"Build","status":"pending","activeForm":"Building"}]}})), 1);
        assert_eq!(s.todos.iter().map(|t| t.status.as_str()).collect::<Vec<_>>(), ["completed", "in_progress", "pending"]);
        let mut s = Session::default();
        for (i, sub) in ["One", "Two"].iter().enumerate() {
            apply(&mut s, "pre", &ev(json!({"tool_name":"TaskCreate","tool_use_id":format!("c{i}"),"tool_input":{"subject":sub}})), 1 + i as u64);
        }
        apply(&mut s, "pre", &ev(json!({"tool_name":"TaskUpdate","tool_use_id":"u","tool_input":{"taskId":"1","status":"completed"}})), 5);
        apply(&mut s, "pre", &ev(json!({"tool_name":"TaskUpdate","tool_use_id":"v","tool_input":{"taskId":2,"status":"in_progress"}})), 6);
        assert_eq!(s.todos.iter().map(|t| (t.text.as_str(), t.status.as_str())).collect::<Vec<_>>(), [("One", "completed"), ("Two", "in_progress")]);
    }

    #[test]
    fn the_report_says_exactly_what_it_is_doing() {
        let mut s = Session::default();
        apply(&mut s, "prompt", &ev(json!({"prompt":"add a phone tab"})), 1000);
        apply(&mut s, "pre", &ev(json!({"tool_name":"Edit","tool_use_id":"e","tool_input":{"file_path":"C:\\x\\Deskbud\\src\\panel.ts"}})), 11_000);
        apply(&mut s, "tool", &ev(json!({"tool_name":"Edit","tool_use_id":"e","tool_input":{}})), 13_000);
        apply(&mut s, "pre", &ev(json!({"tool_name":"Bash","tool_use_id":"b","tool_input":{"command":"npm run release -- test","description":"Run local test release build"}})), 21_000);
        let r = format_report(&[s.clone()], &|_| ("Phone tab".into(), "Rust compiles <clean>.".into()), 121_000, "21:04:12");
        assert_eq!(
            r,
            "<b>Claude</b>: 1 session\n\n▶️ <b>Deskbud</b> · working · 2m 0s\n<i>Phone tab</i>\n\n💬 <b>You asked</b>\n<blockquote expandable>add a phone tab</blockquote>\n\n⚙️ <b>Now</b> (1m 40s)\nRun local test release build\n<code>npm run release -- test</code>\n\n🕘 <b>Before that</b>\n• Editing src/panel.ts (2s)\n\n🗨 <b>Claude said</b>\n<blockquote expandable>Rust compiles &lt;clean&gt;.</blockquote>\n\n<i>Updated 21:04:12</i>"
        );
        // waiting: what it wants to do
        let mut w = s.clone();
        apply(&mut w, "notify", &ev(json!({"message":"Claude needs your permission to use Bash"})), 61_000);
        let r = format_session(&w, "Deskbud", "", "", 121_000);
        assert!(r.starts_with("⏸ <b>Deskbud</b> · needs you · 1 min ago\n"), "{r}");
        assert!(r.contains("✋ <b>Waiting for you</b>\nClaude needs your permission to use Bash\nWants to: Run local test release build\n<code>npm run release -- test</code>"), "{r}");
        // done
        apply(&mut s, "stop", &ev(json!({})), 1_901_000);
        let r = format_session(&s, "Deskbud", "", "", 2_081_000);
        assert!(r.starts_with("✅ <b>Deskbud</b> · finished 3 min ago · took 31m 40s"), "{r}");
        assert!(r.contains("🕘 <b>Last steps</b>\n• Run local test release build (31m 20s)\n• Editing src/panel.ts (2s)"), "{r}");
        // a long script: its first line, short; Claude's `code` and **bold** shown as such
        assert_eq!(short_cmd("python - <<'EOF'\nimport sys\nEOF"), "python - <<'EOF' …");
        assert_eq!(md_line("Fixed **two** bugs in `a<b>.rs`"), "Fixed <b>two</b> bugs in <code>a&lt;b&gt;.rs</code>");
        assert_eq!(md_line("2*3 and a lone ` here"), "2*3 and a lone ` here");
        assert!(format_report(&[], &|_| (String::new(), String::new()), 0, "09:00:00").starts_with("💤 No Claude Code sessions"));
    }

    #[test]
    fn reads_the_title_and_last_words_from_the_transcript() {
        let p = std::env::temp_dir().join(format!("deskbud-tx-{}.jsonl", std::process::id()));
        let lines = [
            json!({"type":"ai-title","aiTitle":"Old title"}).to_string(),
            json!({"type":"assistant","message":{"content":[{"type":"text","text":"Earlier words"}]}}).to_string(),
            "not json at all".to_string(),
            json!({"type":"ai-title","aiTitle":"Phone status   for Claude"}).to_string(),
            json!({"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"Rust compiles.\nNow the log."},{"type":"tool_use","name":"Bash"}]}}).to_string(),
            json!({"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"an agent's words"}]}}).to_string(),
            json!({"type":"user","message":{"content":[{"type":"tool_result","content":"ok"}]}}).to_string(),
        ];
        std::fs::write(&p, lines.join("\n")).unwrap();
        assert_eq!(transcript_extras(&p.to_string_lossy()), ("Phone status for Claude".into(), "Rust compiles. Now the log.".into()));
        let _ = std::fs::remove_file(&p);
        assert_eq!(transcript_extras("C:/nowhere/at/all.jsonl"), (String::new(), String::new()));
    }

    /// The report from this PC's sessions, as /claude would send it (cargo test -- --ignored).
    #[test]
    #[ignore]
    fn prints_the_report_here() {
        println!("{}", report());
    }

    #[test]
    fn picks_live_first_and_stays_under_telegrams_limit() {
        let mk = |id: &str, state: &str, seen: u64| Session { session: id.into(), project: "P".into(), state: state.into(), seen, stopped: seen, started: 1, prompt: "x".repeat(500), ..Default::default() };
        let now = 10 * 3600_000;
        let all = vec![mk("a1", "done", now - 60_000), mk("b2", "working", now - 1000), mk("c3", "waiting", now - 5000), mk("d4", "working", now - 4 * 3600_000), mk("e5", "done", now - 3 * 3600_000)];
        let got: Vec<String> = pick(&all, now).into_iter().map(|s| s.session).collect();
        assert_eq!(got, ["c3", "b2", "a1"], "waiting, working, recent done; stale and old dropped");
        let many: Vec<Session> = (0..30).map(|i| mk(&format!("s{i:02}"), "working", now)).collect();
        let r = format_report(&many, &|_| ("t".repeat(200), "y".repeat(400)), now, "x");
        assert!(r.chars().count() < 4096, "{}", r.chars().count());
        assert!(r.contains("…and "), "says some were left out");
        assert!(r.contains("P #s00"), "same project told apart");
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("one_line", |t| { let _ = one_line(t); }),
            ("secret_name", |t| { let _ = secret_name(t); }),
            ("secret_value", |t| { let _ = secret_value(t); }),
            ("redact", |t| { let _ = redact(t); }),
            ("h", |t| { let _ = h(t); }),
            ("md_line", |t| { let _ = md_line(t); }),
            ("short_cmd", |t| { let _ = short_cmd(t); }),
            ("rel_path", |t| { let _ = rel_path(t, "C:\\Usé"); let _ = rel_path("C:\\Usér\\ß", t); let _ = clip(t, 7); let _ = step_text("Bash", &json!({ "command": t, "file_path": t }), t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
