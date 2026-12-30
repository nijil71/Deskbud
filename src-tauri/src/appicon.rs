//! The Launcher's pictures: an app's, file's or folder's own icon, as Windows shows it. Only looks things
//! up: nothing is opened or run. What has no picture is left out, and the page draws a plain sign instead.
use std::collections::HashMap;
use windows::core::PCWSTR;

/// px: sharp at 24 px on a 200 % screen
const SIZE: i32 = 48;
/// more than fits on the page at once
const MOST: usize = 24;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// What opens it → its icon (PNG, base64).
pub fn of(targets: Vec<String>) -> HashMap<String, String> {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    targets.into_iter().take(MOST).filter_map(|t| Some((t.clone(), one(&t)?))).collect()
}

fn one(target: &str) -> Option<String> {
    let (w, h, bgra) = picture(&place(target)?)?;
    let png = png(w, h, bgra)?;
    Some(crate::calendar::b64(&png))
}

/// The name Windows' shell knows a target by, for what can be typed in Win+R: a path, "notepad.exe",
/// "shell:Downloads", "ms-settings:". None for a site, a network path (it could take minutes to answer)
/// and anything not found.
fn place(target: &str) -> Option<String> {
    let t = target.trim().trim_matches('"');
    if t.is_empty() || t.starts_with(r"\\") || t.chars().any(char::is_control) {
        return None;
    }
    let b = t.as_bytes();
    if b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return Some(t.replace('/', "\\"));
    }
    if let Some((kind, _)) = t.split_once(':') {
        return match kind.to_ascii_lowercase().as_str() {
            "http" | "https" | "file" => None,
            "shell" => Some(t.to_string()),
            // a link to an app ("msteams:"): the app it belongs to
            k => app_of(k).map(|id| format!(r"shell:AppsFolder\{id}")),
        };
    }
    on_path(t).or_else(|| app_path(t))
}

/// The app that opens this kind of link.
fn app_of(scheme: &str) -> Option<String> {
    use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NONE, ASSOCSTR_APPID};
    let s = wide(scheme);
    let mut buf = [0u16; 512];
    let mut n = buf.len() as u32;
    let r = unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_APPID, PCWSTR(s.as_ptr()), PCWSTR::null(), Some(windows::core::PWSTR(buf.as_mut_ptr())), &mut n) };
    let id = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]);
    (r.is_ok() && !id.is_empty()).then_some(id)
}

/// "notepad.exe", "calc" → its full path, where Windows looks for programs.
fn on_path(name: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::SearchPathW;
    let (n, ext) = (wide(name), wide(".exe"));
    let mut buf = [0u16; 1024];
    let len = unsafe { SearchPathW(PCWSTR::null(), PCWSTR(n.as_ptr()), PCWSTR(ext.as_ptr()), Some(&mut buf), None) } as usize;
    (len > 0 && len < buf.len()).then(|| String::from_utf16_lossy(&buf[..len]))
}

/// "winword.exe": programs that only leave their address in the registry.
fn app_path(name: &str) -> Option<String> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    if name.contains(['\\', '/']) {
        return None;
    }
    let exe = if name.to_lowercase().ends_with(".exe") { name.to_string() } else { format!("{name}.exe") };
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
        let k = winreg::RegKey::predef(root).open_subkey(format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}")).ok()?;
        let p: String = k.get_value("").ok()?;
        let p = p.trim_matches('"').to_string();
        (!p.is_empty() && !p.starts_with(r"\\")).then_some(p)
    })
}

/// The icon as BGRA rows, top to bottom (colours already multiplied by how solid they are).
fn picture(name: &str) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Foundation::SIZE as Px;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY};
    let n = wide(name);
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(n.as_ptr()), None).ok()?;
        let bmp = item.GetImage(Px { cx: SIZE, cy: SIZE }, SIIGBF_ICONONLY).ok()?;
        let mut about = BITMAP::default();
        let known = GetObjectW(bmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut about as *mut _ as *mut _)) > 0;
        let (w, h) = (about.bmWidth, about.bmHeight.abs());
        let mut out = None;
        if known && (1..=256).contains(&w) && (1..=256).contains(&h) {
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            let mut buf = vec![0u8; (w * h * 4) as usize];
            let dc = GetDC(None);
            if GetDIBits(dc, bmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS) == h {
                out = Some((w as u32, h as u32, buf));
            }
            ReleaseDC(None, dc);
        }
        let _ = DeleteObject(bmp.into());
        out
    }
}

fn png(w: u32, h: u32, mut px: Vec<u8>) -> Option<Vec<u8>> {
    let see_through = px.chunks_exact(4).any(|p| p[3] > 0);
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        let a = p[3] as u32;
        if !see_through {
            p[3] = 255; // an old icon that never says how solid it is
        } else if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = (*c as u32 * 255 / a).min(255) as u8;
            }
        }
    }
    let img = image::RgbaImage::from_raw(w, h, px)?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_windows_always_has() {
        let all = ["explorer.exe", "taskmgr.exe", "shell:Downloads", "ms-settings:", r"C:\Windows"];
        let got = of(all.iter().map(|s| s.to_string()).collect());
        for t in ["explorer.exe", r"C:\Windows"] {
            assert!(got.get(t).is_some_and(|p| p.starts_with("iVBOR")), "no picture for {t}");
        }
        println!("pictures for: {:?}", got.keys().collect::<Vec<_>>());
    }

    #[test]
    fn left_alone() {
        for t in ["", "https://example.com", r"\\server\share\app.exe", "file:///C:/x", "no-such-program-here.exe", "nosuchscheme:", "a\nb"] {
            assert_eq!(place(t), None, "{t}");
        }
        assert!(of(vec![r"C:\no\such\file.exe".into(), "shell:NoSuchFolder".into()]).is_empty());
    }

    #[test]
    fn colours_come_back() {
        // half-solid red, stored multiplied: 128 → 255
        let p = png(1, 1, vec![0, 0, 128, 128]).unwrap();
        assert_eq!(image::load_from_memory(&p).unwrap().to_rgba8().get_pixel(0, 0).0, [255, 0, 0, 128]);
    }
}
