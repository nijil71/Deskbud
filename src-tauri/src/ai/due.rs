//! "This bill is due on 14 January. Remind you?" The date that matters in a bill, contract, ticket or
//! warranty: found when it lands in Downloads, or when you ask ("when is this due?").
//!
//! No model: a date only counts when it stands where its label says it does, right after "Due date" or
//! under it. A date he isn't sure of is worse than none, so the rest (invoice dates, birthdays, dates in
//! running text) are left alone. The file is read on this PC and nothing of it is kept but the reminder.
use super::tasks::Did;
use super::{buddycmd, filejobs, goals, index, toolbox};
use crate::{filedo, ocr, pdf, sheet};
use std::path::{Path, PathBuf};

type Day = (i32, u32, u32);
/// a word and where it is: left, top, right, bottom
type Word = (String, [f32; 4]);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind { Pay, Deadline, Renews, Travel, Ends }

/// Ways to say it, without accents (Windows' reader drops them when it doesn't have the language).
/// The kinds in the order that matters when a page has several.
const LABELS: &[(Kind, &[&str])] = &[
    (Kind::Pay, &[
        "due date", "date due", "payment due", "payment due date", "payment due by", "due by", "due on", "is due", "pay by", "payable by", "please pay by", "amount due by", "pay before", "payment deadline",
        "fallig am", "fallig bis", "zahlbar bis", "falligkeitsdatum", "falligkeit", "zu zahlen bis", "zahlungsziel",
        "date d'echeance", "echeance", "a payer avant le", "a regler avant le", "date limite de paiement",
        "fecha de vencimiento", "vencimiento", "vence el", "fecha limite de pago", "pagar antes del",
        "data di scadenza", "scadenza", "scadenza pagamento", "da pagare entro il", "data de vencimento", "vencimento", "pagar ate",
        "vervaldatum", "uiterste betaaldatum", "te betalen voor", "termin platnosci", "platne do", "देय तिथि", "भुगतान की अंतिम तिथि",
    ]),
    (Kind::Deadline, &[
        "deadline", "closing date", "last date", "apply by", "submit by", "return by", "respond by", "reply by", "rsvp by", "submission date", "submission deadline", "application deadline",
        "abgabe bis", "einzureichen bis", "frist bis", "bewerbungsfrist", "date limite", "avant le", "fecha limite", "plazo hasta el", "entro il", "data limite", "prazo", "uiterlijk", "inleveren voor", "termin skladania", "अंतिम तिथि",
    ]),
    (Kind::Renews, &["renewal date", "renews on", "auto-renews on", "renews automatically on", "will renew on", "next renewal", "next billing date", "verlangert sich am", "date de renouvellement", "fecha de renovacion", "data di rinnovo", "data de renovacao", "verlengingsdatum", "data odnowienia"]),
    (Kind::Travel, &["departure date", "departure", "departs", "travel date", "date of journey", "journey date", "check-in", "check-in date", "abflug", "abreise", "anreise", "depart le", "date de depart", "fecha de salida", "data di partenza", "data de partida", "vertrekdatum", "data wylotu", "data wyjazdu", "यात्रा की तिथि"]),
    (Kind::Ends, &[
        "expiry date", "date of expiry", "expiration date", "expires", "expires on", "expiry", "valid until", "valid till", "valid through", "valid thru", "valid upto", "valid up to", "warranty until", "warranty expires", "warranty ends", "end date", "lease ends", "contract ends", "ends on",
        "gultig bis", "lauft ab am", "vertragsende", "garantie bis", "valable jusqu'au", "date d'expiration", "expire le", "valido hasta", "valida hasta", "fecha de caducidad", "valido fino al", "valida fino al", "valido ate", "validade", "geldig tot", "wazny do", "wazne do", "data waznosci", "वैधता",
    ]),
];
/// What may stand between the label and its date.
const FILL: &[&str] = &[
    "", "on", "by", "before", "the", "is", "of", "at", "no", "later", "than", "date", "am", "den", "der", "bis", "le", "du", "el", "del", "il", "de", "op", "dnia", "to",
    "mon", "tue", "wed", "thu", "fri", "sat", "sun", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
];
/// Nothing left to pay.
const PAID: &[&str] = &["paid in full", "payment received", "date paid", "amount paid in full", "bereits bezahlt", "deja paye", "ya pagado"];

