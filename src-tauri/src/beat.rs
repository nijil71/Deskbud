//! Dancing to your music. While a song plays (Spotify, Apple Music, YouTube… whatever is playing
//! through your speakers), this listens to the PC's sound output (WASAPI loopback: what's already
//! going to your speakers, no microphone) and finds the beat, so the buddy's dance lands on it.
//! Audio is analysed in memory a few milliseconds at a time and thrown away: never recorded,
//! stored or sent anywhere.
//!
//! Why not ask the music app? Spotify closed its tempo API to new apps (Nov 2024) and Apple Music
//! has none on Windows, and a tempo alone can't say *when* the beat falls anyway.
//!
//! The tracker is the classic recipe (Scheirer 1998, Ellis 2007, as in librosa), made causal:
//!   1. onset strength: spectral flux of a log-compressed spectrum (1024-point FFT, ~94 frames/s),
//!      with extra weight on the low end where kick and snare live;
//!   2. tempo: autocorrelation of the last 6 s of onset strength, weighted by a log-Gaussian
//!      prior around 120 BPM (how people tap along) so half / double tempo rarely wins;
//!   3. phase: a comb over the recent onsets finds where the beats fall, smoothed by a
//!      phase-locked loop so the beat grid glides instead of jumping.
//!
//! Plus a few descriptors that pick the dance (see src/buddy/dance.ts): loudness relative to the
//! song's own loud parts, how much is bass, how bright it sounds, how busy the rhythm is, and
//! "drops" (a sudden jump in loudness).
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const N: usize = 1024; // FFT size
const HOP: usize = 512; // ~10.7 ms at 48 kHz
const MIN_BPM: f32 = 60.0;
const MAX_BPM: f32 = 200.0;
const HISTORY_S: f32 = 8.0;
const TEMPO_WINDOW_S: f32 = 6.0;

/// What the buddy needs to dance: sent about 10 times a second while music plays.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Groove {
    /// a steady beat right now (false for podcasts, silence, free-time intros)
    pub active: bool,
    pub bpm: f32,
    /// how clear the beat is, 0..1 (normalised autocorrelation at the beat period)
    pub conf: f32,
    /// milliseconds until the next beat, from the newest audio
    pub next_ms: f32,
    pub period_ms: f32,
    /// 0..1, relative to this song's own loud parts (so the volume knob doesn't matter)
    pub loud: f32,
    /// 0..1 share of the energy below 150 Hz
    pub bass: f32,
    /// 0..1 spectral centroid (0 dull … 1 very bright: cymbals, distorted guitars)
    pub bright: f32,
    /// onsets per second (how busy the rhythm is)
    pub busy: f32,
    /// it just got much louder: a drop or a big chorus
    pub drop: bool,
    pub silent: bool,
}

// ---------------------------------------------------------------- FFT (radix-2, in place)

struct Fft {
    cos: Vec<f32>,
    sin: Vec<f32>,
    rev: Vec<usize>,
}

impl Fft {
    fn new(n: usize) -> Self {
        let bits = n.trailing_zeros();
        let rev = (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        let cos = (0..n / 2).map(|i| (-2.0 * std::f32::consts::PI * i as f32 / n as f32).cos()).collect();
        let sin = (0..n / 2).map(|i| (-2.0 * std::f32::consts::PI * i as f32 / n as f32).sin()).collect();
        Fft { cos, sin, rev }
    }

    fn run(&self, re: &mut [f32], im: &mut [f32]) {
        let n = re.len();
        for i in 0..n {
            let j = self.rev[i];
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (wr, wi) = (self.cos[k * step], self.sin[k * step]);
                    let (a, b) = (start + k, start + k + len / 2);
                    let (xr, xi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                    re[b] = re[a] - xr;
                    im[b] = im[a] - xi;
                    re[a] += xr;
                    im[a] += xi;
                }
            }
            len <<= 1;
        }
    }
}

// ---------------------------------------------------------------- the tracker (pure, testable)

pub struct Tracker {
    sr: f32,
    fr: f32, // onset frames per second
    fft: Fft,
    win: Vec<f32>,
    pending: Vec<f32>,
    prev: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    onset: VecDeque<f32>,
    frame: u64, // frames analysed so far; the newest onset value is frame - 1
    // descriptors
    rms_fast: f32,
    rms_slow: f32,
    pauses: VecDeque<bool>, // per frame, last 4 s: a near-silent gap (speech is full of them, music isn't)
    peak: f32,
    bass: f32,
    bright: f32,
    peaks: VecDeque<u64>,
    rms_hist: VecDeque<f32>, // short-term level every ~0.1 s, last 3 s (for drops)
    drop_until: u64,
    // tempo & phase
    period: f32, // in frames; 0 = no tempo yet
    cand: f32,
    cand_n: u32,
    conf: f32,
    beat_at: f64, // frame index of a beat (in onset-frame time)
    off_grid: u32, // phase measurements in a row that disagree with the running grid
    agree: VecDeque<bool>, // recent tempo estimates: did each agree with the running tempo?
    since_eval: u32,
}

/// How people tap along: log-Gaussian around 120 BPM, about an octave wide.
fn prior(bpm: f32) -> f32 {
    let o = (bpm / 120.0).log2() / 0.9;
    (-0.5 * o * o).exp()
}

