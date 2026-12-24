//! Smart clipboard: what you just copied, recognised, so the buddy can say something useful about it.
//!   • a JWT: when it expires (only its algorithm and times leave this file, never the token)
//!   • a Unix timestamp (seconds or ms) or an ISO time with a zone: as your local time
//!   • a colour (#hex, rgb()): a swatch and the other notations
//!   • JSON: prettify or minify
//!   • URL-encoded text (%20…): decoded
//! The UI (src/services/insight.ts) words it; `transform` does Prettify / Minify / Decode on the
//! clipboard itself, so the full text never has to cross to the web side.

use serde::Serialize;

#[derive(Serialize, Debug, PartialEq, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Insight {
    /// times in seconds since 1970, as the token says them
    Jwt { alg: String, iat: Option<i64>, exp: Option<i64>, nbf: Option<i64> },
    /// ms since 1970 (UTC); `from`: "seconds" | "milliseconds" | "iso"
    Time { ms: i64, from: String },
    Color { r: u8, g: u8, b: u8, a: f32, from: String },
    /// `pretty`: it already has line breaks · `items`: keys of an object or entries of an array
    Json { pretty: bool, array: bool, items: usize, bytes: usize },
    /// the start of the decoded text (it's what you copied, decoded: shown in the bubble)
    UrlEncoded { preview: String, escapes: usize },
}

/// What this copy is, if it's one of the kinds above. `secret`: it looks like a credential, so only a
/// JWT's times may come out of it (and nothing else is looked at).
pub fn analyze(text: &str, secret: bool) -> Option<Insight> {
    let t = text.trim();
    if t.is_empty() || t.len() > 200_000 {
        return None;
    }
    if let Some(j) = jwt(t) {
        return Some(j);
    }
    if secret {
        return None;
    }
    time(t).or_else(|| color(t)).or_else(|| json(t)).or_else(|| url_encoded(t))
}

// ------------------------------------------------------------------ JWT

fn jwt(t: &str) -> Option<Insight> {
    let t = t.strip_prefix("Bearer ").unwrap_or(t);
    let parts: Vec<&str> = t.split('.').collect();
    if parts.len() != 3 || !t.starts_with("eyJ") || t.contains(char::is_whitespace) {
        return None;
    }
    let header: serde_json::Value = serde_json::from_slice(&b64(parts[0])?).ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&b64(parts[1])?).ok()?;
    let alg = header.get("alg")?.as_str()?.chars().take(16).collect();
    let n = |k: &str| claims.get(k).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)));
    Some(Insight::Jwt { alg, iat: n("iat"), exp: n("exp"), nbf: n("nbf") })
}

/// base64 or base64url, padding optional
pub fn b64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

// ------------------------------------------------------------------ times

/// 2001-09-09 … 2100-01-01: a 10-digit number in this range is almost surely a Unix time
const S_MIN: i64 = 1_000_000_000;
const S_MAX: i64 = 4_102_444_800;

fn time(t: &str) -> Option<Insight> {
    if t.bytes().all(|b| b.is_ascii_digit()) {
        let n: i64 = t.parse().ok()?;
        return match t.len() {
            10 if (S_MIN..S_MAX).contains(&n) => Some(Insight::Time { ms: n * 1000, from: "seconds".into() }),
            13 if (S_MIN * 1000..S_MAX * 1000).contains(&n) => Some(Insight::Time { ms: n, from: "milliseconds".into() }),
            _ => None,
        };
    }
    iso(t).map(|ms| Insight::Time { ms, from: "iso".into() })
}

