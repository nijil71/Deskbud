//! Alerts on your phone, through Telegram: battery low, charger unplugged, fully charged.
//!
//! You make your own bot with @BotFather and paste its token; Deskbud then shows a one-time
//! t.me/<bot>?start=<code> link. Pressing Start sends "/start <code>" to the bot, and the chat it
//! came from is the one alerts go to. The code is what makes that safe: someone else pressing
//! Start in your bot without it links nothing.
//!
//! No server: Deskbud talks to api.telegram.org directly (net::post_json, the Windows HTTP stack,
//! system proxy included). Token and chat live in `alerts.dat`, DPAPI-encrypted JSON: only your
//! Windows account on this PC can read it. The token never goes into settings, logs or errors.
//!
//! While you're away from the desk (locked, or idle 2 min) it also forwards what the buddy would
//! tell you: Claude Code finishing or needing you, `deskbud --page`, and `deskbud --ask` and
//! Claude's permission requests with their buttons. A tap on your phone answers exactly as a
//! click on the bubble would (inbox.rs answer files); whichever comes first wins, and the other
//! side is told. Replies are read by long polling getUpdates, only while a question is open.
//!
//! Timing: Windows sleeps or hibernates at its critical battery level without telling any app,
//! so the last alert goes out a few percent above that level (read from the power plan).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- saved config

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
struct Cfg {
    token: String,
    chat: i64,
    bot: String,
    low: bool,
    unplug: bool,
    full: bool,
    /// Claude Code finished or needs you (while away)
    #[serde(default = "yes")]
    claude: bool,
    /// deskbud --page / --ask (while away)
    #[serde(default = "yes")]
    inbox: bool,
    /// Claude's permission requests, with Allow / Deny (while away)
    #[serde(default)]
    approvals: bool,
}

fn yes() -> bool {
    true
}

/// What the switches in Settings set.
#[derive(Deserialize, Debug)]
pub struct Options {
    low: bool,
    unplug: bool,
    full: bool,
    claude: bool,
    inbox: bool,
    approvals: bool,
}

fn cfg_file() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("com.deskbud.app").join("alerts.dat")
}

fn load() -> Option<Cfg> {
    std::fs::read(cfg_file())
        .ok()
        .and_then(|b| crate::win::dpapi_unprotect(&b))
        .and_then(|b| serde_json::from_slice(&b).ok())
}

fn store(c: Option<&Cfg>) -> Result<(), String> {
    let p = cfg_file();
    let Some(c) = c else {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    };
    let json = serde_json::to_vec(c).map_err(|e| e.to_string())?;
    let enc = crate::win::dpapi_protect(&json).ok_or("Couldn't encrypt the Telegram settings")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, enc).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

fn cfg_cell() -> &'static Mutex<Option<Cfg>> {
    static C: OnceLock<Mutex<Option<Cfg>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(load()))
}

fn cfg() -> Option<Cfg> {
    cfg_cell().lock().unwrap().clone()
}

fn set_cfg(c: Option<Cfg>) -> Result<(), String> {
    store(c.as_ref())?;
    *cfg_cell().lock().unwrap() = c;
    Ok(())
}

static LAST_ERR: Mutex<String> = Mutex::new(String::new());

fn set_err(e: &str) {
    *LAST_ERR.lock().unwrap() = e.to_string();
}

// ---------------------------------------------------------------- battery watch (pure)

#[derive(Debug, Clone, PartialEq)]
pub enum Alert {
    /// `last`: the final one before Windows' critical level (`crit`)
    Low { pct: u8, last: bool, crit: u8, secs: Option<u32> },
    Unplugged { pct: u8 },
    Full,
}

/// The levels to alert at, highest first: 20 and 10, then a last call 3 % above the critical
/// level (at least 6 %). A fixed level too close above the last call is dropped.
fn levels(crit: u8) -> Vec<u8> {
    let last = (crit.saturating_add(3)).clamp(6, 40);
    let mut v: Vec<u8> = [20u8, 10].into_iter().filter(|&l| l >= last + 2).collect();
    v.push(last);
    v
}

#[derive(Default)]
struct Watch {
    charging: Option<bool>,
    /// lowest level already alerted on this discharge
    fired: Option<u8>,
    full_sent: bool,
    unplug_at: Option<Instant>,
}

const UNPLUG_GAP: Duration = Duration::from_secs(10 * 60);

