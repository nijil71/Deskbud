//! PDFs taken apart and put together, on this PC: joined, some of their pages, a file per page, turned,
//! smaller, made from pictures, and drawn as pictures. filedo.rs says what's wanted.
//!
//! Pages you leave out are really gone from the new file: other pages can still point at them (links,
//! form fields), and "just page 3" mustn't carry the rest along unseen.
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, SaveOptions, Stream};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

pub fn open(p: &Path) -> Result<Document, String> {
    let locked = || format!("“{}” is locked with a password. Save an unlocked copy first", name_of(p));
    let d = Document::load(p).map_err(|e| {
        let e = e.to_string().to_lowercase();
        if e.contains("password") || e.contains("crypt") { locked() } else { format!("“{}” is damaged, or isn't really a PDF", name_of(p)) }
    })?;
    if d.is_encrypted() || d.was_encrypted() {
        return Err(locked());
    }
    if d.get_pages().is_empty() {
        return Err(format!("“{}” has no pages I can read", name_of(p)));
    }
    Ok(d)
}

pub fn pages(d: &Document) -> usize {
    d.get_pages().len()
}

/// Written small, then read back: a file nobody can open must never be called done.
pub fn save(mut d: Document, dst: &Path) -> Result<u64, String> {
    let want = pages(&d);
    let bytes = bytes(&mut d)?;
    match Document::load_mem(&bytes) {
        Ok(back) if pages(&back) == want => {}
        _ => return Err("The new PDF didn't come out right, so I didn't keep it".into()),
    }
    std::fs::write(dst, &bytes).map_err(|e| format!("Couldn't save it: {e}"))?;
    Ok(bytes.len() as u64)
}
fn bytes(d: &mut Document) -> Result<Vec<u8>, String> {
    d.compress();
    let mut out = Vec::new();
    let o = SaveOptions::builder().use_object_streams(true).use_xref_streams(true).compression_level(9).build();
    d.save_with_options(&mut out, o).map_err(|e| format!("Couldn't write the PDF: {e}"))?;
    Ok(out)
}

// ------------------------------------------------------------------ putting pages together

/// A page's own value, or the one it gets from the page groups above it.
pub(crate) fn inherited(d: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut at = page;
    for _ in 0..40 {
        let p = d.get_dictionary(at).ok()?;
        if let Ok(v) = p.get(key) {
            return Some(v.clone());
        }
        at = p.get(b"Parent").and_then(|x| x.as_reference()).ok()?;
    }
    None
}

/// The places links name ("chapter.2"), as the page and spot they mean.
fn named_places(d: &Document) -> BTreeMap<Vec<u8>, Object> {
    let mut out = BTreeMap::new();
    let Ok(cat) = d.catalog() else { return out };
    let spot = |o: &Object| -> Option<Object> {
        match d.dereference(o).ok()?.1 {
            Object::Array(a) => Some(Object::Array(a.clone())),
            Object::Dictionary(x) => x.get_deref(b"D", d).ok().filter(|v| v.as_array().is_ok()).cloned(),
            _ => None,
        }
    };
    if let Ok(x) = cat.get_deref(b"Dests", d).and_then(|x| x.as_dict()) {
        out.extend(x.iter().filter_map(|(k, v)| Some((k.clone(), spot(v)?))));
    }
    let mut todo: Vec<&Dictionary> = cat.get_deref(b"Names", d).and_then(|x| x.as_dict()).and_then(|n| n.get_deref(b"Dests", d)).and_then(|x| x.as_dict()).into_iter().collect();
    let mut seen = 0;
    while let Some(n) = todo.pop() {
        seen += 1;
        if seen > 20_000 {
            break;
        }
        if let Ok(a) = n.get_deref(b"Names", d).and_then(|x| x.as_array()) {
            for kv in a.chunks(2) {
                if let [k, v] = kv {
                    if let (Ok(k), Some(v)) = (k.as_str(), spot(v)) {
                        out.insert(k.to_vec(), v);
                    }
                }
            }
        }
        if let Ok(a) = n.get_deref(b"Kids", d).and_then(|x| x.as_array()) {
            todo.extend(a.iter().filter_map(|k| d.dereference(k).ok()?.1.as_dict().ok()));
        }
    }
    out
}

