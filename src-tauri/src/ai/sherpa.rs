//! sherpa-onnx (speech recognition, Apache-2.0), loaded from its DLL when it's wanted: Deskbud
//! itself doesn't link it, so nobody who leaves voice off carries it. Only what ears.rs uses.
//! The structs mirror the C API of v2.0.4 field for field (sherpa-onnx-sys 2.0.4): a different DLL
//! version needs these checked again, so `Lib::open` refuses any other.
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_float, c_void};
use std::path::Path;

type P = *const c_char;
const VERSION: &str = "2.0.4";

#[repr(C)]
struct Feat { rate: i32, dim: i32 }
#[repr(C)]
struct Whisper { encoder: P, decoder: P, language: P, task: P, tail: i32, token_ts: i32, seg_ts: i32 }
#[repr(C)]
struct Moonshine { pre: P, encoder: P, uncached: P, cached: P, merged: P }
#[repr(C)]
struct Canary { encoder: P, decoder: P, src: P, tgt: P, pnc: i32 }
#[repr(C)]
struct FunAsr { enc: P, llm: P, emb: P, tok: P, sys: P, user: P, max_new: i32, temp: c_float, top_p: c_float, seed: i32, lang: P, itn: i32, hot: P }
#[repr(C)]
struct Qwen { conv: P, enc: P, dec: P, tok: P, max_total: i32, max_new: i32, temp: c_float, top_p: c_float, seed: i32, hot: P }
#[repr(C)]
struct Cohere { enc: P, dec: P, lang: P, punct: i32, itn: i32 }
#[repr(C)]
struct Sense { model: P, language: P, itn: i32 }
#[repr(C)]
struct Model {
    transducer: [P; 3],
    paraformer: P,
    nemo_ctc: P,
    whisper: Whisper,
    tdnn: P,
    tokens: P,
    threads: i32,
    debug: i32,
    provider: P,
    model_type: P,
    modeling_unit: P,
    bpe_vocab: P,
    telespeech: P,
    sense_voice: Sense,
    moonshine: Moonshine,
    fire_red: [P; 2],
    dolphin: P,
    zipformer_ctc: P,
    canary: Canary,
    wenet_ctc: P,
    omnilingual: P,
    medasr: P,
    funasr: FunAsr,
    fire_red_ctc: P,
    qwen3: Qwen,
    cohere: Cohere,
    w2v_bert: P,
    kaldi: P,
}
#[repr(C)]
struct Lm { model: P, scale: c_float }
#[repr(C)]
struct Fst { graph: P, max_active: i32 }
#[repr(C)]
struct Config {
    feat: Feat,
    model: Model,
    lm: Lm,
    decoding: P,
    max_active_paths: i32,
    hotwords_file: P,
    hotwords_score: c_float,
    rule_fsts: P,
    rule_fars: P,
    blank_penalty: c_float,
    hr: [P; 3],
    ctc_fst: Fst,
}
#[repr(C)]
struct Silero { model: P, threshold: c_float, min_silence: c_float, min_speech: c_float, window: i32, max_speech: c_float }
#[repr(C)]
struct VadConfig { silero: Silero, rate: i32, threads: i32, provider: P, debug: i32, ten: Silero }

