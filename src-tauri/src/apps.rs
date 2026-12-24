//! "6 apps have updates": what `winget upgrade` would update, and updating one app on request.
//! winget itself never tells you; the Store only updates Store apps. Nothing is installed unless
//! you click Update. An installer that needs admin rights shows Windows' usual prompt.
use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Deskbud updates itself (update.rs); its winget package is never offered here.
const SELF_ID: &str = "nijil71.deskbud";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct AppUpdate {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
}

/// The rows of winget's table: Name, Id, Version, Available (and Source), in fixed-width columns
/// under a line of dashes. Only the first table: a second one lists pinned apps you must target
/// on purpose. Rows whose Id winget shortened ("…") can't be updated by Id, so they're left out.
pub fn parse(out: &str) -> Vec<AppUpdate> {
    // progress spinners rewrite the line with \r: keep what was written last
    let lines: Vec<&str> = out.lines().map(|l| l.rsplit('\r').next().unwrap_or("").trim_end()).collect();
    let Some(dash) = lines.iter().position(|l| l.len() >= 10 && l.chars().all(|c| c == '-')) else { return vec![] };
    let Some(header) = dash.checked_sub(1).map(|i| lines[i]) else { return vec![] };
    // column starts: where each header word begins
    let hc: Vec<char> = header.chars().collect();
    let starts: Vec<usize> = (0..hc.len()).filter(|&i| hc[i] != ' ' && (i == 0 || hc[i - 1] == ' ')).collect();
    if starts.len() < 4 {
        return vec![];
    }
    let cell = |row: &[char], c: usize| -> String {
        let a = starts[c].min(row.len());
        let b = starts.get(c + 1).copied().unwrap_or(row.len()).min(row.len());
        row[a..b].iter().collect::<String>().trim().to_string()
    };
    let mut out = Vec::new();
    for l in &lines[dash + 1..] {
        let row: Vec<char> = l.chars().collect();
        // the table ends at the first line that doesn't reach the Available column ("32 upgrades available.")
        if row.len() <= starts[3] || row.get(starts[1].saturating_sub(1)) != Some(&' ') {
            break;
        }
        let u = AppUpdate { name: cell(&row, 0), id: cell(&row, 1), version: cell(&row, 2), available: cell(&row, 3) };
        if u.id.is_empty() || u.id.contains(' ') || u.id.ends_with('…') || u.available.is_empty() {
            continue;
        }
        if u.id.to_ascii_lowercase() == SELF_ID {
            continue;
        }
        out.push(u);
    }
    out
}

fn winget(args: &[&str]) -> Result<std::process::Output, String> {
    Command::new(crate::convert::winget()?)
        .creation_flags(CREATE_NO_WINDOW)
        .args(args)
        .args(["--accept-source-agreements", "--disable-interactivity"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Couldn't start winget: {e}"))
}

/// Apps with an update waiting (takes a few seconds: winget refreshes its catalogue).
pub fn list() -> Result<Vec<AppUpdate>, String> {
    let out = winget(&["upgrade"])?;
    Ok(parse(&String::from_utf8_lossy(&out.stdout)))
}

/// A sensible id: what winget ids look like (Publisher.App, letters, digits, . - _ +).
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 120 && id.contains('.') && id.chars().all(|c| c.is_ascii_alphanumeric() || ".-_+".contains(c))
}

/// How an update is going: its stage, and how far the download is (0–100) when winget says.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Progress {
    /// "download", "verify", "install"
    pub stage: &'static str,
    pub pct: Option<u8>,
    /// "12.0 MB / 50.0 MB", when winget shows sizes
    pub size: Option<String>,
}