const MONTHS: [&[&str]; 12] = [
    &["january", "januar", "janvier", "enero", "gennaio", "janeiro", "januari", "stycznia", "जनवरी"],
    &["february", "februar", "fevrier", "febrero", "febbraio", "fevereiro", "februari", "lutego", "फरवरी"],
    &["march", "marz", "maerz", "mars", "marzo", "marco", "maart", "mrt", "marca", "मार्च"],
    &["april", "avril", "abril", "aprile", "kwietnia", "अप्रैल"],
    &["may", "mai", "mayo", "maggio", "maio", "mei", "maja", "मई"],
    &["june", "juni", "juin", "junio", "giugno", "junho", "czerwca", "जून"],
    &["july", "juli", "juillet", "julio", "luglio", "julho", "lipca", "जुलाई"],
    &["august", "aout", "agosto", "augustus", "sierpnia", "अगस्त"],
    &["september", "sept", "septembre", "septiembre", "settembre", "setembro", "wrzesnia", "सितंबर"],
    &["october", "oktober", "octobre", "octubre", "ottobre", "outubro", "pazdziernika", "अक्टूबर"],
    &["november", "novembre", "noviembre", "novembro", "listopada", "नवंबर"],
    &["december", "dezember", "decembre", "diciembre", "dicembre", "dezembro", "grudnia", "दिसंबर"],
];

fn fold(t: &str) -> String {
    t.to_lowercase().chars().map(|c| match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'ą' => 'a', 'ç' | 'ć' => 'c', 'è' | 'é' | 'ê' | 'ë' | 'ę' => 'e', 'ì' | 'í' | 'î' | 'ï' => 'i', 'ł' => 'l', 'ñ' | 'ń' => 'n',
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o', 'ś' => 's', 'ù' | 'ú' | 'û' | 'ü' => 'u', 'ź' | 'ż' => 'z', '’' | '‘' => '\'', '–' | '—' => '-', c => c,
    }).collect::<String>().trim_matches(|c: char| c.is_ascii_punctuation()).to_string()
}
fn month(w: &str) -> Option<u32> {
    if w.chars().count() < 3 || w.starts_with(|c: char| c.is_ascii_digit()) { return None }
    let whole = MONTHS.iter().position(|m| m.contains(&w));
    let mut l = (0..12).filter(|i| MONTHS[*i].iter().any(|m| m.starts_with(w)));
    // ("jui" is two months in French)
    whole.or_else(|| l.next().filter(|_| l.next().is_none())).map(|i| i as u32 + 1)
}
fn real((y, m, d): Day) -> bool {
    (2000..2100).contains(&y) && (1..=12).contains(&m) && d >= 1 && goals::date_of(goals::day_number(y as i64, m as i64, d as i64)) == (y as i64, m as i64, d as i64)
}
/// A date in full, year included. The second: how it reads the other way round, when both can be.
fn date(t: &str, day_first: bool) -> Option<(Day, Option<Day>)> {
    let t = fold(t);
    let p: Vec<&str> = t.split(|c: char| c.is_whitespace() || "/.-,".contains(c)).filter(|x| !["", "de", "of", "del"].contains(x)).collect();
    let [a, b, c] = p[..] else { return None };
    let num = |x: &str| ["st", "nd", "rd", "th", "er", "º"].iter().find_map(|e| x.strip_suffix(e)).unwrap_or(x).parse::<u32>().ok().filter(|_| x.len() <= 4);
    let year = |x: &str| num(x).filter(|_| x.len() == 2 || x.len() == 4).map(|y| if y < 100 { 2000 + y as i32 } else { y as i32 });
    let ok = |d: Day| real(d).then_some((d, None));
    if let Some(m) = month(b) { return ok((year(c)?, m, num(a)?)).or_else(|| ok((year(a)?, m, num(c)?))) }
    if let Some(m) = month(a) { return ok((year(c)?, m, num(b)?)) }
    if t.matches(['/', '.', '-']).count() < 2 { return None }
    let (x, y, z) = (num(a)?, num(b)?, num(c)?);
    if a.len() == 4 { return ok((x as i32, y, z)) }
    let _ = z;
    let year = year(c)?;
    let (dm, md) = ((year, y, x), (year, x, y));
    match (real(dm), real(md)) {
        (true, true) if dm == md => Some((dm, None)),
        (true, true) => Some(if day_first { (dm, Some(md)) } else { (md, Some(dm)) }),
        (true, _) => Some((dm, None)),
        (_, true) => Some((md, None)),
        _ => None,
    }
}

