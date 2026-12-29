//! Exact Windows actions for the phone agent: "dark mode on", "bluetooth off", "volume 40",
//! "minimize chrome", "snap vs code left", "close notepad", "what's using my RAM", "open bluetooth
//! settings", "restart" (asks first), "undo".
//!
//! Each one is matched by rules here (high precision: anything left over that isn't filler means
//! "not mine", and the request goes on to the model). The model's `control` tool sends its short
//! wording back through the same parser, so whatever it says, only these exact actions can run.
//! Nothing here types into an app or runs a shell command.
//!
//! Risk: what you can undo runs at once (and "undo" puts it back); closing, force-closing,
//! emptying the Recycle Bin, sleep, sign-out, restart and shut-down ask first with ✅ / ❌.
//! Remote desktop windows (Horizon, Citrix, Remote Desktop) are never touched, and Wi-Fi is never turned off from the phone
//! (it would cut the phone off).

use super::agent::log;
use crate::win;
use crate::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WinOp {
    Minimize,
    Maximize,
    Restore,
    Close,
    Focus,
    SnapLeft,
    SnapRight,
    OtherScreen,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Info {
    Top,
    Disk,
    Ip,
    Uptime,
    Wifi,
    Volume,
    All,
}

/// A window's place, to put it back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    show: u32,
    rect: (i32, i32, i32, i32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    DarkMode(bool),
    /// bt: Bluetooth, else Wi-Fi
    Radio { bt: bool, on: bool },
    Volume(u32),
    Mute(bool),
    ScreenOff,
    Sleep,
    Hibernate,
    Restart,
    Shutdown,
    SignOut,
    CancelShutdown,
    EmptyBin,
    /// one window, or several of one app ("minimize chrome": all of them)
    Win { op: WinOp, hwnds: Vec<isize>, label: String },
    /// put windows back where they were (undo)
    Places { list: Vec<(isize, Place)>, label: String },
    Kill { exe: String, label: String },
    Settings { label: String, uri: String },
    Folder { label: String, path: String },
    Info(Info),
    /// files back to where (or what) they were; None: it wasn't there before, so to the Recycle Bin
    PutBack { list: Vec<(std::path::PathBuf, Option<std::path::PathBuf>)>, label: String },
    Undo,
}

/// What to do with a message.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// safe or undoable: just do it
    Run(Cmd),
    /// ask first (✅ / ❌)
    Confirm(Cmd),
    /// "which one?" with a button each (tapping one is the yes)
    Choose(String, Vec<Cmd>),
    Say(String),
}

// ------------------------------------------------------------------ words

/// Lowercase words, with the spellings people use folded together.
fn norm(s: &str) -> String {
    let t: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '%' { c } else { ' ' }).collect();
    let mut t = format!(" {} ", t.split_whitespace().collect::<Vec<_>>().join(" "));
    for (a, b) in [
        (" wi fi ", " wifi "),
        (" blue tooth ", " bluetooth "),
        (" minimise ", " minimize "),
        (" maximise ", " maximize "),
        (" minimised ", " minimize "),
        (" log me out ", " signout "),
        (" sign me out ", " signout "),
        (" log out ", " signout "),
        (" logout ", " signout "),
        (" log off ", " signout "),
        (" logoff ", " signout "),
        (" sign out ", " signout "),
        (" sign off ", " signout "),
        (" shut down ", " shutdown "),
        (" re start ", " restart "),
        (" full screen ", " fullscreen "),
        (" un minimize ", " unminimize "),
        (" recycle bin ", " recyclebin "),
        (" dark theme ", " dark mode "),
        (" light theme ", " light mode "),
        (" vs code ", " vscode "),
        (" ip address ", " ip "),
        (" whats ", " what s "),
        (" what is ", " what s "),
        (" how s ", " how is "),
        (" don t ", " dont "),
        (" do not ", " dont "),
    ] {
        while t.contains(a) {
            t = t.replace(a, b);
        }
    }
    t.trim().to_string()
}

/// Words that never change what's meant.
const FILL: &[&str] = &[
    "please", "pls", "plz", "can", "could", "would", "will", "you", "u", "kindly", "the", "my", "a", "an", "on", "of", "for", "in", "now", "just", "me", "hey", "deskbud", "buddy", "quickly", "right",
    "away", "pc", "laptop", "computer", "system", "machine", "thanks", "thank", "ok", "okay", "go", "ahead", "and", "is", "it", "its", "this", "that", "to", "up", "all", "every", "everything", "windows",
    "window", "app", "apps", "application", "program", "do", "make", "set", "put", "turn", "switch", "be", "currently",
];
const PC: &[&str] = &["pc", "laptop", "computer", "system", "machine"];
const ON: &[&str] = &["on", "enable", "enabled", "activate", "start"];
const OFF: &[&str] = &["off", "disable", "disabled", "deactivate", "stop"];

struct Words {
    w: Vec<String>,
    padded: String,
}

impl Words {
    fn new(text: &str) -> Words {
        let n = norm(text);
        Words { padded: format!(" {n} "), w: n.split_whitespace().map(String::from).collect() }
    }
    fn has(&self, any: &[&str]) -> bool {
        self.w.iter().any(|x| any.contains(&x.as_str()))
    }
    fn phrase(&self, any: &[&str]) -> bool {
        any.iter().any(|p| self.padded.contains(&format!(" {p} ")))
    }
    /// Nothing besides `used` and filler.
    fn only(&self, used: &[&str]) -> bool {
        self.w.iter().all(|x| used.contains(&x.as_str()) || FILL.contains(&x.as_str()))
    }
    /// What's left after `used` and filler.
    fn rest(&self, used: &[&str]) -> Vec<String> {
        self.w.iter().filter(|x| !used.contains(&x.as_str()) && !FILL.contains(&x.as_str())).cloned().collect()
    }
    fn number(&self) -> Option<u32> {
        self.w.iter().filter_map(|x| x.trim_end_matches('%').parse::<u32>().ok()).find(|n| *n <= 100)
    }
    /// on: Some(true), off: Some(false), neither or both: None. "turn it on" / "on" / "enable".
    fn on_off(&self) -> Option<bool> {
        match (self.has(ON), self.has(OFF)) {
            (true, false) => Some(true),
            (false, true) => Some(false),
            _ => None,
        }
    }
}

// ------------------------------------------------------------------ what you asked for

/// What a message asks for, before windows are looked up.
#[derive(Debug, Clone, PartialEq)]
enum Want {
    Do(Cmd),
    /// "turn it up", "volume down": by this much from where it is
    Louder(i32),
    Say(String),
    Choose(String, Vec<Cmd>),
    /// a window op on the app these words name ("" = the one in front); all: every window of it
    Win { op: WinOp, words: Vec<String>, all: bool },
    MinimizeAll,
    RestoreAll,
    Kill(Vec<String>),
    Settings(Vec<String>),
}

const WIN_WORDS: &[&str] = &["window", "windows", "app", "apps", "application", "program", "the", "my", "this", "that", "it", "current", "front", "active", "focused", "one", "all", "every", "both"];

