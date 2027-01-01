//! Model identity and short commit guards. Inference never holds the configuration lock.
use super::aicfg::{self, Choice, Role};
use std::path::{Path, PathBuf};
use std::sync::{RwLock, RwLockWriteGuard};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

static CHANGE: RwLock<()> = RwLock::new(());
static REVISION: AtomicU64 = AtomicU64::new(0);
const CHANGED: &str = "The model selection or file changed while this request was running. Its old result was discarded. Try again.";
const MISSING: &str = "The selected model file is missing or is not a file. Choose an existing .gguf in Settings → AI, or explicitly select Deskbud's model.";

#[derive(Clone)]
pub(super) struct Snapshot {
    role: Role,
    revision: u64,
    pub signature: String,
}

pub(super) fn change_guard() -> RwLockWriteGuard<'static, ()> {
    CHANGE.write().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(super) fn changed() {
    REVISION.fetch_add(1, Ordering::SeqCst);
}

pub(super) fn selected_file(role: Role) -> Result<Option<PathBuf>, String> {
    file_choice(aicfg::get().models.get(role))
}

fn file_choice(choice: &Choice) -> Result<Option<PathBuf>, String> {
    let Choice::File { path } = choice else { return Ok(None) };
    let path = PathBuf::from(path.trim());
    if !path.is_file() { return Err(MISSING.into()); }
    Ok(Some(path))
}

fn file_identity(path: &Path) -> String {
    match path.metadata() {
        Ok(metadata) => format!("{}|{}|{:?}|{:?}", path.to_string_lossy(), metadata.len(), metadata.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()), metadata.created().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok())),
        Err(_) => format!("{}|missing", path.to_string_lossy()),
    }
}

fn signature(role: Role) -> Result<String, String> {
    let configuration = aicfg::get();
    let choice = configuration.models.get(role);
    let selected = file_choice(choice)?;
    let mut files = Vec::new();
    if let Some(path) = selected {
        if role == Role::Brain {
            if let Some(projector) = super::engine::mmproj_for(&path) { files.push(projector); }
        }
        files.push(path);
    } else if matches!(choice, Choice::Default) {
        let directories: &[&str] = if role == Role::Embed { &["embed"] } else { &["models", "agent-models", "mmproj"] };
        for directory in directories {
            files.extend(super::engine::ggufs(&super::engine::llm_dir().join(directory)).into_iter().map(|model| model.0));
        }
    }
    files.sort();
    let identities: Vec<String> = files.iter().map(|path| file_identity(path)).collect();
    Ok(format!("{}|{}|{}", configuration.on, serde_json::to_string(choice).map_err(|error| error.to_string())?, identities.join(";")))
}

pub(super) fn snapshot(role: Role) -> Result<Snapshot, String> {
    let _guard = CHANGE.read().unwrap_or_else(|poisoned| poisoned.into_inner());
    Ok(Snapshot { role, revision: REVISION.load(Ordering::SeqCst), signature: signature(role)? })
}

impl Snapshot {
    pub fn current(&self) -> Result<(), String> { with_current(&[self], || ()) }
}

/// Keep a settings change from landing between validation and a short in-memory/index commit.
pub(super) fn with_current<T>(snapshots: &[&Snapshot], commit: impl FnOnce() -> T) -> Result<T, String> {
    let _guard = CHANGE.read().unwrap_or_else(|poisoned| poisoned.into_inner());
    for snapshot in snapshots {
        if snapshot.revision != REVISION.load(Ordering::SeqCst) || signature(snapshot.role)? != snapshot.signature {
            return Err(CHANGED.into());
        }
    }
    Ok(commit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_obsolete_request_cannot_commit_an_index_or_readiness_result() {
        let obsolete = Snapshot { role: Role::Embed, revision: u64::MAX, signature: String::new() };
        let mut committed = false;
        assert!(with_current(&[&obsolete], || committed = true).is_err());
        assert!(!committed);
    }

    #[test]
    fn an_explicit_missing_or_empty_file_never_becomes_a_default() {
        for path in ["", "not-an-existing-selected-model.gguf"] {
            assert!(file_choice(&Choice::File { path: path.into() }).is_err());
        }
        assert_eq!(file_choice(&Choice::Default).unwrap(), None);
    }

    #[test]
    fn replacing_a_file_at_the_same_path_changes_its_identity() {
        let directory = std::env::temp_dir().join(format!("deskbud-model-identity-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("selected.gguf");
        std::fs::write(&path, b"first").unwrap();
        let before = file_identity(&path);
        std::fs::write(&path, b"replacement model").unwrap();
        assert_ne!(before, file_identity(&path));
        std::fs::remove_file(&path).unwrap();
        assert_ne!(before, file_identity(&path));
        let _ = std::fs::remove_dir_all(directory);
    }
}
