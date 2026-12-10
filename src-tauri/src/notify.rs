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
    /// phone ↔ PC: what you send the bot comes to the PC, and "Send to phone" goes the other way
    #[serde(default = "yes")]
    handoff: bool,
    /// "/claude" answers with what each Claude Code session is doing (ccnow.rs)
    #[serde(default)]
    status: bool,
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
    handoff: bool,
    /// left out: stays as it is
    #[serde(default)]
    status: Option<bool>,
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
    handoff: bool,
    status: bool,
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
        handoff: c.as_ref().is_some_and(|c| c.handoff),
        status: c.as_ref().is_some_and(|c| c.status),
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
            // (or the phone listener's last request is still open: it stops while a link is pending)
            Err(e) if e.code == 409 => {
                if !unhooked {
                    unhooked = true;
                    let _ = api(&token, "deleteWebhook", json!({}), 15);
                } else {
                    std::thread::sleep(Duration::from_secs(2));
                }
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
            handoff: keep.as_ref().is_none_or(|o| o.handoff),
            status: keep.as_ref().is_some_and(|o| o.status),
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
    let was = c.status;
    (c.low, c.unplug, c.full, c.claude, c.inbox, c.approvals, c.handoff) = (o.low, o.unplug, o.full, o.claude, o.inbox, o.approvals, o.handoff);
    if let Some(s) = o.status {
        c.status = s;
    }
    set_cfg(Some(c.clone()))?;
    if c.status != was {
        crate::ccnow::set_enabled(c.status);
        bot_commands(&c);
    }
    Ok(())
}

/// "/claude" in the bot's command menu while it answers it.
fn bot_commands(c: &Cfg) {
    let c = c.clone();
    std::thread::spawn(move || {
        let _ = if c.status {
            api(&c.token, "setMyCommands", json!({ "commands": [{ "command": "claude", "description": "What Claude Code is doing right now" }] }), 20)
        } else {
            api(&c.token, "deleteMyCommands", json!({}), 20)
        };
    });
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
    crate::ccnow::set_enabled(false);
    set_cfg(None)
}

// ---------------------------------------------------------------- away from the desk

static IDLE_MS: AtomicU64 = AtomicU64::new(0);
static LOCKED: AtomicBool = AtomicBool::new(false);
/// The presence worker has said at least once (until then, "away" isn't known yet).
static PRESENCE_KNOWN: AtomicBool = AtomicBool::new(false);
/// The same "away" as the buddy's: past this, a bubble would go unseen.
const AWAY_MS: u64 = 2 * 60_000;