fn parse(text: &str) -> Option<Want> {
    let s = Words::new(text);
    if s.w.is_empty() {
        return None;
    }
    let has = |a: &[&str]| s.has(a);
    let phrase = |a: &[&str]| s.phrase(a);

    // undo
    if (has(&["undo", "revert"]) || phrase(&["put it back", "change it back", "put that back", "change that back"])) && s.only(&["undo", "revert", "put", "back", "change", "last", "what", "you", "did", "that"]) {
        return Some(Want::Do(Cmd::Undo));
    }
    // power
    if has(&["shutdown", "restart", "reboot"]) && (has(&["cancel", "abort", "stop", "dont", "no"]) || phrase(&["do not"])) {
        return Some(Want::Do(Cmd::CancelShutdown));
    }
    // "don't close Teams", "close everything except Notepad": the opposite of the order in it
    if !has(&["disturb"]) && (has(&["dont", "never", "except", "without", "besides"]) || phrase(&["do not", "apart from", "other than", "but not", "but keep", "but leave", "all but", "everything but"])) {
        return None;
    }
    if has(&["restart", "reboot"]) && s.only(&["restart", "reboot"]) {
        return Some(Want::Do(Cmd::Restart));
    }
    if (has(&["screen", "screens", "display", "monitor", "monitors"]) && has(&["off", "sleep", "dark", "blank"]))
        && s.only(&["screen", "screens", "display", "monitor", "monitors", "off", "sleep", "dark", "blank"])
    {
        return Some(Want::Do(Cmd::ScreenOff));
    }
    if (has(&["shutdown"]) && s.only(&["shutdown"])) || (phrase(&["turn off", "power off", "switch off"]) && has(PC) && s.only(&["off", "power"])) {
        return Some(Want::Do(Cmd::Shutdown));
    }
    if has(&["hibernate"]) && s.only(&["hibernate"]) {
        return Some(Want::Do(Cmd::Hibernate));
    }
    if has(&["sleep"]) && s.only(&["sleep", "send", "let"]) {
        return Some(Want::Do(Cmd::Sleep));
    }
    if has(&["signout"]) && s.only(&["signout", "me", "of"]) {
        return Some(Want::Do(Cmd::SignOut));
    }
    // dark / light mode
    if phrase(&["dark mode", "light mode"]) && s.only(&["dark", "light", "mode", "change", "use", "back", "enable", "disable", "on", "off", "activate", "deactivate", "start", "stop"]) {
        let dark = phrase(&["dark mode"]);
        let on = s.on_off().unwrap_or(true);
        return Some(Want::Do(Cmd::DarkMode(dark == on)));
    }
    // radios
    let radio_words = ["turn", "switch", "on", "off", "enable", "disable", "start", "stop", "activate", "deactivate", "connect", "disconnect", "back"];
    if has(&["bluetooth", "bt"]) && s.only(&[&["bluetooth", "bt"][..], &radio_words[..]].concat()) {
        let on = if has(&["connect"]) { Some(true) } else if has(&["disconnect"]) { Some(false) } else { s.on_off() };
        return Some(match on {
            Some(on) => Want::Do(Cmd::Radio { bt: true, on }),
            None => Want::Choose("Bluetooth on or off?".into(), vec![Cmd::Radio { bt: true, on: true }, Cmd::Radio { bt: true, on: false }]),
        });
    }
    if has(&["wifi", "wireless", "internet"]) && s.only(&[&["wifi", "wireless", "internet"][..], &radio_words[..]].concat()) {
        return Some(match s.on_off() {
            Some(true) => Want::Do(Cmd::Radio { bt: false, on: true }),
            _ if has(&["disconnect"]) || s.on_off() == Some(false) => Want::Say("I won't turn Wi-Fi off from here: it would cut me off from your phone, and I couldn't turn it back on.".into()),
            _ => Want::Do(Cmd::Info(Info::Wifi)),
        });
    }
    if phrase(&["airplane mode", "aeroplane mode", "flight mode"]) {
        return Some(Want::Say("I won't switch airplane mode from here: it would cut me off from your phone.".into()));
    }
    // volume, a step up or down
    let sound = has(&["volume", "sound", "audio", "speaker", "speakers", "music"]);
    let up = has(&["louder"]) || (sound && has(&["up", "raise", "increase", "higher"])) || phrase(&["turn it up"]);
    let down = has(&["quieter", "softer"]) || (sound && has(&["down", "lower", "decrease", "reduce"])) || phrase(&["turn it down"]);
    if up != down && s.number().is_none() && s.only(&["volume", "sound", "audio", "speaker", "speakers", "music", "louder", "quieter", "softer", "up", "down", "raise", "increase", "higher", "lower", "decrease", "reduce", "bit", "little", "some", "more"]) {
        return Some(Want::Louder(if up { 10 } else { -10 }));
    }
    // volume
    if has(&["volume", "sound", "audio", "speaker", "speakers"]) || phrase(&["full blast"]) {
        let vol = ["volume", "sound", "audio", "speaker", "speakers", "to", "at", "level", "percent", "%", "max", "maximum", "full", "blast", "min", "minimum", "zero", "half"];
        if s.only(&vol) || s.w.iter().all(|x| vol.contains(&x.as_str()) || FILL.contains(&x.as_str()) || x.trim_end_matches('%').parse::<u32>().is_ok()) {
            if let Some(n) = s.number() {
                return Some(Want::Do(Cmd::Volume(n)));
            }
            if has(&["max", "maximum", "full", "blast"]) {
                return Some(Want::Do(Cmd::Volume(100)));
            }
            if has(&["half"]) {
                return Some(Want::Do(Cmd::Volume(50)));
            }
            if has(&["min", "minimum", "zero"]) {
                return Some(Want::Do(Cmd::Volume(0)));
            }
        }
        if has(&["what", "how", "level", "much", "current"]) && s.only(&["volume", "sound", "what", "how", "loud", "level", "much", "current", "s"]) {
            return Some(Want::Do(Cmd::Info(Info::Volume)));
        }
    }
    if has(&["mute", "unmute", "silence"]) && s.only(&["mute", "unmute", "silence", "sound", "audio", "volume", "speaker", "speakers"]) {
        return Some(Want::Do(Cmd::Mute(!has(&["unmute"]))));
    }
    // looking: what's slowing it down, disk, IP, uptime, Wi-Fi
    let short = s.w.len() <= 9 && !has(&["send", "file", "files", "pdf", "photo", "image", "screenshot", "note"]);
    if short && ((has(&["ram", "memory", "cpu", "processor"]) && has(&["using", "eating", "hogging", "taking", "usage", "use", "uses", "hungry", "heavy", "hog", "consuming", "most", "what", "which", "top", "load"]))
        || phrase(&["top processes", "top apps", "slowing down", "slowing my", "so slow", "running slow", "is slow", "feels slow", "lagging", "hogging"]))
    {
        return Some(Want::Do(Cmd::Info(Info::Top)));
    }
    if short && has(&["disk", "storage", "space", "drive", "ssd"]) && has(&["free", "left", "much", "full", "remaining", "available", "space", "storage"]) && !has(&["settings", "setting"]) {
        return Some(Want::Do(Cmd::Info(Info::Disk)));
    }
    if short && has(&["ip"]) {
        return Some(Want::Do(Cmd::Info(Info::Ip)));
    }
    if short && (has(&["uptime"]) || phrase(&["how long has", "how long it s been on", "been on for", "been running", "last restart", "last reboot", "last restarted", "last rebooted"])) && !has(&["download", "call", "meeting"]) {
        return Some(Want::Do(Cmd::Info(Info::Uptime)));
    }
    if short && has(&["wifi", "network", "internet"]) && has(&["which", "what", "name", "ssid", "connected", "signal"]) && !has(&["password", "settings", "setting"]) {
        return Some(Want::Do(Cmd::Info(Info::Wifi)));
    }
    if short && phrase(&["system info", "pc info", "laptop info", "specs", "pc health", "how is my pc", "how is the pc", "how is my laptop", "pc stats", "system stats"]) {
        return Some(Want::Do(Cmd::Info(Info::All)));
    }
    // recycle bin
    if has(&["empty", "clear", "clean", "throw", "delete", "wipe", "purge", "dump"]) && (has(&["recyclebin", "trash"]) || phrase(&["the bin"])) && s.only(&["empty", "clear", "clean", "throw", "delete", "wipe", "purge", "dump", "recyclebin", "trash", "bin", "out", "away", "whatever", "s", "stuff", "files"]) {
        return Some(Want::Do(Cmd::EmptyBin));
    }
    // every window
    if phrase(&["show desktop", "show the desktop", "show my desktop", "go to desktop", "go to the desktop", "clear my screen", "clear the screen", "hide everything", "hide all", "minimize everything", "minimize all"]) {
        return Some(Want::MinimizeAll);
    }
    if phrase(&["restore all", "restore everything", "bring back all", "bring everything back", "bring all windows back", "unminimize all", "bring back my windows", "bring my windows back"]) {
        return Some(Want::RestoreAll);
    }
    // force close
    if has(&["kill"]) || phrase(&["force close", "force quit", "end task", "force stop", "force kill"]) {
        let rest = s.rest(&["kill", "force", "close", "quit", "end", "task", "stop", "process", "processes"]);
        let rest: Vec<String> = rest.into_iter().filter(|w| !WIN_WORDS.contains(&w.as_str())).collect();
        if rest.is_empty() || rest.len() > 3 {
            return None;
        }
        return Some(Want::Kill(rest));
    }
    // settings pages: "bluetooth settings", "open display settings", "control panel"
    if has(&["settings", "setting"]) || phrase(&["control panel"]) {
        let rest = s.rest(&["settings", "setting", "open", "show", "page", "take", "bring", "launch", "where", "find", "change", "go"]);
        if rest.len() <= 4 {
            return Some(Want::Settings(rest));
        }
    }
    // folders
    if has(&["open", "show", "launch"]) || has(&["folder"]) {
        let rest = s.rest(&["open", "show", "launch", "folder", "explorer", "file"]);
        let folder = rest.iter().any(|w| w == "folder") || s.has(&["folder"]);
        let key = rest.join(" ");
        let pick = match key.as_str() {
            "documents" | "docs" => Some(("Documents", win::documents_dir().to_string_lossy().to_string())),
            "desktop" => Some(("Desktop", super::agent::desktop_path().to_string_lossy().to_string())),
            "recyclebin" | "trash" => Some(("Recycle Bin", "shell:RecycleBinFolder".to_string())),
            "pc" | "computer" | "drives" => Some(("This PC", "shell:MyComputerFolder".to_string())),
            "pictures" | "photos" if folder => Some(("Pictures", win::pictures_dir().to_string_lossy().to_string())),
            "screenshots" if folder => Some(("Screenshots", win::screenshots_dir().to_string_lossy().to_string())),
            "videos" if folder => Some(("Videos", "shell:My Video".to_string())),
            "music" if folder => Some(("Music", "shell:My Music".to_string())),
            _ => None,
        };
        if let Some((label, path)) = pick {
            return Some(Want::Do(Cmd::Folder { label: label.into(), path }));
        }
    }
    // windows: "minimize chrome", "close this window", "snap vs code left", "move teams to the other screen"
    if has(&["tab", "tabs"]) {
        return None; // a browser tab isn't a window (later: the click-and-check loop)
    }
    let ops: &[(&[&str], WinOp)] = &[
        (&["minimize", "hide"], WinOp::Minimize),
        (&["maximize", "fullscreen", "enlarge"], WinOp::Maximize),
        (&["unminimize", "restore"], WinOp::Restore),
        (&["close", "quit", "exit"], WinOp::Close),
        (&["focus"], WinOp::Focus),
    ];
    let mut op = ops.iter().find(|(ws, _)| has(ws)).map(|(_, o)| *o);
    let mut used: Vec<&str> = vec!["minimize", "hide", "maximize", "fullscreen", "enlarge", "unminimize", "restore", "close", "quit", "exit", "focus", "out", "down"];
    if op.is_none() && phrase(&["switch to", "bring up", "go to", "jump to", "bring"]) {
        op = Some(WinOp::Focus);
        used.extend(["switch", "bring", "go", "jump", "front", "forward", "back"]);
    }
    let screen = has(&["screen", "monitor", "display"]);
    if op.is_none() && has(&["move", "put", "send", "throw", "snap", "drag", "shift"]) {
        used.extend(["move", "put", "send", "throw", "snap", "drag", "shift", "side", "half", "of", "screen", "monitor", "display"]);
        if has(&["left"]) && !has(&["right"]) {
            op = Some(WinOp::SnapLeft);
            used.push("left");
        } else if has(&["right"]) && !has(&["left"]) {
            op = Some(WinOp::SnapRight);
            used.push("right");
        } else if screen && has(&["other", "second", "next", "another", "external", "main", "primary", "big", "laptop"]) {
            op = Some(WinOp::OtherScreen);
            used.extend(["other", "second", "next", "another", "external", "main", "primary", "big", "laptop"]);
        }
    }
    let op = op?;
    let all = has(&["all", "every", "both"]);
    let words: Vec<String> = s.rest(&used).into_iter().filter(|w| !WIN_WORDS.contains(&w.as_str())).collect();
    if words.len() > 3 {
        return None; // a sentence, not an app name: the model's
    }
    // a bare "bring" is an order only when it names a window that's open: "bring Chrome", not
    // "…and bring your laptop" said while dictating ("bring up" and "bring back" always are)
    let bare_bring = op == WinOp::Focus && has(&["bring"]) && !phrase(&["bring up", "bring back", "bring forward", "bring to the front"]) && !has(&["switch", "go", "jump", "focus"]);
    // (the app's name, not any word in a title: "your" is in many tab titles)
    if bare_bring && (words.is_empty() || !app_windows().iter().any(|w| { let a = w.app.to_lowercase(); words.iter().all(|x| a.contains(x.as_str())) })) {
        return None;
    }
    Some(Want::Win { op, words, all })
}

// ------------------------------------------------------------------ the index: windows, settings

/// A window you'd call an app window.
#[derive(Debug, Clone)]
pub struct AppWin {
    pub hwnd: isize,
    #[allow(dead_code)] // for the click-and-check loop
    pub pid: u32,
    pub exe: String,
    pub app: String,
    pub title: String,
    pub minimized: bool,
    /// a remote desktop client's window: never touched
    pub remote: bool,
}

/// Every window but these: what to do, which they are, and what stays. Remote desktops always stay.
pub fn others(op: WinOp, keep: &str) -> Result<(Cmd, String, String), String> {
    pick_others(op, keep, &app_windows())
}
fn pick_others(op: WinOp, keep: &str, all: &[AppWin]) -> Result<(Cmd, String, String), String> {
    const BROWSERS: &[&str] = &["brave", "chrome", "msedge", "firefox", "opera", "vivaldi", "arc"];
    let low = keep.to_lowercase();
    let words: Vec<&str> = low.split_whitespace().collect();
    let is = |w: &AppWin, x: &str| {
        let exe = w.exe.to_lowercase();
        let exe = exe.trim_end_matches(".exe");
        x == "browser" && BROWSERS.contains(&exe) || exe == x || w.app.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|a| a == x)
    };
    // (one word that fits nothing open, and nothing is touched: it may be the one that matters)
    if let Some(x) = words.iter().find(|x| !all.iter().any(|w| is(w, x))) {
        return Err(format!("I don't see “{x}” open, so I left everything as it is."));
    }
    let stays = |w: &AppWin| w.remote || words.iter().any(|x| is(w, x));
    let go: Vec<&AppWin> = all.iter().filter(|w| !stays(w) && (op != WinOp::Minimize || !w.minimized)).collect();
    if words.is_empty() || go.is_empty() {
        return Err("There's nothing else open.".into());
    }
    let list = |v: Vec<&AppWin>| {
        let mut n: Vec<String> = Vec::new();
        for w in v {
            if !n.contains(&w.app) {
                n.push(w.app.clone());
            }
        }
        match n.len() {
            0 => String::new(),
            1 => n[0].clone(),
            k if k <= 4 => format!("{} and {}", n[..k - 1].join(", "), n[k - 1]),
            k => format!("{} and {} more", n[..3].join(", "), k - 3),
        }
    };
    let (names, kept) = (list(go.clone()), list(all.iter().filter(|w| stays(w) && !w.remote).collect()));
    Ok((Cmd::Win { op, hwnds: go.iter().map(|w| w.hwnd).collect(), label: names.clone() }, names, kept))
}

fn is_remote(exe: &str) -> bool {
    win::is_remote_desktop(exe)
}

/// Every app window (minimized too), front first. File Explorer windows count; the desktop,
/// taskbar, Start menu and Deskbud don't.
pub fn app_windows() -> Vec<AppWin> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let v = &mut *(l.0 as *mut Vec<isize>);
        if !IsWindowVisible(h).as_bool() || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.0.is_null()) {
            return BOOL(1);
        }
        if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 || GetWindowTextLengthW(h) == 0 {
            return BOOL(1);
        }
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut std::ffi::c_void, 4);
        if cloaked != 0 {
            return BOOL(1);
        }
        v.push(h.0 as isize);
        BOOL(1)
    }
    let mut hs: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut hs as *mut _ as isize));
    }
    let me = std::process::id();
    let mut out = Vec::new();
    for h in hs {
        let hwnd = HWND(h as *mut std::ffi::c_void);
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let exe = win::process_name(pid);
        let le = exe.to_lowercase();
        if pid == me || le.is_empty() || le.starts_with("deskbud") {
            continue;
        }
        let mut class = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
        let class = String::from_utf16_lossy(&class[..n.min(64)]);
        let mut buf = [0u16; 512];
        let len = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
        let title = String::from_utf16_lossy(&buf[..len.min(512)]);
        let app = if le == "explorer.exe" {
            if class != "CabinetWClass" {
                continue; // the desktop and the taskbar
            }
            "File Explorer".to_string()
        } else if ["textinputhost.exe", "shellexperiencehost.exe", "searchhost.exe", "startmenuexperiencehost.exe", "lockapp.exe"].contains(&le.as_str()) {
            continue;
        } else if le == "applicationframehost.exe" {
            // Calculator, Settings, Clock…: Windows hosts them, and only the title says which it is
            title.rsplit(" - ").next().unwrap_or(&title).trim().to_string()
        } else {
            super::agent::app_label(pid)
        };
        let minimized = unsafe { IsIconic(hwnd).as_bool() };
        out.push(AppWin { hwnd: h, pid, remote: is_remote(&exe) || in_tab(&exe, &title), exe, app, title, minimized });
    }
    out
}

