// Cross-agent attention inbox + day card: read local hook logs, find the matching window.
// Pure matching is unit-tested; focusing uses the existing Win32 helpers.

use serde_json::Value;
use std::path::{Path, PathBuf};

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

/// The day log: one file per (UTC) day, only ever appended to. Several hook processes write at the
/// same moment, so rewriting a shared file would lose lines.
const DAY_MS: u64 = 24 * 3600_000;
/// Today's file and the two before it cover today and yesterday in every time zone.
const DAY_KEEP: u64 = 2;

fn day_file(day: u64) -> String {
    format!("agent-day-{day}.jsonl")
}

/// A day file nobody needs any more (or the single file earlier builds kept).
fn old_day_file(name: &str, today: u64) -> bool {
    if name == "agent-day.jsonl" {
        return true;
    }
    let day = name.strip_prefix("agent-day-").and_then(|n| n.strip_suffix(".jsonl")).and_then(|n| n.parse::<u64>().ok());
    day.is_some_and(|d| d + DAY_KEEP < today)
}

fn read_day_logs(dir: &Path, now: u64) -> Vec<Value> {
    let today = now / DAY_MS;
    (today.saturating_sub(DAY_KEEP)..=today)
        .flat_map(|d| parse_lines(&std::fs::read_to_string(dir.join(day_file(d))).unwrap_or_default()))
        .collect()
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
    joined(read_day_logs(&data_dir(), crate::cc::now_ms()), read_events())
}

/// Every event is written to both files: each counts once.
fn joined(mut day: Vec<Value>, live: Vec<Value>) -> Vec<Value> {
    let key = |e: &Value| ["ts", "event", "agent", "session", "project", "id"].map(|k| e[k].to_string()).join("|");
    let mut seen = std::collections::HashSet::new();
    day.extend(live.into_iter().filter(|e| day_worthy(e["event"].as_str().unwrap_or(""))));
    day.retain(|e| seen.insert(key(e)));
    day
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
        obj.remove("title");
        obj.remove("host");
    }
    v
}

/// Keep today and yesterday's compact events so the day card survives events-file truncation.
pub fn remember_day(line: &Value) {
    remember_in(&data_dir(), line, crate::cc::now_ms());
}

fn remember_in(dir: &Path, line: &Value, now: u64) {
    if !day_worthy(line["event"].as_str().unwrap_or("")) {
        return;
    }
    let _ = std::fs::create_dir_all(dir);
    let today = now / DAY_MS;
    let path = dir.join(day_file(today));
    let first = !path.exists();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        // one write per line: processes writing at once don't mix
        let _ = f.write_all(format!("{}\n", day_line(line)).as_bytes());
    }
    if !first {
        return;
    }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if old_day_file(&e.file_name().to_string_lossy(), today) {
            let _ = std::fs::remove_file(e.path());
        }
    }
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

/// Drop marks of requests that are too old to be listed anyway (Deskbud's start calls this).
pub fn sweep_closed() {
    for e in std::fs::read_dir(closed_dir()).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if old.is_some_and(|a| a.as_millis() as u64 > DAY_MS) {
            let _ = std::fs::remove_file(e.path());
        }
    }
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

/// Where "Go to it" took you.
#[derive(serde::Serialize)]
pub struct Went {
    /// the program that came forward ("claude.exe")
    exe: String,
    /// the session itself is open there, not just the window it's in
    opened: bool,
}

/// Bring the session's terminal or editor forward, or open it in the Claude app (`host`: the app's id
/// for it). None if nothing matching is still open.
pub fn focus_agent(recorded: isize, project: &str, agent: &str, host: &str) -> Option<Went> {
    if let Some(link) = crate::ai::sessions::link(host) {
        // the window first: it may be minimised, and we may bring it forward (you just clicked)
        crate::locks::focus_window(recorded);
        if crate::win::shell_open(&link) {
            return Some(Went { exe: "claude.exe".into(), opened: true });
        }
    }
    focus_window_of(recorded, project, agent).map(|exe| Went { exe, opened: false })
}

fn focus_window_of(recorded: isize, project: &str, agent: &str) -> Option<String> {
    let wins = list_windows();
    let exe = |id: isize| wins.iter().find(|w| w.id == id).map(|w| w.exe.to_ascii_lowercase()).unwrap_or_default();
    if recorded != 0 && crate::locks::focus_window(recorded) {
        return Some(exe(recorded));
    }
    let id = pick_agent_window(&wins, recorded, project, agent);
    (id != 0 && crate::locks::focus_window(id)).then(|| exe(id))
}

/// Permission requests still waiting for Allow / Deny.
pub fn pending_perms() -> Vec<Value> {
    let dir = data_dir();
    let text = std::fs::read_to_string(dir.join("inbox.jsonl")).unwrap_or_default();
    let answered: std::collections::HashSet<String> = read_day_events()
        .into_iter()
        .filter(|e| matches!(e["event"].as_str(), Some("allow" | "deny")))
        .filter_map(|e| e["id"].as_str().map(str::to_string))
        .collect();
    // no hook waits longer than this, whatever became of it
    let oldest = crate::cc::now_ms().saturating_sub(crate::cc::PERM_PHONE_WAIT.as_millis() as u64 + 60_000);
    let lines: Vec<Value> = parse_lines(&text).into_iter().filter(|v| v["ts"].as_u64().unwrap_or(0) >= oldest || v["kind"] == "cancel").collect();
    open_perms(&lines, |id| {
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
    fn an_event_in_both_files_counts_once() {
        let e = |ts: u64, event: &str, session: &str| serde_json::json!({ "ts": ts, "event": event, "agent": "claude", "session": session, "detail": "x" });
        let live = vec![e(1, "prompt", "a"), e(2, "pre", "a"), e(3, "stop", "a"), e(3, "stop", "b"), e(9, "stop", "a")];
        // (the day log keeps no detail, and may hold what the live file has dropped)
        let day = vec![day_line(&e(0, "stop", "a")), day_line(&live[0]), day_line(&live[2]), day_line(&live[3])];
        let v = joined(day, live);
        assert_eq!(v.iter().map(|e| e["ts"].as_u64().unwrap()).collect::<Vec<_>>(), [0, 1, 3, 3, 9]);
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
            "event": "perm", "id": "p1", "detail": "curl -H 'Authorization: Bearer SECRET'", "preview": "SECRET", "title": "SECRET", "host": "local_1"
        }));
        assert!(line.get("title").is_none() && line.get("host").is_none());
        assert!(line.get("detail").is_none());
        assert!(line.get("preview").is_none());
        assert_eq!(line["id"], "p1");
    }

    #[test]
    fn the_day_log_loses_nothing_when_agents_write_at_once() {
        let dir = std::env::temp_dir().join(format!("deskbud-day-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = 100 * DAY_MS + 5;
        for n in ["agent-day.jsonl", "agent-day-97.jsonl", "agent-day-98.jsonl", "keep.jsonl"] {
            std::fs::write(dir.join(n), "").unwrap();
        }
        std::thread::scope(|s| {
            for t in 0..8 {
                let dir = &dir;
                s.spawn(move || {
                    for i in 0..50 {
                        remember_in(dir, &serde_json::json!({ "event": "stop", "session": t, "ts": now + i }), now);
                    }
                });
            }
        });
        assert_eq!(read_day_logs(&dir, now).len(), 400);
        assert_eq!(read_day_logs(&dir, now + DAY_MS).len(), 400, "yesterday is still there");
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(left, ["agent-day-100.jsonl", "agent-day-98.jsonl", "keep.jsonl"]);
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