impl Tracker {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate as f32;
        let win = (0..N).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()).collect();
        let fr = sr / HOP as f32;
        Tracker {
            sr,
            fr,
            fft: Fft::new(N),
            win,
            pending: Vec::with_capacity(N * 4),
            prev: vec![0.0; N / 2],
            re: vec![0.0; N],
            im: vec![0.0; N],
            onset: VecDeque::with_capacity((HISTORY_S * fr) as usize + 8),
            frame: 0,
            rms_fast: 0.0,
            rms_slow: 0.0,
            pauses: VecDeque::new(),
            peak: 1e-3,
            bass: 0.0,
            bright: 0.0,
            peaks: VecDeque::new(),
            rms_hist: VecDeque::new(),
            drop_until: 0,
            period: 0.0,
            cand: 0.0,
            cand_n: 0,
            conf: 0.0,
            beat_at: 0.0,
            off_grid: 0,
            agree: VecDeque::new(),
            since_eval: 0,
        }
    }

    /// Feed mono samples (any amount).
    pub fn push(&mut self, samples: &[f32]) {
        self.pending.extend_from_slice(samples);
        let mut used = 0;
        while self.pending.len() - used >= N {
            let mut frame = [0.0f32; N];
            frame.copy_from_slice(&self.pending[used..used + N]);
            self.analyse(&frame);
            used += HOP;
        }
        self.pending.drain(..used);
    }

    /// The music stopped for a while (pause, next song): keep the tempo as a hint, drop the rest.
    pub fn gap(&mut self) {
        self.pending.clear();
        self.onset.clear();
        self.prev.iter_mut().for_each(|v| *v = 0.0);
        self.peaks.clear();
        self.rms_hist.clear();
        self.pauses.clear();
        self.conf = 0.0;
        self.cand_n = 0;
        self.agree.clear();
    }

    fn analyse(&mut self, x: &[f32; N]) {
        let a_fast = 1.0 - (-1.0 / (self.fr * 0.3)).exp();
        let a_slow = 1.0 - (-1.0 / (self.fr * 2.0)).exp();
        let rms = (x.iter().map(|v| v * v).sum::<f32>() / N as f32).sqrt();
        self.rms_fast += a_fast * (rms - self.rms_fast);
        self.rms_slow += a_slow * (rms - self.rms_slow);
        self.pauses.push_back(rms < 0.1 * self.rms_slow);
        if self.pauses.len() > (self.fr * 4.0) as usize {
            self.pauses.pop_front();
        }
        // the song's loud parts fade from memory over ~20 s, so a quiet song still counts as "loud" at its peaks
        self.peak = (self.peak * (-1.0 / (self.fr * 20.0)).exp()).max(self.rms_fast).max(1e-3);

        for i in 0..N {
            self.re[i] = x[i] * self.win[i];
            self.im[i] = 0.0;
        }
        self.fft.run(&mut self.re, &mut self.im);
        let bin_hz = self.sr / N as f32;
        let (mut flux, mut e_bass, mut e_tot, mut c_num, mut c_den) = (0.0f32, 0.0f32, 1e-12f32, 0.0f32, 1e-12f32);
        for k in 1..N / 2 {
            let m = (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt() / (N as f32 / 4.0);
            let lm = (1.0 + 100.0 * m).ln();
            let f = k as f32 * bin_hz;
            let d = lm - self.prev[k];
            if d > 0.0 && f < 11_000.0 {
                // kick and snare carry the beat; hats double it
                flux += d * if f < 250.0 { 3.0 } else { 1.0 };
            }
            self.prev[k] = lm;
            let e = m * m;
            e_tot += e;
            if f < 150.0 {
                e_bass += e;
            }
            c_num += f * m;
            c_den += m;
        }
        let silent = self.rms_fast < 3e-4;
        if !silent {
            self.bass += a_slow * (e_bass / e_tot - self.bass);
            // centroid 200 Hz … 8 kHz mapped onto 0..1 (log scale)
            let c = ((c_num / c_den).max(1.0) / 200.0).log2() / (8000.0f32 / 200.0).log2();
            self.bright += a_slow * (c.clamp(0.0, 1.0) - self.bright);
        }

        // onsets for "busy": local peaks well above the recent average
        let recent = self.onset.iter().rev().take((self.fr * 0.5) as usize);
        let (sum, cnt) = recent.fold((0.0, 0), |(s, n), v| (s + v, n + 1));
        let avg = if cnt > 0 { sum / cnt as f32 } else { 0.0 };
        let last = self.onset.back().copied().unwrap_or(0.0);
        if !silent && flux > avg * 1.5 + 0.5 && flux > last && self.peaks.back().is_none_or(|&p| self.frame - p > (self.fr * 0.06) as u64) {
            self.peaks.push_back(self.frame);
        }
        while self.peaks.front().is_some_and(|&p| self.frame - p > (self.fr * 2.0) as u64) {
            self.peaks.pop_front();
        }

        self.onset.push_back(if silent { 0.0 } else { flux });
        if self.onset.len() > (HISTORY_S * self.fr) as usize {
            self.onset.pop_front();
        }
        self.frame += 1;

        // drops: at least 8 dB louder than a moment ago (not counting a start from silence)
        if self.frame % ((self.fr * 0.1) as u64).max(1) == 0 {
            let before = self.rms_hist.iter().take(self.rms_hist.len().saturating_sub(5)).fold(f32::MAX, |a, &b| a.min(b));
            if self.rms_hist.len() >= 15 && before > 3e-4 && self.rms_fast > before * 2.5 && self.loud() > 0.7 {
                self.drop_until = self.frame + self.fr as u64; // flag it for a second
            }
            self.rms_hist.push_back(self.rms_fast);
            if self.rms_hist.len() > 30 {
                self.rms_hist.pop_front();
            }
        }

        self.since_eval += 1;
        if self.since_eval as f32 >= self.fr * 0.25 {
            self.since_eval = 0;
            self.estimate();
        }
    }

    /// Most recent tempo estimates agree (the last few seconds kept one tempo).
    fn steady(&self) -> bool {
        self.agree.len() >= 8 && self.agree.iter().filter(|&&a| a).count() * 4 >= self.agree.len() * 3
    }

    /// Share of the last 4 s that were near-silent gaps: talking pauses between words all the
    /// time, music (even sparse music) keeps sounding.
    fn pause_ratio(&self) -> f32 {
        self.pauses.iter().filter(|&&p| p).count() as f32 / self.pauses.len().max(1) as f32
    }

    fn loud(&self) -> f32 {
        (self.rms_fast / self.peak).clamp(0.0, 1.0)
    }

    /// The last `secs` of onset strength, mean removed and floored at 0 (just the onsets).
    fn envelope(&self, secs: f32) -> Vec<f32> {
        let n = ((secs * self.fr) as usize).min(self.onset.len());
        let o: Vec<f32> = self.onset.iter().skip(self.onset.len() - n).copied().collect();
        let mean = o.iter().sum::<f32>() / n.max(1) as f32;
        o.into_iter().map(|v| (v - mean).max(0.0)).collect()
    }

    fn estimate(&mut self) {
        let v = self.envelope(TEMPO_WINDOW_S);
        if (v.len() as f32) < self.fr * 3.0 {
            return;
        }
        let len = v.len();
        // autocovariance (mean removed again): plain autocorrelation of a non-negative signal is
        // high at every lag, which made steady noise look "regular"
        let m = v.iter().sum::<f32>() / len as f32;
        let c: Vec<f32> = v.iter().map(|x| x - m).collect();
        let r = |lag: usize| -> f32 {
            if lag >= len {
                return 0.0;
            }
            let mut s = 0.0;
            for i in lag..len {
                s += c[i] * c[i - lag];
            }
            s / (len - lag) as f32
        };
        let r0 = r(0);
        if r0 <= 1e-9 {
            self.conf = 0.0;
            return;
        }
        let lmin = (60.0 * self.fr / MAX_BPM).floor() as usize;
        let lmax = (60.0 * self.fr / MIN_BPM).ceil() as usize;
        let mut scores = vec![0.0f32; lmax + 2];
        let mut best = (0usize, 0.0f32);
        for (lag, slot) in scores.iter_mut().enumerate().take(lmax + 2).skip(lmin.saturating_sub(1)) {
            let bpm = 60.0 * self.fr / lag as f32;
            // the beat also repeats every two beats and every bar (four); a period that's really a
            // dotted or triplet figure (3/4 or 4/3 of the beat) doesn't line up with the bar
            let s = prior(bpm) * (r(lag) + 0.5 * r(2 * lag) + 0.25 * r(4 * lag));
            *slot = s;
            if lag >= lmin && lag <= lmax && s > best.1 {
                best = (lag, s);
            }
        }
        let (l, _) = best;
        if l == 0 {
            return;
        }
        // parabolic interpolation for a sub-frame period
        let (sa, sb, sc) = (scores[l - 1], scores[l], scores[l + 1]);
        let den = sa - 2.0 * sb + sc;
        let lag = l as f32 + if den.abs() > 1e-12 { (0.5 * (sa - sc) / den).clamp(-0.5, 0.5) } else { 0.0 };
        let conf = (r(l) / r0).clamp(0.0, 1.0);
        self.conf += 0.4 * (conf - self.conf);
        self.track_tempo(lag);
        if self.period > 0.0 {
            self.track_phase(&v);
        }
    }

    /// Keep the tempo steady: small changes glide, a different tempo has to persist before it wins.
    fn track_tempo(&mut self, lag: f32) {
        // music keeps its tempo; speech and noise wander from one estimate to the next
        if self.period > 0.0 {
            let r = lag / self.period;
            let near = |x: f32, t: f32| (x / t - 1.0).abs() < 0.05;
            self.agree.push_back(near(r, 1.0) || near(r, 2.0) || near(r, 0.5));
            if self.agree.len() > 16 {
                self.agree.pop_front();
            }
        }
        if self.period <= 0.0 {
            if self.cand > 0.0 && (lag / self.cand - 1.0).abs() < 0.04 {
                self.cand_n += 1;
            } else {
                self.cand = lag;
                self.cand_n = 1;
            }
            if self.cand_n >= 2 {
                self.period = lag;
            }
            return;
        }
        let ratio = lag / self.period;
        if (ratio - 1.0).abs() < 0.04 {
            self.period += 0.2 * (lag - self.period);
            self.cand_n = 0;
            return;
        }
        // a new tempo: half / double needs much more convincing than a genuinely new song
        let octave = (ratio - 2.0).abs() < 0.08 || (ratio - 0.5).abs() < 0.04;
        if self.cand > 0.0 && (lag / self.cand - 1.0).abs() < 0.04 {
            self.cand_n += 1;
        } else {
            self.cand = lag;
            self.cand_n = 1;
        }
        if self.cand_n >= if octave { 16 } else { 6 } {
            self.period = lag;
            self.cand_n = 0;
        }
    }

    /// Where do the beats fall? Comb over the recent onsets, then nudge the running beat grid.
    fn track_phase(&mut self, v: &[f32]) {
        let p = self.period;
        let len = v.len();
        let at = |pos: f32| -> f32 {
            if pos < 0.0 {
                return 0.0;
            }
            let i = pos as usize;
            if i + 1 >= len {
                return v[len - 1];
            }
            let f = pos - i as f32;
            v[i] * (1.0 - f) + v[i + 1] * f
        };
        let k_max = ((4.0 * self.fr) / p).max(2.0) as usize;
        let mut best = (0.0f32, -1.0f32);
        let mut phi = 0.0f32;
        while phi < p {
            let mut s = 0.0;
            let mut w = 1.0;
            for k in 0..=k_max {
                let pos = (len - 1) as f32 - phi - k as f32 * p;
                // a little either side: onsets smear across neighbouring frames
                s += w * (at(pos) + 0.5 * at(pos - 1.0) + 0.5 * at(pos + 1.0));
                w *= 0.85;
            }
            if s > best.1 {
                best = (phi, s);
            }
            phi += 0.25;
        }
        let measured = (self.frame - 1) as f64 - best.0 as f64;
        if self.beat_at <= 0.0 {
            self.beat_at = measured;
            return;
        }
        let pd = p as f64;
        let n = ((measured - self.beat_at) / pd).round();
        let predicted = self.beat_at + n * pd;
        let err = measured - predicted;
        if err.abs() < pd * 0.2 {
            // close: glide towards it, so the grid never jumps
            self.beat_at = predicted + 0.3 * err;
            self.off_grid = 0;
        } else {
            // far off: either a competing grid (kick vs snare at half-time, which would average to
            // the worst place, halfway between) or the song really moved. Only a persistent
            // disagreement moves the grid, and then in one go.
            self.off_grid += 1;
            if self.off_grid >= 6 {
                self.beat_at = measured;
                self.off_grid = 0;
            }
        }
    }

    pub fn groove(&self) -> Groove {
        let silent = self.rms_fast < 3e-4;
        let hop_ms = HOP as f32 / self.sr * 1000.0;
        let (bpm, period_ms, next_ms) = if self.period > 0.0 {
            let now = (self.frame.max(1) - 1) as f64;
            let p = self.period as f64;
            let since = (now - self.beat_at).rem_euclid(p);
            // the flux peaks about half a hop after the sound: aim a little earlier
            let next = (p - since) as f32 * hop_ms - hop_ms * 0.5;
            (60.0 * self.fr / self.period, self.period * hop_ms, next.rem_euclid(self.period * hop_ms))
        } else {
            (0.0, 0.0, 0.0)
        };
        Groove {
            // a clear periodicity, made of actual hits (steady noise can wiggle into a weak "period")
            active: !silent && self.period > 0.0 && self.conf >= 0.12 && self.peaks.len() >= 2 && self.steady() && self.pause_ratio() < 0.25,
            bpm,
            conf: self.conf,
            next_ms,
            period_ms,
            loud: self.loud(),
            bass: self.bass.clamp(0.0, 1.0),
            bright: self.bright,
            busy: self.peaks.len() as f32 / 2.0,
            drop: self.frame < self.drop_until,
            silent,
        }
    }
}

