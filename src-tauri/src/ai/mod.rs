//! The optional AI helpers: writing help, typo fixes, tidy folders, find anything and the phone
//! assistant. All of it is off until you turn it on (Settings → AI, or the welcome); aicfg.rs keeps
//! which parts are on, and nothing here starts a model, registers a hotkey or downloads anything
//! for a part that's off. docs/AI.md says what each part reads and where it runs.

pub mod agent;
pub mod aicfg;
pub mod autofix;
pub mod claude;
pub mod doer;
pub mod control;
pub mod deskai;
pub mod engine;
pub mod index;
pub mod keepwords;
pub mod keys;
pub mod models;
pub mod organize;
pub mod organize_ai;
pub mod prewarm;
pub mod provider;
pub mod textfx;
pub mod watch;

pub fn setup(app: &tauri::AppHandle) {
    aicfg::setup(app);
    models::setup(app);
    organize::setup(app);
    textfx::setup(app);
    autofix::setup(app);
    prewarm::setup(app);
    agent::setup(app);
    index::setup();
    watch::setup();
    deskai::setup(app);
}