/// Other names for apps: what you'd say → words in its name or exe.
fn alias(w: &str) -> &[&'static str] {
    match w {
        "browser" | "internet" | "web" => &["chrome", "edge", "firefox", "brave", "opera", "arc", "vivaldi"],
        "vscode" | "code" => &["vs code", "code.exe"],
        "explorer" | "files" | "folder" | "folders" => &["file explorer"],
        "terminal" | "cmd" | "powershell" | "console" => &["terminal", "powershell", "cmd.exe", "windowsterminal"],
        "mail" | "email" => &["outlook", "mail", "thunderbird"],
        "music" => &["spotify", "apple music", "media player", "music"],
        "word" => &["word"],
        "excel" => &["excel"],
        "teams" => &["teams"],
        "edge" => &["edge", "msedge"],
        _ => &[],
    }
}

/// Does window `w` fit word `x`? 2: its app's name, 1: its title only.
fn fits(w: &AppWin, x: &str) -> u8 {
    let app = w.app.to_lowercase();
    let exe = w.exe.to_lowercase();
    let title = format!(" {} ", norm(&w.title));
    let mut names: Vec<String> = vec![x.to_string()];
    names.extend(alias(x).iter().map(|s| s.to_string()));
    if names.iter().any(|n| app.contains(n.as_str()) || exe.trim_end_matches(".exe").contains(n.as_str()) || exe == *n) {
        2
    } else if x.len() >= 3 && title.contains(&format!(" {x} ")) {
        1
    } else {
        0
    }
}

/// The windows these words name: the best-fitting app's (app-name matches beat title matches).
fn find_windows(words: &[String], list: &[AppWin]) -> Vec<AppWin> {
    let scored: Vec<(u32, &AppWin)> = list
        .iter()
        .filter_map(|w| {
            let mut total = 0u32;
            for x in words {
                match fits(w, x) {
                    0 => return None,
                    n => total += n as u32,
                }
            }
            Some((total, w))
        })
        .collect();
    let best = scored.iter().map(|s| s.0).max().unwrap_or(0);
    scored.into_iter().filter(|s| s.0 == best).map(|s| s.1.clone()).collect()
}

/// Settings pages and classic panels: (label, what opens it, words people use for it).
const PAGES: &[(&str, &str, &str)] = &[
    ("Display", "ms-settings:display", "display screen resolution scale scaling monitor monitors brightness orientation"),
    ("Night light", "ms-settings:nightlight", "night light blue warm eye"),
    ("Sound", "ms-settings:sound", "sound audio speaker speakers output input volume headphones microphone mic"),
    ("Sound devices", "ms-settings:sound-devices", "sound audio devices device"),
    ("Volume mixer", "ms-settings:apps-volume", "volume mixer app apps"),
    ("Notifications", "ms-settings:notifications", "notifications notification alerts banners"),
    ("Focus / Do not disturb", "ms-settings:focus", "focus dont disturb dnd quiet hours"),
    ("Power & battery", "ms-settings:powersleep", "power battery sleep timeout lid energy plan"),
    ("Energy saver", "ms-settings:batterysaver", "battery saver energy"),
    ("Storage", "ms-settings:storagesense", "storage disk space drive drives cleanup sense"),
    ("Multitasking", "ms-settings:multitasking", "multitasking snap alt tab virtual desktops"),
    ("Clipboard", "ms-settings:clipboard", "clipboard history"),
    ("Nearby sharing", "ms-settings:crossdevice", "nearby sharing share"),
    ("Remote Desktop", "ms-settings:remotedesktop", "remote desktop rdp"),
    ("About this PC", "ms-settings:about", "about name specs specifications version device rename"),
    ("Bluetooth & devices", "ms-settings:bluetooth", "bluetooth bt devices device pair pairing headphones earbuds airpods"),
    ("Printers & scanners", "ms-settings:printers", "printer printers scanner scanners print printing"),
    ("Mouse", "ms-settings:mousetouchpad", "mouse scroll scrolling buttons"),
    ("Touchpad", "ms-settings:devices-touchpad", "touchpad trackpad gestures"),
    ("Typing", "ms-settings:typing", "typing autocorrect spelling spell suggestions"),
    ("Keyboard", "ms-settings:keyboard", "keyboard layout input"),
    ("Pen & Windows Ink", "ms-settings:pen", "pen ink stylus"),
    ("AutoPlay", "ms-settings:autoplay", "autoplay"),
    ("USB", "ms-settings:usb", "usb"),
    ("Cameras", "ms-settings:camera", "camera cameras webcam"),
    ("Network & internet", "ms-settings:network", "network internet connection connected"),
    ("Wi-Fi", "ms-settings:network-wifi", "wifi wireless networks known"),
    ("Ethernet", "ms-settings:network-ethernet", "ethernet lan cable wired"),
    ("VPN", "ms-settings:network-vpn", "vpn"),
    ("Mobile hotspot", "ms-settings:network-mobilehotspot", "hotspot tethering"),
    ("Airplane mode", "ms-settings:network-airplanemode", "airplane aeroplane flight"),
    ("Proxy", "ms-settings:network-proxy", "proxy"),
    ("Data usage", "ms-settings:datausage", "data usage"),
    ("Personalization", "ms-settings:personalization", "personalization personalize personalise look"),
    ("Background", "ms-settings:personalization-background", "background wallpaper desktop picture"),
    ("Colors", "ms-settings:colors", "colors colours color colour dark light mode accent transparency"),
    ("Themes", "ms-settings:themes", "themes theme"),
    ("Lock screen", "ms-settings:lockscreen", "lock screen"),
    ("Start menu", "ms-settings:personalization-start", "start menu"),
    ("Taskbar", "ms-settings:taskbar", "taskbar tray"),
    ("Fonts", "ms-settings:fonts", "fonts font"),
    ("Installed apps", "ms-settings:appsfeatures", "installed apps uninstall programs features remove"),
    ("Default apps", "ms-settings:defaultapps", "default defaults browser"),
    ("Startup apps", "ms-settings:startupapps", "startup boot"),
    ("Optional features", "ms-settings:optionalfeatures", "optional features"),
    ("Your info", "ms-settings:yourinfo", "account accounts info profile picture"),
    ("Sign-in options", "ms-settings:signinoptions", "sign signin password pin hello fingerprint face"),
    ("Email & accounts", "ms-settings:emailandaccounts", "email accounts"),
    ("Windows Backup", "ms-settings:backup", "backup"),
    ("Date & time", "ms-settings:dateandtime", "date time clock timezone zone"),
    ("Language & region", "ms-settings:regionlanguage", "language languages region locale"),
    ("Speech", "ms-settings:speech", "speech voice"),
    ("Game Bar", "ms-settings:gaming-gamebar", "game bar gaming xbox"),
    ("Game Mode", "ms-settings:gaming-gamemode", "game mode"),
    ("Accessibility", "ms-settings:easeofaccess", "accessibility ease access"),
    ("Text size", "ms-settings:easeofaccess-display", "text size bigger larger"),
    ("Magnifier", "ms-settings:easeofaccess-magnifier", "magnifier zoom"),
    ("Narrator", "ms-settings:easeofaccess-narrator", "narrator reader"),
    ("Color filters", "ms-settings:easeofaccess-colorfilter", "filters filter blind grayscale greyscale"),
    ("Contrast themes", "ms-settings:easeofaccess-highcontrast", "contrast high"),
    ("Mouse pointer", "ms-settings:easeofaccess-mousepointer", "pointer cursor"),
    ("Captions", "ms-settings:easeofaccess-closedcaptioning", "captions subtitles"),
    ("Accessibility keyboard", "ms-settings:easeofaccess-keyboard", "sticky keys onscreen filter"),
    ("Privacy & security", "ms-settings:privacy", "privacy security permissions"),
    ("Location", "ms-settings:privacy-location", "location gps"),
    ("Camera access", "ms-settings:privacy-webcam", "camera webcam permission access"),
    ("Microphone access", "ms-settings:privacy-microphone", "microphone mic permission access"),
    ("Windows Security", "windowsdefender:", "security defender antivirus virus firewall scan"),
    ("Find my device", "ms-settings:findmydevice", "find device lost"),
    ("Windows Update", "ms-settings:windowsupdate", "update updates upgrade"),
    ("Update history", "ms-settings:windowsupdate-history", "update history"),
    ("Recovery", "ms-settings:recovery", "recovery reset reinstall"),
    ("Activation", "ms-settings:activation", "activation activate product key license"),
    ("Troubleshoot", "ms-settings:troubleshoot", "troubleshoot troubleshooter problems fix"),
    ("For developers", "ms-settings:developers", "developer developers dev"),
    ("Graphics", "ms-settings:display-advancedgraphics", "graphics gpu"),
    ("Control Panel", "control", "control panel classic"),
    ("Device Manager", "devmgmt.msc", "device manager drivers driver hardware"),
    ("Network connections", "ncpa.cpl", "network connections adapters adapter"),
    ("Sound (classic)", "mmsys.cpl", "classic playback recording"),
    ("System properties", "sysdm.cpl", "system properties environment variables"),
];

