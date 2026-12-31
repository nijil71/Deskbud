//! Every hotkey he takes, in one place and one thread: the Launcher, mic mute, keep on top, plain
//! paste, go to his bubble, and the AI helpers' (text actions, fix, typos on/off, hold to talk). Which keys each one uses
//! is yours to change (Settings → Him → Hotkeys, src/shared/hotkeys.ts); the buddy window sends them here
//! when it starts and whenever they change, and nothing is taken before that.
//!   • An AI helper's keys are only taken while it's on, so switching it off gives them back at once.
//!   • While you're recording new keys in Settings they're all let go, or pressing one would set it off
//!     instead of reaching the window. They come back by themselves if that window goes away.
//!   • Each one's state goes out as "hotkeys": on, taken (another app has it) or off, and the character
//!     it types on one of your keyboards, if any (Ctrl+Alt is AltGr on many layouts).
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use crate::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT};

/// in this order; a hotkey's id for Windows is BASE + its place here
const IDS: [&str; 9] = ["launcher", "mic", "pin", "paste", "answer", "writing", "fix", "autofix", "talk"];
/// the first few are his own; the rest belong to AI helpers
const OWN: usize = 5;
const BASE: i32 = 0x7f01;
/// only used for a moment, to see whether keys are free
const PROBE: i32 = 0x7eff;
/// a message to the thread: take or give back keys
const WM_RESYNC: u32 = 0x8000 + 0x41; // WM_APP + 0x41
/// recording new keys lets go of them all for at most this long
const PAUSE: Duration = Duration::from_secs(20);

static THREAD: AtomicU32 = AtomicU32::new(0);
static APP: OnceLock<AppHandle> = OnceLock::new();
static KEYS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
static PAUSED: Mutex<Option<Instant>> = Mutex::new(None);
static STATE: Mutex<Vec<State>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Combo {
    ctrl: bool,
    alt: bool,
    shift: bool,
    pub vk: u16,
}

#[derive(Clone, Debug, Serialize)]
pub struct State {
    id: &'static str,
    /// "on", "taken" (another app has it) or "off"
    state: &'static str,
    /// what the same keys type on one of your keyboards
    types: Option<String>,
}

/// "Ctrl+Alt+M" → keys. None unless it's safe to take from every app: two of Ctrl, Alt and Shift with a
/// key, or an F-key with at least one of them (but not Alt+F4 or Ctrl+F4, which close things).
pub fn parse(s: &str) -> Option<Combo> {
    let mut c = Combo { ctrl: false, alt: false, shift: false, vk: 0 };
    for p in s.split('+') {
        match p {
            "Ctrl" => c.ctrl = true,
            "Alt" => c.alt = true,
            "Shift" => c.shift = true,
            _ if c.vk != 0 => return None,
            k => c.vk = vk_of(k)?,
        }
    }
    let mods = c.ctrl as u8 + c.alt as u8 + c.shift as u8;
    let f = (0x70..=0x87).contains(&c.vk);
    let closes = c.vk == 0x73 && !c.shift;
    let ok = c.vk != 0 && (mods >= 2 || (f && mods == 1 && !closes));
    ok.then_some(c)
}

fn vk_of(k: &str) -> Option<u16> {
    Some(match k {
        "Space" => 0x20,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "Insert" => 0x2D,
        _ if k.len() == 1 => match k.as_bytes()[0] {
            b @ (b'A'..=b'Z' | b'0'..=b'9') => b as u16,
            _ => return None,
        },
        // F12 belongs to debuggers: Windows won't give it out reliably
        _ => match k.strip_prefix('F')?.parse::<u16>().ok()? {
            12 => return None,
            n @ 1..=24 => 0x6F + n,
            _ => return None,
        },
    })
}

fn mods(c: &Combo) -> HOT_KEY_MODIFIERS {
    let mut m = MOD_NOREPEAT;
    if c.ctrl {
        m |= MOD_CONTROL;
    }
    if c.alt {
        m |= MOD_ALT;
    }
    if c.shift {
        m |= MOD_SHIFT;
    }
    m
}

/// The keys an action uses now, if they're set.
pub fn combo(id: &str) -> Option<Combo> {
    KEYS.lock().unwrap().as_ref()?.get(id).and_then(|k| parse(k))
}

/// The keys to wait for before sending keystrokes of our own: the ones just pressed.
pub fn held(id: &str) -> Vec<u16> {
    let mut v = vec![0x10, 0x11, 0x12];
    v.extend(combo(id).map(|c| c.vk));
    v
}

/// AltGr is Ctrl+Alt: the character these keys type on any keyboard layout you have installed.
fn types(c: &Combo) -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, MapVirtualKeyExW, ToUnicodeEx, HKL, MAPVK_VK_TO_VSC};
    if !(c.ctrl && c.alt) {
        return None;
    }
    let mut ks = [0u8; 256];
    ks[0x11] = 0x80;
    ks[0x12] = 0x80;
    if c.shift {
        ks[0x10] = 0x80;
    }
    ks[c.vk as usize & 0xFF] = 0x80;
    let mut list = [HKL::default(); 16];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut list)) }.clamp(0, 16) as usize;
    list[..n].iter().find_map(|&hkl| {
        let mut buf = [0u16; 8];
        // 0x4: look only, don't disturb a dead key you're in the middle of
        let got = unsafe { ToUnicodeEx(c.vk as u32, MapVirtualKeyExW(c.vk as u32, MAPVK_VK_TO_VSC, Some(hkl)), &ks, &mut buf, 0x4, Some(hkl)) };
        let s = String::from_utf16_lossy(&buf[..(got.unsigned_abs() as usize).min(8)]);
        s.chars().next().filter(|ch| !ch.is_control() && !ch.is_whitespace()).map(|ch| ch.to_string())
    })
}

