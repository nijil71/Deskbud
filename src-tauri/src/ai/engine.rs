//! The on-device model engine, shared by every AI feature (text actions, the organiser, the phone
//! agent, the content index): where the files live, how much RAM is free, starting llama-server
//! the same careful way each time, and talking to it over localhost.
//!
//! Each feature still runs its own server (port, context size, slots and picture reader differ),
//! but they all start through `spawn` and talk through `http`, so a fix lands everywhere at once.
//!
//! Files: %LOCALAPPDATA%\Deskbud\llm\bin\llama-server.exe (+ DLLs), llm\mind\*.gguf (Deskbud
//! Mind, the one text model), llm\mmproj\*.gguf (picture readers), llm\embed\*.gguf (search),
//! and whisper\.
use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// %LOCALAPPDATA%\Deskbud
pub fn base_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Deskbud")
}

/// %LOCALAPPDATA%\Deskbud\llm
pub fn llm_dir() -> PathBuf {
    base_dir().join("llm")
}

pub fn server_exe() -> PathBuf {
    llm_dir().join("bin").join("llama-server.exe")
}

/// Physical memory free right now, in MB.
pub fn free_ram_mb() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.map(|_| m.ullAvailPhys / (1024 * 1024)).unwrap_or(u64::MAX)
}

/// All the PC's physical memory, in MB.
pub fn total_ram_mb() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.map(|_| m.ullTotalPhys / (1024 * 1024)).unwrap_or(u64::MAX)
}

/// Free RAM a model needs on top of its file: with repacking off its weights are only mapped from
/// the file (pages Windows can drop and re-read, never pagefile), and the rest is about 1 GB
/// (KV cache, recurrent state, buffers, tokenizer; measured 2026-12-08: 0.8-1.0 GB for a 2.5 GB model).
pub const MODEL_OVERHEAD_MB: u64 = 1300;

// ------------------------------------------------------------------ model files

/// The .gguf models in a folder (picture readers left out), biggest first, with their size in MB.
pub fn ggufs(dir: &Path) -> Vec<(PathBuf, u64)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<(PathBuf, u64)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "gguf") && !is_mmproj(p))
        .map(|p| {
            let mb = p.metadata().map(|m| m.len() >> 20).unwrap_or(0);
            (p, mb)
        })
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

fn is_mmproj(p: &Path) -> bool {
    p.file_name().unwrap_or_default().to_string_lossy().to_lowercase().contains("mmproj")
}

/// Deskbud's text model: Deskbud Mind, in llm\mind (models.rs downloads it). A model of your own
/// is picked in Settings → AI instead (provider::model_file).
pub fn text_models() -> Vec<(PathBuf, u64)> {
    ggufs(&llm_dir().join("mind"))
}

/// A model's picture reader in llm\mmproj, if there is one: "deskbud-mind-r9.gguf" →
/// "deskbud-mind-mmproj-F16.gguf" (the same family), else, for a model of your own, one that names
/// the same size ("Model-2B-Q4.gguf" → "…-2b-…mmproj…").
pub fn mmproj_for(model: &Path) -> Option<PathBuf> {
    let stem = model.file_stem()?.to_string_lossy().to_lowercase();
    let family = stem.rsplit_once('-').map(|(a, _)| a.to_string()).unwrap_or_else(|| stem.clone());
    let projs: Vec<PathBuf> = std::fs::read_dir(llm_dir().join("mmproj")).ok()?.flatten().map(|e| e.path()).filter(|p| is_mmproj(p) && p.extension().is_some_and(|x| x == "gguf")).collect();
    let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if let Some(p) = projs.iter().find(|p| name(p).starts_with(&format!("{family}-"))) {
        return Some(p.clone());
    }
    let size = ["-0.8b", "-2b", "-4b", "-9b"].into_iter().find(|s| stem.contains(s))?;
    projs.into_iter().find(|p| name(p).contains(size.trim_start_matches('-')))
}

// ------------------------------------------------------------------ the process