impl Watch {
    /// One battery sample. At most one alert; each level fires once per discharge, and plugging
    /// in starts over.
    fn step(&mut self, pct: u8, charging: bool, crit: u8, c: &Cfg, now: Instant) -> Option<Alert> {
        let levels = levels(crit);
        let prev = self.charging.replace(charging);
        if charging {
            self.fired = None;
            if pct >= 100 && !self.full_sent {
                self.full_sent = true;
                // not when Deskbud starts on a full, plugged-in laptop
                if c.full && prev.is_some() {
                    return Some(Alert::Full);
                }
            }
            return None;
        }
        if pct < 95 {
            self.full_sent = false;
        }
        let last = *levels.last()?;
        if let Some(l) = levels.iter().copied().filter(|&l| pct <= l).min() {
            if self.fired.is_none_or(|f| l < f) {
                self.fired = Some(l);
                if c.low {
                    return Some(Alert::Low { pct, last: l == last, crit, secs: None });
                }
            }
        }
        if prev == Some(true) && c.unplug && self.unplug_at.is_none_or(|t| now.duration_since(t) > UNPLUG_GAP) {
            self.unplug_at = Some(now);
            return Some(Alert::Unplugged { pct });
        }
        None
    }
}

fn eta(secs: Option<u32>) -> String {
    match secs {
        Some(s) if s >= 3600 => format!(", about {}h {}m left", s / 3600, s % 3600 / 60),
        Some(s) if s >= 60 => format!(", about {} min left", s / 60),
        _ => String::new(),
    }
}

/// (text, silent)
fn message(a: &Alert) -> (String, bool) {
    match a {
        Alert::Low { pct, last: false, secs, .. } => (format!("🔋 Battery at {pct}% and not charging{}.", eta(*secs)), false),
        Alert::Low { pct, last: true, crit, .. } => (
            format!("🪫 Battery at {pct}%! Windows puts the laptop to sleep at {crit}%, so plug it in now."),
            false,
        ),
        Alert::Unplugged { pct } => (format!("🔌 Charger unplugged. Battery at {pct}%."), false),
        Alert::Full => ("✅ Fully charged. You can unplug it.".into(), true),
    }
}

// ---------------------------------------------------------------- Telegram

#[derive(Debug)]
struct ApiErr {
    /// HTTP / Telegram error code; 0 = no answer (offline, blocked, timed out)
    code: u16,
    desc: String,
    retry: Option<u64>,
}

fn api(token: &str, method: &str, body: Value, secs: u64) -> Result<Value, ApiErr> {
    let url = format!("https://api.telegram.org/bot{token}/{method}");
    match crate::net::post_json(&url, &body.to_string(), Duration::from_secs(secs)) {
        Err(e) => Err(ApiErr { code: 0, desc: e, retry: None }),
        Ok((code, text)) => {
            let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            if v["ok"].as_bool() == Some(true) {
                Ok(v["result"].clone())
            } else {
                Err(ApiErr {
                    code: v["error_code"].as_u64().map(|c| c as u16).unwrap_or(code),
                    desc: v["description"].as_str().unwrap_or_default().to_string(),
                    retry: v["parameters"]["retry_after"].as_u64(),
                })
            }
        }
    }
}

fn explain(e: &ApiErr) -> String {
    match e.code {
        0 => "Couldn't reach Telegram. Check the internet connection (some networks block Telegram)".into(),
        401 | 404 => "Telegram doesn't know that token. Copy it again from @BotFather".into(),
        403 => "The bot can't message you. If you blocked it, unblock it in Telegram and link again".into(),
        400 if e.desc.contains("chat not found") => "Telegram can't find your chat any more. Link again".into(),
        429 => "Telegram asked me to slow down. Try again in a minute".into(),
        c => format!("Telegram said no ({c}): {}", e.desc.chars().take(80).collect::<String>()),
    }
}

/// "123456789:AA…" — digits, a colon, then a long base64url-ish secret.
fn token_ok(t: &str) -> bool {
    let Some((id, key)) = t.split_once(':') else { return false };
    id.len() >= 5 && id.bytes().all(|b| b.is_ascii_digit()) && key.len() >= 30 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn send_text(c: &Cfg, text: &str, silent: bool) -> Result<(), ApiErr> {
    api(&c.token, "sendMessage", json!({ "chat_id": c.chat, "text": text, "disable_notification": silent }), 20).map(|_| ())
}

// ---------------------------------------------------------------- sending, with retries

fn sender() -> &'static Sender<(Alert, Instant)> {
    static TX: OnceLock<Sender<(Alert, Instant)>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(Alert, Instant)>();
        std::thread::spawn(move || {
            // one alert waiting for the network; a newer one replaces it
            let mut pending: Option<(Alert, Instant)> = None;
            loop {
                let got = if pending.is_some() { rx.recv_timeout(Duration::from_secs(30)) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
                match got {
                    Ok(a) => pending = Some(a),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                let Some((a, at)) = pending.take() else { continue };
                // stale, or plugged in since: no longer worth a buzz
                if at.elapsed() > Duration::from_secs(15 * 60) {
                    continue;
                }
                if matches!(a, Alert::Low { .. } | Alert::Unplugged { .. }) && crate::win::battery().2 {
                    continue;
                }
                let Some(c) = cfg() else { continue };
                let (mut text, silent) = message(&a);
                let late = at.elapsed().as_secs() / 60;
                if late >= 1 {
                    text.push_str(&format!(" (from {late} min ago: I was offline)"));
                }
                match send_text(&c, &text, silent) {
                    Ok(()) => set_err(""),
                    Err(e) if e.code == 0 => {
                        set_err(&explain(&e));
                        pending = Some((a, at));
                    }
                    Err(e) if e.code == 429 => {
                        std::thread::sleep(Duration::from_secs(e.retry.unwrap_or(5).min(60)));
                        pending = Some((a, at));
                    }
                    Err(e) => set_err(&explain(&e)),
                }
            }
        });
        tx
    })
}

