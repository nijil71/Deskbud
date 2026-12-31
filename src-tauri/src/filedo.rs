//! "Drop it, say it": files dropped on him and one line that says how they should end up. "Merge these,
//! under 2 MB", "just pages 3 to 5", "600x600 under 100 KB". You say the result, not the steps: he works
//! those out, does them here on the PC, checks the file really is what you asked for, and saves a copy
//! next to the original. Nothing is ever overwritten.
//!
//! `understand` reads the common wordings with no model, and only when it knows every word in the line:
//! one it doesn't know ("don't", "except the logo") means it hasn't understood. Then Deskbud Mind gets
//! it (ai/mind.rs `file_want`), and what that says must fit the line too (`fits`).
use crate::{convert, pdf};
use image::DynamicImage;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use crate::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Want {
    /// all of them in one file
    pub one: bool,
    /// "3-5,8,last": these pages…
    pub pages: String,
    /// …taken out, instead of kept
    pub without: bool,
    /// a file for each page
    pub split: bool,
    /// degrees, clockwise
    pub turn: i32,
    /// the format: "jpg"
    pub to: String,
    pub w: u32,
    pub h: u32,
    pub percent: u32,
    /// bytes: no more than, at least
    pub most: u64,
    pub least: u64,
    /// as small as still looks good
    pub smaller: bool,
    /// seconds of a recording. `until` 0: to the end. `from` below 0: from that long before the end
    pub from: f64,
    pub until: f64,
    pub mute: bool,
    pub zip: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Pdf,
    Picture,
    Video,
    Sound,
    Doc,
    Other,
}
pub fn kind(p: &Path) -> Kind {
    let e = convert::ext_of(p);
    let e = e.as_str();
    if e == "pdf" {
        Kind::Pdf
    } else if convert::IMG_IN.contains(&e) || convert::IMG_FF_IN.contains(&e) {
        Kind::Picture
    } else if convert::VIDEO_IN.contains(&e) {
        Kind::Video
    } else if convert::AUDIO_IN.contains(&e) {
        Kind::Sound
    } else if [convert::LO_WRITER, convert::LO_CALC, convert::LO_IMPRESS].iter().any(|l| l.contains(&e)) || ["md", "html", "htm", "epub"].contains(&e) {
        Kind::Doc
    } else {
        Kind::Other
    }
}

// ------------------------------------------------------------------ understanding the line

/// Words, numbers and marks apart: "600x600px" → 600 x 600 px, "3-5" → 3 - 5, "0:30" stays.
fn tokens(t: &str) -> Vec<String> {
    let t = t.to_lowercase().replace(['×', '✕'], "x").replace(['–', '—'], "-").replace(['\'', '’'], "");
    let c: Vec<char> = t.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let s = i;
        if c[i].is_ascii_digit() {
            while i < c.len() && (c[i].is_ascii_digit() || ([':', '.', ','].contains(&c[i]) && c.get(i + 1).is_some_and(|d| d.is_ascii_digit()) && c[i - 1].is_ascii_digit())) {
                // "1,3,5" is a list; "1,5 MB" is a number
                if c[i] == ',' {
                    let mut j = i + 1;
                    while j < c.len() && c[j].is_ascii_digit() {
                        j += 1;
                    }
                    let unit: String = c[j..].iter().skip_while(|x| x.is_whitespace()).take(2).collect();
                    if !(["mb", "gb", "kb", "cm", "mm"].contains(&unit.as_str()) && (j - i) <= 3) {
                        break;
                    }
                }
                i += 1;
            }
            let w: String = c[s..i].iter().collect();
            out.push(w.replace(',', "."));
            // "3gp", "1st"
            if c.get(i).is_some_and(|x| x.is_alphabetic()) {
                let s = i;
                while i < c.len() && c[i].is_alphanumeric() && !(c[i] == 'x' && i == s) {
                    i += 1;
                }
                if i == s {
                    i += 1;
                }
                let u: String = c[s..i].iter().collect();
                if u == "gp" {
                    let n = out.pop().unwrap();
                    out.push(format!("{n}gp"));
                } else if !["st", "nd", "rd", "th"].contains(&u.as_str()) {
                    out.push(u);
                }
            }
        } else if c[i].is_alphanumeric() {
            while i < c.len() && c[i].is_alphanumeric() {
                i += 1;
            }
            out.push(c[s..i].iter().collect());
        } else {
            if ['-', '%', '<', '>', ',', '&', '+'].contains(&c[i]) {
                out.push(c[i].to_string());
            }
            i += 1;
        }
    }
    out
}

const NUMBERS: &[(&str, &str)] = &[("one", "1"), ("two", "2"), ("three", "3"), ("four", "4"), ("five", "5"), ("six", "6"), ("seven", "7"), ("eight", "8"), ("nine", "9"), ("ten", "10"), ("fifteen", "15"), ("twenty", "20"), ("thirty", "30"), ("fifty", "50"), ("hundred", "100")];

fn unit(t: &str) -> Option<u64> {
    Some(match t {
        "kb" | "kbs" | "kilobyte" | "kilobytes" | "k" => 1000,
        "mb" | "mbs" | "megabyte" | "megabytes" | "meg" | "megs" => 1_000_000,
        "gb" | "gbs" | "gigabyte" | "gigabytes" | "gig" => 1_000_000_000,
        _ => return None,
    })
}
/// "0:30" or "90" with its unit → seconds, and how many words that took.
fn clock(t: &[String]) -> Option<(f64, usize)> {
    let a = t.first()?;
    if a.contains(':') {
        return Some((a.split(':').try_fold(0.0, |s, p| Some(s * 60.0 + p.parse::<f64>().ok()?))?, 1));
    }
    let n: f64 = a.parse().ok()?;
    match t.get(1).map(|x| x.as_str()) {
        Some("s" | "sec" | "secs" | "second" | "seconds") => Some((n, 2)),
        Some("m" | "min" | "mins" | "minute" | "minutes") => match clock(&t[2..]) {
            Some((s, k)) if s < 60.0 && t.get(3).is_some_and(|x| x.starts_with('s')) => Some((n * 60.0 + s, 2 + k)),
            _ => Some((n * 60.0, 2)),
        },
        _ => None,
    }
}

/// A word for a format → what to make. The plain nouns ("pictures") stand for the usual one.
fn format(t: &str) -> Option<&'static str> {
    Some(match t {
        "pdf" | "pdfs" => "pdf",
        "jpg" | "jpeg" | "jpgs" | "jpegs" => "jpg",
        "png" | "pngs" => "png",
        "webp" => "webp",
        "bmp" => "bmp",
        "tiff" | "tif" => "tiff",
        "ico" => "ico",
        "gif" | "gifs" => "gif",
        "mp4" => "mp4",
        "mov" => "mov",
        "mkv" => "mkv",
        "webm" => "webm",
        "avi" => "avi",
        "mp3" | "mp3s" => "mp3",
        "wav" => "wav",
        "m4a" => "m4a",
        "flac" => "flac",
        "ogg" => "ogg",
        "opus" => "opus",
        "docx" => "docx",
        "xlsx" => "xlsx",
        "pptx" => "pptx",
        "odt" => "odt",
        "csv" => "csv",
        "txt" => "txt",
        "html" => "html",
        "epub" => "epub",
        _ => return None,
    })
}

/// Words that say nothing about the result on their own.
const PLAIN: &[&str] = &[
    "please", "pls", "can", "could", "you", "i", "id", "like", "want", "need", "me", "my", "the", "a", "an", "these", "those", "this", "that", "them", "it", "its", "is", "are", "be", "of", "for", "with", "in", "on",
    "and", "then", "also", "so", "make", "get", "give", "convert", "change", "save", "turn", "keep", "take", "extract", "export", "put", "do", "have", "just", "only", "all", "both", "to", "into", "as", "at", "about", "but",
    "file", "files", "document", "documents", "doc", "docs", "photo", "photos", "picture", "pictures", "pic", "pics", "image", "images", "video", "videos", "clip", "recording", "audio", "sound", "song", "scan", "scans",
    "size", "sized", "resize", "scale", "page", "pages", "new", "copy", "version", "out", "from", "up", "form", "upload", "buddy", "hey", "ok", "okay", ",", "-", "&", "+", "each", "every", "one", "single", "will", "fit", "fits",
    "exactly", "big", "result", "total", "should", "long", "now", "together", "quality", "good", "still", "care", "bit", "between", "somewhere", "around", "way", "down", "use", "send", "part", "too",
];

struct Line {
    t: Vec<String>,
    used: Vec<bool>,
}
impl Line {
    fn is(&self, i: usize, l: &[&str]) -> bool {
        self.t.get(i).is_some_and(|x| l.contains(&x.as_str()))
    }
    fn has(&self, l: &[&str]) -> bool {
        self.t.iter().any(|x| l.contains(&x.as_str()))
    }
    fn mark(&mut self, a: usize, n: usize) {
        for u in self.used.iter_mut().skip(a).take(n) {
            *u = true;
        }
    }
    /// All the places one of these words is, taken.
    fn eat(&mut self, l: &[&str]) -> bool {
        let mut any = false;
        for i in 0..self.t.len() {
            if self.is(i, l) && !self.used[i] {
                self.used[i] = true;
                any = true;
            }
        }
        any
    }
    fn num(&self, i: usize) -> Option<f64> {
        if self.used.get(i) != Some(&false) { None } else { self.t[i].parse().ok() }
    }
}

