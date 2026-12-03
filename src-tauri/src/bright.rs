//! Brightness for every screen, from one place. Windows' slider only reaches a laptop's own screen;
//! external monitors take it over DDC/CI (the monitor's own setting, the same one its buttons
//! change). A laptop screen is set through Windows itself (WMI), like Quick Settings does.
//! Monitors that switched DDC/CI off in their menu, and most TVs, can't be set: they're listed
//! as such. Ported in spirit from Twinkle Tray (MIT); no code copied.
use serde::Serialize;
use windows::core::{w, BSTR};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::Variant::{VariantClear, VariantToUInt32, VARIANT, VT_BSTR, VT_I4, VT_UI1};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE,
    RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

#[derive(Serialize, Clone, Debug)]
pub struct Screen {
    /// "builtin" or "ddc:<n>" (n: its place in Windows' monitor order, which is stable while nothing is plugged in or out)
    pub id: String,
    /// "Built-in screen", "Screen 2"…
    pub name: String,
    /// 0–100, or None when it can't be set from here
    pub level: Option<u32>,
    pub primary: bool,
}

// ------------------------------------------------------------------ external monitors (DDC/CI)

/// Each physical monitor with its handle (destroyed by the caller), its brightness range, and whether it's the main one.
struct Phys {
    pm: PHYSICAL_MONITOR,
    range: Option<(u32, u32, u32)>,
    primary: bool,
}

fn physical() -> Vec<Phys> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> windows::core::BOOL {
        let out = &mut *(out.0 as *mut Vec<(HMONITOR, bool)>);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let primary = GetMonitorInfoW(m, &mut mi).as_bool() && mi.dwFlags & MONITORINFOF_PRIMARY != 0;
        out.push((m, primary));
        true.into()
    }
    let mut mons: Vec<(HMONITOR, bool)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut mons as *mut _ as isize));
    }
    let mut out = Vec::new();
    for (m, primary) in mons {
        unsafe {
            let mut n = 0u32;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).is_err() || n == 0 {
                continue;
            }
            let mut arr = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(m, &mut arr).is_err() {
                continue;
            }
            for pm in arr {
                let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
                // a laptop's own panel answers "no": it's set through WMI instead
                let range = (GetMonitorBrightness(pm.hPhysicalMonitor, &mut lo, &mut cur, &mut hi) != 0 && hi > lo).then_some((lo, cur, hi));
                out.push(Phys { pm, range, primary });
            }
        }
    }
    out
}

fn release(list: Vec<Phys>) {
    let arr: Vec<PHYSICAL_MONITOR> = list.into_iter().map(|p| p.pm).collect();
    if !arr.is_empty() {
        unsafe {
            let _ = DestroyPhysicalMonitors(&arr);
        }
    }
}

fn to_pct(v: u32, lo: u32, hi: u32) -> u32 {
    ((v.clamp(lo, hi) - lo) * 100 + (hi - lo) / 2) / (hi - lo)
}
fn from_pct(p: u32, lo: u32, hi: u32) -> u32 {
    lo + (p.min(100) * (hi - lo) + 50) / 100
}

// ------------------------------------------------------------------ the laptop's own screen (WMI)

/// A VARIANT holding a 32-bit int (VT_I4) or a byte (VT_UI1).
fn var_i4(x: i32) -> VARIANT {
    let mut v = VARIANT::default();
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = x;
    }
    v
}
fn var_u1(x: u8) -> VARIANT {
    let mut v = VARIANT::default();
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_UI1;
        inner.Anonymous.bVal = x;
    }
    v
}

/// A property of a WMI object, as a number or a string.
fn get_u32(o: &IWbemClassObject, name: windows::core::PCWSTR) -> Option<u32> {
    let mut v = VARIANT::default();
    unsafe {
        o.Get(name, 0, &mut v, None, None).ok()?;
        let r = VariantToUInt32(&v).ok();
        let _ = VariantClear(&mut v);
        r
    }
}
fn get_bstr(o: &IWbemClassObject, name: windows::core::PCWSTR) -> Option<BSTR> {
    let mut v = VARIANT::default();
    unsafe {
        o.Get(name, 0, &mut v, None, None).ok()?;
        let inner = &*v.Anonymous.Anonymous;
        let r = (inner.vt == VT_BSTR).then(|| (*inner.Anonymous.bstrVal).clone());
        let _ = VariantClear(&mut v);
        r
    }
}

fn wmi() -> Option<IWbemServices> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // fine if this thread already has COM
        let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let svc = loc.ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None).ok()?;
        CoSetProxyBlanket(&svc, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).ok()?;
        Some(svc)
    }
}

fn query(svc: &IWbemServices, wql: &str) -> Vec<IWbemClassObject> {
    let mut out = Vec::new();
    unsafe {
        let Ok(en): Result<IEnumWbemClassObject, _> =
            svc.ExecQuery(&BSTR::from("WQL"), &BSTR::from(wql), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)
        else {
            return out;
        };
        loop {
            let mut row = [None];
            let mut n = 0u32;
            if en.Next(WBEM_INFINITE, &mut row, &mut n).is_err() || n == 0 {
                break;
            }
            if let Some(o) = row[0].take() {
                out.push(o);
            }
        }
    }
    out
}

fn builtin_level() -> Option<u32> {
    let svc = wmi()?;
    let o = query(&svc, "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE").into_iter().next()?;
    get_u32(&o, w!("CurrentBrightness"))
}