/// Windows' critical level, re-read every 10 minutes (power plans change).
fn crit() -> u8 {
    static C: Mutex<Option<(u8, Instant)>> = Mutex::new(None);
    let mut c = C.lock().unwrap();
    match *c {
        Some((v, at)) if at.elapsed() < Duration::from_secs(600) => v,
        _ => {
            let v = crate::win::critical_battery_pct().unwrap_or(5);
            *c = Some((v, Instant::now()));
            v
        }
    }
}

/// Called with every battery sample (sysmon, every 5 s).
pub fn battery_tick(has: bool, pct: u8, charging: bool) {
    static W: Mutex<Option<Watch>> = Mutex::new(None);
    if !has {
        return;
    }
    let Some(c) = cfg() else { return };
    let mut w = W.lock().unwrap();
    let w = w.get_or_insert_with(Watch::default);
    if let Some(mut a) = w.step(pct, charging, crit(), &c, Instant::now()) {
        if let Alert::Low { secs, .. } = &mut a {
            *secs = crate::win::battery_secs();
        }
        let _ = sender().send((a, Instant::now()));
    }
}

// ---------------------------------------------------------------- linking & commands

struct Pending {
    token: String,
    bot: String,
    code: String,
    until: Instant,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
static LINK_GEN: AtomicU32 = AtomicU32::new(0);

fn random_code(n: usize) -> String {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    const A: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut buf = vec![0u8; n];
    unsafe {
        let _ = BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG);
    }
    buf.iter().map(|b| A[*b as usize % A.len()] as char).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    linked: bool,
    bot: String,
    low: bool,
    unplug: bool,
    full: bool,
    claude: bool,
    inbox: bool,
    approvals: bool,
    error: String,
    levels: Vec<u8>,
    has_battery: bool,
}

pub fn status() -> Status {
    let c = cfg();
    Status {
        linked: c.is_some(),
        bot: c.as_ref().map(|c| c.bot.clone()).unwrap_or_default(),
        low: c.as_ref().is_some_and(|c| c.low),
        unplug: c.as_ref().is_some_and(|c| c.unplug),
        full: c.as_ref().is_some_and(|c| c.full),
        claude: c.as_ref().is_some_and(|c| c.claude),
        inbox: c.as_ref().is_some_and(|c| c.inbox),
        approvals: c.as_ref().is_some_and(|c| c.approvals),
        error: LAST_ERR.lock().unwrap().clone(),
        levels: levels(crit()),
        has_battery: crate::win::battery().0,
    }
}

#[derive(Serialize)]
pub struct Connect {
    bot: String,
    url: String,
}

/// Step 1: check the token and make the one-time link. Valid for 10 minutes.
pub fn connect(token: &str) -> Result<Connect, String> {
    let token: String = token.chars().filter(|c| !c.is_whitespace()).collect();
    if !token_ok(&token) {
        return Err("That doesn't look like a bot token. It looks like 123456789:AAH… and comes from @BotFather".into());
    }
    let me = api(&token, "getMe", json!({}), 15).map_err(|e| explain(&e))?;
    let bot = me["username"].as_str().ok_or("Telegram didn't say the bot's name")?.to_string();
    let code = random_code(24);
    let url = format!("https://t.me/{bot}?start={code}");
    *PENDING.lock().unwrap() = Some(Pending { token, bot: bot.clone(), code, until: Instant::now() + Duration::from_secs(600) });
    LINK_GEN.fetch_add(1, Ordering::SeqCst);
    Ok(Connect { bot, url })
}