/// Settings pages that fit these words, best first.
fn find_pages(words: &[String], full: &str) -> Vec<(u32, usize)> {
    let full = format!(" {} ", norm(full));
    let mut hits: Vec<(u32, usize)> = PAGES
        .iter()
        .enumerate()
        .filter_map(|(i, (label, _, keys))| {
            let keys: Vec<String> = keys.split_whitespace().map(String::from).chain(norm(label).split_whitespace().map(String::from)).collect();
            let mut score = 0;
            for w in words {
                let w = w.as_str();
                if keys.iter().any(|k| k == w || (w.len() > 3 && (k.trim_end_matches('s') == w.trim_end_matches('s')))) {
                    score += 3;
                } else if w.len() >= 4 && keys.iter().any(|k| k.starts_with(w) || w.starts_with(k.as_str()) && k.len() >= 4) {
                    score += 1;
                }
            }
            // every word of its name said ("windows update", "sound"): that page, not its sub-pages
            let named: Vec<String> = norm(label).split_whitespace().filter(|w| w.len() > 1).map(String::from).collect();
            if score > 0 && named.iter().all(|n| full.contains(&format!(" {n} "))) {
                score += 2;
            }
            (score > 0).then_some((score, i))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits
}

/// The Settings page all these words are about: its name, its address, what it's about.
pub(super) fn page_for(words: &[String], full: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let (score, i) = *find_pages(words, full).iter().find(|(_, i)| PAGES[*i].1.starts_with("ms-settings:"))?;
    (score >= 3 * words.len() as u32).then(|| PAGES[i])
}

fn page_cmd(i: usize) -> Cmd {
    Cmd::Settings { label: PAGES[i].0.into(), uri: PAGES[i].1.into() }
}

// ------------------------------------------------------------------ deciding

/// A control request the rules are sure about; None: not one of these (try the other tools).
pub fn plan(text: &str) -> Option<Outcome> {
    let full = text.to_string();
    Some(decide(parse(text)?, &full))
}

/// Is this one of ours? (cheap: looks at no windows)
pub fn claims(text: &str) -> bool {
    parse(text).is_some()
}

/// For the model's `control` tool: the same, and when the words fit nothing, the nearest
/// Settings pages to pick from, or a plain "I can't".
pub fn plan_loose(text: &str) -> Outcome {
    if let Some(o) = plan(text) {
        return o;
    }
    let words: Vec<String> = Words::new(text).rest(&["open", "show", "change", "settings", "setting", "turn", "switch", "on", "off"]);
    let pages = find_pages(&words, text);
    // the model named one page clearly ("Windows Update"): open it
    if let [(a, i), rest @ ..] = pages.as_slice() {
        if rest.first().is_none_or(|(b, _)| a - b >= 2) && *a >= 5 {
            return Outcome::Run(page_cmd(*i));
        }
    }
    if !pages.is_empty() {
        let opts: Vec<Cmd> = pages.iter().take(4).map(|(_, i)| page_cmd(*i)).collect();
        return Outcome::Choose("I can't do that directly yet. Should I open one of these on the PC?".into(), opts);
    }
    Outcome::Say(format!("I can't do “{}” on the PC yet. Send /pc to see what I can control.", text.trim()))
}

fn decide(w: Want, full: &str) -> Outcome {
    match w {
        Want::Do(c) => wrap(c),
        Want::Louder(by) => match audio::get() {
            Ok((v, _)) => Outcome::Run(Cmd::Volume((v as i32 + by).clamp(0, 100) as u32)),
            Err(e) => Outcome::Say(format!("Couldn't read the volume: {e}")),
        },
        Want::Say(t) => Outcome::Say(t),
        Want::Choose(q, cs) => Outcome::Choose(q, cs),
        Want::Settings(words) => {
            if words.is_empty() || words.iter().all(|w| ["windows", "pc", "the", "my"].contains(&w.as_str())) {
                return Outcome::Run(Cmd::Settings { label: "Settings".into(), uri: "ms-settings:".into() });
            }
            let hits = find_pages(&words, full);
            match hits.as_slice() {
                [] => Outcome::Choose(format!("I couldn't find “{}” in Settings. Open Settings itself?", words.join(" ")), vec![Cmd::Settings { label: "Settings".into(), uri: "ms-settings:".into() }]),
                [(a, i), rest @ ..] if rest.first().is_none_or(|(b, _)| b < a) => Outcome::Run(page_cmd(*i)),
                many => {
                    let top = many[0].0;
                    Outcome::Choose("Which settings page?".into(), many.iter().filter(|(s, _)| *s == top).take(5).map(|(_, i)| page_cmd(*i)).collect())
                }
            }
        }
        Want::MinimizeAll => {
            let list: Vec<isize> = app_windows().into_iter().filter(|w| !w.minimized && !w.remote).map(|w| w.hwnd).collect();
            if list.is_empty() {
                return Outcome::Say("Every window is already minimized.".into());
            }
            Outcome::Run(Cmd::Win { op: WinOp::Minimize, hwnds: list, label: "every window".into() })
        }
        Want::RestoreAll => {
            let list: Vec<isize> = app_windows().into_iter().filter(|w| w.minimized && !w.remote).map(|w| w.hwnd).collect();
            if list.is_empty() {
                return Outcome::Say("No windows are minimized.".into());
            }
            Outcome::Run(Cmd::Win { op: WinOp::Restore, hwnds: list, label: "every minimized window".into() })
        }
        Want::Kill(words) => {
            if words.iter().any(|w| is_remote(w)) {
                return Outcome::Say("I don't touch remote desktops.".into());
            }
            let list = app_windows();
            let hits = find_windows(&words, &list);
            let mut exes: Vec<(String, String)> = Vec::new();
            for w in &hits {
                if !exes.iter().any(|e| e.0.eq_ignore_ascii_case(&w.exe)) {
                    exes.push((w.exe.clone(), w.app.clone()));
                }
            }
            // no window: a background program, by its exe name ("kill node")
            if exes.is_empty() {
                let want = words.join(" ");
                let mut seen: Vec<String> = Vec::new();
                for (_, exe) in crate::hush::processes() {
                    let stem = exe.to_lowercase().trim_end_matches(".exe").to_string();
                    if (stem == want || stem == want.replace(' ', "")) && !seen.contains(&exe.to_lowercase()) {
                        seen.push(exe.to_lowercase());
                        exes.push((exe.clone(), exe.trim_end_matches(".exe").to_string()));
                    }
                }
            }
            if let Some(e) = exes.iter().find(|e| !killable(&e.0)) {
                return Outcome::Say(format!("I won't force-close {}: Windows or I need it.", e.1));
            }
            match exes.as_slice() {
                [] => Outcome::Say(format!("Nothing called “{}” is running.", words.join(" "))),
                [(exe, app)] => Outcome::Confirm(Cmd::Kill { exe: exe.clone(), label: app.clone() }),
                many => Outcome::Choose("Force-close which one?".into(), many.iter().map(|(exe, app)| Cmd::Kill { exe: exe.clone(), label: app.clone() }).collect()),
            }
        }
        Want::Win { op, words, all } => {
            if words.iter().any(|w| is_remote(w)) {
                return Outcome::Say("I don't touch remote desktops.".into());
            }
            let list = app_windows();
            let front = words.is_empty();
            let hits: Vec<AppWin> = if front {
                // "close this window": the one in front (the first in z-order that isn't minimized)
                let fg = win::foreground_hwnd();
                list.iter().find(|w| w.hwnd == fg).or_else(|| list.iter().find(|w| !w.minimized)).cloned().into_iter().collect()
            } else {
                find_windows(&words, &list)
            };
            if hits.iter().any(|w| w.remote) {
                return Outcome::Say("That's a remote desktop's window, and I don't touch those.".into());
            }
            if hits.is_empty() {
                if front {
                    return Outcome::Say("There's no window in front.".into());
                }
                let mut open: Vec<String> = Vec::new();
                for w in list.iter().filter(|w| !w.remote) {
                    if !open.contains(&w.app) {
                        open.push(w.app.clone());
                    }
                }
                return Outcome::Say(format!("Nothing called “{}” is open.{}", words.join(" "), if open.is_empty() { String::new() } else { format!(" Open now: {}.", open.join(", ")) }));
            }
            let apps: Vec<String> = hits.iter().fold(Vec::new(), |mut v, w| {
                if !v.contains(&w.app) {
                    v.push(w.app.clone());
                }
                v
            });
            // two different apps fit ("code": VS Code, and a title with "code" in it): which?
            if apps.len() > 1 {
                return Outcome::Choose(format!("{} which one?", op_verb(op)), hits.iter().take(6).map(|w| Cmd::Win { op, hwnds: vec![w.hwnd], label: win_label(w) }).collect());
            }
            let app = apps[0].clone();
            match op {
                // every window of the app, unless you said which
                WinOp::Minimize => {
                    let open: Vec<isize> = hits.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
                    if open.is_empty() {
                        return Outcome::Say(format!("{app} is already minimized."));
                    }
                    Outcome::Run(Cmd::Win { op, hwnds: open, label: app })
                }
                WinOp::Restore => {
                    let mins: Vec<isize> = hits.iter().filter(|w| w.minimized).map(|w| w.hwnd).collect();
                    Outcome::Run(Cmd::Win { op, hwnds: if mins.is_empty() { vec![hits[0].hwnd] } else { mins }, label: app })
                }
                WinOp::Close if hits.len() > 1 && !all => {
                    let mut opts: Vec<Cmd> = hits.iter().take(5).map(|w| Cmd::Win { op, hwnds: vec![w.hwnd], label: win_label(w) }).collect();
                    opts.push(Cmd::Win { op, hwnds: hits.iter().map(|w| w.hwnd).collect(), label: format!("all {} {app} windows", hits.len()) });
                    Outcome::Choose(format!("{app} has {} windows. Close which?", hits.len()), opts)
                }
                WinOp::Close => Outcome::Confirm(Cmd::Win { op, hwnds: hits.iter().map(|w| w.hwnd).collect(), label: if hits.len() > 1 { format!("all {} {app} windows", hits.len()) } else { app } }),
                // the front-most one
                _ => wrap(Cmd::Win { op, hwnds: vec![hits[0].hwnd], label: app }),
            }
        }
    }
}

/// The open windows some words name, front-most first.
pub(super) fn called(name: &str) -> Vec<AppWin> {
    let words: Vec<String> = norm(name).split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
    if words.is_empty() { Vec::new() } else { find_windows(&words, &app_windows()) }
}

/// A window over to screen `n`, counted left to right from 1, as big as it was. False: it isn't there now.
pub(super) fn to_screen(h: isize, n: usize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{IsZoomed, ShowWindow, SW_MAXIMIZE};
    let mut mons = win::monitors();
    mons.sort_by_key(|m| (m.bounds.x, m.bounds.y));
    let Some(to) = n.checked_sub(1).filter(|i| *i < mons.len()) else { return false };
    if remote_win(h) {
        return false;
    }
    if monitor_of(h, &mons) == to {
        return true;
    }
    let max = unsafe { IsZoomed(hwnd(h)).as_bool() };
    let Some(r) = window_rect(h) else { return false };
    let b = &mons[to].work;
    let (w, t) = (r.w.min(b.w), r.h.min(b.h));
    put(h, win::Rect { x: b.x + (b.w - w) / 2, y: b.y + (b.h - t) / 2, w, h: t });
    if max {
        unsafe { let _ = ShowWindow(hwnd(h), SW_MAXIMIZE); }
    }
    monitor_of(h, &mons) == to
}

/// One of an app's windows: "the other edge", "the chrome with my resume", "the one called notes".
pub(super) fn one_window(op: WinOp, app: &str, which: &str) -> Outcome {
    let list = app_windows();
    let words: Vec<String> = norm(app).split(' ').filter(|w| !w.is_empty() && !["the", "my", "app", "window", "windows", "one"].contains(w)).map(String::from).collect();
    if words.iter().any(|w| is_remote(w)) {
        return Outcome::Say("I don't touch remote desktops.".into());
    }
    let hits: Vec<AppWin> = if words.is_empty() { list.clone() } else { find_windows(&words, &list) }.into_iter().filter(|w| !w.remote).collect();
    if hits.is_empty() {
        return Outcome::Say(format!("Nothing called “{app}” is open."));
    }
    let w = norm(which);
    let front = win::foreground_hwnd();
    let picks: Vec<AppWin> = if ["other", "another", "second", "different", "next", "previous", "last"].iter().any(|o| w.split(' ').any(|x| x == *o)) {
        // not the one you're in, or were in last
        let this = hits.iter().position(|h| h.hwnd == front).unwrap_or(0);
        hits.iter().enumerate().filter(|(i, _)| *i != this).map(|(_, h)| h.clone()).collect()
    } else {
        // the words in its title: most of them right is enough ("my resume" → "Resume_final.pdf")
        let want: Vec<&str> = w.split(' ').filter(|x| x.len() > 1 && !["the", "my", "with", "in", "on", "it", "that", "is", "has", "says", "called", "one", "open", "opened", "about", "page", "tab", "file", "website", "site"].contains(x)).collect();
        let score = |h: &AppWin| {
            let t = h.title.to_lowercase();
            want.iter().filter(|x| t.contains(**x)).count()
        };
        let best = hits.iter().map(score).max().unwrap_or(0);
        if best == 0 && !want.is_empty() {
            // a tab that isn't the one showing
            let tabs: Vec<(isize, String)> = hits.iter().filter(|h| ["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe", "opera.exe", "vivaldi.exe"].contains(&h.exe.to_lowercase().as_str())).map(|h| (h.hwnd, h.title.clone())).collect();
            if op == WinOp::Focus && !tabs.is_empty() {
                if let Ok((h, name)) = super::doer::ui::pick_tab(&tabs, &want.join(" ")) {
                    focus(h);
                    return Outcome::Say(format!("Here's {}.", name.chars().take(60).collect::<String>()));
                }
            }
            return Outcome::Say(format!("There's no {}window with “{which}” in it.", if app.is_empty() { String::new() } else { format!("{app} ") }));
        }
        hits.iter().filter(|h| score(h) == best).cloned().collect()
    };
    match picks.as_slice() {
        [] => Outcome::Say(format!("There's only one {} window open.", hits[0].app)),
        [w] => Outcome::Run(Cmd::Win { op, hwnds: vec![w.hwnd], label: win_label(w) }),
        many => Outcome::Choose(format!("{} which one?", op_verb(op)), many.iter().take(5).map(|w| Cmd::Win { op, hwnds: vec![w.hwnd], label: win_label(w) }).collect()),
    }
}
/// "Switch to Edge" while an Edge window is in front: another one of its windows. None: no such case.
pub(super) fn another_window(app: &str) -> Option<Outcome> {
    let words: Vec<String> = norm(app).split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
    let hits = find_windows(&words, &app_windows());
    let front = win::foreground_hwnd();
    (hits.len() > 1 && hits.iter().all(|h| !h.remote && h.app == hits[0].app) && hits.iter().any(|h| h.hwnd == front)).then(|| one_window(WinOp::Focus, app, "other"))
}

fn win_label(w: &AppWin) -> String {
    let t: String = w.title.chars().take(40).collect();
    if t.is_empty() || t == w.app { w.app.clone() } else if t.to_lowercase().contains(&w.app.to_lowercase()) { t } else { format!("{}: {t}", w.app) }
}

fn op_verb(op: WinOp) -> &'static str {
    match op {
        WinOp::Minimize => "Minimize",
        WinOp::Maximize => "Maximize",
        WinOp::Restore => "Restore",
        WinOp::Close => "Close",
        WinOp::Focus => "Bring up",
        WinOp::SnapLeft => "Snap left",
        WinOp::SnapRight => "Snap right",
        WinOp::OtherScreen => "Move to the other screen",
    }
}

/// Run it, or ask first.
fn wrap(c: Cmd) -> Outcome {
    if c.risky() {
        Outcome::Confirm(c)
    } else {
        Outcome::Run(c)
    }
}

fn killable(exe: &str) -> bool {
    let e = exe.to_lowercase();
    let e = e.trim_end_matches(".exe");
    !is_remote(e)
        && !e.starts_with("deskbud")
        && !["csrss", "wininit", "winlogon", "services", "lsass", "smss", "svchost", "dwm", "system", "registry", "fontdrvhost", "sihost", "ctfmon", "llama-server", "whisper-cli", "msmpeng", "securityhealthservice"].contains(&e)
}

// ------------------------------------------------------------------ doing it

impl Cmd {
    /// Asks first: can't be undone, or cuts you off from the PC.
    pub fn risky(&self) -> bool {
        matches!(self, Cmd::Restart | Cmd::Shutdown | Cmd::SignOut | Cmd::Sleep | Cmd::Hibernate | Cmd::EmptyBin | Cmd::Kill { .. }) || matches!(self, Cmd::Win { op: WinOp::Close, .. })
    }

    /// The ✅ / ❌ question.
    pub fn question(&self) -> String {
        match self {
            Cmd::Restart => "Restart the PC? It restarts in 1 minute (send “cancel restart” to stop it). Once it's back I'm offline until someone signs in.".into(),
            Cmd::Shutdown => "Shut the PC down? It shuts down in 1 minute (send “cancel shutdown” to stop it). I can't turn it back on.".into(),
            Cmd::SignOut => "Sign out of Windows? Apps close (unsaved work may be lost), and I'm offline until you sign in again.".into(),
            Cmd::Sleep => "Put the PC to sleep? I'm offline until someone wakes it.".into(),
            Cmd::Hibernate => "Hibernate the PC? I'm offline until someone turns it back on.".into(),
            Cmd::EmptyBin => format!("Empty the Recycle Bin{}? That can't be undone.", bin_size().map(|(n, b)| format!(" ({n} items, {})", super::agent::size_words(b))).unwrap_or_default()),
            Cmd::Kill { label, .. } => format!("Force-close {label}? Anything unsaved in it is lost."),
            Cmd::Win { op: WinOp::Close, label, .. } => format!("Close {label}? If something is unsaved, it'll ask on the PC first."),
            c => c.label(),
        }
    }

    /// Its button.
    pub fn label(&self) -> String {
        match self {
            Cmd::DarkMode(d) => format!("Turn {} mode on", if *d { "dark" } else { "light" }),
            Cmd::Radio { bt, on } => format!("Turn {} {}", if *bt { "Bluetooth" } else { "Wi-Fi" }, if *on { "on" } else { "off" }),
            Cmd::Volume(n) => format!("Volume {n}%"),
            Cmd::Mute(m) => (if *m { "Mute the sound" } else { "Unmute the sound" }).into(),
            Cmd::ScreenOff => "Turn the screen off".into(),
            Cmd::Sleep => "Sleep".into(),
            Cmd::Hibernate => "Hibernate".into(),
            Cmd::Restart => "Restart".into(),
            Cmd::Shutdown => "Shut down".into(),
            Cmd::SignOut => "Sign out".into(),
            Cmd::CancelShutdown => "Cancel the restart / shut-down".into(),
            Cmd::EmptyBin => "Empty the Recycle Bin".into(),
            Cmd::Win { op, label, .. } => format!("{} {label}", op_verb(*op)),
            Cmd::Places { label, .. } => format!("Put {label} back"),
            Cmd::Kill { label, .. } => format!("Force-close {label}"),
            Cmd::Settings { label, uri } => if uri.starts_with("ms-settings:") && label != "Settings" { format!("{label} settings") } else { label.clone() },
            Cmd::Folder { label, .. } => format!("Open {label}"),
            Cmd::Info(_) => "Look".into(),
            Cmd::PutBack { label, .. } => format!("Put {label} back"),
            Cmd::Undo => "Undo".into(),
        }
    }

    /// Do it; what to tell you.
    pub fn run(&self) -> String {
        log(&format!("control: {self:?}"));
        let out = self.exec();
        log(&format!("control → {out}"));
        out
    }

    fn exec(&self) -> String {
        match self {
            Cmd::Undo => match { let last = UNDO.lock().unwrap().take(); last } {
                Some((at, c, what)) if at.elapsed() < Duration::from_secs(30 * 60) => {
                    let r = c.exec();
                    UNDO.lock().unwrap().take(); // undoing the undo isn't a thing
                    format!("↩️ Undid {what}. {r}")
                }
                _ => "There's nothing for me to undo.".into(),
            },
            Cmd::DarkMode(dark) => {
                let before = dark_mode();
                match set_dark_mode(*dark) {
                    Ok(()) => {
                        if let Some(b) = before {
                            remember_undo(Cmd::DarkMode(b), if *dark { "dark mode" } else { "light mode" });
                        }
                        format!("{} {} mode is on.", if *dark { "🌙" } else { "☀️" }, if *dark { "Dark" } else { "Light" })
                    }
                    Err(e) => format!("Couldn't change it: {e}"),
                }
            }
            Cmd::Radio { bt, on } => {
                let before = radio_state(*bt);
                match set_radio(*bt, *on) {
                    Ok(()) => {
                        if let (Some(b), true) = (before, *bt) {
                            if b != *on {
                                remember_undo(Cmd::Radio { bt: true, on: b }, "the Bluetooth change");
                            }
                        }
                        format!("{} {} is {}.", if *bt { "🔵" } else { "📶" }, if *bt { "Bluetooth" } else { "Wi-Fi" }, if *on { "on" } else { "off" })
                    }
                    Err(e) => format!("Couldn't switch {}: {e}", if *bt { "Bluetooth" } else { "Wi-Fi" }),
                }
            }
            Cmd::Volume(n) => {
                let before = audio::get().ok();
                match audio::set(*n) {
                    Ok(()) => {
                        if let Some((v, m)) = before {
                            remember_undo(if m { Cmd::Mute(true) } else { Cmd::Volume(v) }, "the volume change");
                        }
                        format!("🔊 Volume {n}%.")
                    }
                    Err(e) => format!("Couldn't set the volume: {e}"),
                }
            }
            Cmd::Mute(m) => {
                let before = audio::get().ok();
                match audio::mute(*m) {
                    Ok(()) => {
                        if let Some((_, was)) = before {
                            if was != *m {
                                remember_undo(Cmd::Mute(was), if *m { "the mute" } else { "the unmute" });
                            }
                        }
                        (if *m { "🔇 Sound muted." } else { "🔊 Sound on." }).into()
                    }
                    Err(e) => format!("Couldn't change it: {e}"),
                }
            }
            Cmd::ScreenOff => {
                use windows::Win32::Foundation::{LPARAM, WPARAM};
                use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, HWND_BROADCAST, SC_MONITORPOWER, WM_SYSCOMMAND};
                unsafe {
                    let _ = PostMessageW(Some(HWND_BROADCAST), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
                }
                "🌑 Screen off. It comes back on with any key or mouse move.".into()
            }
            Cmd::Sleep | Cmd::Hibernate => {
                let hib = matches!(self, Cmd::Hibernate);
                // a moment for this answer to reach your phone first
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(4));
                    unsafe { windows::Win32::System::Power::SetSuspendState(hib, false, false) };
                });
                (if hib { "💤 Hibernating in a few seconds." } else { "💤 Going to sleep in a few seconds." }).into()
            }
            Cmd::Restart => shutdown_exe(&["/r", "/t", "60", "/c", "Deskbud: restart asked from your phone. Run 'shutdown /a' to stop it."], "🔄 Restarting in 1 minute. Send “cancel restart” to stop it."),
            Cmd::Shutdown => shutdown_exe(&["/s", "/t", "60", "/c", "Deskbud: shut-down asked from your phone. Run 'shutdown /a' to stop it."], "⏻ Shutting down in 1 minute. Send “cancel shutdown” to stop it."),
            Cmd::CancelShutdown => shutdown_exe(&["/a"], "✋ Cancelled: it'll stay on."),
            Cmd::SignOut => {
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_secs(4));
                    let _ = shutdown_exe(&["/l"], "");
                });
                "👋 Signing out in a few seconds.".into()
            }
            Cmd::EmptyBin => {
                use windows::Win32::UI::Shell::SHEmptyRecycleBinW;
                let before = bin_size();
                // SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND
                match unsafe { SHEmptyRecycleBinW(None, windows::core::PCWSTR::null(), 0x1 | 0x2 | 0x4) } {
                    Ok(()) => format!("🗑 Recycle Bin emptied{}.", before.map(|(n, b)| format!(" ({n} items, {} freed)", super::agent::size_words(b))).unwrap_or_default()),
                    Err(_) if before.is_some_and(|(n, _)| n == 0) => "The Recycle Bin was already empty.".into(),
                    Err(e) => format!("Couldn't empty it: {}", e.message()),
                }
            }
            Cmd::Win { op, hwnds, label } => windows_op(*op, hwnds, label),
            Cmd::Places { list, label } => {
                let _px = RealPixels::new();
                for (h, p) in list {
                    set_place(*h, p);
                }
                format!("{label} is back where it was.")
            }
            Cmd::Kill { exe, label } => {
                if !killable(exe) {
                    return format!("I won't force-close {label}.");
                }
                let n = kill_exe(exe);
                if n == 0 { format!("{label} wasn't running (or Windows wouldn't let me close it).") } else { format!("💥 Force-closed {label} ({n} process{}).", if n == 1 { "" } else { "es" }) }
            }
            Cmd::Settings { uri, .. } => {
                if win::shell_open(uri) { format!("⚙️ {} is open on the PC.", self.label()) } else { format!("{} didn't open.", self.label()) }
            }
            Cmd::Folder { label, path } => {
                if win::shell_open(path) { format!("📁 {label} is open on the PC.") } else { format!("{label} didn't open.") }
            }
            Cmd::Info(i) => info(*i),
            Cmd::PutBack { list, label } => {
                let mut left = 0;
                for (now, was) in list.iter().rev() {
                    let ok = match was {
                        Some(w) => !w.exists() && std::fs::rename(now, w).is_ok(),
                        None => crate::trash::recycle(&[now.to_string_lossy().to_string()]).is_ok(),
                    };
                    left += usize::from(!ok);
                }
                if left == 0 { format!("{label} is back as it was.") } else { format!("{left} of {} couldn't go back.", list.len()) }
            }
        }
    }
}

