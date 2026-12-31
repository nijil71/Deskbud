//! "Fill this in": a PDF form, with the details you saved (Settings → My day → My details), or once for every
//! row of a spreadsheet. form.rs finds the boxes and puts the answers in.
//!
//! No model: a box is only filled in when its label is one of the ways to say what it asks for, word for
//! word, so your name never lands in "Emergency contact name". He shows every answer before he writes a
//! copy; the form itself stays empty.
use super::tasks::{yes_or_no, Did};
use super::{filejobs, toolbox};
use crate::form::{self, Field, Kind};
use crate::{filedo, pdf, sheet};
use std::path::{Path, PathBuf};

// ------------------------------------------------------------------ your details

/// Kept with keys.rs: encrypted for your Windows account, on this PC only.
const KEPT: &str = "mydetails";
/// (what it is, yours), in your order. You can add lines of your own.
pub fn details() -> Vec<(String, String)> {
    super::keys::get(KEPT).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
pub fn keep(l: Vec<(String, String)>) -> Result<(), String> {
    let l: Vec<(String, String)> = l.into_iter().map(|(a, b)| (cut(&a, 60), cut(&b, 400))).filter(|x| !x.0.is_empty() && !x.1.is_empty()).take(60).collect();
    super::keys::set(KEPT, &if l.is_empty() { String::new() } else { serde_json::to_string(&l).map_err(|e| e.to_string())? })
}
fn cut(t: &str, n: usize) -> String {
    t.trim().chars().take(n).collect()
}

// ------------------------------------------------------------------ what a box asks for

/// Everything a label can say for the same thing. The first is what it's called in My details.
const ASKS: &[(&str, &[&str])] = &[
    ("Full name", &["name", "full name", "your name", "name in full", "complete name", "applicant", "name of applicant", "applicant name", "applicants name", "employee name", "customer name", "client name", "participant name", "student name", "patient name", "print name", "printed name", "name and surname", "first and last name", "name first last", "name surname", "vor und nachname", "vorname und nachname", "vor und zuname", "vollstandiger name", "nom complet", "nom et prenom", "nom prenom", "nombre completo", "nombre y apellidos", "nombre y apellido", "nome completo", "nome e cognome", "nome e sobrenome", "volledige naam", "naam", "imie i nazwisko", "पूरा नाम", "नाम"]),
    ("First name", &["first name", "given name", "given names", "first names", "forename", "forenames", "fname", "first", "vorname", "vornamen", "prenom", "prenoms", "nombre", "nombres", "voornaam", "imie"]),
    ("Middle name", &["middle name", "middle names", "middle initial", "mi", "zweiter vorname", "segundo nombre"]),
    ("Last name", &["last name", "surname", "family name", "lname", "last", "nachname", "familienname", "nom de famille", "apellido", "apellidos", "cognome", "sobrenome", "apelido", "achternaam", "nazwisko"]),
    ("Email", &["email", "e mail", "email address", "e mail address", "mail", "email id", "e mail id", "contact email", "e mail adresse", "email adresse", "mailadresse", "adresse e mail", "adresse email", "adresse mail", "courriel", "correo", "correo electronico", "indirizzo email", "endereco de email", "e mailadres", "emailadres", "ईमेल"]),
    ("Phone", &["phone", "phone number", "phone no", "telephone", "telephone number", "telephone no", "tel", "tel no", "mobile", "mobile number", "mobile no", "mobile phone", "cell", "cell phone", "contact number", "contact no", "daytime phone", "home phone", "phone mobile", "telefon", "telefonnummer", "handy", "handynummer", "mobil", "mobilnummer", "numero de telephone", "telephone portable", "portable", "telefono", "numero de telefono", "movil", "cellulare", "telefone", "telemovel", "celular", "telefoonnummer", "telefoon", "numer telefonu", "मोबाइल नंबर", "फोन नंबर"]),
    ("Address", &["address", "full address", "home address", "postal address", "mailing address", "residential address", "current address", "permanent address", "address for correspondence", "anschrift", "adresse", "wohnanschrift", "adresse complete", "adresse postale", "direccion", "domicilio", "indirizzo", "endereco", "morada", "adres", "पता"]),
    ("Street", &["street", "street address", "address line 1", "address 1", "address line", "street and number", "house number and street", "number and street", "strasse", "strasse und hausnummer", "strasse hausnummer", "strasse nr", "rue", "numero et rue", "calle", "calle y numero", "via", "rua", "straat", "straat en huisnummer", "ulica"]),
    ("Address line 2", &["address line 2", "address 2", "apartment", "apt", "apt suite", "apartment suite", "flat", "unit", "adresszusatz", "complement d adresse"]),
    ("City", &["city", "town", "city town", "town city", "city or town", "ort", "stadt", "wohnort", "ville", "ciudad", "localidad", "poblacion", "citta", "comune", "cidade", "localidade", "plaats", "woonplaats", "miasto", "miejscowosc", "शहर"]),
    ("State", &["state", "province", "state province", "county", "region", "state or province", "bundesland", "provincia", "estado", "provincie", "wojewodztwo", "राज्य"]),
    ("Postcode", &["postcode", "post code", "postal code", "zip", "zip code", "zip postal code", "zipcode", "pin code", "pincode", "plz", "postleitzahl", "code postal", "codigo postal", "cap", "cep", "kod pocztowy", "पिन कोड"]),
    ("Country", &["country", "country of residence", "land", "pays", "pais", "paese", "kraj", "देश"]),
    ("Date of birth", &["date of birth", "dob", "birth date", "birthdate", "birthday", "born", "born on", "geburtsdatum", "geboren am", "date de naissance", "ne le", "nee le", "fecha de nacimiento", "data di nascita", "data de nascimento", "geboortedatum", "data urodzenia", "जन्म तिथि"]),
    ("Nationality", &["nationality", "citizenship", "staatsangehorigkeit", "nationalitat", "nationalite", "nacionalidad", "nazionalita", "cittadinanza", "nacionalidade", "nationaliteit", "obywatelstwo"]),
    ("Company", &["company", "company name", "organisation", "organization", "organisation name", "organization name", "business name", "name of company", "firma", "firmenname", "unternehmen", "entreprise", "societe", "empresa", "azienda", "bedrijf", "bedrijfsnaam"]),
    ("Job title", &["job title", "position", "occupation", "profession", "designation", "role", "beruf", "berufsbezeichnung", "profession exercee", "cargo", "puesto", "ocupacion", "professione", "profissao", "functie", "beroep", "zawod", "stanowisko"]),
    ("Website", &["website", "web site", "web address", "homepage", "url", "site web", "sitio web", "sito web"]),
];
const TODAY: &[&str] = &["date", "todays date", "today", "current date", "date signed", "date of signing", "datum", "heutiges datum", "date du jour", "fecha", "data", "तारीख", "दिनांक"];

/// A label with nothing left but its words: "E-Mail*:" → "e mail", "form1[0].FirstName[0]" → "first name".
fn bare(label: &str) -> String {
    let l = label.trim();
    let l = if l.contains(' ') { l } else { l.rsplit('.').next().unwrap_or(l) };
    let mut out = String::new();
    let mut was = ' ';
    // "(dd/mm/yyyy)", "[0]": how to write it, not what
    let mut deep = 0i32;
    for c in l.chars() {
        match c { '(' | '[' => { deep += 1; out.push(' '); continue } ')' | ']' => { deep -= 1; continue } _ if deep > 0 => continue, _ => {} }
        if matches!(c, '\'' | '’') { continue }
        if c.is_uppercase() && was.is_lowercase() || c.is_ascii_digit() && was.is_alphabetic() { out.push(' ') }
        // (signs over and under letters belong to them, in Hindi, too)
        if c.is_alphanumeric() || ('\u{900}'..='\u{97f}').contains(&c) { out.extend(c.to_lowercase().map(flat)) } else { out.push(' ') }
        was = c;
    }
    let out = out.replace('ß', "ss").replace("strase", "strasse");
    let mut w: Vec<&str> = out.split_whitespace().collect();
    while w.len() > 1 && ["your", "please", "enter", "the", "my", "ihr", "ihre", "votre", "su", "txt", "applicants"].contains(&w[0]) { w.remove(0); }
    while w.len() > 1 && ["required", "optional", "field", "here", "txt", "pflichtfeld"].contains(w.last().unwrap()) { w.pop(); }
    w.join(" ")
}
/// Letters without their marks: "Straße" and "Prénom" are written both ways.
fn flat(c: char) -> char {
    match c { 'à'..='å' | 'ą' => 'a', 'ç' | 'ć' => 'c', 'è'..='ë' | 'ę' => 'e', 'ì'..='ï' => 'i', 'ñ' | 'ń' => 'n', 'ò'..='ö' | 'ó' => 'o', 'ù'..='ü' => 'u', 'ł' => 'l', 'ś' => 's', 'ź' | 'ż' => 'z', c => c }
}
/// Which of ASKS this is, by its name there.
fn means(label: &str) -> Option<&'static str> {
    let b = bare(label);
    if b.is_empty() { return None }
    ASKS.iter().find(|a| bare(a.0) == b || a.1.contains(&b.as_str())).map(|a| a.0)
}
/// The labels of a box, the best first. A name that says nothing doesn't count.
fn labels(f: &Field) -> Vec<&str> {
    [f.tip.as_str(), &f.printed, &f.name].into_iter().filter(|l| form::telling(l)).collect()
}
/// What a box asks for: the best label it has decides, so a tip "Witness name" isn't overruled by "name".
fn asks_for(f: &Field) -> Option<&'static str> {
    labels(f).first().and_then(|l| means(l))
}

