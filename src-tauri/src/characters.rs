//! User character packs in %APPDATA%\com.deskbud.app\characters\.
//! Each pack is a folder with character.json or pack.json plus local state images.
//! Paths stay inside the pack; SVG is sanitised; missing states fall back to idle.

use crate::skins;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_JSON: u64 = 32_000;
const MAX_SVG: usize = 48_000;
const MAX_IMAGE: u64 = 512_000;
const MAX_PACK: u64 = 2_000_000;
const MAX_PACKS: usize = 40;
const MAX_ZIP: u64 = 4_000_000;
const MAX_ZIP_FILES: usize = 32;
const STATES: &[&str] = &["idle", "walk", "working", "happy", "sleep", "alert", "listening", "thinking", "permission", "success", "failure"];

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
    pub geometry: Value,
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

fn reserved(id: &str) -> bool {
    matches!(id, "builtin" | "ronin" | "kaito" | "sora" | "nyx" | "vesper" | "sumi")
}

fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    if b.is_empty() || b.len() > 48 || reserved(id) {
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

fn normalize_geometry(raw: Option<&Value>) -> Value {
    fn number(raw: Option<&Value>, fallback: f64) -> f64 {
        raw.and_then(Value::as_f64).filter(|value| value.is_finite()).unwrap_or(fallback)
    }
    let field = |key: &str| raw.and_then(|value| value.get(key));
    let anchor = field("anchor");
    let mut geometry = serde_json::json!({
        "width": number(field("width"), 200.0).clamp(40.0, 400.0),
        "height": number(field("height"), 250.0).clamp(40.0, 400.0),
        "anchor": {
            "x": number(anchor.and_then(|value| value.get("x")), 0.5).clamp(0.0, 1.0),
            "y": number(anchor.and_then(|value| value.get("y")), 1.0).clamp(0.0, 1.0)
        }
    });
    if let Some(area) = field("hitArea") {
        let left = number(area.get("x"), 0.0).clamp(0.0, 1.0);
        let top = number(area.get("y"), 0.0).clamp(0.0, 1.0);
        let width = number(area.get("w"), 1.0).clamp(0.0, 1.0 - left);
        let height = number(area.get("h"), 1.0).clamp(0.0, 1.0 - top);
        if width > 0.0 && height > 0.0 {
            geometry["hitArea"] = serde_json::json!({ "x": left, "y": top, "w": width, "h": height });
        }
    }
    geometry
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
        geometry: normalize_geometry(obj.get("geometry")),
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
Settings → Him → His looks → Reload.

Required: idle. Optional: walk, working, happy, sleep, alert.
A missing state uses idle.

Keep files inside this folder. No web links, no parent paths.
SVG is sanitised: shapes only, no scripts.

Share the folder. See docs/CHARACTERS.md in the Deskbud source.
";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub kind: String,
    pub id: String,
    pub name: String,
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

fn looks_like_pack(dir: &Path) -> bool {
    dir.join("character.json").is_file()
        || dir.join("pack.json").is_file()
        || dir.join("idle.svg").is_file()
        || dir.join("idle.png").is_file()
        || dir.join("idle.webp").is_file()
        || dir.join("idle.gif").is_file()
}

fn pack_root(dir: &Path) -> Result<PathBuf, String> {
    if is_symlink(dir) {
        return Err("That folder is a shortcut. Drop the real pack folder.".into());
    }
    if looks_like_pack(dir) {
        return Ok(dir.to_path_buf());
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return Err("Couldn't read that folder.".into());
    };
    let kids: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir() && !is_symlink(p)).collect();
    if kids.len() == 1 && looks_like_pack(&kids[0]) {
        return Ok(kids[0].clone());
    }
    Err("That folder isn't a character pack. It needs character.json and an idle image.".into())
}

fn allowed_import_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "character.json"
        || n == "pack.json"
        || n == "readme.txt"
        || n == "readme.md"
        || safe_file_name(&n)
}

