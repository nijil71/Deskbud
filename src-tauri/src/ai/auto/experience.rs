//! Non-executing review and a privacy-conscious, bounded local run journal.
use super::*;

const HISTORY_LIMIT: usize = 100;
const HISTORY_SECONDS: u64 = 7 * 24 * 3600;
const EVENT_LIMIT: usize = 32;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct RunEntry {
    id: u64,
    automation: u64,
    at: u64,
    state: String,
    events: Vec<String>,
}

fn prune(history: &mut Vec<RunEntry>, now: u64) {
    history.retain(|entry| now.saturating_sub(entry.at) <= HISTORY_SECONDS);
    for entry in history.iter_mut() { entry.events.truncate(EVENT_LIMIT); }
    let excess = history.len().saturating_sub(HISTORY_LIMIT);
    history.drain(..excess);
}

fn append_event(entry: &mut RunEntry, message: &str) {
    if entry.events.last().is_some_and(|event| event == message) { return; }
    // Keep the first events and the latest outcome, including for a long-running multi-step job.
    entry.events.truncate(EVENT_LIMIT - 1);
    entry.events.push(message.into());
}

pub(super) fn begin(automation: u64) -> u64 {
    static NEXT_RUN: AtomicU64 = AtomicU64::new(0);
    let minimum = KEPT.lock().unwrap().history.iter().map(|entry| entry.id).max().unwrap_or(0).max(buddycmd::unix() * 1000);
    let id = NEXT_RUN.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |previous| Some(previous.max(minimum) + 1)).unwrap().max(minimum) + 1;
    let result = transact(|kept| {
        prune(&mut kept.history, buddycmd::unix());
        kept.history.push(RunEntry { id, automation, at: buddycmd::unix(), state: "queued".into(), events: vec!["Trigger observed. Waiting for Deskbud and a safe moment to run.".into()] });
        prune(&mut kept.history, buddycmd::unix());
        Ok(())
    });
    if let Err(error) = result { save_error(&error); }
    id
}

/// Only fixed descriptions belong here: never raw trigger text, file paths or action results.
pub(super) fn update(id: u64, state: &str, message: &str) {
    if id == 0 { return; }
    if !KEPT.lock().unwrap().history.iter().any(|entry| entry.id == id && (entry.state != state || entry.events.last().is_none_or(|event| event != message))) { return; }
    let result = transact(|kept| {
        prune(&mut kept.history, buddycmd::unix());
        if let Some(entry) = kept.history.iter_mut().find(|entry| entry.id == id) {
            entry.state = state.into();
            append_event(entry, message);
        }
        Ok(())
    });
    if let Err(error) = result { save_error(&error); }
}

pub(super) fn recover() {
    let result = transact(|kept| {
        prune(&mut kept.history, buddycmd::unix());
        for entry in &mut kept.history {
            if ["queued", "running", "waiting", "approval", "blocked"].contains(&entry.state.as_str()) {
                entry.state = "interrupted".into();
                append_event(entry, "Deskbud closed before this run finished. It was not retried automatically.");
            }
        }
        Ok(())
    });
    if let Err(error) = result { save_error(&error); }
}

#[tauri::command]
pub fn auto_history(clear: bool) -> Result<Value, String> {
    if clear {
        transact(|kept| { kept.history.clear(); Ok(()) })?;
    }
    let mut kept = KEPT.lock().unwrap();
    let now = buddycmd::unix();
    if kept.history.iter().any(|entry| now.saturating_sub(entry.at) > HISTORY_SECONDS) {
        commit(&mut kept, |proposed| { prune(&mut proposed.history, now); Ok(()) }, |proposed| save_to(&file(), proposed))?;
    }
    Ok(json!(kept.history.iter().rev().collect::<Vec<_>>()))
}

#[tauri::command]
pub fn auto_screen_access(pause: bool) -> Result<usize, String> {
    if pause {
        transact(|kept| {
            for automation in &mut kept.autos {
                if automation.when.iter().any(|moment| moment.on == "screen") { set_enabled(automation, false); }
            }
            Ok(())
        })?;
    }
    Ok(all().iter().filter(|automation| automation.on && automation.when.iter().any(|moment| moment.on == "screen")).count())
}