/// The result this line asks for. None: there's a word in it he doesn't know, or nothing to do.
pub fn understand(text: &str, kinds: &[Kind]) -> Option<Want> {
    if text.len() > 300 {
        return None;
    }
    let mut t = tokens(text);
    for i in 0..t.len() {
        // "one file" and "each one" aren't numbers; "two megabytes" and "page three" are
        if t[i] == "one" && !(i > 0 && ["page", "pages"].contains(&t[i - 1].as_str())) && !t.get(i + 1).is_some_and(|n| unit(n).is_some() || n.starts_with("minute")) {
            continue;
        }
        if let Some(n) = NUMBERS.iter().find(|n| n.0 == t[i]) {
            t[i] = n.1.to_string();
        }
    }
    // "the first minute" is the first 1 minute
    let mut i = 0;
    while i + 1 < t.len() {
        if ["first", "last"].contains(&t[i].as_str()) && ["minute", "second"].contains(&t[i + 1].as_str()) { t.insert(i + 1, "1".into()) }
        i += 1;
    }
    let n = t.len();
    let mut l = Line { used: vec![false; n], t };
    let mut w = Want::default();
    let all = |k: Kind| !kinds.is_empty() && kinds.iter().all(|x| *x == k);
    let media = !kinds.is_empty() && kinds.iter().all(|k| [Kind::Video, Kind::Sound].contains(k));
    let paged = kinds.iter().any(|k| [Kind::Pdf, Kind::Doc].contains(k));

    sizes(&mut l, &mut w);
    shape(&mut l, &mut w);
    if media || l.t.iter().any(|x| x.contains(':')) {
        times(&mut l, &mut w);
    }
    if paged {
        which_pages(&mut l, &mut w)?;
    }
    // turned
    for i in 0..n {
        if !l.is(i, &["rotate", "turn", "flip"]) || l.used[i] {
            continue;
        }
        let near = i + 1..n.min(i + 7);
        let deg = near.clone().find_map(|k| l.num(k).filter(|d| [90.0, 180.0, 270.0].contains(d)).map(|d| (k, d as i32)));
        let left = near.clone().find(|&k| l.is(k, &["left", "counterclockwise", "anticlockwise"]));
        let right = near.clone().find(|&k| l.is(k, &["right", "clockwise", "sideways"]));
        let over = near.clone().find(|&k| l.is(k, &["upside", "around"]) && (l.is(k + 1, &["down"]) || l.is(k, &["around"])));
        if l.is(i, &["flip"]) && over.is_none() {
            return None; // mirrored, or turned? not a thing to guess
        }
        if deg.is_none() && left.is_none() && right.is_none() && over.is_none() && l.is(i, &["turn"]) {
            continue; // "turn these into a pdf"
        }
        let d = deg.map_or(if over.is_some() { 180 } else { 90 }, |d| d.1);
        w.turn = if left.is_some() { 360 - d } else { d };
        l.used[i] = true;
        for k in [deg.map(|d| d.0), left, right, over].into_iter().flatten() {
            l.used[k] = true;
        }
        l.eat(&["degree", "degrees", "upside"]);
        break;
    }
    if w.turn != 0 { l.eat(&["sideways"]); }
    // no sound, or only the sound
    for i in 0..n {
        if !l.is(i, &["sound", "audio", "music"]) || !kinds.contains(&Kind::Video) {
            continue;
        }
        let before = i.saturating_sub(3)..i;
        if let Some(k) = before.clone().find(|&k| l.is(k, &["no", "without", "remove", "delete", "strip"])) {
            w.mute = true;
            l.used[k] = true;
        } else if before.clone().any(|k| l.is(k, &["just", "only", "extract", "get", "to", "into", "as", "save"])) || n == i + 1 && n <= 2 {
            w.to = "mp3".into();
        } else {
            return None;
        }
        l.used[i] = true;
    }
    w.mute |= l.eat(&["mute", "muted", "silent"]);
    // one file
    let joined = l.eat(&["merge", "merged", "join", "joined", "combine", "combined", "stitch"]);
    let one = joined || l.is(0, &["together"]) || (0..n).any(|i| l.is(i, &["one", "single"]) && (i + 1 == n || l.is(i + 1, &["file", "pdf", "document", ","])) && !l.is(i.wrapping_sub(1), &["each", "every"])) || (0..n).any(|i| l.is(i, &["put"]) && l.has(&["together"]));
    let apart = l.eat(&["separate", "separately", "individual", "individually", "seperate", "seperately"]);
    // the format ("to Word": what it is already, for a document that isn't sent "to" it)
    let word = |l: &Line, i: usize| l.is(i, &["word"]) && (all(Kind::Pdf) || (1..=2).any(|k| i >= k && l.is(i - k, &["to", "into", "as"])));
    for i in 0..n {
        let Some(f) = if word(&l, i) { Some("docx") } else { format(&l.t[i]) }.filter(|_| !l.used[i]) else { continue };
        let own = kinds.iter().any(|k| matches!((k, f), (Kind::Pdf, "pdf") | (Kind::Picture, "jpg" | "png" | "webp" | "bmp" | "tiff" | "gif") | (Kind::Video, "mp4" | "mov" | "mkv" | "avi" | "webm") | (Kind::Sound, "mp3" | "wav" | "m4a" | "flac" | "ogg" | "opus") | (Kind::Doc, "docx" | "xlsx" | "pptx" | "odt" | "csv" | "txt" | "html" | "epub")));
        let mut b = i;
        while b > 0 && l.is(b - 1, &["a", "an", "one", "single", "separate", "separately", "new", "the", "format", "small", "smaller"]) {
            b -= 1;
        }
        let aimed = b > 0 && l.is(b - 1, &["to", "into", "as", "in"]);
        l.used[i] = true;
        if !aimed && own {
            continue; // "merge these pdfs"
        }
        if !w.to.is_empty() && w.to != f {
            if f == "jpg" && w.to == "pdf" { continue; }
            return None;
        }
        w.to = f.into();
        if f == "pdf" && !kinds.contains(&Kind::Pdf) && kinds.len() > 1 && !apart && l.t[i] == "pdf" && all(Kind::Picture) {
            w.one = true; // "these photos to pdf": one PDF, like every such tool makes
        }
    }
    l.eat(&["format"]);
    // "each page as a picture"
    if all(Kind::Pdf) && w.to.is_empty() {
        if let Some(i) = (1..n).find(|&i| l.is(i, &["picture", "pictures", "image", "images", "photo", "photos", "pics"]) && (l.is(i - 1, &["to", "into", "as"]) || (l.is(i - 1, &["a", "an", "separate"]) && i > 1 && l.is(i - 2, &["to", "into", "as"])))) {
            w.to = "jpg".into();
            l.used[i] = true;
        }
    }
    w.one |= one;
    // apart
    let each = paged && (0..n).any(|i| l.is(i, &["each", "every"]) && l.is(i + 1, &["page"]));
    if l.eat(&["split"]) || (paged && w.to != "jpg" && w.to != "png" && (each || (apart && l.has(&["pages", "page"])))) {
        w.split = !["jpg", "png", "webp"].contains(&w.to.as_str());
        if !paged {
            return None;
        }
    }
    if w.split && !joined {
        w.one = false; // "one file for each page"
    }
    if w.to == "pdf" && all(Kind::Pdf) {
        w.to.clear();
    }
    let small = l.eat(&["compress", "compressed", "shrink", "smaller", "small", "smallest", "reduce", "reduced", "lighter", "optimize", "optimise", "less", "space"]);
    // (what fits everywhere: WhatsApp took 16 MB for years and still does for many, Discord 10 MB)
    let chat = if l.eat(&["whatsapp"]) { 16 } else if l.eat(&["discord"]) { 10 } else { 0 };
    let mail = l.eat(&["email", "emailed", "mail", "attach", "attachment"]) || chat > 0;
    if l.eat(&["enough"]) && !mail && w.most == 0 {
        return None;
    }
    if w.most == 0 && w.percent == 0 {
        if mail {
            w.most = if chat > 0 { chat * 1_000_000 } else { 18_000_000 }; // mail makes a file a third bigger on its way, and stops at 25 MB
        }
        w.smaller = small && !mail;
    }
    w.zip = l.eat(&["zip", "zipped"]);
    for i in 0..n {
        if !l.used[i] && !PLAIN.contains(&l.t[i].as_str()) {
            return None;
        }
    }
    // (both ways at once, or nothing at all: not understood)
    if w == Want::default() || (w.one && (w.split || w.to == "docx" && all(Kind::Pdf))) || (w.least > 0 && w.most > 0 && w.least >= w.most) {
        return None;
    }
    Some(w)
}

/// "under 2 MB", "20-50 kb", "at least 20 kb".
fn sizes(l: &mut Line, w: &mut Want) {
    let n = l.t.len();
    for i in 0..n {
        let Some(u) = l.t.get(i).and_then(|x| unit(x)).filter(|_| i > 0 && !l.used[i]) else { continue };
        let Some(v) = l.num(i - 1) else { continue };
        let bytes = |v: f64, u: u64| (v * u as f64) as u64;
        l.mark(i - 1, 2);
        // "between 20 and 50 kb", "20 kb to 50 kb"
        let mut j = i - 1;
        if j >= 2 && l.is(j - 1, &["-", "to", "and"]) {
            let (k, u2) = if unit(&l.t[j - 2]).is_some() && j >= 3 { (j - 3, unit(&l.t[j - 2]).unwrap()) } else { (j - 2, u) };
            let range = l.is(j - 1, &["-"]) || k > 0 && l.is(k - 1, &["between", "from"]) || unit(&l.t[j - 2]).is_some() || l.is(j - 1, &["to"]);
            // (what comes before may be a size already read: "600 and 50 kb" isn't a range)
            let v2 = l.t[k].parse::<f64>().ok().filter(|_| range && (!l.used[k] || (u2 != 1 && w.most == bytes(l.t[k].parse().unwrap_or(0.0), u2))));
            if let Some(v2) = v2 {
                w.least = bytes(v2, u2);
                w.most = bytes(v, u);
                l.mark(k, j - k);
                if k > 0 && l.is(k - 1, &["between", "from"]) {
                    l.mark(k - 1, 1);
                }
                continue;
            }
        }
        let (mut low, mut words) = (false, 0);
        while j > 0 && words < 4 && l.is(j - 1, &["under", "below", "than", "less", "smaller", "max", "maximum", "most", "at", "up", "to", "within", "no", "not", "more", "over", "bigger", "larger", "above", "least", "minimum", "min", "limit", "beneath", "<", ">", "about", "around", "be"]) {
            j -= 1;
            words += 1;
        }
        let said: Vec<&str> = l.t[j..i - 1].iter().map(|x| x.as_str()).collect();
        let not = said.iter().any(|x| ["no", "not"].contains(x));
        if said.iter().any(|x| ["over", "bigger", "larger", "above", "least", "minimum", "min", "more", ">"].contains(x)) && !not {
            low = true;
        }
        l.mark(j, i - 1 - j);
        if l.is(i + 1, &["max", "maximum", "limit", "tops"]) {
            l.mark(i + 1, 1);
        }
        if l.is(i + 1, &["or"]) && l.is(i + 2, &["less", "smaller", "under"]) {
            l.mark(i + 1, 2);
        }
        if low { w.least = bytes(v, u) } else { w.most = bytes(v, u) }
    }
}

/// 2 by 2 inches in the US, 35 by 45 mm nearly everywhere else, at 300 dots an inch.
fn passport() -> (u32, u32) {
    let mut b = [0u16; 16];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultGeoName(&mut b) };
    if String::from_utf16_lossy(&b[..(n.clamp(1, 16) - 1) as usize]) == "US" { (600, 600) } else { (413, 531) }
}
/// "600x600", "3.5 x 4.5 cm", "1200 wide", "50%", "1080p".
fn shape(l: &mut Line, w: &mut Want) {
    let n = l.t.len();
    let to_px = |v: f64, u: &str| match u {
        "cm" => v / 2.54 * 300.0,
        "mm" => v / 25.4 * 300.0,
        "inch" | "inches" | "in" => v * 300.0,
        _ => v,
    };
    const UNITS: &[&str] = &["px", "pixel", "pixels", "cm", "mm", "inch", "inches"];
    let mut i = 0;
    while i < n {
        let Some(a) = l.num(i).filter(|v| *v > 0.0) else { i += 1; continue };
        // 35 mm x 45 mm, too
        let k = i + 1 + l.is(i + 1, UNITS) as usize;
        if l.is(k, &["x", "by"]) {
            if let Some(b) = l.num(k + 1).filter(|v| *v > 0.0) {
                let u = if l.is(k + 2, UNITS) { l.t[k + 2].clone() } else { String::new() };
                w.w = to_px(a, &u).round() as u32;
                w.h = to_px(b, &u).round() as u32;
                l.mark(i, k + 2 - i + !u.is_empty() as usize);
                i = k + 3;
                continue;
            }
        }
        if l.is(i + 1, &["%", "percent"]) {
            let by = i > 0 && l.is(i - 1, &["by"]) && l.has(&["reduce", "shrink", "smaller"]);
            w.percent = if by { (100.0 - a).max(1.0) as u32 } else { a as u32 };
            l.mark(i, 2);
            if by {
                l.mark(i - 1, 1);
                l.eat(&["reduce", "shrink", "smaller"]);
            }
        } else if l.is(i + 1, &["p"]) && a >= 144.0 {
            w.h = a as u32;
            l.mark(i, 2);
        } else {
            let unit = l.is(i + 1, UNITS) as usize;
            let side = i + 1 + unit;
            let u = if unit == 1 { l.t[i + 1].clone() } else { String::new() };
            if l.is(side, &["wide", "width", "across"]) {
                w.w = to_px(a, &u).round() as u32;
                l.mark(i, 2 + unit);
            } else if l.is(side, &["tall", "high", "height"]) {
                w.h = to_px(a, &u).round() as u32;
                l.mark(i, 2 + unit);
            } else if i > 0 && l.is(i - 1, &["width", "wide"]) {
                w.w = to_px(a, &u).round() as u32;
                l.mark(i - 1, 2 + unit);
            } else if i > 0 && l.is(i - 1, &["height", "tall"]) {
                w.h = to_px(a, &u).round() as u32;
                l.mark(i - 1, 2 + unit);
            } else if unit == 1 && !u.starts_with('i') {
                w.w = to_px(a, &u).round() as u32;
                l.mark(i, 2);
            }
        }
        i += 1;
    }
    // (not "my passport scan, under 1 MB")
    if let Some(i) = (0..n).find(|&i| l.is(i, &["passport"]) && l.is(i + 1, &["size", "sized"])) {
        if w.w + w.h == 0 { (w.w, w.h) = passport() }
        l.mark(i, 2);
    }
    if let Some(i) = (0..n).find(|&i| l.is(i, &["half"])) {
        w.percent = 50;
        l.mark(i, 1);
    }
}