pub fn safe_zip_entry(name: &str) -> bool {
    let n = name.replace('\\', "/");
    let n = n.trim();
    if n.is_empty() || n.starts_with('/') || n.contains('\0') || n.contains("://") {
        return false;
    }
    if n.len() >= 2 && n.as_bytes()[1] == b':' {
        return false;
    }
    n.split('/').filter(|p| !p.is_empty()).all(|p| p != ".." && p != ".")
}

fn copy_pack_files(src: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let rd = fs::read_dir(src).map_err(|e| e.to_string())?;
    let mut count = 0usize;
    let mut total = 0u64;
    for ent in rd.flatten() {
        let path = ent.path();
        if is_symlink(&path) {
            return Err("Pack files can't be shortcuts.".into());
        }
        if path.is_dir() {
            return Err("Keep pack files in one folder, without subfolders.".into());
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !allowed_import_name(name) {
            continue;
        }
        count += 1;
        if count > MAX_ZIP_FILES {
            return Err("That pack has too many files.".into());
        }
        let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
        total += meta.len();
        if total > MAX_PACK {
            return Err("That pack is too large.".into());
        }
        let dest_file = dest.join(name);
        if name.to_ascii_lowercase().ends_with(".svg") {
            let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let clean = skins::sanitize_svg(&text);
            if clean.is_empty() {
                return Err("An SVG in that pack couldn't be used.".into());
            }
            fs::write(&dest_file, clean).map_err(|e| e.to_string())?;
        } else {
            fs::copy(&path, &dest_file).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResult {
    pub pack: CharacterPack,
    pub token: String,
}

// A change detector for the reviewed, normalized assets; not an authentication token.
fn review_token(pack: &CharacterPack) -> Result<String, String> {
    let bytes = serde_json::to_vec(pack).map_err(|error| error.to_string())?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    Ok(format!("{:016x}", hasher.finish()))
}

fn temporary_import(parent: &Path) -> PathBuf {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos()).unwrap_or(0);
    parent.join(format!(".deskbud-import-{}-{stamp}", std::process::id()))
}

fn with_pack_source<T>(path: &Path, operation: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    if !path.exists() { return Err("That file or folder isn't there anymore.".into()); }
    if path.is_dir() { return operation(path); }
    if path.extension().and_then(|value| value.to_str()).unwrap_or("").eq_ignore_ascii_case("zip") {
        let temporary = temporary_import(&std::env::temp_dir());
        let result = extract_zip_to(path, &temporary).and_then(|()| operation(&temporary));
        let _ = fs::remove_dir_all(temporary);
        return result;
    }
    Err("Choose a character folder or a .zip.".into())
}

/// Reads a source without changing the installed library or current selection.
pub fn preview_path(path: &Path) -> Result<PreviewResult, String> {
    with_pack_source(path, |source| {
        let root = pack_root(source)?;
        let original = load_pack_dir(&root).ok_or("That isn't a valid character pack.")?;
        let temporary = temporary_import(&std::env::temp_dir());
        let staged = temporary.join(&original.id);
        // Preview exactly the same sanitized copy that installation will validate.
        let result = (|| {
            copy_pack_files(&root, &staged)?;
            let pack = load_pack_dir(&staged).ok_or("Couldn't read the character preview.")?;
            Ok(PreviewResult { token: review_token(&pack)?, pack })
        })();
        let _ = fs::remove_dir_all(&temporary);
        result
    })
}

fn install_pack_in(source: &Path, library: &Path, review: Option<&str>) -> Result<ImportResult, String> {
    let root = pack_root(source)?;
    let pack = load_pack_dir(&root).ok_or("That folder isn't a valid character pack.")?;
    fs::create_dir_all(library).map_err(|error| error.to_string())?;
    let temporary = temporary_import(library);
    let staged = temporary.join(&pack.id);
    // Never delete an installed pack before a complete, readable replacement exists.
    let prepared: Result<CharacterPack, String> = (|| {
        copy_pack_files(&root, &staged)?;
        let installed = load_pack_dir(&staged).ok_or("Couldn't read the copied character pack.")?;
        if let Some(expected) = review {
            if review_token(&installed)? != expected {
                return Err("That pack changed after preview. Preview it again before importing.".into());
            }
        }
        Ok(installed)
    })();
    let installed = match prepared {
        Ok(installed) => installed,
        Err(error) => { let _ = fs::remove_dir_all(&temporary); return Err(error); }
    };
    let destination = library.join(&pack.id);
    let backup = temporary.join(".previous");
    let had_previous = destination.exists();
    if had_previous {
        if let Err(error) = fs::rename(&destination, &backup) {
            let _ = fs::remove_dir_all(&temporary);
            return Err(format!("Couldn't replace the installed pack: {error}"));
        }
    }
    if let Err(error) = fs::rename(&staged, &destination) {
        if had_previous && fs::rename(&backup, &destination).is_err() {
            // Leave the backup intact if restoration is blocked by another process.
            return Err(format!("Couldn't install the pack ({error}). Your previous pack is saved at {}", backup.display()));
        }
        let _ = fs::remove_dir_all(&temporary);
        return Err(format!("Couldn't install the pack: {error}"));
    }
    let _ = fs::remove_dir_all(&temporary);
    Ok(ImportResult { kind: "character".into(), id: installed.id, name: installed.name })
}


fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    if data.len() < 22 {
        return None;
    }
    let start = data.len().saturating_sub(22 + 65535);
    (start..=data.len() - 22).rev().find(|&i| data[i..].starts_with(&[0x50, 0x4b, 0x05, 0x06]))
}

fn inflate(method: u16, raw: &[u8], expect: u32) -> Result<Vec<u8>, String> {
    if expect as u64 > MAX_PACK {
        return Err("A file in that zip is too large.".into());
    }
    if method == 0 {
        if raw.len() as u32 != expect && expect != 0 {
            // stored size should match; still accept the bytes we have if smaller than the limit
        }
        return Ok(raw.to_vec());
    }
    if method != 8 {
        return Err("That zip uses a compression Deskbud can't read.".into());
    }
    let mut dec = flate2::read::DeflateDecoder::new(raw);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).map_err(|_| "Couldn't unpack that zip.")?;
    if out.len() as u64 > MAX_PACK {
        return Err("That zip unpacks to too much data.".into());
    }
    Ok(out)
}

pub fn read_zip_entries(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if data.len() as u64 > MAX_ZIP {
        return Err("That zip is too large.".into());
    }
    let eocd = find_eocd(data).ok_or("That file isn't a zip.")?;
    let count = u16_at(data, eocd + 10).ok_or("Broken zip.")? as usize;
    let cd_size = u32_at(data, eocd + 12).ok_or("Broken zip.")? as usize;
    let cd_off = u32_at(data, eocd + 16).ok_or("Broken zip.")? as usize;
    if count > MAX_ZIP_FILES {
        return Err("That zip has too many files.".into());
    }
    if cd_off.saturating_add(cd_size) > data.len() {
        return Err("Broken zip.".into());
    }
    let mut out = Vec::new();
    let mut i = cd_off;
    let mut unpacked = 0u64;
    for _ in 0..count {
        if data.get(i..i + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err("Broken zip.".into());
        }
        let method = u16_at(data, i + 10).ok_or("Broken zip.")?;
        let comp = u32_at(data, i + 20).ok_or("Broken zip.")? as usize;
        let uncomp = u32_at(data, i + 24).ok_or("Broken zip.")?;
        let nlen = u16_at(data, i + 28).ok_or("Broken zip.")? as usize;
        let xlen = u16_at(data, i + 30).ok_or("Broken zip.")? as usize;
        let clen = u16_at(data, i + 32).ok_or("Broken zip.")? as usize;
        let local = u32_at(data, i + 42).ok_or("Broken zip.")? as usize;
        let name_bytes = data.get(i + 46..i + 46 + nlen).ok_or("Broken zip.")?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        i += 46 + nlen + xlen + clen;
        if name.ends_with('/') {
            if !safe_zip_entry(name.trim_end_matches('/')) {
                return Err("That zip tries to write outside the pack folder.".into());
            }
            continue;
        }
        if !safe_zip_entry(&name) {
            return Err("That zip tries to write outside the pack folder.".into());
        }
        if data.get(local..local + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
            return Err("Broken zip.".into());
        }
        let lnlen = u16_at(data, local + 26).ok_or("Broken zip.")? as usize;
        let lxlen = u16_at(data, local + 28).ok_or("Broken zip.")? as usize;
        let start = local + 30 + lnlen + lxlen;
        let raw = data.get(start..start + comp).ok_or("Broken zip.")?;
        let bytes = inflate(method, raw, uncomp)?;
        unpacked += bytes.len() as u64;
        if unpacked > MAX_PACK {
            return Err("That zip unpacks to too much data.".into());
        }
        out.push((name, bytes));
    }
    Ok(out)
}

fn extract_zip_to(zip_path: &Path, dest: &Path) -> Result<(), String> {
    if is_symlink(zip_path) {
        return Err("That zip is a shortcut. Drop the real file.".into());
    }
    let meta = fs::metadata(zip_path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ZIP {
        return Err("That zip is too large or empty.".into());
    }
    let data = fs::read(zip_path).map_err(|e| e.to_string())?;
    let entries = read_zip_entries(&data)?;
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for (name, bytes) in entries {
        let rel = name.replace('\\', "/");
        let file_name = rel.rsplit('/').next().unwrap_or("");
        if file_name.is_empty() {
            continue;
        }
        // Keep a single optional top-level folder; reject deeper nesting.
        let depth = rel.split('/').filter(|p| !p.is_empty()).count();
        if depth > 2 {
            return Err("Keep the pack in the zip root or in one folder.".into());
        }
        let target = dest.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if !target.starts_with(dest) {
            return Err("That zip tries to write outside the pack folder.".into());
        }
        fs::write(&target, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn import_skin_json(path: &Path) -> Result<ImportResult, String> {
    if is_symlink(path) {
        return Err("That skin file is a shortcut. Drop the real file.".into());
    }
    let pack = skins::import_json_file(path)?;
    Ok(ImportResult {
        kind: "skin".into(),
        id: pack.id,
        name: pack.name,
    })
}

/// Import a dropped or picked folder, .zip, or skin .json.
pub fn import_path(path: &Path, review: Option<&str>) -> Result<ImportResult, String> {
    if path.is_file() && path.extension().and_then(|value| value.to_str()).unwrap_or("").eq_ignore_ascii_case("json") {
        return import_skin_json(path);
    }
    let token = review.ok_or("Preview this character pack before importing it.")?;
    with_pack_source(path, |source| install_pack_in(source, &ensure_characters_dir()?, Some(token)))
}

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

    #[test]
    fn reviewed_replacement_preserves_previous_on_failure() {
        let root = tmp();
        let source = root.join("source");
        let library = root.join("library");
        let manifest = r#"{"id":"safe-pack","states":{"idle":"idle.svg"}}"#;
        write_pack(&source, manifest, r#"<svg><circle r="4"/></svg>"#);
        let review = preview_path(&source).unwrap();
        assert!(!library.exists());
        install_pack_in(&source, &library, Some(&review.token)).unwrap();
        let original = fs::read(library.join("safe-pack/idle.svg")).unwrap();
        fs::write(source.join("idle.svg"), r#"<svg><circle r="9"/></svg>"#).unwrap();
        assert!(install_pack_in(&source, &library, Some(&review.token)).is_err());
        assert_eq!(fs::read(library.join("safe-pack/idle.svg")).unwrap(), original);
        fs::create_dir(source.join("unsupported-subfolder")).unwrap();
        assert!(install_pack_in(&source, &library, None).is_err());
        assert_eq!(fs::read(library.join("safe-pack/idle.svg")).unwrap(), original);
        fs::remove_dir(source.join("unsupported-subfolder")).unwrap();
        let updated = preview_path(&source).unwrap();
        install_pack_in(&source, &library, Some(&updated.token)).unwrap();
        assert_ne!(fs::read(library.join("safe-pack/idle.svg")).unwrap(), original);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reviewed_svg_entities_match_the_staged_copy() {
        let root = tmp();
        let source = root.join("source");
        write_pack(&source, r#"{"id":"text-cat","states":{"idle":"idle.svg"}}"#, r#"<svg viewBox="0 0 200 100"><text x="10" y="20">One &amp; Two</text></svg>"#);
        let preview = preview_path(&source).unwrap();
        install_pack_in(&source, &root.join("library"), Some(&preview.token)).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn geometry_and_optional_states_survive_loading() {
        let root = tmp();
        write_pack(&root, r#"{"id":"geometry-cat","geometry":{"width":900,"anchor":{"x":-2,"y":0.8},"hitArea":{"x":0.2,"y":0.1,"w":0.6,"h":0.8}},"states":{"idle":"idle.svg","thinking":"idle.svg","failure":"idle.svg"}}"#, "<svg><circle r=\"3\"/></svg>");
        let pack = load_pack_dir(&root).unwrap();
        assert_eq!(pack.geometry["width"], 400.0);
        assert_eq!(pack.geometry["anchor"]["x"], 0.0);
        assert!(pack.states.contains_key("thinking"));
        assert!(pack.states.contains_key("failure"));
        fs::remove_dir_all(root).unwrap();
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for b in data {
            c ^= *b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }

    fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cds = Vec::new();
        for (name, data) in files {
            let off = out.len() as u32;
            let crc = crc32(data);
            let n = name.as_bytes();
            out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(n.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(n);
            out.extend_from_slice(data);
            cds.push((name.to_string(), crc, data.len() as u32, off));
        }
        let cd_off = out.len() as u32;
        for (name, crc, len, off) in &cds {
            let n = name.as_bytes();
            out.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(n.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&off.to_le_bytes());
            out.extend_from_slice(n);
        }
        let cd_size = out.len() as u32 - cd_off;
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn zip_slip_is_rejected() {
        assert!(!safe_zip_entry("../idle.svg"));
        assert!(!safe_zip_entry("/tmp/idle.svg"));
        assert!(!safe_zip_entry("C:/idle.svg"));
        assert!(safe_zip_entry("idle.svg"));
        assert!(safe_zip_entry("pip/idle.svg"));
        let zip = stored_zip(&[("../idle.svg", b"<svg></svg>")]);
        assert!(read_zip_entries(&zip).is_err());
    }

    #[test]
    fn import_folder_and_flat_zip() {
        let root = tmp();
        let src = root.join("src-pack");
        write_pack(
            &src,
            r##"{ "id": "dropcat", "name": "Drop Cat", "states": { "idle": "idle.svg" } }"##,
            r##"<svg><circle cx="4" cy="4" r="3" fill="#000"/></svg>"##,
        );
        // install_pack_dir writes into the real characters dir, so test the copy helpers via load + zip parse
        let pack = load_pack_dir(&src).unwrap();
        assert_eq!(pack.id, "dropcat");
        let zip = stored_zip(&[
            ("character.json", br##"{ "id": "zipcat", "name": "Zip Cat", "states": { "idle": "idle.svg" } }"##),
            ("idle.svg", br##"<svg><circle r="3" fill="#000"/></svg>"##),
        ]);
        let entries = read_zip_entries(&zip).unwrap();
        assert_eq!(entries.len(), 2);
        let nested = stored_zip(&[
            ("pip/character.json", br##"{ "id": "nest", "name": "Nest", "states": { "idle": "idle.svg" } }"##),
            ("pip/idle.svg", br##"<svg><circle r="2" fill="#111"/></svg>"##),
        ]);
        assert_eq!(read_zip_entries(&nested).unwrap().len(), 2);
        let zip_path = root.join("pack.zip");
        fs::write(&zip_path, &zip).unwrap();
        let extracted = root.join("out");
        extract_zip_to(&zip_path, &extracted).unwrap();
        let loaded = load_pack_dir(&extracted).unwrap();
        assert_eq!(loaded.id, "zipcat");
        let _ = fs::remove_dir_all(&root);
    }
}
