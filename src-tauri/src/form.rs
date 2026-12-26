//! Forms in PDFs: the boxes you can type in, what's printed next to them, and answers put in them, on
//! this PC. ai/forms.rs says what goes where.
//!
//! Every answer is also drawn into its box here. Programs disagree on who does that (Adobe redraws, Chrome
//! may show nothing), so a form filled without it can look empty to whoever gets it.
use crate::pdf::inherited;
use lopdf::{decode_text_string, dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Text { most: usize, lines: bool, comb: bool },
    /// a box to tick, or one of several: what each stands for
    Tick(Vec<String>),
    /// (kept in the file, shown)
    Pick(Vec<(String, String)>),
}
#[derive(Debug, Clone)]
pub struct Field {
    id: ObjectId,
    /// the boxes on the pages (one field can be shown several times)
    at: Vec<ObjectId>,
    pub name: String,
    /// what a screen reader says for it: the best label there is, when there is one
    pub tip: String,
    /// what's printed next to it (labels(), only when asked)
    pub printed: String,
    pub kind: Kind,
    pub value: String,
    pub page: usize,
    pub rect: [f32; 4],
}
impl Field {
    /// What to call it when talking to you.
    pub fn label(&self) -> String {
        let l = [&self.tip, &self.printed, &self.name].into_iter().find(|l| telling(l)).unwrap_or(&self.name);
        let l = l.replace(['_', '\n', '\r'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
        let l = l.trim_end_matches([':', '*', ' ', '.']);
        if l.chars().count() > 48 { format!("{}…", l.chars().take(46).collect::<String>().trim_end()) } else { l.to_string() }
    }
}
/// "Text1", "undefined_2", "form1[0].#subform[0].TextField1[3]" say nothing.
pub fn telling(l: &str) -> bool {
    let l = l.rsplit('.').next().unwrap_or(l).to_lowercase();
    let w: String = l.chars().filter(|c| c.is_alphabetic()).collect();
    w.chars().count() > 1 && !["text", "textfield", "field", "undefined", "untitled", "textbox", "fillin", "input", "box", "check", "checkbox", "feld", "textfeld", "champ", "texte", "campo", "texto", "testo", "pole", "tf", "tb", "cb", "fill", "topmostsubform", "subform", "combobox", "dropdown", "list", "row", "column", "group", "radio", "button"].contains(&w.as_str())
}

fn num(o: &Object) -> Option<f32> {
    o.as_float().ok()
}
fn rect(d: &Document, id: ObjectId) -> Option<[f32; 4]> {
    let v: Vec<f32> = d.get_dictionary(id).ok()?.get_deref(b"Rect", d).ok()?.as_array().ok()?.iter().filter_map(num).collect();
    let [a, b, c, e] = v[..] else { return None };
    Some([a.min(c), b.min(e), a.max(c), b.max(e)])
}
fn said(d: &Document, f: &Dictionary, key: &[u8]) -> Option<String> {
    let o = f.get_deref(key, d).ok()?;
    match o {
        Object::Name(n) => Some(String::from_utf8_lossy(n).into()),
        Object::String(..) => decode_text_string(o).ok(),
        Object::Stream(s) => s.decompressed_content().ok().map(|b| String::from_utf8_lossy(&b).into()),
        _ => None,
    }
}
fn top(d: &Document) -> Option<Dictionary> {
    d.catalog().ok()?.get_deref(b"AcroForm", d).ok()?.as_dict().ok().cloned()
}

#[derive(Clone, Default)]
struct From {
    name: String,
    tip: String,
    ft: Vec<u8>,
    ff: i64,
    most: usize,
    value: String,
}
/// Every box you can type in or choose from. Err: why this one can't be filled in.
pub fn fields(d: &Document) -> Result<Vec<Field>, String> {
    let Some(form) = top(d) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    let pages: Vec<ObjectId> = d.get_pages().into_values().collect();
    let list = form.get_deref(b"Fields", d).and_then(|f| f.as_array()).cloned().unwrap_or_default();
    let mut seen = HashSet::new();
    let mut signed = false;
    for f in list.iter().filter_map(|f| f.as_reference().ok()) {
        down(d, f, From::default(), 0, &pages, &mut seen, &mut signed, &mut out);
    }
    if signed { return Err("It's signed, and filling it in would break the signature".into()) }
    if out.is_empty() && form.has(b"XFA") { return Err("This kind of form only works in Adobe Reader".into()) }
    // as you'd read them
    out.sort_by(|a, b| a.page.cmp(&b.page).then(((b.rect[3] / 8.0) as i32).cmp(&((a.rect[3] / 8.0) as i32))).then(a.rect[0].total_cmp(&b.rect[0])));
    Ok(out)
}
#[allow(clippy::too_many_arguments)]
fn down(d: &Document, id: ObjectId, mut from: From, deep: u8, pages: &[ObjectId], seen: &mut HashSet<ObjectId>, signed: &mut bool, out: &mut Vec<Field>) {
    if deep > 20 || !seen.insert(id) { return }
    let Ok(f) = d.get_dictionary(id) else { return };
    if let Some(t) = said(d, f, b"T") { from.name = if from.name.is_empty() { t } else { format!("{}.{t}", from.name) } }
    if let Some(t) = said(d, f, b"TU") { from.tip = t.trim().to_string() }
    if let Ok(t) = f.get_deref(b"FT", d).and_then(|x| x.as_name()) { from.ft = t.to_vec() }
    if let Ok(n) = f.get_deref(b"Ff", d).and_then(|x| x.as_i64()) { from.ff = n }
    if let Ok(n) = f.get_deref(b"MaxLen", d).and_then(|x| x.as_i64()) { from.most = n.max(0) as usize }
    if let Some(v) = said(d, f, b"V") { from.value = v }
    let kids: Vec<ObjectId> = f.get_deref(b"Kids", d).and_then(|k| k.as_array()).map(|k| k.iter().filter_map(|x| x.as_reference().ok()).collect()).unwrap_or_default();
    // (kids with a name are fields of their own; the others are just where it's shown)
    let (own, boxes): (Vec<ObjectId>, Vec<ObjectId>) = kids.iter().partition(|k| d.get_dictionary(**k).is_ok_and(|k| k.has(b"T")));
    for k in &own { down(d, *k, from.clone(), deep + 1, pages, seen, signed, out) }
    if !own.is_empty() { return }
    if from.ft == b"Sig" { *signed |= f.has(b"V"); return }
    let at: Vec<ObjectId> = if kids.is_empty() { vec![id] } else { boxes };
    let at: Vec<ObjectId> = at.into_iter().filter(|w| {
        let flags = d.get_dictionary(*w).and_then(|w| w.get_deref(b"F", d)).and_then(|x| x.as_i64()).unwrap_or(0);
        flags & 2 == 0 && rect(d, *w).is_some_and(|r| r[2] - r[0] > 2.0 && r[3] - r[1] > 2.0)
    }).collect();
    let Some(&first) = at.first() else { return };
    let bit = |n: u32| from.ff & (1 << (n - 1)) != 0;
    if bit(1) { return }
    let kind = match from.ft.as_slice() {
        // (a password, or a file to pick)
        b"Tx" if bit(14) || bit(21) => return,
        b"Tx" => Kind::Text { most: from.most, lines: bit(13), comb: bit(25) && from.most > 0 },
        b"Btn" if bit(17) => return,
        b"Btn" => {
            let mut l: Vec<String> = at.iter().filter_map(|w| on_of(d, *w)).collect();
            l.dedup();
            if from.value == "Off" { from.value.clear() }
            Kind::Tick(l)
        }
        b"Ch" => Kind::Pick(f.get_deref(b"Opt", d).and_then(|o| o.as_array()).map(|o| o.iter().filter_map(|x| {
            let x = d.dereference(x).ok()?.1;
            let t = |x: &Object| decode_text_string(d.dereference(x).ok()?.1).ok();
            match x { Object::Array(a) => Some((t(a.first()?)?, t(a.get(1)?)?)), x => t(x).map(|t| (t.clone(), t)) }
        }).collect()).unwrap_or_default()),
        _ => return,
    };
    let page = d.get_dictionary(first).and_then(|w| w.get(b"P")).and_then(|p| p.as_reference()).ok().and_then(|p| pages.iter().position(|x| *x == p))
        .or_else(|| pages.iter().position(|p| d.get_dictionary(*p).is_ok_and(|p| p.get_deref(b"Annots", d).and_then(|a| a.as_array()).is_ok_and(|a| a.iter().any(|x| x.as_reference().is_ok_and(|x| x == first))))));
    let Some(page) = page else { return };
    out.push(Field { id, rect: rect(d, first).unwrap_or_default(), at, name: from.name, tip: from.tip, printed: String::new(), kind, value: from.value.trim().to_string(), page });
}
/// What a tick box is called when it's on.
fn on_of(d: &Document, w: ObjectId) -> Option<String> {
    let n = d.get_dictionary(w).ok()?.get_deref(b"AP", d).ok()?.as_dict().ok()?.get_deref(b"N", d).ok()?.as_dict().ok()?;
    n.iter().map(|x| x.0).find(|k| k.as_slice() != b"Off").map(|k| String::from_utf8_lossy(k).into())
}

// ------------------------------------------------------------------ putting an answer in

/// Err: why it doesn't go in there, as a reason in brackets ("too long for its box").
pub fn put(d: &mut Document, f: &Field, answer: &str) -> Result<(), &'static str> {
    let answer = answer.trim();
    match &f.kind {
        Kind::Text { most, lines, comb } => {
            let t = if *lines { answer.to_string() } else { answer.split_whitespace().collect::<Vec<_>>().join(" ") };
            // (a box for 10 digits: "+91 98…" may still fit without its spaces)
            let t = if *most > 0 && t.chars().count() > *most { t.chars().filter(|c| c.is_alphanumeric()).collect() } else { t };
            if *most > 0 && t.chars().count() > *most { return Err("too long for its box") }
            draw_all(d, f, &t, *lines, if *comb { *most } else { 0 })?;
            set(d, f.id, text_string(&t));
        }
        Kind::Pick(l) => {
            let key = |t: &str| t.trim().to_lowercase();
            let (keep, show) = l.iter().find(|o| key(&o.1) == key(answer) || key(&o.0) == key(answer)).cloned().ok_or("not one of its choices")?;
            draw_all(d, f, &show, false, 0)?;
            set(d, f.id, text_string(&keep));
        }
        Kind::Tick(l) => {
            let key = answer.to_lowercase();
            let yes = ["yes", "y", "true", "x", "1", "on", "✓", "✔", "ja", "oui", "si", "sí", "sim"].contains(&key.as_str());
            let no = ["no", "n", "false", "0", "off", "nein", "non", "não", ""].contains(&key.as_str());
            let on = match l.as_slice() {
                [one] if yes => one.clone(),
                [_] if no => "Off".into(),
                many => many.iter().find(|o| o.to_lowercase() == key).cloned().ok_or("not one of its choices")?,
            };
            for w in &f.at {
                let mine = on_of(d, *w).is_some_and(|o| o == on);
                if let Ok(w) = d.get_dictionary_mut(*w) { w.set("AS", Object::Name(if mine { on.clone().into_bytes() } else { b"Off".to_vec() })) }
            }
            set(d, f.id, Object::Name(on.into_bytes()));
        }
    }
    Ok(())
}
fn set(d: &mut Document, id: ObjectId, v: Object) {
    if let Ok(f) = d.get_dictionary_mut(id) {
        f.set("V", v);
        // (a formatted copy of the old answer, and which line was chosen)
        f.remove(b"RV");
        f.remove(b"I");
    }
}
/// Once all of it is in: Adobe's second copy of the form would win over the answers.
pub fn done(d: &mut Document) {
    let form = d.catalog().ok().and_then(|c| c.get(b"AcroForm").ok()).and_then(|a| a.as_reference().ok());
    match form {
        Some(id) => { if let Ok(f) = d.get_dictionary_mut(id) { f.remove(b"XFA"); } }
        None => if let Ok(f) = d.catalog_mut().and_then(|c| c.get_mut(b"AcroForm")).and_then(|f| f.as_dict_mut()) { f.remove(b"XFA"); }
    }
    // (rights Adobe gave the untouched file: with them it warns that the file was changed)
    if let Ok(c) = d.catalog_mut() { c.remove(b"Perms"); }
}

fn draw_all(d: &mut Document, f: &Field, t: &str, lines: bool, cells: usize) -> Result<(), &'static str> {
    let mut made = Vec::new();
    for w in &f.at {
        let Some(r) = rect(d, *w) else { continue };
        let look = Look::of(d, *w);
        let (mut width, mut height) = (r[2] - r[0], r[3] - r[1]);
        if look.turn % 180 != 0 { std::mem::swap(&mut width, &mut height) }
        made.push((*w, picture_of(d, t, width, height, &look, lines, cells)?));
    }
    for (w, ap) in made {
        let id = d.add_object(ap);
        if let Ok(w) = d.get_dictionary_mut(w) { w.set("AP", dictionary! { "N" => id }) }
    }
    Ok(())
}
/// How the form's maker wants a box to look.
struct Look {
    size: f32,
    /// "0 0 0.5 rg"
    ink: String,
    /// 0 left, 1 middle, 2 right
    side: i64,
    paper: String,
    edge: String,
    edge_w: f32,
    turn: i64,
}
impl Look {
    fn of(d: &Document, w: ObjectId) -> Look {
        let up = |key: &[u8]| inherited(d, w, key).and_then(|o| d.dereference(&o).ok().map(|x| x.1.clone())).or_else(|| top(d).and_then(|f| f.get_deref(key, d).ok().cloned()));
        let da = up(b"DA").and_then(|o| o.as_str().map(|s| String::from_utf8_lossy(s).to_string()).ok()).unwrap_or_default();
        let mut parts: Vec<&str> = da.split_whitespace().collect();
        let mut size = 0.0;
        if let Some(i) = parts.iter().position(|p| *p == "Tf").filter(|i| *i >= 2) {
            size = parts[i - 1].parse().unwrap_or(0.0);
            parts.drain(i - 2..=i);
        }
        // (only a colour: whatever else is in there doesn't get into the drawing)
        let ok = parts.last().is_some_and(|l| matches!((*l, parts.len()), ("g", 2) | ("rg", 4) | ("k", 5))) && parts[..parts.len() - 1].iter().all(|n| n.parse::<f32>().is_ok());
        let ink = if ok { parts.join(" ") } else { "0 g".into() };
        let mk = d.get_dictionary(w).ok().and_then(|w| w.get_deref(b"MK", d).ok()).and_then(|m| m.as_dict().ok());
        let colour = |key: &[u8], ops: [&str; 3]| mk.and_then(|m| m.get_deref(key, d).ok()).and_then(|a| a.as_array().ok()).map(|a| a.iter().filter_map(num).collect::<Vec<f32>>()).and_then(|a| {
            let op = match a.len() { 1 => ops[0], 3 => ops[1], 4 => ops[2], _ => return None };
            Some(format!("{} {op}", a.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" ")))
        }).unwrap_or_default();
        let edge = colour(b"BC", ["G", "RG", "K"]);
        let edge_w = d.get_dictionary(w).ok().and_then(|w| w.get_deref(b"BS", d).ok()).and_then(|b| b.as_dict().ok()).and_then(|b| b.get_deref(b"W", d).ok()).and_then(num).unwrap_or(1.0);
        Look {
            size, ink, paper: colour(b"BG", ["g", "rg", "k"]), edge, edge_w,
            side: up(b"Q").and_then(|q| q.as_i64().ok()).unwrap_or(0),
            turn: mk.and_then(|m| m.get_deref(b"R", d).ok()).and_then(|r| r.as_i64().ok()).unwrap_or(0).rem_euclid(360),
        }
    }
}
/// The box with its answer in it.
fn picture_of(d: &mut Document, t: &str, w: f32, h: f32, look: &Look, lines: bool, cells: usize) -> Result<Stream, &'static str> {
    let mut c = String::new();
    if !look.paper.is_empty() { c += &format!("q {} 0 0 {w} {h} re f Q\n", look.paper) }
    if !look.edge.is_empty() && look.edge_w > 0.0 { let e = look.edge_w; c += &format!("q {} {e} w {} {} {} {} re S Q\n", look.edge, e / 2.0, e / 2.0, w - e, h - e) }
    let pad = 2.0f32.max(if look.edge.is_empty() { 0.0 } else { look.edge_w * 2.0 });
    let (iw, ih) = ((w - pad * 2.0).max(1.0), (h - 2.0).max(1.0));
    let mut res = Dictionary::new();
    c += "/Tx BMC q\n";
    if let Some(b) = plain(t) {
        let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
        res.set("Font", dictionary! { "Helv" => font });
        let auto = look.size <= 0.0;
        let mut s = if auto { if lines { 11.0 } else { (h * 0.68).clamp(4.0, 12.0) } } else { look.size };
        let rows = loop {
            let rows = if lines { wrap(&b, iw / s) } else { vec![b.clone()] };
            let fits = if cells > 0 { s <= (w / cells as f32) * 1.5 && s <= h } else { rows.iter().all(|r| wide(r) * s <= iw + 0.1) && (rows.len() == 1 && s <= h || rows.len() as f32 * s * 1.16 <= ih + s * 0.3) };
            if fits { break rows }
            s -= 0.5;
            // smaller than this nobody can read it
            if s < 4.0 { return Err("too long for its box") }
        };
        c += &format!("{pad} 1 {iw} {ih} re W n BT {} /Helv {s} Tf\n", look.ink);
        // (the middle of the capitals in the middle of the box)
        let mut y = if lines { h - pad - s * 0.82 } else { (h - s * 0.72) / 2.0 };
        for r in &rows {
            let mut show = |x: f32, r: &[u8]| c += &format!("1 0 0 1 {x} {y} Tm <{}> Tj\n", r.iter().map(|b| format!("{b:02X}")).collect::<String>());
            if cells > 0 {
                let cell = w / cells as f32;
                for (i, b) in r.iter().enumerate() { show(cell * (i as f32 + 0.5) - wide(&[*b]) * s / 2.0, &[*b]) }
            } else {
                show(pad + (iw - wide(r) * s).max(0.0) * look.side.clamp(0, 2) as f32 / 2.0, r);
            }
            y -= s * 1.16;
        }
        c += "ET ";
    } else {
        // Hindi, Arabic, Chinese, Polish…: Windows draws it, with whatever font has those letters
        let size = if look.size > 0.0 { look.size } else if lines { 11.0 } else { (h * 0.68).clamp(4.0, 12.0) };
        let (pw, ph, dots) = by_windows(t, iw, ih, size, look.side, lines).ok_or("letters I can't draw")?;
        let gray = |v: Vec<u8>, more: Option<ObjectId>| {
            let mut x = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => pw as i64, "Height" => ph as i64, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 };
            if let Some(m) = more { x.set("SMask", m) }
            Stream::new(x, v)
        };
        let ink = vec![0u8; dots.len()];
        let mask = d.add_object(gray(dots, None));
        let img = d.add_object(gray(ink, Some(mask)));
        res.set("XObject", dictionary! { "Im" => img });
        c += &format!("{iw} 0 0 {ih} {pad} 1 cm /Im Do ");
    }
    c += "Q EMC";
    let mut x = dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), w.into(), h.into()], "Resources" => res };
    let m: Option<[f32; 6]> = match look.turn { 90 => Some([0.0, 1.0, -1.0, 0.0, h, 0.0]), 180 => Some([-1.0, 0.0, 0.0, -1.0, w, h]), 270 => Some([0.0, -1.0, 1.0, 0.0, 0.0, w]), _ => None };
    if let Some(m) = m { x.set("Matrix", m.iter().map(|n| (*n).into()).collect::<Vec<Object>>()) }
    Ok(Stream::new(x, c.into_bytes()))
}
/// The text in the letters every PDF program has. None: it has others.
fn plain(t: &str) -> Option<Vec<u8>> {
    const MORE: &[(char, u8)] = &[('€', 0x80), ('‚', 0x82), ('„', 0x84), ('…', 0x85), ('Š', 0x8A), ('Œ', 0x8C), ('Ž', 0x8E), ('‘', 0x91), ('’', 0x92), ('“', 0x93), ('”', 0x94), ('•', 0x95), ('–', 0x96), ('—', 0x97), ('™', 0x99), ('š', 0x9A), ('œ', 0x9C), ('ž', 0x9E), ('Ÿ', 0x9F)];
    t.chars().filter(|c| *c != '\r').map(|c| match c {
        '\n' | ' '..='~' | '\u{a0}'..='\u{ff}' => Some(c as u32 as u8),
        '\t' => Some(b' '),
        c => MORE.iter().find(|m| m.0 == c).map(|m| m.1),
    }).collect()
}
/// How wide Helvetica sets it, at size 1.
fn wide(t: &[u8]) -> f32 {
    const W: [u16; 95] = [278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584];
    // (letters with marks on them: as wide as the widest of their kind)
    t.iter().map(|b| match b { 32..=126 => W[*b as usize - 32], 0x85 | 0x97 | 0x99 | 0x8C | 0xC6 => 1000, 0xC0..=0xDE => 778, _ => 611 } as f32 / 1000.0).sum()
}
fn wrap(t: &[u8], most: f32) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for line in t.split(|b| *b == b'\n') {
        let mut now: Vec<u8> = Vec::new();
        for w in line.split(|b| *b == b' ').filter(|w| !w.is_empty()) {
            let next = if now.is_empty() { w.to_vec() } else { [&now[..], b" ", w].concat() };
            if now.is_empty() || wide(&next) <= most { now = next } else { out.push(std::mem::replace(&mut now, w.to_vec())) }
        }
        out.push(now);
    }
    out
}
/// Drawn by Windows at 300 dots an inch: (width, height, how much ink at each dot).
fn by_windows(t: &str, w: f32, h: f32, size: f32, side: i64, lines: bool) -> Option<(usize, usize, Vec<u8>)> {
    use windows::Win32::Foundation::{COLORREF, RECT};
    use windows::Win32::Graphics::Gdi::*;
    let k = (300.0 / 72.0f32).min(4000.0 / w.max(h));
    let (pw, ph) = (((w * k) as i32).max(1), ((h * k) as i32).max(1));
    let mut text: Vec<u16> = t.encode_utf16().collect();
    let how = DT_NOPREFIX | if lines { DT_WORDBREAK } else { DT_SINGLELINE | DT_VCENTER } | match side { 1 => DT_CENTER, 2 => DT_RIGHT, _ => DT_LEFT };
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: pw, biHeight: -ph, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else { let _ = DeleteDC(dc); return None };
        let old = SelectObject(dc, bmp.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0xffffff));
        let mut s = size;
        let done = loop {
            // (gray edges, no coloured ones)
            let font = CreateFontW(-((s * k) as i32).max(1), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, windows::core::w!("Segoe UI"));
            let was = SelectObject(dc, font.into());
            let mut r = RECT { right: pw, bottom: ph, ..Default::default() };
            DrawTextW(dc, &mut text, &mut r, how | DT_CALCRECT);
            let fits = r.right <= pw && r.bottom <= ph + (s * k * 0.35) as i32;
            if fits {
                let mut r = RECT { right: pw, bottom: ph, ..Default::default() };
                DrawTextW(dc, &mut text, &mut r, how);
                let _ = GdiFlush();
            }
            SelectObject(dc, was);
            let _ = DeleteObject(font.into());
            if fits { break true }
            s -= 0.5;
            if s < 4.0 { break false }
        };
        let v = done.then(|| std::slice::from_raw_parts(bits as *const u8, (pw * ph * 4) as usize).chunks(4).map(|p| p[1]).collect::<Vec<u8>>());
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        // (nothing drawn: a font with none of these letters)
        v.filter(|v| v.iter().any(|b| *b > 60)).map(|v| (pw as usize, ph as usize, v))
    }
}

