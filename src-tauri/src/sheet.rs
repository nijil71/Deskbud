//! Questions about a spreadsheet, answered exactly: "how much did I spend on food in March", "average
//! price by city", "top 5 customers". The sums are done here, in code: a language model never adds
//! anything up. The question is read by its words against the table itself (its column names and what's
//! in the cells), and every answer says how it was worked out ("Sum of Amount, Category is Food, 14 rows").
//! A word nothing explains means it isn't understood; then Deskbud Mind may say what's meant (`from_model`).
use calamine::{Data, Reader};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

pub const KINDS: &[&str] = &["csv", "tsv", "xlsx", "xlsm", "xls", "xlsb", "ods"];

#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Empty,
    Num(f64),
    /// year, month, day
    Date(i32, u32, u32),
    Text(String),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sort {
    Num,
    Date,
    Text,
}
#[derive(Debug, Clone)]
pub struct Col {
    pub name: String,
    pub sort: Sort,
    /// "$", "€", "%", as it's written in the cells
    mark: String,
    decimals: usize,
}
#[derive(Debug, Clone)]
pub struct Table {
    pub sheet: String,
    pub cols: Vec<Col>,
    pub rows: Vec<Vec<Cell>>,
    /// "Total" rows left out, so nothing is counted twice
    pub totals: usize,
}

// ------------------------------------------------------------------ reading the file

/// Every sheet with something in it, the biggest first.
pub fn load(p: &Path) -> Result<Vec<Table>, String> {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
    let size = std::fs::metadata(p).map_err(|_| format!("I can't open “{name}”"))?.len();
    if size > 80_000_000 {
        return Err(format!("“{name}” is too big for me to go through"));
    }
    let mut out = Vec::new();
    if ext == "csv" || ext == "tsv" || ext == "txt" {
        let b = std::fs::read(p).map_err(|e| format!("I can't read “{name}”: {e}"))?;
        out.extend(table(name.clone(), csv(&decode(&b))));
    } else {
        let mut w = calamine::open_workbook_auto(p).map_err(|e| {
            let e = e.to_string();
            if e.to_lowercase().contains("password") || e.to_lowercase().contains("encrypt") { format!("“{name}” has a password on it") } else { format!("I can't read “{name}”. It may be damaged, or have a password") }
        })?;
        for s in w.sheet_names() {
            let Ok(r) = w.worksheet_range(&s) else { continue };
            let raw = r.rows().map(|r| r.iter().map(|c| match c {
                Data::Empty | Data::Error(_) => Raw::Text(String::new()),
                Data::Int(i) => Raw::Num(*i as f64),
                Data::Float(f) => Raw::Num(*f),
                Data::Bool(b) => Raw::Text(if *b { "Yes" } else { "No" }.into()),
                Data::DateTime(d) => match d.as_datetime() {
                    Some(t) if d.as_f64() >= 1.0 => { use chrono::Datelike; Raw::Date(t.year(), t.month(), t.day()) }
                    _ => Raw::Num(d.as_f64()),
                },
                c => Raw::Text(c.to_string()),
            }).collect()).collect();
            out.extend(table(s, raw));
        }
    }
    out.sort_by_key(|t: &Table| std::cmp::Reverse(t.rows.len() * t.cols.len()));
    if out.is_empty() { Err(format!("I can't find a table in “{name}”")) } else { Ok(out) }
}

#[derive(Debug, Clone)]
enum Raw {
    Num(f64),
    Date(i32, u32, u32),
    Text(String),
}
impl Raw {
    fn blank(&self) -> bool {
        matches!(self, Raw::Text(t) if t.trim().is_empty())
    }
}

fn decode(b: &[u8]) -> String {
    let wide = |b: &[u8], le: bool| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect::<Vec<_>>());
    match b {
        [0xff, 0xfe, r @ ..] => wide(r, true),
        [0xfe, 0xff, r @ ..] => wide(r, false),
        [0xef, 0xbb, 0xbf, r @ ..] => String::from_utf8_lossy(r).into(),
        _ => match std::str::from_utf8(b) {
            Ok(t) => t.into(),
            // an older Excel's export
            Err(_) => b.iter().map(|c| match c { 0x80 => '€', 0x91 | 0x92 => '’', 0x93 | 0x94 => '"', 0x96 | 0x97 => '-', c => *c as char }).collect(),
        },
    }
}

fn csv(t: &str) -> Vec<Vec<Raw>> {
    // "sep=;" is Excel's own way to say it
    let (said, t) = match t.strip_prefix("sep=") {
        Some(r) => (r.chars().next(), r.split_once('\n').map_or("", |x| x.1)),
        None => (None, t),
    };
    let split = |sep: char, most: usize| {
        let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
        let mut c = t.chars().peekable();
        while let Some(x) = c.next() {
            if quoted {
                if x == '"' {
                    if c.peek() == Some(&'"') { cell.push('"'); c.next(); } else { quoted = false }
                } else { cell.push(x) }
            } else if x == '"' && cell.trim().is_empty() {
                cell.clear();
                quoted = true;
            } else if x == sep {
                row.push(std::mem::take(&mut cell));
            } else if x == '\n' {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                if rows.len() >= most { break }
            } else if x != '\r' { cell.push(x) }
        }
        if !cell.is_empty() || !row.is_empty() { row.push(cell); rows.push(row) }
        rows
    };
    let sep = said.unwrap_or_else(|| {
        // the one that cuts the first lines into the same number of pieces
        [',', ';', '\t', '|'].into_iter().max_by_key(|s| {
            let r = split(*s, 30);
            let mut n: HashMap<usize, usize> = HashMap::new();
            for x in &r { *n.entry(x.len()).or_default() += 1 }
            n.into_iter().filter(|x| x.0 > 1).map(|(w, k)| k * 100 + w.min(99)).max().unwrap_or(0)
        }).unwrap()
    });
    split(sep, usize::MAX).into_iter().map(|r| r.into_iter().map(Raw::Text).collect()).collect()
}

fn table(sheet: String, mut raw: Vec<Vec<Raw>>) -> Option<Table> {
    raw.retain(|r| r.iter().any(|c| !c.blank()));
    let wide = raw.iter().map(|r| r.len()).max()?;
    // the heading: the first line that's nearly full and all words (a report has a title above it)
    let full = |r: &Vec<Raw>| r.iter().filter(|c| !c.blank()).count();
    let most = raw.iter().take(40).map(full).max()?;
    let wordy = |r: &Vec<Raw>| r.iter().all(|c| matches!(c, Raw::Text(t) if number(t, None).is_none() && date_bits(t).is_none()));
    let head = raw.iter().take(15).position(|r| full(r) * 10 >= most * 7 && wordy(r));
    let mut names: Vec<String> = match head {
        Some(h) => {
            let r = raw[h].clone();
            raw.drain(..=h);
            r.into_iter().map(|c| match c { Raw::Text(t) => t.split_whitespace().collect::<Vec<_>>().join(" "), _ => String::new() }).collect()
        }
        None => vec![],
    };
    names.resize(wide, String::new());
    for (i, n) in names.iter_mut().enumerate() {
        if n.is_empty() { *n = format!("Column {}", if i < 26 { char::from(b'A' + i as u8).to_string() } else { (i + 1).to_string() }) }
    }
    if raw.is_empty() {
        return None;
    }
    for r in &mut raw { r.resize(wide, Raw::Text(String::new())) }
    // "Total" lines at the bottom
    let before = raw.len();
    raw.retain(|r| {
        let first = r.iter().find(|c| !c.blank());
        !matches!(first, Some(Raw::Text(t)) if ["total", "totals", "grand total", "subtotal", "sub total", "sub-total", "sum", "summe", "gesamt", "gesamtsumme", "totaal", "итого", "合計", "总计"].contains(&t.trim().trim_end_matches(':').to_lowercase().as_str()))
    });
    let totals = before - raw.len();
    let mut cols = Vec::new();
    let mut rows = vec![Vec::with_capacity(wide); raw.len()];
    for (i, name) in names.into_iter().enumerate() {
        let (col, cells) = column(name, raw.iter().map(|r| &r[i]).collect());
        cols.push(col);
        for (r, c) in rows.iter_mut().zip(cells) { r.push(c) }
    }
    // (columns with nothing in them, as exports often have at the end)
    let keep: Vec<bool> = (0..wide).map(|i| rows.iter().any(|r| r[i] != Cell::Empty)).collect();
    let mut k = keep.iter();
    cols.retain(|_| *k.next().unwrap());
    for r in &mut rows { let mut k = keep.iter(); r.retain(|_| *k.next().unwrap()) }
    Some(Table { sheet, cols, rows, totals })
}