/// "1990-04-23", written the way the box wants it, or as Windows writes dates for you.
fn as_date(v: &str, f: &Field) -> String {
    let p: Vec<&str> = v.split('-').collect();
    let [y, m, d] = p[..] else { return v.into() };
    if y.len() != 4 || m.len() != 2 || d.len() != 2 || !v.chars().all(|c| c.is_ascii_digit() || c == '-') { return v.into() }
    let hint = format!("{} {} {}", f.tip, f.printed, f.name).to_lowercase();
    let sep = ["/", ".", "-"].into_iter().find(|s| [format!("d{s}m"), format!("m{s}d"), format!("m{s}y"), format!("t{s}m"), format!("y{s}m"), format!("j{s}m"), format!("d{s}y")].iter().any(|h| hint.contains(h.as_str())));
    let (dd, mm) = (["dd", "tt", "jj/"].iter().find_map(|x| hint.find(x)), hint.find("mm"));
    let yy = ["yyyy", "jjjj", "aaaa"].iter().find_map(|x| hint.find(x));
    match (dd, mm, yy) {
        (Some(_), Some(a), Some(b)) if b < a => format!("{y}{0}{m}{0}{d}", sep.unwrap_or("-")),
        (Some(a), Some(b), _) if b < a => format!("{m}{0}{d}{0}{y}", sep.unwrap_or("/")),
        (Some(_), Some(_), _) => format!("{d}{0}{m}{0}{y}", sep.unwrap_or("/")),
        _ => if sheet::local_day_first() { format!("{d}/{m}/{y}") } else { format!("{m}/{d}/{y}") },
    }
}

