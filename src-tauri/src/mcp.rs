//! Talking to a tool server over the Model Context Protocol: start its program, ask what tools it has,
//! use one. One JSON message a line, over the program's own input and output; nothing listens on a port.
//! ai/plugs.rs decides which tools are used and asks you first.
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use crate::sync::Mutex;
use std::sync::Arc;
use std::time::Duration;

pub const VERSION: &str = "2025-06-18";

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tool {
    pub name: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub schema: Value,
    /// it says it only looks. Anything that doesn't say so counts as changing something
    #[serde(default)]
    pub looks: bool,
}

type Waiting = Arc<Mutex<HashMap<u64, Sender<Value>>>>;
pub struct Conn {
    child: Mutex<Child>,
    stdin: Arc<Mutex<ChildStdin>>,
    waiting: Waiting,
    next: AtomicU64,
    gone: Arc<AtomicBool>,
    /// the last of what it wrote to its error output, for "why won't it start"
    said: Arc<Mutex<String>>,
}

/// The program a command means: "npx" is npx.cmd in a folder on PATH.
pub fn find(cmd: &str) -> Option<PathBuf> {
    let p = PathBuf::from(cmd);
    let exts = ["exe", "cmd", "bat", "com"];
    let try_at = |p: PathBuf| -> Option<PathBuf> {
        if p.extension().is_some_and(|e| exts.contains(&e.to_string_lossy().to_lowercase().as_str())) && p.is_file() { return Some(p) }
        exts.iter().map(|e| PathBuf::from(format!("{}.{e}", p.display()))).find(|p| p.is_file())
    };
    if p.components().count() > 1 {
        return p.is_absolute().then(|| try_at(p)).flatten();
    }
    // (PATH as it is now, too: Node may have been installed after Deskbud started)
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
    use winreg::enums::*;
    for (root, key) in [(HKEY_CURRENT_USER, "Environment"), (HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")] {
        if let Ok(v) = winreg::RegKey::predef(root).open_subkey(key).and_then(|k| k.get_value::<String, _>("Path")) { dirs.extend(std::env::split_paths(&v)) }
    }
    // never from the folder it happens to run in
    dirs.into_iter().filter(|d| d.is_absolute()).find_map(|d| try_at(d.join(cmd)))
}

impl Conn {
    pub fn open(command: &str, args: &[String], env: &HashMap<String, String>, started: impl Fn(&Child)) -> Result<Conn, String> {
        use std::os::windows::process::CommandExt;
        let exe = find(command).ok_or_else(|| match command {
            "npx" | "node" | "npm" => "It needs Node.js, which isn't on this PC".to_string(),
            "uvx" | "uv" => "It needs uv (for Python tools), which isn't on this PC".into(),
            "docker" => "It needs Docker, which isn't on this PC".into(),
            c => format!("I can't find the program “{c}”"),
        })?;
        let mut c = Command::new(exe);
        c.args(args).envs(env).creation_flags(0x0800_0000).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(h) = std::env::var_os("USERPROFILE") { c.current_dir(h); }
        let mut child = c.spawn().map_err(|e| format!("It didn't start: {e}"))?;
        started(&child);
        let stdin = Arc::new(Mutex::new(child.stdin.take().unwrap()));
        let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let (waiting, gone, said): (Waiting, _, _) = (Default::default(), Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(String::new())));
        let (w, g, i) = (waiting.clone(), gone.clone(), stdin.clone());
        std::thread::spawn(move || {
            let mut r = BufReader::new(out);
            let mut line = Vec::new();
            loop {
                line.clear();
                // (no line is ever this long: something's wrong, or trying to fill the memory)
                match r.by_ref().take(32 << 20).read_until(b'\n', &mut line) { Ok(0) | Err(_) => break, Ok(_) => {} }
                let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
                if v["method"].is_string() {
                    // it asks us something. Only whether we're there is answered: no files, no model
                    if !v["id"].is_null() {
                        let a = if v["method"] == "ping" { json!({ "jsonrpc": "2.0", "id": v["id"], "result": {} }) } else { json!({ "jsonrpc": "2.0", "id": v["id"], "error": { "code": -32601, "message": "not supported" } }) };
                        let _ = writeln!(i.lock().unwrap(), "{a}");
                    }
                } else if let Some(tx) = v["id"].as_u64().and_then(|id| w.lock().unwrap().remove(&id)) {
                    let _ = tx.send(v);
                }
            }
            g.store(true, Ordering::SeqCst);
            w.lock().unwrap().clear(); // whoever waits hears it's over
        });
        let s = said.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(err).split(b'\n').map_while(Result::ok) {
                let mut s = s.lock().unwrap();
                s.push_str(String::from_utf8_lossy(&l).trim());
                s.push('\n');
                if s.len() > 4000 { let cut = (s.len() - 2000..s.len()).find(|&i| s.is_char_boundary(i)).unwrap_or(0); s.drain(..cut); }
            }
        });
        let c = Conn { child: Mutex::new(child), stdin, waiting, next: AtomicU64::new(1), gone, said };
        // (the first start of an npx one downloads it)
        let hi = c.ask("initialize", json!({ "protocolVersion": VERSION, "capabilities": {}, "clientInfo": { "name": "Deskbud", "version": env!("CARGO_PKG_VERSION") } }), Duration::from_secs(120));
        hi.map_err(|e| { let s = c.said.lock().unwrap().lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(200).collect::<String>(); if s.is_empty() { e } else { format!("{e}: {s}") } })?;
        c.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        Ok(c)
    }
    pub fn alive(&self) -> bool {
        !self.gone.load(Ordering::SeqCst)
    }
    fn send(&self, v: &Value) -> Result<(), String> {
        let mut i = self.stdin.lock().unwrap();
        writeln!(i, "{v}").and_then(|_| i.flush()).map_err(|_| "It stopped".to_string())
    }
    pub fn ask(&self, method: &str, params: Value, limit: Duration) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = channel();
        self.waiting.lock().unwrap().insert(id, tx);
        if !self.alive() { self.waiting.lock().unwrap().remove(&id); return Err("It stopped".into()) }
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let v = rx.recv_timeout(limit).map_err(|e| {
            self.waiting.lock().unwrap().remove(&id);
            if e == std::sync::mpsc::RecvTimeoutError::Timeout {
                let _ = self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": id, "reason": "timeout" } }));
                "It took too long to answer".to_string()
            } else { "It stopped".into() }
        })?;
        match v["error"]["message"].as_str() { Some(e) => Err(e.chars().take(300).collect()), None => Ok(v["result"].clone()) }
    }
    pub fn tools(&self) -> Result<Vec<Tool>, String> {
        let (mut out, mut cursor) = (Vec::new(), Value::Null);
        for _ in 0..20 {
            let r = self.ask("tools/list", if cursor.is_null() { json!({}) } else { json!({ "cursor": cursor }) }, Duration::from_secs(30))?;
            for t in r["tools"].as_array().into_iter().flatten() {
                let Some(name) = t["name"].as_str() else { continue };
                let a = &t["annotations"];
                let about = t["description"].as_str().or(t["title"].as_str()).or(a["title"].as_str()).unwrap_or("");
                out.push(Tool { name: name.into(), about: about.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(600).collect(), schema: t["inputSchema"].clone(), looks: a["readOnlyHint"] == true && a["destructiveHint"] != true });
            }
            cursor = r["nextCursor"].clone();
            if cursor.is_null() { break }
        }
        Ok(out)
    }
    /// What it came to, as text. Err: it says it didn't work.
    pub fn call(&self, tool: &str, args: &Value, limit: Duration) -> Result<String, String> {
        let r = self.ask("tools/call", json!({ "name": tool, "arguments": args }), limit)?;
        let mut t: Vec<String> = r["content"].as_array().into_iter().flatten().filter_map(|c| match c["type"].as_str()? {
            "text" => c["text"].as_str().map(str::to_string),
            "resource" => c["resource"]["text"].as_str().map(str::to_string),
            "resource_link" => c["uri"].as_str().map(str::to_string),
            k => Some(format!("({k})")),
        }).collect();
        if t.is_empty() && !r["structuredContent"].is_null() { t.push(r["structuredContent"].to_string()) }
        let t = t.join("\n").trim().to_string();
        if r["isError"] == true { Err(if t.is_empty() { "It didn't work".into() } else { t.chars().take(500).collect() }) } else { Ok(t) }
    }
}
impl Drop for Conn {
    fn drop(&mut self) {
        let mut c = self.child.lock().unwrap();
        // npx.cmd starts node: the whole family goes, not just the first one
        use std::os::windows::process::CommandExt;
        if matches!(c.try_wait(), Ok(None)) {
            let _ = Command::new("taskkill").args(["/PID", &c.id().to_string(), "/T", "/F"]).creation_flags(0x0800_0000).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
        let _ = c.kill();
        let _ = c.wait();
    }
}

// ------------------------------------------------------------------ how one is written down

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Server {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

/// What you pasted: another app's settings ({"mcpServers": {…}}), one entry of it, a command line, or a
/// web address.
pub fn read(text: &str) -> Result<Vec<Server>, String> {
    let t = text.trim().trim_start_matches("```json").trim_matches('`').trim();
    let bad = || "Paste a command like “npx -y some-tool-server”, a web address, or the JSON from its page".to_string();
    if t.is_empty() { return Err(bad()) }
    if t.starts_with(['{', '"']) {
        let v: Value = serde_json::from_str(t).or_else(|_| serde_json::from_str(&format!("{{{}}}", t.trim_end_matches(',')))).map_err(|e| format!("That JSON has a mistake in it: {e}"))?;
        let list = ["mcpServers", "servers", "mcp"].iter().map(|k| &v[*k]).find(|x| x.is_object()).unwrap_or(&v);
        let list = if list["servers"].is_object() { &list["servers"] } else { list };
        let one = |n: &str, s: &Value| -> Option<Server> {
            let strings = |v: &Value| v.as_array().map(|a| a.iter().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).collect::<Vec<_>>()).unwrap_or_default();
            if let Some(u) = s["url"].as_str().or(s["serverUrl"].as_str()).filter(|u| web(u)) {
                let mut r = remote(n, u);
                for (k, v) in s["headers"].as_object().into_iter().flatten() {
                    // (kept out of the command line, where any program could read it)
                    let var = format!("DESKBUD_H{}", r.env.len());
                    r.args.extend(["--header".into(), format!("{k}:${{{var}}}")]);
                    r.env.insert(var, v.as_str()?.to_string());
                }
                return Some(r);
            }
            Some(Server { name: name(n), command: s["command"].as_str()?.trim().into(), args: strings(&s["args"]), env: s["env"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))).collect() })
        };
        let out: Vec<Server> = if list["command"].is_string() || list["url"].is_string() { one(&guess(list), list).into_iter().collect() } else { list.as_object().into_iter().flatten().filter_map(|(n, s)| one(n, s)).collect() };
        return if out.is_empty() { Err(bad()) } else { Ok(out) };
    }
    if web(t) && !t.contains(char::is_whitespace) {
        let host = t.split("//").nth(1).unwrap_or("").split(['/', ':']).next().unwrap_or("");
        let n = host.split('.').find(|p| !["mcp", "www", "api", "server"].contains(p)).unwrap_or(host);
        return Ok(vec![remote(n, t)]);
    }
    let mut w = split(t);
    if t.contains('\n') || w.is_empty() || find(&w[0]).is_none() && !["npx", "uvx", "docker", "node", "python"].contains(&w[0].as_str()) { return Err(bad()) }
    let command = w.remove(0);
    let v = json!({ "command": command, "args": w });
    Ok(vec![Server { name: name(&guess(&v)), command, args: w, env: HashMap::new() }])
}
fn web(u: &str) -> bool {
    u.starts_with("https://") || u.starts_with("http://localhost") || u.starts_with("http://127.0.0.1")
}
/// One on the web: through mcp-remote, which also does its sign-in in your browser.
fn remote(n: &str, url: &str) -> Server {
    Server { name: name(n), command: "npx".into(), args: vec!["-y".into(), "mcp-remote".into(), url.into()], env: HashMap::new() }
}
/// "@modelcontextprotocol/server-github" → GitHub.
fn guess(v: &Value) -> String {
    let args: Vec<&str> = v["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).collect();
    let p = args.iter().find(|a| !a.starts_with('-') && !["run", "exec", "dlx", "tool"].contains(a)).copied().or(v["command"].as_str()).unwrap_or("tools");
    let p = p.rsplit(['/', '\\']).next().unwrap_or(p).split('@').next().unwrap_or(p);
    let p = p.trim_end_matches(".exe").trim_end_matches(".js").trim_end_matches(".py");
    let w: Vec<&str> = p.split(['-', '_', '.']).filter(|x| !x.is_empty() && !["mcp", "server", "servers", "tool", "tools"].contains(x)).collect();
    if w.is_empty() { "tools".into() } else { w.join(" ") }
}
fn name(n: &str) -> String {
    let n: String = n.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(30).collect();
    let mut c = n.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_else(|| "Tools".into())
}
/// A command line into its parts; quotes hold spaces, \ is just a \ as in Windows paths.
fn split(t: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut any) = (Vec::new(), String::new(), None, false);
    for c in t.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => { quote = Some(c); any = true }
            (None, c) if c.is_whitespace() => { if any || !cur.is_empty() { out.push(std::mem::take(&mut cur)); any = false } }
            (_, c) => cur.push(c),
        }
    }
    if any || !cur.is_empty() { out.push(cur) }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_people_paste() {
        let r = |t: &str| read(t).unwrap().remove(0);
        let g = r(r#"{"mcpServers":{"github":{"command":"npx","args":["-y","@modelcontextprotocol/server-github"],"env":{"TOKEN":"x"}}}}"#);
        assert_eq!((g.name.as_str(), g.command.as_str(), g.args.len(), g.env["TOKEN"].as_str()), ("Github", "npx", 2, "x"));
        assert_eq!(r(r#""files": {"command":"npx","args":["-y","x"]},"#).name, "Files");
        assert_eq!(r("npx -y @modelcontextprotocol/server-filesystem \"C:\\My Files\"").args[2], "C:\\My Files");
        assert_eq!(r("npx -y @modelcontextprotocol/server-filesystem@1.2 C:\\x").name, "Filesystem");
        let w = r("https://mcp.notion.com/mcp");
        assert_eq!((w.name.as_str(), w.args[1].as_str()), ("Notion", "mcp-remote"));
        let h = r(r#"{"mcp":{"servers":{"a":{"url":"https://a.dev/mcp","headers":{"Authorization":"Bearer s3cret"}}}}}"#);
        assert!(!h.args.join(" ").contains("s3cret") && h.env.values().any(|v| v == "Bearer s3cret"));
        for b in ["", "hello there", "{", "{}", "http://evil.example/mcp", "rm -rf /\nnpx x"] { assert!(read(b).is_err(), "{b}"); }
    }

    /// A little server in PowerShell: every Windows PC can run this test.
    fn little(body: &str) -> Conn {
        let p = std::env::temp_dir().join(format!("deskbud-mcp-{}-{}.ps1", std::process::id(), body.len()));
        std::fs::write(&p, format!("[Console]::Error.WriteLine('starting up')\nwhile ($null -ne ($l = [Console]::In.ReadLine())) {{ $m = $l | ConvertFrom-Json; if ($null -eq $m.id) {{ continue }}\n $r = $null\n switch ($m.method) {{ 'initialize' {{ $r = '{{\"protocolVersion\":\"2025-06-18\",\"capabilities\":{{}},\"serverInfo\":{{\"name\":\"t\",\"version\":\"1\"}}}}' }}\n{body}\n }}\n if ($r) {{ [Console]::Out.WriteLine('{{\"jsonrpc\":\"2.0\",\"id\":' + $m.id + ',\"result\":' + $r + '}}') }} }}")).unwrap();
        Conn::open("powershell", &["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), p.display().to_string()], &HashMap::new(), |_| {}).unwrap()
    }

    #[test]
    fn a_whole_conversation() {
        let c = little(r#"'tools/list' { if ($m.params.cursor) { $r = '{"tools":[{"name":"add","inputSchema":{"type":"object"}}]}' } else { [Console]::Out.WriteLine('not json at all'); $r = '{"nextCursor":"2","tools":[{"name":"look","description":"Looks\n  at it","annotations":{"readOnlyHint":true}}]}' } }
 'tools/call' { if ($m.params.name -eq 'exit') { exit } elseif ($m.params.name -eq 'slow') { } elseif ($m.params.name -eq 'bad') { $r = '{"isError":true,"content":[{"type":"text","text":"no such page"}]}' } else { $r = '{"content":[{"type":"text","text":"got ' + $m.params.arguments.x + '"}]}' } }"#);
        let t = c.tools().unwrap();
        assert_eq!(t.iter().map(|t| (t.name.as_str(), t.looks)).collect::<Vec<_>>(), [("look", true), ("add", false)]);
        assert_eq!(t[0].about, "Looks at it");
        let s = Duration::from_secs(10);
        assert_eq!(c.call("look", &json!({ "x": 5 }), s).unwrap(), "got 5");
        assert_eq!(c.call("bad", &json!({}), s).unwrap_err(), "no such page");
        assert!(c.call("slow", &json!({}), Duration::from_millis(300)).unwrap_err().contains("too long"));
        assert_eq!(c.call("look", &json!({ "x": 6 }), s).unwrap(), "got 6", "and it goes on after that");
        assert!(c.call("exit", &json!({}), s).is_err());
        assert!(!c.alive() || { std::thread::sleep(Duration::from_millis(500)); !c.alive() });
        assert!(c.call("look", &json!({}), s).unwrap_err().contains("stopped"));
    }

    #[test]
    fn why_it_wont_start() {
        let e = |c: &str, a: &[&str]| Conn::open(c, &a.iter().map(|x| x.to_string()).collect::<Vec<_>>(), &HashMap::new(), |_| {}).err().unwrap();
        assert!(e("no-such-program-here", &[]).contains("can't find"));
        assert!(e("powershell", &["-NoProfile", "-Command", "[Console]::Error.WriteLine('TOKEN is missing'); exit 1"]).contains("TOKEN is missing"));
    }
}
