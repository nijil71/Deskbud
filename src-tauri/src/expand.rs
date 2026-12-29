//! Text shortcuts: type an abbreviation like `;addr` anywhere and it's replaced with your text.
//!
//! Keys arrive through the same Raw Input listener as the type-along (input.rs). To know what was
//! typed, each key is turned into its character for the keyboard layout of the window you're in,
//! and only the last few characters are kept, in memory, to compare with your abbreviations. The
//! buffer is cleared when you click, switch windows, press Enter, Tab, Esc or an arrow key, or
//! stop typing for a few seconds. Nothing is stored, logged or sent.
//!
//! When an abbreviation completes: backspaces remove it, then the text is typed in (Unicode key
//! events). Text with line breaks, or long text, is pasted instead, so a chat app doesn't send each
//! line as a message; the clipboard is put back afterwards. Deskbud's own windows are left alone,
//! so you can write abbreviations in Settings without them expanding.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use crate::sync::Mutex;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Snippet {
    pub abbr: String,
    pub text: String,
}

pub const MAX_SNIPPETS: usize = 300;
pub const MAX_TEXT: usize = 4000;
/// Text longer than this (or with a line break) is pasted rather than typed.
const TYPE_LIMIT: usize = 300;
/// A pause this long between keys forgets what was typed.
const STALE: Duration = Duration::from_secs(5);

/// Keep only usable shortcuts: an abbreviation of 2–32 characters without spaces, some text, each
/// abbreviation once (the first wins).
pub fn clean(list: Vec<Snippet>) -> Vec<Snippet> {
    let mut seen = std::collections::HashSet::new();
    list.into_iter()
        .filter_map(|s| {
            let abbr = s.abbr.trim().to_string();
            let n = abbr.chars().count();
            let ok = (2..=32).contains(&n) && !abbr.chars().any(|c| c.is_whitespace() || c.is_control())
                && !s.text.is_empty() && s.text.chars().count() <= MAX_TEXT;
            (ok && seen.insert(abbr.clone())).then_some(Snippet { abbr, text: s.text })
        })
        .take(MAX_SNIPPETS)
        .collect()
}

/// The last characters typed, compared with the abbreviations after each one.
pub struct Matcher {
    buf: Vec<char>,
    /// abbreviation characters and the text, longest abbreviation first
    list: Vec<(Vec<char>, String)>,
}

impl Matcher {
    pub fn new(list: &[Snippet]) -> Self {
        let mut l: Vec<(Vec<char>, String)> = list.iter().map(|s| (s.abbr.chars().collect(), s.text.clone())).collect();
        l.sort_by_key(|(a, _)| std::cmp::Reverse(a.len()));
        Matcher { buf: Vec::new(), list: l }
    }
    pub fn reset(&mut self) {
        self.buf.clear();
    }
    pub fn back(&mut self) {
        self.buf.pop();
    }
    /// A typed character. When it completes an abbreviation: (characters to delete, its text).
    /// An abbreviation that starts with a letter or digit only counts at the start of a word, so
    /// "btw" doesn't fire inside "subtweet"; one that starts with a symbol (";addr") counts anywhere.
    pub fn push(&mut self, c: char) -> Option<(usize, String)> {
        self.buf.push(c);
        if self.buf.len() > 64 {
            self.buf.drain(..self.buf.len() - 64);
        }
        let hit = self.list.iter().find(|(a, _)| {
            self.buf.ends_with(a) && (!a[0].is_alphanumeric() || {
                let before = self.buf.len() - a.len();
                before == 0 || !self.buf[before - 1].is_alphanumeric()
            })
        });
        let out = hit.map(|(a, t)| (a.len(), t.clone()));
        if out.is_some() {
            self.buf.clear();
        }
        out
    }
}

/// Fill in {date}, {time} and {clipboard}. Other braces are left as they are.
pub fn fill(text: &str, date: &str, time: &str, clipboard: impl FnOnce() -> String) -> String {
    let mut t = text.replace("{date}", date).replace("{time}", time);
    if t.contains("{clipboard}") {
        t = t.replace("{clipboard}", &clipboard());
    }
    t
}

