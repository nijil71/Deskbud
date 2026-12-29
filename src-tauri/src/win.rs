//! Thin, safe-ish wrappers around the Win32 calls Deskbud needs.
#![allow(clippy::missing_safety_doc)]

use serde::Serialize;
use std::ffi::c_void;
use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{FILETIME, HANDLE, HGLOBAL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::RemoteDesktop::{
    WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, OpenInputDesktop, SwitchDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP,
};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_MOVE,
    MOUSEINPUT, VIRTUAL_KEY, VK_F15,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::{
    FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Screenshots, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
    ShellExecuteW, SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetCursorPos, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, GWL_EXSTYLE,
    GWL_STYLE, SW_SHOWNORMAL, WS_CAPTION, WS_EX_TOOLWINDOW,
};

// ---------------------------------------------------------------- input / presence

/// Milliseconds since the last keyboard/mouse input anywhere in the session.
pub fn idle_ms() -> u64 {
    unsafe {
        let mut lii = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut lii).as_bool() {
            GetTickCount().wrapping_sub(lii.dwTime) as u64
        } else {
            0
        }
    }
}

// Keep-alive's nudge (nudge_input) is input as far as Windows is concerned: it resets the idle
// time, which is the point (Teams reads it). Everything that wants to know whether *you* are
// here uses your_idle_ms, which skips over input that came from our own nudge.
static NUDGE_AT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static YOURS_AT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The tick of your last input, given Windows' last input `last`, our last nudge and the previous
/// answer. Input within 1.5 s after a nudge is ours, not yours. Pure (unit-tested).
fn yours_at(last: u32, nudge: u32, prev: u32) -> u32 {
    let ours = nudge != 0 && last.wrapping_sub(nudge) < 1500;
    if ours && prev != 0 { prev } else { last }
}

/// Like idle_ms, but keep-alive's own nudges don't count as you being back.
pub fn your_idle_ms() -> u64 {
    use std::sync::atomic::Ordering::Relaxed;
    unsafe {
        let mut lii = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if !GetLastInputInfo(&mut lii).as_bool() {
            return 0;
        }
        let at = yours_at(lii.dwTime, NUDGE_AT.load(Relaxed), YOURS_AT.load(Relaxed));
        YOURS_AT.store(at, Relaxed);
        GetTickCount().wrapping_sub(at) as u64
    }
}

/// Windows' own word on whether this session is locked. None: it wouldn't say.
fn session_locked() -> Option<bool> {
    unsafe {
        let (mut p, mut n) = (windows::core::PWSTR::null(), 0u32);
        WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut p, &mut n).ok()?;
        if p.is_null() {
            return None;
        }
        let info = (n as usize >= std::mem::size_of::<WTSINFOEXW>()).then(|| std::ptr::read_unaligned(p.0 as *const WTSINFOEXW));
        WTSFreeMemory(p.0 as _);
        let info = info.filter(|i| i.Level == 1)?;
        Some(info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32)
    }
}

/// True when the PC is locked, or Windows has another desktop up (its own "allow this app?" question).
/// The desktop alone doesn't tell: behind the lock screen's picture yours is still the one with the input,
/// so he thought you were at the desk until you'd been idle for two minutes.
pub fn is_locked() -> bool {
    if session_locked() == Some(true) {
        return true;
    }
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) {
            Ok(h) => {
                let ok = SwitchDesktop(h).is_ok();
                let _ = CloseDesktop(h);
                !ok
            }
            Err(_) => true,
        }
    }
}

/// Fullscreen game/video or presentation mode in the foreground.
/// A real fullscreen app (video, game, slideshow, F11 browser) — not just a maximised window.
/// With an auto-hiding taskbar Windows reports QUNS_BUSY for every maximised window, so we
/// double-check the foreground window: no title bar, not maximised, and covering its monitor.
pub fn is_fullscreen_busy() -> bool {
    unsafe {
        let s = match SHQueryUserNotificationState() {
            Ok(s) => s,
            Err(_) => return false,
        };
        if s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE {
            return true;
        }
        if s != QUNS_BUSY {
            return false;
        }
        let fg = GetForegroundWindow();
        if fg.0.is_null() || IsZoomed(fg).as_bool() {
            return false;
        }
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        if style & WS_CAPTION.0 == WS_CAPTION.0 {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return false;
        }
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return false;
        }
        let b = mi.rcMonitor;
        r.left <= b.left && r.top <= b.top && r.right >= b.right && r.bottom >= b.bottom
    }
}

fn known_folder(id: &windows::core::GUID, fallback: &str) -> std::path::PathBuf {
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
            if !s.is_empty() {
                return s.into();
            }
        }
    }
    std::env::var("USERPROFILE").map(|h| std::path::Path::new(&h).join(fallback)).unwrap_or_else(|_| ".".into())
}

/// The user's real Pictures folder (follows OneDrive / folder redirection).
pub fn pictures_dir() -> std::path::PathBuf {
    known_folder(&FOLDERID_Pictures, "Pictures")
}

pub fn documents_dir() -> std::path::PathBuf {
    known_folder(&FOLDERID_Documents, "Documents")
}

/// Where Windows / the Snipping Tool auto-saves screenshots (e.g. OneDrive\Pictures\Screenshots 1).
pub fn screenshots_dir() -> std::path::PathBuf {
    known_folder(&FOLDERID_Screenshots, "Pictures\\Screenshots")
}

/// The user's real Downloads folder.
pub fn downloads_dir() -> std::path::PathBuf {
    known_folder(&FOLDERID_Downloads, "Downloads")
}

/// Where the taskbars are right now (they slide in/out when set to auto-hide).
pub fn taskbars() -> Vec<Rect> {
    let mut v = Vec::new();
    unsafe {
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (main, sec) = (wide("Shell_TrayWnd"), wide("Shell_SecondaryTrayWnd"));
        let mut push = |h: HWND| {
            let mut r = RECT::default();
            if !h.0.is_null() && IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() {
                v.push(r.into());
            }
        };
        if let Ok(h) = FindWindowW(PCWSTR(main.as_ptr()), PCWSTR::null()) {
            push(h);
        }
        let mut prev: Option<HWND> = None;
        while let Ok(h) = FindWindowExW(None, prev, PCWSTR(sec.as_ptr()), PCWSTR::null()) {
            if h.0.is_null() {
                break;
            }
            push(h);
            prev = Some(h);
        }
    }
    v
}