macro_rules! api {
    ($($f:ident: $sym:literal fn($($a:ty),*) $(-> $r:ty)?;)*) => {
        struct Api { $($f: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
        impl Api {
            unsafe fn load(h: windows::Win32::Foundation::HMODULE) -> Result<Api, String> {
                Ok(Api { $($f: {
                    let p = windows::Win32::System::LibraryLoader::GetProcAddress(h, windows::core::PCSTR(concat!($sym, "\0").as_ptr())).ok_or(concat!("missing ", $sym))?;
                    std::mem::transmute::<_, unsafe extern "C" fn($($a),*) $(-> $r)?>(p)
                },)* })
            }
        }
    };
}
api! {
    version: "SherpaOnnxGetVersionStr" fn() -> P;
    rec_new: "SherpaOnnxCreateOfflineRecognizer" fn(*const Config) -> *const c_void;
    st_new: "SherpaOnnxCreateOfflineStream" fn(*const c_void) -> *const c_void;
    st_free: "SherpaOnnxDestroyOfflineStream" fn(*const c_void);
    st_wave: "SherpaOnnxAcceptWaveformOffline" fn(*const c_void, i32, *const f32, i32);
    rec_free: "SherpaOnnxDestroyOfflineRecognizer" fn(*const c_void);
    decode: "SherpaOnnxDecodeOfflineStream" fn(*const c_void, *const c_void);
    json: "SherpaOnnxGetOfflineStreamResultAsJson" fn(*const c_void) -> P;
    json_free: "SherpaOnnxDestroyOfflineStreamResultJson" fn(P);
    vad_new: "SherpaOnnxCreateVoiceActivityDetector" fn(*const VadConfig, c_float) -> *const c_void;
    vad_wave: "SherpaOnnxVoiceActivityDetectorAcceptWaveform" fn(*const c_void, *const f32, i32);
    vad_on: "SherpaOnnxVoiceActivityDetectorDetected" fn(*const c_void) -> i32;
    vad_clear: "SherpaOnnxVoiceActivityDetectorClear" fn(*const c_void);
    vad_reset: "SherpaOnnxVoiceActivityDetectorReset" fn(*const c_void);
}

/// The DLL and its functions. Never unloaded: its process ends with it.
pub struct Lib(Api);

/// A C string that lives as long as the process (a handful of paths each time a model is loaded).
fn c(s: impl AsRef<str>) -> P {
    CString::new(s.as_ref()).unwrap_or_default().into_raw()
}
fn path(dir: &Path, name: &str) -> P {
    c(dir.join(name).to_string_lossy())
}

const HOT: &[&str] = &[
    "open", "close", "clear", "delete", "undo", "redo", "type", "write", "select", "scroll", "minimize", "maximize", "mute", "unmute", "search YouTube", "YouTube", "Chrome", "Notepad", "VS Code", "WhatsApp", "Outlook", "Excel", "Teams", "Spotify", "Settings", "Telegram", "PowerPoint", "File Explorer", "Gmail", "Claude Code", "close this tab", "new tab", "clear all the text", "delete everything", "new line", "select all", "undo that", "next line", "next sentence", "last sentence", "pause the music", "skip the ad", "lofi", "rephrase this", "rephrase it", "rewrite this", "make it polite", "make it shorter", "fix the grammar", "thanks",
];
/// The words to lean towards, and the recogniser's own pieces of words the way it wants them for
/// that, as files next to the model. None (it can't write there): it does without.
fn hotwords(dir: &Path) -> Option<(P, P)> {
    let vocab: String = std::fs::read_to_string(dir.join("tokens.txt")).ok()?.lines().filter_map(|l| l.rsplit_once(' ')).filter(|(w, _)| !w.starts_with('<')).map(|(w, i)| format!("{w}\t-{i}\n")).collect();
    let keep = |name: &str, text: String| {
        let p = dir.join(name);
        (std::fs::read_to_string(&p).is_ok_and(|t| t == text) || std::fs::write(&p, text).is_ok()).then(|| path(dir, name))
    };
    Some((keep("hot.txt", HOT.join("\n") + "\n")?, keep("bpe.vocab", vocab)?))
}

/// The threads of a model spin while they wait for each other: 4.2 s of processor for a look at 2.3 s
/// of talk that takes 0.8 s on one thread, and all day long when there's a meeting next door
/// (2026-12-23). The engine takes this only from a file. None (it can't be written): it spins.
fn patient(dir: &Path) -> Option<P> {
    let p = dir.join("cpu.cfg");
    let text = "SessionConfig.session.intra_op.allow_spinning=0\n";
    (std::fs::read_to_string(&p).is_ok_and(|t| t == text) || std::fs::write(&p, text).is_ok()).then(|| c(format!("cpu:{}", p.to_string_lossy())))
}

impl Lib {
    /// `dir` holds sherpa-onnx-c-api.dll and onnxruntime.dll.
    pub fn open(dir: &Path) -> Result<Lib, String> {
        use windows::core::HSTRING;
        use windows::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};
        unsafe {
            // Windows has an (older) onnxruntime.dll of its own in System32: load ours first, by path
            for n in ["onnxruntime.dll", "sherpa-onnx-c-api.dll"] {
                let h = LoadLibraryExW(&HSTRING::from(dir.join(n).as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH).map_err(|e| format!("{n}: {}", e.message()))?;
                if n.starts_with("sherpa") {
                    let api = Api::load(h)?;
                    let v = CStr::from_ptr((api.version)()).to_string_lossy().to_string();
                    if v != VERSION {
                        return Err(format!("sherpa-onnx {v}, not {VERSION}"));
                    }
                    return Ok(Lib(api));
                }
            }
        }
        Err("not loaded".into())
    }

    fn recognizer(&self, dir: &Path, threads: i32, tokens: P, set: impl FnOnce(&mut Config)) -> Result<Asr<'_>, String> {
        // every field left out is null or 0, which the C API reads as "the default"
        let mut k: Config = unsafe { std::mem::zeroed() };
        k.feat = Feat { rate: 16000, dim: 80 };
        k.model.tokens = tokens;
        k.model.threads = threads;
        k.model.provider = patient(dir).unwrap_or_else(|| c("cpu"));
        k.decoding = c("greedy_search");
        set(&mut k);
        let r = unsafe { (self.0.rec_new)(&k) };
        if r.is_null() { Err("the speech model didn't load".into()) } else { Ok(Asr { api: &self.0, r }) }
    }

    /// Moonshine v2 (encoder + merged decoder).
    pub fn moonshine(&self, dir: &Path, threads: i32) -> Result<Asr<'_>, String> {
        self.recognizer(dir, threads, path(dir, "tokens.txt"), |k| {
            let m = &mut k.model;
            m.moonshine.encoder = path(dir, "encoder_model.ort");
            m.moonshine.merged = path(dir, "decoder_model_merged.ort");
        })
    }

    /// NVIDIA Parakeet TDT (a NeMo transducer), leaning a little towards what people say to him
    /// (exactly right on 86% of spoken commands, 80% without it and the silence in ears.rs;
    /// measured 2026-12-16 on 152 clips). A score of 2 and up makes it repeat itself.
    pub fn parakeet(&self, dir: &Path, threads: i32) -> Result<Asr<'_>, String> {
        self.recognizer(dir, threads, path(dir, "tokens.txt"), |k| {
            if let Some((hot, vocab)) = hotwords(dir) {
                k.decoding = c("modified_beam_search");
                k.max_active_paths = 4;
                k.hotwords_file = hot;
                k.hotwords_score = 1.0;
                k.model.modeling_unit = c("bpe");
                k.model.bpe_vocab = vocab;
            }
            let m = &mut k.model;
            m.transducer = [path(dir, "encoder.int8.onnx"), path(dir, "decoder.int8.onnx"), path(dir, "joiner.int8.onnx")];
            m.model_type = c("nemo_transducer");
        })
    }

    /// Silero: is someone speaking?
    pub fn vad(&self, file: &Path) -> Result<Vad<'_>, String> {
        let mut k: VadConfig = unsafe { std::mem::zeroed() };
        k.silero = Silero { model: c(file.to_string_lossy()), threshold: 0.45, min_silence: 0.25, min_speech: 0.08, window: 512, max_speech: 30.0 };
        k.rate = 16000;
        k.threads = 1;
        k.provider = c("cpu");
        let v = unsafe { (self.0.vad_new)(&k, 35.0) };
        if v.is_null() { Err("the voice detector didn't load".into()) } else { Ok(Vad { api: &self.0, v }) }
    }
}

