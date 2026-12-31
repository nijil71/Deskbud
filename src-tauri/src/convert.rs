// File conversion: drop a file on the buddy, pick a format, get a converted copy next to the original.
//
// Rather than reinventing codecs, this does what ConvertX / File Converter / VERT do: route each
// format to a proven engine.
//   images            → the `image` crate, in-process (always available, nothing to install)
//   audio / video     → FFmpeg            (if installed: `winget install Gyan.FFmpeg`)
//   markup documents  → pandoc            (if installed: `winget install JohnMacFarlane.Pandoc`)
//   office documents  → the Office on the PC (office.rs), else LibreOffice (`winget install TheDocumentFoundation.LibreOffice`)
//   PDF → Word        → the same two
// External tools are found on PATH (plus the usual install folders) and run without a console window.

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// Formats the `image` crate can read / write (see Cargo features).
pub const IMG_IN: &[&str] = &["png", "jpg", "jpeg", "jfif", "webp", "bmp", "gif", "tif", "tiff", "ico", "tga", "qoi", "pnm", "ppm", "pgm", "pbm"];
const IMG_OUT: &[&str] = &["png", "jpg", "webp", "bmp", "gif", "tiff", "ico"];
// Images only FFmpeg can decode.
pub const IMG_FF_IN: &[&str] = &["avif", "heic", "heif", "jxl"];

pub const VIDEO_IN: &[&str] = &["mp4", "mkv", "mov", "avi", "webm", "wmv", "flv", "m4v", "mpeg", "mpg", "3gp", "ts", "mts", "m2ts", "ogv"];
const VIDEO_OUT: &[&str] = &["mp4", "mkv", "webm", "mov", "avi", "gif"];
pub const AUDIO_IN: &[&str] = &["mp3", "wav", "flac", "aac", "m4a", "ogg", "oga", "opus", "wma", "aiff", "aif", "amr"];
const AUDIO_OUT: &[&str] = &["mp3", "wav", "flac", "m4a", "ogg", "opus"];

const PANDOC_IN: &[&str] = &["md", "markdown", "docx", "odt", "html", "htm", "epub", "rst", "tex", "org", "txt", "rtf", "ipynb"];
const PANDOC_OUT: &[&str] = &["docx", "odt", "html", "md", "epub", "rtf", "txt"];
pub const LO_WRITER: &[&str] = &["doc", "docx", "odt", "rtf", "txt", "wpd", "pages"];
pub const LO_CALC: &[&str] = &["xls", "xlsx", "ods", "csv"];
pub const LO_IMPRESS: &[&str] = &["ppt", "pptx", "odp", "key"];

fn has(list: &[&str], ext: &str) -> bool {
    list.contains(&ext)
}

pub fn ext_of(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Normalise aliases so "jpeg" and "jpg" count as the same format.
fn canon(ext: &str) -> &str {
    match ext {
        "jpeg" | "jfif" => "jpg",
        "tif" => "tiff",
        "htm" => "html",
        "markdown" => "md",
        "aif" => "aiff",
        "mpeg" => "mpg",
        e => e,
    }
}

// ------------------------------------------------------------------ tool discovery

fn find_on_path(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(exe)).find(|p| p.is_file())
}