// ---- undo

static UNDO: Mutex<Option<(Instant, Cmd, String)>> = Mutex::new(None);

pub(super) fn remember_undo(c: Cmd, what: &str) {
    *UNDO.lock().unwrap() = Some((Instant::now(), c, what.to_string()));
}

// ---- windows

fn hwnd(h: isize) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(h as *mut std::ffi::c_void)
}

fn place(h: isize) -> Option<Place> {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, WINDOWPLACEMENT};
    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(hwnd(h), &mut wp).ok()? };
    let r = wp.rcNormalPosition;
    Some(Place { show: wp.showCmd, rect: (r.left, r.top, r.right, r.bottom) })
}

fn set_place(h: isize, p: &Place) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, SetWindowPlacement, WINDOWPLACEMENT};
    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe {
        if GetWindowPlacement(hwnd(h), &mut wp).is_err() {
            return;
        }
        wp.showCmd = p.show;
        wp.rcNormalPosition = RECT { left: p.rect.0, top: p.rect.1, right: p.rect.2, bottom: p.rect.3 };
        let _ = SetWindowPlacement(hwnd(h), &wp);
    }
}

fn alive(h: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};
    unsafe { IsWindow(Some(hwnd(h))).as_bool() && IsWindowVisible(hwnd(h)).as_bool() }
}

