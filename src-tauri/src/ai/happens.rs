//! What an automation (auto.rs) waits for: a look at the PC every two seconds, only at what somebody
//! asked for, and whether a moment has just come. Changes count, not states: "when the battery is
//! below 20" is once, as it gets there, and what was so already when he started looking isn't news.
use super::callname::plain;
use super::when::Moment;
use super::{buddycmd, control, filejobs, voice, watch};
use crate::win;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use crate::sync::Mutex;

/// Every moment there is (moments.txt has the words, ml/mind/SPEC.md the same names).
pub const KINDS: &[&str] = &[
    "time", "call_start", "call_end", "meeting", "claude_done", "claude_asks", "ci_fail", "review", "focus_end", "screenshot", "download", "file", "message", "mail", "battery_low", "battery_full", "plugged", "unplugged", "lock", "unlock", "away", "back", "startup", "headphones", "headphones_out", "screen_in",
    "screen_out", "usb", "wifi", "offline", "online", "copy", "quiet", "phrase", "screen", "app_open", "app_close",
];

/// What came: a file, some words, or only that it did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct It {
    /// what happened, for you: "invoice.pdf finished downloading"
    pub what: String,
    /// the message, the link you copied
    pub text: String,
    pub file: Option<PathBuf>,
    pub app: String,
}
impl It {
    pub fn just(what: impl Into<String>) -> It {
        It { what: what.into(), ..Default::default() }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Win {
    pub app: String,
    pub exe: String,
    pub title: String,
    /// what its maker calls it: "Character Map", for charmap.exe
    pub name: String,
}
/// The name a program carries inside itself, looked up once.
fn maker_name(pid: u32) -> String {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    static KNOWN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let Some(path) = super::voicecmd::exe_path(pid) else { return String::new() };
    if let Some(n) = KNOWN.lock().unwrap().get_or_insert_with(HashMap::new).get(&path) {
        return n.clone();
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let read = || unsafe {
        let file = wide(&path);
        let file = windows::core::PCWSTR(file.as_ptr());
        let mut data = vec![0u8; GetFileVersionInfoSizeW(file, None) as usize];
        GetFileVersionInfoW(file, None, data.len() as u32, data.as_mut_ptr() as *mut _).ok()?;
        let ask = |key: &str| {
            let (key, mut p, mut n) = (wide(key), std::ptr::null_mut(), 0u32);
            (VerQueryValueW(data.as_ptr() as *const _, windows::core::PCWSTR(key.as_ptr()), &mut p, &mut n).as_bool() && !p.is_null() && n > 0).then_some((p as *const u16, n as usize))
        };
        // (its languages first: the text is filed under one of them)
        let (l, n) = ask("\\VarFileInfo\\Translation")?;
        let l = std::slice::from_raw_parts(l, n / 2);
        l.chunks_exact(2).find_map(|x| {
            let (t, n) = ask(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", x[0], x[1]))?;
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(t, n));
            Some(s.trim_end_matches('\0').trim().to_string()).filter(|s| !s.is_empty())
        })
    };
    let n = read().unwrap_or_default();
    KNOWN.lock().unwrap().get_or_insert_with(HashMap::new).insert(path, n.clone());
    n
}
#[derive(Debug, Clone, Default)]
pub struct Toast {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub text: String,
}

/// The PC, now. Only what's waited for is looked up; the rest stays as it is here.
#[derive(Default)]
pub struct Now {
    /// ms since 1970
    pub at: u64,
    pub locked: bool,
    pub idle: u64,
    pub mic: bool,
    /// percent, charging
    pub battery: Option<(u32, bool)>,
    pub monitors: usize,
    pub headphones: Option<bool>,
    pub wifi: String,
    pub online: bool,
    pub wins: Vec<Win>,
    pub drives: Vec<String>,
    pub cpu: f32,
    /// folder, and the files in it with their sizes
    pub folders: HashMap<PathBuf, HashMap<String, u64>>,
    pub toasts: Vec<Toast>,
    /// (start, ms since 1970; title)
    pub meetings: Vec<(u64, String)>,
    /// (window, words) → are they there? None: the window isn't
    pub shows: HashMap<(String, String), Option<bool>>,
}

/// What one moment has seen so far.
#[derive(Default)]
pub struct Seen {
    looked: bool,
    armed: bool,
    held: u32,
    num: usize,
    /// how busy it got, percent
    peak: f32,
    cpu: Vec<f32>,
    files: HashSet<String>,
    growing: HashMap<String, (u64, u32)>,
    drives: HashSet<String>,
    done: HashSet<u64>,
}

// ------------------------------------------------------------------ has it come?

const PARTIAL: &[&str] = &["crdownload", "part", "partial", "tmp", "download", "opdownload", "!ut", "aria2"];
const FIVE_MIN: u64 = 5 * 60_000;

fn num(m: &Moment, none: u32) -> u32 {
    m.n.trim().parse().unwrap_or(none)
}
/// "ten minutes" in ms.
fn length(m: &Moment, none: u64) -> u64 {
    buddycmd::secs_in(&m.n).map_or(none, |s| s * 1000)
}

/// The folder a file moment is about.
pub fn folder_of(m: &Moment) -> Option<PathBuf> {
    match m.on.as_str() {
        "download" => Some(win::downloads_dir()),
        "screenshot" => Some(win::screenshots_dir()),
        "file" => filejobs::place_for(&m.folder),
        _ => None,
    }
}

/// "invoice", "pdf", "invoice pdf": is this one of them?
pub fn fits_file(of: &str, p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = plain(&p.file_stem().unwrap_or_default().to_string_lossy());
    plain(of).split(' ').filter(|w| !["", "file", "files", "document", "a", "an", "the", "new"].contains(w)).all(|w| {
        let one = w.strip_suffix('s').filter(|x| x.len() > 2).unwrap_or(w);
        one == ext || w == ext || filejobs::is_kind(one, &ext).unwrap_or_else(|| name.contains(one))
    }) && (!plain(of).split(' ').any(|w| w == "document" || w == "documents") || filejobs::is_kind("document", &ext) == Some(true))
}

/// Is it so right now? None: can't be told, so nothing changes.
fn holds(m: &Moment, n: &Now) -> Option<bool> {
    let calm = |yes: bool, no: bool| if yes { Some(true) } else if no { Some(false) } else { None };
    Some(match m.on.as_str() {
        "call_start" => n.mic,
        "call_end" => !n.mic,
        // (a point or two in between: 20, 21, 20 is one time, not two)
        "battery_low" => {
            let ((p, ac), at) = (n.battery?, num(m, 20));
            return calm(p <= at && !ac, p > at + 1 || ac);
        }
        "battery_full" => {
            let ((p, ac), at) = (n.battery?, num(m, 100).min(99));
            return calm(p >= at && ac, p + 2 < at);
        }
        "plugged" => n.battery?.1,
        "unplugged" => !n.battery?.1,
        "lock" => n.locked,
        "unlock" => !n.locked,
        "away" => n.idle >= length(m, FIVE_MIN) || m.n.is_empty() && n.locked,
        "back" => return calm(!n.locked && n.idle < 15_000, n.locked || n.idle >= FIVE_MIN),
        "headphones" => n.headphones?,
        "headphones_out" => !n.headphones?,
        "wifi" => !n.wifi.is_empty() && plain(&n.wifi).contains(&plain(&m.of)),
        "offline" => !n.online,
        "online" => n.online,
        "app_open" => n.wins.iter().any(|w| is_app(&m.of, w)),
        "app_close" => !n.wins.iter().any(|w| is_app(&m.of, w)),
        "screen" => (*n.shows.get(&(m.app.clone(), m.of.clone()))?)?,
        _ => return None,
    })
}
/// How many looks in a row it has to be so: apps restart, Wi-Fi blinks, a call goes on in another app.
fn steady(on: &str) -> u32 {
    match on {
        "call_end" | "offline" => 3,
        "call_start" | "app_close" | "headphones_out" | "online" => 2,
        _ => 1,
    }
}
/// That app, or a site open in a browser's front tab ("when I open YouTube").
fn is_app(of: &str, w: &Win) -> bool {
    let of = plain(of);
    if voice::is_it(&of, &w.app, &w.exe) {
        return true;
    }
    // (all of its name, but for the maker's and the year: "Visual Studio Code" isn't Visual Studio)
    let core = |t: &str| plain(t).split(' ').filter(|x| !["microsoft", "windows", "adobe", "google", "app", "application", "desktop", "the"].contains(x) && !x.chars().all(|c| c.is_ascii_digit())).collect::<Vec<_>>().join(" ");
    if !core(&of).is_empty() && core(&of) == core(&w.name) {
        return true;
    }
    of.len() > 2 && voice::is_it("", &w.app, &w.exe) && format!(" {} ", plain(&w.title)).contains(&format!(" {of} "))
}

/// One look: what has just come, if anything has.
pub fn look(m: &Moment, s: &mut Seen, n: &Now) -> Vec<It> {
    let first = !std::mem::replace(&mut s.looked, true);
    match m.on.as_str() {
        "download" | "file" | "screenshot" => {
            let Some(d) = folder_of(m) else { return Vec::new() };
            let Some(now) = n.folders.get(&d) else {
                s.looked = !first; // (not there yet, a stick or a server: what's in it when it comes isn't new)
                return Vec::new();
            };
            if first {
                s.files = now.keys().cloned().collect();
                return Vec::new();
            }
            s.files.retain(|f| now.contains_key(f));
            s.growing.retain(|f, _| now.contains_key(f));
            let mut out = Vec::new();
            for (name, size) in now {
                let ext = name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
                if s.files.contains(name) || *size == 0 || PARTIAL.contains(&ext.as_str()) || name.starts_with("~$") || name.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }
                // finished: the same size two looks running, and no partial file of it left
                let still = now.keys().any(|k| k != name && k.starts_with(name.as_str()) && PARTIAL.iter().any(|p| k.to_lowercase().ends_with(p)));
                let g = s.growing.entry(name.clone()).or_insert((*size, 0));
                if g.0 != *size || still {
                    *g = (*size, 0);
                    continue;
                }
                g.1 += 1;
                if g.1 < 2 {
                    continue;
                }
                s.growing.remove(name);
                s.files.insert(name.clone());
                let p = d.join(name);
                if fits_file(&m.of, &p) {
                    let what = match m.on.as_str() {
                        "download" => format!("{name} finished downloading."),
                        "screenshot" => "You took a screenshot.".into(),
                        _ => format!("{name} is in {}.", d.file_name().map_or_else(|| m.folder.clone(), |f| f.to_string_lossy().to_string())),
                    };
                    out.push(It { what, file: Some(p), ..Default::default() });
                }
            }
            out.sort_by(|a, b| a.file.cmp(&b.file));
            return out;
        }
        "usb" => {
            let new: Vec<It> = n.drives.iter().filter(|d| !first && !s.drives.contains(*d)).map(|d| It { what: format!("A drive was plugged in ({}).", d.trim_end_matches('\\')), file: Some(PathBuf::from(d)), ..Default::default() }).collect();
            s.drives = n.drives.iter().cloned().collect();
            return new;
        }
        // (locked or asleep, screens go off by themselves)
        "screen_in" | "screen_out" => {
            if first {
                s.num = n.monitors;
            }
            if n.locked || n.monitors == s.num || n.monitors == 0 {
                s.held = 0;
                return Vec::new();
            }
            s.held += 1;
            if s.held < 2 {
                return Vec::new();
            }
            let more = n.monitors > s.num;
            (s.num, s.held) = (n.monitors, 0);
            return if more == (m.on == "screen_in") { vec![It::just(if more { "A screen was connected." } else { "A screen was disconnected." })] } else { Vec::new() };
        }
        "meeting" => {
            let lead = length(m, FIVE_MIN);
            let mut out = Vec::new();
            for (start, title) in &n.meetings {
                if n.at + lead >= *start && n.at < *start && s.done.insert(*start) && !first {
                    let min = (*start - n.at).div_ceil(60_000);
                    out.push(It::just(format!("{} starts in {min} minute{}.", if title.is_empty() { "Your meeting" } else { title }, if min == 1 { "" } else { "s" })));
                }
            }
            return out;
        }
        // busy for a while, then quiet for half a minute
        "quiet" => {
            s.cpu.push(n.cpu);
            if s.cpu.len() > 15 {
                s.cpu.remove(0);
            }
            let avg = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
            if s.cpu.len() >= 5 {
                s.peak = s.peak.max(avg(&s.cpu[s.cpu.len() - 5..]));
            }
            // (a PC that syncs or scans all day never gets to 15: a third of how busy it was will do)
            if s.peak >= 35.0 && s.cpu.len() == 15 && avg(&s.cpu) < (s.peak / 3.0).max(15.0) {
                s.peak = 0.0;
                return vec![It::just("The PC has gone quiet, so what was running looks finished.")];
            }
            return Vec::new();
        }
        "message" | "mail" => {
            let new = n.toasts.iter().filter(|t| s.done.insert(t.id as u64) && !first && fits_toast(m, t));
            return new.map(|t| It { what: format!("{}: {}", t.title, t.text), text: t.text.clone(), file: None, app: t.app.clone() }).collect();
        }
        _ => {}
    }
    match holds(m, n) {
        Some(false) => {
            s.armed = true;
            s.held = 0;
        }
        Some(true) if s.armed => {
            s.held += 1;
            if s.held >= steady(&m.on) {
                s.armed = false;
                return vec![It::just(happened(m, n))];
            }
        }
        _ => {}
    }
    Vec::new()
}

/// What happened, for "tell me".
fn happened(m: &Moment, n: &Now) -> String {
    let pct = n.battery.map_or(0, |b| b.0);
    match m.on.as_str() {
        "call_start" => "Your call started.".into(),
        "call_end" => "Your call ended.".into(),
        "battery_low" => format!("The battery is down to {pct}%."),
        "battery_full" => if pct >= 99 { "The battery is full.".into() } else { format!("The battery is at {pct}%.") },
        "plugged" => format!("The charger is plugged in ({pct}%)."),
        "unplugged" => format!("The charger was unplugged ({pct}%)."),
        "lock" => "The PC was locked.".into(),
        "unlock" => "The PC was unlocked.".into(),
        "away" => "You've been away.".into(),
        "back" => "Welcome back.".into(),
        "headphones" => "Your headphones are connected.".into(),
        "headphones_out" => "Your headphones were disconnected.".into(),
        "wifi" => format!("You're on {}.", n.wifi),
        "offline" => "The internet dropped.".into(),
        "online" => "The internet is back.".into(),
        "app_open" => cap(&format!("{} opened.", m.of)),
        "app_close" => cap(&format!("{} closed.", m.of)),
        "screen" => format!("{} “{}”.", if m.app.is_empty() { "The window says".into() } else { format!("{} says", m.app) }, m.of),
        _ => describe(m),
    }
}

// ------------------------------------------------------------------ messages and mail (Windows' notifications)

const MAILS: &[&str] = &["outlook", "mail", "gmail", "thunderbird", "em client", "mailbird", "spark", "proton mail", "yahoo mail", "superhuman"];
const CHATS: &[&str] = &["whatsapp", "telegram", "teams", "slack", "discord", "signal", "messenger", "google chat", "instagram", "skype", "phone link", "viber", "line", "wechat", "element", "zoom", "webex", "beeper", "messages"];

fn fits_toast(m: &Moment, t: &Toast) -> bool {
    // (a browser's: the site is in its words)
    let web = ["chrome", "edge", "firefox", "brave", "opera", "vivaldi", "arc"].iter().any(|b| t.app.to_lowercase().contains(b));
    let app = plain(&if web { format!("{} {}", t.app, t.text) } else { t.app.clone() });
    let one_of = |l: &[&str]| l.iter().any(|x| app.contains(x));
    let has = |t: &str, w: &str| format!(" {} ", plain(t)).contains(&format!(" {} ", plain(w)));
    let mail = one_of(MAILS);
    let kind = if !m.app.is_empty() { app.contains(&plain(&m.app)) } else if m.on == "mail" { mail } else { !mail && one_of(CHATS) };
    // from whom; what a mail is about is in its words
    kind && (m.of.is_empty() || has(&t.title, &m.of) || m.on == "mail" && has(&t.text, &m.of))
}

/// What Windows is showing, or why he can't see it.
pub fn toasts() -> Result<Vec<Toast>, String> {
    use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus as Access};
    use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
    let go = || -> windows::core::Result<Option<Vec<Toast>>> {
        let l = UserNotificationListener::Current()?;
        if l.GetAccessStatus()? != Access::Allowed && l.RequestAccessAsync()?.join()? != Access::Allowed {
            return Ok(None);
        }
        let mut out = Vec::new();
        for n in l.GetNotificationsAsync(NotificationKinds::Toast)?.join()? {
            let one = || -> windows::core::Result<Toast> {
                let b = n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
                let mut t: Vec<String> = Vec::new();
                for x in b.GetTextElements()? {
                    t.push(x.Text()?.to_string());
                }
                let app = n.AppInfo().and_then(|a| a.DisplayInfo()).and_then(|d| d.DisplayName()).map(|x| x.to_string()).unwrap_or_default();
                Ok(Toast { id: n.Id()?, app, title: t.first().cloned().unwrap_or_default(), text: t.get(1..).unwrap_or_default().join(" ") })
            };
            // (one that can't be read doesn't hide the others; his own aren't messages)
            if let Ok(t) = one() {
                if !t.app.to_lowercase().contains("deskbud") {
                    out.push(t);
                }
            }
        }
        Ok(Some(out))
    };
    match go() {
        Ok(Some(v)) => Ok(v),
        Ok(None) => Err("Windows isn't letting me see notifications, and that's how I notice messages. Switch it on in Settings → Privacy & security → Notifications, then ask me again.".into()),
        Err(e) => Err(format!("I can't see this PC's notifications ({}).", e.message())),
    }
}

// ------------------------------------------------------------------ looking

/// The Wi-Fi's name (Windows' own list of networks, so it needs no location permission), and whether
/// there's internet.
pub fn network() -> (String, bool) {
    use windows::Networking::Connectivity::{NetworkConnectivityLevel as Level, NetworkInformation};
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return (String::new(), false) };
    let wifi = p.IsWlanConnectionProfile().unwrap_or(false);
    let name = if wifi { p.ProfileName().map(|n| n.to_string()).unwrap_or_default() } else { String::new() };
    (name, p.GetNetworkConnectivityLevel().is_ok_and(|l| l == Level::InternetAccess))
}
fn drives() -> Vec<String> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask >> i & 1 == 1)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .filter(|d| {
            let w: Vec<u16> = d.encode_utf16().chain([0]).collect();
            [2, 3].contains(&unsafe { GetDriveTypeW(windows::core::PCWSTR(w.as_ptr())) }) // a stick, or an outside disk
        })
        .collect()
}
fn files_in(d: &Path) -> Option<HashMap<String, u64>> {
    Some(std::fs::read_dir(d).ok()?.flatten().filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).map(|m| (e.file_name().to_string_lossy().to_string(), m.len()))).collect())
}