fn same_line(a: &Word, b: &Word) -> bool {
    let h = (a.1[3] - a.1[1]).max(b.1[3] - b.1[1]);
    ((a.1[1] + a.1[3]) - (b.1[1] + b.1[3])).abs() < h * 1.1
}
/// The date that starts at this word.
fn date_at(l: &[&Word], day_first: bool) -> Option<(Day, Option<Day>, usize)> {
    (1..=l.len().min(6)).find_map(|n| {
        // (one date, not two columns of numbers)
        if n > 1 && l[n - 1].1[0] - l[n - 2].1[2] > (l[0].1[3] - l[0].1[1]) * 2.0 { return None }
        date(&l[..n].iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" "), day_first).map(|(d, o)| (d, o, n))
    })
}

#[derive(Debug, Clone, PartialEq)]
struct Found { kind: Kind, day: Day, other: Option<Day> }

fn pick(words: &[Word], today: Day, day_first: bool) -> Option<Found> {
    // the lines, each from left to right
    let mut lines: Vec<Vec<&Word>> = Vec::new();
    for w in words.iter().filter(|w| !w.0.trim().is_empty()) {
        match lines.iter_mut().find(|l| same_line(l[0], w)) { Some(l) => l.push(w), None => lines.push(vec![w]) }
    }
    for l in &mut lines { l.sort_by(|a, b| a.1[0].total_cmp(&b.1[0])) }
    let folded: Vec<Vec<String>> = lines.iter().map(|l| l.iter().map(|w| fold(&w.0)).collect()).collect();
    // how this page writes its dates: one with a 13 or more in it tells
    let order = lines.iter().flat_map(|l| (0..l.len()).map(move |i| &l[i..])).find_map(|l| {
        let t = fold(&l[0].0);
        let p: Vec<u32> = t.split(['/', '.', '-']).filter_map(|x| x.parse().ok()).collect();
        match p[..] { [a, b, _] if a > 12 && a < 32 && b < 13 => Some(true), [a, b, _] if a < 13 && b > 12 && b < 32 => Some(false), _ => None }
    });
    let (sure, day_first) = (order.is_some(), order.unwrap_or(day_first));
    let found = |d: Day, o: Option<Day>, kind| Found { kind, day: d, other: o.filter(|_| !sure) };
    let number = |d: Day| goals::day_number(d.0 as i64, d.1 as i64, d.2 as i64);
    let soon = |d: Day| (0..=3660).contains(&(number(d) - number(today)));
    let says = |p: &str| folded.iter().any(|l| format!(" {} ", l.join(" ")).contains(&format!(" {p} ")));
    // every date on the page: line, word, how many words
    let all: Vec<(usize, usize, usize, Day, Option<Day>)> = lines.iter().enumerate().flat_map(|(li, l)| (0..l.len()).filter_map(move |k| date_at(&l[k..], day_first).map(|(d, o, n)| (li, k, n, d, o)))).collect();
    if all.is_empty() { return None }
    let at = |li: usize, k: usize| all.binary_search_by(|x| (x.0, x.1).cmp(&(li, k))).ok().map(|i| &all[i]);
    // ("paid on 20 December", not "2% off if paid on time")
    let paid = PAID.iter().any(|p| says(p)) || all.iter().any(|x| x.1 >= 2 && folded[x.0][x.1 - 2] == "paid" && folded[x.0][x.1 - 1] == "on");
    for (kind, ways) in LABELS {
        let ways: Vec<Vec<String>> = ways.iter().map(|w| w.split(' ').map(fold).collect()).collect();
        if *kind == Kind::Pay && paid { continue }
        for (li, l) in lines.iter().enumerate() {
            for i in 0..l.len() {
                // the longest way to say it that starts here
                let Some(n) = ways.iter().filter(|w| folded[li][i..].starts_with(w)).map(|w| w.len()).max() else { continue };
                let label = [l[i].1[0], l[i].1[1], l[i + n - 1].1[2], l[i + n - 1].1[3]];
                let h = (label[3] - label[1]).max(1.0);
                // after it
                let mut j = i + n;
                while j < l.len() && j < i + n + 5 {
                    if let Some(&(.., d, o)) = at(li, j) {
                        if soon(d) { return Some(found(d, o, *kind)) }
                        break;
                    }
                    if !FILL.contains(&folded[li][j].as_str()) { break }
                    j += 1;
                }
                if at(li, j).is_some() { continue }
                // or under it, in its own column
                let mut under: Vec<(f32, f32, Day, Option<Day>)> = all.iter().filter_map(|&(mi, k, n, d, o)| {
                    let m = &lines[mi];
                    let (a, b, top) = (m[k].1[0], m[k + n - 1].1[2], m[k].1[1]);
                    let over = b.min(label[2]) - a.max(label[0]);
                    (top >= label[3] - h * 0.3 && top - label[3] < h * 3.0 && over > 0.0).then_some((top, -over, d, o))
                }).collect();
                under.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
                // (the nearest line: something further down belongs to something else)
                let near = under.first().map(|x| x.0).unwrap_or(0.0);
                if let Some(x) = under.iter().filter(|x| x.0 - near < h * 0.6).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|x| soon(x.2)) { return Some(found(x.2, x.3, *kind)) }
            }
        }
    }
    None
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
const PICS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];
/// The words of a document, a page at a time (the first three: the date that matters is up front).
fn look(p: &Path) -> Option<Found> {
    let (today, first) = (sheet::today(), sheet::local_day_first());
    match ext(p).as_str() {
        "pdf" => (0..3).find_map(|n| {
            let tmp = std::env::temp_dir().join(format!("deskbud-due-{}-{n}-{}.png", std::process::id(), buddycmd::unix()));
            let w = pdf::draw(p, n).and_then(|i| i.save(&tmp).map_err(|e| e.to_string())).and_then(|_| ocr::words(&tmp));
            let _ = std::fs::remove_file(&tmp);
            pick(&w.ok()?, today, first)
        }),
        "docx" => {
            // no places in here: one long line
            let w: Vec<Word> = index::doc_text(p).split_whitespace().enumerate().map(|(i, w)| (w.to_string(), [i as f32 * 10.0, 0.0, i as f32 * 10.0 + 9.0, 10.0])).collect();
            pick(&w, today, first)
        }
        e if PICS.contains(&e) => pick(&ocr::words(p).ok()?, today, first),
        _ => None,
    }
}