fn mouse(dx: i32, dy: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn key(up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_F15,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// The keep-alive nudge: a 1px mouse wiggle (there and back) plus an F15 tap.
/// Both reset the system idle timer that Teams uses to decide "Away".
pub fn nudge_input() {
    unsafe {
        NUDGE_AT.store(GetTickCount().max(1), std::sync::atomic::Ordering::Relaxed);
        let seq = [mouse(1, 0), mouse(-1, 0), key(false), key(true)];
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn cursor_pos() -> (i32, i32) {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        (p.x, p.y)
    }
}

/// Local time: (weekday 0=Sun, hour, minute)
pub fn local_time() -> (u16, u16, u16) {
    unsafe {
        let t = GetLocalTime();
        (t.wDayOfWeek, t.wHour, t.wMinute)
    }
}

// ---------------------------------------------------------------- monitors & windows

#[derive(Serialize, Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct Monitor {
    pub bounds: Rect,
    pub work: Rect,
    pub scale: f64,
    pub primary: bool,
}

unsafe extern "system" fn mon_cb(h: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
    let out = &mut *(lp.0 as *mut Vec<Monitor>);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(h, &mut mi).as_bool() {
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        out.push(Monitor {
            bounds: mi.rcMonitor.into(),
            work: mi.rcWork.into(),
            scale: dx as f64 / 96.0,
            primary: mi.dwFlags & 1 == 1,
        });
    }
    BOOL(1)
}

pub fn monitors() -> Vec<Monitor> {
    let mut v: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(mon_cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

#[derive(Serialize, Clone, Debug)]
pub struct WinInfo {
    pub id: isize,
    pub title: String,
    pub rect: Rect,
    pub pid: u32,
}

fn window_title(h: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h);
        if n <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; n as usize + 1];
        let len = GetWindowTextW(h, &mut buf);
        String::from_utf16_lossy(&buf[..len.max(0) as usize])
    }
}

fn window_info(h: HWND) -> Option<WinInfo> {
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return None;
        }
        if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return None;
        }
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut c_void, 4);
        if cloaked != 0 {
            return None;
        }
        let title = window_title(h);
        if title.is_empty() || title == "Program Manager" {
            return None;
        }
        let mut r = RECT::default();
        DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut _ as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        )
        .ok()?;
        let rect: Rect = r.into();
        if rect.w < 120 || rect.h < 80 {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        Some(WinInfo { id: h.0 as isize, title, rect, pid })
    }
}

unsafe extern "system" fn win_cb(h: HWND, lp: LPARAM) -> BOOL {
    let out = &mut *(lp.0 as *mut Vec<WinInfo>);
    if let Some(w) = window_info(h) {
        out.push(w);
    }
    BOOL(1)
}

/// Visible top-level app windows in z-order (topmost first).
pub fn windows() -> Vec<WinInfo> {
    let mut v: Vec<WinInfo> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(win_cb), LPARAM(&mut v as *mut _ as isize));
    }
    let me = std::process::id();
    v.retain(|w| w.pid != me);
    v
}

/// The foreground window's handle (0 if none), ours included.
pub fn is_minimized(hwnd: isize) -> bool {
    unsafe { IsIconic(HWND(hwnd as *mut _)).as_bool() }
}
pub fn foreground_hwnd() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Does this window belong to Deskbud (the buddy, Settings, a pinned snip…)?
pub fn is_own(hwnd: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(HWND(hwnd as *mut c_void), Some(&mut pid)) };
    pid == std::process::id()
}

pub fn foreground() -> Option<WinInfo> {
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() {
            return None;
        }
        let w = window_info(h)?;
        if w.pid == std::process::id() {
            return None;
        }
        Some(w)
    }
}

/// The app you're in, for the day log: unlike foreground() it sees every window (the desktop, the
/// Start menu, a file dialog, Deskbud's own panel) so their time isn't credited to the app before.
/// A Store app's window belongs to ApplicationFrameHost: the app itself is its child's process.
/// `cache`: (hwnd, exe) of the last lookup, so a steady window costs no process query.
pub fn foreground_app(cache: &mut (isize, String)) -> Option<(String, String)> {
    use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetWindowThreadProcessId};
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() {
            return Some(("deskbud.exe".into(), String::new()));
        }
        let title = window_title(h);
        if cache.0 != h.0 as isize || cache.1.is_empty() {
            let mut exe = process_name(pid);
            if exe == "applicationframehost.exe" {
                unsafe extern "system" fn child(c: HWND, lp: LPARAM) -> BOOL {
                    let out = &mut *(lp.0 as *mut (u32, u32));
                    let mut p = 0u32;
                    GetWindowThreadProcessId(c, Some(&mut p));
                    if p != 0 && p != out.0 {
                        out.1 = p;
                        return BOOL(0);
                    }
                    BOOL(1)
                }
                let mut found = (pid, 0u32);
                let _ = EnumChildWindows(Some(h), Some(child), LPARAM(&mut found as *mut _ as isize));
                if found.1 != 0 {
                    let inner = process_name(found.1);
                    if !inner.is_empty() {
                        exe = inner;
                    }
                }
            }
            *cache = (h.0 as isize, exe);
        }
        Some((cache.1.clone(), title))
    }
}

// ---------------------------------------------------------------- system stats

pub struct CpuSampler {
    last: Option<(u64, u64)>, // (idle, total)
}
fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}
impl CpuSampler {
    pub fn new() -> Self {
        CpuSampler { last: None }
    }
    /// Percent CPU busy since the previous sample.
    pub fn sample(&mut self) -> f32 {
        unsafe {
            let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
            if GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).is_err() {
                return 0.0;
            }
            let idle = ft(i);
            let total = ft(k) + ft(u); // kernel time includes idle
            let pct = match self.last {
                Some((li, lt)) if total > lt => {
                    let dt = (total - lt) as f64;
                    let di = (idle - li) as f64;
                    ((1.0 - di / dt) * 100.0).clamp(0.0, 100.0) as f32
                }
                _ => 0.0,
            };
            self.last = Some((idle, total));
            pct
        }
    }
}

pub fn mem_load() -> u32 {
    unsafe {
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m).is_ok() {
            m.dwMemoryLoad
        } else {
            0
        }
    }
}

/// (has_battery, percent, charging)
pub fn battery() -> (bool, u8, bool) {
    unsafe {
        let mut s = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut s).is_err() {
            return (false, 100, false);
        }
        let has = s.BatteryFlag != 128 && s.BatteryFlag != 255;
        let pct = if s.BatteryLifePercent == 255 { 100 } else { s.BatteryLifePercent };
        (has, pct, s.ACLineStatus == 1)
    }
}

/// Windows' own estimate of how long the battery lasts, in seconds (None while charging or unknown).
pub fn battery_secs() -> Option<u32> {
    unsafe {
        let mut s = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut s).ok()?;
        (s.ACLineStatus != 1 && s.BatteryLifeTime != u32::MAX && s.BatteryLifeTime > 0).then_some(s.BatteryLifeTime)
    }
}

