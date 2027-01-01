//! Explicit Settings tests use a fixed sample, never selected text, files, the screen or tools.
use super::aicfg::{self, Choice, Role};
use serde_json::{json, Value};
use std::time::Instant;
use tauri::AppHandle;

const TEST_SAMPLE: &str = "The model is ready.";
const TEST_TOKEN_LIMIT: u32 = 16;

pub(super) fn test(app: &AppHandle, role: Role) -> Result<Value, String> {
    let config = aicfg::get();
    if !config.on {
        return Err("AI helpers are off. Switch them on before testing a model.".into());
    }
    let snapshot = super::modelstate::snapshot(role)?;
    if matches!(config.models.get(role), Choice::Cloud { .. } | Choice::Local { .. }) {
        return super::provider::test(role);
    }
    if let Choice::File { path } = config.models.get(role) {
        if !std::path::Path::new(path).is_file() {
            return Err("The selected model file is missing. Choose an existing .gguf file.".into());
        }
    }
    let started = Instant::now();
    let body = json!({ "messages": [{ "role": "user", "content": "Reply with the single word: ready" }],
        "max_tokens": TEST_TOKEN_LIMIT, "temperature": 0 });
    let mut capabilities = json!({});
    match role {
        Role::Embed => {
            let vectors = super::index::embed_texts(&[TEST_SAMPLE.into()])?;
            super::provider::checked_test_embedding(&vectors)?;
            capabilities["embeddings"] = json!(true);
        }
        Role::Writing if matches!(config.models.writing, Choice::Default) && super::mind::writes() => {
            let mut answer = String::new();
            super::mind::tell(TEST_SAMPLE, "shorten", TEST_TOKEN_LIMIT, &mut |piece| {
                answer.push_str(piece);
                true
            })?;
            if answer.trim().is_empty() { return Err("The writing model returned an empty answer.".into()); }
            capabilities["text"] = json!(true);
        }
        Role::Writing => { answered(&super::textfx::chat_json(app, &body)?)?; capabilities["text"] = json!(true); }
        Role::Brain => {
            // The shared text slot does not modify the agent's task or permission state.
            answered(&super::agent::brain::chat_slot(&body.to_string(), 2)?)?;
            capabilities["text"] = json!(true);
            snapshot.current()?;
            capabilities["images"] = json!(super::agent::brain::want_eyes()
                && super::agent::brain::chat_slot(&super::provider::image_test_body().to_string(), 2).is_ok_and(|response| super::provider::image_test_passed(&response)));
            snapshot.current()?;
            capabilities["structured"] = json!(super::agent::brain::chat_slot(&super::provider::structured_test_body().to_string(), 2).is_ok_and(|response| super::provider::structured_test_passed(&response)));
        }
    }
    snapshot.current()?;
    Ok(json!({ "ok": true, "ms": started.elapsed().as_millis() as u64, "cloud": false, "capabilities": capabilities }))
}

fn answered(response: &Value) -> Result<(), String> {
    response["choices"][0]["message"]["content"].as_str()
        .filter(|answer| !answer.trim().is_empty()).map(|_| ())
        .ok_or_else(|| "The model returned an empty or unreadable answer.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_http_success_without_an_answer_is_not_ready() {
        for response in [json!({}), json!({ "choices": [] }), json!({ "choices": [{ "message": { "content": " " } }] })] {
            assert!(answered(&response).is_err());
        }
        assert!(answered(&json!({ "choices": [{ "message": { "content": "ready" } }] })).is_ok());
    }
}
