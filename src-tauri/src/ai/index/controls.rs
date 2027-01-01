//! Index controls serialize against in-flight commits, including late model responses.
use super::*;
use std::sync::{OnceLock, RwLock};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Control { paused: bool }
static EPOCH: RwLock<u64> = RwLock::new(0);
pub(super) static LAST_SCAN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(super) static QUEUED: AtomicUsize = AtomicUsize::new(0);
pub(super) static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

fn control() -> &'static Mutex<Control> {
    static CONTROL: OnceLock<Mutex<Control>> = OnceLock::new();
    CONTROL.get_or_init(|| Mutex::new(std::fs::read_to_string(dir().join("index-controls.json")).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()))
}
pub(super) fn epoch() -> u64 { *EPOCH.read().unwrap() }
pub(super) fn paused() -> bool { control().lock().unwrap().paused }
fn with_epoch<T>(generation: u64, operation: impl FnOnce() -> T) -> Option<T> {
    let guard = EPOCH.read().unwrap();
    if *guard != generation { return None; }
    Some(operation())
}
pub(super) fn commit_if_current(generation: u64, operation: impl FnOnce()) -> bool {
    with_epoch(generation, || {
        if paused() || !super::super::aicfg::has(super::super::aicfg::Feature::Find) { return false; }
        operation();
        true
    }).unwrap_or(false)
}

pub(super) fn persist(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    std::fs::create_dir_all(dir()).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("tmp");
    let result = (|| {
        let mut file = std::fs::File::create(&temporary).map_err(|error| error.to_string())?;
        file.write_all(bytes).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        std::fs::rename(&temporary, path).map_err(|error| error.to_string())
    })();
    if result.is_err() { let _ = std::fs::remove_file(temporary); }
    result
}

#[tauri::command]
pub fn index_status() -> Value {
    let _ = store();
    let entries = store().lock().unwrap();
    let indexed = entries.values().filter(|entry| !entry.failed && !entry.vec.is_empty()).count();
    let failed = entries.values().filter(|entry| entry.failed).count();
    let waiting_vectors = entries.values().filter(|entry| !entry.failed && entry.vec.is_empty()).count();
    drop(entries);
    let enabled = super::super::aicfg::has(super::super::aicfg::Feature::Find);
    let error = LAST_ERROR.lock().unwrap().clone();
    let (state, reason) = if std::env::var("DESKBUD_NO_INDEX").is_ok() { ("paused", "Disabled by DESKBUD_NO_INDEX".to_string()) }
        else if paused() { ("paused", "Paused by you. Resume when you want files indexed again.".into()) }
        else if !enabled { ("paused", "Find anything or AI is off. Enable it in Settings → AI.".into()) }
        else if !error.is_empty() { ("blocked", error) }
        else if let Err(reason) = away() { ("waiting", format!("Waiting: {reason}. Indexing resumes while you're away, with enough power and memory.")) }
        else if WORKING.load(Ordering::Relaxed) { ("running", "Reading one file at a time.".into()) }
        else { ("waiting", "Waiting for the next scan or model. First scan starts about 90 seconds after launch.".into()) };
    let roots: Vec<Value> = super::super::agent::folders("any").into_iter().map(|(name, path)| json!({"name": name, "path": path})).collect();
    json!({"state": state, "reason": reason, "paused": paused(), "enabled": enabled, "indexed": indexed, "failed": failed,
        "queued": QUEUED.load(Ordering::Relaxed), "waitingVectors": waiting_vectors, "lastScan": LAST_SCAN.load(Ordering::Relaxed),
        "roots": roots, "excludedFolders": SKIP_DIRS, "projectMarkers": PROJECT_MARKS, "path": store_path()})
}

/// Delete/rebuild changes cached data only, never originals or installed models.
#[tauri::command]
pub fn index_control(action: String) -> Result<(), String> {
    if !["pause", "resume", "delete", "rebuild"].contains(&action.as_str()) { return Err("Unknown index action.".into()); }
    let _ = store();
    let mut generation = EPOCH.write().unwrap();
    let proposed = Control { paused: ["pause", "delete"].contains(&action.as_str()) };
    persist(&dir().join("index-controls.json"), &serde_json::to_vec(&proposed).map_err(|error| error.to_string())?)
        .map_err(|error| format!("Could not save the index setting. Check free space and folder access, then retry. ({error})"))?;
    *control().lock().unwrap() = proposed;
    *generation += 1;
    if ["delete", "rebuild"].contains(&action.as_str()) {
        let empty = Store { files: Vec::new(), embed: STORE_SIG.lock().unwrap().clone().unwrap_or_default(), last_scan: 0 };
        if let Err(error) = persist(&store_path(), &serde_json::to_vec(&empty).map_err(|error| error.to_string())?) {
            *control().lock().unwrap() = Control { paused: true };
            let _ = persist(&dir().join("index-controls.json"), b"{\"paused\":true}");
            return Err(format!("Could not clear the saved index. Indexing is paused; check folder access and retry. ({error})"));
        }
        store().lock().unwrap().clear();
        LAST_SCAN.store(0, Ordering::Relaxed);
        DONE.store(0, Ordering::Relaxed);
        TOTAL.store(0, Ordering::Relaxed);
    }
    QUEUED.store(0, Ordering::Relaxed);
    WORKING.store(false, Ordering::Relaxed);
    LAST_ERROR.lock().unwrap().clear();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_index_response_cannot_commit_after_reset() {
        // A future generation always fails, without mutating files or global controls.
        let mut committed = false;
        let accepted = with_epoch(epoch().wrapping_add(1), || committed = true);
        assert!(accepted.is_none());
        assert!(!committed);
        assert!(with_epoch(epoch(), || committed = true).is_some());
        assert!(committed);
    }
}