fn set_builtin(pct: u32) -> Result<(), String> {
    let svc = wmi().ok_or("Windows' brightness service isn't available")?;
    let e = |e: windows::core::Error| e.message().to_string();
    unsafe {
        let mut class = None;
        svc.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), Default::default(), None, Some(&mut class), None).map_err(e)?;
        let class = class.ok_or("no brightness control")?;
        let mut sig = None;
        class.GetMethod(w!("WmiSetBrightness"), 0, &mut sig, std::ptr::null_mut()).map_err(e)?;
        let args = sig.ok_or("no brightness control")?.SpawnInstance(0).map_err(e)?;
        args.Put(w!("Timeout"), 0, &var_i4(0), 0).map_err(e)?;
        args.Put(w!("Brightness"), 0, &var_u1(pct.min(100) as u8), 0).map_err(e)?;
        let mut done = false;
        for o in query(&svc, "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE") {
            let Some(path) = get_bstr(&o, w!("__PATH")) else { continue };
            svc.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), Default::default(), None, &args, None, None).map_err(e)?;
            done = true;
        }
        if done { Ok(()) } else { Err("This PC has no built-in screen to dim".into()) }
    }
}

// ------------------------------------------------------------------ both

/// Every screen whose brightness can be read, built-in first, then external monitors in Windows' order.
pub fn list() -> Vec<Screen> {
    let mut out = Vec::new();
    if let Some(level) = builtin_level() {
        out.push(Screen { id: "builtin".into(), name: "Built-in screen".into(), level: Some(level), primary: false });
    }
    let phys = physical();
    let externals = phys.iter().filter(|p| p.range.is_some()).count();
    let mut k = 0;
    for (i, p) in phys.iter().enumerate() {
        let Some((lo, cur, hi)) = p.range else {
            // no DDC/CI and not the laptop's panel (that one is already listed): say so
            if out.iter().any(|s| s.id == "builtin") && phys.len() - externals <= 1 {
                continue;
            }
            out.push(Screen { id: format!("ddc:{i}"), name: format!("Screen {}", out.len() + 1), level: None, primary: p.primary });
            continue;
        };
        k += 1;
        let name = if externals == 1 { "Monitor".to_string() } else { format!("Monitor {k}") };
        out.push(Screen { id: format!("ddc:{i}"), name, level: Some(to_pct(cur, lo, hi)), primary: p.primary });
    }
    release(phys);
    out
}

/// Set one screen ("builtin", "ddc:<n>") or all of them ("all") to `pct` percent.
pub fn set(id: &str, pct: u32) -> Result<(), String> {
    let mut errs = Vec::new();
    let mut any = false;
    if id == "builtin" || id == "all" {
        match set_builtin(pct) {
            Ok(()) => any = true,
            Err(e) if id == "builtin" => return Err(e),
            Err(_) => {}
        }
    }
    if id.starts_with("ddc:") || id == "all" {
        let want: Option<usize> = id.strip_prefix("ddc:").and_then(|n| n.parse().ok());
        let phys = physical();
        for (i, p) in phys.iter().enumerate() {
            if want.is_some_and(|w| w != i) {
                continue;
            }
            let Some((lo, _, hi)) = p.range else { continue };
            // monitors are slow to answer: one retry
            let ok = unsafe {
                SetMonitorBrightness(p.pm.hPhysicalMonitor, from_pct(pct, lo, hi)) != 0
                    || SetMonitorBrightness(p.pm.hPhysicalMonitor, from_pct(pct, lo, hi)) != 0
            };
            if ok { any = true } else { errs.push(format!("monitor {} didn't answer", i + 1)) }
        }
        release(phys);
    }
    if any {
        Ok(())
    } else {
        Err(errs.into_iter().next().unwrap_or_else(|| "No screen here can be dimmed from Deskbud".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_maps_to_the_monitors_range() {
        assert_eq!(to_pct(75, 0, 100), 75);
        assert_eq!(from_pct(75, 0, 100), 75);
        // some monitors count 0–50 or 10–200
        assert_eq!(to_pct(25, 0, 50), 50);
        assert_eq!(from_pct(50, 0, 50), 25);
        assert_eq!(from_pct(0, 10, 200), 10);
        assert_eq!(from_pct(100, 10, 200), 200);
        assert_eq!(from_pct(150, 10, 200), 200, "clamped");
        for p in 0..=100 {
            assert_eq!(to_pct(from_pct(p, 0, 255), 0, 255), p, "round trip {p}");
        }
    }

    /// The real screens on this PC (cargo test -- --ignored bright): read only, nothing changes.
    #[test]
    #[ignore]
    fn real_screens() {
        for s in list() {
            println!("{s:?}");
        }
    }

    /// Nudges each real screen down 5 % and puts it back (cargo test -- --ignored bright_set).
    #[test]
    #[ignore]
    fn real_bright_set_and_restore() {
        for s in list() {
            let Some(was) = s.level else { continue };
            let to = was.saturating_sub(5).max(1);
            set(&s.id, to).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(600));
            let now = list().into_iter().find(|x| x.id == s.id).and_then(|x| x.level);
            set(&s.id, was).unwrap();
            println!("{}: {was} -> {now:?} -> back to {was}", s.name);
            assert!(now.is_some_and(|n| n.abs_diff(to) <= 1), "{} read {now:?} after setting {to}", s.name);
        }
    }
}