/// Find a command-line tool: PATH first, then winget's install folders (winget only adds them to
/// PATH for shells started later, so a buddy that's been running all day wouldn't see them).
pub fn find_tool(exe: &str, winget_hint: &str) -> Option<PathBuf> {
    if let Some(p) = find_on_path(exe) {
        return Some(p);
    }
    let winget = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft\\WinGet");
    let link = winget.join("Links").join(exe);
    if link.is_file() {
        return Some(link);
    }
    for pkg in std::fs::read_dir(winget.join("Packages")).ok()?.flatten() {
        if !pkg.file_name().to_string_lossy().to_ascii_lowercase().contains(winget_hint) {
            continue;
        }
        let root = pkg.path();
        let mut dirs = vec![root.clone()];
        if let Ok(rd) = std::fs::read_dir(&root) {
            dirs.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
        for d in dirs {
            for p in [d.join(exe), d.join("bin").join(exe)] {
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

pub fn ffmpeg() -> Option<PathBuf> {
    find_tool("ffmpeg.exe", "ffmpeg")
}

fn pandoc() -> Option<PathBuf> {
    find_on_path("pandoc.exe").or_else(|| {
        let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Pandoc\\pandoc.exe");
        p.is_file().then_some(p)
    })
}

pub fn soffice() -> Option<PathBuf> {
    find_on_path("soffice.exe").or_else(|| {
        ["ProgramFiles", "ProgramFiles(x86)"].iter().find_map(|v| {
            let p = PathBuf::from(std::env::var_os(v)?).join("LibreOffice\\program\\soffice.exe");
            p.is_file().then_some(p)
        })
    })
}

// ------------------------------------------------------------------ one-click install (winget)

/// The winget package for each optional tool. Only these can be installed from the UI.
fn winget_id(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "FFmpeg" => "Gyan.FFmpeg",
        "yt-dlp" => "yt-dlp.yt-dlp",
        "pandoc" => "JohnMacFarlane.Pandoc",
        "LibreOffice" => "TheDocumentFoundation.LibreOffice",
        "GitHub CLI" => "GitHub.cli",
        _ => return None,
    })
}

/// winget.exe (an app alias in WindowsApps, which isn't always on a long-running app's PATH).
pub fn winget() -> Result<PathBuf, String> {
    find_on_path("winget.exe")
        .or_else(|| {
            let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft\\WindowsApps\\winget.exe");
            p.exists().then_some(p)
        })
        .ok_or_else(|| "winget isn't available on this PC. Install \"App Installer\" from the Microsoft Store.".into())
}

pub fn tool_present(tool: &str) -> bool {
    match tool {
        "FFmpeg" => ffmpeg().is_some(),
        "yt-dlp" => find_tool("yt-dlp.exe", "yt-dlp").is_some(),
        "pandoc" => pandoc().is_some(),
        "LibreOffice" => soffice().is_some(),
        "GitHub CLI" => crate::gh::gh_path().is_some(),
        _ => false,
    }
}

/// Install an optional tool with winget, silently and without a console window. Blocks until done
/// (FFmpeg and yt-dlp take under a minute; LibreOffice is ~350 MB and asks for admin rights).
pub fn install_tool(tool: &str) -> Result<(), String> {
    let id = winget_id(tool).ok_or_else(|| format!("Unknown tool: {tool}"))?;
    if tool_present(tool) {
        return Ok(());
    }
    let winget = winget()?;
    let out = Command::new(winget)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["install", "--id", id, "--exact", "--silent", "--source", "winget"])
        .args(["--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Couldn't start winget: {e}"))?;
    // The tool being findable is what matters (winget also "fails" when it's already installed).
    if tool_present(tool) {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let last = text.lines().map(str::trim).filter(|l| l.len() > 3).last().unwrap_or("");
    Err(if out.status.success() {
        format!("{tool} installed, but I can't find it yet. Try again after restarting me.")
    } else {
        format!("winget couldn't install {tool}. {last}")
    })
}

// ------------------------------------------------------------------ what can this file become?

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Targets {
    /// Formats we can produce right now.
    pub formats: Vec<String>,
    /// If the file type is convertible but the engine isn't installed, which one is missing.
    pub missing: Option<String>,
}

pub fn targets(path: &str) -> Targets {
    let p = Path::new(path);
    if !p.is_file() {
        return Targets { formats: vec![], missing: None };
    }
    let ext = ext_of(p);
    let e = ext.as_str();
    let mut out: Vec<&str> = vec![];
    let mut missing = None;
    let ff = || ffmpeg().is_some();

    if has(IMG_IN, e) {
        out.extend(IMG_OUT);
        if e == "gif" {
            if ff() { out.extend(["mp4", "webm"]); }
        }
    } else if has(IMG_FF_IN, e) {
        if ff() { out.extend(IMG_OUT); } else { missing = Some("FFmpeg"); }
    } else if has(VIDEO_IN, e) {
        if ff() { out.extend(VIDEO_OUT); out.extend(["mp3", "m4a", "wav"]); } else { missing = Some("FFmpeg"); }
    } else if has(AUDIO_IN, e) {
        if ff() { out.extend(AUDIO_OUT); } else { missing = Some("FFmpeg"); }
    } else if e == "pdf" {
        if crate::office::can(e, "docx") || soffice().is_some() { out.push("docx"); }
    } else {
        out.extend(crate::office::formats(e));
        let lo = soffice().is_some();
        let pd = pandoc().is_some();
        if lo && has(LO_WRITER, e) { out.extend(["pdf", "docx", "odt", "rtf", "txt", "html"]); }
        if lo && has(LO_CALC, e) { out.extend(["pdf", "xlsx", "ods", "csv"]); }
        if lo && has(LO_IMPRESS, e) { out.extend(["pdf", "pptx", "odp"]); }
        if pd && has(PANDOC_IN, e) { out.extend(PANDOC_OUT); }
        if out.is_empty() {
            if has(LO_WRITER, e) || has(LO_CALC, e) || has(LO_IMPRESS, e) { missing = Some("LibreOffice"); }
            else if has(PANDOC_IN, e) { missing = Some("pandoc"); }
        }
    }

    let me = canon(e);
    let mut formats: Vec<String> = vec![];
    for f in out {
        if canon(f) != me && !formats.iter().any(|x| x == f) {
            formats.push(f.to_string());
        }
    }
    Targets { formats, missing: missing.map(String::from) }
}

// ------------------------------------------------------------------ do it

/// `photo.jpg` → `photo.png`; never overwrites: `photo (1).png`, `photo (2).png`, …
fn out_path(src: &Path, to: &str) -> PathBuf {
    let dir = src.parent().unwrap_or(Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("converted");
    let mut p = dir.join(format!("{stem}.{to}"));
    let mut n = 1;
    while p.exists() {
        p = dir.join(format!("{stem} ({n}).{to}"));
        n += 1;
    }
    p
}

pub fn convert(path: &str, to: &str) -> Result<String, String> {
    let src = Path::new(path);
    if !src.is_file() {
        return Err("I can't find that file anymore".into());
    }
    let to = to.trim_start_matches('.').to_ascii_lowercase();
    if !targets(path).formats.iter().any(|f| *f == to) {
        return Err(format!("I can't turn that into .{to}"));
    }
    let ext = ext_of(src);
    let e = ext.as_str();
    let dst = crate::filedo::claim(std::iter::repeat_with(|| out_path(src, &to)))?;

    let res = if e == "pdf" || crate::office::can(e, &to) {
        by_office(src, &dst, &to)
    } else if has(IMG_IN, e) && has(IMG_OUT, &to) {
        image_convert(src, &dst, &to)
    } else if has(IMG_FF_IN, e) {
        // FFmpeg decodes (avif/heic/jxl) to a temp PNG, then the image path encodes it.
        let tmp = temp(".png");
        let _ = std::fs::remove_file(&tmp);
        let r = ffmpeg_convert(src, &tmp, "png").and_then(|_| image_convert(&tmp, &dst, &to));
        let _ = std::fs::remove_file(&tmp);
        r
    } else if has(IMG_IN, e) || has(IMG_FF_IN, e) || has(VIDEO_IN, e) || has(AUDIO_IN, e) {
        ffmpeg_convert(src, &dst, &to)
    } else if soffice().is_some() && (has(LO_WRITER, e) || has(LO_CALC, e) || has(LO_IMPRESS, e))
        && !(pandoc().is_some() && has(PANDOC_IN, e) && has(PANDOC_OUT, &to) && to != "pdf")
    {
        libreoffice_convert(src, &dst, &to)
    } else {
        pandoc_convert(src, &dst, &to)
    };

    match res {
        Ok(()) if dst.metadata().is_ok_and(|m| m.len() > 0) => Ok(dst.to_string_lossy().into_owned()),
        Ok(()) => {
            let _ = std::fs::remove_file(&dst);
            Err("The converter finished but didn't write a file".into())
        }
        Err(err) => {
            let _ = std::fs::remove_file(&dst); // don't leave half-written files behind
            Err(err)
        }
    }
}

/// A picture the right way up: phones store photos on their side with a note saying how to turn them.
pub fn open_upright(src: &Path) -> Result<image::DynamicImage, String> {
    use image::ImageDecoder;
    let bad = |e: image::ImageError| format!("Couldn't read the image: {e}");
    let mut d = image::ImageReader::open(src)
        .map_err(|e| e.to_string())?
        .with_guessed_format() // trust the bytes, not the extension
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(bad)?;
    let turn = d.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(d).map_err(bad)?;
    img.apply_orientation(turn);
    Ok(img)
}

/// The same for any picture, phone formats (HEIC, AVIF) included, when FFmpeg is there to read them.
pub fn open_any(src: &Path) -> Result<image::DynamicImage, String> {
    if !has(IMG_FF_IN, &ext_of(src)) {
        return open_upright(src);
    }
    if ffmpeg().is_none() {
        return Err("need:FFmpeg".into());
    }
    let tmp = temp(".png");
    let r = ffmpeg_convert(src, &tmp, "png").and_then(|_| open_upright(&tmp));
    let _ = std::fs::remove_file(&tmp);
    r
}

/// A temp name of its own for each job: several files can be converting at once.
pub fn temp(ext: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("deskbud-convert-{}-{n}{ext}", std::process::id()))
}

fn image_convert(src: &Path, dst: &Path, to: &str) -> Result<(), String> {
    use image::{imageops::FilterType, DynamicImage, ImageFormat};
    let img = open_upright(src)?;

    let (fmt, img) = match to {
        // JPEG has no alpha channel: flatten onto white instead of letting transparency go black.
        "jpg" => (ImageFormat::Jpeg, DynamicImage::ImageRgb8(flatten_white(&img))),
        "bmp" => (ImageFormat::Bmp, DynamicImage::ImageRgba8(img.to_rgba8())),
        // Icons max out at 256×256.
        "ico" => (
            ImageFormat::Ico,
            // (always with transparency: Windows and others refuse an icon without it)
            DynamicImage::ImageRgba8(if img.width() > 256 || img.height() > 256 { img.resize(256, 256, FilterType::Lanczos3) } else { img }.to_rgba8()),
        ),
        "png" => (ImageFormat::Png, img),
        "webp" => (ImageFormat::WebP, DynamicImage::ImageRgba8(img.to_rgba8())),
        "gif" => (ImageFormat::Gif, DynamicImage::ImageRgba8(img.to_rgba8())),
        "tiff" => (ImageFormat::Tiff, img),
        _ => return Err(format!("Unsupported image format .{to}")),
    };
    img.save_with_format(dst, fmt).map_err(|e| format!("Couldn't write the image: {e}"))
}

pub fn flatten_white(img: &image::DynamicImage) -> image::RgbImage {
    let rgba = img.to_rgba8();
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let a = a as u32;
        let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        image::Rgb([mix(r), mix(g), mix(b)])
    })
}

fn run(mut cmd: Command, what: &str) -> Result<(), String> {
    let out = cmd
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Couldn't start {what}: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    if err.contains("does not contain any stream") {
        return Err("That video has no sound in it".into());
    }
    let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("unknown error");
    eprintln!("{what}: {}", last.trim());
    Err("That file couldn't be converted. It may be damaged, or of a kind I can't read".into())
}

