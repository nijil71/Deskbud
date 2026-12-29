// Claude Code → buddy. Like clawd-on-desk / OpenPets: the buddy tells you when Claude finishes or
// needs you, so you can work in another window meanwhile.
//
// Claude Code hooks run `deskbud.exe --cc <prompt|stop|notify>` with the hook's JSON on stdin.
// That process never starts the app: it appends one line to claude-events.jsonl and exits
// (see main.rs). The running buddy tails the file and emits "claude-event" to the UI.
// No server, no port. "Connect Claude Code" in Settings adds the hooks to ~/.claude/settings.json.

use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

// PostToolUse ("tool") tells the buddy a session moved on after asking you for permission;
// SessionEnd ("end") drops a closed session from the "working / needs you" count.
// PreToolUse ("pre") says what it's about to do, as one word (see `activity`), so he can act it out.
const EVENTS: &[(&str, &str)] = &[
    ("UserPromptSubmit", "prompt"),
    ("Stop", "stop"),
    ("Notification", "notify"),
    ("PreToolUse", "pre"),
    ("PostToolUse", "tool"),
    ("SessionEnd", "end"),
];

/// What a tool call is, in one word the buddy can act out. Only this word is stored: never the
/// command, path or query. Pure (unit-tested).
pub fn activity(tool: &str, input: &Value) -> &'static str {
    match tool {
        "Read" | "NotebookRead" => "read",
        "Grep" | "Glob" | "LS" | "ToolSearch" => "search",
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => "edit",
        "TodoWrite" | "TaskCreate" | "TaskUpdate" | "ExitPlanMode" | "EnterPlanMode" => "plan",
        "WebFetch" | "WebSearch" => "web",
        "Task" | "Agent" => "agent",
        "Bash" | "PowerShell" => shell_activity(input["command"].as_str().unwrap_or("")),
        _ => "tool",
    }
}

/// A shell command, by its words: tests, builds, installs, git, or just running something.
fn shell_activity(cmd: &str) -> &'static str {
    let c = cmd.to_ascii_lowercase();
    // split into words on anything that isn't part of a word, so "npm run test:unit" has "test"
    let words: Vec<&str> = c.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')).filter(|w| !w.is_empty()).collect();
    let has = |w: &str| words.contains(&w);
    // a commit message can say anything ("add tests"): git first when the command starts with it
    if words.first().is_some_and(|w| *w == "git" || *w == "gh") {
        return "git";
    }
    if ["test", "tests", "jest", "vitest", "pytest", "mocha", "playwright", "ctest", "phpunit", "rspec"].iter().any(|w| has(w)) {
        return "test";
    }
    if ["install", "ci", "add"].iter().any(|w| has(w)) && ["npm", "pnpm", "yarn", "bun", "pip", "pip3", "uv", "cargo", "winget", "choco", "poetry"].iter().any(|w| has(w))
        || has("winget")
    {
        return "install";
    }
    if c.contains("&& git ") || c.contains("; git ") {
        return "git";
    }
    if ["build", "compile", "tsc", "make", "cmake", "msbuild", "webpack", "release", "bundle", "check", "clippy", "lint", "eslint"].iter().any(|w| has(w)) {
        return "build";
    }
    "run"
}

fn events_file() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("com.deskbud.app").join("claude-events.jsonl")
}