/// The settings every CPU server shares. CPU only, on purpose: with Vulkan the model ran on the
/// Iris Xe, the same GPU that draws the screen, and on 2026-12-08 that froze the laptop's screen
/// (only a restart fixed it). On the CPU it writes as fast and loads 3x sooner.
/// RAM (measured on a 2.5 GB model 2026-12-08): repacking keeps a second, private copy of the weights:
/// off, 2275 → 974 MB at the same speed. The RAM prompt cache (8 GB by default) isn't needed for a
/// slot to reuse its prompt: off. The KV cache in 8 bits halves it.
pub const CPU_FLAGS: &[&str] = &["--device", "none", "-ngl", "0", "--no-repack", "-cram", "0", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0"];

/// How a server is started.
pub struct Launch<'a> {
    pub port: u16,
    /// everything else: -m, -c, -np, threads, CPU_FLAGS…
    pub args: &'a [String],
    /// below-normal CPU priority and low memory priority: the desktop and your apps come first
    pub background: bool,
}

/// Start llama-server: on localhost only, no window, killed with Deskbud however it exits.
pub fn spawn(l: &Launch) -> Result<Child, String> {
    use std::os::windows::process::CommandExt;
    let exe = server_exe();
    if !exe.exists() {
        return Err(format!("the AI engine isn't installed ({})", exe.display()));
    }
    let child = Command::new(&exe)
        .args(l.args)
        .args(["--port", &l.port.to_string(), "--host", "127.0.0.1", "--no-webui"])
        .current_dir(exe.parent().unwrap())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000 | if l.background { 0x0000_4000 } else { 0 }) // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
        .spawn()
        .map_err(|e| format!("couldn't start the model ({e})"))?;
    kill_with_us(&child);
    if l.background {
        low_memory_priority(&child);
    }
    Ok(child)
}

/// Wait until the server on `port` answers /health. Err if the process ends, `keep_going` says
/// stop (Err("")), or `limit` passes.
pub fn wait_healthy(port: u16, child: &mut Child, limit: Duration, keep_going: impl Fn() -> bool) -> Result<(), String> {
    let t0 = Instant::now();
    while t0.elapsed() < limit {
        if !keep_going() {
            return Err(String::new());
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            return Err("the model stopped while starting (low on memory?)".into());
        }
        if healthy(port) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err("the model didn't start in time".into())
}

/// A server process that's stopped when dropped.
pub struct Server(pub Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Put a child process in a job object that kills it when Deskbud exits, however it exits.
pub fn kill_with_us(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE};
    static JOB: OnceLock<isize> = OnceLock::new();
    let job = *JOB.get_or_init(|| unsafe {
        let Ok(j) = CreateJobObjectW(None, windows::core::PCWSTR::null()) else { return 0 };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(j, JobObjectExtendedLimitInformation, &info as *const _ as *const core::ffi::c_void, std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
        j.0 as isize // never closed: the handle closing with our process is what kills the server
    });
    if job != 0 {
        unsafe {
            let _ = AssignProcessToJobObject(HANDLE(job as *mut _), HANDLE(child.as_raw_handle()));
        }
    }
}

/// Mark a process's memory low priority: when RAM runs short, Windows takes pages from it before
/// it takes them from Teams or the app you're in.
pub fn low_memory_priority(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Threading::{ProcessMemoryPriority, SetProcessInformation, MEMORY_PRIORITY_INFORMATION, MEMORY_PRIORITY_LOW};
    let info = MEMORY_PRIORITY_INFORMATION { MemoryPriority: MEMORY_PRIORITY_LOW };
    unsafe {
        let _ = SetProcessInformation(HANDLE(child.as_raw_handle()), ProcessMemoryPriority, &info as *const _ as *const core::ffi::c_void, std::mem::size_of::<MEMORY_PRIORITY_INFORMATION>() as u32);
    }
}

// ------------------------------------------------------------------ talking to it

/// One HTTP/1.1 request to a server on localhost: (status, the whole response, headers and all).
/// Bytes that aren't UTF-8 are replaced, never an error.
pub fn http(port: u16, method: &str, path: &str, body: &str, timeout: Duration) -> Option<(u16, String)> {
    http_with(port, Duration::from_millis(500), method, path, body, timeout).ok()
}

/// `http`, saying why it failed, with its own wait to connect.
pub fn http_with(port: u16, connect: Duration, method: &str, path: &str, body: &str, timeout: Duration) -> Result<(u16, String), String> {
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), connect).map_err(|e| format!("connect: {e}"))?;
    s.set_read_timeout(Some(timeout.min(Duration::from_millis(250)))).map_err(|e| e.to_string())?;
    let req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    s.write_all(req.as_bytes()).map_err(|e| format!("send: {e}"))?;
    let mut out = Vec::new();
    let (t, mut b) = (std::time::Instant::now(), [0u8; 16384]);
    loop {
        match s.read(&mut b) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&b[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {
                // you've asked for something else since: hanging up makes the model stop on it too
                if super::voice::called_off() || super::doer::called_off() {
                    return Err("called off".into());
                }
                if t.elapsed() > timeout {
                    return Err("read: timed out".into());
                }
            }
            Err(e) => return Err(format!("read: {e}")),
        }
    }
    let out = String::from_utf8_lossy(&out).into_owned();
    let code = out.split_whitespace().nth(1).and_then(|c| c.parse().ok()).ok_or("no HTTP status")?;
    Ok((code, out))
}

