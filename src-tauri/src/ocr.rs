// Text from images with the OCR engine built into Windows (Windows.Media.Ocr): offline, free,
// nothing to download, uses your Windows display languages. Same idea as pot-desktop's OCR.
//   ocr_file(path)  — any image file the buddy is handed
//   ocr_snip()      — opens the snipping overlay, waits for the snip on the clipboard, reads it
// A QR code in the picture wins over its text: you get what the code says (usually a link).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode, SoftwareBitmap,
};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::{FileAccessMode, StorageFile};

fn com() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn load(path: &Path) -> windows::core::Result<SoftwareBitmap> {
    load_scaled(path, 1.0).map(|(b, _, _)| b)
}

/// `more`: this many times larger again, as far as the engine takes it.
fn load_scaled(path: &Path, more: f64) -> windows::core::Result<(SoftwareBitmap, u32, u32)> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
    let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
    let dec = BitmapDecoder::CreateAsync(&stream)?.join()?;
    let (w, h) = (dec.PixelWidth()?, dec.PixelHeight()?);
    let max = OcrEngine::MaxImageDimension()?;
    let big = w.max(h).max(1);
    // Too large → shrink to the engine's limit. Small snips of UI text → 2× up, which reads much better.
    let scale = if big > max { max as f64 / big as f64 } else if big < 1200 && big * 2 <= max { 2.0 } else { 1.0 };
    let scale = (scale * more).min(max as f64 / big as f64);
    let t = BitmapTransform::new()?;
    if scale != 1.0 {
        t.SetScaledWidth(((w as f64 * scale) as u32).max(1))?;
        t.SetScaledHeight(((h as f64 * scale) as u32).max(1))?;
        t.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    }
    let bmp = dec.GetSoftwareBitmapTransformedAsync(
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Premultiplied,
        &t,
        ExifOrientationMode::RespectExifOrientation,
        ColorManagementMode::DoNotColorManage,
    )?
    .join()?;
    let pw = bmp.PixelWidth()?.max(0) as u32;
    let ph = bmp.PixelHeight()?.max(0) as u32;
    Ok((bmp, pw, ph))
}

pub fn ocr_file(path: &str) -> Result<String, String> {
    com();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| "Windows can't read text in pictures yet. Add a language in Windows Settings → Time & language".to_string())?;
    let bmp = load(Path::new(path)).map_err(|e| format!("Couldn't read that image: {}", e.message()))?;
    let res = engine.RecognizeAsync(&bmp).and_then(|op| op.join()).map_err(|e| format!("OCR failed: {}", e.message()))?;
    let mut lines = vec![];
    for line in res.Lines().map_err(|e| e.message().to_string())? {
        let t = line.Text().map(|s| s.to_string()).unwrap_or_default();
        if !t.trim().is_empty() {
            lines.push(t);
        }
    }
    Ok(lines.join("\n"))
}

/// Every word on a picture and where it is: left, top, right, bottom, in the picture's own pixels.
pub fn words(p: &Path) -> Result<Vec<(String, [f32; 4])>, String> {
    com();
    let go = || -> windows::core::Result<Vec<(String, [f32; 4])>> {
        let bmp = load(p)?;
        // (it may have been read larger or smaller than it is)
        let k = image::image_dimensions(p).map_or(1.0, |d| d.0 as f32 / bmp.PixelWidth().unwrap_or(1).max(1) as f32);
        let mut out = Vec::new();
        for l in OcrEngine::TryCreateFromUserProfileLanguages()?.RecognizeAsync(&bmp)?.join()?.Lines()? {
            for w in l.Words()? {
                let r = w.BoundingRect()?;
                out.push((w.Text()?.to_string(), [r.X * k, r.Y * k, (r.X + r.Width) * k, (r.Y + r.Height) * k]));
            }
        }
        Ok(out)
    };
    go().map_err(|e| e.message().to_string())
}

/// What the buddy read: `kind` is "qr" when it decoded a QR code, "text" for OCR.
#[derive(serde::Serialize)]
pub struct Reading {
    pub text: String,
    pub kind: &'static str,
}

/// The first QR code in the image, if any.
pub fn qr_in(img: &image::DynamicImage) -> Option<String> {
    let g = img.to_luma8();
    let (w, h) = g.dimensions();
    let mut p = rqrr::PreparedImage::prepare_from_greyscale(w as usize, h as usize, |x, y| g.get_pixel(x as u32, y as u32).0[0]);
    p.detect_grids().into_iter().find_map(|grid| grid.decode().ok().map(|(_, s)| s)).filter(|s| !s.trim().is_empty())
}

/// An image file: its QR code if it has one, otherwise its text.
pub fn read_file(path: &str) -> Result<Reading, String> {
    if let Some(q) = image::open(path).ok().and_then(|img| qr_in(&img)) {
        return Ok(Reading { text: q, kind: "qr" });
    }
    ocr_file(path).map(|text| Reading { text, kind: "text" })
}

fn temp_png() -> PathBuf {
    std::env::temp_dir().join(format!("deskbud-ocr-{}.png", std::process::id()))
}