/// Append one already-shaped event line (Claude, Codex or Cursor) for the buddy to tail.
pub(crate) fn append_event(line: &Value) {
    let path = events_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
    crate::agentdesk::remember_day(line);
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ------------------------------------------------------------------ plan usage (status line)
//
// Optional (Settings → Claude Code → "Show my plan usage"). Claude Code's status line is the one
// documented place with your Pro / Max limits: it pipes `rate_limits.five_hour` and `.seven_day`
// ({ used_percentage, resets_at }) to the statusLine command on each response, plus session cost
// and context-window use when it has them. Ours, `deskbud.exe --cc status`, saves those numbers
// to claude-usage.json for the buddy, then prints a status line: yours, if you had one (we keep
// it and run it, so it keeps working), or a short usage line. Turning it off puts yours back.

fn usage_file() -> PathBuf {
    events_file().with_file_name("claude-usage.json")
}
fn prev_status_file() -> PathBuf {
    events_file().with_file_name("statusline-before-deskbud.json")
}

/// Session cost and context-window use, when the status line sent them. Either may be missing
/// (early in a session, or an older Claude Code).
fn session_meters(v: &Value) -> (Option<f64>, Option<Value>) {
    let cost = v["cost"]["total_cost_usd"].as_f64().filter(|c| c.is_finite() && *c >= 0.0);
    let cw = &v["context_window"];
    let pct = cw["used_percentage"].as_f64().filter(|p| p.is_finite()).map(|p| p.clamp(0.0, 100.0));
    let size = cw["context_window_size"].as_f64().filter(|n| n.is_finite() && *n > 0.0);
    let used = cw["total_input_tokens"].as_f64().filter(|n| n.is_finite() && *n >= 0.0);
    let context = if pct.is_some() || size.is_some() || used.is_some() {
        Some(json!({ "pct": pct, "size": size, "used": used }))
    } else {
        None
    };
    (cost, context)
}

/// The numbers we keep from one status-line call (None when Claude Code sent neither plan
/// limits nor session cost / context: not a subscriber, or no API response yet).
pub fn usage_from(input: &str, now: u64) -> Option<Value> {
    let v: Value = serde_json::from_str(input.trim_start_matches('\u{feff}').trim()).ok()?;
    let win = |k: &str| {
        let w = v.get("rate_limits")?.get(k)?;
        let pct = w["used_percentage"].as_f64()?;
        Some(json!({ "pct": pct.clamp(0.0, 100.0), "resets_at": w["resets_at"].as_f64().unwrap_or(0.0) }))
    };
    let (five, week) = (win("five_hour"), win("seven_day"));
    let (cost, context) = session_meters(&v);
    if five.is_none() && week.is_none() && cost.is_none() && context.is_none() {
        return None;
    }
    let mut out = json!({ "at": now, "five_hour": five, "seven_day": week });
    if let Some(c) = cost {
        out["cost_usd"] = json!(c);
    }
    if let Some(c) = context {
        out["context"] = c;
    }
    Some(out)
}

/// What our statusLine command prints when you had no status line of your own.
fn usage_line(u: &Value) -> String {
    let pct = |k: &str| u[k]["pct"].as_f64().map(|p| format!("{p:.0}%"));
    let mut parts = Vec::new();
    match (pct("five_hour"), pct("seven_day")) {
        (Some(f), Some(w)) => parts.push(format!("Claude plan: {f} of 5-hour window · {w} of week")),
        (Some(f), None) => parts.push(format!("Claude plan: {f} of 5-hour window")),
        (None, Some(w)) => parts.push(format!("Claude plan: {w} of week")),
        _ => {}
    }
    if let Some(c) = u["cost_usd"].as_f64() {
        parts.push(if c < 0.01 { format!("session ${c:.3}") } else { format!("session ${c:.2}") });
    }
    if let Some(p) = u["context"]["pct"].as_f64() {
        parts.push(format!("context {p:.0}%"));
    }
    parts.join(" · ")
}

/// When our status line last ran, and whether Claude Code sent plan limits with it. Tells "never
/// ran" (a Claude Code surface without status lines, like the VS Code panel) apart from "ran
/// without limits" (not a Pro / Max / Ultra plan, or no reply yet in that session).
fn seen_file() -> PathBuf {
    events_file().with_file_name("claude-statusline-seen.json")
}

fn status_hook(input: &str) -> String {
    let usage = usage_from(input, now_ms());
    let limits = usage.as_ref().is_some_and(|u| !u["five_hour"].is_null() || !u["seven_day"].is_null());
    let _ = std::fs::write(seen_file(), json!({ "at": now_ms(), "limits": limits }).to_string());
    if let Some(u) = &usage {
        let path = usage_file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // write then rename: the buddy never reads half a file
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, u.to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
    // your own status line, if you had one before
    let prev: Value = std::fs::read_to_string(prev_status_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    if let Some(cmd) = prev["command"].as_str() {
        return run_status_command(cmd, input);
    }
    usage.map(|u| usage_line(&u)).unwrap_or_default()
}

/// Run your previous statusLine command with the same input, the way Claude Code would have
/// (Git Bash if it's around, as Claude Code prefers on Windows; otherwise cmd).
fn run_status_command(cmd: &str, input: &str) -> String {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let bash = std::env::var("CLAUDE_CODE_GIT_BASH_PATH").ok().map(PathBuf::from).filter(|p| p.is_file()).or_else(|| {
        ["C:/Program Files/Git/bin/bash.exe", "C:/Program Files (x86)/Git/bin/bash.exe"].iter().map(PathBuf::from).find(|p| p.is_file())
    });
    let mut c = match &bash {
        Some(b) => {
            let mut c = Command::new(b);
            c.args(["-c", cmd]);
            c
        }
        None => {
            let mut c = Command::new("cmd");
            c.args(["/C", cmd]);
            c
        }
    };
    let child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn();
    let Ok(mut child) = child else { return String::new() };
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(input.as_bytes());
    }
    child.wait_with_output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// The latest plan usage Claude Code reported (None if never, or turned off).
pub fn usage() -> Option<Value> {
    std::fs::read_to_string(usage_file()).ok().and_then(|s| serde_json::from_str(&s).ok())
}

/// Why there may be no usage yet: when the status line last ran, with or without limits.
pub fn usage_seen() -> Value {
    let seen: Value = std::fs::read_to_string(seen_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    json!({ "installed": usage_installed(), "seen": seen })
}

fn is_our_status(root: &Value) -> bool {
    root["statusLine"]["command"].as_str().is_some_and(|c| c.contains(" --cc status") && c.to_ascii_lowercase().contains("deskbud"))
}

pub fn usage_installed() -> bool {
    settings_path().is_ok_and(|p| is_our_status(&read_settings(&p)))
}

/// Turn plan usage on (our statusLine, keeping yours to run) or off (yours back). Switching it off
/// here is remembered, so connecting Claude Code again or an update won't turn it back on.
pub fn set_usage(on: bool) -> Result<(), String> {
    set_usage_at(&settings_path()?, &prev_status_file(), on)?;
    let flag = usage_off_file();
    if on {
        let _ = std::fs::remove_file(&flag);
    } else {
        let _ = std::fs::write(&flag, "you switched plan usage off in Settings");
    }
    Ok(())
}

fn usage_off_file() -> PathBuf {
    events_file().with_file_name("plan-usage-off")
}

/// Claude Code is connected: plan usage comes with it, unless you've switched it off.
fn auto_usage_at(path: &Path, prev: &Path, off_flag: &Path) -> Result<(), String> {
    if off_flag.exists() || is_our_status(&read_settings(path)) {
        return Ok(());
    }
    set_usage_at(path, prev, true)
}

fn set_usage_at(path: &Path, prev_path: &Path, on: bool) -> Result<(), String> {
    let mut root: Value = match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => serde_json::from_str(&s)
            .map_err(|e| format!("~/.claude/settings.json isn't valid JSON ({e}); fix it first"))?,
        _ => json!({}),
    };
    if !root.is_object() {
        return Err("~/.claude/settings.json isn't a JSON object".into());
    }
    if on {
        if !is_our_status(&root) {
            // keep yours (if any) so ours can run it, and so turning off restores it exactly
            let prev = root.get("statusLine").cloned().unwrap_or(Value::Null);
            if let Some(dir) = prev_path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(prev_path, prev.to_string()).map_err(|e| e.to_string())?;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut ours = json!({ "type": "command", "command": format!("\"{}\" --cc status", exe.to_string_lossy().replace('\\', "/")) });
            if let Some(pad) = prev.get("padding") {
                ours["padding"] = pad.clone();
            }
            root["statusLine"] = ours;
        }
    } else if is_our_status(&root) {
        let prev: Value = std::fs::read_to_string(prev_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        if prev.is_object() {
            root["statusLine"] = prev;
        } else {
            root.as_object_mut().unwrap().remove("statusLine");
        }
        let _ = std::fs::remove_file(prev_path);
        if prev_path == prev_status_file() {
            let _ = std::fs::remove_file(usage_file()); // off means off: no stale numbers left behind
        }
    }
    write_settings(path, root)
}

// ------------------------------------------------------------------ approving from the bubble
//
// Optional (Settings → Claude Code). A PermissionRequest hook runs `deskbud.exe --cc perm` when
// Claude is about to ask you for permission. We show the request in the buddy's bubble and wait up
// to PERM_WAIT for Allow / Deny. Anything else (no answer, "Answer in terminal", the buddy not
// running) prints nothing, which Claude Code treats as "ask normally": the terminal prompt.
// We never answer on our own and never add "always allow" rules.

const PERM_EVENT: &str = "PermissionRequest";
/// How long the bubble waits; the hook's own timeout is a little longer so we always reply first.
/// Sent to your phone (you're away, notify.rs): up to PERM_PHONE_WAIT, then the terminal asks.
const PERM_WAIT: Duration = Duration::from_secs(60);
pub const PERM_PHONE_WAIT: Duration = Duration::from_secs(10 * 60);
const PERM_HOOK_TIMEOUT: u64 = 630;

/// The one thing that matters about a tool call: its command, file, address…
fn call_detail(ti: &Value) -> String {
    ["command", "file_path", "url", "path", "pattern", "query", "description"].iter().find_map(|k| ti[*k].as_str()).unwrap_or_default().to_string()
}

/// A fingerprint of a tool call, the same when it's asked about and when it has run, so an answer
/// given in Claude Code itself takes the right bubble down. (A permission request has no call id,
/// and a question comes back with your answers in it: so by the tool and its `call_detail`.)
fn call_id(v: &Value) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (v["tool_name"].as_str().unwrap_or(""), call_detail(&v["tool_input"])).hash(&mut h);
    format!("{:x}", h.finish())
}

/// Claude's own questions (AskUserQuestion): each with its choices. None: not in a shape we know, so
/// they're answered in Claude Code itself.
fn questions(v: &Value) -> Option<Value> {
    let l = v["tool_input"]["questions"].as_array().filter(|_| v["tool_name"] == "AskUserQuestion")?;
    let text = |x: &Value, n: usize| x.as_str().map(|t| t.trim().chars().take(n).collect::<String>()).filter(|t| !t.is_empty());
    let mut seen = std::collections::HashSet::new();
    let out: Vec<Value> = l.iter().filter_map(|q| {
        // the answer goes back under the question's exact words, so those come whole or not at all
        let ask = q["question"].as_str().filter(|t| !t.trim().is_empty() && t.chars().count() <= 1500 && seen.insert(t.to_string()))?;
        let opts: Vec<Value> = q["options"].as_array()?.iter().map(|o| {
            let label = o["label"].as_str().filter(|t| !t.trim().is_empty() && t.chars().count() <= 200)?;
            Some(json!({ "label": label, "about": text(&o["description"], 250).unwrap_or_default() }))
        }).collect::<Option<_>>()?;
        (1..=8).contains(&opts.len()).then(|| json!({ "ask": ask, "options": opts, "many": q["multiSelect"].as_bool() == Some(true) }))
    }).collect();
    (!out.is_empty() && out.len() == l.len() && out.len() <= 6).then(|| json!(out))
}

/// What an edit changes: the old lines, then the new ones, all of them (a huge one is cut in
/// `perm_request_for`, which then offers no Allow). With it, the fields it covers: whatever else is in
/// the call is shown next to it. Empty when it isn't an edit, or one in a shape we don't know.
fn edit_preview(tool: &str, ti: &Value) -> (String, &'static [&'static str]) {
    let marked = |s: &str, m: &str| s.lines().map(|l| format!("{m} {l}\n")).collect::<String>();
    let diff = |e: &Value| -> Option<String> {
        let every = if e["replace_all"] == true { "(every match)\n" } else { "" };
        Some(format!("{every}{}{}", marked(e["old_string"].as_str()?, "-"), marked(e["new_string"].as_str()?, "+")))
    };
    const EDIT: &[&str] = &["old_string", "new_string", "replace_all"];
    if let Some(d) = diff(ti) {
        return (d, EDIT);
    }
    if let Some(edits) = ti["edits"].as_array().filter(|l| !l.is_empty()) {
        let known = edits.iter().all(|e| e.as_object().is_some_and(|o| o.keys().all(|k| EDIT.contains(&k.as_str()))));
        if let Some(all) = edits.iter().map(diff).collect::<Option<Vec<_>>>().filter(|_| known) {
            return (all.join("---\n"), &["edits"]);
        }
    }
    if matches!(tool, "Write" | "NotebookEdit") {
        for (k, shown) in [("content", &["content"]), ("new_source", &["new_source"]), ("new_string", &["new_string"])] {
            if let Some(c) = ti[k].as_str() {
                return (if c.is_empty() { "+ (nothing: it ends up empty)\n".into() } else { marked(c, "+") }, shown);
            }
        }
    }
    // Codex apply_patch sends the patch as tool_input.command
    if tool == "apply_patch" {
        for (k, shown) in [("command", &["command"]), ("patch", &["patch"])] {
            if let Some(p) = ti[k].as_str() {
                return (p.to_string(), shown);
            }
        }
    }
    (String::new(), &[])
}

/// What the bubble shows for a permission request: the tool, the command or path, and for edits a short diff.
pub(crate) fn perm_request(input: &str, id: &str, ts: u64) -> Value {
    perm_request_for(input, id, ts, "claude")
}

pub(crate) fn perm_request_for(input: &str, id: &str, ts: u64, agent: &str) -> Value {
    let v: Value = serde_json::from_str(input.trim_start_matches('\u{feff}').trim()).unwrap_or(Value::Null);
    let tool = v["tool_name"].as_str().or_else(|| v["tool"].as_str()).unwrap_or("a tool").to_string();
    // (Cursor sends an MCP tool's input as JSON text; a shell command comes without any tool_input)
    let read = v["tool_input"].as_str().and_then(|s| serde_json::from_str::<Value>(s).ok()).filter(Value::is_object);
    let own = v["tool_input"].as_object().map(|_| &v["tool_input"]).or(read.as_ref());
    let ti = own.unwrap_or(&v);
    let (preview, covered) = edit_preview(&tool, ti);
    // the one thing that matters first: the command, the file, the address…
    let main = ["plan", "command", "file_path", "path", "notebook_path", "url", "pattern", "query", "description"].into_iter()
        .filter(|k| !covered.contains(k) && (*k != "plan" || tool == "ExitPlanMode"))
        .find_map(|k| ti[k].as_str().filter(|s| !s.trim().is_empty()).map(|s| (k, s.trim().to_string())));
    let (first, mut detail) = main.unwrap_or(("", if tool == "apply_patch" { "patch".into() } else { String::new() }));
    // …then everything else in the call, or an email tool would ask without saying to whom. Left out:
    // what changes nothing about a shell command, and switches that are off.
    let shell = matches!(tool.as_str(), "Bash" | "PowerShell" | "Shell");
    let dull = |k: &str, x: &Value| x.is_null()
        || (shell && ["description", "timeout", "run_in_background"].contains(&k))
        || (k == "planFilePath" && tool == "ExitPlanMode")
        || (x == false && ["replace_all", "dangerouslyDisableSandbox"].contains(&k));
    if tool != "AskUserQuestion" { // (its choices are the buttons, see `questions`)
        for (k, x) in own.and_then(|o| o.as_object()).into_iter().flatten() {
            if k != first && !covered.contains(&k.as_str()) && !dull(k, x) {
                let x = x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string());
                detail += &format!("{}{k}: {x}", if detail.is_empty() { "" } else { "\n" });
            }
        }
        if let (None, Some(s)) = (own, v["tool_input"].as_str()) {
            detail = s.to_string(); // not JSON after all
        }
    }
    // the whole thing, so what you allow is what you saw; only a huge one is cut, and says so
    // (the bubble then offers no Allow: that one is answered in the terminal)
    const MAX: usize = 4000;
    let shown = if preview.is_empty() { detail.clone() } else { format!("{detail}\n{preview}") };
    let cut = shown.chars().count() > MAX;
    let detail: String = detail.chars().take(MAX).collect();
    let preview: String = preview.chars().take(MAX).collect();
    let cwd = v["cwd"].as_str().or_else(|| v["workspace_roots"].as_array().and_then(|a| a.first()).and_then(|x| x.as_str()));
    let project = cwd.map(|c| project_name(Path::new(c))).unwrap_or_default();
    let session = v["session_id"].as_str().or_else(|| v["conversation_id"].as_str()).unwrap_or("");
    let mut out = json!({
        "kind": "perm", "id": id, "tool": tool, "detail": detail, "project": project,
        "session": session, "ts": ts, "agent": agent, "call": call_id(&v),
    });
    if let Some(a) = v["agent_id"].as_str() { out["sub"] = json!(a); }
    if !preview.is_empty() {
        out["preview"] = json!(preview);
    }
    if cut { out["cut"] = json!(true); }
    if let Some(q) = questions(&v) { out["questions"] = q; }
    out
}

/// How a request ended, for the event log: "allow", "deny", or "cancel" when nobody answered in time
/// or you chose to answer in the terminal. `no:…` and `answers:…` count too, once those answers exist.
pub(crate) fn perm_event(answer: Option<&str>) -> &'static str {
    match answer {
        Some(a) if a == "yes" || a.starts_with("answers:") => "allow",
        Some(a) if a == "no" || a.starts_with("no:") => "deny",
        _ => "cancel",
    }
}