/// "2026-12-08T09:03:00Z", "2026-12-08 09:03:00.123+05:30": only with a zone (a bare time is already local)
pub fn iso(t: &str) -> Option<i64> {
    let b = t.as_bytes();
    if !(20..=35).contains(&b.len()) {
        return None;
    }
    let num = |a: usize, n: usize| -> Option<i64> {
        let s = t.get(a..a + n)?;
        s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse().ok()).flatten()
    };
    let (y, mo, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    if b[4] != b'-' || b[7] != b'-' || !(b[10] == b'T' || b[10] == b' ') || b[13] != b':' {
        return None;
    }
    let (h, mi) = (num(11, 2)?, num(14, 2)?);
    let mut i = 16;
    let mut s = 0;
    let mut frac = 0i64;
    if b.get(i) == Some(&b':') {
        s = num(i + 1, 2)?;
        i += 3;
        if b.get(i) == Some(&b'.') {
            let start = i + 1;
            i = start;
            while b.get(i).is_some_and(|c| c.is_ascii_digit()) {
                i += 1;
            }
            let digits = t.get(start..i)?;
            if digits.is_empty() {
                return None;
            }
            frac = format!("{:0<3}", &digits[..digits.len().min(3)]).parse().ok()?;
        }
    }
    let off_min = match t.get(i..)? {
        "Z" | "z" => 0,
        z if z.len() == 6 && (z.starts_with('+') || z.starts_with('-')) && &z[3..4] == ":" => {
            let v = z[1..3].parse::<i64>().ok()? * 60 + z[4..6].parse::<i64>().ok()?;
            if z.starts_with('-') { -v } else { v }
        }
        _ => return None,
    };
    if !(1970..=2100).contains(&y) || !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    let days = days_from_civil(y, mo, d);
    Some(((days * 86_400 + h * 3600 + mi * 60 + s - off_min * 60) * 1000) + frac)
}

/// days since 1970-01-01 (Howard Hinnant's algorithm)
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

// ------------------------------------------------------------------ colours

