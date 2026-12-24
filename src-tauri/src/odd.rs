//! Tests only: strange text for everything that reads what people say, copy or have on screen.
//! None of it may stop him, whatever it makes of it.

/// Letters that grow or shrink in lower case, emoji of several parts, right to left, huge numbers,
/// cut-off codes, and the words he listens for, in every order.
const BITS: &[&str] = &[
    "", " ", "\n", "\t", "\r\n", "\0", "İ", "ß", "ẞ", "é", "e\u{301}", "ﬁ", "K", "Å", "ı", "你好", "नमस्ते", "שלום", "مرحبا", "\u{200b}", "\u{202e}", "\u{feff}", "👨‍👩‍👧", "🇮🇳", "❤️", "’", "“", "”", "…", "—", "•",
    "0", "5", "-1", "3.14", "1e999", "99999999999999999999", "00000", "٣", "½", "²", "%", "%2", "%20", "%zz", "\\", "/", "C:\\", "C:\\Usér\\ß.txt", "\\\\server\\share", "https://x.com/?a=%", "http://", "a@b.c", "@", "#", "#fff", "&", "<b>", "</", "\"", "'", "`", "(", ")", "[", "{", "}", "{\"a\":1", "|", "=", "+", "*", "^", ":", ";", ",", ".", "...", "?", "!", "$", "€5",
    "open", "close", "the", "to", "at", "for", "in", "on", "and", "then", "with", "my", "it", "me", "of", "a", "remind me", "set a timer", "tomorrow", "friday", "next", "minutes", "half past", "am", "pm", "search", "youtube", "type", "say", "send", "message", "delete", "replace", "word", "last", "first", "sentence", "volume", "percent", "click", "button", "what is", "times", "divided by", "square root", "hey buddy", "claude", "tell", "ask", "email", "subject", "meeting", "file", "folder", "downloads", "rename", "move", "scroll", "window", "tab", "left", "make", "shorter", "translate", "where", "how many", "Bearer", "password=", "git", "npm",
];

pub fn texts() -> Vec<String> {
    let mut v: Vec<String> = BITS.iter().map(|s| s.to_string()).collect();
    let mut x = 0x2545_F491_4F6C_DD1Du64; // the same ones each run
    let mut next = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    for _ in 0..2500 {
        let n = 1 + next(7);
        let gap = ["", " ", " ", " "][next(4)];
        v.push((0..n).map(|_| BITS[next(BITS.len())]).collect::<Vec<_>>().join(gap));
    }
    for s in ["a", "é", "👨‍👩‍👧", "( ", "open ", "9", "\"", "%", "and "] {
        v.push(s.repeat(3000));
    }
    v
}

/// Runs `f` on all of them, and says which one stopped it or held it up.
pub fn each(name: &str, f: impl Fn(&str) + std::panic::RefUnwindSafe) {
    let mut bad = vec![];
    for t in texts() {
        let short: String = t.chars().take(60).collect();
        let t0 = std::time::Instant::now();
        if std::panic::catch_unwind(|| f(&t)).is_err() {
            bad.push(format!("{name} stops at {short:?}"));
        } else if t0.elapsed() > std::time::Duration::from_secs(4) {
            bad.push(format!("{name} takes {:?} at {short:?}", t0.elapsed()));
        }
    }
    assert!(bad.is_empty(), "{} times:\n{}", bad.len(), bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}