/// The notes, links and form boxes on a page that are objects of their own.
fn marks(d: &Document, page: ObjectId) -> Vec<ObjectId> {
    let Ok(p) = d.get_dictionary(page) else { return vec![] };
    p.get_deref(b"Annots", d).and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.as_reference().ok()).collect()).unwrap_or_default()
}

/// A form field that still has a box on a page we kept.
fn field_left(d: &mut Document, id: ObjectId, deep: u8) -> bool {
    let Ok(f) = d.get_dictionary(id) else { return false };
    let Ok(kids) = f.get_deref(b"Kids", d).and_then(|k| k.as_array()).cloned() else { return true };
    if deep > 20 {
        return true;
    }
    let left: Vec<Object> = kids.into_iter().filter(|k| k.as_reference().is_ok_and(|k| field_left(d, k, deep + 1))).collect();
    let any = !left.is_empty();
    if any {
        if let Ok(f) = d.get_dictionary_mut(id) {
            f.set("Kids", left);
        }
    } else {
        d.objects.remove(&id);
    }
    any
}

/// One PDF out of these pages (from 0, in this order) of these PDFs.
pub fn build(from: Vec<(Document, Vec<usize>)>) -> Result<Document, String> {
    let mut out = Document::with_version("1.7");
    let (mut next, mut kids, mut fields, mut form) = (1u32, Vec::<ObjectId>::new(), Vec::<Object>::new(), None::<Dictionary>);
    for (mut d, keep) in from {
        d.renumber_objects_with(next);
        next = d.max_id + 1;
        let all: Vec<ObjectId> = d.get_pages().into_values().collect();
        let mut seen = HashSet::new();
        let keep: Vec<ObjectId> = keep.iter().filter_map(|&i| all.get(i).copied()).filter(|i| seen.insert(*i)).collect();
        let places = named_places(&d);
        let mut own = Vec::new();
        for &p in &keep {
            for k in ["Resources", "MediaBox", "CropBox", "Rotate"] {
                if let Some(v) = inherited(&d, p, k.as_bytes()) {
                    own.push((p, k, v));
                }
            }
            for a in marks(&d, p) {
                let Ok(x) = d.get_dictionary(a) else { continue };
                let named = |o: &Object| o.as_str().or_else(|_| o.as_name()).ok().and_then(|n| places.get(n)).cloned();
                let dest = x.get(b"Dest").ok().and_then(named);
                let act = x.get_deref(b"A", &d).and_then(|a| a.as_dict()).ok().and_then(|a| Some((a.clone(), a.get(b"D").ok().and_then(named)?)));
                if let Ok(x) = d.get_dictionary_mut(a) {
                    if let Some(v) = dest {
                        x.set("Dest", v);
                    }
                    if let Some((mut a, v)) = act {
                        a.set("D", v);
                        x.set("A", a);
                    }
                }
            }
        }
        // the pages left out, with what's on them
        let kept: HashSet<ObjectId> = keep.iter().flat_map(|p| marks(&d, *p)).collect();
        for p in all.iter().filter(|p| !keep.contains(p)) {
            for a in marks(&d, *p) {
                if !kept.contains(&a) {
                    d.objects.remove(&a);
                }
            }
            d.objects.remove(p);
        }
        let af = d.catalog().and_then(|c| c.get_deref(b"AcroForm", &d)).and_then(|f| f.as_dict()).ok().cloned();
        if let Some(mut af) = af {
            let list = af.get_deref(b"Fields", &d).and_then(|f| f.as_array()).cloned().unwrap_or_default();
            for f in list {
                if f.as_reference().is_ok_and(|id| field_left(&mut d, id, 0)) {
                    fields.push(f);
                }
            }
            // (XFA is a second copy of the form, with the answers on every page)
            af.remove(b"XFA");
            af.remove(b"CO");
            form.get_or_insert(af);
        }
        for (p, k, v) in own {
            if let Ok(x) = d.get_dictionary_mut(p) {
                x.set(k, v);
            }
        }
        for &p in &keep {
            if let Ok(x) = d.get_dictionary_mut(p) {
                // where it sat in the old file's structure means nothing in this one
                for k in [&b"StructParents"[..], b"B", b"PieceInfo", b"Metadata"] {
                    x.remove(k);
                }
            }
        }
        kids.extend(&keep);
        out.objects.extend(d.objects);
        out.max_id = next - 1;
    }
    if kids.is_empty() {
        return Err("That leaves no pages".into());
    }
    let tree = out.new_object_id();
    for k in &kids {
        if let Ok(x) = out.get_dictionary_mut(*k) {
            x.set("Parent", tree);
        }
    }
    out.objects.insert(tree, dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids.into_iter().map(Object::Reference).collect::<Vec<_>>() }.into());
    let mut cat = dictionary! { "Type" => "Catalog", "Pages" => tree };
    if let (Some(mut f), false) = (form, fields.is_empty()) {
        f.set("Fields", fields);
        cat.set("AcroForm", f);
    }
    let cat = out.add_object(cat);
    out.trailer.set("Root", cat);
    out.prune_objects();
    Ok(out)
}

