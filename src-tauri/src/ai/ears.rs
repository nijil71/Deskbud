//! His ears: a helper process of our own (`deskbud --ears`) with the microphone and the speech
//! models, so a crash in there can't take him down, and switching it off gives back every bit of
//! the memory and the microphone. It talks to the app (voice.rs) in JSON lines on its pipes.
//!
//! Built like Siri's voice trigger, in stages, each one only awake when the one before says so:
//!   1. a tiny voice detector (Silero, 0.6 MB): is anyone speaking at all?
//!   2. a fast recogniser (tinyasr, tiny.rs) on the last two seconds: is he being called? (callname.rs)
//!   3. what you want is read by the quick one while you say it. An order it's sure of, and that's
//!      easily put back, is done on that (sure(); 114 of 115 right on orders it never heard, where
//!      Parakeet had 112). Anything else goes to an accurate one (Parakeet). A long request leaves it hundreds of MB bigger for good: when you're done with him it's loaded afresh.
//! Called once, he stays: what you say next is for him too, until it's been quiet for a while.
//!
//! Sound stays in memory (the last few seconds) and is never written to disk, logged or sent.
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::callname::{self, plain};
use super::sherpa::{Asr, Lib, Vad};
use super::tiny::Tiny;

const RATE: usize = 16000;
/// The quick recogniser's file, in voice\fast (models.json).
const FAST_MODEL: &str = "en-es-it-pt.tzf.gz";
/// What the voice detector takes at a time (32 ms).
const FRAME: usize = 512;
/// When, into what's being said, to look for his name; after that, every EVERY for as long as
/// the talking goes on (a film playing, a meeting next door).
const LOOKS: [f32; 5] = [0.65, 0.9, 1.2, 1.5, 1.9];
const EVERY: f32 = 0.7;
/// How far back each look goes: his name said between two looks is whole in the second.
const WINDOW: f32 = 2.3;
/// The better recogniser, in the middle of talk: no more often than this.
const GOOD_EVERY: f32 = 1.3;
/// This much quiet ends a request that's whole ("mute", "open Chrome")…
const QUIET: f32 = 0.45;
/// …this much anything else: people stop for breath in the middle of what they say…
const QUIET_ELSE: f32 = 1.05;
/// …and this much when it can't be all ("search YouTube for…").
const QUIET_MORE: f32 = 1.7;
/// What you're saying is shown while you say it: a new look at it this often (longer on a slow PC)…
const LIVE: f32 = 0.3;
/// …and at once when you stop for this long, so the last word is there too.
const LIVE_END: f32 = 0.16;
/// Longer than this, and the part before a quiet moment is left as it was read: a look costs the same
/// after a minute as after five seconds.
const LIVE_MOST: f32 = 6.0;
/// What was shown is an order already: the accurate recogniser starts on it after this much quiet, and
/// he still does nothing before QUIET. If you go on, it's thrown away.
const SOON: f32 = 0.2;
/// This sure that you've finished, from how you said it, and an order the quick one is sure of is done
/// after SOON (it said so of 2 in 150 orders cut in the middle)…
const DONE: f32 = 0.7;
/// …this sure, and after QUIET.
const DONE_MAYBE: f32 = 0.5;
/// The small order model this sure of what the quick one heard.
const SURE: f32 = 0.9;
/// …and an order of ten steps can take this long to say.
const LONGEST: f32 = 45.0;
/// The key is held: this much quiet, and what was said so far is read already (after a shorter
/// one you mostly go on, and then you'd wait for a reading that's thrown away)…
const EARLY: f32 = 0.6;
/// …unless it's longer than this.
const EARLY_MOST: f32 = 12.0;
/// Louder than the room by this much, dB, is somebody talking.
const SOFT: f32 = 10.0;
/// Called, and nothing said: he goes after this long.
const WAIT: f32 = 7.0;
/// After a request longer than this (seconds) the accurate recogniser keeps over 100 MB it no longer
/// needs, after half a minute of talk 400 MB…
const LONG: f32 = 10.0;
/// …so it's loaded afresh, this long after he was last wanted. Other talk and noise in the room don't
/// put it off: there may be no end to them. (Leaving it out until somebody speaks
/// would save far more, but the first request then waits up to 6 s on a busy PC.)
const REST: Duration = Duration::from_secs(30);
/// After he's done something, how long he stays for the next.
const STAY: f32 = 9.0;

pub fn dir() -> PathBuf {
    #[cfg(test)]
    if let Ok(d) = std::env::var("EARS_DIR") {
        return PathBuf::from(d);
    }
    super::engine::base_dir().join("voice")
}

fn n(secs: f32) -> usize {
    (secs * RATE as f32) as usize
}

// ------------------------------------------------------------------ the microphone

enum In {
    Audio(Vec<f32>),
    /// it went away (unplugged, the PC slept): what was being said is lost
    Gap,
    Cmd(String),
}

/// The default microphone as 16 kHz mono, on a thread of its own: nothing is missed while a
/// recogniser works.
struct Mic(Arc<AtomicBool>);

impl Mic {
    fn open(tx: Sender<In>) -> Mic {
        let on = Arc::new(AtomicBool::new(true));
        let flag = on.clone();
        std::thread::spawn(move || {
            while flag.load(Ordering::SeqCst) {
                let why = unsafe { capture(&tx, &flag) };
                if flag.load(Ordering::SeqCst) {
                    let _ = tx.send(In::Gap);
                    if let Err(e) = why {
                        print(json!({ "ev": "mic", "text": e }));
                    }
                    std::thread::sleep(Duration::from_millis(1200));
                }
            }
        });
        Mic(on)
    }
}
impl Drop for Mic {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Until it's switched off (Ok), or the device goes away or another becomes the default (then it's
/// opened again).
unsafe fn capture(tx: &Sender<In>, on: &AtomicBool) -> Result<(), String> {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};
    let e = |e: windows::core::Error| e.message().to_string();
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(e)?;
    let default = || -> Option<(IMMDevice, String)> {
        let d = en.GetDefaultAudioEndpoint(eCapture, eConsole).ok()?;
        let id = d.GetId().ok()?;
        let s = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as *const _));
        Some((d, s))
    };
    let (dev, id) = default().ok_or("I can't find a microphone")?;
    let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).map_err(e)?;
    // Windows' own processing for speech where the PC has it: less echo of what's playing, less noise.
    // (EARS_RAW=1: without any, or a test voice from this PC's own speakers is taken for echo)
    if let Ok(c2) = client.cast::<IAudioClient2>() {
        let raw = std::env::var_os("EARS_RAW").is_some();
        let p = AudioClientProperties { cbSize: std::mem::size_of::<AudioClientProperties>() as u32, bIsOffload: false.into(), eCategory: AudioCategory_Speech, Options: if raw { AUDCLNT_STREAMOPTIONS_RAW } else { AUDCLNT_STREAMOPTIONS_NONE } };
        let _ = c2.SetClientProperties(&p);
    }
    let f = WAVEFORMATEX { wFormatTag: 3, nChannels: 1, nSamplesPerSec: RATE as u32, nAvgBytesPerSec: RATE as u32 * 4, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0 }; // 3: float
    client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 5_000_000, 0, &f, None).map_err(e)?;
    let cap: IAudioCaptureClient = client.GetService().map_err(e)?;
    client.Start().map_err(e)?;
    let (mut heard, mut checked) = (Instant::now(), Instant::now());
    while on.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(20));
        let mut out = Vec::with_capacity(RATE / 25);
        while cap.GetNextPacketSize().map_err(e)? > 0 {
            let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
            cap.GetBuffer(&mut data, &mut n, &mut flags, None, None).map_err(e)?;
            if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                out.resize(out.len() + n as usize, 0.0);
            } else {
                out.extend_from_slice(std::slice::from_raw_parts(data as *const f32, n as usize));
            }
            cap.ReleaseBuffer(n).map_err(e)?;
        }
        if !out.is_empty() {
            heard = Instant::now();
            if tx.send(In::Audio(out)).is_err() {
                break;
            }
        } else if heard.elapsed() > Duration::from_secs(3) {
            break; // open but dead (after sleep, some drivers do that)
        }
        if checked.elapsed() > Duration::from_secs(3) {
            checked = Instant::now();
            if default().is_some_and(|d| d.1 != id) {
                break;
            }
        }
    }
    let _ = client.Stop();
    Ok(())
}

// ------------------------------------------------------------------ listening