fn validate_moment(moment: &Moment) -> Result<(), String> {
    if [&moment.of, &moment.app, &moment.folder, &moment.at, &moment.only, &moment.n].iter().any(|text| text.len() > 2000) {
        return Err("Trigger fields must be under 2000 characters.".into());
    }
    if ["app_open", "app_close", "screen", "phrase", "wifi"].contains(&moment.on.as_str()) && moment.of.trim().is_empty() {
        return Err("Enter what this trigger should match: an app, text, phrase or Wi-Fi name.".into());
    }
    if moment.on == "screen" && moment.app.trim().is_empty() { return Err("Choose the app whose screen text should be checked.".into()); }
    if !moment.n.is_empty() {
        match moment.on.as_str() {
            "battery_low" | "battery_full" => {
                if !moment.n.parse::<u32>().is_ok_and(|percent| percent <= 100) { return Err("Enter a battery threshold from 0 to 100.".into()); }
            }
            "away" | "meeting" => {
                if !buddycmd::secs_in(&moment.n).is_some_and(|seconds| seconds > 0) { return Err("Enter a duration such as 5 minutes.".into()); }
            }
            _ => return Err("This trigger does not support a threshold or duration. Clear that field.".into()),
        }
    }
    if !moment.at.is_empty() && moment.on != "time" { return Err("Only a time trigger supports a schedule. Clear the schedule field.".into()); }
    if !moment.folder.is_empty() && moment.on != "file" { return Err("Use File appears for a custom folder. Clear the folder field for this trigger.".into()); }
    if !moment.app.is_empty() && !["screen", "message", "mail"].contains(&moment.on.as_str()) { return Err("This trigger does not support an app filter. Clear the app field.".into()); }
    if !moment.only.is_empty() && when::limits(&moment.only).is_none() { return Err("Only if supports days, hours, call or battery conditions. Enter one supported condition.".into()); }
    Ok(())
}

/// Typed fields go back through the same planner and guards as natural language drafts.
#[tauri::command]
pub async fn auto_review(moments: Vec<Moment>, doing: String, every: bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if moments.is_empty() || moments.len() > 8 { return Err("Choose between one and eight triggers.".into()); }
        if doing.trim().is_empty() || doing.len() > 2000 { return Err("Describe an action in 1–2000 characters.".into()); }
        if moments.iter().any(|moment| !happens::KINDS.contains(&moment.on.as_str())) { return Err("That trigger is not supported. Choose one from the list.".into()); }
        if moments.len() > 1 && moments.iter().any(|moment| moment.on == "time") { return Err("Use a separate automation for each schedule. A schedule cannot be combined with other triggers.".into()); }
        for moment in &moments { validate_moment(moment)?; }
        let rule = Rule { now: String::new(), when: moments, doing, each: Some(every) };
        let mut automation = build(&rule, "")?;
        automation.said = format!("{}, {}", when_says(&automation), automation.doing);
        Ok(json!({"auto": automation, "show": shown(&automation)}))
    }).await.map_err(|error| error.to_string())?
}

fn inspection(automation: &Auto) -> Value {
    let conditions: Vec<Value> = automation.when.iter().map(|moment| json!({
        "trigger": happens::describe(moment), "condition": moment.only,
        "passesNow": allowed(&moment.only), "folder": happens::folder_of(moment).map(|path| path.to_string_lossy().to_string()),
    })).collect();
    json!({
        "conditions": conditions,
        "steps": automation.steps.iter().map(|step| json!({"description": step.said, "approval": asks(step), "countdown": power(step).is_some()})).collect::<Vec<_>>(),
        "note": "Preview does not execute actions, read file contents or load a model. Conditions are checked again when a real trigger arrives. Deskbud must be open. Missed event triggers are not replayed. Scheduled actions may catch up once within 2 hours (power actions: 2 minutes). Queued runs expire after four hours."
    })
}

#[tauri::command]
pub fn auto_preview(automation: Auto) -> Result<Value, String> {
    if automation.when.is_empty() || automation.steps.is_empty() { return Err("Review the trigger and action first.".into()); }
    Ok(inspection(&automation))
}