/// Which answer goes in which box, from (what it is, the answer).
fn match_up(all: &[Field], from: &[(String, String)], own: bool) -> Vec<(usize, String)> {
    let get = |k: &str| from.iter().find(|x| !x.1.trim().is_empty() && means(&x.0) == Some(k)).map(|x| x.1.trim().to_string());
    let has = |k: &str| all.iter().any(|f| asks_for(f) == Some(k));
    let (y, m, d) = sheet::today();
    all.iter().enumerate().filter(|(_, f)| f.value.is_empty()).filter_map(|(i, f)| {
        let l = labels(f);
        // word for word first: lines you added yourself, and columns named like the box
        let same = from.iter().find(|x| !x.1.trim().is_empty() && l.iter().any(|l| !bare(l).is_empty() && bare(l) == bare(&x.0))).map(|x| x.1.trim().to_string());
        // (ticks only from a column of their own: "Male" isn't something to guess)
        if matches!(f.kind, Kind::Tick(_)) { return same.map(|v| (i, v)) }
        let v = same.or_else(|| {
            let k = match asks_for(f) {
                Some(k) => k,
                None => return (own && l.first().is_some_and(|l| TODAY.contains(&bare(l).as_str()))).then(|| format!("{y}-{m:02}-{d:02}")),
            };
            let name = || get("Full name").map(|n| n.split_whitespace().map(str::to_string).collect::<Vec<_>>());
            get(k).or_else(|| match k {
                "Full name" => { let l: Vec<String> = ["First name", "Middle name", "Last name"].iter().filter_map(|k| get(k)).collect(); (l.len() > 1).then(|| l.join(" ")) }
                // (with three names, where the last one starts is yours to say)
                "First name" => name().filter(|n| n.len() == 2).map(|n| n[0].clone()),
                "Last name" => name().filter(|n| n.len() == 2).map(|n| n[1].clone()),
                "Street" => (!has("Address")).then(|| get("Address")).flatten().filter(|_| !has("City") && !has("Postcode")),
                "Address" => {
                    let whole = !(has("City") || has("Postcode"));
                    let town = [get("Postcode"), get("City")].into_iter().flatten().collect::<Vec<_>>().join(" ");
                    let l: Vec<String> = [get("Street"), get("Address line 2")].into_iter().flatten().chain(if whole { vec![town, get("State").unwrap_or_default(), if has("Country") { String::new() } else { get("Country").unwrap_or_default() }] } else { vec![] }).filter(|x| !x.is_empty()).collect();
                    get("Street").map(|_| l.join(", "))
                }
                _ => None,
            })
        })?;
        Some((i, as_date(&v, f)))
    }).collect()
}

