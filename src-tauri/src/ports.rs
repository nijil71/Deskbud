//! "What's using port 3000?": the programs listening on TCP ports, from Windows' own connection
//! table (the one `netstat -ano` prints). Dev servers (node, python, java, dotnet…) are picked out
//! so the buddy can list them and stop one that's in the way. Nothing is sent anywhere.
//!
//! Stopping: a program with a window is asked to close the normal way (it can still ask to save).
//! A console program (a dev server in a terminal has no window of its own) is ended, like Ctrl+C
//! would. Windows' own services, Explorer and the Docker/WSL relays are never touched.
use serde::Serialize;
use std::collections::BTreeMap;
use windows::Win32::Foundation::{CloseHandle, HANDLE, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Listener {
    pub port: u16,
    pub pid: u32,
    /// e.g. "node.exe" (lower case)
    pub exe: String,
    /// what it's running, when that can be told from its command line: "vite", "manage.py"…
    pub label: String,
    /// the project folder it seems to belong to, if its paths show it
    pub project: String,
    /// only reachable from this PC (127.0.0.1 / ::1)
    pub local: bool,
    /// looks like a development server (a runtime or a debug build), not an app or a service
    pub dev: bool,
    /// why it can't be stopped from here (empty: it can)
    pub keep: String,
}

/// Programs that must never be stopped from the buddy, by exe name.
const PROTECTED: &[&str] = &[
    "system", "svchost.exe", "lsass.exe", "services.exe", "wininit.exe", "winlogon.exe", "csrss.exe", "smss.exe",
    "spoolsv.exe", "explorer.exe", "dwm.exe", "msmpeng.exe", "searchindexer.exe", "deskbud.exe",
];

/// Port forwarders for containers and WSL: stopping them would break Docker or WSL, not the server.
const RELAYS: &[&str] = &["com.docker.backend.exe", "com.docker.proxy.exe", "docker-proxy.exe", "vpnkit.exe", "wslrelay.exe", "wslhost.exe"];

/// Language runtimes and servers people run while developing.
const DEV_EXES: &[&str] = &[
    "node.exe", "bun.exe", "deno.exe", "python.exe", "pythonw.exe", "py.exe", "uvicorn.exe", "gunicorn.exe", "flask.exe",
    "java.exe", "javaw.exe", "dotnet.exe", "ruby.exe", "php.exe", "php-cgi.exe", "go.exe", "air.exe", "hugo.exe",
    "caddy.exe", "nginx.exe", "httpd.exe", "postgres.exe", "mysqld.exe", "mariadbd.exe", "mongod.exe", "redis-server.exe",
    "memurai.exe", "elixir.exe", "erl.exe", "beam.smp.exe", "iisexpress.exe", "esbuild.exe", "rails.exe", "jekyll.exe",
];

fn table(af: u16) -> Vec<u8> {
    let mut size = 0u32;
    unsafe {
        let _ = GetExtendedTcpTable(None, &mut size, false, af as u32, TCP_TABLE_OWNER_PID_LISTENER, 0);
    }
    for _ in 0..3 {
        // the table can grow between the size query and the read
        let mut buf = vec![0u8; size as usize + 1024];
        size = buf.len() as u32;
        let r = unsafe { GetExtendedTcpTable(Some(buf.as_mut_ptr() as *mut _), &mut size, false, af as u32, TCP_TABLE_OWNER_PID_LISTENER, 0) };
        if r == NO_ERROR.0 {
            buf.truncate(size as usize);
            return buf;
        }
    }
    vec![]
}

/// 127.x.x.x: only this PC gets there. (dwLocalAddr is in network order, so 127 is its first byte.)
fn only_here(addr: u32) -> bool {
    addr.to_ne_bytes()[0] == 127
}
/// ::1
fn only_here6(addr: &[u8; 16]) -> bool {
    *addr == std::net::Ipv6Addr::LOCALHOST.octets()
}

/// (port, pid, local only) for every listening socket, IPv4 and IPv6.
fn sockets() -> Vec<(u16, u32, bool)> {
    let mut out = Vec::new();
    let read = |buf: &[u8], row: usize, f: &mut dyn FnMut(*const u8)| {
        if buf.len() < 4 {
            return;
        }
        let n = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
        // rows start after dwNumEntries, aligned to 4
        for i in 0..n {
            let off = 4 + i * row;
            if off + row > buf.len() {
                break;
            }
            f(buf[off..].as_ptr());
        }
    };
    let v4 = table(AF_INET.0);
    read(&v4, std::mem::size_of::<MIB_TCPROW_OWNER_PID>(), &mut |p| {
        let r = unsafe { std::ptr::read_unaligned(p as *const MIB_TCPROW_OWNER_PID) };
        let port = u16::from_be((r.dwLocalPort & 0xFFFF) as u16);
        let local = only_here(r.dwLocalAddr);
        out.push((port, r.dwOwningPid, local));
    });
    let v6 = table(AF_INET6.0);
    read(&v6, std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>(), &mut |p| {
        let r = unsafe { std::ptr::read_unaligned(p as *const MIB_TCP6ROW_OWNER_PID) };
        let port = u16::from_be((r.dwLocalPort & 0xFFFF) as u16);
        let local = only_here6(&r.ucLocalAddr);
        out.push((port, r.dwOwningPid, local));
    });
    out
}

fn full_path(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if ok { String::from_utf16_lossy(&buf[..len as usize]) } else { String::new() }
    }
}

