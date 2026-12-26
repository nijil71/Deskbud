// Codex CLI and Cursor → buddy. Same idea as Claude Code (cc.rs): hooks write a line to
// claude-events.jsonl and exit. No server, no port. Settings → Developers can install the
// hooks in one click (~/.codex/hooks.json and ~/.cursor/hooks.json).
//
// CLI:
//   deskbud --agent codex <event>
//   deskbud --agent cursor <event>
// Event names may be the agent's own (Stop, stop, PreToolUse) or Deskbud's short names
// (prompt, stop, pre, tool, end, perm). JSON arrives on stdin; Codex's legacy `notify`
// also passes it as the last argument.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const CODEX_EVENTS: &[(&str, &str)] = &[
    ("UserPromptSubmit", "prompt"),
    ("Stop", "stop"),
    ("PreToolUse", "pre"),
    ("PostToolUse", "tool"),
    ("SessionEnd", "end"),
    ("SessionStart", "prompt"),
];

const CURSOR_EVENTS: &[(&str, &str)] = &[
    ("beforeSubmitPrompt", "prompt"),
    ("sessionStart", "prompt"),
    ("stop", "stop"),
    ("preToolUse", "pre"),
    ("postToolUse", "tool"),
    ("sessionEnd", "end"),
];

fn home() -> Result<PathBuf, String> {
    std::env::var_os("USERPROFILE").map(PathBuf::from).ok_or_else(|| "Can't find your home folder".into())
}

fn exe_cmd(agent: &str, event: &str) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("\"{}\" --agent {agent} {event}", exe.to_string_lossy().replace('\\', "/")))
}

fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

fn write_json(path: &Path, root: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(root).map_err(|e| e.to_string())?;
    std::fs::write(path, text + "\n").map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

fn backup_once(path: &Path) {
    if path.is_file() {
        let bak = path.with_extension("json.deskbud-backup");
        if !bak.exists() {
            let _ = std::fs::copy(path, &bak);
        }
    }
}

fn is_ours_cmd(cmd: &str) -> bool {
    let c = cmd.to_ascii_lowercase();
    c.contains("deskbud") && c.contains(" --agent ")
}

fn short_event(agent: &str, event: &str) -> &'static str {
    let table = if agent == "cursor" { CURSOR_EVENTS } else { CODEX_EVENTS };
    if let Some((_, s)) = table.iter().find(|(n, s)| *n == event || *s == event) {
        return s;
    }
    match event {
        "perm" | "PermissionRequest" | "beforeShellExecution" | "beforeMCPExecution" => "perm",
        "notify" | "agent-turn-complete" => "stop",
        _ => "tool",
    }
}

fn cwd_of(v: &Value) -> String {
    v["cwd"]
        .as_str()
        .or_else(|| v["workspace_roots"].as_array().and_then(|a| a.first()).and_then(|x| x.as_str()))
        .unwrap_or("")
        .to_string()
}

fn session_of(v: &Value) -> String {
    v["session_id"]
        .as_str()
        .or_else(|| v["conversation_id"].as_str())
        .or_else(|| v["thread-id"].as_str())
        .or_else(|| v["thread_id"].as_str())
        .unwrap_or("")
        .to_string()
}

fn tool_of<'a>(v: &'a Value) -> (&'a str, &'a Value) {
    let name = v["tool_name"].as_str().or_else(|| v["tool"].as_str()).unwrap_or("");
    let input = if v["tool_input"].is_object() {
        &v["tool_input"]
    } else if v.get("command").is_some() {
        v
    } else {
        &Value::Null
    };
    (name, input)
}

/// Map Cursor / Codex tool names onto the words Claude Code uses, so `activity` still works.
fn mapped_tool(name: &str) -> &str {
    match name {
        "Shell" | "shell" => "Bash",
        "Read" | "read_file" => "Read",
        "Write" | "write" => "Write",
        "Edit" | "apply_patch" | "StrReplace" => "Edit",
        "Grep" | "grep" => "Grep",
        other => other,
    }
}