/// "first 30 seconds", "from 0:10 to 0:25", "cut off the last 5 seconds".
fn times(l: &mut Line, w: &mut Want) {
    let n = l.t.len();
    for i in 0..n {
        if l.used[i] {
            continue;
        }
        let end = |i: usize| l.is(i, &["first", "last"]);
        if end(i) {
            if let Some((s, k)) = clock(&l.t[i + 1..]) {
                let off = (i.saturating_sub(3)..i).find(|&k| l.is(k, &["remove", "delete", "skip", "drop", "cut", "trim", "without"]));
                let off = off.filter(|&k| !l.is(k + 1, &["to"])); // "trim to the first 10 seconds"
                match (l.is(i, &["first"]), off.is_some()) {
                    (true, true) => w.from = s,
                    (true, false) => w.until = s,
                    (false, true) => w.until = -s,
                    (false, false) => w.from = -s,
                }
                l.mark(i, k + 1);
                if let Some(o) = off {
                    l.mark(o, 1);
                    if l.is(o + 1, &["off"]) { l.mark(o + 1, 1); }
                }
                continue;
            }
        }
        if let Some((a, k)) = clock(&l.t[i..]) {
            let j = i + k;
            if l.is(j, &["-", "to", "and", "until", "till"]) {
                if let Some((b, m)) = clock(&l.t[j + 1..]).filter(|b| b.0 > a) {
                    w.from = a;
                    w.until = b;
                    l.mark(i, k + 1 + m);
                    if i > 0 && l.is(i - 1, &["between"]) { l.mark(i - 1, 1); }
                    continue;
                }
            }
            if i > 0 && l.is(i - 1, &["from", "after"]) {
                w.from = a;
                l.mark(i - 1, k + 1);
            } else if i > 0 && l.is(i - 1, &["until", "till", "to"]) {
                w.until = a;
                l.mark(i - 1, k + 1);
            }
        }
    }
    if w.from != 0.0 || w.until != 0.0 {
        l.eat(&["cut", "trim", "crop", "start", "starting", "end", "onwards", "seconds"]);
    }
}

/// "pages 3 to 5 and 8", "without the last page", "first 2 pages". None: it can't be told which.
fn which_pages(l: &mut Line, w: &mut Want) -> Option<()> {
    let n = l.t.len();
    let mut at = None;
    for i in 0..n {
        // "first 3 pages", "last page"
        if l.is(i, &["first", "last"]) && !l.used[i] {
            let last = l.is(i, &["last"]);
            let (c, k) = match l.num(i + 1) { Some(c) => (c as u32, 2), None => (1, 1) };
            if c > 0 && l.is(i + k, &["page", "pages"]) {
                let p = match (last, c) { (false, 1) => "1".into(), (false, c) => format!("1-{c}"), (true, 1) => "last".into(), (true, c) => format!("last{c}") };
                w.pages = if w.pages.is_empty() { p } else { format!("{},{p}", w.pages) };
                l.mark(i, k + 1);
                at.get_or_insert(i);
            }
        }
        if l.is(i, &["odd", "even"]) && l.is(i + 1, &["page", "pages"]) {
            w.pages = l.t[i].clone();
            l.mark(i, 2);
            at.get_or_insert(i);
        }
        if !l.is(i, &["page", "pages"]) || l.used[i] {
            continue;
        }
        let (mut j, mut out) = (i + 1, Vec::<String>::new());
        while j < n {
            let one = |l: &Line, j: usize| if l.is(j, &["last", "end"]) { Some("last".to_string()) } else { l.num(j).filter(|v| *v >= 1.0 && v.fract() == 0.0).map(|v| (v as u32).to_string()) };
            let Some(a) = one(l, j) else { break };
            let (mut item, mut k) = (a, j + 1);
            if l.is(k, &["-", "to", "through", "till", "until"]) {
                let skip = l.is(k + 1, &["the"]) as usize;
                if let Some(b) = one(l, k + 1 + skip) {
                    item = format!("{item}-{b}");
                    k += 2 + skip;
                }
            }
            l.mark(j, k - j);
            out.push(item);
            j = k;
            // , and &
            let mut s = j;
            while l.is(s, &[",", "and", "&", "+"]) { s += 1; }
            if s > j && one(l, s).is_some() { l.mark(j, s - j); j = s } else { break }
        }
        if !out.is_empty() {
            let p = out.join(",");
            w.pages = if w.pages.is_empty() { p } else { format!("{},{p}", w.pages) };
            l.used[i] = true;
            at.get_or_insert(i);
        }
    }
    if let Some(i) = at {
        if let Some(k) = (i.saturating_sub(4)..i).find(|&k| l.is(k, &["remove", "delete", "without", "except", "drop", "skip", "cut"])) {
            w.without = true;
            l.mark(k, 1);
            l.eat(&["everything"]);
        }
        if (0..n).any(|k| !l.used[k] && l.is(k, &["remove", "delete", "without", "except", "drop"])) {
            return None;
        }
    }
    Some(())
}

/// What the model wrote (mind.rs `file_want`) as a result to ask you about. None: he can't do it, or
/// it doesn't match the line.
pub fn from_model(v: &serde_json::Value, text: &str, kinds: &[Kind]) -> Option<Want> {
    if v["no"] == true {
        return None;
    }
    let mut v = v.clone();
    for k in ["most", "least"] {
        if let Some(s) = v[k].as_str() {
            let (mut l, mut w) = (tokens(s), Want::default());
            l.insert(0, "under".into());
            let mut l = Line { used: vec![false; l.len()], t: l };
            sizes(&mut l, &mut w);
            v[k] = w.most.into();
        }
    }
    if let Some(p) = v["pages"].as_str() {
        // "2 y 3", "2 und 3"
        let p = tokens(p).into_iter().map(|t| if t == "-" || t == "last" || t == "odd" || t == "even" || t.parse::<u32>().is_ok() { t } else { ",".into() }).collect::<String>();
        v["pages"] = p.trim_matches(',').to_string().into();
    }
    let mut w: Want = serde_json::from_value(v).ok()?;
    if !kinds.is_empty() && kinds.iter().all(|k| *k == Kind::Pdf) && w.to == "pdf" {
        w.to.clear();
    }
    w.one &= kinds.len() > 1;
    w.without &= !w.pages.is_empty();
    w.smaller &= w.most == 0;
    fits(&w, text).then_some(w)
}

/// "Join them into one PDF, under 2 MB": what he'd do, to say yes or no to.
pub fn tell(w: &Want, n: usize) -> String {
    let it = if n == 1 { "it" } else { "them" };
    let mut v: Vec<String> = Vec::new();
    if !w.pages.is_empty() {
        let p = w.pages.replace(',', ", ").replace("last", "the last ").trim().to_string();
        v.push(format!("{} page {p}", if w.without { "take out" } else { "keep only" }));
    }
    if w.one { v.push(format!("join {it} into one PDF")) } else if !w.to.is_empty() { v.push(format!("turn {it} into {}", w.to.to_uppercase())) }
    if w.split { v.push("make a file for each page".into()) }
    if w.turn != 0 { v.push(match w.turn { 90 => "turn it to the right".into(), 270 => "turn it to the left".into(), _ => "turn it upside down".to_string() }) }
    if w.w > 0 && w.h > 0 { v.push(format!("make {it} {}x{} pixels", w.w, w.h)) } else if w.w > 0 { v.push(format!("make {it} {} pixels wide", w.w)) } else if w.h > 0 { v.push(format!("make {it} {} pixels high", w.h)) } else if w.percent > 0 { v.push(format!("make {it} {}% of the size", w.percent)) }
    let at = |s: f64| format!("{}:{:02}", s as u32 / 60, s as u32 % 60);
    match (w.from, w.until) {
        (f, u) if f == 0.0 && u == 0.0 => {}
        (f, _) if f < 0.0 => v.push(format!("keep the last {}", said_time(-f))),
        (f, u) if u < 0.0 => v.push(format!("start at {} and cut the last {}", at(f), said_time(-u))),
        (f, u) if u == 0.0 => v.push(format!("start at {}", at(f))),
        (f, u) => v.push(format!("keep {} to {}", at(f), at(u))),
    }
    if w.mute { v.push("take the sound out".into()) }
    if w.smaller { v.push(format!("make {it} smaller")) }
    if w.zip { v.push("zip".into()) }
    let mut s = v.join(", ");
    if w.most > 0 { s = format!("{}{}under {}", if s.is_empty() { format!("get {it}") } else { s.clone() }, if s.is_empty() { " " } else { ", " }, size(w.most)) }
    if w.least > 0 { s += &format!(", at least {}", size(w.least)) }
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

// ------------------------------------------------------------------ what's in his hands

/// The files you just dropped, so "hey buddy, merge these" means them.
static HELD: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
pub fn hold(paths: Vec<String>) {
    *HELD.lock().unwrap() = (!paths.is_empty()).then(|| (Instant::now(), paths));
}
/// The files he's holding now.
pub fn held() -> Vec<String> {
    HELD.lock().unwrap().as_ref().filter(|h| h.0.elapsed() < Duration::from_secs(90)).map(|h| h.1.clone()).unwrap_or_default()
}
/// Said out loud: a result for the files he's holding, if it is one.
pub fn heard(text: &str) -> Option<(Vec<String>, Want)> {
    let mut h = HELD.lock().unwrap();
    let paths = h.as_ref().filter(|h| h.0.elapsed() < Duration::from_secs(90))?.1.clone();
    let w = understand(text, &kinds(&paths))?;
    *h = None;
    Some((paths, w))
}
pub fn kinds(paths: &[String]) -> Vec<Kind> {
    paths.iter().map(|p| kind(Path::new(p))).collect()
}

/// One-click results for these files, and an example for the box. Each is a line he understands.
#[derive(Debug, Serialize)]
pub struct Ideas {
    pub hint: &'static str,
    pub chips: Vec<(&'static str, &'static str)>,
}
pub fn ideas(paths: &[String]) -> Option<Ideas> {
    let k = kinds(paths);
    let all = |x: &[Kind]| k.iter().all(|k| x.contains(k));
    let many = k.len() > 1;
    Some(if all(&[Kind::Pdf]) {
        if many { Ideas { hint: "merge, under 2 MB", chips: vec![("Merge", "merge"), ("Smaller", "compress")] } }
        else if crate::ai::forms::is_form(&paths[0]) { Ideas { hint: "fill it in with my details", chips: vec![("Fill it in", "fill this in"), ("Smaller", "compress"), ("To Word", "to word"), ("Pictures", "each page as a picture")] } }
        else { Ideas { hint: "just pages 3 to 5", chips: vec![("Smaller", "compress"), ("To Word", "to word"), ("Split", "split"), ("When is it due?", "when is this due"), ("Pictures", "each page as a picture")] } }
    } else if all(&[Kind::Picture]) {
        if many { Ideas { hint: "one PDF, under 2 MB", chips: vec![("One PDF", "one pdf"), ("Smaller", "compress")] } }
        else { Ideas { hint: "600x600, under 100 KB", chips: vec![("Smaller", "compress"), ("To PDF", "to pdf")] } }
    } else if all(&[Kind::Video]) {
        Ideas { hint: "first 30 seconds, under 10 MB", chips: vec![("Smaller", "compress"), ("Just the sound", "just the audio")] }
    } else if all(&[Kind::Sound]) {
        Ideas { hint: "first 30 seconds, as MP3", chips: vec![("Smaller", "compress")] }
    } else if all(&[Kind::Pdf, Kind::Picture, Kind::Doc]) {
        if many { Ideas { hint: "one PDF, under 2 MB", chips: vec![("One PDF", "one pdf")] } }
        else { Ideas { hint: "PDF, under 2 MB", chips: vec![("To PDF", "to pdf")] } }
    } else {
        return None;
    })
}

/// What the model made of a line: only what can be true. Its numbers have to be yours, and all of yours
/// have to be in it ("at most 2 MB" once came back without the 2 MB).
pub fn fits(w: &Want, text: &str) -> bool {
    // ("1:10" is 70 seconds)
    let digit = |t: &String| if t.contains(':') { clock(std::slice::from_ref(t)).map(|c| c.0) } else { t.parse::<f64>().ok() };
    let mine: Vec<f64> = tokens(text).iter().filter_map(|t| digit(t).or_else(|| NUMBERS.iter().find(|n| n.0 == t).and_then(|n| n.1.parse().ok()))).collect();
    let said = |v: f64| v == 0.0 || mine.iter().any(|m| [1.0, 60.0, 1e3, 1e6, 1e9].iter().any(|k| (m * k - v.abs()).abs() < 0.5));
    let theirs: Vec<f64> = [w.w as f64, w.h as f64, w.percent as f64, w.most as f64, w.least as f64, w.from.abs(), w.until.abs(), w.turn as f64].into_iter().chain(w.pages.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok())).filter(|v| *v > 0.0).collect();
    // (90 degrees to the left is 270)
    let used = |m: &f64| theirs.iter().any(|v| [1.0, 60.0, 1e3, 1e6, 1e9].iter().any(|k| (m * k - v).abs() < 0.5)) || w.turn as f64 == 360.0 - m;
    let digits: Vec<f64> = tokens(text).iter().filter_map(digit).collect();
    *w != Want::default()
        && digits.iter().all(used)
        && [w.w as f64, w.h as f64, w.percent as f64, w.most as f64, w.least as f64, w.from, w.until].into_iter().all(said)
        && w.pages.split([',', '-']).filter_map(|p| p.trim_start_matches("last").parse::<f64>().ok()).all(said)
        && (w.to.is_empty() || format(&w.to).is_some())
        && w.turn % 90 == 0
        && !(w.one && w.split)
}