/// Your meetings, as the calendar (calendar.ts) last told.
static MEETINGS: Mutex<Option<Vec<(u64, String)>>> = Mutex::new(None);
pub fn calendar(v: &Value) {
    let has = v["sources"].as_array().is_some_and(|s| !s.is_empty());
    let l = v["events"].as_array().into_iter().flatten().filter(|e| e["allDay"] != true && e["busy"] != false).filter_map(|e| Some((e["start"].as_f64()? as u64, e["title"].as_str().unwrap_or_default().to_string()))).collect();
    *MEETINGS.lock().unwrap() = has.then_some(l);
}

pub struct Eyes {
    cpu: win::CpuSampler,
    ticks: u64,
    /// slow to look at: kept until the next time
    toasts: Vec<Toast>,
    shows: HashMap<(String, String), Option<bool>>,
    net: (String, bool),
    folders: HashMap<String, Option<PathBuf>>,
}
impl Eyes {
    pub fn new() -> Eyes {
        Eyes { cpu: win::CpuSampler::new(), ticks: 0, toasts: Vec::new(), shows: HashMap::new(), net: (String::new(), true), folders: HashMap::new() }
    }
    pub fn see(&mut self, ms: &[&Moment]) -> Now {
        self.ticks += 1;
        let any = |k: &[&str]| ms.iter().any(|m| k.contains(&m.on.as_str()));
        let every = |n: u64| self.ticks % n == 1;
        let mut n = Now { at: buddycmd::unix() * 1000, locked: win::is_locked(), idle: win::your_idle_ms(), ..Default::default() };
        if any(&["call_start", "call_end"]) {
            n.mic = win::mic_in_use();
        }
        if any(&["battery_low", "battery_full", "plugged", "unplugged"]) {
            let (has, pct, ac) = win::battery();
            n.battery = has.then_some((pct as u32, ac));
        }
        if any(&["screen_in", "screen_out"]) {
            n.monitors = win::monitors().len();
        }
        if any(&["headphones", "headphones_out"]) {
            n.headphones = crate::hearing::sample().map(|s| s.headphones);
        }
        if any(&["wifi", "offline", "online"]) {
            if every(2) {
                self.net = network();
            }
            (n.wifi, n.online) = self.net.clone();
        }
        // (locked, windows can't be told apart from gone)
        if any(&["app_open", "app_close"]) {
            n.wins = control::app_windows().into_iter().filter(|w| !w.remote).map(|w| Win { name: maker_name(w.pid), app: w.app, exe: w.exe, title: w.title }).collect();
        }
        if any(&["usb"]) {
            n.drives = drives();
        }
        if any(&["quiet"]) {
            super::index::yield_now(); // (his own indexing would keep it busy)
            n.cpu = self.cpu.sample();
        }
        if any(&["meeting"]) {
            n.meetings = MEETINGS.lock().unwrap().clone().unwrap_or_default();
        }
        if any(&["message", "mail"]) {
            if every(2) {
                self.toasts = toasts().unwrap_or_default();
            }
            n.toasts = self.toasts.clone();
        }
        for m in ms.iter().filter(|m| ["file", "download", "screenshot"].contains(&m.on.as_str())) {
            let look_again = every(150);
            let d = self.folders.entry(format!("{} {}", m.on, m.folder)).or_insert(None);
            if d.is_none() || look_again {
                *d = folder_of(m);
            }
            if let Some(d) = d.clone() {
                // (Windows makes the Screenshots folder with the first one: none yet is an empty one)
                if let Some(f) = files_in(&d).or_else(|| (m.on == "screenshot" && !d.exists()).then(HashMap::new)) {
                    n.folders.insert(d, f);
                }
            }
        }
        let screens: Vec<&&Moment> = ms.iter().filter(|m| m.on == "screen").collect();
        if !screens.is_empty() && every(5) && !n.locked {
            self.shows = screens.iter().map(|m| ((m.app.clone(), m.of.clone()), watch::screen_says(&m.app, &m.of))).collect();
        }
        n.shows = self.shows.clone();
        n
    }
}