/// The battery level (%) at which Windows takes its critical action (sleep, hibernate or shut
/// down) on battery, from the active power plan. Apps get no warning when that happens.
pub fn critical_battery_pct() -> Option<u8> {
    use windows::core::GUID;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::System::Power::{PowerGetActiveScheme, PowerReadDCValueIndex};
    const SUB_BATTERY: GUID = GUID::from_u128(0xe73a048d_bf27_4f12_9731_8b2076e8891f);
    const BATLEVELCRIT: GUID = GUID::from_u128(0x9a66d8d7_4ff7_4ef9_b5a2_5a326ca2a469);
    unsafe {
        let mut scheme: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut scheme).is_err() || scheme.is_null() {
            return None;
        }
        let mut v = 0u32;
        let r = PowerReadDCValueIndex(None, Some(scheme), Some(&SUB_BATTERY), Some(&BATLEVELCRIT), &mut v);
        let _ = LocalFree(Some(HLOCAL(scheme as *mut c_void)));
        (r == 0 && v <= 50).then_some(v as u8)
    }
}

/// True when any app is currently using the microphone (= you're in a call).
pub fn mic_in_use() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let base = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(root) =
        base.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone")
    else {
        return false;
    };
    fn active(k: &RegKey) -> bool {
        let start: u64 = k.get_value("LastUsedTimeStart").unwrap_or(0);
        let stop: u64 = k.get_value("LastUsedTimeStop").unwrap_or(1);
        start != 0 && stop == 0
    }
    // his own ears (ai/ears.rs) aren't a call; Windows files them under our path, # for \
    let own = std::env::current_exe().map(|p| p.to_string_lossy().replace('\\', "#")).unwrap_or_default();
    for name in root.enum_keys().flatten() {
        let Ok(k) = root.open_subkey(&name) else { continue };
        if name == "NonPackaged" {
            for sub in k.enum_keys().flatten().filter(|s| !s.eq_ignore_ascii_case(&own)) {
                if let Ok(sk) = k.open_subkey(&sub) {
                    if active(&sk) {
                        return true;
                    }
                }
            }
        } else if active(&k) {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------- clipboard

pub fn clipboard_seq() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

const CF_UNICODETEXT: u32 = 13;

fn clip_format(name: &str) -> u32 {
    let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) }
}

/// The opt-out formats password managers set (read while the clipboard is open).
/// https://learn.microsoft.com/windows/win32/dataxchg/clipboard-formats#cloud-clipboard-and-clipboard-history-formats
unsafe fn clipboard_flags() -> crate::clip::Flags {
    let has = |f: u32| f != 0 && IsClipboardFormatAvailable(f).is_ok();
    let exclude = has(clip_format("ExcludeClipboardContentFromMonitorProcessing")) || has(clip_format("Clipboard Viewer Ignore"));
    let hist = clip_format("CanIncludeInClipboardHistory");
    let no_history = has(hist)
        && (|| {
            let h = GetClipboardData(hist).ok()?;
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
            Some(v == 0)
        })()
        .unwrap_or(false);
    crate::clip::Flags { exclude, no_history }
}

/// The clipboard text plus whether the copying app asked monitors to ignore it.
/// The start of it when it's enormous: this is for looking at, not for putting back.
pub fn clipboard_text() -> Option<(String, crate::clip::Flags)> {
    clipboard_text_to(200_000)
}
/// All of it.
pub fn clipboard_text_whole() -> Option<(String, crate::clip::Flags)> {
    clipboard_text_to(usize::MAX)
}
fn clipboard_text_to(most: usize) -> Option<(String, crate::clip::Flags)> {
    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        if !opened {
            return None;
        }
        let out = (|| {
            let flags = clipboard_flags();
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < most && *p.add(len) != 0 {
                len += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            let _ = GlobalUnlock(g);
            Some((s, flags))
        })();
        let _ = CloseClipboard();
        out
    }
}

const CF_DIB: u32 = 8;

pub fn clipboard_has_image() -> bool {
    unsafe { windows::Win32::System::DataExchange::IsClipboardFormatAvailable(CF_DIB).is_ok() }
}

/// The clipboard image (e.g. a fresh snip) as a complete .bmp file, if there is one.
pub fn clipboard_bmp() -> Option<Vec<u8>> {
    unsafe {
        if (0..5).all(|_| {
            let ok = OpenClipboard(None).is_ok();
            if !ok {
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            !ok
        }) {
            return None;
        }
        let out = (|| {
            let h = GetClipboardData(CF_DIB).ok()?;
            let g = HGLOBAL(h.0);
            let size = GlobalSize(g);
            let p = GlobalLock(g) as *const u8;
            if p.is_null() || size < 40 {
                return None;
            }
            let dib = std::slice::from_raw_parts(p, size).to_vec();
            let _ = GlobalUnlock(g);
            Some(dib_to_bmp(&dib))
        })();
        let _ = CloseClipboard();
        out.flatten()
    }
}

#[cfg(test)]
pub fn dib_to_bmp_for_test(dib: &[u8]) -> Option<Vec<u8>> {
    dib_to_bmp(dib)
}

/// CF_DIB is a .bmp file without its 14-byte file header; add one.
fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |o: usize| dib.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let header = u32_at(0)? as usize;
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?) as u32;
    let compression = u32_at(16)?;
    let used = u32_at(32)?;
    let masks = if header == 40 && compression == 3 { 12 } else if header == 40 && compression == 6 { 16 } else { 0 };
    let colors: u32 = if used > 0 { used } else if bits <= 8 { 1 << bits } else { 0 };
    let palette = colors as usize * 4;
    let offset = 14 + header + masks + palette;
    let total = 14 + dib.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(offset as u32).to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