/// Step 2: wait (long polling) until "/start <code>" arrives, then save that chat.
pub fn link_wait() -> Result<String, String> {
    let gen = LINK_GEN.load(Ordering::SeqCst);
    let (token, bot, code, until) = {
        let p = PENDING.lock().unwrap();
        let p = p.as_ref().ok_or("Paste the token and press Connect first")?;
        (p.token.clone(), p.bot.clone(), p.code.clone(), p.until)
    };
    let want = format!("/start {code}");
    let mut offset: Option<i64> = None;
    let mut unhooked = false;
    while Instant::now() < until {
        if LINK_GEN.load(Ordering::SeqCst) != gen {
            return Err("cancelled".into());
        }
        let mut body = json!({ "timeout": 15, "allowed_updates": ["message"] });
        if let Some(o) = offset {
            body["offset"] = o.into();
        }
        let ups = match api(&token, "getUpdates", body, 30) {
            Ok(v) => v,
            // a webhook is set on this bot (used elsewhere before): updates can't be polled until it's gone
            Err(e) if e.code == 409 && !unhooked => {
                unhooked = true;
                let _ = api(&token, "deleteWebhook", json!({}), 15);
                continue;
            }
            Err(e) if e.code == 0 => {
                std::thread::sleep(Duration::from_secs(3));
                continue;
            }
            Err(e) => return Err(explain(&e)),
        };
        let mut chat = None;
        for u in ups.as_array().into_iter().flatten() {
            if let Some(id) = u["update_id"].as_i64() {
                offset = Some(id + 1);
            }
            let m = &u["message"];
            if m["chat"]["type"] == "private" && m["text"].as_str().is_some_and(|t| t.trim() == want) {
                chat = m["chat"]["id"].as_i64();
            }
        }
        let Some(chat) = chat else { continue };
        if LINK_GEN.load(Ordering::SeqCst) != gen {
            return Err("cancelled".into());
        }
        // mark everything read, so the next link starts clean
        if let Some(o) = offset {
            let _ = api(&token, "getUpdates", json!({ "offset": o, "timeout": 0 }), 15);
        }
        let old = cfg();
        let keep = old.filter(|o| o.token == token && o.chat == chat);
        let c = Cfg {
            token,
            chat,
            bot: bot.clone(),
            low: keep.as_ref().is_none_or(|o| o.low),
            unplug: keep.as_ref().is_some_and(|o| o.unplug),
            full: keep.as_ref().is_some_and(|o| o.full),
            claude: keep.as_ref().is_none_or(|o| o.claude),
            inbox: keep.as_ref().is_none_or(|o| o.inbox),
            approvals: keep.as_ref().is_some_and(|o| o.approvals),
        };
        set_cfg(Some(c.clone()))?;
        *PENDING.lock().unwrap() = None;
        set_err("");
        let pc = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "this PC".into());
        let _ = send_text(&c, &format!("✅ Linked to Deskbud on {pc}. I'll tell you here when the battery runs low."), false);
        return Ok(bot);
    }
    Err("The link expired. Press Connect again".into())
}

pub fn cancel_link() {
    LINK_GEN.fetch_add(1, Ordering::SeqCst);
    *PENDING.lock().unwrap() = None;
}

pub fn set_options(o: Options) -> Result<(), String> {
    let mut c = cfg().ok_or("Link Telegram first")?;
    (c.low, c.unplug, c.full, c.claude, c.inbox, c.approvals) = (o.low, o.unplug, o.full, o.claude, o.inbox, o.approvals);
    set_cfg(Some(c))
}

pub fn test() -> Result<(), String> {
    let c = cfg().ok_or("Link Telegram first")?;
    let (has, pct, charging) = crate::win::battery();
    let bat = if has { format!(" Battery is at {pct}%{}.", if charging { ", charging" } else { "" }) } else { String::new() };
    let r = send_text(&c, &format!("👋 Test from Deskbud: alerts reach you here.{bat}"), false).map_err(|e| explain(&e));
    set_err(r.as_ref().err().map(String::as_str).unwrap_or(""));
    r
}

pub fn unlink() -> Result<(), String> {
    cancel_link();
    set_err("");
    set_cfg(None)
}

// ---------------------------------------------------------------- away from the desk

static IDLE_MS: AtomicU64 = AtomicU64::new(0);
static LOCKED: AtomicBool = AtomicBool::new(false);
/// The same "away" as the buddy's: past this, a bubble would go unseen.
const AWAY_MS: u64 = 2 * 60_000;

/// From the presence worker, every few seconds.
pub fn set_presence(idle_ms: u64, locked: bool) {
    IDLE_MS.store(idle_ms, Ordering::Relaxed);
    LOCKED.store(locked, Ordering::Relaxed);
}

fn away() -> bool {
    LOCKED.load(Ordering::Relaxed) || IDLE_MS.load(Ordering::Relaxed) >= AWAY_MS
}

// ---------------------------------------------------------------- questions with buttons

