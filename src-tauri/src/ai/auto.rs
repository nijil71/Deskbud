//! Automations: "when my call ends, unmute the sound". You say it once, by voice, typed in the
//! panel or from your phone. It's read then (when.rs; Deskbud Mind for what the rules don't know),
//! shown to you in plain words, and kept only when you say yes. From there on it's plain code: a
//! look every two seconds at what you asked for (happens.rs), then the saved steps, done the way
//! tasks.rs does them when you ask yourself. No model stays loaded for it.
//!
//! What can't be taken back is guarded here, not in a prompt:
//! - nothing that's meant for later is ever done now: what he can't place, he says so;
//! - sending, throwing away and emptying the bin ask each time it runs;
//! - turning the PC off tells you half a minute ahead, with a button to stop it;
//! - a message's own words only ever fill in "it": they never pick who, where or what;
//! - one that sets itself off, runs wild or keeps failing is switched off, and he tells you.
//!
//! Kept in %LOCALAPPDATA%\Deskbud\automations.json, on this PC only.
pub mod experience;
use super::callname::plain;
use super::control::{self, Cmd, Outcome};
use super::happens::{self, cap, describe, you, It, Seen};
use super::orders::Step;
use super::tasks::{self, Act, Did};
use super::when::{self, Found, Moment, Rule};
use super::{agent, buddycmd, filejobs, mind, toolbox, voice};
use crate::win;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use crate::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Listener};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Auto {
    pub id: u64,
    pub on: bool,
    /// as you said it, to change it
    pub said: String,
    pub when: Vec<Moment>,
    pub doing: String,
    pub steps: Vec<Step>,
    /// every time, or once and then it's gone
    pub every: bool,
    pub made: u64,
    /// time: when it's next
    pub next: u64,
    pub runs: u32,
    /// how often in a row it didn't work
    pub fails: u32,
    pub last: Option<Ran>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ran {
    pub at: u64,
    pub ok: bool,
    pub text: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    autos: Vec<Auto>,
    history: Vec<experience::RunEntry>,
    /// when you last signed in to Windows, so "when the PC starts" is once per start
    session: u64,
}

#[cfg(test)]
static TEST_STATE: Mutex<()> = Mutex::new(());

static KEPT: Mutex<Kept> = Mutex::new(Kept { autos: Vec::new(), history: Vec::new(), session: 0 });

fn file() -> PathBuf {
    // (never your own in a test)
    if cfg!(test) { std::env::temp_dir().join("deskbud-automations-test.json") } else { super::engine::base_dir().join("automations.json") }
}
/// Publish a change only after its replacement file is durable. The old state survives any error.
fn save_to(path: &std::path::Path, kept: &Kept) -> Result<(), String> {
    use std::io::Write;
    let parent = path.parent().ok_or("The automation data folder is missing.")?;
    let temporary = path.with_extension("tmp");
    let write = || -> Result<(), String> {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let bytes = serde_json::to_vec_pretty(kept).map_err(|error| error.to_string())?;
        let mut output = std::fs::File::create(&temporary).map_err(|error| error.to_string())?;
        output.write_all(&bytes).map_err(|error| error.to_string())?;
        output.sync_all().map_err(|error| error.to_string())?;
        drop(output);
        std::fs::rename(&temporary, path).map_err(|error| error.to_string())
    };
    if let Err(error) = write() {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("I couldn't save your automations on this PC. Nothing was changed. Check the data folder and free disk space, then try again. ({error})"));
    }
    Ok(())
}

fn commit<T>(kept: &mut Kept, change: impl FnOnce(&mut Kept) -> Result<T, String>, persist: impl FnOnce(&Kept) -> Result<(), String>) -> Result<T, String> {
    let mut proposed = kept.clone();
    let result = change(&mut proposed)?;
    persist(&proposed)?;
    *kept = proposed;
    Ok(result)
}

fn transact<T>(change: impl FnOnce(&mut Kept) -> Result<T, String>) -> Result<T, String> {
    let result = {
        let mut kept = KEPT.lock().unwrap();
        commit(&mut kept, change, |proposed| save_to(&file(), proposed))?
    };
    if let Some(app) = voice::app() {
        let _ = app.emit("auto:changed", ());
    }
    Ok(result)
}

fn save_error(error: &str) {
    agent::log(error);
    static LAST_NOTICE: AtomicU64 = AtomicU64::new(0);
    const NOTICE_INTERVAL: u64 = 60;
    let now = buddycmd::unix();
    if LAST_NOTICE.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |last| (now.saturating_sub(last) >= NOTICE_INTERVAL).then_some(now)).is_ok() {
        tell_you(error, false);
    }
}

fn load() {
    let Ok(t) = std::fs::read_to_string(file()) else { return };
    match serde_json::from_str::<Kept>(&t) {
        Ok(k) => *KEPT.lock().unwrap() = k,
        Err(e) => {
            // (kept aside, not written over)
            agent::log(&format!("automations: can't read the file: {e}"));
            let _ = std::fs::rename(file(), file().with_extension("broken.json"));
        }
    }
}
pub fn all() -> Vec<Auto> {
    KEPT.lock().unwrap().autos.clone()
}
/// Change one, and keep it. Background callers also announce a failed save.
fn with_result(id: u64, change: impl FnOnce(&mut Auto)) -> Result<Auto, String> {
    transact(|kept| {
        let automation = kept.autos.iter_mut().find(|automation| automation.id == id).ok_or("That automation is gone.")?;
        change(automation);
        Ok(automation.clone())
    })
}
fn with(id: u64, change: impl FnOnce(&mut Auto)) -> Option<Auto> {
    with_result(id, change).map_err(|error| save_error(&error)).ok()
}
fn remove_result(id: u64) -> Result<Auto, String> {
    transact(|kept| {
        let index = kept.autos.iter().position(|automation| automation.id == id).ok_or("That automation is gone.")?;
        Ok(kept.autos.remove(index))
    })
}
fn remove(id: u64) -> Option<Auto> {
    remove_result(id).map_err(|error| save_error(&error)).ok()
}
const MOST: usize = 60;

/// Validate all cards before modifying the proposed collection. Editing at capacity is allowed.
fn merge_autos(kept: &mut Kept, autos: Vec<Auto>, replaces: Option<u64>) -> Result<Vec<Auto>, String> {
    if autos.is_empty() || autos.iter().any(|automation| automation.when.is_empty() || automation.steps.is_empty() || !automation.steps.iter().all(|step| ["tell", "to_phone", "words"].contains(&step.intent.as_str()) || doable(step))) {
        return Err("That automation isn't complete. Nothing was changed.".into());
    }
    let previous = match replaces {
        Some(id) => Some(kept.autos.iter().find(|automation| automation.id == id).cloned().ok_or("The automation you were editing is gone. Nothing was changed.")?),
        None => None,
    };
    if kept.autos.len() - usize::from(previous.is_some()) + autos.len() > MOST {
        return Err(format!("You can keep {MOST} automations. Delete one you don't need first. Nothing was changed."));
    }
    let now = buddycmd::unix();
    let mut next_id = kept.autos.iter().map(|automation| automation.id).max().unwrap_or(0).max(now);
    let mut additions = Vec::new();
    for (index, mut automation) in autos.into_iter().enumerate() {
        next_id += 1;
        automation.id = next_id;
        automation.on = true;
        automation.made = now;
        automation.said = automation.said.trim().into();
        if index == 0 {
            if let Some(original) = &previous {
                automation.id = original.id;
                automation.made = original.made;
                automation.on = original.on;
            }
        }
        if let Some(moment) = automation.when.iter().find(|moment| moment.on == "time") {
            automation.next = due(moment).map(|due| buddycmd::due_at(&due)).unwrap_or(automation.next);
        }
        additions.push(automation);
    }
    if let Some(original) = previous {
        kept.autos.retain(|automation| automation.id != original.id);
    }
    kept.autos.extend(additions.clone());
    Ok(additions)
}

fn save_batch(autos: Vec<Auto>, replaces: Option<u64>) -> Result<Vec<Auto>, String> {
    transact(|kept| merge_autos(kept, autos, replaces))
}
#[cfg(test)]
fn add(automation: Auto) -> Result<Auto, String> {
    save_batch(vec![automation], None)?.into_iter().next().ok_or_else(|| "No automation was saved.".into())
}

// ------------------------------------------------------------------ making one

/// What a sentence comes to.
#[derive(Debug, Clone, PartialEq)]
pub enum Made {
    /// not about later at all
    No,
    /// he can't, and why
    Cant(String),
    /// only the moment: do what then?
    Half(String),
    Cards { now: String, autos: Vec<Auto> },
    /// send it then, or are those the words to send?
    Either(Auto),
}

/// The words for when, as buddycmd.rs reads them.
fn due(m: &Moment) -> Option<buddycmd::Due> {
    let p = plain(&m.at);
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    buddycmd::due(&p.split(' ').collect::<Vec<_>>(), (t.wHour as u32, t.wMinute as u32), t.wDayOfWeek as i64)?.ok().map(|x| x.0)
}

pub fn make(text: &str) -> Made {
    let found = when::read_now(text);
    let known = match found {
        Found::No => return Made::No,
        Found::Half(w) => return Made::Half(w),
        Found::Unknown(w, d) => {
            // Deskbud Mind reads moments too, once it has learned them (its .json says "auto")
            if let Some(m) = by_mind(text) {
                return m;
            }
            let _ = d;
            return Made::Cant(format!("I can't tell {}, so I've done nothing. I can wait for things like a call ending, a download, an app opening, a time, the battery or a message. The Automations tab has examples.", you(&w)));
        }
        Found::Either(r) => return build(&r, text).map_or_else(Made::Cant, Made::Either),
        Found::Rules(r) => r,
    };
    let now = known[0].now.clone();
    match known.iter().map(|r| build(r, text)).collect::<Result<Vec<_>, _>>() {
        Ok(autos) => Made::Cards { now, autos },
        Err(e) => Made::Cant(e),
    }
}
/// `when | on=download | of=pdf`, then the steps: Deskbud Mind on the whole sentence.
fn by_mind(text: &str) -> Option<Made> {
    if !mind::on() || !mind::can("auto") || !mind::up_for_writing() {
        return None;
    }
    let r = mind::read(text)?;
    agent::log(&format!("automations: mind ({:.0}%): {}", r.sure * 100.0, r.lines.join(" / ")));
    if r.sure < 0.6 {
        return None;
    }
    from_lines(&r.lines, r.sure, text)
}
fn from_lines(lines: &[String], sure: f32, text: &str) -> Option<Made> {
    let mut autos: Vec<Auto> = Vec::new();
    for l in lines {
        let (act, slots) = mind::parse(l);
        if act == "when" {
            let s = |k: &str| slots.iter().find(|x| x.0 == k).map(|x| x.1.trim().to_string()).unwrap_or_default();
            let m = Moment { on: s("on"), of: s("of"), app: s("app"), folder: s("folder"), n: s("n"), at: s("at"), only: s("only") };
            if !happens::KINDS.contains(&m.on.as_str()) {
                return None;
            }
            match autos.last_mut().filter(|a| a.steps.is_empty()) {
                Some(a) => a.when.push(m),
                None => autos.push(Auto { said: text.into(), when: vec![m], ..Default::default() }),
            }
        } else {
            // (something for now in front of it: not from a model's guess)
            autos.last_mut()?.steps.push(Step { said: text.into(), intent: act, slots, sure });
        }
    }
    let p = format!(" {} ", plain(text));
    let each = if ["whenever", "every time", "each time"].iter().any(|w| p.contains(&format!(" {w} "))) { Some(true) } else { None };
    for a in &mut autos {
        a.doing = text.into();
        if a.steps.is_empty() || a.steps.iter().any(|s| !doable(s)) {
            return None;
        }
        if let Err(e) = settle(a, each) {
            return Some(Made::Cant(e));
        }
    }
    (!autos.is_empty()).then_some(Made::Cards { now: String::new(), autos })
}