/// The same, for a request whose answer may not fit it: a bare yes to a question allows nothing, and the
/// terminal asks again.
fn perm_ended(answer: Option<&str>, input: &str) -> &'static str {
    if perm_output(answer, input).is_some() { perm_event(answer) } else { "cancel" }
}

/// The hook's stdout for an answer, or None to let Claude Code ask in the terminal.
/// `input`: the request itself. "answers:{question: answer}" are your picks, "no:<words>" is a no with
/// what Claude should do instead.
fn perm_output(answer: Option<&str>, input: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(input.trim_start_matches('\u{feff}').trim()).unwrap_or(Value::Null);
    let (asks, plan) = (v["tool_name"] == "AskUserQuestion", v["tool_name"] == "ExitPlanMode");
    let decision = match answer? {
        // a bare yes would tell Claude you answered with nothing
        "yes" if asks => return None,
        // (Claude Code wants a plan's own input back with the yes)
        "yes" if plan => json!({ "behavior": "allow", "updatedInput": v["tool_input"] }),
        "yes" => json!({ "behavior": "allow" }),
        "no" => json!({ "behavior": "deny", "message": "The user denied this from Deskbud." }),
        a => if let Some(p) = a.strip_prefix("answers:").filter(|_| asks) {
            let picks: Value = serde_json::from_str(p).ok().filter(Value::is_object)?;
            // every question answered, or it's asked again in Claude Code
            if !questions(&v)?.as_array()?.iter().all(|q| picks[q["ask"].as_str().unwrap_or_default()].as_str().is_some_and(|a| !a.trim().is_empty())) {
                return None;
            }
            let mut ti = v["tool_input"].clone();
            ti["answers"] = picks;
            json!({ "behavior": "allow", "updatedInput": ti })
        } else if let Some(why) = a.strip_prefix("no:") {
            json!({ "behavior": "deny", "message": format!("The user said no to this, and wrote: {}", why.trim()) })
        } else {
            return None;
        },
    };
    Some(json!({ "hookSpecificOutput": { "hookEventName": PERM_EVENT, "decision": decision } }))
}

fn perm_hook(input: &str) {
    perm_hook_for(input, "claude");
}

/// The events log only names a request (the inbox has all of it): its first line.
fn log_line(req: &Value) -> &str {
    req["detail"].as_str().and_then(|d| d.lines().next()).unwrap_or("")
}

/// Show the request in the buddy's bubble and wait. Prints Claude/Codex PermissionRequest JSON,
/// or nothing so the agent asks in its own UI.
pub(crate) fn perm_hook_for(input: &str, agent: &str) {
    if !crate::inbox::buddy_running() {
        return;
    }
    let id = format!("p{:x}{:04x}", now_ms(), std::process::id() & 0xffff);
    let req = perm_request_for(input, &id, now_ms(), agent);
    if crate::inbox::post(&req).is_err() {
        return;
    }
    append_event(&json!({
        "event": "perm", "id": id, "agent": agent, "project": req["project"], "session": req["session"],
        "tool": req["tool"], "detail": log_line(&req), "cut": req["cut"], "ts": req["ts"], "win": 0,
    }));
    let got = crate::inbox::wait_answer_or_phone(&id, PERM_WAIT, PERM_PHONE_WAIT);
    if got.is_none() {
        let _ = crate::inbox::post(&json!({ "kind": "cancel", "id": id, "ts": now_ms() }));
    }
    append_event(&json!({
        "event": perm_ended(got.as_deref(), input), "id": id, "agent": agent, "project": req["project"], "session": req["session"], "ts": now_ms(),
    }));
    if let Some(out) = perm_output(got.as_deref(), input) {
        println!("{out}");
    }
}

/// Cursor beforeShellExecution / beforeMCPExecution: wait for Allow / Deny, else "ask".
pub(crate) fn cursor_perm_hook(input: &str) {
    let ask = json!({ "permission": "ask" });
    if !crate::inbox::buddy_running() {
        println!("{ask}");
        return;
    }
    let id = format!("p{:x}{:04x}", now_ms(), std::process::id() & 0xffff);
    let req = perm_request_for(input, &id, now_ms(), "cursor");
    if crate::inbox::post(&req).is_err() {
        println!("{ask}");
        return;
    }
    append_event(&json!({
        "event": "perm", "id": id, "agent": "cursor", "project": req["project"], "session": req["session"],
        "tool": req["tool"], "detail": log_line(&req), "cut": req["cut"], "ts": req["ts"], "win": 0,
    }));
    let got = crate::inbox::wait_answer_or_phone(&id, PERM_WAIT, PERM_PHONE_WAIT);
    if got.is_none() {
        let _ = crate::inbox::post(&json!({ "kind": "cancel", "id": id, "ts": now_ms() }));
    }
    append_event(&json!({
        "event": perm_event(got.as_deref()), "id": id, "agent": "cursor", "project": req["project"], "session": req["session"], "ts": now_ms(),
    }));
    let out = match got.as_deref() {
        Some("yes") => json!({ "permission": "allow" }),
        Some("no") => json!({ "permission": "deny", "user_message": "Denied from Deskbud.", "agent_message": "The user denied this from Deskbud." }),
        // a no from your phone, with what to do instead
        Some(a) if a.starts_with("no:") => json!({ "permission": "deny", "user_message": "Denied from Deskbud.", "agent_message": format!("The user said no to this, and wrote: {}", a[3..].trim()) }),
        _ => ask,
    };
    println!("{out}");
}

// ------------------------------------------------------------------ replying from your phone
//
// Optional (Settings → Alerts on my phone → "Reply to Claude from my phone"). A second Stop hook,
// `deskbud --cc reply`: while you're away it sends Claude's last message to your phone and waits.
// What you reply goes back as the Stop hook's documented "block" decision, whose reason Claude
// takes as its next instruction: the same session carries on, in the window you left it in.

/// The longest Claude waits for you. The hook's own timeout is a little longer, so it always ends
/// the wait itself (and tells your phone) rather than being killed.
pub const REPLY_WAIT: Duration = Duration::from_secs(8 * 3600);
const REPLY_HOOK_TIMEOUT: u64 = 8 * 3600 + 120;
/// The buddy says within this whether it sent it to your phone; until then the session waits.
const REPLY_DECIDE: Duration = Duration::from_secs(6);

/// What Claude reads as the Stop hook's reason.
pub fn reply_reason(text: &str) -> String {
    format!("The user replied to you from their phone (Deskbud passed it on from Telegram). Treat it as their next message:\n\n{text}")
}

/// Claude's last message: from the hook's input when Claude Code sends it, else the transcript.
fn last_said(v: &Value) -> String {
    match v["last_assistant_message"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => s.to_string(),
        None => crate::ccnow::last_said(v["transcript_path"].as_str().unwrap_or("")),
    }
}

fn reply_hook(input: &str) {
    if std::env::var_os("DESKBUD_PHONE_RUN").is_some() { return; } // a run from the phone sends its own answer
    // at the desk, or not switched on: Claude Code stops at once, as it would without us
    if !crate::inbox::reply_armed() || !crate::inbox::buddy_running() {
        return;
    }
    let v: Value = serde_json::from_str(input.trim_start_matches('\u{feff}').trim()).unwrap_or(Value::Null);
    let session = v["session_id"].as_str().unwrap_or("").to_string();
    let id = format!("r{:x}{:04x}", now_ms(), std::process::id() & 0xffff);
    let project = v["cwd"].as_str().map(|c| project_name(Path::new(c))).unwrap_or_default();
    let item = json!({ "kind": "reply", "id": id, "session": session, "project": project, "said": last_said(&v), "ts": now_ms() });
    if crate::inbox::post(&item).is_err() {
        return;
    }
    match crate::inbox::wait_reply(&id, REPLY_DECIDE, REPLY_WAIT) {
        crate::inbox::Reply::Say(text) => {
            // as if you'd typed it: the buddy, "/claude" and "Claude finished" see a new prompt
            let mut prompt = json!({ "session_id": session, "prompt": text, "from_phone": true });
            for k in ["cwd", "transcript_path"] {
                if let Some(s) = v[k].as_str() {
                    prompt[k] = json!(s);
                }
            }
            record_event("prompt", &prompt.to_string());
            println!("{}", json!({ "decision": "block", "reason": reply_reason(&text) }));
        }
        // the phone message says so
        crate::inbox::Reply::TimedOut => {
            let _ = crate::inbox::post(&json!({ "kind": "cancel", "id": id, "ts": now_ms() }));
        }
        crate::inbox::Reply::Ended => {}
    }
}

/// Hook mode: record the event and return. Never prints (Claude Code would show it),
/// except the permission and reply hooks, whose stdout is their answer.
pub fn hook_main(event: &str) {
    if event == "phone-perm" { crate::ai::claude::perm_hook(); return; }
    if event == "screen" || event.starts_with("pc:") { crate::ai::claude::tool_cli(event); return; }
    if event == "status" {
        let mut raw = Vec::new();
        let _ = std::io::stdin().take(1 << 20).read_to_end(&mut raw);
        let out = status_hook(&String::from_utf8_lossy(&raw));
        let _ = std::io::stdout().write_all(out.as_bytes());
        return;
    }
    if event == "perm" {
        let mut raw = Vec::new();
        let _ = std::io::stdin().take(1 << 20).read_to_end(&mut raw);
        perm_hook(&String::from_utf8_lossy(&raw));
        return;
    }
    let mut raw = Vec::new();
    let _ = std::io::stdin().take(1 << 20).read_to_end(&mut raw);
    let input = String::from_utf8_lossy(&raw);
    if event == "reply" {
        reply_hook(&input);
        return;
    }
    record_event(event, &input);
}