fn color(t: &str) -> Option<Insight> {
    let l = t.to_ascii_lowercase();
    if let Some(h) = l.strip_prefix('#') {
        if !matches!(h.len(), 3 | 4 | 6 | 8) || !h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let x = |i: usize, n: usize| -> u8 {
            let v = u8::from_str_radix(&h[i..i + n], 16).unwrap_or(0);
            if n == 1 { v * 17 } else { v }
        };
        let n = if h.len() <= 4 { 1 } else { 2 };
        let a = if h.len() == 4 || h.len() == 8 { x(3 * n, n) as f32 / 255.0 } else { 1.0 };
        return Some(Insight::Color { r: x(0, n), g: x(n, n), b: x(2 * n, n), a: (a * 100.0).round() / 100.0, from: "hex".into() });
    }
    let inner = l.strip_prefix("rgba(").or_else(|| l.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split([',', ' ', '/']).filter(|s| !s.is_empty()).collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let c = |s: &str| -> Option<u8> { s.parse::<f32>().ok().filter(|v| (0.0..=255.0).contains(v)).map(|v| v.round() as u8) };
    let a = match parts.get(3) {
        Some(s) if s.ends_with('%') => s.trim_end_matches('%').parse::<f32>().ok()? / 100.0,
        Some(s) => s.parse::<f32>().ok()?,
        None => 1.0,
    };
    if !(0.0..=1.0).contains(&a) {
        return None;
    }
    Some(Insight::Color { r: c(parts[0])?, g: c(parts[1])?, b: c(parts[2])?, a, from: "rgb".into() })
}

// ------------------------------------------------------------------ JSON

fn json(t: &str) -> Option<Insight> {
    if t.len() < 30 || !((t.starts_with('{') && t.ends_with('}')) || (t.starts_with('[') && t.ends_with(']'))) {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(t).ok()?;
    let (array, items) = match &v {
        serde_json::Value::Object(o) => (false, o.len()),
        serde_json::Value::Array(a) => (true, a.len()),
        _ => return None,
    };
    Some(Insight::Json { pretty: t.contains('\n'), array, items, bytes: t.len() })
}

// ------------------------------------------------------------------ URL-encoded

fn url_encoded(t: &str) -> Option<Insight> {
    if t.len() > 8192 {
        return None;
    }
    let escapes = t.as_bytes().windows(3).filter(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit()).count();
    if escapes < 3 {
        return None;
    }
    let d = url_decode(t)?;
    if d == t {
        return None;
    }
    Some(Insight::UrlEncoded { preview: d.chars().take(160).collect(), escapes })
}

/// %XX → bytes (and + → space in the query part), as UTF-8
pub fn url_decode(t: &str) -> Option<String> {
    let b = t.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let query = t.find('?').unwrap_or(usize::MAX);
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 3 <= b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() => {
                out.push(u8::from_str_radix(&t[i + 1..i + 3], 16).ok()?);
                i += 3;
            }
            b'+' if i > query => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

// ------------------------------------------------------------------ actions on the clipboard

/// "pretty" · "minify" · "decode": the clipboard's text, transformed. None if it doesn't apply any more.
pub fn transform(text: &str, op: &str) -> Option<String> {
    let t = text.trim();
    match op {
        "pretty" | "minify" => {
            // must be valid JSON, but the output keeps your key order and number spellings exactly
            serde_json::from_str::<serde::de::IgnoredAny>(t).ok()?;
            Some(reformat(t, op == "pretty"))
        }
        "decode" => url_decode(t),
        _ => None,
    }
}

/// Re-spaces valid JSON: two-space indents (`pretty`) or none. Only whitespace outside strings changes.
fn reformat(t: &str, pretty: bool) -> String {
    let mut out = String::with_capacity(t.len() * if pretty { 2 } else { 1 });
    let (mut depth, mut in_str, mut esc) = (0usize, false, false);
    let mut chars = t.chars().peekable();
    let nl = |out: &mut String, depth: usize| {
        out.push('\n');
        for _ in 0..depth {
            out.push_str("  ");
        }
    };
    while let Some(c) = chars.next() {
        if in_str {
            out.push(c);
            if esc { esc = false } else if c == '\\' { esc = true } else if c == '"' { in_str = false }
            continue;
        }
        match c {
            '"' => { in_str = true; out.push(c); }
            c if c.is_whitespace() => {}
            '{' | '[' => {
                out.push(c);
                // skip whitespace to see if it's empty: {} and [] stay on one line
                while chars.peek().is_some_and(|n| n.is_whitespace()) { chars.next(); }
                if matches!(chars.peek(), Some('}') | Some(']')) {
                    out.push(chars.next().unwrap());
                } else {
                    depth += 1;
                    if pretty { nl(&mut out, depth); }
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                if pretty { nl(&mut out, depth); }
                out.push(c);
            }
            ',' => { out.push(c); if pretty { nl(&mut out, depth); } }
            ':' => { out.push(':'); if pretty { out.push(' '); } }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // assembled at runtime so secret scanners don't flag the source
    fn token(header: &str, claims: &str) -> String {
        let enc = |s: &str| {
            const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
            let b = s.as_bytes();
            let mut o = String::new();
            for ch in b.chunks(3) {
                let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
                for k in 0..=ch.len() {
                    o.push(A[(n >> (18 - 6 * k) & 63) as usize] as char);
                }
            }
            o
        };
        format!("{}.{}.{}", enc(header), enc(claims), "c2lnbmF0dXJlLWJ5dGVzLWhlcmU")
    }

    #[test]
    fn jwt_times_only() {
        let t = token(r#"{"alg":"HS256","typ":"JWT"}"#, r#"{"sub":"someone","iat":1796700000,"exp":1796703600}"#);
        assert_eq!(analyze(&t, true), Some(Insight::Jwt { alg: "HS256".into(), iat: Some(1796700000), exp: Some(1796703600), nbf: None }));
        assert!(matches!(analyze(&format!("Bearer {t}"), true), Some(Insight::Jwt { .. })));
        assert_eq!(analyze("eyJhbGciOi.not-a.token", true), None);
    }

    #[test]
    fn secrets_say_nothing_else() {
        assert_eq!(analyze("1796700000", true), None);
        assert_eq!(analyze("#ff8800", true), None);
    }

    #[test]
    fn unix_and_iso_times() {
        assert_eq!(analyze("1796700000", false), Some(Insight::Time { ms: 1_796_700_000_000, from: "seconds".into() }));
        assert_eq!(analyze(" 1796700000123 ", false), Some(Insight::Time { ms: 1_796_700_000_123, from: "milliseconds".into() }));
        assert_eq!(analyze("12345", false), None);
        assert_eq!(analyze("9999999999", false), None, "year 2286: not a timestamp");
        assert_eq!(iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(iso("2026-12-08T09:03:00Z"), Some(1_796_720_580_000));
        assert_eq!(iso("2026-12-08 14:33:00.5+05:30"), Some(1_796_720_580_500));
        assert_eq!(iso("2026-12-08T09:03:00"), None, "no zone: already local");
        assert_eq!(iso("2026-13-08T09:03:00Z"), None);
    }

    #[test]
    fn colours() {
        assert_eq!(analyze("#FF8800", false), Some(Insight::Color { r: 255, g: 136, b: 0, a: 1.0, from: "hex".into() }));
        assert_eq!(analyze("#f80", false), Some(Insight::Color { r: 255, g: 136, b: 0, a: 1.0, from: "hex".into() }));
        assert_eq!(analyze("#ff880080", false), Some(Insight::Color { r: 255, g: 136, b: 0, a: 0.5, from: "hex".into() }));
        assert_eq!(analyze("rgba(10, 20, 30, 0.25)", false), Some(Insight::Color { r: 10, g: 20, b: 30, a: 0.25, from: "rgb".into() }));
        assert_eq!(analyze("rgb(10 20 30 / 50%)", false), Some(Insight::Color { r: 10, g: 20, b: 30, a: 0.5, from: "rgb".into() }));
        assert_eq!(analyze("#12", false), None);
        assert_eq!(analyze("#hashtag", false), None);
    }

    #[test]
    fn json_and_transforms() {
        let j = r#"{"name":"deskbud","tags":["a","b"],"n":3}"#;
        assert_eq!(analyze(j, false), Some(Insight::Json { pretty: false, array: false, items: 3, bytes: j.len() }));
        let p = transform(j, "pretty").unwrap();
        assert!(p.contains("\n  \"name\""));
        assert!(matches!(analyze(&p, false), Some(Insight::Json { pretty: true, .. })));
        assert_eq!(transform(&p, "minify").unwrap(), j);
        // key order, number spellings, empty containers and escaped quotes survive
        let k = r#"{"z":1e5,"a":{},"s":"say \"hi\", ok: [x]","l":[ ]}"#;
        assert_eq!(transform(k, "pretty").unwrap(), r#"{
  "z": 1e5,
  "a": {},
  "s": "say \"hi\", ok: [x]",
  "l": []
}"#);
        assert_eq!(transform(&transform(k, "pretty").unwrap(), "minify").unwrap(), r#"{"z":1e5,"a":{},"s":"say \"hi\", ok: [x]","l":[]}"#);
        assert_eq!(analyze("{not json at all, really not json}", false), None);
        assert_eq!(analyze("[1,2]", false), None, "too short to bother");
    }

    #[test]
    fn url_encoded_text() {
        let u = "https://x.com/cb?redirect_uri=https%3A%2F%2Fapp.example%2Fhome%3Fa%3D1&q=hello+world";
        let Some(Insight::UrlEncoded { preview, escapes }) = analyze(u, false) else { panic!("not decoded") };
        assert_eq!(preview, "https://x.com/cb?redirect_uri=https://app.example/home?a=1&q=hello world");
        assert_eq!(escapes, 6);
        assert_eq!(analyze("100% sure, 50% maybe", false), None);
        assert_eq!(transform("a%20b%20c%20d", "decode").unwrap(), "a b c d");
        assert_eq!(url_decode("a%20b%3D").as_deref(), Some("a b="));
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("jwt", |t| { let _ = jwt(t); }),
            ("b64", |t| { let _ = b64(t); }),
            ("time", |t| { let _ = time(t); }),
            ("iso", |t| { let _ = iso(t); }),
            ("color", |t| { let _ = color(t); }),
            ("json", |t| { let _ = json(t); }),
            ("url_encoded", |t| { let _ = url_encoded(t); }),
            ("url_decode", |t| { let _ = url_decode(t); }),
            ("analyze", |t| { let _ = analyze(t, false); for op in ["pretty", "minify", "decode"] { let _ = transform(t, op); } let _ = reformat(t, true); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
