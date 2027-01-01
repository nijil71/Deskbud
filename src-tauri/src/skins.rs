//! User skin packs in %APPDATA%\com.deskbud.app\skins\.
//! Each skin is a folder with skin.json, or a single .json pack. SVG layers are sanitised
//! here before they reach the web view, and again on the TypeScript side.

use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_JSON: u64 = 64_000;
const MAX_SVG: usize = 24_000;
const MAX_SKINS: usize = 50;
const BUILTIN: &[&str] = &["ink", "night", "color", "neon", "paper"];

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkinPack {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub palette: Value,
    pub layers: Value,
}

pub fn data_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("com.deskbud.app"))
}

pub fn skins_dir() -> Option<PathBuf> {
    Some(data_dir()?.join("skins"))
}

pub fn ensure_skins_dir() -> Result<PathBuf, String> {
    let dir = skins_dir().ok_or("No data folder")?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    if b.is_empty() || b.len() > 48 {
        return false;
    }
    let first = b[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'-')
}

fn builtin(id: &str) -> bool {
    BUILTIN.iter().any(|b| *b == id)
}

fn safe_file_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if n.is_empty() || n.len() > 64 || n.contains("..") || n.contains('/') || n.contains('\\') {
        return false;
    }
    n.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
        && (n.ends_with(".svg") || n.ends_with(".json"))
}

fn read_limited(path: &Path, max: u64) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > max {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn hex_color(v: &str) -> bool {
    let s = v.trim();
    let n = s.len();
    s.starts_with('#') && (n == 4 || n == 7 || n == 9) && s.as_bytes()[1..].iter().all(|c| c.is_ascii_hexdigit())
}

fn color_in(obj: &Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(s) = obj.get(*k).and_then(|v| v.as_str()) {
            if hex_color(s) {
                return Some(s.trim().to_ascii_lowercase());
            }
        }
        let dashed = format!("--{k}");
        if let Some(s) = obj.get(&dashed).and_then(|v| v.as_str()) {
            if hex_color(s) {
                return Some(s.trim().to_ascii_lowercase());
            }
        }
    }
    None
}

fn default_palette() -> Value {
    serde_json::json!({
        "ink": "#161313", "paper": "#ffffff", "hair": "#161313", "skin": "#ffffff",
        "shirt": "#ffffff", "pants": "#161313", "accent": "#5aa9e6", "glass": "#161313", "blush": "#ff9aa2"
    })
}

fn read_palette(raw: &Value) -> Value {
    let mut pal = default_palette();
    let src = raw.get("palette").or_else(|| raw.get("colors")).unwrap_or(raw);
    let keys = ["ink", "paper", "hair", "skin", "shirt", "pants", "accent", "glass", "blush"];
    if let Some(obj) = src.as_object() {
        let v = Value::Object(obj.clone());
        for k in keys {
            if let Some(c) = color_in(&v, &[k]) {
                pal[k] = Value::String(c);
            }
        }
    }
    if let Some(fill) = raw.get("fill") {
        if let Some(c) = color_in(fill, &["skin", "face"]) { pal["skin"] = Value::String(c); }
        if let Some(c) = color_in(fill, &["shirt"]) { pal["shirt"] = Value::String(c); }
        if let Some(c) = color_in(fill, &["hair"]) { pal["hair"] = Value::String(c); }
        if let Some(c) = color_in(fill, &["paper"]) { pal["paper"] = Value::String(c); }
        if let Some(c) = color_in(fill, &["pants"]) { pal["pants"] = Value::String(c); }
    }
    if let Some(stroke) = raw.get("stroke") {
        if let Some(c) = color_in(stroke, &["color", "ink", "stroke"]) { pal["ink"] = Value::String(c); }
    }
    if let Some(eye) = raw.get("eye").or_else(|| raw.get("eyes")) {
        if let Some(c) = color_in(eye, &["fill", "white", "paper"]) { pal["paper"] = Value::String(c); }
    }
    if let Some(glasses) = raw.get("glasses") {
        if let Some(c) = color_in(glasses, &["stroke", "color", "glass"]) { pal["glass"] = Value::String(c); }
    }
    if let Some(acc) = raw.get("accessory") {
        if acc.is_object() {
            if let Some(c) = color_in(acc, &["color", "fill", "accent"]) { pal["accent"] = Value::String(c); }
        }
    }
    pal
}