/// One hook event: a line for the buddy, and the "/claude" record.
fn record_event(event: &str, input: &str) {
    let mut line = event_line(event, input, now_ms());
    // which one it is: its name, and the Claude app's id for it (one window holds all of the app's
    // sessions, so "Go to it" needs more than the window)
    if matches!(event, "prompt" | "stop" | "notify") {
        if let Some((host, title)) = crate::ai::sessions::place(line["session"].as_str().unwrap_or("")) {
            if !host.is_empty() { line["host"] = json!(host); }
            if !title.is_empty() { line["title"] = json!(title); }
        }
    }
    let path = events_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        // one write, so two hooks at once (the background pre-tool hook and the next one) can't
        // interleave their lines; `writeln!` writes in pieces
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
    crate::agentdesk::remember_day(&line);
    // what it's doing, in words, for "/claude" on your phone (only while that's switched on)
    crate::ccnow::record(event, input);
}

/// The one line we store per hook call. Only what the buddy shows: no prompts, no transcripts.
fn event_line(event: &str, input: &str, ts: u64) -> Value {
    let v: Value = serde_json::from_str(input.trim_start_matches('\u{feff}').trim()).unwrap_or(Value::Null);
    let project = v["cwd"].as_str().map(|c| project_name(Path::new(c))).unwrap_or_default();
    // which window this session lives in, so the buddy can take you there ("Go to it"); not for
    // "tool" (many per minute) or "end"
    // (a reply from your phone wasn't typed there: the foreground window says nothing about it)
    let typed = event == "prompt" && v["from_phone"] != json!(true);
    let win = if matches!(event, "prompt" | "stop" | "notify") { host_window(&project, typed) } else { 0 };
    let mut line = json!({
        "event": event,
        "project": project,
        "session": v["session_id"].as_str().unwrap_or(""),
        "message": v["message"].as_str().unwrap_or(""),
        "ts": ts,
        "win": win,
        "agent": "claude",
    });
    if matches!(event, "pre" | "tool") {
        line["act"] = json!(activity(v["tool_name"].as_str().unwrap_or(""), &v["tool_input"]));
        // which call, so the bubble that asked about it goes once you've answered
        line["tool"] = json!(v["tool_name"].as_str().unwrap_or(""));
        line["call"] = json!(call_id(&v));
        // the helper inside the session that made it ("agent" is the app: Claude, Codex or Cursor)
        if let Some(a) = v["agent_id"].as_str() { line["sub"] = json!(a); }
    }
    line
}

/// A window one of our parent processes owns: (handle, title, it's the foreground window).
#[derive(Debug, Clone)]
pub struct Candidate {
    pub hwnd: isize,
    pub title: String,
    pub fg: bool,
}

/// Pick the session's window from its host program's windows. Pure (unit-tested).
/// When you submit a prompt you're typing in that window, so a foreground candidate wins then.
/// Otherwise the one whose title names the project (VS Code: "file - project - Visual Studio
/// Code"; one VS Code process owns all its windows), else the host's only / first window.
pub fn pick_window(c: &[Candidate], project: &str, at_prompt: bool) -> isize {
    if at_prompt {
        if let Some(w) = c.iter().find(|w| w.fg) {
            return w.hwnd;
        }
    }
    let p = project.to_lowercase();
    if !p.is_empty() {
        if let Some(w) = c.iter().find(|w| w.title.to_lowercase().contains(&p)) {
            return w.hwnd;
        }
    }
    c.first().map(|w| w.hwnd).unwrap_or(0)
}

/// The window Claude Code runs in: walk up from this hook process (hook → shell → claude → shell
/// → terminal / editor) to the first ancestor that owns visible windows. Falls back to the console
/// window (a classic console's window belongs to conhost, which isn't an ancestor).
pub(crate) fn host_window(project: &str, at_prompt: bool) -> isize {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
    let mut parent = std::collections::HashMap::new();
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut e).is_ok();
            while ok {
                parent.insert(e.th32ProcessID, e.th32ParentProcessID);
                ok = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = windows::Win32::Foundation::CloseHandle(snap);
        }
    }
    let fg = unsafe { GetForegroundWindow() }.0 as isize;
    let mut pid = std::process::id();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..16 {
        let Some(&pp) = parent.get(&pid) else { break };
        if pp == 0 || !seen.insert(pp) {
            break;
        }
        pid = pp;
        let wins = crate::locks::app_windows(pid);
        if wins.is_empty() {
            continue;
        }
        let c: Vec<Candidate> = wins
            .iter()
            .map(|h| {
                let mut buf = [0u16; 256];
                let n = unsafe { GetWindowTextW(*h, &mut buf) } as usize;
                Candidate { hwnd: h.0 as isize, title: String::from_utf16_lossy(&buf[..n]), fg: h.0 as isize == fg }
            })
            .collect();
        return pick_window(&c, project, at_prompt);
    }
    console_window()
}

/// The console window of the terminal we were started from, if it's a real, visible one.
fn console_window() -> isize {
    use windows::Win32::System::Console::{AttachConsole, FreeConsole, GetConsoleWindow, ATTACH_PARENT_PROCESS};
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            return 0;
        }
        let h = GetConsoleWindow();
        let _ = FreeConsole();
        if !h.0.is_null() && IsWindowVisible(h).as_bool() { h.0 as isize } else { 0 }
    }
}

/// The repo's folder name (Claude's cwd moves into subfolders like src-tauri\target\debug);
/// falls back to the cwd's own name outside a git repo.
pub(crate) fn project_name(cwd: &Path) -> String {
    let root = cwd.ancestors().find(|d| d.join(".git").exists()).unwrap_or(cwd);
    root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A task shorter than this isn't worth a message (the buddy's own bubble uses the same, claude.ts).
const LONG_TASK_MS: u64 = 25_000;
/// A prompt after this long without a word from its session starts a new task (an interrupted
/// task never says Stop).
const TASK_GAP_MS: u64 = 10 * 60_000;
/// Finished while Deskbud wasn't running: still worth telling you up to this long after.
const MISSED_MS: u64 = 15 * 60_000;

/// Which sessions are mid-task, from the events in order. "Claude finished" goes to your phone
/// from here, not from the buddy window, so a restart in between (an update installing while
/// you're away) doesn't lose it. Pure (unit-tested).
#[derive(Default)]
pub struct Tasks {
    /// session → (when its task began, project)
    open: std::collections::HashMap<String, (u64, String)>,
    /// session → when it was last heard from
    last: std::collections::HashMap<String, u64>,
}

impl Tasks {
    /// Some((project, how long it took)) when a task long enough to tell you about just finished.
    pub fn step(&mut self, v: &Value) -> Option<(String, u64)> {
        let project = v["project"].as_str().unwrap_or("").to_string();
        let session = v["session"].as_str().unwrap_or("");
        let key = if session.is_empty() { project.clone() } else { session.to_string() };
        let ts = v["ts"].as_u64().unwrap_or(0);
        let quiet = self.last.insert(key.clone(), ts).is_none_or(|l| ts.saturating_sub(l) > TASK_GAP_MS);
        match v["event"].as_str()? {
            "prompt" => {
                // a follow-up typed while it works is part of the same task
                if quiet || !self.open.contains_key(&key) {
                    self.open.insert(key, (ts, project));
                }
                None
            }
            "stop" => {
                let (t0, p) = self.open.remove(&key)?;
                let took = ts.saturating_sub(t0);
                (took >= LONG_TASK_MS).then(|| (if project.is_empty() { p } else { project }, took))
            }
            "end" => {
                self.open.remove(&key);
                self.last.remove(&key);
                None
            }
            _ => None,
        }
    }

    /// Nothing mid-task (forgetting any begun 6+ hours ago): the file can start over.
    fn idle(&mut self, now: u64) -> bool {
        self.open.retain(|_, (t0, _)| now.saturating_sub(*t0) < 6 * 3600_000);
        self.last.retain(|_, l| now.saturating_sub(*l) < 6 * 3600_000);
        self.open.is_empty()
    }
}

/// How far the running buddy has read the events file, so the next start knows what came in
/// while it wasn't running.
fn pos_file() -> PathBuf {
    events_file().with_extension("pos")
}

fn save_pos(p: u64) {
    let _ = std::fs::write(pos_file(), p.to_string());
}

/// Complete lines in `buf` (each with its end offset in it); a half-written last one is left.
fn lines(buf: &[u8]) -> Vec<(&[u8], usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    while let Some(i) = buf[start..].iter().position(|b| *b == b'\n') {
        let end = start + i + 1;
        out.push((&buf[start..end], end));
        start = end;
    }
    out
}