// ------------------------------------------------------------------ live state

static ON: AtomicBool = AtomicBool::new(false);

struct State {
    m: Matcher,
    fg: isize,
    last: Instant,
    shared: Option<Arc<crate::Shared>>,
}

fn state() -> &'static Mutex<State> {
    static ST: OnceLock<Mutex<State>> = OnceLock::new();
    ST.get_or_init(|| Mutex::new(State { m: Matcher::new(&[]), fg: 0, last: Instant::now(), shared: None }))
}

pub fn init(shared: Arc<crate::Shared>) {
    state().lock().unwrap().shared = Some(shared);
}

/// Switch the shortcuts on or off and replace the list. Returns how many are usable.
pub fn configure(on: bool, list: Vec<Snippet>) -> usize {
    let list = clean(list);
    let mut st = state().lock().unwrap();
    st.m = Matcher::new(&list);
    ON.store(on && !list.is_empty(), Ordering::Relaxed);
    list.len()
}

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// A mouse button went down somewhere: the caret may have moved.
pub fn on_click() {
    if enabled() {
        state().lock().unwrap().m.reset();
    }
}

const VK_BACK: u16 = 0x08;
const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;
const VK_MENU: u16 = 0x12;
const VK_CAPITAL: u16 = 0x14;
const VK_LWIN: u16 = 0x5B;
const VK_RWIN: u16 = 0x5C;

pub(crate) fn is_modifier(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0xA0..=0xA5 | VK_CAPITAL | VK_LWIN | VK_RWIN | 0x90 | 0x91 | 0x15..=0x19 | 0x1C..=0x1F)
}

/// A key went down (real keyboard only, auto-repeat included). Called on the input thread: quick.
pub fn on_key(vk: u16, scan: u16) {
    if !enabled() || is_modifier(vk) {
        return;
    }
    let fg = crate::win::foreground_hwnd();
    let mut st = state().lock().unwrap();
    if fg != st.fg || st.last.elapsed() > STALE {
        st.m.reset();
        st.fg = fg;
    }
    st.last = Instant::now();
    if vk == VK_BACK {
        st.m.back();
        return;
    }
    // Win+key and Alt+key are shortcuts, not typing (AltGr is Ctrl+Alt, and does type)
    let shortcut = down(VK_LWIN) || down(VK_RWIN) || (down(VK_MENU) && !down(VK_CONTROL));
    let c = if shortcut { None } else { to_char(vk, scan, fg) };
    // control characters: Enter, Tab, Esc, Ctrl+letter. Keys with no character: arrows, Home, F-keys.
    let Some(c) = c.filter(|c| !c.is_control()) else {
        st.m.reset();
        return;
    };
    let Some((del, text)) = st.m.push(c) else { return };
    if ours(fg) {
        return;
    }
    let shared = st.shared.clone();
    drop(st);
    std::thread::spawn(move || replace(del, &text, shared));
}

pub(crate) fn down(vk: u16) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

fn ours(fg: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(HWND(fg as *mut _), Some(&mut pid)) };
    pid == std::process::id()
}

/// The character this key makes in the window you're typing in (its keyboard layout, Shift, Caps
/// Lock and AltGr), without disturbing dead keys (ToUnicodeEx flag 4, Windows 10 1607+).
pub(crate) fn to_char(vk: u16, scan: u16, fg: isize) -> Option<char> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, GetKeyboardLayout, ToUnicodeEx};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut ks = [0u8; 256];
    for k in [VK_SHIFT, 0xA0, 0xA1, VK_CONTROL, 0xA2, 0xA3, VK_MENU, 0xA4, 0xA5] {
        if down(k) {
            ks[k as usize] = 0x80;
        }
    }
    if unsafe { GetKeyState(VK_CAPITAL as i32) } & 1 != 0 {
        ks[VK_CAPITAL as usize] = 0x01;
    }
    ks[vk as usize & 0xFF] = 0x80;
    let mut buf = [0u16; 8];
    let n = unsafe {
        let tid = GetWindowThreadProcessId(HWND(fg as *mut _), None);
        let hkl = GetKeyboardLayout(tid);
        ToUnicodeEx(vk as u32, scan as u32, &ks, &mut buf, 0x4, Some(hkl))
    };
    if n <= 0 {
        return None; // no character, or a dead key waiting for the next one
    }
    char::decode_utf16(buf[..n as usize].iter().copied()).next()?.ok()
}