/// What kind of column it is, from all of its cells at once: "1.234" and "03/04/2026" can't be told alone.
fn column(name: String, cells: Vec<&Raw>) -> (Col, Vec<Cell>) {
    let filled: Vec<&&Raw> = cells.iter().filter(|c| !c.blank()).collect();
    let texts: Vec<&str> = filled.iter().filter_map(|c| match c { Raw::Text(t) => Some(t.trim()), _ => None }).collect();
    // a comma before the last one or two digits, never a point there: 12,50
    let ends = |t: &str, m: char| t.rfind(m).is_some_and(|i| { let d = t[i + 1..].chars().filter(|c| c.is_ascii_digit()).count(); (1..=2).contains(&d) });
    let both = |t: &str| t.rfind(',') > t.rfind('.') && t.contains('.') && t.contains(',');
    let comma = texts.iter().any(|t| ends(t, ',') || both(t)) && !texts.iter().any(|t| ends(t, '.') || t.contains(',') && t.rfind('.') > t.rfind(','));
    // leading zeros and long digit runs are codes (post codes, phone and account numbers), not amounts
    let coded = texts.iter().filter(|t| t.len() > 1 && t.starts_with('0') && t.chars().all(|c| c.is_ascii_digit())).count() > 0;
    let nums = filled.iter().filter(|c| match c { Raw::Num(_) => true, Raw::Text(t) => !coded && number(t, Some(comma)).is_some(), _ => false }).count();
    let bits: Vec<[i32; 3]> = texts.iter().filter_map(|t| date_bits(t)).collect();
    let dated = bits.len() + filled.iter().filter(|c| matches!(c, Raw::Date(..))).count();
    let day_first = if bits.iter().any(|b| b[0] > 12 && b[0] < 32) { true } else if bits.iter().any(|b| b[1] > 12) { false } else { local_day_first() };
    let n = filled.len().max(1);
    let sort = if dated * 10 >= n * 8 { Sort::Date } else if nums * 10 >= n * 8 { Sort::Num } else { Sort::Text };
    let mark = if sort == Sort::Num { texts.iter().map(|t| t.chars().filter(|c| !c.is_ascii_digit() && !" .,-+()'\u{a0}\u{202f}".contains(*c)).collect::<String>()).find(|m| !m.is_empty()).unwrap_or_default() } else { String::new() };
    let decimals = if sort != Sort::Num { 0 } else { cells.iter().map(|c| match c {
        Raw::Num(f) => (0..=6).find(|d| { let k = 10f64.powi(*d); ((f * k).round() - f * k).abs() < 1e-6 * k.max(1.0) }).unwrap_or(6) as usize,
        Raw::Text(t) => { let m = if comma { ',' } else { '.' }; t.rfind(m).map_or(0, |i| { let d = t[i + 1..].chars().filter(|c| c.is_ascii_digit()).count(); d }) }
        _ => 0 }).max().unwrap_or(0).min(4) };
    let cells = cells.into_iter().map(|c| match (c, sort) {
        (c, _) if c.blank() => Cell::Empty,
        (Raw::Num(f), Sort::Text) => Cell::Text(plain_num(*f)),
        (Raw::Num(f), _) => Cell::Num(*f),
        (Raw::Date(y, m, d), Sort::Text) => Cell::Text(format!("{y}-{m:02}-{d:02}")),
        (Raw::Date(y, m, d), _) => Cell::Date(*y, *m, *d),
        (Raw::Text(t), Sort::Num) => number(t, Some(comma)).map_or_else(|| Cell::Text(t.trim().into()), Cell::Num),
        (Raw::Text(t), Sort::Date) => date_bits(t).and_then(|b| date(b, day_first)).unwrap_or_else(|| Cell::Text(t.trim().into())),
        (Raw::Text(t), Sort::Text) => Cell::Text(t.trim().into()),
    }).collect();
    (Col { name, sort, mark, decimals }, cells)
}
fn plain_num(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 { format!("{}", f as i64) } else { format!("{f}") }
}

/// "$1,234.50", "(12.00)", "1.234,50 €", "12%". `comma`: that's what it writes before the cents.
fn number(t: &str, comma: Option<bool>) -> Option<f64> {
    let t = t.trim().replace(['\u{a0}', '\u{202f}', '\''], "").replace('−', "-");
    let neg = t.starts_with('(') && t.ends_with(')') || t.contains('-');
    let low = t.to_lowercase();
    let mut body: String = low.trim_matches(|c: char| "()$€£¥₹₩₽₺₫฿%+- ".contains(c)).into();
    for w in ["usd", "eur", "gbp", "inr", "rs.", "rs", "chf", "aud", "cad", "kr", "zł", "aed", "sar", "dr", "cr"] {
        body = body.trim_start_matches(w).trim_end_matches(w).trim().to_string();
    }
    let body = body.trim_matches(|c: char| "$€£¥₹₩₽₺₫฿%+- ".contains(c)).replace(' ', "");
    if body.is_empty() || !body.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == ',') || !body.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') || !body.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let comma = comma.unwrap_or(false);
    let (group, point) = if comma { ('.', ',') } else { (',', '.') };
    let (whole, frac) = body.rsplit_once(point).map_or((body.as_str(), ""), |(a, b)| (a, b));
    // (2026.12.24 and 192.168.0.1 aren't numbers)
    if whole.contains(point) || frac.contains(group) || whole.split(group).skip(1).any(|g| g.len() != 3 && g.len() != 2) || whole.contains(group) && whole.rsplit(group).next().is_some_and(|g| g.len() != 3) {
        return None;
    }
    let v: f64 = format!("{}.{}", whole.replace(group, ""), if frac.is_empty() { "0" } else { frac }).trim_start_matches('.').parse().ok()?;
    let v = if body.starts_with(point) { format!("0.{frac}").parse().ok()? } else { v };
    Some(if neg { -v } else { v })
}

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
/// "march", "mar" → 3. Not "may" and "march" alone as verbs: who asks a table that.
fn month(w: &str) -> Option<u32> {
    if w.len() < 3 { return None }
    MONTHS.iter().position(|m| *m == w || m[..3] == *w || w == "sept" && *m == "september").map(|i| i as u32 + 1)
}
/// The three parts of a date as written. The year first: [y, m, d] with y > 31.
fn date_bits(t: &str) -> Option<[i32; 3]> {
    let t = t.trim().to_lowercase();
    if t.len() < 6 || t.len() > 40 {
        return None;
    }
    // (the time after it doesn't matter)
    let t = t.replace('t', if t.as_bytes().get(10) == Some(&b't') { " " } else { "t" });
    let p: Vec<&str> = t.split(|c: char| "/-. ,".contains(c)).filter(|x| !x.is_empty() && !["mon", "tue", "wed", "thu", "fri", "sat", "sun"].iter().any(|d| x.starts_with(d) && x.ends_with(|c: char| c.is_alphabetic()))).collect();
    if p.len() < 3 { return None }
    let n = |s: &str| s.trim_end_matches(|c: char| c.is_alphabetic()).parse::<i32>().ok().filter(|_| s.len() <= 4);
    let year = |s: &str| n(s).filter(|_| s.len() == 2 || s.len() == 4).map(|y| if s.len() == 2 { if y < 70 { 2000 + y } else { 1900 + y } } else { y }).filter(|y| (1900..2200).contains(y));
    if let Some(m) = month(p[0]) { return Some([year(p[2])?, m as i32, n(p[1])?]) }
    if let Some(m) = month(p[1]) { return if p[0].len() == 4 { Some([year(p[0])?, m as i32, n(p[2])?]) } else { Some([year(p[2])?, m as i32, n(p[0])?]) } }
    if p[..3].iter().any(|x| !x.chars().all(|c| c.is_ascii_digit())) { return None }
    let b = if p[0].len() == 4 { [year(p[0])?, n(p[1])?, n(p[2])?] } else { [n(p[0])?, n(p[1])?, year(p[2])?] };
    let ok = if b[0] > 31 { (1..=12).contains(&b[1]) && (1..=31).contains(&b[2]) } else { b[0] > 0 && b[1] > 0 && (b[0] <= 12 && b[1] <= 31 || b[1] <= 12 && b[0] <= 31) };
    // 12.50.00 isn't one, nor is a version number
    ok.then_some(b)
}
fn date(b: [i32; 3], day_first: bool) -> Option<Cell> {
    let (y, m, d) = if b[0] > 31 { (b[0], b[1], b[2]) } else if day_first { (b[2], b[1], b[0]) } else { (b[2], b[0], b[1]) };
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some(Cell::Date(y, m as u32, d as u32))
}
/// 03/04 is the 3rd of April here? As Windows writes dates for you.
pub fn local_day_first() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Control Panel\International").and_then(|k| k.get_value::<String, _>("sShortDate")).map(|f| f.find('d') < f.find('M')).unwrap_or(true)
}

