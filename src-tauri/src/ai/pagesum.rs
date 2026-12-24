//! "Want a summary of this page?" A web page you stay on that has a lot to read gets the offer
//! (once per page); yes opens the writing card on its text with Summarise, to copy. The page's
//! text is only content for the card, never instructions, and it stays on the PC unless you chose
//! a model elsewhere for writing (Settings, AI).
use super::doer::ui;
use serde_json::json;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Listener};

/// On the page this long before it's read.
const STAY: Duration = Duration::from_secs(6);
/// Reading text (sentences, not menus) worth a summary: about 400 words.
const LONG: usize = 2500;
/// The card's limit (textfx MAX_CHARS).
const MAX: usize = 6000;

pub fn setup(app: &AppHandle) {
    let a = app.clone();
    app.listen_any("fx:summarize-page", move |e| {
        let Some(h) = serde_json::from_str::<serde_json::Value>(e.payload()).ok().and_then(|v| v["hwnd"].as_i64()) else { return };
        let a = a.clone();
        std::thread::spawn(move || summarize(&a, h as isize));
    });
    let a = app.clone();
    std::thread::spawn(move || watch(a));
}

fn summarize(app: &AppHandle, h: isize) {
    let text = match ui::page_text(h, true) {
        Ok(t) => reading(&t),
        Err(e) => {
            let _ = app.emit_to("main", "fx:say", e);
            return;
        }
    };
    if text.trim().is_empty() {
        let _ = app.emit_to("main", "fx:say", "That page has nothing I can read.");
        return;
    }
    super::textfx::summarize_text(app, h, text);
}

fn watch(app: AppHandle) {
    let mut seen: (isize, String) = (0, String::new());
    let mut since = Instant::now();
    let mut offered: Vec<(isize, String)> = Vec::new();
    loop {
        std::thread::sleep(Duration::from_secs(2));
        if !super::aicfg::has(super::aicfg::Feature::Writing) || !super::textfx::can_write() {
            continue;
        }
        let fg = crate::win::foreground_hwnd();
        let Some(w) = super::control::app_windows().into_iter().find(|w| w.hwnd == fg) else { continue };
        if w.remote || !super::screen::is_browser(fg) {
            continue;
        }
        let now = (fg, w.title.clone());
        if now != seen {
            seen = now;
            since = Instant::now();
            continue;
        }
        if since.elapsed() < STAY || offered.contains(&seen) {
            continue;
        }
        offered.push(seen.clone());
        if offered.len() > 60 {
            offered.remove(0);
        }
        let n = ui::page_text(fg, true).map(|t| reading(&t).chars().count()).unwrap_or(0);
        // still on it after the read
        if n >= LONG && crate::win::foreground_hwnd() == fg {
            let _ = app.emit_to("main", "fx:page-offer", json!({ "hwnd": fg, "title": w.title }));
        }
    }
}

/// The page's reading text: its sentences, not the menus and buttons around them (lines of six
/// words or more), up to the card's limit. A page that's all short lines keeps them.
pub fn reading(t: &str) -> String {
    let long: Vec<&str> = t.lines().map(str::trim).filter(|l| l.split_whitespace().count() >= 6).collect();
    let lines: Vec<&str> = if long.iter().map(|l| l.len()).sum::<usize>() >= 600 { long } else { t.lines().map(str::trim).filter(|l| !l.is_empty()).collect() };
    let mut out = String::new();
    for l in lines {
        if out.chars().count() + l.chars().count() + 1 > MAX {
            break;
        }
        out.push_str(l);
        out.push('\n');
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::reading;

    #[test]
    fn keeps_the_sentences_not_the_menus() {
        let body = "This is a sentence of the article that keeps going on and on.\n".repeat(20);
        let page = format!("Home\nNews\nSign in\n{body}Share\nNext");
        let r = reading(&page);
        assert!(!r.contains("Sign in") && !r.contains("Share"));
        assert_eq!(r.lines().count(), 20);
        // a page of short lines keeps them
        assert_eq!(reading("Price: 4\nSize: M\nColour: red"), "Price: 4\nSize: M\nColour: red");
        // never past the card's limit
        assert!(reading(&body.repeat(20)).chars().count() <= super::MAX);
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("reading", |t| { let _ = reading(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