/// One piece of winget's output (it redraws its progress bar with \r): a stage line, a bar with
/// sizes ("██▒▒  12.0 MB / 50.0 MB") or a bar with a percentage ("██▒▒  45%").
pub fn progress_of(line: &str, stage: &'static str) -> Option<Progress> {
    let l = line.trim();
    if l.is_empty() {
        return None;
    }
    if l.starts_with("Downloading ") {
        // how far comes from watching the file (see `update`); until then, no number
        return Some(Progress { stage: "download", pct: None, size: None });
    }
    if l.contains("verified installer hash") {
        return Some(Progress { stage: "verify", pct: None, size: None });
    }
    if l.starts_with("Starting package install") || l.starts_with("Starting package uninstall") {
        return Some(Progress { stage: "install", pct: None, size: None });
    }
    // the bar: drop its blocks, then read "a UNIT / b UNIT" or "n%"
    let rest: String = l.chars().filter(|c| !"█▒▓░".contains(*c)).collect();
    let rest = rest.trim();
    let num = |t: &str| -> Option<f64> {
        let mut it = t.split_whitespace();
        let v: f64 = it.next()?.parse().ok()?;
        let mult = match it.next()? { "B" => 1e-6, "KB" => 1e-3, "MB" => 1.0, "GB" => 1e3, _ => return None };
        Some(v * mult)
    };
    if let Some((a, b)) = rest.split_once(" / ") {
        if let (Some(x), Some(y)) = (num(a), num(b)) {
            if y > 0.0 {
                let pct = ((x / y) * 100.0).clamp(0.0, 100.0) as u8;
                return Some(Progress { stage: if stage == "install" { "install" } else { "download" }, pct: Some(pct), size: Some(rest.to_string()) });
            }
        }
    }
    if let Some(n) = rest.strip_suffix('%').and_then(|n| n.trim().parse::<f64>().ok()) {
        return Some(Progress { stage, pct: Some(n.clamp(0.0, 100.0) as u8), size: None });
    }
    None
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}

/// "12.4 MB / 65.0 MB" and its percentage, or just "12.4 MB" when the server didn't say the size.
pub fn download_progress(got: u64, total: Option<u64>) -> Progress {
    match total.filter(|&t| t > 0) {
        Some(t) => Progress { stage: "download", pct: Some((got.min(t) * 100 / t) as u8), size: Some(format!("{} / {}", mb(got.min(t)), mb(t))) },
        None => Progress { stage: "download", pct: None, size: Some(mb(got)) },
    }
}

/// How much of this package's installer has come so far: winget downloads into
/// %TEMP%\WinGet\<id>.<version>\ (Delivery Optimization's DO*.tmp, renamed when done). The size is
/// read from an open handle: the folder listing only catches up when the file is closed.
fn downloaded(id: &str, since: SystemTime) -> Option<u64> {
    use std::os::windows::fs::OpenOptionsExt;
    let root = std::env::temp_dir().join("WinGet");
    let prefix = format!("{}.", id.to_ascii_lowercase());
    let since = since - Duration::from_secs(5);
    let mut best: Option<u64> = None;
    for dir in std::fs::read_dir(root).ok()?.flatten() {
        if !dir.file_name().to_string_lossy().to_ascii_lowercase().starts_with(&prefix) || !dir.path().is_dir() {
            continue;
        }
        for f in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
            let Ok(meta) = f.metadata() else { continue };
            // only this run's file, not an installer left from an earlier one
            if !meta.is_file() || meta.created().map_or(true, |c| c < since) {
                continue;
            }
            // FILE_READ_ATTRIBUTES, sharing everything: never in winget's way
            let live = std::fs::OpenOptions::new().access_mode(0x80).share_mode(7).open(f.path()).and_then(|h| h.metadata()).map(|m| m.len());
            let n = live.unwrap_or(meta.len());
            best = Some(best.map_or(n, |b| b.max(n)));
        }
    }
    best
}

