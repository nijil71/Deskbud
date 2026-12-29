// Updates, two ways:
//  • Local (developers): `npm run release` builds a new installer and copies it into <project>/releases;
//    the running buddy notices the higher version and offers to install it. The folder is baked in at
//    compile time (independent of where Cargo keeps its build cache).
//  • GitHub releases (everyone): see "updates from GitHub releases" below.

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const BUNDLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "\\..\\releases");
// Builds made for distribution (the GitHub release workflow sets DESKBUD_RELEASE_BUILD) skip local
// updates entirely: on a user's PC the baked-in folder is meaningless, and updates come from GitHub.
const DISTRIBUTED: bool = option_env!("DESKBUD_RELEASE_BUILD").is_some();

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LocalUpdate {
    pub version: String,
    pub current: String,
    pub path: String,
}

/// "1.2.3" → (1, 2, 3, MAX); "1.2.3-test.4" → (1, 2, 3, 4). The last field ranks pre-releases:
/// local test builds count up, and the release itself (no suffix) outranks all of them.
fn ver(s: &str) -> Option<(u64, u64, u64, u64)> {
    let core = s.split('+').next()?;
    let (nums, pre) = match core.split_once('-') {
        Some((n, p)) => (n, Some(p)),
        None => (core, None),
    };
    let mut it = nums.split('.').map(|p| p.parse::<u64>().ok());
    let rank = match pre {
        None => u64::MAX,
        Some(p) => {
            let digits: String = p.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
            digits.parse().unwrap_or(0)
        }
    };
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0), rank))
}

/// `Deskbud_1.0.3_x64-setup.exe` → "1.0.3"
fn installer_version(name: &str) -> Option<&str> {
    let rest = name.strip_suffix("-setup.exe")?;
    let mut parts = rest.split('_');
    parts.next()?; // product name
    let v = parts.next()?;
    ver(v).map(|_| v)
}

pub fn find(current: &str) -> Option<LocalUpdate> {
    if DISTRIBUTED {
        return None;
    }
    find_in(Path::new(BUNDLE_DIR), current)
}

fn find_in(dir: &Path, current: &str) -> Option<LocalUpdate> {
    let cur = ver(current)?;
    let mut best: Option<((u64, u64, u64, u64), String, PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(v) = installer_version(&name) else { continue };
        let Some(vt) = ver(v) else { continue };
        if vt <= cur || best.as_ref().is_some_and(|b| vt <= b.0) {
            continue;
        }
        // Skip an installer that's still being written by a build in progress.
        let fresh = e.metadata().ok().and_then(|m| m.modified().ok())
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_none_or(|age| age < Duration::from_secs(10));
        if fresh {
            continue;
        }
        best = Some((vt, v.to_string(), e.path()));
    }
    best.map(|(_, version, path)| LocalUpdate { version, current: current.to_string(), path: path.to_string_lossy().into_owned() })
}

/// Run the installer the way tauri-plugin-updater does (passive UI, update mode, relaunch after).
/// The caller exits the app right after, so the installer can replace the exe.
pub fn launch_installer(path: &str) -> Result<(), String> {
    if DISTRIBUTED {
        return Err("Local updates only work in builds made with `npm run release`".into());
    }
    let p = Path::new(path);
    if !p.is_file() || installer_version(&p.file_name().unwrap_or_default().to_string_lossy()).is_none() {
        return Err("That installer is gone — rebuild and try again".into());
    }
    if !p.starts_with(BUNDLE_DIR) {
        return Err("Refusing to run an installer from outside the build folder".into());
    }
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    std::process::Command::new(p)
        .args(["/P", "/UPDATE", "/R"])
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't start the installer: {e}"))
}

// ------------------------------------------------------------------ updates from GitHub releases
//
// "Install updates automatically": the new installer is downloaded from the GitHub release in the
// background, checked against the release's SHA256SUMS.txt, and kept in %LOCALAPPDATA%\Deskbud-updates.
// It runs (passive, update mode, relaunch after) when you step away, or when you click "Update now".
// Only for per-user installs made with the setup .exe; MSI installs (IT) keep the "Download" button.

const RELEASES: &str = "https://github.com/nijil71/Deskbud/releases/download/";