fn event_line(agent: &str, event: &str, input: &str, ts: u64) -> Value {
    let v: Value = serde_json::from_str(input.trim_start_matches('\u{feff}').trim()).unwrap_or(Value::Null);
    let cwd = cwd_of(&v);
    let project = if cwd.is_empty() { String::new() } else { crate::cc::project_name(Path::new(&cwd)) };
    let short = short_event(agent, event);
    let (tool, ti) = tool_of(&v);
    let mut line = json!({
        "event": short,
        "project": project,
        "session": session_of(&v),
        "message": v["message"].as_str().unwrap_or(""),
        "ts": ts,
        "win": 0,
        "agent": agent,
    });
    if matches!(short, "pre" | "tool") {
        let mapped = mapped_tool(tool);
        let input = if ti.is_null() { json!({ "command": v["command"].as_str().unwrap_or("") }) } else { ti.clone() };
        line["act"] = json!(crate::cc::activity(mapped, &input));
    }
    if matches!(short, "prompt" | "stop") {
        line["win"] = json!(crate::cc::host_window(&project, short == "prompt"));
    }
    if short == "stop" {
        if let Some(st) = v["status"].as_str() {
            line["message"] = json!(st);
        }
    }
    line
}

fn read_stdin() -> String {
    let mut raw = Vec::new();
    let _ = std::io::stdin().take(1 << 20).read_to_end(&mut raw);
    String::from_utf8_lossy(&raw).into_owned()
}

fn print_json(v: &Value) {
    let _ = std::io::stdout().write_all(v.to_string().as_bytes());
}

/// `deskbud --agent <codex|cursor|claude> <event> [json]`
pub fn hook_main(agent: &str, event: &str, extra: Option<&str>) {
    let agent = match agent {
        "codex" | "cursor" | "claude" => agent,
        _ => return,
    };
    if agent == "claude" {
        crate::cc::hook_main(event);
        return;
    }
    let mut input = extra.filter(|s| s.trim_start().starts_with('{')).map(str::to_string).unwrap_or_default();
    if input.is_empty() {
        input = read_stdin();
    }
    let short = short_event(agent, event);
    if short == "perm" {
        if agent == "cursor" {
            crate::cc::cursor_perm_hook(&input);
        } else {
            crate::cc::perm_hook_for(&input, agent);
        }
        return;
    }
    crate::cc::append_event(&event_line(agent, event, &input, crate::cc::now_ms()));
    // Codex Stop / Cursor stop: empty JSON so the agent doesn't treat silence as a failure
    // or invent a follow-up. Never print a continuation.
    if agent == "codex" && matches!(event, "Stop" | "stop" | "SubagentStop") {
        print_json(&json!({}));
    } else if agent == "cursor" && matches!(event, "stop" | "subagentStop") {
        print_json(&json!({}));
    }
}

// ------------------------------------------------------------------ one-click setup

fn codex_path() -> Result<PathBuf, String> {
    Ok(home()?.join(".codex").join("hooks.json"))
}
fn cursor_path() -> Result<PathBuf, String> {
    Ok(home()?.join(".cursor").join("hooks.json"))
}

fn is_ours_codex(entry: &Value) -> bool {
    entry["hooks"].as_array().is_some_and(|hs| hs.iter().any(|h| h["command"].as_str().is_some_and(is_ours_cmd)))
}
fn is_ours_cursor(entry: &Value) -> bool {
    entry["command"].as_str().is_some_and(is_ours_cmd)
}

