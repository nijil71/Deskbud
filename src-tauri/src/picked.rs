// The files selected in the window you're in: File Explorer (its open tab) or the desktop. That's what
// "this" and "these" are when you talk about files.
use std::path::PathBuf;
use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetClassNameW};

fn class(h: isize) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(HWND(h as _), &mut b) } as usize;
    String::from_utf16_lossy(&b[..n])
}

/// None: you're in some other program. `front`: the window you're in, None with only the desktop there.
pub fn selected(front: Option<isize>) -> Option<Vec<PathBuf>> {
    let desk = ["Progman", "WorkerW"].contains(&class(crate::win::foreground_hwnd()).as_str());
    let top = if desk { None } else { front };
    if top.is_some_and(|h| class(h) != "CabinetWClass") { return None }
    // (its own thread: a fresh COM apartment, and a folder that hangs doesn't hang him)
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let v = unsafe {
            let ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let v = look(top).unwrap_or_default();
            if ok { CoUninitialize() }
            v
        };
        let _ = tx.send(v);
    });
    rx.recv_timeout(std::time::Duration::from_secs(3)).ok()
}

unsafe fn look(top: Option<isize>) -> Option<Vec<PathBuf>> {
    let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
    let browser = |d: &windows::Win32::System::Com::IDispatch| d.cast::<IServiceProvider>().ok()?.QueryService::<IShellBrowser>(&SID_STopLevelBrowser).ok();
    let b = match top {
        None => {
            let mut h = 0i32;
            browser(&sw.FindWindowSW(&VARIANT::from(0i32), &VARIANT::default(), SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH).ok()?)?
        }
        Some(top) => {
            // Windows 11 tabs: the open one is the first ShellTabWindowClass child
            let tab = FindWindowExW(Some(HWND(top as _)), None, windows::core::w!("ShellTabWindowClass"), None).map_or(0, |h| h.0 as isize);
            let mut all = Vec::new();
            for i in 0..sw.Count().ok()? {
                let Ok(d) = sw.Item(&VARIANT::from(i)) else { continue };
                if d.cast::<IWebBrowser2>().ok().and_then(|w| w.HWND().ok()).map(|h| h.0) != Some(top) { continue }
                let Some(b) = browser(&d) else { continue };
                all.push((b.GetWindow().map_or(0, |h| h.0 as isize), b));
            }
            // (with tabs, only the open one: never what's selected in one you don't see)
            let i = if tab == 0 { 0 } else { all.iter().position(|x| x.0 == tab)? };
            if all.is_empty() { return None }
            all.swap_remove(i).1
        }
    };
    let v = b.QueryActiveShellView().ok()?.cast::<IFolderView2>().ok()?;
    let Ok(items) = v.GetSelection(false) else { return Some(vec![]) }; // (none selected)
    let mut out = Vec::new();
    for i in 0..items.GetCount().ok()?.min(2000) {
        let Ok(p) = items.GetItemAt(i).and_then(|x| x.GetDisplayName(SIGDN_FILESYSPATH)) else { continue };
        out.extend(p.to_string().ok().map(PathBuf::from));
        CoTaskMemFree(Some(p.0 as _));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    /// Only how many are selected, on the desktop: nothing on screen changes.
    #[test]
    #[ignore]
    fn desktop_live() {
        let v = std::thread::spawn(|| unsafe {
            use super::*;
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            look(None)
        }).join().unwrap();
        println!("reached: {}, selected: {}", v.is_some(), v.map_or(0, |v| v.len()));
    }
}
