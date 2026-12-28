//! Recent captures: a small ring of snips on disk under %APPDATA%\com.deskbud.app\captures\.
//! Newest first, at most 24 files. Names look like deskbud-2026-12-27-vscode-1102.png.
//! The pictures are encrypted with Windows' DPAPI, so only you, signed in on this PC, can open them.
//! Settings → Buddy → Keep my snips switches it off, and then nothing outlives the studio's window.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LIMIT: usize = 24;

static SOURCE: Mutex<String> = Mutex::new(String::new());
/// One change to the list at a time.
static TURN: Mutex<()> = Mutex::new(());
/// Keep my snips. Off until the settings are read, so nothing is kept before he knows you want it.
static KEEP: AtomicBool = AtomicBool::new(false);

pub fn set_keep(on: bool) {
    KEEP.store(on, Ordering::Relaxed);
    if !on {
        clear();
    }
}

/// Delete every kept capture.
pub fn clear() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::fs::remove_dir_all(dir());
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub id: String,
    pub name: String,
    pub w: u32,
    pub h: u32,
    pub at: u64,
    pub app: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    items: Vec<Meta>,
}

pub fn dir() -> PathBuf {
    // (tests never touch your own captures)
    if cfg!(test) {
        return std::env::temp_dir().join(format!("deskbud-captures-{}", std::process::id()));
    }
    crate::skins::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("captures")
}

fn index_path() -> PathBuf {
    dir().join("index.json")
}

fn load_index() -> Index {
    std::fs::read(index_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_index(idx: &Index) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    std::fs::write(index_path(), serde_json::to_vec_pretty(idx).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Remember the app that was in front before the snipping overlay opened.
pub fn remember_source() {
    let slug = crate::win::foreground()
        .map(|w| {
            let exe = crate::win::process_name(w.pid);
            if exe.is_empty() { w.title } else { exe }
        })
        .unwrap_or_default();
    *SOURCE.lock().unwrap() = slug;
}

pub fn source_app() -> String {
    SOURCE.lock().unwrap().clone()
}

pub fn slug_app(raw: &str) -> String {
    let norm = raw.replace('\\', "/");
    let last = norm.split('/').filter(|s| !s.is_empty()).last().unwrap_or(raw).trim();
    let base = last.strip_suffix(".exe").or_else(|| last.strip_suffix(".EXE")).unwrap_or(last);
    let mut slug: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    slug = slug.trim_matches('-').chars().take(24).collect();
    slug = slug.trim_matches('-').to_string();
    if slug.is_empty() { "screen".into() } else { slug }
}

pub fn smart_name(app: &str, taken: &[String]) -> String {
    let (_, h, m) = crate::win::local_time();
    let (y, mo, d) = local_ymd();
    let stem = format!("deskbud-{y:04}-{mo:02}-{d:02}-{}-{:02}{:02}", slug_app(app), h, m);
    let mut name = format!("{stem}.png");
    let mut n = 2;
    let taken: Vec<String> = taken.iter().map(|s| s.to_ascii_lowercase()).collect();
    while taken.iter().any(|t| t == &name.to_ascii_lowercase()) {
        name = format!("{stem}-{n}.png");
        n += 1;
    }
    name
}

fn local_ymd() -> (i32, u32, u32) {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::GetLocalTime;
        let t = unsafe { GetLocalTime() };
        (t.wYear as i32, t.wMonth as u32, t.wDay as u32)
    }
    #[cfg(not(windows))]
    {
        (2026, 12, 27)
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn png_from_bmp(bmp: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let img = image::load_from_memory_with_format(bmp, image::ImageFormat::Bmp).map_err(|e| format!("Couldn't read the snip: {e}"))?;
    let rgb = image::DynamicImage::ImageRgb8(img.to_rgb8());
    let (w, h) = (rgb.width(), rgb.height());
    let mut out = std::io::Cursor::new(Vec::new());
    rgb.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok((out.into_inner(), w, h))
}

/// Push a PNG onto the ring, dropping the oldest files past LIMIT.
pub fn ingest_png(bytes: &[u8], app: &str) -> Result<Meta, String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let img = image::load_from_memory(bytes).map_err(|e| format!("Couldn't read that image: {e}"))?;
    let (w, h) = (img.width(), img.height());
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let png = crate::win::dpapi_protect(&png.into_inner()).ok_or("Windows couldn't encrypt that capture")?;
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut idx = load_index();
    let taken: Vec<String> = idx.items.iter().map(|m| m.name.clone()).collect();
    let fallback = source_app();
    let name = smart_name(if app.is_empty() { &fallback } else { app }, &taken);
    let mut at = now_ms();
    while idx.items.iter().any(|m| m.id == format!("c{at}")) {
        at += 1;
    }
    let id = format!("c{at}");
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let path = path_of(&id);
    std::fs::write(&path, &png).map_err(|e| e.to_string())?;
    let meta = Meta { id, name, w, h, at: now_ms(), app: slug_app(app) };
    idx.items.insert(0, meta.clone());
    while idx.items.len() > LIMIT {
        if let Some(old) = idx.items.pop() {
            let _ = std::fs::remove_file(path_of(&old.id));
        }
    }
    save_index(&idx)?;
    Ok(meta)
}

pub fn ingest_clipboard() -> Result<Meta, String> {
    let bmp = crate::win::clipboard_bmp().ok_or("There's no image on the clipboard")?;
    let (png, _, _) = png_from_bmp(&bmp)?;
    ingest_png(&png, &source_app())
}

pub fn ingest_path(path: &Path) -> Result<Meta, String> {
    let img = image::open(path).map_err(|e| format!("Couldn't read that image: {e}"))?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let app = path.file_stem().and_then(|s| s.to_str()).unwrap_or("dropped");
    ingest_png(&out.into_inner(), app)
}

pub fn list() -> Vec<Meta> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut idx = load_index();
    idx.items.retain(|m| file_of(&m.id).is_some());
    idx.items
}

fn path_of(id: &str) -> PathBuf {
    dir().join(format!("{id}.bin"))
}

/// The capture's PNG.
pub fn read(id: &str) -> Result<Vec<u8>, String> {
    let path = file_of(id).ok_or("That capture is gone")?;
    let raw = std::fs::read(path).map_err(|e| e.to_string())?;
    crate::win::dpapi_unprotect(&raw).ok_or_else(|| "Windows couldn't open that capture".to_string())
}

fn file_of(id: &str) -> Option<PathBuf> {
    if !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let p = path_of(id);
    p.is_file().then_some(p)
}

pub fn delete(id: &str) -> Result<(), String> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut idx = load_index();
    idx.items.retain(|m| m.id != id);
    if let Some(p) = file_of(id) {
        let _ = std::fs::remove_file(p);
    }
    save_index(&idx)
}

pub fn open_studio(app: &AppHandle, id: Option<String>) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("studio") {
        let _ = w.unminimize();
        let _ = w.show();
        crate::win::focus_ours(&w);
        if let Some(id) = id {
            let _ = app.emit_to("studio", "studio-open", id);
        }
        return Ok(());
    }
    let url = match id {
        Some(id) => format!("studio.html#id={id}"),
        None => "studio.html".into(),
    };
    let win = WebviewWindowBuilder::new(app, "studio", WebviewUrl::App(url.into()))
        .title("Capture Studio")
        .inner_size(1120.0, 720.0)
        .min_inner_size(860.0, 560.0)
        .decorations(false)
        .shadow(true)
        .center()
        .visible(true)
        // the page takes dropped pictures itself, which Windows only allows without Tauri's own handler
        .disable_drag_drop_handler()
        .build()
        .map_err(|e| e.to_string())?;
    crate::win::focus_ours(&win); // (a new window alone can open behind the one you're in)
    win.on_window_event(|e| {
        if matches!(e, tauri::WindowEvent::Destroyed) && !KEEP.load(Ordering::Relaxed) {
            clear();
        }
    });
    Ok(())
}

