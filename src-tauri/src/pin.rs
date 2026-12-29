// Things that stay on top: any app window (Ctrl+Alt+T toggles it), and pinned images: a snip or a
// dropped picture floating above everything as a reference (src/pin/pin.ts is the window's page).
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use crate::sync::Mutex;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};
use windows::Win32::Foundation::HWND;

/// Keep a window above all others, or put it back to normal. Returns the new state, or None when
/// Windows refused (e.g. the window belongs to an app running as administrator).
pub fn toggle_topmost(hwnd: isize) -> Option<bool> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TOPMOST,
    };
    unsafe {
        let h = HWND(hwnd as *mut c_void);
        let on = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0;
        SetWindowPos(h, Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).ok()?;
        let now = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        (now == on).then_some(on)
    }
}

// ---------------------------------------------------------------- pinned images

/// Open pin windows: label → (image file, whether we made it and should delete it on close).
#[derive(Default)]
pub struct Pins {
    next: AtomicU32,
    files: Mutex<HashMap<String, (PathBuf, bool)>>,
}

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];

pub fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

fn temp_dir() -> PathBuf {
    std::env::temp_dir().join("deskbud-pins")
}

/// PNG bytes as a file in the temp folder, for what needs a path. Whoever asked deletes it.
pub fn temp_png(png: &[u8]) -> Result<PathBuf, String> {
    static N: AtomicU32 = AtomicU32::new(0);
    std::fs::create_dir_all(temp_dir()).map_err(|e| e.to_string())?;
    let path = temp_dir().join(format!("capture-{}-{}.png", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&path, png).map_err(|e| e.to_string())?;
    Ok(path)
}

/// A picture on its way into another app: in a folder of its own, so that it can keep its name. What an earlier run
/// left behind goes first.
pub fn drag_png(png: &[u8], name: &str) -> Result<PathBuf, String> {
    static N: AtomicU32 = AtomicU32::new(0);
    let root = temp_dir().join("out");
    for old in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        let age = old.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a.as_secs() > 600) {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
    let dir = root.join(format!("{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem: String = name.trim_end_matches(".png").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(70).collect();
    let path = dir.join(format!("{}.png", if stem.is_empty() { "deskbud-capture" } else { &stem }));
    std::fs::write(&path, png).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Delete one made by `drag_png`, folder and all.
pub fn drop_drag(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
    if let Some(d) = path.parent() {
        let _ = std::fs::remove_dir(d);
    }
}

/// Snip an area of the screen and keep it as a PNG in the temp folder (blocks until snipped).
pub fn snip_to_file() -> Result<PathBuf, String> {
    crate::ocr::wait_for_snip(false)?;
    let bmp = crate::win::clipboard_bmp().ok_or("That wasn't a snip — cancelled")?;
    let img = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp).map_err(|e| format!("Couldn't read the snip: {e}"))?;
    let dir = temp_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = dir.join(format!("pin-{ms}.png"));
    // snips are 32-bit DIBs whose alpha is often 0 (= invisible): keep RGB only
    image::DynamicImage::ImageRgb8(img.to_rgb8()).save(&path).map_err(|e| e.to_string())?;
    crate::capture::ingest_after_snip();
    Ok(path)
}

/// Where and how big a pin opens: the image at its real pixel size (a snip looks exactly like the
/// area you snipped), shrunk to fit 70% of the work area, centred on the cursor and kept on screen.
pub fn placement(img: (u32, u32), cursor: (i32, i32), work: crate::win::Rect) -> (i32, i32, u32, u32) {
    let k = (work.w as f64 * 0.7 / img.0 as f64).min(work.h as f64 * 0.7 / img.1 as f64).min(1.0);
    let w = ((img.0 as f64 * k).round() as u32).max(48);
    let h = ((img.1 as f64 * k).round() as u32).max(48);
    let x = (cursor.0 - w as i32 / 2).clamp(work.x, (work.x + work.w - w as i32).max(work.x));
    let y = (cursor.1 - h as i32 / 2).clamp(work.y, (work.y + work.h - h as i32).max(work.y));
    (x, y, w, h)
}

/// Open a pin window showing this image.
pub fn open(app: &AppHandle, path: PathBuf, temp: bool) -> Result<(), String> {
    let dims = image::image_dimensions(&path).map_err(|e| format!("Couldn't read that image: {e}"))?;
    let cursor = crate::win::cursor_pos();
    let mons = crate::win::monitors();
    let inside = |m: &&crate::win::Monitor| {
        let b = &m.bounds;
        cursor.0 >= b.x && cursor.0 < b.x + b.w && cursor.1 >= b.y && cursor.1 < b.y + b.h
    };
    let work = mons.iter().find(inside).or_else(|| mons.iter().find(|m| m.primary)).or(mons.first()).map(|m| m.work)
        .unwrap_or(crate::win::Rect { x: 0, y: 0, w: 1280, h: 720 });
    let (x, y, w, h) = placement(dims, cursor, work);

    let pins = app.state::<Pins>();
    let label = format!("pin-{}", pins.next.fetch_add(1, Ordering::Relaxed));
    pins.files.lock().unwrap().insert(label.clone(), (path, temp));
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("pin.html".into()))
        .title("Pinned image")
        .decorations(false)
        .always_on_top(true)
        .resizable(true)
        .shadow(true)
        .visible(false) // placed in physical pixels below, then shown (logical sizes are ambiguous across monitors)
        .min_inner_size(48.0, 48.0)
        .build();
    let win = match built {
        Ok(w) => w,
        Err(e) => {
            forget(app, &label);
            return Err(e.to_string());
        }
    };
    let _ = win.set_size(PhysicalSize::new(w, h));
    let _ = win.set_position(PhysicalPosition::new(x, y));
    let _ = win.show();
    crate::win::focus_ours(&win); // not set_focus alone: its stray Alt (win::bring_to_front)
    let (app2, label2) = (app.clone(), label.clone());
    win.on_window_event(move |e| {
        if let tauri::WindowEvent::Destroyed = e {
            forget(&app2, &label2);
        }
    });
    Ok(())
}

/// A pin closed: drop it from the list, and delete the snip file if it was ours.
fn forget(app: &AppHandle, label: &str) {
    if let Some((path, temp)) = app.state::<Pins>().files.lock().unwrap().remove(label) {
        if temp && path.starts_with(temp_dir()) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The image file behind a pin window (only files we opened as pins can be read this way).
pub fn file_of(app: &AppHandle, label: &str) -> Option<PathBuf> {
    app.state::<Pins>().files.lock().unwrap().get(label).map(|(p, _)| p.clone())
}

/// Leftover snips from a crash or a hard shutdown.
pub fn clean_temp() {
    if let Ok(rd) = std::fs::read_dir(temp_dir()) {
        for e in rd.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::Rect;

    const WORK: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };

    #[test]
    fn small_images_open_at_real_size_centred_on_the_cursor() {
        assert_eq!(placement((400, 300), (960, 500), WORK), (760, 350, 400, 300));
    }

    #[test]
    fn big_images_shrink_to_fit_and_keep_their_shape() {
        let (_, _, w, h) = placement((3840, 2160), (960, 500), WORK);
        assert!(w <= 1344 && h <= 728, "{w}x{h}");
        assert!(((w as f64 / h as f64) - 16.0 / 9.0).abs() < 0.01);
    }

    #[test]
    fn stays_on_the_cursors_monitor_near_edges() {
        let right = Rect { x: 1920, y: 0, w: 2560, h: 1400 };
        let (x, y, w, h) = placement((600, 400), (4470, 1390), right);
        assert!(x >= 1920 && x + w as i32 <= 4480 && y >= 0 && y + h as i32 <= 1400, "{x},{y} {w}x{h}");
    }

    #[test]
    fn only_raster_images_can_be_pinned() {
        assert!(is_image(Path::new("C:/a/b.PNG")) && is_image(Path::new("x.webp")));
        assert!(!is_image(Path::new("x.svg")) && !is_image(Path::new("x.exe")) && !is_image(Path::new("noext")));
    }
}