/// "14 January", with the year when it isn't this one
fn in_words(d: Day, this_year: i32) -> String {
    const M: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let year = if d.0 == this_year { String::new() } else { format!(" {}", d.0) };
    format!("{} {}{year}", d.2, M[d.1 as usize - 1])
}
#[derive(serde::Serialize, Debug, Clone)]
pub struct Offer {
    /// "“invoice.pdf” is due on 14 January, in 20 days."
    pub line: String,
    /// what the reminder says
    pub what: String,
    /// (the button, when: seconds since 1970)
    pub times: Vec<(String, u64)>,
}
fn offer(p: &Path, f: &Found, today: Day) -> Offer {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let name = if name.chars().count() > 40 { format!("{}…", name.chars().take(38).collect::<String>()) } else { name };
    let number = |d: Day| goals::day_number(d.0 as i64, d.1 as i64, d.2 as i64);
    let left = number(f.day) - number(today);
    let day = in_words(f.day, today.0);
    let far = match left { 0 => ", today".into(), 1 => ", tomorrow".into(), n if n < 60 => format!(", in {n} days"), _ => String::new() };
    let (is, what, before): (&str, String, &[(i64, &str)]) = match f.kind {
        Kind::Pay => ("is due on", format!("pay “{name}”, due {day}"), &[(2, "Two days before"), (1, "The day before"), (0, "That morning")]),
        Kind::Deadline => ("has a deadline on", format!("finish “{name}”, the deadline is {day}"), &[(7, "A week before"), (2, "Two days before"), (1, "The day before")]),
        Kind::Renews => ("renews on", format!("about “{name}”, it renews on {day}"), &[(30, "A month before"), (7, "A week before"), (1, "The day before")]),
        Kind::Travel => ("is for", format!("about “{name}”, it's for {day}"), &[(7, "A week before"), (1, "The day before"), (0, "That morning")]),
        Kind::Ends => ("runs out on", format!("about “{name}”, it runs out on {day}"), &[(30, "A month before"), (7, "A week before"), (1, "The day before")]),
    };
    let now = buddycmd::unix();
    let times = before.iter().filter(|b| b.0 <= left).map(|b| (b.1.to_string(), buddycmd::due_at(&buddycmd::Due::On { day: Some(left - b.0), hour: 9, minute: 0 }))).filter(|t| t.1 > now + 60).collect();
    let other = f.other.map(|o| format!(" (Or {}, if it's written the other way round.)", in_words(o, today.0))).unwrap_or_default();
    Offer { line: format!("“{name}” {is} {day}{far}.{other}"), what, times }
}
/// A new download: worth a reminder? None: no date he's sure of, or too late to remind you.
pub fn fresh(path: &str) -> Option<Offer> {
    let p = Path::new(path);
    if !["pdf", "docx"].contains(&ext(p).as_str()) || std::fs::metadata(p).ok()?.len() > 20 << 20 { return None }
    Some(offer(p, &look(p)?, sheet::today())).filter(|o| !o.times.is_empty())
}
pub fn remind(what: &str, at: u64) {
    buddycmd::add(at, what);
}

