// The buddy's inbox: anything on this PC can page you or ask you something through him.
//
//   deskbud --page "Deploy failed" [--from CI]
//       He holds up a red sign until you click it. Returns at once.
//   deskbud --ask "Ship it to prod?" [--yes Ship] [--no Wait] [--timeout 300] [--from Claude]
//       He asks; waits for your click. Prints the label you chose.
//       Exit code: 0 = yes, 1 = no, 2 = no answer in time (or dismissed), 3 = Deskbud isn't running.
//
// Like the Claude Code hooks (cc.rs) it's plain files in %APPDATA%\com.deskbud.app, no server or
// port: the CLI appends a line to inbox.jsonl, the running buddy tails it, and an answer comes back
// as answers\<id>.txt. Deskbud is a windowed app, so a shell waits for it only when the output is
// captured: `$a = deskbud --ask "…"` (PowerShell) or `a=$(deskbud --ask "…")` (bash).
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Emitter};

fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("com.deskbud.app")
}
fn inbox_file() -> PathBuf {
    dir().join("inbox.jsonl")
}
fn answer_file(id: &str) -> PathBuf {
    dir().join("answers").join(format!("{id}.txt"))
}
/// Present while a request was also sent to your phone (notify.rs): its hook may wait longer.
fn phone_file(id: &str) -> PathBuf {
    dir().join("answers").join(format!("{id}.phone"))
}

pub fn mark_phone(id: &str, on: bool) {
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let p = phone_file(id);
    if on {
        let _ = std::fs::create_dir_all(dir().join("answers"));
        let _ = std::fs::write(p, "");
    } else {
        let _ = std::fs::remove_file(p);
    }
}

fn alive_file() -> PathBuf {
    dir().join("alive")
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn new_id() -> String {
    format!("{:x}{:04x}", now_ms(), std::process::id() & 0xffff)
}

/// Append one request for the buddy.
pub fn post(v: &Value) -> std::io::Result<()> {
    std::fs::create_dir_all(dir())?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(inbox_file())?;
    writeln!(f, "{v}")
}

/// Is the buddy running? (It touches `alive` every few seconds.)
pub fn buddy_running() -> bool {
    std::fs::metadata(alive_file())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < Duration::from_secs(20))
}

/// Wait for the buddy's answer to request `id`: Some("yes" | "no" | "dismiss"), None on timeout.
pub fn wait_answer(id: &str, timeout: Duration) -> Option<String> {
    wait_answer_or_phone(id, timeout, timeout)
}

/// Like wait_answer, but up to `phone` instead of `timeout` once the request went to your phone.
pub fn wait_answer_or_phone(id: &str, timeout: Duration, phone: Duration) -> Option<String> {
    let path = answer_file(id);
    let start = Instant::now();
    let mut limit = timeout;
    let found = loop {
        if start.elapsed() >= limit {
            if limit < phone && phone_file(id).exists() {
                limit = phone;
                continue;
            }
            break None;
        }
        if let Ok(s) = std::fs::read_to_string(&path) {
            let _ = std::fs::remove_file(&path);
            break Some(s.trim().to_string());
        }
        std::thread::sleep(Duration::from_millis(200));
        if start.elapsed().as_secs() % 10 == 0 && !buddy_running() {
            break None; // he quit while we were waiting
        }
    };
    mark_phone(id, false);
    found
}

/// The buddy answered (called from the UI).
pub fn answer(id: &str, value: &str) -> Result<(), String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("bad id".into());
    }
    let path = answer_file(id);
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(path, value).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- command line

#[derive(Debug, PartialEq)]
pub struct Cli {
    pub kind: &'static str, // "page" | "ask"
    pub text: String,
    pub from: String,
    pub yes: String,
    pub no: String,
    pub timeout: u64,
}

/// `--page TEXT` / `--ask TEXT` plus options. Err is a usage message.
pub fn parse(args: &[String]) -> Result<Cli, String> {
    let kind = match args.first().map(String::as_str) {
        Some("--page") => "page",
        Some("--ask") => "ask",
        _ => return Err(USAGE.into()),
    };
    let mut c = Cli { kind, text: String::new(), from: String::new(), yes: "Yes".into(), no: "No".into(), timeout: 600 };
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        let mut val = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value\n\n{USAGE}"));
        match a.as_str() {
            "--from" => c.from = val("--from")?,
            "--yes" => c.yes = val("--yes")?,
            "--no" => c.no = val("--no")?,
            "--timeout" => c.timeout = val("--timeout")?.parse().map_err(|_| format!("--timeout takes seconds\n\n{USAGE}"))?,
            _ if c.text.is_empty() => c.text = a.clone(),
            _ => return Err(format!("unexpected argument: {a}\n\n{USAGE}")),
        }
    }
    let clip = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    c.text = clip(c.text.trim(), 300);
    c.from = clip(c.from.trim(), 40);
    c.yes = clip(c.yes.trim(), 24);
    c.no = clip(c.no.trim(), 24);
    c.timeout = c.timeout.clamp(5, 24 * 3600);
    if c.text.is_empty() {
        return Err(format!("what should he say?\n\n{USAGE}"));
    }
    Ok(c)
}

pub const USAGE: &str = "usage:
  deskbud --page \"text\" [--from NAME]
  deskbud --ask \"question\" [--yes LABEL] [--no LABEL] [--timeout SECONDS] [--from NAME]
--ask prints the label you chose. Exit code: 0 yes, 1 no, 2 no answer, 3 Deskbud isn't running.";