/// From the presence worker, every few seconds.
pub fn set_presence(idle_ms: u64, locked: bool) {
    IDLE_MS.store(idle_ms, Ordering::Relaxed);
    LOCKED.store(locked, Ordering::Relaxed);
    PRESENCE_KNOWN.store(true, Ordering::Relaxed);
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
    if q["data"].as_str() == Some(STATUS_CB) {
        if !c.status {
            return reply("That's switched off on the PC");
        }
        let Some(m) = q["message"]["message_id"].as_i64() else { return reply("") };
        return match send_status(c, Some(m)) {
            Ok(()) => reply("Updated"),
            Err(e) if e.desc.contains("not modified") => reply("Nothing new yet"),
            Err(e) => reply(&explain(&e)),
        };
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

/// Long-polls Telegram for button taps (while a question is open) and, with the phone handoff or
/// "/claude" on, for what you send the bot. Pauses while a new link is being made (that polls on its own).
fn poller() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        std::thread::spawn(|| {
            let mut offset: Option<(String, i64)> = None;
            loop {
                let Some(c) = cfg().filter(|c| (c.handoff || c.status || !ASKS.lock().unwrap().is_empty()) && PENDING.lock().unwrap().is_none()) else {
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                };
                // where the last run stopped (updates are kept by Telegram for 24 h, so a photo sent
                // while the laptop was off arrives once it's back); per bot, a new token starts over
                let bot_id = c.token.split(':').next().unwrap_or_default().to_string();
                if offset.as_ref().is_none_or(|o| o.0 != bot_id) {
                    offset = Some((bot_id.clone(), load_offset(&bot_id).unwrap_or(0)));
                }
                let messages = c.handoff || c.status;
                let kinds = if messages { json!(["callback_query", "message"]) } else { json!(["callback_query"]) };
                let mut body = json!({ "timeout": 25, "allowed_updates": kinds });
                if let Some((_, o)) = offset.as_ref().filter(|o| o.1 > 0) {
                    body["offset"] = (*o).into();
                }
                match api(&c.token, "getUpdates", body, 40) {
                    Ok(ups) => {
                        let mut next = None;
                        for u in ups.as_array().into_iter().flatten() {
                            if let Some(id) = u["update_id"].as_i64() {
                                next = Some(id + 1);
                            }
                            if u["callback_query"].is_object() {
                                let _ = ops().send(Op::Callback(u["callback_query"].clone()));
                            } else if u["message"].is_object() && messages {
                                let _ = incoming().send(u["message"].clone());
                            }
                        }
                        if let Some(n) = next {
                            offset = Some((bot_id.clone(), n));
                            save_offset(&bot_id, n);
                        }
                    }
                    Err(e) => std::thread::sleep(Duration::from_secs(if e.code == 0 || e.code == 409 { 3 } else { 10 })),
                }
            }
        });
    });
}

fn offset_file() -> std::path::PathBuf {
    cfg_file().with_file_name("telegram-offset.txt")
}

/// "<bot id> <next update id>": not secret (the bot id is the public part of the token).
fn load_offset(bot: &str) -> Option<i64> {
    let s = std::fs::read_to_string(offset_file()).ok()?;
    let (b, n) = s.trim().split_once(' ')?;
    (b == bot).then(|| n.parse().ok()).flatten()
}

fn save_offset(bot: &str, n: i64) {
    let _ = std::fs::write(offset_file(), format!("{bot} {n}"));
}

/// Start listening (from setup): needed for the phone handoff before any question is asked.
pub fn start(app: tauri::AppHandle) {
    let _ = APP.set(app);
    // the hooks read the switch from a file: keep it in step (and its menu entry)
    let c = cfg();
    crate::ccnow::set_enabled(c.as_ref().is_some_and(|c| c.status));
    if let Some(c) = c.filter(|c| c.status) {
        bot_commands(&c);
    }
    poller();
}

static APP: OnceLock<tauri::AppHandle> = OnceLock::new();

// ---------------------------------------------------------------- phone → PC

/// The biggest file a bot may download (Bot API getFile) and upload (sendDocument).
const MAX_IN: u64 = 20 * 1024 * 1024;
const MAX_OUT: u64 = 50 * 1024 * 1024;

#[derive(Debug, PartialEq)]
struct PhoneFile {
    id: String,
    name: String,
    size: u64,
    image: bool,
}

/// The file in a message you sent the bot, if any, with a name to save it under. `stamp` names the
/// ones Telegram sends without a name (photos, voice notes): "2026-12-10 14.32.05".
fn phone_file(m: &Value, stamp: &str) -> Option<PhoneFile> {
    let pick = |v: &Value, default: String, image: bool| -> Option<PhoneFile> {
        let id = v["file_id"].as_str()?.to_string();
        let name = v["file_name"].as_str().map(str::to_string).filter(|n| !n.trim().is_empty()).unwrap_or(default);
        let image = image || v["mime_type"].as_str().is_some_and(|m| m.starts_with("image/"));
        Some(PhoneFile { id, name: safe_name(&name), size: v["file_size"].as_u64().unwrap_or(0), image })
    };
    if let Some(sizes) = m["photo"].as_array() {
        // several sizes, the biggest last
        return pick(sizes.last()?, format!("Photo {stamp}.jpg"), true);
    }
    for (k, default) in [
        ("document", format!("File {stamp}")),
        ("video", format!("Video {stamp}.mp4")),
        ("animation", format!("GIF {stamp}.mp4")),
        ("audio", format!("Audio {stamp}.mp3")),
        ("voice", format!("Voice note {stamp}.ogg")),
        ("video_note", format!("Video note {stamp}.mp4")),
    ] {
        if m[k].is_object() {
            return pick(&m[k], default, false);
        }
    }
    None
}