/// Why he can't wait for this one here. None: he can.
pub fn blocked(m: &Moment) -> Option<String> {
    let say = |t: &str| Some(t.to_string());
    match m.on.as_str() {
        "battery_low" | "battery_full" | "plugged" | "unplugged" if !win::battery().0 => say("This PC has no battery, so that never comes."),
        "meeting" if MEETINGS.lock().unwrap().is_none() => say("I don't know your meetings yet. Connect your calendar in Settings → Calls and meetings → Meetings, then ask me again."),
        "claude_done" | "claude_asks" if !crate::cc::hooks_installed() => say("I can't tell what Claude Code is doing yet. Connect it in Settings → Developers, then ask me again."),
        "message" | "mail" => toasts().err(),
        "file" => match folder_of(m) {
            Some(_) => None,
            None => Some(format!("I can't find a folder called “{}”.", m.folder)),
        },
        "copy" if ["picture", "image", "photo", "screenshot", "file", "files", "video"].contains(&plain(&m.of).as_str()) => say("I only notice words and links you copy, not pictures or files."),
        "wifi" if m.of.is_empty() => say("Which Wi-Fi? Say its name."),
        k if !KINDS.contains(&k) => say("I can't tell when that happens."),
        _ => None,
    }
}

// ------------------------------------------------------------------ in words