fn build(r: &Rule, text: &str) -> Result<Auto, String> {
    let mut a = Auto { said: text.trim().into(), when: r.when.clone(), doing: r.doing.clone(), ..Default::default() };
    a.steps = plan(&r.doing, &r.when)?;
    settle(&mut a, r.each)?;
    Ok(a)
}
/// Can he wait for it here, once or every time, and when's the first?
fn settle(a: &mut Auto, each: Option<bool>) -> Result<(), String> {
    let mut each = each;
    for m in &mut a.when {
        if !m.only.is_empty() && when::limits(&m.only).is_none() {
            return Err(format!("I can't check “{}” by myself. I can do times, days, being in a call, and being on battery.", you(&m.only)));
        }
        if m.on == "wifi" && ["home", "work", "office", "school", "library", "uni", "university", "studio", "gym", "campus", "cafe", "college", "lab", "shop", "hotel"].contains(&plain(&m.of).as_str()) {
            // "when I get home": he knows it by its Wi-Fi, and that's the one you're on, or not
            let (name, _) = happens::network();
            if name.is_empty() {
                return Err(format!("I'd know that by the Wi-Fi there. Ask me again when you're on it, or say its name: “when I connect to {} Wi-Fi…”.", cap(&m.of)));
            }
            m.of = name;
        }
        if m.on == "screen" && m.app.is_empty() {
            m.app = control::app_windows().into_iter().find(|w| !w.remote && !w.minimized).map(|w| w.app).unwrap_or_default();
        }
        if let Some(why) = happens::blocked(m) {
            return Err(why);
        }
        if m.on == "time" {
            let d = due(m).ok_or_else(|| format!("I can't keep “{}”. I can do a time, days of the week, or every few minutes or hours.", you(&m.at)))?;
            each = Some(matches!(d, buddycmd::Due::Again(_)));
            a.next = buddycmd::due_at(&d);
        }
    }
    a.every = each.unwrap_or_else(|| !once(a));
    Ok(())
}
/// "When the download finishes, shut the PC down" is about this one; "when a PDF lands in Downloads"
/// is about all of them. The card says which, and one tap changes it.
fn once(a: &Auto) -> bool {
    let p = format!(" {} ", plain(&a.said));
    let this = ["the download", "my download", "this download", "that download", "its done downloading", "it finishes downloading", "this call", "the call", "this meeting", "the meeting", "the render", "the export", "the build"].iter().any(|w| p.contains(&format!(" {w} ")));
    this || a.when.iter().any(|m| ["quiet", "screen"].contains(&m.on.as_str())) || a.steps.iter().all(|s| s.intent == "tell" && s.slot("text").is_empty()) || a.steps.iter().any(|s| power(s).is_some())
}

/// Turning the PC off, whichever way.
fn power(s: &Step) -> Option<(Cmd, &'static str)> {
    Some(match s.intent.as_str() {
        "shutdown" => (Cmd::Shutdown, "Shutting the PC down"),
        "restart" => (Cmd::Restart, "Restarting the PC"),
        "sleep" => (Cmd::Sleep, "Putting the PC to sleep"),
        "signout" => (Cmd::SignOut, "Signing you out"),
        _ => return None,
    })
}
/// He'll ask before this one, every time it runs (people.rs, filejobs.rs and tasks.rs do the asking).
fn asks(s: &Step) -> bool {
    ["message", "email", "reply", "forward", "share", "send", "call", "meet", "mail", "file_trash", "empty_bin", "uninstall", "print", "use"].contains(&s.intent.as_str())
}
/// Needs the screen: windows to open or work in. The rest is done quietly, locked or not.
fn on_screen(s: &Step) -> bool {
    const QUIET: &[&str] = &[
        "tell", "to_phone", "speak", "volume_set", "volume_up", "volume_down", "mute", "unmute", "dark_on", "dark_off", "bt_on", "bt_off", "wifi_on", "wifi_off", "bright_set", "bright_up", "bright_down", "mic_mute", "mic_unmute", "media_toggle", "media_next", "media_prev", "screen_off", "lock", "empty_bin", "sleep", "restart",
        "shutdown", "signout", "kill", "file_new", "file_rename", "file_move", "file_copy", "file_trash", "switch_on", "switch_off", "app_vol", "note", "remind", "wallpaper", "zip", "win_close", "weather", "clock", "battery", "disk", "uptime", "wait", "event", "make", "table", "use",
    ];
    if s.intent != "words" {
        return !QUIET.contains(&s.intent.as_str());
    }
    use super::voicecmd::Act as V;
    if buddycmd::parse(&s.said).is_some() {
        return false;
    }
    if let Some(a) = super::voicecmd::parse(&s.said, &super::voicecmd::ctx(None)) {
        return !matches!(a, V::Media(_) | V::Bright(_) | V::Mic(_) | V::Lock | V::Clock(_));
    }
    !matches!(control::plan(&s.said), Some(Outcome::Run(Cmd::DarkMode(_) | Cmd::Radio { .. } | Cmd::Volume(_) | Cmd::Mute(_) | Cmd::ScreenOff | Cmd::Info(_)) | Outcome::Confirm(_)))
}
/// Something he can do without you there to talk to.
fn doable(s: &Step) -> bool {
    tasks::mine(s) && !(mind::talk(&s.intent) || ["when", "next", "autos", "auto_on", "auto_off", "auto_delete", "auto_run", "reword", "fix_text", "summarize", "explain", "where", "undo", "read"].contains(&s.intent.as_str()))
}

fn step(said: &str, intent: &str, slots: &[(&str, &str)]) -> Step {
    Step { said: said.into(), intent: intent.into(), slots: slots.iter().filter(|s| !s.1.is_empty()).map(|s| (s.0.to_string(), s.1.to_string())).collect(), sure: 1.0 }
}

/// What to do then, as steps: his own rules when they know all of it, else Deskbud Mind.
fn plan(doing: &str, ms: &[Moment]) -> Result<Vec<Step>, String> {
    let v = plan_any(doing, ms)?;
    // these work in the email or chat that's open, and that would be another one
    if v.iter().any(|s| ["reply", "forward", "send"].contains(&s.intent.as_str())) {
        return Err("I won't reply, forward or send by myself: when it comes, another email or chat may be open. I can tell you, read it to you, or open the app.".into());
    }
    if v.iter().any(|s| ["win_close", "win_min", "win_max", "win_focus"].contains(&s.intent.as_str()) && s.slot("app").is_empty() && plain(doing).split(' ').any(|w| w == "it")) {
        return Err(format!("Which window do you mean with “{}”? Say its name.", you(doing)));
    }
    Ok(v)
}
/// "Lock the PC in ten minutes", as part of one: ("ten minutes", "lock the PC").
fn delayed(p: &str) -> Option<(String, String)> {
    let w: Vec<&str> = p.split_whitespace().collect();
    let low = plain(p);
    // "remind me in ten minutes to stretch"
    if let Some(i) = w.iter().position(|x| x.eq_ignore_ascii_case("to")).filter(|i| *i > 3 && (low.starts_with("remind me in ") || low.starts_with("remind me after "))) {
        let n = w[3..i].join(" ");
        return buddycmd::secs_in(&n).filter(|s| (1..=24 * 3600).contains(s)).map(|_| (n, format!("remind me {}", w[i..].join(" "))));
    }
    // (words of yours, or his own timers, keep theirs)
    if ["type ", "write ", "search ", "google ", "say ", "tell ", "send ", "message ", "play ", "set "].iter().any(|v| low.starts_with(v)) || low.starts_with("remind ") && !low.starts_with("remind me to ") || low.contains("timer") || low.contains("alarm") {
        return None;
    }
    let i = w.iter().rposition(|x| ["in", "after"].contains(&x.to_lowercase().as_str())).filter(|i| *i > 0)?;
    let n = w[i + 1..].join(" ");
    let unit = plain(w.last()?);
    let all = w.len() - i <= 6 && ["second", "seconds", "sec", "secs", "minute", "minutes", "min", "mins", "hour", "hours", "half"].contains(&unit.as_str());
    (all && buddycmd::secs_in(&n).is_some_and(|s| (1..=24 * 3600).contains(&s))).then(|| (n, w[..i].join(" ")))
}
fn plan_any(doing: &str, ms: &[Moment]) -> Result<Vec<Step>, String> {
    if let Some(v) = by_rules(doing, ms) {
        return Ok(v);
    }
    if let Some((n, rest)) = delayed(doing).filter(|_| !doing.contains(" and ")) {
        return plan_any(&rest, ms).map(|v| std::iter::once(step(&format!("wait {n}"), "wait", &[("n", &n)])).chain(v).collect());
    }
    if let Some(r) = (mind::on() && mind::up_for_writing()).then(|| mind::read(doing)).flatten() {
        agent::log(&format!("automations: mind ({:.0}%): {}", r.sure * 100.0, r.lines.join(" / ")));
        let steps = mind::steps(&r, doing);
        // (you see what he made of it on the card, before any of it happens)
        if r.sure >= 0.6 && !steps.is_empty() && steps.iter().all(doable) && (tasks::in_minutes(doing).is_none() || steps.iter().any(|s| s.intent == "wait")) {
            return Ok(steps);
        }
    }
    Err(format!("I'm not sure how to do “{}” by myself, so I haven't saved it. Say that part another way?", you(doing)))
}
/// Each part known on its own, or all of it as one ("search for salt and pepper").
fn by_rules(doing: &str, ms: &[Moment]) -> Option<Vec<Step>> {
    if let Some(s) = tool(doing, ms) {
        return Some(vec![s]);
    }
    let mut flat = doing.trim().to_string();
    for s in [". ", ", and then ", " and then ", ", then ", " then ", ", and ", ", "] {
        flat = flat.replace(s, " and ");
    }
    let parts: Vec<String> = flat.split(" and ").map(voice::bare).filter(|p| !p.is_empty()).collect();
    if !(1..=8).contains(&parts.len()) {
        return None;
    }
    let mut out: Vec<Step> = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        // "open Teams and Outlook": the same again
        let again = (i > 0 && p.split(' ').count() <= 3).then(|| plain(&parts[i - 1])).and_then(|b| ["open ", "close "].iter().find(|v| b.starts_with(*v)).map(|v| format!("{v}{p}")));
        // "close it": what's in front by then is anybody's guess
        let q = plain(p);
        let mut w = q.split(' ');
        if i == 0 && !brings(ms) && ["open", "close", "move", "minimize", "minimise", "maximize", "maximise", "delete", "print", "rename", "send", "share", "quit"].contains(&w.next().unwrap_or("")) && ["it", "that", "them", "those"].contains(&w.next().unwrap_or("")) {
            return None;
        }
        // "lock it in ten minutes": a wait, then that
        let late = delayed(p);
        let p = match &late {
            Some((n, rest)) => {
                out.push(step(&format!("wait {n}"), "wait", &[("n", n)]));
                rest
            }
            None => p,
        };
        // what a file job made is "it" from then on
        let made: Vec<Moment> = if out.iter().any(|s| s.intent == "make") { vec![Moment { on: "file".into(), ..Default::default() }] } else { Vec::new() };
        let ms = if made.is_empty() { ms } else { &made[..] };
        let s = tool(p, ms).or_else(|| one_part(p, ms)).or_else(|| again.and_then(|a| one_part(&a, ms)))?;
        // (somebody's words can hold an "and": those are read whole)
        if ["message", "email", "reply"].contains(&s.intent.as_str()) || s.intent == "words" && ["type ", "write ", "search ", "google "].iter().any(|v| plain(&s.said).starts_with(v)) && i + 1 < parts.len() {
            return None;
        }
        out.push(s);
    }
    Some(out)
}
/// A file job, a question about a spreadsheet, a plugged-in tool (toolbox.rs).
fn tool(p: &str, ms: &[Moment]) -> Option<Step> {
    let file = ms.iter().find(|m| ["download", "file", "screenshot"].contains(&m.on.as_str()));
    toolbox::as_step(p).or_else(|| toolbox::as_step_for(p, file.map(|m| if m.on == "screenshot" { "image" } else { m.of.as_str() })?))
}
fn one_part(p: &str, ms: &[Moment]) -> Option<Step> {
    let s = own(p, ms).or_else(|| {
        let known = voice::known_order(p) && !agent::is_question(p);
        // what the moment brought ("open it") isn't what's on the screen
        let about_it = plain(p).split(' ').any(|w| ["it", "that", "them", "this", "those"].contains(&w)) && brings(ms);
        // (into whatever is in front when it comes: never)
        let sends = ["send", "submit", "post", "publish"].contains(&plain(p).split(' ').next().unwrap_or(""));
        (known && !about_it && !sends).then(|| step(p, "words", &[]))
    })?;
    // the ones that end your work are told apart, however they were said
    if s.intent == "words" {
        if let Some(Outcome::Confirm(c)) = control::plan(&s.said) {
            let i = match c {
                Cmd::Shutdown => "shutdown",
                Cmd::Restart => "restart",
                Cmd::Sleep | Cmd::Hibernate => "sleep",
                Cmd::SignOut => "signout",
                Cmd::EmptyBin => "empty_bin",
                _ => return Some(s),
            };
            return Some(step(p, i, &[]));
        }
    }
    Some(s)
}
/// The moment comes with a file or some words: that's "it".
fn brings(ms: &[Moment]) -> bool {
    ms.iter().any(|m| ["download", "file", "screenshot", "usb", "message", "mail", "copy"].contains(&m.on.as_str()))
}