/// Every page turned clockwise.
pub fn turn(d: &mut Document, by: i32) {
    for p in d.get_pages().into_values().collect::<Vec<_>>() {
        let now = inherited(d, p, b"Rotate").and_then(|r| r.as_i64().ok()).unwrap_or(0);
        if let Ok(x) = d.get_dictionary_mut(p) {
            x.set("Rotate", (now + by as i64).rem_euclid(360));
        }
    }
}

// ------------------------------------------------------------------ pictures into a PDF

/// A page the shape of the picture, no bigger than A4's long side. A photo goes in as it is; anything
/// else without loss.
pub fn from_picture(src: &Path) -> Result<Document, String> {
    let raw = std::fs::read(src).map_err(|e| e.to_string())?;
    let mut d = Document::with_version("1.7");
    let img = crate::convert::open_any(src)?;
    let (w, h) = (img.width(), img.height());
    let as_is = raw.starts_with(&[0xff, 0xd8]) && !turned(src) && matches!(img.color(), image::ColorType::Rgb8 | image::ColorType::L8) && jpeg_parts(&raw).is_some_and(|n| n == img.color().channel_count());
    let gray = img.color().channel_count() < 3;
    let mut x = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "BitsPerComponent" => 8, "ColorSpace" => if gray { "DeviceGray" } else { "DeviceRGB" } };
    let s = if as_is {
        x.set("Filter", "DCTDecode");
        Stream::new(x, raw).with_compression(false)
    } else {
        let flat = image::DynamicImage::ImageRgb8(crate::convert::flatten_white(&img));
        Stream::new(x, if gray { flat.to_luma8().into_raw() } else { flat.into_rgb8().into_raw() })
    };
    let im = d.add_object(s);
    let k = (842.0 / w.max(h) as f64).min(0.75);
    let (pw, ph) = (w as f64 * k, h as f64 * k);
    let c = d.add_object(Stream::new(dictionary! {}, format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /Im0 Do Q").into_bytes()));
    let tree = d.new_object_id();
    let page = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => tree, "Contents" => c,
        "MediaBox" => vec![0.into(), 0.into(), Object::Real(pw), Object::Real(ph)],
        "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => im } },
    });
    d.objects.insert(tree, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] }.into());
    let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    d.trailer.set("Root", cat);
    Ok(d)
}
/// A photo stored on its side, with a note saying which way is up: a PDF doesn't read that note.
fn turned(src: &Path) -> bool {
    use image::ImageDecoder;
    (|| image::ImageReader::open(src).ok()?.with_guessed_format().ok()?.into_decoder().ok()?.orientation().ok())().is_some_and(|o| o != image::metadata::Orientation::NoTransforms)
}
/// How many colours a JPEG stores (4: made for print, which a reader shows wrong without more to go on).
fn jpeg_parts(b: &[u8]) -> Option<u8> {
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xff {
            return None;
        }
        let m = b[i + 1];
        if m == 0xff {
            i += 1;
            continue;
        }
        if (0xc0..=0xcf).contains(&m) && ![0xc4, 0xc8, 0xcc].contains(&m) {
            return Some(b[i + 9]);
        }
        i += 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
    }
    None
}