/// Bind Run now to the exact saved automation and newest matching file reviewed by the user.
fn run_context(automation: &Auto) -> Result<It, String> {
    let file = automation.when.iter().find_map(newest);
    let needs_context = automation.when.iter().any(|moment| ["download", "file", "screenshot", "usb", "message", "mail", "copy"].contains(&moment.on.as_str())) && automation.steps.iter().any(about_it);
    if needs_context && file.is_none() { return Err("No matching file is available. Message and clipboard actions need a real trigger; wait for that event.".into()); }
    Ok(It { what: "You chose Run now.".into(), file, ..Default::default() })
}

fn fingerprint(automation: &Auto, context: &It) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    // Exclude counters/last result, which can change while the review is open.
    serde_json::to_string(&(&automation.when, &automation.steps, automation.every, automation.on)).unwrap_or_default().hash(&mut hasher);
    context.file.hash(&mut hasher);
    if let Some(metadata) = context.file.as_ref().and_then(|path| std::fs::metadata(path).ok()) {
        metadata.len().hash(&mut hasher);
        metadata.modified().ok().hash(&mut hasher);
    }
    hasher.finish().to_string()
}

#[tauri::command]
pub fn auto_run_review(id: u64, confirmation: Option<String>) -> Result<Value, String> {
    let automation = all().into_iter().find(|automation| automation.id == id).ok_or("That automation is gone.")?;
    let context = run_context(&automation)?;
    let token = fingerprint(&automation, &context);
    if let Some(confirmation) = confirmation {
        if confirmation != token { return Err("The automation or selected file changed. Review Run now again before continuing.".into()); }
        // Manual runs deliberately bypass scheduling/conditions; disclose that in the review.
        if !fire(&automation, context, true, "") { return Err("This automation already has a matching run queued. Inspect Run history before trying again.".into()); }
        return Ok(json!({"queued": true}));
    }
    Ok(json!({"token": token, "target": context.file.map(|path| path.to_string_lossy().to_string()), "preview": inspection(&automation)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn journal_is_bounded_and_expires_without_retaining_content() {
        let now = 2_000_000;
        let mut history: Vec<RunEntry> = (0..140).map(|index| RunEntry { id: index, at: now, ..Default::default() }).collect();
        history.insert(0, RunEntry { at: now - HISTORY_SECONDS - 1, ..Default::default() });
        prune(&mut history, now);
        assert_eq!(history.len(), HISTORY_LIMIT);
        assert_eq!(history[0].id, 40);
    }
    #[test]
    fn run_review_invalidates_changed_actions_but_not_counters() {
        let mut automation = Auto::default();
        let context = It::default();
        let original = fingerprint(&automation, &context);
        automation.runs = 10;
        assert_eq!(original, fingerprint(&automation, &context));
        automation.every = true;
        assert_ne!(original, fingerprint(&automation, &context));
    }
    #[test]
    fn a_long_run_keeps_its_latest_outcome_without_duplicate_events() {
        let mut entry = RunEntry::default();
        for index in 0..100 { append_event(&mut entry, &format!("Action step {index}.")); }
        append_event(&mut entry, "All action steps completed.");
        append_event(&mut entry, "All action steps completed.");
        assert_eq!(entry.events.len(), EVENT_LIMIT);
        assert_eq!(entry.events[0], "Action step 0.");
        assert_eq!(entry.events.last().unwrap(), "All action steps completed.");
    }
    #[test]
    fn structured_fields_reject_unsupported_conditions_and_invalid_thresholds() {
        let mut moment = Moment { on: "call_end".into(), only: "when it rains".into(), ..Default::default() };
        assert!(validate_moment(&moment).is_err());
        moment.only = "on weekdays".into();
        assert!(validate_moment(&moment).is_ok());
        moment.on = "battery_low".into();
        for threshold in ["twenty", "101", "-1"] {
            moment.n = threshold.into();
            assert!(validate_moment(&moment).is_err());
        }
        moment.n = "20".into();
        assert!(validate_moment(&moment).is_ok());
    }
    #[test]
    fn preview_reports_each_action_and_its_guards() {
        let automation = Auto { when: vec![Moment { on: "call_end".into(), ..Default::default() }],
            steps: vec![step("shut down the PC", "shutdown", &[]), step("delete it", "file_trash", &[])], ..Default::default() };
        let preview = inspection(&automation);
        assert_eq!(preview["steps"][0]["countdown"], true);
        assert_eq!(preview["steps"][1]["approval"], true);
        assert_eq!(preview["steps"].as_array().unwrap().len(), 2);
    }
}