fn set_codex_at(path: &Path, install: bool, approvals: bool) -> Result<(), String> {
    let mut root = match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => serde_json::from_str(&s).map_err(|e| format!("{} isn't valid JSON ({e}); fix it first", path.display()))?,
        _ => json!({}),
    };
    if !root.is_object() {
        return Err(format!("{} isn't a JSON object", path.display()));
    }
    backup_once(path);
    if !root["hooks"].is_object() {
        root["hooks"] = json!({});
    }
    for (name, short) in CODEX_EVENTS {
        let list = root["hooks"][*name].as_array().cloned().unwrap_or_default();
        let mut list: Vec<Value> = list.into_iter().filter(|e| !is_ours_codex(e)).collect();
        if install {
            let mut hook = json!({ "type": "command", "command": exe_cmd("codex", short)? });
            if *short == "pre" {
                hook["async"] = json!(true);
            }
            if *name == "Stop" {
                hook["timeout"] = json!(15);
            }
            list.push(json!({ "hooks": [hook] }));
        }
        if list.is_empty() {
            root["hooks"].as_object_mut().unwrap().remove(*name);
        } else {
            root["hooks"][*name] = Value::Array(list);
        }
    }
    // PermissionRequest: only when approvals are on
    {
        let list = root["hooks"]["PermissionRequest"].as_array().cloned().unwrap_or_default();
        let mut list: Vec<Value> = list.into_iter().filter(|e| !is_ours_codex(e)).collect();
        if install && approvals {
            list.push(json!({ "hooks": [{ "type": "command", "command": exe_cmd("codex", "perm")?, "timeout": 630 }] }));
        }
        if list.is_empty() {
            root["hooks"].as_object_mut().unwrap().remove("PermissionRequest");
        } else {
            root["hooks"]["PermissionRequest"] = Value::Array(list);
        }
    }
    if root["hooks"].as_object().is_some_and(|o| o.is_empty()) {
        root.as_object_mut().unwrap().remove("hooks");
    }
    write_json(path, &root)
}

fn set_cursor_at(path: &Path, install: bool, approvals: bool) -> Result<(), String> {
    let mut root = match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => serde_json::from_str(&s).map_err(|e| format!("{} isn't valid JSON ({e}); fix it first", path.display()))?,
        _ => json!({ "version": 1 }),
    };
    if !root.is_object() {
        return Err(format!("{} isn't a JSON object", path.display()));
    }
    backup_once(path);
    if root.get("version").is_none() {
        root["version"] = json!(1);
    }
    if !root["hooks"].is_object() {
        root["hooks"] = json!({});
    }
    for (name, short) in CURSOR_EVENTS {
        let list = root["hooks"][*name].as_array().cloned().unwrap_or_default();
        let mut list: Vec<Value> = list.into_iter().filter(|e| !is_ours_cursor(e)).collect();
        if install {
            list.push(json!({ "command": exe_cmd("cursor", short)? }));
        }
        if list.is_empty() {
            root["hooks"].as_object_mut().unwrap().remove(*name);
        } else {
            root["hooks"][*name] = Value::Array(list);
        }
    }
    for name in ["beforeShellExecution", "beforeMCPExecution"] {
        let list = root["hooks"][name].as_array().cloned().unwrap_or_default();
        let mut list: Vec<Value> = list.into_iter().filter(|e| !is_ours_cursor(e)).collect();
        if install && approvals {
            list.push(json!({ "command": exe_cmd("cursor", "perm")?, "timeout": 630 }));
        }
        if list.is_empty() {
            root["hooks"].as_object_mut().unwrap().remove(name);
        } else {
            root["hooks"][name] = Value::Array(list);
        }
    }
    if root["hooks"].as_object().is_some_and(|o| o.is_empty()) {
        root.as_object_mut().unwrap().remove("hooks");
    }
    write_json(path, &root)
}

fn ours_codex(root: &Value) -> usize {
    CODEX_EVENTS.iter().filter(|(name, _)| root["hooks"][*name].as_array().is_some_and(|l| l.iter().any(is_ours_codex))).count()
}
fn ours_cursor(root: &Value) -> usize {
    CURSOR_EVENTS.iter().filter(|(name, _)| root["hooks"][*name].as_array().is_some_and(|l| l.iter().any(is_ours_cursor))).count()
}