/// A file name Windows accepts: no path, no reserved characters or device names, not too long.
fn safe_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut s: String = name.chars().map(|c| if c.is_control() || r#"<>:"|?*"#.contains(c) { '_' } else { c }).collect();
    s = s.trim().trim_end_matches(['.', ' ']).to_string();
    if s.chars().count() > 120 {
        let ext = s.rsplit_once('.').map(|(_, e)| e.to_string()).filter(|e| e.len() <= 8);
        let stem: String = s.chars().take(110).collect();
        s = match ext { Some(e) => format!("{}.{e}", stem.trim_end_matches(['.', ' '])), None => stem };
    }
    let stem = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if s.is_empty() || s.starts_with('.') {
        s = format!("file{s}");
    }
    if reserved {
        s = format!("_{s}");
    }
    s
}

/// `name` in `dir`, or "name (2).ext", "name (3).ext"… if that's taken: never overwrite.
fn free_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (2..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|p| !p.exists()).unwrap()
}

fn stamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Received: a 👌 on your message, so the phone shows it got there.
fn ack(c: &Cfg, m: &Value) {
    let _ = api(&c.token, "setMessageReaction", json!({ "chat_id": c.chat, "message_id": m["message_id"], "reaction": [{ "type": "emoji", "emoji": "👌" }] }), 15);
}

/// Messages you send the bot, one at a time (a 20 MB download mustn't hold up a button tap).
fn incoming() -> &'static Sender<Value> {
    static TX: OnceLock<Sender<Value>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Value>();
        std::thread::spawn(move || {
            for m in rx {
                if let Some(c) = cfg() {
                    receive(&c, &m);
                }
            }
        });
        tx
    })
}

fn emit(v: Value) {
    use tauri::Emitter;
    if let Some(app) = APP.get() {
        let _ = app.emit("phone-in", v);
    }
}

fn receive(c: &Cfg, m: &Value) {
    // only you, in your own chat with the bot
    if m["chat"]["id"].as_i64() != Some(c.chat) || m["from"]["id"].as_i64() != Some(c.chat) {
        return;
    }
    let reply = |t: &str| {
        let _ = api(&c.token, "sendMessage", json!({ "chat_id": c.chat, "text": t, "reply_parameters": { "message_id": m["message_id"], "allow_sending_without_reply": true } }), 20);
    };
    let text = m["text"].as_str().unwrap_or_default().trim();
    if asks_status(text) {
        if !c.status {
            return reply("I can't tell you that yet. On the PC: Settings → Alerts on my phone → turn on “Answer /claude with what Claude is doing”.");
        }
        if let Err(e) = send_status(c, None) {
            set_err(&explain(&e));
        }
        return;
    }
    if !c.handoff {
        if !text.starts_with("/start") {
            reply("Send /claude to see what Claude Code is doing. (Sending things to the PC is switched off: Settings → Alerts on my phone.)");
        }
        return;
    }
    let caption = m["caption"].as_str().unwrap_or_default();
    if let Some(f) = phone_file(m, &stamp()) {
        if f.size > MAX_IN {
            return reply(&format!("That's {} MB. Telegram only lets a bot pass on files up to 20 MB, so send this one another way.", f.size / 1_000_000));
        }
        let got = (|| -> Result<std::path::PathBuf, String> {
            let info = api(&c.token, "getFile", json!({ "file_id": f.id }), 20).map_err(|e| explain(&e))?;
            let fp = info["file_path"].as_str().ok_or("Telegram didn't give the file")?;
            let data = crate::net::get(&format!("https://api.telegram.org/file/bot{}/{fp}", c.token), MAX_IN as usize + 1024, Duration::from_secs(300))?;
            let dir = crate::win::downloads_dir();
            let _ = std::fs::create_dir_all(&dir);
            let path = free_path(&dir, &f.name);
            std::fs::write(&path, data).map_err(|e| format!("Couldn't save it in Downloads: {e}"))?;
            Ok(path)
        })();
        match got {
            Ok(path) => {
                ack(c, m);
                let size = std::fs::metadata(&path).map(|x| x.len()).unwrap_or(f.size);
                emit(json!({ "kind": "file", "path": path.to_string_lossy(), "name": path.file_name().map(|n| n.to_string_lossy().to_string()), "size": size, "image": f.image, "caption": caption }));
            }
            // not the token: errors from net::get never include the link
            Err(e) => reply(&format!("Couldn't get that onto the PC: {e}")),
        }
        return;
    }
    if text.starts_with('/') {
        if text != "/start" && !text.starts_with("/start ") {
            reply(if c.status {
                "Send me text, a link, a photo or a file (up to 20 MB) and it shows up on your PC. /claude shows what Claude Code is doing."
            } else {
                "Send me text, a link, a photo or a file (up to 20 MB) and it shows up on your PC."
            });
        }
        return;
    }
    if text.is_empty() {
        return reply("I can pass on text, links, photos and files (up to 20 MB).");
    }
    ack(c, m);
    emit(json!({ "kind": "text", "text": text }));
}

