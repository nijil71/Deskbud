//! The optional AI helpers: writing help, typo fixes, tidy folders, find anything and the phone
//! assistant. All of it is off until you turn it on (Settings → AI, or the welcome); aicfg.rs keeps
//! which parts are on, and nothing here starts a model, registers a hotkey or downloads anything
//! for a part that's off. docs/AI.md says what each part reads and where it runs.

mod addr;
pub mod agent;
pub mod aicfg;
pub mod autofix;
pub mod buddycmd;
pub mod callname;
mod careful;
pub mod claude;
pub mod doer;
pub mod control;
pub mod deskai;
pub mod ears;
pub mod edit;
pub mod engine;
mod filejobs;
mod board;
mod goals;
pub mod hands;
pub mod index;
pub mod keepwords;
pub mod keys;
mod long;
mod look;
mod matcher;
mod mind;
pub mod models;
mod orders;
mod pagesum;
pub mod organize;
pub mod organize_ai;
pub mod prewarm;
mod people;
pub mod point;
pub mod provider;
pub mod reword;
pub mod screen;
mod sherpa;
mod tasks;
pub mod textfx;
pub mod voicecmd;
pub mod voice;
pub mod watch;

pub fn setup(app: &tauri::AppHandle) {
    aicfg::setup(app);
    models::setup(app);
    organize::setup(app);
    textfx::setup(app);
    pagesum::setup(app);
    autofix::setup(app);
    prewarm::setup(app);
    agent::setup(app);
    index::setup();
    watch::setup();
    deskai::setup(app);
    voice::setup(app);
}