/// The orders that make most sense in an automation, and the ones the rules want something open for.
fn own(t: &str, ms: &[Moment]) -> Option<Step> {
    let p = plain(t);
    let w: Vec<&str> = p.split(' ').collect();
    let after = |l: &[&str]| l.iter().filter_map(|x| p.strip_prefix(x)).find(|r| r.is_empty() || r.starts_with(' ')).map(|r| r.trim().to_string());
    // (as you wrote it, not as it's compared)
    let raw = |n: usize| t.split_whitespace().skip(t.split_whitespace().count().saturating_sub(n)).collect::<Vec<_>>().join(" ").trim_matches(['.', '!', '"', '“', '”']).to_string();
    let tail = |r: &str| if r.is_empty() { String::new() } else { raw(r.split(' ').count()) };
    // to you
    let phone = ["my phone", "on telegram", "to telegram", "on my phone"].iter().any(|x| p.contains(x));
    if let Some(r) = after(&["text me", "message me", "ping me on my phone", "tell me on my phone", "send me a message", "send me a text", "send a message to my phone", "let me know on my phone", "notify me on my phone", "alert me on my phone", "ping my phone"]) {
        let r = r.trim_start_matches("on my phone").trim_start_matches("on telegram").trim().to_string();
        return Some(step(t, "tell", &[("text", &tail(words_of(&r))), ("where", "phone")]));
    }
    if p.starts_with("tell me a ") || p.starts_with("tell me the ") || p.starts_with("tell me what") || p.starts_with("tell me how") {
        return voice::known_order(t).then(|| step(t, "words", &[]));
    }
    if let Some(r) = after(&["tell me", "let me know", "notify me", "ping me", "alert me", "warn me", "give me a heads up", "remind me", "show me a reminder", "give me a reminder", "nudge me", "say", "nag me", "shout"]) {
        return Some(step(t, "tell", &[("text", &tail(words_of(&r))), ("where", if phone { "phone" } else { "" })]));
    }
    // it, from the moment
    const IT: &[&str] = &["it", "that", "them", "this", "those", "the file", "that file", "the link", "that link", "the message", "that message", "the email", "that email", "the text", "the picture", "the photo", "the screenshot", "the pdf", "the drive", "the stick", "the download", "the zip"];
    if brings(ms) {
        let verb = w[0];
        let rest = p[verb.len()..].trim();
        let hit = IT.iter().filter(|i| rest == **i || rest.starts_with(&format!("{i} "))).max_by_key(|i| i.len()).copied();
        let words = ms.iter().any(|m| ["message", "mail", "copy"].contains(&m.on.as_str()));
        if let Some(it) = hit {
            let r = rest[it.len()..].trim();
            let to = |l: &[&str]| l.iter().find_map(|x| r.strip_prefix(x)).map(|x| x.trim_start_matches("my ").trim_start_matches("the ")).filter(|x| !x.is_empty()).map(|x| tail(x).trim_end_matches(" folder").to_string());
            let into = to(&["to ", "into ", "in ", "inside "]);
            let s = match (verb, r) {
                ("send" | "text" | "forward" | "share", "to my phone" | "to me" | "on my phone" | "to my telegram" | "to telegram") => step(t, "to_phone", &[]),
                ("read", "" | "to me" | "out" | "out loud" | "aloud" | "out to me") => step(t, "read_aloud", &[("what", "it")]),
                ("open" | "show", "" | "up" | "for me" | "to me" | "in a new tab" | "in my browser" | "in the browser") => step(t, "open", &[("app", "it")]),
                ("save" | "note" | "add" | "put" | "write", "as a note" | "to my notes" | "in my notes" | "down" | "to notes") => step(t, "note", &[("text", "it")]),
                ("translate", _) if words => step(t, "translate", &[("text", "it"), ("lang", &to(&["to ", "into "])?)]),
                ("search" | "google", "") if words => step(t, "web", &[("q", "it")]),
                _ if words => return None,
                ("move" | "put" | "file" | "save", _) if into.is_some() => step(t, "file_move", &[("to", &into?)]),
                ("copy" | "back", _) if to(&["to ", "into ", "up to ", "in "]).is_some() => step(t, "file_copy", &[("to", &to(&["to ", "into ", "up to ", "in "])?)]),
                ("rename", _) => step(t, "file_rename", &[("new", &to(&["to ", "as "])?)]),
                ("print", "" | "out") => step(t, "print", &[("name", "it")]),
                ("unzip" | "extract" | "unpack", _) => step(t, "unzip", &[]),
                ("zip" | "compress", "" | "up") => step(t, "zip", &[("name", "it")]),
                ("delete" | "trash" | "bin", "") => step(t, "file_trash", &[]),
                ("eject", "") => step(t, "eject", &[]),
                _ => return None,
            };
            return Some(s);
        }
    }
    // apps that needn't be open yet, or any more
    let name = |r: &str| tail(r.trim_start_matches("the ").trim_start_matches("my ").trim_end_matches(" app").trim_end_matches(" window"));
    let here = |r: &str| ["", "it", "this", "that", "window", "tab", "everything", "all"].contains(&r) || r.contains("window") || r.contains("tab") || r.split(' ').count() > 4;
    if let Some(r) = after(&["force close", "kill", "force quit"]).filter(|r| !here(r)) {
        return Some(step(t, "kill", &[("app", &name(&r))]));
    }
    if let Some(r) = after(&["close", "quit", "exit", "close down"]).filter(|r| !here(r)) {
        return Some(step(t, "win_close", &[("app", &name(&r))]));
    }
    if let Some(r) = after(&["wait", "wait for"]).filter(|r| buddycmd::secs_in(r).is_some()) {
        return Some(step(t, "wait", &[("n", &r)]));
    }
    None
}
/// "that the oven is on", "to stretch": what to tell you.
fn words_of(r: &str) -> &str {
    ["that ", "to ", "about it", "about ", "it is ", "when that happens", "then"].iter().find_map(|x| r.strip_prefix(x)).unwrap_or(r)
}

// ------------------------------------------------------------------ the card

