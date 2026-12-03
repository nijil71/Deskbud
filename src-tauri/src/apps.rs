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

/// Update one app, silently. Blocks until its installer is done (minutes for big ones).
pub fn update(id: &str) -> Result<(), String> {
    if !valid_id(id) || id.eq_ignore_ascii_case(SELF_ID) {
        return Err(format!("Can't update \"{id}\" from here"));
    }
    let out = winget(&["upgrade", "--id", id, "--exact", "--silent", "--accept-package-agreements"])?;
    let code = out.status.code().map(|c| c as u32);
    // done, or done once you restart
    if out.status.success() || code == Some(0x8A15_0109) {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stdout);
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
        assert_eq!(update("nijil71.Deskbud").unwrap_err(), "Can't update \"nijil71.Deskbud\" from here");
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