/// All that's on the clipboard, whatever it is (text, a picture, files), to put back after
/// borrowing it. None: it can't be read, or it's too big to copy.
pub fn clipboard_save() -> Option<Vec<(u32, Vec<u8>)>> {
    use windows::Win32::System::DataExchange::{EnumClipboardFormats, GetClipboardFormatNameW};
    use windows::Win32::System::Memory::GlobalSize;
    const MAX: usize = 120_000_000;
    unsafe {
        if !(0..6).any(|_| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(30)); false }) {
            return None;
        }
        let (mut out, mut f, mut sum, mut whole) = (Vec::new(), 0u32, 0usize, true);
        loop {
            f = EnumClipboardFormats(f);
            if f == 0 {
                break;
            }
            // drawing handles, not memory: Windows makes a bitmap from the DIB again by itself
            if [2, 3, 9, 14].contains(&f) || (0x80..=0x8E).contains(&f) || (0x300..=0x3FF).contains(&f) {
                continue;
            }
            // these point back into the app that copied it, and are no use without it
            let mut b = [0u16; 80];
            let n = GetClipboardFormatNameW(f, &mut b).max(0) as usize;
            let name = String::from_utf16_lossy(&b[..n]);
            if f >= 0xC000 && ["DataObject", "Ole Private Data", "Object Descriptor", "Link Source", "Link Source Descriptor", "ObjectLink", "OwnerLink", "Embed Source", "Embedded Object"].contains(&name.as_str()) {
                continue;
            }
            let Ok(h) = GetClipboardData(f) else { continue };
            let g = HGLOBAL(h.0);
            let n = GlobalSize(g);
            sum += n;
            if sum > MAX {
                whole = false;
                break;
            }
            let p = GlobalLock(g) as *const u8;
            if n == 0 || p.is_null() {
                continue;
            }
            out.push((f, std::slice::from_raw_parts(p, n).to_vec()));
            let _ = GlobalUnlock(g);
        }
        let _ = CloseClipboard();
        whole.then_some(out)
    }
}

/// Put back what clipboard_save kept.
pub fn clipboard_restore(all: &[(u32, Vec<u8>)]) -> bool {
    unsafe {
        if !(0..10).any(|_| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(30)); false }) {
            return false;
        }
        let mut ok = EmptyClipboard().is_ok();
        for (f, d) in all {
            ok &= clipboard_put(*f, d);
        }
        let _ = CloseClipboard();
        ok
    }
}
/// One format, with the clipboard open.
unsafe fn clipboard_put(f: u32, d: &[u8]) -> bool {
    let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, d.len().max(1)) else { return false };
    let p = GlobalLock(g) as *mut u8;
    if p.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(d.as_ptr(), p, d.len());
    let _ = GlobalUnlock(g);
    SetClipboardData(f, Some(HANDLE(g.0))).is_ok()
}

/// Text that's on the clipboard only for a moment: not for Win+V's history, the cloud or any
/// clipboard app.
pub fn set_clipboard_passing(text: &str) -> bool {
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    let t: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    unsafe {
        if !(0..6).any(|_| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(30)); false }) {
            return false;
        }
        let ok = EmptyClipboard().is_ok() && clipboard_put(CF_UNICODETEXT, &t);
        for n in ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
            let f = RegisterClipboardFormatW(PCWSTR(wide(n).as_ptr()));
            if f != 0 {
                clipboard_put(f, &0u32.to_le_bytes());
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

pub fn set_clipboard_text(text: &str) -> bool {
    unsafe {
        // another app (a clipboard manager, a remote desktop) often holds it for a moment
        if !(0..6).any(|_| OpenClipboard(None).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(30)); false }) {
            return false;
        }
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let ok = (|| {
            EmptyClipboard().ok()?;
            let g = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).ok()?;
            let p = GlobalLock(g) as *mut u16;
            if p.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            let _ = GlobalUnlock(g);
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(g.0))).ok()?;
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}

/// These files on the clipboard, as if copied in Explorer: Ctrl+V puts them in a mail or a chat.
pub fn set_clipboard_files(paths: &[std::path::PathBuf]) -> bool {
    use std::os::windows::ffi::OsStrExt;
    // DROPFILES: where the list starts, a point, two flags (the second: the names are wide)
    let mut data: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
    for p in paths {
        data.extend(p.as_os_str().encode_wide().chain([0]).flat_map(u16::to_le_bytes));
    }
    data.extend([0, 0]);
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let ok = (|| {
            EmptyClipboard().ok()?;
            let g = GlobalAlloc(GMEM_MOVEABLE, data.len()).ok()?;
            let p = GlobalLock(g) as *mut u8;
            if p.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(g);
            SetClipboardData(15, Some(HANDLE(g.0))).ok()?;
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}

// ---------------------------------------------------------------- shell

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Open a file, folder, app, URL or URI (e.g. ms-screenclip:) with the shell.
pub fn shell_open(target: &str) -> bool {
    shell(target, "open", "")
}
/// What Explorer's menu does with a file: "print".
pub fn shell_verb(target: &str, verb: &str) -> bool {
    shell(target, verb, "")
}
/// A program by its name (as in Win+R), with what comes after it.
pub fn shell_run(exe: &str, args: &str) -> bool {
    shell(exe, "open", args)
}
fn shell(target: &str, verb: &str, args: &str) -> bool {
    let t = wide(target);
    let op = wide(verb);
    let more = wide(args);
    unsafe {
        // ShellExecute needs COM on the calling thread (URI handlers like ms-screenclip:)
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let r = ShellExecuteW(None, PCWSTR(op.as_ptr()), PCWSTR(t.as_ptr()), if args.is_empty() { PCWSTR::null() } else { PCWSTR(more.as_ptr()) }, PCWSTR::null(), SW_SHOWNORMAL);
        r.0 as isize > 32
    }
}

/// Make a window never steal keyboard focus when clicked (the buddy shouldn't
/// pull you out of what you're typing in).
pub fn make_noactivate(hwnd: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowLongPtrW, GetWindowLongPtrW, WS_EX_NOACTIVATE};
    unsafe {
        let h = HWND(hwnd as *mut c_void);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as isize);
    }
}

/// Take the title bar and frame styles off a window for good. Tauri's undecorated windows keep
/// WS_CAPTION | WS_SYSMENU and hide that area themselves; now and then (a restart, moving between
/// screens with different scaling) Windows drew it anyway: a white frame with an icon and a close
/// button around the whole monitor the buddy was on. With the styles gone there's nothing to draw.
/// Cheap when there's nothing to do; returns whether it changed anything.
pub fn make_frameless(hwnd: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
        SWP_NOSIZE, SWP_NOZORDER, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };
    unsafe {
        let h = HWND(hwnd as *mut c_void);
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        let frame = WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0;
        if style & frame == 0 && style & WS_POPUP.0 != 0 {
            return false;
        }
        SetWindowLongPtrW(h, GWL_STYLE, ((style & !frame) | WS_POPUP.0) as isize);
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        true
    }
}

/// Move and resize a window in one call (no activation, z-order kept). Used when the buddy's
/// window switches between covering a monitor and hugging the buddy.
pub fn set_window_rect(hwnd: isize, x: i32, y: i32, w: i32, h: i32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER};
    make_frameless(hwnd); // the frame can come back when the window changes (see make_frameless)
    unsafe {
        SetWindowPos(HWND(hwnd as *mut c_void), None, x, y, w.max(1), h.max(1), SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER).is_ok()
    }
}