#[derive(PartialEq, Clone, Copy, Debug)]
enum Mode {
    /// for his name
    Waiting,
    /// he's been called: for what you want
    Here,
    /// while the key is down (false: the microphone isn't open yet)
    Held(bool),
}

/// The accurate recogniser: there, or being loaded afresh.
struct Good {
    lib: &'static Lib,
    now: Option<Asr<'static>>,
    coming: Option<std::thread::JoinHandle<Result<Asr<'static>, String>>>,
    /// when he was last listening to a request
    used: Instant,
    /// the longest it has read since it was loaded, in samples: what its size comes from
    longest: usize,
    /// it was waited for: what was said meanwhile is still to be heard
    late: bool,
}

impl Good {
    fn load(lib: &'static Lib) -> Result<Asr<'static>, String> {
        let m = lib.parakeet(&dir().join("good"), 2)?;
        m.text(&vec![0.0; RATE]); // the first use of a model is slow: get it over with
        Ok(m)
    }
    /// Somebody is speaking: it's needed in a second or two.
    fn soon(&mut self) {
        if self.now.is_none() && self.coming.is_none() {
            let lib = self.lib;
            self.longest = 0;
            self.coming = Some(std::thread::spawn(move || Self::load(lib)));
        }
    }
    /// It, waiting for it if it's still on its way (the microphone goes on meanwhile). None: it
    /// didn't load this time, say for lack of memory.
    fn get(&mut self) -> Option<&Asr<'static>> {
        self.soon();
        self.late |= self.coming.as_ref().is_some_and(|c| !c.is_finished());
        self.arrive();
        self.now.as_ref()
    }
    /// Take it in (waiting for it, if need be).
    fn arrive(&mut self) {
        if let Some(c) = self.coming.take() {
            self.now = c.join().ok().and_then(Result::ok);
        }
    }
    /// The old one goes first: a PC short of memory has no room for two.
    fn rest(&mut self, after: Duration) {
        if self.coming.as_ref().is_some_and(|c| c.is_finished()) {
            self.arrive();
        }
        if self.now.is_some() && self.longest > n(LONG) && self.used.elapsed() >= after {
            self.now = None;
            self.soon();
        }
    }
}

/// What you're saying, as the quick recogniser reads it meanwhile. Only ever shown (and a sign that an
/// order may be complete): what he does comes from the accurate one.
struct Live {
    /// the request it's about: where that starts
    of: usize,
    /// what's read again each time starts here; what was said before that
    from: usize,
    fixed: String,
    /// how far it was read, and when to look again
    to: usize,
    next: usize,
    /// all of it as last read, and what's on the screen
    text: String,
    shown: String,
    /// the pause after this voice was read whole, how likely it is that you've finished, and whether
    /// what it says is done without a second look
    ended: usize,
    done: f32,
    sure: bool,
}

impl Live {
    fn new(of: usize) -> Live {
        Live { of, from: of, fixed: String::new(), to: of, next: 0, text: String::new(), shown: String::new(), ended: 0, done: 0.0, sure: false }
    }
}

/// Everything the helper knows. Positions count samples since it started.
struct Ears<'a> {
    vad: Vad<'a>,
    fast: Tiny,
    good: Good,
    say: Box<dyn Fn(Value) + 'a>,
    /// what's on the Start menu, as words: ["google", "chrome"]
    apps: Vec<Vec<String>>,
    buf: Vec<f32>,
    /// position of buf[0]
    base: usize,
    /// how far the voice detector has got
    fed: usize,
    /// loudness of each frame since `base`, dB
    loud: Vec<f32>,
    /// the room's own level, dB
    floor: f32,
    /// where this bit of talking began
    onset: Option<usize>,
    last_voice: usize,
    next_look: usize,
    /// the better recogniser had its look at this bit of talking
    twice: bool,
    /// when it last had one in the middle of talk
    asked_good: usize,
    /// talking before this was dealt with already
    done_to: usize,
    mode: Mode,
    /// the request being said: where it starts, and whether his name is in it
    req: Option<(usize, bool)>,
    /// the pause after this voice was looked at already, and what was said before it
    seen: usize,
    so_far: String,
    /// how it ended: '.', '?'
    mark: String,
    /// said fast: what it sounds like as it was said, not slowed down. Empty: not looked at
    other: String,
    /// the quiet it takes to be sure that was all, and what the recogniser needed, ms
    until: f32,
    took: u64,
    /// he looks like he's thinking about it
    paused: bool,
    /// how loud you were when you called, dB: quieter talk after that isn't yours
    you: f32,
    /// called, and nothing asked yet: what comes next is for him, his name in it or not
    called: bool,
    /// he's carrying something out
    busy: bool,
    /// when he goes, if nothing's said
    leave: usize,
    /// the key was held during a call: he goes once it's done
    once: bool,
    /// the key is still down, and it's gone quiet: how far it was read already, and what was said
    early: Option<(usize, String)>,
    live: Live,
    /// Deskbud Mind was told to stop reading the screen
    held: bool,
    /// the pause he looked thoughtful for already
    thought: usize,
}

fn median(mut v: Vec<f32>, at: f32) -> f32 {
    if v.is_empty() {
        return -90.0;
    }
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * at) as usize]
}

