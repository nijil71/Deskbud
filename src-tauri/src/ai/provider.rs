//! Models that aren't Deskbud's own engine: a server of yours that speaks the OpenAI API (Ollama,
//! LM Studio, llama.cpp, vLLM, a cloud like OpenAI or OpenRouter) or Anthropic's Messages API.
//!
//! Features build the same OpenAI-style request they send the built-in engine (llama-server);
//! here it's translated: llama-only fields dropped (slots, prompt cache, sampling knobs),
//! the model named, JSON schemas and pictures put in each API's own form. Answers come back in
//! the OpenAI shape ({"choices":[{"message":{"content"}}]}), so callers read them one way.
//!
//! What a remote model can't do, the features do without: no prompt cache (text actions start a
//! little slower), no logprobs (Tidy trusts the model's answer), no pictures unless the model
//! says it can see (`vision`), no embeddings from Anthropic (Find anything needs another model).
use serde_json::{json, Map, Value};
use std::time::{Duration, Instant};

use super::aicfg::{self, Choice, Role};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Api {
    OpenAi,
    Anthropic,
}

/// A model reached over HTTP.
#[derive(Clone, Debug)]
pub struct Remote {
    pub api: Api,
    /// ends in /v1 for the OpenAI API; https://api.anthropic.com for Anthropic
    pub url: String,
    pub model: String,
    pub key: Option<String>,
    pub vision: bool,
    /// text sent here leaves the PC
    pub cloud: bool,
    /// Cloud API choices require a key; an intentionally remote model server may not.
    pub requires_key: bool,
}

/// Where this role runs, if not on the built-in engine (None: Default or a .gguf file).
pub fn remote(role: Role) -> Option<Remote> {
    match aicfg::get().models.get(role).clone() {
        Choice::Default | Choice::File { .. } => None,
        // no key: the saved one belongs to the cloud service, not to whatever runs at this address
        Choice::Local { url, model, vision } => Some(Remote { api: Api::OpenAi, cloud: !on_this_pc(&url), url: trim_url(&url), model, key: None, vision, requires_key: false }),
        Choice::Cloud { provider, url, model, vision } => {
            let api = if provider == "anthropic" { Api::Anthropic } else { Api::OpenAi };
            let url = if url.trim().is_empty() && api == Api::Anthropic { "https://api.anthropic.com".into() } else { trim_url(&url) };
            Some(Remote { api, cloud: !on_this_pc(&url), url, model, key: super::keys::get(role.name()), vision, requires_key: true })
        }
    }
}

/// The .gguf you picked for this role, run by the built-in engine.
pub fn model_file(role: Role) -> Option<std::path::PathBuf> {
    match aicfg::get().models.get(role) {
        Choice::File { path } => Some(std::path::PathBuf::from(path.trim())),
        _ => None,
    }
}

/// Only loopback addresses are described as being on this PC. DNS names are never guessed local.
pub(super) fn on_this_pc(address: &str) -> bool {
    let Ok(url) = tauri::Url::parse(address) else { return false };
    if !["http", "https"].contains(&url.scheme()) { return false; }
    let Some(host) = url.host_str() else { return false };
    host.eq_ignore_ascii_case("localhost") || host.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok_and(|address| address.is_loopback())
}

fn trim_url(u: &str) -> String {
    u.trim().trim_end_matches('/').to_string()
}

// ------------------------------------------------------------------ requests

/// The request for this API: model named, llama-only fields gone, schemas and pictures translated.
pub fn translate(r: &Remote, body: &Value, stream: bool) -> Value {
    match r.api {
        Api::OpenAi => to_openai(r, body, stream),
        Api::Anthropic => to_anthropic(r, body, stream),
    }
}

/// Fields only llama-server knows: other servers refuse some of them.
/// (logprobs too: some servers refuse it, and Tidy treats an answer without them as sure)
const LLAMA_ONLY: &[&str] = &["id_slot", "cache_prompt", "n_predict", "top_k", "min_p", "repeat_penalty", "slot_id", "n_probs", "samplers", "grammar", "logprobs", "top_logprobs", "lora"];

