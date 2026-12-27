//! What happens on the desktop, for the buddy to act out: files you copy or cut in Explorer, USB
//! drives coming and going, the Recycle Bin being emptied, the system drive running low.
//! Cheap polling only (a bitmask of drive letters, one shell call for the bin), and nothing about a
//! file but its path and whether it's a folder is read.
use serde::Serialize;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::UI::Shell::{DragQueryFileW, SHEmptyRecycleBinW, SHQueryRecycleBinW, HDROP, SHQUERYRBINFO};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

// ---------------------------------------------------------------- files on the clipboard

#[derive(Serialize, Clone, Debug)]
pub struct ClipFiles {
    /// the first 50 paths
    pub paths: Vec<String>,
    pub count: usize,
    /// how many of them are folders
    pub dirs: usize,
    /// Cut (Explorer's "Preferred DropEffect" says move) rather than Copy
    pub cut: bool,
}

const CF_HDROP: u32 = 15;

/// Files or folders copied / cut in Explorer (CF_HDROP), if that's what's on the clipboard.
pub fn clipboard_files() -> Option<ClipFiles> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP).is_err() {
            return None;
        }
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if !opened {
            return None;
        }
        let out = (|| {
            let h = GetClipboardData(CF_HDROP).ok()?;
            let drop = HDROP(h.0);
            let count = DragQueryFileW(drop, u32::MAX, None) as usize;
            if count == 0 {
                return None;
            }
            let mut paths = Vec::new();
            for i in 0..count.min(50) {
                let mut buf = vec![0u16; 1024];
                let n = DragQueryFileW(drop, i as u32, Some(&mut buf)) as usize;
                if n > 0 {
                    paths.push(String::from_utf16_lossy(&buf[..n]));
                }
            }
            // Explorer's Cut: "Preferred DropEffect" = DROPEFFECT_MOVE (2)
            let fmt = RegisterClipboardFormatW(PCWSTR(wide("Preferred DropEffect").as_ptr()));
            let cut = fmt != 0
                && IsClipboardFormatAvailable(fmt).is_ok()
                && (|| {
                    let h = GetClipboardData(fmt).ok()?;
                    let g = HGLOBAL(h.0);
                    if GlobalSize(g) < 4 {
                        return None;
                    }
                    let p = GlobalLock(g) as *const u32;
                    if p.is_null() {
                        return None;
                    }
                    let v = p.read_unaligned();
                    let _ = GlobalUnlock(g);
                    Some(v & 2 != 0)
                })()
                .unwrap_or(false);
            let dirs = paths.iter().filter(|p| std::path::Path::new(p).is_dir()).count();
            Some(ClipFiles { paths, count, dirs, cut })
        })();
        let _ = CloseClipboard();
        out
    }
}

// ---------------------------------------------------------------- drives

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Drive {
    /// "E:"
    pub letter: String,
    pub label: String,
    /// "usb" (removable), "disk" (a fixed or external disk), "net", "cd"
    pub kind: &'static str,
    pub free: u64,
    pub total: u64,
}

fn drive_info(letter: char) -> Drive {
    let root = format!("{letter}:\\");
    let w = wide(&root);
    let kind = match unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) } {
        2 => "usb",
        4 => "net",
        5 => "cd",
        _ => "disk",
    };
    let mut name = vec![0u16; 261];
    let label = unsafe { GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut name), None, None, None, None) }
        .ok()
        .map(|_| String::from_utf16_lossy(&name[..name.iter().position(|&c| c == 0).unwrap_or(0)]))
        .unwrap_or_default();
    let (mut free, mut total) = (0u64, 0u64);
    let _ = unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None) };
    Drive { letter: format!("{letter}:"), label, kind, free, total }
}

/// Free and total bytes on a drive (or folder).
pub fn space(path: &str) -> Option<(u64, u64)> {
    let w = wide(path);
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None) }.ok()?;
    Some((free, total))
}