pub fn resync() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
    let t = THREAD.load(Ordering::SeqCst);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_RESYNC, WPARAM(0), LPARAM(0));
        }
    }
}

/// The keys for each action ("" = switched off), from the buddy window.
#[tauri::command]
pub fn hotkeys_set(keys: HashMap<String, String>) {
    *KEYS.lock().unwrap() = Some(keys);
    *PAUSED.lock().unwrap() = None;
    resync();
}

#[tauri::command]
pub fn hotkeys_status() -> Vec<State> {
    STATE.lock().unwrap().clone()
}

/// Settings is listening for new keys: let go of ours meanwhile.
#[tauri::command]
pub fn hotkeys_pause(on: bool) {
    *PAUSED.lock().unwrap() = on.then(Instant::now);
    resync();
    if on {
        std::thread::spawn(|| {
            std::thread::sleep(PAUSE + Duration::from_millis(200));
            resync(); // that window went away without saying so
        });
    }
}

#[derive(Serialize)]
pub struct Check {
    ok: bool,
    free: bool,
}

/// Could these keys be used? (Call it while ours are paused.)
#[tauri::command]
pub fn hotkey_check(keys: String) -> Check {
    let Some(c) = parse(&keys) else { return Check { ok: false, free: false } };
    let free = unsafe {
        let r = RegisterHotKey(None, PROBE, mods(&c), c.vk as u32).is_ok();
        if r {
            let _ = UnregisterHotKey(None, PROBE);
        }
        r
    };
    Check { ok: true, free }
}

fn sync(taken: &mut Vec<i32>) {
    for id in taken.drain(..) {
        let _ = unsafe { UnregisterHotKey(None, id) };
    }
    if PAUSED.lock().unwrap().is_some_and(|t| t.elapsed() < PAUSE) {
        return;
    }
    let ai = crate::ai::aicfg::wanted_hotkeys();
    let mut out = Vec::new();
    for (i, id) in IDS.iter().copied().enumerate() {
        let c = combo(id);
        let state = match &c {
            Some(c) if i < OWN || ai.contains(&id) => match unsafe { RegisterHotKey(None, BASE + i as i32, mods(c), c.vk as u32) } {
                Ok(()) => {
                    taken.push(BASE + i as i32);
                    "on"
                }
                Err(e) => {
                    eprintln!("hotkey {id}: {e}");
                    "taken"
                }
            },
            _ => "off",
        };
        out.push(State { id, state, types: c.as_ref().and_then(types) });
    }
    *STATE.lock().unwrap() = out.clone();
    if let Some(app) = APP.get() {
        let _ = app.emit("hotkeys", out);
    }
}

pub fn start(app: AppHandle) {
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, PeekMessageW, MSG, PM_NOREMOVE, WM_HOTKEY};
    let _ = APP.set(app.clone());
    std::thread::spawn(move || unsafe {
        // a message queue first, so a resync posted right away isn't lost
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        let mut taken = Vec::new();
        sync(&mut taken);
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_RESYNC {
                sync(&mut taken);
            } else if msg.message == WM_HOTKEY {
                if let Some(id) = usize::try_from(msg.wParam.0 as i32 - BASE).ok().and_then(|i| IDS.get(i)) {
                    pressed(&app, id);
                }
            }
        }
    });
}

fn pressed(app: &AppHandle, id: &str) {
    let a = app.clone();
    match id {
        // the box in his menu, or the panel's Launcher while he's hidden
        "launcher" if app.state::<std::sync::Arc<crate::Shared>>().visible.load(Ordering::Relaxed) => drop(app.emit_to("main", "launcher-key", ())),
        "launcher" => drop(app.run_on_main_thread(move || crate::open_panel_inner(&a, "launcher"))),
        "answer" => drop(app.emit_to("main", "answer-key", ())),
        "pin" => drop(app.run_on_main_thread(move || crate::toggle_pin_foreground(&a))),
        "mic" => drop(std::thread::spawn(move || {
            let v = match crate::win::mic_mute(None) {
                Ok(m) => serde_json::json!({ "muted": m }),
                Err(e) => serde_json::json!({ "error": e }),
            };
            let _ = a.emit_to("main", "mic-mute", v);
        })),
        "paste" => {
            let st = app.state::<std::sync::Arc<crate::Shared>>().inner().clone();
            drop(std::thread::spawn(move || crate::paste_plain(&st)));
        }
        _ => crate::ai::aicfg::hotkey(app, id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_keys_settings_writes() {
        assert_eq!(parse("Ctrl+Alt+M"), Some(Combo { ctrl: true, alt: true, shift: false, vk: 0x4D }));
        assert_eq!(parse("Ctrl+Alt+Shift+F").map(|c| (c.shift, c.vk)), Some((true, 0x46)));
        assert_eq!(parse("Ctrl+Alt+Space").map(|c| c.vk), Some(0x20));
        assert_eq!(parse("Shift+F9").map(|c| c.vk), Some(0x78));
        assert_eq!(parse("Ctrl+Shift+Left").map(|c| c.vk), Some(0x25));
    }

    #[test]
    fn never_takes_what_apps_need() {
        // plain keys, one modifier with a letter (Ctrl+C), closing keys, nonsense
        for k in ["", "M", "Ctrl+C", "Alt+F", "Shift+A", "F5", "Alt+F4", "Ctrl+F4", "Ctrl+Alt+F12", "Ctrl+Alt", "Ctrl+Alt+A+B", "Ctrl+Alt+é", "Win+Alt+K", "Ctrl+Alt+F25"] {
            assert_eq!(parse(k), None, "{k}");
        }
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("parse", |t| { let _ = parse(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