/// After a pinned snip: keep a copy in the tray, if you want them kept. Failures stay quiet so the pin still
/// works. (Copy text keeps none: you only wanted the words.)
pub fn ingest_after_snip() {
    if KEEP.load(Ordering::Relaxed) {
        let _ = ingest_clipboard();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_and_names() {
        assert_eq!(slug_app("Code.exe"), "code");
        assert_eq!(slug_app(r"C:\Program Files\Mozilla Firefox\firefox.EXE"), "firefox");
        assert_eq!(slug_app(""), "screen");
        assert_eq!(slug_app("???"), "screen");
        let a = smart_name("vscode", &[]);
        assert!(a.starts_with("deskbud-") && a.ends_with(".png") && a.contains("-vscode-"), "{a}");
        let b = smart_name("vscode", &[a.clone()]);
        assert!(b.ends_with("-2.png"), "{b}");
    }

    /// The real thing, in its own folder: encrypted on disk, the oldest dropped, and gone when switched off.
    #[test]
    fn keeps_the_newest_encrypted_and_forgets_them() {
        let _turn = tests_dir();
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(8, 6, image::Rgb([200, 30, 30])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        let all: Vec<Meta> = (0..LIMIT + 3).map(|_| ingest_png(&png, "code.exe").unwrap()).collect();
        let kept = list();
        assert_eq!(kept.len(), LIMIT);
        assert_eq!(kept[0].id, all.last().unwrap().id);
        assert!(read(&all[0].id).is_err() && !path_of(&all[0].id).exists());
        let ids: std::collections::HashSet<_> = all.iter().map(|m| &m.id).collect();
        assert_eq!(ids.len(), all.len(), "every one has its own id");
        // not a picture to anyone who opens the file
        let raw = std::fs::read(path_of(&kept[0].id)).unwrap();
        assert!(!raw.windows(4).any(|w| w == b"\x89PNG") && image::load_from_memory(&raw).is_err());
        let back = image::load_from_memory(&read(&kept[0].id).unwrap()).unwrap();
        assert_eq!((back.width(), back.height()), (8, 6));
        delete(&kept[0].id).unwrap();
        assert_eq!(list().len(), LIMIT - 1);
        assert!(read("../../x").is_err() && read("").is_err());
        set_keep(false);
        assert!(list().is_empty() && !dir().exists());
    }

    fn tests_dir() -> impl Drop {
        struct Gone;
        impl Drop for Gone { fn drop(&mut self) { let _ = std::fs::remove_dir_all(dir()); } }
        let _ = std::fs::remove_dir_all(dir());
        Gone
    }
}