/// "3-5,8,last" of `n` pages → which ones, from 0, in that order.
fn page_list(spec: &str, n: usize) -> Result<Vec<usize>, String> {
    let bad = || format!("I couldn't tell which pages you mean by “{spec}”");
    let one = |t: &str| -> Result<usize, String> {
        let v = if t == "last" { n } else { t.parse::<usize>().map_err(|_| bad())? };
        if v == 0 || v > n {
            return Err(if n == 1 { "It only has 1 page".into() } else { format!("There's no page {v}: it has {n}") });
        }
        Ok(v - 1)
    };
    let mut out = Vec::new();
    for t in spec.split(',').map(|t| t.trim()).filter(|t| !t.is_empty()) {
        if t == "odd" || t == "even" {
            out.extend((0..n).filter(|i| (i % 2 == 0) == (t == "odd")));
        } else if let Some(k) = t.strip_prefix("last").and_then(|k| k.parse::<usize>().ok()) {
            out.extend(n.saturating_sub(k)..n);
        } else if let Some((a, b)) = t.split_once('-') {
            // ("the first 10 pages" of 6 is all of them)
            let a = one(a.trim())?;
            let b = if a == 0 && b.trim().parse::<usize>().is_ok_and(|b| b > n) { n - 1 } else { one(b.trim())? };
            if a <= b { out.extend(a..=b) } else { out.extend((b..=a).rev()) }
        } else {
            out.push(one(t)?);
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(*p));
    if out.is_empty() { Err(bad()) } else { Ok(out) }
}

// ------------------------------------------------------------------ doing it

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Out {
    pub files: Vec<String>,
    /// a folder made for them, when there are many
    pub folder: Option<String>,
    pub bytes: u64,
    /// what they were together
    pub was: u64,
    /// what's worth knowing: "Cropped to fit", "The smallest I could make it"
    pub notes: Vec<String>,
    /// false: a size you asked for couldn't be reached
    pub met: bool,
    pub failed: Vec<String>,
}

static STOP: AtomicBool = AtomicBool::new(false);
static BUSY: Mutex<()> = Mutex::new(());
pub const WAIT: &str = "I'm still on the last one";
pub const STOPPED: &str = "stopped";
pub fn stop() {
    STOP.store(true, Ordering::SeqCst);
}
/// A new job: an earlier Stop is over.
pub fn afresh() {
    STOP.store(false, Ordering::SeqCst);
}
pub fn stopped() -> bool {
    STOP.load(Ordering::SeqCst)
}

/// What he saves as he goes: thrown away when it fails or you stop him.
struct Made(Vec<PathBuf>, Option<PathBuf>);

pub fn free(p: PathBuf) -> PathBuf {
    if !p.exists() {
        return p;
    }
    let dir = p.parent().unwrap_or(Path::new(".")).to_path_buf();
    let (stem, ext) = (p.file_stem().unwrap_or_default().to_string_lossy().to_string(), p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    (1..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap()
}
/// The first of these names nobody has, and it's yours at once: an empty file, until yours is written over
/// it. A video takes minutes, and a file that comes in meanwhile (OneDrive, a download) must not be
/// written over. When it doesn't work out, the empty file has to go.
pub fn claim(names: impl IntoIterator<Item = PathBuf>) -> Result<PathBuf, String> {
    for p in names {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(_) if p.exists() => continue,
            Err(e) => return Err(format!("Couldn't save it: {e}")),
        }
    }
    Err("Couldn't save it: no name is free".into())
}
pub fn take(p: PathBuf) -> Result<PathBuf, String> {
    claim(std::iter::repeat_with(|| free(p.clone())))
}
/// Saved under the first name that's free.
pub fn put(names: impl IntoIterator<Item = PathBuf>, data: &[u8]) -> Result<PathBuf, String> {
    let p = claim(names)?;
    std::fs::write(&p, data).map_err(|e| { let _ = std::fs::remove_file(&p); format!("Couldn't save it: {e}") })?;
    Ok(p)
}
/// Next to the original: "report (pages 3-5).pdf". Claimed: put it in `made`.
fn beside(src: &Path, add: &str, ext: &str) -> Result<PathBuf, String> {
    take(beside_name(src, add, ext))
}
fn beside_name(src: &Path, add: &str, ext: &str) -> PathBuf {
    let stem = src.file_stem().unwrap_or_default().to_string_lossy();
    src.parent().unwrap_or(Path::new(".")).join(format!("{stem}{add}.{ext}"))
}
fn len(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}
fn called(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}
pub fn size(n: u64) -> String {
    // (counted like the sites that ask for it: 1 MB = 1,000,000)
    match n {
        0..=999 => format!("{n} bytes"),
        1_000..=999_999 => format!("{} KB", n.div_ceil(1000)),
        _ => format!("{:.1} MB", (n as f64 / 100_000.0).ceil() / 10.0),
    }
}

/// "scan 2" before "scan 10", like File Explorer shows them.
fn by_name(a: &Path, b: &Path) -> std::cmp::Ordering {
    let key = |p: &Path| {
        let s = called(p).to_lowercase();
        let (mut out, mut num) = (Vec::<(u64, String)>::new(), String::new());
        for c in s.chars() {
            if c.is_ascii_digit() {
                num.push(c);
            } else {
                if !num.is_empty() {
                    out.push((num.parse().unwrap_or(u64::MAX), String::new()));
                    num.clear();
                }
                match out.last_mut().filter(|l| !l.1.is_empty()) {
                    Some(l) => l.1.push(c),
                    None => out.push((0, c.to_string())),
                }
            }
        }
        if !num.is_empty() {
            out.push((num.parse().unwrap_or(u64::MAX), String::new()));
        }
        out
    };
    key(a).cmp(&key(b))
}

/// Everything in `want`, for these files. An error starting with "need:" names a free tool that's missing.
pub fn run(paths: &[String], want: &Want) -> Result<Out, String> {
    let _one = match BUSY.try_lock() {
        Some(g) => g,
        None => return Err(WAIT.into()),
    };
    STOP.store(false, Ordering::SeqCst);
    let mut files: Vec<PathBuf> = paths.iter().map(PathBuf::from).filter(|p| p.exists()).collect();
    if files.is_empty() {
        return Err("I can't find those files anymore".into());
    }
    if files.iter().any(|p| p.is_dir()) && !want.zip {
        return Err("That works on files, not a folder. Open it and drop what's inside".into());
    }
    if want.one && files.len() == 1 && kind(&files[0]) == Kind::Pdf {
        return Err("That's only one file. Drop all the ones to join on me together".into());
    }
    let was = files.iter().map(|p| len(p)).sum();
    let mut out = Out { was, met: true, ..Default::default() };
    if want.zip {
        if (Want { zip: false, ..want.clone() }) != Want::default() {
            return Err("Zipping is a job of its own: do the rest first, then drop the result on me".into());
        }
        let z = crate::desk::zip(paths)?;
        out.bytes = len(Path::new(&z));
        out.files.push(z);
        return Ok(out);
    }
    let mut made = Made(vec![], None);
    let r = (|| {
        if want.one && files.len() > 1 {
            files.sort_by(|a, b| by_name(a, b));
            return join(&files, want, &mut made, &mut out);
        }
        let many = files.len() > 1;
        for f in &files {
            if stopped() {
                return Err(STOPPED.to_string());
            }
            let had = made.0.len();
            match each(f, want, &mut made, &mut out) {
                Err(e) if !many || e == STOPPED || e.starts_with("need:") => return Err(e),
                Err(e) => {
                    for p in made.0.drain(had..) {
                        let _ = std::fs::remove_file(p);
                    }
                    if made.1.as_ref().is_some_and(|d| std::fs::remove_dir(d).is_ok()) {
                        made.1 = None; // (only goes if it's empty)
                    }
                    out.failed.push(format!("{}: {e}", called(f)));
                }
                Ok(()) => {}
            }
        }
        if made.0.is_empty() && !out.failed.is_empty() { Err(out.failed[0].clone()) } else { Ok(()) }
    })();
    if let Err(e) = r {
        for p in &made.0 {
            let _ = std::fs::remove_file(p);
        }
        if let Some(d) = &made.1 {
            let _ = std::fs::remove_dir(d); // (only goes if it's empty)
        }
        return Err(e);
    }
    out.bytes = made.0.iter().map(|p| len(p)).sum();
    out.files = made.0.iter().map(|p| p.to_string_lossy().to_string()).collect();
    out.folder = made.1.map(|d| d.to_string_lossy().to_string());
    out.notes.dedup();
    Ok(out)
}

/// Any of them as a PDF in memory.
fn as_pdf(p: &Path) -> Result<lopdf::Document, String> {
    match kind(p) {
        Kind::Pdf => pdf::open(p),
        Kind::Picture => pdf::from_picture(p),
        Kind::Doc => {
            let t = convert::temp(".pdf");
            let r = convert::by_office(p, &t, "pdf").and_then(|_| pdf::open(&t));
            let _ = std::fs::remove_file(&t);
            r
        }
        _ => Err(format!("“{}” can't go in a PDF", called(p))),
    }
}
fn chosen(want: &Want, n: usize) -> Result<Vec<usize>, String> {
    if want.pages.is_empty() {
        return Ok((0..n).collect());
    }
    let l = page_list(&want.pages, n)?;
    Ok(if want.without { (0..n).filter(|i| !l.contains(i)).collect() } else { l })
}
/// Under your limit, or as small as it goes and said so.
fn fit_pdf(d: &mut lopdf::Document, want: &Want, out: &mut Out) -> Result<(), String> {
    if want.most == 0 && !want.smaller {
        return Ok(());
    }
    let got = pdf::shrink(d, (want.most > 0).then_some(want.most))?;
    if want.most > 0 && got > want.most {
        out.met = false;
        out.notes.push(format!("{} is the smallest that still reads well, so it's not under {}", size(got), size(want.most)));
    }
    Ok(())
}

fn join(files: &[PathBuf], want: &Want, made: &mut Made, out: &mut Out) -> Result<(), String> {
    if !want.to.is_empty() && want.to != "pdf" || files.iter().any(|f| matches!(kind(f), Kind::Video | Kind::Sound | Kind::Other)) {
        return Err("I can only join PDFs, pictures and documents, into one PDF".into());
    }
    let mut from = Vec::new();
    for f in files {
        if stopped() {
            return Err(STOPPED.into());
        }
        let d = as_pdf(f)?;
        let l = if kind(f) == Kind::Picture { vec![0] } else { chosen(want, pdf::pages(&d)).map_err(|e| format!("{}: {e}", called(f)))? };
        from.push((d, l));
    }
    let mut d = pdf::build(from)?;
    if want.turn != 0 {
        pdf::turn(&mut d, want.turn);
    }
    fit_pdf(&mut d, want, out)?;
    let n = pdf::pages(&d);
    let dst = beside(&files[0], if kind(&files[0]) == Kind::Pdf { " merged" } else { "" }, "pdf")?;
    made.0.push(dst.clone());
    pdf::save(d, &dst)?;
    out.notes.insert(0, format!("{} files, {n} pages, in order of their names", files.len()));
    Ok(())
}

fn each(f: &Path, want: &Want, made: &mut Made, out: &mut Out) -> Result<(), String> {
    match kind(f) {
        Kind::Pdf => a_pdf(f, want, made, out),
        Kind::Picture if want.to == "pdf" => {
            let mut d = pdf::from_picture(f)?;
            if want.turn != 0 {
                pdf::turn(&mut d, want.turn);
            }
            fit_pdf(&mut d, want, out)?;
            let dst = beside(f, "", "pdf")?;
            made.0.push(dst.clone());
            pdf::save(d, &dst).map(|_| ())
        }
        Kind::Picture => {
            let img = convert::open_any(f)?;
            a_picture(img, f, None, want, made, out)
        }
        Kind::Video | Kind::Sound => a_recording(f, want, made, out),
        Kind::Doc if want.to.is_empty() || want.to == "pdf" => {
            let mut d = as_pdf(f)?;
            let plan = chosen(want, pdf::pages(&d))?;
            if want.split {
                return split(d, &plan, f, made);
            }
            if !want.pages.is_empty() {
                d = pdf::build(vec![(d, plan)])?;
            }
            if want.turn != 0 {
                pdf::turn(&mut d, want.turn);
            }
            fit_pdf(&mut d, want, out)?;
            let dst = beside(f, "", "pdf")?;
            made.0.push(dst.clone());
            pdf::save(d, &dst).map(|_| ())
        }
        Kind::Doc => {
            if (Want { to: String::new(), ..want.clone() }) != Want::default() {
                return Err(format!("I can turn it into .{}, but not the rest of that", want.to));
            }
            let t = convert::targets(&f.to_string_lossy());
            if let Some(m) = t.missing {
                return Err(format!("need:{m}"));
            }
            made.0.push(convert::convert(&f.to_string_lossy(), &want.to)?.into());
            Ok(())
        }
        Kind::Other => Err(format!("I don't know how to work on .{} files", convert::ext_of(f))),
    }
}

fn folder_for(f: &Path, made: &mut Made) -> Result<PathBuf, String> {
    let stem = f.file_stem().unwrap_or_default().to_string_lossy();
    let d = free(f.parent().unwrap_or(Path::new(".")).join(format!("{} pages", stem.trim_end())));
    std::fs::create_dir(&d).map_err(|e| format!("Couldn't make a folder for the pages: {e}"))?;
    made.1 = Some(d.clone());
    Ok(d)
}
fn split(d: lopdf::Document, plan: &[usize], f: &Path, made: &mut Made) -> Result<(), String> {
    if plan.len() < 2 {
        return Err("It only has 1 page, so there's nothing to split".into());
    }
    let dir = folder_for(f, made)?;
    let wide = plan.iter().max().unwrap_or(&0).to_string().len();
    for &i in plan {
        if stopped() {
            return Err(STOPPED.into());
        }
        let dst = dir.join(format!("page {:0wide$}.pdf", i + 1));
        made.0.push(dst.clone());
        pdf::save(pdf::build(vec![(d.clone(), vec![i])])?, &dst)?;
    }
    Ok(())
}

fn a_pdf(f: &Path, want: &Want, made: &mut Made, out: &mut Out) -> Result<(), String> {
    if want.w + want.h + want.percent > 0 && want.to.is_empty() || want.mute || want.from != 0.0 || want.until != 0.0 {
        return Err("That's not something I can do with a PDF".into());
    }
    let mut d = pdf::open(f)?;
    let n = pdf::pages(&d);
    let plan = chosen(want, n)?;
    if plan.is_empty() {
        return Err("That leaves no pages".into());
    }
    if convert::IMG_IN.contains(&want.to.as_str()) {
        let dir = if plan.len() > 1 { Some(folder_for(f, made)?) } else { None };
        let wide = plan.iter().max().map_or(1, |m| (m + 1).to_string().len());
        for &i in &plan {
            if stopped() {
                return Err(STOPPED.into());
            }
            let name = format!("page {:0wide$}", i + 1);
            let at = match &dir { Some(d) => d.join(name), None => f.with_file_name(format!("{} {name}", f.file_stem().unwrap_or_default().to_string_lossy())) };
            a_picture(pdf::draw(f, i)?, f, Some(&at), want, made, out)?;
        }
        return Ok(());
    }
    if want.to == "docx" {
        if (Want { to: String::new(), pages: String::new(), without: false, ..want.clone() }) != Want::default() {
            return Err("I can turn it into Word, but not the rest of that".into());
        }
        let dst = beside(f, "", "docx")?;
        made.0.push(dst.clone());
        if want.pages.is_empty() {
            return convert::by_office(f, &dst, "docx");
        }
        let t = convert::temp(".pdf");
        let r = pdf::save(pdf::build(vec![(d, plan)])?, &t).and_then(|_| convert::by_office(&t, &dst, "docx"));
        let _ = std::fs::remove_file(&t);
        return r;
    }
    if !want.to.is_empty() {
        return Err(format!("I can't turn a PDF into .{}. Pictures of its pages, I can", want.to));
    }
    if want.split {
        return split(d, &plan, f, made);
    }
    let cut = !want.pages.is_empty();
    if want.most > 0 && len(f) <= want.most && !cut && want.turn == 0 {
        out.notes.push(format!("“{}” is already {}, so I left it as it is", called(f), size(len(f))));
        return Ok(());
    }
    if cut {
        d = pdf::build(vec![(d, plan)])?;
    }
    if want.turn != 0 {
        pdf::turn(&mut d, want.turn);
    }
    fit_pdf(&mut d, want, out)?;
    let said = want.pages.replace(',', ", ").replace("last", "last ").replace("last ,", "last,");
    let said = if said.chars().any(|c| "-, ".contains(c)) || said.parse::<u32>().is_err() { format!("pages {}", said.trim()) } else { format!("page {said}") };
    let add = if cut && want.without { format!(" (without {said})") } else if cut { format!(" ({said})") } else if want.turn != 0 { " turned".into() } else { " small".into() };
    let dst = beside(f, &add, "pdf")?;
    made.0.push(dst.clone());
    let got = pdf::save(d, &dst)?;
    if !cut && want.turn == 0 && got as f64 > len(f) as f64 * 0.97 {
        // no real gain: a copy that's no smaller is just clutter
        made.0.pop();
        let _ = std::fs::remove_file(&dst);
        out.notes.retain(|n| !n.contains("smallest"));
        out.met = want.most == 0;
        return Err(format!("“{}” is {} already, and there's nothing in it I can make smaller without hurting it", called(f), size(len(f))));
    }
    Ok(())
}

// ------------------------------------------------------------------ pictures

pub fn jpeg(img: &DynamicImage, q: u8) -> Result<Vec<u8>, String> {
    let mut b = Vec::new();
    let e = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, q);
    if img.color().channel_count() < 3 && !img.color().has_alpha() { img.to_luma8().write_with_encoder(e) } else { convert::flatten_white(img).write_with_encoder(e) }.map_err(|e| e.to_string())?;
    Ok(b)
}
fn encode(img: &DynamicImage, to: &str) -> Result<Vec<u8>, String> {
    use image::ImageFormat as F;
    let (f, img) = match to {
        "jpg" => return jpeg(img, 92),
        "png" => (F::Png, img.clone()),
        "webp" => (F::WebP, img.to_rgba8().into()),
        "bmp" => (F::Bmp, img.to_rgba8().into()),
        "gif" => (F::Gif, img.to_rgba8().into()),
        "tiff" => (F::Tiff, img.clone()),
        "ico" => (F::Ico, DynamicImage::from(if img.width().max(img.height()) > 256 { img.resize(256, 256, image::imageops::FilterType::Lanczos3) } else { img.clone() }.to_rgba8())),
        _ => return Err(format!("I can't make .{to} pictures")),
    };
    let mut b = std::io::Cursor::new(Vec::new());
    img.write_to(&mut b, f).map_err(|e| format!("Couldn't write the picture: {e}"))?;
    Ok(b.into_inner())
}

/// `at`: where to save it, without the extension (a page of a PDF).
fn a_picture(mut img: DynamicImage, f: &Path, at: Option<&Path>, want: &Want, made: &mut Made, out: &mut Out) -> Result<(), String> {
    use image::imageops::FilterType::Lanczos3;
    if want.mute || want.from != 0.0 || want.until != 0.0 || at.is_none() && (!want.pages.is_empty() || want.split) {
        return Err("That's not something I can do with a picture".into());
    }
    let own = convert::ext_of(f);
    let own = match own.as_str() { "jpeg" | "jfif" => "jpg", "tif" => "tiff", o => o };
    if own == "gif" && want.to.is_empty() && at.is_none() {
        out.notes.push("Only the first picture of the GIF".into());
    }
    img = match want.turn.rem_euclid(360) { 90 => img.rotate90(), 180 => img.rotate180(), 270 => img.rotate270(), _ => img };
    let (w0, h0) = (img.width() as f64, img.height() as f64);
    if want.w.max(want.h) > 20_000 || w0 * h0 * (want.percent as f64 / 100.0).powi(2) > 400_000_000.0 {
        return Err("That's too big a picture to make".into());
    }
    let sized = want.w + want.h + want.percent > 0;
    if want.w > 0 && want.h > 0 {
        // the shape you asked for, never squashed: the edges go instead
        if (w0 / h0 / (want.w as f64 / want.h as f64) - 1.0).abs() > 0.02 {
            out.notes.push("Cut the edges to fit the shape, so nothing's stretched".into());
        }
        img = img.resize_to_fill(want.w, want.h, Lanczos3);
        match (want.w, want.h) {
            (413, 531) => out.notes.push("That's 35 x 45 mm. If yours has to be 2 x 2 inches, say “600x600”".into()),
            (600, 600) => out.notes.push("That's 2 x 2 inches in print. If yours has to be 35 x 45 mm, say “413x531”".into()),
            _ => {}
        }
    } else if sized {
        let k = if want.w > 0 { want.w as f64 / w0 } else if want.h > 0 { want.h as f64 / h0 } else { want.percent as f64 / 100.0 };
        img = img.resize_exact(((w0 * k).round() as u32).max(1), ((h0 * k).round() as u32).max(1), Lanczos3);
    }
    let squeeze = want.most > 0 || want.smaller;
    let original = len(f);
    if at.is_none() && squeeze && !sized && want.turn == 0 && want.to.is_empty() && want.most > 0 && original <= want.most && original >= want.least {
        out.notes.push(format!("“{}” is already {}, so I left it as it is", called(f), size(original)));
        return Ok(());
    }
    // which format: yours, else its own when we can write it. A size limit needs JPG, whose quality can give
    let mut to = if !want.to.is_empty() { want.to.clone() } else if convert::IMG_FF_IN.contains(&own) || !["jpg", "png", "webp", "bmp", "gif", "tiff", "ico"].contains(&own) { "jpg".into() } else { own.to_string() };
    let mut b = if to == "jpg" && squeeze { vec![] } else { encode(&img, &to)? };
    if want.least > (b.len() as u64) && want.to.is_empty() && to != "jpg" {
        to = "jpg".into();
        out.notes.push("Saved as JPG".into());
    } else if squeeze && want.to.is_empty() && to != "jpg" && (b.len() as u64 > want.most || want.smaller) {
        to = "jpg".into();
        out.notes.push("Saved as JPG, which gets much smaller".into());
        if img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 250) {
            out.notes.push("The see-through parts are white now".into());
        }
    }
    if to == "jpg" && want.smaller && want.most == 0 {
        let small = if !sized && img.width().max(img.height()) > 2560 { img.resize(2560, 2560, Lanczos3) } else { img.clone() };
        b = jpeg(&small, 78)?;
        if b.len() as u64 >= original && at.is_none() && !sized && want.turn == 0 {
            return Err(format!("“{}” is {} already, and I can't make it smaller without hurting it", called(f), size(original)));
        }
    } else if want.most > 0 {
        if to == "jpg" {
            b = jpeg_under(&img, want.most, sized)?;
        } else {
            while b.len() as u64 > want.most && !sized && img.width().min(img.height()) > 64 {
                if stopped() { return Err(STOPPED.into()); }
                let k = ((want.most as f64 / b.len() as f64).sqrt() * 0.97).clamp(0.3, 0.95);
                img = img.resize((img.width() as f64 * k) as u32, (img.height() as f64 * k) as u32, Lanczos3);
                b = encode(&img, &to)?;
            }
        }
        if b.len() as u64 > want.most {
            out.met = false;
            out.notes.push(format!("{} is the smallest it gets like that, so it's not under {}", size(b.len() as u64), size(want.most)));
        }
    }
    if want.least > 0 && (b.len() as u64) < want.least {
        // "at least 20 KB": the best quality first, then room in the file itself, which no viewer shows
        if to == "jpg" {
            let best = jpeg(&img, 98)?;
            if want.most == 0 || best.len() as u64 <= want.most {
                b = best;
            }
            pad(&mut b, want.least as usize);
        }
        if (b.len() as u64) < want.least {
            out.met = false;
            out.notes.push(format!("It's only {}, less than you asked for", size(b.len() as u64)));
        }
    }
    // read back: it has to open, at the size it should be
    let back = image::load_from_memory(&b).map_err(|_| "The new picture didn't come out right, so I didn't keep it".to_string())?;
    if want.w > 0 && want.h > 0 && to != "ico" && (back.width(), back.height()) != (want.w, want.h) {
        return Err("The new picture came out the wrong size, so I didn't keep it".into());
    }
    let add = if want.w > 0 && want.h > 0 { format!(" {}x{}", want.w, want.h) } else if sized { format!(" {}x{}", back.width(), back.height()) } else if squeeze { " small".into() } else if want.turn != 0 { " turned".into() } else { String::new() };
    let dst = match at { Some(a) => PathBuf::from(format!("{}.{to}", a.display())), None => beside_name(f, &add, &to) };
    made.0.push(put(std::iter::repeat_with(|| free(dst.clone())), &b)?);
    Ok(())
}
/// The best-looking JPEG that isn't bigger than this. `fixed`: its size in pixels is yours, so only the quality gives.
fn jpeg_under(img: &DynamicImage, most: u64, fixed: bool) -> Result<Vec<u8>, String> {
    let mut img = img.clone();
    loop {
        if stopped() {
            return Err(STOPPED.into());
        }
        let floor = if fixed { 8 } else { 45 };
        let low = jpeg(&img, floor)?;
        if low.len() as u64 <= most {
            let (mut a, mut b, mut best) = (floor, 95u8, low);
            while a < b {
                let q = (a + b).div_ceil(2);
                let j = jpeg(&img, q)?;
                if j.len() as u64 <= most { a = q; best = j } else { b = q - 1 }
            }
            return Ok(best);
        }
        if fixed || img.width().min(img.height()) <= 64 {
            return Ok(low);
        }
        let k = ((most as f64 / low.len() as f64).sqrt() * 1.05).clamp(0.3, 0.9);
        img = img.resize((img.width() as f64 * k) as u32, (img.height() as f64 * k) as u32, image::imageops::FilterType::Lanczos3);
    }
}
/// Comment blocks after the start of a JPEG, up to this many bytes in all.
fn pad(b: &mut Vec<u8>, to: usize) {
    while b.len() < to {
        let n = (to - b.len()).clamp(4, 65_000);
        let mut c = vec![0xff, 0xfe];
        c.extend(((n - 2) as u16).to_be_bytes());
        c.resize(n, b' ');
        b.splice(2..2, c);
    }
}

