//! The shelf's "just now" row: your newest screenshot and newest download, ready to drag into an
//! email, a chat or an upload box without going to find them. (Dragging itself is win::drag_files.)
use serde::Serialize;
use std::path::Path;
use std::time::UNIX_EPOCH;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Recent {
    pub path: String,
    /// last modified, ms since 1970
    pub at: u64,
    /// "screenshot" or "download"
    pub kind: &'static str,
}

/// Still being written, or not a real file you'd want: browser partials, temp and system files.
fn skip(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with('.')
        || n.starts_with("~$")
        || n == "desktop.ini"
        || n == "thumbs.db"
        || [".crdownload", ".part", ".partial", ".tmp", ".download", ".opdownload", ".ytdl"].iter().any(|e| n.ends_with(e))
}

/// The most recently modified file directly inside `dir` (not in subfolders).
pub fn newest_in(dir: &Path) -> Option<(String, u64)> {
    let mut best: Option<(String, u64)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if skip(&name) {
            continue;
        }
        let Ok(md) = e.metadata() else { continue };
        if !md.is_file() || md.len() == 0 {
            continue;
        }
        let at = md.modified().ok().max(md.created().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
        if best.as_ref().is_none_or(|b| at > b.1) {
            best = Some((e.path().to_string_lossy().to_string(), at));
        }
    }
    best
}

/// Newest screenshot (Snipping Tool / Win+PrtScn auto-save) and newest download.
pub fn recent() -> Vec<Recent> {
    let mut v = Vec::new();
    if let Some((path, at)) = newest_in(&crate::win::screenshots_dir()) {
        v.push(Recent { path, at, kind: "screenshot" });
    }
    if let Some((path, at)) = newest_in(&crate::win::downloads_dir()) {
        v.push(Recent { path, at, kind: "download" });
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_file_skips_partials_folders_and_empty_files() {
        let d = std::env::temp_dir().join("deskbud-recent-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        assert_eq!(newest_in(&d), None, "nothing yet");
        std::fs::write(d.join("old.pdf"), b"x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(d.join("report.docx"), b"x").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(d.join("movie.mp4.crdownload"), b"x").unwrap(); // still downloading
        std::fs::write(d.join("empty.txt"), b"").unwrap();
        std::fs::write(d.join("sub").join("deeper.txt"), b"x").unwrap();
        let (p, _) = newest_in(&d).unwrap();
        assert!(p.ends_with("report.docx"), "{p}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn skip_names() {
        for n in ["a.crdownload", "B.PART", "x.tmp", "desktop.ini", "~$Budget.xlsx", ".hidden"] {
            assert!(skip(n), "{n}");
        }
        for n in ["photo.png", "Screenshot 2026-12-01 101010.png", "setup.exe", "notes.part1.txt"] {
            assert!(!skip(n), "{n}");
        }
    }
}