/// The step in words: "unmute the sound".
fn step_says(s: &Step, ms: &[Moment]) -> String {
    match s.intent.as_str() {
        "tell" => {
            let to = if s.slot("where") == "phone" { "message your phone" } else { "tell you" };
            if s.slot("text").is_empty() { to.into() } else { format!("{to}: “{}”", cap(&you(s.slot("text")))) }
        }
        "to_phone" => "send it to your phone".into(),
        "app_vol" => {
            let (p, app) = (format!(" {} ", plain(&s.said)), s.slot("app"));
            if p.contains(" unmute ") { format!("unmute {app}") } else if p.contains(" mute ") { format!("mute {app}") } else if s.slot("n").is_empty() { you(&s.said) } else { format!("set {app}'s sound to {}", s.slot("n")) }
        }
        "words" => you(&s.said),
        "make" | "table" | "use" if s.sure == 1.0 => you(&s.said),
        "read_aloud" if brings(ms) => "read it out loud".into(),
        "open" if s.slot("app") == "it" => "open it".into(),
        "win_close" if !s.slot("app").is_empty() => format!("close {}", s.slot("app")),
        "file_move" if s.slot("name").is_empty() => format!("move it to {}", s.slot("to")),
        "file_copy" if s.slot("name").is_empty() => format!("copy it to {}", s.slot("to")),
        "file_rename" if s.slot("name").is_empty() => format!("rename it to {}", s.slot("new")),
        "file_trash" if s.slot("name").is_empty() => "put it in the Recycle Bin".into(),
        "note" if s.slot("text") == "it" => "save it in your notes".into(),
        "unzip" if s.slot("name").is_empty() => "unzip it".into(),
        "wait" => format!("wait {}", s.slot("n")),
        _ => tasks::question(s).map_or_else(
            || you(&s.said),
            |q| {
                let q = q.trim_end_matches('?').trim_end_matches(" to it").to_string();
                let q = q.replace("“it”", "it");
                q[..1].to_lowercase() + &q[1..]
            },
        ),
    }
}
fn list(v: &[String]) -> String {
    match v {
        [] => String::new(),
        [a] => a.clone(),
        [a @ .., b] => format!("{} and {b}", a.join(", ")),
    }
}
pub fn when_says(a: &Auto) -> String {
    a.when.iter().enumerate().map(|(i, m)| { let d = describe(m); if i == 0 { d } else { d.replacen("When", "or when", 1) } }).collect::<Vec<_>>().join(", ")
}
pub fn do_says(a: &Auto) -> String {
    let mut v: Vec<String> = Vec::new();
    for t in a.steps.iter().map(|s| step_says(s, &a.when)) {
        // "open Teams and Outlook", not "open Teams and open Outlook"
        let same = ["open ", "close "].iter().find(|x| t.starts_with(*x) && v.last().is_some_and(|l| l.starts_with(*x))).copied();
        match (same, v.last_mut()) {
            (Some(x), Some(l)) if !l.contains(" and ") => *l = format!("{l} and {}", &t[x.len()..]),
            _ => v.push(t),
        }
    }
    list(&v)
}
/// What you should know before you say yes.
fn note_of(a: &Auto) -> String {
    let mut v = Vec::new();
    if a.steps.iter().any(asks) {
        v.push("I'll ask you before I do that, each time.");
    }
    if a.steps.iter().any(|s| power(s).is_some()) {
        v.push("You'll get half a minute to stop it.");
    }
    // "when I get home": he knows it by the Wi-Fi you're on right now
    if a.when.iter().any(|m| m.on == "wifi" && happens::network().0 == m.of) {
        v.push("That's the Wi-Fi you're on now.");
    }
    v.join(" ")
}
fn often_says(a: &Auto) -> &'static str {
    match (a.every, a.when.iter().any(|m| m.on == "time")) {
        (true, true) => "",
        (true, false) => "Every time.",
        (false, true) => "",
        (false, false) => "Just once.",
    }
}
fn card(autos: &[Auto]) -> String {
    let one = |a: &Auto| [format!("{}: {}.", when_says(a), do_says(a)), often_says(a).to_string(), note_of(a)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    autos.iter().map(one).collect::<Vec<_>>().join("\n")
}
fn timed(autos: &[Auto]) -> bool {
    autos.iter().all(|a| a.when.iter().any(|m| m.on == "time"))
}

/// "Tell me when the download is done", or something he has no moment for: watch.rs does those.
pub fn only_tells(text: &str) -> bool {
    match make(text) {
        Made::Cards { now, autos } => now.is_empty() && autos.iter().all(|a| !a.every && a.next == 0 && a.steps.iter().all(|s| s.intent == "tell" && s.slot("text").is_empty())),
        Made::Cant(_) => true,
        _ => false,
    }
}

/// The one those words set off, and the limit on them. (Two with the same words: the one that may run now.)
fn by_phrase(l: &[Auto], text: &str) -> Option<(Auto, Moment)> {
    let said = plain(&voice::bare(text));
    let hits = || l.iter().filter(|a| a.on).flat_map(|a| a.when.iter().map(move |m| (a, m))).filter(|(_, m)| m.on == "phrase" && plain(&m.of) == said);
    hits().find(|(_, m)| allowed(&m.only)).or_else(|| hits().next()).map(|(a, m)| (a.clone(), m.clone()))
}

/// Said or sent: his question with a button for each answer, or None: it isn't about later.
/// `now`: does the sentence the plain way, when it turns out that's what you meant.
pub fn hear(text: &str, phone: bool, now: Act) -> Option<Did> {
    if let Some(t) = manage(text) {
        return Some(Did::Done(t));
    }
    if let Some((a, m)) = by_phrase(&all(), text) {
        if !allowed(&m.only) {
            return Some(Did::Cant(format!("I left that one: you set it to “{}”, and that's not so right now.", m.only)));
        }
        fire(&a, It::just(format!("You said “{}”.", voice::bare(text))), false, &m.only);
        return Some(Did::Done(format!("On it: {}.", do_says(&a))));
    }
    show(make(text), phone, now)
}
fn show(m: Made, phone: bool, now: Act) -> Option<Did> {
    agent::log(&match &m {
        Made::No => return None,
        Made::Cant(t) => format!("automations: can't: {t}"),
        Made::Half(w) => format!("automations: {w}, and then?"),
        Made::Either(a) => format!("automations: now or later? {}", card(std::slice::from_ref(a))),
        Made::Cards { autos, .. } => format!("automations: {}", card(autos)),
    });
    Some(match m {
        Made::No => return None,
        Made::Cant(t) => Did::Cant(t),
        Made::Half(w) => Did::Fill(format!("What should I do {}?", you(&w)), Box::new(move |t| hear(&format!("{w}, {t}"), phone, Box::new(|| Did::Cant("I didn't get that, so I left it.".into()))).unwrap_or_else(|| Did::Cant("I didn't get that, so I left it.".into())))),
        Made::Either(a) => {
            let w = when_says(&a);
            Did::Choose(format!("Do that now, or {}?", w[..1].to_lowercase() + &w[1..]), vec![("Later".into(), Box::new(move || offer(vec![a], phone))), ("Now".into(), now)])
        }
        Made::Cards { now: first, autos } => {
            // what was for now is done now
            let did = if first.is_empty() { String::new() } else { do_now(&first) };
            match offer(autos, phone) {
                Did::Choose(q, v) if !did.is_empty() => Did::Choose(format!("{did}\n{q}"), v),
                d => d,
            }
        }
    })
}
fn do_now(t: &str) -> String {
    match plan(t, &[]) {
        Ok(v) => {
            for (i, s) in v.iter().enumerate() {
                match voice::one_step(s, i + 1 < v.len()) {
                    Did::Done(_) | Did::Opened(_) => {}
                    Did::Cant(t) => return t,
                    _ => return "I left the first part: ask me for that on its own.".into(),
                }
            }
            "Done.".into()
        }
        Err(e) => e,
    }
}
fn offer(autos: Vec<Auto>, phone: bool) -> Did {
    let q = format!("{}\nShall I?", card(&autos));
    let keep = autos.clone();
    let mut v: Vec<(String, Act)> = vec![("Yes".into(), Box::new(move || keep_all(keep)))];
    if !timed(&autos) {
        let every = autos.iter().all(|a| a.every);
        let mut other = autos.clone();
        for a in &mut other {
            a.every = !every;
        }
        v.push((if every { "Just once" } else { "Every time" }.into(), Box::new(move || keep_all(other))));
    }
    let said = autos[0].said.clone();
    v.push(("Change it".into(), Box::new(move || if phone { Did::Fill("Send it to me again, the way you want it.".into(), Box::new(|t| hear(&t, true, Box::new(|| Did::Cant("I left it.".into()))).unwrap_or_else(|| Did::Cant("I didn't see a “when” in that, so I left it.".into())))) } else { edit(&said) })));
    v.push(("No".into(), Box::new(|| Did::Cant("OK, I left it.".into()))));
    Did::Choose(q, v)
}
fn keep_all(v: Vec<Auto>) -> Did {
    let n = v.len();
    let every = v.iter().all(|a| a.every);
    if let Err(error) = save_batch(v, None) {
        return Did::Cant(error);
    }
    Did::Done(if n > 1 { "Done, both are on. They're in the Automations tab.".into() } else if every { "Done, it's on. You'll find it in the Automations tab.".into() } else { "Done. I'll do that once.".to_string() })
}
/// Its words, open in the panel to change.
static EDIT: Mutex<String> = Mutex::new(String::new());
fn edit(said: &str) -> Did {
    let Some(app) = voice::app() else { return Did::Cant("I can't open the panel.".into()) };
    *EDIT.lock().unwrap() = said.into();
    crate::open_panel_inner(app, "automations");
    Did::Done("Change it there.".into())
}

// ------------------------------------------------------------------ "show my automations"

/// Orders about the automations themselves. None: it isn't one.
pub fn manage(text: &str) -> Option<String> {
    let b = voice::bare(text);
    let p = plain(&b);
    let w: Vec<&str> = p.split(' ').collect();
    let i = w.iter().position(|x| ["automation", "automations"].contains(x))?;
    // "delete the lock when I leave automation": the last word says what it's about
    let ends = i + 1 == w.len() && ["delete", "remove", "turn", "switch", "run", "stop", "disable", "enable", "pause", "show"].contains(&w[0]);
    if w.len() > 14 || !ends && !matches!(when::read_now(&b), Found::No) {
        return None;
    }
    let many = w[i] == "automations";
    let has = |l: &[&str]| l.iter().any(|x| w.contains(x));
    let v = all();
    let none = || Some("You have no automations yet. Say something like “when my call ends, unmute the sound”.".to_string());
    let turn_off = has(&["off", "stop", "pause", "disable"]);
    let turn_on = has(&["on", "enable", "resume", "restart"]);
    let delete = has(&["delete", "remove", "forget", "cancel", "clear"]);
    let run = has(&["run", "try", "test", "trigger"]);
    if !turn_off && !turn_on && !delete && !run {
        if !has(&["what", "whats", "show", "list", "which", "my", "open", "many", "any", "see"]) {
            return None;
        }
        if has(&["open"]) || w.first() == Some(&"show") {
            if let Some(app) = voice::app().filter(|_| !v.is_empty() && !crate::notify::is_away()) {
                crate::open_panel_inner(app, "automations");
            }
        }
        return if v.is_empty() { none() } else { Some(format!("{}:\n{}", if v.len() == 1 { "One automation".into() } else { format!("{} automations", v.len()) }, v.iter().take(12).map(|a| format!("• {}: {}{}", when_says(a), do_says(a), if a.on { "" } else { " (off)" })).collect::<Vec<_>>().join("\n"))) };
    }
    if v.is_empty() {
        return none();
    }
    const SMALL: &[&str] = &["the", "my", "a", "all", "of", "that", "this", "automation", "automations", "turn", "switch", "off", "on", "stop", "pause", "disable", "enable", "resume", "restart", "delete", "remove", "forget", "cancel", "clear", "run", "try", "test", "trigger", "for", "about", "with", "please", "every", "last", "one", "now", "to", "when", "i", "it", "every", "single"];
    let key: Vec<&str> = w.iter().filter(|x| !SMALL.contains(x)).copied().collect();
    let which: Vec<Auto> = if key.is_empty() {
        if many { v.clone() } else { v.last().cloned().into_iter().collect() } // "delete that automation": the newest
    } else {
        let score = |a: &Auto| { let t = format!(" {} {} ", plain(&a.said), plain(&format!("{} {}", when_says(a), do_says(a)))); key.iter().filter(|k| t.contains(&format!(" {k}"))).count() };
        let best = v.iter().map(&score).max().unwrap_or(0);
        if best * 2 < key.len().max(1) { Vec::new() } else { v.iter().filter(|a| score(a) == best).cloned().collect() }
    };
    let name = |a: &Auto| format!("“{}: {}”", when_says(a), do_says(a));
    if delete && many && key.is_empty() && v.len() > 1 {
        return Some("To delete all of them, use the Automations tab. I can turn them all off for you, if you say so.".into());
    }
    match which.as_slice() {
        [] => Some("I have no automation like that. Say “show my automations” to see them.".into()),
        l if l.len() > 1 && !many => Some(format!("Which one? {}", l.iter().take(4).map(name).collect::<Vec<_>>().join(", "))),
        l => {
            if run {
                for automation in l { fire(automation, It::just("You asked for it."), true, ""); }
            } else if let Err(error) = transact(|kept| {
                if delete { kept.autos.retain(|automation| !l.iter().any(|selected| selected.id == automation.id)); }
                else {
                    for automation in kept.autos.iter_mut().filter(|automation| l.iter().any(|selected| selected.id == automation.id)) {
                        set_enabled(automation, turn_on && !turn_off);
                    }
                }
                Ok(())
            }) {
                return Some(error);
            }
            let what = if l.len() == 1 { name(&l[0]) } else { format!("{} automations", l.len()) };
            Some(if delete { format!("Deleted: {what}.") } else if run { format!("Running {what}.") } else if turn_off { format!("Off: {what}.") } else { format!("On: {what}.") })
        }
    }
}
fn set_enabled(automation: &mut Auto, enabled: bool) {
    automation.on = enabled;
    automation.fails = 0;
    if enabled {
        if let Some(due) = automation.when.iter().find(|moment| moment.on == "time").and_then(due) {
            automation.next = buddycmd::due_at(&due);
        }
    }
}

// ------------------------------------------------------------------ it's time

struct Job {
    run_id: u64,
    auto: Auto,
    it: It,
    at: Instant,
    /// you pressed "Try it"
    hand: bool,
    /// the limit on the moment that set it off
    only: String,
}
static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
/// What the steps under way set off themselves (an app they open, a file they copy), for a few
/// seconds after them: not a moment of its own.
static MUTED: Mutex<Vec<(&'static str, Instant)>> = Mutex::new(Vec::new());
/// Files his own steps made or moved: not new ones.
static OURS: Mutex<Vec<(PathBuf, Instant)>> = Mutex::new(Vec::new());
/// Files an automation renamed or moved (from, to): another one waiting for the same file still finds it.
static MOVED: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());
fn moved_to(f: &std::path::Path) -> PathBuf {
    let m = MOVED.lock().unwrap();
    let mut p = f.to_path_buf();
    for (from, to) in m.iter() {
        if *from == p && !p.exists() {
            p = to.clone();
        }
    }
    p
}
/// File jobs under way: until they're done, a new file may be one of theirs.
static MAKING: AtomicU64 = AtomicU64::new(0);
struct Making;
impl Making {
    fn new() -> Making {
        MAKING.fetch_add(1, Ordering::SeqCst);
        Making
    }
}
impl Drop for Making {
    fn drop(&mut self) {
        MAKING.fetch_sub(1, Ordering::SeqCst);
    }
}
/// What such jobs made, the last 500, kept over restarts: never the start of the same job again.
fn made_file() -> PathBuf {
    file().with_file_name("automation-files.json")
}
fn made_before() -> Vec<PathBuf> {
    std::fs::read_to_string(made_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
fn made_now(l: &[PathBuf]) {
    OURS.lock().unwrap().extend(l.iter().map(|p| (p.clone(), Instant::now())));
    let mut v = made_before();
    v.retain(|p| !l.contains(p));
    v.extend(l.iter().cloned());
    let n = v.len().saturating_sub(500);
    v.drain(..n);
    if let Ok(t) = serde_json::to_string(&v) {
        let _ = std::fs::write(made_file(), t);
    }
}
static LATELY: Mutex<Option<HashMap<u64, VecDeque<Instant>>>> = Mutex::new(None);
const HOURLY: usize = 60;

fn causes(s: &Step) -> &'static [&'static str] {
    let p = plain(&s.said);
    let says = |l: &[&str]| s.intent == "words" && l.iter().any(|w| p.split(' ').any(|x| x == *w));
    match s.intent.as_str() {
        "win_close" | "kill" => &["app_close"],
        "lock" | "sleep" => &["lock", "away", "offline"],
        "wifi_off" | "wifi_on" => &["offline", "online", "wifi"],
        "bt_off" | "bt_on" => &["headphones", "headphones_out"],
        "screenshot" => &["screenshot", "copy"],
        "copy" | "cut" | "note" => &["copy"],
        _ if says(&["lock"]) => &["lock", "away"],
        _ if says(&["screenshot"]) => &["screenshot", "copy"],
        _ if says(&["wifi", "wi"]) => &["offline", "online", "wifi"],
        _ if says(&["bluetooth"]) => &["headphones", "headphones_out"],
        _ if says(&["close", "quit", "exit"]) => &["app_close"],
        _ if on_screen(s) => &["app_open"],
        _ => &[],
    }
}
fn muted(on: &str) -> bool {
    let mut m = MUTED.lock().unwrap();
    m.retain(|x| x.1 > Instant::now());
    m.iter().any(|x| x.0 == on)
}
fn mute(steps: &[Step], secs: u64) {
    let until = Instant::now() + Duration::from_secs(secs);
    MUTED.lock().unwrap().extend(steps.iter().flat_map(|s| causes(s)).map(|k| (*k, until)));
}

/// Is the limit you put on it so ("only on weekdays")?
fn allowed(only: &str) -> bool {
    if only.is_empty() {
        return true;
    }
    let Some((l, not)) = when::limits(only) else { return false };
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let (has, _, ac) = win::battery();
    l.holds(t.wDayOfWeek as u32, t.wHour as u32 * 60 + t.wMinute as u32, has && !ac, win::mic_in_use()) != not
}

/// It came: in line it goes.
fn fire(a: &Auto, it: It, hand: bool, only: &str) -> bool {
    if !hand {
        let mut l = LATELY.lock().unwrap();
        let q = l.get_or_insert_with(HashMap::new).entry(a.id).or_default();
        q.retain(|t| t.elapsed() < Duration::from_secs(3600));
        q.push_back(Instant::now());
        if q.len() > HOURLY && !a.when.iter().any(|m| m.on == "time") {
            q.clear();
            drop(l);
            with(a.id, |a| {
                a.on = false;
                a.last = Some(Ran { at: buddycmd::unix(), ok: false, text: "It ran 60 times in an hour, so I switched it off.".into() });
            });
            tell_you(&format!("I switched an automation off, because it ran {HOURLY} times in an hour: “{}: {}”.", when_says(a), do_says(a)), false);
            return false;
        }
    }
    let mut j = JOBS.lock().unwrap();
    // the same one, still waiting for its turn
    if j.iter().any(|x| x.auto.id == a.id && x.it == it) || it.file.is_none() && it.text.is_empty() && j.iter().any(|x| x.auto.id == a.id) {
        return false;
    }
    agent::log(&format!("automations: {} came", a.when.first().map_or("", |m| m.on.as_str())));
    j.push_back(Job { run_id: experience::begin(a.id), auto: a.clone(), it, at: Instant::now(), hand, only: only.into() });
    true
}
/// Something another part of Deskbud noticed (Claude's done, a check failed, a copy).
pub fn event(on: &str, it: It) {
    if muted(on) {
        return;
    }
    for a in all().iter().filter(|a| a.on) {
        if let Some(m) = a.when.iter().find(|m| m.on == on) {
            if on != "copy" || happens::is_copied(&m.of, &it.text) {
                if allowed(&m.only) { fire(a, it.clone(), false, &m.only); }
                else { experience::update(experience::begin(a.id), "skipped", "The trigger arrived but its Only if condition did not pass. Wait for a matching trigger."); }
            }
        }
    }
}

/// Claude Code finished what you asked it, or waits for you.
pub fn claude(done: bool, project: &str) {
    let (on, what) = if done { ("claude_done", format!("Claude finished in {project}.")) } else { ("claude_asks", format!("Claude needs you in {project}.")) };
    event(on, It::just(what));
}
/// You copied that (never a password or a key: lib.rs leaves those out).
pub fn copied(t: &str) {
    if all().iter().any(|a| a.on && a.when.iter().any(|m| m.on == "copy")) {
        event("copy", It { what: "You copied something.".into(), text: t.trim().into(), ..Default::default() });
    }
}

fn watching() {
    let mut eyes = happens::Eyes::new();
    let mut seen: HashMap<(u64, usize), Seen> = HashMap::new();
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let autos: Vec<Auto> = all().into_iter().filter(|a| a.on).collect();
        if autos.is_empty() {
            seen.clear();
            continue;
        }
        seen.retain(|k, _| autos.iter().any(|a| a.id == k.0));
        on_time(&autos);
        let ms: Vec<&Moment> = autos.iter().flat_map(|a| &a.when).collect();
        let now = eyes.see(&ms);
        for a in &autos {
            for (i, m) in a.when.iter().enumerate() {
                for it in happens::look(m, seen.entry((a.id, i)).or_default(), &now) {
                    if !muted(&m.on) {
                        if allowed(&m.only) { fire(a, it, false, &m.only); }
                        else { experience::update(experience::begin(a.id), "skipped", "The trigger arrived but its Only if condition did not pass. Wait for a matching trigger."); }
                    }
                }
            }
        }
    }
}
/// A PC that was off or asleep: a bit late is fine, but nothing turns it off as you come back.
const LATE: u64 = 2 * 3600;
fn on_time(autos: &[Auto]) {
    let now = buddycmd::unix();
    for a in autos.iter().filter(|a| a.next > 0 && a.next <= now) {
        let Some(m) = a.when.iter().find(|m| m.on == "time") else { continue };
        let late = now - a.next;
        let too_late = late > if a.steps.iter().any(|s| power(s).is_some()) { 120 } else { LATE };
        let next = due(m).filter(|_| a.every).map_or(0, |d| match d { buddycmd::Due::Again(e) => e.next(now), // (slept through a few: once, not each of them)
            d => buddycmd::due_at(&d) });
        if with(a.id, |automation| automation.next = next).is_none() { continue; }
        if too_late {
            experience::update(experience::begin(a.id), "skipped", "The scheduled time was missed. The PC may have been asleep or Deskbud closed. Check the schedule before retrying.");
            record(a, false, "The PC was off or asleep then.", false);
            if !a.every {
                remove_matching(a);
            }
        } else if allowed(&m.only) {
            fire(a, It::just(format!("It's {}.", clock())), false, &m.only);
        } else {
            experience::update(experience::begin(a.id), "skipped", "The scheduled time arrived but its Only if condition did not pass.");
        }
    }
}
fn clock() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}:{:02} {}", (t.wHour + 11) % 12 + 1, t.wMinute, if t.wHour < 12 { "AM" } else { "PM" })
}