// ------------------------------------------------------------------ smaller

/// (longest side in pixels, JPEG quality), gentlest first. The last still reads on a screen.
const STEPS: &[(u32, u8)] = &[(2600, 84), (2000, 78), (1700, 70), (1400, 62), (1150, 55), (950, 46), (800, 38)];

/// The pictures inside made smaller: the text and drawings stay as sharp as they were. The first step
/// that gets under `most`, or the smallest there is.
pub fn shrink(d: &mut Document, most: Option<u64>) -> Result<u64, String> {
    d.prune_objects();
    let start = bytes(d)?.len() as u64;
    if most.is_some_and(|m| start <= m) {
        return Ok(start);
    }
    let pics: Vec<(ObjectId, image::DynamicImage, usize)> = d.objects.iter().filter_map(|(id, o)| Some((*id, picture(d, o)?, o.as_stream().ok()?.content.len()))).collect();
    if pics.is_empty() {
        return Ok(start);
    }
    let steps = if most.is_some() { STEPS } else { &STEPS[1..2] };
    let mut size = start;
    let mut now: BTreeMap<ObjectId, usize> = pics.iter().map(|(id, _, n)| (*id, *n)).collect();
    for &(side, q) in steps {
        if crate::filedo::stopped() {
            return Err(crate::filedo::STOPPED.into());
        }
        for (id, img, _) in &pics {
            let small = if img.width().max(img.height()) > side { img.resize(side, side, image::imageops::FilterType::CatmullRom) } else { img.clone() };
            let j = crate::filedo::jpeg(&small, q)?;
            if j.len() >= now[id] {
                continue;
            }
            now.insert(*id, j.len());
            let gray = small.color().channel_count() < 3;
            if let Ok(s) = d.get_object_mut(*id).and_then(|o| o.as_stream_mut()) {
                s.dict.set("Width", small.width() as i64);
                s.dict.set("Height", small.height() as i64);
                s.dict.set("BitsPerComponent", 8);
                s.dict.set("ColorSpace", if gray { "DeviceGray" } else { "DeviceRGB" });
                s.dict.set("Filter", "DCTDecode");
                s.dict.remove(b"DecodeParms");
                s.set_content(j);
                s.allows_compression = false;
            }
        }
        size = bytes(d)?.len() as u64;
        if most.is_none_or(|m| size <= m) {
            break;
        }
    }
    Ok(size)
}