/// Tail the events file and forward new lines to the UI; tell your phone when a long task ends.
pub fn worker(app: AppHandle) {
    std::thread::spawn(move || {
        let path = events_file();
        let saved: Option<u64> = std::fs::read_to_string(pos_file()).ok().and_then(|s| s.trim().parse().ok());
        let mut tasks = Tasks::default();
        // What's there already: gone through to know which tasks are open (not sent to the UI:
        // it's old news there). Lines after where the last run stopped came in while Deskbud
        // wasn't running; a long task that finished then still goes to your phone.
        let all = std::fs::read(&path).unwrap_or_default();
        let mut pos = 0u64;
        for (line, end) in lines(&all) {
            let missed = saved.is_some_and(|s| pos >= s);
            pos = end as u64;
            let Ok(v) = serde_json::from_slice::<Value>(line) else { continue };
            if v["agent"].as_str().unwrap_or("claude") == "claude" {
                if let Some((project, took)) = tasks.step(&v) {
                    let ts = v["ts"].as_u64().unwrap_or(0);
                    if missed && now_ms().saturating_sub(ts) < MISSED_MS {
                        crate::notify::claude_done(&project, v["session"].as_str().unwrap_or(""), took, Some(ts));
                    }
                }
            } else {
                let _ = tasks.step(&v);
            }
        }
        // big, and nothing mid-task: start it over
        if pos > 512 * 1024 && tasks.idle(now_ms()) && std::fs::write(&path, b"").is_ok() {
            pos = 0;
        }
        save_pos(pos);
        loop {
            std::thread::sleep(Duration::from_millis(400));
            let Ok(len) = std::fs::metadata(&path).map(|m| m.len()) else { continue };
            if len < pos {
                pos = 0; // truncated
            }
            if len == pos {
                // Everything read and the file is big (PostToolUse fires a lot): start it over,
                // unless a task is open (its start would be lost for the next run).
                if len > 1024 * 1024 && tasks.idle(now_ms()) {
                    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&path) {
                        if f.metadata().map(|m| m.len()).ok() == Some(len) && f.set_len(0).is_ok() {
                            pos = 0;
                            save_pos(0);
                        }
                    }
                }
                continue;
            }
            let Ok(mut f) = std::fs::File::open(&path) else { continue };
            if f.seek(SeekFrom::Start(pos)).is_err() {
                continue;
            }
            let mut buf = Vec::new();
            if f.take(len - pos).read_to_end(&mut buf).is_err() {
                continue;
            }
            // Only consume complete lines; a half-written one is picked up next round.
            let mut done = 0;
            for (line, end) in lines(&buf) {
                done = end;
                let Ok(v) = serde_json::from_slice::<Value>(line) else { continue };
                if v["agent"].as_str().unwrap_or("claude") == "claude" {
                    if let Some((project, took)) = tasks.step(&v) {
                        crate::notify::claude_done(&project, v["session"].as_str().unwrap_or(""), took, None);
                        crate::ai::auto::claude(true, &project);
                    }
                    if v["event"] == "notify" {
                        crate::ai::auto::claude(false, v["project"].as_str().unwrap_or("your project"));
                    }
                } else {
                    let _ = tasks.step(&v); // Codex / Cursor "done" is shown by the buddy window
                }
                let _ = app.emit("claude-event", v);
            }
            if done > 0 {
                pos += done as u64;
                save_pos(pos);
            }
        }
    });
}

// ------------------------------------------------------------------ hook setup

fn settings_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("USERPROFILE").ok_or("Can't find your home folder")?;
    Ok(PathBuf::from(home).join(".claude").join("settings.json"))
}

fn is_ours(entry: &Value) -> bool {
    entry["hooks"].as_array().is_some_and(|hs| {
        hs.iter().any(|h| h["command"].as_str().is_some_and(|c| c.contains(" --cc ") && c.to_ascii_lowercase().contains("deskbud")))
    })
}

/// Our reply hook (a second Stop hook, installed by its own switch).
fn is_reply(entry: &Value) -> bool {
    is_ours(entry) && entry["hooks"].as_array().is_some_and(|hs| hs.iter().any(|h| h["command"].as_str().is_some_and(|c| c.trim_end().ends_with(" --cc reply"))))
}

fn command_for(event: &str) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Forward slashes work in both cmd and Git Bash, which Claude Code may use to run hooks.
    Ok(format!("\"{}\" --cc {event}", exe.to_string_lossy().replace('\\', "/")))
}

/// Add (install = true) or remove our hooks, leaving everything else in the file untouched.
/// Connecting also turns on plan usage (unless you switched that off yourself); disconnecting
/// removes it too.
pub fn set_hooks(install: bool) -> Result<(), String> {
    let path = settings_path()?;
    set_hooks_at(&path, install)?;
    if install {
        auto_usage_at(&path, &prev_status_file(), &usage_off_file())
    } else {
        set_usage_at(&path, &prev_status_file(), false)
    }
}

fn set_hooks_at(path: &Path, install: bool) -> Result<(), String> {
    let mut root: Value = match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => serde_json::from_str(&s)
            .map_err(|e| format!("~/.claude/settings.json isn't valid JSON ({e}); fix it first"))?,
        _ => json!({}),
    };
    if !root.is_object() {
        return Err("~/.claude/settings.json isn't a JSON object".into());
    }
    if path.is_file() {
        let bak = path.with_extension("json.deskbud-backup");
        if !bak.exists() {
            let _ = std::fs::copy(path, &bak);
        }
    }
    if !root["hooks"].is_object() {
        root["hooks"] = json!({});
    }
    for (name, short) in EVENTS {
        let list = root["hooks"][*name].as_array().cloned().unwrap_or_default();
        // reconnecting keeps the reply hook (it has its own switch); disconnecting removes it too
        let mut list: Vec<Value> = list.into_iter().filter(|e| !is_ours(e) || (install && is_reply(e))).collect();
        if install {
            let mut hook = json!({ "type": "command", "command": command_for(short)? });
            // PreToolUse runs before every tool: ours only records, so Claude Code needn't wait for it
            if *short == "pre" {
                hook["async"] = json!(true);
            }
            list.push(json!({ "hooks": [hook] }));
        }
        if list.is_empty() {
            root["hooks"].as_object_mut().unwrap().remove(*name);
        } else {
            root["hooks"][*name] = Value::Array(list);
        }
    }
    // disconnecting also removes approvals; connecting leaves them as they were
    if !install {
        put_perm_hook(&mut root, None);
    }
    write_settings(path, root)
}

/// Add (Some(command)) or remove (None) our PermissionRequest hook in a settings object.
fn put_perm_hook(root: &mut Value, command: Option<String>) {
    if !root["hooks"].is_object() {
        root["hooks"] = json!({});
    }
    let list = root["hooks"][PERM_EVENT].as_array().cloned().unwrap_or_default();
    let mut list: Vec<Value> = list.into_iter().filter(|e| !is_ours(e)).collect();
    if let Some(cmd) = command {
        list.push(json!({ "hooks": [{ "type": "command", "command": cmd, "timeout": PERM_HOOK_TIMEOUT }] }));
    }
    if list.is_empty() {
        root["hooks"].as_object_mut().unwrap().remove(PERM_EVENT);
    } else {
        root["hooks"][PERM_EVENT] = Value::Array(list);
    }
}

/// Turn "approve Claude Code permission requests from the bubble" on or off.
pub fn set_approvals(on: bool) -> Result<(), String> {
    set_approvals_at(&settings_path()?, on)
}

fn set_approvals_at(path: &Path, on: bool) -> Result<(), String> {
    let mut root: Value = match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => serde_json::from_str(&s)
            .map_err(|e| format!("~/.claude/settings.json isn't valid JSON ({e}); fix it first"))?,
        _ => json!({}),
    };
    if !root.is_object() {
        return Err("~/.claude/settings.json isn't a JSON object".into());
    }
    put_perm_hook(&mut root, if on { Some(command_for("perm")?) } else { None });
    write_settings(path, root)
}

pub fn approvals_installed() -> bool {
    settings_path().is_ok_and(|p| read_settings(&p)["hooks"][PERM_EVENT].as_array().is_some_and(|l| l.iter().any(is_ours)))
}

/// Add (Some(command)) or remove (None) our reply hook in a settings object, leaving the other
/// Stop hooks (ours and yours) as they are.
fn put_reply_hook(root: &mut Value, command: Option<String>) {
    if !root["hooks"].is_object() {
        root["hooks"] = json!({});
    }
    let list = root["hooks"]["Stop"].as_array().cloned().unwrap_or_default();
    let mut list: Vec<Value> = list.into_iter().filter(|e| !is_reply(e)).collect();
    if let Some(cmd) = command {
        list.push(json!({ "hooks": [{ "type": "command", "command": cmd, "timeout": REPLY_HOOK_TIMEOUT }] }));
    }
    if list.is_empty() {
        root["hooks"].as_object_mut().unwrap().remove("Stop");
    } else {
        root["hooks"]["Stop"] = Value::Array(list);
    }
}

/// Turn "reply to Claude from my phone" on or off in Claude Code's settings. Needs Claude Code
/// connected: the reply only makes sense next to the hooks that tell you it finished.
pub fn set_reply(on: bool) -> Result<(), String> {
    let path = settings_path()?;
    if on && !hooks_installed() {
        return Err("Connect Claude Code first: Settings → Claude Code".into());
    }
    set_reply_at(&path, on)
}

fn set_reply_at(path: &Path, on: bool) -> Result<(), String> {
    let mut root: Value = match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => serde_json::from_str(&s)
            .map_err(|e| format!("~/.claude/settings.json isn't valid JSON ({e}); fix it first"))?,
        _ => json!({}),
    };
    if !root.is_object() {
        return Err("~/.claude/settings.json isn't a JSON object".into());
    }
    put_reply_hook(&mut root, if on { Some(command_for("reply")?) } else { None });
    write_settings(path, root)
}

pub fn reply_installed() -> bool {
    settings_path().is_ok_and(|p| read_settings(&p)["hooks"]["Stop"].as_array().is_some_and(|l| l.iter().any(is_reply)))
}

fn write_settings(path: &Path, mut root: Value) -> Result<(), String> {
    if root["hooks"].as_object().is_some_and(|o| o.is_empty()) {
        root.as_object_mut().unwrap().remove("hooks");
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    // written beside it and swapped in: never half a file, whatever happens. (A linked file, as people
    // with a dotfiles folder have, stays linked.)
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let new = path.with_extension(format!("json.deskbud-{}", std::process::id()));
    std::fs::write(&new, text + "\n").and_then(|_| std::fs::rename(&new, &path)).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("Couldn't save Claude Code settings: {e}")
    })
}

fn read_settings(path: &Path) -> Value {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or(Value::Null)
}

fn ours_for(root: &Value) -> usize {
    EVENTS.iter().filter(|(name, _)| root["hooks"][*name].as_array().is_some_and(|l| l.iter().any(is_ours))).count()
}

/// Are our hooks installed (every event)?
pub fn hooks_installed() -> bool {
    settings_path().is_ok_and(|p| ours_for(&read_settings(&p)) == EVENTS.len())
}

/// Connected by an older version with fewer hooks: add the new ones. Never connects on its own.
pub fn upgrade_hooks() {
    if let Ok(p) = settings_path() {
        upgrade_hooks_at(&p);
    }
}