/// Eject a drive the way Explorer's "Eject" does. Ok once the letter is gone (up to ~10 s).
pub fn eject(letter: &str) -> Result<(), String> {
    let l = letter.trim_end_matches(['\\', ':']).to_uppercase();
    if l.len() != 1 || !l.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err("That isn't a drive".into());
    }
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_uppercase();
    if sys.starts_with(&l) {
        return Err("That's Windows' own drive".into());
    }
    let ps = format!("(New-Object -ComObject Shell.Application).Namespace(17).ParseName('{l}:').InvokeVerb('Eject')");
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &ps]);
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.output().map_err(|e| e.to_string())?;
    let bit = 1u32 << (l.as_bytes()[0] - b'A');
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(10) {
        if unsafe { GetLogicalDrives() } & bit == 0 {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Err("Windows says something on it is still in use. Close those files and try again".into())
}

// ---------------------------------------------------------------- zip

/// Zip files / folders next to the first one (Windows' own .NET zip; Compress-Archive leaves hidden
/// files out without a word, and stops at 2 GB). Returns the zip's path.
pub fn zip(paths: &[String]) -> Result<String, String> {
    use std::path::Path;
    let list: Vec<&String> = paths.iter().filter(|p| Path::new(p).exists()).collect();
    let first = Path::new(list.first().ok_or("Those files are gone")?);
    let dir = first.parent().ok_or("No folder to put it in")?;
    let stem = if list.len() == 1 {
        // (a folder's name has no extension: "Website v1.2" isn't "Website v1")
        if first.is_dir() { first.file_name() } else { first.file_stem() }.unwrap_or_default().to_string_lossy().to_string()
    } else {
        dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Files".into())
    };
    let mut out = dir.join(format!("{stem}.zip"));
    for n in 2..100 {
        if !out.exists() {
            break;
        }
        out = dir.join(format!("{stem} ({n}).zip"));
    }
    // the paths go in through an environment variable, one per line: no quoting to get wrong
    let ps = include_str!("zip.ps1");
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", ps])
        .env("DESKBUD_ZIP_IN", list.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"))
        .env("DESKBUD_ZIP_OUT", &out);
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let o = cmd.output().map_err(|e| e.to_string())?;
    if !o.status.success() || !out.exists() {
        let _ = std::fs::remove_file(&out); // no half a zip left behind
        let e = String::from_utf8_lossy(&o.stderr);
        return Err(e.lines().find(|l| !l.trim().is_empty()).unwrap_or("Windows couldn't zip it").trim().chars().take(160).collect());
    }
    Ok(out.to_string_lossy().to_string())
}

// ---------------------------------------------------------------- recycle bin

#[derive(Serialize, Clone, Copy, Debug, Default)]
pub struct Bin {
    pub items: i64,
    pub bytes: i64,
}

pub fn bin() -> Bin {
    let mut q = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    match unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut q) } {
        Ok(()) => Bin { items: q.i64NumItems, bytes: q.i64Size },
        Err(_) => Bin::default(),
    }
}

/// Empty the Recycle Bin. Windows shows its own "permanently delete?" question first (no flags).
pub fn empty_bin() -> Result<(), String> {
    unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), 0) }.map_err(|e| e.message().to_string())
}

// ---------------------------------------------------------------- the watcher

#[derive(Serialize, Clone)]
struct DiskLow {
    letter: String,
    free: u64,
    total: u64,
}