fn layer_text(v: &Value, dir: Option<&Path>) -> Option<String> {
    if let Some(s) = v.as_str() {
        if s.len() < 260 && safe_file_name(s) && s.to_ascii_lowercase().ends_with(".svg") {
            if let Some(d) = dir {
                return read_limited(&d.join(s), MAX_SVG as u64);
            }
        }
        return Some(s.to_string());
    }
    if let Some(s) = v.get("svg").and_then(|x| x.as_str()) {
        return Some(s.to_string());
    }
    if let Some(file) = v.get("file").and_then(|x| x.as_str()) {
        if safe_file_name(file) && file.to_ascii_lowercase().ends_with(".svg") {
            if let Some(d) = dir {
                return read_limited(&d.join(file), MAX_SVG as u64);
            }
        }
    }
    None
}

fn read_layers(raw: &Value, dir: Option<&Path>) -> Value {
    let src = raw.get("layers").unwrap_or(raw);
    let mut out = serde_json::Map::new();
    for key in ["overlay", "hat", "accessory"] {
        let node = src.get(key).or_else(|| raw.get(key));
        if let Some(n) = node {
            if let Some(markup) = layer_text(n, dir) {
                let clean = sanitize_svg(&markup);
                if !clean.is_empty() {
                    out.insert(key.to_string(), Value::String(clean));
                }
            }
        }
    }
    Value::Object(out)
}

/// Parse and sanitise one pack. `fallback_id` is the folder or file stem.
pub fn parse_skin(raw: &Value, fallback_id: &str, dir: Option<&Path>) -> Option<SkinPack> {
    let obj = raw.as_object()?;
    let id = obj
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or(fallback_id)
        .trim()
        .to_ascii_lowercase();
    if !valid_id(&id) || builtin(&id) {
        return None;
    }
    let name = obj.get("name").and_then(|v| v.as_str()).unwrap_or(&id).trim();
    let name = if name.is_empty() { id.clone() } else { name.chars().take(40).collect() };
    let author = obj.get("author").and_then(|v| v.as_str()).unwrap_or("").chars().take(40).collect();
    let version = obj.get("version").and_then(|v| v.as_str()).unwrap_or("1.0.0").chars().take(20).collect();
    Some(SkinPack {
        id,
        name,
        author,
        version,
        palette: read_palette(raw),
        layers: read_layers(raw, dir),
    })
}

pub fn parse_skin_json(text: &str, fallback_id: &str, dir: Option<&Path>) -> Option<SkinPack> {
    if text.len() as u64 > MAX_JSON {
        return None;
    }
    let v: Value = serde_json::from_str(text).ok()?;
    parse_skin(&v, fallback_id, dir)
}

fn load_one_folder(dir: &Path) -> Option<SkinPack> {
    let stem = dir.file_name()?.to_string_lossy().to_ascii_lowercase();
    let text = read_limited(&dir.join("skin.json"), MAX_JSON)?;
    parse_skin_json(&text, &stem, Some(dir))
}

fn load_one_file(path: &Path) -> Option<SkinPack> {
    let stem = path.file_stem()?.to_string_lossy().to_ascii_lowercase();
    let text = read_limited(path, MAX_JSON)?;
    parse_skin_json(&text, &stem, path.parent())
}

pub fn list_skins_in(dir: &Path) -> Vec<SkinPack> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else { return out };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if out.len() >= MAX_SKINS {
            break;
        }
        let pack = if p.is_dir() {
            load_one_folder(&p)
        } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("json")) {
            load_one_file(&p)
        } else {
            None
        };
        if let Some(s) = pack {
            if !out.iter().any(|x: &SkinPack| x.id == s.id) {
                out.push(s);
            }
        }
    }
    out
}

pub fn list_skins() -> Vec<SkinPack> {
    match skins_dir() {
        Some(d) if d.is_dir() => list_skins_in(&d),
        _ => vec![],
    }
}

const STARTER_JSON: &str = r##"{
  "id": "my-first-skin",
  "name": "My first skin",
  "author": "You",
  "version": "1.0.0",
  "palette": {
    "ink": "#2b2118",
    "paper": "#fff6e4",
    "hair": "#3d2b1f",
    "skin": "#fff6e4",
    "shirt": "#f3e2c0",
    "pants": "#3d2b1f",
    "accent": "#d06a2b",
    "glass": "#2b2118",
    "blush": "#e39a8c"
  },
  "layers": {
    "overlay": "<g class=\"skin-mark\"><circle cx=\"38\" cy=\"30\" r=\"5.5\" fill=\"var(--accent)\" stroke=\"var(--ink)\" stroke-width=\"2\"/></g>"
  }
}
"##;

