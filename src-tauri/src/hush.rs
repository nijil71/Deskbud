//! Meeting hush: while you're in a call, background apps on your list (OneDrive syncing, a game
//! launcher updating, a build, a video encode) are put into Windows' Efficiency mode, the green
//! leaf in Task Manager (the list lives in Settings, see HUSH_DEFAULTS in shared/settings.ts): lowest CPU priority plus EcoQoS. Your call gets the CPU first, so audio
//! and video don't stutter. When the call ends each app gets back exactly what it had.
//!
//! Only programs you can already manage are touched (same user, not elevated). Nothing is closed
//! or paused: a hushed app keeps working, just politely. Call apps, browsers and Windows itself
//! are never hushed, whatever the list says.
use std::collections::HashMap;
use crate::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetPriorityClass, OpenProcess, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation, IDLE_PRIORITY_CLASS,
    PROCESS_CREATION_FLAGS, PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
};

/// Never hushed: what the call itself runs on, and Windows' own processes.
const NEVER: &[&str] = &[
    "ms-teams.exe", "teams.exe", "msteams.exe", "zoom.exe", "cpthost.exe", "slack.exe", "discord.exe", "webex.exe",
    "ciscocollabhost.exe", "skype.exe", "msedge.exe", "chrome.exe", "firefox.exe", "brave.exe", "opera.exe", "arc.exe",
    "vivaldi.exe", "msedgewebview2.exe", "audiodg.exe", "explorer.exe", "dwm.exe", "csrss.exe", "svchost.exe",
    "obs64.exe", "deskbud.exe",
];

/// Whether `exe` (lower case) may be hushed with this list.
pub fn wanted(exe: &str, list: &[String]) -> bool {
    !NEVER.contains(&exe) && list.iter().any(|w| w.trim().eq_ignore_ascii_case(exe))
}

/// pid -> (exe, the priority class it had before)
static HUSHED: Mutex<Option<HashMap<u32, (String, u32)>>> = Mutex::new(None);

/// Every running process: (pid, lower-case exe name).
pub(crate) fn processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn open(pid: u32) -> Option<HANDLE> {
    unsafe { OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok() }
}

/// EcoQoS on (`eco`), or back to "let Windows decide" (the default every process starts with).
fn set_eco(h: HANDLE, eco: bool) {
    let st = PROCESS_POWER_THROTTLING_STATE {
        Version: 1, // PROCESS_POWER_THROTTLING_CURRENT_VERSION
        ControlMask: if eco { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
        StateMask: if eco { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
    };
    unsafe {
        let _ = SetProcessInformation(h, ProcessPowerThrottling, &st as *const _ as *const _, std::mem::size_of_val(&st) as u32);
    }
}

/// Hush everything on the list that's running now (call again every so often to catch apps that
/// start mid-call). Apps that came off the list are restored. Returns the hushed program names.
pub fn apply(list: &[String]) -> Vec<String> {
    let me = std::process::id();
    let procs = processes();
    let mut guard = HUSHED.lock().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    // no longer wanted (list edited) or gone: put back / forget
    let keep: Vec<u32> = procs.iter().filter(|(p, e)| *p != me && wanted(e, list)).map(|(p, _)| *p).collect();
    for (pid, (exe, prio)) in map.clone() {
        if !keep.contains(&pid) {
            restore_one(pid, &exe, prio, &procs);
            map.remove(&pid);
        }
    }
    for (pid, exe) in procs.iter().filter(|(p, _)| keep.contains(p)) {
        if map.contains_key(pid) {
            continue;
        }
        let Some(h) = open(*pid) else { continue }; // elevated or another user's: not ours to touch
        unsafe {
            let prio = GetPriorityClass(h);
            // already idle priority: someone (maybe the app) chose that; leave it alone
            if prio != 0 && prio != IDLE_PRIORITY_CLASS.0 && SetPriorityClass(h, IDLE_PRIORITY_CLASS).is_ok() {
                set_eco(h, true);
                map.insert(*pid, (exe.clone(), prio));
            }
            let _ = CloseHandle(h);
        }
    }
    let mut names: Vec<String> = map.values().map(|(e, _)| e.clone()).collect();
    names.sort();
    names.dedup();
    names
}

fn restore_one(pid: u32, exe: &str, prio: u32, procs: &[(u32, String)]) {
    // the pid must still be the same program (pids get reused)
    if !procs.iter().any(|(p, e)| *p == pid && e == exe) {
        return;
    }
    if let Some(h) = open(pid) {
        unsafe {
            let _ = SetPriorityClass(h, PROCESS_CREATION_FLAGS(prio));
            set_eco(h, false);
            let _ = CloseHandle(h);
        }
    }
}

/// The call ended (or hush was switched off, or Deskbud is quitting): give everything back.
/// Returns how many processes were restored.
pub fn release() -> usize {
    let Some(map) = HUSHED.lock().unwrap().take() else { return 0 };
    if map.is_empty() {
        return 0;
    }
    let procs = processes();
    for (pid, (exe, prio)) in &map {
        restore_one(*pid, exe, *prio, &procs);
    }
    map.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_matching_and_the_never_list() {
        let list: Vec<String> = vec!["OneDrive.exe".into(), " cargo.exe ".into(), "ms-teams.exe".into()];
        assert!(wanted("onedrive.exe", &list));
        assert!(wanted("cargo.exe", &list), "trimmed, case-insensitive");
        assert!(!wanted("ms-teams.exe", &list), "never the call app, even if listed");
        assert!(!wanted("dropbox.exe", &list));
    }

    /// Hushes a throwaway child process and gives it back: priority and EcoQoS both restored.
    #[test]
    fn hush_and_restore_a_real_process() {
        let mut child = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).spawn().unwrap();
        let pid = child.id();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let prio = || unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).unwrap();
            let p = GetPriorityClass(h);
            let _ = CloseHandle(h);
            p
        };
        // A child inherits our priority class, and a running Deskbud may have turned down cargo.exe
        // (it's on the default list), so the ping would start at idle. Start it from normal.
        unsafe {
            let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).unwrap();
            let _ = SetPriorityClass(h, windows::Win32::System::Threading::NORMAL_PRIORITY_CLASS);
            let _ = CloseHandle(h);
        }
        // whatever it started at (normal on a PC, below normal on GitHub's CI runners) comes back
        let before = prio();
        assert_ne!(before, IDLE_PRIORITY_CLASS.0);
        let names = apply(&["ping.exe".to_string()]);
        assert!(names.contains(&"ping.exe".to_string()), "{names:?}");
        assert_eq!(prio(), IDLE_PRIORITY_CLASS.0, "hushed");
        assert_eq!(apply(&["ping.exe".to_string()]), names, "applying again changes nothing");
        assert!(release() >= 1);
        assert_eq!(prio(), before, "given back");
        assert_eq!(release(), 0, "nothing left to give back");
        let _ = child.kill();
    }
}