pub struct Asr<'a> { api: &'a Api, r: *const c_void }
// (it isn't tied to the thread that made it, and only one at a time has it)
unsafe impl Send for Asr<'_> {}
impl Drop for Asr<'_> {
    fn drop(&mut self) {
        unsafe { (self.api.rec_free)(self.r) }
    }
}
impl Asr<'_> {
    /// 16 kHz mono in, the words out.
    pub fn text(&self, samples: &[f32]) -> String {
        unsafe {
            let s = (self.api.st_new)(self.r);
            (self.api.st_wave)(s, 16000, samples.as_ptr(), samples.len() as i32);
            (self.api.decode)(self.r, s);
            let j = (self.api.json)(s);
            let t = if j.is_null() { String::new() } else {
                let v: serde_json::Value = serde_json::from_slice(CStr::from_ptr(j).to_bytes()).unwrap_or_default();
                (self.api.json_free)(j);
                v["text"].as_str().unwrap_or_default().trim().to_string()
            };
            (self.api.st_free)(s);
            t
        }
    }
}

pub struct Vad<'a> { api: &'a Api, v: *const c_void }
impl Vad<'_> {
    pub fn push(&self, samples: &[f32]) -> bool {
        unsafe {
            (self.api.vad_wave)(self.v, samples.as_ptr(), samples.len() as i32);
            (self.api.vad_clear)(self.v); // the segments it cuts aren't used, only "speaking now"
            (self.api.vad_on)(self.v) != 0
        }
    }
    pub fn reset(&self) {
        unsafe { (self.api.vad_reset)(self.v) }
    }
}