// ------------------------------------------------------------------ the order

/// Is this a PDF with boxes to fill in?
pub fn is_form(p: &str) -> bool {
    let p = Path::new(p);
    // (asked while you drop it: a huge file isn't worth the wait)
    p.metadata().is_ok_and(|m| m.len() < 30 << 20) && pdf::open(p).ok().and_then(|d| form::fields(&d).ok()).is_some_and(|f| f.iter().any(|f| f.value.is_empty() && matches!(f.kind, Kind::Text { .. })))
}
#[derive(Debug, PartialEq)]
struct Order {
    /// the form in your words; empty: this one
    what: String,
    /// the spreadsheet in your words; empty: your own details
    rows: String,
}
/// "Fill this in", "fill out lease.pdf with my details", "fill this in for everyone in people.xlsx".
fn order(text: &str) -> Option<Order> {
    let text = text.trim().trim_end_matches(['.', '!', '?']).trim();
    if text.len() > 300 { return None }
    let w: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = w.iter().map(|x| x.to_lowercase().trim_matches([',', '"', '“', '”']).to_string()).collect();
    let mut i = 0;
    while low.get(i).is_some_and(|x| ["please", "can", "could", "you", "just", "hey", "buddy"].contains(&x.as_str())) { i += 1 }
    let filling = low.get(i)? == "fill";
    if !filling && !["complete", "autofill"].contains(&low[i].as_str()) { return None }
    i += 1;
    let on = |x: &str| ["in", "out", "up"].contains(&x);
    if filling && low.get(i).is_some_and(|x| on(x)) { i += 1 }
    let mut end = w.len();
    while end > i && ["please", "now"].contains(&low[end - 1].as_str()) { end -= 1 }
    let tail = low[i..end].join(" ");
    // where the answers come from
    let mut rows = String::new();
    let mine = [" with my details", " using my details", " with my info", " with my information", " with my data", " from my details", " for me"].iter().find(|s| format!(" {tail}").ends_with(**s));
    if let Some(m) = mine { end -= m.split_whitespace().count() } else {
        let from: &[&[&str]] = &[&["for", "everyone", "in"], &["for", "everybody", "in"], &["for", "each", "row", "in"], &["for", "each", "row", "of"], &["for", "every", "row", "in"], &["for", "every", "row", "of"], &["for", "each", "person", "in"], &["for", "every", "person", "in"], &["for", "all", "rows", "in"], &["with", "the", "rows", "in"], &["once", "per", "row", "in"], &["from"], &["using"], &["with"]];
        if let Some((k, n)) = (i..end).find_map(|k| from.iter().find(|f| k + f.len() < end && f.iter().enumerate().all(|(j, x)| low[k + j] == **x)).map(|f| (k, f.len()))) {
            rows = w[k + n..end].join(" ");
            end = k;
        }
    }
    if end > i && filling && on(&low[end - 1]) { end -= 1 }
    let mut what = w[i..end].join(" ");
    let p = super::callname::plain(&what);
    if ["", "this", "it", "that", "this form", "the form", "that form", "this pdf", "the pdf", "this one", "this file", "the selected form", "the selected file", "this application", "this document"].contains(&p.as_str()) {
        // "complete this" may be about a sentence or a task
        if !filling && !p.contains("form") && !p.contains("pdf") && rows.is_empty() { return None }
        what.clear();
    }
    Some(Order { what, rows })
}
fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
fn is_sheet(p: &Path) -> bool {
    sheet::KINDS.contains(&ext(p).as_str())
}
fn called(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}
/// None: not about a form he can find ("fill in the blanks"); the rest of him takes it.
pub fn hear(text: &str, phone: bool) -> Option<Did> {
    let o = order(text)?;
    let here: Vec<PathBuf> = if phone { vec![] } else {
        let h = filedo::held();
        if h.is_empty() { crate::picked::selected(super::screen::front().map(|f| f.hwnd)).unwrap_or_default() } else { h.into_iter().map(PathBuf::from).collect() }
    };
    hear_with(&o, here, phone)
}
/// The same for files dropped on him. False: that line isn't about filling in a form.
pub fn dropped(paths: Vec<String>, text: &str) -> bool {
    let Some(o) = order(text) else { return false };
    let here: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    if !here.iter().any(|p| ext(p) == "pdf") { return false }
    std::thread::spawn(move || if let Some(d) = hear_with(&o, here, false) { super::voice::shown(d) });
    true
}
fn hear_with(o: &Order, here: Vec<PathBuf>, phone: bool) -> Option<Did> {
    let find = |t: &str| toolbox::named(t).map(|n| toolbox::files(&n));
    let form = if o.what.is_empty() {
        let l: Vec<&PathBuf> = here.iter().filter(|p| ext(p) == "pdf").collect();
        match l[..] {
            [p] => p.clone(),
            [] => filejobs::last().filter(|p| ext(p) == "pdf")?,
            _ => return Some(Did::Cant("One form at a time, please: select just the one.".into())),
        }
    } else {
        match find(&o.what)? {
            Err(e) => return Some(Did::Cant(e)),
            Ok(v) => v.into_iter().find(|p| ext(p) == "pdf")?,
        }
    };
    let rows = if o.rows.is_empty() {
        // a form and a spreadsheet selected together
        let l: Vec<&PathBuf> = here.iter().filter(|p| is_sheet(p)).collect();
        match l[..] { [p] => Some(p.clone()), _ => None }
    } else {
        match find(&o.rows) {
            Some(Ok(v)) => Some(v.into_iter().find(|p| is_sheet(p))?),
            Some(Err(e)) => return Some(Did::Cant(e)),
            None => return Some(Did::Cant(format!("I can't find a spreadsheet called “{}”. Say its full name, like people.xlsx.", o.rows))),
        }
    };
    filedo::hold(vec![]);
    Some(match rows {
        Some(r) => many(form, &r, phone),
        None => one(form, details(), phone),
    })
}

