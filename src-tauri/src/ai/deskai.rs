//! The on-device models, at the desk (src/ai/deskai.main.ts is the buddy's side):
//!   ix:find  {id, q}     → ix:found {id, hits | error}: search the content index by meaning
//!                          ("the photo of the whiteboard", "my electricity bill")
//!   ix:about {id, path}  → ix:about-done {id, text | error}: what a file is, in a sentence
//! Both run on a thread of their own, one at a time; nothing leaves the PC.
use serde_json::{json, Value};
use std::path::PathBuf;
use crate::sync::Mutex;
use tauri::{AppHandle, Emitter, Listener};

static BUSY: Mutex<()> = Mutex::new(());

pub fn setup(app: &AppHandle) {
    let a = app.clone();
    app.listen_any("ix:find", move |e| {
        let Ok(v) = serde_json::from_str::<Value>(e.payload()) else { return };
        let a = a.clone();
        std::thread::spawn(move || {
            let _one = BUSY.lock().unwrap();
            let id = v["id"].clone();
            let q = v["q"].as_str().unwrap_or_default().trim().to_string();
            let out = if !super::aicfg::has(super::aicfg::Feature::Find) {
                json!({ "id": id, "error": "Find anything is off (Settings → AI)" })
            } else if q.is_empty() {
                json!({ "id": id, "error": "Tell me what to look for" })
            } else if !super::index::ready() {
                json!({ "id": id, "error": format!("I haven't read your files yet: I do that while you're away. {}", super::index::status_line()) })
            } else {
                match super::index::search(&q, "any", None) {
                    Ok(hits) => json!({ "id": id, "hits": hits.iter().take(6).map(|h| json!({
                        "path": h.path.to_string_lossy(), "text": h.text.chars().take(160).collect::<String>(),
                        "score": h.score, "sure": super::index::sure(h),
                        "at": h.mtime.saturating_mul(1000),
                    })).collect::<Vec<_>>() }),
                    Err(e) => json!({ "id": id, "error": e }),
                }
            };
            let _ = a.emit_to("main", "ix:found", out);
        });
    });
    let a = app.clone();
    app.listen_any("ix:about", move |e| {
        let Ok(v) = serde_json::from_str::<Value>(e.payload()) else { return };
        let a = a.clone();
        std::thread::spawn(move || {
            let _one = BUSY.lock().unwrap();
            let id = v["id"].clone();
            let p = PathBuf::from(v["path"].as_str().unwrap_or_default());
            let out = if !super::aicfg::has(super::aicfg::Feature::Find) {
                json!({ "id": id, "error": "Reading files is off (Settings → AI → Find anything)" })
            } else { match super::index::about(&p) {
                Ok(t) => json!({ "id": id, "text": t }),
                Err(e) => json!({ "id": id, "error": e }),
            } };
            let _ = a.emit_to("main", "ix:about-done", out);
        });
    });
}