impl<'a> Ears<'a> {
    fn new(lib: &'static Lib, say: impl Fn(Value) + 'a) -> Result<Ears<'a>, String> {
        let d = dir();
        let e = Ears {
            vad: lib.vad(&d.join("silero_vad.onnx"))?,
            fast: Tiny::open(&d.join("fast").join(FAST_MODEL))?,
            good: Good { lib, now: Some(Good::load(lib)?), coming: None, used: Instant::now(), longest: 0, late: false },
            say: Box::new(say),
            apps: super::agent::start_apps().iter().map(|(n, _)| plain(n).split(' ').map(str::to_string).collect()).collect(),
            buf: Vec::with_capacity(RATE * 50),
            base: 0,
            fed: 0,
            loud: Vec::new(),
            floor: -50.0,
            onset: None,
            last_voice: 0,
            next_look: usize::MAX,
            twice: false,
            asked_good: 0,
            done_to: 0,
            mode: Mode::Waiting,
            req: None,
            seen: 0,
            so_far: String::new(),
            mark: String::new(),
            other: String::new(),
            until: 0.0,
            took: 0,
            paused: false,
            you: -90.0,
            called: false,
            busy: false,
            leave: 0,
            once: false,
            early: None,
            live: Live::new(usize::MAX), held: false,
            thought: 0,
        };
        // the first use of a model is slow: get it over with
        e.fast.text(&vec![0.0; RATE]);
        Ok(e)
    }

    /// What the accurate recogniser makes of it (the fast one, if that can't be loaded).
    fn read(&mut self, v: &[f32]) -> String {
        match self.good.get() {
            Some(g) => {
                let t = g.text(v);
                self.good.longest = self.good.longest.max(v.len());
                t
            }
            None => self.fast.text(v),
        }
    }
    /// He hasn't been wanted for a while: time to make the accurate recogniser small again.
    fn rest(&mut self, after: Duration) {
        if self.mode != Mode::Waiting {
            self.good.used = Instant::now();
        } else if self.onset.is_none() {
            self.good.rest(after);
        }
    }

    /// Samples from one position to another, brought to a steady loudness (people sit far away).
    fn clip(&self, from: usize, to: usize) -> Vec<f32> {
        let (a, b) = (from.max(self.base) - self.base, to.max(self.base).min(self.base + self.buf.len()) - self.base);
        let mut v = self.buf[a.min(b)..b].to_vec();
        let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        if peak > 1e-4 {
            let g = (0.5 / peak).clamp(0.5, 25.0);
            v.iter_mut().for_each(|x| *x *= g);
        }
        v
    }
    /// How loud the talking was between two positions (its louder frames).
    fn loudness(&self, from: usize, to: usize) -> f32 {
        let (a, b) = ((from.max(self.base) - self.base) / FRAME, (to.max(self.base) - self.base) / FRAME);
        median(self.loud[a.min(self.loud.len())..b.min(self.loud.len())].to_vec(), 0.8)
    }

    /// Only the last few seconds are kept, unless he's in the middle of listening to you.
    fn forget(&mut self) {
        let keep = self.req.map_or(usize::MAX, |r| r.0).min(self.fed.saturating_sub(n(4.0)));
        let cut = keep.saturating_sub(self.base) / FRAME * FRAME;
        if cut > n(4.0) {
            self.buf.drain(..cut);
            self.loud.drain(..cut / FRAME);
            self.base += cut;
        }
    }

    /// The microphone went away for a moment (a headset connecting), or was let go of. He doesn't
    /// walk off for it: only what was being said is lost.
    fn gap(&mut self) {
        match self.mode {
            Mode::Held(_) => self.leave_now(),
            Mode::Here => {
                self.req = None;
                self.so_far.clear();
                self.leave = self.leave.max(self.base + self.buf.len() + n(WAIT));
                (self.say)(json!({ "ev": "hears", "text": "" }));
                (self.say)(json!({ "ev": "listen" }));
            }
            Mode::Waiting => {}
        }
        self.base += self.buf.len();
        self.buf.clear();
        self.loud.clear();
        self.fed = self.base;
        self.onset = None;
        self.done_to = self.base;
        self.vad.reset();
    }

    /// What the microphone brought. After a wait for the accurate recogniser that's seconds of talk:
    /// taken in small steps, as it was said, or "Buddy, pause" is over before he has looked at it.
    fn hear(&mut self, audio: &[f32]) {
        let step = if std::mem::take(&mut self.good.late) { n(0.1) } else { audio.len().max(1) };
        audio.chunks(step).for_each(|a| self.take(a));
    }

    /// Take it in and act on it.
    fn take(&mut self, audio: &[f32]) {
        self.buf.extend_from_slice(audio);
        let mut level = 0.0f32;
        while self.fed + FRAME <= self.base + self.buf.len() {
            let i = self.fed - self.base;
            let w = &self.buf[i..i + FRAME];
            let db = 10.0 * (w.iter().map(|x| x * x).sum::<f32>() / FRAME as f32 + 1e-10).log10();
            self.floor = if db < self.floor { self.floor + (db - self.floor) * 0.2 } else { (self.floor + 0.03).min(-30.0) };
            level = level.max(((db - self.floor - 8.0) / 32.0).clamp(0.0, 1.0));
            let speaking = self.vad.push(w);
            self.fed += FRAME;
            self.loud.push(db);
            // once he knows your voice's level, a video across the room doesn't keep a request open
            let yours = self.mode != Mode::Here || db > self.you - 16.0;
            if speaking && yours {
                self.good.soon();
                if self.onset.is_none() {
                    // it notices a little late
                    self.onset = Some(self.fed.saturating_sub(n(0.4)).max(self.done_to).max(self.base));
                    self.next_look = self.onset.unwrap_or(0) + n(LOOKS[0]);
                    self.twice = false;
                }
                self.last_voice = self.fed;
            }
        }
        match self.mode {
            Mode::Waiting => self.for_name(),
            Mode::Here => {
                (self.say)(json!({ "ev": "level", "v": level }));
                self.for_request();
            }
            Mode::Held(open) => {
                if !open {
                    self.mode = Mode::Held(true);
                    (self.say)(json!({ "ev": "wake", "held": true }));
                }
                (self.say)(json!({ "ev": "level", "v": level }));
                if self.req.is_some_and(|r| self.fed - r.0 > n(60.0)) {
                    self.release(true);
                } else {
                    self.follow();
                    self.read_early();
                }
            }
        }
        self.forget();
    }

    fn quiet(&self) -> usize {
        self.fed.saturating_sub(self.last_voice)
    }

    fn for_name(&mut self) {
        let Some(on) = self.onset else { return };
        let ended = self.quiet() > n(0.3);
        if ended || self.fed >= self.next_look {
            let said = self.fed - on;
            self.next_look = LOOKS.iter().map(|l| n(*l)).find(|l| *l > said).map_or(self.fed + n(EVERY), |l| on + l);
            let from = on.max(self.fed.saturating_sub(n(WINDOW))).max(self.done_to);
            // nothing new since the last look that a name could fit in
            if self.fed - from >= n(0.35) {
                let clip = self.clip(from, self.fed);
                let whole = from == on;
                let t = self.fast.text(&clip);
                let mut hey = self.called_in(&t, whole, ended);
                look(&t, "fast");
                // The fast one writes "a body" for his name with many voices. The good one
                // costs four times as much: it's asked when that happened, and once about the start
                // of anything said. In the middle of talk only "hey buddy" counts, and a look every
                // GOOD_EVERY has all of it: more often is only the processor running hot in a meeting.
                let start = whole && !self.twice && said > n(1.1);
                // (Nothing at all is no sign of him: the quick one often has no word yet for the first
                // moment of any talk, and asking each time was a third of the good one's work.)
                let maybe = !t.is_empty() && if whole { callname::nearly(&t) } else { callname::nearly_hey(&t) && self.fed - self.asked_good > n(GOOD_EVERY) };
                if hey.is_none() && (maybe || start || (whole && ended && !self.twice)) {
                    let t = self.read(&clip);
                    look(&t, "good");
                    hey = self.called_in(&t, whole, ended);
                    self.asked_good = self.fed;
                }
                self.twice |= start;
                if let Some(hey) = hey {
                    self.mode = Mode::Here;
                    self.called = true;
                    self.req = Some((from, true));
                    self.seen = 0;
                    self.busy = false;
                    self.you = self.loudness(from, self.last_voice);
                    self.leave = self.fed + n(WAIT);
                    (self.say)(json!({ "ev": "wake", "hey": hey, "db": self.you as i32, "room": self.floor as i32 }));
                    return;
                }
            }
        }
        if ended {
            self.onset = None;
        }
    }

    /// Whether he's called in it, and with a "hey".
    fn called_in(&self, t: &str, whole: bool, ended: bool) -> Option<bool> {
        let order = || whole && callname::misheard(t).is_some_and(|o| super::voice::known(&o) || self.has_app(&o));
        callname::find(t, whole, ended).map(|c| c.hey).or_else(|| order().then_some(false))
    }

    /// "open chrome", and Chrome is on this PC.
    fn has_app(&self, order: &str) -> bool {
        super::voice::opens(order).is_some_and(|w| {
            let w = plain(&w);
            ["calculator", "settings", "downloads", "youtube", "gmail"].contains(&w.as_str()) || self.apps.iter().any(|a| w.split(' ').all(|x| a.iter().any(|y| y == x)))
        })
    }

    /// Show what you're saying, as you say it.
    fn follow(&mut self) {
        #[cfg(test)]
        if tests::NO_EARLY.get() {
            return;
        }
        let Some((start, named)) = self.req else { return };
        if self.live.of != start {
            self.live = Live::new(start);
        }
        let stopped = self.quiet() >= n(LIVE_END);
        if self.fed - start < n(0.5) {
            return;
        }
        // (somebody else in the room, after he's done something for you: not for him, nor for the screen)
        let yours = named || self.called || self.mode != Mode::Here;
        let near = yours || self.loudness(start, self.last_voice) > self.you - 12.0;
        // (once more when you stop: all of it, and whether that was all)
        let mut before = String::new();
        if if stopped { self.live.ended != self.last_voice } else { self.last_voice > self.live.to && self.fed >= self.live.next } {
            let t = Instant::now();
            if self.fed - self.live.from > n(LIVE_MOST) {
                let cut = self.lull(self.live.from + n(2.0), self.fed - n(2.0));
                let head = self.fast.text(&self.clip(self.live.from, cut));
                self.live.fixed = joined(&self.live.fixed, &head);
                self.live.from = cut;
            }
            let clip = self.clip(self.live.from, self.fed);
            let (text, done) = if stopped { self.fast.text_and_end(&clip) } else { (self.fast.text(&clip), 0.0) };
            let text = joined(&self.live.fixed, &text);
            self.live.to = self.fed;
            self.live.next = self.fed + n(LIVE.max(t.elapsed().as_secs_f32() * 2.0));
            before = std::mem::replace(&mut self.live.text, callname::request(&text, named));
            let steps = super::orders::read(&self.live.text);
            self.live.sure = false;
            if stopped {
                self.called |= callname::find(&text, true, true).is_some();
                (self.live.ended, self.live.done) = (self.last_voice, done);
                self.live.sure = self.sure(&steps);
            }
            // (the rules know all of it: nobody has to read the screen for that)
            if self.complete(&self.live.text) {
                self.hush();
            } else if !stopped && near {
                self.go_on();
            }
        } else if !stopped {
            return;
        }
        // half a word reads as another one ("find the inv" is "find the inverse"): a word is shown once it was
        // read twice, and all of it when you stop
        let show = if stopped { self.live.text.clone() } else { agreed(&before, &self.live.text) };
        if show == self.live.shown || noise(&show) || (!stopped && show.split(' ').count() < self.live.shown.split(' ').count()) {
            return;
        }
        if near {
            (self.say)(json!({ "ev": "hears", "text": show, "named": yours }));
        }
        self.live.shown = show;
    }
    /// The quietest moment between two positions: between words, if there is a between.
    fn lull(&self, from: usize, to: usize) -> usize {
        const LONG: usize = 5; // frames, 0.16 s
        let (a, b) = ((from - self.base) / FRAME, ((to - self.base) / FRAME).min(self.loud.len()));
        let sum = |i: usize| self.loud[i..i + LONG].iter().sum::<f32>();
        let at = (a..b.saturating_sub(LONG)).min_by(|x, y| sum(*x).total_cmp(&sum(*y))).unwrap_or(a);
        self.base + (at + LONG / 2) * FRAME
    }
    /// What was heard live is all he needs: a short order he's sure of, at a normal pace, and nothing
    /// lost if it's the wrong one (tasks::at_once).
    fn sure(&self, steps: &[super::orders::Step]) -> bool {
        let t = &self.live.text;
        (1..=3).contains(&steps.len())
            && self.live.fixed.is_empty()
            && !unfinished(t)
            && self.pace(self.live.of) <= FAST
            && steps.iter().all(|s| s.sure >= if super::tasks::harmless(s) { 0.8 } else { SURE } && super::tasks::at_once(s) && (s.intent != "open" || self.has_app(&format!("open {}", s.slot("app")))))
    }
    /// A sentence that isn't an order he knows, but you sound finished. (Not what you want typed, nor a
    /// long story: people stop between its sentences too.)
    fn said_it_all(&self, from: usize) -> bool {
        let p = plain(&self.so_far);
        self.live.of == from && self.live.ended == self.last_voice && self.live.done >= DONE && p.split(' ').count() <= 12 && !["type", "write"].iter().any(|w| p.starts_with(w))
    }
    /// The accurate recogniser is about to read, or nothing else is needed: Deskbud Mind stops reading
    /// the screen. The two together take a second longer than one after the other.
    fn hush(&mut self) {
        if !std::mem::replace(&mut self.held, true) {
            (self.say)(json!({ "ev": "hold" }));
        }
    }
    /// …and it goes on where it was.
    fn go_on(&mut self) {
        if std::mem::take(&mut self.held) {
            (self.say)(json!({ "ev": "unsure" }));
        }
    }
    /// The words of the request that begins there, when that's enough.
    fn quick_words(&self, from: usize) -> Option<String> {
        (self.live.of == from && self.live.ended == self.last_voice && self.live.sure).then(|| self.live.text.clone())
    }
    /// Words a second, as far as the quick one heard them.
    fn pace(&self, from: usize) -> f32 {
        let secs = self.last_voice.saturating_sub(from) as f32 / RATE as f32 - 0.4;
        if self.live.of == from { self.live.text.split_whitespace().count() as f32 / secs.max(0.3) } else { 0.0 }
    }
    /// For the accurate one: said fast, it's made slower first. That takes it half as long again, and at
    /// a normal pace it heard as well without (145 of 150 orders, and 144).
    fn for_good(&self, from: usize, to: usize) -> Vec<f32> {
        let clip = self.clip(from, to);
        padded(if self.live.of != from || self.live.text.is_empty() || self.pace(from) > BRISK { slower(&clip, SLOWER) } else { clip })
    }
    /// What was shown so far is an order he knows, with nothing missing.
    fn may_be_all(&self) -> bool {
        let t = &self.live.text;
        self.req.is_some_and(|r| r.0 == self.live.of) && !t.is_empty() && !unfinished(t) && self.complete(t)
    }
    fn complete(&self, t: &str) -> bool {
        super::voice::whole(&super::voice::mend(t)) || self.has_app(&super::voice::bare(t))
    }

    fn for_request(&mut self) {
        // the next thing you say (his name needn't be in it)
        if self.req.is_none() {
            match self.onset {
                Some(on) => {
                    self.req = Some((on, false));
                    self.seen = 0;
                }
                None => {
                    if !self.busy && self.fed > self.leave {
                        self.leave_now();
                    }
                    return;
                }
            }
        }
        self.follow();
        let Some((from, named)) = self.req else { return };
        let long = self.fed - from > n(LONGEST);
        let stopped = self.quiet() >= n(QUIET) || long;
        let quick = self.quick_words(from);
        if !stopped && !(self.quiet() >= n(SOON) && (quick.is_some() || self.may_be_all() || self.live.of == from && self.live.ended == self.last_voice && self.live.done >= DONE)) {
            // you went on: it was only a breath
            if self.seen != 0 && self.seen != self.last_voice && std::mem::take(&mut self.paused) {
                (self.say)(json!({ "ev": "listen" }));
            }
            return;
        }
        if stopped && self.thought != self.last_voice {
            self.thought = self.last_voice;
            self.paused = true;
            (self.say)(json!({ "ev": "think" }));
        }
        if let Some(q) = quick.filter(|_| self.seen != self.last_voice) {
            self.seen = self.last_voice;
            self.mark = q.trim_end().chars().last().filter(|c| ".?!".contains(*c)).map(String::from).unwrap_or_default();
            self.until = if self.live.done >= DONE { SOON } else if self.live.done >= DONE_MAYBE || self.complete(&q) { QUIET } else { QUIET_ELSE };
            self.so_far = q;
            self.other.clear();
            self.took = 0;
        }
        if self.seen != self.last_voice {
            self.seen = self.last_voice;
            self.hush();
            let t = Instant::now();
            let text = self.read(&self.for_good(from, self.last_voice + n(0.3)));
            // (his name again while he's still here: it's cut off, but it was for him)
            self.called |= callname::find(&text, true, true).is_some();
            self.so_far = callname::request(&text, named);
            self.mark = text.trim_end().chars().last().filter(|c| ".?!".contains(*c)).map(String::from).unwrap_or_default();
            // something he doesn't know, and short: the other one may have heard an order he does
            // (it takes a tenth of a second)
            let few = self.so_far.split_whitespace().count();
            if (1..=7).contains(&few) && !noise(&self.so_far) && !self.complete(&self.so_far) && !unfinished(&self.so_far) {
                let other = callname::request(&self.fast.text(&self.clip(from, self.last_voice + n(0.3))), named);
                if super::voice::whole(&other) && super::voice::alike(&other, &self.so_far) {
                    self.so_far = other;
                }
            }
            // The faster it's said, the more often it's heard wrong. A second hearing that comes to
            // something else means he asks first (doubt()). It's done in the quiet he waits for anyway.
            let secs = (self.last_voice - from) as f32 / RATE as f32 - 0.4;
            self.other.clear();
            if self.so_far.split_whitespace().count() as f32 > FAST * secs.max(0.3) && super::orders::would_act(&self.so_far) {
                let clip = padded(self.clip(from, self.last_voice + n(0.3)));
                self.other = callname::request(&self.read(&clip), named);
            }
            self.took = t.elapsed().as_millis() as u64;
            if noise(&self.so_far) {
                // only his name (wait for the rest), or a cough (go on as before)
                (self.say)(json!({ "ev": "listen" }));
                self.onset = None;
                self.req = None;
                self.done_to = self.last_voice;
                if named {
                    self.leave = self.fed + n(WAIT);
                }
                return;
            }
            let o = plain(&self.so_far);
            self.until = if unfinished(&self.so_far) { QUIET_MORE } else if self.complete(&self.so_far) || self.said_it_all(from) { QUIET } else { QUIET_ELSE };
            // "type" and a thought: the words are still to come
            if ["type", "write"].contains(&o.as_str()) {
                self.until = 2.2;
            }
            // (while he waits to be sure that was all)
            if !self.complete(&self.so_far) && self.quiet() < n(self.until) {
                self.go_on();
            }
        }
        // (what was said meanwhile is in `fed` already, and began its own quiet)
        if self.quiet() >= n(self.until) || long {
            if self.thought != self.last_voice {
                self.thought = self.last_voice;
                (self.say)(json!({ "ev": "think" }));
            }
            self.paused = false;
            self.heard(self.took);
        } else if self.until > QUIET_ELSE && std::mem::take(&mut self.paused) {
            (self.say)(json!({ "ev": "listen" }));
        }
    }

    fn heard(&mut self, ms: u64) {
        let Some((from, named)) = self.req.take() else { return };
        let named = std::mem::take(&mut self.called) || named;
        let near = named || self.loudness(from, self.last_voice) > self.you - 12.0;
        self.held = false; // (it's asked now, or reads on when that's done)
        self.onset = None;
        self.done_to = self.last_voice;
        self.busy = true;
        let text = std::mem::take(&mut self.so_far);
        (self.say)(json!({ "ev": "heard", "text": text, "ms": ms, "named": named, "near": near, "mark": self.mark, "other": std::mem::take(&mut self.other), "secs": (self.last_voice - from) as f32 / RATE as f32 }));
    }

    /// He's done (or it wasn't for him): stay for the next thing.
    fn again(&mut self, secs: f32) {
        if self.mode == Mode::Here {
            self.busy = false;
            self.leave = self.leave.max(self.fed + n(if secs > 0.0 { secs } else { STAY }));
        } else if std::mem::take(&mut self.once) {
            (self.say)(json!({ "ev": "bye" }));
        }
    }
    fn leave_now(&mut self) {
        self.held = false;
        (self.say)(json!({ "ev": "bye" }));
        self.mode = Mode::Waiting;
        self.called = false;
        self.req = None;
        self.onset = None;
        self.busy = false;
        self.done_to = self.fed;
        self.vad.reset();
    }

    fn hold(&mut self) {
        self.good.soon();
        self.mode = Mode::Held(false);
        self.early = None;
        self.req = Some((self.fed.saturating_sub(n(0.25)).max(self.base), false));
    }
    /// The key is down and you've stopped talking: that's read now, not when you let go. If you go
    /// on, it's thrown away.
    fn read_early(&mut self) {
        if self.quiet() >= n(EARLY) {
            self.read_so_far();
        }
    }
    /// The key came up. The last word may not be out yet, so the app gives it a moment more before
    /// `release`; when it's quiet already, that moment is used to read.
    fn up(&mut self) {
        if matches!(self.mode, Mode::Held(_)) && self.loud.len() > 3 && self.loud[self.loud.len() - 3..].iter().all(|db| *db < self.floor + SOFT) {
            self.read_so_far();
        }
    }
    fn read_so_far(&mut self) {
        #[cfg(test)]
        if tests::NO_EARLY.get() {
            return;
        }
        let Some((from, _)) = self.req else { return };
        // (a long talk with many pauses would be read from the start each time)
        if self.last_voice <= from || self.fed - from < n(0.5) || self.fed - from > n(EARLY_MOST) || self.early.as_ref().is_some_and(|e| self.all_by(e.0)) {
            return;
        }
        let to = self.fed;
        let text = self.quick_words(from).unwrap_or_else(|| {
            self.hush();
            self.read(&self.for_good(from, to))
        });
        if !self.complete(&callname::request(&text, false)) {
            self.go_on();
        }
        self.early = Some((to, text));
    }
    /// Nothing was said after this: not even softly, where the voice detector hears nothing. (It goes
    /// on hearing a voice for a moment after the last word; the key coming up is a click, a frame or three.)
    fn all_by(&self, to: usize) -> bool {
        let louder = self.loud.iter().skip(to.saturating_sub(self.base) / FRAME).filter(|db| **db > self.floor + SOFT).count();
        self.last_voice < to + n(0.3) && louder < 5
    }
    /// `stay`: he may listen on (not in a call).
    fn release(&mut self, stay: bool) {
        let (Mode::Held(_), Some((from, _))) = (self.mode, self.req) else { return };
        let t = Instant::now();
        // a tap isn't a request, and a model given nothing makes something up
        if self.fed - from > n(0.5) {
            (self.say)(json!({ "ev": "think" }));
            let text = self.early.take().filter(|e| self.all_by(e.0)).map(|e| e.1).or_else(|| self.quick_words(from)).unwrap_or_else(|| {
                self.hush();
                self.read(&self.for_good(from, self.fed))
            });
            self.other.clear();
            self.mark = text.trim_end().chars().last().filter(|c| ".?!".contains(*c)).map(String::from).unwrap_or_default();
            self.so_far = callname::request(&text, false);
        } else {
            self.so_far.clear();
        }
        if noise(&self.so_far) {
            return self.leave_now();
        }
        self.mode = Mode::Here;
        self.called = true; // the key was held for it
        self.you = self.loudness(from, self.fed);
        self.last_voice = self.fed;
        self.heard(t.elapsed().as_millis() as u64);
        if !stay {
            self.mode = Mode::Waiting;
            self.once = true;
        }
    }
}