/// A question on your phone, waiting for a tap.
struct Ask {
    id: String,
    msg: i64,
    /// the message as sent (HTML), so the outcome can be added under it
    html: String,
    yes: String,
    no: String,
    perm: bool,
}

static ASKS: Mutex<Vec<Ask>> = Mutex::new(Vec::new());

fn take_ask(id: &str) -> Option<Ask> {
    let mut v = ASKS.lock().unwrap();
    let i = v.iter().position(|a| a.id == id)?;
    Some(v.remove(i))
}

/// Everything that talks to Telegram about the inbox goes through one thread, in order, so a
/// question is always sent before its answer or cancel is handled.
enum Op {
    Item(Value),
    Cancel(String),
    Desk(String, String),
    Callback(Value),
    Text(String),
}

fn ops() -> &'static Sender<Op> {
    static TX: OnceLock<Sender<Op>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Op>();
        std::thread::spawn(move || {
            for op in rx {
                let Some(c) = cfg() else { continue };
                match op {
                    Op::Item(v) => send_item(&c, &v),
                    Op::Cancel(id) => {
                        if let Some(a) = take_ask(&id) {
                            let end = if a.perm { "⌛ No answer in time, so Claude asked in the terminal." } else { "⌛ No answer in time." };
                            finish(&c, &a, end);
                        }
                    }
                    Op::Desk(id, ans) => {
                        if let Some(a) = take_ask(&id) {
                            finish(&c, &a, &format!("💻 Answered at your desk: {}", label(&a, &ans)));
                        }
                    }
                    Op::Callback(q) => on_callback(&c, &q),
                    Op::Text(t) => {
                        if let Err(e) = send_text(&c, &t, false) {
                            set_err(&explain(&e));
                        }
                    }
                }
            }
        });
        tx
    })
}