/// Drives every 2 s, the bin every 10 s, the system drive every 10 min. Only while he's visible.
pub fn worker(app: AppHandle, st: Arc<crate::Shared>) {
    std::thread::spawn(move || {
        let mut mask = unsafe { GetLogicalDrives() };
        let mut known: Vec<Option<Drive>> = (0..26).map(|i| if mask & (1 << i) != 0 { Some(drive_info((b'A' + i as u8) as char)) } else { None }).collect();
        let mut last_bin = bin();
        let mut tick: u64 = 0;
        let mut disk_at: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            tick += 1;
            let m = unsafe { GetLogicalDrives() };
            if m != mask {
                for i in 0..26u32 {
                    let bit = 1 << i;
                    let letter = (b'A' + i as u8) as char;
                    if m & bit != 0 && mask & bit == 0 {
                        // give Windows a moment to mount it (label and size come a little later)
                        std::thread::sleep(Duration::from_millis(800));
                        let d = drive_info(letter);
                        if d.kind != "net" {
                            let _ = app.emit_to("main", "drive-in", d.clone());
                        }
                        known[i as usize] = Some(d);
                    } else if m & bit == 0 && mask & bit != 0 {
                        if let Some(d) = known[i as usize].take() {
                            if d.kind != "net" {
                                let _ = app.emit_to("main", "drive-out", d);
                            }
                        }
                    }
                }
                mask = m;
            }
            if !st.visible.load(Ordering::Relaxed) {
                continue;
            }
            if tick % 5 == 0 {
                let b = bin();
                if last_bin.items > 0 && b.items == 0 {
                    let _ = app.emit_to("main", "bin-emptied", last_bin);
                } else if b.items > last_bin.items {
                    let _ = app.emit_to("main", "bin-grew", b);
                }
                last_bin = b;
            }
            if disk_at.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
                disk_at = Some(Instant::now());
                let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
                if let Some((free, total)) = space(&format!("{sys}\\")) {
                    // under 10 GB, or under 8 % of the drive
                    if total > 0 && (free < 10 * (1 << 30) || free * 100 / total < 8) {
                        let _ = app.emit_to("main", "disk-low", DiskLow { letter: sys, free, total });
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn zips_a_folder_and_a_file_next_to_them_without_overwriting() {
        let d = std::env::temp_dir().join("deskbud-zip-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Fotos ünï")).unwrap();
        std::fs::write(d.join("Fotos ünï").join("a.txt"), b"hello").unwrap();
        std::fs::write(d.join("b's file.txt"), b"x").unwrap();
        let paths = vec![d.join("Fotos ünï").to_string_lossy().to_string(), d.join("b's file.txt").to_string_lossy().to_string()];
        let z1 = super::zip(&paths).unwrap();
        assert!(z1.ends_with("deskbud-zip-test.zip"), "{z1}");
        assert!(std::fs::metadata(&z1).unwrap().len() > 100);
        let z2 = super::zip(&paths[..1]).unwrap();
        assert!(z2.ends_with("Fotos ünï.zip"), "{z2}");
        let z3 = super::zip(&paths[..1]).unwrap();
        assert!(z3.ends_with("Fotos ünï (2).zip"), "{z3}");
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_file(std::env::temp_dir().join("deskbud-zip-test.zip"));
    }

    #[test]
    fn eject_refuses_the_system_drive_and_nonsense() {
        assert!(super::eject("C:").is_err());
        assert!(super::eject("hello").is_err());
    }

    #[test]
    fn reads_the_bin_and_the_system_drive() {
        let (free, total) = super::space("C:\\").unwrap();
        assert!(total > free && free > 0);
        let b = super::bin();
        assert!(b.items >= 0 && b.bytes >= 0);
    }

    /// Everything goes in: hidden files, empty folders, an open file, odd names, two of the same name.
    #[test]
    fn zips_everything() {
        use std::os::windows::process::CommandExt;
        let d = std::env::temp_dir().join("deskbud zip é 会 [x] & 100%");
        let _ = std::fs::remove_dir_all(&d);
        let f = d.join("Website v1.2");
        std::fs::create_dir_all(f.join("empty")).unwrap();
        std::fs::create_dir_all(f.join("sub ü")).unwrap();
        for (n, t) in [("a.txt", "one"), (".env", "hidden by name"), ("sub ü/naïve 🦊.txt", "two"), ("hidden.txt", "three")] {
            std::fs::write(f.join(n), t).unwrap();
        }
        std::process::Command::new("attrib").arg("+h").arg(f.join("hidden.txt")).creation_flags(0x0800_0000).status().unwrap();
        std::fs::write(d.join("a.txt"), "another a").unwrap();
        let _open = std::fs::OpenOptions::new().write(true).open(f.join("a.txt")).unwrap();
        let s = |p: &std::path::Path| p.to_string_lossy().to_string();
        use super::zip;
        let z = zip(&[s(&f)]).unwrap();
        assert!(z.ends_with("Website v1.2.zip"), "{z}");
        let names = |z: &str| {
            let o = std::process::Command::new("powershell").args(["-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -A System.IO.Compression.FileSystem; ([IO.Compression.ZipFile]::OpenRead($env:Z)).Entries | % { $_.FullName }"]).env("Z", z).creation_flags(0x0800_0000).output().unwrap();
            let mut v: Vec<String> = String::from_utf8_lossy(&o.stdout).lines().map(String::from).collect();
            v.sort();
            v
        };
        assert_eq!(names(&z), ["Website v1.2/.env", "Website v1.2/a.txt", "Website v1.2/empty/", "Website v1.2/hidden.txt", "Website v1.2/sub ü/naïve 🦊.txt"]);
        // the same names when the path comes in its short form (C:\Users\RUNNER~1\…)
        let mut short = [0u16; 1024];
        let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(super::PCWSTR(super::wide(&s(&f)).as_ptr()), Some(&mut short)) } as usize;
        let z3 = zip(&[String::from_utf16_lossy(&short[..n])]).unwrap();
        assert_eq!(names(&z3), names(&z), "{z3}");
        std::fs::remove_file(&z3).unwrap();
        // never over the one before; and two files called a.txt
        let two = zip(&[s(&f.join("a.txt")), s(&d.join("a.txt"))]).unwrap();
        assert_eq!(names(&two), ["a (2).txt", "a.txt"]);
        assert!(zip(&[s(&f)]).unwrap().ends_with("Website v1.2 (2).zip"));
        assert!(zip(&[s(&d.join("gone"))]).is_err());
        drop(_open);
        let _ = std::fs::remove_dir_all(&d);
    }
}
