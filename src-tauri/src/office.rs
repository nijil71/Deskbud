// The Office you already have, as a converter: Word turns a PDF into a document you can edit and any
// document into a PDF, Excel and PowerPoint do their own files. No window, macros off, links not
// followed, your file opened read-only. LibreOffice stays the way without Office (convert.rs).
//
// A small PowerShell script does the talking, so a stuck Office can be ended from outside. Only an
// Office started for this job is ever closed or ended: with your PowerPoint open, there is just that one.
use std::io::BufRead;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use crate::sync::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};

const WORD: &[&str] = &["doc", "docx", "odt", "rtf", "txt"];
const EXCEL: &[&str] = &["xls", "xlsx", "ods", "csv"];
const POINT: &[&str] = &["ppt", "pptx", "odp"];

/// The program for this file, and the number of the format in it.
fn way(from: &str, to: &str) -> Option<(&'static str, i32)> {
    let word = || Some(match to { "pdf" => 17, "docx" => 16, "rtf" => 6, "txt" => 7, "odt" => 23, _ => return None });
    if from == "pdf" { return (to == "docx").then_some(("Word", 16)) }
    if WORD.contains(&from) { return word().map(|n| ("Word", n)) }
    if EXCEL.contains(&from) { return Some(("Excel", match to { "pdf" => 0, "xlsx" => 51, "csv" => 62, "ods" => 60, _ => return None })) }
    if POINT.contains(&from) { return Some(("PowerPoint", match to { "pdf" => 32, "pptx" => 24, "odp" => 35, _ => return None })) }
    None
}
fn installed(app: &str) -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CLASSES_ROOT).open_subkey(format!("{app}.Application\\CLSID")).is_ok()
}
pub fn can(from: &str, to: &str) -> bool {
    way(from, to).is_some_and(|w| installed(w.0))
}
pub fn formats(from: &str) -> Vec<&'static str> {
    ["pdf", "docx", "xlsx", "pptx", "odt", "ods", "odp", "rtf", "txt", "csv"].into_iter().filter(|t| can(from, t)).collect()
}

const START: &str = r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=New-Object Text.UTF8Encoding $false
$src=$env:DESKBUD_SRC; $dst=$env:DESKBUD_DST; $app=$env:DESKBUD_APP; $n=[int]$env:DESKBUD_AS
$exe=@{Word='WINWORD';Excel='EXCEL';PowerPoint='POWERPNT'}[$app]
$before=@(Get-Process $exe -ErrorAction SilentlyContinue | ForEach-Object Id)
# Word says it will convert a PDF, and waits for OK, even when told to be silent: only its own "don't show
# this again" stops that. On for this one file, then as it was
function Reg($do,$more) { $null=Invoke-CimMethod -Namespace root/default -ClassName StdRegProv -MethodName $do -Arguments ($key+$more) }
$warn=$false
if ($src -like '*.pdf') {
  $v=((Get-Item 'Registry::HKEY_CLASSES_ROOT\Word.Application\CurVer').GetValue('') -split '\.')[-1]
  $key=@{hDefKey=[uint32]2147483649;sSubKeyName="Software\Microsoft\Office\$v.0\Word\Options";sValueName='DisableConvertPdfWarning'}
  $had=Invoke-CimMethod -Namespace root/default -ClassName StdRegProv -MethodName GetDWORDValue -Arguments $key
  $warn=$true
  Reg SetDWORDValue @{uValue=[uint32]1}
}
$a=New-Object -ComObject "$app.Application"
$mine=@(Get-CimInstance Win32_Process -Filter "Name='$exe.EXE'" | Where-Object { $before -notcontains $_.ProcessId -and $_.CommandLine -match 'Embedding|Automation' } | ForEach-Object ProcessId)
$mine | ForEach-Object { "pid $_" }
[Console]::Out.Flush()
$was=$a.AutomationSecurity
$d=$null
try {
  $a.AutomationSecurity=3
  if ($app -eq 'Word') {
    $a.DisplayAlerts=0
    $d=$a.Documents.Open($src,$false,$true,$false,'-')
    if ($n -eq 17) { $d.ExportAsFixedFormat($dst,17) }
    elseif ($n -eq 7) { $d.SaveAs2($dst,7,$false,'',$false,'',$false,$false,$false,$false,$false,65001) } # (UTF-8)
    else { $d.SaveAs2($dst,$n) }
  } elseif ($app -eq 'Excel') {
    $a.DisplayAlerts=$false
    $d=$a.Workbooks.Open($src,0,$true,5,'-')
    if ($n -eq 0) { $d.ExportAsFixedFormat(0,$dst) } else { $d.SaveAs($dst,$n) }
  } else {
    $d=$a.Presentations.Open($src,-1,0,0)
    $d.SaveAs($dst,$n)
  }
  'done'
} catch {
  # Office's own reason, in your language: "It exceeds the maximal page size supported by Word."
  if ($_.Exception -is [Runtime.InteropServices.COMException]) { 'why ' + ($_.Exception.Message -split '[\r\n]')[0].Trim() }
} finally {
  if ($d) { if ($app -eq 'PowerPoint') { $d.Close() } elseif ($app -eq 'Excel') { $d.Close($false) } else { $d.Close(0) } }
  $a.AutomationSecurity=$was
  if ($mine.Count) { $a.Quit() }
  if ($warn) { if ($had.ReturnValue -eq 0) { Reg SetDWORDValue @{uValue=$had.uValue} } else { Reg DeleteValue @{} } }
}
"#;

