// "Who's using this file?": the Windows Restart Manager (the API behind the "file is open in
// another program" dialog) lists the processes holding a file. The buddy can then bring that
// program to the front, or ask it to close the normal way (so it still offers to save your work).
use serde::Serialize;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS, HWND, LPARAM, WPARAM};
use windows::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY, RM_PROCESS_INFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GW_OWNER, SW_RESTORE, WM_CLOSE, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Locker {
    pub pid: u32,
    /// Friendly name from Windows, e.g. "Microsoft Excel"
    pub name: String,
    /// e.g. "excel.exe" (lower case)
    pub exe: String,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The programs (other than us) that have any of these files open. Empty when nothing does.
pub fn lockers(paths: &[String]) -> Result<Vec<Locker>, String> {
    if paths.is_empty() {
        return Ok(vec![]);
    }
    unsafe {
        let mut session = 0u32;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        let r = RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr()));
        if r != ERROR_SUCCESS {
            return Err(format!("Restart Manager unavailable ({})", r.0));
        }
        let out = (|| {
            let wides: Vec<Vec<u16>> = paths.iter().map(|p| wide(p)).collect();
            let ptrs: Vec<PCWSTR> = wides.iter().map(|w| PCWSTR(w.as_ptr())).collect();
            let r = RmRegisterResources(session, Some(&ptrs), None, None);
            if r != ERROR_SUCCESS {
                return Err(format!("Couldn't check that file ({})", r.0));
            }
            let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
            for _ in 0..3 {
                // the list can grow between the size query and the read: retry a couple of times
                let (mut needed, mut n, mut reasons) = (0u32, infos.len() as u32, 0u32);
                let r = RmGetList(session, &mut needed, &mut n, if infos.is_empty() { None } else { Some(infos.as_mut_ptr()) }, &mut reasons);
                if r == ERROR_SUCCESS {
                    infos.truncate(n as usize);
                    break;
                }
                if r != ERROR_MORE_DATA {
                    return Err(format!("Couldn't list who's using it ({})", r.0));
                }
                infos = vec![RM_PROCESS_INFO::default(); needed as usize + 2];
            }
            let me = std::process::id();
            let mut v: Vec<Locker> = infos
                .iter()
                .filter(|i| i.Process.dwProcessId != me && i.Process.dwProcessId != 0)
                .map(|i| {
                    let end = i.strAppName.iter().position(|&c| c == 0).unwrap_or(i.strAppName.len());
                    let name = String::from_utf16_lossy(&i.strAppName[..end]);
                    let pid = i.Process.dwProcessId;
                    let exe = crate::win::process_name(pid);
                    Locker { pid, name: if name.trim().is_empty() { exe.clone() } else { name }, exe }
                })
                .collect();
            v.dedup_by_key(|l| l.pid);
            Ok(v)
        })();
        let _ = RmEndSession(session);
        out
    }
}

/// The program's own top-level windows (visible, not tool windows, not owned popups).
pub(crate) fn app_windows(pid: u32) -> Vec<HWND> {
    struct Ctx { pid: u32, out: Vec<HWND> }
    unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> BOOL {
        let c = &mut *(lp.0 as *mut Ctx);
        let mut p = 0u32;
        GetWindowThreadProcessId(h, Some(&mut p));
        let tool = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        let owned = GetWindow(h, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false);
        if p == c.pid && IsWindowVisible(h).as_bool() && !tool && !owned && GetWindowTextLengthW(h) > 0 {
            c.out.push(h);
        }
        BOOL(1)
    }
    let mut c = Ctx { pid, out: vec![] };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut c as *mut _ as isize));
    }
    c.out
}

/// Bring the program to the front (restoring it if minimized). False if it has no window.
pub fn focus(pid: u32) -> bool {
    let Some(&h) = app_windows(pid).first() else { return false };
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h).as_bool()
    }
}

/// Bring one window (by handle, as the "fg" event reports it) back to the front.
/// False if it's gone, or it's one of ours.
pub fn focus_window(id: isize) -> bool {
    let h = HWND(id as *mut _);
    unsafe {
        if id == 0 || !IsWindow(Some(h)).as_bool() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() {
            return false;
        }
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h).as_bool()
    }
}

/// Ask each of the program's windows to close, like clicking its X: it can still ask to save.
/// Returns how many windows were asked.
pub fn ask_close(pid: u32) -> usize {
    // never us, and never Explorer: it also owns the desktop and taskbar, and closing the
    // desktop window opens the "Shut down Windows" dialog
    if pid == std::process::id() || crate::win::process_name(pid).eq_ignore_ascii_case("explorer.exe") {
        return 0;
    }
    let wins = app_windows(pid);
    for &h in &wins {
        unsafe {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    wins.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn finds_a_file_held_open_by_another_process() {
        let f = std::env::temp_dir().join("deskbud-lock-test.txt");
        std::fs::File::create(&f).unwrap().write_all(b"x").unwrap();
        let path = f.to_string_lossy().to_string();
        assert_eq!(lockers(&[path.clone()]).unwrap(), vec![], "nobody has it open");
        // PowerShell opens it with no sharing and holds it for a few seconds
        let ps = format!("$s=[IO.File]::Open('{}','Open','Read','None'); Start-Sleep 6; $s.Close()", path.replace('\'', "''"));
        let mut child = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ps]).spawn().unwrap();
        let mut found = vec![];
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(150));
            found = lockers(&[path.clone()]).unwrap();
            if !found.is_empty() { break; }
        }
        let _ = child.kill();
        assert!(found.iter().any(|l| l.pid == child.id()), "expected PowerShell (pid {}) in {found:?}", child.id());
        let _ = child.wait();
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn our_own_open_files_are_not_reported() {
        let f = std::env::temp_dir().join("deskbud-lock-self.txt");
        let _held = std::fs::File::create(&f).unwrap();
        assert_eq!(lockers(&[f.to_string_lossy().to_string()]).unwrap(), vec![]);
    }
}
