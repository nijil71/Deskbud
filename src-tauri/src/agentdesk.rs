// Cross-agent attention inbox + day card: read local hook logs, find the matching window.
// Pure matching is unit-tested; focusing uses the existing Win32 helpers.

use serde_json::Value;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct WinHint {
    pub id: isize,
    pub title: String,
    pub exe: String,
}

fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("com.deskbud.app")
}

pub fn events_path() -> PathBuf {
    data_dir().join("claude-events.jsonl")
}

pub fn day_log_path() -> PathBuf {
    data_dir().join("agent-day.jsonl")
}

fn parse_lines(text: &str) -> Vec<Value> {
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Recent hook events (live inbox). Caps the read so a busy day stays cheap.
pub fn read_events() -> Vec<Value> {
    let text = std::fs::read_to_string(events_path()).unwrap_or_default();
    let mut v = parse_lines(&text);
    if v.len() > 4000 {
        v = v.split_off(v.len() - 4000);
    }
    v
}

/// Compact day log (prompt / stop / perm / allow / deny) plus the same kinds from the live file.
pub fn read_day_events() -> Vec<Value> {
    let mut v = parse_lines(&std::fs::read_to_string(day_log_path()).unwrap_or_default());
    for e in read_events() {
        let kind = e["event"].as_str().unwrap_or("");
        if matches!(kind, "prompt" | "stop" | "notify" | "end" | "perm" | "allow" | "deny") {
            v.push(e);
        }
    }
    v
}

fn day_worthy(event: &str) -> bool {
    matches!(event, "prompt" | "stop" | "notify" | "end" | "perm" | "allow" | "deny")
}

/// Day-card fields only. Permission `detail` can hold a command with secrets, so it stays out.
pub fn day_line(line: &Value) -> Value {
    let mut v = line.clone();
    if let Some(obj) = v.as_object_mut() {
        obj.remove("detail");
        obj.remove("preview");
    }
    v
}

/// Keep two local days of compact events so the day card survives events-file truncation.
pub fn remember_day(line: &Value) {
    let event = line["event"].as_str().unwrap_or("");
    if !day_worthy(event) {
        return;
    }
    let path = day_log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let stored = day_line(line);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        let _ = f.write_all(format!("{stored}\n").as_bytes());
    }
    prune_day_log(&path);
}

fn prune_day_log(path: &std::path::Path) {
    let cutoff = crate::cc::now_ms().saturating_sub(2 * 24 * 3600_000);
    let kept: Vec<String> = parse_lines(&std::fs::read_to_string(path).unwrap_or_default())
        .into_iter()
        .filter(|v| v["ts"].as_u64().unwrap_or(0) >= cutoff)
        .map(|v| day_line(&v).to_string())
        .collect();
    let _ = std::fs::write(path, kept.join("\n") + if kept.is_empty() { "" } else { "\n" });
}

fn closed_dir() -> PathBuf {
    data_dir().join("perm-closed")
}

/// Remember that a permission request was answered, dismissed, or timed out.
pub fn mark_perm_closed(id: &str) {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let dir = closed_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(id), "");
}

fn perm_closed(id: &str) -> bool {
    closed_dir().join(id).is_file()
}

fn exe_score(exe: &str, agent: &str) -> i32 {
    let e = exe.to_ascii_lowercase();
    let hit = |names: &[&str]| names.iter().any(|n| e == *n || e.ends_with(n));
    match agent {
        "cursor" => {
            if hit(&["cursor.exe", "cursor"]) { 8 } else if hit(&["code.exe"]) { 2 } else { 0 }
        }
        "codex" => {
            if hit(&["windowsterminal.exe", "wt.exe", "codex.exe", "cmd.exe", "powershell.exe", "pwsh.exe"]) { 6 }
            else if hit(&["code.exe", "cursor.exe"]) { 3 }
            else { 0 }
        }
        _ => {
            if hit(&["windowsterminal.exe", "wt.exe", "cmd.exe", "powershell.exe", "pwsh.exe", "claude.exe"]) { 6 }
            else if hit(&["code.exe", "cursor.exe"]) { 4 }
            else { 0 }
        }
    }
}

