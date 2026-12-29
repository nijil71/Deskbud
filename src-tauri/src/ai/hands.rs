//! Your own hands on the keyboard and mouse while he's working on the PC: he notices, and asks before
//! he goes on (doer.rs), instead of clicking in the middle of what you're doing. Esc twice stops him.
//!
//! input.rs sends what it sees here, and only while `wanted()`: nothing is listened to otherwise, and
//! which key it was is never kept. What he types and clicks himself comes without a device, so it
//! isn't taken for you. A precision touchpad's comes without one too: then it's yours unless he's
//! just used the mouse himself (`mine`).
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::SeqCst};
use crate::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// ms since the first look at the clock (0: never)
fn now() -> u64 {
    static T: OnceLock<Instant> = OnceLock::new();
    T.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// What you did since `fresh`: 0 nothing, else a How.
static DID: AtomicU8 = AtomicU8::new(0);
/// The pointer was last clearly on the move, and not by him.
static MOVED: AtomicU64 = AtomicU64::new(0);
static MINE: AtomicU64 = AtomicU64::new(0);
static ESC: AtomicU64 = AtomicU64::new(0);
/// He's pointing at something: scrolling takes it away from under his finger.
pub static POINTING: AtomicBool = AtomicBool::new(false);
static SCROLLS: AtomicU64 = AtomicU64::new(0);
/// Where the pointer was when it began to move, and when it last did.
static FROM: Mutex<Option<(i32, i32, u64)>> = Mutex::new(None);

const TYPED: u8 = 1;
const CLICKED: u8 = 2;
const SCROLLED: u8 = 3;
/// A bump of the desk isn't you taking over (screen px).
const NUDGE: i32 = 80;
/// Moving the mouse counts while you're at it, not a minute later (ms).
const RECENT: u64 = 2500;

/// Is anyone interested? (input.rs: only then are the keyboard and mouse listened to)
pub fn wanted() -> bool {
    super::doer::busy() || super::voice::thinking() || POINTING.load(SeqCst)
}

/// He's about to use the mouse himself.
pub fn mine() {
    MINE.store(now(), SeqCst);
    *FROM.lock().unwrap() = None;
}
fn his() -> bool {
    let m = MINE.load(SeqCst);
    m != 0 && now() - m < 600
}

/// From here on: only what you do after this counts.
pub fn fresh() {
    DID.store(0, SeqCst);
    MOVED.store(0, SeqCst);
    *FROM.lock().unwrap() = None;
}

/// You're using the PC: what with.
pub fn yours() -> Option<&'static str> {
    let m = MOVED.load(SeqCst);
    match DID.load(SeqCst) {
        TYPED => Some("typing"),
        CLICKED => Some("clicking"),
        SCROLLED => Some("scrolling"),
        _ if m != 0 && now() - m < RECENT => Some("moving the mouse"),
        _ => None,
    }
}

pub fn scrolls() -> u64 {
    SCROLLS.load(SeqCst)
}

/// Keys that aren't you working: Shift, Ctrl, Alt, Win, the locks, volume, play/pause…
fn quiet_key(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0x90 | 0x91 | 0xA0..=0xB7 | 0xFF)
}

/// Two presses of Esc this close together.
fn twice(last: u64, at: u64) -> bool {
    last != 0 && at.saturating_sub(last) < 500
}

/// A key went down (a real keyboard, not held down).
pub fn on_key(vk: u16) {
    if !wanted() || quiet_key(vk) {
        return;
    }
    if vk == 0x1B {
        let at = now();
        if twice(ESC.swap(at, SeqCst), at) {
            ESC.store(0, SeqCst);
            std::thread::spawn(super::voice::halt);
        }
        return;
    }
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let down = |k: i32| unsafe { GetAsyncKeyState(k) } as u16 & 0x8000 != 0;
    // Ctrl+Alt+something is a shortcut of an app's (his own: hold Ctrl+Alt+B and talk)
    if !(down(0x11) && down(0x12)) {
        DID.store(TYPED, SeqCst);
    }
}

/// The mouse: pressed, scrolled or moved. `device`: it came from one.
pub fn on_mouse(device: bool, pressed: bool, wheel: bool) {
    if !wanted() || (!device && his()) {
        return;
    }
    if wheel {
        SCROLLS.fetch_add(1, SeqCst);
    }
    let mut p = windows::Win32::Foundation::POINT::default();
    if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) }.is_err() {
        return;
    }
    if pressed || wheel {
        // (the Yes under his question isn't you taking over)
        if !on_him(p) {
            DID.store(if pressed { CLICKED } else { SCROLLED }, SeqCst);
        }
        return;
    }
    let at = now();
    let mut f = FROM.lock().unwrap();
    let (x, y, _) = f.filter(|f| at - f.2 < 1000).unwrap_or((p.x, p.y, at));
    *f = Some((x, y, at));
    if (p.x - x).abs().max((p.y - y).abs()) > NUDGE {
        MOVED.store(at, SeqCst);
    }
}

/// That spot is one of Deskbud's own windows.
fn on_him(p: windows::Win32::Foundation::POINT) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, WindowFromPoint, GetAncestor, GA_ROOT};
    let mut pid = 0u32;
    unsafe {
        let h = WindowFromPoint(p);
        if h.0.is_null() {
            return false;
        }
        GetWindowThreadProcessId(GetAncestor(h, GA_ROOT), Some(&mut pid));
    }
    pid == std::process::id()
}

/// Wait until you've let go of the mouse and keys for a moment (after "carry on"), so his first
/// step isn't on top of your last one.
pub fn settle() {
    std::thread::sleep(Duration::from_millis(700));
    fresh();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esc_twice_is_quick() {
        assert!(!twice(0, 100));
        assert!(twice(100, 400));
        assert!(!twice(100, 700));
    }

    #[test]
    fn some_keys_arent_you_working() {
        for k in [0x10, 0x11, 0x12, 0xA2, 0xAF, 0xB3, 0x5B] {
            assert!(quiet_key(k), "{k:#x}");
        }
        for k in [0x41, 0x0D, 0x20, 0x08, 0x25, 0x70] {
            assert!(!quiet_key(k), "{k:#x}");
        }
    }

    #[test]
    fn only_after_fresh() {
        DID.store(CLICKED, SeqCst);
        assert_eq!(yours(), Some("clicking"));
        fresh();
        assert_eq!(yours(), None);
        MOVED.store(now(), SeqCst);
        assert_eq!(yours(), Some("moving the mouse"));
        fresh();
    }
}