fn to_openai(r: &Remote, body: &Value, stream: bool) -> Value {
    let mut o: Map<String, Value> = body.as_object().cloned().unwrap_or_default();
    let n_predict = o.get("n_predict").cloned();
    for k in LLAMA_ONLY {
        o.remove(*k);
    }
    // "don't think" (enable_thinking: false) keeps thinking models (Qwen3…) from spending the whole
    // answer thinking: llama.cpp and vLLM read it, other servers on your PC ignore it. Clouds
    // refuse fields they don't know.
    if r.requires_key {
        o.remove("chat_template_kwargs");
    } else if !o.contains_key("chat_template_kwargs") {
        // every Deskbud task is short: no thinking unless a request asks for it
        o.insert("chat_template_kwargs".into(), json!({ "enable_thinking": false }));
    }
    if !o.contains_key("max_tokens") {
        if let Some(n) = n_predict {
            o.insert("max_tokens".into(), n);
        }
    }
    // OpenAI's own API wants max_completion_tokens (its reasoning models refuse max_tokens);
    // the other OpenAI-style servers all read max_tokens
    if r.url.contains("api.openai.com") {
        if let Some(n) = o.remove("max_tokens") {
            o.insert("max_completion_tokens".into(), n);
        }
    }
    o.insert("model".into(), json!(r.model));
    o.insert("stream".into(), json!(stream));
    if !r.vision {
        strip_pictures(&mut o);
    }
    Value::Object(o)
}

fn to_anthropic(r: &Remote, body: &Value, stream: bool) -> Value {
    let mut system = Vec::new();
    let mut messages = Vec::new();
    for m in body["messages"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let role = m["role"].as_str().unwrap_or("user");
        if role == "system" {
            system.push(text_of(&m["content"]));
            continue;
        }
        let content: Vec<Value> = match &m["content"] {
            Value::String(s) => vec![json!({ "type": "text", "text": s })],
            Value::Array(parts) => parts.iter().filter_map(|p| anthropic_part(p, r.vision)).collect(),
            _ => vec![],
        };
        if !content.is_empty() {
            messages.push(json!({ "role": if role == "assistant" { "assistant" } else { "user" }, "content": content }));
        }
    }
    let max = body["max_tokens"].as_u64().or_else(|| body["n_predict"].as_u64()).unwrap_or(1024).max(16);
    let mut out = json!({ "model": r.model, "max_tokens": max, "messages": messages, "stream": stream });
    if !system.is_empty() {
        out["system"] = json!(system.join("\n\n"));
    }
    // short, everyday tasks: the least thinking the model allows (on the models that take it)
    let mut cfg = Map::new();
    if takes_effort(&r.model) {
        cfg.insert("effort".into(), json!("low"));
    }
    if let Some(schema) = body["response_format"]["json_schema"]["schema"].as_object() {
        let mut s = Value::Object(schema.clone());
        close_objects(&mut s);
        cfg.insert("format".into(), json!({ "type": "json_schema", "schema": s }));
    }
    if !cfg.is_empty() {
        out["output_config"] = Value::Object(cfg);
    }
    // a declined request is tried again on another model, in the same call
    if takes_fallbacks(&r.model) {
        out["fallbacks"] = json!("default");
    }
    out
}

/// Effort is understood by Claude 4.6 and later (not Haiku 4.5 or Sonnet 4.5).
fn takes_effort(model: &str) -> bool {
    let m = model.to_lowercase();
    ["opus-5", "sonnet-5", "haiku-5", "fable", "mythos", "opus-4-6", "opus-4-7", "opus-4-8", "sonnet-4-6"].iter().any(|x| m.contains(x))
}

fn takes_fallbacks(model: &str) -> bool {
    let m = model.to_lowercase();
    ["fable-5", "opus-5", "sonnet-5-5"].iter().any(|x| m.contains(x))
}