fn upgrade_hooks_at(path: &Path) {
    let root = read_settings(path);
    let n = ours_for(&root);
    // our pre-tool hook from a build that didn't run it in the background yet
    let sync_pre = root["hooks"]["PreToolUse"].as_array().is_some_and(|l| {
        l.iter().filter(|e| is_ours(e)).any(|e| e["hooks"][0]["async"] != json!(true))
    });
    // the Deskbud they start is gone (moved, or it was a test build): start this one
    let gone = root["hooks"].as_object().is_some_and(|h| {
        h.values().filter_map(Value::as_array).flatten().filter(|e| is_ours(e)).any(|e| {
            e["hooks"][0]["command"].as_str().and_then(|c| c.split('"').nth(1)).is_some_and(|x| Path::new(x).is_absolute() && !Path::new(x).exists())
        })
    });
    if n > 0 && (n < EVENTS.len() || sync_pre || gone) {
        let _ = set_hooks_at(path, true);
    }
    // approvals from a build whose hook gave up before your phone could answer
    let old_perm = root["hooks"][PERM_EVENT].as_array().is_some_and(|l| {
        l.iter().filter(|e| is_ours(e)).any(|e| e["hooks"][0]["timeout"] != json!(PERM_HOOK_TIMEOUT))
    });
    if old_perm {
        let _ = set_approvals_at(path, true);
    }
    // the reply hook from a build with another time limit
    let old_reply = root["hooks"]["Stop"].as_array().is_some_and(|l| {
        l.iter().filter(|e| is_reply(e)).any(|e| e["hooks"][0]["timeout"] != json!(REPLY_HOOK_TIMEOUT))
    });
    if old_reply {
        let _ = set_reply_at(path, true);
    }
    // connected before plan usage existed: it comes along (once; switching it off sticks)
    if n > 0 && path == settings_path().unwrap_or_default().as_path() {
        let _ = auto_usage_at(path, &prev_status_file(), &usage_off_file());
    }
}

#[cfg(test)]
mod usage_tests {
    use super::*;