/// Hide a window from screen sharing, recordings and screenshots (it stays visible on your own
/// screen). Needs Windows 10 2004+; returns whether the requested state is now in effect.
pub fn set_capture_hidden(hwnd: isize, hidden: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowDisplayAffinity, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };
    unsafe {
        let h = HWND(hwnd as *mut c_void);
        let want = if hidden { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        let _ = SetWindowDisplayAffinity(h, want);
        let mut now = 0u32;
        GetWindowDisplayAffinity(h, &mut now).is_ok() && now == want.0
    }
}

// ---------------------------------------------------------------- what the user is doing

/// Remote desktop and VDI clients: Remote Desktop and Windows App, Citrix, Omnissa/VMware Horizon,
/// Amazon WorkSpaces. What shows in them is another computer, often an employer's, so Deskbud's AI
/// never takes a picture of it, reads it, clicks in it or types into it. Takes "mstsc.exe" or "mstsc".
pub fn is_remote_desktop(exe: &str) -> bool {
    let e = exe.to_lowercase();
    let e = e.trim_end_matches(".exe");
    ["vmware", "horizon", "omnissa", "citrix", "wfica", "cdviewer"].iter().any(|k| e.contains(k))
        || ["mstsc", "msrdc", "rdcman", "workspaces", "windows365"].contains(&e)
}

/// This window is a remote desktop, its own program or a browser tab: he never reads it, types or
/// pastes there.
pub fn remote_window(h: isize) -> bool {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(HWND(h as *mut _), Some(&mut pid)) };
    let exe = process_name(pid).to_lowercase();
    is_remote_desktop(&exe) || ["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe", "opera.exe", "vivaldi.exe", "arc.exe"].contains(&exe.as_str()) && names_remote_desktop(&window_title(HWND(h as *mut _)))
}

/// Is this still the window it was? Closed windows' handles get reused, so its program must match too.
pub fn window_there(h: isize, exe: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(HWND(h as *mut c_void), Some(&mut pid)) };
    h != 0 && pid != 0 && !exe.is_empty() && process_name(pid).eq_ignore_ascii_case(exe) && !remote_window(h)
}

/// Whether some text names a remote desktop client ("close horizon", "type into citrix").
pub fn names_remote_desktop(text: &str) -> bool {
    let l = text.to_lowercase();
    ["remote desktop", "azure virtual desktop", "windows 365"].iter().any(|x| l.contains(x)) || l.split(|c: char| !c.is_alphanumeric() && c != '-').any(is_remote_desktop)
}

/// It runs as administrator and we don't: Windows drops our keys on their way there, without a word.
pub fn above_us(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe fn elevated(p: HANDLE) -> Option<bool> {
        let mut t = HANDLE::default();
        OpenProcessToken(p, TOKEN_QUERY, &mut t).ok()?;
        let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0u32);
        let ok = GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as *mut c_void), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(t);
        ok.then_some(e.TokenIsElevated != 0)
    }
    unsafe {
        if elevated(GetCurrentProcess()) != Some(false) {
            return false;
        }
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        // (its token can't even be opened from below: that says it, too)
        let up = elevated(p).unwrap_or(true);
        let _ = CloseHandle(p);
        up
    }
}

/// Executable file name (e.g. "ms-teams.exe") of a process, lower-cased.
pub fn process_name(pid: u32) -> String {
    process_path(pid).rsplit(['\\', '/']).next().unwrap_or("").to_lowercase()
}

/// Where a process's program is: "C:\\…\\deskbud.exe". Empty: it's gone, or Windows won't say.
pub fn process_path(pid: u32) -> String {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 2048];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub app: String,
}

/// Current media session (Spotify, browser video, Media Player…) via the Windows
/// System Media Transport Controls. Blocking; call from a worker thread.
pub fn now_playing() -> Option<NowPlaying> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Mgr,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let mgr = Mgr::RequestAsync().ok()?.join().ok()?;
    let s = mgr.GetCurrentSession().ok()?;
    let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let playing = s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? == Status::Playing;
    Some(NowPlaying {
        title: props.Title().map(|h| h.to_string()).unwrap_or_default(),
        artist: props.Artist().map(|h| h.to_string()).unwrap_or_default(),
        playing,
        app: s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default(),
    })
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct SongTime {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    /// where the song is now, ms (the player's last report plus the time since, while playing)
    pub pos_ms: i64,
    /// its length, ms (0 when the player doesn't say)
    pub dur_ms: i64,
}

/// The current song with its playback position, for lyrics in time. Blocking.
pub fn song_time() -> Option<SongTime> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Mgr,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    let mgr = Mgr::RequestAsync().ok()?.join().ok()?;
    let s = mgr.GetCurrentSession().ok()?;
    let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let playing = s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? == Status::Playing;
    let tl = s.GetTimelineProperties().ok()?;
    // TimeSpan / DateTime are in 100 ns units; DateTime counts from 1601 like FILETIME
    let pos = tl.Position().ok()?.Duration / 10_000;
    let end = tl.EndTime().map(|t| t.Duration / 10_000).unwrap_or(0);
    let start = tl.StartTime().map(|t| t.Duration / 10_000).unwrap_or(0);
    let updated = tl.LastUpdatedTime().map(|t| t.UniversalTime).unwrap_or(0);
    let now = {
        let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
        ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
    };
    let since = if playing && updated > 0 { ((now - updated) / 10_000).clamp(0, 6 * 3600_000) } else { 0 };
    Some(SongTime {
        title: props.Title().map(|h| h.to_string()).unwrap_or_default(),
        artist: props.Artist().map(|h| h.to_string()).unwrap_or_default(),
        album: props.AlbumTitle().map(|h| h.to_string()).unwrap_or_default(),
        playing,
        pos_ms: pos - start + since,
        dur_ms: (end - start).max(0),
    })
}

// ---------------------------------------------------------------- DPAPI

/// Encrypt for the current Windows user (DPAPI): only this account on this PC can read it back.
pub fn dpapi_protect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, true)
}

pub fn dpapi_unprotect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, false)
}

fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        let ok = if protect {
            CryptProtectData(&input, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        ok.ok()?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut c_void)));
        Some(v)
    }
}

// ---------------------------------------------------------------- paste as plain text