/// Pick a window for "Go to it". Prefer the recorded handle, then a title that names the
/// workspace, then a likely host process for that agent. Pure (unit-tested).
pub fn pick_agent_window(wins: &[WinHint], recorded: isize, project: &str, agent: &str) -> isize {
    if recorded != 0 && wins.iter().any(|w| w.id == recorded) {
        return recorded;
    }
    let p = project.trim().to_lowercase();
    let mut best = 0isize;
    let mut best_score = 0i32;
    for w in wins {
        let mut score = exe_score(&w.exe, agent);
        if !p.is_empty() && w.title.to_lowercase().contains(&p) {
            score += 10;
        }
        if score > best_score {
            best_score = score;
            best = w.id;
        }
    }
    if best_score >= 6 { best } else { 0 }
}

pub fn list_windows() -> Vec<WinHint> {
    crate::win::windows()
        .into_iter()
        .map(|w| WinHint { id: w.id, title: w.title, exe: crate::win::process_name(w.pid) })
        .collect()
}

/// Bring the session's terminal or editor forward. False if nothing matching is still open.
pub fn focus_agent(recorded: isize, project: &str, agent: &str) -> bool {
    if recorded != 0 && crate::locks::focus_window(recorded) {
        return true;
    }
    let id = pick_agent_window(&list_windows(), recorded, project, agent);
    id != 0 && crate::locks::focus_window(id)
}

/// Permission requests still waiting for Allow / Deny.
pub fn pending_perms() -> Vec<Value> {
    let dir = data_dir();
    let text = std::fs::read_to_string(dir.join("inbox.jsonl")).unwrap_or_default();
    let answered: std::collections::HashSet<String> = read_events()
        .into_iter()
        .chain(parse_lines(&std::fs::read_to_string(day_log_path()).unwrap_or_default()))
        .filter(|e| matches!(e["event"].as_str(), Some("allow" | "deny")))
        .filter_map(|e| e["id"].as_str().map(str::to_string))
        .collect();
    open_perms(&parse_lines(&text), |id| {
        perm_closed(id) || answered.contains(id) || dir.join("answers").join(format!("{id}.txt")).is_file()
    })
}

/// Open permission requests from inbox lines. `closed` is true once that id was answered or cancelled.
pub fn open_perms(lines: &[Value], closed: impl Fn(&str) -> bool) -> Vec<Value> {
    let mut open: Vec<Value> = Vec::new();
    for v in lines {
        match v["kind"].as_str() {
            Some("perm") => {
                if let Some(id) = v["id"].as_str() {
                    open.retain(|x| x["id"] != v["id"]);
                    if !closed(id) {
                        open.push(v.clone());
                    }
                }
            }
            Some("cancel") => {
                open.retain(|x| x["id"] != v["id"]);
            }
            _ => {}
        }
    }
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(id: isize, title: &str, exe: &str) -> WinHint {
        WinHint { id, title: title.into(), exe: exe.into() }
    }

    #[test]
    fn prefers_the_recorded_handle_then_workspace_title() {
        let wins = [
            w(1, "notes.md - Website - Visual Studio Code", "code.exe"),
            w(2, "lib.rs - Deskbud - Cursor", "cursor.exe"),
            w(3, "atlas-api - Windows Terminal", "windowsterminal.exe"),
        ];
        assert_eq!(pick_agent_window(&wins, 2, "Deskbud", "cursor"), 2);
        assert_eq!(pick_agent_window(&wins, 0, "Deskbud", "cursor"), 2);
        assert_eq!(pick_agent_window(&wins, 99, "atlas-api", "codex"), 3);
        assert_eq!(pick_agent_window(&wins, 0, "missing-repo", "cursor"), 2, "falls back to the Cursor window");
        assert_eq!(pick_agent_window(&[], 4, "Deskbud", "claude"), 0);
    }

    #[test]
    fn day_log_keeps_only_compact_events() {
        assert!(day_worthy("stop"));
        assert!(day_worthy("allow"));
        assert!(!day_worthy("pre"));
        assert!(!day_worthy("tool"));
        let line = day_line(&serde_json::json!({
            "event": "perm", "id": "p1", "detail": "curl -H 'Authorization: Bearer SECRET'", "preview": "SECRET"
        }));
        assert!(line.get("detail").is_none());
        assert!(line.get("preview").is_none());
        assert_eq!(line["id"], "p1");
    }

    #[test]
    fn answered_permission_is_not_pending_after_the_answer_file_is_gone() {
        let lines = vec![
            serde_json::json!({ "kind": "perm", "id": "p1", "session": "s1" }),
            serde_json::json!({ "kind": "perm", "id": "p2", "session": "s2" }),
        ];
        let open = open_perms(&lines, |id| id == "p1");
        assert_eq!(open.len(), 1);
        assert_eq!(open[0]["id"], "p2");
    }
}