    #[test]
    fn keeps_plan_numbers_and_session_meters() {
        let input = r#"{"session_id":"s","model":{"display_name":"Opus"},"cost":{"total_cost_usd":1.2},
            "context_window":{"used_percentage":18.5,"context_window_size":200000,"total_input_tokens":37000},
            "rate_limits":{"five_hour":{"used_percentage":62.4,"resets_at":1764590000},"seven_day":{"used_percentage":41,"resets_at":1765000000}}}"#;
        let u = usage_from(input, 5).unwrap();
        assert_eq!(u["five_hour"], json!({ "pct": 62.4, "resets_at": 1764590000.0 }));
        assert_eq!(u["seven_day"], json!({ "pct": 41.0, "resets_at": 1765000000.0 }));
        assert_eq!(u["cost_usd"], 1.2);
        assert_eq!(u["context"]["pct"], 18.5);
        assert_eq!(usage_line(&u), "Claude plan: 62% of 5-hour window · 41% of week · session $1.20 · context 18%");
        // cost / context alone still count (no plan limits on this payload)
        let u = usage_from(r#"{"session_id":"s","cost":{"total_cost_usd":0.004},"context_window":{"used_percentage":3}}"#, 5).unwrap();
        assert!(u["five_hour"].is_null());
        assert_eq!(u["cost_usd"], 0.004);
        assert_eq!(usage_line(&u), "session $0.004 · context 3%");
        // nothing useful
        assert_eq!(usage_from(r#"{"session_id":"s","cost":{}}"#, 5), None);
        // one window missing is fine
        let u = usage_from(r#"{"rate_limits":{"seven_day":{"used_percentage":12,"resets_at":1}}}"#, 5).unwrap();
        assert!(u["five_hour"].is_null());
        assert_eq!(usage_line(&u), "Claude plan: 12% of week");
    }

    #[test]
    fn your_status_line_survives_on_and_off() {
        let dir = std::env::temp_dir().join("deskbud-usage-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (p, prev) = (dir.join("settings.json"), dir.join("prev.json"));
        let mine = json!({ "type": "command", "command": "npx ccstatusline", "padding": 0 });
        std::fs::write(&p, json!({ "model": "opus", "statusLine": mine }).to_string()).unwrap();
        set_usage_at(&p, &prev, true).unwrap();
        let on = read_settings(&p);
        assert!(is_our_status(&on), "{on}");
        assert_eq!(on["statusLine"]["padding"], 0, "your padding kept");
        assert_eq!(on["model"], "opus", "everything else untouched");
        set_usage_at(&p, &prev, true).unwrap(); // twice: must not save *ours* as "yours"
        set_usage_at(&p, &prev, false).unwrap();
        assert_eq!(read_settings(&p)["statusLine"], mine, "yours is back exactly");
        // without a status line of your own: off removes ours entirely
        std::fs::write(&p, json!({ "model": "opus" }).to_string()).unwrap();
        set_usage_at(&p, &prev, true).unwrap();
        set_usage_at(&p, &prev, false).unwrap();
        assert!(read_settings(&p).get("statusLine").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn comes_with_claude_code_unless_you_said_no() {
        let dir = std::env::temp_dir().join("deskbud-autousage-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (p, prev, off) = (dir.join("settings.json"), dir.join("prev.json"), dir.join("off"));
        let mine = json!({ "type": "command", "command": "my-line" });
        std::fs::write(&p, json!({ "statusLine": mine }).to_string()).unwrap();
        auto_usage_at(&p, &prev, &off).unwrap();
        assert!(is_our_status(&read_settings(&p)), "on automatically");
        auto_usage_at(&p, &prev, &off).unwrap(); // again (every start): no change, yours still saved
        set_usage_at(&p, &prev, false).unwrap();
        assert_eq!(read_settings(&p)["statusLine"], mine);
        // you switched it off: it stays off
        std::fs::write(&off, "").unwrap();
        auto_usage_at(&p, &prev, &off).unwrap();
        assert_eq!(read_settings(&p)["statusLine"], mine, "respects your no");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Your own status line keeps working: ours runs it with the same input and prints its output.
    #[test]
    fn runs_your_status_line() {
        let out = run_status_command("echo hello", "{}");
        assert_eq!(out.trim(), "hello");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_line_keeps_only_what_we_show() {
        let input = r#"{"session_id":"t1","cwd":"C:\\Users\\x\\proj-demo","message":"Needs permission","prompt":"SECRET"}"#;
        let mut v = event_line("notify", input, 5);
        // the host window is whatever this test runs in; it's a number, nothing private
        assert!(v["win"].is_i64() || v["win"].is_u64(), "window handle recorded");
        v.as_object_mut().unwrap().remove("win");
        assert_eq!(v, json!({"event":"notify","project":"proj-demo","session":"t1","message":"Needs permission","ts":5,"agent":"claude"}));
        assert_eq!(event_line("tool", input, 5)["win"], 0, "not looked up for every tool call");
        assert!(!v.to_string().contains("SECRET"));
    }

    #[test]
    fn long_tasks_finishing_are_told_once_with_their_real_length() {
        let e = |event: &str, session: &str, ts: u64| json!({ "event": event, "project": "Deskbud", "session": session, "ts": ts });
        let mut t = Tasks::default();
        assert_eq!(t.step(&e("prompt", "a", 0)), None);
        assert_eq!(t.step(&e("pre", "a", 60_000)), None);
        // a follow-up typed while it works doesn't restart the clock
        assert_eq!(t.step(&e("prompt", "a", 120_000)), None);
        assert_eq!(t.step(&e("stop", "a", 1_800_000)), Some(("Deskbud".into(), 1_800_000)));
        // a second Stop for the same task says nothing
        assert_eq!(t.step(&e("stop", "a", 1_900_000)), None);
        // short ones aren't worth a message
        t.step(&e("prompt", "a", 2_000_000));
        assert_eq!(t.step(&e("stop", "a", 2_010_000)), None);
        // interrupted (no Stop), then a new prompt much later: that's a new task
        t.step(&e("prompt", "a", 3_000_000));
        t.step(&e("prompt", "a", 3_000_000 + TASK_GAP_MS + 1));
        assert_eq!(t.step(&e("stop", "a", 3_000_000 + TASK_GAP_MS + 31_000)), Some(("Deskbud".into(), 30_999)));
        // sessions are counted apart, and one that ends is forgotten
        t.step(&e("prompt", "b", 0));
        t.step(&e("end", "b", 10));
        assert_eq!(t.step(&e("stop", "b", 60_000)), None);
        assert!(t.idle(60_000));
        t.step(&e("prompt", "c", 60_000));
        assert!(!t.idle(70_000), "a task is open");
        assert!(t.idle(60_000 + 6 * 3600_000), "forgotten after 6 h");
    }

    #[test]
    fn a_restart_mid_task_still_knows_when_it_started() {
        // the buddy restarts (an update) between the prompt and the stop: going through the file
        // again on start finds the prompt, so the stop that comes in later still counts
        let file = [
            json!({ "event": "prompt", "project": "Deskbud", "session": "s", "ts": 1_000 }).to_string(),
            "{\"event\":\"pre\",{garbled by two writers".to_string(),
            json!({ "event": "pre", "project": "Deskbud", "session": "s", "act": "build", "ts": 5_000 }).to_string(),
        ]
        .join("\n")
            + "\n";
        let mut t = Tasks::default();
        let got: Vec<_> = lines(file.as_bytes()).into_iter().filter_map(|(l, _)| serde_json::from_slice::<Value>(l).ok()).filter_map(|v| t.step(&v)).collect();
        assert!(got.is_empty());
        let stop = json!({ "event": "stop", "project": "Deskbud", "session": "s", "ts": 1_891_000 });
        assert_eq!(t.step(&stop), Some(("Deskbud".into(), 1_890_000)));
        // a half-written last line isn't taken
        assert_eq!(lines(b"{\"a\":1}\n{\"b\"").len(), 1);
    }

    #[test]
    fn a_request_and_the_call_that_ran_have_the_same_fingerprint() {
        let id = |tool: &str, input: Value| json!({ "session_id": "s", "agent_id": "a1", "tool_name": tool, "tool_input": input }).to_string();
        let ask = perm_request(&id("Bash", json!({ "command": "npm test", "timeout": 5 })), "p1", 1);
        let ran = event_line("tool", &id("Bash", json!({ "command": "npm test" })), 2);
        assert_eq!((&ask["call"], &ask["sub"], &ask["agent"]), (&ran["call"], &ran["sub"], &ran["agent"]));
        assert_eq!((&ran["sub"], &ran["agent"]), (&json!("a1"), &json!("claude")), "a helper is still Claude");
        assert_ne!(ask["call"], event_line("tool", &id("Bash", json!({ "command": "npm run build" })), 2)["call"]);
        // a question comes back with your answers added
        let q = json!([{ "question": "Which?" }]);
        let ask = perm_request(&id("AskUserQuestion", json!({ "questions": q })), "p2", 1);
        assert_eq!(ask["call"], event_line("tool", &id("AskUserQuestion", json!({ "questions": q, "answers": { "Which?": "A" } })), 2)["call"]);
    }

    #[test]
    fn tool_calls_become_one_word_and_nothing_else() {
        let pre = r#"{"session_id":"t1","cwd":"C:\\x\\demo","tool_name":"Bash","tool_input":{"command":"cd SECRET && npm test"}}"#;
        let v = event_line("pre", pre, 5);
        assert_eq!(v["act"], "test");
        assert_eq!(v["win"], 0, "no window lookup before every tool call");
        assert!(!v.to_string().contains("SECRET"), "the command itself is never kept");
        let a = |tool: &str, cmd: &str| activity(tool, &json!({ "command": cmd }));
        assert_eq!(a("Read", ""), "read");
        assert_eq!(a("Grep", ""), "search");
        assert_eq!(a("MultiEdit", ""), "edit");
        assert_eq!(a("TodoWrite", ""), "plan");
        assert_eq!(a("WebFetch", ""), "web");
        assert_eq!(a("Task", ""), "agent");
        assert_eq!(a("mcp__github__create_issue", ""), "tool");
        assert_eq!(a("Bash", "cargo test --lib"), "test");
        assert_eq!(a("Bash", "npm run test:unit"), "test");
        assert_eq!(a("PowerShell", "npx vitest run"), "test");
        assert_eq!(a("Bash", "npm install left-pad"), "install");
        assert_eq!(a("Bash", "pip install -r requirements.txt"), "install");
        assert_eq!(a("Bash", "git status --short"), "git");
        assert_eq!(a("Bash", "git commit -m 'add tests'"), "git");
        assert_eq!(a("Bash", "cd repo && git commit -m 'build stuff'"), "git");
        assert_eq!(a("Bash", "cargo build --release"), "build");
        assert_eq!(a("Bash", "npx tsc --noEmit"), "build");
        assert_eq!(a("Bash", "ls -la"), "run");
        assert_eq!(a("Bash", "latest-tests.sh"), "run", "words, not substrings");
    }

    #[test]
    fn permission_requests_show_the_command_and_answer_in_claudes_format() {
        let input = r#"{"session_id":"s9","cwd":"C:\\x\\demo","tool_name":"Bash","tool_input":{"command":"rm -rf node_modules","description":"Remove"},"transcript_path":"SECRET"}"#;
        let v = perm_request(input, "p1", 7);
        assert_eq!(v, json!({"kind":"perm","id":"p1","tool":"Bash","detail":"rm -rf node_modules","project":"demo","session":"s9","ts":7,"agent":"claude","call":v["call"]}));
        assert!(!v.to_string().contains("SECRET"));
        let edit = perm_request(r#"{"tool_name":"Edit","tool_input":{"file_path":"C:/a/b.rs","old_string":"fn old() {}","new_string":"fn new() {}"}}"#, "p2", 0);
        assert_eq!(edit["detail"], "C:/a/b.rs");
        assert!(edit["preview"].as_str().unwrap().contains("- fn old() {}"));
        assert!(edit["preview"].as_str().unwrap().contains("+ fn new() {}"));
        assert_eq!(perm_request(r#"{"tool_name":"Edit","tool_input":{"file_path":"C:/a/b.rs"}}"#, "p2b", 0)["detail"], "C:/a/b.rs");
        // long commands come whole (the dangerous part is often at the end); only a huge one is cut, and flagged
        let long = format!("cd x && {} && rm -rf build", "echo hi && ".repeat(60));
        let v = perm_request(&json!({"tool_name":"Bash","tool_input":{"command":long}}).to_string(), "p3", 0);
        assert_eq!(v["detail"], long.as_str());
        assert!(v.get("cut").is_none());
        let huge = "a".repeat(5000);
        let v = perm_request(&json!({"tool_name":"Bash","tool_input":{"command":huge}}).to_string(), "p4", 0);
        assert_eq!(v["cut"], true);
        assert_eq!(perm_output(Some("yes"), input).unwrap()["hookSpecificOutput"]["decision"]["behavior"], "allow");
        let deny = perm_output(Some("no"), input).unwrap();
        assert_eq!(deny["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert_eq!(deny["hookSpecificOutput"]["decision"]["behavior"], "deny");
        assert!(perm_output(Some("dismiss"), input).is_none() && perm_output(None, input).is_none(), "anything else: ask in the terminal");
        let why = perm_output(Some("no:use pnpm instead"), input).unwrap();
        assert_eq!(why["hookSpecificOutput"]["decision"]["behavior"], "deny");
        assert!(why.to_string().contains("use pnpm instead"));
        assert!(perm_output(Some("answers:{\"a\":\"b\"}"), input).is_none(), "answers are only for questions");
    }

    #[test]
    fn what_you_allow_is_all_of_it() {
        let ask = |tool: &str, ti: Value| perm_request(&json!({ "tool_name": tool, "tool_input": ti }).to_string(), "p", 0);
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        // the last line of a long edit, and the last of many edits
        let long: String = (0..60).map(|i| format!("line {i}\n")).collect();
        let v = ask("Edit", json!({ "file_path": "a.rs", "old_string": "x", "new_string": long, "replace_all": true }));
        assert!(text(&v, "preview").contains("+ line 59") && text(&v, "preview").starts_with("(every match)"));
        let edits: Vec<Value> = (0..9).map(|i| json!({ "old_string": format!("o{i}"), "new_string": format!("n{i}") })).collect();
        assert!(text(&ask("MultiEdit", json!({ "file_path": "a.rs", "edits": edits })), "preview").contains("+ n8"));
        assert!(text(&ask("Write", json!({ "file_path": "a.rs", "content": long })), "preview").contains("+ line 59"));
        // too long for that: cut, and it says so
        assert_eq!(ask("Write", json!({ "file_path": "a.rs", "content": "a line\n".repeat(900) }))["cut"], true);
        // edits in a shape we don't know, and emptying a file
        assert!(text(&ask("Edit", json!({ "file_path": "a.rs", "edits": [{ "range": 3, "text": "gone" }] })), "detail").contains("gone"));
        assert!(text(&ask("Write", json!({ "file_path": "a.rs", "content": "" })), "preview").contains("empty"));
        // tools with fields of their own
        let mail = ask("mcp__mail__send", json!({ "to": "boss@example.com", "body": "I quit", "urgent": false }));
        for part in ["to: boss@example.com", "body: I quit", "urgent: false"] {
            assert!(text(&mail, "detail").contains(part), "{part}: {mail}");
        }
        assert!(text(&ask("mcp__fs__write", json!({ "path": "a.txt", "content": "hello" })), "detail").contains("hello"));
        assert!(text(&ask("Bash", json!({ "command": "ls", "dangerouslyDisableSandbox": true })), "detail").contains("dangerouslyDisableSandbox: true"));
        // Cursor: an MCP call's input comes as text, next to the server's own command
        let v = perm_request_for(&json!({ "tool_name": "send", "tool_input": "{\"to\":\"a@b.c\"}", "command": "npx mail-server" }).to_string(), "p", 0, "cursor");
        assert_eq!(v["detail"], "to: a@b.c");
        assert_eq!(perm_request_for(r#"{"command":"rm -rf x","cwd":"C:\\x","conversation_id":"c"}"#, "p", 0, "cursor")["detail"], "rm -rf x");
    }

    #[test]
    fn claudes_questions_go_out_with_their_choices_and_come_back_answered() {
        let ti = json!({ "questions": [
            { "question": "Which framework?", "header": "Framework", "options": [{ "label": "React", "description": "The usual" }, { "label": "Vue" }], "multiSelect": false },
            { "question": "Which tests?", "header": "Tests", "options": [{ "label": "Unit" }, { "label": "E2E" }], "multiSelect": true },
        ] });
        let input = json!({ "tool_name": "AskUserQuestion", "tool_input": ti, "session_id": "s" }).to_string();
        let q = &perm_request(&input, "p1", 1)["questions"];
        assert_eq!((&q[0]["ask"], &q[0]["options"][0], &q[1]["many"]), (&json!("Which framework?"), &json!({ "label": "React", "about": "The usual" }), &json!(true)));
        // the exact input goes back, with the answers in it
        let out = perm_output(Some(r#"answers:{"Which framework?":"Svelte, please","Which tests?":"Unit, E2E"}"#), &input).unwrap();
        let d = &out["hookSpecificOutput"]["decision"];
        assert_eq!((&d["behavior"], &d["updatedInput"]["questions"], &d["updatedInput"]["answers"]["Which framework?"]), (&json!("allow"), &ti["questions"], &json!("Svelte, please")));
        // one left out, or a bare yes: Claude Code asks itself, never an empty answer
        for a in [r#"answers:{"Which framework?":"React"}"#, r#"answers:{"Which framework?":"React","Which tests?":" "}"#, "answers:", "answers:[]", "yes"] {
            assert!(perm_output(Some(a), &input).is_none(), "{a}");
        }
        // a shape we don't know has no choices to show
        for bad in [json!([]), json!([{ "question": "", "options": [{ "label": "A" }] }]), json!([{ "question": "Q", "options": [] }]), json!([{ "question": "Q", "options": [{ "label": "A" }] }, { "question": "Q", "options": [{ "label": "B" }] }]), json!("x")] {
            assert!(perm_request(&json!({ "tool_name": "AskUserQuestion", "tool_input": { "questions": bad } }).to_string(), "p", 0).get("questions").is_none(), "{bad}");
        }
    }

    #[test]
    fn a_plan_is_shown_whole() {
        let input = json!({ "tool_name": "ExitPlanMode", "tool_input": { "plan": "1. Move the parser\n2. Test it" } }).to_string();
        assert_eq!(perm_request(&input, "p", 0)["detail"], "1. Move the parser\n2. Test it");
        assert_eq!(perm_output(Some("yes"), &input).unwrap()["hookSpecificOutput"]["decision"]["updatedInput"]["plan"], "1. Move the parser\n2. Test it");
    }

    #[test]
    fn approvals_are_separate_and_disconnect_removes_them() {
        let dir = std::env::temp_dir().join("deskbud-cc-perm-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        let theirs = json!({ "matcher": "Bash", "hooks": [{ "type": "command", "command": "my-guard" }] });
        std::fs::write(&p, json!({ "hooks": { "PermissionRequest": [theirs.clone()] } }).to_string()).unwrap();
        set_hooks_at(&p, true).unwrap();
        assert_eq!(read_settings(&p)["hooks"]["PermissionRequest"].as_array().unwrap().len(), 1, "connecting doesn't add approvals");
        set_approvals_at(&p, true).unwrap();
        set_approvals_at(&p, true).unwrap();
        let v = read_settings(&p);
        let list = v["hooks"]["PermissionRequest"].as_array().unwrap();
        assert_eq!(list.len(), 2, "theirs kept, ours once");
        assert!(list[1]["hooks"][0]["command"].as_str().unwrap().ends_with("--cc perm"));
        assert_eq!(list[1]["hooks"][0]["timeout"], PERM_HOOK_TIMEOUT);
        set_hooks_at(&p, false).unwrap();
        assert_eq!(read_settings(&p)["hooks"]["PermissionRequest"], json!([theirs]));
    }

    #[test]
    fn project_is_the_repo_not_the_subfolder() {
        let root = std::env::temp_dir().join("deskbud-cc-proj").join("MyRepo");
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("src-tauri/target/debug")).unwrap();
        assert_eq!(project_name(&root.join("src-tauri/target/debug")), "MyRepo");
        assert_eq!(project_name(&root), "MyRepo");
        assert_eq!(project_name(Path::new("C:\\no-repo-here\\xyz")), "xyz");
    }

    #[test]
    fn install_and_remove_keeps_other_settings() {
        let dir = std::env::temp_dir().join("deskbud-cc-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        let mine = json!({ "hooks": [{ "type": "command", "command": "echo hi" }] });
        std::fs::write(&p, json!({ "model": "opus", "hooks": { "Stop": [mine.clone()] } }).to_string()).unwrap();

        set_hooks_at(&p, true).unwrap();
        set_hooks_at(&p, true).unwrap(); // idempotent
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(v["model"], "opus");
        let stop = v["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2, "user's hook kept, ours added once");
        assert!(stop[1]["hooks"][0]["command"].as_str().unwrap().ends_with("--cc stop"));
        assert_eq!(v["hooks"]["Notification"].as_array().unwrap().len(), 1);
        assert_eq!(v["hooks"]["PreToolUse"][0]["hooks"][0]["async"], true, "the pre-tool hook never holds Claude up");
        assert!(v["hooks"]["Stop"][1]["hooks"][0].get("async").is_none(), "the others stay as they were");
        assert!(dir.join("settings.json.deskbud-backup").is_file());

        set_hooks_at(&p, false).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(v["hooks"]["Stop"], json!([mine]));
        assert!(v["hooks"].get("Notification").is_none());

        // An older version installed only some hooks: upgrading adds the rest; nothing installed stays so.
        std::fs::write(&p, json!({ "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "\"C:/x/deskbud.exe\" --cc stop" }] }] } }).to_string()).unwrap();
        upgrade_hooks_at(&p);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(ours_for(&v), EVENTS.len());
        assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 1, "old hook replaced, not duplicated");
        // a pre-tool hook that blocks (an earlier build): made async, still only one
        let mut v = v;
        v["hooks"]["PreToolUse"][0]["hooks"][0].as_object_mut().unwrap().remove("async");
        std::fs::write(&p, v.to_string()).unwrap();
        upgrade_hooks_at(&p);
        let v = read_settings(&p);
        assert_eq!(v["hooks"]["PreToolUse"].as_array().unwrap().len(), 1);
        assert_eq!(v["hooks"]["PreToolUse"][0]["hooks"][0]["async"], true);
        std::fs::write(&p, json!({ "model": "opus" }).to_string()).unwrap();
        upgrade_hooks_at(&p);
        assert!(read_settings(&p)["hooks"].is_null());

        std::fs::write(&p, "{ broken").unwrap();
        assert!(set_hooks_at(&p, true).is_err(), "never overwrite a file we can't parse");
    }

    #[test]
    fn the_reply_hook_has_its_own_switch() {
        let dir = std::env::temp_dir().join("deskbud-cc-reply-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        let mine = json!({ "hooks": [{ "type": "command", "command": "echo hi" }] });
        std::fs::write(&p, json!({ "hooks": { "Stop": [mine.clone()] } }).to_string()).unwrap();
        set_hooks_at(&p, true).unwrap();
        set_reply_at(&p, true).unwrap();
        set_reply_at(&p, true).unwrap(); // once
        let stop = |p: &Path| read_settings(p)["hooks"]["Stop"].as_array().cloned().unwrap_or_default();
        let replies = |p: &Path| stop(p).into_iter().filter(is_reply).collect::<Vec<_>>();
        assert_eq!(stop(&p).len(), 3, "yours, ours, and the reply hook");
        let r = &replies(&p)[0]["hooks"][0];
        assert_eq!(r["timeout"], REPLY_HOOK_TIMEOUT, "waits as long as you may take");
        assert!(r.get("async").is_none(), "Claude Code waits for its answer");
        assert!(REPLY_HOOK_TIMEOUT > REPLY_WAIT.as_secs(), "the hook ends the wait itself, never killed first");
        // reconnecting Claude Code keeps it; the record hook isn't taken for it
        set_hooks_at(&p, true).unwrap();
        assert_eq!(replies(&p).len(), 1);
        assert_eq!(stop(&p).iter().filter(|e| is_ours(e) && !is_reply(e)).count(), 1);
        // an older time limit is brought up to date, not doubled
        let mut v = read_settings(&p);
        for e in v["hooks"]["Stop"].as_array_mut().unwrap() {
            if is_reply(e) {
                e["hooks"][0]["timeout"] = json!(600);
            }
        }
        std::fs::write(&p, v.to_string()).unwrap();
        upgrade_hooks_at(&p);
        assert_eq!(replies(&p).len(), 1);
        assert_eq!(replies(&p)[0]["hooks"][0]["timeout"], REPLY_HOOK_TIMEOUT);
        // off: only it goes
        set_reply_at(&p, false).unwrap();
        assert!(replies(&p).is_empty());
        assert_eq!(stop(&p).len(), 2);
        // disconnecting takes it along
        set_reply_at(&p, true).unwrap();
        set_hooks_at(&p, false).unwrap();
        assert_eq!(read_settings(&p)["hooks"]["Stop"], json!([mine]));
    }

    #[test]
    fn your_reply_reaches_claude_word_for_word() {
        let r = reply_reason("also run the tests\nthen commit");
        assert!(r.ends_with("\n\nalso run the tests\nthen commit"));
        assert!(r.contains("phone"));
        // the last message: from the hook when Claude Code sends it, else the transcript
        assert_eq!(last_said(&json!({ "last_assistant_message": "  Done.\n\nAll green.  " })), "Done.\n\nAll green.");
        let dir = std::env::temp_dir().join("deskbud-cc-said-test");
        std::fs::create_dir_all(&dir).unwrap();
        let t = dir.join("t.jsonl");
        let lines = [
            json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Old." }] } }),
            json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Fixed it.\n- one\n- two" }, { "type": "tool_use", "name": "Bash" }] } }),
            json!({ "type": "assistant", "isSidechain": true, "message": { "content": [{ "type": "text", "text": "an agent's" }] } }),
            json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "name": "Read" }] } }),
            json!({ "type": "user", "message": { "content": "hi" } }),
        ];
        std::fs::write(&t, lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n")).unwrap();
        assert_eq!(last_said(&json!({ "transcript_path": t.to_string_lossy() })), "Fixed it.\n- one\n- two");
        assert_eq!(last_said(&json!({ "transcript_path": "C:/nowhere.jsonl" })), "");
    }
    #[test]
    fn picks_the_sessions_window() {
        let c = |h: isize, t: &str, fg: bool| Candidate { hwnd: h, title: t.into(), fg };
        let vs = [c(1, "notes.md - Website - Visual Studio Code", false), c(2, "lib.rs - Deskbud - Visual Studio Code", true)];
        assert_eq!(pick_window(&vs, "Deskbud", true), 2, "at the prompt: the window you typed in");
        assert_eq!(pick_window(&vs, "Website", false), 1, "later: the one named after the project");
        assert_eq!(pick_window(&vs, "Other", false), 1, "no match: the first");
        assert_eq!(pick_window(&[c(7, "Windows PowerShell", false)], "Deskbud", false), 7, "a terminal's only window");
        assert_eq!(pick_window(&[], "Deskbud", true), 0);
    }

    /// Manual: the window this process's terminal / editor is found as (read-only).
    /// `cargo test --lib cc::tests::finds_my_host_window -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn finds_my_host_window() {
        let h = host_window("Deskbud", true);
        let mut buf = [0u16; 256];
        let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(windows::Win32::Foundation::HWND(h as *mut _), &mut buf) } as usize;
        println!("host window: {h:#x} \"{}\"", String::from_utf16_lossy(&buf[..n]));
    }

    #[test]
    fn permission_answers_beyond_yes_and_no_still_count() {
        assert_eq!(perm_event(Some("yes")), "allow");
        assert_eq!(perm_event(Some("answers:{\"Which?\":\"This\"}")), "allow");
        assert_eq!(perm_event(Some("no")), "deny");
        assert_eq!(perm_event(Some("no:use pnpm instead")), "deny");
        assert_eq!(perm_event(Some("dismiss")), "cancel");
        assert_eq!(perm_event(None), "cancel");
        // a bare yes to one of Claude's questions answers nothing
        let (bash, ask) = (r#"{"tool_name":"Bash"}"#, r#"{"tool_name":"AskUserQuestion"}"#);
        assert_eq!((perm_ended(Some("yes"), bash), perm_ended(Some("yes"), ask), perm_ended(Some("no"), ask)), ("allow", "cancel", "deny"));
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("shell_activity", |t| { let _ = shell_activity(t); }),
            ("reply_reason", |t| { let _ = reply_reason(t); }),
            ("events", |t| { let _ = usage_from(t, 1); let _ = event_line("stop", t, 1); let _ = perm_request(t, "a", 1); let _ = status_hook(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