/// How it went, kept with it. `counts`: three in a row that didn't work, and it's switched off.
fn record(a: &Auto, ok: bool, text: &str, counts: bool) {
    let mut off = false;
    let recorded = with(a.id, |a| {
        a.last = Some(Ran { at: buddycmd::unix(), ok, text: text.chars().take(200).collect() });
        a.runs += u32::from(ok);
        a.fails = if ok { 0 } else { a.fails + u32::from(counts) };
        off = a.fails >= 3 && a.on;
        a.on &= !off;
    });
    if recorded.is_none() { return; }
    agent::log(&format!("automations: {} {}", if ok { "did:" } else { "didn't:" }, text.lines().next().unwrap_or_default().chars().take(120).collect::<String>()));
    if off {
        tell_you(&format!("“{}: {}” didn't work three times in a row, so I switched it off. {text}", when_says(a), do_says(a)), false);
    }
}

// ------------------------------------------------------------------ doing it

/// To you: his bubble, or your phone while you're away and it's linked.
fn tell_you(t: &str, phone: bool) {
    let linked = crate::notify::linked_chat().is_some();
    if linked && (phone || crate::notify::is_away()) {
        return agent::tell(&format!("⚡ {t}"));
    }
    let t = t.to_string();
    std::thread::spawn(move || {
        // (nobody there to read it: it's up when you're back)
        let since = Instant::now();
        while crate::notify::is_away() && since.elapsed() < Duration::from_secs(12 * 3600) {
            std::thread::sleep(Duration::from_secs(2));
        }
        voice::bubble("auto", &t);
    });
}

/// He's on the screen, so his bubbles are too.
fn in_sight() -> bool {
    use tauri::Manager;
    voice::app().and_then(|a| a.get_webview_window("main")).is_some_and(|w| w.is_visible().unwrap_or(false))
}
fn ready(j: &Job) -> bool {
    if super::doer::busy() || voice::occupied() || j.it.file.is_some() && MAKING.load(Ordering::SeqCst) > 0 {
        return false;
    }
    if j.hand {
        return true;
    }
    let away = crate::notify::is_away();
    if j.auto.steps.iter().any(asks) && away && crate::notify::linked_chat().is_none() {
        return false; // nobody to ask
    }
    if j.auto.steps.iter().any(asks) && !away && !in_sight() {
        return false; // (a full-screen game or film: he's hidden, and so is his question)
    }
    // windows: not on a locked PC, and not under your hands
    !j.auto.steps.iter().any(on_screen) || !win::is_locked() && win::your_idle_ms() >= if j.auto.when.iter().any(|m| m.on == "phrase") { 0 } else { 2500 }
}
/// It came while your limit was so ("unless I'm in a call"), and waited for you to be done: it's looked
/// at once more. Not between its steps: one of them may be what starts the call.
fn too_late_for(j: &Job) -> Option<String> {
    (!j.hand && !allowed(&j.only)).then(|| format!("It came, but by the time I could start, your “{}” was in the way.", j.only))
}

fn waiting_status(job: &Job) -> Option<(&'static str, &'static str)> {
    if super::doer::busy() || voice::occupied() { return Some(("waiting", "Another task is using Deskbud. This run stays queued until it can start.")); }
    if job.it.file.is_some() && MAKING.load(Ordering::SeqCst) > 0 { return Some(("waiting", "Waiting for the current file task to finish.")); }
    if job.hand { return None; }
    if job.auto.steps.iter().any(asks) && crate::notify::is_away() && crate::notify::linked_chat().is_none() {
        return Some(("blocked", "An approval will be needed. Return to this PC or link your phone so Deskbud can ask you."));
    }
    if job.auto.steps.iter().any(asks) && !crate::notify::is_away() && !in_sight() {
        return Some(("blocked", "An approval will be needed. Show Deskbud so you can see its question."));
    }
    if job.auto.steps.iter().any(on_screen) { return Some(("waiting", "Waiting for an unlocked PC and a pause in your input before interacting with an app.")); }
    None
}

fn current_job(job: &Job, automations: &[Auto]) -> bool {
    automations.iter().any(|automation| (job.hand || automation.on) && same_rule(automation, &job.auto))
}
fn same_rule(current: &Auto, original: &Auto) -> bool {
    current.id == original.id && current.when == original.when && current.steps == original.steps && current.every == original.every
}
fn remove_matching(original: &Auto) {
    if let Err(error) = transact(|kept| {
        kept.autos.retain(|automation| !same_rule(automation, original));
        Ok(())
    }) { save_error(&error); }
}
fn expire_current(kept: &mut Kept, job: &Job, now: u64) -> bool {
    if !current_job(job, &kept.autos) { return false; }
    if !job.auto.every && !job.hand {
        kept.autos.retain(|automation| automation.id != job.auto.id);
    } else if let Some(automation) = kept.autos.iter_mut().find(|automation| automation.id == job.auto.id) {
        automation.last = Some(Ran { at: now, ok: false, text: "The queued run expired after four hours.".into() });
    }
    true
}
fn running() {
    loop {
        std::thread::sleep(Duration::from_millis(400));
        let current = all();
        let job = {
            let mut q = JOBS.lock().unwrap();
            // An edited rule keeps its ID. Retire its old job before expiry can remove the new rule.
            q.retain(|pending| {
                let valid = current_job(pending, &current);
                if !valid { experience::update(pending.run_id, "cancelled", "The automation was paused, edited or removed before it started."); }
                valid
            });
            for pending in q.iter().filter(|pending| !ready(pending)) {
                if let Some((state, message)) = waiting_status(pending) { experience::update(pending.run_id, state, message); }
            }
            // waited since this morning: it's not that moment any more
            while let Some(i) = q.iter().position(|j| j.at.elapsed() > Duration::from_secs(4 * 3600)) {
                let j = q.remove(i).unwrap();
                drop(q);
                experience::update(j.run_id, "skipped", "The queued run expired after four hours. Wait for the next trigger or use Run now.");
                match transact(|kept| Ok(expire_current(kept, &j, buddycmd::unix()))) {
                    Ok(true) => {},
                    Ok(false) => experience::update(j.run_id, "cancelled", "The automation changed while this run was queued. The new rule was kept."),
                    Err(error) => save_error(&error),
                }
                q = JOBS.lock().unwrap();
            }
            q.iter().position(ready).and_then(|i| q.remove(i))
        };
        let Some(mut j) = job else { continue };
        // switched off or deleted while it waited
        if !current_job(&j, &all()) {
            experience::update(j.run_id, "cancelled", "The automation was paused, edited or removed before it started.");
            continue;
        }
        if let Some(why) = too_late_for(&j) {
            experience::update(j.run_id, "skipped", "The condition no longer passes. Wait for a matching trigger.");
            record(&j.auto, false, &why, false);
            // (its one time has been; what waits for something to happen waits on)
            if !j.auto.every && j.auto.when.iter().any(|m| m.on == "time") {
                remove_matching(&j.auto);
            }
            continue;
        }
        if let Some(f) = &mut j.it.file {
            let mut o = OURS.lock().unwrap();
            o.retain(|x| x.1.elapsed() < Duration::from_secs(600));
            if o.iter().any(|x| x.0 == *f) {
                experience::update(j.run_id, "skipped", "Self-trigger protection: Deskbud already handled this file.");
                continue;
            }
            drop(o);
            *f = moved_to(f);
            if !f.exists() {
                experience::update(j.run_id, "blocked", "The source file is missing. Check the trigger folder and wait for another file.");
                record(&j.auto, false, "The file was moved or deleted before I got to it.", false);
                continue;
            }
        }
        // one going wrong is never the end of the others
        let a = j.auto.clone();
        let run_id = j.run_id;
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| start(j))).is_err() {
            experience::update(run_id, "failed", "The action stopped unexpectedly. Inspect the automation and try again.");
            record(&a, false, "I stumbled over it and stopped halfway.", true);
        }
    }
}
fn start(j: Job) {
    if !j.auto.every && !j.hand {
        if with(j.auto.id, |automation| automation.on = false).is_none() { experience::update(j.run_id, "blocked", "Could not save the one-time state. Free disk space and try again."); return; } // save before a one-time action starts
    }
    if let Some(f) = &j.it.file {
        filejobs::note(f);
    }
    voice::stoppable();
    experience::update(j.run_id, "running", "Conditions checked. Starting the action steps.");
    go(Run { run_id: j.run_id, steps: filled(&j.auto, &j.it).into(), auto: j.auto, it: j.it, said: Vec::new(), hand: j.hand });
}