/// Words a second: faster than this is listened to twice. (People talk at 2.5 to 3.5.)
const FAST: f32 = 4.5;
/// …and faster than this is slowed down for the accurate one.
const BRISK: f32 = 3.5;
/// How much longer what you said is made before the accurate one reads it (slower()).
const SLOWER: f32 = 1.5;

/// The same sound, said slower: its pitch stays. Fast talk runs the words together for the
/// recogniser, which was trained on people who take their time. Bits of 30 ms are laid down further
/// apart, each taken from where it fits best onto the one before it (WSOLA).
fn slower(a: &[f32], by: f32) -> Vec<f32> {
    const LONG: usize = 480;
    const HOP: usize = LONG / 2;
    const LOOK: usize = 160;
    if a.len() < LONG * 2 {
        return a.to_vec();
    }
    let mut x = vec![0.0f32; LOOK];
    x.extend_from_slice(a);
    x.resize(x.len() + LOOK + LONG * 2, 0.0);
    let bend: Vec<f32> = (0..LONG).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / LONG as f32).cos()).collect();
    let steps = (a.len() as f32 * by / HOP as f32) as usize;
    let mut out = vec![0.0f32; steps * HOP + LONG];
    let mut at = LOOK;
    for k in 0..steps {
        let want = LOOK + (k as f32 * HOP as f32 / by) as usize;
        if k == 0 {
            at = want;
        } else {
            // how the last bit would have gone on
            let next = &x[at + HOP..at + HOP + LONG];
            let fit = |p: usize| {
                let (mut same, mut size) = (0.0f32, 1e-6f32);
                for (u, v) in x[p..p + LONG].iter().zip(next).step_by(2) {
                    same += u * v;
                    size += u * u;
                }
                same / size.sqrt()
            };
            let mut best = (f32::MIN, want);
            for p in (want - LOOK..=want + LOOK).step_by(2) {
                let f = fit(p);
                if f > best.0 {
                    best = (f, p);
                }
            }
            at = best.1;
        }
        for i in 0..LONG {
            out[k * HOP + i] += x[at + i] * bend[i];
        }
    }
    out
}

