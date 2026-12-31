//! Things on this PC you ask for in one go: "is Bluetooth on", "mute just the browser", "zip my
//! thesis", "put the dentist on Tuesday at three in my calendar", "read this to me". Each is done
//! the shortest way Windows has for it, not by clicking through menus. People are in people.rs,
//! files in filejobs.rs; what changes something for good asks first.
use super::callname::plain;
use super::orders::Step;
use super::tasks::{self, yes_or_no, Act, Did};
use super::voice::called_off;
use super::{control, doer::ui, filejobs, screen};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
fn enc(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
fn has(p: &str, l: &[&str]) -> bool {
    let p = format!(" {p} ");
    l.iter().any(|w| p.contains(&format!(" {w} ")))
}
fn file_label(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}
fn cap(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// A hidden PowerShell line of ours. What you said only ever goes in as a variable ($env:DB_A),
/// never as part of the line.
fn ps(line: &str, arg: &str, secs: u64) -> Option<String> {
    run("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", line], arg, secs)
}
fn run(exe: &str, args: &[&str], arg: &str, secs: u64) -> Option<String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut c = Command::new(exe).args(args).env("DB_A", arg).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn().ok()?;
    let mut o = c.stdout.take()?;
    let read = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut o, &mut v);
        String::from_utf8_lossy(&v).to_string()
    });
    let t = Instant::now();
    loop {
        match c.try_wait() {
            Ok(Some(s)) => return read.join().ok().filter(|_| s.success()),
            Ok(None) if t.elapsed() > Duration::from_secs(secs) || called_off() => {
                let _ = c.kill();
                return None;
            }
            Ok(None) => pause(60),
            Err(_) => return None,
        }
    }
}
/// The window in front, when he may touch it.
fn front() -> Result<screen::Front, Did> {
    let Some(f) = screen::front() else { return Err(Did::Cant("There's no window in front.".into())) };
    if f.remote {
        return Err(Did::Cant("That's a remote desktop, and I never touch those.".into()));
    }
    if crate::win::foreground_hwnd() != f.hwnd {
        control::focus(f.hwnd);
        pause(300);
    }
    Ok(f)
}
fn keys(k: &str, say: &str) -> Did {
    if let Err(d) = front() {
        return d;
    }
    let r = ui::keys(k);
    if r.starts_with("Pressed") { Did::Done(say.into()) } else { Did::Cant(r) }
}

// ------------------------------------------------------------------ read it to me

/// Windows' own voice. "Stop" ends it.
pub(super) fn speak(text: &str) -> Did {
    use windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    let w: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(v) = CoCreateInstance::<_, ISpVoice>(&SpVoice, None, CLSCTX_ALL) else { return Did::Cant("This PC has no voice to read with.".into()) };
        if v.Speak(windows::core::PCWSTR(w.as_ptr()), (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32, None).is_err() {
            return Did::Cant("I couldn't read it out.".into());
        }
        // (S_FALSE is "not yet", which the wrapper turns into Ok)
        while (windows::core::Interface::vtable(&v).WaitUntilDone)(windows::core::Interface::as_raw(&v), 150).0 == 1 {
            if called_off() {
                let _ = v.Speak(windows::core::PCWSTR::null(), SPF_PURGEBEFORESPEAK.0 as u32, None);
                return Did::Done(String::new());
            }
        }
    }
    Did::Done("That's all of it.".into())
}
/// "Read this to me": what's selected, else what the window shows.
fn read_aloud(s: &Step) -> Did {
    let p = plain(s.slot("what"));
    // one thing on the page ("the reviews"): someone has to look for it
    let all = p.is_empty() || has(&p, &["this", "it", "that", "page", "article", "email", "mail", "text", "document", "everything", "all", "selected", "here", "story", "letter"]);
    if !all {
        return Did::Model;
    }
    let f = match front() {
        Ok(f) => f,
        Err(d) => return d,
    };
    let picked = super::voice::app().map(super::textfx::selected).unwrap_or_default();
    let text = if !picked.trim().is_empty() { picked } else if f.browser() { ui::page_text(f.hwnd, true).unwrap_or_default() } else { ui::main_text(f.hwnd).unwrap_or_default() };
    let text: String = text.chars().take(12_000).collect();
    if text.trim().is_empty() { Did::Cant("I can't get at the text in there. Select it and ask me again.".into()) } else { speak(&text) }
}

// ------------------------------------------------------------------ on or off

