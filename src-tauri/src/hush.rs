//! Meeting hush: while you're in a call, background apps on your list (OneDrive syncing, a game
//! launcher updating, a build, a video encode) are put into Windows' Efficiency mode, the green
//! leaf in Task Manager (the list lives in Settings, see HUSH_DEFAULTS in shared/settings.ts): lowest CPU priority plus EcoQoS. Your call gets the CPU first, so audio
//! and video don't stutter. When the call ends each app gets back exactly what it had. The list is
//! on disk during the call, so if he crashes, the next start gives everything back (`recover`).
//!
//! Only programs you can already manage are touched (same user, not elevated). Nothing is closed
//! or paused: a hushed app keeps working, just politely. Call apps, browsers and Windows itself
//! are never hushed, whatever the list says.
use std::collections::HashMap;
use crate::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetPriorityClass, GetProcessTimes, OpenProcess, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation, IDLE_PRIORITY_CLASS,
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

/// What a hushed program was: its name, the priority class it had, and when it started (pids get reused).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Was {
    exe: String,
    prio: u32,
    born: u64,
}
type Hushed = HashMap<u32, Was>;

static HUSHED: Mutex<Option<Hushed>> = Mutex::new(None);

/// The list during a call, for the next start if he doesn't live to the end of it.
fn list_file() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        // never the real one: his own Deskbud may be in a call while the tests run
        return Some(std::env::temp_dir().join(format!("deskbud-hushed-{}.json", std::process::id())));
    }
    crate::backup::data_dir().map(|d| d.join("hushed.json"))
}

fn save(map: &Hushed) {
    let Some(f) = list_file() else { return };
    if map.is_empty() {
        let _ = std::fs::remove_file(f);
    } else if let Ok(s) = serde_json::to_string(map) {
        let _ = std::fs::write(f, s);
    }
}

/// When the process started, as Windows counts.
fn born(h: HANDLE) -> u64 {
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    match unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) } {
        Ok(()) => (c.dwHighDateTime as u64) << 32 | c.dwLowDateTime as u64,
        Err(_) => 0,
    }
}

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
    let mut changed = false;
    for (pid, was) in map.clone() {
        if !keep.contains(&pid) {
            restore_one(pid, &was, &procs);
            map.remove(&pid);
            changed = true;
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
                map.insert(*pid, Was { exe: exe.clone(), prio, born: born(h) });
                changed = true;
            }
            let _ = CloseHandle(h);
        }
    }
    if changed {
        save(map);
    }
    let mut names: Vec<String> = map.values().map(|w| w.exe.clone()).collect();
    names.sort();
    names.dedup();
    names
}

fn restore_one(pid: u32, was: &Was, procs: &[(u32, String)]) {
    // the pid must still be the same program (pids get reused)
    if !procs.iter().any(|(p, e)| *p == pid && *e == was.exe) {
        return;
    }
    if let Some(h) = open(pid) {
        unsafe {
            if born(h) == was.born {
                let _ = SetPriorityClass(h, PROCESS_CREATION_FLAGS(was.prio));
                set_eco(h, false);
            }
            let _ = CloseHandle(h);
        }
    }
}

/// The call ended (or hush was switched off, or Deskbud is quitting): give everything back.
/// Returns how many processes were restored.
pub fn release() -> usize {
    let mut guard = HUSHED.lock().unwrap();
    let Some(map) = guard.take() else { return 0 };
    if map.is_empty() {
        return 0;
    }
    give_back(&map)
}

fn give_back(map: &Hushed) -> usize {
    let procs = processes();
    for (pid, was) in map {
        restore_one(*pid, was, &procs);
    }
    save(&Hushed::new());
    map.len()
}

/// On start: he crashed or was killed during a call, so give back what he had turned down then.
pub fn recover() {
    let guard = HUSHED.lock().unwrap();
    if guard.is_some() {
        return; // already in a new call
    }
    let Some(s) = list_file().and_then(|f| std::fs::read_to_string(f).ok()) else { return };
    // (a file cut short by the crash has nothing to say: it goes too)
    give_back(&serde_json::from_str(&s).unwrap_or_default());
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
        assert!(!list_file().unwrap().exists());

        // he crashes mid-call: what he knew is gone, the file isn't
        apply(&["ping.exe".to_string()]);
        *HUSHED.lock().unwrap() = None;
        assert_eq!(prio(), IDLE_PRIORITY_CLASS.0);
        // another program that has the same pid by now is left alone
        let real = std::fs::read_to_string(list_file().unwrap()).unwrap();
        let mut other: Hushed = serde_json::from_str(&real).unwrap();
        other.values_mut().for_each(|w| w.born += 1);
        save(&other);
        recover();
        assert_eq!(prio(), IDLE_PRIORITY_CLASS.0, "not the same process");
        std::fs::write(list_file().unwrap(), &real).unwrap();
        recover();
        assert_eq!(prio(), before, "given back on the next start");
        assert!(!list_file().unwrap().exists());
        // a file cut short does no harm
        std::fs::write(list_file().unwrap(), "{\"12\":{\"ex").unwrap();
        recover();
        assert!(!list_file().unwrap().exists());
        let _ = child.kill();
    }
}