pub fn codex_installed() -> bool {
    codex_path().is_ok_and(|p| ours_codex(&read_json(&p)) == CODEX_EVENTS.len())
}
pub fn cursor_installed() -> bool {
    cursor_path().is_ok_and(|p| ours_cursor(&read_json(&p)) == CURSOR_EVENTS.len())
}
pub fn codex_approvals() -> bool {
    codex_path().is_ok_and(|p| read_json(&p)["hooks"]["PermissionRequest"].as_array().is_some_and(|l| l.iter().any(is_ours_codex)))
}
pub fn cursor_approvals() -> bool {
    cursor_path().is_ok_and(|p| read_json(&p)["hooks"]["beforeShellExecution"].as_array().is_some_and(|l| l.iter().any(is_ours_cursor)))
}

pub fn set_codex(on: bool) -> Result<(), String> {
    set_codex_at(&codex_path()?, on, on && codex_approvals())
}
pub fn set_cursor(on: bool) -> Result<(), String> {
    set_cursor_at(&cursor_path()?, on, on && cursor_approvals())
}
pub fn set_codex_approvals(on: bool) -> Result<(), String> {
    if on && !codex_installed() {
        return Err("Connect Codex first: Settings → Developers".into());
    }
    set_codex_at(&codex_path()?, true, on)
}
pub fn set_cursor_approvals(on: bool) -> Result<(), String> {
    if on && !cursor_installed() {
        return Err("Connect Cursor first: Settings → Developers".into());
    }
    set_cursor_at(&cursor_path()?, true, on)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_codex_and_cursor_events_without_keeping_the_prompt() {
        let input = r#"{"session_id":"s1","cwd":"C:\\x\\demo","prompt":"SECRET PLAN","tool_name":"Shell","tool_input":{"command":"cargo test"}}"#;
        let v = event_line("cursor", "preToolUse", input, 9);
        assert_eq!(v["event"], "pre");
        assert_eq!(v["agent"], "cursor");
        assert_eq!(v["act"], "test");
        assert_eq!(v["project"], "demo");
        assert!(!v.to_string().contains("SECRET"));
        let stop = event_line("codex", "Stop", r#"{"session_id":"t","cwd":"C:\\x\\demo","last_assistant_message":"SECRET DONE"}"#, 3);
        assert_eq!(stop["event"], "stop");
        assert_eq!(stop["agent"], "codex");
        assert!(!stop.to_string().contains("SECRET"));
    }

    #[test]
    fn install_keeps_other_hooks() {
        let dir = std::env::temp_dir().join("deskbud-agent-hooks-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let c = dir.join("codex.json");
        let theirs = json!({ "hooks": [{ "type": "command", "command": "echo hi" }] });
        std::fs::write(&c, json!({ "hooks": { "Stop": [theirs.clone()] } }).to_string()).unwrap();
        set_codex_at(&c, true, false).unwrap();
        set_codex_at(&c, true, false).unwrap();
        let v = read_json(&c);
        assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert!(v["hooks"]["PermissionRequest"].is_null());
        set_codex_at(&c, true, true).unwrap();
        assert_eq!(read_json(&c)["hooks"]["PermissionRequest"].as_array().unwrap().len(), 1);
        set_codex_at(&c, false, false).unwrap();
        assert_eq!(read_json(&c)["hooks"]["Stop"], json!([theirs]));

        let u = dir.join("cursor.json");
        std::fs::write(&u, json!({ "version": 1, "hooks": { "stop": [{ "command": "./mine.sh" }] } }).to_string()).unwrap();
        set_cursor_at(&u, true, false).unwrap();
        let v = read_json(&u);
        assert_eq!(v["hooks"]["stop"].as_array().unwrap().len(), 2);
        assert!(v["hooks"].get("beforeShellExecution").is_none());
        set_cursor_at(&u, true, true).unwrap();
        assert_eq!(read_json(&u)["hooks"]["beforeShellExecution"].as_array().unwrap().len(), 1);
        set_cursor_at(&u, false, false).unwrap();
        assert_eq!(read_json(&u)["hooks"]["stop"], json!([{ "command": "./mine.sh" }]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