// ------------------------------------------------------------------ the question

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Sum,
    Avg,
    Max,
    Min,
    Count,
    List,
    Distinct,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    Whole,
    Year,
    Month,
    Weekday,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Test {
    /// one of these cells, lower case
    Is(Vec<String>),
    /// has this in it
    Has(String),
    Over(f64),
    Under(f64),
    AtLeast(f64),
    AtMost(f64),
    /// from (y,m,d) to, both in
    Dates((i32, u32, u32), (i32, u32, u32)),
    /// March of any year
    Month(u32),
    /// money out, money in
    Below0,
    Above0,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub op: Op,
    pub col: Option<usize>,
    pub by: Option<(usize, Part)>,
    /// column, not?, test
    pub only: Vec<(usize, bool, Test)>,
    /// how many, biggest first
    pub top: Option<(usize, bool)>,
    /// said as spending: money out is told without its minus
    flip: bool,
}

fn stem(w: &str) -> String {
    let w = w.trim_end_matches("'s");
    if w.len() > 4 && w.ends_with("ies") { format!("{}y", &w[..w.len() - 3]) } else if w.len() > 4 && ["ches", "shes", "sses", "xes"].iter().any(|e| w.ends_with(e)) { w[..w.len() - 2].into() } else if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") { w[..w.len() - 1].into() } else { w.into() }
}
fn words(t: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let t = t.to_lowercase().replace('’', "'");
    let c: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let s = i;
        if c[i].is_ascii_digit() {
            while i < c.len() && (c[i].is_ascii_digit() || (c[i] == '.' || c[i] == ',') && c.get(i + 1).is_some_and(|x| x.is_ascii_digit())) { i += 1 }
            let n: String = c[s..i].iter().filter(|x| **x != ',').collect();
            out.push(match c.get(i) { Some('k') if !c.get(i + 1).is_some_and(|x| x.is_alphanumeric()) => { i += 1; format!("{n}000") } _ => n });
        } else if c[i].is_alphanumeric() {
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '\'' ) { i += 1 }
            out.push(stem(c[s..i].iter().collect::<String>().trim_matches('\'')));
        } else { i += 1 }
    }
    out
}
/// Column names come apart at capitals and marks too: "UnitPrice", "unit_price".
fn name_words(n: &str) -> Vec<String> {
    let mut s = String::new();
    let mut low = false;
    for c in n.chars() {
        if c.is_uppercase() && low { s.push(' ') }
        low = c.is_lowercase();
        s.push(c);
    }
    words(&s)
}

const FILLER: &[&str] = &[
    "the", "a", "an", "or", "of", "in", "on", "for", "to", "at", "from", "with", "and", "is", "are", "wa", "was", "were", "do", "doe", "did", "have", "has", "had", "i", "we", "my", "our", "me", "you", "it", "that", "there", "this", "these", "all", "what", "what'", "which", "who", "whose", "tell",
    "give", "get", "show", "find", "please", "can", "could", "file", "sheet", "table", "spreadsheet", "row", "line", "entry", "item", "thing", "where", "when", "by", "per", "each", "every", "than", "be", "been", "value", "amount", "money", "over", "out", "us", "they", "he", "she", "got", "make",
    "everything", "how", "much", "many", "so", "far", "just", "only", "during", "time", "altogether", "overall", "one", "record", "data", "made", "went", "go", "belong", "come", "came", "cost", "paid", "pay", "their", "column", "calculate", "work", "breakdown", "split", "grouped", "group", "order", "sorted", "sort",
];

struct Q {
    w: Vec<String>,
    used: Vec<bool>,
}
impl Q {
    fn is(&self, i: usize, l: &[&str]) -> bool {
        self.w.get(i).is_some_and(|x| l.contains(&x.as_str()))
    }
    fn has(&self, l: &[&str]) -> Option<usize> {
        (0..self.w.len()).find(|&i| !self.used[i] && self.is(i, l))
    }
    fn eat(&mut self, l: &[&str]) -> bool {
        let mut any = false;
        for i in 0..self.w.len() {
            if !self.used[i] && self.is(i, l) { self.used[i] = true; any = true }
        }
        any
    }
    fn free(&self, a: usize, n: usize) -> bool {
        a + n <= self.w.len() && !self.used[a..a + n].iter().any(|u| *u)
    }
    fn take(&mut self, a: usize, n: usize) {
        self.used[a..a + n].iter_mut().for_each(|u| *u = true);
    }
    fn at(&self, l: &[String]) -> Option<usize> {
        (0..self.w.len()).find(|&i| !l.is_empty() && self.free(i, l.len()) && self.w[i..i + l.len()] == *l)
    }
}

const MONEYISH: &[&str] = &["amount", "total", "revenue", "sale", "spent", "paid", "sum", "cost", "value", "price", "betrag", "importe", "montant", "debit", "charge", "salary", "fee", "gross", "net"];
fn is_code(c: &Col) -> bool {
    let w = name_words(&c.name);
    w.iter().any(|x| ["id", "no", "number", "nr", "code", "zip", "postcode", "phone", "year", "index", "account", "#"].contains(&x.as_str())) || c.name.trim() == "#"
}
/// The numbers a question is about when it doesn't say.
fn main_number(t: &Table) -> Option<usize> {
    let n: Vec<usize> = (0..t.cols.len()).filter(|&i| t.cols[i].sort == Sort::Num && !is_code(&t.cols[i])).collect();
    if n.len() == 1 { return Some(n[0]) }
    for m in MONEYISH {
        let hit: Vec<&usize> = n.iter().filter(|&&i| name_words(&t.cols[i].name).iter().any(|w| w == m)).collect();
        if hit.len() == 1 { return Some(*hit[0]) }
    }
    None
}
fn key(c: &Cell) -> String {
    match c { Cell::Text(t) => t.to_lowercase(), Cell::Num(n) => plain_num(*n), Cell::Date(y, m, d) => format!("{y}-{m:02}-{d:02}"), Cell::Empty => String::new() }
}

/// (today, for "last month")
pub type Day = (i32, u32, u32);