fn today() -> (String, String) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay), format!("{:02}:{:02}", t.wHour, t.wMinute))
}

fn unicode(u: u16, up: bool) -> windows::Win32::UI::Input::KeyboardAndMouse::INPUT {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: u, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { Default::default() }, time: 0, dwExtraInfo: 0 },
        },
    }
}

pub(crate) fn vk(v: u16, up: bool) -> windows::Win32::UI::Input::KeyboardAndMouse::INPUT {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    // arrows, Home, End, Delete and the Windows key: without this flag they're the number pad's, and
    // with Num Lock on, Shift+Left then selects nothing
    let far = if matches!(v, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C) { KEYEVENTF_EXTENDEDKEY } else { Default::default() };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(v), wScan: 0, dwFlags: far | if up { KEYEVENTF_KEYUP } else { Default::default() }, time: 0, dwExtraInfo: 0 } },
    }
}

pub(crate) fn send(seq: &[windows::Win32::UI::Input::KeyboardAndMouse::INPUT]) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT};
    for chunk in seq.chunks(200) {
        unsafe { SendInput(chunk, std::mem::size_of::<INPUT>() as i32) };
    }
}

/// Key events that type `text`. Line breaks become Shift+Enter (a new line, not "send", in chat apps).
pub(crate) fn typed(text: &str) -> Vec<windows::Win32::UI::Input::KeyboardAndMouse::INPUT> {
    const VK_RETURN: u16 = 0x0D;
    const VK_TAB: u16 = 0x09;
    let mut seq = Vec::with_capacity(text.len() * 2);
    for u in text.encode_utf16() {
        match u {
            0x0D => {}
            0x0A => seq.extend([vk(VK_SHIFT, false), vk(VK_RETURN, false), vk(VK_RETURN, true), vk(VK_SHIFT, true)]),
            0x09 => seq.extend([vk(VK_TAB, false), vk(VK_TAB, true)]),
            u => seq.extend([unicode(u, false), unicode(u, true)]),
        }
    }
    seq
}

