// Calendar sources for meeting warnings (src/services/calendar.ts does the rest):
//  • Classic Outlook: read from the running Outlook through its COM interface, with a short PowerShell
//    script (no console window). Only when Outlook is already open: we never start it. Read-only:
//    subject, times, location, free/busy, your response and the Teams join link. Never the body.
//  • A calendar link (.ics): Outlook on the web, Google Calendar, iCloud… can publish one. Fetched as text.

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookRead {
    /// "ok" | "closed" (classic Outlook isn't running) | "new" (only the new Outlook, which has no COM) | "error"
    pub status: String,
    /// the script's JSON (events), or the error
    pub data: String,
}

// Restrict() wants dates in the user's short format ('g'), which PowerShell's culture matches.
// IncludeRecurrences + Sort('[Start]') expands recurring meetings into their occurrences.
const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
try { $o = [Runtime.InteropServices.Marshal]::GetActiveObject('Outlook.Application') } catch { 'CLOSED'; exit }
$items = $o.GetNamespace('MAPI').GetDefaultFolder(9).Items
$items.IncludeRecurrences = $true
$items.Sort('[Start]')
$a = (Get-Date).Date.AddDays(-1); $b = (Get-Date).Date.AddDays(__DAYS__)
$r = $items.Restrict("[Start] < '" + $b.ToString('g') + "' AND [End] > '" + $a.ToString('g') + "'")
$teams = 'http://schemas.microsoft.com/mapi/string/{00020329-0000-0000-C000-000000000046}/SkypeTeamsMeetingUrl'
$inv = [Globalization.CultureInfo]::InvariantCulture
$fmt = "yyyy-MM-dd'T'HH':'mm':'ss'Z'"
$out = New-Object System.Collections.ArrayList
$n = 0
$i = $r.GetFirst()
while ($i -ne $null -and $n++ -lt 300) {
  $url = ''
  try { $url = [string]$i.PropertyAccessor.GetProperty($teams) } catch {}
  [void]$out.Add([ordered]@{
    uid = [string]$i.GlobalAppointmentID; title = [string]$i.Subject
    start = $i.StartUTC.ToString($fmt, $inv); end = $i.EndUTC.ToString($fmt, $inv)
    allDay = [bool]$i.AllDayEvent; busy = [int]$i.BusyStatus; resp = [int]$i.ResponseStatus
    status = [int]$i.MeetingStatus; location = [string]$i.Location; url = $url
  })
  $i = $r.GetNext()
}
ConvertTo-Json -InputObject @($out) -Depth 3 -Compress
"#;

fn running(exe: &str) -> bool {
    crate::hush::processes().iter().any(|(_, n)| n == exe)
}

/// Today's (and the next `days` days') appointments from classic Outlook, as JSON.
pub fn outlook(days: u32) -> OutlookRead {
    let res = |status: &str, data: String| OutlookRead { status: status.into(), data };
    if !running("outlook.exe") {
        return res(if running("olk.exe") { "new" } else { "closed" }, String::new());
    }
    let script = SCRIPT.replace("__DAYS__", &days.clamp(1, 14).to_string());
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let child = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &b64(&utf16)])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let Ok(mut child) = child else { return res("error", "Couldn't start PowerShell".into()) };
    // Outlook can hang while it's busy (a modal dialog, a big sync): give up after 40 s
    let t0 = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t0.elapsed() > Duration::from_secs(40) => {
                let _ = child.kill();
                return res("error", "Outlook didn't answer (is a dialog open in Outlook?)".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return res("error", e.to_string()),
        }
    }
    let Ok(out) = child.wait_with_output() else { return res("error", "No answer from PowerShell".into()) };
    let text = String::from_utf8_lossy(&out.stdout).trim().trim_start_matches('\u{feff}').to_string();
    if text == "CLOSED" {
        return res("closed", String::new());
    }
    if !out.status.success() || !text.starts_with('[') {
        let err = String::from_utf8_lossy(&out.stderr);
        let first = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("Outlook didn't answer").trim();
        return res("error", first.chars().take(200).collect());
    }
    res("ok", text)
}

/// Fetch a published calendar (.ics). webcal:// links are the same file over https.
pub fn fetch_ics(url: &str) -> Result<String, String> {
    let url = url.trim();
    let url = match url.strip_prefix("webcal://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    };
    let body = crate::net::get(&url, 20 * 1024 * 1024, Duration::from_secs(45))?;
    let text = String::from_utf8_lossy(&body).into_owned();
    if !text.trim_start_matches('\u{feff}').trim_start().starts_with("BEGIN:VCALENDAR") {
        return Err("That link isn't a calendar (.ics) file".into());
    }
    Ok(text)
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg==");
        assert_eq!(b64(b"fo"), "Zm8=");
        assert_eq!(b64(b"foo"), "Zm9v");
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
    }

    /// The script is valid PowerShell and runs when Outlook isn't open (prints CLOSED, or events).
    #[test]
    #[ignore = "starts PowerShell; run with --ignored"]
    fn outlook_script_runs() {
        let r = outlook(1);
        println!("outlook: {} {}", r.status, r.data.chars().take(300).collect::<String>());
        assert!(["ok", "closed", "new"].contains(&r.status.as_str()), "{} {}", r.status, r.data);
    }
}