fn h(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

const MAX_DETAIL: usize = 3000;

/// The message and its buttons for an inbox item (HTML). None for kinds that aren't sent.
fn item_message(v: &Value) -> Option<(String, Vec<Value>)> {
    let s = |k: &str| v[k].as_str().unwrap_or_default().trim().to_string();
    let id = s("id");
    let from = s("from");
    let from = if from.is_empty() { String::new() } else { format!("<i>from {}</i>\n", h(&from)) };
    let btn = |text: &str, k: &str| json!({ "text": text, "callback_data": format!("{k}:{id}") });
    match v["kind"].as_str()? {
        "page" => Some((format!("📟 {from}<b>{}</b>", h(&s("text"))), vec![])),
        "ask" => {
            let (yes, no) = (s("yes"), s("no"));
            let yes = if yes.is_empty() { "Yes".to_string() } else { yes };
            let no = if no.is_empty() { "No".to_string() } else { no };
            Some((format!("❓ {from}{}", h(&s("text"))), vec![btn(&yes, "y"), btn(&no, "n")]))
        }
        "perm" => {
            let tool = s("tool");
            let project = s("project");
            let detail = s("detail");
            // what you allow is what you saw: a request too long to show whole gets no Allow
            let cut = v["cut"].as_bool() == Some(true) || detail.chars().count() > MAX_DETAIL;
            let shown: String = detail.chars().take(MAX_DETAIL).collect();
            let mut html = format!("🔐 Claude wants to use <b>{}</b>", h(if tool.is_empty() { "a tool" } else { &tool }));
            if !project.is_empty() {
                html += &format!(" in <b>{}</b>", h(&project));
            }
            if !shown.is_empty() {
                html += &format!("\n<pre>{}</pre>", h(&shown));
            }
            let mut b = vec![];
            if cut {
                html += "\n<i>Too long to show in full. Answer it in the terminal.</i>";
            } else {
                b.push(btn("Allow", "y"));
            }
            b.push(btn("Deny", "n"));
            b.push(btn("In terminal", "t"));
            Some((html, b))
        }
        _ => None,
    }
}

/// "y:<id>" → ("yes", id)
fn parse_cb(data: &str) -> Option<(&'static str, &str)> {
    let (k, id) = data.split_once(':')?;
    let ans = match k {
        "y" => "yes",
        "n" => "no",
        "t" => "dismiss",
        _ => return None,
    };
    (!id.is_empty() && id.len() <= 60 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then_some((ans, id))
}

fn label(a: &Ask, ans: &str) -> String {
    match (ans, a.perm) {
        ("yes", true) => "Allowed".into(),
        ("no", true) => "Denied".into(),
        ("yes", false) => a.yes.clone(),
        ("no", false) => a.no.clone(),
        _ => "left for the terminal".into(),
    }
}

fn send_item(c: &Cfg, v: &Value) {
    let id = v["id"].as_str().unwrap_or_default().to_string();
    let perm = v["kind"] == "perm";
    let Some((html, buttons)) = item_message(v) else { return };
    let mut body = json!({ "chat_id": c.chat, "text": html, "parse_mode": "HTML", "link_preview_options": { "is_disabled": true } });
    if !buttons.is_empty() {
        body["reply_markup"] = json!({ "inline_keyboard": [buttons] });
    }
    match api(&c.token, "sendMessage", body, 20) {
        Ok(m) => {
            set_err("");
            if v["kind"] == "page" {
                return;
            }
            let label = |k: &str, d: &str| v[k].as_str().filter(|s| !s.trim().is_empty()).unwrap_or(d).trim().to_string();
            ASKS.lock().unwrap().push(Ask { id, msg: m["message_id"].as_i64().unwrap_or(0), html, yes: label("yes", "Yes"), no: label("no", "No"), perm });
            poller();
        }
        Err(e) => {
            set_err(&explain(&e));
            // the hook needn't wait for a phone that never got it
            if perm {
                crate::inbox::mark_phone(&id, false);
            }
        }
    }
}

/// Add how it ended under the question, and take its buttons away.
fn finish(c: &Cfg, a: &Ask, outcome: &str) {
    let _ = api(&c.token, "editMessageText", json!({ "chat_id": c.chat, "message_id": a.msg, "text": format!("{}\n\n{}", a.html, h(outcome)), "parse_mode": "HTML" }), 20);
}

fn on_callback(c: &Cfg, q: &Value) {
    let qid = q["id"].as_str().unwrap_or_default();
    let reply = |text: &str| {
        let _ = api(&c.token, "answerCallbackQuery", json!({ "callback_query_id": qid, "text": text }), 15);
    };
    // only you, in your own chat
    if q["from"]["id"].as_i64() != Some(c.chat) {
        return reply("That's not yours to answer");
    }
    let Some((ans, id)) = q["data"].as_str().and_then(parse_cb) else { return reply("") };
    let Some(a) = take_ask(id) else {
        reply("Already answered");
        if let Some(m) = q["message"]["message_id"].as_i64() {
            let _ = api(&c.token, "editMessageReplyMarkup", json!({ "chat_id": c.chat, "message_id": m }), 15);
        }
        return;
    };
    if let Err(e) = crate::inbox::answer(id, ans) {
        reply("Couldn't pass that on");
        set_err(&e);
        return;
    }
    // take the bubble down on the PC
    let _ = crate::inbox::post(&json!({ "kind": "cancel", "id": id, "ts": 0 }));
    let l = label(&a, ans);
    reply(&l);
    let l = if ans == "dismiss" { l } else { format!("{l} from your phone") };
    finish(c, &a, &format!("📱 {l}"));
}

/// Long-polls for button taps, only while a question is open.
fn poller() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        std::thread::spawn(|| {
            let mut offset: Option<i64> = None;
            loop {
                let Some(c) = cfg().filter(|_| !ASKS.lock().unwrap().is_empty()) else {
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                };
                let mut body = json!({ "timeout": 20, "allowed_updates": ["callback_query"] });
                if let Some(o) = offset {
                    body["offset"] = o.into();
                }
                match api(&c.token, "getUpdates", body, 35) {
                    Ok(ups) => {
                        for u in ups.as_array().into_iter().flatten() {
                            if let Some(id) = u["update_id"].as_i64() {
                                offset = Some(id + 1);
                            }
                            if u["callback_query"].is_object() {
                                let _ = ops().send(Op::Callback(u["callback_query"].clone()));
                            }
                        }
                    }
                    Err(e) => std::thread::sleep(Duration::from_secs(if e.code == 0 || e.code == 409 { 3 } else { 10 })),
                }
            }
        });
    });
}

/// A new line in the inbox (inbox.rs worker). Away, and switched on: sent to your phone too, and
/// marked `phone` so the buddy holds a permission request for you instead of passing it to the
/// terminal at once.
pub fn inbox_item(v: &mut Value) {
    let kind = v["kind"].as_str().unwrap_or_default().to_string();
    let id = v["id"].as_str().unwrap_or_default().to_string();
    if kind == "cancel" {
        if ASKS.lock().unwrap().iter().any(|a| a.id == id) {
            let _ = ops().send(Op::Cancel(id));
        }
        return;
    }
    let Some(c) = cfg() else { return };
    let on = match kind.as_str() {
        "perm" => c.approvals,
        "page" | "ask" => c.inbox,
        _ => false,
    };
    if !on || !away() || parse_cb(&format!("y:{id}")).is_none() {
        return;
    }
    if kind == "perm" {
        crate::inbox::mark_phone(&id, true);
    }
    v["phone"] = json!(true);
    let _ = ops().send(Op::Item(v.clone()));
}