pub(super) fn remote_in_front() -> bool {
    remote_win(win::foreground_hwnd())
}
/// Is this window a remote desktop, its own app or one running in a browser tab?
pub(super) fn remote_win(h: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextW, GetWindowThreadProcessId};
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd(h), Some(&mut pid)) };
    if pid == 0 {
        return false;
    }
    let exe = win::process_name(pid);
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd(h), &mut buf) } as usize;
    is_remote(&exe) || in_tab(&exe, &String::from_utf16_lossy(&buf[..n.min(512)]))
}
fn in_tab(exe: &str, title: &str) -> bool {
    let e = exe.to_lowercase();
    ["chrome", "msedge", "brave", "firefox", "opera", "vivaldi", "arc"].contains(&e.trim_end_matches(".exe")) && win::names_remote_desktop(title)
}

/// Bring a window to the front. win::bring_to_front falls back on a keystroke, which would go to
/// the app in front: never when that's a remote desktop.
pub(super) fn focus(h: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};
    unsafe {
        if IsIconic(hwnd(h)).as_bool() {
            let _ = ShowWindow(hwnd(h), SW_RESTORE);
        }
        // (Windows can say yes and leave it behind: only what's really in front counts)
        if SetForegroundWindow(hwnd(h)).as_bool() && came_up(h) {
            return true;
        }
    }
    for _ in 0..2 {
        if remote_in_front() {
            return false;
        }
        win::push_to_front(h);
        if came_up(h) {
            return true;
        }
    }
    false
}
/// It's in front, or a dialog of its own is, within a moment.
fn came_up(h: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOTOWNER};
    for i in 0..8 {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        let f = win::foreground_hwnd();
        if f == h || f != 0 && unsafe { GetAncestor(hwnd(f), GA_ROOTOWNER) } == hwnd(h) {
            return true;
        }
    }
    false
}

/// The window's visible frame vs its rect (Windows 10/11 windows have invisible resize borders).
fn frame_inset(h: isize) -> (i32, i32, i32, i32) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let (mut r, mut f) = (RECT::default(), RECT::default());
    unsafe {
        if GetWindowRect(hwnd(h), &mut r).is_err() || DwmGetWindowAttribute(hwnd(h), DWMWA_EXTENDED_FRAME_BOUNDS, &mut f as *mut _ as *mut std::ffi::c_void, std::mem::size_of::<RECT>() as u32).is_err() {
            return (0, 0, 0, 0);
        }
    }
    (f.left - r.left, f.top - r.top, r.right - f.right, r.bottom - f.bottom)
}

fn window_rect(h: isize) -> Option<win::Rect> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd(h), &mut r).ok()? };
    Some(r.into())
}

/// The screen a window is mostly on (index into win::monitors()).
fn monitor_of(h: isize, mons: &[win::Monitor]) -> usize {
    let Some(r) = window_rect(h) else { return 0 };
    let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
    mons.iter().position(|m| cx >= m.bounds.x && cx < m.bounds.x + m.bounds.w && cy >= m.bounds.y && cy < m.bounds.y + m.bounds.h).unwrap_or(0)
}

/// Move and size so its visible frame fills `r`.
fn put(h: isize, r: win::Rect) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOZORDER, SW_RESTORE};
    unsafe {
        let _ = ShowWindow(hwnd(h), SW_RESTORE);
        let (l, t, rt, b) = frame_inset(h);
        let _ = SetWindowPos(hwnd(h), None, r.x - l, r.y - t, r.w + l + rt, r.h + t + b, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// Real pixels on this thread while it lives, whatever the process is: every window and screen
/// rect then agrees (at 125% a DPI-unaware caller got scaled rects and snapped to x = -139).
pub(crate) struct RealPixels(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT);
impl RealPixels {
    pub(crate) fn new() -> RealPixels {
        use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        RealPixels(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for RealPixels {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe { windows::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

fn windows_op(op: WinOp, hs: &[isize], label: &str) -> String {
    let _px = RealPixels::new();
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{IsZoomed, PostMessageW, ShowWindow, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WM_CLOSE};
    let hs: Vec<isize> = hs.iter().copied().filter(|h| alive(*h)).collect();
    if hs.is_empty() {
        return format!("{label} isn't open any more.");
    }
    // never a remote desktop, however it got here
    if hs.iter().any(|h| {
        let mut pid = 0u32;
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd(*h), Some(&mut pid)) };
        is_remote(&win::process_name(pid))
    }) {
        return "That's a remote desktop's window, and I don't touch those.".into();
    }
    let before: Vec<(isize, Place)> = hs.iter().filter_map(|h| place(*h).map(|p| (*h, p))).collect();
    let undo_as = |what: &str| remember_undo(Cmd::Places { list: before.clone(), label: label.to_string() }, what);
    match op {
        WinOp::Minimize => {
            for h in &hs {
                unsafe { let _ = ShowWindow(hwnd(*h), SW_MINIMIZE); }
            }
            undo_as("the minimize");
            format!("🗕 Minimized {label}.")
        }
        WinOp::Restore => {
            for h in &hs {
                unsafe { let _ = ShowWindow(hwnd(*h), SW_RESTORE); }
            }
            undo_as("the restore");
            format!("🗗 Restored {label}.")
        }
        WinOp::Maximize => {
            unsafe { let _ = ShowWindow(hwnd(hs[0]), SW_MAXIMIZE); }
            focus(hs[0]);
            undo_as("the maximize");
            format!("🗖 Maximized {label}.")
        }
        WinOp::Focus => {
            if focus(hs[0]) {
                format!("👉 {label} is in front.")
            } else if remote_in_front() {
                "A remote desktop is in front, and I don't touch those, so I left the windows alone.".into()
            } else {
                format!("Windows wouldn't let me bring {label} to the front.")
            }
        }
        WinOp::SnapLeft | WinOp::SnapRight => {
            let mons = win::monitors();
            let Some(m) = mons.get(monitor_of(hs[0], &mons)) else { return "I couldn't find the screen.".into() };
            let half = m.work.w / 2;
            let r = if op == WinOp::SnapLeft { win::Rect { x: m.work.x, y: m.work.y, w: half, h: m.work.h } } else { win::Rect { x: m.work.x + half, y: m.work.y, w: m.work.w - half, h: m.work.h } };
            put(hs[0], r);
            focus(hs[0]);
            undo_as("the snap");
            format!("◧ {label} is on the {} half.", if op == WinOp::SnapLeft { "left" } else { "right" })
        }
        WinOp::OtherScreen => {
            let mons = win::monitors();
            if mons.len() < 2 {
                return "There's only one screen.".into();
            }
            let from = monitor_of(hs[0], &mons);
            let to = (from + 1) % mons.len();
            let (a, b) = (&mons[from].work, &mons[to].work);
            let max = unsafe { IsZoomed(hwnd(hs[0])).as_bool() };
            let Some(r) = window_rect(hs[0]) else { return "I couldn't read where it is.".into() };
            // same place relative to the screen, sized to fit
            let w = r.w.min(b.w);
            let h = r.h.min(b.h);
            let x = b.x + ((r.x - a.x) as f64 / a.w.max(1) as f64 * b.w as f64) as i32;
            let y = b.y + ((r.y - a.y) as f64 / a.h.max(1) as f64 * b.h as f64) as i32;
            put(hs[0], win::Rect { x: x.clamp(b.x, b.x + b.w - w), y: y.clamp(b.y, b.y + b.h - h), w, h });
            if max {
                unsafe { let _ = ShowWindow(hwnd(hs[0]), SW_MAXIMIZE); }
            }
            undo_as("the move");
            format!("🖥 Moved {label} to the {} screen.", if mons[to].primary { "main" } else { "other" })
        }
        WinOp::Close => {
            for h in &hs {
                unsafe {
                    let _ = PostMessageW(Some(hwnd(*h)), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(2500) && hs.iter().any(|h| alive(*h)) {
                std::thread::sleep(Duration::from_millis(150));
            }
            let left = hs.iter().filter(|h| alive(**h)).count();
            match left {
                0 => format!("✖️ Closed {label}."),
                n if n == hs.len() => format!("{label} is still open: it's probably asking whether to save. Send “screenshot” to see."),
                n => format!("Closed {} of {}; {n} still open (probably asking whether to save). Send “screenshot” to see.", hs.len() - n, hs.len()),
            }
        }
    }
}

fn kill_exe(exe: &str) -> usize {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    let mut n = 0;
    for (pid, e) in crate::hush::processes() {
        if !e.eq_ignore_ascii_case(exe) || pid == std::process::id() {
            continue;
        }
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                if TerminateProcess(h, 1).is_ok() {
                    n += 1;
                }
                let _ = CloseHandle(h);
            }
        }
    }
    n
}

/// Windows' own timer for it: it holds even when Deskbud is closed.
pub fn power_in(restart: bool, minutes: u32, words: &str) -> String {
    let (t, what) = ((minutes * 60).to_string(), if restart { "restart" } else { "shutdown" });
    let done = format!("{} in {words}. Say “cancel {what}” to stop it.", if restart { "🔄 Restarting" } else { "⏻ Shutting down" });
    shutdown_exe(&[if restart { "/r" } else { "/s" }, "/t", &t, "/c", "Deskbud: you asked for this. Run 'shutdown /a' to stop it."], &done)
}
fn shutdown_exe(args: &[&str], ok: &str) -> String {
    use std::os::windows::process::CommandExt;
    match std::process::Command::new("shutdown.exe").args(args).creation_flags(0x0800_0000).output() {
        Ok(o) if o.status.success() => ok.into(),
        Ok(o) if args == ["/a"] => {
            let _ = o;
            "There was no restart or shut-down waiting.".into()
        }
        Ok(o) => format!("Windows said no: {}", String::from_utf8_lossy(&o.stderr).trim()),
        Err(e) => format!("Couldn't ask Windows: {e}"),
    }
}

// ---- dark mode

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

pub(super) fn dark_mode() -> Option<bool> {
    let k = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(PERSONALIZE).ok()?;
    let v: u32 = k.get_value("AppsUseLightTheme").ok()?;
    Some(v == 0)
}

fn set_dark_mode(dark: bool) -> Result<(), String> {
    let (k, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(PERSONALIZE).map_err(|e| e.to_string())?;
    let light: u32 = if dark { 0 } else { 1 };
    k.set_value("AppsUseLightTheme", &light).map_err(|e| e.to_string())?;
    k.set_value("SystemUsesLightTheme", &light).map_err(|e| e.to_string())?;
    // tell open apps and the taskbar
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};
    let s: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(s.as_ptr() as isize), SMTO_ABORTIFHUNG, 2000, None);
    }
    Ok(())
}

// ---- radios

fn radio(bt: bool) -> Result<windows::Devices::Radios::Radio, String> {
    use windows::Devices::Radios::{Radio, RadioKind};
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let want = if bt { RadioKind::Bluetooth } else { RadioKind::WiFi };
    let all = Radio::GetRadiosAsync().and_then(|op| op.join()).map_err(|e| e.message().to_string())?;
    for i in 0..all.Size().unwrap_or(0) {
        if let Ok(r) = all.GetAt(i) {
            if r.Kind().is_ok_and(|k| k == want) {
                return Ok(r);
            }
        }
    }
    Err(format!("this PC has no {}", if bt { "Bluetooth" } else { "Wi-Fi" }))
}

pub(super) fn radio_state(bt: bool) -> Option<bool> {
    use windows::Devices::Radios::RadioState;
    radio(bt).ok()?.State().ok().map(|s| s == RadioState::On)
}

fn set_radio(bt: bool, on: bool) -> Result<(), String> {
    use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioState};
    let _ = Radio::RequestAccessAsync().and_then(|op| op.join());
    let r = radio(bt)?;
    let st = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|op| op.join()).map_err(|e| e.message().to_string())?;
    match st {
        RadioAccessStatus::Allowed => Ok(()),
        RadioAccessStatus::DeniedByUser => Err("radio control is turned off in Privacy settings".into()),
        RadioAccessStatus::DeniedBySystem => Err("Windows didn't allow it (airplane mode, or a switch on the laptop?)".into()),
        _ => Err("Windows didn't say why".into()),
    }
}

// ---- volume (the default speakers)

pub(super) mod audio {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    fn endpoint() -> Result<IAudioEndpointVolume, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|_| "no speakers found".to_string())?;
            dev.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())
        }
    }
    /// Is anything coming out of the speakers right now?
    pub fn playing() -> bool {
        use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
        let peak = || -> windows::core::Result<f32> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let m: IAudioMeterInformation = en.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
                m.GetPeakValue()
            }
        };
        peak().is_ok_and(|p| p > 0.003)
    }
    /// (percent, muted)
    pub fn get() -> Result<(u32, bool), String> {
        let v = endpoint()?;
        unsafe { Ok(((v.GetMasterVolumeLevelScalar().map_err(|e| e.to_string())? * 100.0).round() as u32, v.GetMute().map_err(|e| e.to_string())?.as_bool())) }
    }
    pub fn set(pct: u32) -> Result<(), String> {
        let v = endpoint()?;
        unsafe {
            v.SetMasterVolumeLevelScalar(pct.min(100) as f32 / 100.0, std::ptr::null()).map_err(|e| e.to_string())?;
            if pct > 0 {
                let _ = v.SetMute(false, std::ptr::null());
            }
        }
        Ok(())
    }
    pub fn mute(m: bool) -> Result<(), String> {
        let v = endpoint()?;
        unsafe { v.SetMute(m, std::ptr::null()).map_err(|e| e.to_string()) }
    }
}