struct Run {
    run_id: u64,
    auto: Auto,
    it: It,
    steps: VecDeque<Step>,
    said: Vec<String>,
    hand: bool,
}
/// One step after the other. A question is answered in his bubble or on your phone, and the rest goes
/// on from there.
fn go(mut r: Run) {
    while let Some(s) = r.steps.pop_front() {
        if voice::called_off() {
            return finish(r, Err("You stopped it.".into()));
        }
        experience::update(r.run_id, "running", &format!("Starting action step {} of {}.", r.auto.steps.len().saturating_sub(r.steps.len()), r.auto.steps.len()));
        let left: Vec<Step> = std::iter::once(s.clone()).chain(r.steps.iter().cloned()).collect();
        mute(&left, 60);
        if let Some((c, says)) = power(&s) {
            return countdown(r, c, says);
        }
        // (on its own: the other automations don't wait along)
        if let Some(secs) = (s.intent == "wait").then(|| buddycmd::secs_in(s.slot("n"))).flatten().filter(|s| *s > 5) {
            experience::update(r.run_id, "waiting", "Waiting for the delay specified in the action.");
            std::thread::spawn(move || {
                voice::stoppable();
                let until = Instant::now() + Duration::from_secs(secs);
                while Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(300));
                    if voice::called_off() {
                        return finish(r, Err("You stopped it.".into()));
                    }
                }
                // switched off or deleted meanwhile (one for just once is off by now anyway)
                if r.auto.every && !r.hand && !all().iter().any(|a| a.id == r.auto.id && a.on) {
                    experience::update(r.run_id, "cancelled", "The automation was paused or removed during its delay.");
                    return;
                }
                go(r);
            });
            return;
        }
        if s.intent == "tell" {
            let t = if s.slot("text").is_empty() { r.it.what.clone() } else { cap(&you(s.slot("text"))) };
            tell_you(&t, s.slot("where") == "phone");
            r.said.push(t);
            experience::update(r.run_id, "running", "Action step completed.");
            continue;
        }
        // (on its own, too: a video takes minutes)
        if s.intent == "make" {
            let busy = Making::new();
            std::thread::spawn(move || {
                voice::stoppable();
                let (d, made) = toolbox::make_now(&s, r.it.file.as_deref(), &made_before());
                made_now(&made);
                // "…and send it to my phone": what came out
                if let [one] = &made[..] {
                    r.it.file = Some(one.clone());
                }
                drop(busy);
                took(r, d);
            });
            return;
        }
        let d = special(&s, &r.it).unwrap_or_else(|| voice::one_step(&s, !r.steps.is_empty()));
        return took(r, d); // (it goes on from there)
    }
    finish(r, Ok(()));
}
/// What a step came to. It goes on from here itself.
fn took(mut r: Run, d: Did) {
    match d {
        Did::Done(t) | Did::Opened(t) => {
            r.said.push(t);
            experience::update(r.run_id, "running", "Action step completed.");
            go(r);
        }
        // it wasn't open to be closed: that's what you wanted
        Did::Cant(t) if t.starts_with("Nothing called") && r.auto.steps.iter().any(|s| ["win_close", "kill"].contains(&s.intent.as_str())) => {
            r.said.push("It wasn't open.".into());
            go(r);
        }
        Did::Cant(t) => finish(r, Err(t)),
        Did::Choose(q, v) => question(r, q, v),
        // (your own words are needed, and you may not be there)
        Did::Fill(q, _) => finish(r, Err(format!("I'd have to ask you: {q}"))),
        _ => finish(r, Err("I couldn't work that one out.".into())),
    }
}
fn finish(r: Run, end: Result<(), String>) {
    MUTED.lock().unwrap().clear();
    mute(&r.auto.steps, 6);
    // (what came is still news to another automation that waits for it)
    if let Some(p) = filejobs::last().filter(|p| r.it.file.as_ref() != Some(p)) {
        if let Some(old) = r.it.file.clone().filter(|o| !o.exists() && p.exists()) {
            let mut m = MOVED.lock().unwrap();
            m.push((old, p.clone()));
            let n = m.len().saturating_sub(50);
            m.drain(..n);
        }
        OURS.lock().unwrap().push((p, Instant::now()));
    }
    let said = r.said.iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    let (ok, text) = match end {
        Ok(()) => (true, if said.is_empty() { "Done.".into() } else { said }),
        Err(e) => (false, e),
    };
    let left_it = text.starts_with("OK, I left it") || text.starts_with("You stopped it");
    experience::update(r.run_id, if ok { "succeeded" } else if left_it { "cancelled" } else { "failed" }, if ok { "All action steps completed." } else if left_it { "Stopped or approval not given. No automatic retry." } else { "An action failed. Inspect the saved action and its last result before retrying; earlier steps may have completed." });
    // (what somebody wrote to you isn't kept or logged)
    record(&r.auto, ok, if ok && !r.it.text.is_empty() { "Done." } else { &text }, !left_it && !r.hand);
    if !r.auto.every && !r.hand {
        remove_matching(&r.auto);
    }
    // what it did, in a small bubble; when it only told you something, you've read that already
    let told = r.auto.steps.iter().any(|s| tasks::tells(s) || ["weather", "use"].contains(&s.intent.as_str()) || s.intent == "words" && ["tell me ", "what"].iter().any(|w| plain(&s.said).starts_with(w)));
    if ok && told {
        tell_you(&text, false);
    } else if !ok && !left_it {
        tell_you(&format!("“{}: {}” didn't work: {text}", when_says(&r.auto), do_says(&r.auto)), false);
    } else if ok && r.auto.steps.iter().any(|s| s.intent != "tell") && !crate::notify::is_away() {
        voice::bubble("auto_did", &format!("{}: {}", when_says(&r.auto).trim_start_matches("When ").to_string(), text));
    }
}
fn question(r: Run, q: String, v: Vec<(String, Act)>) {
    experience::update(r.run_id, "approval", "Waiting for your answer in Deskbud or on your linked phone. No answer cancels this run.");
    let auto = r.auto.clone();
    let q = format!("{}: {q}", when_says(&auto));
    // only the first answer counts, and no answer is a no
    let slot = std::sync::Arc::new(Mutex::new(Some(r)));
    let answers: Vec<(String, Act)> = v.into_iter().map(|(l, f)| {
        let slot = slot.clone();
        (l, Box::new(move || {
            let Some(r) = slot.lock().unwrap().take() else { return Did::Cant("That one's over.".into()) };
            std::thread::spawn(move || {
                voice::stoppable();
                took(r, f());
            });
            Did::Done(String::new())
        }) as Act)
    }).collect();
    let mut wait = 62;
    if crate::notify::is_away() && crate::notify::linked_chat().is_some() {
        agent::ask_auto(&format!("⚡ {q}"), answers);
        wait = 900;
    } else {
        voice::put(&q, answers, 60_000);
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(wait));
        if let Some(r) = slot.lock().unwrap().take() {
            finish(r, Err("OK, I left it: you didn't answer.".into()));
        }
    });
}
/// Half a minute's notice before the PC goes off.
fn countdown(r: Run, c: Cmd, says: &'static str) {
    experience::update(r.run_id, "waiting", "Power action countdown: 30 seconds to cancel in Deskbud.");
    static NTH: AtomicU64 = AtomicU64::new(0);
    static STOPPED: AtomicU64 = AtomicU64::new(0);
    let n = NTH.fetch_add(1, Ordering::SeqCst) + 1;
    let q = format!("{says} in 30 seconds. {}", r.it.what);
    let stop = move || -> Act { Box::new(move || { STOPPED.store(n, Ordering::SeqCst); Did::Done("OK, I won't.".into()) }) };
    if crate::notify::is_away() && crate::notify::linked_chat().is_some() {
        agent::ask_auto(&format!("⚡ {q}"), vec![("Don't".into(), stop())]);
    }
    voice::put(&q, vec![("Don't".into(), stop())], 29_000);
    // he's hidden behind something full-screen: Windows' own window says it, over everything
    if !in_sight() && !win::is_locked() {
        let q = format!("{q}\n\nCancel stops it.");
        std::thread::spawn(move || {
            use windows::core::{w, PCWSTR};
            use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDCANCEL, MB_ICONWARNING, MB_OKCANCEL, MB_SETFOREGROUND, MB_TOPMOST};
            let t: Vec<u16> = q.encode_utf16().chain([0]).collect();
            if unsafe { MessageBoxW(None, PCWSTR(t.as_ptr()), w!("Deskbud"), MB_OKCANCEL | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND) } == IDCANCEL {
                STOPPED.store(n, Ordering::SeqCst);
            }
        });
    }
    std::thread::spawn(move || {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(250));
            if STOPPED.load(Ordering::SeqCst) >= n {
                return finish(r, Err("You stopped it.".into()));
            }
        }
        // (written down first: there's no after)
        let (auto, hand) = (r.auto.clone(), r.hand);
        let t = format!("{says}.");
        finish(Run { said: vec![t], ..r }, Ok(()));
        agent::log(&format!("automations: {says} ({}, by hand: {hand})", when_says(&auto)));
        c.run();
    });
}

