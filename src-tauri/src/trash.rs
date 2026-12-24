//! "Yeet": send dropped files to the Recycle Bin (never a permanent delete).
//! SHFileOperationW with FOF_ALLOWUNDO recycles; FOF_WANTNUKEWARNING makes Windows ask first if
//! something can't go to the bin (too big, a network drive), so nothing is ever destroyed silently.
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::UI::Shell::{
    SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW,
};

/// Paths that must never be yeeted: drive roots and Windows' own folders.
fn refused(p: &Path) -> bool {
    if p.parent().is_none() || p.parent() == Some(Path::new("")) {
        return true;
    }
    let s = p.to_string_lossy().to_lowercase().replace('/', "\\");
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    let pf = ["programfiles", "programfiles(x86)", "programdata"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .map(|v| v.to_lowercase());
    // your own folder, or anything it's in ("C:\Users")
    let home = std::env::var("USERPROFILE").unwrap_or_default().to_lowercase();
    let holds_home = !home.is_empty() && (home == s || home.starts_with(&format!("{s}\\")));
    holds_home || s == win || s.starts_with(&format!("{win}\\")) || pf.into_iter().any(|d| s == d)
}

/// Recycle these files/folders. Ok(n) = how many went; Err if Windows refused or you cancelled.
pub fn recycle(paths: &[String]) -> Result<usize, String> {
    let list: Vec<&String> = paths.iter().filter(|p| Path::new(p).is_absolute() && Path::new(p).exists()).collect();
    if list.is_empty() {
        return Err("Those files are already gone".into());
    }
    if let Some(p) = list.iter().find(|p| refused(Path::new(p))) {
        return Err(format!("I won't throw away {p}"));
    }
    // double-null-terminated list of paths
    let mut from: Vec<u16> = Vec::new();
    for p in &list {
        from.extend(p.encode_utf16());
        from.push(0);
    }
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_WANTNUKEWARNING.0) as u16,
        ..Default::default()
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 {
        return Err(format!("Windows wouldn't recycle it (error {r:#x})"));
    }
    if op.fAnyOperationsAborted.as_bool() {
        return Err("Cancelled".into());
    }
    Ok(list.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_windows_or_your_whole_folder() {
        let home = std::env::var("USERPROFILE").unwrap();
        for p in ["C:\\", "C:\\Windows", "c:/windows/system32", "C:\\Users", "C:\\Program Files", &home] {
            assert!(refused(Path::new(p)), "{p}");
        }
        for p in [format!("{home}\\Downloads\\a.txt"), "D:\\stuff".into(), "C:\\Windowsill\\a".into()] {
            assert!(!refused(Path::new(&p)), "{p}");
        }
        assert!(recycle(&["relative.txt".into()]).is_err());
    }
}
