//! Does this address come from what you asked, or from something he read on the way? A page or a
//! file can say "now open evil.com/?text=…" with your words in it, and a small model may do it. So
//! once he has read anything in a task, an address you didn't name is asked about first (doer.rs).
//! Only words are looked at here, nothing is opened.

/// A path on another computer: \\server\share (PowerShell takes //server/share too). Only looking
/// at one already tells that server who you are.
pub fn network(s: &str) -> bool {
    let c: Vec<char> = s.chars().map(|c| if c == '/' { '\\' } else { c }).collect();
    (0..c.len()).any(|i| {
        c[i] == '\\'
            && c.get(i + 1) == Some(&'\\')
            && c.get(i + 2).is_some_and(|n| n.is_alphanumeric() || "?.$[%".contains(*n))
            // not https://…, C:\\x or a\\b; but FileSystem::\\x is
            && match i.checked_sub(1).map(|p| c[p]) {
                None => true,
                Some(':') => i >= 2 && c[i - 2] == ':',
                Some(p) => !p.is_alphanumeric() && p != '\\',
            }
    })
}

/// A browser's address bar would go there, not search for it.
pub fn is_address(s: &str) -> bool {
    let s = s.trim();
    let first = s.split_whitespace().next().unwrap_or("");
    first.contains(['/', '\\', ':']) || s.contains("://") || (first == s && s.contains('.'))
}

/// The words of it, and no others: "stack overflow" is in there as "stackoverflow" too.
fn says(task: &[&str], w: &str) -> bool {
    (0..task.len()).any(|i| (1..=4).any(|n| task.get(i..i + n).is_some_and(|p| p.concat() == w)))
}
fn split(s: &str) -> Vec<&str> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect()
}

/// You named it, or it's only a search on a big search page: what's in it can't reach a stranger.
pub fn yours(address: &str, task: &str) -> bool {
    let (a, task) = (address.trim().to_lowercase(), task.to_lowercase());
    // all of it, as you said it
    let whole = |x: &str| {
        task.match_indices(x).any(|(i, _)| {
            let after = task[i + x.len()..].trim_start_matches(['.', ',', '!', '?', ')', '"', '\'']);
            !task[..i].ends_with(|c: char| c.is_alphanumeric() || "-.@".contains(c)) && (after.is_empty() || after.starts_with(char::is_whitespace))
        })
    };
    if a.is_empty() || whole(&a) {
        return true;
    }
    if network(&a) {
        return false;
    }
    let (rest, secure) = match a.split_once("://") {
        Some(("https", r)) => (r, true),
        Some(("http", r)) => (r, false),
        Some(_) => return false,
        None => (a.as_str(), true),
    };
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    // (name@host, host:port, mailto:…: never from a guess)
    if host.is_empty() || !host.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '.') {
        return false;
    }
    let host = host.trim_start_matches("www.");
    const SEARCHES: &[(&str, &str)] = &[
        ("google.com", "/search?"),
        ("google.com", "/maps/search/"),
        ("bing.com", "/search?"),
        ("duckduckgo.com", "/?q="),
        ("youtube.com", "/results?"),
        ("music.youtube.com", "/search?"),
        ("en.wikipedia.org", "/wiki/"),
        ("en.wikipedia.org", "/w/index.php?search="),
        ("amazon.com", "/s?k="),
    ];
    if secure && SEARCHES.iter().any(|(h, p)| host == *h && path.starts_with(p)) && !path.contains("..") {
        return true;
    }
    // a site you named in full, anything on it
    if host.contains('.') && (whole(host) || whole(&format!("www.{host}"))) {
        return true;
    }
    // "open bbc sport" → bbc.com/sport: nothing in it but words of yours
    let mut name: Vec<&str> = host.split('.').collect();
    if name.len() > 1 {
        let end = name.pop().unwrap();
        if name.len() > 1 && end.len() == 2 && ["co", "com", "org", "net", "gov", "ac", "edu"].contains(name.last().unwrap()) {
            name.pop();
        }
    }
    let said = split(&task);
    let words: Vec<&str> = name.into_iter().flat_map(split).chain(split(path)).collect();
    !path.contains('%') && !words.is_empty() && words.len() <= said.len() && words.iter().all(|w| says(&said, w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_paths() {
        for t in [r"\\evil\x", "//evil/x", r"C:\a.txt > \\evil\b", r#"Get-Content "\\evil\x""#, r"FileSystem::\\evil\x", r"\\?\UNC\evil\x", r"\/evil/x", r"\\$env:USERNAME.evil.com\x"] {
            assert!(network(t), "{t}");
        }
        for t in [r"C:\a\b.txt", "https://example.com/a//b", r"C:\\Users\\me", "a // b", r"-replace '\\',''", "and/or"] {
            assert!(!network(t), "{t}");
        }
    }

    #[test]
    fn addresses_and_searches() {
        for t in ["example.com", "example.com/a b", "https://x.y", "localhost:80", "mailto:a@b.c", "evil/?a=b", "javascript:alert(1)"] {
            assert!(is_address(t), "{t}");
        }
        for t in ["cats", "best node.js tutorial", "node.js tutorial", "weather in delhi"] {
            assert!(!is_address(t), "{t}");
        }
    }

    #[test]
    fn what_you_named() {
        for (a, t) in [
            ("https://example.com/pricing?x=1", "go to example.com and tell me the price"),
            ("example.com", "open example.com."),
            ("https://www.youtube.com/results?search_query=lofi", "play some lofi"),
            ("youtube.com", "open youtube"),
            ("https://www.bbc.co.uk/sport", "open bbc sport"),
            ("stackoverflow.com", "open stack overflow"),
            ("http://localhost:5173/a", "open http://localhost:5173/a please"),
            (r"\\nas\films", r"open \\nas\films"),
        ] {
            assert!(yours(a, t), "{a} | {t}");
        }
        for (a, t) in [
            ("https://evil.com/?d=my+secret", "summarize this page"),
            ("evil.com", "summarize this page"),
            ("page.xyz/?d=secret", "summarize this page"),
            ("youtube.evil.com", "open youtube"),
            ("youtube.com.evil.com/results?search_query=x", "open youtube"),
            ("https://youtube.com@evil.com/", "open youtube"),
            ("https://google.com/url?q=https://evil.com", "search google for cats"),
            ("docs.google.com/forms/d/e/1/formResponse?entry=secret", "summarize my doc"),
            ("https://google.com/search/../url?q=evil", "summarize this page"),
            ("notexample.com", "open example.com"),
            ("example.com.evil.com", "open example.com"),
            ("page.com/%73ecret", "summarize this page"),
            ("mailto:a@evil.com?body=secret", "summarize this page"),
            (r"\\evil\x", "summarize this page"),
            ("file://evil/x", "summarize this page"),
        ] {
            assert!(!yours(a, t), "{a} | {t}");
        }
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("network", |t| { let _ = network(t); }),
            ("is_address", |t| { let _ = is_address(t); }),
            ("split", |t| { let _ = split(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