/// The form's boxes, with what's printed next to the ones whose names say nothing.
fn read(p: &Path) -> Result<(lopdf::Document, Vec<Field>), String> {
    let d = pdf::open(p)?;
    let mut all = form::fields(&d)?;
    if all.is_empty() { return Err(format!("“{}” has no boxes to type in: it's a form to print. I can turn it into Word for you to fill in there", called(p))) }
    form::labels(p, &d, &mut all);
    Ok((d, all))
}
/// "Name, Email and 3 more"
fn some(l: &[String], most: usize) -> String {
    match l.len() {
        0 => String::new(),
        n if n > most => format!("{} and {} more", l[..most].join(", "), n - most),
        1 => l[0].clone(),
        n => format!("{} and {}", l[..n - 1].join(", "), l[n - 1]),
    }
}
/// Boxes still empty, by their label. Ticks aren't in it: most of those are meant to stay so.
fn left(all: &[Field], used: &[usize]) -> Vec<String> {
    let mut l: Vec<String> = all.iter().enumerate().filter(|(i, f)| f.value.is_empty() && !used.contains(i) && !matches!(f.kind, Kind::Tick(_))).map(|(_, f)| if labels(f).is_empty() { "a box without a name".to_string() } else { f.label() }).collect();
    let mut seen = std::collections::HashSet::new();
    l.retain(|x| seen.insert(x.clone()));
    l
}
/// A filled-in copy. Gives what didn't fit.
fn write(form: &Path, all: &[Field], what: &[(usize, String)], dst: &Path) -> Result<Vec<String>, String> {
    let mut d = pdf::open(form)?;
    let mut bad = Vec::new();
    for (i, v) in what { if let Err(e) = form::put(&mut d, &all[*i], v) { bad.push(format!("{} ({e})", all[*i].label())) } }
    if bad.len() == what.len() { return Err(format!("Nothing fitted: {}", some(&bad, 4))) }
    form::done(&mut d);
    pdf::save(d, dst)?;
    Ok(bad)
}