// ------------------------------------------------------------------ video and sound

/// How long it is, and how tall its picture.
fn probe(ff: &Path, f: &Path) -> (f64, u32) {
    use std::os::windows::process::CommandExt;
    let o = Command::new(ff).creation_flags(0x0800_0000).args(["-hide_banner", "-nostdin", "-i"]).arg(f).stdin(Stdio::null()).output();
    let t = o.map(|o| String::from_utf8_lossy(&o.stderr).to_string()).unwrap_or_default();
    let secs = t.split("Duration: ").nth(1).and_then(|x| x.split(',').next()).and_then(|x| x.trim().split(':').try_fold(0.0, |s, p| Some(s * 60.0 + p.parse::<f64>().ok()?))).unwrap_or(0.0);
    let tall = t.lines().find(|l| l.contains("Video:")).and_then(|l| l.split([' ', ',']).find_map(|w| { let (a, b) = w.split_once('x')?; a.parse::<u32>().ok().filter(|a| *a > 15)?; b.parse::<u32>().ok() })).unwrap_or(0);
    (secs, tall)
}
/// FFmpeg, until it's done or you've had enough.
fn ffmpeg(ff: &Path, args: &[String], secs: f64) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let log = convert::temp(".log");
    let err = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let mut c = Command::new(ff).creation_flags(0x0800_0000).args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(err).spawn().map_err(|e| format!("Couldn't start FFmpeg: {e}"))?;
    let t = Instant::now();
    let r = loop {
        match c.try_wait() {
            Ok(Some(s)) if s.success() => break Ok(()),
            Ok(Some(_)) | Err(_) => {
                let e = std::fs::read_to_string(&log).unwrap_or_default();
                break Err(if e.contains("does not contain any stream") { "That video has no sound in it".into() } else { eprintln!("ffmpeg: {}", e.trim()); "I couldn't do that with this file. It may be damaged, or of a kind I can't read".into() });
            }
            Ok(None) if stopped() || t.elapsed() > Duration::from_secs_f64(1800.0 + secs * 20.0) => {
                let _ = c.kill();
                let _ = c.wait();
                break Err(STOPPED.into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(80)),
        }
    };
    let _ = std::fs::remove_file(&log);
    r
}