fn ffmpeg_convert(src: &Path, dst: &Path, to: &str) -> Result<(), String> {
    let bin = ffmpeg().ok_or("FFmpeg isn't installed")?;
    let mut c = Command::new(bin);
    c.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"]).arg(src);
    c.args(ff_args(to)).arg(dst);
    run(c, "FFmpeg")
}
/// How FFmpeg writes each format.
pub fn ff_args(to: &str) -> &'static [&'static str] {
    match to {
        // video
        "mp4" | "mov" => &["-c:v", "libx264", "-preset", "medium", "-crf", "22", "-pix_fmt", "yuv420p", "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2", "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"],
        // MKV holds almost anything: just rewrap, instant (but not a camera's time code or sensor data)
        "mkv" => &["-map", "0:v?", "-map", "0:a?", "-c", "copy"],
        "webm" => &["-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0", "-row-mt", "1", "-deadline", "good", "-cpu-used", "4", "-c:a", "libopus", "-b:a", "128k"],
        "avi" => &["-c:v", "mpeg4", "-q:v", "3", "-c:a", "libmp3lame", "-q:a", "3"],
        "gif" => &["-vf", "fps=12,scale='min(480,iw)':-2:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse", "-loop", "0"],
        // audio (also "extract the audio" from a video)
        "mp3" => &["-vn", "-c:a", "libmp3lame", "-q:a", "2"],
        "m4a" => &["-vn", "-c:a", "aac", "-b:a", "192k"],
        "ogg" => &["-vn", "-c:a", "libvorbis", "-q:a", "5"],
        "opus" => &["-vn", "-c:a", "libopus", "-b:a", "128k"],
        "flac" => &["-vn", "-c:a", "flac"],
        "wav" => &["-vn", "-c:a", "pcm_s16le"],
        // still images FFmpeg decodes (avif/heic/jxl): first frame only
        "png" | "jpg" | "bmp" | "tiff" | "webp" | "ico" => &["-frames:v", "1", "-update", "1"],
        _ => &[],
    }
}