/// The command line another process was started with (Windows 8.1+; works for your own programs).
fn command_line(pid: u32) -> String {
    use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
    const PROCESS_COMMAND_LINE_INFORMATION: PROCESSINFOCLASS = PROCESSINFOCLASS(60);
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = vec![0u8; 8192];
        let mut got = 0u32;
        let st = NtQueryInformationProcess(h, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut got);
        let _ = CloseHandle(h);
        if st.is_err() || (got as usize) < std::mem::size_of::<windows::Win32::Foundation::UNICODE_STRING>() {
            return String::new();
        }
        // the buffer starts with a UNICODE_STRING that points into the rest of the buffer
        let us = std::ptr::read_unaligned(buf.as_ptr() as *const windows::Win32::Foundation::UNICODE_STRING);
        let start = us.Buffer.0 as usize;
        let base = buf.as_ptr() as usize;
        let n = us.Length as usize / 2;
        if start < base || start + n * 2 > base + buf.len() {
            return String::new();
        }
        let s = std::slice::from_raw_parts(us.Buffer.0, n);
        String::from_utf16_lossy(s)
    }
}

/// Split a Windows command line into arguments (quotes respected; good enough for labels).
fn args(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut cur, mut quoted, mut any) = (String::new(), false, false);
    for c in cmd.chars() {
        match c {
            '"' => { quoted = !quoted; any = true; }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() { out.push(std::mem::take(&mut cur)); }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() { out.push(cur); }
    out
}

/// Backslashes only, with `.` and `..` resolved: `a\.bin\..\next` → `a\next`.
fn normalize(p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for (i, part) in p.split(['\\', '/']).enumerate() {
        match part {
            "." => {}
            "" if i > 1 => {} // doubled separators (`.bin\\..`); the two leading ones of a UNC path stay
            ".." if out.last().is_some_and(|l| !l.is_empty() && !l.ends_with(':')) => { out.pop(); }
            s => out.push(s),
        }
    }
    out.join("\\")
}

fn base(p: &str) -> &str {
    p.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(p)
}

/// What a runtime is running, in a word: `node …\node_modules\vite\bin\vite.js` → "vite",
/// `python -m uvicorn app:app` → "uvicorn", `python manage.py runserver` → "manage.py".
pub fn short_label(cmd: &str) -> String {
    let a = args(cmd);
    let mut it = a.iter().skip(1).peekable();
    while let Some(x) = it.next() {
        if x == "-m" {
            return it.next().map(|m| m.split('.').next().unwrap_or(m).to_string()).unwrap_or_default();
        }
        if x.starts_with('-') {
            // flags like --inspect, -r ts-node/register: skip a value that belongs to a short flag
            if (x == "-r" || x == "--require" || x == "--import" || x == "--loader") && it.peek().is_some() { it.next(); }
            continue;
        }
        let norm = normalize(x);
        let lower = norm.to_ascii_lowercase();
        // a package's own bin script: …\node_modules\<pkg>\… or …\node_modules\.bin\<pkg>
        if let Some(i) = lower.rfind("\\node_modules\\") {
            let mut parts = norm[i + 14..].split('\\').filter(|s| !s.is_empty());
            let first = parts.next().unwrap_or("");
            let pkg = match first {
                ".bin" => parts.next().unwrap_or("").to_string(),
                s if s.starts_with('@') => format!("{s}/{}", parts.next().unwrap_or("")),
                s => s.to_string(),
            };
            return pkg.trim_end_matches(".js").trim_end_matches(".cmd").to_string();
        }
        let b = base(x);
        return b.trim_end_matches(".js").trim_end_matches(".mjs").trim_end_matches(".cjs").trim_end_matches(".ts").to_string();
    }
    String::new()
}

/// The project a server belongs to, from the paths in its command line or exe:
/// `C:\code\shop\node_modules\…` → "shop", `C:\code\api\.venv\Scripts\python.exe` → "api",
/// `C:\code\tool\target\debug\tool.exe` → "tool".
pub fn project_of(exe_path: &str, cmd: &str) -> String {
    let mut paths: Vec<String> = vec![exe_path.to_string()];
    paths.extend(args(cmd).into_iter().skip(1));
    for p in paths {
        let norm = p.replace('/', "\\");
        let lower = norm.to_ascii_lowercase();
        for marker in ["\\node_modules\\", "\\.venv\\", "\\venv\\", "\\env\\scripts\\", "\\target\\debug\\", "\\target\\release\\", "\\bin\\debug\\", "\\bin\\release\\"] {
            if let Some(i) = lower.find(marker) {
                let name = base(&norm[..i]);
                if !name.is_empty() && !name.ends_with(':') {
                    return name.to_string();
                }
            }
        }
    }
    String::new()
}

pub fn is_dev(exe: &str, path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    DEV_EXES.contains(&exe) || p.contains("\\target\\debug\\") || p.contains("\\target\\release\\") || p.contains("\\bin\\debug\\")
}

fn keep_reason(pid: u32, exe: &str) -> String {
    if pid <= 4 || PROTECTED.contains(&exe) || pid == std::process::id() {
        "part of Windows".into()
    } else if RELAYS.contains(&exe) {
        "a Docker or WSL port: stop it there".into()
    } else {
        String::new()
    }
}

/// Every listening port with the program behind it, one row per (program, port), by port.
pub fn list() -> Vec<Listener> {
    let mut by: BTreeMap<(u16, u32), bool> = BTreeMap::new();
    for (port, pid, local) in sockets() {
        // listening on both 127.0.0.1 and 0.0.0.0 counts as reachable from outside
        let e = by.entry((port, pid)).or_insert(true);
        *e = *e && local;
    }
    let mut info: BTreeMap<u32, (String, String, String)> = BTreeMap::new();
    by.into_iter()
        .map(|((port, pid), local)| {
            let (exe, path, cmd) = info
                .entry(pid)
                .or_insert_with(|| {
                    let path = if pid <= 4 { String::new() } else { full_path(pid) };
                    let exe = if pid == 4 { "system".into() } else { base(&path).to_lowercase() };
                    let cmd = if exe.is_empty() { String::new() } else { command_line(pid) };
                    (exe, path, cmd)
                })
                .clone();
            let dev = is_dev(&exe, &path);
            Listener {
                port,
                pid,
                label: if dev && !exe.is_empty() { short_label(&cmd) } else { String::new() },
                project: if dev { project_of(&path, &cmd) } else { String::new() },
                keep: keep_reason(pid, &exe),
                exe,
                local,
                dev,
            }
        })
        .collect()
}

/// Stop the program listening on `port`, if it's still `pid` (a program that has quit may have
/// had its process id reused). Returns what happened, in words for the bubble.
pub fn stop(pid: u32, port: u16) -> Result<String, String> {
    let l = list().into_iter().find(|l| l.port == port && l.pid == pid).ok_or("Nothing's listening there any more")?;
    if !l.keep.is_empty() {
        return Err(format!("{} is {}", l.exe, l.keep));
    }
    let name = if l.label.is_empty() { l.exe.clone() } else { format!("{} ({})", l.exe, l.label) };
    // a program with windows: ask it to close like clicking its X
    if crate::locks::ask_close(pid) > 0 {
        return Ok(format!("Asked {name} to close"));
    }
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid).map_err(|_| format!("Windows won't let me stop {name}. It may be running as administrator"))?;
        let r = TerminateProcess(h, 1);
        if r.is_ok() {
            let _ = WaitForSingleObject(h, 3000);
        }
        let _ = CloseHandle(h);
        r.map_err(|e| format!("Couldn't stop {name} ({e})"))?;
    }
    Ok(format!("Stopped {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_port_we_listen_on() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let me = std::process::id();
        let found = list().into_iter().find(|x| x.port == port).expect("our port is listed");
        assert_eq!(found.pid, me);
        assert!(found.local, "bound to 127.0.0.1");
        assert!(!found.keep.is_empty(), "the buddy never stops itself");
        // IPv6 too
        if let Ok(l6) = std::net::TcpListener::bind("[::1]:0") {
            let p6 = l6.local_addr().unwrap().port();
            let f = list().into_iter().find(|x| x.port == p6 && x.pid == me).expect("IPv6 port is listed");
            assert!(f.local, "bound to ::1");
        }
    }

    // Never listen on every address in a test: Windows Firewall asks about each new test program.
    #[test]
    fn knows_what_others_can_reach() {
        use std::net::{Ipv4Addr, Ipv6Addr};
        let v4 = |a: Ipv4Addr| only_here(u32::from_ne_bytes(a.octets()));
        assert!(v4(Ipv4Addr::LOCALHOST) && v4(Ipv4Addr::new(127, 0, 1, 1)));
        assert!(!v4(Ipv4Addr::UNSPECIFIED) && !v4(Ipv4Addr::new(192, 168, 1, 127)));
        assert!(only_here6(&Ipv6Addr::LOCALHOST.octets()));
        assert!(!only_here6(&Ipv6Addr::UNSPECIFIED.octets()) && !only_here6(&"fe80::1".parse::<Ipv6Addr>().unwrap().octets()));
    }

    #[test]
    fn stops_a_dev_server_in_a_console() {
        // a PowerShell "server": listens on a free port, no window of its own
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let ps = format!("$l=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,{port}); $l.Start(); Start-Sleep 30");
        let mut child = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .spawn()
            .unwrap();
        let mut found = None;
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(150));
            found = list().into_iter().find(|x| x.port == port);
            if found.is_some() { break; }
        }
        let f = found.expect("the PowerShell listener shows up");
        assert_eq!(f.pid, child.id());
        assert!(stop(f.pid, port + 1).is_err() || port == u16::MAX, "wrong port: refused");
        let said = stop(f.pid, port).unwrap();
        assert!(said.contains("powershell"), "{said}");
        assert!(child.wait().is_ok());
        assert!(!list().iter().any(|x| x.port == port), "port is free again");
    }

    #[test]
    fn labels_what_a_runtime_is_running() {
        assert_eq!(short_label(r#""C:\Program Files\nodejs\node.exe" C:\code\shop\node_modules\vite\bin\vite.js --port 5173"#), "vite");
        assert_eq!(short_label(r"node C:\code\shop\node_modules\.bin\..\next\dist\bin\next dev"), "next");
        // as npm starts it (seen on a real PC): a doubled backslash before ..
        assert_eq!(short_label(r#""node"   "C:\Users\x\portfolio\node_modules\.bin\\..\vite\bin\vite.js" preview --port 4179"#), "vite");
        assert_eq!(short_label(r"node C:\code\x\node_modules\@angular\cli\bin\ng.js serve"), "@angular/cli");
        assert_eq!(short_label(r"node --inspect -r ts-node/register src/server.ts"), "server");
        assert_eq!(short_label(r"python -m uvicorn app.main:app --reload"), "uvicorn");
        assert_eq!(short_label(r"C:\Python312\python.exe manage.py runserver"), "manage.py");
        assert_eq!(short_label(r"C:\code\tool\target\debug\tool.exe"), "");
        assert_eq!(short_label(""), "");
    }

    #[test]
    fn finds_the_project_from_paths() {
        assert_eq!(project_of(r"C:\Program Files\nodejs\node.exe", r"node C:\code\shop\node_modules\vite\bin\vite.js"), "shop");
        assert_eq!(project_of(r"C:\code\api\.venv\Scripts\python.exe", "python -m uvicorn app:app"), "api");
        assert_eq!(project_of(r"C:\code\tool\target\debug\tool.exe", ""), "tool");
        assert_eq!(project_of(r"C:\Program Files\nodejs\node.exe", "node server.js"), "");
    }

    #[test]
    fn tells_dev_servers_from_apps() {
        assert!(is_dev("node.exe", r"C:\Program Files\nodejs\node.exe"));
        assert!(is_dev("tool.exe", r"C:\code\tool\target\debug\tool.exe"));
        assert!(!is_dev("spotify.exe", r"C:\Users\x\AppData\Roaming\Spotify\Spotify.exe"));
        assert_eq!(keep_reason(4, "system"), "part of Windows");
        assert_eq!(keep_reason(1234, "svchost.exe"), "part of Windows");
        assert!(keep_reason(1234, "wslrelay.exe").contains("Docker"));
        assert_eq!(keep_reason(1234, "node.exe"), "");
    }

    #[test]
    #[ignore]
    fn print_this_pc() {
        for l in list() { println!("{:>5} {:>6} {:<24} {:<10} {:<10} local={} dev={} {}", l.port, l.pid, l.exe, l.label, l.project, l.local, l.dev, l.keep); }
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("args", |t| { let _ = args(t); }),
            ("normalize", |t| { let _ = normalize(t); }),
            ("base", |t| { let _ = base(t); }),
            ("short_label", |t| { let _ = short_label(t); }),
            ("project_of", |t| { let _ = project_of(t, t); let _ = is_dev(t, t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