fn vk_input(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Wait (up to `max`) until none of these keys is held: the hotkey's own keys would otherwise
/// turn our Ctrl+V into Ctrl+Alt+V.
pub fn wait_keys_released(vks: &[u16], max: std::time::Duration) {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let t0 = std::time::Instant::now();
    while t0.elapsed() < max {
        if vks.iter().all(|&k| unsafe { GetAsyncKeyState(k as i32) } as u16 & 0x8000 == 0) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

/// Ctrl+V into whatever window has focus.
pub fn send_ctrl_v() {
    const VK_CONTROL: u16 = 0x11;
    const VK_V: u16 = 0x56;
    let seq = [vk_input(VK_CONTROL, false), vk_input(VK_V, false), vk_input(VK_V, true), vk_input(VK_CONTROL, true)];
    unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) };
}

/// Put one of our windows in front, with the keyboard. Windows lets an app in the background take
/// the foreground only right after it got input, so when it refuses, the known way in is a keystroke.
/// tao's set_focus does that with a bare Alt tap, and the Alt goes to the app you were in: Win11
/// Notepad opens its menu bar on it and Office shows its key tips, so when you come back the menu
/// has the keyboard, not your text, and the next paste goes nowhere (found 2026-12-09, 2 tries in 3).
/// Here Alt carries a do-nothing key (0xE8, unassigned), so no app takes it as an Alt tap.
/// Call it before set_focus: once we're in front, set_focus skips its own trick.
pub fn bring_to_front(hwnd: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};
    let h = HWND(hwnd as *mut c_void);
    unsafe { GetForegroundWindow() == h || SetForegroundWindow(h).as_bool() || push_to_front(hwnd) }
}
/// The keystroke half of bring_to_front, for when asking nicely did nothing.
pub fn push_to_front(hwnd: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    const VK_MENU: u16 = 0x12;
    const VK_NOTHING: u16 = 0xE8;
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        let seq = [vk_input(VK_MENU, false), vk_input(VK_NOTHING, false), vk_input(VK_NOTHING, true), vk_input(VK_MENU, true)];
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
        SetForegroundWindow(h).as_bool()
    }
}

/// The picture on the desktop. Windows' own copy first: it's always a kind every page can show, also
/// for a slideshow or a HEIC photo, and it's there when the original was moved.
pub fn wallpaper() -> Option<std::path::PathBuf> {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut buf = [0u16; 1024];
    unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.ok()?;
    let set = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)]);
    if set.is_empty() {
        return None; // just a colour (the copy below would be of an older one)
    }
    let own = std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join(r"Microsoft\Windows\Themes\TranscodedWallpaper"));
    own.into_iter().chain([std::path::PathBuf::from(set)]).find(|p| p.is_file())
}

/// bring_to_front for a Tauri window, then its keyboard focus (into the page).
pub fn focus_ours(w: &tauri::WebviewWindow) {
    if let Ok(h) = w.hwnd() {
        bring_to_front(h.0 as isize);
    }
    let _ = w.set_focus();
}

// ---------------------------------------------------------------- microphone mute

/// Mute or unmute the default microphone (both the "communications" and the "default" device, which
/// can differ). `set: None` toggles, following the communications device. Returns the new state.
/// This is the Windows-level mute: every app (Teams, Zoom, Discord, the browser) hears silence.
pub fn mic_mute(set: Option<bool>) -> Result<bool, String> {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eCapture, eCommunications, eConsole, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // fine if this thread already has COM
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let comms = en.GetDefaultAudioEndpoint(eCapture, eCommunications).map_err(|_| "No microphone found".to_string())?;
        let vol: IAudioEndpointVolume = comms.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())?;
        let cur = vol.GetMute().map_err(|e| e.to_string())?.as_bool();
        let target = set.unwrap_or(!cur);
        vol.SetMute(target, std::ptr::null()).map_err(|e| e.to_string())?;
        if let Ok(dev) = en.GetDefaultAudioEndpoint(eCapture, eConsole) {
            if let Ok(v) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                let _ = v.SetMute(target, std::ptr::null());
            }
        }
        Ok(target)
    }
}

/// Is the default (communications) microphone muted? None when there's no microphone.
pub fn mic_muted() -> Option<bool> {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eCapture, eCommunications, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(eCapture, eCommunications).ok()?;
        let vol: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
        vol.GetMute().ok().map(|b| b.as_bool())
    }
}

// ---------------------------------------------------------------- drag out (the shelf)

/// The shell's own data object for these files (file list, drag image and all, exactly what
/// File Explorer hands out). Files that no longer exist are skipped.
fn files_data_object(paths: &[String]) -> Result<windows::Win32::System::Com::IDataObject, String> {
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{BHID_DataObject, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists};
    unsafe {
        let pidls: Vec<*mut ITEMIDLIST> = paths
            .iter()
            .filter(|p| std::path::Path::new(p).exists())
            .map(|p| ILCreateFromPathW(&windows::core::HSTRING::from(p.as_str())))
            .filter(|p| !p.is_null())
            .collect();
        if pidls.is_empty() {
            return Err("Those files aren't there any more".into());
        }
        let ids: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const ITEMIDLIST).collect();
        let res = SHCreateShellItemArrayFromIDLists(&ids).and_then(|items| items.BindToHandler::<_, IDataObject>(None, &BHID_DataObject));
        for p in pidls {
            ILFree(Some(p as *const ITEMIDLIST));
        }
        res.map_err(|e| e.message().to_string())
    }
}

/// Start a real Windows drag of these files, as if you'd picked them up in File Explorer: drop them
/// on a folder, an email, a chat or an upload box. Copy (or shortcut) only, never move, so the
/// originals stay where they are. Blocks until you let go; call it on the UI thread while the
/// mouse button is down. Returns true if they landed somewhere.
pub fn drag_files(paths: &[String]) -> Result<bool, String> {
    use windows::Win32::System::Ole::{IDropSource, OleInitialize, OleUninitialize, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE};
    use windows::Win32::UI::Shell::SHDoDragDrop;
    unsafe {
        // the UI thread is already set up for OLE (WebView2 needs it); this just adds a reference
        OleInitialize(None).map_err(|e| e.message().to_string())?;
        let res = files_data_object(paths).and_then(|data| {
            // no drop source of our own: the shell's default ends the drag when the button comes up.
            // A cancelled drag (Esc, or let go over nothing) comes back as success with no effect.
            SHDoDragDrop(None, &data, None::<&IDropSource>, DROPEFFECT_COPY | DROPEFFECT_LINK)
                .map(|e| e != DROPEFFECT_NONE)
                .map_err(|e| e.message().to_string())
        });
        OleUninitialize();
        res
    }
}

/// While alive, `hwnd` lets the mouse (and drag-and-drop) fall through to whatever is beneath it,
/// like the rest of the buddy window normally does; its previous style comes back on drop.
///
/// Why the shelf needs this: the drag runs on the UI thread, the thread that would otherwise flip
/// the window between "clickable" and "see-through" as the cursor moves. So for the whole drag the
/// window stayed clickable, and with smooth movement it covers the monitor: every drop landed back
/// on the buddy (his "nice picture!" bubble) instead of in Teams, a chat or a folder.
pub struct MouseThrough { hwnd: HWND, prev: isize }