/// Err("") : a word nothing explains. Any other Err is for you to read.
pub fn understand(text: &str, t: &Table, today: Day) -> Result<Ask, String> {
    let w = words(text);
    let mut q = Q { used: vec![false; w.len()], w };
    let n = q.w.len();
    let mut a = Ask { op: Op::List, col: None, by: None, only: vec![], top: None, flip: false };
    let dates: Vec<usize> = (0..t.cols.len()).filter(|&i| t.cols[i].sort == Sort::Date).collect();
    let day_col = dates.first().copied();

    // what the cells say first: "New York" is a city there, "Total" may be a customer
    let mut values: Vec<(Vec<String>, usize, String)> = Vec::new();
    for (i, c) in t.cols.iter().enumerate().filter(|c| c.1.sort == Sort::Text) {
        let mut seen = std::collections::HashSet::new();
        for r in &t.rows {
            let k = key(&r[i]);
            if !k.is_empty() && k.len() < 60 && seen.len() < 20_000 && seen.insert(k.clone()) {
                let kw = words(&k);
                if !kw.is_empty() && !(kw.len() == 1 && (FILLER.contains(&kw[0].as_str()) || kw[0].len() < 2)) && !name_words(&c.name).eq(&kw) { values.push((kw, i, k)) }
            }
        }
    }
    values.sort_by_key(|v| std::cmp::Reverse(v.0.len()));
    // column names, the longest first
    let mut names: Vec<(Vec<String>, usize)> = t.cols.iter().enumerate().map(|(i, c)| (name_words(&c.name), i)).collect();
    names.sort_by_key(|v| std::cmp::Reverse(v.0.len()));
    let mut said: Vec<(usize, usize)> = Vec::new(); // (where, column)
    for (nw, i) in &names {
        while let Some(at) = q.at(nw) {
            q.take(at, nw.len());
            said.push((at, *i));
        }
    }
    let mut is: Vec<(usize, bool, Vec<String>, usize)> = Vec::new();
    for (vw, i, k) in &values {
        if let Some(at) = q.at(vw) {
            q.take(at, vw.len());
            let not = (at.saturating_sub(3)..at).any(|j| q.is(j, &["not", "except", "without", "excluding", "besides", "isn't", "aren't"]));
            // the same words in two columns can't be told apart by this alone: the first one that has them
            match is.iter_mut().find(|x| x.0 == *i && x.1 == not) { Some(x) => x.2.push(k.clone()), None => is.push((*i, not, vec![k.clone()], at)) }
        }
    }
    a.only.extend(is.into_iter().map(|(i, not, v, _)| (i, not, Test::Is(v))));
    q.eat(&["not", "except", "without", "excluding", "besides", "isn't", "aren't"]);

    // by month, per city
    for i in 0..n {
        if a.by.is_some() || !(q.is(i, &["by", "per", "each", "every"]) || q.is(i, &["which", "what"])) { continue }
        let strong = q.is(i, &["by", "per", "each", "every"]);
        let j = if q.is(i + 1, &["each", "every", "the"]) { i + 2 } else { i + 1 };
        let part = if q.is(j, &["month", "monthly"]) { Some(Part::Month) } else if q.is(j, &["year"]) { Some(Part::Year) } else if q.is(j, &["weekday", "day"]) { Some(if q.is(j, &["weekday"]) || !strong { Part::Weekday } else { Part::Whole }) } else { None };
        if let Some(&(_, c)) = said.iter().find(|s| s.0 == j) {
            // "which customer", "by customer"
            if strong || t.cols[c].sort == Sort::Text { a.by = Some((c, Part::Whole)) }
        } else if let (Some(p), Some(d)) = (part, day_col) {
            a.by = Some((d, p));
            q.take(j, 1);
        }
    }
    if a.by.is_none() {
        if let (Some(i), Some(d)) = (q.has(&["monthly"]), day_col) { a.by = Some((d, Part::Month)); q.take(i, 1) }
    }

    // over 100, at least 5
    for i in 0..n {
        let Ok(v) = q.w[i].parse::<f64>() else { continue };
        if q.used[i] { continue }
        let b = |k: usize| i.checked_sub(k);
        let one = |l: &[&str]| b(1).is_some_and(|j| q.is(j, l));
        let two = |x: &[&str], y: &[&str]| b(2).is_some_and(|j| q.is(j, x)) && one(y);
        let (test, k) = if one(&["over", "above", "exceeding"]) { (Test::Over(v), 1) } else if one(&["under", "below"]) { (Test::Under(v), 1) } else if two(&["more", "greater", "higher", "bigger", "larger"], &["than"]) { (Test::Over(v), 2) } else if two(&["les", "less", "lower", "smaller", "fewer"], &["than"]) { (Test::Under(v), 2) } else if two(&["at"], &["least"]) { (Test::AtLeast(v), 2) } else if two(&["at"], &["most"]) { (Test::AtMost(v), 2) } else { continue };
        let from = i - k;
        let near = said.iter().filter(|s| t.cols[s.1].sort == Sort::Num && s.0 < from && from - s.0 <= 3).max_by_key(|s| s.0).map(|s| s.1);
        let Some(c) = near.or_else(|| main_number(t)) else { return Err(which(t)) };
        q.take(from, k + 1);
        a.only.push((c, false, test));
    }

    // when
    if let Some(d) = day_col {
        let last_day = |y: i32, m: u32| match m { 2 => if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, _ => 31 };
        let back = |y: i32, m: u32| if m == 1 { (y - 1, 12) } else { (y, m - 1) };
        let mut span: Option<Test> = None;
        for i in 0..n {
            if q.used[i] || span.is_some() { continue }
            let year_at = |q: &Q, j: usize| q.w.get(j).filter(|w| w.len() == 4 && !q.used[j]).and_then(|w| w.parse::<i32>().ok()).filter(|y| (1900..2200).contains(y));
            let (ty, tm, _) = today;
            if q.is(i, &["last", "previou", "previous", "this"]) {
                let past = !q.is(i, &["this"]);
                if q.is(i + 1, &["month"]) {
                    let (y, m) = if past { back(ty, tm) } else { (ty, tm) };
                    span = Some(Test::Dates((y, m, 1), (y, m, last_day(y, m))));
                } else if q.is(i + 1, &["year"]) {
                    let y = ty - past as i32;
                    span = Some(Test::Dates((y, 1, 1), (y, 12, 31)));
                }
                if span.is_some() { q.take(i, 2) }
            } else if q.is(i, &["today"]) {
                span = Some(Test::Dates(today, today));
                q.take(i, 1);
            } else if let Some(m) = month(&q.w[i]) {
                let mut used = 1;
                let y = year_at(&q, i + 1).inspect(|_| used = 2);
                // "from January to March", "between"
                let to = q.is(i + used, &["to", "and", "until", "through"]).then(|| q.w.get(i + used + 1).and_then(|w| month(w))).flatten().filter(|_| i > 0 && q.is(i - 1, &["from", "between"]) || q.is(i + used, &["to", "until", "through"]));
                let lead = i.checked_sub(1).filter(|&j| q.is(j, &["since", "after", "before", "until"]));
                // which year: the one said, else the only one in the table that has it
                let mut has: Vec<i32> = t.rows.iter().filter_map(|r| match r[d] { Cell::Date(y, mm, _) if mm == m => Some(y), _ => None }).collect();
                has.sort();
                has.dedup();
                if let Some(m2) = to {
                    let mut end = used + 2;
                    let y2 = year_at(&q, i + used + 1).or(year_at(&q, i + used + 2).inspect(|_| end += 1));
                    let y2 = y2.or(y).or(has.last().copied()).unwrap_or(ty);
                    let y1 = y.unwrap_or(if m2 < m { y2 - 1 } else { y2 });
                    span = Some(Test::Dates((y1, m, 1), (y2, m2, last_day(y2, m2))));
                    q.take(i, end);
                    if i > 0 && q.is(i - 1, &["between"]) { q.take(i - 1, 1) }
                } else if let Some(l) = lead {
                    let y = y.or(has.last().copied()).unwrap_or(ty);
                    span = Some(match q.w[l].as_str() {
                        "since" => Test::Dates((y, m, 1), (9999, 12, 31)),
                        "after" => Test::Dates((y, m + 1, 1), (9999, 12, 31)),
                        "before" => { let (y, m) = back(y, m); Test::Dates((0, 1, 1), (y, m, last_day(y, m))) }
                        _ => Test::Dates((0, 1, 1), (y, m, last_day(y, m))),
                    });
                    q.take(l, 1 + used);
                } else {
                    span = Some(match (y, &has[..]) { (Some(y), _) => Test::Dates((y, m, 1), (y, m, last_day(y, m))), (None, [y]) => Test::Dates((*y, m, 1), (*y, m, last_day(*y, m))), _ => Test::Month(m) });
                    q.take(i, used);
                }
            } else if let Some(y) = year_at(&q, i) {
                span = Some(match i.checked_sub(1).map(|j| q.w[j].as_str()) { Some("since") => Test::Dates((y, 1, 1), (9999, 12, 31)), Some("after") => Test::Dates((y + 1, 1, 1), (9999, 12, 31)), Some("before") => Test::Dates((0, 1, 1), (y - 1, 12, 31)), _ => Test::Dates((y, 1, 1), (y, 12, 31)) });
                if i > 0 && q.is(i - 1, &["since", "after", "before"]) { q.take(i - 1, 1) }
                q.take(i, 1);
            }
        }
        a.only.extend(span.map(|s| (d, false, s)));
    }

    // top 5, the 3 biggest
    const BIG: &[&str] = &["highest", "biggest", "largest", "most", "max", "maximum", "top", "best", "expensive", "greatest"];
    const SMALL: &[&str] = &["lowest", "smallest", "least", "min", "minimum", "cheapest", "worst", "fewest"];
    let big = q.eat(BIG);
    let small = q.eat(SMALL);
    if big && small { return Err(String::new()) }
    let mut count = None;
    for i in 0..n {
        if q.used[i] { continue }
        if let Ok(v) = q.w[i].parse::<usize>() {
            let by_it = (i > 0 && q.is(i - 1, BIG) || q.is(i + 1, BIG) || i > 0 && q.is(i - 1, SMALL) || q.is(i + 1, SMALL)) && (1..=1000).contains(&v);
            if !by_it { return Err(String::new()) }
            count = Some(v);
            q.take(i, 1);
        }
    }
    let many = q.w.iter().zip(q.w.iter().skip(1)).any(|(a, b)| a == "how" && b == "many");
    let much = q.w.iter().zip(q.w.iter().skip(1)).any(|(a, b)| a == "how" && b == "much");
    let avg = q.eat(&["average", "mean", "avg"]);
    let sum = q.eat(&["total", "sum", "add", "up"]);
    let counted = q.eat(&["count", "number"]) || many;
    let distinct = q.eat(&["different", "unique", "distinct"]);
    let out = q.eat(&["spend", "spent", "spending", "expense"]);
    let inn = q.eat(&["earn", "earned", "income", "receive", "received", "deposit"]);
    let list = q.eat(&["list", "see"]);

    let num = said.iter().map(|s| s.1).find(|&c| t.cols[c].sort == Sort::Num && a.by.is_none_or(|b| b.0 != c) && !a.only.iter().any(|o| o.0 == c));
    let other = said.iter().map(|s| s.1).find(|&c| t.cols[c].sort != Sort::Num && a.by.is_none_or(|b| b.0 != c));
    let need = |c: Option<usize>| c.or_else(|| main_number(t)).ok_or_else(|| which(t));
    if distinct {
        a.op = if counted { Op::Distinct } else { Op::List };
        a.col = Some(other.or(a.by.map(|b| b.0)).or(num).ok_or_else(String::new)?);
        a.by = None;
        if a.op == Op::List { a.by = Some((a.col.unwrap(), Part::Whole)); a.op = Op::Count; a.col = None }
    } else if avg {
        a.op = Op::Avg;
        a.col = Some(need(num)?);
    } else if counted {
        a.op = Op::Count;
        // "how many units did we sell": the units are in a column, so they're added up
        if let Some(c) = num.filter(|_| many && !is_code(&t.cols[num.unwrap()])) { a.op = Op::Sum; a.col = Some(c) }
    } else if a.by.is_some() {
        a.op = Op::Sum;
        a.col = Some(need(num)?);
    } else if (big || small) && count.is_none() && !sum {
        a.op = if big { Op::Max } else { Op::Min };
        a.col = match (num, other) { (Some(c), _) => Some(c), (None, Some(c)) if t.cols[c].sort == Sort::Date => Some(c), _ => Some(need(None)?) };
    } else if big || small {
        // "top 5 customers": what each of them comes to
        a.col = Some(need(num)?);
        match other.filter(|&c| repeats(t, c)) { Some(c) => { a.by = Some((c, Part::Whole)); a.op = Op::Sum } None => a.op = Op::List }
    } else if sum || much || out || inn || num.is_some() && !list {
        a.op = Op::Sum;
        a.col = Some(need(num)?);
    } else if a.only.is_empty() {
        return Err(String::new());
    }
    if big || small {
        if a.by.is_some() || a.op == Op::List { a.top = Some((count.unwrap_or(1), big)) }
    }
    // "which month did I spend the most": without that, "which" alone isn't grouping
    if let (Some(_), None, false) = (a.by, a.top, q.w.iter().any(|w| ["by", "per", "each", "every", "monthly"].contains(&w.as_str()))) {
        if !distinct && a.op != Op::Count { a.by = None }
    }
    // money out is written with a minus in most bank files
    if let (true, Some(c)) = (out || inn, a.col) {
        let neg = t.rows.iter().any(|r| matches!(r[c], Cell::Num(v) if v < 0.0));
        if neg {
            a.only.push((c, false, if out { Test::Below0 } else { Test::Above0 }));
            a.flip = out;
        }
    }
    // a word that isn't a whole cell, but is in some: "amazon" in "AMAZON MKTPLACE 8841"
    for i in 0..n {
        if q.used[i] || FILLER.contains(&q.w[i].as_str()) || q.w[i].len() < 3 { continue }
        let word = q.w[i].clone();
        let c = (0..t.cols.len()).filter(|&c| t.cols[c].sort == Sort::Text).find(|&c| t.rows.iter().any(|r| words(&key(&r[c])).contains(&word)));
        let Some(c) = c else { continue };
        q.used[i] = true;
        a.only.push((c, false, Test::Has(word)));
    }
    if (0..n).any(|i| !q.used[i] && !FILLER.contains(&q.w[i].as_str()) && !["more", "les", "less"].contains(&q.w[i].as_str())) {
        return Err(String::new());
    }
    Ok(a)
}
pub fn today() -> Day {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear as i32, t.wMonth as u32, t.wDay as u32)
}
/// What's in the file, for someone who hasn't seen it: sheets, columns, the first rows.
pub fn outline(all: &[Table]) -> Value {
    all.iter().map(|t| serde_json::json!({
        "sheet": t.sheet, "rows": t.rows.len(),
        "columns": t.cols.iter().map(|c| serde_json::json!({ "name": c.name, "kind": match c.sort { Sort::Num => "number", Sort::Date => "date", Sort::Text => "text" } })).collect::<Vec<_>>(),
        "first_rows": t.rows.iter().take(3).map(|r| r.iter().zip(&t.cols).map(|(c, k)| show(c, k)).collect::<Vec<_>>()).collect::<Vec<_>>(),
    })).collect()
}
/// Questions this table can answer, made from its own columns: (short, the line).
pub fn ideas(t: &Table) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let low = |i: usize| t.cols[i].name.trim().to_lowercase();
    let cap = |s: String| { let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
    let n = main_number(t);
    // a column that sorts the rows into a handful of kinds
    let kinds = |i: usize| t.rows.iter().map(|r| key(&r[i])).filter(|k| !k.is_empty()).collect::<std::collections::HashSet<_>>().len();
    let group = (0..t.cols.len()).filter(|&i| t.cols[i].sort == Sort::Text).map(|i| (kinds(i), i)).filter(|k| k.0 > 1 && k.0 <= 40 && k.0 * 2 <= t.rows.len()).min().map(|k| k.1);
    let date = (0..t.cols.len()).find(|&i| t.cols[i].sort == Sort::Date);
    if let Some(n) = n {
        out.push((format!("Total {}", low(n)), format!("total {}", low(n))));
        if date.is_some() { out.push(("By month".into(), format!("total {} by month", low(n)))) }
        if let Some(g) = group { out.push((cap(format!("by {}", low(g))), format!("total {} by {}", low(n), low(g)))) }
    } else if let Some(g) = group {
        out.push((cap(format!("by {}", low(g))), format!("count by {}", low(g))));
    }
    // (a column name with odd words in it might not come out right: only what he does understand)
    out.retain(|(l, q)| l.chars().count() <= 26 && understand(q, t, (2026, 1, 1)).is_ok());
    out
}
fn repeats(t: &Table, c: usize) -> bool {
    let mut seen = std::collections::HashSet::new();
    t.rows.iter().any(|r| r[c] != Cell::Empty && !seen.insert(key(&r[c])))
}
fn which(t: &Table) -> String {
    let n: Vec<&str> = t.cols.iter().filter(|c| c.sort == Sort::Num && !is_code(c)).map(|c| c.name.as_str()).take(5).collect();
    if n.is_empty() { "There are no numbers in it to work with".into() } else { format!("Which numbers do you mean: {}?", n.join(", ")) }
}