// ------------------------------------------------------------------ what's printed next to a box

/// Boxes with names that say nothing get the words printed to their left, or above them, read off the page.
pub fn labels(p: &std::path::Path, d: &Document, all: &mut [Field]) {
    let mut pages: Vec<usize> = all.iter().filter(|f| !telling(&f.tip) && !telling(&f.name)).map(|f| f.page).collect();
    pages.dedup();
    let ids: Vec<ObjectId> = d.get_pages().into_values().collect();
    for n in pages.into_iter().take(12) {
        let get = |key: &[u8]| inherited(d, ids[n], key).and_then(|o| d.dereference(&o).ok().map(|x| x.1.clone()));
        if get(b"Rotate").and_then(|r| r.as_i64().ok()).unwrap_or(0) % 360 != 0 { continue }
        let Some(page) = get(b"CropBox").or_else(|| get(b"MediaBox")).and_then(|b| b.as_array().ok().map(|a| a.iter().filter_map(num).collect::<Vec<f32>>())).filter(|b| b.len() == 4) else { continue };
        let Ok(img) = crate::pdf::draw(p, n) else { continue };
        let k = img.width() as f32 / (page[2] - page[0]).abs().max(1.0);
        let tmp = crate::convert::temp(".png");
        let words = img.to_rgb8().save(&tmp).ok().and_then(|_| crate::ocr::words(&tmp).ok()).unwrap_or_default();
        let _ = std::fs::remove_file(&tmp);
        let (left, high) = (page[0].min(page[2]), page[1].max(page[3]));
        let boxes: Vec<[f32; 4]> = all.iter().filter(|f| f.page == n).map(|f| [(f.rect[0] - left) * k, (high - f.rect[3]) * k, (f.rect[2] - left) * k, (high - f.rect[1]) * k]).collect();
        for f in all.iter_mut().filter(|f| f.page == n && !telling(&f.tip) && !telling(&f.name)) {
            let r = [(f.rect[0] - left) * k, (high - f.rect[3]) * k, (f.rect[2] - left) * k, (high - f.rect[1]) * k];
            f.printed = beside(&words, r, &boxes);
        }
    }
}
/// `words`: (text, left, top, right, bottom), in reading order.
fn beside(words: &[(String, [f32; 4])], b: [f32; 4], boxes: &[[f32; 4]]) -> String {
    let tall = |r: &[f32; 4]| (r[3] - r[1]).max(1.0);
    // a run of words on one line that ends at `right`, going left until there's a gap or another box
    let run = |line: Vec<&(String, [f32; 4])>, from_left: bool| {
        let mut out: Vec<&(String, [f32; 4])> = Vec::new();
        let it: Box<dyn Iterator<Item = &(String, [f32; 4])>> = if from_left { Box::new(line.into_iter()) } else { Box::new(line.into_iter().rev()) };
        for w in it {
            if let Some(l) = out.last() {
                let (a, z) = if from_left { (l.1[2], w.1[0]) } else { (w.1[2], l.1[0]) };
                let mid = (w.1[1] + w.1[3]) / 2.0;
                if z - a > tall(&w.1) * 1.6 || boxes.iter().any(|o| o[0] >= a - 2.0 && o[2] <= z + 2.0 && o[1] < mid && mid < o[3]) { break }
            }
            out.push(w);
        }
        if !from_left { out.reverse() }
        out.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" ")
    };
    let sorted = |mut v: Vec<&(String, [f32; 4])>| -> Vec<(String, [f32; 4])> { v.sort_by(|a, z| a.1[0].total_cmp(&z.1[0])); v.into_iter().cloned().collect() };
    // on its line, before it, with no other box in between
    let line = sorted(words.iter().filter(|(_, w)| { let m = (w[1] + w[3]) / 2.0; m > b[1] - tall(w) * 0.3 && m < b[3] + tall(w) * 0.3 && w[2] <= b[0] + tall(w) * 0.5 }).collect());
    let left = line.last().filter(|last| !boxes.iter().any(|o| o[2] <= b[0] + 2.0 && o[0] >= last.1[2] - 2.0 && o[1] < b[3] && o[3] > b[1])).map(|last| (b[0] - last.1[2]) / tall(&last.1));
    if left.is_some_and(|gap| gap < 6.0) { return run(line.iter().collect(), false) }
    // right above it
    let near = |w: &[f32; 4]| w[3] <= b[1] + tall(w) * 0.4 && b[1] - w[3] < tall(w) * 1.3 && w[0] < b[2] && w[2] > b[0] - tall(w);
    let over = sorted(words.iter().filter(|w| near(&w.1)).collect());
    // (a column of labels can end a good way before its boxes)
    if over.is_empty() && left.is_some_and(|gap| gap < 20.0) { return run(line.iter().collect(), false) }
    run(over.iter().collect(), true)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::pdf;

    /// A form on an A4 page: (name, tip, what's printed left of it, flags, more keys).
    pub fn made(rows: &[(&str, &str, &str, i64)]) -> Document {
        let mut d = Document::with_version("1.6");
        let (tree, page) = (d.new_object_id(), d.new_object_id());
        let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let (mut words, mut all) = (String::from("BT /F1 12 Tf\n"), Vec::new());
        for (i, (name, tip, print, ff)) in rows.iter().enumerate() {
            let y = 760 - 34 * i as i64;
            words += &format!("1 0 0 1 60 {} Tm ({print}) Tj\n", y + 6);
            let mut f = dictionary! { "Type" => "Annot", "Subtype" => "Widget", "F" => 4, "FT" => "Tx", "Ff" => *ff, "T" => text_string(name), "Rect" => vec![220.into(), y.into(), 520.into(), (y + 20).into()], "P" => page, "DA" => Object::string_literal("0 0 0.6 rg /Helv 0 Tf"), "MK" => dictionary! { "BC" => vec![0.into()] } };
            if !tip.is_empty() { f.set("TU", text_string(tip)) }
            all.push(Object::Reference(d.add_object(f)));
        }
        words += "ET";
        let c = d.add_object(Stream::new(dictionary! {}, words.into_bytes()));
        d.objects.insert(page, dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => c, "Annots" => all.clone(), "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()], "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } } }.into());
        d.objects.insert(tree, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] }.into());
        let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree, "AcroForm" => dictionary! { "Fields" => all } });
        d.trailer.set("Root", cat);
        d
    }
    fn ink(p: &std::path::Path, r: [f32; 4]) -> usize {
        let i = pdf::draw(p, 0).unwrap().to_luma8();
        let k = i.width() as f32 / 595.0;
        let (a, b, c, e) = ((r[0] + 3.0) * k, (842.0 - r[3] + 3.0) * k, (r[2] - 3.0) * k, (842.0 - r[1] - 3.0) * k);
        (b as u32..e as u32).flat_map(|y| (a as u32..c as u32).map(move |x| (x, y))).filter(|(x, y)| i.get_pixel(*x, *y).0[0] < 160).count()
    }

    #[test]
    fn answers_are_kept_and_seen() {
        let mut d = made(&[("name", "", "Name", 0), ("city", "", "City", 0), ("hindi", "", "In Hindi", 0), ("code", "", "Code", 1 << 24), ("about", "", "About", 1 << 12), ("empty", "", "Left empty", 0), ("locked", "", "Office only", 1)]);
        let id = fields(&d).unwrap().iter().find(|f| f.name == "code").unwrap().id;
        d.get_dictionary_mut(id).unwrap().set("MaxLen", 6);
        let all = fields(&d).unwrap();
        assert_eq!(all.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["name", "city", "hindi", "code", "about", "empty"]);
        for (i, t) in ["Zoë O’Brien", "Łódź", "निजिल", "560001", "one two"].iter().enumerate() { put(&mut d, &all[i], t).unwrap() }
        assert!(put(&mut d, &all[3], "1234567").is_err());
        assert!(put(&mut d, &all[0], &"very long ".repeat(40)).is_err());
        done(&mut d);
        let p = crate::convert::temp(".pdf");
        pdf::save(d, &p).unwrap();
        let back = fields(&pdf::open(&p).unwrap()).unwrap();
        assert_eq!(back.iter().map(|f| f.value.as_str()).collect::<Vec<_>>(), ["Zoë O’Brien", "Łódź", "निजिल", "560001", "one two", ""]);
        // Windows' own PDF reader, which redraws nothing, shows them all
        for f in &back { assert_eq!(ink(&p, f.rect) > 30, !f.value.is_empty(), "{} {}", f.name, ink(&p, f.rect)) }
        if let Ok(k) = std::env::var("DESKBUD_KEEP") { pdf::draw(&p, 0).unwrap().save(k).unwrap() }
        let _ = std::fs::remove_file(&p);
    }
    #[test]
    fn ticks_and_choices() {
        let mut d = made(&[("agree", "", "", 0), ("land", "", "", 0)]);
        let all = fields(&d).unwrap();
        let look = |d: &mut Document| d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 9.into(), 9.into()] }, vec![]));
        let (on, off) = (look(&mut d), look(&mut d));
        let a = d.get_dictionary_mut(all[0].id).unwrap();
        a.set("FT", "Btn");
        a.set("AP", dictionary! { "N" => dictionary! { "Ja" => on, "Off" => off } });
        let c = d.get_dictionary_mut(all[1].id).unwrap();
        c.set("FT", "Ch");
        c.set("Opt", vec![Object::Array(vec![text_string("DE"), text_string("Germany")]), Object::Array(vec![text_string("IN"), text_string("India")])]);
        let all = fields(&d).unwrap();
        put(&mut d, &all[0], "yes").unwrap();
        put(&mut d, &all[1], "india").unwrap();
        assert!(put(&mut d, &all[1], "Atlantis").is_err());
        let b = fields(&d).unwrap();
        assert_eq!((b[0].value.as_str(), b[1].value.as_str()), ("Ja", "IN"));
        assert_eq!(d.get_dictionary(b[0].id).unwrap().get(b"AS").unwrap().as_name().unwrap(), b"Ja");
        put(&mut d, &all[0], "no").unwrap();
        assert_eq!(fields(&d).unwrap()[0].value, "");
    }
    /// "Text1" next to a printed "First name" is the first name. Needs an OCR language, as every Windows has.
    #[test]
    fn printed_labels() {
        let d = made(&[("Text1", "", "First name:", 0), ("Text2", "", "Email address", 0), ("phone", "", "Something else", 0)]);
        let p = crate::convert::temp(".pdf");
        pdf::save(d, &p).unwrap();
        let d = pdf::open(&p).unwrap();
        let mut all = fields(&d).unwrap();
        labels(&p, &d, &mut all);
        let _ = std::fs::remove_file(&p);
        assert_eq!(all.iter().map(|f| f.label()).collect::<Vec<_>>(), ["First name", "Email address", "phone"]);
        // above it instead, as most printed forms have it
        let w = |t: &str, x: f32, y: f32| (t.to_string(), [x, y, x + 40.0, y + 12.0]);
        assert_eq!(beside(&[w("Last", 10.0, 10.0), w("name", 54.0, 10.0), w("Town", 300.0, 10.0)], [10.0, 26.0, 200.0, 50.0], &[]), "Last name");
    }
    #[test]
    fn signed_and_strange_ones() {
        let mut d = made(&[("a", "", "", 0), ("sig", "", "", 0)]);
        let id = fields(&d).unwrap()[1].id;
        d.get_dictionary_mut(id).unwrap().set("FT", "Sig");
        assert_eq!(fields(&d).unwrap().len(), 1);
        d.get_dictionary_mut(id).unwrap().set("V", dictionary! { "Type" => "Sig" });
        assert!(fields(&d).unwrap_err().contains("signed"));
        assert!(fields(&Document::with_version("1.4")).unwrap().is_empty());
        for (t, y) in [("Text1", false), ("undefined_2", false), ("form1[0].#subform[0].TextField1[3]", false), ("form1[0].FirstName[0]", true), ("Vorname", true), ("", false), ("T", false)] { assert_eq!(telling(t), y, "{t}") }
    }
}