/// Read whatever image is on the clipboard right now: a QR code, or else its text.
pub fn ocr_clipboard() -> Result<Reading, String> {
    let bmp = crate::win::clipboard_bmp().ok_or("What you copied isn't a picture, so there was nothing to read")?;
    // Re-encode through the image crate: snips are 32-bit DIBs whose alpha is often 0, which
    // would read as fully transparent. RGB PNG sidesteps that.
    let img = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp).map_err(|e| { eprintln!("ocr: {e}"); "I couldn't open that picture".to_string() })?;
    let rgb = image::DynamicImage::ImageRgb8(img.to_rgb8());
    if let Some(q) = qr_in(&rgb) {
        return Ok(Reading { text: q, kind: "qr" });
    }
    let tmp = temp_png();
    rgb.save(&tmp).map_err(|e| e.to_string())?;
    let r = ocr_file(&tmp.to_string_lossy());
    let _ = std::fs::remove_file(&tmp);
    r.map(|text| Reading { text, kind: "text" })
}

/// Open the snipping overlay, wait (up to 90 s) for a new image on the clipboard, OCR it.
pub fn ocr_snip() -> Result<Reading, String> {
    wait_for_snip(false)?;
    ocr_clipboard()
}

/// One OCR word or the union of a line, with a box in 0–1 of the source image.
#[derive(serde::Serialize, Clone)]
pub struct OcrWord {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(serde::Serialize)]
pub struct OcrLine {
    pub text: String,
    pub words: Vec<OcrWord>,
}

fn norm_rect(r: windows::Foundation::Rect, bw: f32, bh: f32) -> (f32, f32, f32, f32) {
    let bw = bw.max(1.0);
    let bh = bh.max(1.0);
    (r.X / bw, r.Y / bh, r.Width / bw, r.Height / bh)
}

/// Words and lines with normalized bounding boxes, for Capture Studio redaction. Read twice, the second time
/// at double the size: each catches small text the other gets wrong (13 of 160 secrets missed became 6).
pub fn ocr_boxes(path: &str) -> Result<Vec<Vec<OcrLine>>, String> {
    let first = read_boxes(path, 1.0)?;
    // (the second is a bonus: without it, what the first one read still counts)
    Ok(std::iter::once(first).chain(read_boxes(path, 2.0).ok()).collect())
}

fn read_boxes(path: &str, more: f64) -> Result<Vec<OcrLine>, String> {
    com();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| "Windows can't read text in pictures yet. Add a language in Windows Settings → Time & language".to_string())?;
    let (bmp, bw, bh) = load_scaled(Path::new(path), more).map_err(|e| format!("Couldn't read that image: {}", e.message()))?;
    let res = engine.RecognizeAsync(&bmp).and_then(|op| op.join()).map_err(|e| format!("OCR failed: {}", e.message()))?;
    let (bw, bh) = (bw as f32, bh as f32);
    let mut lines = vec![];
    for line in res.Lines().map_err(|e| e.message().to_string())? {
        let text = line.Text().map(|s| s.to_string()).unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        let mut words = vec![];
        for word in line.Words().map_err(|e| e.message().to_string())? {
            let t = word.Text().map(|s| s.to_string()).unwrap_or_default();
            if t.trim().is_empty() {
                continue;
            }
            let r = word.BoundingRect().map_err(|e| e.message().to_string())?;
            let (x, y, w, h) = norm_rect(r, bw, bh);
            words.push(OcrWord { text: t, x, y, w, h });
        }
        lines.push(OcrLine { text, words });
    }
    Ok(lines)
}

/// Which wait for a snip is the newest. One you cancelled goes on waiting (Windows doesn't say you did), so the next
/// snip ends it: otherwise both would take that one, and keep it twice.
static SNIP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn begin_wait() -> impl Fn() -> bool {
    let mine = SNIP.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    move || SNIP.load(std::sync::atomic::Ordering::SeqCst) == mine
}