/// Remove the abbreviation and put the text in its place.
fn replace(del: usize, text: &str, shared: Option<Arc<crate::Shared>>) {
    use crate::win;
    if win::remote_window(win::foreground_hwnd()) {
        return;
    }
    // the abbreviation's last key may have needed Shift: wait for it so Backspace isn't Shift+Backspace
    win::wait_keys_released(&[VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN], Duration::from_millis(600));
    let (date, time) = today();
    let text = fill(text, &date, &time, || win::clipboard_text_whole().map(|(t, _)| t).unwrap_or_default());
    let mut seq = Vec::new();
    for _ in 0..del {
        seq.extend([vk(VK_BACK, false), vk(VK_BACK, true)]);
    }
    send(&seq);
    let long = text.contains('\n') || text.chars().count() > TYPE_LIMIT;
    if !long {
        send(&typed(&text));
        return;
    }
    // what's on the clipboard, all of it (a picture, files, a table): put back afterwards. If it
    // can't be kept, the text is typed instead
    let Some(prev) = win::clipboard_save() else {
        send(&typed(&text));
        return;
    };
    let skip = |s: &Option<Arc<crate::Shared>>| {
        if let Some(s) = s {
            s.clip_skip_seq.store(win::clipboard_seq(), Ordering::Relaxed);
        }
    };
    if !win::set_clipboard_passing(&text) {
        send(&typed(&text));
        return;
    }
    skip(&shared);
    win::send_ctrl_v();
    // the app reads the clipboard when it handles Ctrl+V: give it a moment before putting yours back
    std::thread::sleep(Duration::from_millis(450));
    if win::clipboard_restore(&prev) {
        skip(&shared);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(a: &str, t: &str) -> Snippet {
        Snippet { abbr: a.into(), text: t.into() }
    }
    fn typing(m: &mut Matcher, text: &str) -> Option<(usize, String)> {
        let mut out = None;
        for c in text.chars() {
            if let Some(h) = m.push(c) {
                out = Some(h);
            }
        }
        out
    }

    #[test]
    fn expands_an_abbreviation_when_its_last_key_is_typed() {
        let mut m = Matcher::new(&[s(";addr", "1 Main St"), s(";ad", "Ad")]);
        assert_eq!(typing(&mut m, "see ;"), None);
        assert_eq!(m.push('a'), None);
        // fires the moment it's complete, so ";ad" hides ";addr" (Settings warns about such pairs)
        assert_eq!(m.push('d'), Some((3, "Ad".into())));
        assert_eq!(typing(&mut m, "dr"), None, "buffer cleared after a hit");
        let mut m = Matcher::new(&[s(";addr", "1 Main St"), s("xaddr", "other")]);
        assert_eq!(typing(&mut m, ";addr"), Some((5, "1 Main St".into())), "same ending, the one typed wins");
    }

    #[test]
    fn symbol_abbreviations_work_anywhere_word_ones_only_at_a_word_start() {
        let mut m = Matcher::new(&[s(";sig", "Cheers"), s("btw", "by the way")]);
        assert!(typing(&mut m, "thanks;sig").is_some(), "after a letter");
        m.reset();
        assert_eq!(typing(&mut m, "subtw"), None);
        assert_eq!(m.push('x'), None);
        m.reset();
        assert_eq!(typing(&mut m, "ok btw").map(|h| h.0), Some(3));
        m.reset();
        assert_eq!(typing(&mut m, "btw").map(|h| h.0), Some(3), "at the very start");
    }

    #[test]
    fn backspace_and_reset_follow_what_you_typed() {
        let mut m = Matcher::new(&[s(";date", "{date}")]);
        assert_eq!(typing(&mut m, ";datx"), None);
        m.back();
        assert!(m.push('e').is_some(), "corrected typo still counts");
        assert_eq!(typing(&mut m, ";da"), None);
        m.reset();
        assert_eq!(typing(&mut m, "te"), None, "a click in between starts over");
    }

    #[test]
    fn keeps_only_usable_shortcuts() {
        let list = clean(vec![s(" ;ok ", "fine"), s(";ok", "dup"), s("a", "too short"), s("has space", "x"), s(";empty", ""), s(&"x".repeat(33), "long abbr")]);
        assert_eq!(list, vec![s(";ok", "fine")]);
        assert_eq!(clean((0..400).map(|i| s(&format!(";s{i}"), "t")).collect()).len(), MAX_SNIPPETS);
    }

    #[test]
    fn fills_in_date_time_and_clipboard() {
        let mut asked = false;
        assert_eq!(fill("on {date} at {time}", "2026-12-03", "09:30", || { asked = true; String::new() }), "on 2026-12-03 at 09:30");
        assert!(!asked, "clipboard only read when used");
        assert_eq!(fill("see {clipboard} {other}", "", "", || "link".into()), "see link {other}");
    }

    #[test]
    fn keys_become_characters_in_the_current_layout() {
        // A (scan 0x1E) and 1 (scan 0x02) on whatever layout this PC has; Caps Lock may be on
        let fg = crate::win::foreground_hwnd();
        let a = to_char(0x41, 0x1E, fg).expect("A makes a letter");
        assert!(a.is_alphabetic(), "{a:?}");
        assert!(to_char(0x25, 0x4B, fg).is_none(), "the left arrow types nothing");
        assert!(to_char(0x0D, 0x1C, fg).is_some_and(|c| c.is_control()), "Enter is a control character: it resets");
    }

    #[test]
    fn line_breaks_are_typed_as_shift_enter() {
        let seq = typed("a\r\nb");
        // a down/up, Shift down, Enter down/up, Shift up, b down/up
        assert_eq!(seq.len(), 8);
        let vks: Vec<u16> = seq.iter().map(|i| unsafe { i.Anonymous.ki.wVk.0 }).collect();
        assert_eq!(&vks[2..6], &[VK_SHIFT, 0x0D, 0x0D, VK_SHIFT]);
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("typed", |t| { let _ = typed(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
