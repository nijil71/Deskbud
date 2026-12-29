//! Plan usage, estimated from Claude Code's own session logs: the fallback when the status line
//! (the real numbers, see cc.rs) isn't available, e.g. in the VS Code panel, which doesn't run it.
//!
//! The same method as the popular `ccusage` tool: every reply in ~/.claude/projects/**/*.jsonl
//! records its token usage and time; replies are grouped into 5-hour windows the way the limit
//! works (a window starts at the hour of your first message after the previous one ended), so we
//! know when the current window started and when it resets. How *full* it is can't be known (the
//! logs don't contain your plan's limit), so we compare it with your busiest window of the past
//! week instead, and say so.
//!
//! Only timestamps and token counts are read, never your prompts or Claude's replies. Files are
//! read incrementally (only what was appended since the last look), so checking every minute is cheap.
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use crate::sync::Mutex;
use std::time::{Duration, SystemTime};

const WINDOW_MS: i64 = 5 * 3600 * 1000;
const HISTORY_MS: i64 = 7 * 24 * 3600 * 1000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub ts: i64, // epoch ms
    pub tokens: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Estimate {
    /// a 5-hour window is running right now
    pub active: bool,
    pub started_at: i64,
    pub resets_at: i64,
    pub tokens: u64,
    /// the busiest earlier window in the past week (0 = no history yet)
    pub busiest: u64,
    /// this window as a share of the busiest one (can pass 100)
    pub pct: Option<f64>,
}

/// "2026-12-01T10:17:25.389Z" → epoch ms (UTC; offsets other than Z are applied too).
pub fn parse_ts(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let n = |a: usize, l: usize| s.get(a..a + l)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 2)?, n(8, 2)?, n(11, 2)?, n(14, 2)?, n(17, 2)?);
    let mut ms = 0;
    let mut i = 19;
    if b.get(19) == Some(&b'.') {
        let frac: String = s[20..].chars().take_while(|c| c.is_ascii_digit()).collect();
        i = 20 + frac.len();
        ms = format!("{frac:0<3}")[..3].parse::<i64>().unwrap_or(0);
    }
    let offset = match s.get(i..) {
        Some("Z") | Some("") | None => 0,
        Some(o) if o.len() >= 6 && (o.starts_with('+') || o.starts_with('-')) => {
            let sign = if o.starts_with('-') { -1 } else { 1 };
            sign * (o.get(1..3)?.parse::<i64>().ok()? * 60 + o.get(4..6)?.parse::<i64>().ok()?) * 60_000
        }
        _ => 0,
    };
    // days from civil (Howard Hinnant)
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 24 + h) * 60 + mi) * 60_000 + se * 1000 + ms - offset)
}