// ---------------------------------------------------------------- PC → phone

/// Send files to your chat as documents (full quality: photos aren't recompressed). Each up to
/// 50 MB, Telegram's limit for bots. Ok(how many went).
pub fn send_files(paths: &[String]) -> Result<usize, String> {
    let c = cfg().ok_or("Link Telegram first: Settings → Alerts on my phone")?;
    let mut sent = 0;
    for p in paths {
        let path = std::path::Path::new(p);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
        let md = std::fs::metadata(path).map_err(|_| format!("Can't find {name}"))?;
        if md.is_dir() {
            return Err(format!("{name} is a folder. Zip it first (right-click → Compress to ZIP), then send the zip"));
        }
        if md.len() > MAX_OUT {
            return Err(format!("{name} is {} MB. Telegram lets a bot send files up to 50 MB", md.len() / 1_000_000));
        }
        let data = std::fs::read(path).map_err(|e| format!("Couldn't read {name}: {e}"))?;
        // ~1 MB/s on a slow uplink, plus a minute
        let secs = 60 + md.len() / 1_000_000;
        let url = format!("https://api.telegram.org/bot{}/sendDocument", c.token);
        let (code, body) = crate::net::post_file(&url, &[("chat_id", c.chat.to_string())], "document", &name, &data, Duration::from_secs(secs))
            .map_err(|_| explain(&ApiErr { code: 0, desc: String::new(), retry: None }))?;
        let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        if v["ok"].as_bool() != Some(true) {
            let e = ApiErr { code: v["error_code"].as_u64().map(|c| c as u16).unwrap_or(code), desc: v["description"].as_str().unwrap_or_default().to_string(), retry: None };
            return Err(if sent > 0 { format!("Sent {sent}, then: {}", explain(&e)) } else { explain(&e) });
        }
        sent += 1;
    }
    set_err("");
    Ok(sent)
}

/// Send text or a link to your chat (Telegram's limit is 4096 characters a message).
pub fn send_note(text: &str) -> Result<(), String> {
    let c = cfg().ok_or("Link Telegram first: Settings → Alerts on my phone")?;
    let text = text.trim();
    if text.is_empty() {
        return Err("Nothing to send".into());
    }
    if text.chars().count() > 4000 {
        return Err("That's too long for one Telegram message. Save it as a file and send that".into());
    }
    send_text(&c, text, false).map_err(|e| explain(&e))
}