// ---- recycle bin

/// (items, bytes) in every drive's Recycle Bin.
fn bin_size() -> Option<(i64, u64)> {
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut i = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(windows::core::PCWSTR::null(), &mut i).ok()? };
    Some((i.i64NumItems, i.i64Size.max(0) as u64))
}

// ---- looking

fn info(i: Info) -> String {
    match i {
        Info::Top => top_apps(),
        Info::Disk => disk_line(),
        Info::Ip => ip_line(),
        Info::Uptime => uptime_line(),
        Info::Wifi => wifi_line(),
        Info::Volume => match audio::get() {
            Ok((v, m)) => format!("🔊 Volume is {v}%{}.", if m { " (muted)" } else { "" }),
            Err(e) => format!("Couldn't read the volume: {e}"),
        },
        Info::All => [uptime_line(), ram_line(), disk_line(), wifi_line(), ip_line()].join("\n"),
    }
}

fn ram_line() -> String {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return "🧠 Memory: couldn't read it.".into();
    }
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    format!("🧠 Memory: {:.1} of {:.1} GB in use ({}%).", gb(m.ullTotalPhys - m.ullAvailPhys), gb(m.ullTotalPhys), m.dwMemoryLoad)
}

fn disk_line() -> String {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives};
    let mut out = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let w: Vec<u16> = format!("{root}\0").encode_utf16().collect();
        if unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(windows::core::PCWSTR(w.as_ptr())) } != 3 {
            continue; // fixed disks only
        }
        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(windows::core::PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None) }.is_ok() && total > 0 {
            let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
            out.push(format!("💽 {}: {:.0} GB free of {:.0} GB", &root[..1], gb(free), gb(total)));
        }
    }
    if out.is_empty() { "💽 Couldn't read the disks.".into() } else { out.join("\n") }
}

fn ip_line() -> String {
    // a UDP "connect" sends nothing: it just picks the address the PC would use
    let local = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("8.8.8.8:80").and_then(|_| s.local_addr())).map(|a| a.ip().to_string());
    match local {
        Ok(ip) => format!("🌐 Local IP address: {ip}"),
        Err(_) => "🌐 Not connected to a network.".into(),
    }
}

fn uptime_line() -> String {
    let s = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    let (d, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    let span = if d > 0 { format!("{d} day{} {h} h", if d == 1 { "" } else { "s" }) } else { format!("{h} h {m} min") };
    format!("⏱ On for {span} since the last restart.")
}

fn wifi_line() -> String {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("netsh").args(["wlan", "show", "interfaces"]).creation_flags(0x0800_0000).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let field = |name: &str| {
        text.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim() == name).then(|| v.trim().to_string())
        })
    };
    match (field("SSID"), field("Signal")) {
        (Some(ssid), sig) if !ssid.is_empty() => format!("📶 Wi-Fi: {ssid}{}", sig.map(|s| format!(" ({s} signal)")).unwrap_or_default()),
        _ => match radio_state(false) {
            Some(false) => "📶 Wi-Fi is off.".into(),
            _ => "📶 Not on Wi-Fi (wired, or not connected).".into(),
        },
    }
}

/// The programs using the most memory and CPU right now, by app (Chrome's 30 processes are one).
fn top_apps() -> String {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use std::collections::HashMap;
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let sample = || -> HashMap<u32, (String, u64, u64)> {
        let mut m = HashMap::new();
        for (pid, exe) in crate::hush::processes() {
            unsafe {
                let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { continue };
                let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                let mut pm = PROCESS_MEMORY_COUNTERS { cb, ..Default::default() };
                let mem = if K32GetProcessMemoryInfo(h, &mut pm, cb).as_bool() { pm.WorkingSetSize as u64 } else { 0 };
                let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                let cpu = if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok() { ft(k) + ft(u) } else { 0 };
                let _ = CloseHandle(h);
                m.insert(pid, (exe, mem, cpu));
            }
        }
        m
    };
    let a = sample();
    let t0 = Instant::now();
    std::thread::sleep(Duration::from_millis(1000));
    let b = sample();
    let wall = t0.elapsed().as_nanos() as f64 / 100.0; // FILETIME ticks
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
    let mut apps: HashMap<String, (u64, f64)> = HashMap::new();
    for (pid, (exe, mem, cpu)) in &b {
        let name = exe.trim_end_matches(".exe").to_string();
        if name.is_empty() || name.eq_ignore_ascii_case("system idle process") {
            continue;
        }
        let used = a.get(pid).map(|x| cpu.saturating_sub(x.2)).unwrap_or(0) as f64;
        let e = apps.entry(friendly(&name)).or_default();
        e.0 += mem;
        e.1 += used / wall / cores * 100.0;
    }
    let mut by_mem: Vec<(&String, &(u64, f64))> = apps.iter().collect();
    by_mem.sort_by(|x, y| y.1 .0.cmp(&x.1 .0));
    let mut by_cpu: Vec<(&String, &(u64, f64))> = apps.iter().filter(|x| x.1 .1 >= 1.0).collect();
    by_cpu.sort_by(|x, y| y.1 .1.partial_cmp(&x.1 .1).unwrap_or(std::cmp::Ordering::Equal));
    let mut s = ram_line() + "\nMost memory:";
    for (n, (m, _)) in by_mem.iter().take(6) {
        s += &format!("\n• {n}: {}", mem_words(*m));
    }
    if by_cpu.is_empty() {
        s += "\nCPU: quiet (nothing above 1%).";
    } else {
        s += "\nBusiest CPU:";
        for (n, (_, c)) in by_cpu.iter().take(4) {
            s += &format!("\n• {n}: {c:.0}%");
        }
    }
    s + "\n\nSay “force close <name>” to end one."
}

fn mem_words(b: u64) -> String {
    if b >= 1 << 30 { format!("{:.1} GB", b as f64 / (1u64 << 30) as f64) } else { format!("{} MB", b >> 20) }
}

fn friendly(exe: &str) -> String {
    match exe.to_lowercase().as_str() {
        "msedge" => "Edge".into(),
        "msedgewebview2" => "WebView2 (inside Deskbud, Teams, Outlook…)".into(),
        "chrome" => "Chrome".into(),
        "code" => "VS Code".into(),
        "ms-teams" => "Teams".into(),
        "olk" => "Outlook".into(),
        "llama-server" => "Deskbud's AI".into(),
        "memory compression" => "Windows (memory compression)".into(),
        _ => crate::media::friendly(&format!("{exe}.exe")),
    }
}

/// /pc: what you can say.
pub const HELP: &str = "Things I can do on the PC:\n\
• dark mode on / light mode\n\
• bluetooth on / off · which wifi am I on?\n\
• volume 40 · mute · unmute · what's the volume?\n\
• minimize / maximize / close / restore Chrome · close this window\n\
• switch to Teams · snap VS Code left · move Edge to the other screen\n\
• show desktop · bring my windows back\n\
• what's using my RAM? · force close Chrome\n\
• disk space · IP address · uptime · system info\n\
• bluetooth settings · display settings · Windows Update · control panel\n\
• open Documents · open recycle bin · empty the recycle bin\n\
• screen off · sleep · restart · shut down · sign out · cancel restart\n\
• undo (puts back the last change)\n\
Closing, force-closing, emptying the bin, sleep and restart ask you first.";

#[cfg(test)]
mod tests {
    use super::*;

    fn p(t: &str) -> Option<Want> {
        parse(t)
    }
    fn win(t: &str) -> Option<(WinOp, String)> {
        match parse(t)? {
            Want::Win { op, words, .. } => Some((op, words.join(" "))),
            _ => None,
        }
    }

    #[test]
    fn everything_but() {
        let w = |h, app: &str, exe: &str, remote| AppWin { hwnd: h, pid: 1, exe: exe.into(), app: app.into(), title: String::new(), minimized: false, remote };
        let all = [w(1, "Brave", "brave.exe", false), w(2, "Notepad", "Notepad.exe", false), w(3, "Word", "winword.exe", false), w(4, "Omnissa Horizon Client", "horizon-client.exe", true), w(5, "Notepad", "Notepad.exe", false)];
        let go = |k: &str| pick_others(WinOp::Close, k, &all).map(|(c, n, s)| (match c { Cmd::Win { hwnds, .. } => hwnds, _ => vec![] }, n, s));
        assert_eq!(go("notepad"), Ok((vec![1, 3], "Brave and Word".into(), "Notepad".into())));
        assert_eq!(go("browser"), Ok((vec![2, 3, 5], "Notepad and Word".into(), "Brave".into())));
        assert!(go("photoshop").is_err() && go("notepad photoshop").is_err() && go("").is_err());
        assert!(go("brave notepad word").is_err());
    }
    #[test]
    fn power_and_toggles() {
        assert_eq!(p("restart my pc"), Some(Want::Do(Cmd::Restart)));
        assert_eq!(p("reboot the laptop please"), Some(Want::Do(Cmd::Restart)));
        assert_eq!(p("cancel the restart"), Some(Want::Do(Cmd::CancelShutdown)));
        assert_eq!(p("dont shut down"), Some(Want::Do(Cmd::CancelShutdown)));
        assert_eq!(p("shut down"), Some(Want::Do(Cmd::Shutdown)));
        assert_eq!(p("turn off the pc"), Some(Want::Do(Cmd::Shutdown)));
        assert_eq!(p("turn off the screen"), Some(Want::Do(Cmd::ScreenOff)));
        assert_eq!(p("put the pc to sleep"), Some(Want::Do(Cmd::Sleep)));
        assert_eq!(p("log me out"), Some(Want::Do(Cmd::SignOut)));
        assert_eq!(p("dark mode on"), Some(Want::Do(Cmd::DarkMode(true))));
        assert_eq!(p("switch to light theme"), Some(Want::Do(Cmd::DarkMode(false))));
        assert_eq!(p("turn off dark mode"), Some(Want::Do(Cmd::DarkMode(false))));
        assert_eq!(p("turn on bluetooth"), Some(Want::Do(Cmd::Radio { bt: true, on: true })));
        assert_eq!(p("bluetooth off"), Some(Want::Do(Cmd::Radio { bt: true, on: false })));
        assert!(matches!(p("bluetooth"), Some(Want::Choose(..))));
        assert!(matches!(p("turn off wifi"), Some(Want::Say(_))));
        assert!(matches!(p("turn off wi-fi"), Some(Want::Say(_))));
        assert_eq!(p("which wifi am i on"), Some(Want::Do(Cmd::Info(Info::Wifi))));
        assert_eq!(p("wifi name"), Some(Want::Do(Cmd::Info(Info::Wifi))));
        assert_eq!(p("what's using my RAM"), Some(Want::Do(Cmd::Info(Info::Top))));
        assert_eq!(p("why is my laptop so slow"), Some(Want::Do(Cmd::Info(Info::Top))));
        assert_eq!(p("how much disk space is left"), Some(Want::Do(Cmd::Info(Info::Disk))));
        assert_eq!(p("what's my ip address"), Some(Want::Do(Cmd::Info(Info::Ip))));
        assert_eq!(p("how long has the pc been on"), Some(Want::Do(Cmd::Info(Info::Uptime))));
        assert_eq!(p("wifi"), Some(Want::Do(Cmd::Info(Info::Wifi))));
        assert_eq!(p("volume 40"), Some(Want::Do(Cmd::Volume(40))));
        assert_eq!(p("set the volume to 25%"), Some(Want::Do(Cmd::Volume(25))));
        for t in ["turn the volume up", "volume up", "louder", "make it a bit louder", "turn it up", "raise the volume"] {
            assert_eq!(p(t), Some(Want::Louder(10)), "{t}");
        }
        for t in ["turn the volume down", "volume down a little", "quieter", "turn it down please", "lower the volume", "turn down the music"] {
            assert_eq!(p(t), Some(Want::Louder(-10)), "{t}");
        }
        for t in ["turn down the offer", "write it up", "send the volume up report"] {
            assert!(!matches!(p(t), Some(Want::Louder(_))), "{t}");
        }
        assert_eq!(p("max volume"), Some(Want::Do(Cmd::Volume(100))));
        assert_eq!(p("what's the volume"), Some(Want::Do(Cmd::Info(Info::Volume))));
        assert_eq!(p("mute"), Some(Want::Do(Cmd::Mute(true))));
        assert_eq!(p("unmute the pc"), Some(Want::Do(Cmd::Mute(false))));
        assert_eq!(p("empty the recycle bin"), Some(Want::Do(Cmd::EmptyBin)));
        assert_eq!(p("throw away everything in the recycle bin"), Some(Want::Do(Cmd::EmptyBin)));
        assert_eq!(p("delete whatever's in the trash"), Some(Want::Do(Cmd::EmptyBin)));
        assert_eq!(p("undo"), Some(Want::Do(Cmd::Undo)));
        assert_eq!(p("put it back"), Some(Want::Do(Cmd::Undo)));
    }