/// What the model made of the question, with the column names and values checked against the table.
pub fn from_model(v: &Value, t: &Table) -> Option<Ask> {
    let col = |k: &str| v[k].as_str().and_then(|n| t.cols.iter().position(|c| c.name.eq_ignore_ascii_case(n.trim())));
    let op = match v["do"].as_str()? { "sum" => Op::Sum, "average" => Op::Avg, "max" => Op::Max, "min" => Op::Min, "count" => Op::Count, "list" => Op::List, _ => return None };
    let mut a = Ask { op, col: col("column"), by: col("by").map(|c| (c, if t.cols[c].sort == Sort::Date { Part::Month } else { Part::Whole })), only: vec![], top: v["top"].as_u64().map(|n| (n.clamp(1, 100) as usize, true)), flip: false };
    if let Some(c) = col("where") {
        let is = words(v["is"].as_str()?).join(" ");
        if is.is_empty() || !t.rows.iter().any(|r| words(&key(&r[c])).join(" ").contains(&is)) { return None }
        a.only.push((c, false, Test::Has(is)));
    }
    if matches!(op, Op::Sum | Op::Avg | Op::Max | Op::Min) {
        a.col = a.col.or_else(|| main_number(t));
        if t.cols[a.col?].sort != Sort::Num { return None }
    }
    (op != Op::List || !a.only.is_empty() || a.top.is_some() && a.col.is_some()).then_some(a)
}