fn updates_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Deskbud-updates"))
}

/// Installed per-user by the setup .exe (it lives under %LOCALAPPDATA%), so its installer can update it.
pub fn can_self_update() -> bool {
    let (Ok(exe), Some(local)) = (std::env::current_exe(), std::env::var_os("LOCALAPPDATA")) else { return false };
    exe.starts_with(PathBuf::from(local))
}

/// The line for `name` in a sha256sum file ("<hash>  <name>" or "<hash> *<name>").
fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.trim().split_once(char::is_whitespace)?;
        let file = file.trim().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
    })
}

/// The installer that was checked: its version, and the hash the release gave for it. Only in memory:
/// the file sits in a folder any program of yours can write to, so it's checked again before it runs.
static CHECKED: crate::sync::Mutex<Option<(String, String)>> = crate::sync::Mutex::new(None);

/// Download (or reuse) the installer for `version` and return its path once its checksum matches.
/// Never one that isn't newer than `current`.
pub fn fetch_release(version: &str, current: &str) -> Result<String, String> {
    if ver(version).is_none() || !version.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return Err("Odd version number".into());
    }
    if ver(version) <= ver(current) {
        return Err("That version isn't newer than this one".into());
    }
    if !can_self_update() {
        return Err("This copy wasn't installed with the setup program, so it can't update itself".into());
    }
    let dir = updates_dir().ok_or("No local app data folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = format!("Deskbud_{version}_x64-setup.exe");
    let base = format!("{RELEASES}v{version}/");
    let sums = crate::net::get(&format!("{base}SHA256SUMS.txt"), 64 * 1024, Duration::from_secs(30))?;
    let want = sum_for(&String::from_utf8_lossy(&sums), &name).ok_or("The release has no checksum for its installer")?;
    let path = dir.join(&name);
    // already downloaded (an earlier check, or before a restart)
    if std::fs::read(&path).is_ok_and(|b| crate::net::sha256(&b) == want) {
        *CHECKED.lock().unwrap() = Some((version.to_string(), want));
        return Ok(path.to_string_lossy().into_owned());
    }
    let bytes = crate::net::get(&format!("{base}{name}"), 80 * 1024 * 1024, Duration::from_secs(300))?;
    if crate::net::sha256(&bytes) != want {
        return Err("The download didn't match the release's checksum, so I threw it away".into());
    }
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
    // only the newest installer is kept
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy() != name {
            let _ = std::fs::remove_file(e.path());
        }
    }
    *CHECKED.lock().unwrap() = Some((version.to_string(), want));
    Ok(path.to_string_lossy().into_owned())
}

/// Run a downloaded installer (checked again first), like `launch_installer`. The caller quits right after.
pub fn launch_fetched(path: &str, version: &str) -> Result<(), String> {
    let dir = updates_dir().ok_or("No local app data folder")?;
    let p = Path::new(path);
    let name = format!("Deskbud_{version}_x64-setup.exe");
    if p.parent() != Some(dir.as_path()) || p.file_name().is_none_or(|n| n.to_string_lossy() != name) || !p.is_file() {
        return Err("That installer is gone. I'll download it again".into());
    }
    let want = CHECKED.lock().unwrap().clone().filter(|(v, _)| v == version).map(|(_, h)| h).ok_or("I'll download that installer again first")?;
    let _held = still_the_same(p, &want)?;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    std::process::Command::new(p)
        .args(["/P", "/UPDATE", "/R"])
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't start the installer: {e}"))
}