/// You answered on the PC (the bubble): tell the phone.
pub fn answered_at_desk(id: &str, ans: &str) {
    if ASKS.lock().unwrap().iter().any(|a| a.id == id) {
        let _ = ops().send(Op::Desk(id.to_string(), ans.to_string()));
    }
}

fn fmt_dur(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m {}s", s / 60, s % 60),
        _ => format!("{}h {}m", s / 3600, s % 3600 / 60),
    }
}

/// Claude Code finished a long task ("done") or needs you ("needs"): to your phone while away.
pub fn claude(kind: &str, project: &str, dur_ms: u64, message: &str) {
    let Some(c) = cfg() else { return };
    if !c.claude || !away() {
        return;
    }
    let at = if project.is_empty() { String::new() } else { format!(" in {project}") };
    let text = match kind {
        "done" => format!("✅ Claude finished{at} (took {}).", fmt_dur(dur_ms)),
        "needs" => {
            let m: String = message.trim().chars().take(300).collect();
            format!("🔔 Claude needs you{at}.{}", if m.is_empty() { String::new() } else { format!("\n{m}") })
        }
        _ => return,
    };
    let _ = ops().send(Op::Text(text));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> Cfg {
        Cfg { low: true, unplug: true, full: true, ..Default::default() }
    }

    /// Feed (pct, charging) samples; return the alerts as "low<battery %>", "!" on the last call.
    fn run(c: &Cfg, crit: u8, samples: &[(u8, bool)]) -> Vec<String> {
        let mut w = Watch::default();
        let t0 = Instant::now();
        samples
            .iter()
            .enumerate()
            .filter_map(|(i, &(p, ch))| w.step(p, ch, crit, c, t0 + Duration::from_secs(5 * i as u64)))
            .map(|a| match a {
                Alert::Low { pct, last, .. } => format!("low{pct}{}", if last { "!" } else { "" }),
                Alert::Unplugged { pct } => format!("unplug{pct}"),
                Alert::Full => "full".into(),
            })
            .collect()
    }

    #[test]
    fn levels_sit_above_windows_critical() {
        assert_eq!(levels(5), vec![20, 10, 8]);
        assert_eq!(levels(0), vec![20, 10, 6]);
        assert_eq!(levels(7), vec![20, 10]); // 10 is the last call
        assert_eq!(levels(10), vec![20, 13]);
        assert_eq!(levels(18), vec![21]);
    }

    #[test]
    fn each_level_once_per_discharge() {
        let s: Vec<(u8, bool)> = (5..=25).rev().flat_map(|p| [(p, false), (p, false)]).collect();
        assert_eq!(run(&on(), 5, &s), ["low20", "low10", "low8!"]);
    }

    #[test]
    fn jitter_around_a_level_does_not_repeat() {
        assert_eq!(run(&on(), 5, &[(21, false), (20, false), (21, false), (20, false), (19, false)]), ["low20"]);
    }

    #[test]
    fn starting_low_sends_the_level_you_are_at() {
        assert_eq!(run(&on(), 5, &[(9, false), (9, false), (8, false), (7, false)]), ["low9", "low8!"]);
    }

    #[test]
    fn plugging_in_starts_over() {
        assert_eq!(run(&on(), 5, &[(19, false), (19, true), (20, true), (20, false), (19, false)]), ["low19", "low20"]);
    }

    #[test]
    fn unplug_only_after_charging_and_not_twice_in_ten_minutes() {
        // first sample on battery: no "unplugged" (Deskbud just started)
        assert_eq!(run(&on(), 5, &[(60, false), (60, true), (60, false), (60, true), (60, false)]), ["unplug60"]);
    }

    #[test]
    fn full_once_and_not_at_startup() {
        assert_eq!(run(&on(), 5, &[(100, true), (100, true), (99, false)]), ["unplug99"]);
        assert_eq!(run(&on(), 5, &[(98, true), (100, true), (100, true), (100, true)]), ["full"]);
        // dips below 95 and charges again: full again
        assert_eq!(run(&on(), 5, &[(99, true), (100, true), (90, false), (99, true), (100, true)]), ["full", "unplug90", "full"]);
    }

    #[test]
    fn switches_respected() {
        let c = Cfg { low: false, unplug: false, full: false, ..Default::default() };
        assert!(run(&c, 5, &[(99, true), (100, true), (30, false), (5, false)]).is_empty());
        let c = Cfg { low: true, ..Default::default() };
        assert_eq!(run(&c, 5, &[(30, true), (30, false), (100, true), (12, false), (9, false)]), ["low12", "low9"]);
    }

    #[test]
    fn low_wins_over_unplugged() {
        assert_eq!(run(&on(), 5, &[(15, true), (15, false)]), ["low15"]);
    }

    #[test]
    fn tokens() {
        assert!(token_ok("123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"));
        assert!(!token_ok("123456789"));
        assert!(!token_ok("abc:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"));
        assert!(!token_ok("123456789:short"));
        assert!(!token_ok("123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALD saw"));
    }

    #[test]
    fn messages() {
        assert_eq!(message(&Alert::Low { pct: 19, last: false, crit: 5, secs: Some(3900) }).0, "🔋 Battery at 19% and not charging, about 1h 5m left.");
        assert_eq!(message(&Alert::Low { pct: 10, last: false, crit: 5, secs: Some(1500) }).0, "🔋 Battery at 10% and not charging, about 25 min left.");
        assert!(message(&Alert::Low { pct: 8, last: true, crit: 5, secs: None }).0.contains("sleep at 5%"));
        assert!(message(&Alert::Full).1, "full is silent");
    }

    #[test]
    fn questions_get_their_buttons() {
        let (html, b) = item_message(&json!({ "kind": "ask", "id": "abc1", "text": "Ship <it>?", "from": "CI", "yes": "Ship", "no": "" })).unwrap();
        assert_eq!(html, "❓ <i>from CI</i>\nShip &lt;it&gt;?");
        assert_eq!(b, vec![json!({ "text": "Ship", "callback_data": "y:abc1" }), json!({ "text": "No", "callback_data": "n:abc1" })]);
        let (html, b) = item_message(&json!({ "kind": "page", "id": "p1", "text": "Build done" })).unwrap();
        assert_eq!(html, "📟 <b>Build done</b>");
        assert!(b.is_empty());
        assert!(item_message(&json!({ "kind": "cancel", "id": "x" })).is_none());
    }

    #[test]
    fn permission_requests_show_the_command_and_no_allow_when_cut() {
        let v = json!({ "kind": "perm", "id": "p9", "tool": "Bash", "project": "deskbud", "detail": "rm -rf a && echo <b>" });
        let (html, b) = item_message(&v).unwrap();
        assert_eq!(html, "🔐 Claude wants to use <b>Bash</b> in <b>deskbud</b>\n<pre>rm -rf a &amp;&amp; echo &lt;b&gt;</pre>");
        let keys: Vec<_> = b.iter().map(|x| x["callback_data"].as_str().unwrap()).collect();
        assert_eq!(keys, ["y:p9", "n:p9", "t:p9"]);
        let long = json!({ "kind": "perm", "id": "p9", "tool": "Bash", "detail": "x".repeat(MAX_DETAIL + 1) });
        let (html, b) = item_message(&long).unwrap();
        assert!(html.contains("Too long"));
        assert!(b.iter().all(|x| x["text"] != "Allow"));
        let cut = json!({ "kind": "perm", "id": "p9", "tool": "Bash", "detail": "short", "cut": true });
        assert!(item_message(&cut).unwrap().1.iter().all(|x| x["text"] != "Allow"));
    }

    #[test]
    fn button_data_is_checked() {
        assert_eq!(parse_cb("y:abc-1"), Some(("yes", "abc-1")));
        assert_eq!(parse_cb("n:abc"), Some(("no", "abc")));
        assert_eq!(parse_cb("t:abc"), Some(("dismiss", "abc")));
        assert_eq!(parse_cb("x:abc"), None);
        assert_eq!(parse_cb("y:"), None);
        assert_eq!(parse_cb("y:../../x"), None);
        assert_eq!(parse_cb("noColon"), None);
    }

    #[test]
    fn old_configs_get_the_new_switches() {
        let old: Cfg = serde_json::from_str(r#"{"token":"t","chat":1,"bot":"b","low":true,"unplug":false,"full":false}"#).unwrap();
        assert!(old.claude && old.inbox && !old.approvals);
    }

    #[test]
    fn durations() {
        assert_eq!(fmt_dur(42_000), "42s");
        assert_eq!(fmt_dur(252_000), "4m 12s");
        assert_eq!(fmt_dur(3_900_000), "1h 5m");
    }

    #[test]
    fn codes_are_link_safe() {
        let c = random_code(24);
        assert_eq!(c.len(), 24);
        assert!(c.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_ne!(c, random_code(24));
    }

    /// Real network: a made-up token gets Telegram's own "not found", so the POST went through.
    #[test]
    #[ignore = "network; run with --ignored"]
    fn telegram_answers() {
        let e = connect("123456789:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA").err().unwrap();
        assert!(e.contains("doesn't know that token"), "{e}");
    }

    #[test]
    fn reads_the_critical_level() {
        // a laptop has one; a desktop may not, and then 5 % is assumed
        println!("critical level: {:?}", crate::win::critical_battery_pct());
    }
}