/// A windowed app has no console: borrow the terminal's one (if any) so messages show up there.
fn attach_console() {
    use windows::Win32::System::Console::{AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE};
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if h.map(|h| h.is_invalid() || h.0.is_null()).unwrap_or(true) {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// `deskbud --page/--ask …`: returns the process exit code.
pub fn cli_main(args: &[String]) -> i32 {
    attach_console();
    let c = match parse(args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return 64;
        }
    };
    if !buddy_running() {
        eprintln!("Deskbud isn't running");
        return 3;
    }
    let id = new_id();
    let v = json!({ "kind": c.kind, "id": id, "text": c.text, "from": c.from, "yes": c.yes, "no": c.no, "ts": now_ms() });
    if let Err(e) = post(&v) {
        eprintln!("couldn't reach Deskbud: {e}");
        return 3;
    }
    if c.kind == "page" {
        return 0;
    }
    let got = wait_answer(&id, Duration::from_secs(c.timeout));
    if got.is_none() {
        let _ = post(&json!({ "kind": "cancel", "id": id, "ts": now_ms() })); // take the question down
    }
    match got.as_deref() {
        Some("yes") => { println!("{}", c.yes); 0 }
        Some("no") => { println!("{}", c.no); 1 }
        _ => 2,
    }
}

// ---------------------------------------------------------------- the running buddy's side

/// Tail inbox.jsonl, forward new requests to the UI as "inbox", and keep `alive` fresh.
pub fn worker(app: AppHandle) {
    std::thread::spawn(move || {
        let path = inbox_file();
        let _ = std::fs::create_dir_all(dir());
        // stale answers from a previous run
        if let Ok(rd) = std::fs::read_dir(dir().join("answers")) {
            for e in rd.flatten() {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let mut pos = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0); // old requests are stale
        let mut touched = Instant::now() - Duration::from_secs(60);
        loop {
            if touched.elapsed() >= Duration::from_secs(5) {
                let _ = std::fs::write(alive_file(), now_ms().to_string());
                touched = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(300));
            let Ok(len) = std::fs::metadata(&path).map(|m| m.len()) else { continue };
            if len < pos {
                pos = 0;
            }
            if len == pos {
                if len > 256 * 1024 {
                    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&path) {
                        if f.metadata().map(|m| m.len()).ok() == Some(len) && f.set_len(0).is_ok() {
                            pos = 0;
                        }
                    }
                }
                continue;
            }
            let Ok(mut f) = std::fs::File::open(&path) else { continue };
            if f.seek(SeekFrom::Start(pos)).is_err() {
                continue;
            }
            let mut buf = String::new();
            if f.take(len - pos).read_to_string(&mut buf).is_err() {
                continue;
            }
            let done = buf.rfind('\n').map(|i| i + 1).unwrap_or(0);
            pos += done as u64;
            for l in buf[..done].lines() {
                if let Ok(mut v) = serde_json::from_str::<Value>(l) {
                    // away: also to your phone (marks it `phone`, so the buddy holds it for you)
                    crate::notify::inbox_item(&mut v);
                    let _ = app.emit_to("main", "inbox", v);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn a(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_page_and_ask() {
        let c = parse(&a(&["--page", "Deploy failed", "--from", "CI"])).unwrap();
        assert_eq!((c.kind, c.text.as_str(), c.from.as_str()), ("page", "Deploy failed", "CI"));
        let c = parse(&a(&["--ask", "--yes", "Ship", "Ship it?", "--timeout", "30"])).unwrap();
        assert_eq!((c.kind, c.text.as_str(), c.yes.as_str(), c.no.as_str(), c.timeout), ("ask", "Ship it?", "Ship", "No", 30));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(&a(&["--page"])).is_err(), "no text");
        assert!(parse(&a(&["--ask", "x", "--timeout", "soon"])).is_err());
        assert!(parse(&a(&["--page", "a", "b"])).is_err(), "two texts");
        assert!(parse(&a(&["--from"])).is_err());
        assert_eq!(parse(&a(&["--ask", "x", "--timeout", "1"])).unwrap().timeout, 5, "clamped");
        assert_eq!(parse(&a(&["--page", &"y".repeat(500)])).unwrap().text.len(), 300);
    }

    #[test]
    fn answers_round_trip_and_ids_are_checked() {
        let id = new_id();
        answer(&id, "yes").unwrap();
        assert_eq!(wait_answer(&id, Duration::from_secs(2)).as_deref(), Some("yes"));
        assert!(!answer_file(&id).exists(), "consumed");
        assert!(answer("../evil", "yes").is_err());
        assert!(answer("", "yes").is_err());
    }

    #[test]
    fn a_request_on_your_phone_waits_longer() {
        // not on the phone: gives up at the short limit
        let id = new_id() + "a";
        let t = Instant::now();
        assert_eq!(wait_answer_or_phone(&id, Duration::from_millis(300), Duration::from_secs(5)), None);
        assert!(t.elapsed() < Duration::from_secs(2));
        // on the phone: an answer after the short limit still arrives, and the mark is cleared
        // (the wait gives up if the buddy isn't running: look alive, as he does)
        let _ = std::fs::create_dir_all(dir());
        let _ = std::fs::write(alive_file(), now_ms().to_string());
        let id = new_id() + "b";
        mark_phone(&id, true);
        let id2 = id.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(900));
            answer(&id2, "no").unwrap();
        });
        assert_eq!(wait_answer_or_phone(&id, Duration::from_millis(300), Duration::from_secs(5)).as_deref(), Some("no"));
        assert!(!phone_file(&id).exists());
    }
}