/// One log line → (dedupe key, entry) for replies that carry token usage.
pub fn entry_from(line: &str) -> Option<(String, Entry)> {
    // cheap pre-check: most lines are tool output, prompts, etc.
    if !line.contains("\"usage\"") || !line.contains("\"assistant\"") {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    if v["type"] != "assistant" {
        return None;
    }
    let u = &v["message"]["usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    // cache reads are cheap and re-count the same context every turn: weigh them lightly
    let tokens = n("input_tokens") + n("output_tokens") + n("cache_creation_input_tokens") + n("cache_read_input_tokens") / 10;
    if tokens == 0 {
        return None;
    }
    let ts = parse_ts(v["timestamp"].as_str()?)?;
    // streaming writes the same reply more than once: count each message once
    let key = format!("{}:{}", v["message"]["id"].as_str().unwrap_or(""), v["requestId"].as_str().unwrap_or(""));
    Some((key, Entry { ts, tokens }))
}

/// Group into 5-hour windows and describe the one running at `now`.
pub fn estimate(mut entries: Vec<Entry>, now: i64) -> Estimate {
    entries.retain(|e| now - e.ts <= HISTORY_MS && e.ts <= now + 60_000);
    entries.sort_by_key(|e| e.ts);
    let mut blocks: Vec<(i64, u64)> = Vec::new(); // (start, tokens)
    for e in entries {
        match blocks.last_mut() {
            Some((start, tokens)) if e.ts < *start + WINDOW_MS => *tokens += e.tokens,
            _ => blocks.push((e.ts - e.ts.rem_euclid(3_600_000), e.tokens)),
        }
    }
    let Some(&(start, tokens)) = blocks.last() else { return Estimate::default() };
    let active = now < start + WINDOW_MS;
    let earlier = if active { &blocks[..blocks.len() - 1] } else { &blocks[..] };
    let busiest = earlier.iter().map(|b| b.1).max().unwrap_or(0);
    if !active {
        return Estimate { busiest, ..Default::default() };
    }
    Estimate {
        active,
        started_at: start,
        resets_at: start + WINDOW_MS,
        tokens,
        busiest,
        pct: (busiest > 0).then(|| tokens as f64 * 100.0 / busiest as f64),
    }
}

// ---------------------------------------------------------------- reading the logs, incrementally

#[derive(Default)]
struct FileState {
    offset: u64,
    entries: Vec<(String, Entry)>,
}

static CACHE: Mutex<Option<HashMap<PathBuf, FileState>>> = Mutex::new(None);

fn log_files(root: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    let cutoff = SystemTime::now() - Duration::from_millis(HISTORY_MS as u64);
    for e in rd.flatten() {
        let p = e.path();
        let Ok(md) = e.metadata() else { continue };
        if md.is_dir() {
            if depth > 0 {
                log_files(&p, out, depth - 1); // sessions keep sub-agent logs one level down
            }
        } else if p.extension().is_some_and(|x| x == "jsonl") && md.modified().map(|m| m >= cutoff).unwrap_or(false) {
            out.push(p);
        }
    }
}

/// Read what was appended to each log since last time; returns every recent entry, deduplicated.
fn collect(home: &Path) -> Vec<Entry> {
    let mut files = Vec::new();
    log_files(&home.join(".claude").join("projects"), &mut files, 3);
    let mut guard = CACHE.lock().unwrap();
    let cache = guard.get_or_insert_with(HashMap::new);
    cache.retain(|p, _| files.contains(p));
    for p in &files {
        let st = cache.entry(p.clone()).or_default();
        let Ok(mut f) = std::fs::File::open(p) else { continue };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len < st.offset {
            *st = FileState::default(); // rewritten: start over
        }
        if len == st.offset || f.seek(SeekFrom::Start(st.offset)).is_err() {
            continue;
        }
        let mut reader = BufReader::new(f);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(n) if !line.ends_with('\n') => {
                    let _ = n; // a line still being written: read it next time
                    break;
                }
                Ok(n) => {
                    st.offset += n as u64;
                    if let Some(e) = entry_from(line.trim_end()) {
                        st.entries.push(e);
                    }
                }
                Err(_) => break,
            }
        }
    }
    let mut seen = HashSet::new();
    cache.values().flat_map(|s| s.entries.iter()).filter(|(k, _)| k == ":" || seen.insert(k.clone())).map(|(_, e)| *e).collect()
}

pub fn current(home: &Path, now: i64) -> Estimate {
    estimate(collect(home), now)
}

#[cfg(test)]
mod tests {
    use super::*;
    const H: i64 = 3_600_000;