    #[test]
    fn windows_words() {
        assert_eq!(win("minimize chrome"), Some((WinOp::Minimize, "chrome".into())));
        assert_eq!(win("close this window"), Some((WinOp::Close, "".into())));
        assert_eq!(win("close notepad"), Some((WinOp::Close, "notepad".into())));
        assert_eq!(win("maximise vs code"), Some((WinOp::Maximize, "vscode".into())));
        assert_eq!(win("switch to teams"), Some((WinOp::Focus, "teams".into())));
        assert_eq!(win("bring up spotify"), Some((WinOp::Focus, "spotify".into())));
        assert_eq!(win("snap vs code to the left"), Some((WinOp::SnapLeft, "vscode".into())));
        assert_eq!(win("put chrome on the right side"), Some((WinOp::SnapRight, "chrome".into())));
        assert_eq!(win("move edge to the other screen"), Some((WinOp::OtherScreen, "edge".into())));
        assert_eq!(p("show desktop"), Some(Want::MinimizeAll));
        assert_eq!(p("minimize everything"), Some(Want::MinimizeAll));
        assert_eq!(p("bring my windows back"), Some(Want::RestoreAll));
        assert_eq!(p("force close chrome"), Some(Want::Kill(vec!["chrome".into()])));
        assert_eq!(p("kill node"), Some(Want::Kill(vec!["node".into()])));
        // not ours
        assert_eq!(p("close the tab"), None);
        assert_eq!(p("close the email to rahul about the invoice and send it later"), None);
        assert_eq!(p("send me the last image i downloaded"), None);
        assert_eq!(p("open chrome"), None);
        assert_eq!(p("show me my recent downloads"), None);
        assert_eq!(p("tell me when the download finishes"), None);
        assert_eq!(p("lock my pc"), None);
    }

    #[test]
    fn settings_and_folders() {
        let page = |t: &str| match plan(t) {
            Some(Outcome::Run(Cmd::Settings { label, .. })) => label,
            o => format!("{o:?}"),
        };
        assert_eq!(page("bluetooth settings"), "Bluetooth & devices");
        assert_eq!(page("open display settings"), "Display");
        assert_eq!(page("open windows update settings"), "Windows Update");
        assert_eq!(page("printer settings"), "Printers & scanners");
        assert_eq!(page("wallpaper settings"), "Background");
        assert_eq!(page("open settings"), "Settings");
        assert_eq!(page("control panel"), "Control Panel");
        assert_eq!(page("sound settings"), "Sound");
        assert!(matches!(p("open documents"), Some(Want::Do(Cmd::Folder { .. }))));
        assert!(matches!(p("open the recycle bin"), Some(Want::Do(Cmd::Folder { .. }))));
        assert_eq!(p("open music"), None); // the music app (agent's open)
        assert!(matches!(p("open music folder"), Some(Want::Do(Cmd::Folder { .. }))));
    }

    #[test]
    fn risky_ones_ask() {
        assert!(matches!(decide(Want::Do(Cmd::Restart), ""), Outcome::Confirm(_)));
        assert!(matches!(decide(Want::Do(Cmd::EmptyBin), ""), Outcome::Confirm(_)));
        assert!(matches!(decide(Want::Do(Cmd::DarkMode(true)), ""), Outcome::Run(_)));
        assert!(matches!(decide(Want::Do(Cmd::Volume(30)), ""), Outcome::Run(_)));
        assert!(!killable("csrss.exe") && !killable("Deskbud.exe") && !killable("vmware-view.exe") && killable("chrome.exe"));
        assert!(matches!(decide(Want::Kill(vec!["horizon".into()]), ""), Outcome::Say(_)));
    }

    #[test]
    fn loose_falls_back_to_pages() {
        assert!(matches!(plan_loose("change the screen timeout"), Outcome::Choose(..)));
        assert!(matches!(plan_loose("make my coffee"), Outcome::Say(_)));
        assert!(matches!(plan_loose("Windows Update"), Outcome::Run(Cmd::Settings { ref label, .. }) if label == "Windows Update"));
    }

    /// Reads only: what's open, info lines, radio states. `cargo test --lib control::tests::look -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn look() {
        for w in app_windows() {
            println!("{:>8} {:<18} {:<20} min={} remote={} {:?}", w.hwnd, w.exe, w.app, w.minimized, w.remote, w.title.chars().take(50).collect::<String>());
        }
        println!("{}", info(Info::All));
        println!("{}", info(Info::Volume));
        println!("bt {:?} wifi {:?} dark {:?} bin {:?}", radio_state(true), radio_state(false), dark_mode(), bin_size());
        let t = Instant::now();
        println!("{}\n({:.1} s)", top_apps(), t.elapsed().as_secs_f32());
        for t in ["minimize chrome", "close notepad", "switch to code", "snap vs code left", "close this window", "force close chrome", "show desktop", "close explorer"] {
            println!("{t:?} → {:?}", plan(t));
        }
    }

    /// Changes things, then puts each back: dark mode, volume, mute, Bluetooth, and a throwaway
    /// window of its own (snap, maximize, minimize, restore, other screen, close).
    /// `cargo test --release --lib control::tests::live -- --ignored --nocapture --test-threads=1`
    #[test]
    #[ignore]
    fn live() {
        assert!(!win::mic_in_use(), "the mic is in use (a call?): not now");
        let say = |what: &str, r: String| println!("{what:<28} {r}");
        let undo = || Cmd::Undo.run();

        // dark mode: flip, check, undo
        let dark0 = dark_mode().unwrap();
        say("dark mode flip", Cmd::DarkMode(!dark0).run());
        assert_eq!(dark_mode(), Some(!dark0));
        std::thread::sleep(Duration::from_millis(1500));
        say("  undo", undo());
        assert_eq!(dark_mode(), Some(dark0));

        // volume and mute
        let (v0, m0) = audio::get().unwrap();
        say("volume 30", plan_run("set the volume to 30"));
        assert_eq!(audio::get().unwrap().0, 30);
        say("  undo", undo());
        assert_eq!(audio::get().unwrap(), (v0, m0));
        say("mute", plan_run("mute"));
        assert!(audio::get().unwrap().1);
        say("  undo", undo());
        assert_eq!(audio::get().unwrap(), (v0, m0));

        // bluetooth
        let bt0 = radio_state(true);
        if let Some(b) = bt0 {
            say("bluetooth flip", Cmd::Radio { bt: true, on: !b }.run());
            std::thread::sleep(Duration::from_millis(1500));
            let now = radio_state(true);
            say("  state now", format!("{now:?} (wanted {:?})", Some(!b)));
            say("  undo", undo());
            std::thread::sleep(Duration::from_millis(1500));
            assert_eq!(now, Some(!b));
            assert_eq!(radio_state(true), Some(b));
        }

        let _px = RealPixels::new(); // measure in the same pixels the ops use
        // a window of our own: a small PowerShell form titled "deskbudtest"
        use std::os::windows::process::CommandExt;
        let child = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", "Add-Type -A System.Windows.Forms; $f = New-Object Windows.Forms.Form; $f.Text = 'deskbudtest'; $f.Width = 500; $f.Height = 350; $f.StartPosition = 'CenterScreen'; [void]$f.ShowDialog()"])
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap();
        struct KillOnDrop(std::process::Child);
        impl Drop for KillOnDrop {
            fn drop(&mut self) {
                let _ = self.0.kill();
            }
        }
        let mut child = KillOnDrop(child);
        let t = Instant::now();
        let w = loop {
            if let Some(w) = app_windows().into_iter().find(|w| w.title == "deskbudtest") {
                break w;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "the test window never showed");
            std::thread::sleep(Duration::from_millis(300));
        };
        let h = w.hwnd;
        let pause = || std::thread::sleep(Duration::from_millis(700));
        let rect = || window_rect(h).unwrap();
        let r0 = rect();
        let mons = win::monitors();
        let m = mons[monitor_of(h, &mons)].work;

        let o = plan("snap deskbudtest left");
        assert!(matches!(&o, Some(Outcome::Run(Cmd::Win { op: WinOp::SnapLeft, hwnds, .. })) if hwnds == &vec![h]), "{o:?}");
        say("snap left", plan_run("snap deskbudtest left"));
        pause();
        let r = rect();
        say("  rect", format!("{r:?} (screen {m:?})"));
        assert!((r.x - m.x).abs() < 16 && (r.w - m.w / 2).abs() < 32 && (r.h - m.h).abs() < 32);
        say("snap right", plan_run("put deskbudtest on the right"));
        pause();
        assert!((rect().x - (m.x + m.w / 2)).abs() < 16);
        say("  undo", undo());
        pause();
        assert!((rect().x - r.x).abs() < 16, "undo should put it back on the left");

        say("maximize", plan_run("maximize deskbudtest"));
        pause();
        assert!(unsafe { windows::Win32::UI::WindowsAndMessaging::IsZoomed(hwnd(h)).as_bool() });
        say("  undo", undo());
        pause();
        assert!(!unsafe { windows::Win32::UI::WindowsAndMessaging::IsZoomed(hwnd(h)).as_bool() });

        say("minimize", plan_run("minimize deskbudtest"));
        pause();
        assert!(unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(hwnd(h)).as_bool() });
        say("restore", plan_run("restore deskbudtest"));
        pause();
        assert!(!unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(hwnd(h)).as_bool() });

        say("switch to", plan_run("switch to deskbudtest"));
        if mons.len() > 1 {
            say("other screen", plan_run("move deskbudtest to the other screen"));
            pause();
            assert_ne!(monitor_of(h, &mons), mons.iter().position(|x| x.work.x == m.x && x.work.y == m.y).unwrap_or(99));
            say("  undo", undo());
            pause();
        }
        let _ = r0;

        // close asks first; here we press yes ourselves
        let o = plan("close deskbudtest");
        assert!(matches!(&o, Some(Outcome::Confirm(Cmd::Win { op: WinOp::Close, .. }))), "{o:?}");
        if let Some(Outcome::Confirm(c)) = o {
            say("close (✅)", c.question() + " → " + &c.run());
        }
        assert!(!alive(h));
        let _ = child.0.wait();
        say("undo with nothing left", undo());
    }

    fn plan_run(t: &str) -> String {
        match plan(t) {
            Some(Outcome::Run(c)) => c.run(),
            o => panic!("{t:?} → {o:?}"),
        }
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("norm", |t| { let _ = norm(t); }),
            ("parse", |t| { let _ = parse(t); }),
            ("alias", |t| { let _ = alias(t); }),
            ("claims", |t| { let _ = claims(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