fn pandoc_convert(src: &Path, dst: &Path, to: &str) -> Result<(), String> {
    let bin = pandoc().ok_or("pandoc isn't installed")?;
    let mut c = Command::new(bin);
    c.arg(src).arg("-o").arg(dst).arg("--standalone");
    // .txt input is read as markdown by default (good); outputs need an explicit writer.
    let writer = match to { "txt" => "plain", "md" => "gfm", "html" => "html5", w => w };
    c.args(["-t", writer]);
    run(c, "pandoc")
}

/// Your own Office first (it knows its files best), else LibreOffice. "need:": neither is there.
pub fn by_office(src: &Path, dst: &Path, to: &str) -> Result<(), String> {
    let mut why = None;
    if crate::office::can(&ext_of(src), to) {
        match crate::office::convert(src, dst, to, &crate::filedo::stopped) {
            Err(e) if e != crate::filedo::STOPPED && soffice().is_some() => why = Some(e),
            r => return r,
        }
    }
    if soffice().is_none() {
        return Err("need:LibreOffice".into());
    }
    libreoffice_convert(src, dst, to).map_err(|e| why.unwrap_or(e))
}

fn libreoffice_convert(src: &Path, dst: &Path, to: &str) -> Result<(), String> {
    let bin = soffice().ok_or("LibreOffice isn't installed")?;
    // LibreOffice picks the output name itself (<stem>.<ext>) inside --outdir, so convert in a
    // private temp folder and then move the result to the non-clobbering destination.
    let tmp = temp("");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let mut c = Command::new(bin);
    // A separate profile lets this run even while the user has LibreOffice open.
    let profile = format!("-env:UserInstallation=file:///{}", tmp.join("profile").to_string_lossy().replace('\\', "/"));
    c.arg(profile);
    if ext_of(src) == "pdf" { c.arg("--infilter=writer_pdf_import"); } // (else it opens as a drawing)
    c.args(["--headless", "--norestore", "--convert-to", to, "--outdir"]).arg(&tmp).arg(src);
    let r = run(c, "LibreOffice").and_then(|_| {
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let made = tmp.join(format!("{stem}.{to}"));
        std::fs::rename(&made, dst)
            .or_else(|_| std::fs::copy(&made, dst).map(|_| ()))
            .map_err(|_| "LibreOffice didn't produce a file".to_string())
    });
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

/// Open Explorer with the file selected.
/// An Explorer window on the file's folder with the file selected. Through the shell itself, not
/// `explorer /select,<path>`: Explorer splits that argument at commas, so a file named
/// "Image Jun 10, 2026.png" opened the wrong folder (Documents).
pub fn reveal(path: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    let p = path.replace('/', "\\");
    let p = p.trim_end_matches('\\');
    let w: Vec<u16> = p.encode_utf16().chain(Some(0)).collect();
    let ok = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let pidl = ILCreateFromPathW(PCWSTR(w.as_ptr()));
        if pidl.is_null() {
            false
        } else {
            let r = SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
            ILFree(Some(pidl));
            r
        }
    };
    // a path the shell can't parse (gone already): at least open its folder, if that's still there
    ok || Path::new(p).parent().is_some_and(|d| d.is_dir() && Command::new("explorer.exe").arg(d).spawn().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("deskbud-convert-test-{name}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn images_round_trip_every_format() {
        let d = tmpdir("img");
        let src = d.join("pic.png");
        // half-transparent gradient, 300x200 (so ICO has to shrink it)
        image::RgbaImage::from_fn(300, 200, |x, y| image::Rgba([x as u8, y as u8, 128, if x < 150 { 255 } else { 0 }])).save(&src).unwrap();
        let s = src.to_str().unwrap();
        let t = targets(s);
        assert!(!t.formats.contains(&"png".to_string()), "shouldn't offer the same format");
        for f in ["jpg", "webp", "bmp", "gif", "tiff", "ico"] {
            assert!(t.formats.contains(&f.to_string()), "missing {f}");
            let out = convert(s, f).unwrap_or_else(|e| panic!("{f}: {e}"));
            let img = image::open(&out).unwrap_or_else(|e| panic!("{f} unreadable: {e}"));
            if f == "ico" { assert!(img.width() <= 256); } else { assert_eq!((img.width(), img.height()), (300, 200)); }
            if f == "jpg" {
                let px = img.to_rgb8().get_pixel(299, 0).0;
                assert_eq!(px, [255, 255, 255], "transparent areas should flatten to white");
            }
        }
        // jpg → png, and no clobbering
        let jpg = d.join("pic.jpg");
        let a = convert(jpg.to_str().unwrap(), "png").unwrap();
        assert!(a.ends_with("pic (1).png"), "{a}");
        assert!(convert(s, "exe").is_err());
    }

    /// A phone photo is stored lying on its side, with a note saying which way is up.
    #[test]
    fn phone_photos_stay_upright() {
        let d = tmpdir("exif");
        let src = d.join("photo.jpg");
        image::RgbImage::from_fn(60, 40, |x, _| if x < 30 { image::Rgb([250, 0, 0]) } else { image::Rgb([0, 0, 250]) }).save(&src).unwrap();
        let mut b = std::fs::read(&src).unwrap();
        // an Exif block with one entry: orientation 6 (turn 90 degrees clockwise)
        let exif = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        b.splice(2..2, exif.iter().copied());
        std::fs::write(&src, b).unwrap();
        for f in ["png", "webp", "gif", "ico"] {
            let out = image::open(convert(src.to_str().unwrap(), f).unwrap()).unwrap().to_rgb8();
            assert_eq!((out.width(), out.height()), (40, 60), "{f} is on its side");
            assert!(out.get_pixel(20, 5).0[0] > 200, "{f}: red should be on top");
        }
    }

    #[test]
    fn odd_files() {
        let d = tmpdir("odd é 会 & 100%, (1)");
        let pic = |n: &str| { let p = d.join(n); image::RgbImage::from_pixel(8, 8, image::Rgb([9, 9, 9])).save_with_format(&p, image::ImageFormat::Png).unwrap(); p.to_str().unwrap().to_string() };
        assert!(convert(&pic("wrong name.jpg"), "bmp").is_ok(), "a png called .jpg");
        assert!(convert(&pic("a.b.c 🦊.png"), "jpg").unwrap().ends_with("a.b.c 🦊.jpg"));
        for (n, b) in [("empty.png", &b""[..]), ("junk.png", b"not a picture"), ("cut.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")] {
            let p = d.join(n);
            std::fs::write(&p, b).unwrap();
            assert!(convert(p.to_str().unwrap(), "jpg").is_err(), "{n}");
            assert!(!p.with_extension("jpg").exists(), "{n} left a file behind");
        }
        assert!(convert(d.to_str().unwrap(), "jpg").is_err());
        assert!(convert(d.join("gone.png").to_str().unwrap(), "jpg").is_err());
    }

    #[test]
    fn phone_and_camera_video() {
        let Some(ff) = ffmpeg() else { return };
        let d = tmpdir("tmcd");
        let make = |n: &str, a: &[&str]| {
            let p = d.join(n);
            assert!(Command::new(&ff).creation_flags(CREATE_NO_WINDOW).args(["-hide_banner", "-loglevel", "error", "-y"]).args(a).arg(&p).status().unwrap().success());
            p.to_str().unwrap().to_string()
        };
        let v = ["-f", "lavfi", "-i", "testsrc=size=320x240:rate=25:duration=1"];
        // cameras add a time-code track, which MKV can't hold
        let cam = make("cam.mov", &[&v[..], &["-timecode", "01:00:00:00"]].concat());
        convert(&cam, "mkv").unwrap_or_else(|e| panic!("camera video: {e}"));
        let e = convert(&cam, "mp3").unwrap_err();
        assert!(e.contains("no sound"), "{e}");
        // several at once don't use each other's files
        let all: Vec<_> = (0..4).map(|i| make(&format!("p{i}.avif"), &["-f", "lavfi", "-i", &format!("color=c=0x{0}{0}{0}:size=64x64:duration=0.04", ["20", "60", "a0", "e0"][i]), "-frames:v", "1"])).collect();
        std::thread::scope(|s| {
            for (i, p) in all.iter().enumerate() {
                s.spawn(move || {
                    let out = image::open(convert(p, "png").unwrap()).unwrap().to_rgb8();
                    let got = out.get_pixel(30, 30).0[0] as i32;
                    assert!((got - [0x20, 0x60, 0xa0, 0xe0][i]).abs() < 12, "picture {i} came out as another one ({got})");
                });
            }
        });
    }

    #[test]
    fn ffmpeg_media() {
        let Some(ff) = ffmpeg() else { eprintln!("ffmpeg not installed, skipping"); return };
        let d = tmpdir("ff");
        let mp4 = d.join("clip.mov");
        let st = Command::new(&ff).creation_flags(CREATE_NO_WINDOW)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=321x241:rate=10:duration=1", "-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-shortest"])
            .arg(&mp4).status().unwrap();
        assert!(st.success());
        let s = mp4.to_str().unwrap();
        let t = targets(s);
        for f in ["mp4", "webm", "gif", "mkv", "mp3"] {
            assert!(t.formats.contains(&f.to_string()), "missing {f}");
            let out = convert(s, f).unwrap_or_else(|e| panic!("{f}: {e}"));
            assert!(std::fs::metadata(&out).unwrap().len() > 100, "{f} empty");
        }
        let mp3 = d.join("clip.mp3");
        for f in ["wav", "flac", "m4a", "ogg", "opus"] {
            convert(mp3.to_str().unwrap(), f).unwrap_or_else(|e| panic!("{f}: {e}"));
        }
        // gif → mp4
        convert(d.join("clip.gif").to_str().unwrap(), "mp4").unwrap();
    }
}