    #[test]
    fn timestamps() {
        assert_eq!(parse_ts("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_ts("2026-12-01T10:17:25.389Z"), Some(1_796_120_245_389));
        assert_eq!(parse_ts("2026-12-01T10:17:25Z"), Some(1_796_120_245_000));
        assert_eq!(parse_ts("2026-12-01T15:47:25.389+05:30"), Some(1_796_120_245_389));
        assert_eq!(parse_ts("2024-02-29T12:00:00.5Z"), Some(1_709_208_000_500));
        assert_eq!(parse_ts("yesterday"), None);
    }

    #[test]
    fn reads_only_replies_with_usage_and_counts_cache_reads_lightly() {
        let line = r#"{"type":"assistant","requestId":"req_1","timestamp":"2026-12-01T10:00:00Z","message":{"id":"msg_1","usage":{"input_tokens":10,"output_tokens":90,"cache_creation_input_tokens":100,"cache_read_input_tokens":1000}}}"#;
        let (key, e) = entry_from(line).unwrap();
        assert_eq!(key, "msg_1:req_1");
        assert_eq!(e.tokens, 10 + 90 + 100 + 100);
        assert!(entry_from(r#"{"type":"user","timestamp":"2026-12-01T10:00:00Z","message":{"content":"usage of assistant"}}"#).is_none(), "prompts never count");
        assert!(entry_from("not json \"usage\" \"assistant\"").is_none());
    }

    #[test]
    fn five_hour_windows_like_the_limit() {
        let day = 1_796_083_200_000; // 2026-12-01 00:00 UTC
        let e = |h: f64, t: u64| Entry { ts: day + (h * H as f64) as i64, tokens: t };
        let history = vec![
            e(-30.0, 500), e(-29.0, 500), // yesterday: one window of 1000
            e(-20.0, 2000), e(-17.5, 2000), // a busier one: 4000
            e(9.25, 300), e(10.0, 300), e(12.9, 400), // today, starts at 09:00 (floored to the hour)
        ];
        let est = estimate(history.clone(), day + 13 * H);
        assert!(est.active);
        assert_eq!(est.started_at, day + 9 * H, "starts on the hour of the first message");
        assert_eq!(est.resets_at, day + 14 * H);
        assert_eq!((est.tokens, est.busiest), (1000, 4000));
        assert_eq!(est.pct, Some(25.0));
        // a message after 14:00 starts a new window, even with no gap
        let mut more = history.clone();
        more.push(e(14.2, 100));
        let est = estimate(more, day + 14 * H + 20 * 60_000);
        assert_eq!((est.started_at, est.tokens, est.busiest), (day + 14 * H, 100, 4000));
        // nothing for over 5 hours: no window running
        let est = estimate(history, day + 15 * H);
        assert!(!est.active && est.pct.is_none());
        // no history at all
        assert_eq!(estimate(vec![], day), Estimate::default());
        // first window ever: no comparison yet
        let est = estimate(vec![e(9.5, 10)], day + 10 * H);
        assert!(est.active && est.pct.is_none());
    }

    #[test]
    fn reads_logs_incrementally_and_counts_each_reply_once() {
        let home = std::env::temp_dir().join("deskbud-estimate-test");
        let _ = std::fs::remove_dir_all(&home);
        let dir = home.join(".claude").join("projects").join("p");
        std::fs::create_dir_all(dir.join("s1").join("subagents")).unwrap();
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as i64;
        let iso = |ms: i64| {
            // format epoch ms as ISO (UTC) for the test lines
            let (d, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
            let z = d + 719_468;
            let era = z.div_euclid(146_097);
            let doe = z - era * 146_097;
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let dd = doy - (153 * mp + 2) / 5 + 1;
            let mm = if mp < 10 { mp + 3 } else { mp - 9 };
            let yy = yoe + era * 400 + if mm <= 2 { 1 } else { 0 };
            format!("{yy:04}-{mm:02}-{dd:02}T{:02}:{:02}:{:02}.000Z", rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60)
        };
        let line = |id: &str, ms: i64, out: u64| format!(r#"{{"type":"assistant","requestId":"r{id}","timestamp":"{}","message":{{"id":"m{id}","usage":{{"output_tokens":{out}}}}}}}"#, iso(ms));
        let f = dir.join("s1.jsonl");
        // the same reply written twice (streaming), plus one in a sub-agent's log
        std::fs::write(&f, format!("{}\n{}\n", line("1", now - 60_000, 100), line("1", now - 60_000, 100))).unwrap();
        std::fs::write(dir.join("s1").join("subagents").join("a.jsonl"), format!("{}\n", line("2", now - 30_000, 50))).unwrap();
        let est = current(&home, now);
        assert!(est.active);
        assert_eq!(est.tokens, 150, "{est:?}");
        // appended later: picked up, earlier lines not counted again; a half-written line waits
        use std::io::Write;
        let mut h = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
        write!(h, "{}\n{}", line("3", now - 10_000, 25), &line("4", now, 1000)[..40]).unwrap();
        drop(h);
        assert_eq!(current(&home, now).tokens, 175);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Your real logs (read-only): `cargo test --release --lib estimate::tests::this_pc -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn this_pc() {
        let home = PathBuf::from(std::env::var("USERPROFILE").unwrap());
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as i64;
        let t = std::time::Instant::now();
        let est = current(&home, now);
        println!("first read {:.2} s: {est:?}", t.elapsed().as_secs_f32());
        let t = std::time::Instant::now();
        let _ = current(&home, now);
        println!("next read {:.3} s (incremental)", t.elapsed().as_secs_f32());
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("parse_ts", |t| { let _ = parse_ts(t); }),
            ("entry_from", |t| { let _ = entry_from(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
