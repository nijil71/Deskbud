//! User character packs in %APPDATA%\com.deskbud.app\characters\.
//! Each pack is a folder with character.json or pack.json plus local state images.
//! Paths stay inside the pack; SVG is sanitised; missing states fall back to idle.

use crate::skins;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_JSON: u64 = 32_000;
const MAX_SVG: usize = 48_000;
const MAX_IMAGE: u64 = 512_000;
const MAX_PACK: u64 = 2_000_000;
const MAX_PACKS: usize = 40;
const STATES: &[&str] = &["idle", "walk", "working", "happy", "sleep", "alert"];

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CharAsset {
    pub kind: String,
    pub mime: String,
    pub src: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CharacterPack {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub scale: f64,
    pub flip_on_left: bool,
    pub pixelated: bool,
    pub states: serde_json::Map<String, Value>,
}

pub fn characters_dir() -> Option<PathBuf> {
    Some(skins::data_dir()?.join("characters"))
}

pub fn ensure_characters_dir() -> Result<PathBuf, String> {
    let dir = characters_dir().ok_or("No data folder")?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    if b.is_empty() || b.len() > 48 || id == "builtin" {
        return false;
    }
    let first = b[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    b.iter()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'-')
}

pub fn safe_file_name(name: &str) -> bool {
    let n = name.trim();
    if n.is_empty() || n.len() > 64 {
        return false;
    }
    if n.contains("..") || n.contains('/') || n.contains('\\') || n.contains(':') || n.contains('%') {
        return false;
    }
    if n.contains("://") || n.starts_with("//") {
        return false;
    }
    let lower = n.to_ascii_lowercase();
    let ok_ext = lower.ends_with(".png")
        || lower.ends_with(".webp")
        || lower.ends_with(".svg")
        || lower.ends_with(".gif");
    ok_ext
        && lower
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

fn inside_pack(pack: &Path, file: &Path) -> bool {
    let Ok(root) = fs::canonicalize(pack) else { return false };
    let Ok(real) = fs::canonicalize(file) else { return false };
    real.starts_with(&root)
}

fn mime_of(name: &str) -> &'static str {
    let n = name.to_ascii_lowercase();
    if n.ends_with(".png") {
        "image/png"
    } else if n.ends_with(".webp") {
        "image/webp"
    } else if n.ends_with(".gif") {
        "image/gif"
    } else {
        "image/svg+xml"
    }
}

fn magic_ok(name: &str, bytes: &[u8]) -> bool {
    let n = name.to_ascii_lowercase();
    if n.ends_with(".png") {
        bytes.starts_with(&[0x89, b'P', b'N', b'G'])
    } else if n.ends_with(".gif") {
        bytes.starts_with(b"GIF8")
    } else if n.ends_with(".webp") {
        bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP"
    } else if n.ends_with(".svg") {
        let text = String::from_utf8_lossy(bytes);
        let t = text.trim_start();
        t.starts_with('<')
    } else {
        false
    }
}

fn b64(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
        out.push(T[(b0 >> 2) as usize] as char);
        out.push(T[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(T[(((b1 & 15) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < bytes.len() {
            out.push(T[(b2 & 63) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

fn read_bytes(path: &Path, max: u64) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > max {
        return None;
    }
    fs::read(path).ok()
}

fn load_asset(pack_dir: &Path, name: &str) -> Option<CharAsset> {
    if !safe_file_name(name) {
        return None;
    }
    let path = pack_dir.join(name);
    if !inside_pack(pack_dir, &path) {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".svg") {
        let bytes = read_bytes(&path, MAX_SVG as u64)?;
        if !magic_ok(name, &bytes) {
            return None;
        }
        let text = String::from_utf8(bytes).ok()?;
        let clean = skins::sanitize_svg(&text);
        if clean.is_empty() {
            return None;
        }
        return Some(CharAsset {
            kind: "svg".into(),
            mime: "image/svg+xml".into(),
            src: clean,
        });
    }
    let bytes = read_bytes(&path, MAX_IMAGE)?;
    if !magic_ok(name, &bytes) {
        return None;
    }
    let mime = mime_of(name);
    Some(CharAsset {
        kind: "img".into(),
        mime: mime.into(),
        src: format!("data:{mime};base64,{}", b64(&bytes)),
    })
}

fn pack_bytes(dir: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .filter_map(|e| fs::metadata(e.path()).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

fn clamp_scale(v: Option<&Value>) -> f64 {
    let n = v.and_then(|x| x.as_f64()).unwrap_or(1.0);
    if !n.is_finite() {
        return 1.0;
    }
    n.clamp(0.4, 2.2)
}

fn manifest_path(dir: &Path) -> Option<PathBuf> {
    let a = dir.join("character.json");
    if a.is_file() {
        return Some(a);
    }
    let b = dir.join("pack.json");
    if b.is_file() {
        return Some(b);
    }
    None
}

fn guess_idle(dir: &Path) -> Option<String> {
    for name in ["idle.svg", "idle.png", "idle.webp", "idle.gif"] {
        if dir.join(name).is_file() {
            return Some(name.into());
        }
    }
    None
}

pub fn load_pack_dir(dir: &Path) -> Option<CharacterPack> {
    if pack_bytes(dir) > MAX_PACK {
        return None;
    }
    let stem = dir.file_name()?.to_string_lossy().to_ascii_lowercase();
    let man = manifest_path(dir)?;
    if !inside_pack(dir, &man) {
        return None;
    }
    let text = fs::read_to_string(&man).ok()?;
    if text.len() as u64 > MAX_JSON {
        return None;
    }
    let raw: Value = serde_json::from_str(&text).ok()?;
    parse_pack(&raw, &stem, dir)
}

pub fn parse_pack(raw: &Value, fallback_id: &str, dir: &Path) -> Option<CharacterPack> {
    let obj = raw.as_object()?;
    let id = obj
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or(fallback_id)
        .trim()
        .to_ascii_lowercase();
    if !valid_id(&id) {
        return None;
    }
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(&id)
        .trim();
    let name = if name.is_empty() {
        id.clone()
    } else {
        name.chars().take(40).collect()
    };
    let author = obj
        .get("author")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(40)
        .collect();
    let version = obj
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("1.0.0")
        .chars()
        .take(20)
        .collect();
    let states_in = obj.get("states").and_then(|v| v.as_object());
    let mut files: Vec<(String, String)> = Vec::new();
    for key in STATES {
        let named = states_in
            .and_then(|s| s.get(*key))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string());
        if let Some(file) = named {
            if !safe_file_name(&file) {
                // An explicit idle path that leaves the pack is a hard reject.
                if *key == "idle" {
                    return None;
                }
                continue;
            }
            files.push(((*key).to_string(), file));
        }
    }
    if !files.iter().any(|(k, _)| k == "idle") {
        if let Some(idle) = guess_idle(dir) {
            files.push(("idle".into(), idle));
        }
    }
    let mut states = serde_json::Map::new();
    for (key, file) in files {
        if let Some(asset) = load_asset(dir, &file) {
            states.insert(key, serde_json::to_value(asset).ok()?);
        }
    }
    if !states.contains_key("idle") {
        return None;
    }
    Some(CharacterPack {
        id,
        name,
        author,
        version,
        scale: clamp_scale(obj.get("scale")),
        flip_on_left: obj.get("flipOnLeft").and_then(|v| v.as_bool()).unwrap_or(true),
        pixelated: obj.get("pixelated").and_then(|v| v.as_bool()).unwrap_or(false),
        states,
    })
}

pub fn list_characters_in(dir: &Path) -> Vec<CharacterPack> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else { return out };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if out.len() >= MAX_PACKS {
            break;
        }
        if !p.is_dir() {
            continue;
        }
        if let Some(pack) = load_pack_dir(&p) {
            if !out.iter().any(|x: &CharacterPack| x.id == pack.id) {
                out.push(pack);
            }
        }
    }
    out
}

pub fn list_characters() -> Vec<CharacterPack> {
    match characters_dir() {
        Some(d) if d.is_dir() => list_characters_in(&d),
        _ => vec![],
    }
}

const STARTER_JSON: &str = r##"{
  "id": "pip",
  "name": "Pip",
  "author": "You",
  "version": "1.0.0",
  "scale": 1,
  "flipOnLeft": true,
  "pixelated": false,
  "states": {
    "idle": "idle.svg",
    "walk": "walk.svg",
    "working": "working.svg",
    "happy": "happy.svg",
    "sleep": "sleep.svg",
    "alert": "alert.svg"
  }
}
"##;

fn pip_svg(face: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 200">
  <ellipse cx="80" cy="188" rx="36" ry="8" fill="#000" opacity=".16"/>
  <ellipse cx="80" cy="118" rx="52" ry="58" fill="#f4c38a" stroke="#2b2118" stroke-width="5"/>
  <ellipse cx="80" cy="168" rx="28" ry="18" fill="#e8a86a" stroke="#2b2118" stroke-width="4"/>
  <circle cx="52" cy="62" r="16" fill="#f4c38a" stroke="#2b2118" stroke-width="4"/>
  <circle cx="108" cy="62" r="16" fill="#f4c38a" stroke="#2b2118" stroke-width="4"/>
  {face}
</svg>
"##
    )
}

const STARTER_README: &str = "\
Deskbud character pack
======================

Replace the SVG (or PNG / WebP / GIF) files, edit character.json, then
Settings → Buddy → Reload.

Required: idle. Optional: walk, working, happy, sleep, alert.
A missing state uses idle.

Keep files inside this folder. No web links, no parent paths.
SVG is sanitised: shapes only, no scripts.

Share the folder. See docs/CHARACTERS.md in the Deskbud source.
";

pub fn create_starter() -> Result<PathBuf, String> {
    let root = ensure_characters_dir()?;
    let dir = root.join("pip");
    if dir.join("character.json").is_file() {
        return Ok(dir);
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(dir.join("character.json"), STARTER_JSON).map_err(|e| e.to_string())?;
    fs::write(dir.join("README.txt"), STARTER_README).map_err(|e| e.to_string())?;
    let faces = [
        ("idle.svg", r##"<circle cx="64" cy="112" r="6" fill="#2b2118"/><circle cx="96" cy="112" r="6" fill="#2b2118"/><path d="M68 136 Q80 146 92 136" fill="none" stroke="#2b2118" stroke-width="4" stroke-linecap="round"/>"##),
        ("walk.svg", r##"<circle cx="64" cy="112" r="6" fill="#2b2118"/><circle cx="96" cy="112" r="6" fill="#2b2118"/><path d="M70 138 Q80 132 90 138" fill="none" stroke="#2b2118" stroke-width="4" stroke-linecap="round"/><ellipse cx="58" cy="176" rx="10" ry="6" fill="#e8a86a" stroke="#2b2118" stroke-width="3"/><ellipse cx="104" cy="172" rx="10" ry="6" fill="#e8a86a" stroke="#2b2118" stroke-width="3"/>"##),
        ("working.svg", r##"<rect x="54" y="106" width="18" height="10" rx="3" fill="#2b2118"/><rect x="88" y="106" width="18" height="10" rx="3" fill="#2b2118"/><path d="M70 138 H90" fill="none" stroke="#2b2118" stroke-width="4" stroke-linecap="round"/>"##),
        ("happy.svg", r##"<path d="M56 114 Q64 104 72 114" fill="none" stroke="#2b2118" stroke-width="4" stroke-linecap="round"/><path d="M88 114 Q96 104 104 114" fill="none" stroke="#2b2118" stroke-width="4" stroke-linecap="round"/><path d="M64 132 Q80 150 96 132" fill="none" stroke="#2b2118" stroke-width="4" stroke-linecap="round"/>"##),
        ("sleep.svg", r##"<path d="M56 114 H72" fill="none" stroke="#2b2118" stroke-width="4" stroke-linecap="round"/><path d="M88 114 H104" fill="none" stroke="#2b2118" stroke-width="4" stroke-linecap="round"/><path d="M72 138 Q80 142 88 138" fill="none" stroke="#2b2118" stroke-width="4" stroke-linecap="round"/>"##),
        ("alert.svg", r##"<circle cx="64" cy="112" r="8" fill="#2b2118"/><circle cx="96" cy="112" r="8" fill="#2b2118"/><circle cx="80" cy="140" r="7" fill="#2b2118"/>"##),
    ];
    for (name, face) in faces {
        fs::write(dir.join(name), pip_svg(face)).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let p = std::env::temp_dir().join(format!("deskbud-chars-{n}"));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn write_pack(dir: &Path, json: &str, idle: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("character.json"), json).unwrap();
        fs::write(dir.join("idle.svg"), idle).unwrap();
    }

    #[test]
    fn discover_folder_pack() {
        let root = tmp();
        let dir = root.join("pip");
        write_pack(
            &dir,
            r##"{ "id": "pip", "name": "Pip", "states": { "idle": "idle.svg", "walk": "walk.svg" } }"##,
            r##"<svg><circle cx="8" cy="8" r="6" fill="#f4c38a"/></svg>"##,
        );
        fs::write(dir.join("walk.svg"), r##"<svg><rect x="1" y="1" width="8" height="8" fill="#e8a86a"/></svg>"##).unwrap();
        let list = list_characters_in(&root);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "pip");
        assert!(list[0].states.contains_key("idle"));
        assert!(list[0].states.contains_key("walk"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_state_falls_back_by_omission() {
        let root = tmp();
        let dir = root.join("solo");
        write_pack(
            &dir,
            r##"{ "id": "solo", "name": "Solo", "states": { "idle": "idle.svg", "walk": "missing.svg" } }"##,
            r##"<svg><circle r="4" fill="#000"/></svg>"##,
        );
        let pack = load_pack_dir(&dir).unwrap();
        assert!(pack.states.contains_key("idle"));
        assert!(!pack.states.contains_key("walk"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reject_path_traversal_and_urls() {
        assert!(!safe_file_name("../idle.svg"));
        assert!(!safe_file_name("a/b.svg"));
        assert!(!safe_file_name("https://evil.test/x.png"));
        assert!(!safe_file_name("idle.exe"));
        assert!(safe_file_name("idle.svg"));
        assert!(safe_file_name("walk.png"));
    }

    #[test]
    fn reject_manifest_escape() {
        let root = tmp();
        let dir = root.join("bad");
        fs::create_dir_all(&dir).unwrap();
        fs::write(root.join("idle.svg"), r##"<svg><circle r="4"/></svg>"##).unwrap();
        fs::write(
            dir.join("character.json"),
            r##"{ "id": "bad", "name": "Bad", "states": { "idle": "../idle.svg" } }"##,
        )
        .unwrap();
        fs::write(dir.join("idle.svg"), r##"<svg><circle r="4"/></svg>"##).unwrap();
        assert!(load_pack_dir(&dir).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sanitize_svg_state() {
        let root = tmp();
        let dir = root.join("svg");
        write_pack(
            &dir,
            r##"{ "id": "svgcat", "name": "Svg", "states": { "idle": "idle.svg" } }"##,
            r##"<svg onclick="alert(1)"><script>alert(1)</script><circle cx="4" cy="4" r="3" fill="#000"/></svg>"##,
        );
        let pack = load_pack_dir(&dir).unwrap();
        let idle = pack.states.get("idle").unwrap();
        let src = idle.get("src").and_then(|v| v.as_str()).unwrap();
        assert!(!src.to_ascii_lowercase().contains("script"));
        assert!(!src.to_ascii_lowercase().contains("onclick"));
        assert!(src.contains("<circle"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reject_builtin_id() {
        let raw = serde_json::json!({ "id": "builtin", "name": "Nope", "states": { "idle": "idle.svg" } });
        let root = tmp();
        assert!(parse_pack(&raw, "x", &root).is_none());
        let _ = fs::remove_dir_all(&root);
    }
}