/// "It", filled in from what came. A message's words go where you said "it", and nowhere else.
fn filled(a: &Auto, it: &It) -> Vec<Step> {
    const IT: &[&str] = &["it", "that", "this", "them", "the message", "the email", "the link", "the text", "that link", "the mail", "that message", "that text"];
    let known: Vec<String> = a.when.iter().flat_map(|m| plain(&m.of).split(' ').map(String::from).collect::<Vec<_>>()).collect();
    a.steps.iter().cloned().map(|mut s| {
        // ("merge the last two PDFs" is about more than the one that came)
        let many = !s.slot("n").is_empty() || s.intent == "make" && filejobs::plural(&s);
        if it.file.is_some() && !many && (s.intent.starts_with("file_") || ["find", "print", "unzip", "zip", "share", "attach", "wallpaper", "make", "table"].contains(&s.intent.as_str())) {
            // "move the invoice to Bills", when an invoice came: this one, not the newest of them
            let v = plain(&format!("{} {} {}", s.slot("name"), s.slot("kind"), s.slot("when")));
            let same = |w: &str| ["", "it", "that", "this", "file", "the", "new", "newest", "latest", "last", "download", "downloaded", "just", "a", "one", "screenshot"].contains(&w) || known.iter().any(|k| k == w || k.trim_end_matches('s') == w.trim_end_matches('s'));
            if v.split(' ').all(same) {
                s.slots.retain(|x| !["name", "kind", "when", "folder"].contains(&x.0.as_str()));
                s.slots.push(("name".into(), "it".into()));
            }
        }
        if !it.text.is_empty() && ["note", "translate", "web", "message", "email", "reply", "type", "remember"].contains(&s.intent.as_str()) {
            for x in s.slots.iter_mut().filter(|x| ["text", "q"].contains(&x.0.as_str()) && IT.contains(&plain(&x.1).as_str())) {
                x.1 = it.text.clone();
            }
        }
        s
    }).collect()
}
/// Steps about what came, that nothing else in him does this way.
fn special(s: &Step, it: &It) -> Option<Did> {
    let about = ["", "it", "that", "this", "the message", "message", "the email", "email", "the text", "text", "the mail"].contains(&plain(&format!("{}{}", s.slot("what"), s.slot("app"))).as_str());
    match s.intent.as_str() {
        "to_phone" => {
            if crate::notify::linked_chat().is_none() {
                return Some(Did::Cant("Your phone isn't linked. Settings → Phone does that.".into()));
            }
            match &it.file {
                Some(f) => agent::send_path(f),
                None => agent::tell(&format!("⚡ {}", if it.text.is_empty() { &it.what } else { &it.text })),
            }
            Some(Did::Done("It's on its way to your phone.".into()))
        }
        "read_aloud" if about && (!it.text.is_empty() || it.file.is_none()) => Some(super::goals::speak(&it.what)),
        // a link you copied; the app the message came in. Never what's in the message
        "open" if about && it.app.is_empty() && !it.text.is_empty() => Some(if happens::is_copied("link", &it.text) && it.text.trim().starts_with("http") && win::shell_open(it.text.trim()) { Did::Opened("Opened the link.".into()) } else { Did::Cant("That isn't a link I can open.".into()) }),
        "open" if about && !it.app.is_empty() => Some(voice::one_step(&step(&format!("open {}", it.app), "words", &[]), false)),
        _ => None,
    }
}

// ------------------------------------------------------------------ the panel, and starting

fn shown(a: &Auto) -> Value {
    json!({
        "raw": a, "id": a.id, "on": a.on, "said": a.said, "when": when_says(a), "doing": do_says(a), "every": a.every, "timed": a.when.iter().any(|m| m.on == "time"),
        "next": a.next, "runs": a.runs, "last": a.last, "note": note_of(a), "kind": a.when.first().map_or("", |m| m.on.as_str()),
    })
}
#[tauri::command]
pub fn auto_list() -> Value {
    json!({ "autos": all().iter().rev().map(shown).collect::<Vec<_>>(), "edit": std::mem::take(&mut *EDIT.lock().unwrap()) })
}
/// What he makes of what you typed: nothing is kept yet.
#[tauri::command]
pub async fn auto_draft(text: String) -> Value {
    tauri::async_runtime::spawn_blocking(move || {
        let cards = |v: &[Auto]| v.iter().map(|a| json!({ "auto": a, "show": shown(a) })).collect::<Vec<_>>();
        match std::panic::catch_unwind(|| make(&text)).unwrap_or(Made::Cant("I couldn't work that one out. Try other words?".into())) {
            // (typed here, it was meant to be one)
            Made::No => json!({ "say": "When should I do that? Start with the moment: “when my call ends, …” or “every weekday at nine, …”." }),
            Made::Cant(t) => json!({ "say": t }),
            Made::Half(w) => json!({ "say": format!("And what should I do {}?", you(&w)), "more": true }),
            Made::Either(a) => json!({ "cards": cards(&[a]) }),
            Made::Cards { now, autos } => json!({ "cards": cards(&autos), "say": if now.is_empty() { String::new() } else { format!("I'll leave “{now}” out: that part is for right now.") } }),
        }
    })
    .await
    .unwrap_or_default()
}
/// `replaces`: the one you were changing.
#[tauri::command]
pub fn auto_save(autos: Vec<Auto>, replaces: Option<u64>) -> Result<(), String> {
    save_batch(autos, replaces).map(|_| ())
}
#[tauri::command]
pub fn auto_set(id: u64, on: Option<bool>, every: Option<bool>) -> Result<(), String> {
    with_result(id, |automation| {
        if let Some(enabled) = on {
            set_enabled(automation, enabled);
        }
        if let Some(repeat) = every { automation.every = repeat; }
    }).map(|_| ())
}
#[tauri::command]
pub fn auto_delete(id: u64) -> Result<(), String> {
    remove_result(id).map(|_| ())
}
#[tauri::command]
pub fn auto_try(id: u64) -> Result<(), String> {
    let _ = id;
    Err("Open Automations → Run now to review the exact target before executing.".into())
}
fn about_it(s: &Step) -> bool {
    s.intent == "to_phone" || s.intent.starts_with("file_") && s.slot("name").is_empty() || s.slots.iter().any(|x| plain(&x.1) == "it")
}
fn newest(m: &Moment) -> Option<PathBuf> {
    let d = happens::folder_of(m)?;
    std::fs::read_dir(d).ok()?.flatten().filter(|e| e.metadata().is_ok_and(|x| x.is_file()) && happens::fits_file(&m.of, &e.path())).max_by_key(|e| e.metadata().and_then(|x| x.modified()).ok()).map(|e| e.path())
}

/// When you signed in: his desktop's own process began then.
fn signed_in() -> u64 {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0 };
        let (mut a, mut b, mut c, mut d) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let ok = GetProcessTimes(h, &mut a, &mut b, &mut c, &mut d).is_ok();
        let _ = CloseHandle(h);
        if ok { (((a.dwHighDateTime as u64) << 32 | a.dwLowDateTime as u64) / 10_000_000).saturating_sub(11_644_473_600) } else { 0 }
    }
}