const STARTER_README: &str = "\
Deskbud skin pack
=================

Edit skin.json, then Settings → Him → His looks → Reload.

palette colours are #rgb or #rrggbb:
  ink, paper, hair, skin, shirt, pants, accent, glass, blush

Optional layers (SVG markup, or a file name next to skin.json):
  overlay    drawn on the face
  hat        shown when no other hat is on
  accessory  drawn on the body

Safe SVG only: shapes, groups, gradients. No scripts, no event handlers,
no links to the web, no images from disk or the internet.

Share the folder (or the .json file). See docs/SKINS.md in the Deskbud source.
";

pub fn create_starter() -> Result<PathBuf, String> {
    let root = ensure_skins_dir()?;
    let dir = root.join("my-first-skin");
    if dir.join("skin.json").is_file() {
        return Ok(dir);
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(dir.join("skin.json"), STARTER_JSON).map_err(|e| e.to_string())?;
    fs::write(dir.join("README.txt"), STARTER_README).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Import a dropped or picked skin.json into the skins folder.
pub fn import_json_file(path: &Path) -> Result<SkinPack, String> {
    let text = fs::read_to_string(path).map_err(|_| "Couldn't read that skin file.")?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("skin")
        .to_ascii_lowercase();
    let pack = parse_skin_json(&text, &stem, path.parent()).ok_or("That .json isn't a valid skin.")?;
    let dir = ensure_skins_dir()?;
    fs::write(dir.join(format!("{}.json", pack.id)), text).map_err(|e| e.to_string())?;
    Ok(pack)
}

/// Save a customizer look as a shareable skin pack.
pub fn save_pack(id: &str, name: &str, palette: &Value) -> Result<PathBuf, String> {
    let id = id.trim().to_ascii_lowercase();
    if !valid_id(&id) || builtin(&id) {
        return Err("Bad skin id".into());
    }
    let root = ensure_skins_dir()?;
    let dir = root.join(&id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let pal = read_palette(&serde_json::json!({ "palette": palette }));
    let body = serde_json::json!({
        "id": id,
        "name": if name.trim().is_empty() { id.clone() } else { name.trim().chars().take(40).collect::<String>() },
        "author": "You",
        "version": "1.0.0",
        "palette": pal,
    });
    fs::write(dir.join("skin.json"), serde_json::to_string_pretty(&body).map_err(|e| e.to_string())? + "\n")
        .map_err(|e| e.to_string())?;
    Ok(dir)
}

// ------------------------------------------------------------------ SVG sanitiser

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&' {
            if let Some(end) = s[i + 1..].find(';') {
                let ent = &s[i + 1..i + 1 + end];
                let ch = if let Some(hex) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                    u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                } else if let Some(dec) = ent.strip_prefix('#') {
                    dec.parse::<u32>().ok().and_then(char::from_u32)
                } else {
                    match ent.to_ascii_lowercase().as_str() {
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "amp" => Some('&'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        "colon" => Some(':'),
                        _ => None,
                    }
                };
                if let Some(c) = ch {
                    out.push(c);
                    i += end + 2;
                    continue;
                }
            }
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}

fn dangerous_url(v: &str) -> bool {
    let t: String = decode_entities(v).chars().filter(|c| !c.is_whitespace() && *c != '\0').collect::<String>().to_ascii_lowercase();
    if t.is_empty() {
        return false;
    }
    if t.starts_with('#') && t.chars().skip(1).all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':' || c == '.' || c == '-') {
        return false;
    }
    true
}

fn allowed_tag(tag: &str) -> bool {
    matches!(
        tag,
        "svg" | "g" | "path" | "circle" | "ellipse" | "rect" | "line" | "polyline" | "polygon"
            | "text" | "tspan" | "defs" | "clippath" | "lineargradient" | "radialgradient" | "stop"
            | "title" | "desc" | "use" | "symbol" | "marker"
    )
}

fn drop_tag(tag: &str) -> bool {
    matches!(
        tag,
        "script" | "foreignobject" | "iframe" | "object" | "embed" | "link" | "meta" | "style"
            | "animate" | "animatetransform" | "animatemotion" | "set" | "handler" | "listener"
            | "audio" | "video" | "canvas" | "math" | "image"
    ) || !allowed_tag(tag)
}

fn allowed_attr(name: &str) -> bool {
    matches!(
        name,
        "d" | "fill" | "stroke" | "stroke-width" | "stroke-linecap" | "stroke-linejoin" | "stroke-dasharray"
            | "stroke-dashoffset" | "stroke-opacity" | "fill-opacity" | "opacity" | "transform" | "cx" | "cy" | "r"
            | "rx" | "ry" | "x" | "y" | "x1" | "y1" | "x2" | "y2" | "width" | "height" | "points" | "viewbox"
            | "preserveaspectratio" | "class" | "id" | "clip-path" | "clip-rule" | "fill-rule" | "offset"
            | "stop-color" | "stop-opacity" | "gradientunits" | "gradienttransform" | "fx" | "fy"
            | "font-size" | "font-weight" | "font-family" | "text-anchor" | "dominant-baseline"
            | "dx" | "dy" | "rotate" | "marker-end" | "marker-start" | "marker-mid" | "orient"
            | "markerwidth" | "markerheight" | "refx" | "refy" | "xmlns" | "role" | "aria-hidden"
            | "href" | "xlink:href"
    )
}

fn safe_paint(v: &str) -> bool {
    let t = decode_entities(v).trim().to_ascii_lowercase();
    if t.is_empty() || t == "none" || t == "currentcolor" || t == "transparent" {
        return true;
    }
    if hex_color(&t) || t.chars().all(|c| c.is_ascii_alphabetic()) {
        return true;
    }
    if t.starts_with("var(--") && t.ends_with(')') {
        return true;
    }
    if t.starts_with("url(") {
        let inner = t.trim_start_matches("url(").trim_end_matches(')').trim_matches(|c| c == '\'' || c == '"');
        return inner.starts_with('#') && !dangerous_url(inner);
    }
    t.starts_with("rgb")
}

fn safe_attr(name: &str, value: &str) -> Option<String> {
    let n = name.to_ascii_lowercase();
    if n.starts_with("on") {
        return None;
    }
    if n.contains(':') && n != "xlink:href" {
        return None;
    }
    if n == "href" || n == "xlink:href" || n == "src" {
        let t = decode_entities(value);
        let t = t.trim();
        return if t.starts_with('#') && !dangerous_url(t) { Some(t.to_string()) } else { None };
    }
    if !allowed_attr(&n) {
        return None;
    }
    if n == "style" {
        let t = decode_entities(value).to_ascii_lowercase();
        if t.contains("url(") || t.contains("expression") || t.contains("javascript") || t.contains("@import") {
            return None;
        }
        return Some(value.to_string());
    }
    if n == "fill" || n == "stroke" || n == "stop-color" {
        return if safe_paint(value) { Some(value.to_string()) } else { None };
    }
    let decoded = decode_entities(value).to_ascii_lowercase();
    if decoded.contains("javascript:") || decoded.contains("vbscript:") || decoded.contains("data:") {
        return None;
    }
    Some(value.to_string())
}

fn escape_text(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn escape_attr(t: &str) -> String {
    t.replace('&', "&amp;").replace('"', "&quot;")
}

/// Strip scripts, handlers, foreignObject, external images/uses, and javascript: URIs.
// Standalone SVG images are parsed as XML, so approved SVG names retain their canonical case.
fn canonical_svg_name(name: &str) -> &str {
    match name {
        "viewbox" => "viewBox",
        "preserveaspectratio" => "preserveAspectRatio",
        "gradientunits" => "gradientUnits",
        "gradienttransform" => "gradientTransform",
        "markerwidth" => "markerWidth",
        "markerheight" => "markerHeight",
        "refx" => "refX",
        "refy" => "refY",
        "clippath" => "clipPath",
        "lineargradient" => "linearGradient",
        "radialgradient" => "radialGradient",
        _ => name,
    }
}

pub fn sanitize_svg(input: &str) -> String {
    let mut s = input.trim().to_string();
    if s.is_empty() || s.len() > MAX_SVG {
        return String::new();
    }
    s = strip_blocks(&s, "<!--", "-->");
    s = strip_blocks(&s, "<![CDATA[", "]]>");
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut stack: Vec<(String, bool)> = Vec::new();
    let mut i = 0;
    let dropping = |stack: &[(String, bool)]| stack.iter().any(|x| x.1);

    while i < chars.len() {
        if chars[i] != '<' {
            let start = i;
            while i < chars.len() && chars[i] != '<' {
                i += 1;
            }
            if !dropping(&stack) {
                out.push_str(&escape_text(&chars[start..i].iter().collect::<String>()));
            }
            continue;
        }
        let Some(rel) = chars[i + 1..].iter().position(|c| *c == '>') else { break };
        let gt = i + 1 + rel;
        let raw: String = chars[i + 1..gt].iter().collect::<String>().trim().to_string();
        i = gt + 1;
        if raw.is_empty() || raw.starts_with('!') || raw.starts_with('?') {
            continue;
        }
        let closing = raw.starts_with('/');
        let body = if closing { raw[1..].trim().to_string() } else { raw };
        let self_close = !closing && body.ends_with('/');
        let inner = if self_close { body.trim_end_matches('/').trim().to_string() } else { body };
        let tag: String = inner.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == ':' || *c == '-' || *c == '.').collect::<String>().to_ascii_lowercase();
        let tag = tag.strip_prefix("svg:").unwrap_or(&tag).to_string();
        if tag.is_empty() {
            continue;
        }
        if closing {
            if let Some((name, drop)) = stack.pop() {
                if !drop && !dropping(&stack) {
                    out.push_str(&format!("</{}>", canonical_svg_name(&name)));
                }
            }
            continue;
        }
        let drop = drop_tag(&tag);
        if drop || dropping(&stack) {
            if !self_close {
                stack.push((tag, true));
            }
            continue;
        }
        let rest = inner[tag.len()..].to_string();
        let attrs = parse_attrs(&rest);
        let mut kept: Vec<String> = Vec::new();
        let mut has_href = false;
        for (name, value) in attrs {
            if let Some(safe) = safe_attr(&name, &value) {
                let n = name.to_ascii_lowercase();
                if n == "href" || n == "xlink:href" {
                    has_href = true;
                }
                kept.push(format!("{}=\"{}\"", canonical_svg_name(&n), escape_attr(&safe)));
            }
        }
        if tag == "use" && !has_href {
            continue;
        }
        out.push('<');
        out.push_str(canonical_svg_name(&tag));
        if !kept.is_empty() {
            out.push(' ');
            out.push_str(&kept.join(" "));
        }
        if self_close {
            out.push_str(" />");
        } else {
            out.push('>');
            stack.push((tag, false));
        }
    }
    while let Some((name, drop)) = stack.pop() {
        if !drop {
            out.push_str(&format!("</{}>", canonical_svg_name(&name)));
        }
    }
    let cleaned = out.trim().to_string();
    if cleaned.len() > MAX_SVG { String::new() } else { cleaned }
}

fn strip_blocks(s: &str, open: &str, close: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(open) {
        out.push_str(&rest[..i]);
        rest = &rest[i + open.len()..];
        if let Some(j) = rest.find(close) {
            rest = &rest[j + close.len()..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn parse_attrs(rest: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '=' {
            i += 1;
        }
        let name: String = chars[start..i].iter().collect();
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < chars.len() && chars[i] == '=' {
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i < chars.len() && (chars[i] == '"' || chars[i] == '\'') {
                let q = chars[i];
                i += 1;
                let vs = i;
                while i < chars.len() && chars[i] != q {
                    i += 1;
                }
                value = chars[vs..i].iter().collect();
                if i < chars.len() {
                    i += 1;
                }
            } else {
                let vs = i;
                while i < chars.len() && !chars[i].is_whitespace() {
                    i += 1;
                }
                value = chars[vs..i].iter().collect();
            }
        }
        if !name.is_empty() {
            out.push((name, value));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn standalone_svg_preserves_case_sensitive_geometry() {
        let source = r##"<svg viewBox="0 0 200 100" preserveAspectRatio="xMidYMax meet"><defs><linearGradient id="paint" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#fff"/></linearGradient><clipPath id="crop"><rect width="10" height="10"/></clipPath></defs><rect width="200" height="100" fill="url(#paint)"/></svg>"##;
        let clean = super::sanitize_svg(source);
        assert!(clean.contains("viewBox="));
        assert!(clean.contains("gradientUnits="));
        assert!(clean.contains("<linearGradient"));
        assert!(clean.contains("</linearGradient>"));
        assert!(clean.contains("<clipPath"));
        assert_eq!(super::sanitize_svg(&clean), clean);
    }

    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp() -> PathBuf {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let p = std::env::temp_dir().join(format!("deskbud-skins-{n}"));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn parse_folder_pack() {
        let root = tmp();
        let dir = root.join("sunset");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("skin.json"), r##"{ "id": "sunset", "name": "Sunset", "author": "Ada", "palette": { "ink": "#30180c", "accent": "#e07030" } }"##).unwrap();
        let list = list_skins_in(&root);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "sunset");
        assert_eq!(list[0].name, "Sunset");
        assert_eq!(list[0].palette["ink"], "#30180c");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn skip_invalid_and_builtin_ids() {
        let root = tmp();
        fs::write(root.join("bad.json"), "{ not json").unwrap();
        fs::write(root.join("ink.json"), r##"{ "id": "ink", "name": "Nope", "palette": { "ink": "#000000" } }"##).unwrap();
        fs::write(root.join("ok.json"), r##"{ "id": "ok-pack", "name": "Ok", "palette": { "ink": "#112233" } }"##).unwrap();
        let list = list_skins_in(&root);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "ok-pack");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn fallback_id_from_filename() {
        let pack = parse_skin_json(r##"{ "name": "From file", "palette": { "hair": "#abcdef" } }"##, "from-file", None).unwrap();
        assert_eq!(pack.id, "from-file");
        assert_eq!(pack.palette["hair"], "#abcdef");
        assert_eq!(pack.palette["ink"], "#161313");
    }

    #[test]
    fn reject_path_escape_svg_name() {
        assert!(!safe_file_name("../x.svg"));
        assert!(!safe_file_name("a/b.svg"));
        assert!(safe_file_name("hat.svg"));
    }

    #[test]
    fn sanitize_strips_script_handlers_and_urls() {
        let dirty = r##"<g onclick="alert(1)"><script>alert(1)</script><foreignObject><body>x</body></foreignObject><image href="https://evil.test/x.png"/><use href="https://evil.test/x.svg#a"/><a href="javascript:alert(1)">x</a><circle cx="1" cy="2" r="3" fill="#fff" onload="x"/></g>"##;
        let clean = sanitize_svg(dirty);
        assert!(!clean.to_ascii_lowercase().contains("script"));
        assert!(!clean.to_ascii_lowercase().contains("onclick"));
        assert!(!clean.to_ascii_lowercase().contains("onload"));
        assert!(!clean.to_ascii_lowercase().contains("foreignobject"));
        assert!(!clean.to_ascii_lowercase().contains("javascript"));
        assert!(!clean.contains("https://"));
        assert!(!clean.contains("<image"));
        assert!(clean.contains("<circle"));
        assert!(clean.contains("fill=\"#fff\""));
    }

    #[test]
    fn sanitize_keeps_fragment_use_and_palette_vars() {
        let clean = sanitize_svg(r##"<svg><defs><g id="m"><circle r="2"/></g></defs><use href="#m"/><path d="M0 0" stroke="var(--ink)"/></svg>"##);
        assert!(clean.contains("href=\"#m\""));
        assert!(clean.contains("var(--ink)"));
    }

    #[test]
    fn sanitize_rejects_encoded_javascript() {
        let clean = sanitize_svg(r##"<use href="java&#115;cript:alert(1)"/><circle r="1" fill="#000"/>"##);
        assert!(!clean.to_ascii_lowercase().contains("javascript"));
        assert!(!clean.contains("<use"));
        assert!(clean.contains("<circle"));
    }

    #[test]
    fn inline_svg_file_is_sanitised() {
        let root = tmp();
        let dir = root.join("with-hat");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("hat.svg"), r##"<g onclick="x"><path d="M0 0 L1 1" stroke="#000"/></g>"##).unwrap();
        fs::write(dir.join("skin.json"), r##"{ "id": "with-hat", "name": "Hat", "layers": { "hat": "hat.svg" } }"##).unwrap();
        let list = list_skins_in(&root);
        assert_eq!(list.len(), 1);
        let hat = list[0].layers["hat"].as_str().unwrap();
        assert!(!hat.contains("onclick"));
        assert!(hat.contains("<path"));
        let _ = fs::remove_dir_all(&root);
    }
}