/// The installer is still what was checked. While the file it returns is open nobody can change or
/// replace it, so what was checked is what runs.
fn still_the_same(p: &Path, want: &str) -> Result<std::fs::File, String> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    let mut f = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(p).map_err(|e| format!("Couldn't open the installer: {e}"))?;
    let mut b = Vec::new();
    f.read_to_end(&mut b).map_err(|e| e.to_string())?;
    if want.is_empty() || crate::net::sha256(&b) != want {
        drop(f);
        let _ = std::fs::remove_file(p);
        return Err("That installer changed after I downloaded it, so I threw it away".into());
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_checksum_files() {
        let h = "a".repeat(64);
        let sums = format!("{h}  Deskbud_1.0.14_x64-setup.exe\n{}  Deskbud_1.0.14_x64_en-US.msi\n", "b".repeat(64));
        assert_eq!(sum_for(&sums, "Deskbud_1.0.14_x64-setup.exe"), Some(h.clone()));
        assert_eq!(sum_for(&format!("{h} *Deskbud_1.0.14_x64-setup.exe"), "Deskbud_1.0.14_x64-setup.exe"), Some(h.clone()));
        assert_eq!(sum_for(&sums, "Deskbud_1.0.13_x64-setup.exe"), None);
        assert_eq!(sum_for("xyz  Deskbud_1.0.14_x64-setup.exe", "Deskbud_1.0.14_x64-setup.exe"), None);
    }

    #[test]
    fn an_installer_that_changed_never_runs() {
        let d = std::env::temp_dir().join(format!("deskbud-installer-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("a-setup.exe");
        // a real program, so it's sure to start while it's held
        let exe = std::path::PathBuf::from(std::env::var("SystemRoot").unwrap()).join(r"System32\whoami.exe");
        std::fs::copy(exe, &p).unwrap();
        let want = crate::net::sha256(&std::fs::read(&p).unwrap());
        let held = still_the_same(&p, &want).unwrap();
        assert!(std::fs::write(&p, "evil").is_err() && std::fs::remove_file(&p).is_err() && std::fs::rename(&p, d.join("b")).is_err(), "nobody swaps it now");
        assert!(std::process::Command::new(&p).output().unwrap().status.success(), "but it runs");
        drop(held);
        std::fs::write(&p, "evil").unwrap();
        assert!(still_the_same(&p, &want).is_err() && !p.exists());
        let _ = std::fs::remove_dir_all(&d);
        // not checked by this Deskbud, or older than it
        assert!(launch_fetched(&updates_dir().unwrap().join("Deskbud_9.9.9_x64-setup.exe").to_string_lossy(), "9.9.9").is_err());
        assert!(fetch_release("1.0.0", "2.0.0").unwrap_err().contains("newer") && fetch_release("2.0.0", "2.0.0").unwrap_err().contains("newer"));
    }

    #[test]
    fn parses_installer_names() {
        assert_eq!(installer_version("Deskbud_1.0.3_x64-setup.exe"), Some("1.0.3"));
        assert_eq!(installer_version("Deskbud_1.10.0_x64-setup.exe"), Some("1.10.0"));
        assert_eq!(installer_version("Deskbud_1.0.3_x64_en-US.msi"), None);
        assert_eq!(installer_version("random-setup.exe"), None);
        assert!(ver("1.10.0") > ver("1.9.9"));
        assert_eq!(installer_version("Deskbud_1.0.8-test.2_x64-setup.exe"), Some("1.0.8-test.2"));
        assert!(ver("1.0.8-test.2") > ver("1.0.8-test.1"));
        assert!(ver("1.0.8-test.10") > ver("1.0.8-test.9"));
        assert!(ver("1.0.8") > ver("1.0.8-test.9"));
        assert!(ver("1.0.8-test.1") > ver("1.0.7"));
    }

    #[test]
    fn picks_highest_newer_finished_installer() {
        let d = std::env::temp_dir().join("deskbud-update-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let old = SystemTime::now() - Duration::from_secs(60);
        for n in ["Deskbud_1.0.0_x64-setup.exe", "Deskbud_1.0.2_x64-setup.exe", "Deskbud_1.0.10_x64-setup.exe", "Deskbud_1.0.11_x64-setup.exe"] {
            let f = std::fs::File::create(d.join(n)).unwrap();
            if n != "Deskbud_1.0.11_x64-setup.exe" { f.set_modified(old).unwrap(); } // 1.0.11 is "still building"
        }
        let u = find_in(&d, "1.0.1").unwrap();
        assert_eq!(u.version, "1.0.10");
        assert!(find_in(&d, "1.0.10").is_none());
        assert!(find_in(&d, "2.0.0").is_none());
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("ver", |t| { let _ = ver(t); }),
            ("installer_version", |t| { let _ = installer_version(t); }),
            ("sum_for", |t| { let _ = sum_for(t, "a.exe"); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