/// Open the snipping overlay and wait (up to 90 s) until the snip is on the clipboard.
/// The Snipping Tool also auto-saves every snip as a file. `keep_file`: leave it (you took a screenshot);
/// otherwise it goes, we only wanted the clipboard copy.
pub fn wait_for_snip(keep_file: bool) -> Result<(), String> {
    let newest = begin_wait();
    crate::capture::remember_source();
    let seq = crate::win::clipboard_seq();
    let began = std::time::SystemTime::now();
    if !crate::win::shell_open("ms-screenclip:") {
        return Err("Couldn't open the snipping tool".into());
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(90) {
        std::thread::sleep(Duration::from_millis(250));
        if !newest() { break; }
        // (text you copy meanwhile isn't the snip, and mustn't cost you a screenshot)
        if crate::win::clipboard_seq() != seq && crate::win::clipboard_has_image() {
            if !keep_file { std::thread::spawn(move || remove_saved_snip(&crate::win::screenshots_dir(), began, Duration::from_secs(6))); }
            std::thread::sleep(Duration::from_millis(200)); // let the snipping tool finish writing
            return Ok(());
        }
    }
    Err("No snip taken".into())
}

/// Delete the one screenshot file the Snipping Tool saved for our snip: an image in the
/// Screenshots folder created after `since`. Waits up to `wait` for it to appear. Never touches
/// anything older, and deletes at most one file.
fn remove_saved_snip(dir: &Path, since: std::time::SystemTime, wait: Duration) -> Option<PathBuf> {
    let since = since - Duration::from_secs(1); // filesystem timestamp granularity
    let start = Instant::now();
    while start.elapsed() < wait {
        let newest = std::fs::read_dir(dir).ok()?.flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                n.ends_with(".png") || n.ends_with(".jpg") || n.ends_with(".jpeg")
            })
            .filter_map(|e| Some((e.metadata().ok()?.created().ok()?, e.path())))
            .filter(|(t, _)| *t >= since)
            .max_by_key(|(t, _)| *t);
        if let Some((_, p)) = newest {
            std::thread::sleep(Duration::from_millis(300)); // let the tool finish writing it
            return std::fs::remove_file(&p).ok().map(|_| p);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_snip_ends_the_wait_for_a_cancelled_one() {
        let first = begin_wait();
        assert!(first());
        let second = begin_wait();
        assert!(!first() && second());
    }

    /// Renders "Hello Deskbud 42" with GDI+ via PowerShell, then reads it back.
    #[test]
    fn reads_rendered_text() {
        let out = std::env::temp_dir().join("deskbud-ocr-test.png");
        let _ = std::fs::remove_file(&out);
        let ps = format!(
            "Add-Type -AssemblyName System.Drawing; $b=New-Object Drawing.Bitmap 520,90; $g=[Drawing.Graphics]::FromImage($b); \
             $g.Clear([Drawing.Color]::White); $g.TextRenderingHint='AntiAlias'; \
             $g.DrawString('Hello Deskbud 42',(New-Object Drawing.Font 'Segoe UI',32),[Drawing.Brushes]::Black,10,10); \
             $b.Save('{}')",
            out.display()
        );
        let ok = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ps]).status().unwrap().success();
        assert!(ok && out.is_file());
        let text = ocr_file(&out.to_string_lossy()).unwrap();
        assert!(text.contains("Hello") && text.contains("Deskbud") && text.contains("42"), "got {text:?}");
    }

    /// A QR code drawn into a bigger white image (like a snip with a margin) is decoded.
    #[test]
    fn reads_qr_codes() {
        let code = qrcode::QrCode::new(b"https://example.com/deskbud?x=1").unwrap();
        let n = code.width();
        let colors = code.to_colors();
        let (scale, pad) = (6u32, 40u32);
        let side = n as u32 * scale + pad * 2;
        let img = image::GrayImage::from_fn(side + 30, side, |x, y| {
            let (cx, cy) = (x.wrapping_sub(pad) / scale, y.wrapping_sub(pad) / scale);
            let inside = x >= pad && y >= pad && (cx as usize) < n && (cy as usize) < n;
            let dark = inside && colors[cy as usize * n + cx as usize] == qrcode::Color::Dark;
            image::Luma([if dark { 0 } else { 255 }])
        });
        let dynimg = image::DynamicImage::ImageLuma8(img);
        assert_eq!(qr_in(&dynimg).as_deref(), Some("https://example.com/deskbud?x=1"));
        let blank = image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(200, 200, image::Luma([255])));
        assert_eq!(qr_in(&blank), None);
    }

    #[test]
    fn removes_only_the_new_snip() {
        let d = std::env::temp_dir().join("deskbud-snip-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let old = d.join("Screenshot old.png");
        std::fs::write(&old, b"x").unwrap();
        std::thread::sleep(Duration::from_millis(1600));
        let since = std::time::SystemTime::now();
        assert!(remove_saved_snip(&d, since, Duration::from_millis(600)).is_none(), "nothing new → nothing deleted");
        let new = d.join("Screenshot new.png");
        let new2 = new.clone();
        std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(400)); std::fs::write(new2, b"y").unwrap(); });
        assert_eq!(remove_saved_snip(&d, since, Duration::from_secs(3)), Some(new.clone()));
        assert!(old.is_file() && !new.exists());
    }

    #[test]
    fn dib_header_round_trip() {
        // a 2x1 24-bit image through BMP → strip file header (= CF_DIB) → rebuild → decode
        let mut bmp = std::io::Cursor::new(vec![]);
        image::RgbImage::from_raw(2, 1, vec![255, 0, 0, 0, 0, 255]).unwrap().write_to(&mut bmp, image::ImageFormat::Bmp).unwrap();
        let dib = &bmp.get_ref()[14..];
        let rebuilt = crate::win::dib_to_bmp_for_test(dib).unwrap();
        let img = image::load_from_memory_with_format(&rebuilt, image::ImageFormat::Bmp).unwrap().to_rgb8();
        assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0]);
        assert_eq!(img.get_pixel(1, 0).0, [0, 0, 255]);
    }
}