/// One part of an OpenAI message as an Anthropic content block.
fn anthropic_part(p: &Value, vision: bool) -> Option<Value> {
    match p["type"].as_str()? {
        "text" => Some(json!({ "type": "text", "text": p["text"].as_str().unwrap_or("") })),
        "image_url" if vision => {
            let url = p["image_url"]["url"].as_str()?;
            let (head, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
            Some(json!({ "type": "image", "source": { "type": "base64", "media_type": head, "data": data } }))
        }
        _ => None,
    }
}

fn text_of(c: &Value) -> String {
    match c {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// Structured outputs want every object closed (no properties beyond the ones listed).
fn close_objects(v: &mut Value) {
    match v {
        Value::Object(o) => {
            if o.get("type").and_then(|t| t.as_str()) == Some("object") && !o.contains_key("additionalProperties") {
                o.insert("additionalProperties".into(), json!(false));
            }
            for (_, x) in o.iter_mut() {
                close_objects(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(close_objects),
        _ => {}
    }
}

/// A model that can't see gets the words only.
fn strip_pictures(o: &mut Map<String, Value>) {
    if let Some(ms) = o.get_mut("messages").and_then(|m| m.as_array_mut()) {
        for m in ms {
            if let Some(parts) = m.get_mut("content").and_then(|c| c.as_array_mut()) {
                parts.retain(|p| p["type"] != "image_url");
            }
        }
    }
}

fn headers(r: &Remote) -> Vec<(&'static str, String)> {
    let mut h = vec![("Accept", "application/json, text/event-stream".to_string())];
    match r.api {
        Api::OpenAi => {
            if let Some(k) = &r.key {
                h.push(("Authorization", format!("Bearer {k}")));
            }
        }
        Api::Anthropic => {
            h.push(("x-api-key", r.key.clone().unwrap_or_default()));
            h.push(("anthropic-version", "2026-10-21".into()));
            if takes_fallbacks(&r.model) {
                h.push(("anthropic-beta", "server-side-fallback-2026-07-01".into()));
            }
        }
    }
    h
}

fn endpoint(r: &Remote) -> String {
    match r.api {
        Api::OpenAi => format!("{}/chat/completions", r.url),
        Api::Anthropic => format!("{}/v1/messages", r.url.trim_end_matches("/v1")),
    }
}

/// Why an error status happened, from the API's own words.
fn why(code: u16, body: &str) -> String {
    let j: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let msg = j["error"]["message"].as_str().or_else(|| j["error"].as_str()).or_else(|| j["message"].as_str()).unwrap_or("").to_string();
    match code {
        401 | 403 => format!("the model's server refused the key (HTTP {code}){}", if msg.is_empty() { String::new() } else { format!(": {msg}") }),
        404 => format!("not found (HTTP 404): check the address and the model name{}", if msg.is_empty() { String::new() } else { format!(" ({msg})") }),
        429 => "the model's server says too many requests (HTTP 429); try again in a minute".into(),
        _ => format!("the model's server said HTTP {code}{}", if msg.is_empty() { String::new() } else { format!(": {}", msg.chars().take(200).collect::<String>()) }),
    }
}

fn need_key(r: &Remote) -> Result<(), String> {
    if r.requires_key && r.key.as_deref().unwrap_or("").is_empty() {
        return Err("no API key saved for this model (Settings → AI)".into());
    }
    Ok(())
}

// ------------------------------------------------------------------ answers

/// One answer, in the OpenAI shape.
pub fn chat(r: &Remote, body: &Value, idle: Duration) -> Result<Value, String> {
    need_key(r)?;
    let req = translate(r, body, false).to_string();
    let h = headers(r);
    let hs: Vec<(&str, &str)> = h.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut buf = Vec::new();
    let code = crate::net::send("POST", &endpoint(r), &hs, Some(&req), idle, &mut |b| {
        buf.extend_from_slice(b);
        buf.len() < 32 << 20
    })?;
    let body = String::from_utf8_lossy(&buf).into_owned();
    if code != 200 {
        return Err(why(code, &body));
    }
    let j: Value = serde_json::from_str(&body).map_err(|_| "the model's answer was unreadable".to_string())?;
    match r.api {
        Api::OpenAi => {
            let mut j = j;
            let c = drop_thinking(j["choices"][0]["message"]["content"].as_str().unwrap_or(""));
            // a thinking model that used its whole answer thinking
            let thought = ["reasoning_content", "reasoning"].iter().any(|k| j["choices"][0]["message"][*k].as_str().is_some_and(|t| !t.is_empty()));
            if c.trim().is_empty() && thought {
                return Err("the model spent its whole answer thinking: pick a model without thinking, or turn its thinking off".into());
            }
            j["choices"][0]["message"]["content"] = json!(c);
            Ok(j)
        }
        Api::Anthropic => {
            if j["stop_reason"] == "refusal" {
                return Err("the model declined this one".into());
            }
            let text: String = j["content"].as_array().map(|a| a.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect()).unwrap_or_default();
            Ok(json!({ "choices": [{ "message": { "role": "assistant", "content": text }, "finish_reason": j["stop_reason"] }] }))
        }
    }
}

/// An answer word by word: `on_text` gets each new piece (false stops it).
pub fn stream(r: &Remote, body: &Value, idle: Duration, on_text: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
    need_key(r)?;
    let req = translate(r, body, true).to_string();
    let h = headers(r);
    let hs: Vec<(&str, &str)> = h.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut sse = Sse::default();
    let mut err: Option<String> = None;
    let mut raw = Vec::new();
    let mut go = true;
    let code = crate::net::send("POST", &endpoint(r), &hs, Some(&req), idle, &mut |b| {
        raw.extend_from_slice(&b[..b.len().min(4096usize.saturating_sub(raw.len()))]);
        for data in sse.push(b) {
            if data == "[DONE]" {
                continue;
            }
            let Ok(j) = serde_json::from_str::<Value>(&data) else { continue };
            let piece = match r.api {
                Api::OpenAi => j["choices"][0]["delta"]["content"].as_str().map(str::to_string),
                Api::Anthropic => {
                    if j["type"] == "error" {
                        err = Some(j["error"]["message"].as_str().unwrap_or("the model stopped with an error").to_string());
                    }
                    if j["type"] == "message_delta" && j["delta"]["stop_reason"] == "refusal" {
                        err = Some("the model declined this one".into());
                    }
                    (j["type"] == "content_block_delta" && j["delta"]["type"] == "text_delta").then(|| j["delta"]["text"].as_str().unwrap_or("").to_string())
                }
            };
            if let Some(p) = piece.filter(|p| !p.is_empty()) {
                if go && !on_text(&p) {
                    go = false;
                }
            }
        }
        go && err.is_none()
    })?;
    if code != 200 {
        return Err(why(code, &String::from_utf8_lossy(&raw)));
    }
    err.map_or(Ok(()), Err)
}

/// Meaning vectors for texts (OpenAI-style /embeddings; Anthropic has none).
pub fn embed(r: &Remote, texts: &[String], idle: Duration) -> Result<Vec<Vec<f32>>, String> {
    if r.api == Api::Anthropic {
        return Err("Anthropic has no search (embedding) models: pick another one for Find anything".into());
    }
    need_key(r)?;
    let h = headers(r);
    let hs: Vec<(&str, &str)> = h.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let req = json!({ "model": r.model, "input": texts }).to_string();
    let mut buf = Vec::new();
    let code = crate::net::send("POST", &format!("{}/embeddings", r.url), &hs, Some(&req), idle, &mut |b| {
        buf.extend_from_slice(b);
        true
    })?;
    let body = String::from_utf8_lossy(&buf).into_owned();
    if code != 200 {
        return Err(why(code, &body));
    }
    let j: Value = serde_json::from_str(&body).map_err(|_| "the model's answer was unreadable".to_string())?;
    let data = j["data"].as_array().ok_or("no vectors in the answer")?;
    Ok(data.iter().map(|d| d["embedding"].as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect()).unwrap_or_default()).collect())
}

/// Thinking models on other servers sometimes write their thoughts into the answer.
fn drop_thinking(s: &str) -> String {
    match (s.find("<think>"), s.find("</think>")) {
        (_, Some(end)) => s[end + "</think>".len()..].trim_start().to_string(),
        _ => s.to_string(),
    }
}

/// Server-sent events: the `data:` lines, joined per event, as they complete.
#[derive(Default)]
struct Sse {
    buf: String,
    data: Vec<String>,
}

impl Sse {
    fn push(&mut self, b: &[u8]) -> Vec<String> {
        self.buf.push_str(&String::from_utf8_lossy(b));
        let mut out = Vec::new();
        while let Some(i) = self.buf.find('\n') {
            let line = self.buf[..i].trim_end_matches('\r').to_string();
            self.buf.drain(..=i);
            if line.is_empty() {
                if !self.data.is_empty() {
                    out.push(self.data.join("\n"));
                    self.data.clear();
                }
            } else if let Some(d) = line.strip_prefix("data:") {
                self.data.push(d.trim_start().to_string());
            }
        }
        out
    }
}

// ------------------------------------------------------------------ the Test button

/// A single fixed sample must produce a usable embedding before a readiness test passes.
pub(super) fn checked_test_embedding(vectors: &[Vec<f32>]) -> Result<usize, String> {
    let vector = vectors.first().filter(|_| vectors.len() == 1)
        .ok_or("The search model did not return one embedding for the test sample.")?;
    if vector.is_empty() || vector.iter().any(|value| !value.is_finite()) || vector.iter().all(|value| *value == 0.0) {
        return Err("The search model returned an invalid embedding.".into());
    }
    Ok(vector.len())
}

pub(super) fn image_test_body() -> Value {
    json!({ "messages": [{ "role": "user", "content": [
        { "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{RED_PNG}") } },
        { "type": "text", "text": "What colour is this square? Reply with one word." },
    ] }], "max_tokens": 16, "temperature": 0 })
}

pub(super) fn structured_test_body() -> Value {
    json!({ "messages": [{ "role": "user", "content": "Return the JSON object with ready set to true." }],
        "max_tokens": 32, "temperature": 0,
        "response_format": { "type": "json_schema", "json_schema": { "name": "readiness", "strict": true,
            "schema": { "type": "object", "properties": { "ready": { "type": "boolean", "const": true } }, "required": ["ready"], "additionalProperties": false } } } })
}

pub(super) fn image_test_passed(response: &Value) -> bool {
    response["choices"][0]["message"]["content"].as_str().is_some_and(|answer| answer.trim().trim_matches(|character: char| !character.is_alphabetic()).eq_ignore_ascii_case("red"))
}

pub(super) fn structured_test_passed(response: &Value) -> bool {
    response["choices"][0]["message"]["content"].as_str().and_then(|answer| serde_json::from_str::<Value>(answer).ok())
        .is_some_and(|answer| answer.as_object().is_some_and(|object| object.len() == 1 && object.get("ready") == Some(&Value::Bool(true))))
}

/// Fixed samples only. A text response cannot certify vision or structured-output support.
pub fn test(role: Role) -> Result<Value, String> {
    let snapshot = super::modelstate::snapshot(role)?;
    let remote = remote(role).ok_or("this role runs on Deskbud's own model")?;
    let started = Instant::now();
    if role == Role::Embed {
        let vectors = embed(&remote, &["hello".into()], Duration::from_secs(60))?;
        let dimensions = checked_test_embedding(&vectors)?;
        snapshot.current()?;
        return Ok(json!({ "ok": true, "ms": started.elapsed().as_millis() as u64, "dims": dimensions, "cloud": remote.cloud, "capabilities": { "embeddings": true } }));
    }
    let body = json!({ "messages": [{ "role": "user", "content": "Reply with the single word: ready" }], "max_tokens": 16, "temperature": 0 });
    let response = chat(&remote, &body, Duration::from_secs(90))?;
    let text = response["choices"][0]["message"]["content"].as_str().unwrap_or("").trim().to_string();
    let mut capabilities = json!({ "text": !text.is_empty() });
    if remote.vision {
        snapshot.current()?;
        capabilities["images"] = json!(chat(&remote, &image_test_body(), Duration::from_secs(90)).is_ok_and(|response| image_test_passed(&response)));
    }
    if role == Role::Brain {
        snapshot.current()?;
        capabilities["structured"] = json!(chat(&remote, &structured_test_body(), Duration::from_secs(90)).is_ok_and(|response| structured_test_passed(&response)));
    }
    snapshot.current()?;
    Ok(json!({ "ok": !text.is_empty(), "ms": started.elapsed().as_millis() as u64, "capabilities": capabilities, "cloud": remote.cloud }))
}

/// A 16×16 red PNG.
const RED_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAF0lEQVR4nGP8z8BAEmAiTfmohlENQ0kDAD8vAR/nIMupAAAAAElFTkSuQmCC";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_model_endpoints_are_on_this_pc() {
        for endpoint in ["http://localhost:11434/v1", "http://127.0.0.2/v1", "http://[::1]:1234/v1"] {
            assert!(on_this_pc(endpoint), "{endpoint}");
        }
        for endpoint in ["http://192.168.1.2/v1", "https://models.example.com/v1", "https://localhost.example.com/v1", "file:///model", "bad address"] {
            assert!(!on_this_pc(endpoint), "{endpoint}");
        }
        let server = Remote { requires_key: false, key: None, ..remote(Api::OpenAi, "https://models.example.com/v1", false) };
        assert!(server.cloud && need_key(&server).is_ok());
        assert!(need_key(&Remote { requires_key: true, ..server }).is_err());
    }

    #[test]
    fn capability_tests_check_the_requested_result_not_just_any_answer() {
        let answer = |text: &str| json!({ "choices": [{ "message": { "content": text } }] });
        assert!(image_test_passed(&answer("Red.")));
        assert!(!image_test_passed(&answer("not red")));
        assert!(!image_test_passed(&answer("blue")));
        assert!(structured_test_passed(&answer(r#"{"ready":true}"#)));
        for text in ["ready", r#"{"ready":false}"#, r#"{"ready":true,"extra":1}"#] { assert!(!structured_test_passed(&answer(text))); }
    }

    fn remote(api: Api, url: &str, vision: bool) -> Remote {
        Remote { api, url: url.into(), model: "m".into(), key: Some("k".into()), vision, cloud: true, requires_key: true }
    }

    #[test]
    fn an_empty_or_invalid_embedding_does_not_pass_a_model_test() {
        for vectors in [vec![], vec![vec![]], vec![vec![0.0]], vec![vec![f32::NAN]], vec![vec![1.0], vec![2.0]]] {
            assert!(checked_test_embedding(&vectors).is_err());
        }
        assert_eq!(checked_test_embedding(&[vec![0.1, 0.2]]), Ok(2));
    }

    #[test]
    fn openai_requests_lose_llama_only_fields() {
        let body = json!({ "id_slot": 1, "cache_prompt": true, "logprobs": true, "chat_template_kwargs": { "enable_thinking": false }, "top_k": 20, "temperature": 0.4, "n_predict": 99,
            "messages": [{ "role": "user", "content": [{ "type": "text", "text": "hi" }, { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAA" } }] }] });
        let o = translate(&remote(Api::OpenAi, "http://localhost:11434/v1", false), &body, true);
        for k in ["id_slot", "cache_prompt", "chat_template_kwargs", "top_k", "n_predict", "logprobs"] {
            assert!(o.get(k).is_none(), "{k}");
        }
        assert_eq!(o["model"], "m");
        assert_eq!(o["max_tokens"], 99);
        assert_eq!(o["temperature"], 0.4);
        assert_eq!(o["stream"], true);
        // can't see: the picture is dropped, the words stay
        assert_eq!(o["messages"][0]["content"].as_array().unwrap().len(), 1);
        // on your own server "don't think" stays
        let o = translate(&Remote { cloud: false, requires_key: false, ..remote(Api::OpenAi, "http://localhost:11434/v1", false) }, &body, false);
        assert_eq!(o["chat_template_kwargs"]["enable_thinking"], false);
        // OpenAI's own API: max_completion_tokens
        let o = translate(&remote(Api::OpenAi, "https://api.openai.com/v1", true), &json!({ "max_tokens": 5, "messages": [] }), false);
        assert_eq!(o["max_completion_tokens"], 5);
        assert!(o.get("max_tokens").is_none());
    }

    #[test]
    fn anthropic_requests_take_its_own_shape() {
        let body = json!({ "temperature": 0, "max_tokens": 80,
            "messages": [
                { "role": "system", "content": "Be brief." },
                { "role": "user", "content": [{ "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,QUJD" } }, { "type": "text", "text": "what?" }] },
            ],
            "response_format": { "type": "json_schema", "json_schema": { "name": "out", "schema": { "type": "object", "properties": { "a": { "type": "string" } } } } } });
        let r = Remote { model: "claude-opus-5-5".into(), ..remote(Api::Anthropic, "https://api.anthropic.com", true) };
        let o = translate(&r, &body, false);
        assert_eq!(o["system"], "Be brief.");
        assert!(o.get("temperature").is_none(), "2026-10-21 refuses sampling settings");
        assert_eq!(o["max_tokens"], 80);
        assert_eq!(o["messages"].as_array().unwrap().len(), 1);
        assert_eq!(o["messages"][0]["content"][0], json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": "QUJD" } }));
        assert_eq!(o["output_config"]["format"]["type"], "json_schema");
        assert_eq!(o["output_config"]["format"]["schema"]["additionalProperties"], false);
        assert_eq!(o["output_config"]["effort"], "low");
        assert_eq!(o["fallbacks"], "default");
        assert_eq!(endpoint(&r), "https://api.anthropic.com/v1/messages");
        // an older model: no effort, no fallbacks
        let o = translate(&Remote { model: "claude-haiku-4-5".into(), ..r }, &body, false);
        assert!(o.get("fallbacks").is_none() && o["output_config"].get("effort").is_none());
    }

    #[test]
    fn reads_server_sent_events_across_pieces() {
        let mut s = Sse::default();
        assert!(s.push(b"data: {\"a\":").is_empty());
        assert_eq!(s.push(b"1}\r\n\r\nevent: x\ndata: [DONE]\n\n"), vec!["{\"a\":1}".to_string(), "[DONE]".to_string()]);
    }

    #[test]
    fn drops_written_out_thinking() {
        assert_eq!(drop_thinking("<think>hmm</think>\n\nHello"), "Hello");
        assert_eq!(drop_thinking("Hello"), "Hello");
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("trim_url", |t| { let _ = trim_url(t); }),
            ("drop_thinking", |t| { let _ = drop_thinking(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// Against a real OpenAI-style server: PROVIDER_URL=http://127.0.0.1:8499/v1 PROVIDER_MODEL=x
    /// cargo test --lib provider::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn talks_to_a_real_server() {
        let url = std::env::var("PROVIDER_URL").expect("PROVIDER_URL");
        let r = Remote { api: Api::OpenAi, url, model: std::env::var("PROVIDER_MODEL").unwrap_or("m".into()), key: None, vision: false, cloud: false, requires_key: false };
        // the same request text actions and the agent send (llama-only fields included)
        let body = json!({ "messages": [{ "role": "system", "content": "Reply with only the result." }, { "role": "user", "content": "<selected_text>\nteh cat sat\n</selected_text>\n\nTask: Fix the spelling." }],
            "max_tokens": 30, "temperature": 0, "id_slot": 1, "cache_prompt": true, "chat_template_kwargs": { "enable_thinking": false }, "logprobs": true });
        let t = Instant::now();
        let a = chat(&r, &body, Duration::from_secs(120)).expect("chat");
        let text = a["choices"][0]["message"]["content"].as_str().unwrap().to_string();
        eprintln!("chat {:.1} s: {text:?}", t.elapsed().as_secs_f32());
        assert!(text.to_lowercase().contains("the cat"));
        let mut pieces = Vec::new();
        stream(&r, &body, Duration::from_secs(120), &mut |p| { pieces.push(p.to_string()); true }).expect("stream");
        eprintln!("stream: {} pieces: {:?}", pieces.len(), pieces.concat());
        assert!(pieces.len() > 1 && pieces.concat().to_lowercase().contains("the cat"));
        // a JSON schema, as the agent asks
        let body = json!({ "messages": [{ "role": "user", "content": "Pick a colour." }], "max_tokens": 40, "temperature": 0,
            "response_format": { "type": "json_schema", "json_schema": { "name": "out", "schema": { "type": "object", "properties": { "colour": { "type": "string", "enum": ["red", "blue"] } }, "required": ["colour"] } } } });
        let a = chat(&r, &body, Duration::from_secs(120)).expect("schema");
        let out: Value = serde_json::from_str(a["choices"][0]["message"]["content"].as_str().unwrap()).expect("json");
        eprintln!("schema: {out}");
        assert!(["red", "blue"].contains(&out["colour"].as_str().unwrap()));
        if let Ok(u) = std::env::var("PROVIDER_EMBED_URL") {
            let e = Remote { url: u, ..r.clone() };
            let v = embed(&e, &["a red apple".into(), "a green pear".into()], Duration::from_secs(60)).expect("embed");
            eprintln!("embed: {} vectors of {}", v.len(), v[0].len());
            assert!(v.len() == 2 && v[0].len() > 100);
        }
        // a wrong address says so
        let bad = Remote { url: "http://127.0.0.1:1/v1".into(), ..r.clone() };
        eprintln!("bad: {:?}", chat(&bad, &body, Duration::from_secs(5)).unwrap_err());
    }
}
