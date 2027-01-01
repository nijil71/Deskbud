//! Which AI features are on: the one switch for all of them, then one per feature. Off really
//! means off: no hotkeys taken from other apps, no model started, no background reading.
//!
//! Kept in %LOCALAPPDATA%\Deskbud\ai.json, so hotkeys and background work know it before any
//! window loads. The windows ask with `ai:get` and change it with `ai:set` (any of the fields);
//! every change is sent back to all of them as `ai:cfg`.
//!
//! The first time there's no ai.json: on a PC that already has the models (set up before AI was
//! a choice) the features in use stay on, taken from the old switches (autofix-off, prewarm-on,
//! agent.json). Anywhere else everything starts off.
//!
//! Which helpers' hotkeys to hold is decided here (hotkeys.rs takes them), so a feature switched off
//! gives its keys back at once. The keys they start with:
//! Ctrl+Alt+R (text actions), Ctrl+Alt+F (fix in place), Ctrl+Alt+Shift+F (auto-fix on/off).
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use tauri::{AppHandle, Emitter, Listener};

use super::engine;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cfg {
    /// the switch for all of it
    pub on: bool,
    /// text actions: select text, Ctrl+Alt+R
    pub writing: bool,
    /// Ctrl+Alt+F: fix spelling and grammar where you're typing
    pub fix_in_place: bool,
    /// obvious typos fixed as you type (Windows' spell checker, no model)
    pub autofix: bool,
    /// the model's step when tidying a folder
    pub tidy: bool,
    /// Find anything: reads your files while you're away, to search them by meaning
    pub find: bool,
    /// the phone agent (experimental): does what you ask from Telegram
    pub phone: bool,
    /// "Hey buddy" (experimental): the microphone, and understanding what you say on this PC
    pub talk: bool,
    /// start the text model while you type, before you ask (experimental)
    pub prewarm: bool,
    /// which model each kind of work runs on
    pub models: Models,
}

/// The model for each kind of work: writing (text actions, fix in place), brain (tidy, the phone
/// agent, reading pictures and documents), embed (Find anything's search).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Models {
    pub writing: Choice,
    pub brain: Choice,
    pub embed: Choice,
}

impl Models {
    pub fn get(&self, role: Role) -> &Choice {
        match role {
            Role::Writing => &self.writing,
            Role::Brain => &self.brain,
            Role::Embed => &self.embed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Writing,
    Brain,
    Embed,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Writing => "writing",
            Role::Brain => "brain",
            Role::Embed => "embed",
        }
    }
}

/// Where a kind of work runs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Choice {
    /// Deskbud's own model, on this PC
    #[default]
    Default,
    /// a .gguf file you picked, run by Deskbud's engine on this PC
    File { path: String },
    /// a model server of yours that speaks the OpenAI API: Ollama, LM Studio, llama.cpp, vLLM…
    /// (`url` ends in /v1). `vision`: it can look at pictures.
    Local {
        url: String,
        model: String,
        #[serde(default)]
        vision: bool,
    },
    /// a cloud API with your own key (keys.rs): "openai" (anything OpenAI-compatible, `url` ending
    /// in /v1) or "anthropic". What you send there leaves the PC.
    Cloud {
        provider: String,
        url: String,
        model: String,
        #[serde(default)]
        vision: bool,
    },
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg { on: false, writing: false, fix_in_place: false, autofix: false, tidy: false, find: false, phone: false, talk: false, prewarm: false, models: Models::default() }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Feature {
    Writing,
    FixInPlace,
    Autofix,
    Tidy,
    Find,
    Phone,
    Talk,
    Prewarm,
}

impl Cfg {
    /// The feature is on (and so is AI).
    pub fn has(&self, f: Feature) -> bool {
        self.on
            && match f {
                Feature::Writing => self.writing,
                Feature::FixInPlace => self.fix_in_place,
                Feature::Autofix => self.autofix,
                Feature::Tidy => self.tidy,
                Feature::Find => self.find,
                Feature::Phone => self.phone,
                Feature::Talk => self.talk,
                // it warms the text model: only with something that uses it
                Feature::Prewarm => self.prewarm && (self.writing || self.fix_in_place),
            }
    }