/// A picture in the PDF that can be made smaller safely: plain RGB or gray. Masks, print colours and
/// scans in black and white (already tiny) stay as they are.
fn picture(d: &Document, o: &Object) -> Option<image::DynamicImage> {
    let s = o.as_stream().ok()?;
    let x = &s.dict;
    if x.get_deref(b"Subtype", d).and_then(|v| v.as_name()).ok()? != b"Image" || x.has(b"Decode") || x.get_deref(b"ImageMask", d).and_then(|v| v.as_bool()).unwrap_or(false) {
        return None;
    }
    // "this colour is see-through" doesn't survive JPEG
    if x.get_deref(b"Mask", d).is_ok_and(|m| m.as_array().is_ok()) || s.content.len() < 12_000 {
        return None;
    }
    let num = |k: &[u8]| x.get_deref(k, d).and_then(|v| v.as_i64()).ok();
    let (w, h) = (num(b"Width")? as u32, num(b"Height")? as u32);
    if w == 0 || h == 0 || w as u64 * h as u64 > 120_000_000 {
        return None;
    }
    let parts = match x.get_deref(b"ColorSpace", d).ok()? {
        Object::Name(n) if n == b"DeviceRGB" => 3,
        Object::Name(n) if n == b"DeviceGray" => 1,
        Object::Array(a) => match a.first()?.as_name().ok()? {
            b"ICCBased" => d.dereference(a.get(1)?).ok()?.1.as_stream().ok()?.dict.get_deref(b"N", d).ok()?.as_i64().ok()?,
            b"CalRGB" => 3,
            b"CalGray" => 1,
            _ => return None,
        },
        _ => return None,
    };
    if parts != 1 && parts != 3 {
        return None;
    }
    let filters = s.filters().unwrap_or_default();
    if filters == [b"DCTDecode"] {
        let img = image::load_from_memory_with_format(&s.content, image::ImageFormat::Jpeg).ok()?;
        return (img.color().channel_count() as i64 == parts && (img.width(), img.height()) == (w, h)).then_some(img);
    }
    if !(filters.is_empty() || filters == [b"FlateDecode"]) || num(b"BitsPerComponent")? != 8 {
        return None;
    }
    let mut raw = if filters.is_empty() { s.content.clone() } else { s.decompressed_content().ok()? };
    let need = w as usize * h as usize * parts as usize;
    if raw.len() < need {
        return None;
    }
    raw.truncate(need);
    if parts == 3 { image::RgbImage::from_raw(w, h, raw).map(Into::into) } else { image::GrayImage::from_raw(w, h, raw).map(Into::into) }
}

// ------------------------------------------------------------------ pages as pictures