/// "when is this due?", "remind me when invoice.pdf is due": the file's words, empty for the one at hand.
fn asked(text: &str) -> Option<String> {
    let t = fold(text.trim().trim_end_matches(['?', '.', '!']));
    let t = ["please ", "can you ", "could you ", "hey buddy "].iter().fold(t.as_str(), |t, p| t.strip_prefix(p).unwrap_or(t));
    let rest = ["remind me before ", "remind me when ", "when is ", "when's ", "when does ", "when do i have to pay "].iter().find_map(|p| t.strip_prefix(p))?;
    let what = [" is due", " due", " expires", " expire", " renews", " renew", " runs out", " run out"].iter().find_map(|e| rest.strip_suffix(e)).or_else(|| t.starts_with("when do i have to pay").then_some(rest))?.trim();
    if ["this", "it", "that", "this file", "this bill", "this invoice", "this contract", "this ticket"].contains(&what) { return Some(String::new()) }
    Some(what.to_string())
}
#[cfg(test)]
pub fn asks(text: &str) -> bool {
    asked(text).is_some()
}
/// None: not about a file ("when is the rent due?").
pub fn hear(text: &str, phone: bool) -> Option<Did> {
    let what = asked(text)?;
    let good = |p: &PathBuf| matches!(ext(p).as_str(), "pdf" | "docx") || PICS.contains(&ext(p).as_str());
    let p = if what.is_empty() {
        let h = filedo::held();
        let l = if phone { vec![] } else if h.is_empty() { crate::picked::selected(super::screen::front().map(|f| f.hwnd)).unwrap_or_default() } else { h.into_iter().map(PathBuf::from).collect() };
        l.into_iter().find(good).or_else(|| filejobs::last().filter(good))?
    } else {
        match toolbox::files(&toolbox::named(&what)?) { Ok(v) => v.into_iter().find(good)?, Err(e) => return Some(Did::Cant(e)) }
    };
    Some(ask(&p))
}
/// The same for a file dropped on him.
pub fn dropped(paths: &[String], text: &str) -> bool {
    let [p] = paths else { return false };
    if !asked(text).is_some_and(|w| w.is_empty()) { return false }
    let p = PathBuf::from(p);
    std::thread::spawn(move || super::voice::shown(ask(&p)));
    true
}
fn ask(p: &Path) -> Did {
    let Some(f) = look(p) else {
        return Did::Cant(format!("I couldn't find a due date still to come in “{}”.", p.file_name().unwrap_or_default().to_string_lossy()));
    };
    let o = offer(p, &f, sheet::today());
    if o.times.is_empty() { return Did::Done(o.line) }
    let mut v: Vec<(String, super::tasks::Act)> = Vec::new();
    for (name, at) in o.times {
        let (what, say) = (o.what.clone(), format!("OK, I'll remind you at 9: {}.", name.to_lowercase()));
        v.push((name, Box::new(move || { remind(&what, at); Did::Done(say) })));
    }
    v.push(("No thanks".into(), Box::new(|| Did::Done("OK, no reminder.".into()))));
    Did::Choose(format!("{} Shall I remind you?", o.line), v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page from text: two or more spaces are a gap between columns, like on a bill.
    fn page(t: &str) -> Vec<Word> {
        t.lines().enumerate().flat_map(|(y, l)| {
            let c: Vec<char> = l.chars().collect();
            let (mut v, mut i) = (vec![], 0);
            while i < c.len() {
                if c[i] == ' ' { i += 1; continue }
                let a = i;
                while i < c.len() && c[i] != ' ' { i += 1 }
                v.push((c[a..i].iter().collect::<String>(), [a as f32 * 8.0, y as f32 * 20.0, i as f32 * 8.0, y as f32 * 20.0 + 14.0]));
            }
            v
        }).collect()
    }
    const NOW: Day = (2026, 12, 25);
    fn got(t: &str) -> Option<(Kind, Day)> { pick(&page(t), NOW, true).map(|f| (f.kind, f.day)) }

    #[test]
    fn dates_as_people_write_them() {
        for (t, d) in [("14 January 2027", (2027, 1, 14)), ("January 14, 2027", (2027, 1, 14)), ("14th Jan 2027", (2027, 1, 14)), ("14-Jan-27", (2027, 1, 14)), ("2027-01-14", (2027, 1, 14)), ("14.01.2027", (2027, 1, 14)), ("01/14/2027", (2027, 1, 14)), ("14. März 2027", (2027, 3, 14)), ("14 de enero de 2027", (2027, 1, 14)), ("14 août 2027", (2027, 8, 14)), ("14 stycznia 2027", (2027, 1, 14)), ("14 जनवरी 2027", (2027, 1, 14))] {
            assert_eq!(date(t, true).map(|x| x.0), Some(d), "{t}");
        }
        assert_eq!(date("02/01/2027", true), Some(((2027, 1, 2), Some((2027, 2, 1)))));
        assert_eq!(date("02/01/2027", false), Some(((2027, 2, 1), Some((2027, 1, 2)))));
        for t in ["31/02/2027", "14 January", "12 10 2027", "1.2.3", "555-01-2345", "14 jui 2027", "", "०", "99/99/9999"] { assert_eq!(date(t, true), None, "{t}") }
    }

    #[test]
    fn the_date_that_matters() {
        let jan = (2027, 1, 14);
        for (t, want) in [
            ("Invoice date: 20/12/2026\nDue date: 14/01/2027", Some((Kind::Pay, jan))),
            // columns: the one under its own heading
            ("Invoice date    Due date       Total\n20/12/2026      14/01/2027     84.20", Some((Kind::Pay, jan))),
            ("Due date        Invoice date\n14/01/2027      20/12/2026", Some((Kind::Pay, jan))),
            ("Please note that payment is due by Thursday, 14 January 2027.", Some((Kind::Pay, jan))),
            ("Rechnungsdatum 20.12.2026\nZahlbar bis: 14.01.2027", Some((Kind::Pay, jan))),
            ("Date d’échéance : 14 janvier 2027", Some((Kind::Pay, jan))),
            ("Fecha de vencimiento 14 de enero de 2027", Some((Kind::Pay, jan))),
            ("Your plan renews on January 14, 2027", Some((Kind::Renews, jan))),
            ("Valid from 14/01/2026  valid until 14/01/2027", Some((Kind::Ends, jan))),
            ("Departure  14 Jan 2027  09:40", Some((Kind::Travel, jan))),
            // paying comes before what else is on it
            ("Card expires 20/02/2028\nPayment due date 14/01/2027", Some((Kind::Pay, jan))),
            // not one to be reminded of
            ("Invoice date 20/12/2026\nDate of birth 14/01/1990", None),
            ("Due date: on receipt\nInvoice date: 14/01/2027", None),
            ("Due date: 14/01/2025", None),
            ("Paid on 20/12/2026\nDue date 14/01/2027", None),
            ("2% off if paid on time\nDue date 14/01/2027", Some((Kind::Pay, jan))),
            ("The work was due to staff illness on 14/01/2027", None),
            ("Due date\n\n\n\n\n\n14/01/2027", None),
            ("", None),
        ] { assert_eq!(got(t), want, "{t}") }
        // which way round: another date on the page tells
        assert_eq!(pick(&page("Invoice date 12/20/2026\nDue date 02/01/2027"), NOW, true), Some(Found { kind: Kind::Pay, day: (2027, 2, 1), other: None }));
        assert!(pick(&page("Due date 02/01/2027"), NOW, true).unwrap().other.is_some());
        // odd input
        for t in ["Due date", "Due date:", "due due due date date", "💸 14/01/2027", "Due date \u{202e}7202/10/41"] { got(t); }
        got(&"due date 1/1/ ".repeat(3000));
    }

    #[test]
    fn when_to_remind() {
        let t = sheet::today();
        let day = |n: i64| { let (y, m, d) = goals::date_of(goals::day_number(t.0 as i64, t.1 as i64, t.2 as i64) + n); (y as i32, m as u32, d as u32) };
        let o = |kind, n| offer(Path::new("bill.pdf"), &Found { kind, day: day(n), other: None }, t);
        let names = |x: Offer| x.times.into_iter().map(|t| t.0).collect::<Vec<_>>();
        assert_eq!(names(o(Kind::Pay, 20)), ["Two days before", "The day before", "That morning"]);
        assert_eq!(names(o(Kind::Ends, 20)), ["A week before", "The day before"]);
        let x = o(Kind::Pay, 20);
        assert!(x.line.starts_with("“bill.pdf” is due on") && x.line.ends_with("in 20 days."), "{}", x.line);
        assert!(x.times[0].1 < x.times[1].1 && x.times[0].1 > buddycmd::unix() + 17 * 86_400);
        // (nothing in the past, whatever the time is now)
        assert!(o(Kind::Pay, 0).times.iter().all(|t| t.1 > buddycmd::unix()));
    }

    #[test]
    fn asking_for_it() {
        for t in ["when is this due?", "When's it due", "remind me when this is due", "please remind me before this expires", "when does this renew?"] { assert_eq!(asked(t).as_deref(), Some(""), "{t}") }
        assert_eq!(asked("when is invoice.pdf due?").as_deref(), Some("invoice.pdf"));
        for t in ["remind me to call mum", "when is the meeting", "remind me when chrome closes", "", "due"] { assert_eq!(asked(t), None, "{t}") }
        // no file in it: someone else's question
        assert!(hear("when is the rent due?", false).is_none());
    }

    /// A real page, drawn and read by Windows.
    #[test]
    fn on_a_real_page() {
        use lopdf::{dictionary, Document, Object, Stream};
        let mut d = Document::with_version("1.5");
        let pages = d.new_object_id();
        let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let y = sheet::today().0 + 1;
        let text = format!("BT /F 12 Tf 60 700 Td (Invoice date) Tj 150 0 Td (Due date) Tj 150 0 Td (Total) Tj ET BT /F 12 Tf 60 680 Td (20 December 2020) Tj 150 0 Td (14 January {y}) Tj 150 0 Td (84.20) Tj ET");
        let c = d.add_object(Stream::new(dictionary! {}, text.into_bytes()));
        let page = d.add_object(dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => c, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()], "Resources" => dictionary! { "Font" => dictionary! { "F" => font } } });
        d.objects.insert(pages, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
        let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        d.trailer.set("Root", cat);
        let p = std::env::temp_dir().join(format!("deskbud-due-test-{}.pdf", std::process::id()));
        d.save(&p).unwrap();
        let o = fresh(&p.to_string_lossy());
        let _ = std::fs::remove_file(&p);
        assert!(o.as_ref().is_some_and(|o| o.line.contains(&format!("is due on 14 January {y}"))), "{o:?}");
        assert!(fresh("C:/nowhere/x.pdf").is_none());
    }
}