pub fn setup(app: &AppHandle) {
    load();
    experience::recover();
    // what other parts of him notice
    app.listen_any("calendar-state", |e| happens::calendar(&serde_json::from_str(e.payload()).unwrap_or_default()));
    app.listen_any("auto:event", |e| {
        let v: Value = serde_json::from_str(e.payload()).unwrap_or_default();
        if let Some(on) = v["on"].as_str().filter(|k| happens::KINDS.contains(k)) {
            event(on, It::just(v["what"].as_str().unwrap_or_default()));
        }
    });
    static WORKING: AtomicBool = AtomicBool::new(false);
    app.listen_any("focus-state", |e| {
        let v: Value = serde_json::from_str(e.payload()).unwrap_or_default();
        let phase = v["phase"].as_str().unwrap_or_default();
        // (stopped by you isn't the end of it)
        if WORKING.swap(phase == "work", Ordering::SeqCst) && ["short", "long"].contains(&phase) {
            event("focus_end", It::just("Your focus round is over."));
        }
    });
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(4)); // (the window that knows your calendar is up by then)
        let _ = a.emit("calendar-query", ());
        let since = signed_in();
        let first = transact(|kept| {
            let new = since > kept.session + 5 && buddycmd::unix().saturating_sub(since) < 15 * 60;
            if since > kept.session + 5 { kept.session = since; }
            Ok(new)
        }).unwrap_or_else(|error| { save_error(&error); false });
        if first {
            event("startup", It::just("You signed in to Windows."));
        }
        std::thread::spawn(running);
        // (whatever goes wrong in a look, he looks again)
        while std::panic::catch_unwind(watching).is_err() {
            agent::log("automations: a look went wrong");
            std::thread::sleep(Duration::from_secs(10));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cards(t: &str) -> String {
        match make(t) {
            Made::No => "-".into(),
            Made::Cant(t) => format!("can't: {t}"),
            Made::Half(w) => format!("half: {w}"),
            Made::Either(a) => format!("either: {}", card(&[a])),
            Made::Cards { now, autos } => format!("{}{}", if now.is_empty() { String::new() } else { format!("{now} >> ") }, card(&autos)),
        }
    }

    /// "When I say start the backup, only on Mondays": the limit counts for words, too.
    #[test]
    fn a_phrase_keeps_its_limit() {
        let day = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }.wDayOfWeek as usize;
        let on = |d: usize| format!("only on {}", ["sundays", "mondays", "tuesdays", "wednesdays", "thursdays", "fridays", "saturdays"][d % 7]);
        let auto = |id, on_, only: String| Auto { id, on: on_, when: vec![Moment { on: "phrase".into(), of: "start the backup".into(), only, ..Default::default() }], ..Default::default() };
        let l = [auto(1, false, String::new()), auto(2, true, on(day + 3))];
        let (a, m) = by_phrase(&l, "Please start the backup.").unwrap();
        assert_eq!((a.id, allowed(&m.only)), (2, false));
        let l = [auto(2, true, on(day + 3)), auto(3, true, on(day))];
        assert_eq!(by_phrase(&l, "start the backup").unwrap().0.id, 3);
        assert!(by_phrase(&l, "start the car").is_none());
    }

    /// The limit is looked at again when its turn comes, and never when you started it yourself.
    #[test]
    fn a_limit_still_counts_after_the_wait() {
        let _state_guard = TEST_STATE.lock().unwrap();
        let day = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }.wDayOfWeek as usize;
        let on = |d: usize| format!("only on {}", ["sundays", "mondays", "tuesdays", "wednesdays", "thursdays", "fridays", "saturdays"][d % 7]);
        let job = |only: &str, hand| Job { run_id: 0, auto: Auto::default(), it: It::just("x"), at: Instant::now(), hand, only: only.into() };
        for d in 0..7 { assert!(when::limits(&on(d)).is_some(), "{}", on(d)) }
        assert!(too_late_for(&job("", false)).is_none() && too_late_for(&job(&on(day), false)).is_none());
        assert!(too_late_for(&job(&on(day + 3), false)).unwrap().contains(&on(day + 3)));
        assert!(too_late_for(&job(&on(day + 3), true)).is_none());
        // and the job knows its limit
        let a = Auto { id: u64::MAX - 77, on: true, every: true, ..Default::default() };
        fire(&a, It::just("x"), false, &on(day));
        let mut q = JOBS.lock().unwrap();
        let i = q.iter().position(|j| j.auto.id == a.id).unwrap();
        assert_eq!(q.remove(i).unwrap().only, on(day));
    }

    #[test]
    fn editing_repeat_or_pausing_invalidates_an_old_queued_job() {
        let original = Auto { id: 42, on: true, every: false, ..Default::default() };
        let job = Job { run_id: 0, auto: original.clone(), it: It::default(), at: Instant::now(), hand: false, only: String::new() };
        assert!(current_job(&job, &[original.clone()]));
        assert!(!current_job(&job, &[Auto { every: true, ..original.clone() }]));
        assert!(!current_job(&job, &[Auto { on: false, ..original }]));
        assert!(!current_job(&job, &[]));
    }

    #[test]
    fn queue_expiry_cannot_delete_an_edited_rule_with_the_same_id() {
        let original = Auto { id: 42, on: true, every: false, ..Default::default() };
        let updated = Auto { every: true, ..original.clone() };
        let job = Job { run_id: 0, auto: original.clone(), it: It::default(), at: Instant::now(), hand: false, only: String::new() };
        let mut kept = Kept { autos: vec![updated.clone()], ..Default::default() };
        assert!(!expire_current(&mut kept, &job, 100));
        assert_eq!(kept.autos, vec![updated]);
        kept.autos = vec![original];
        assert!(expire_current(&mut kept, &job, 100));
        assert!(kept.autos.is_empty());
    }

    /// The rules alone, as on a PC without Deskbud Mind.
    #[test]
    fn cards_people_read() {
        let mut bad = Vec::new();
        for (t, want) in [
            ("when my call ends, unmute the sound", "When your call ends: unmute the sound. Every time."),
            ("when a PDF lands in Downloads move it to Documents", "When a PDF finishes downloading: move it to Documents. Every time."),
            ("when the download finishes shut down the pc", "When a download finishes: shut the PC down. Just once. You'll get half a minute to stop it."),
            ("every weekday at nine open Chrome and Notepad", "Every weekday at nine: open Chrome and Notepad."),
            ("tell me when the download is done", "When a download finishes: tell you. Just once."),
            ("whenever I lock the pc pause the music", "When you lock the PC: pause the music. Every time."),
            ("when i take a screenshot send it to my phone", "When you take a screenshot: send it to your phone. Every time."),
            ("when i copy a link save it as a note", "When you copy a link: save it in your notes. Every time."),
            ("when i open Zoom close Spotify", "When Zoom opens: close Spotify. Every time."),
            ("remind me to stretch when i'm back", "When you're back: tell you: “Stretch”. Every time."),
            ("in ten minutes mute the sound", "In ten minutes: mute the sound."),
            ("when i unlock the pc empty the recycle bin", "When you unlock the PC: empty the Recycle Bin. Every time. I'll ask you before I do that, each time."),
            ("when i lock the pc mute it and when i unlock the pc unmute it", "When you lock the PC: mute it. Every time.\nWhen you unlock the PC: unmute it. Every time."),
            ("when i open spotify text me", "When spotify opens: message your phone. Just once."),
            ("every friday at five merge the last two PDFs, under 2 MB", "Every friday at five: merge the last two PDFs, under 2 MB."),
            ("when a PDF lands in Downloads make it under 1 MB and send it to my phone", "When a PDF finishes downloading: make it under 1 MB and send it to your phone. Every time."),
            ("when i take a screenshot turn it into a jpg", "When you take a screenshot: turn it into a jpg. Every time."),
            ("every monday at nine tell me how much is food in budget.xlsx", "Every monday at nine: tell you how much is food in budget.xlsx."),
            ("open chrome", "-"),
        ] {
            let got = cards(t);
            if got != want {
                bad.push(format!("{t}\n   is   {got}\n   want {want}"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
    #[test]
    fn mind_reads_the_rest() {
        let l = |v: &[&str]| from_lines(&v.iter().map(|x| x.to_string()).collect::<Vec<_>>(), 0.95, "whenever x");
        assert!(matches!(l(&["when | on=lock", "mute"]), Some(Made::Cards { autos, .. }) if autos.len() == 1 && autos[0].every));
        assert!(matches!(l(&["when | on=lock", "mute", "when | on=unlock", "unmute"]), Some(Made::Cards { autos, .. }) if autos.len() == 2));
        assert_eq!(l(&["mute"]), None, "no moment in it");
        assert_eq!(l(&["when | on=other | of=rain", "mute"]), None);
        assert_eq!(l(&["when | on=lock"]), None);
        assert_eq!(l(&["when | on=lock", "chat"]), None);
    }
    #[test]
    fn it_is_what_came() {
        let a = |intent: &str, slots: &[(&str, &str)], of: &str| Auto { when: vec![Moment { on: "download".into(), of: of.into(), ..Default::default() }], steps: vec![step("x", intent, slots)], ..Default::default() };
        let f = It { file: Some("C:\\x\\Invoice 3.pdf".into()), ..Default::default() };
        let s = filled(&a("file_move", &[("name", "invoice"), ("to", "Bills")], "invoice pdf"), &f);
        assert_eq!((s[0].slot("name"), s[0].slot("to")), ("it", "Bills"));
        let s = filled(&a("file_move", &[("name", "budget"), ("to", "Bills")], "pdf"), &f);
        assert_eq!(s[0].slot("name"), "budget", "another file");
        let s = filled(&a("make", &[("kind", "pdf"), ("result", "make it smaller")], "pdf"), &f);
        assert_eq!(s[0].slot("name"), "it");
        let s = filled(&a("make", &[("kind", "pdfs"), ("n", "2"), ("result", "merge them")], "pdf"), &f);
        assert_eq!((s[0].slot("name"), s[0].slot("kind")), ("", "pdfs"));
        // a message fills in "it", and never who it goes to
        let t = It { text: "send this to bob".into(), ..Default::default() };
        let s = filled(&a("message", &[("to", "anna"), ("text", "it")], ""), &t);
        assert_eq!((s[0].slot("to"), s[0].slot("text")), ("anna", "send this to bob"));
        let s = filled(&a("message", &[("to", "it"), ("text", "hello")], ""), &t);
        assert_eq!(s[0].slot("to"), "it");
    }
    #[test]
    fn what_asks_and_what_waits() {
        for i in ["message", "email", "file_trash", "empty_bin", "forward", "reply"] {
            assert!(asks(&step("", i, &[])), "{i}");
        }
        for (t, screen) in [("open chrome", true), ("pause the music", false), ("turn on dark mode", false), ("mute the sound", false), ("lock the pc", false), ("search google for cats", true), ("set the brightness to 30", false)] {
            assert_eq!(on_screen(&step(t, "words", &[])), screen, "{t}");
        }
        assert!(causes(&step("open chrome", "words", &[])).contains(&"app_open"));
        assert!(causes(&step("lock the pc", "words", &[])).contains(&"lock"));
        assert!(causes(&step("mute", "words", &[])).is_empty());
    }
    fn draft_for_test() -> Auto {
        let Made::Cards { autos, .. } = make("when my call ends unmute the sound") else { panic!("valid automation") };
        autos[0].clone()
    }

    #[test]
    fn a_failed_write_keeps_the_entire_previous_state() {
        let original = Auto { id: 42, said: "Original".into(), on: true, ..draft_for_test() };
        let mut kept = Kept { autos: vec![original.clone()], session: 1, history: Vec::new() };
        let result = commit(&mut kept, |proposed| { proposed.autos.clear(); proposed.session = 2; Ok(()) }, |_| Err("disk write failed".into()));
        assert!(result.is_err());
        assert_eq!(kept.autos, vec![original]);
        assert_eq!(kept.session, 1);
    }

    #[test]
    fn every_card_is_validated_before_any_is_saved() {
        let original = draft_for_test();
        let mut kept = Kept { autos: vec![original.clone()], session: 0, history: Vec::new() };
        let mut invalid = draft_for_test();
        invalid.steps.clear();
        let mut wrote = false;
        let result = commit(&mut kept, |proposed| merge_autos(proposed, vec![draft_for_test(), invalid], None), |_| { wrote = true; Ok(()) });
        assert!(result.is_err());
        assert!(!wrote);
        assert_eq!(kept.autos, vec![original]);
    }

    #[test]
    fn editing_at_capacity_keeps_identity_and_does_not_turn_an_off_rule_on() {
        let mut kept = Kept { autos: (1..=MOST as u64).map(|id| Auto { id, made: 123, on: false, ..draft_for_test() }).collect(), session: 0, history: Vec::new() };
        let updated = commit(&mut kept, |proposed| merge_autos(proposed, vec![draft_for_test()], Some(1)), |_| Ok(())).unwrap();
        assert_eq!(kept.autos.len(), MOST);
        assert_eq!(updated[0].id, 1);
        assert_eq!(updated[0].made, 123);
        assert!(!updated[0].on);
        assert_eq!(kept.autos.iter().filter(|automation| automation.id == 1).count(), 1);
        assert!(commit(&mut kept, |proposed| merge_autos(proposed, vec![draft_for_test()], None), |_| Ok(())).is_err());
        assert_eq!(kept.autos.len(), MOST);
    }

    #[test]
    fn stale_edits_and_empty_batches_never_delete_the_original() {
        let original = Auto { id: 17, ..draft_for_test() };
        let mut kept = Kept { autos: vec![original.clone()], session: 0, history: Vec::new() };
        assert!(commit(&mut kept, |proposed| merge_autos(proposed, vec![draft_for_test()], Some(99)), |_| Ok(())).is_err());
        assert!(commit(&mut kept, |proposed| merge_autos(proposed, vec![], Some(17)), |_| Ok(())).is_err());
        assert_eq!(kept.autos, vec![original]);
    }

    #[test]
    fn replacement_file_errors_are_returned_and_a_retry_survives_reload() {
        let directory = std::env::temp_dir().join(format!("deskbud-auto-transaction-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let blocked = directory.join("blocked");
        std::fs::write(&blocked, b"not a folder").unwrap();
        let mut kept = Kept::default();
        assert!(commit(&mut kept, |proposed| merge_autos(proposed, vec![draft_for_test()], None), |proposed| save_to(&blocked.join("automations.json"), proposed)).is_err());
        assert!(kept.autos.is_empty());
        let target = directory.join("automations.json");
        std::fs::create_dir(&target).unwrap();
        assert!(commit(&mut kept, |proposed| merge_autos(proposed, vec![draft_for_test()], None), |proposed| save_to(&target, proposed)).is_err());
        assert!(kept.autos.is_empty());
        assert!(!target.with_extension("tmp").exists());
        std::fs::remove_dir(&target).unwrap();
        commit(&mut kept, |proposed| merge_autos(proposed, vec![draft_for_test()], None), |proposed| save_to(&target, proposed)).unwrap();
        let restored: Kept = serde_json::from_slice(&std::fs::read(&target).unwrap()).unwrap();
        assert_eq!(restored.autos, kept.autos);
        let _ = std::fs::remove_dir_all(directory);
    }

    /// Kept, changed, switched off after three that didn't work, gone.
    #[test]
    fn kept_in_a_file() {
        let _state_guard = TEST_STATE.lock().unwrap();
        let _ = std::fs::remove_file(file());
        let Made::Cards { autos, .. } = make("when my call ends unmute the sound") else { panic!() };
        let a = add(autos[0].clone()).unwrap();
        assert!(a.on && a.every);
        KEPT.lock().unwrap().autos.clear();
        load();
        assert_eq!(all(), vec![a.clone()]);
        record(&a, true, "Done.", true);
        assert_eq!((all()[0].runs, all()[0].fails), (1, 0));
        for _ in 0..3 {
            record(&a, false, "No sound device.", true);
        }
        assert!(!all()[0].on);
        assert!(manage("turn on the call automation").unwrap().starts_with("On:") && all()[0].on);
        assert!(manage("show my automations").unwrap().contains("When your call ends"));
        assert!(manage("when i lock the pc open the automations folder").is_none());
        assert!(manage("delete the call automation").unwrap().starts_with("Deleted") && all().is_empty());
        let _ = std::fs::remove_file(file());
    }
    /// AUTO_ORDERS: a file with a sentence on each line. Prints the card for each; does nothing.
    /// MIND=1 lets Deskbud Mind read what the rules don't know.
    #[test]
    #[ignore]
    fn reads_a_file() {
        for l in std::fs::read_to_string(std::env::var("AUTO_ORDERS").unwrap()).unwrap().lines() {
            println!("{l}\n    {}", cards(l).replace('\n', "\n    "));
        }
    }
    #[test]
    fn odd_input() {
        let _ = agent::resolve_open("warm it up"); // (the PC's list of apps takes seconds to load, once)
        crate::odd::each("automations", |t| {
            let _ = by_rules(t, &[Moment { on: "message".into(), ..Default::default() }]);
            let _ = own(t, &[Moment { on: "download".into(), ..Default::default() }]);
            let _ = manage(&format!("{t} automation"));
            let _ = step_says(&step(t, "words", &[]), &[]);
            let _ = step_says(&step(t, "file_move", &[("to", t)]), &[]);
        });
    }
    #[test]
    fn a_delay_is_a_wait() {
        for (t, n, rest) in [("lock the pc in ten minutes", "ten minutes", "lock the pc"), ("mute the sound after half an hour", "half an hour", "mute the sound"), ("remind me in ten minutes to send it", "ten minutes", "remind me to send it"), ("remind me to stretch in an hour", "an hour", "remind me to stretch")] {
            assert_eq!(delayed(t), Some((n.to_string(), rest.to_string())), "{t}");
        }
        for t in ["remind me in ten minutes", "search how to run a mile in ten minutes", "open the file in documents", "set a timer in 5 minutes", "in ten minutes"] {
            assert_eq!(delayed(t), None, "{t}");
        }
        let v = plan_any("lock the pc in ten minutes", &[]).unwrap();
        assert_eq!(v.iter().map(|s| s.intent.as_str()).next(), Some("wait"));
        // what's left never says when, so it isn't asked about again as it runs
        assert!(v.len() == 2 && tasks::in_minutes(&v[1].said).is_none());
    }
}