/// One page drawn by Windows' own PDF reader, about 200 dots an inch.
pub fn draw(p: &Path, page: usize) -> Result<image::DynamicImage, String> {
    let go = || -> windows::core::Result<Vec<u8>> {
        use windows::core::HSTRING;
        use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
        use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let file = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(p.as_os_str()))?.join()?;
        let doc = PdfDocument::LoadFromFileAsync(&file)?.join()?;
        let page = doc.GetPage(page as u32)?;
        let size = page.Size()?;
        let k = (200.0 / 96.0f32).min(8000.0 / size.Width.max(size.Height).max(1.0));
        let o = PdfPageRenderOptions::new()?;
        o.SetDestinationWidth((size.Width * k).max(1.0) as u32)?;
        o.SetDestinationHeight((size.Height * k).max(1.0) as u32)?;
        let st = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&st, &o)?.join()?;
        let n = st.Size()? as u32;
        let r = DataReader::CreateDataReader(&st.GetInputStreamAt(0)?)?;
        r.LoadAsync(n)?.join()?;
        let mut b = vec![0u8; n as usize];
        r.ReadBytes(&mut b)?;
        Ok(b)
    };
    let b = go().map_err(|e| format!("Windows couldn't draw page {}: {}", page + 1, e.message()))?;
    image::load_from_memory(&b).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PDF whose pages say `words`, page 1 linking to the last page, each with a form box of its own.
    fn made(words: &[&str]) -> Document {
        let mut d = Document::with_version("1.5");
        let tree = d.new_object_id();
        let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        // (the size and fonts sit on the group, not on the pages, as many PDFs do)
        let ids: Vec<ObjectId> = words.iter().map(|_| d.new_object_id()).collect();
        let mut boxes = vec![];
        for (i, w) in words.iter().enumerate() {
            let c = d.add_object(Stream::new(dictionary! {}, format!("BT /F1 24 Tf 40 100 Td ({w}) Tj ET").into_bytes()));
            let b = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal(format!("box{i}")), "V" => Object::string_literal(format!("answer-{w}")), "Rect" => vec![10.into(), 10.into(), 90.into(), 30.into()], "P" => ids[i] });
            boxes.push(b);
            let link = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()], "Dest" => Object::string_literal("end") });
            d.objects.insert(ids[i], dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => c, "Annots" => vec![b.into(), link.into()] }.into());
        }
        d.objects.insert(tree, dictionary! { "Type" => "Pages", "Count" => words.len() as i64, "Kids" => ids.iter().map(|i| (*i).into()).collect::<Vec<Object>>(), "MediaBox" => vec![0.into(), 0.into(), 300.into(), 200.into()], "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } } }.into());
        let end = vec![(*ids.last().unwrap()).into(), Object::Name(b"Fit".to_vec())];
        let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree,
            "Names" => dictionary! { "Dests" => dictionary! { "Names" => vec![Object::string_literal("end"), end.into()] } },
            "AcroForm" => dictionary! { "Fields" => boxes.into_iter().map(Object::Reference).collect::<Vec<_>>() } });
        d.trailer.set("Root", cat);
        d
    }
    fn text(d: &Document) -> String {
        d.get_pages().into_values().map(|p| String::from_utf8_lossy(&d.get_page_content(p)).split(['(', ')']).nth(1).unwrap_or("").to_string()).collect::<Vec<_>>().join(" ")
    }
    fn again(d: Document) -> Document {
        let p = crate::convert::temp(".pdf");
        save(d, &p).unwrap();
        let r = open(&p).unwrap();
        assert!(draw(&p, 0).unwrap().width() > 100, "Windows can draw it");
        let _ = std::fs::remove_file(&p);
        r
    }

    #[test]
    fn joins_and_picks_in_order() {
        let d = again(build(vec![(made(&["one", "two", "three"]), vec![0, 1, 2]), (made(&["four", "five"]), vec![1, 0])]).unwrap());
        assert_eq!(text(&d), "one two three five four");
        for p in d.get_pages().into_values() {
            let x = d.get_dictionary(p).unwrap();
            assert!(x.has(b"MediaBox") && x.has(b"Resources"), "what it had from its group");
        }
        let f = d.catalog().unwrap().get_deref(b"AcroForm", &d).unwrap().as_dict().unwrap().get(b"Fields").unwrap().as_array().unwrap().len();
        assert_eq!(f, 5);
        // a link by name still knows its page
        let a = marks(&d, d.get_pages()[&1])[1];
        let to = d.get_dictionary(a).unwrap().get(b"Dest").unwrap().as_array().unwrap()[0].as_reference().unwrap();
        assert_eq!(to, d.get_pages()[&3]);
    }

    #[test]
    fn pages_left_out_are_really_gone() {
        let d = again(build(vec![(made(&["public", "SECRET", "salary"]), vec![0])]).unwrap());
        assert_eq!(text(&d), "public");
        let mut d = d;
        d.decompress();
        let mut all = Vec::new();
        d.save_to(&mut all).unwrap();
        let all = String::from_utf8_lossy(&all);
        for w in ["SECRET", "salary"] {
            assert!(!all.contains(w), "{w} is still in the file");
        }
        assert!(all.contains("answer-public"));
    }

    #[test]
    fn turned_pages_and_broken_files() {
        let mut d = made(&["a", "b"]);
        turn(&mut d, 270);
        turn(&mut d, 180);
        let d = again(d);
        assert_eq!(d.get_dictionary(d.get_pages()[&2]).unwrap().get(b"Rotate").unwrap().as_i64().unwrap(), 90);
        let p = crate::convert::temp(".pdf");
        for b in [&b""[..], b"%PDF-1.4 oops", b"hello"] {
            std::fs::write(&p, b).unwrap();
            assert!(open(&p).is_err());
        }
        let _ = std::fs::remove_file(&p);
    }
}