// ------------------------------------------------------------------ the answer

#[derive(Debug, Clone, Serialize, serde::Deserialize, Default)]
pub struct Answer {
    /// "₹4,310.50"
    pub text: String,
    /// "Sum of Amount, Category is Food, 14 rows"
    pub how: String,
    pub heads: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

fn grouped(v: f64, d: usize) -> String {
    let s = format!("{:.*}", d, v.abs());
    let (w, f) = s.split_once('.').map_or((s.as_str(), ""), |x| x);
    let mut o = String::new();
    for (i, c) in w.chars().enumerate() {
        if i > 0 && (w.len() - i) % 3 == 0 { o.push(',') }
        o.push(c);
    }
    let zero = s.chars().all(|c| "0.".contains(c));
    format!("{}{o}{}{f}", if v < 0.0 && !zero { "-" } else { "" }, if f.is_empty() { "" } else { "." })
}
fn money(v: f64, c: &Col, more: bool) -> String {
    let mut d = c.decimals;
    if more && v.fract() != 0.0 { d = d.max(2) }
    if d == 1 && !c.mark.is_empty() && c.mark != "%" { d = 2 }
    let n = grouped(v, d);
    match c.mark.as_str() {
        "" => n,
        m if m == "%" || m.chars().count() > 1 || "€₽₫".contains(m) => format!("{n}{}{m}", if m == "%" { "" } else { " " }),
        m => match n.strip_prefix('-') { Some(r) => format!("-{m}{r}"), None => format!("{m}{n}") },
    }
}
fn show(c: &Cell, col: &Col) -> String {
    match c {
        Cell::Empty => String::new(),
        Cell::Num(v) => if is_code(col) { plain_num(*v) } else { money(*v, col, false) },
        Cell::Date(y, m, d) => format!("{d} {} {y}", &title(MONTHS[*m as usize - 1])[..3]),
        Cell::Text(t) => t.clone(),
    }
}
/// A cell as it goes into a form: "1.5", "3 Mar 2026", a code as it is.
pub fn cell_text(c: &Cell) -> String {
    match c {
        Cell::Empty => String::new(),
        Cell::Num(v) => plain_num(*v),
        Cell::Date(y, m, d) => format!("{y}-{m:02}-{d:02}"),
        Cell::Text(t) => t.trim().to_string(),
    }
}
fn title(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
fn passes(c: &Cell, t: &Test) -> bool {
    let n = |f: &dyn Fn(f64) -> bool| matches!(c, Cell::Num(v) if f(*v));
    match t {
        Test::Is(l) => l.contains(&key(c)),
        Test::Has(w) => { let k = words(&key(c)).join(" "); format!(" {k} ").contains(&format!(" {w} ")) }
        Test::Over(v) => n(&|x| x > *v),
        Test::Under(v) => n(&|x| x < *v),
        Test::AtLeast(v) => n(&|x| x >= *v),
        Test::AtMost(v) => n(&|x| x <= *v),
        Test::Below0 => n(&|x| x < 0.0),
        Test::Above0 => n(&|x| x > 0.0),
        Test::Dates(a, b) => matches!(c, Cell::Date(y, m, d) if (*y, *m, *d) >= *a && (*y, *m, *d) <= *b),
        Test::Month(k) => matches!(c, Cell::Date(_, m, _) if m == k),
    }
}
fn told(c: &Col, not: bool, t: &Test) -> String {
    let n = |v: &f64| money(*v, c, false);
    let day = |d: &Day| show(&Cell::Date(d.0, d.1, d.2), c);
    let is = if not { "isn't" } else { "is" };
    match t {
        Test::Is(l) => format!("{} {is} {}", c.name, l.iter().map(|x| title(x)).collect::<Vec<_>>().join(" or ")),
        Test::Has(w) => format!("{} {} “{w}”", c.name, if not { "without" } else { "with" }),
        Test::Over(v) => format!("{} over {}", c.name, n(v)),
        Test::Under(v) => format!("{} under {}", c.name, n(v)),
        Test::AtLeast(v) => format!("{} at least {}", c.name, n(v)),
        Test::AtMost(v) => format!("{} at most {}", c.name, n(v)),
        Test::Below0 => "money out only".into(),
        Test::Above0 => "money in only".into(),
        Test::Month(m) => format!("{} (every year)", title(MONTHS[*m as usize - 1])),
        Test::Dates(a, b) if a.0 == b.0 && a.1 == b.1 && a.2 == 1 && b.2 >= 28 => format!("{} {}", title(MONTHS[a.1 as usize - 1]), a.0),
        Test::Dates(a, b) if a.0 == b.0 && a.1 == 1 && a.2 == 1 && b.1 == 12 && b.2 == 31 => a.0.to_string(),
        Test::Dates(a, b) if b.0 == 9999 => format!("from {}", day(a)),
        Test::Dates(a, b) if a.0 == 0 => format!("up to {}", day(b)),
        Test::Dates(a, b) => format!("{} to {}", day(a), day(b)),
    }
}
/// Exact enough for cents however many there are.
fn add(v: &[f64]) -> f64 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for x in v {
        let t = s + x;
        c += if s.abs() >= x.abs() { (s - t) + x } else { (x - t) + s };
        s = t;
    }
    s + c
}

pub fn run(a: &Ask, t: &Table) -> Answer {
    let rows: Vec<&Vec<Cell>> = t.rows.iter().filter(|r| a.only.iter().all(|(c, not, x)| passes(&r[*c], x) != *not)).collect();
    let n = rows.len();
    let count = |n: usize| format!("{n} row{}", if n == 1 { "" } else { "s" });
    let mut how: Vec<String> = Vec::new();
    let nums = |rows: &[&Vec<Cell>], c: usize| -> Vec<f64> { rows.iter().filter_map(|r| match r[c] { Cell::Num(v) => Some(if a.flip { -v } else { v }), _ => None }).collect() };
    let label = match a.op { Op::Sum => "Sum of", Op::Avg => "Average of", Op::Max => "Highest", Op::Min => "Lowest", Op::Count => "Rows counted", Op::Distinct => "Different values of", Op::List => "" };
    if a.op == Op::Count { how.push(label.into()) } else if let (Some(c), false) = (a.col, label.is_empty()) { how.push(format!("{label} {}", t.cols[c].name)) }
    how.extend(a.only.iter().map(|(c, not, x)| told(&t.cols[*c], *not, x)));
    how.push(count(n));
    if let Some(c) = a.col {
        // cells that should be numbers and aren't: left out, and said
        let odd = rows.iter().filter(|r| t.cols[c].sort == Sort::Num && matches!(r[c], Cell::Text(_))).count();
        if odd > 0 { how.push(format!("{odd} without a number left out")) }
    }
    if t.totals > 0 { how.push("its own total line left out".into()) }
    let how = how.join(", ");
    let lines = |rows: &[&Vec<Cell>]| (t.cols.iter().map(|c| c.name.clone()).collect::<Vec<_>>(), rows.iter().map(|r| r.iter().zip(&t.cols).map(|(c, k)| show(c, k)).collect()).collect::<Vec<Vec<String>>>());
    if n == 0 {
        return Answer { text: "Nothing in it matches that".into(), how, ..Default::default() };
    }
    if let Some((b, part)) = a.by {
        // each group: how it's written, in what order it comes, its rows
        let mut g: Vec<(String, (i64, String), Vec<&Vec<Cell>>)> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for r in &rows {
            let (name, order) = match (&r[b], part) {
                (Cell::Date(y, _, _), Part::Year) => (y.to_string(), *y as i64),
                (Cell::Date(y, m, _), Part::Month) => (format!("{} {y}", &title(MONTHS[*m as usize - 1])[..3]), *y as i64 * 12 + *m as i64),
                (Cell::Date(y, m, d), Part::Weekday) => { let w = weekday(*y, *m, *d); (["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][w].into(), w as i64) }
                (Cell::Date(y, m, d), _) => (show(&r[b], &t.cols[b]), *y as i64 * 400 + *m as i64 * 32 + *d as i64),
                (Cell::Empty, _) => ("(empty)".into(), i64::MAX),
                (c, _) => (show(c, &t.cols[b]), 0),
            };
            let k = name.to_lowercase();
            let i = *at.entry(k.clone()).or_insert_with(|| { g.push((name, (order, k), vec![])); g.len() - 1 });
            g[i].2.push(r);
        }
        let mut v: Vec<(String, (i64, String), f64)> = g.into_iter().map(|(name, o, rows)| {
            let x = match (a.op, a.col) { (Op::Count, _) | (_, None) => rows.len() as f64, (Op::Avg, Some(c)) => { let x = nums(&rows, c); add(&x) / x.len().max(1) as f64 } (Op::Max, Some(c)) => nums(&rows, c).into_iter().fold(f64::MIN, f64::max), (Op::Min, Some(c)) => nums(&rows, c).into_iter().fold(f64::MAX, f64::min), (_, Some(c)) => add(&nums(&rows, c)) };
            (name, o, x)
        }).collect();
        let by_size = a.top.is_some() || part == Part::Whole && t.cols[b].sort != Sort::Date;
        if by_size { let down = a.top.is_none_or(|x| x.1); v.sort_by(|x, y| if down { y.2.total_cmp(&x.2) } else { x.2.total_cmp(&y.2) }.then(x.1.cmp(&y.1))) } else { v.sort_by(|x, y| x.1.cmp(&y.1)) }
        let all = v.len();
        let tie = a.top.is_some_and(|(k, _)| v.len() > k && v[k].2 == v[k - 1].2);
        if let Some((k, _)) = a.top { v.truncate(k) }
        let f = |x: f64| match a.col { Some(c) if a.op != Op::Count => money(x, &t.cols[c], a.op == Op::Avg), _ => grouped(x, 0) };
        let what = match part { Part::Month => "month".into(), Part::Year => "year".into(), Part::Weekday => "weekday".into(), _ => t.cols[b].name.clone() };
        let text = if v.len() == 1 { format!("{}: {}", v[0].0, f(v[0].2)) } else if a.top.is_some() { format!("Top {} of {all} by {}", v.len(), a.col.filter(|_| a.op != Op::Count).map_or("rows", |c| t.cols[c].name.as_str())) } else {
            match a.op {
                Op::Sum => format!("{} in all", f(add(&v.iter().map(|x| x.2).collect::<Vec<_>>()))),
                Op::Count => format!("{} in all", count(n)),
                _ => { let m = v.iter().max_by(|x, y| x.2.total_cmp(&y.2)).unwrap(); format!("Highest: {}, {}", m.0, f(m.2)) }
            }
        };
        return Answer { text, how: format!("{how}, by {what}{}", if tie { ", the next one is just as much" } else { "" }), heads: vec![what, a.col.filter(|_| a.op != Op::Count).map_or("Rows".into(), |c| t.cols[c].name.clone())], rows: v.into_iter().map(|x| { let y = f(x.2); vec![x.0, y] }).collect() };
    }
    match (a.op, a.col) {
        (Op::Count, _) => Answer { text: grouped(n as f64, 0), how, ..Default::default() },
        (Op::Distinct, Some(c)) => { let s: std::collections::HashSet<String> = rows.iter().map(|r| key(&r[c])).filter(|k| !k.is_empty()).collect(); Answer { text: grouped(s.len() as f64, 0), how, ..Default::default() } }
        (Op::Sum | Op::Avg, Some(c)) => {
            let v = nums(&rows, c);
            if v.is_empty() { return Answer { text: "There are no numbers in those rows".into(), how, ..Default::default() } }
            let s = add(&v);
            Answer { text: if a.op == Op::Avg { money(s / v.len() as f64, &t.cols[c], true) } else { money(s, &t.cols[c], false) }, how, ..Default::default() }
        }
        (Op::Max | Op::Min, Some(c)) => {
            let val = |r: &Vec<Cell>| match &r[c] { Cell::Num(v) => Some(if a.flip { -*v } else { *v }), Cell::Date(y, m, d) => Some((*y as f64) * 400.0 + *m as f64 * 32.0 + *d as f64), _ => None };
            let mut r: Vec<&Vec<Cell>> = rows.iter().copied().filter(|r| val(r).is_some()).collect();
            if r.is_empty() { return Answer { text: "There are no numbers in those rows".into(), how, ..Default::default() } }
            r.sort_by(|x, y| if a.op == Op::Max { val(y).unwrap().total_cmp(&val(x).unwrap()) } else { val(x).unwrap().total_cmp(&val(y).unwrap()) });
            let best = val(r[0]);
            let same = r.iter().take_while(|x| val(x) == best).count();
            let (heads, l) = lines(&r[..same.min(20)]);
            Answer { text: if a.flip { money(best.unwrap(), &t.cols[c], false) } else { show(&r[0][c], &t.cols[c]) }, how: if same > 1 { format!("{how}, {same} of them") } else { how }, heads, rows: l }
        }
        _ => {
            let mut r = rows.clone();
            if let (Some((k, down)), Some(c)) = (a.top, a.col) {
                let val = |r: &Vec<Cell>| match r[c] { Cell::Num(v) => if a.flip { -v } else { v }, _ => if down { f64::MIN } else { f64::MAX } };
                r.sort_by(|x, y| if down { val(y).total_cmp(&val(x)) } else { val(x).total_cmp(&val(y)) });
                r.truncate(k);
            }
            let (heads, l) = lines(&r);
            Answer { text: count(l.len()), how, heads, rows: l }
        }
    }
}
/// 0: Monday.
fn weekday(y: i32, m: u32, d: u32) -> usize {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y2 = if m < 3 { y - 1 } else { y };
    ((y2 + y2 / 4 - y2 / 100 + y2 / 400 + t[m as usize - 1] + d as i32 + 6).rem_euclid(7)) as usize
}

/// The rows of an answer as a CSV Excel opens right in any language.
pub fn to_csv(a: &Answer) -> String {
    let cell = |c: &String| {
        // (a cell that starts like a formula stays text)
        let c = if c.starts_with(['=', '@', '\t']) || c.starts_with(['+', '-']) && number(c, None).is_none() { format!("'{c}") } else { c.clone() };
        if c.contains(['"', ',', ';', '\n']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c }
    };
    let line = |r: &Vec<String>| r.iter().map(cell).collect::<Vec<_>>().join(",");
    format!("\u{feff}{}\r\n{}\r\n", line(&a.heads), a.rows.iter().map(line).collect::<Vec<_>>().join("\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    const TODAY: Day = (2026, 12, 24);
    fn t(s: &str) -> Table {
        table("t".into(), csv(s)).unwrap()
    }
    fn bank() -> Table {
        t("My bank export\nDate,Description,Category,Amount\n2026-02-27,Lidl,Food,-20.10\n2026-03-02,AMAZON MKTPLACE 8841,Shopping,-49.99\n2026-03-05,Lidl,Food,-31.45\n2026-03-09,Café Luna,Food,-8.55\n2026-03-28,Salary ACME,Income,\"2,500.00\"\n2026-04-02,Rent April,Housing,-900.00\nTotal,,,1489.91\n")
    }
    fn ans(q: &str, t: &Table) -> String {
        match understand(q, t, TODAY) { Ok(a) => { let r = run(&a, t); format!("{} | {}", r.text, r.rows.iter().map(|r| r.join(" ")).collect::<Vec<_>>().join("; ")) } Err(e) => format!("?{e}") }
    }

    #[test]
    fn a_bank_file() {
        let b = bank();
        assert_eq!((b.cols.len(), b.rows.len(), b.totals), (4, 6, 1), "title and total line left out");
        for (q, want) in [
            ("How much did I spend on food in March?", "40.00 | "),
            ("how much did i spend", "1,010.09 | "),
            ("show me everything over 100 in it", "1 row | 28 Mar 2026 Salary ACME Income 2,500.00"),
            ("total spent on amazon", "49.99 | "),
            ("how much did I spend last month", "Nothing in it matches that | "),
            ("how many times did I go to Lidl?", "2 | "),
            ("total by category", "1,489.91 in all | Income 2,500.00; Shopping -49.99; Food -60.10; Housing -900.00"),
            ("spending by month", "1,010.09 in all | Feb 2026 20.10; Mar 2026 89.99; Apr 2026 900.00"),
            ("which category did I spend the most on?", "Housing: 900.00 | Housing 900.00"),
            ("average amount for food", "-20.03 | "),
            ("how much did I earn in 2026", "2,500.00 | "),
            ("spent on food or shopping since march", "89.99 | "),
            ("how much did I spend from february to march", "110.09 | "),
            ("how many different categories are there", "4 | "),
        ] {
            assert_eq!(ans(q, &b), want, "{q}");
        }
        // what it doesn't know, it doesn't answer
        for q in ["how much did I spend on crypto", "forecast next year", "how much did I spend on food in march 2025 compared to 2026", "is this normal", "how much is 5", ""] {
            assert!(ans(q, &b).starts_with('?'), "{q}: {}", ans(q, &b));
        }
    }

    #[test]
    fn a_sales_sheet() {
        let s = t("Order ID;Customer;City;Units;Unit Price;Revenue;Order Date\n001;Ann Lee;Berlin;3;10,00 €;30,00 €;13.01.2026\n002;Bo;New York;1;1.250,50 €;1.250,50 €;02.02.2026\n003;Ann Lee;Berlin;2;99,95 €;199,90 €;03.02.2026\n004;Cy;York;10;1,10 €;11,00 €;28.02.2026\n");
        for (q, want) in [
            ("total revenue", "1,491.40 € | "),
            ("revenue in berlin", "229.90 € | "),
            ("revenue in New York", "1,250.50 € | "),
            ("how many units did we sell", "?"),
            ("how many units", "16 | "),
            ("top 2 customers", "Top 2 of 3 by Revenue | Bo 1,250.50 €; Ann Lee 229.90 €"),
            ("average unit price", "340.39 € | "),
            ("how many orders over 100", "2 | "),
            ("how many rows with revenue over 100", "2 | "),
            ("highest revenue", "1,250.50 € | 002 Bo New York 1 1,250.50 € 1,250.50 € 2 Feb 2026"),
            ("which customer has the highest revenue", "Bo: 1,250.50 € | Bo 1,250.50 €"),
            ("revenue by month", "1,491.40 € in all | Jan 2026 30.00 €; Feb 2026 1,461.40 €"),
            ("list everything that isn't nice in Berlin", "?"),
            ("list all in berlin", "2 rows | 001 Ann Lee Berlin 3 10.00 € 30.00 € 13 Jan 2026; 003 Ann Lee Berlin 2 99.95 € 199.90 € 3 Feb 2026"),
            ("revenue not in berlin", "1,261.50 € | "),
        ] {
            let got = ans(q, &s);
            assert!(if want == "?" { got.starts_with('?') } else { got == want }, "{q}: {got}");
        }
    }

    #[test]
    fn ideas_from_its_own_columns() {
        let p = std::env::temp_dir().join(format!("deskbud-ideas-{}.csv", std::process::id()));
        std::fs::write(&p, "Date,Shop,Category,Amount\n2026-03-01,A,Food,12.50\n2026-03-04,B,Food,7.50\n2026-04-01,C,Rent,900\n2026-04-03,D,Rent,1\n").unwrap();
        let t = load(&p).unwrap();
        assert_eq!(ideas(&t[0]).iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Total amount", "By month", "By category"]);
        std::fs::remove_file(&p).unwrap();
    }
    #[test]
    fn odd_cells() {
        assert_eq!(["$1,234.50", "(12.00)", "-5", "₹1,20,000", "12%", "1.5", "Rs. 40", "1 234"].map(|x| number(x, None)), [Some(1234.5), Some(-12.0), Some(-5.0), Some(120_000.0), Some(12.0), Some(1.5), Some(40.0), Some(1234.0)]);
        assert_eq!(["2026.12.24", "192.168.0.1", "A12", "", "1,2,3", "12 apples"].map(|x| number(x, None)), [None; 6]);
        assert_eq!(number("1.234,50 €", Some(true)), Some(1234.5));
        assert_eq!([date_bits("24/12/2026"), date_bits("2026-12-24T10:00:00Z"), date_bits("Mar 3, 2026"), date_bits("3 March 2026"), date_bits("1.2.3"), date_bits("10:30:00")], [Some([24, 12, 2026]), Some([2026, 12, 24]), Some([2026, 3, 3]), Some([2026, 3, 3]), None, None]);
        // months first, because one of them can only be that
        let us = t("When,Cost\n03/04/2026,1\n03/25/2026,2\n04/01/2026,4\n");
        assert_eq!(ans("cost in march", &us), "3 | ");
        // codes aren't sums; ten cents ten times is one
        let z = t(&format!("Zip,Price\n{}", "01234,0.10\n".repeat(10)));
        assert_eq!(z.cols[0].sort, Sort::Text);
        assert_eq!(ans("total", &z), "1.00 | ");
        assert_eq!((weekday(2026, 12, 24), weekday(2024, 2, 29)), (3, 3));
        let q = t("Name,Note\n\"Smith, J\",\"said \"\"hi\"\"\nthere\"\nB,c\n");
        assert_eq!(q.rows[0], [Cell::Text("Smith, J".into()), Cell::Text("said \"hi\"\nthere".into())]);
        assert!(to_csv(&Answer { heads: vec!["a".into()], rows: vec![vec!["=cmd()".into()], vec!["-5.00".into()]], ..Default::default() }).contains("'=cmd()\r\n-5.00"));
        assert!(which(&t("A Net,B Net,C\n1,2,x\n")).starts_with("Which numbers"));
    }

    #[test]
    fn the_models_reading_is_checked() {
        let b = bank();
        let m = |s: &str| from_model(&serde_json::from_str(s).unwrap(), &b).map(|a| run(&a, &b).text);
        assert_eq!(m(r#"{"do":"sum","column":"Amount","where":"Category","is":"Food"}"#).unwrap(), "-60.10");
        assert_eq!(m(r#"{"do":"sum","column":"Amount","where":"Category","is":"Travel"}"#), None, "nothing in the table is that");
        assert_eq!(m(r#"{"do":"sum","column":"Description"}"#), None);
        assert_eq!(m(r#"{"do":"no"}"#), None);
    }
}