/// "When a PDF finishes downloading", for the card and the list.
pub fn describe(m: &Moment) -> String {
    let of = m.of.trim();
    let some = |t: &str, none: &str| if t.is_empty() { none.to_string() } else { t.to_string() };
    let a = |w: &str| {
        let caps = ["pdf", "csv", "png", "jpg", "zip", "mp4", "mp3"].contains(&w) && w != "zip";
        format!("{} {}", if w.starts_with(['a', 'e', 'i', 'o']) { "an" } else { "a" }, if caps { w.to_uppercase() } else { w.to_string() })
    };
    let t = match m.on.as_str() {
        "time" => return cap(&you(&m.at)),
        "call_start" => "you join a call".into(),
        "call_end" => "your call ends".into(),
        "meeting" => return format!("{} before each meeting", cap(&some(&m.n, "five minutes"))),
        "claude_done" => "Claude finishes a task".into(),
        "claude_asks" => "Claude needs you".into(),
        "ci_fail" => "checks fail on GitHub".into(),
        "review" => "someone asks for your review".into(),
        "focus_end" => "your focus round ends".into(),
        "screenshot" => "you take a screenshot".into(),
        "download" => if of.is_empty() { "a download finishes".into() } else { format!("{} finishes downloading", a(of)) },
        "file" => format!("{} appears in {}", if of.is_empty() { "a new file".into() } else { a(of) }, m.folder),
        "message" | "mail" => {
            let what = if m.on == "mail" { "an email" } else { "a message" };
            let from = if of.is_empty() { String::new() } else { format!(" from {of}") };
            format!("you get {what}{from}{}", if m.app.is_empty() { String::new() } else { format!(" on {}", m.app) })
        }
        "battery_low" => format!("the battery drops to {}%", num(m, 20)),
        "battery_full" => if num(m, 100) >= 99 { "the battery is full".into() } else { format!("the battery reaches {}%", num(m, 100)) },
        "plugged" => "you plug in the charger".into(),
        "unplugged" => "you unplug the charger".into(),
        "lock" => "you lock the PC".into(),
        "unlock" => "you unlock the PC".into(),
        "away" => format!("you're away{}", if m.n.is_empty() { String::new() } else { format!(" for {}", m.n) }),
        "back" => "you're back".into(),
        "startup" => "you sign in to Windows".into(),
        "headphones" => "you connect your headphones".into(),
        "headphones_out" => "you disconnect your headphones".into(),
        "screen_in" => "you connect a screen".into(),
        "screen_out" => "you disconnect a screen".into(),
        "usb" => "you plug in a drive".into(),
        "wifi" => format!("you connect to “{of}”"),
        "offline" => "the internet drops".into(),
        "online" => "the internet is back".into(),
        "copy" => format!("you copy {}", if of.is_empty() { "something".into() } else { a(of) }),
        "quiet" => "the PC is done with what it's running".into(),
        "phrase" => format!("you say “{of}”"),
        "screen" => format!("{} says “{of}”", some(&m.app, "the window")),
        "app_open" => format!("{of} opens"),
        "app_close" => format!("{of} closes"),
        k => k.to_string(),
    };
    let only = if m.only.is_empty() { String::new() } else { format!(", {}", you(&m.only)) };
    format!("When {t}{only}")
}
pub fn cap(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
/// Your words, said back to you: "mute my mic" → "mute your mic".
pub fn you(t: &str) -> String {
    let w: Vec<&str> = t.split(' ').collect();
    let mut out: Vec<String> = Vec::new();
    for (i, x) in w.iter().enumerate() {
        out.push(match x.to_lowercase().trim_end_matches(',') {
            "my" => x.to_lowercase().replacen("my", "your", 1),
            "me" => x.to_lowercase().replacen("me", "you", 1),
            "i" => "you".into(),
            "i'm" | "im" | "i’m" => "you're".into(),
            "i'll" | "i’ll" => "you'll".into(),
            "i've" | "i’ve" => "you've".into(),
            "am" if i > 0 && w[i - 1].eq_ignore_ascii_case("i") => "are".into(),
            _ => x.to_string(),
        });
    }
    out.join(" ")
}

// ------------------------------------------------------------------ copied

/// What was copied is that: "link", "email address", "number", "code", or a word in it.
pub fn is_copied(of: &str, t: &str) -> bool {
    let (of, t) = (plain(of), t.trim());
    let one = !t.contains(char::is_whitespace);
    match of.trim_start_matches("a ").trim_start_matches("some ") {
        "" | "something" | "anything" | "text" | "some text" => true,
        "link" | "links" | "url" | "website" | "web address" | "address of a page" => one && (t.starts_with("http://") || t.starts_with("https://") || t.starts_with("www.")),
        "email" | "email address" | "mail address" => one && t.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.')),
        "number" => t.chars().any(|c| c.is_ascii_digit()) && t.chars().all(|c| c.is_ascii_digit() || " ,.-+()%€$£₹".contains(c)),
        "phone number" => t.chars().filter(char::is_ascii_digit).count() >= 7 && t.chars().all(|c| c.is_ascii_digit() || " -+().".contains(c)),
        "youtube link" | "youtube video" => t.contains("youtu"),
        w => format!(" {} ", plain(t)).contains(&format!(" {w} ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(on: &str) -> Moment {
        Moment { on: on.into(), ..Default::default() }
    }
    fn calm() -> Now {
        Now { online: true, monitors: 1, battery: Some((60, true)), headphones: Some(false), ..Default::default() }
    }
    /// How often it comes over these looks.
    fn times(m: &Moment, looks: Vec<Now>) -> usize {
        let mut s = Seen::default();
        looks.iter().map(|n| look(m, &mut s, n).len()).sum()
    }

    #[test]
    fn once_as_it_changes() {
        let mic = |v: &[u8]| v.iter().map(|x| Now { mic: *x == 1, ..calm() }).collect::<Vec<_>>();
        assert_eq!(times(&m("call_end"), mic(&[1, 1, 0, 0, 0, 0, 0])), 1);
        assert_eq!(times(&m("call_end"), mic(&[0, 0, 0, 0, 0, 0])), 0, "it wasn't on when he began");
        assert_eq!(times(&m("call_end"), mic(&[1, 0, 1, 0, 1, 1])), 0, "it only blinked");
        assert_eq!(times(&m("call_start"), mic(&[0, 1, 1, 1, 0, 0, 1, 1])), 2);
        let bat = |v: &[(u32, bool)]| v.iter().map(|x| Now { battery: Some(*x), ..calm() }).collect::<Vec<_>>();
        let low = Moment { n: "20".into(), ..m("battery_low") };
        assert_eq!(times(&low, bat(&[(23, false), (21, false), (20, false), (21, false), (20, false), (19, false)])), 1);
        assert_eq!(times(&low, bat(&[(15, false), (14, false)])), 0, "it's low already");
        assert_eq!(times(&low, bat(&[(15, false), (16, true), (15, false)])), 1, "unplugged while low");
        assert_eq!(times(&m("battery_full"), bat(&[(90, true), (98, true), (99, true), (100, true)])), 1);
        assert_eq!(times(&m("unplugged"), bat(&[(50, true), (50, false), (50, false), (50, true), (50, false)])), 2);
    }
    #[test]
    fn away_and_back() {
        let idle = |v: &[(u64, bool)]| v.iter().map(|x| Now { idle: x.0 * 60_000, locked: x.1, ..calm() }).collect::<Vec<_>>();
        assert_eq!(times(&Moment { n: "ten minutes".into(), ..m("away") }, idle(&[(0, false), (6, false), (9, true), (10, true), (12, true)])), 1);
        assert_eq!(times(&m("away"), idle(&[(0, false), (0, true), (6, true)])), 1);
        assert_eq!(times(&m("back"), idle(&[(0, false), (3, false), (0, false), (6, false), (1, false), (0, false), (0, false)])), 1);
        assert_eq!(times(&m("lock"), idle(&[(0, false), (0, true), (1, true)])), 1);
    }
    #[test]
    fn files_when_they_are_whole() {
        let d = win::downloads_dir();
        let has = |v: &[(&str, u64)]| Now { folders: [(d.clone(), v.iter().map(|x| (x.0.to_string(), x.1)).collect())].into(), ..calm() };
        let looks = || vec![has(&[("old.pdf", 5)]), has(&[("old.pdf", 5), ("new.pdf", 0), ("new.pdf.crdownload", 3)]), has(&[("old.pdf", 5), ("new.pdf", 9), ("new.pdf.part", 3)]), has(&[("old.pdf", 5), ("new.pdf", 12)]), has(&[("old.pdf", 5), ("new.pdf", 12)]), has(&[("old.pdf", 5), ("new.pdf", 12)]), has(&[("old.pdf", 5), ("new.pdf", 12)])];
        assert_eq!(times(&m("download"), looks()), 1);
        assert_eq!(times(&Moment { of: "pdf".into(), ..m("download") }, looks()), 1);
        assert_eq!(times(&Moment { of: "zip".into(), ..m("download") }, looks()), 0);
        for (of, f, yes) in [("invoice", "Invoice March.pdf", true), ("invoice pdf", "Invoice March.docx", false), ("photo", "IMG_1.JPG", true), ("pdf", "pdf tools.zip", false), ("report", "holiday.pdf", false), ("word document", "a.docx", true), ("csv", "a.csv", true), ("", "a", true), ("payslips", "Payslip-3.pdf", true), ("torrent", "x.torrent", true)] {
            assert_eq!(fits_file(of, Path::new(f)), yes, "{of}: {f}");
        }
    }
    #[test]
    fn screens_drives_apps() {
        let mon = |v: &[(usize, bool)]| v.iter().map(|x| Now { monitors: x.0, locked: x.1, ..calm() }).collect::<Vec<_>>();
        assert_eq!(times(&m("screen_in"), mon(&[(1, false), (2, false), (2, false), (2, false), (1, false), (1, false)])), 1);
        assert_eq!(times(&m("screen_out"), mon(&[(2, false), (1, true), (1, true), (2, false), (2, false)])), 0, "it slept");
        let dr = |v: &[&[&str]]| v.iter().map(|x| Now { drives: x.iter().map(|d| d.to_string()).collect(), ..calm() }).collect::<Vec<_>>();
        assert_eq!(times(&m("usb"), dr(&[&["C:\\"], &["C:\\", "E:\\"], &["C:\\", "E:\\"], &["C:\\"], &["C:\\", "E:\\"]])), 2);
        let w = |v: &[(&str, &str, &str)]| Now { wins: v.iter().map(|x| Win { app: x.0.into(), exe: x.1.into(), title: x.2.into(), name: String::new() }).collect(), ..calm() };
        let of = |on: &str, x: &str| Moment { of: x.into(), ..m(on) };
        assert_eq!(times(&of("app_open", "Spotify"), vec![w(&[]), w(&[("Spotify", "Spotify.exe", "Home")]), w(&[("Spotify", "Spotify.exe", "A song")])]), 1);
        assert_eq!(times(&of("app_open", "youtube"), vec![w(&[("Chrome", "chrome.exe", "Mail")]), w(&[("Chrome", "chrome.exe", "Cats - YouTube")])]), 1);
        assert_eq!(times(&of("app_close", "Zoom"), vec![w(&[("Zoom", "Zoom.exe", "x")]), w(&[]), w(&[("Zoom", "Zoom.exe", "x")]), w(&[]), w(&[]), w(&[])]), 1);
    }
    #[test]
    fn meetings_messages_and_quiet() {
        let at = |t: u64| Now { at: t * 60_000, meetings: vec![(100 * 60_000, "Standup".into())], ..calm() };
        assert_eq!(times(&m("meeting"), vec![at(80), at(94), at(95), at(96), at(101)]), 1);
        assert_eq!(times(&Moment { n: "ten minutes".into(), ..m("meeting") }, vec![at(80), at(90), at(95)]), 1);
        assert_eq!(times(&m("meeting"), vec![at(97), at(98)]), 0, "it was on already");
        let t = |id, app: &str, title: &str, text: &str| Toast { id, app: app.into(), title: title.into(), text: text.into() };
        let n = |v: Vec<Toast>| Now { toasts: v, ..calm() };
        let (a, b, c) = (t(1, "WhatsApp", "Anna", "hi"), t(2, "WhatsApp", "Anna", "are you there?"), t(3, "Google Chrome", "Your bank", "New statement mail.google.com"));
        let looks = || vec![n(vec![a.clone()]), n(vec![a.clone(), b.clone()]), n(vec![b.clone(), c.clone()])];
        assert_eq!(times(&m("message"), looks()), 1);
        assert_eq!(times(&Moment { of: "anna".into(), app: "whatsapp".into(), ..m("message") }, looks()), 1);
        assert_eq!(times(&Moment { of: "ann".into(), ..m("message") }, looks()), 0);
        assert_eq!(times(&m("mail"), looks()), 1);
        assert_eq!(times(&Moment { of: "bank".into(), ..m("mail") }, looks()), 1);
        let cpu = |v: &[(f32, usize)]| v.iter().flat_map(|x| std::iter::repeat_n(x.0, x.1)).map(|c| Now { cpu: c, ..calm() }).collect::<Vec<_>>();
        assert_eq!(times(&m("quiet"), cpu(&[(80.0, 10), (4.0, 40)])), 1);
        assert_eq!(times(&m("quiet"), cpu(&[(4.0, 60)])), 0);
    }
    #[test]
    fn what_was_copied() {
        for (of, t, yes) in [("link", "https://a.com/x", true), ("link", "see https://a.com", false), ("email address", "a@b.co", true), ("number", "1,200.50", true), ("number", "abc", false), ("phone number", "+91 98765 43210", true), ("invoice", "Invoice 12", true), ("", "x", true)] {
            assert_eq!(is_copied(of, t), yes, "{of}: {t}");
        }
    }
    #[test]
    fn in_words() {
        let d = |on: &str, of: &str, n: &str| describe(&Moment { of: of.into(), n: n.into(), folder: "Scans".into(), ..m(on) });
        assert_eq!(d("download", "pdf", ""), "When a PDF finishes downloading");
        assert_eq!(d("file", "", ""), "When a new file appears in Scans");
        assert_eq!(d("battery_low", "", "15"), "When the battery drops to 15%");
        assert_eq!(d("meeting", "", "ten minutes"), "Ten minutes before each meeting");
        assert_eq!(you("tell me when I'm late for my call"), "tell you when you're late for your call");
        for k in KINDS {
            assert!(!describe(&m(k)).ends_with(&format!("When {k}")) || *k == "time", "{k}");
        }
    }
    /// Only the apps' names and how many: never what's in them.
    #[test]
    #[ignore]
    fn notifications_live() {
        match toasts() {
            Ok(v) => println!("{} notifications, from {:?}", v.len(), v.iter().map(|t| &t.app).collect::<HashSet<_>>()),
            Err(e) => println!("no: {e}"),
        }
        let (wifi, online) = network();
        println!("wifi {} online {online}; drives {:?}; headphones {:?}", !wifi.is_empty(), drives(), crate::hearing::sample().map(|s| s.headphones));
    }
    #[test]
    fn odd_input() {
        crate::odd::each("moments", |t| {
            let _ = fits_file(t, Path::new(t));
            let _ = is_copied(t, t);
            let _ = describe(&Moment { of: t.into(), n: t.into(), at: t.into(), ..m("download") });
            let _ = fits_toast(&Moment { of: t.into(), app: t.into(), ..m("mail") }, &Toast { id: 1, app: t.into(), title: t.into(), text: t.into() });
        });
    }
    #[test]
    fn apps_by_their_own_name() {
        let w = |exe: &str, app: &str, name: &str| Win { exe: exe.into(), app: app.into(), title: String::new(), name: name.into() };
        assert!(is_app("character map", &w("charmap.exe", "Charmap", "Character Map")));
        assert!(is_app("visual studio", &w("devenv.exe", "Devenv", "Microsoft Visual Studio 2022")));
        assert!(!is_app("visual studio", &w("code.exe", "VS Code", "Visual Studio Code")));
        assert!(!is_app("windows", &w("charmap.exe", "Charmap", "")));
        // a real program's name comes out of its file (cargo's test exe has none, and that's fine)
        assert_eq!(maker_name(std::process::id()), maker_name(std::process::id()));
        let c = std::process::Command::new("cmd.exe").args(["/c", "ping -n 3 127.0.0.1 >nul"]).spawn();
        if let Ok(mut c) = c {
            assert!(!maker_name(c.id()).is_empty());
            let _ = c.kill();
        }
    }
}