fn reg_u32(root: winreg::HKEY, path: &str, name: &str) -> Option<u32> {
    winreg::RegKey::predef(root).open_subkey(path).ok()?.get_value(name).ok()
}
fn key_lit(vk: i32) -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(vk) & 1 != 0 }
}
/// "Is Bluetooth on?": looked up, never changed.
fn is_on(s: &Step) -> Did {
    let p = format!("{} {}", plain(s.slot("what")), plain(&s.said));
    let w = plain(s.slot("what"));
    let say = |n: &str, on: Option<bool>| match on {
        Some(on) => Did::Done(format!("{}, {n} is {}.", if asks_off(&p) != on { "Yes" } else { "No" }, if on { "on" } else { "off" })),
        None => Did::Cant(format!("I can't tell whether {n} is on.")),
    };
    let here = |l: &[&str]| has(&w, l);
    if here(&["bluetooth", "blue tooth"]) {
        say("Bluetooth", control::radio_state(true))
    } else if here(&["wifi", "wi fi", "internet", "online", "connected"]) {
        say("Wi-Fi", control::radio_state(false))
    } else if here(&["dark mode", "dark theme", "dark", "night mode"]) {
        say("dark mode", control::dark_mode())
    } else if here(&["light mode", "light theme"]) {
        say("light mode", control::dark_mode().map(|d| !d))
    } else if here(&["mic", "microphone", "muted", "unmuted", "mute", "hear me"]) && !here(&["sound", "speakers", "pc", "computer", "laptop", "volume"]) {
        match crate::win::mic_muted() {
            Some(m) => Did::Done(if m { "Your mic is muted: nobody hears you." } else { "Your mic is on: they can hear you." }.into()),
            None => Did::Cant("I can't find a microphone.".into()),
        }
    } else if here(&["sound", "speakers", "volume", "audio", "pc", "computer", "laptop"]) {
        Did::Done(control::Cmd::Info(control::Info::Volume).run())
    } else if here(&["airplane", "airplane mode", "aeroplane mode", "flight mode"]) {
        say("airplane mode", reg_u32(winreg::enums::HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState", "").map(|v| v == 1))
    } else if here(&["caps lock", "caps"]) {
        say("caps lock", Some(key_lit(0x14)))
    } else if here(&["num lock", "number lock"]) {
        say("num lock", Some(key_lit(0x90)))
    } else if here(&["notifications", "notification"]) {
        say("notifications", reg_u32(winreg::enums::HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\PushNotifications", "ToastEnabled").map(|v| v == 1).or(Some(true)))
    } else if here(&["plugged", "plugged in", "charging", "charger"]) {
        let (ac, pct, _) = crate::win::battery();
        Did::Done(format!("{}. The battery is at {pct}%.", if ac { "Yes, it's plugged in" } else { "No, it's on battery" }))
    } else if let Some(a) = app_open(&w) {
        Did::Done(format!("Yes, {a} is open."))
    } else if super::agent::resolve_open(&w).is_some_and(|t| !t.1.starts_with("http")) {
        Did::Done(format!("No, {} isn't open.", cap(s.slot("what"))))
    } else {
        Did::Model
    }
}
fn asks_off(p: &str) -> bool {
    has(p, &["off", "disabled", "turned off", "disconnected"])
}
/// "Is the calculator open?", "is Chrome running": known without a model.
pub fn asked_open(o: &str) -> Option<String> {
    let p = plain(o);
    let w = p.strip_prefix("is ")?;
    let w = [" still open", " already open", " open", " still running", " running", " open right now"].iter().find_map(|e| w.strip_suffix(e))?;
    let w = ["the ", "a "].iter().find_map(|x| w.strip_prefix(x)).unwrap_or(w);
    let w = w.strip_suffix(" app").unwrap_or(w);
    if w.is_empty() || w.split(' ').count() > 3 || w.split(' ').any(|x| ["my", "this", "that", "it", "any", "anything", "something", "there", "still", "everything"].contains(&x)) {
        return None;
    }
    match app_open(w) {
        Some(a) => Some(format!("Yes, {a} is open.")),
        None => super::agent::resolve_open(w).filter(|t| !t.1.starts_with("http")).map(|t| format!("No, {} isn't open.", t.0)),
    }
}
fn app_open(w: &str) -> Option<String> {
    let w = w.trim_end_matches(" app").trim();
    (w.len() > 2).then(|| control::app_windows().into_iter().find(|x| plain(&x.app).split(' ').any(|a| a == w) || plain(&x.app) == w || plain(x.exe.trim_end_matches(".exe")) == w)).flatten().map(|x| x.app)
}

/// Windows' switches that have no key or call of their own: their page in Settings, and the switch
/// on it. (page, what the switch is called in English, the name said back)
const SWITCHES: &[(&[&str], &str, &[&str], &str)] = &[
    (&["airplane", "airplane mode", "aeroplane mode", "flight mode", "plane mode"], "ms-settings:network-airplanemode", &["airplane", "flight"], "Airplane mode"),
    (&["night light", "blue light", "nightlight", "blue light filter"], "ms-settings:nightlight", &["night light"], "Night light"),
    (&["do not disturb", "dnd", "quiet mode", "focus", "focus mode", "focus assist"], "ms-settings:notifications", &["do not disturb"], "Do not disturb"),
    (&["notifications", "notification", "pop ups", "popups"], "ms-settings:notifications", &["notifications"], "Notifications"),
    (&["hotspot", "mobile hotspot", "hot spot"], "ms-settings:network-mobilehotspot", &["hotspot"], "Mobile hotspot"),
    (&["location", "location services", "gps"], "ms-settings:privacy-location", &["location"], "Location"),
    (&["energy saver", "battery saver", "power saver", "power saving", "power saving mode", "low power mode"], "ms-settings:batterysaver", &["energy saver", "battery saver"], "Energy saver"),
    (&["color filters", "colour filters", "grayscale", "greyscale"], "ms-settings:easeofaccess-colorfilter", &["filter"], "Colour filters"),
    (&["vpn"], "ms-settings:network-vpn", &["vpn"], "VPN"),
];
fn switch(s: &Step, on: bool) -> Did {
    let w = plain(s.slot("what"));
    let done = |n: &str| Did::Done(format!("{n} is {}.", if on { "on" } else { "off" }));
    if has(&w, &["caps lock", "caps"]) {
        return if key_lit(0x14) == on { done("Caps lock") } else if ui::keys("capslock").starts_with("Pressed") { done("Caps lock") } else { Did::Cant("Caps lock didn't take.".into()) };
    }
    // small programs of Windows' own
    for (names, exe, label) in [(&["magnifier", "magnifying glass"][..], "magnify.exe", "The magnifier"), (&["on screen keyboard", "onscreen keyboard", "screen keyboard", "touch keyboard"][..], "osk.exe", "The on-screen keyboard"), (&["live captions", "captions", "live caption", "subtitles"][..], "livecaptions.exe", "Live captions"), (&["narrator", "screen reader"][..], "narrator.exe", "Narrator")] {
        if has(&w, names) {
            if on {
                return if crate::win::shell_open(exe) { done(label) } else { Did::Cant(format!("{label} didn't start.")) };
            }
            return match run("taskkill.exe", &["/IM", exe], "", 6).or_else(|| run("taskkill.exe", &["/F", "/IM", exe], "", 6)) {
                Some(_) => done(label),
                None => Did::Done(format!("{label} wasn't on.")),
            };
        }
    }
    let Some((_, page, names, label)) = SWITCHES.iter().find(|x| has(&w, x.0)) else {
        // "turn on the thing": his rules may know it
        return Did::Say(format!("turn {} {}", if on { "on" } else { "off" }, s.slot("what")));
    };
    let before: Vec<isize> = control::app_windows().iter().map(|w| w.hwnd).collect();
    if !crate::win::shell_open(page) {
        return Did::Cant("Settings didn't open.".into());
    }
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(8) && !called_off() {
        pause(500);
        let Some(w) = control::app_windows().into_iter().find(|w| !w.remote && ["systemsettings.exe", "applicationframehost.exe"].contains(&w.exe.to_lowercase().as_str())) else { continue };
        if let Some(was) = ui::switch_to(w.hwnd, names, on) {
            // (his errand: the page goes away again, if he opened it)
            if !before.contains(&w.hwnd) {
                pause(400);
                ui::close_window(w.hwnd);
            }
            return if was == on { Did::Done(format!("{label} was {} already.", if on { "on" } else { "off" })) } else { done(label) };
        }
    }
    Did::Opened(format!("Here's the page for {}: the switch is yours to press.", label.to_lowercase()))
}

// ------------------------------------------------------------------ one app's sound

/// "Mute just the browser", "turn Spotify down", "Chrome to thirty percent".
fn app_vol(s: &Step) -> Did {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::{eMultimedia, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    let (want, said) = (plain(s.slot("app")), plain(&s.said));
    let browser = ["browser", "the browser", "internet", "tab", "website", "youtube"].contains(&want.as_str());
    let to = tasks::level(s.slot("n"));
    let mute = if has(&said, &["unmute", "sound back", "sound on", "back on"]) { Some(false) } else if has(&said, &["mute", "silence", "quiet", "shut", "off", "no sound"]) && to.is_none() { Some(true) } else { None };
    let down = has(&said, &["down", "lower", "quieter", "softer", "less", "reduce"]);
    let mut n = None;
    let r = (|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let l = e.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
        for i in 0..l.GetCount()? {
            let c: IAudioSessionControl2 = l.GetSession(i)?.cast()?;
            let pid = c.GetProcessId().unwrap_or(0);
            if pid == 0 {
                continue;
            }
            let exe = crate::win::process_name(pid).to_lowercase();
            let exe = exe.trim_end_matches(".exe");
            let label = super::agent::app_label(pid);
            if crate::win::is_remote_desktop(exe) || !(browser && ["chrome", "msedge", "brave", "firefox", "opera", "vivaldi", "arc"].contains(&exe) || plain(&label).split(' ').any(|w| w == want) || plain(&label) == want || exe == want || want.split(' ').any(|w| w.len() > 3 && exe.contains(w))) {
                continue;
            }
            let v: ISimpleAudioVolume = c.cast()?;
            match (mute, to) {
                (Some(m), _) => v.SetMute(m, std::ptr::null())?,
                (_, Some(t)) => {
                    v.SetMute(false, std::ptr::null())?;
                    v.SetMasterVolume(t as f32 / 100.0, std::ptr::null())?;
                }
                _ => {
                    let was = v.GetMasterVolume()?;
                    v.SetMasterVolume((was + if down { -0.25 } else { 0.25 }).clamp(0.05, 1.0), std::ptr::null())?;
                }
            }
            n = Some((label, (v.GetMasterVolume()? * 100.0).round() as u32));
        }
        windows::core::Result::Ok(())
    })();
    match (r, n) {
        (_, Some((l, v))) => Did::Done(match mute {
            Some(true) => format!("{l} is muted. Everything else still plays."),
            Some(false) => format!("{l} has its sound back."),
            None => format!("{l} is at {v}%."),
        }),
        (Ok(()), None) => Did::Cant(format!("{} isn't making any sound.", cap(s.slot("app")))),
        (Err(e), None) => Did::Cant(format!("I couldn't change its sound: {}", e.message())),
    }
}

// ------------------------------------------------------------------ sticks, programs, zips

fn eject() -> Did {
    let Some(l) = ps("Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=2' | ForEach-Object { $_.DeviceID + ' ' + $_.VolumeName }", "", 10) else { return Did::Cant("I couldn't look for USB sticks.".into()) };
    let d: Vec<(String, String)> = l.lines().map(str::trim).filter(|l| l.len() >= 2).map(|l| (l[..2].to_string(), l[2..].trim().to_string())).collect();
    let out = |id: String| {
        let _ = ps("(New-Object -ComObject Shell.Application).Namespace(17).ParseName($env:DB_A).InvokeVerb('Eject'); Start-Sleep 3", &id, 12);
        if Path::new(&format!("{id}\\")).exists() { Did::Cant("It's still in use. Close what you have open from it, then ask me again.".into()) } else { Did::Done("It's safe to pull out.".into()) }
    };
    match d.as_slice() {
        [] => Did::Cant("I can't see a USB stick.".into()),
        [one] => out(one.0.clone()),
        _ => Did::Choose("Which one?".into(), d.into_iter().take(4).map(|(id, n)| (if n.is_empty() { id.clone() } else { format!("{n} ({id})") }, Box::new(move || out(id)) as Act)).collect()),
    }
}
/// winget's table: the name and id columns of its rows, wherever the language puts the headings.
fn winget_rows(t: &str) -> Vec<(String, String)> {
    let l: Vec<&str> = t.lines().map(|l| l.rsplit('\r').next().unwrap_or(l).trim_end()).collect();
    let Some(i) = l.iter().position(|x| x.len() > 10 && x.chars().all(|c| c == '-')) else { return vec![] };
    l[i + 1..]
        .iter()
        .filter_map(|r| {
            let c: Vec<&str> = r.split("  ").map(str::trim).filter(|x| !x.is_empty()).collect();
            let id = c.get(1)?.split(' ').next()?;
            Some((c[0].to_string(), id.to_string()))
        })
        .collect()
}
fn install(s: &Step) -> Did {
    let app = s.slot("app").to_string();
    if app.is_empty() {
        return Did::Cant("Which app?".into());
    }
    let store = format!("ms-windows-store://search/?query={}", enc(&app));
    let look = || crate::win::shell_open(&store);
    let Some(w) = crate::convert::winget().ok().map(|p| p.to_string_lossy().to_string()) else { return if look() { Did::Opened(format!("Here's {} in the Store.", cap(&app))) } else { Did::Cant("The Store didn't open.".into()) } };
    let rows = winget_rows(&run(&w, &["search", "--name", &app, "--source", "winget", "--accept-source-agreements", "--disable-interactivity"], "", 25).unwrap_or_default());
    let want = plain(&app);
    // the app that's called that, and only a program by a known maker ("VideoLAN.VLC")
    let Some((name, id)) = rows.iter().find(|r| plain(&r.0) == want).or_else(|| rows.iter().find(|r| plain(&r.0).split(' ').any(|x| x == want) || plain(&r.0).starts_with(&want))).filter(|r| r.1.contains('.') || r.1.len() > 8).cloned() else {
        return if look() { Did::Opened(format!("Here's what the Store has for {app}.")) } else { Did::Cant(format!("I can't find an app called {app}.")) };
    };
    yes_or_no(&format!("Install {name} ({id})?"), move || match run(&w, &["install", "--id", &id, "--exact", "--source", "winget", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"], "", 600) {
        Some(_) => Did::Done(format!("{name} is installed.")),
        None => Did::Cant(format!("{name} didn't install. It may need your yes in its own window.")),
    })
}
fn uninstall(s: &Step) -> Did {
    let app = s.slot("app").to_string();
    let list = || if crate::win::shell_open("ms-settings:appsfeatures") { Did::Opened("Here are your apps: pick it there.".into()) } else { Did::Cant("Settings didn't open.".into()) };
    let Some(w) = crate::convert::winget().ok().map(|p| p.to_string_lossy().to_string()).filter(|_| !app.is_empty()) else { return list() };
    let rows = winget_rows(&run(&w, &["list", "--name", &app, "--accept-source-agreements", "--disable-interactivity"], "", 30).unwrap_or_default());
    let go = |(name, id): (String, String)| {
        let w = w.clone();
        yes_or_no(&format!("Uninstall {name}?"), move || {
            let args: Vec<&str> = if id.contains('…') { vec!["uninstall", "--name", &name, "--exact", "--disable-interactivity"] } else { vec!["uninstall", "--id", &id, "--exact", "--disable-interactivity"] };
            if run(&w, &args, "", 300).is_some() { Did::Done(format!("{name} is gone.")) } else { Did::Cant(format!("{name} didn't uninstall. It may be asking something in its own window.")) }
        })
    };
    match rows.len() {
        0 => list(),
        1 => go(rows.into_iter().next().unwrap()),
        _ => Did::Choose("Which one should go?".into(), rows.into_iter().take(4).map(|r| { let (n, w) = (r.0.clone(), w.clone()); (n, Box::new(move || {
            let (name, id) = r;
            yes_or_no(&format!("Uninstall {name} for good?"), move || if run(&w, &["uninstall", "--id", &id, "--exact", "--disable-interactivity"], "", 300).is_some() { Did::Done(format!("{name} is gone.")) } else { Did::Cant(format!("{name} didn't uninstall.")) })
        }) as Act) }).collect()),
    }
}
/// A name that isn't taken: "thesis", "thesis (2)".
fn free(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    (1..).map(|n| dir.join(if n == 1 { format!("{stem}{ext}") } else { format!("{stem} ({n}){ext}") })).find(|p| !p.exists()).unwrap()
}
fn tar() -> String {
    format!(r"{}\System32\tar.exe", std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()))
}
fn made(p: &Path, what: &str) {
    filejobs::note(p);
    control::remember_undo(control::Cmd::PutBack { list: vec![(p.to_path_buf(), None)], label: file_label(p) }, what);
}
fn unzip(s: &Step) -> Did {
    let s = if s.slot("kind").is_empty() || !plain(s.slot("kind")).contains("zip") { let mut s = s.clone(); s.slots.retain(|x| x.0 != "kind"); s.slots.push(("kind".into(), "zip".into())); s } else { s.clone() };
    filejobs::one(&s, "Which one should I unzip?", std::sync::Arc::new(|p: PathBuf| {
        let d = free(p.parent().unwrap_or(Path::new(".")), &p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), "");
        if std::fs::create_dir(&d).is_err() {
            return Did::Cant("I can't write in that folder.".into());
        }
        match run(&tar(), &["-xf", &p.to_string_lossy(), "-C", &d.to_string_lossy()], "", 600) {
            Some(_) => {
                made(&d, "the unzipped folder");
                crate::win::shell_open(&d.to_string_lossy());
                Did::Opened(format!("Unzipped to {}.", file_label(&d)))
            }
            None => {
                let _ = std::fs::remove_dir(&d); // (only when it's empty)
                Did::Cant(format!("{} didn't unzip. It may have a password.", file_label(&p)))
            }
        }
    }))
}
fn zip(s: &Step) -> Did {
    filejobs::one(s, "Which one should I zip?", std::sync::Arc::new(|p: PathBuf| {
        let Some(dir) = p.parent() else { return Did::Cant("I won't zip a whole drive.".into()) };
        let stem = p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let out = match crate::filedo::claim(std::iter::repeat_with(|| free(dir, &stem, ".zip"))) { Ok(o) => o, Err(e) => return Did::Cant(format!("{e}.")) };
        match run(&tar(), &["-a", "-cf", &out.to_string_lossy(), "-C", &dir.to_string_lossy(), "--", &file_label(&p)], "", 600) {
            Some(_) => {
                made(&out, "the zip");
                Did::Done(format!("{} is ready, next to it.", file_label(&out)))
            }
            None => {
                let _ = std::fs::remove_file(&out);
                Did::Cant("It didn't zip.".into())
            }
        }
    }))
}
/// "Get my essay back out of the bin."
fn restore(s: &Step) -> Did {
    let n = plain(s.slot("name"));
    if n.is_empty() || has(&n, &["it", "that", "last thing", "last file", "last one"]) {
        // (what he threw away himself comes back with "undo")
        return Did::Say("undo".into());
    }
    const FIND: &str = "$b=(New-Object -ComObject Shell.Application).Namespace(10); $w=$env:DB_A.Split(' '); $b.Items() | Where-Object { $n=$_.Name.ToLower(); -not ($w | Where-Object { -not $n.Contains($_) }) } | Select-Object -First 5 | ForEach-Object { $_.Path + '|' + $_.Name }";
    let l: Vec<(String, String)> = ps(FIND, &n, 25).unwrap_or_default().lines().filter_map(|l| l.trim().split_once('|').map(|(a, b)| (a.to_string(), b.to_string()))).collect();
    let back = |(p, name): (String, String)| {
        let _ = ps("$b=(New-Object -ComObject Shell.Application).Namespace(10); $b.Items() | Where-Object { $_.Path -eq $env:DB_A } | ForEach-Object { $_.InvokeVerb('undelete') }; Start-Sleep 1", &p, 25);
        if Path::new(&p).exists() { Did::Cant(format!("{name} is still in the bin.")) } else { Did::Done(format!("{name} is back where it was.")) }
    };
    match l.len() {
        0 => Did::Cant(format!("There's nothing called “{}” in the recycle bin.", s.slot("name"))),
        1 => back(l.into_iter().next().unwrap()),
        _ => Did::Choose("Which one do you want back?".into(), l.into_iter().take(5).map(|x| (x.1.clone(), Box::new(move || back(x)) as Act)).collect()),
    }
}
fn names_a_file(s: &Step) -> bool {
    let n = plain(s.slot("name"));
    !n.is_empty() && !["it", "this", "that", "page", "this page"].contains(&n.as_str()) || !s.slot("when").is_empty() || !s.slot("folder").is_empty()
}
/// "Print the invoice": that file. "Print this": what's in front.
pub fn print(s: &Step) -> Did {
    let copies = tasks::number(s.slot("n")).unwrap_or(1).max(1);
    let v = filejobs::picked(s);
    if v.len() > 1 && copies == 1 {
        if v.len() > 20 { return Did::Cant(format!("You've selected {} files, and I print 20 at most in one go.", v.len())) }
        return yes_or_no(&format!("Print {} files ({}…)?", v.len(), v.iter().take(3).map(|p| file_label(p)).collect::<Vec<_>>().join(", ")), move || {
            let ok = v.iter().filter(|p| { let ok = !called_off() && crate::win::shell_verb(&p.to_string_lossy(), "print"); pause(1500); ok }).count();
            if ok == v.len() { Did::Done(format!("{ok} files are on their way to the printer.")) } else { Did::Cant(format!("{ok} of {} went to the printer.", v.len())) }
        });
    }
    if v.is_empty() && !names_a_file(s) {
        return keys("ctrl+p", &match copies {
            1 => "Here's the print window.".to_string(),
            n => format!("Here's the print window. Put {n} in for the copies."),
        });
    }
    filejobs::one(s, "Which one should I print?", std::sync::Arc::new(move |p: PathBuf| {
        if copies > 20 {
            return Did::Cant(format!("{copies} copies is a lot. Open it and print it from there."));
        }
        let ask = if copies == 1 { format!("Print {}?", file_label(&p)) } else { format!("Print {}, {copies} copies?", file_label(&p)) };
        // (its own app prints it, one at a time)
        let print = move |p: &PathBuf| (0..copies).all(|i| { if i > 0 { pause(1500) } !called_off() && crate::win::shell_verb(&p.to_string_lossy(), "print") });
        yes_or_no(&ask, move || if print(&p) { Did::Done(format!("{} is on its way to the printer.", file_label(&p))) } else { Did::Cant("No app here prints that kind of file by itself. Open it and say print.".into()) })
    }))
}
fn wallpaper(s: &Step) -> Did {
    let mut s = s.clone();
    let k = plain(s.slot("kind"));
    if !["photo", "picture", "image", "screenshot", "pic", "photos"].iter().any(|x| k.contains(x)) {
        s.slots.retain(|x| x.0 != "kind");
        s.slots.push(("kind".into(), "photo".into()));
    }
    if !names_a_file(&s) && filejobs::last().is_none() {
        return Did::Cant("Which picture? Say its name, or open it through me first.".into());
    }
    filejobs::one(&s, "Which picture?", std::sync::Arc::new(|p: PathBuf| {
        use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER};
        let mut w: Vec<u16> = p.to_string_lossy().encode_utf16().chain([0]).collect();
        let ok = unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(w.as_mut_ptr() as *mut _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) }.is_ok();
        if ok { Did::Done(format!("{} is your wallpaper now.", file_label(&p))) } else { Did::Cant("Windows didn't take that picture.".into()) }
    }))
}

// ------------------------------------------------------------------ the browser

fn browsers() -> Vec<(isize, String)> {
    control::app_windows().into_iter().filter(|w| !w.remote && screen::Front { exe: w.exe.to_lowercase().trim_end_matches(".exe").into(), ..Default::default() }.browser()).map(|w| (w.hwnd, w.app)).collect()
}
/// "[3] Chrome: “Pasta recipe” (showing)" → the number and the title.
fn tab_names(t: &str) -> Vec<(usize, String)> {
    t.lines().filter_map(|l| { let n = l.strip_prefix('[')?.split(']').next()?.parse().ok()?; Some((n, l.split_once('“')?.1.rsplit_once('”')?.0.to_string())) }).collect()
}
fn score(title: &str, want: &[String]) -> usize {
    let t = plain(title);
    want.iter().filter(|w| t.split(' ').any(|x| x == w.as_str() || w.len() > 3 && (x.starts_with(w.as_str()) || w.starts_with(x) && x.len() > 3))).count()
}
/// "Go back to the tab with the recipe."
fn tab_find(s: &Step) -> Did {
    let ws = browsers();
    if ws.is_empty() {
        return Did::Cant("There's no browser open.".into());
    }
    let all = tab_names(&ui::tabs(&ws));
    let want: Vec<String> = plain(s.slot("q")).split(' ').filter(|w| !["the", "my", "a", "of", "for", "about", "page", "tab", "with", "on", "thing", "site", "website"].contains(w)).map(String::from).collect();
    let best = all.iter().map(|t| score(&t.1, &want)).max().unwrap_or(0);
    let hits: Vec<(usize, String)> = all.into_iter().filter(|t| best > 0 && score(&t.1, &want) == best).collect();
    let show = |n: usize| match ui::pick_tab(&browsers(), &n.to_string()) {
        Ok((h, name)) => {
            control::focus(h);
            Did::Opened(format!("Here's “{}”.", name.chars().take(60).collect::<String>()))
        }
        Err(e) => Did::Cant(e),
    };
    match hits.len() {
        0 => Did::Cant(format!("No open tab looks like “{}”.", s.slot("q"))),
        1 => show(hits[0].0),
        _ => Did::Choose("Which tab?".into(), hits.into_iter().take(5).map(|(_, t)| { let name = t.clone(); (t.chars().take(48).collect(), Box::new(move || {
            let again = tab_names(&ui::tabs(&browsers()));
            again.iter().find(|x| x.1 == name).map_or(Did::Cant("That tab isn't there any more.".into()), |x| show(x.0))
        }) as Act) }).collect()),
    }
}
fn title_of(h: isize) -> String {
    control::app_windows().into_iter().find(|w| w.hwnd == h).map(|w| w.title).unwrap_or_default()
}
fn tabs_others() -> Did {
    let f = match front() {
        Ok(f) => f,
        Err(d) => return d,
    };
    if !f.browser() {
        return Did::Cant("There's no browser in front.".into());
    }
    let n = tab_names(&ui::tabs(&[(f.hwnd, f.app.clone())])).len();
    if n < 2 {
        return Did::Done("This is the only tab.".into());
    }
    yes_or_no(&format!("Close the other {} tabs?", n - 1), move || {
        control::focus(f.hwnd);
        pause(300);
        let keep = title_of(f.hwnd);
        let (mut left, mut tries) = (n, 0);
        while left > 1 && tries < n * 3 && !called_off() {
            tries += 1;
            if crate::win::foreground_hwnd() != f.hwnd {
                return Did::Cant("Another window came to the front, so I stopped.".into());
            }
            if title_of(f.hwnd) == keep {
                ui::press("ctrl+tab");
                pause(260);
                // two tabs with the same title: never the last one that has it
                if title_of(f.hwnd) == keep && left == 2 {
                    break;
                }
                if title_of(f.hwnd) == keep {
                    continue;
                }
            }
            ui::press("ctrl+w");
            pause(320);
            left -= 1;
        }
        Did::Done(if left == 1 { "Closed the others.".into() } else { format!("Closed {}. {} are left.", n - left, left - 1) })
    })
}
fn tab_out() -> Did {
    let f = match front() {
        Ok(f) => f,
        Err(d) => return d,
    };
    let Some(u) = ui::url(f.hwnd).filter(|_| f.browser()).map(|u| if u.contains("://") { u } else { format!("https://{u}") }) else { return Did::Cant("There's no page in front to move.".into()) };
    ui::press("ctrl+w");
    let flag = if f.exe == "firefox" { "-new-window" } else { "--new-window" };
    if crate::win::shell_run(&format!("{}.exe", f.exe), &format!("{flag} \"{}\"", u.replace('"', "%22"))) { Did::Opened("It has a window of its own now.".into()) } else {
        ui::press("ctrl+shift+t");
        Did::Cant("I couldn't open another window.".into())
    }
}
fn browser(s: &Step) -> Did {
    let p = format!("{} {}", plain(s.slot("do")), plain(&s.said));
    let f = match front() {
        Ok(f) => f,
        Err(d) => return d,
    };
    if !f.browser() {
        match browsers().first() {
            Some(b) => {
                control::focus(b.0);
                pause(400);
            }
            None => return Did::Cant("There's no browser open.".into()),
        }
    }
    let ff = screen::front().is_some_and(|f| f.exe == "firefox");
    let (k, say) = if has(&p, &["private", "incognito", "inprivate", "secret"]) {
        (if ff { "ctrl+shift+p" } else { "ctrl+shift+n" }, "Here's a private window.")
    } else if has(&p, &["clear", "delete", "wipe", "erase"]) {
        ("ctrl+shift+delete", "Pick what to clear.")
    } else if has(&p, &["all bookmarks", "my bookmarks", "bookmarks", "favorites", "favourites"]) && !has(&p, &["add", "save", "put"]) {
        (if ff { "ctrl+shift+o" } else { "ctrl+shift+o" }, "Here are your bookmarks.")
    } else if has(&p, &["bookmark", "favourite", "favorite", "favorites", "favourites", "bookmarks"]) {
        ("ctrl+d enter", "Bookmarked.")
    } else if has(&p, &["history"]) {
        ("ctrl+h", "Here's your history.")
    } else if has(&p, &["downloads", "download"]) {
        (if ff { "ctrl+shift+y" } else { "ctrl+j" }, "Here are your downloads.")
    } else if has(&p, &["new window", "window"]) {
        ("ctrl+n", "Here's a new window.")
    } else {
        return Did::Model;
    };
    for k in k.split(' ') {
        if !ui::keys(k).starts_with("Pressed") {
            return Did::Cant("The browser didn't take the key.".into());
        }
        pause(350);
    }
    Did::Done(say.into())
}

// ------------------------------------------------------------------ text

/// "Make this bold": what's selected.
fn format(s: &Step) -> Did {
    // ("make the title red" is about red)
    let p = plain(if s.slot("how").is_empty() { &s.said } else { s.slot("how") });
    let h = |l: &[&str]| has(&p, l);
    let word = screen::front().is_some_and(|f| f.exe == "winword");
    let k = if h(&["bold", "bolder"]) {
        "ctrl+b"
    } else if h(&["italic", "italics", "slanted"]) {
        "ctrl+i"
    } else if h(&["underline", "underlined"]) {
        "ctrl+u"
    } else if h(&["bigger", "larger", "increase", "enlarge"]) {
        "ctrl+shift+."
    } else if h(&["smaller", "decrease", "shrink"]) {
        "ctrl+shift+,"
    } else if h(&["centre", "center", "centred", "centered", "middle"]) {
        if word { "ctrl+e" } else { "ctrl+shift+e" }
    } else if h(&["bullets", "bullet", "bullet list", "bulleted", "bullet points"]) {
        if word { "ctrl+shift+l" } else { "ctrl+shift+8" }
    } else if h(&["numbered", "numbers", "numbered list"]) && !word {
        "ctrl+shift+7"
    } else if h(&["heading", "title", "header", "headline"]) {
        "ctrl+alt+1"
    } else if h(&["justify", "justified"]) {
        if word { "ctrl+j" } else { "ctrl+shift+j" }
    } else if h(&["plain", "normal", "clear"]) {
        if word { "ctrl+space" } else { "ctrl+\\" }
    } else {
        return Did::Model; // a colour or a font: it has to look for the button
    };
    keys(k, "Done.")
}

fn note(s: &Step) -> Did {
    let t = s.slot("text").trim().to_string();
    if t.is_empty() {
        let s = s.clone();
        return Did::Fill("What should I note down?".into(), Box::new(move |a| { let mut s = s; s.slots = vec![("text".into(), a)]; note(&s) }));
    }
    match to_notes(&t) {
        Ok(()) => Did::Done("Noted. It's in your Notes tab.".into()),
        Err(e) => Did::Cant(format!("I couldn't write it down: {e}")),
    }
}
/// On top of the notes in the Notes tab (settings.ts Note: the same store, the same event).
fn to_notes(t: &str) -> Result<(), String> {
    use tauri::Emitter;
    use tauri_plugin_store::StoreExt;
    static ONE: crate::sync::Mutex<()> = crate::sync::Mutex::new(());
    let _one = ONE.lock().unwrap();
    let app = super::voice::app().ok_or("I'm not ready yet")?;
    let store = app.get_store("deskbud.json").map_or_else(|| app.store("deskbud.json"), Ok).map_err(|e| e.to_string())?;
    let notes = with_note(store.get("notes"), t, crate::cc::now_ms());
    store.set("notes", notes.clone());
    store.save().map_err(|e| e.to_string())?;
    let _ = app.emit("notes-changed", notes);
    Ok(())
}
fn with_note(old: Option<serde_json::Value>, t: &str, now: u64) -> serde_json::Value {
    let text: String = if is_address(t) { t.to_string() } else { cap(t) }.chars().take(2000).collect();
    let mut v = vec![serde_json::json!({ "id": format!("n{now:x}"), "text": text, "color": "#fff4a8", "ts": now })];
    if let Some(serde_json::Value::Array(old)) = old { v.extend(old) }
    v.into()
}
/// Starts with a link, a mail address or a file's name: those keep their own spelling.
fn is_address(t: &str) -> bool {
    let w = t.split_whitespace().next().unwrap_or_default().trim_end_matches(|c: char| c.is_ascii_punctuation() && c != '/');
    w.contains("://") || w.contains('@') || w.contains('.') || w.contains('\\')
}

const LANGS: &[(&str, &str)] = &[("french", "fr"), ("german", "de"), ("spanish", "es"), ("italian", "it"), ("portuguese", "pt"), ("dutch", "nl"), ("polish", "pl"), ("russian", "ru"), ("ukrainian", "uk"), ("turkish", "tr"), ("arabic", "ar"), ("hebrew", "iw"), ("hindi", "hi"), ("malayalam", "ml"), ("tamil", "ta"), ("telugu", "te"), ("kannada", "kn"), ("bengali", "bn"), ("marathi", "mr"), ("gujarati", "gu"), ("punjabi", "pa"), ("urdu", "ur"), ("japanese", "ja"), ("korean", "ko"), ("chinese", "zh-CN"), ("mandarin", "zh-CN"), ("cantonese", "yue"), ("vietnamese", "vi"), ("thai", "th"), ("indonesian", "id"), ("malay", "ms"), ("swedish", "sv"), ("norwegian", "no"), ("danish", "da"), ("finnish", "fi"), ("greek", "el"), ("czech", "cs"), ("slovak", "sk"), ("hungarian", "hu"), ("romanian", "ro"), ("bulgarian", "bg"), ("croatian", "hr"), ("serbian", "sr"), ("swahili", "sw"), ("english", "en"), ("latin", "la"), ("irish", "ga"), ("welsh", "cy"), ("persian", "fa"), ("farsi", "fa"), ("filipino", "tl"), ("tagalog", "tl"), ("nepali", "ne"), ("sinhala", "si")];
fn translate(s: &Step) -> Did {
    let l = plain(s.slot("lang"));
    let Some(code) = LANGS.iter().find(|x| has(&l, &[x.0])).map(|x| x.1) else { return Did::Say(format!("search google for how do you say {} in {}", s.slot("text"), s.slot("lang"))) };
    if crate::win::shell_open(&format!("https://translate.google.com/?sl=auto&tl={code}&op=translate&text={}", enc(s.slot("text")))) { Did::Opened(format!("Here it is in {}.", cap(&l))) } else { Did::Cant("The page didn't open.".into()) }
}

// ------------------------------------------------------------------ sums

/// A sum as people say it: "fifteen percent of eighty", "12 times 9", "the square root of 81".
/// ("Fifty into fifty" is times: that's how much of the world says it. The answer shows it as ×.)
pub fn sum(q: &str) -> Option<f64> {
    let p = q.to_lowercase().replace('×', " times ").replace('÷', " divided by ").replace('%', " percent ").replace('+', " plus ").replace(" x ", " times ").replace('*', " times ").replace('/', " divided by ").replace('-', " - ").replace('–', " - ").replace(',', "").replace('^', " power ").replace('(', " ( ").replace(')', " ) ");
    // "12x7", typed without spaces
    let c: Vec<char> = p.chars().collect();
    let p: String = c.iter().enumerate().map(|(i, &x)| if x == 'x' && i > 0 && c[i - 1].is_ascii_digit() && c.get(i + 1).is_some_and(char::is_ascii_digit) { " times ".into() } else { x.to_string() }).collect();
    let w: Vec<String> = p.split_whitespace().map(|w| w.trim_end_matches(['?', '.', '!'])).map(|w| if ["percentage", "percents"].contains(&w) { "percent" } else { w }.to_string()).filter(|w| !w.is_empty() && !["what", "what's", "is", "the", "a", "how", "much", "equals", "equal", "to", "and", "plus?", "calculate", "work", "out", "please", "are", "whats"].contains(&w.as_str())).collect();
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    let (mut i, mut v) = (0, terms(&w, &mut 0, 0)?);
    let _ = terms(&w, &mut i, 0)?;
    if i < w.len() {
        return None;
    }
    if v.abs() < 1e-12 {
        v = 0.0;
    }
    v.is_finite().then_some(v)
}
/// Brackets in brackets, or "minus minus…": nobody asks for more, and without an end a long paste
/// would run him out of stack.
const DEEPEST: usize = 60;
fn terms(w: &[&str], i: &mut usize, deep: usize) -> Option<f64> {
    let mut v = product(w, i, deep)?;
    while *i < w.len() {
        let neg = match w[*i] {
            "plus" | "add" => false,
            "minus" | "-" | "less" | "take" => true,
            _ => break,
        };
        *i += 1;
        if w.get(*i) == Some(&"away") {
            *i += 1;
        }
        let at = *i;
        let b = product(w, i, deep)?;
        // "80 minus 15 percent": of the 80
        let b = if w.get(*i - 1).is_some_and(|x| *x == "percent" || *x == "percents") && *i > at { v * b } else { b };
        v += if neg { -b } else { b };
    }
    Some(v)
}
fn product(w: &[&str], i: &mut usize, deep: usize) -> Option<f64> {
    let mut v = one(w, i, deep)?;
    while *i < w.len() {
        match w[*i] {
            "times" | "multiplied" | "of" | "into" => {
                *i += 1;
                if matches!(w.get(*i), Some(&"by" | &"with")) {
                    *i += 1;
                }
                v *= one(w, i, deep)?;
            }
            "divided" | "over" | "by" => {
                *i += 1;
                if w.get(*i) == Some(&"by") {
                    *i += 1;
                }
                v /= one(w, i, deep)?;
            }
            _ => break,
        }
    }
    Some(v)
}
fn one(w: &[&str], i: &mut usize, deep: usize) -> Option<f64> {
    if deep > DEEPEST {
        return None;
    }
    match *w.get(*i)? {
        "half" => {
            *i += 1;
            return Some(0.5);
        }
        "quarter" => {
            *i += 1;
            return Some(0.25);
        }
        "third" => {
            *i += 1;
            return Some(1.0 / 3.0);
        }
        "double" | "twice" => {
            *i += 1;
            return Some(2.0 * one(w, i, deep + 1)?);
        }
        "square" if w.get(*i + 1) == Some(&"root") => {
            *i += 2;
            if w.get(*i) == Some(&"of") {
                *i += 1;
            }
            return Some(one(w, i, deep + 1)?.sqrt());
        }
        "minus" | "-" => {
            *i += 1;
            return Some(-one(w, i, deep + 1)?);
        }
        _ => {}
    }
    let mut v = if w[*i] == "(" {
        *i += 1;
        let v = terms(w, i, deep + 1)?;
        if w.get(*i) != Some(&")") {
            return None;
        }
        *i += 1;
        v
    } else {
        figure(w, i)?
    };
    loop {
        match w.get(*i) {
            Some(&"squared") => v *= v,
            Some(&"cubed") => v = v * v * v,
            Some(&"percent") => v /= 100.0,
            Some(&"power") => {
                *i += 1;
                if w.get(*i) == Some(&"of") {
                    *i += 1;
                }
                return Some(v.powf(figure(w, i)?));
            }
            _ => break,
        }
        *i += 1;
    }
    Some(v)
}
/// "two hundred fifty three point five", "1.5", "three thousand".
fn figure(w: &[&str], i: &mut usize) -> Option<f64> {
    const ONES: &[&str] = &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: &[&str] = &["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let (mut all, mut part, mut any) = (0.0, 0.0, false);
    let mut digits = false; // "50 60" is two numbers, not 110
    while let Some(x) = w.get(*i) {
        if let Ok(n) = x.parse::<f64>() {
            if digits {
                return None;
            }
            digits = true;
            part += n;
        } else if let Some(n) = ONES.iter().position(|o| o == x) {
            part += n as f64;
        } else if let Some(n) = TENS.iter().position(|o| o == x) {
            part += (n as f64 + 2.0) * 10.0;
        } else if *x == "hundred" {
            part = if part == 0.0 { 100.0 } else { part * 100.0 };
        } else if let Some(m) = match *x { "thousand" | "k" => Some(1e3), "million" => Some(1e6), "billion" => Some(1e9), _ => None } {
            all += if part == 0.0 { 1.0 } else { part } * m;
            part = 0.0;
        } else if *x == "point" && any {
            let mut d = 0.1;
            *i += 1;
            while let Some(n) = w.get(*i).and_then(|x| ONES[..10].iter().position(|o| o == x).map(|n| n as f64).or_else(|| x.parse::<f64>().ok().filter(|n| *n < 10.0))) {
                part += n * d;
                d /= 10.0;
                *i += 1;
            }
            break;
        } else {
            break;
        }
        any = true;
        *i += 1;
    }
    any.then_some(all + part)
}
fn n(v: f64) -> String {
    // four decimals, more for something tiny (1 / 30000 isn't 0)
    let places = if v != 0.0 && v.abs() < 0.01 { (3.0 - v.abs().log10().floor()).min(15.0) as usize } else { 4 };
    let t = format!("{v:.places$}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}
/// Just the number, for the Launcher.
pub fn number(q: &str) -> Option<String> {
    sum(q).map(n)
}
fn worked_out(q: &str) -> Option<String> {
    let v = sum(q)?;
    if let Some((a, b)) = q.to_lowercase().split_once(" into ").and_then(|(a, b)| Some((sum(a)?, sum(b)?))) {
        return Some(format!("{} × {} is {}.", n(a), n(b), n(v)));
    }
    Some(format!("That's {}.", n(v)))
}
/// "What's 50 times 50": asked in so many words, so no model has to read it first.
pub fn asked_sum(o: &str) -> Option<String> {
    let l = o.trim().to_lowercase().replace('’', "'");
    let q = ["what is ", "what's ", "whats ", "how much is ", "calculate ", "work out "].iter().find_map(|s| l.strip_prefix(s))?;
    // ("what is one of two" isn't one, and neither is "what's 50")
    let ops = ["times", "multiplied", "into", "x", "plus", "minus", "divided", "percent", "percentage", "squared", "cubed", "power", "root", "half", "quarter", "double", "twice"];
    let is = q.contains(['+', '*', '×', '÷', '/', '%', '-']) || q.split(|c: char| !c.is_alphanumeric()).any(|w| ops.contains(&w));
    if is { worked_out(q) } else { None }
}
fn calc(s: &Step) -> Did {
    let q = if s.slot("q").is_empty() { &s.said } else { s.slot("q") };
    match worked_out(q) {
        Some(t) => Did::Done(t),
        // money, miles, a word problem: the web works those out
        None => Did::Say(format!("search google for {q}")),
    }
}

// ------------------------------------------------------------------ the calendar

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moment {
    pub y: i64,
    pub m: i64,
    pub d: i64,
    /// none: all day
    pub at: Option<(u32, u32)>,
}
pub(super) fn day_number(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, doy) = (y.div_euclid(400), (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1);
    let yoe = y - era * 400;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
pub(super) fn date_of(n: i64) -> (i64, i64, i64) {
    let z = n + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}
/// "on tuesday at three", "tomorrow morning at 9 30", "the fifth of march". `now`: y, m, d, weekday.
fn moment(when: &str, now: (i64, i64, i64, i64)) -> Option<Moment> {
    const MONTHS: &[&str] = &["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    const DAYS: &[&str] = &["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
    const NTH: &[&str] = &["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "eleventh", "twelfth", "thirteenth", "fourteenth", "fifteenth", "sixteenth", "seventeenth", "eighteenth", "nineteenth", "twentieth"];
    let t = when.to_lowercase().replace("a.m.", "am").replace("p.m.", "pm").replace(['.', ':', ','], " ").replace("o'clock", "").replace("oclock", "");
    let w: Vec<&str> = t.split_whitespace().map(|w| w.trim_end_matches("'s")).collect();
    // "in two hours" is no time of day
    if w.first() == Some(&"in") && w.iter().any(|x| ["hour", "hours", "minute", "minutes"].contains(x)) {
        return None;
    }
    let today = day_number(now.0, now.1, now.2);
    let num = |x: &str| x.parse::<u32>().ok().or_else(|| tasks::number(x).filter(|_| !NTH.contains(&x)));
    let nth = |i: usize| -> Option<(i64, usize)> {
        let x = w.get(i)?;
        if let Some(n) = NTH.iter().position(|o| o == x) {
            return Some((n as i64 + 1, 1));
        }
        if let Some(n) = x.strip_suffix("st").or(x.strip_suffix("nd")).or(x.strip_suffix("rd")).or(x.strip_suffix("th")).and_then(|n| n.parse().ok()) {
            return Some((n, 1));
        }
        let tens = match *x { "twenty" => 20, "thirty" => 30, _ => return if *x == "thirtieth" { Some((30, 1)) } else { None } };
        w.get(i + 1).and_then(|y| NTH.iter().position(|o| o == y)).filter(|n| *n < 9).map(|n| (tens + n as i64 + 1, 2))
    };
    let (mut day, mut used) = (None, vec![false; w.len()]);
    for i in 0..w.len() {
        if w[i] == "today" || w[i] == "tonight" {
            (day, used[i]) = (Some(today), true);
        } else if w[i] == "tomorrow" {
            (day, used[i]) = (Some(today + if i > 1 && w[i - 1] == "after" && w[i - 2] == "day" { 2 } else { 1 }), true);
        } else if let Some(d) = DAYS.iter().position(|x| *x == w[i]) {
            let mut on = (d as i64 - now.3).rem_euclid(7);
            if on == 0 || i > 0 && w[i - 1] == "next" && on < 3 {
                on += 7;
            }
            (day, used[i]) = (Some(today + on), true);
        } else if let Some(m) = MONTHS.iter().position(|x| *x == w[i]) {
            // "march fifth", "march 5", "the fifth of march", "5 march"
            let m = m as i64 + 1;
            let before = (1..=3).filter(|b| *b <= i).find_map(|b| nth(i - b).filter(|n| n.1 + if w[i - 1] == "of" { 1 } else { 0 } == b).map(|n| (n.0, i - b, n.1))).or_else(|| (i > 0).then(|| w[i - 1].parse::<i64>().ok().map(|n| (n, i - 1, 1))).flatten());
            let after = nth(i + 1).map(|n| (n.0, i + 1, n.1)).or_else(|| w.get(i + 1).and_then(|x| x.parse::<i64>().ok()).filter(|n| *n <= 31).map(|n| (n, i + 1, 1)));
            let (d, a, n) = before.or(after)?;
            used[i] = true;
            used[a..a + n].iter_mut().for_each(|u| *u = true);
            let y = if day_number(now.0, m, d) < today { now.0 + 1 } else { now.0 };
            day = Some(day_number(y, m, d));
        }
    }
    if day.is_none() {
        // "the fifteenth": the next one there is
        if let Some((i, (d, n))) = (0..w.len()).find_map(|i| nth(i).map(|n| (i, n))) {
            used[i..i + n].iter_mut().for_each(|u| *u = true);
            let (y, m) = if d >= now.2 { (now.0, now.1) } else if now.1 == 12 { (now.0 + 1, 1) } else { (now.0, now.1 + 1) };
            day = Some(day_number(y, m, d));
        } else if let Some(i) = w.iter().position(|x| ["days", "day", "weeks", "week"].contains(x)).filter(|i| *i > 0 && w.contains(&"in")) {
            let n = num(w[i - 1]).unwrap_or(1) as i64;
            used[i - 1] = true;
            day = Some(today + n * if w[i].starts_with("week") { 7 } else { 1 });
        } else if w.windows(2).any(|p| p == ["next", "week"]) {
            day = Some(today + 7);
        }
    }
    // the time
    let pm = w.iter().any(|x| ["pm", "afternoon", "evening", "night", "tonight"].contains(x));
    let am = w.iter().any(|x| ["am", "morning"].contains(x));
    let mut at: Option<(u32, u32)> = None;
    for i in 0..w.len() {
        if used[i] || at.is_some() {
            continue;
        }
        if w[i] == "noon" || w[i] == "midday" || w[i] == "lunchtime" {
            at = Some((12, 0));
        } else if w[i] == "midnight" {
            at = Some((23, 59));
        } else if w[i] == "half" && w.get(i + 1) == Some(&"past") {
            at = num(w.get(i + 2)?).map(|h| (h, 30));
        } else if w[i] == "quarter" && ["past", "to"].contains(w.get(i + 1)?) {
            let h = num(w.get(i + 2)?)?;
            at = Some(if w[i + 1] == "past" { (h, 15) } else { ((h + 11) % 12, 45) });
        } else if let Some(h) = w[i].strip_suffix("pm").or(w[i].strip_suffix("am")).and_then(|x| x.parse::<u32>().ok()) {
            at = Some((h % 12 + if w[i].ends_with("pm") { 12 } else { 0 }, 0));
        } else if let Some(h) = num(w[i]).filter(|h| *h <= 23) {
            let m = match (w.get(i + 1).filter(|_| !used.get(i + 1).copied().unwrap_or(false)).and_then(|x| num(x)), w.get(i + 2).and_then(|x| num(x))) {
                (Some(a), Some(b)) if a >= 20 && a % 10 == 0 && b < 10 => a + b,
                (Some(a), _) if a < 60 => a,
                _ => 0,
            };
            at = Some((h, m));
        }
    }
    let at = at.map(|(h, m)| (if am && h == 12 { 0 } else if h >= 12 || am { h } else if pm || h < 7 { h + 12 } else { h }, m));
    let day = day.or(at.map(|_| today))?;
    let (y, m, d) = date_of(day);
    Some(Moment { y, m, d, at })
}
/// "Put the dentist on Tuesday at three in my calendar": filled in, for you to save.
fn event(s: &Step) -> Did {
    let outlook = super::agent::resolve_open("outlook").is_some_and(|t| !t.1.starts_with("http"));
    let what = cap(s.slot("what").trim_start_matches("the ").trim_start_matches("a "));
    // "do I have the dentist on Friday": to look at, not to put in
    let asks = ["do i ", "did i ", "have i ", "am i ", "is ", "what", "when", "which", "who", "how"].iter().any(|a| plain(&s.said).starts_with(a));
    if what.is_empty() || asks {
        let u = if outlook { "outlookcal:" } else { "https://calendar.google.com/calendar/r/agenda" };
        return if crate::win::shell_open(u) { Did::Opened("Here's your calendar.".into()) } else { Did::Cant("Your calendar didn't open.".into()) };
    }
    if s.slot("when").is_empty() {
        let s = s.clone();
        return Did::Fill(format!("When is {what}?"), Box::new(move |a| { let mut s = s; s.slots.push(("when".into(), a)); event(&s) }));
    }
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let Some(x) = moment(s.slot("when"), (t.wYear as i64, t.wMonth as i64, t.wDay as i64, t.wDayOfWeek as i64)) else { return Did::Cant(format!("I don't know when “{}” is.", s.slot("when"))) };
    let (a, b) = match x.at {
        Some((h, m)) => {
            // an hour long
            let end = (h * 60 + m + 60).min(23 * 60 + 59);
            (format!("{h:02}{m:02}00"), format!("{:02}{:02}00", end / 60, end % 60))
        }
        None => (String::new(), String::new()),
    };
    let iso = |t: &str| if t.is_empty() { format!("{:04}-{:02}-{:02}", x.y, x.m, x.d) } else { format!("{:04}-{:02}-{:02}T{}:{}:00", x.y, x.m, x.d, &t[..2], &t[2..4]) };
    let url = if outlook {
        format!("https://outlook.office.com/calendar/deeplink/compose?subject={}&startdt={}&enddt={}{}", enc(&what), enc(&iso(&a)), enc(&iso(&b)), if a.is_empty() { "&allday=true" } else { "" })
    } else {
        let day = format!("{:04}{:02}{:02}", x.y, x.m, x.d);
        let (y2, m2, d2) = date_of(day_number(x.y, x.m, x.d) + 1);
        let dates = if a.is_empty() { format!("{day}/{y2:04}{m2:02}{d2:02}") } else { format!("{day}T{a}/{day}T{b}") };
        format!("https://calendar.google.com/calendar/render?action=TEMPLATE&text={}&dates={dates}", enc(&what))
    };
    let when = format!("{}/{}{}", x.d, x.m, x.at.map_or(String::new(), |(h, m)| format!(" at {h}:{m:02}")));
    if crate::win::shell_open(&url) { Did::Opened(format!("{what}, {when}. Have a look and press Save.")) } else { Did::Cant("Your calendar didn't open.".into()) }
}

// ------------------------------------------------------------------

pub fn go(s: &Step) -> Did {
    match s.intent.as_str() {
        "read_aloud" => read_aloud(s),
        "is_on" => is_on(s),
        "switch_on" => switch(s, true),
        "switch_off" => switch(s, false),
        "app_vol" => app_vol(s),
        "eject" => eject(),
        "install" => install(s),
        "uninstall" => uninstall(s),
        "unzip" => unzip(s),
        "zip" => zip(s),
        "restore" => restore(s),
        "wallpaper" => wallpaper(s),
        "tab_find" => tab_find(s),
        "tabs_others" => tabs_others(),
        "tab_out" => tab_out(),
        "browser" => browser(s),
        "format" => format(s),
        "event" => event(s),
        "note" => note(s),
        "paste_plain" => keys("ctrl+shift+v", "Pasted."),
        "record_on" => keys("win+alt+r", "Recording. Say “stop recording” when you're done."),
        "record_off" => keys("win+alt+r", "Stopped. It's in Videos, Captures."),
        "calc" => calc(s),
        "translate" => translate(s),
        _ => Did::Model,
    }
}
/// What he'd ask when he's only nearly sure.
pub fn question(s: &Step) -> Option<String> {
    let w = |k: &str| s.slot(k).to_string();
    let file = || if w("name").is_empty() { if w("kind").is_empty() { "it".into() } else { format!("the {}", w("kind")) } } else { w("name") };
    Some(match s.intent.as_str() {
        "read_aloud" => "Read it to you?".into(),
        "is_on" => format!("See if {} is on?", w("what")),
        "switch_on" => format!("Turn on {}?", w("what")),
        "switch_off" => format!("Turn off {}?", w("what")),
        "app_vol" => format!("Change the sound of {}?", w("app")),
        "eject" => "Eject the USB stick?".into(),
        "install" => format!("Install {}?", w("app")),
        "uninstall" => format!("Uninstall {}?", w("app")),
        "unzip" => format!("Unzip {}?", file()),
        "zip" => format!("Zip {}?", file()),
        "restore" => format!("Get {} back out of the bin?", file()),
        "wallpaper" => format!("Make {} your wallpaper?", file()),
        "tab_find" => format!("Go to the tab with {}?", w("q")),
        "tabs_others" => "Close the other tabs?".into(),
        "tab_out" => "Give this tab its own window?".into(),
        "browser" => format!("In the browser: {}?", w("do")),
        "format" => format!("Make it {}?", w("how")),
        "event" if w("what").is_empty() => "Open your calendar?".into(),
        "event" => format!("Put {} in your calendar {}?", w("what"), w("when")),
        "note" => format!("Note down “{}”?", w("text")),
        "paste_plain" => "Paste it without the formatting?".into(),
        "record_on" => "Record the screen?".into(),
        "record_off" => "Stop recording?".into(),
        "calc" => format!("Work out {}?", w("q")),
        "translate" => format!("“{}” in {}?", w("text"), w("lang")),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_as_people_say_them() {
        for (q, v) in [
            ("fifteen percent of eighty", 12.0), ("fifteen percentage of eighty", 12.0), ("12 times 9", 108.0), ("a hundred divided by four", 25.0), ("the square root of 81", 9.0), ("20 plus 5 minus 3", 22.0), ("half of ninety", 45.0), ("two hundred and fifty three point five plus one", 254.5), ("what's 7 x 8?", 56.0),
            ("three thousand two hundred minus 200", 3000.0), ("80 minus 15 percent", 68.0), ("twelve squared", 144.0), ("2 plus 3 times 4", 14.0), ("1,200 / 12", 100.0), ("twice thirty five", 70.0), ("2 to the power of 10", 1024.0),
            ("What is fifty into fifty", 2500.0), ("50 * 50", 2500.0), ("6 multiplied with 7", 42.0), ("(3+4)*2", 14.0), ("12x7", 84.0), ("2^10", 1024.0), ("2 * (3 + (4 - 1))", 12.0),
        ] {
            assert!(sum(q).is_some_and(|x| (x - v).abs() < 1e-6), "{q}: {:?}", sum(q));
        }
        for q in ["five dollars in euros", "how many days until christmas", "five plus", "my age", "12 miles in km", "one divided by zero", "50 60", "(3+4", "3+4)", "()"] {
            assert_eq!(sum(q), None, "{q}");
        }
    }

    #[test]
    fn a_new_note_goes_on_top() {
        let old = serde_json::json!([{ "id": "a", "text": "old", "color": "#fff", "ts": 1 }]);
        let v = with_note(Some(old.clone()), "buy milk", 5);
        assert_eq!((v[0]["text"].as_str(), v[0]["ts"].as_u64(), &v[1]), (Some("Buy milk"), Some(5), &old[0]));
        for t in ["https://example.com/A?b=1", "www.example.com", "anna@example.com is hers", "report.pdf is done"] {
            assert_eq!(with_note(None, t, 5)[0]["text"], t);
        }
    }
    #[test]
    fn a_sum_only_goes_so_deep() {
        assert_eq!(sum(&format!("{}2{}", "(".repeat(20), ")".repeat(20))), Some(2.0));
        assert_eq!(sum(&["1"; 2000].join("+")), Some(2000.0)); // long is fine
        for t in ["(", "- ", "double ", "square root of ", "-("] {
            assert_eq!(sum(&format!("{}2", t.repeat(100_000))), None, "{t}");
        }
    }
    #[test]
    fn sums_asked() {
        for (q, a) in [("What is fifty into fifty?", "50 × 50 is 2500."), ("what is 50 * 50", "That's 2500."), ("What's fifteen percent of eighty", "That's 12."), ("how much is 7 x 8?", "That's 56."), ("calculate 10 / 4", "That's 2.5.")] {
            assert_eq!(asked_sum(q).as_deref(), Some(a), "{q}");
        }
        for q in ["what is one of two", "what's 50", "what is the capital of France", "how many times does five go into a hundred", "what's 12 miles in km", "fifty times fifty", "what is one divided by zero", "what is covid-19"] {
            assert_eq!(asked_sum(q), None, "{q}");
        }
    }

    #[test]
    fn days_and_times() {
        // a Thursday
        let now = (2026, 12, 17, 4);
        let m = |t: &str| moment(t, now).map(|x| (x.y, x.m, x.d, x.at));
        for (t, want) in [
            ("on tuesday at three", (2026, 12, 22, Some((15, 0)))),
            ("tomorrow", (2026, 12, 18, None)),
            ("tomorrow at nine thirty", (2026, 12, 18, Some((9, 30)))),
            ("friday at 12 am", (2026, 12, 18, Some((0, 0)))),
            ("friday at 12 30 pm", (2026, 12, 18, Some((12, 30)))),
            ("friday at half past two", (2026, 12, 18, Some((14, 30)))),
            ("the fifth of march", (2027, 3, 5, None)),
            ("march 5 at 10 am", (2027, 3, 5, Some((10, 0)))),
            ("on the twenty third at 7 pm", (2026, 12, 23, Some((19, 0)))),
            ("tonight at eight", (2026, 12, 17, Some((20, 0)))),
            ("thursday", (2026, 12, 24, None)),
            ("at 4:15", (2026, 12, 17, Some((16, 15)))),
            ("monday morning at 8", (2026, 12, 21, Some((8, 0)))),
            ("in two weeks", (2026, 12, 31, None)),
            ("saturday at noon", (2026, 12, 19, Some((12, 0)))),
            ("quarter to five on monday", (2026, 12, 21, Some((16, 45)))),
        ] {
            assert_eq!(m(t), Some(want), "{t}");
        }
        assert_eq!(m("someday"), None);
        assert_eq!(m("in two hours"), None);
        assert_eq!(date_of(day_number(2028, 2, 29)), (2028, 2, 29));
    }

    #[test]
    fn tables_and_tabs() {
        let t = "Name              Id              Version\r\n-----------------------------------------\r\nVLC media player  VideoLAN.VLC    3.0.21\r\nVLC for Store     XPDM1ZW6815MQM  Unknown\r\n";
        assert_eq!(winget_rows(t), [("VLC media player".to_string(), "VideoLAN.VLC".to_string()), ("VLC for Store".into(), "XPDM1ZW6815MQM".into())]);
        assert_eq!(winget_rows("No package found"), []);
        assert_eq!(tab_names("[1] Chrome: “Pasta recipe - Food” (showing)\n[2] Edge: “Flights”"), [(1, "Pasta recipe - Food".to_string()), (2, "Flights".into())]);
        let w = |t: &str| t.split(' ').map(String::from).collect::<Vec<_>>();
        assert!(score("Pasta recipe - Food", &w("recipe")) == 1 && score("Best recipes ever", &w("recipe")) == 1 && score("Flights to Rome", &w("recipe")) == 0);
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("enc", |t| { let _ = enc(t); }),
            ("cap", |t| { let _ = cap(t); }),
            ("asks_off", |t| { let _ = asks_off(t); }),
            ("asked_open", |t| { let _ = asked_open(t); }),
            ("winget_rows", |t| { let _ = winget_rows(t); }),
            ("tab_names", |t| { let _ = tab_names(t); }),
            ("sum", |t| { let _ = sum(t); }),
            ("number", |t| { let _ = number(t); }),
            ("worked_out", |t| { let _ = worked_out(t); }),
            ("asked_sum", |t| { let _ = asked_sum(t); }),
            ("moment", |t| { let _ = moment(t, (2026, 12, 31, 4)); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