fn one(form: PathBuf, mine: Vec<(String, String)>, phone: bool) -> Did {
    let (_, all) = match read(&form) { Ok(x) => x, Err(e) => return Did::Cant(format!("{e}.")) };
    if mine.is_empty() {
        if phone { return Did::Cant("I don't know your details yet. Add them on your PC first: Settings → My day → My details.".into()) }
        return Did::Choose("I don't know your details yet. Add them once, and I can fill in any form. They stay on this PC, encrypted.".into(), vec![
            ("Add them".into(), Box::new(|| { if let Some(a) = super::voice::app() { crate::open_panel_inner(a, "settings:details") } Did::Done("Fill in what you like there, then ask me again.".into()) })),
            ("Not now".into(), Box::new(|| Did::Cant("OK, I left it.".into()))),
        ]);
    }
    let what = match_up(&all, &mine, true);
    let used: Vec<usize> = what.iter().map(|x| x.0).collect();
    let empty = left(&all, &used);
    if what.is_empty() { return Did::Cant(format!("None of its empty boxes ask for something in My details. It wants: {}.", some(&empty, 6))) }
    let show = |v: &str| if v.chars().count() > 40 { format!("{}…", v.chars().take(38).collect::<String>()) } else { v.to_string() };
    let mut q = if phone {
        // (your answers don't leave the PC for a preview)
        format!("Fill in “{}” with these from My details? {}.\n", called(&form), some(&what.iter().map(|x| all[x.0].label()).collect::<Vec<_>>(), 12))
    } else { format!("Fill in “{}” like this?\n", called(&form)) };
    for (i, v) in what.iter().take(if phone { 0 } else { 12 }) { q += &format!("{}: {}\n", all[*i].label(), show(&v.replace('\n', ", "))) }
    if what.len() > 12 && !phone { q += &format!("…and {} more\n", what.len() - 12) }
    if !empty.is_empty() { q += &format!("Left for you: {}", some(&empty, 5)) }
    yes_or_no(q.trim_end(), move || {
        let dst = match filedo::take(form.with_file_name(format!("{} (filled).pdf", form.file_stem().unwrap_or_default().to_string_lossy()))) { Ok(p) => p, Err(e) => return Did::Cant(format!("{e}.")) };
        match write(&form, &all, &what, &dst) {
            Err(e) => {
                let _ = std::fs::remove_file(&dst);
                Did::Cant(format!("{e}."))
            }
            Ok(bad) => {
                filejobs::note(&dst);
                let n = what.len() - bad.len();
                let mut t = format!("“{}” is ready, {n} box{} filled in.", called(&dst), if n == 1 { "" } else { "es" });
                if !bad.is_empty() { t += &format!(" These didn't go in: {}.", some(&bad, 4)) }
                if !empty.is_empty() { t += &format!(" Still empty: {}.", some(&empty, 5)) }
                if phone { t += " It's on your PC. Say “send it to me” if you want it here." }
                Did::Done(t)
            }
        }
    })
}