    /// The old switches, on a PC set up before AI was a choice (see the top).
    fn migrated(old: &Old) -> Cfg {
        Cfg {
            on: true,
            writing: true,
            fix_in_place: true,
            autofix: !old.autofix_off,
            tidy: true,
            find: true,
            phone: old.agent_on,
            talk: false,
            prewarm: old.prewarm_on,
            models: Models::default(),
        }
    }
}

/// What the old switches said.
struct Old {
    autofix_off: bool,
    prewarm_on: bool,
    agent_on: bool,
}

fn file() -> PathBuf {
    engine::base_dir().join("ai.json")
}

fn cell() -> &'static RwLock<Cfg> {
    static C: OnceLock<RwLock<Cfg>> = OnceLock::new();
    C.get_or_init(|| RwLock::new(load()))
}

/// What ai.json says. None: there isn't one yet. Err: there is, and it can't be read. That's not a first
/// start: what you had switched off must not come on by itself.
fn kept(file: &std::io::Result<String>) -> Result<Option<Cfg>, String> {
    match file {
        Ok(s) => serde_json::from_str(s).map(Some).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
fn load() -> Cfg {
    let s = std::fs::read_to_string(file());
    match kept(&s) {
        Ok(Some(mut c)) => {
            // (before it had a switch here, voice was on when this file was there)
            if !s.is_ok_and(|s| s.contains("\"talk\"")) && engine::base_dir().join("voice").join("on").exists() {
                c.talk = true;
                save(&c);
            }
            return c;
        }
        Err(e) => {
            // everything off; the file stays beside it, for whoever wants to know
            super::agent::log(&format!("ai.json can't be read ({e}): the AI helpers start switched off"));
            let _ = std::fs::copy(file(), file().with_extension("json.damaged"));
            return Cfg::default();
        }
        Ok(None) => {}
    }
    // models from before AI was a choice lived in llm\models
    let had_models = engine::server_exe().exists() && !engine::ggufs(&engine::llm_dir().join("models")).is_empty();
    let c = if had_models {
        let base = engine::base_dir();
        let agent_on = std::fs::read_to_string(base.join("agent.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v["on"].as_bool()).unwrap_or(true);
        let old = Old {
            autofix_off: base.join("autofix-off").exists(),
            prewarm_on: engine::llm_dir().join("prewarm-on").exists(),
            agent_on,
        };
        Cfg::migrated(&old)
    } else {
        Cfg::default()
    };
    save(&c);
    c
}

fn save(c: &Cfg) {
    // written beside it, then put in its place: a PC that goes off halfway leaves the old one whole
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::fs::create_dir_all(engine::base_dir());
    if let Ok(s) = serde_json::to_string_pretty(c) {
        let t = file().with_extension("json.new");
        let _ = std::fs::write(&t, s).and_then(|_| std::fs::rename(&t, file()));
    }
}

/// The settings now.
pub fn get() -> Cfg {
    cell().read().unwrap().clone()
}

/// This feature is on.
pub fn has(f: Feature) -> bool {
    cell().read().unwrap().has(f)
}

/// Change it (`patch` holds the fields to change), save it, and tell everyone.
pub fn update(app: &AppHandle, patch: &Value) {
    let configuration_guard = super::modelstate::change_guard();
    let now = {
        let mut g = cell().write().unwrap();
        let mut v = serde_json::to_value(&*g).unwrap_or_default();
        if let (Some(o), Some(p)) = (v.as_object_mut(), patch.as_object()) {
            for (k, x) in p {
                if o.contains_key(k) && x.is_boolean() {
                    o.insert(k.clone(), x.clone());
                }
            }
            // models: one role at a time, each only if it reads as a choice
            if let (Some(pm), Some(om)) = (p.get("models").and_then(|m| m.as_object()), o.get_mut("models").and_then(|m| m.as_object_mut())) {
                for (role, x) in pm {
                    if om.contains_key(role) && serde_json::from_value::<Choice>(x.clone()).is_ok() {
                        om.insert(role.clone(), x.clone());
                    }
                }
            }
        }
        let Ok(c) = serde_json::from_value::<Cfg>(v) else { return };
        if c == *g {
            return;
        }
        let before = std::mem::replace(&mut *g, c.clone());
        (before, c)
    };
    let (before, now) = now;
    if before.models != now.models || before.on != now.on { super::modelstate::changed(); }
    drop(configuration_guard);
    if before.models != now.models || before.on != now.on { std::thread::spawn(super::index::retire_old_models); }
    save(&now);
    resync_hotkeys();
    // a role's model changed: stop what runs the old one (the next use starts the right one)
    if before.models.writing != now.models.writing {
        super::textfx::stop_server(app);
    }
    if before.models.brain != now.models.brain {
        super::agent::brain::stop();
    }
    send(app);
    super::textfx::emit_status(app);
    // switching a feature on is the one click: its model starts coming down now
    super::models::ensure(app, true);
}

/// The settings to every window, with which roles have a key saved (never the keys themselves).
fn send(app: &AppHandle) {
    let mut v = serde_json::to_value(get()).unwrap_or_default();
    v["keys"] = serde_json::json!({
        "writing": super::keys::has("writing"), "brain": super::keys::has("brain"), "embed": super::keys::has("embed"),
    });
    let _ = app.emit("ai:cfg", v);
}

pub fn setup(app: &AppHandle) {
    let _ = get(); // read (or migrate) it now, before anything asks
    let a = app.clone();
    app.listen_any("ai:get", move |_| send(&a));
    // a cloud model's key: {role, key} (an empty key forgets it); answered with ai:key-saved
    let a = app.clone();
    app.listen_any("ai:key", move |e| {
        let Ok(v) = serde_json::from_str::<Value>(e.payload()) else { return };
        let role = v["role"].as_str().unwrap_or_default();
        if !["writing", "brain", "embed"].contains(&role) {
            return;
        }
        let configuration_guard = super::modelstate::change_guard();
        let r = super::keys::set(role, v["key"].as_str().unwrap_or_default());
        if r.is_ok() { super::modelstate::changed(); }
        drop(configuration_guard);
        let _ = a.emit("ai:key-saved", serde_json::json!({ "role": role, "error": r.err() }));
        send(&a);
    });
    // the Test button: {role} → ai:tested {role, ok, ms, text, sees, cloud | error}
    let a = app.clone();
    app.listen_any("ai:test", move |e| {
        let request = serde_json::from_str::<Value>(e.payload()).unwrap_or_default();
        let role = request["role"].as_str().unwrap_or_default().to_string();
        let request_id = request["requestId"].as_str().unwrap_or_default().to_string();
        let r = match role.as_str() {
            "writing" => Role::Writing,
            "brain" => Role::Brain,
            "embed" => Role::Embed,
            _ => return,
        };
        let snapshot = super::modelstate::snapshot(r);
        let a = a.clone();
        std::thread::spawn(move || {
            let result = snapshot.and_then(|snapshot| {
                snapshot.current()?;
                let answer = super::modelcheck::test(&a, r)?;
                snapshot.current()?;
                Ok(answer)
            });
            let mut out = match result {
                Ok(v) => v,
                Err(e) => serde_json::json!({ "ok": false, "error": e }),
            };
            out["role"] = serde_json::json!(role);
            out["requestId"] = serde_json::json!(request_id);
            let _ = a.emit("ai:tested", out);
        });
    });
    let a = app.clone();
    app.listen_any("ai:set", move |e| {
        if let Ok(v) = serde_json::from_str::<Value>(e.payload()) {
            update(&a, &v);
        }
    });
}

// ------------------------------------------------------------------ hotkeys

/// Take or give back keys for the settings now (hotkeys.rs has the thread, and which keys they are).
pub(super) fn resync_hotkeys() {
    crate::hotkeys::resync();
}

/// Whose keys to hold now.
pub(crate) fn wanted_hotkeys() -> Vec<&'static str> {
    let mut v = wanted(&get());
    if super::voice::on() {
        v.push("talk");
    }
    v
}

fn wanted(c: &Cfg) -> Vec<&'static str> {
    let mut v = Vec::new();
    if c.has(Feature::Writing) {
        v.push("writing");
    }
    if c.has(Feature::FixInPlace) {
        v.push("fix");
    }
    // auto-fix's on/off key: while any writing help is on, so it can be switched back on too
    if c.on && (c.writing || c.fix_in_place || c.autofix) {
        v.push("autofix");
    }
    v
}

/// One of them was pressed.
pub(crate) fn hotkey(app: &AppHandle, id: &str) {
    let app = app.clone();
    match id {
        "writing" => drop(std::thread::spawn(move || super::textfx::trigger(&app))),
        "fix" => drop(std::thread::spawn(move || super::textfx::fix_in_place(&app))),
        // hold to talk to him (voice.rs)
        "talk" => drop(std::thread::spawn(super::voice::hold)),
        "autofix" => super::autofix::set(&app, !super::autofix::enabled(), true),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_means_every_feature_off() {
        let c = Cfg { on: false, writing: true, fix_in_place: true, autofix: true, tidy: true, find: true, phone: true, talk: true, prewarm: true, models: Models::default() };
        for f in [Feature::Writing, Feature::FixInPlace, Feature::Autofix, Feature::Tidy, Feature::Find, Feature::Phone, Feature::Talk, Feature::Prewarm] {
            assert!(!c.has(f), "{f:?}");
        }
        assert!(wanted(&c).is_empty());
        assert!(wanted(&Cfg::default()).is_empty());
    }

    #[test]
    fn each_feature_takes_only_its_keys() {
        let c = Cfg { on: true, writing: true, ..Default::default() };
        assert_eq!(wanted(&c), ["writing", "autofix"]);
        let c = Cfg { on: true, autofix: true, ..Default::default() };
        assert_eq!(wanted(&c), ["autofix"]);
        // pre-warm needs something that uses the text model
        assert!(!Cfg { on: true, prewarm: true, tidy: true, ..Default::default() }.has(Feature::Prewarm));
    }

    /// Only a PC that never had the file is a first start. A damaged one mustn't switch things on.
    #[test]
    fn a_damaged_file_isnt_a_first_start() {
        let mine = serde_json::to_string_pretty(&Cfg { on: false, find: true, ..Default::default() }).unwrap();
        assert!(kept(&Ok(mine.clone())).unwrap().is_some_and(|c| !c.on && c.find));
        for bad in [&mine[..mine.len() / 2], "", "\0\0\0\0", "[1]"] {
            assert!(kept(&Ok(bad.into())).is_err(), "{bad:?}");
        }
        let err = |k| Err(std::io::Error::from(k));
        assert!(kept(&err(std::io::ErrorKind::NotFound)).unwrap().is_none());
        assert!(kept(&err(std::io::ErrorKind::InvalidData)).is_err() && kept(&err(std::io::ErrorKind::PermissionDenied)).is_err());
        assert!(!Cfg::default().on);
    }

    #[test]
    fn an_existing_setup_keeps_its_features() {
        let c = Cfg::migrated(&Old { autofix_off: true, prewarm_on: false, agent_on: true });
        assert!(c.on && c.writing && c.fix_in_place && c.tidy && c.find && c.phone);
        assert!(!c.autofix && !c.prewarm);
        let c = Cfg::migrated(&Old { autofix_off: false, prewarm_on: true, agent_on: false });
        assert!(c.autofix && c.prewarm && !c.phone);
    }

    #[test]
    fn reads_model_choices() {
        let c: Cfg = serde_json::from_str(r#"{"on":true,"models":{"writing":{"kind":"local","url":"http://localhost:11434/v1","model":"qwen3:4b"},"embed":{"kind":"file","path":"C:\\m\\e.gguf"}}}"#).unwrap();
        assert_eq!(c.models.writing, Choice::Local { url: "http://localhost:11434/v1".into(), model: "qwen3:4b".into(), vision: false });
        assert_eq!(c.models.brain, Choice::Default);
        assert!(matches!(c.models.embed, Choice::File { .. }));
    }

    #[test]
    fn reads_partial_files() {
        // a newer field missing from an older file is off, not an error
        let c: Cfg = serde_json::from_str(r#"{"on":true,"writing":true}"#).unwrap();
        assert!(c.has(Feature::Writing) && !c.has(Feature::Find));
    }
}