/// Two bits of what was said, one after the other.
fn joined(a: &str, b: &str) -> String {
    [a, b].iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
}

/// How `new` begins, as far as `old` said the same.
fn agreed(old: &str, new: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.split_whitespace().collect(), new.split_whitespace().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| plain(x) == plain(y)).count();
    b[..same].join(" ")
}

/// With a little silence around it: the recogniser drops or bends the first word when the talking
/// starts right at the edge (80% → 85% of commands exactly right).
pub(super) fn padded(v: Vec<f32>) -> Vec<f32> {
    let q = n(0.3);
    let mut o = vec![0.0; q];
    o.extend(v);
    o.resize(o.len() + q, 0.0);
    o
}

/// What the recognisers wrote, for tuning: only ever in a test.
fn look(_text: &str, _by: &str) {
    #[cfg(test)]
    if std::env::var("EARS_LOOKS").is_ok() {
        println!("    {_by}: {_text}");
    }
}

/// A cough, a click or a hum comes out as a stray word or nothing.
fn noise(t: &str) -> bool {
    let p = plain(t);
    !t.chars().any(|c| c.is_ascii_digit()) && ["", "um", "uh", "uhm", "hm", "hmm", "mm", "mhm", "oh", "ah", "huh", "er", "the", "a", "you", "i", "and", "but"].contains(&p.as_str())
}

/// It stopped where nobody stops: there's more coming.
fn unfinished(t: &str) -> bool {
    let p = plain(t);
    let last = p.rsplit(' ').next().unwrap_or_default();
    ["for", "to", "the", "a", "an", "and", "of", "in", "on", "with", "my", "then", "search", "find", "play", "open", "set", "type", "turn", "about", "called", "is", "what", "how", "can", "could", "you", "please", "um", "uh", "clear", "delete", "remove", "erase", "replace", "change", "select", "last", "add", "go", "make", "more", "into", "translate"].contains(&last)
        && p != "no more"
        && !["turn it on", "switch it on", "thank you", "turn on"].iter().any(|w| p.ends_with(w))
}