/// POST a JSON body and get what comes of it as it's written, an event at a time; false hangs up,
/// which stops the model too.
pub fn stream(port: u16, path: &str, body: &str, timeout: Duration, on: &mut dyn FnMut(&Value) -> bool) -> Result<(), String> {
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500)).map_err(|e| format!("connect: {e}"))?;
    s.set_read_timeout(Some(Duration::from_millis(250))).map_err(|e| e.to_string())?;
    s.write_all(format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).map_err(|e| format!("send: {e}"))?;
    let (t, mut b, mut buf, mut ok) = (std::time::Instant::now(), [0u8; 4096], Vec::new(), false);
    loop {
        if super::voice::called_off() {
            return Err("called off".into());
        }
        if t.elapsed() > timeout {
            return Err("read: timed out".into());
        }
        match s.read(&mut b) {
            Ok(0) => return if ok { Ok(()) } else { Err("no answer".into()) },
            Ok(n) => buf.extend_from_slice(&b[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => continue,
            Err(e) => return Err(format!("read: {e}")),
        }
        // whole lines only: a letter can be cut in two between reads
        while let Some(i) = buf.iter().position(|c| *c == b'\n') {
            let line: Vec<u8> = buf.drain(..=i).collect();
            let line = String::from_utf8_lossy(&line);
            if line.starts_with("HTTP/") && !line.contains(" 200") {
                return Err(line.trim().to_string());
            }
            let Some(d) = line.trim().strip_prefix("data: ") else { continue };
            if d == "[DONE]" {
                return Ok(());
            }
            if let Ok(v) = serde_json::from_str::<Value>(d) {
                ok = true;
                if !on(&v) {
                    return Ok(());
                }
            }
        }
    }
}

/// The body of a whole response.
pub fn body(resp: &str) -> &str {
    resp.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("")
}

/// The JSON in a body, also when it's wrapped in something else (chunk sizes).
pub fn json_in(b: &str) -> Option<Value> {
    serde_json::from_str(b).ok().or_else(|| serde_json::from_str(b.get(b.find('{')?..=b.rfind('}')?)?).ok())
}

pub fn healthy(port: u16) -> bool {
    http(port, "GET", "/health", "", Duration::from_millis(800)).is_some_and(|(c, _)| c == 200)
}

/// POST a JSON body and read the JSON answer: Err says why (no answer, a status, unreadable).
pub fn post_json(port: u16, path: &str, body: &str, timeout: Duration) -> Result<Value, String> {
    let (code, resp) = http(port, "POST", path, body, timeout).ok_or("the model didn't answer")?;
    let b = self::body(&resp);
    if code != 200 {
        return Err(format!("HTTP {code}: {}", b.chars().take(160).collect::<String>()));
    }
    json_in(b).ok_or_else(|| "the model's answer was unreadable".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_json_from_a_response() {
        let r = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"a\":1}";
        assert_eq!(body(r), "{\"a\":1}");
        assert_eq!(json_in(body(r)).unwrap()["a"], 1);
        // chunked: sizes around it
        assert_eq!(json_in("7\r\n{\"a\":2}\r\n0\r\n").unwrap()["a"], 2);
        assert!(json_in("nothing").is_none());
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("body", |t| { let _ = body(t); }),
            ("json_in", |t| { let _ = json_in(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