/// One copy per row.
fn many(form: PathBuf, rows: &Path, phone: bool) -> Did {
    let (_, all) = match read(&form) { Ok(x) => x, Err(e) => return Did::Cant(format!("{e}.")) };
    let t = match sheet::load(rows) { Ok(t) => t, Err(e) => return Did::Cant(format!("{e}.")) };
    let Some(t) = t.into_iter().next().filter(|t| !t.rows.is_empty()) else { return Did::Cant(format!("There are no rows in “{}”.", called(rows))) };
    if t.rows.len() > 500 { return Did::Cant(format!("That's {} forms. I do up to 500 at a time.", t.rows.len())) }
    let line = |r: &Vec<sheet::Cell>| -> Vec<(String, String)> { t.cols.iter().zip(r).map(|(c, v)| (c.name.clone(), sheet::cell_text(v))).collect() };
    let jobs: Vec<Vec<(usize, String)>> = t.rows.iter().map(|r| match_up(&all, &line(r), false)).collect();
    let mut used: Vec<usize> = jobs.iter().flatten().map(|x| x.0).collect();
    used.sort();
    used.dedup();
    if used.is_empty() { return Did::Cant(format!("None of the columns in “{}” match the form. It wants: {}. Name the columns like that.", called(rows), some(&left(&all, &[]), 6))) }
    let blank = jobs.iter().filter(|j| j.is_empty()).count();
    // each copy is called after the person in it, or after its first answer
    let who = used.iter().copied().find(|i| asks_for(&all[*i]) == Some("Full name")).or_else(|| used.iter().copied().find(|i| asks_for(&all[*i]) == Some("Last name"))).unwrap_or(used[0]);
    let n = jobs.len() - blank;
    let labels: Vec<String> = used.iter().map(|i| all[*i].label()).collect();
    let empty = left(&all, &used);
    let mut q = format!("Make {n} filled-in cop{} of “{}”, one per row of “{}”?\nFrom its columns: {}", if n == 1 { "y" } else { "ies" }, called(&form), called(rows), some(&labels, 8));
    if !empty.is_empty() { q += &format!("\nLeft empty: {}", some(&empty, 5)) }
    yes_or_no(&q, move || {
        let stem = form.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let dir = filedo::free(form.with_file_name(format!("{stem} (filled)")));
        if let Err(e) = std::fs::create_dir(&dir) { return Did::Cant(format!("I couldn't make a folder for them: {e}.")) }
        let go = move || {
            let _awake = crate::win::KeepAwake::new();
            let (mut done, mut bad) = (0, Vec::new());
            for (k, j) in jobs.iter().enumerate().filter(|j| !j.1.is_empty()) {
                let name: String = j.iter().find(|x| x.0 == who).map(|x| x.1.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { ' ' } else { c }).take(60).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
                let name = name.trim_matches(['.', ' ']);
                let dst = filedo::take(dir.join(if name.is_empty() { format!("{stem} {}.pdf", k + 1) } else { format!("{stem} {name}.pdf") }));
                match dst.and_then(|dst| write(&form, &all, j, &dst).inspect_err(|_| { let _ = std::fs::remove_file(&dst); })) {
                    Ok(b) => { done += 1; if !b.is_empty() { bad.push(format!("row {}: {}", k + 1, some(&b, 2))) } }
                    Err(e) => bad.push(format!("row {}: {e}", k + 1)),
                }
            }
            if done == 0 { let _ = std::fs::remove_dir(&dir); return Did::Cant(format!("That didn't work. {}.", some(&bad, 3))) }
            filejobs::note(&dir);
            let mut t = format!("{done} filled-in form{} in “{}”, next to the original.", if done == 1 { "" } else { "s" }, called(&dir));
            if !bad.is_empty() { t += &format!(" Look at these: {}.", some(&bad, 3)) }
            Did::Done(t)
        };
        // (a hundred of them take a while)
        if n <= 25 { return go() }
        std::thread::spawn(move || if let Did::Done(t) | Did::Cant(t) = go() { if phone { super::agent::tell(&t) } else { super::voice::finished(&t) } });
        Did::Done(format!("On it: {n} forms. I'll tell you when they're ready."))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::tests::made;

    #[test]
    fn what_was_asked() {
        for (t, a, b) in [
            ("fill this in", "", ""), ("Fill in this form", "", ""), ("please fill it out", "", ""), ("can you fill out the form for me?", "", ""), ("fill this in with my details", "", ""),
            ("fill out lease.pdf with my details", "lease.pdf", ""), ("fill in the last pdf", "the last pdf", ""), ("complete this form", "", ""),
            ("fill this in for everyone in people.xlsx", "", "people.xlsx"), ("fill in certificate.pdf for each row in Team list.csv", "certificate.pdf", "Team list.csv"), ("fill this form from people.csv", "", "people.csv"),
        ] { assert_eq!(order(t), Some(Order { what: a.into(), rows: b.into() }), "{t}") }
        for t in ["complete this", "what fills this in", "feel this in", "film this", ""] { assert_eq!(order(t), None, "{t}") }
        // (nothing like a form around: not his)
        assert!(hear_with(&order("fill in the blanks").unwrap(), vec![], true).is_none());
    }
    #[test]
    fn what_a_box_asks_for() {
        for (l, w) in [("Name", "Full name"), ("E-Mail*:", "Email"), ("form1[0].#subform[0].FirstName[0]", "First name"), ("last_name", "Last name"), ("Date of Birth (dd/mm/yyyy)", "Date of birth"), ("Prénom", "First name"), ("Straße und Hausnummer", "Street"), ("ZIP / Postal code", "Postcode"), ("Applicant's name", "Full name"), ("Telefonnummer", "Phone"), ("पूरा नाम", "Full name"), ("txtCity", "City")] { assert_eq!(means(l), Some(w), "{l} {}", bare(l)) }
        // somebody else's, or something nobody should guess
        for l in ["Emergency contact name", "Spouse's name", "Witness name", "Employer phone", "Bank name", "Name of child", "Reference 1 email", "Name 2", "Passport number", "Signature", "Place of birth", "Previous address", "Username", "Card number", "", "?"] { assert_eq!(means(l), None, "{l}") }
        for a in ASKS { for x in a.1 { assert_eq!(means(x), Some(a.0), "{x}") } }
    }
    fn me() -> Vec<(String, String)> {
        [("Full name", "Asha Rao"), ("Email", "asha@example.com"), ("Street", "12 Lake Road"), ("City", "Pune"), ("Postcode", "411001"), ("Date of birth", "1990-04-23"), ("Shoe size", "38")].iter().map(|x| (x.0.into(), x.1.into())).collect()
    }
    #[test]
    fn the_right_answer_in_the_right_box() {
        let d = made(&[("fn", "First name", "", 0), ("ln", "Surname", "", 0), ("a", "Address", "", 0), ("b", "Date of birth (MM/DD/YYYY)", "", 0), ("name", "Emergency contact name", "", 0), ("s", "Shoe size", "", 0), ("d", "Date", "", 0), ("p", "Phone", "", 0)]);
        let all = form::fields(&d).unwrap();
        let v = match_up(&all, &me(), true);
        let got: Vec<(String, &str)> = v.iter().map(|x| (all[x.0].label(), x.1.as_str())).collect();
        assert_eq!(got.iter().map(|x| x.1).take(5).collect::<Vec<_>>(), ["Asha", "Rao", "12 Lake Road, 411001 Pune", "04/23/1990", "38"], "{got:?}");
        assert!(got.len() == 6 && got[5].0 == "Date");
        assert_eq!(left(&all, &v.iter().map(|x| x.0).collect::<Vec<_>>()), ["Emergency contact name", "Phone"]);
        // with boxes for the town, the address is only the street
        let d = made(&[("a", "Address", "", 0), ("c", "City", "", 0)]);
        assert_eq!(match_up(&form::fields(&d).unwrap(), &me(), true).iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["12 Lake Road", "Pune"]);
    }
    struct Gone(PathBuf);
    impl Drop for Gone { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    fn yes(d: Did) -> (String, String) {
        let Did::Choose(q, mut v) = d else { panic!("no question") };
        match v.remove(0).1() { Did::Done(t) => (q, t), Did::Cant(t) => panic!("{q} → {t}"), _ => panic!() }
    }
    #[test]
    fn a_form_to_its_end() {
        let _turn = filejobs::one_at_a_time();
        let dir = std::env::temp_dir().join(format!("deskbud-forms-{}", std::process::id()));
        let _gone = Gone(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Club.pdf");
        pdf::save(made(&[("name", "", "", 0), ("email", "", "", 0), ("Signature", "", "", 0)]), &p).unwrap();
        assert!(is_form(&p.to_string_lossy()));
        let was = std::fs::read(&p).unwrap();
        let (q, t) = yes(one(p.clone(), me(), false));
        assert!(q.contains("name: Asha Rao") && q.contains("email: asha@example.com") && q.contains("Left for you: Signature"), "{q}");
        assert!(t.contains("Club (filled).pdf") && t.contains("2 boxes"), "{t}");
        assert_eq!(std::fs::read(&p).unwrap(), was);
        let f = form::fields(&pdf::open(&dir.join("Club (filled).pdf")).unwrap()).unwrap();
        assert_eq!(f.iter().map(|f| f.value.as_str()).collect::<Vec<_>>(), ["Asha Rao", "asha@example.com", ""]);
        // from the phone, no answer of yours goes into the chat
        assert!(matches!(one(p.clone(), me(), true), Did::Choose(q, _) if q.contains("name and email") && !q.contains("Asha")));
        // nothing known yet: he asks for it once
        assert!(matches!(one(p.clone(), vec![], false), Did::Choose(q, _) if q.contains("your details")));
        // one per row; an empty row makes none, two people with one name both get theirs
        let c = dir.join("people.csv");
        std::fs::write(&c, "Full name,E-mail,Age\nAna Díaz,ana@x.org,30\nBo Li,bo@x.org,41\nBo Li,bo2@x.org,42\n").unwrap();
        let (q, t) = yes(hear_with(&order("fill this in").unwrap(), vec![p.clone(), c], false).unwrap());
        assert!(q.contains("3 filled-in copies") && q.contains("Left empty: Signature"), "{q}");
        assert!(t.starts_with("3 filled-in forms"), "{t}");
        let mut l: Vec<String> = std::fs::read_dir(dir.join("Club (filled)")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        l.sort();
        assert_eq!(l, ["Club Ana Díaz.pdf", "Club Bo Li (1).pdf", "Club Bo Li.pdf"]);
        // a page with nothing to type in
        pdf::save(made(&[]), &dir.join("flat.pdf")).unwrap();
        assert!(matches!(one(dir.join("flat.pdf"), me(), false), Did::Cant(t) if t.contains("no boxes")));
    }
    #[test]
    fn odd_input() {
        crate::odd::each("order", |t| { let _ = order(t); });
        crate::odd::each("means", |t| { let _ = means(t); });
    }
}
