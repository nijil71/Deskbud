//! Headphone hearing safety: how loud, and for how long, sound has been going into headphones.
//! Ten times a second it reads Windows' own peak meter on the output device (no audio is captured
//! or recorded), the device's volume, and whether it is headphones or a headset. Speakers aren't
//! counted: their loudness depends on the room. The level is an estimate (a PC can't know a
//! headset's real sensitivity), so the advice errs on the cautious side. The counting (WHO's
//! weekly allowance) is in src/services/hearing.ts.
use std::sync::atomic::{AtomicBool, Ordering};
use crate::sync::Mutex;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor};
use windows::Win32::System::Com::StructuredStorage::PropVariantToUInt32;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};

/// EndpointFormFactor: Headphones = 3, Headset = 5 (Speakers 1, LineLevel 2, Handset 7, …).
const HEADPHONES: u32 = 3;
const HEADSET: u32 = 5;

/// Assumed loudness of a full-scale signal at full volume in typical headphones (dB SPL). Real ones
/// range from ~90 to ~110; Apple and the WHO guidance use similar defaults for unknown headphones.
pub const REF_DB: f32 = 100.0;
/// Music's average sits this far under its peaks (crest factor), so a peak reading overstates it.
const CREST_DB: f32 = 9.0;
/// Quieter than this isn't counted (hearing risk starts well above it).
const FLOOR_DB: f32 = 50.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub headphones: bool,
    pub muted: bool,
    /// the meter's peak, 0–1
    pub peak: f32,
    /// the device's volume setting in dB (0 = full, negative = quieter)
    pub vol_db: f32,
    pub scalar: f32,
}

struct Dev {
    meter: IAudioMeterInformation,
    vol: IAudioEndpointVolume,
    headphones: bool,
}

fn open() -> Option<Dev> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev: IMMDevice = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let ff = dev.OpenPropertyStore(STGM_READ).ok().and_then(|ps| ps.GetValue(&PKEY_AudioEndpoint_FormFactor).ok()).and_then(|v| PropVariantToUInt32(&v).ok());
        Some(Dev {
            meter: dev.Activate(CLSCTX_ALL, None).ok()?,
            vol: dev.Activate(CLSCTX_ALL, None).ok()?,
            headphones: matches!(ff, Some(HEADPHONES) | Some(HEADSET)),
        })
    }
}

fn read(d: &Dev) -> Option<Sample> {
    unsafe {
        Some(Sample {
            headphones: d.headphones,
            muted: d.vol.GetMute().ok()?.as_bool(),
            peak: d.meter.GetPeakValue().ok()?,
            vol_db: d.vol.GetMasterVolumeLevel().ok()?,
            scalar: d.vol.GetMasterVolumeLevelScalar().ok()?,
        })
    }
}

/// One reading of the default output device.
pub fn sample() -> Option<Sample> {
    read(&open()?)
}

/// Estimated sound level at the ear (dB SPL) from one reading, or None when it doesn't count
/// (speakers, muted, silence). Windows' endpoint meter reads the signal *before* the volume slider
/// (measured: a 0.05 tone read 0.0354, its −3 dB mono-to-stereo share, with the slider at −1.5 dB
/// making no difference), so the slider's dB are added here.
pub fn level(s: &Sample) -> Option<f32> {
    if !s.headphones || s.muted || s.peak <= 1e-4 {
        return None;
    }
    let db = REF_DB + 20.0 * s.peak.log10() + s.vol_db.min(0.0) - CREST_DB;
    (db >= FLOOR_DB).then_some(db)
}

#[derive(Default)]
struct Acc {
    /// sum of 10^(L/10) over the counted readings, and how many there were
    energy: f64,
    n: u32,
    /// every reading while headphones were the output (counted or not), to tell "quiet" from "off"
    all: u32,
}

static ACC: Mutex<Acc> = Mutex::new(Acc { energy: 0.0, n: 0, all: 0 });
static RUNNING: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);

/// Start or stop listening to the meter (a thread that wakes 10 times a second while on).
pub fn set(on: bool) {
    WANTED.store(on, Ordering::SeqCst);
    if !on || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let mut dev: Option<Dev> = None;
        let mut age = 0u32;
        while WANTED.load(Ordering::SeqCst) {
            // the default device can change (headphones plugged in): look again every 5 s
            if dev.is_none() || age >= 50 {
                dev = open();
                age = 0;
            }
            age += 1;
            match dev.as_ref().and_then(read) {
                Some(s) if s.headphones => {
                    let mut a = ACC.lock().unwrap();
                    a.all += 1;
                    if let Some(l) = level(&s) {
                        a.energy += 10f64.powf(l as f64 / 10.0);
                        a.n += 1;
                    }
                }
                Some(_) => {}
                None => dev = None,
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
}

#[derive(serde::Serialize, Debug)]
pub struct Taken {
    /// seconds of sound into headphones above the floor since the last call
    pub secs: f32,
    /// their average level (dB SPL, energy average), 0 when none
    pub leq: f32,
    /// seconds headphones were the output at all
    pub on_secs: f32,
}

/// What was heard since the last call (the caller adds it up).
pub fn take() -> Taken {
    let mut a = ACC.lock().unwrap();
    let t = Taken {
        secs: a.n as f32 / 10.0,
        leq: if a.n > 0 { (10.0 * (a.energy / a.n as f64).log10()) as f32 } else { 0.0 },
        on_secs: a.all as f32 / 10.0,
    };
    *a = Acc::default();
    t
}

/// Turn the output volume down by `by` (0–1 of the slider), for "Turn it down".
pub fn turn_down(by: f32) -> Result<f32, String> {
    let d = open().ok_or("No sound output found")?;
    unsafe {
        let now = d.vol.GetMasterVolumeLevelScalar().map_err(|e| e.to_string())?;
        let to = (now - by).clamp(0.05, 1.0);
        d.vol.SetMasterVolumeLevelScalar(to, std::ptr::null()).map_err(|e| e.to_string())?;
        Ok(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(peak: f32) -> Sample {
        Sample { headphones: true, muted: false, peak, vol_db: 0.0, scalar: 1.0 }
    }

    #[test]
    fn levels() {
        assert_eq!(level(&s(1.0)), Some(REF_DB - CREST_DB));
        let half = level(&s(0.5)).unwrap();
        assert!((half - (REF_DB - CREST_DB - 6.02)).abs() < 0.01);
        assert_eq!(level(&Sample { headphones: false, ..s(1.0) }), None, "speakers aren't counted");
        assert_eq!(level(&Sample { muted: true, ..s(1.0) }), None);
        assert_eq!(level(&s(0.0)), None);
        let quieter = level(&Sample { vol_db: -20.0, ..s(1.0) }).unwrap();
        assert!((quieter - (REF_DB - CREST_DB - 20.0)).abs() < 0.01, "the volume slider counts");
        assert_eq!(level(&s(0.0005)), None, "too quiet to matter");
    }

    /// Reads the real output device (cargo test -- --ignored hearing_probe --nocapture). Play
    /// something meanwhile to see the meter move.
    #[test]
    #[ignore]
    fn hearing_probe() {
        for _ in 0..20 {
            println!("{:?} -> {:?}", sample(), sample().as_ref().and_then(level));
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}
