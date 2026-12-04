//! "6 apps have updates": what `winget upgrade` would update, and updating one app on request.
//! winget itself never tells you; the Store only updates Store apps. Nothing is installed unless
//! you click Update. An installer that needs admin rights shows Windows' usual prompt.
use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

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
        return Some(Progress { stage: "download", pct: Some(0), size: None });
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
    // read as it comes, a piece at a time between \r and \n, and pass on what changed
    let mut stdout = child.stdout.take().ok_or("Couldn't read winget")?;
    let (mut all, mut piece) = (Vec::<u8>::new(), Vec::<u8>::new());
    let mut last: Option<Progress> = None;
    let mut buf = [0u8; 4096];
    loop {
        let n = match stdout.read(&mut buf) { Ok(0) | Err(_) => break, Ok(n) => n };
        all.extend_from_slice(&buf[..n]);
        for &b in &buf[..n] {
            if b != b'\r' && b != b'\n' {
                piece.push(b);
                continue;
            }
            let stage = last.as_ref().map(|p| p.stage).unwrap_or("download");
            if let Some(p) = progress_of(&String::from_utf8_lossy(&piece), stage) {
                if last.as_ref() != Some(&p) {
                    on(&p);
                    last = Some(p);
                }
            }
            piece.clear();
        }
    }
    let status = child.wait().map_err(|e| format!("winget stopped: {e}"))?;
    let code = status.code().map(|c| c as u32);
    // done, or done once you restart
    if status.success() || code == Some(0x8A15_0109) {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&all);
    let last = text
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
        assert_eq!(progress_of("Downloading https://example.com/a.exe", "download").unwrap().pct, Some(0));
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
}