fn print(v: Value) {
    let mut o = std::io::stdout().lock();
    // the app is gone: so are we
    if writeln!(o, "{v}").and_then(|_| o.flush()).is_err() {
        std::process::exit(0);
    }
}

/// `deskbud --ears`: listens until its input closes (the app quit, or switched it off).
pub fn helper() {
    if let Err(e) = listen() {
        print(json!({ "ev": "error", "text": e }));
    }
}

fn listen() -> Result<(), String> {
    let (tx, rx): (Sender<In>, Receiver<In>) = channel();
    let cmds = tx.clone();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = cmds.send(In::Cmd(l.trim().to_string()));
        }
        std::process::exit(0); // the app is gone (even if a model is still loading)
    });
    let lib: &'static Lib = Box::leak(Box::new(Lib::open(&dir().join("bin"))?));
    super::orders::start(print);
    let mut ears = Ears::new(lib, |mut v| {
        // what it comes to, as the small model reads it: a few milliseconds
        if v["ev"] == "heard" {
            let mut steps = super::orders::read(v["text"].as_str().unwrap_or_default());
            if let Some(o) = v["other"].as_str().filter(|o| !o.is_empty()) {
                super::orders::doubt(&mut steps, &super::orders::read(o));
            }
            v["steps"] = json!(steps);
        }
        print(v);
    })?;
    print(json!({ "ev": "ready" }));
    let (mut mic, mut wake): (Option<Mic>, bool) = (None, false);
    loop {
        let first = match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(i) => Some(i),
            Err(RecvTimeoutError::Timeout) => None,
            Err(_) => return Ok(()),
        };
        // a recogniser just ran: everything that came meanwhile is heard in one go
        let mut audio: Vec<f32> = Vec::new();
        for i in first.into_iter().chain(rx.try_iter()) {
            if let In::Audio(a) = &i {
                audio.extend_from_slice(a);
                continue;
            }
            if !audio.is_empty() {
                ears.hear(&std::mem::take(&mut audio));
            }
            match i {
                In::Gap => ears.gap(),
                In::Cmd(c) => match c.split_once(' ').unwrap_or((&c, "")) {
                    ("wake", v) => wake = v == "on",
                    ("hold", _) => {
                        mic.get_or_insert_with(|| Mic::open(tx.clone()));
                        ears.hold();
                    }
                    ("up", _) => ears.up(),
                    ("release", _) => ears.release(wake),
                    ("again", v) => ears.again(v.parse().unwrap_or(0.0)),
                    ("bye", _) if ears.mode != Mode::Waiting => ears.leave_now(),
                    _ => {}
                },
                In::Audio(_) => {}
            }
        }
        if !audio.is_empty() {
            ears.hear(&audio);
        }
        ears.rest(REST);
        let want = wake || ears.mode != Mode::Waiting;
        if want && mic.is_none() {
            mic = Some(Mic::open(tx.clone()));
        } else if !want && mic.is_some() {
            mic = None; // Windows' microphone icon goes away with it
            ears.gap();
        }
    }
}

