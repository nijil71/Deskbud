//! "Skip ads on YouTube": presses YouTube's own Skip button once it's there. Off until you switch it on.
//! It looks every two seconds (one look is 0.1 s of the browser's time), only at the tab you have showing and only while that's YouTube, and presses
//! without the mouse or bringing the window up. An ad you can't skip yet has no such button: it plays.
use super::{control, doer::ui, screen};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static ON: AtomicBool = AtomicBool::new(false);
/// Pressed this often and it's still there: it isn't what he thinks it is, so he leaves this page alone.
const MOST: u32 = 3;

#[tauri::command]
pub fn skip_ads_set(on: bool) {
    static LOOP: std::sync::Once = std::sync::Once::new();
    ON.store(on, Ordering::SeqCst);
    if on {
        LOOP.call_once(|| {
            std::thread::spawn(watch);
        });
    }
}

fn watch() {
    // the page it didn't work on, and how often it was tried
    let (mut page, mut tried) = (String::new(), 0);
    loop {
        std::thread::sleep(Duration::from_secs(if ON.load(Ordering::SeqCst) { 2 } else { 5 }));
        if !ON.load(Ordering::SeqCst) {
            continue;
        }
        for w in control::app_windows().into_iter().filter(|w| !w.minimized && !w.remote && screen::is_youtube(&w.exe, &w.title)) {
            if w.title == page && tried >= MOST {
                continue;
            }
            match ui::skip_button(w.hwnd) {
                Some(b) if ui::invoke(&b) => {
                    tried = if w.title == page { tried + 1 } else { 1 };
                    page = w.title;
                    super::agent::log("skip ads: pressed Skip");
                }
                // gone: it worked
                None if w.title == page => tried = 0,
                _ => {}
            }
        }
    }
}

/// YouTube's Skip button: by the name its maker gave it, the same in every language; and by its words,
/// for a browser that doesn't pass that name on. ("Skip navigation" is another button.)
pub fn is_skip(class: &str, id: &str, name: &str) -> bool {
    class.split(' ').any(|c| c.starts_with("ytp-skip-ad-button") || c.starts_with("ytp-ad-skip-button")) && !class.contains("__") && !class.contains("container")
        || id.starts_with("skip-button:")
        || ["skip", "skip ad", "skip ads"].contains(&name.trim().to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_skip_button() {
        assert!(is_skip("ytp-skip-ad-button", "skip-button:2", "Skip") && is_skip("ytp-ad-skip-button-modern ytp-button", "", "Überspringen") && is_skip("", "", "Skip Ads"));
        for (c, n) in [("", "Skip navigation"), ("ytp-next-button ytp-button", "Next"), ("ytp-ad-button", "Visit advertiser"), ("ytp-skip-intro", "Skip intro"), ("", "Skip trial"), ("ytp-button", "Subscribe"), ("", "Buy now")] {
            assert!(!is_skip(c, "", n), "{n}");
        }
    }

    /// On the YouTube tab you have open: what one look costs, and whether the player's buttons carry their
    /// maker's names. Only looks. cargo test ... one_look -- --ignored --nocapture
    #[test]
    #[ignore]
    fn one_look() {
        for w in control::app_windows().into_iter().filter(|w| !w.minimized && !w.remote && screen::is_youtube(&w.exe, &w.title)) {
            for _ in 0..4 {
                let t = std::time::Instant::now();
                let b = ui::skip_button(w.hwnd).is_some();
                println!("LOOK {} {} ms, skip {b}, player {:?}", w.exe, t.elapsed().as_millis(), ui::buttons_like(w.hwnd, "ytp-").into_iter().take(4).collect::<Vec<_>>());
            }
        }
    }
}