/// What Office said, if a person can do something with it (not "Exception from HRESULT: 0x800A03EC").
fn reason(t: &str) -> Option<String> {
    let t = t.trim().trim_end_matches('.');
    (t.contains(' ') && t.chars().count() < 200 && !t.contains("0x") && !t.contains("RPC")).then(|| t.to_string())
}
/// `dst` is yours already, and empty (filedo::claim). When it doesn't work, clearing it away is yours too.
pub fn convert(src: &Path, dst: &Path, to: &str, stop: &dyn Fn() -> bool) -> Result<(), String> {
    let from = crate::convert::ext_of(src);
    let (app, n) = way(&from, to).ok_or("Office can't do that one")?;
    // a new-style file that isn't a zip inside is locked with a password: Office would ask, unseen
    let mut head = [0u8; 4];
    let _ = std::fs::File::open(src).and_then(|mut f| std::io::Read::read(&mut f, &mut head));
    if from.ends_with('x') && head == [0xD0, 0xCF, 0x11, 0xE0] {
        return Err("It's locked with a password".into());
    }
    let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let mut c = Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", START])
        .env("DESKBUD_SRC", src).env("DESKBUD_DST", dst).env("DESKBUD_APP", app).env("DESKBUD_AS", n.to_string())
        .creation_flags(0x0800_0000)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|e| format!("Couldn't start {app}: {e}"))?;
    let said: Arc<Mutex<Vec<String>>> = Arc::default();
    let out = c.stdout.take();
    let s = said.clone();
    let reader = std::thread::spawn(move || if let Some(o) = out { for l in std::io::BufReader::new(o).lines().map_while(Result::ok) { s.lock().unwrap().push(l) } });
    let t0 = Instant::now();
    let ended = loop {
        if c.try_wait().ok().flatten().is_some() { break None }
        if stop() { break Some("stopped".to_string()) }
        if t0.elapsed() > Duration::from_secs(180) { break Some(format!("{app} took too long with it")) }
        std::thread::sleep(Duration::from_millis(100));
    };
    if let Some(why) = ended {
        let _ = c.kill();
        let _ = c.wait();
        let _ = reader.join();
        // (the script found out which one is ours; none said: nothing is ended)
        for pid in said.lock().unwrap().iter().filter_map(|l| l.strip_prefix("pid ")?.trim().parse::<u32>().ok()) {
            let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).creation_flags(0x0800_0000).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
        return Err(why);
    }
    let _ = reader.join();
    if said.lock().unwrap().iter().any(|l| l.trim() == "done") && dst.metadata().is_ok_and(|m| m.len() > 0) { return Ok(()) }
    let why = said.lock().unwrap().iter().find_map(|l| l.strip_prefix("why ").and_then(reason));
    Err(why.map_or(format!("{app} couldn't open or save it"), |w| format!("{app} says: {w}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_office_says() {
        assert_eq!(reason("We're having trouble opening this PDF. It exceeds the maximal page size supported by Word."), Some("We're having trouble opening this PDF. It exceeds the maximal page size supported by Word".into()));
        assert_eq!(reason("Diese Datei ist beschädigt.").as_deref(), Some("Diese Datei ist beschädigt"));
        for t in ["", "Exception from HRESULT: 0x800A03EC", "Failed"] { assert_eq!(reason(t), None, "{t}") }
    }
    #[test]
    fn who_does_what() {
        assert_eq!(way("pdf", "docx"), Some(("Word", 16)));
        assert_eq!(way("pdf", "xlsx"), None);
        assert_eq!(way("docx", "pdf"), Some(("Word", 17)));
        assert_eq!(way("csv", "pdf"), Some(("Excel", 0)));
        assert_eq!(way("pptx", "docx"), None);
        assert_eq!(way("jpg", "pdf"), None);
    }

    fn pdf_of_size(w: u32, h: u32) -> Vec<u8> {
        let mut s = String::from("%PDF-1.4\n");
        let mut at = Vec::new();
        for o in ["<</Type/Catalog/Pages 2 0 R>>".to_string(), "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(), format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {w} {h}]>>")] {
            at.push(s.len());
            s += &format!("{} 0 obj{o}endobj\n", at.len());
        }
        let x = s.len();
        s += "xref\n0 4\n0000000000 65535 f \n";
        for a in at { s += &format!("{a:010} 00000 n \n") }
        (s + &format!("trailer<</Size 4/Root 1 0 R>>\nstartxref\n{x}\n%%EOF")).into_bytes()
    }
    /// With the real Office, unseen: cargo test --release office_live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn office_live() {
        let d = std::env::temp_dir().join(format!("deskbud-office-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let t = d.join("größe ’n lijst.txt");
        std::fs::write(&t, "\u{feff}Rent agreement\r\nThe rent is 950 a month für Łódź.\r\n").unwrap();
        let c = d.join("money.csv");
        std::fs::write(&c, "what,amount\r\nfood,12\r\nrent,950\r\n").unwrap();
        for (f, to) in [(&t, "pdf"), (&t, "docx"), (&c, "pdf"), (&c, "xlsx")] {
            let o = d.join(format!("{}.{to}", f.file_stem().unwrap().to_string_lossy()));
            std::fs::write(&o, b"").unwrap(); // (claimed, as filedo does)
            let t0 = Instant::now();
            println!("{to}: {:?} {:?}", convert(f, &o, to, &|| false), t0.elapsed());
            assert!(o.metadata().unwrap().len() > 0);
        }
        let p = d.join("größe ’n lijst.pdf");
        let o = d.join("back.docx");
        std::fs::write(&o, b"").unwrap();
        let t0 = Instant::now();
        println!("pdf → docx: {:?} {:?} {} bytes", convert(&p, &o, "docx", &|| false), t0.elapsed(), o.metadata().map_or(0, |m| m.len()));
        assert!(o.metadata().unwrap().len() > 0);
        // a deck, from what PowerPoint makes itself, isn't here: it shares the one you have open
        let txt = d.join("back.txt");
        std::fs::write(&txt, b"").unwrap();
        convert(&o, &txt, "txt", &|| false).unwrap();
        let s = std::fs::read_to_string(&txt).unwrap();
        assert!(s.contains("950 a month für"), "{s}");
        // too big a page for Word: said in its own words
        let mut p = pdf_of_size(1240, 1754);
        std::fs::write(d.join("big.pdf"), std::mem::take(&mut p)).unwrap();
        let e = convert(&d.join("big.pdf"), &d.join("big.docx"), "docx", &|| false).unwrap_err();
        println!("{e}");
        assert!(e.starts_with("Word says: "), "{e}");
        std::thread::sleep(Duration::from_secs(4));
        let left = Command::new("tasklist").output().unwrap().stdout;
        println!("Office still running: {}", String::from_utf8_lossy(&left).lines().filter(|l| l.starts_with("WINWORD") || l.starts_with("EXCEL")).count());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