/// What each sound file comes to, as the listener tells the app: its first request, if he was called.
#[cfg(test)]
pub(super) fn hear_files(files: &[PathBuf]) -> Vec<Option<Value>> {
    let lib: &'static Lib = Box::leak(Box::new(Lib::open(&dir().join("bin")).unwrap()));
    super::orders::start(|_| {});
    let got = std::cell::RefCell::new(None);
    let mut ears = Ears::new(lib, |v| {
        if v["ev"] == "heard" && got.borrow().is_none() {
            *got.borrow_mut() = Some(v);
        }
    })
    .unwrap();
    files
        .iter()
        .map(|f| {
            ears.mode = Mode::Waiting;
            ears.gap();
            ears.floor = -50.0;
            tests::wav(f).chunks(RATE / 50).for_each(|c| ears.hear(c));
            let mut v = got.borrow_mut().take()?;
            v["steps"] = json!(super::orders::read(v["text"].as_str().unwrap_or_default()));
            Some(v)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn knows_when_more_is_coming() {
        for t in ["search YouTube for", "open", "play", "set a timer for", "can you"] {
            assert!(unfinished(t), "{t}");
        }
        for t in ["open Chrome", "search YouTube for cats", "turn it on", "mute", "what time is it"] {
            assert!(!unfinished(t), "{t}");
        }
        assert_eq!(agreed("find the inverse", "find the invoice from"), "find the");
        assert_eq!(agreed("at Nine", "at nine, to"), "at nine,");
        assert_eq!(agreed("", "open") + &agreed("open", ""), "");
        assert_eq!(joined("", " open "), "open");
        assert_eq!(joined("open Chrome", "and mute"), "open Chrome and mute");
        assert!(noise("Uh.") && noise("") && !noise("5") && !noise("stop"));
    }

    #[test]
    fn slower_is_longer_at_the_same_pitch() {
        let a: Vec<f32> = (0..RATE).map(|i| (std::f32::consts::TAU * 200.0 * i as f32 / RATE as f32).sin() * 0.5).collect();
        let b = slower(&a, SLOWER);
        assert!((b.len() as f32 / a.len() as f32 - SLOWER).abs() < 0.05, "{}", b.len());
        let mid = &b[RATE / 4..RATE + RATE / 4];
        let ups = mid.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        assert!((196..=204).contains(&ups), "{ups}");
        let peak = mid.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((0.45..0.55).contains(&peak), "{peak}");
        assert_eq!(slower(&[0.1; 100], SLOWER).len(), 100);
        assert!(slower(&vec![0.0; RATE], SLOWER).iter().all(|x| *x == 0.0));
    }

    fn cpu() -> f32 {
        use windows::Win32::Foundation::FILETIME;
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let mut f = [FILETIME::default(); 4];
        let [a, b, c, d] = &mut f;
        unsafe { GetProcessTimes(GetCurrentProcess(), a, b, c, d).unwrap() };
        let s = |x: &FILETIME| (((x.dwHighDateTime as u64) << 32) + x.dwLowDateTime as u64) as f32 / 1e7;
        s(&f[2]) + s(&f[3])
    }
    /// What one look for his name costs, by recogniser and threads (EARS_WAV: some talk):
    /// cargo test --release ears::tests::cost -- --ignored --nocapture
    #[test]
    #[ignore]
    fn cost() {
        let a = wav(&PathBuf::from(std::env::var("EARS_WAV").unwrap()));
        let lib: &'static Lib = Box::leak(Box::new(Lib::open(&dir().join("bin")).unwrap()));
        for good in [false, true] {
            for th in [1, 2, 4] {
                // (the quick one always takes one thread)
                if !good && th > 1 {
                    continue;
                }
                let m: Box<dyn Fn(&[f32]) -> String> = if good {
                    let m = lib.parakeet(&dir().join("good"), th).unwrap();
                    Box::new(move |a| m.text(a))
                } else {
                    let m = Tiny::open(&dir().join("fast").join(FAST_MODEL)).unwrap();
                    Box::new(move |a| m.text(a))
                };
                m(&a[..RATE]);
                std::thread::sleep(Duration::from_millis(500));
                let (c, t) = (cpu(), Instant::now());
                for i in 0..20 {
                    m(&a[i * n(2.0)..i * n(2.0) + n(2.3)]);
                }
                println!("COST {} {th} threads: {:.0} ms, {:.0} ms of processor", if good { "good" } else { "fast" }, t.elapsed().as_millis() as f32 / 20.0, (cpu() - c) * 50.0);
            }
        }
    }

    /// Whole conversations (EARS_SESS: a folder with truth.json, see the events in it), fed like
    /// the microphone does, with the app answering each request after a second:
    /// cargo test --release ears::tests::sessions -- --ignored --nocapture
    #[test]
    #[ignore]
    fn sessions() {
        let root = PathBuf::from(std::env::var("EARS_SESS").unwrap());
        let only = std::env::var("EARS_ONLY").unwrap_or_default();
        let show = std::env::var("EARS_SHOW").is_ok();
        let truth: Value = serde_json::from_slice(&std::fs::read(root.join("truth.json")).unwrap()).unwrap();
        let lib: &'static Lib = Box::leak(Box::new(Lib::open(&dir().join("bin")).unwrap()));
        let events = RefCell::new(Vec::<(f32, Value)>::new());
        let now = Cell::new(0.0f32);
        let mut ears = Ears::new(lib, |v| {
            if v["ev"] != "level" {
                events.borrow_mut().push((now.get(), v));
            }
        })
        .unwrap();
        let mut out = std::io::BufWriter::new(std::fs::File::create(root.join(format!("result-{}.jsonl", if only.is_empty() { "all" } else { &only }))).unwrap());
        for f in truth["files"].as_array().unwrap().iter().filter(|f| f["file"].as_str().unwrap().starts_with(only.as_str())) {
            let a = wav(&root.join(f["file"].as_str().unwrap()));
            ears.mode = Mode::Waiting;
            ears.gap();
            ears.floor = -50.0;
            events.borrow_mut().clear();
            let (mut answered, mut due, mut spent) = (0, None::<f32>, 0.0f32);
            for (i, c) in a.chunks(RATE / 50).enumerate() {
                now.set(i as f32 / 50.0);
                let t = Instant::now();
                ears.hear(c);
                spent += t.elapsed().as_secs_f32();
                if events.borrow().iter().filter(|e| e.1["ev"] == "heard").count() > answered {
                    answered += 1;
                    due = Some(now.get() + 1.0);
                }
                if due.is_some_and(|d| now.get() >= d) {
                    due = None;
                    ears.again(0.0);
                }
            }
            let ev: Vec<Value> = events.borrow().iter().map(|(t, v)| json!({ "t": t, "e": v })).collect();
            if show {
                println!("{}\n  want {}\n  got  {}", f["file"], f["events"], ev.iter().filter(|e| !["think", "listen"].contains(&e["e"]["ev"].as_str().unwrap())).map(|e| format!("{:.1}:{}{}", e["t"].as_f64().unwrap(), e["e"]["ev"].as_str().unwrap(), e["e"]["text"].as_str().map(|t| format!(" “{t}”")).unwrap_or_default())).collect::<Vec<_>>().join("  "));
            }
            writeln!(out, "{}", json!({ "file": f["file"], "secs": a.len() as f32 / RATE as f32, "spent": spent, "got": ev })).unwrap();
        }
    }
    thread_local! {
        /// the way it was: nothing is read until the key is up
        pub static NO_EARLY: Cell<bool> = const { Cell::new(false) };
    }
    /// Hold to talk, for each .wav in EARS_HELD: what's heard, and how long after the key came up, read
    /// early and not.
    #[test]
    #[ignore]
    fn held() {
        let lib: &'static Lib = Box::leak(Box::new(Lib::open(&dir().join("bin")).unwrap()));
        let mut files: Vec<PathBuf> = std::fs::read_dir(std::env::var("EARS_HELD").unwrap()).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
        files.sort();
        let got = RefCell::new(String::new());
        let mut ears = Ears::new(lib, |v| {
            if v["ev"] == "heard" {
                *got.borrow_mut() = v["text"].as_str().unwrap_or_default().to_string();
            }
        })
        .unwrap();
        for f in &files {
            let mut texts = Vec::new();
            for early in [false, true] {
                // the last word, 0.15 s to let go of the key, 0.25 s till that counts (voice.rs)
                let mut a = vec![0.0; n(0.3)];
                a.extend(wav(f));
                // (a voice made by the PC ends in silence)
                a.truncate(a.iter().rposition(|x| x.abs() > 0.01).map_or(0, |i| i + 1));
                a.resize(a.len() + n(0.4), 0.0);
                ears.mode = Mode::Waiting;
                ears.gap();
                ears.hold();
                NO_EARLY.set(!early);
                // a clock that goes on while it reads: what's said meanwhile is heard in one go, as in listen()
                let (mut at, mut reads, mut heard) = (0.0f32, 0, 0);
                let up = a.len() - n(0.25);
                while heard < a.len() {
                    at = at.max((heard + RATE / 50) as f32 / RATE as f32);
                    let to = n(at).min(if heard < up { up } else { a.len() });
                    let (t, was) = (Instant::now(), ears.early.as_ref().map(|e| e.0));
                    ears.hear(&a[heard..to]);
                    if to == up {
                        ears.up();
                    }
                    heard = to;
                    if ears.early.as_ref().map(|e| e.0) != was {
                        reads += 1;
                        at += t.elapsed().as_secs_f32();
                    }
                }
                let t = Instant::now();
                ears.release(false);
                let done = at + t.elapsed().as_secs_f32();
                println!("{} {}: “{}” {:.2} s after the key counted as up, {reads} early", f.file_stem().unwrap().to_string_lossy(), if early { "early" } else { "before" }, got.borrow(), done - a.len() as f32 / RATE as f32);
                texts.push(got.borrow().clone());
            }
            // ("nine" may be written "9")
            assert_eq!(texts[0].split(' ').count(), texts[1].split(' ').count());
        }
    }
    /// "Hey buddy, …" for each .wav in EARS_HELD, with a clock that goes on while he reads: what's heard
    /// and how long after the last word, with the live words and without; and how those came in.
    #[test]
    #[ignore]
    fn as_you_speak() {
        let lib: &'static Lib = Box::leak(Box::new(Lib::open(&dir().join("bin")).unwrap()));
        super::super::orders::start(|_| {});
        let mut files: Vec<PathBuf> = std::fs::read_dir(std::env::var("EARS_HELD").unwrap()).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
        files.sort();
        let (clock, got) = (Cell::new((Instant::now(), 0.0f32)), RefCell::new(Vec::<(f32, Value)>::new()));
        let now = || clock.get().1 + clock.get().0.elapsed().as_secs_f32();
        // EARS_MIND=1: in real time, with Deskbud Mind reading the screen beside it; 0: only when it's asked
        let mind = std::env::var("EARS_MIND").ok();
        let nth = Cell::new(std::process::id() as usize % 9000);
        let mut ears = Ears::new(lib, |v| {
            if v["ev"] != "level" {
                if mind.as_deref() == Some("1") && v["ev"] != "heard" {
                    super::super::mind::drill(v["ev"].as_str().unwrap(), nth.get(), "");
                }
                got.borrow_mut().push((now(), v));
            }
        })
        .unwrap();
        for f in &files {
            let mut a = vec![0.0; n(0.5)];
            a.extend(wav(f));
            let last = a.iter().rposition(|x| x.abs() > 0.02).unwrap_or(0);
            a.truncate(last + 1);
            a.resize(last + n(4.0), 0.0);
            let end = last as f32 / RATE as f32;
            for live in [false, true].into_iter().filter(|l| *l || std::env::var("EARS_NOW").is_err()) {
                NO_EARLY.set(!live);
                ears.mode = Mode::Waiting;
                ears.gap();
                ears.floor = -50.0;
                got.borrow_mut().clear();
                let (mut fed, mut at, mut spent) = (0, 0.0f32, 0.0f32);
                while fed < a.len() && !got.borrow().iter().any(|e| e.1["ev"] == "heard") {
                    if mind.is_some() {
                        std::thread::sleep(Duration::from_secs_f32(((fed + RATE / 50) as f32 / RATE as f32 - at).max(0.0)));
                    }
                    at = at.max((fed + RATE / 50) as f32 / RATE as f32);
                    let to = n(at).min(a.len());
                    clock.set((Instant::now(), at));
                    ears.hear(&a[fed..to]);
                    let took = clock.get().0.elapsed().as_secs_f32();
                    at += took;
                    spent += took;
                    fed = to;
                }
                let g = got.borrow();
                let heard = g.iter().find(|e| e.1["ev"] == "heard");
                // (what was really said, in a .txt beside it: did it come to the same?)
                let jobs = |t: &str| super::super::orders::read(t).iter().map(|s| format!("{} {}", s.intent, s.slots.iter().map(|x| plain(&x.1)).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>().join(" + ");
                let text = heard.map_or("-", |h| h.1["text"].as_str().unwrap());
                let truth = std::fs::read_to_string(f.with_extension("txt")).unwrap_or_default();
                let how = if heard.is_some_and(|h| h.1["ms"] == 0) { "quick" } else { "good" };
                println!("SPEAK {}\t{}\t{:.1}\t{:.2}\t{:.2}\t{text}\t{how}\t{}\t{}\t{truth}", f.file_stem().unwrap().to_string_lossy(), if live { "live" } else { "before" }, end, heard.map_or(99.0, |h| h.0 - end), spent, jobs(text), jobs(&truth));
                if let (true, Some(h)) = (mind.is_some(), heard) {
                    let took = super::super::mind::drill("heard", nth.get(), text).unwrap_or_default().as_secs_f32();
                    println!("MIND {}\t{:.2}\t{took:.2}\t{:.2}\t{text}", f.file_stem().unwrap().to_string_lossy(), h.0 - end, h.0 - end + took);
                }
                nth.set(nth.get() + 1);
                for (t, v) in g.iter().filter(|e| ["hears", "hold", "unsure"].contains(&e.1["ev"].as_str().unwrap())) {
                    println!("    {t:.2} {}", v["text"].as_str().map_or(format!("[{}]", v["ev"].as_str().unwrap()), String::from));
                }
            }
        }
        NO_EARLY.set(false);
    }
    /// What this process has for itself, in MB.
    fn mine() -> u64 {
        let q = format!("(Get-Process -Id {}).PrivateMemorySize64 / 1MB", std::process::id());
        let o = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &q]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).trim().replace(',', ".").parse::<f64>().unwrap_or(0.0) as u64
    }
    /// The first call after the accurate recogniser was loaded afresh, and right while it is, in real
    /// time, for each .wav in EARS_COLD: heard as well and as soon as when it never left? And its size
    /// before and after.
    #[test]
    #[ignore]
    fn after_a_rest() {
        let lib: &'static Lib = Box::leak(Box::new(Lib::open(&dir().join("bin")).unwrap()));
        super::super::orders::start(|_| {});
        let mut files: Vec<PathBuf> = std::fs::read_dir(std::env::var("EARS_COLD").unwrap()).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
        files.sort();
        let (start, got) = (Cell::new(Instant::now()), RefCell::new(Vec::<(f32, Value)>::new()));
        let mut ears = Ears::new(lib, |v| {
            if ["wake", "heard"].contains(&v["ev"].as_str().unwrap()) {
                got.borrow_mut().push((start.get().elapsed().as_secs_f32(), v));
            }
        })
        .unwrap();
        let fresh = mine();
        let long: Vec<f32> = files.iter().flat_map(|f| wav(f)).cycle().take(n(30.0)).collect();
        ears.read(&long);
        let grown = mine();
        ears.good.used = Instant::now();
        ears.rest(REST);
        assert!(ears.good.now.is_some()); // not yet
        ears.rest(Duration::ZERO);
        let t = Instant::now();
        while ears.good.now.is_none() {
            std::thread::sleep(Duration::from_millis(20));
            ears.rest(REST);
        }
        println!("SIZE fresh {fresh} MB, after 30 s of talk {grown} MB, loaded afresh {} MB (in {:.1} s)", mine(), t.elapsed().as_secs_f32());
        ears.rest(Duration::ZERO);
        assert!(ears.good.now.is_some()); // nothing to give back: left alone
        for f in &files {
            let mut a = vec![0.0; n(0.5)];
            a.extend(wav(f));
            let last = a.iter().rposition(|x| x.abs() > 0.02).unwrap_or(0);
            a.truncate(last + 1);
            a.resize(last + n(5.0), 0.0);
            let mut texts = Vec::new();
            for how in ["there", "afresh", "loading"] {
                ears.mode = Mode::Waiting;
                ears.gap();
                ears.floor = -50.0;
                ears.good.get();
                if how != "there" {
                    ears.good.longest = n(LONG) + 1;
                    ears.rest(Duration::ZERO);
                    assert!(ears.good.now.is_none());
                }
                if how == "afresh" {
                    ears.good.arrive();
                }
                got.borrow_mut().clear();
                start.set(Instant::now());
                let mut fed = 0;
                while fed < a.len() && !got.borrow().iter().any(|e| e.1["ev"] == "heard") {
                    let to = n(start.get().elapsed().as_secs_f32()).min(a.len());
                    if to < fed + RATE / 50 && to < a.len() {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    ears.hear(&a[fed..to]);
                    fed = to;
                }
                let end = last as f32 / RATE as f32;
                let at = |ev: &str| got.borrow().iter().find(|e| e.1["ev"] == ev).map(|e| (e.0 - end, e.1["text"].as_str().unwrap_or_default().to_string()));
                let (wake, heard) = (at("wake"), at("heard"));
                println!("REST {}\t{}\t{:.1}\t{:.2}\t{:.2}\t{}", f.file_stem().unwrap().to_string_lossy(), how, end - 0.5, wake.map_or(99.0, |w| w.0), heard.as_ref().map_or(99.0, |h| h.0), heard.as_ref().map_or("-", |h| &h.1));
                texts.push(heard.map(|h| h.1));
                assert_eq!(texts[0], *texts.last().unwrap());
            }
        }
    }
    /// A long request (EARS_LONG, "Hey buddy, …" for 15 seconds or more), as it goes in the app: he
    /// answers, goes back to waiting, people talk on (EARS_ROOM), and the accurate recogniser still
    /// gives its extra memory back.
    #[test]
    #[ignore]
    fn small_again() {
        let lib: &'static Lib = Box::leak(Box::new(Lib::open(&dir().join("bin")).unwrap()));
        super::super::orders::start(|_| {});
        let heard = RefCell::new(None);
        let mut ears = Ears::new(lib, |v| {
            if v["ev"] == "heard" {
                *heard.borrow_mut() = Some(v["text"].to_string());
            }
        })
        .unwrap();
        let mut a = vec![0.0; n(0.5)];
        a.extend(wav(&PathBuf::from(std::env::var("EARS_LONG").unwrap())));
        a.resize(a.len() + n(3.0), 0.0);
        for c in a.chunks(n(0.1)) {
            ears.hear(c);
            ears.rest(REST);
        }
        println!("SMALL heard {}", heard.borrow().as_deref().unwrap_or("nothing"));
        let grown = mine();
        ears.again(0.0);
        for c in vec![0.0; n(STAY + 4.0)].chunks(n(0.1)) {
            ears.hear(c);
            ears.rest(REST);
        }
        assert!(ears.mode == Mode::Waiting && ears.good.now.is_some());
        let left = Instant::now();
        let room = wav(&PathBuf::from(std::env::var("EARS_ROOM").unwrap()));
        let mut fresh = None;
        // (in real time)
        for c in room.chunks(n(0.1)).cycle() {
            let t = Instant::now();
            ears.hear(c);
            ears.rest(REST);
            if ears.good.now.is_none() && fresh.is_none() {
                fresh = Some(left.elapsed());
            } else if fresh.is_some() && ears.good.now.is_some() || left.elapsed() > REST * 3 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100).saturating_sub(t.elapsed()));
        }
        println!("SMALL {grown} MB after the request, loaded afresh {:?} after he went, {} MB then", fresh, mine());
        assert!(fresh.is_some_and(|f| f >= REST - Duration::from_secs(1)));
    }
    /// What the recogniser writes for each sound file in a folder (EARS_WAVS), in heard.tsv there:
    /// its mistakes are what the small order model has to live with (ml/orders/mishear.py).
    #[test]
    #[ignore]
    fn writes_down() {
        use std::io::Write;
        let root = PathBuf::from(std::env::var("EARS_WAVS").unwrap());
        let lib: &'static Lib = Box::leak(Box::new(Lib::open(&dir().join("bin")).unwrap()));
        let asr = lib.parakeet(&dir().join("good"), 4).unwrap();
        let done = std::fs::read_to_string(root.join("heard.tsv")).unwrap_or_default().lines().count();
        let mut out = std::fs::OpenOptions::new().create(true).append(true).open(root.join("heard.tsv")).unwrap();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
        files.sort();
        for f in files.iter().skip(done) {
            // (EARS_SLOWER=1: as it was said)
            let by = std::env::var("EARS_SLOWER").ok().and_then(|v| v.parse().ok()).unwrap_or(SLOWER);
            let a = wav(f);
            let a = padded(if by > 1.0 { slower(&a, by) } else { a });
            writeln!(out, "{}\t{}", f.file_stem().unwrap().to_string_lossy(), asr.text(&a).replace(['\t', '\n'], " ").trim()).unwrap();
        }
    }
    pub fn wav(p: &std::path::Path) -> Vec<f32> {
        let b = std::fs::read(p).unwrap();
        let i = b.windows(4).position(|w| w == b"data").unwrap() + 8;
        b[i..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("noise", |t| { let _ = noise(t); }),
            ("unfinished", |t| { let _ = unfinished(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