fn a_recording(f: &Path, want: &Want, made: &mut Made, out: &mut Out) -> Result<(), String> {
    if !want.pages.is_empty() || want.split {
        return Err("That's not something I can do with a recording".into());
    }
    let ff = convert::ffmpeg().ok_or("need:FFmpeg")?;
    let own = convert::ext_of(f);
    let video = kind(f) == Kind::Video;
    let cut = want.from != 0.0 || want.until != 0.0;
    let look = want.w + want.h + want.percent > 0 || want.turn != 0;
    let to = if !want.to.is_empty() { want.to.clone() } else if video { "mp4".into() } else if ["mp3", "m4a", "wav", "flac", "ogg", "opus"].contains(&own.as_str()) { own.clone() } else { "mp3".into() };
    let still_video = ["mp4", "mov", "mkv", "webm", "avi", "gif"].contains(&to.as_str());
    if !video && (still_video || look || want.mute) || convert::ff_args(&to).is_empty() || ["png", "jpg", "bmp", "tiff", "webp", "ico"].contains(&to.as_str()) {
        return Err("That's not something I can do with this recording".into());
    }
    let small = want.most > 0 || want.smaller;
    if want.most > 0 && len(f) <= want.most && !cut && !look && !want.mute && (want.to.is_empty() || want.to == own) {
        out.notes.push(format!("“{}” is already {}, so I left it as it is", called(f), size(len(f))));
        return Ok(());
    }
    if small && !["mp4", "mov", "mkv", "mp3", "m4a"].contains(&to.as_str()) && !(to == own && !video) {
        return Err(format!("I can only aim for a size with MP4, MP3 and M4A, not .{to}"));
    }
    let to = if small && !still_video && !["mp3", "m4a"].contains(&to.as_str()) { out.notes.push("Saved as MP3, which gets much smaller".into()); "mp3".into() } else { to };
    let (whole, tall) = probe(&ff, f);
    if whole <= 0.0 && (cut || small) {
        return Err("I can't tell how long that recording is".into());
    }
    let from = if want.from < 0.0 { (whole + want.from).max(0.0) } else { want.from };
    let until = if want.until < 0.0 { whole + want.until } else if want.until == 0.0 { whole } else { want.until.min(whole.max(0.01)) };
    if cut && until - from < 0.05 {
        return Err(format!("It's only {} long", said_time(whole)));
    }
    let secs = if cut { until - from } else { whole };
    let mut head: Vec<String> = vec![];
    if cut {
        head.extend(["-ss".into(), format!("{from:.3}")]);
    }
    head.extend(["-i".into(), f.to_string_lossy().to_string()]);
    if cut {
        head.extend(["-t".into(), format!("{secs:.3}")]);
    }
    // the picture
    let mut vf: Vec<String> = vec![];
    match want.turn.rem_euclid(360) {
        90 => vf.push("transpose=1".into()),
        180 => vf.push("hflip,vflip".into()),
        270 => vf.push("transpose=2".into()),
        _ => {}
    }
    let even = |n: u32| (n / 2 * 2).max(2);
    if want.w > 0 && want.h > 0 {
        let (w, h) = (even(want.w), even(want.h));
        vf.push(format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}"));
    } else if want.w > 0 {
        vf.push(format!("scale={}:-2", even(want.w)));
    } else if want.h > 0 {
        vf.push(format!("scale=-2:{}", even(want.h)));
    } else if want.percent > 0 {
        vf.push(format!("scale=trunc(iw*{0}/200)*2:trunc(ih*{0}/200)*2", want.percent));
    }
    let add = if cut { " cut".to_string() } else if small { " small".into() } else if look { if want.turn != 0 { " turned" } else { " resized" }.into() } else if want.mute { " no sound".into() } else { String::new() };
    let dst = beside(f, &add, &to)?;
    made.0.push(dst.clone());
    let end = dst.to_string_lossy().to_string();
    let s = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();

    if want.most == 0 {
        let mut a = head;
        let mut o = s(convert::ff_args(match to.as_str() { "mkv" => "mp4", t => t }));
        if want.smaller && still_video {
            if tall > 1080 && !look {
                vf.push("scale=-2:1080".into());
            }
            for k in 0..o.len() {
                if o[k] == "-crf" { o[k + 1] = "29".into(); }
                if o[k] == "-b:a" { o[k + 1] = "96k".into(); }
            }
        } else if want.smaller {
            o = s(if to == "m4a" { &["-vn", "-c:a", "aac", "-b:a", "80k"] } else { &["-vn", "-c:a", "libmp3lame", "-b:a", "96k"] });
        }
        if !vf.is_empty() {
            match o.iter().position(|x| x == "-vf") {
                Some(k) => o[k + 1] = format!("{},{}", vf.join(","), o[k + 1]),
                None => o.splice(0..0, ["-vf".to_string(), vf.join(",")]).for_each(drop),
            }
        }
        a.extend(o);
        if want.mute {
            a.push("-an".into());
        }
        a.push(end);
        ffmpeg(&ff, &a, secs)?;
        if want.smaller && !cut && !look && len(&dst) as f64 > len(f) as f64 * 0.97 {
            return Err(format!("“{}” is {} already, and I can't make it smaller without hurting it", called(f), size(len(f))));
        }
        return check(&dst, secs, &ff);
    }

    // under a size: so many bits a second for as long as it lasts
    let bits = want.most as f64 * 8.0 / secs;
    if !still_video {
        const RATES: &[u32] = &[320, 256, 192, 160, 128, 112, 96, 80, 64, 48, 40, 32, 24];
        let Some(first) = RATES.iter().position(|r| *r as f64 * 1000.0 <= bits * 0.97) else {
            return Err(format!("{} of sound doesn't fit in {} and still sound like anything", said_time(secs), size(want.most)));
        };
        for r in &RATES[first..] {
            let mut a = head.clone();
            a.extend(s(&["-vn", "-map_metadata", "-1", "-c:a", if to == "m4a" { "aac" } else { "libmp3lame" }, "-b:a"]));
            a.push(format!("{r}k"));
            if *r <= 48 { a.extend(s(&["-ac", "1", "-ar", "24000"])); }
            a.push(end.clone());
            ffmpeg(&ff, &a, secs)?;
            if len(&dst) <= want.most {
                return check(&dst, secs, &ff);
            }
        }
    } else {
        let sound = if want.mute { 0.0 } else if bits > 1_500_000.0 { 128_000.0 } else if bits > 500_000.0 { 96_000.0 } else { 48_000.0 };
        let log = convert::temp("-2pass");
        let mut room = 0.95;
        let r = (|| {
            for _ in 0..3 {
                let v = bits * room - sound;
                if v < 60_000.0 {
                    return Err(format!("{} of video doesn't fit in {} and still look like anything. Cut it shorter first", said_time(secs), size(want.most)));
                }
                // fewer bits, fewer pixels: a small sharp picture beats a big smeared one
                let cap = if v < 300_000.0 { 360 } else if v < 900_000.0 { 480 } else if v < 2_200_000.0 { 720 } else { 1080 };
                let mut vf = vf.clone();
                if tall > cap && !look {
                    vf.push(format!("scale=-2:{cap}"));
                }
                vf.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".into());
                for pass in ["1", "2"] {
                    let mut a = head.clone();
                    a.extend(["-vf".into(), vf.join(",")]);
                    a.extend(s(&["-c:v", "libx264", "-preset", "medium", "-pix_fmt", "yuv420p", "-b:v"]));
                    a.push(format!("{}", v as u64));
                    a.extend(s(&["-pass", pass, "-passlogfile"]));
                    a.push(log.to_string_lossy().to_string());
                    if pass == "1" {
                        a.extend(s(&["-an", "-f", "null", "NUL"]));
                    } else {
                        if want.mute { a.push("-an".into()) } else { a.extend(s(&["-c:a", "aac", "-b:a"])); a.push(format!("{}", sound as u64)); }
                        if to != "mkv" { a.extend(s(&["-movflags", "+faststart"])); }
                        a.push(end.clone());
                    }
                    ffmpeg(&ff, &a, secs)?;
                }
                if len(&dst) <= want.most {
                    return Ok(());
                }
                room *= want.most as f64 / len(&dst) as f64 * 0.97;
            }
            Ok(())
        })();
        for e in ["-0.log", "-0.log.mbtree", "-0.log.temp", "-0.log.mbtree.temp"] {
            let _ = std::fs::remove_file(format!("{}{e}", log.display()));
        }
        r?;
    }
    if len(&dst) > want.most {
        out.met = false;
        out.notes.push(format!("{} is the smallest it gets, so it's not under {}", size(len(&dst)), size(want.most)));
    }
    check(&dst, secs, &ff)
}
fn said_time(s: f64) -> String {
    if s < 90.0 { format!("{} seconds", s.round().max(1.0)) } else { format!("{} minutes", (s / 60.0).round()) }
}
/// It opens, and it's as long as it should be.
fn check(p: &Path, secs: f64, ff: &Path) -> Result<(), String> {
    let (got, _) = probe(ff, p);
    if got <= 0.0 || (secs > 0.0 && (got - secs).abs() > 1.5 + secs * 0.02) {
        return Err("The new recording didn't come out right, so I didn't keep it".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;

    fn w(f: impl Fn(&mut Want)) -> Option<Want> {
        let mut x = Want::default();
        f(&mut x);
        Some(x)
    }
    const MB: u64 = 1_000_000;

    /// A file that comes in while he's working keeps its name and what's in it.
    #[test]
    fn a_name_is_his_from_the_start() {
        let d = std::env::temp_dir().join(format!("deskbud-claim-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("film.mp4");
        // it came in right after he looked: he takes the next name
        let mut looked = [p.clone(), d.join("film (1).mp4")].into_iter().inspect(|n| if *n == p { std::fs::write(&p, b"yours").unwrap() });
        assert_eq!(put(&mut looked, b"his").unwrap(), d.join("film (1).mp4"));
        assert_eq!((std::fs::read(&p).unwrap(), std::fs::read(d.join("film (1).mp4")).unwrap()), (b"yours".to_vec(), b"his".to_vec()));
        // two jobs at once never get the same one, and somebody else can't make it either
        let (a, b) = (take(p.clone()).unwrap(), take(p.clone()).unwrap());
        assert_eq!((a.clone(), b), (d.join("film (2).mp4"), d.join("film (3).mp4")));
        assert!(std::fs::OpenOptions::new().write(true).create_new(true).open(&a).is_err());
        assert!(take(d.join("not there").join("x.pdf")).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// One of several that doesn't work leaves nothing behind.
    #[test]
    fn a_failed_one_leaves_no_empty_file() {
        let d = std::env::temp_dir().join(format!("deskbud-failed-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        image::RgbImage::new(20, 20).save(d.join("good.png")).unwrap();
        std::fs::write(d.join("bad.png"), b"nope").unwrap();
        let out = go(&[&d.join("good.png"), &d.join("bad.png")], "to jpg").unwrap();
        assert_eq!((out.files.len(), out.failed.len()), (1, 1));
        assert!(crate::convert::convert(&d.join("bad.png").to_string_lossy(), "jpg").is_err());
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, ["bad.png", "good.jpg", "good.png"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn what_people_say() {
        let pdfs: &[Kind] = &[Pdf, Pdf, Pdf];
        let pdf: &[Kind] = &[Pdf];
        let pics: &[Kind] = &[Picture, Picture];
        let pic: &[Kind] = &[Picture];
        let vid: &[Kind] = &[Video];
        let all: Vec<(&str, &[Kind], Option<Want>)> = vec![
            ("Merge these and keep it under 2 MB", pdfs, w(|x| { x.one = true; x.most = 2 * MB })),
            ("merge", pdfs, w(|x| x.one = true)),
            ("put these together in one pdf please", pdfs, w(|x| x.one = true)),
            ("combine them into a single file, less than 500kb", pdfs, w(|x| { x.one = true; x.most = 500_000 })),
            ("Just pages 3 to 5", pdf, w(|x| x.pages = "3-5".into())),
            ("only page 1", pdf, w(|x| x.pages = "1".into())),
            ("pages 1, 3 and 7-9", pdf, w(|x| x.pages = "1,3,7-9".into())),
            ("pages 1,3,5", pdf, w(|x| x.pages = "1,3,5".into())),
            ("keep the first 3 pages", pdf, w(|x| x.pages = "1-3".into())),
            ("remove the last page", pdf, w(|x| { x.pages = "last".into(); x.without = true })),
            ("everything except page 2", pdf, w(|x| { x.pages = "2".into(); x.without = true })),
            ("delete pages 2 and 4 and make it under 1mb", pdf, w(|x| { x.pages = "2,4".into(); x.without = true; x.most = MB })),
            ("page three to the last page", pdf, w(|x| x.pages = "3-last".into())),
            ("split it", pdf, w(|x| x.split = true)),
            ("split into separate pages", pdf, w(|x| x.split = true)),
            ("one file for each page", pdf, w(|x| x.split = true)),
            ("each page as a picture", pdf, w(|x| x.to = "jpg".into())),
            ("turn it into images", pdf, w(|x| x.to = "jpg".into())),
            ("convert page 2 to png", pdf, w(|x| { x.pages = "2".into(); x.to = "png".into() })),
            ("compress this pdf", pdf, w(|x| x.smaller = true)),
            ("rotate it", pdf, w(|x| x.turn = 90)),
            ("rotate left", pdf, w(|x| x.turn = 270)),
            ("turn it upside down", pdf, w(|x| x.turn = 180)),
            ("rotate 90 degrees counterclockwise", pic, w(|x| x.turn = 270)),
            ("Turn these photos into one PDF", pics, w(|x| { x.one = true; x.to = "pdf".into() })),
            ("to pdf", pics, w(|x| { x.one = true; x.to = "pdf".into() })),
            ("to separate pdfs", pics, w(|x| x.to = "pdf".into())),
            ("Make this 600x600, under 100 KB", pic, w(|x| { x.w = 600; x.h = 600; x.most = 100_000 })),
            ("600 × 600 px jpg between 20 and 50 kb", pic, w(|x| { x.w = 600; x.h = 600; x.least = 20_000; x.most = 50_000 })),
            ("passport", pic, None),
            ("3.5 x 4.5 cm, 20-50kb", pic, w(|x| { x.w = 413; x.h = 531; x.least = 20_000; x.most = 50_000 })),
            ("35mm by 45mm", pic, w(|x| { x.w = 413; x.h = 531 })),
            ("1200 wide", pic, w(|x| x.w = 1200)),
            ("resize to 800 px", pic, w(|x| x.w = 800)),
            ("half the size", pics, w(|x| x.percent = 50)),
            ("50%", pics, w(|x| x.percent = 50)),
            ("jpg to webp", pic, w(|x| x.to = "webp".into())),
            ("at least 20 kb and at most 50 kb", pic, w(|x| { x.least = 20_000; x.most = 50_000 })),
            ("no more than 1.5 mb", pic, w(|x| x.most = 1_500_000)),
            ("max 1,5 MB", pic, w(|x| x.most = 1_500_000)),
            ("small enough to email", pdf, w(|x| x.most = 18 * MB)),
            ("shrink it so i can send it on whatsapp", vid, w(|x| x.most = 16 * MB)),
            ("it is too big, make it under 2 mb", pdf, w(|x| x.most = 2 * MB)),
            ("it is sideways, rotate it right", pic, w(|x| x.turn = 90)),
            ("keep only the first minute of it", vid, w(|x| x.until = 60.0)),
            ("convert it to word", pdf, w(|x| x.to = "docx".into())),
            ("make this an editable word document", pdf, None),
            ("make this a word document", pdf, w(|x| x.to = "docx".into())),
            ("just page 2, as a word file", pdf, w(|x| { x.to = "docx".into(); x.pages = "2".into() })),
            ("merge these into one word file", pdfs, None),
            ("Get this video under 25 MB so I can email it", vid, w(|x| x.most = 25 * MB)),
            ("first 30 seconds", vid, w(|x| x.until = 30.0)),
            ("cut off the first 10 seconds", vid, w(|x| x.from = 10.0)),
            ("trim to the first 10 seconds", vid, w(|x| x.until = 10.0)),
            ("from 0:10 to 1:25, no sound", vid, w(|x| { x.from = 10.0; x.until = 85.0; x.mute = true })),
            ("the last 5 seconds as a gif", vid, w(|x| { x.from = -5.0; x.to = "gif".into() })),
            ("just the audio", vid, w(|x| x.to = "mp3".into())),
            ("remove the sound", vid, w(|x| x.mute = true)),
            ("1080p", vid, w(|x| x.h = 1080)),
            ("zip them", pics, w(|x| x.zip = true)),
            // what he doesn't know, he doesn't guess
            ("don't merge these", pdfs, None),
            ("merge all except the invoice", pdfs, None),
            ("remove the background", pic, None),
            ("blur the faces", pic, None),
            ("what is this", pdf, None),
            ("remove the watermark from page 2", pdf, None),
            ("split into 2 parts", pdf, None),
            ("flip it", pic, None),
            ("translate page 3 to spanish", pdf, None),
            ("sign page 2", pdf, None),
            ("", pdf, None),
            ("make it nice", pic, None),
        ];
        let bad: Vec<String> = all.iter().filter_map(|(t, k, want)| { let got = understand(t, k); (got != *want).then(|| format!("“{t}”\n   got  {got:?}\n   want {want:?}")) }).collect();
        assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn a_passport_photo() {
        let (a, b) = passport();
        assert!([(600, 600), (413, 531)].contains(&(a, b)));
        assert_eq!(understand("make it passport size, under 50 kb", &[Kind::Picture]), w(|x| { (x.w, x.h) = (a, b); x.most = 50_000 }));
        assert_eq!(understand("rename my passport", &[Kind::Picture]), None);
    }
    #[test]
    fn the_models_numbers_have_to_be_yours() {
        let two = Want { one: true, most: 2 * MB, ..Default::default() };
        assert!(fits(&two, "füge die zusammen, höchstens 2 MB"));
        assert!(!fits(&Want { most: 5 * MB, ..two.clone() }, "füge die zusammen, höchstens 2 MB"));
        assert!(!fits(&Want::default(), "hello"));
        assert!(!fits(&Want { pages: "4".into(), ..Default::default() }, "seite 3"));
        assert!(fits(&Want { pages: "3-last".into(), ..Default::default() }, "ab seite 3"));
    }

    #[test]
    fn what_the_model_wrote() {
        use serde_json::json;
        // (its real answers, 2026-12-24)
        let t = |v, t: &str, k: &[Kind]| from_model(&v, t, k);
        assert_eq!(t(json!({"one":true,"to":"pdf","smaller":true}), "füge die zusammen, höchstens 2 MB", &[Pdf, Pdf]), None, "it lost the 2 MB");
        assert_eq!(t(json!({"pages":"2 y 3"}), "solo las páginas 2 y 3", &[Pdf]).unwrap().pages, "2,3");
        assert_eq!(t(json!({"from":110,"until":140}), "the part 1:10 to 1:40", &[Video]), None);
        assert_eq!(t(json!({"no":true}), "sign it", &[Pdf]), None);
        assert_eq!(t(json!({"one":true,"most":"2 MB"}), "merge all except the invoice", &[Pdf, Pdf]), None);
        let w = t(json!({"w":800,"most":"200 KB"}), "800 Pixel breit, höchstens 200 KB", &[Picture]).unwrap();
        assert_eq!((w.w, w.most, tell(&w, 1).as_str()), (800, 200_000, "Make it 800 pixels wide, under 200 KB"));
        assert_eq!(tell(&Want { one: true, to: "pdf".into(), most: 2 * MB, ..Default::default() }, 3), "Join them into one PDF, under 2.0 MB");
    }

    #[test]
    fn every_button_is_a_line_he_knows() {
        for l in [vec!["a.pdf"], vec!["a.pdf", "b.pdf"], vec!["a.jpg"], vec!["a.jpg", "b.heic"], vec!["a.mp4"], vec!["a.mp3"], vec!["a.docx"], vec!["a.docx", "b.pdf"]] {
            let p: Vec<String> = l.iter().map(|x| x.to_string()).collect();
            let i = ideas(&p).unwrap();
            for t in i.chips.iter().map(|c| c.1).chain([i.hint]) {
                // (or a question about the file: ai/due.rs)
                assert!(crate::ai::due::asks(t) || understand(t, &kinds(&p)).is_some(), "{l:?}: {t}");
            }
        }
        assert!(ideas(&["x.exe".into()]).is_none());
        hold(vec!["a.pdf".into(), "b.pdf".into()]);
        assert!(heard("open chrome").is_none());
        assert!(heard("merge these").unwrap().1.one);
        assert!(heard("merge these").is_none(), "once");
    }

    #[test]
    fn page_lists() {
        assert_eq!(page_list("3-5,1,last", 9).unwrap(), [2, 3, 4, 0, 8]);
        assert_eq!(page_list("last2", 5).unwrap(), [3, 4]);
        assert_eq!(page_list("1-10", 4).unwrap(), [0, 1, 2, 3]);
        assert_eq!(page_list("odd", 5).unwrap(), [0, 2, 4]);
        assert!(page_list("7", 5).unwrap_err().contains("it has 5"));
        assert!(page_list("0", 5).is_err() && page_list("x", 5).is_err());
    }

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("deskbud-filedo-{n} é & (1)"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    /// Detail like a photo has: smooth shapes with grain over them.
    fn photo(w: u32, h: u32) -> image::RgbImage {
        let mut s = 7u32;
        image::RgbImage::from_fn(w, h, |x, y| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let g = (s >> 27) as f32 - 16.0;
            let v = |k: f32| ((x as f32 / k).sin() * 60.0 + (y as f32 / (k * 1.3)).cos() * 60.0 + 128.0 + g).clamp(0.0, 255.0) as u8;
            image::Rgb([v(97.0), v(61.0), v(143.0)])
        })
    }
    fn go(files: &[&PathBuf], text: &str) -> Result<Out, String> {
        let p: Vec<String> = files.iter().map(|p| p.to_string_lossy().to_string()).collect();
        let k: Vec<Kind> = files.iter().map(|p| kind(p)).collect();
        let want = understand(text, &k).unwrap_or_else(|| panic!("didn't understand “{text}”"));
        loop {
            match run(&p, &want) {
                Err(e) if e.contains("still on the last") => std::thread::sleep(Duration::from_millis(30)),
                r => return r,
            }
        }
    }

    #[test]
    fn pictures_to_the_size_a_form_wants() {
        let d = dir("pic");
        let f = d.join("me.png");
        photo(1200, 1600).save(&f).unwrap();
        let before = std::fs::read(&f).unwrap();
        for (t, wh, low, most) in [("600x600 under 100 kb", Some((600, 600)), 0, 100_000), ("3.5x4.5 cm between 20 and 50 kb", Some((413, 531)), 20_000, 50_000), ("under 300 kb", None, 0, 300_000), ("200x200 at least 90 kb", Some((200, 200)), 90_000, u64::MAX)] {
            let o = go(&[&f], t).unwrap();
            let img = image::open(&o.files[0]).unwrap();
            assert!(o.met && o.bytes >= low && o.bytes <= most, "{t}: {o:?}");
            if let Some(wh) = wh { assert_eq!((img.width(), img.height()), wh, "{t}"); }
        }
        // no way to get there: he says so, and doesn't call it done
        let o = go(&[&f], "1200x1600 under 3 kb").unwrap();
        assert!(!o.met && o.notes.iter().any(|n| n.contains("not under 3 KB")), "{o:?}");
        let o = go(&[&f], "rotate").unwrap();
        assert_eq!(image::image_dimensions(&o.files[0]).unwrap(), (1600, 1200));
        assert_eq!(std::fs::read(&f).unwrap(), before, "the original is never touched");
        // already small enough: nothing made
        let s = d.join("s.jpg");
        photo(50, 50).save(&s).unwrap();
        let o = go(&[&s], "under 1 mb").unwrap();
        assert!(o.files.is_empty() && o.notes[0].contains("already"), "{o:?}");
        // one bad file doesn't take the others with it
        let j = d.join("junk.jpg");
        std::fs::write(&j, b"nope").unwrap();
        let o = go(&[&s, &j], "to png").unwrap();
        assert_eq!((o.files.len(), o.failed.len()), (1, 1));
    }

    #[test]
    fn photos_become_one_pdf_that_fits() {
        let d = dir("photos");
        let f: Vec<PathBuf> = ["scan 10.jpg", "scan 2.jpg", "scan 1.png"].iter().map(|n| d.join(n)).collect();
        photo(1500, 1000).save(&f[0]).unwrap();
        photo(1000, 1500).save(&f[1]).unwrap();
        photo(900, 900).save(&f[2]).unwrap();
        let v: Vec<&PathBuf> = f.iter().collect();
        let o = go(&v, "merge these under 400 kb").unwrap();
        assert!(o.met && o.bytes < 400_000, "{o:?}");
        let p = PathBuf::from(&o.files[0]);
        let shapes: Vec<(u32, u32)> = (0..3).map(|i| { let x = pdf::draw(&p, i).unwrap(); (x.width(), x.height()) }).collect();
        assert!(shapes[0].0 == shapes[0].1 && shapes[1].0 < shapes[1].1 && shapes[2].0 > shapes[2].1, "in the order of their names: {shapes:?}");
        // back into pictures, in a folder
        let o = go(&[&p], "each page as a picture").unwrap();
        assert_eq!(o.files.len(), 3);
        assert!(o.folder.is_some());
        let o = go(&[&p], "split").unwrap();
        assert!(o.files.len() == 3 && o.files[0].ends_with("page 1.pdf"), "{o:?}");
        let o = go(&[&p], "page 2").unwrap();
        assert!(o.files[0].ends_with("(page 2).pdf"), "{o:?}");
        assert!(go(&[&p], "page 9").unwrap_err().contains("it has 3"));
    }

    #[test]
    fn a_video_under_a_size() {
        let Some(ff) = convert::ffmpeg() else { return };
        let d = dir("vid");
        let f = d.join("clip.mov");
        ffmpeg(&ff, &["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=25:duration=6", "-f", "lavfi", "-i", "sine=duration=6", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "12", "-shortest", f.to_str().unwrap()].map(String::from), 6.0).unwrap();
        let o = go(&[&f], "under 400 kb").unwrap();
        assert!(o.met && o.bytes <= 400_000 && o.bytes > 150_000, "{o:?}");
        let (s, tall) = probe(&ff, Path::new(&go(&[&f], "from 0:01 to 0:03, 360p, no sound").unwrap().files[0]));
        assert!((s - 2.0).abs() < 0.2 && tall == 360, "{s} {tall}");
        let o = go(&[&f], "just the audio, under 40 kb").unwrap();
        assert!(o.files[0].ends_with(".mp3") && o.bytes <= 40_000, "{o:?}");
        assert!((probe(&ff, Path::new(&go(&[&f], "cut off the last 2 seconds").unwrap().files[0])).0 - 4.0).abs() < 0.2);
        go(&[&f], "the first 1 second as a gif").unwrap();
        assert!(go(&[&f], "under 10 kb").unwrap_err().contains("doesn't fit"));
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 6, "nothing half-made is left: {left:?}");
    }
}