/// Text too long for one message: sent as a .txt file instead (removed again afterwards).
pub fn send_text_file(text: &str) -> Result<(), String> {
    cfg().ok_or("Link Telegram first: Settings → Alerts on my phone")?;
    let text = text.trim();
    if text.is_empty() {
        return Err("Nothing to send".into());
    }
    let dir = std::env::temp_dir().join("deskbud-phone");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make the file: {e}"))?;
    let path = dir.join(format!("Text from PC {}.txt", stamp()));
    std::fs::write(&path, text).map_err(|e| format!("Couldn't make the file: {e}"))?;
    let res = send_files(&[path.to_string_lossy().to_string()]).map(|_| ());
    let _ = std::fs::remove_file(&path);
    res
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
/// Claude needs you (from the buddy window, which knows when a request is already in his bubble).
/// "Finished" comes from cc.rs instead (`claude_done`), so a restart in between can't lose it.
pub fn claude(kind: &str, project: &str, _dur_ms: u64, message: &str) {
    let Some(c) = cfg() else { return };
    if !c.claude || kind != "needs" || !away() {
        return;
    }
    let at = if project.is_empty() { String::new() } else { format!(" in {project}") };
    let m: String = message.trim().chars().take(300).collect();
    let _ = texts().send((format!("🔔 Claude needs you{at}.{}", if m.is_empty() { String::new() } else { format!("\n{m}") }), Instant::now()));
}

/// A long Claude Code task finished (cc.rs worker): to your phone at once if you're away.
/// `missed_at`: it finished while Deskbud wasn't running (when, in ms), found on its next start.
pub fn claude_done(project: &str, took_ms: u64, missed_at: Option<u64>) {
    let Some(c) = cfg() else { return };
    if !c.claude {
        return;
    }
    let at = if project.is_empty() { String::new() } else { format!(" in {project}") };
    let mut text = format!("✅ Claude finished{at} (took {}).", fmt_dur(took_ms));
    let Some(when) = missed_at else {
        if away() {
            let _ = texts().send((text, Instant::now()));
        }
        return;
    };
    // just started: wait for the first word on whether you're at the desk
    std::thread::spawn(move || {
        for _ in 0..40 {
            if PRESENCE_KNOWN.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        if !away() {
            return;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let mins = now.saturating_sub(when) / 60_000;
        if mins >= 1 {
            text.push_str(&format!(" That was {mins} min ago, while Deskbud was restarting."));
        }
        let _ = texts().send((text, Instant::now()));
    });
}

/// Claude messages, in order; one Telegram couldn't take is tried again every 30 s for 15 minutes.
fn texts() -> &'static Sender<(String, Instant)> {
    static TX: OnceLock<Sender<(String, Instant)>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(String, Instant)>();
        std::thread::spawn(move || {
            let mut queue: std::collections::VecDeque<(String, Instant)> = std::collections::VecDeque::new();
            loop {
                let got = if queue.is_empty() { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { rx.recv_timeout(Duration::from_secs(30)) };
                match got {
                    Ok(t) => queue.push_back(t),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                while let Ok(t) = rx.try_recv() {
                    queue.push_back(t);
                }
                while let Some((text, at)) = queue.front().cloned() {
                    if at.elapsed() > Duration::from_secs(15 * 60) {
                        queue.pop_front();
                        continue;
                    }
                    let Some(c) = cfg() else {
                        queue.clear();
                        break;
                    };
                    let late = at.elapsed().as_secs() / 60;
                    let text = if late >= 1 { format!("{text} (from {late} min ago: I was offline)") } else { text };
                    match send_text(&c, &text, false) {
                        Ok(()) => {
                            set_err("");
                            queue.pop_front();
                        }
                        Err(e) if e.code == 0 || e.code >= 500 => {
                            set_err(&explain(&e));
                            break; // offline: try again in 30 s
                        }
                        Err(e) if e.code == 429 => std::thread::sleep(Duration::from_secs(e.retry.unwrap_or(5).min(60))),
                        Err(e) => {
                            set_err(&explain(&e));
                            queue.pop_front();
                        }
                    }
                }
            }
        });
        tx
    })
}

const STATUS_CB: &str = "cc:r";

/// "/claude", "/status", "claude", "status" (and "/claude@yourbot", from the command menu in a group).
fn asks_status(text: &str) -> bool {
    let t = text.trim().trim_end_matches(['?', '!', '.']).to_lowercase();
    let t = t.split('@').next().unwrap_or_default().trim();
    matches!(t, "/claude" | "/status" | "claude" | "status")
}

/// What each Claude Code session is doing, with a Refresh button; `edit`: update that message.
fn send_status(c: &Cfg, edit: Option<i64>) -> Result<(), ApiErr> {
    let mut body = json!({
        "chat_id": c.chat, "text": crate::ccnow::report(), "parse_mode": "HTML",
        "link_preview_options": { "is_disabled": true },
        "reply_markup": { "inline_keyboard": [[{ "text": "🔄 Refresh", "callback_data": STATUS_CB }]] },
    });
    match edit {
        Some(m) => {
            body["message_id"] = m.into();
            api(&c.token, "editMessageText", body, 20).map(|_| ())
        }
        None => api(&c.token, "sendMessage", body, 20).map(|_| ()),
    }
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
        assert!(old.claude && old.inbox && !old.approvals && old.handoff);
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
    fn phone_files_get_a_name_and_the_biggest_photo() {
        let st = "2026-12-10 14.32.05";
        let photo = json!({ "photo": [{ "file_id": "s", "file_size": 10 }, { "file_id": "big", "file_size": 900 }] });
        assert_eq!(phone_file(&photo, st), Some(PhoneFile { id: "big".into(), name: "Photo 2026-12-10 14.32.05.jpg".into(), size: 900, image: true }));
        let doc = json!({ "document": { "file_id": "d", "file_name": "../Budget: Q4?.xlsx", "file_size": 5, "mime_type": "application/vnd" } });
        assert_eq!(phone_file(&doc, st).unwrap().name, "Budget_ Q4_.xlsx");
        let img = json!({ "document": { "file_id": "d", "file_name": "scan.png", "mime_type": "image/png" } });
        assert!(phone_file(&img, st).unwrap().image);
        let voice = json!({ "voice": { "file_id": "v", "file_size": 3 } });
        assert_eq!(phone_file(&voice, st).unwrap().name, "Voice note 2026-12-10 14.32.05.ogg");
        assert_eq!(phone_file(&json!({ "text": "hi" }), st), None);
        assert_eq!(phone_file(&json!({ "sticker": { "file_id": "x" } }), st), None);
    }

    #[test]
    fn safe_names() {
        assert_eq!(safe_name("a/b\\c.txt"), "c.txt");
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_name("com1"), "_com1");
        assert_eq!(safe_name("compiler.txt"), "compiler.txt");
        assert_eq!(safe_name("  .hidden"), "file.hidden");
        assert_eq!(safe_name("x. "), "x");
        assert_eq!(safe_name(""), "file");
        let long = format!("{}.pdf", "a".repeat(300));
        let s = safe_name(&long);
        assert!(s.ends_with(".pdf") && s.chars().count() <= 120, "{s}");
    }

    #[test]
    fn never_overwrites() {
        let d = std::env::temp_dir().join("deskbud-phone-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(free_path(&d, "a.jpg"), d.join("a.jpg"));
        std::fs::write(d.join("a.jpg"), b"x").unwrap();
        std::fs::write(d.join("a (2).jpg"), b"x").unwrap();
        assert_eq!(free_path(&d, "a.jpg"), d.join("a (3).jpg"));
        std::fs::write(d.join("noext"), b"x").unwrap();
        assert_eq!(free_path(&d, "noext"), d.join("noext (2)"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reads_the_critical_level() {
        // a laptop has one; a desktop may not, and then 5 % is assumed
        println!("critical level: {:?}", crate::win::critical_battery_pct());
    }
}