impl MouseThrough {
    pub fn new(hwnd: isize) -> Self {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_LAYERED, WS_EX_TRANSPARENT};
        let hwnd = HWND(hwnd as *mut c_void);
        unsafe {
            let prev = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, prev | (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize);
            MouseThrough { hwnd, prev }
        }
    }
}

impl Drop for MouseThrough {
    fn drop(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW;
        unsafe { SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, self.prev) };
    }
}

// ---------------------------------------------------------------- keep awake

/// While alive, Windows won't go to sleep (the screen may still turn off). Held by long jobs
/// (conversions, downloads, tool installs) so they finish when you walk away. Per-thread: create
/// and drop it on the thread doing the work.
pub struct KeepAwake;

impl KeepAwake {
    pub fn new() -> Self {
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        KeepAwake
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn remote_desktops() {
        for e in ["vmware-view.exe", "horizon-client.exe", "Omnissa-Horizon-Client.exe", "mstsc.exe", "msrdc", "wfica32.exe", "CDViewer.exe", "workspaces.exe"] {
            assert!(super::is_remote_desktop(e), "{e}");
        }
        for e in ["chrome.exe", "ms-teams.exe", "code.exe", "explorer.exe"] {
            assert!(!super::is_remote_desktop(e), "{e}");
        }
        assert!(super::names_remote_desktop("VMware Horizon - Google Chrome") && super::names_remote_desktop("Azure Virtual Desktop") && !super::names_remote_desktop("Desktop icons - Google Chrome"));
        assert!(super::names_remote_desktop("close Horizon") && super::names_remote_desktop("type in the remote desktop"));
        assert!(!super::names_remote_desktop("close notepad > ctrl+s"));
    }

    /// Manual (powercfg needs an elevated prompt):
    /// `cargo test --lib win::tests::keep_awake_shows_in_powercfg -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn keep_awake_shows_in_powercfg() {
        let _a = super::KeepAwake::new();
        let out = std::process::Command::new("powercfg").arg("/requests").output().unwrap();
        println!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    }
}

#[cfg(test)]
mod drag_tests {
    /// Where a drop lands is decided by WindowFromPoint (OLE asks which window is under the cursor).
    /// A window the size of the screen spot must catch it normally, and must not while MouseThrough
    /// is held: then the window beneath gets the drop. No mouse involved, nothing shown on screen
    /// (the test window is all but fully transparent). A Button, not a Static: statics tell hit
    /// testing they're see-through, which would make the first check meaningless.
    #[test]
    fn mouse_through_lets_drops_reach_the_window_beneath() {
        use windows::core::w;
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SetLayeredWindowAttributes, ShowWindow, WindowFromPoint, LWA_ALPHA, SW_SHOWNOACTIVATE,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        };
        unsafe {
            // alpha 1: hit-testable (alpha 0 layered windows are skipped anyway) but invisible
            let h = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("Button"), w!("deskbud-drop-test"), WS_POPUP, 40, 40, 120, 120, None, None, None, None,
            ).expect("test window");
            SetLayeredWindowAttributes(h, Default::default(), 1, LWA_ALPHA).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let p = POINT { x: 100, y: 100 };
            // something of another program lies over everything (a Windows picker dims the whole screen)
            let over = WindowFromPoint(p);
            let mut pid = 0u32;
            super::GetWindowThreadProcessId(over, Some(&mut pid));
            if over != h && pid != std::process::id() {
                println!("skipped: another program covers the spot");
                let _ = DestroyWindow(h);
                return;
            }
            assert_eq!(over, h, "a solid window catches the drop");
            {
                let _through = super::MouseThrough::new(h.0 as isize);
                assert_ne!(WindowFromPoint(p), h, "while dragging from the shelf, the drop goes beneath");
            }
            assert_eq!(WindowFromPoint(p), h, "and the window is back to normal afterwards");
            let _ = DestroyWindow(h);
        }
    }

    /// The shelf's drag carries a real file list (CF_HDROP), so Explorer, Outlook, Teams and
    /// browser upload boxes all accept it. Needs no mouse: it only builds what a drag would carry.
    #[test]
    fn shelf_data_object_offers_a_file_list() {
        use windows::Win32::System::Com::{CoInitializeEx, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL, COINIT_APARTMENTTHREADED};
        use windows::Win32::System::Ole::CF_HDROP;
        let dir = std::env::temp_dir().join("deskbud-shelf-test");
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("one.txt"), dir.join("two.txt"));
        std::fs::write(&a, b"1").unwrap();
        std::fs::write(&b, b"2").unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let paths = vec![a.to_string_lossy().to_string(), b.to_string_lossy().to_string(), dir.join("gone.txt").to_string_lossy().to_string()];
            let data = super::files_data_object(&paths).expect("data object");
            let fmt = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
            assert!(data.QueryGetData(&fmt).is_ok(), "offers CF_HDROP");
        }
        assert!(super::files_data_object(&[dir.join("nope.txt").to_string_lossy().to_string()]).is_err(), "nothing left to drag");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// End to end without touching the mouse: hand what the shelf drags to File Explorer's own drop
    /// target for a folder (exactly what Explorer calls when you let go over that folder) and check
    /// the files arrive as copies, originals untouched. Also lists every format the drag offers,
    /// which decides which apps accept it.
    /// `cargo test --lib win::drag_tests::drop_into_a_folder -- --nocapture`
    #[test]
    fn drop_into_a_folder_copies_the_files() {
        use windows::core::HSTRING;
        use windows::Win32::Foundation::POINTL;
        use windows::Win32::System::Com::{IBindCtx, DATADIR_GET, FORMATETC};
        use windows::Win32::System::DataExchange::GetClipboardFormatNameW;
        use windows::Win32::System::Ole::{IDropTarget, OleInitialize, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK};
        use windows::Win32::System::SystemServices::MK_LBUTTON;
        use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, BHID_SFUIObject};
        let root = std::env::temp_dir().join("deskbud-drop-test");
        let _ = std::fs::remove_dir_all(&root);
        let (src, dst) = (root.join("from"), root.join("to"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        let (a, b) = (src.join("photo.png"), src.join("report.txt"));
        std::fs::write(&a, b"not really a png").unwrap();
        std::fs::write(&b, b"hello").unwrap();
        unsafe {
            let _ = OleInitialize(None);
            let data = super::files_data_object(&[a.to_string_lossy().to_string(), b.to_string_lossy().to_string()]).unwrap();

            let mut names = Vec::new();
            let en = data.EnumFormatEtc(DATADIR_GET.0 as u32).unwrap();
            let mut f = [FORMATETC::default()];
            while en.Next(&mut f, None).is_ok() && f[0].cfFormat != 0 {
                let mut buf = [0u16; 128];
                let n = GetClipboardFormatNameW(f[0].cfFormat as u32, &mut buf);
                names.push(if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { format!("#{}", f[0].cfFormat) });
                f[0].cfFormat = 0;
            }
            println!("the drag offers: {}", names.join(", "));

            let folder: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(dst.to_string_lossy().as_ref()), None::<&IBindCtx>).unwrap();
            let target: IDropTarget = folder.BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject).unwrap();
            let pt = POINTL { x: 0, y: 0 };
            let mut eff: DROPEFFECT = DROPEFFECT_COPY | DROPEFFECT_LINK;
            target.DragEnter(&data, MK_LBUTTON, pt, &mut eff).unwrap();
            assert!(eff.0 & DROPEFFECT_COPY.0 != 0, "Explorer would copy: {:?}", eff);
            let mut eff = DROPEFFECT_COPY | DROPEFFECT_LINK;
            target.DragOver(MK_LBUTTON, pt, &mut eff).unwrap();
            let mut eff = DROPEFFECT_COPY | DROPEFFECT_LINK;
            target.Drop(&data, MK_LBUTTON, pt, &mut eff).unwrap();
        }
        // the shell may copy on a background thread
        for _ in 0..50 {
            if dst.join("photo.png").exists() && dst.join("report.txt").exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert_eq!(std::fs::read(dst.join("report.txt")).unwrap(), b"hello", "copied into the folder");
        assert!(dst.join("photo.png").exists());
        assert!(a.exists() && b.exists(), "originals stay put");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod mic_tests {
    /// Read-only: reports the default microphone's mute state without changing it.
    /// `cargo test --lib win::mic_tests -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn reads_mic_state() {
        println!("MIC muted = {:?}", super::mic_muted());
    }
}