/// Update one app, silently, telling `on` how it goes. Blocks until its installer is done
/// (minutes for big ones).
pub fn update(id: &str, mut on: impl FnMut(&Progress)) -> Result<(), String> {
    use std::io::Read;
    if !valid_id(id) || id.eq_ignore_ascii_case(SELF_ID) {
        return Err(format!("Can't update \"{id}\" from here"));
    }
    let mut child = Command::new(crate::convert::winget()?)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["upgrade", "--id", id, "--exact", "--silent", "--accept-package-agreements"])
        .args(["--accept-source-agreements", "--disable-interactivity"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't start winget: {e}"))?;
    // Into a pipe winget prints no progress bar, only "Downloading <url>" and then "verified
    // installer hash" when it's done. So while it downloads, watch the file grow: the server says
    // how big it is, the file in %TEMP%\WinGet says how much has come.
    enum Msg {
        Piece(String),
        Total(u64),
        End,
    }
    let started = SystemTime::now();
    let mut stdout = child.stdout.take().ok_or("Couldn't read winget")?;
    let (tx, rx) = mpsc::channel::<Msg>();
    {
        // read as it comes, a piece at a time between \r and \n
        let tx = tx.clone();
        std::thread::spawn(move || {
            let (mut buf, mut piece) = ([0u8; 4096], Vec::<u8>::new());
            while let Ok(n @ 1..) = stdout.read(&mut buf) {
                for &b in &buf[..n] {
                    if b != b'\r' && b != b'\n' {
                        piece.push(b);
                    } else if !piece.is_empty() {
                        let _ = tx.send(Msg::Piece(String::from_utf8_lossy(&piece).into_owned()));
                        piece.clear();
                    }
                }
            }
            if !piece.is_empty() {
                let _ = tx.send(Msg::Piece(String::from_utf8_lossy(&piece).into_owned()));
            }
            let _ = tx.send(Msg::End);
        });
    }
    let mut all = String::new();
    let mut last: Option<Progress> = None;
    let (mut asked, mut total, mut looked) = (false, None::<u64>, Instant::now());
    let mut tell = |p: Progress, last: &mut Option<Progress>| {
        if last.as_ref() != Some(&p) {
            on(&p);
            *last = Some(p);
        }
    };
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Msg::Piece(s)) => {
                if let Some(url) = s.trim().strip_prefix("Downloading ") {
                    if !asked {
                        asked = true;
                        let (url, tx) = (url.trim().to_string(), tx.clone());
                        std::thread::spawn(move || {
                            if let Ok(n) = crate::net::size(&url, Duration::from_secs(15)) {
                                let _ = tx.send(Msg::Total(n));
                            }
                        });
                    }
                }
                let stage = last.as_ref().map(|p| p.stage).unwrap_or("download");
                if let Some(p) = progress_of(&s, stage) {
                    tell(p, &mut last);
                }
                all.push_str(&s);
                all.push('\n');
            }
            Ok(Msg::Total(n)) => total = Some(n),
            Ok(Msg::End) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if asked && last.as_ref().is_some_and(|p| p.stage == "download") && looked.elapsed() >= Duration::from_millis(450) {
            looked = Instant::now();
            if let Some(got) = downloaded(id, started) {
                tell(download_progress(got, total), &mut last);
            }
        }
    }
    let status = child.wait().map_err(|e| format!("winget stopped: {e}"))?;
    let code = status.code().map(|c| c as u32);
    // done, or done once you restart
    if status.success() || code == Some(0x8A15_0109) {
        return Ok(());
    }
    let last = all
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or("").trim())
        .filter(|l| l.len() > 3 && !l.chars().all(|c| "-\\|/█▒ ".contains(c)))
        .last()
        .unwrap_or("")
        .to_string();
    // winget's installer result codes (APPINSTALLER_CLI_ERROR_*)
    Err(match code {
        Some(0x8A15_002B) | Some(0x8A15_010D) => "It's already up to date".into(),
        Some(0x8A15_0101) | Some(0x8A15_0103) => "Close the app first, then try again".into(),
        Some(0x8A15_0102) => "Another install is running. Try again when it's done".into(),
        Some(0x8A15_010C) => "The install was cancelled".into(),
        Some(0x8A15_0107) => "No internet connection".into(),
        _ if last.is_empty() => "winget couldn't update it".into(),
        _ => last,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "   - \r   \\ \rName                         Id                      Version      Available Source\r\n\
---------------------------------------------------------------------------------------\r\n\
Notion 7.7.1                 Notion.Notion           7.7.1        7.46.0    winget\r\n\
TortoiseSVN 1.14 (64 bit)    TortoiseSVN.TortoiseSVN < 1.15.0     1.15.0    winget\r\n\
Deskbud                      nijil71.Deskbud         1.0.14       1.0.15    winget\r\n\
Very Long Name Here          Some.VeryLongIdThatGot… 1.0          2.0       winget\r\n\
Python 3.13.2 (64-bit)       Python.Python.3.13      3.13.2       3.13.17   winget\r\n\
4 upgrades available.\r\n\
\r\n\
The following packages have an upgrade available, but require explicit targeting for upgrade:\r\n\
Name   Id          Version Available Source\r\n\
-------------------------------------------\r\n\
Pinned Pinned.App  1.0     2.0       winget\r\n";

    #[test]
    fn reads_progress() {
        let p = progress_of("  ██████████▒▒▒▒▒▒▒▒▒▒  12.0 MB / 48.0 MB", "download").unwrap();
        assert_eq!((p.stage, p.pct), ("download", Some(25)));
        assert_eq!(progress_of("  ████████████  1024 KB / 1.00 MB", "download").unwrap().pct, Some(100));
        assert_eq!(progress_of("  ██████▒▒▒▒▒▒  45%", "install").unwrap(), Progress { stage: "install", pct: Some(45), size: None });
        assert_eq!(progress_of("Downloading https://example.com/a.exe", "download").unwrap(), Progress { stage: "download", pct: None, size: None });
        assert_eq!(download_progress(16_250_000, Some(65_000_000)), Progress { stage: "download", pct: Some(25), size: Some("16.2 MB / 65.0 MB".into()) });
        assert_eq!(download_progress(70_000_000, Some(65_000_000)).pct, Some(100));
        assert_eq!(download_progress(3_400_000, None), Progress { stage: "download", pct: None, size: Some("3.4 MB".into()) });
        assert_eq!(progress_of("Successfully verified installer hash", "download").unwrap().stage, "verify");
        assert_eq!(progress_of("Starting package install...", "verify").unwrap().stage, "install");
        assert_eq!(progress_of("   - ", "download"), None);
        assert_eq!(progress_of("Found Cap [CapSoftware.Cap] Version 0.5.7", "download"), None);
    }

    #[test]
    fn parses_the_first_table() {
        let u = parse(SAMPLE);
        let ids: Vec<&str> = u.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["Notion.Notion", "TortoiseSVN.TortoiseSVN", "Python.Python.3.13"], "not Deskbud, not shortened ids, not pinned");
        assert_eq!(u[0], AppUpdate { name: "Notion 7.7.1".into(), id: "Notion.Notion".into(), version: "7.7.1".into(), available: "7.46.0".into() });
        assert_eq!(u[1].version, "< 1.15.0");
        assert_eq!(u[2].name, "Python 3.13.2 (64-bit)");
    }

    #[test]
    fn nothing_to_update() {
        assert!(parse("No installed package found matching input criteria.\r\n").is_empty());
        assert!(parse("").is_empty());
    }

    #[test]
    fn only_real_ids_are_updated() {
        assert!(valid_id("Microsoft.VCRedist.2015+.x64"));
        assert!(!valid_id("Notion"));
        assert!(!valid_id("a.b --override evil"));
        assert!(!valid_id("a.b;calc"));
        assert_eq!(update("nijil71.Deskbud", |_| {}).unwrap_err(), "Can't update \"nijil71.Deskbud\" from here");
    }

    /// The real winget on this PC (cargo test -- --ignored apps): lists without error.
    #[test]
    #[ignore]
    fn real_list() {
        let u = list().unwrap();
        for x in &u {
            println!("{} | {} | {} -> {}", x.name, x.id, x.version, x.available);
        }
    }

    /// The real thing, without installing: `winget download` writes where `upgrade` does, so the
    /// same watching (server size + growing file) should count up to 100%.
    #[test]
    #[ignore]
    fn real_download_progress() {
        use std::io::{BufRead, BufReader};
        let id = "Python.Python.3.8";
        let dir = std::env::temp_dir().join("deskbud-dl-test");
        let started = SystemTime::now();
        let mut child = Command::new(crate::convert::winget().unwrap())
            .creation_flags(CREATE_NO_WINDOW)
            .args(["download", "--id", id, "--exact", "-d", dir.to_str().unwrap(), "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let url = loop {
            let l = lines.next().unwrap().unwrap();
            if let Some(u) = l.trim().strip_prefix("Downloading ") {
                break u.trim().to_string();
            }
        };
        let total = crate::net::size(&url, Duration::from_secs(15)).ok();
        println!("{url}: {total:?} bytes");
        assert!(total.is_some());
        let t0 = Instant::now();
        let mut seen = vec![];
        while child.try_wait().unwrap().is_none() && t0.elapsed() < Duration::from_secs(180) {
            if let Some(got) = downloaded(id, started) {
                let p = download_progress(got, total);
                println!("{:>5.1}s {:?} {}", t0.elapsed().as_secs_f32(), p.pct, p.size.clone().unwrap_or_default());
                seen.extend(p.pct);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(seen.iter().any(|&p| p > 0 && p < 100), "never saw it part-way: {seen:?}");
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("parse", |t| { let _ = parse(t); }),
            ("progress_of", |t| { let _ = progress_of(t, "x"); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