// ---------------------------------------------------------------- listening (WASAPI loopback)

static RUNNING: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Start or stop listening. Starting twice is harmless; stopping ends the thread within ~20 ms.
pub fn listen(app: &AppHandle, on: bool) {
    if !on {
        GENERATION.fetch_add(1, Ordering::SeqCst);
        return;
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let gen = GENERATION.load(Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        // device changes (headphones plugged in, Bluetooth) end a session; open the new default
        while GENERATION.load(Ordering::SeqCst) == gen {
            if let Err(e) = capture(&app, gen) {
                eprintln!("beat: {e}");
                std::thread::sleep(Duration::from_secs(2));
            }
        }
        let _ = app.emit_to("main", "groove", Groove { silent: true, ..Default::default() });
        RUNNING.store(false, Ordering::SeqCst);
    });
}

/// Quitting: stop listening.
pub fn listen_stop() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// One listening session on the current default output. Returns when told to stop (Ok) or when
/// the device goes away (Err, and the caller opens the new default).
fn capture(app: &AppHandle, gen: u64) -> Result<(), String> {
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};
    let e = |e: windows::core::Error| e.message().to_string();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(e)?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|_| "no speakers".to_string())?;
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).map_err(e)?;
        let fmt = client.GetMixFormat().map_err(e)?;
        let w = std::ptr::read_unaligned(fmt);
        let (channels, rate, bits) = ({ w.nChannels } as usize, { w.nSamplesPerSec }, { w.wBitsPerSample });
        let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, fmt, None);
        CoTaskMemFree(Some(fmt as *const _));
        init.map_err(e)?;
        let cap: IAudioCaptureClient = client.GetService().map_err(e)?;
        client.Start().map_err(e)?;

        let mut tracker = Tracker::new(rate);
        let mut mono: Vec<f32> = Vec::with_capacity(4096);
        let mut last_audio = Instant::now();
        let mut last_emit = Instant::now();
        let mut gap = false;
        let result = loop {
            if GENERATION.load(Ordering::SeqCst) != gen {
                break Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
            loop {
                let n = match cap.GetNextPacketSize() {
                    Ok(n) => n,
                    Err(err) => return Err(e(err)), // device invalidated
                };
                if n == 0 {
                    break;
                }
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                if let Err(err) = cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None) {
                    return Err(e(err));
                }
                mono.clear();
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                for f in 0..frames as usize {
                    let mut s = 0.0f32;
                    if !silent {
                        for c in 0..channels {
                            let i = f * channels + c;
                            s += match bits {
                                32 => *(data as *const f32).add(i), // the shared-mode mix format is float
                                16 => *(data as *const i16).add(i) as f32 / 32768.0,
                                24 => {
                                    let b = data.add(i * 3);
                                    (((*b.add(2) as i32) << 24 | (*b.add(1) as i32) << 16 | (*b as i32) << 8) >> 8) as f32 / 8_388_608.0
                                }
                                _ => 0.0,
                            };
                        }
                    }
                    mono.push(s / channels.max(1) as f32);
                }
                let _ = cap.ReleaseBuffer(frames);
                if gap {
                    tracker.gap();
                    gap = false;
                }
                tracker.push(&mono);
                last_audio = Instant::now();
            }
            // nothing playing sends no packets at all: after a moment, call it a gap
            if last_audio.elapsed() > Duration::from_millis(400) {
                gap = true;
            }
            if last_emit.elapsed() >= Duration::from_millis(100) {
                last_emit = Instant::now();
                let mut g = tracker.groove();
                if gap {
                    g.active = false;
                    g.silent = true;
                }
                let _ = app.emit_to("main", "groove", g);
            }
        };
        let _ = client.Stop();
        result
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Tiny deterministic noise (no rand crate).
    pub struct Lcg(u64);
    impl Lcg {
        pub fn new(seed: u64) -> Self {
            Lcg(seed)
        }
        pub fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f32 / (1u64 << 31) as f32) * 2.0 - 1.0
        }
    }

    #[derive(Clone, Copy)]
    pub struct Song {
        pub bpm: f32,
        pub kick: bool,     // four-on-the-floor kick
        pub backbeat: bool, // kick on 1 & 3, snare on 2 & 4 (rock / pop / hip-hop)
        pub hats: u32,      // hi-hats per beat (0, 2 = eighths, 4 = sixteenths)
        pub swing: f32,     // 0 straight … 0.33 triplet swing (offbeat eighths pushed late)
        pub bass: bool,
        pub pad: bool,      // sustained chords (no rhythm of their own)
        pub noise: f32,
        pub distortion: bool,
    }
    pub const POP: Song = Song { bpm: 120.0, kick: false, backbeat: true, hats: 2, swing: 0.0, bass: true, pad: true, noise: 0.01, distortion: false };

    /// A crude but honest band: kick, snare, hats, bass and chords, at a known tempo and phase.
    /// Beat 0 falls at `offset` seconds.
    pub fn render(song: Song, secs: f32, sr: u32, offset: f32, seed: u64) -> Vec<f32> {
        let mut rng = Lcg::new(seed);
        let n = (secs * sr as f32) as usize;
        let mut out = vec![0.0f32; n];
        let spb = 60.0 / song.bpm;
        let srf = sr as f32;
        let hit = |t0: f32, dur: f32, out: &mut Vec<f32>, f: &mut dyn FnMut(f32) -> f32| {
            let s0 = (t0 * srf) as isize;
            for i in 0..(dur * srf) as isize {
                let j = s0 + i;
                if j >= 0 && (j as usize) < out.len() {
                    out[j as usize] += f(i as f32 / srf);
                }
            }
        };
        let beats = ((secs - offset) / spb) as i32 + 1;
        for b in 0..beats {
            let t = offset + b as f32 * spb;
            let four = b.rem_euclid(4);
            if song.kick || (song.backbeat && (four == 0 || four == 2)) {
                hit(t, 0.18, &mut out, &mut |x| (2.0 * std::f32::consts::PI * (50.0 + 90.0 * (-x * 30.0).exp()) * x).sin() * (-x * 18.0).exp() * 0.9);
            }
            if song.backbeat && (four == 1 || four == 3) {
                let mut r = Lcg::new(seed ^ b as u64);
                hit(t, 0.15, &mut out, &mut |x| (r.next() * 0.6 + (2.0 * std::f32::consts::PI * 190.0 * x).sin() * 0.4) * (-x * 22.0).exp() * 0.6);
            }
            for h in 0..song.hats {
                let mut frac = h as f32 / song.hats as f32;
                if song.hats == 2 && h == 1 {
                    frac += song.swing * 0.5;
                }
                let mut r = Lcg::new(seed ^ (b as u64 * 31 + h as u64));
                let mut last = 0.0f32;
                hit(t + frac * spb, 0.05, &mut out, &mut |x| {
                    let w = r.next();
                    let hp = w - last; // crude high-pass: hats are bright
                    last = w;
                    hp * (-x * 90.0).exp() * 0.25
                });
            }
            if song.bass {
                let f = [55.0, 55.0, 73.4, 65.4][(b / 4).rem_euclid(4) as usize];
                hit(t, spb * 0.9, &mut out, &mut |x| (2.0 * std::f32::consts::PI * f * x).sin() * 0.35 * (1.0 - x / (spb * 0.9)).max(0.0));
            }
        }
        for (i, v) in out.iter_mut().enumerate() {
            let t = i as f32 / srf;
            if song.pad {
                *v += [261.6f32, 329.6, 392.0].iter().map(|f| (2.0 * std::f32::consts::PI * f * t).sin()).sum::<f32>() * 0.05;
            }
            if song.distortion {
                *v += ((2.0 * std::f32::consts::PI * 110.0 * t).sin() * 6.0).tanh() * 0.15 + rng.next() * 0.04;
            }
            *v += rng.next() * song.noise;
        }
        out
    }

    /// Run a whole clip through the tracker in 10 ms chunks, like the capture loop does.
    pub fn run(samples: &[f32], sr: u32) -> Tracker {
        let mut t = Tracker::new(sr);
        for c in samples.chunks((sr / 100) as usize) {
            t.push(c);
        }
        t
    }

    /// How far (ms) the predicted next beat is from the true beat grid.
    fn phase_error_ms(g: &Groove, bpm: f32, offset: f32, secs_fed: f32, sr: u32) -> f32 {
        // the tracker's "now" is the end of the newest full frame it analysed
        let frames = ((secs_fed * sr as f32 - N as f32) / HOP as f32).floor() + 1.0;
        let now = (frames - 1.0) * HOP as f32 / sr as f32 + N as f32 / sr as f32;
        let predicted = now + g.next_ms / 1000.0;
        let spb = 60.0 / bpm;
        let k = ((predicted - offset) / spb).round();
        (predicted - (offset + k * spb)) * 1000.0
    }

    fn check(song: Song, label: &str) -> Groove {
        let sr = 48_000;
        let (secs, offset) = (14.0, 0.137);
        let t = run(&render(song, secs, sr, offset, 7), sr);
        let g = t.groove();
        let half = (g.bpm * 2.0 / song.bpm - 1.0).abs() < 0.02;
        let mut err = phase_error_ms(&g, if half { song.bpm / 2.0 } else { song.bpm }, offset, secs, sr);
        if half {
            // at half-time, landing on the backbeat (2 and 4) is just as good as on 1 and 3
            let hp = 60_000.0 / song.bpm; // one beat of the real tempo = half a half-time beat
            if (err.abs() - hp).abs() < err.abs() {
                err = err.abs() - hp;
            }
        }
        println!("{label:>22}: pauses {:.2}, true", t.pause_ratio());
        print!("{label:>22}: true {:>5.1} → {:>6.2} BPM, conf {:.2}, phase {:+6.1} ms, loud {:.2}, bass {:.2}, bright {:.2}, busy {:.1}",
            song.bpm, g.bpm, g.conf, err, g.loud, g.bass, g.bright, g.busy);
        assert!(g.active, "{label}: should have found a beat");
        // very fast songs: half-time is how people dance to them (drum & bass at 87, not 174)
        let half_ok = song.bpm > 160.0 && (g.bpm * 2.0 / song.bpm - 1.0).abs() < 0.02;
        assert!((g.bpm / song.bpm - 1.0).abs() < 0.02 || half_ok, "{label}: {:.2} BPM vs {}", g.bpm, song.bpm);
        assert!(err.abs() < 30.0, "{label}: beat off by {err:.1} ms");
        g
    }

    #[test]
    #[ignore]
    fn debug_phase() {
        let sr = 48_000;
        let song = Song { bpm: 174.0, kick: false, backbeat: true, hats: 4, ..POP };
        let clip = render(song, 14.0, sr, 0.137, 7);
        let t = run(&clip, sr);
        let v = t.envelope(TEMPO_WINDOW_S);
        let hop_s = HOP as f32 / sr as f32;
        // where are the onset peaks (in seconds), relative to the true kick grid?
        let len = v.len();
        let t_last = (t.frame - 1) as f32 * hop_s + N as f32 / sr as f32;
        let mut pk = Vec::new();
        for i in 1..len - 1 {
            if v[i] > v[i - 1] && v[i] >= v[i + 1] && v[i] > 2.0 {
                let tt = t_last - (len - 1 - i) as f32 * hop_s;
                let ph = ((tt - 0.137) / (60.0 / 174.0)).rem_euclid(4.0);
                pk.push(format!("{:.2}:{:.0}", ph, v[i]));
            }
        }
        println!("peaks (beat-in-bar:strength): {}", pk.iter().rev().take(40).cloned().collect::<Vec<_>>().join(" "));
        let beat_t = t.beat_at as f32 * hop_s + N as f32 / sr as f32;
        println!("period {:.1} frames, beat_at in bar {:.2}", t.period, ((beat_t - 0.137) / (60.0 / 174.0)).rem_euclid(4.0));
    }

    #[test]
    fn fft_matches_a_sine() {
        let fft = Fft::new(N);
        let mut re: Vec<f32> = (0..N).map(|i| (2.0 * std::f32::consts::PI * 8.0 * i as f32 / N as f32).sin()).collect();
        let mut im = vec![0.0; N];
        fft.run(&mut re, &mut im);
        let mag = |k: usize| (re[k] * re[k] + im[k] * im[k]).sqrt();
        assert!((mag(8) - N as f32 / 2.0).abs() < 1.0, "{}", mag(8));
        assert!(mag(3) < 1e-2 && mag(20) < 1e-2);
    }

    #[test]
    fn finds_tempo_and_phase_across_styles() {
        check(POP, "pop 120");
        check(Song { bpm: 128.0, kick: true, backbeat: false, hats: 2, pad: true, ..POP }, "house 128");
        check(Song { bpm: 92.0, hats: 4, ..POP }, "hip-hop 92 (16th hats)");
        check(Song { bpm: 98.0, swing: 0.3, ..POP }, "swung 98");
        check(Song { bpm: 140.0, distortion: true, hats: 2, ..POP }, "rock 140");
        check(Song { bpm: 104.0, hats: 0, pad: false, ..POP }, "sparse 104");
        check(Song { bpm: 75.0, hats: 2, ..POP }, "ballad 75");
        check(Song { bpm: 174.0, kick: false, backbeat: true, hats: 4, ..POP }, "fast 174");
    }

    #[test]
    fn same_beat_whatever_the_sample_rate_and_volume() {
        for sr in [44_100, 48_000, 96_000] {
            let t = run(&render(POP, 12.0, sr, 0.05, 3).iter().map(|v| v * 0.05).collect::<Vec<_>>(), sr);
            let g = t.groove();
            assert!(g.active && (g.bpm - 120.0).abs() < 2.0, "{sr} Hz: {g:?}");
            assert!(g.loud > 0.5, "quiet playback still counts as this song's loud part: {g:?}");
        }
    }

    #[test]
    fn no_beat_in_silence_noise_or_speech() {
        let sr = 48_000;
        let silence = vec![0.0; sr as usize * 8];
        let g = run(&silence, sr).groove();
        assert!(g.silent && !g.active, "{g:?}");

        let mut rng = Lcg::new(5);
        let noise: Vec<f32> = (0..sr * 10).map(|_| rng.next() * 0.2).collect();
        let g = run(&noise, sr).groove();
        println!("noise: conf {:.2} bpm {:.1}", g.conf, g.bpm);
        assert!(!g.active, "steady noise has no beat: {g:?}");

        // speech: syllables at irregular times, with pauses
        let mut rng = Lcg::new(11);
        let mut speech = vec![0.0f32; sr as usize * 12];
        let mut t = 0.1f32;
        while t < 11.5 {
            let dur = 0.08 + (rng.next() + 1.0) * 0.08;
            let f = 120.0 + (rng.next() + 1.0) * 60.0;
            let s0 = (t * sr as f32) as usize;
            for i in 0..(dur * sr as f32) as usize {
                let x = i as f32 / sr as f32;
                if s0 + i < speech.len() {
                    speech[s0 + i] += ((2.0 * std::f32::consts::PI * f * x).sin() + rng.next() * 0.3) * (std::f32::consts::PI * x / dur).sin() * 0.3;
                }
            }
            t += dur + 0.05 + (rng.next() + 1.0) * if rng.next() > 0.7 { 0.4 } else { 0.08 };
        }
        let g = run(&speech, sr).groove();
        println!("speech: conf {:.2} active {} pauses {:.2}", g.conf, g.active, run(&speech, sr).pause_ratio());
        assert!(!g.active, "talking isn't a beat: {g:?}");
    }

    #[test]
    fn follows_a_new_song_with_a_new_tempo() {
        let sr = 48_000;
        let mut a = render(POP, 10.0, sr, 0.0, 1);
        a.extend(render(Song { bpm: 100.0, ..POP }, 12.0, sr, 0.3, 2));
        let mut t = Tracker::new(sr);
        let mut locked_at = None;
        for (i, c) in a.chunks((sr / 100) as usize).enumerate() {
            t.push(c);
            let secs = i as f32 / 100.0;
            if secs > 10.0 && locked_at.is_none() && (t.groove().bpm - 100.0).abs() < 2.0 {
                locked_at = Some(secs - 10.0);
            }
        }
        let after = locked_at.expect("never found the new tempo");
        println!("new tempo locked {after:.1} s after the change");
        assert!(after < 6.0, "took {after:.1} s");
    }

    #[test]
    fn descriptors_tell_styles_apart() {
        let sr = 48_000;
        let g = |s: Song| run(&render(s, 10.0, sr, 0.0, 4), sr).groove();
        let rock = g(Song { bpm: 140.0, distortion: true, ..POP });
        let mellow = g(Song { bpm: 75.0, hats: 0, ..POP });
        let busy = g(Song { bpm: 92.0, hats: 4, ..POP });
        assert!(rock.bright > mellow.bright, "distorted guitars are brighter: {:.2} vs {:.2}", rock.bright, mellow.bright);
        assert!(busy.busy > mellow.busy, "sixteenth hats are busier: {:.1} vs {:.1}", busy.busy, mellow.busy);
    }

    #[test]
    fn notices_a_drop() {
        let sr = 48_000;
        let mut a: Vec<f32> = render(POP, 6.0, sr, 0.0, 1).iter().map(|v| v * 0.15).collect(); // quiet build-up
        a.extend(render(POP, 4.0, sr, 0.0, 2)); // then everything comes in
        let mut t = Tracker::new(sr);
        let mut dropped = false;
        for c in a.chunks((sr / 100) as usize) {
            t.push(c);
            dropped |= t.groove().drop;
        }
        assert!(dropped);
        // a steady song never "drops"
        let mut t = Tracker::new(sr);
        let mut any = false;
        for c in render(POP, 12.0, sr, 0.0, 3).chunks((sr / 100) as usize) {
            t.push(c);
            any |= t.groove().drop && t.frame > (t.fr * 3.0) as u64;
        }
        assert!(!any);
    }

    /// The tracker is cheap enough to run all day: about 1 % of one core. (The limit is twice that: other
    /// programs take their share while this runs.)
    #[test]
    fn cheap() {
        let sr = 48_000;
        let clip = render(POP, 20.0, sr, 0.0, 1);
        // the best of three: something else on the PC can hold up one of them
        let ms = (0..3).map(|_| { let t0 = Instant::now(); let _ = run(&clip, sr); t0.elapsed().as_secs_f32() * 1000.0 }).fold(f32::MAX, f32::min);
        println!("20 s of audio analysed in {ms:.0} ms ({:.2} % of real time)", ms / 200.0);
        #[cfg(not(debug_assertions))]
        assert!(ms < 400.0, "{ms} ms");
    }

    /// Real songs: decode every audio file in $DESKBUD_SONGS with ffmpeg and print what the
    /// tracker hears. Files named like "Title [128].mp3" are checked against that BPM
    /// (half / double tempo counts as a near miss, printed but not failed).
    /// `DESKBUD_SONGS=C:\music cargo test --release --lib beat::tests::real_songs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_songs() {
        let Ok(dir) = std::env::var("DESKBUD_SONGS") else { return };
        let mut misses = Vec::new();
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = e.path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let out = std::process::Command::new("ffmpeg")
                .args(["-v", "quiet", "-i"]).arg(&path)
                .args(["-t", "75", "-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
                .output();
            let Ok(out) = out else { continue };
            if out.stdout.len() < 48_000 * 4 * 10 {
                continue;
            }
            let samples: Vec<f32> = out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            // what it would show at several moments through the song
            let mut t = Tracker::new(48_000);
            let mut seen = Vec::new();
            let (mut active, mut checks) = (0, 0);
            for (i, c) in samples.chunks(480).enumerate() {
                t.push(c);
                if i > 1000 && i % 10 == 0 {
                    checks += 1;
                    active += t.groove().active as u32;
                }
                if i > 0 && i % 1500 == 0 {
                    seen.push(t.groove());
                }
            }
            // the last reading taken while the song was still playing
            let g = seen.iter().rev().find(|g| !g.silent && g.loud > 0.2).cloned().unwrap_or_else(|| t.groove());
            let want = name.rsplit_once('[').and_then(|(_, r)| r.split(']').next()).and_then(|s| s.parse::<f32>().ok());
            let bpms: Vec<String> = seen.iter().map(|g| format!("{:.0}", g.bpm)).collect();
            println!("{name}\n    want {:?} · heard {:.1} BPM (over time: {}) conf {:.2} loud {:.2} bass {:.2} bright {:.2} busy {:.1}",
                want, g.bpm, bpms.join(" "), g.conf, g.loud, g.bass, g.bright, g.busy);
            println!("    beat found {:.0} % of the time", 100.0 * active as f32 / checks.max(1) as f32);
            if let Some(w) = want {
                let r = g.bpm / w;
                let ok = (r - 1.0).abs() < 0.03;
                let octave = (r - 2.0).abs() < 0.06 || (r - 0.5).abs() < 0.03;
                if !ok {
                    misses.push(format!("{name}: {:.1} vs {w}{}", g.bpm, if octave { " (octave)" } else { "" }));
                }
            }
        }
        println!("misses: {misses:#?}");
    }

    /// Listens to this PC's real sound output for a few seconds (needs speakers or headphones;
    /// plays nothing itself). Checks the loopback session opens; prints what it heard.
    /// `cargo test --lib beat::tests::loopback_opens -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn loopback_opens() {
        use windows::Win32::Media::Audio::{eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK};
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
            let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).unwrap();
            let fmt = client.GetMixFormat().unwrap();
            let w = std::ptr::read_unaligned(fmt);
            let (ch, hz, bits, tag) = ({ w.nChannels }, { w.nSamplesPerSec }, { w.wBitsPerSample }, { w.wFormatTag });
            println!("mix format: {ch} ch, {hz} Hz, {bits} bit, tag {tag:#x}");
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, fmt, None).unwrap();
            CoTaskMemFree(Some(fmt as *const _));
            let cap: IAudioCaptureClient = client.GetService().unwrap();
            client.Start().unwrap();
            let mut frames_total = 0u32;
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(10));
                while cap.GetNextPacketSize().unwrap() > 0 {
                    let (mut d, mut n, mut f) = (std::ptr::null_mut(), 0, 0);
                    cap.GetBuffer(&mut d, &mut n, &mut f, None, None).unwrap();
                    frames_total += n;
                    cap.ReleaseBuffer(n).unwrap();
                }
            }
            let _ = client.Stop();
            println!("captured {frames_total} frames in 3 s (0 just means nothing was playing)");
        }
    }
}