#[cfg(test)]
mod idle_tests {
    use super::yours_at;

    #[test]
    fn keepalive_nudges_are_not_you() {
        // you last touched it at 1000; we nudged at 200000 and Windows saw input at 200005
        assert_eq!(yours_at(200_005, 200_000, 1000), 1000);
        // you came back later: that's you
        assert_eq!(yours_at(260_000, 200_000, 1000), 260_000);
        // input before our nudge (no nudge since): yours
        assert_eq!(yours_at(150_000, 200_000, 1000), 150_000);
        // never nudged
        assert_eq!(yours_at(5000, 0, 1000), 5000);
        // first look, and it happens to be a nudge: nothing better to go on
        assert_eq!(yours_at(200_005, 200_000, 0), 200_005);
        // GetTickCount wraps after 49.7 days
        assert_eq!(yours_at(3, u32::MAX - 10, 77), 77);
    }
}

/// The Windows "Open" dialog for picking several files, over `owner` (0 = no owner). Blocks until
/// it closes; empty when cancelled. Runs COM single-threaded, so call it on a thread of its own.
pub fn pick_files(owner: isize, title: &str) -> Vec<String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
    };
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let run = || -> windows::core::Result<Vec<String>> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM)?;
            d.SetTitle(&HSTRING::from(title))?;
            // an error here is "cancelled"
            d.Show((owner != 0).then(|| HWND(owner as *mut c_void)))?;
            let items = d.GetResults()?;
            let mut out = Vec::new();
            for i in 0..items.GetCount()? {
                let p = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                if let Ok(s) = p.to_string() {
                    if !s.is_empty() {
                        out.push(s);
                    }
                }
                CoTaskMemFree(Some(p.0 as *const c_void));
            }
            Ok(out)
        };
        let out = run().unwrap_or_default();
        if init.is_ok() {
            CoUninitialize();
        }
        out
    }
}

/// Pick one folder. Empty when cancelled.
pub fn pick_folder(owner: isize, title: &str) -> String {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let run = || -> windows::core::Result<String> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM)?;
            d.SetTitle(&HSTRING::from(title))?;
            d.Show((owner != 0).then(|| HWND(owner as *mut c_void)))?;
            let item = d.GetResult()?;
            let p = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const c_void));
            Ok(s)
        };
        let out = run().unwrap_or_default();
        if init.is_ok() {
            CoUninitialize();
        }
        out
    }
}

/// Pick one file. Empty when cancelled.
pub fn pick_one_file(owner: isize, title: &str) -> String {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
    };
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let run = || -> windows::core::Result<String> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM)?;
            d.SetTitle(&HSTRING::from(title))?;
            d.Show((owner != 0).then(|| HWND(owner as *mut c_void)))?;
            let item = d.GetResult()?;
            let p = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const c_void));
            Ok(s)
        };
        let out = run().unwrap_or_default();
        if init.is_ok() {
            CoUninitialize();
        }
        out
    }
}

/// PNG bytes on the clipboard (CF_DIB + registered "PNG"), so Copy image pastes into chat and docs.
pub fn set_clipboard_png(png: &[u8]) -> bool {
    let Ok(img) = image::load_from_memory(png) else { return false };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return false;
    }
    // CF_DIB: BITMAPINFOHEADER + bottom-up BGRA
    let mut dib = Vec::with_capacity(40 + (w * h * 4) as usize);
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(w as i32).to_le_bytes());
    dib.extend_from_slice(&(h as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&(w * h * 4).to_le_bytes());
    dib.extend_from_slice(&[0u8; 16]);
    for y in (0..h).rev() {
        for x in 0..w {
            let p = rgba.get_pixel(x, y).0;
            dib.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let ok = EmptyClipboard().is_ok() && clipboard_put(8, &dib);
        let fmt = RegisterClipboardFormatW(PCWSTR(wide("PNG").as_ptr()));
        let png_ok = fmt != 0 && clipboard_put(fmt, png);
        let _ = CloseClipboard();
        ok || png_ok
    }
}

/// Native Save dialog for a PNG. `Ok(None)` when the user cancelled; `Err` if the dialog couldn't open.
pub fn save_png_dialog(owner: isize, default_name: &str) -> Result<Option<String>, String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{
        FileSaveDialog, IFileSaveDialog, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH,
    };
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let run = || -> windows::core::Result<String> {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM)?;
            d.SetTitle(&HSTRING::from("Save day card"))?;
            d.SetDefaultExtension(&HSTRING::from("png"))?;
            d.SetFileName(&HSTRING::from(default_name))?;
            d.Show((owner != 0).then(|| HWND(owner as *mut c_void)))?;
            let item = d.GetResult()?;
            let p = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const c_void));
            Ok(s)
        };
        let out = match run() {
            Ok(s) if !s.is_empty() => Ok(Some(s)),
            Ok(_) => Ok(None),
            Err(e) if e.code().0 as u32 == 0x8007_04C7 => Ok(None), // ERROR_CANCELLED
            Err(e) => Err(e.to_string()),
        };
        if init.is_ok() {
            CoUninitialize();
        }
        out
    }
}
