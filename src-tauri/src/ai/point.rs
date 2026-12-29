//! "Where's the save button?", "show me where to change my wallpaper": he goes there and points at it
//! (src/buddy/anims/point.ts). It's looked up by the names apps give their controls, then by the words
//! on the screen; a Windows setting opens its page first. Only when neither fits does the model pick
//! from the names. Nothing is clicked. Never in a remote desktop.
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

use serde_json::json;

use super::callname::plain;
use super::control;
use super::doer::{eyes, text, ui};
use super::hands;
use super::screen::Front;

pub type Rect = (i32, i32, i32, i32);

#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// "the save button"; sure: surely something on the screen ("where is Paris" may not be)
    Thing { name: String, sure: bool },
    /// "where do I change my wallpaper?"
    Doing(String),
}

pub const NOUN: &[&str] = &["button", "buttons", "icon", "link", "tab", "menu", "option", "setting", "settings", "box", "field", "checkbox", "switch", "toggle", "slider", "dropdown"];
/// What you do in an app, not in town ("where can I buy stamps").
const VERBS: &[&str] = &[
    "change", "turn", "switch", "set", "adjust", "enable", "disable", "click", "press", "tap", "save", "export", "print", "sign", "log", "upload", "download", "add", "edit", "delete", "remove", "attach", "type", "write", "search", "create", "make",
    "share", "insert", "rename", "undo", "pin", "mute", "unmute", "record", "start", "stop", "open", "close", "choose", "select", "pick", "send", "reply", "format", "zoom", "filter", "sort", "manage", "update", "uninstall", "install", "connect", "pair", "copy", "paste",
];
/// Words that say nothing about which control it is.
const FILL: &[&str] = &[
    "the", "a", "an", "my", "this", "that", "to", "of", "for", "in", "on", "off", "it", "i", "with", "and", "is", "are", "from", "at", "here", "something", "someone", "change", "turn", "switch", "set", "adjust", "enable", "disable", "click", "press", "tap", "make", "choose",
    "select", "pick", "manage", "open", "button", "icon", "option", "setting", "settings", "windows", "pc", "computer", "laptop", "some", "any", "up", "down", "bigger", "smaller",
];

fn cut<'a>(t: &'a str, starts: &[&str]) -> Option<&'a str> {
    starts.iter().filter_map(|s| t.strip_prefix(s).and_then(|r| r.strip_prefix(' '))).min_by_key(|r| r.len())
}

pub fn parse(said: &str) -> Option<Ask> {
    let p = plain(said);
    let p = cut(&p, &["can you", "could you", "please", "can you please", "buddy"]).unwrap_or(&p);
    let p = p.trim_end_matches(" please");
    // ---- "where do I …"
    if let Some(r) = cut(p, &["where do i", "where can i", "where should i", "where would i", "where do you", "where to", "show me where to", "show me where i can", "show me where i", "point to where i can", "point at where i can"]) {
        if let Some(t) = cut(r, &["find", "see", "get"]) {
            return thing(t, false);
        }
        let r = cut(r, &["go to", "go", "have to", "need to"]).unwrap_or(r);
        return (VERBS.contains(&r.split(' ').next()?) && r.contains(' ')).then(|| Ask::Doing(r.to_string()));
    }
    if let Some(t) = cut(p, &["point at", "point to", "point out", "point me to"]) {
        return thing(t, true);
    }
    if let Some(t) = cut(p, &["show me where", "where is", "wheres", "where are", "where s"]) {
        return thing(t, false);
    }
    // "show me the share button", but not "show me the weather"
    let t = cut(p, &["show me"])?;
    thing(t, false).filter(|a| matches!(a, Ask::Thing { sure: true, .. }))
}

fn thing(t: &str, sure: bool) -> Option<Ask> {
    let (mut t, mut sure) = (t.trim(), sure);
    for e in [" is", " are", " located", " at"] {
        t = t.strip_suffix(e).unwrap_or(t);
    }
    for e in [" on the screen", " on my screen", " on this page", " on the page", " in this app", " in this window", " on this screen", " in here", " here"] {
        if let Some(r) = t.strip_suffix(e) {
            (t, sure) = (r, true);
        }
    }
    let t = cut(t, &["the", "a", "an", "that", "this"]).unwrap_or(t);
    let (last, few) = (t.rsplit(' ').next()?, t.split(' ').count());
    let name = if NOUN.contains(&last) && few > 1 {
        sure = true;
        // ("start menu", "settings", "search box": the noun may be part of the name, best() knows)
        if ["button", "buttons", "icon", "link", "option", "checkbox", "toggle", "switch"].contains(&last) { t.rsplit_once(' ')?.0 } else { t }
    } else {
        t
    };
    if name.is_empty() || ["it", "this", "that", "we", "you", "i", "he", "she", "they", "am i", "everyone", "everything"].contains(&name) || few > 7 {
        return None;
    }
    // your files, places and people are found in other ways
    let elsewhere = |w: &str| ["my", "file", "files", "folder", "document", "nearest", "closest", "near", "city", "country", "capital"].contains(&w);
    if !sure && (few > 3 || name.split(' ').any(elsewhere)) {
        return None;
    }
    Some(Ask::Thing { name: name.to_string(), sure })
}

/// Is it surely for this? (for telling an order from talk)
pub fn claims(said: &str) -> bool {
    parse(said).is_some_and(|a| !matches!(a, Ask::Thing { sure: false, .. }))
}

fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}
/// The words that tell one control from another: "change my wallpaper" → wallpaper.
pub fn telling(t: &str) -> Vec<String> {
    let all = tokens(t);
    let w: Vec<String> = all.iter().filter(|w| !FILL.contains(&w.as_str())).cloned().collect();
    // "the settings button": that's all there is
    if w.is_empty() { all.into_iter().filter(|w| ["settings", "open", "up", "down", "on", "off"].contains(&w.as_str())).collect() } else { w }
}
fn same(a: &str, b: &str) -> bool {
    /// what people call it, and what it says on it
    const ALSO: &[(&str, &str)] = &[("trash", "delete"), ("bin", "delete"), ("trash", "bin"), ("preferences", "settings"), ("preferences", "options"), ("gear", "settings"), ("cog", "settings"), ("exit", "close"), ("login", "sign"), ("logout", "sign"), ("basket", "cart"), ("favourites", "favorites"), ("mic", "microphone"), ("picture", "image"), ("photo", "image")];
    a == b || ALSO.iter().any(|(x, y)| (a, b) == (*x, *y) || (a, b) == (*y, *x)) || (a.len() > 3 && b.len() > 3 && a.trim_end_matches('s') == b.trim_end_matches('s'))
}

/// The control these words mean: all of them are in its name, and little else is.
pub fn best(names: &[(&str, &str)], words: &[String]) -> Option<usize> {
    if words.is_empty() {
        return None;
    }
    let score = |(k, n): &(&str, &str)| -> Option<i32> {
        let t = tokens(n);
        if !words.iter().all(|w| t.iter().any(|x| same(w, x))) {
            return None;
        }
        // "Save (Ctrl+S)": its shortcut isn't part of the name
        let extra = t.iter().filter(|x| !words.iter().any(|w| same(w, x)) && !["ctrl", "alt", "shift"].contains(&x.as_str()) && x.chars().count() > 1).count() as i32;
        let plain_text = matches!(*k, "text" | "document");
        (extra <= if plain_text { 2 } else { 6 }).then_some(100 - 10 * extra - if plain_text { 35 } else { 0 })
    };
    names.iter().enumerate().filter_map(|(i, n)| score(n).map(|s| (s, i))).max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1))).map(|x| x.1)
}

/// On a Settings page: the control that shares most words with the page, and can be used.
fn best_on_page(names: &[(&str, &str)], words: &[String]) -> Option<usize> {
    let score = |(k, n): &(&str, &str)| {
        let t = tokens(n);
        let hit = words.iter().filter(|w| t.iter().any(|x| same(w, x))).count() as i32;
        if hit == 0 || !["button", "dropdown", "checkbox", "option", "box", "link"].contains(k) { 0 } else { 10 * hit - (t.len() as i32).min(9) }
    };
    names.iter().enumerate().map(|(i, n)| (score(n), i)).filter(|s| s.0 > 0).max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1))).map(|x| x.1)
}

pub enum Found {
    /// in this window, there, and what the sign says
    At(isize, Rect, String),
    /// said plainly
    Say(String),
    /// couldn't
    Cant(String),
    /// the model may know (by_model)
    Unsure,
    /// not for this after all
    No,
}

pub fn find(a: &Ask, f: Option<&Front>) -> Found {
    let words = match a {
        Ask::Thing { name, .. } => telling(name),
        Ask::Doing(t) => telling(t),
    };
    let f = f.filter(|f| f.hwnd != 0);
    if let Some(f) = f.filter(|f| !f.remote) {
        if let Some((r, label)) = ui::spot(f.hwnd, &|n| best(n, &words)) {
            return Found::At(f.hwnd, r, format!("Here's “{}”.", short(&label)));
        }
        if let Ask::Thing { name, sure: true } = a {
            match text::words(f.hwnd).and_then(|w| text::place(&w, name)) {
                Ok((r, seen)) => return Found::At(f.hwnd, r, format!("Here's “{}”.", short(&seen))),
                Err(e) if e.contains("places") => return Found::Cant(format!("“{name}” is there more than once. Say a few more of the words on it.")),
                Err(_) => {}
            }
        }
    }
    if !matches!(a, Ask::Thing { sure: false, .. }) {
        let t = match a { Ask::Thing { name, .. } => name, Ask::Doing(t) => t };
        if let Some((page, uri, keys)) = control::page_for(&words, t) {
            return on_page(page, uri, &tokens(&format!("{page} {keys}")));
        }
        return match f {
            Some(f) if f.remote => Found::Cant("That's a remote desktop, and I never look in there.".into()),
            Some(f) => match super::board::whereabouts(f.hwnd, t) {
                Some((r, label)) => Found::At(f.hwnd, r, format!("I think it's “{}”.", short(&label))),
                None => Found::Unsure,
            },
            None => Found::Cant("There's no window in front to look in.".into()),
        };
    }
    Found::No
}

/// Open the Settings page and find the control on it.
fn on_page(page: &str, uri: &str, words: &[String]) -> Found {
    if !crate::win::shell_open(uri) {
        return Found::Cant("Settings wouldn't open.".into());
    }
    let t = Instant::now();
    std::thread::sleep(Duration::from_millis(900)); // (open already: it shows the last page a moment longer)
    while t.elapsed() < Duration::from_millis(4500) {
        if let Some(h) = settings_window() {
            if let Some((r, label)) = ui::spot(h, &|n| best_on_page(n, words)) {
                // it slides in: where it comes to rest
                std::thread::sleep(Duration::from_millis(350));
                let r = ui::spot(h, &|n| best_on_page(n, words)).map(|x| x.0).unwrap_or(r);
                return Found::At(h, r, format!("In Settings, {page}: “{}”.", short(&label)));
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Found::Say(format!("It's on this page: Settings, {page}."))
}

fn settings_window() -> Option<isize> {
    let h = crate::win::foreground_hwnd();
    control::app_windows().into_iter().find(|w| w.hwnd == h && !w.remote && (w.exe.to_lowercase().contains("systemsettings") || w.exe.to_lowercase().contains("applicationframehost"))).map(|w| w.hwnd)
}

/// None of the names say it: the model picks the one to click ("make this a PDF" → Export).
pub fn by_model(a: &Ask, f: &Front) -> Result<(Rect, String), String> {
    let nope = || format!("I can't see that in {}.", if f.app.is_empty() { "this window" } else { &f.app });
    if f.remote {
        return Err("That's a remote desktop, and I never look in there.".into());
    }
    let ask = match a { Ask::Thing { name, .. } => format!("Where is the {name}?"), Ask::Doing(t) => format!("Where do I {t}?") };
    let why = std::cell::RefCell::new(None);
    let got = ui::spot(f.hwnd, &|names| {
        choose(names, &ask).unwrap_or_else(|e| {
            *why.borrow_mut() = Some(e);
            None
        })
    });
    match (got, why.into_inner()) {
        (Some((r, label)), _) => Ok((r, format!("I think it's “{}”.", short(&label)))),
        (None, Some(_)) => Err(format!("I couldn't find it by its name in {}, and the model didn't answer.", if f.app.is_empty() { "this window" } else { &f.app })),
        _ => Err(nope()),
    }
}

/// The control that does what's wanted, though it isn't called that: its name. None: nothing surely does.
pub fn nearest(f: &Front, want: &str) -> Option<String> {
    if f.remote || !super::mind::on() {
        return None;
    }
    let ask = format!("Where is the {want}?");
    ui::spot(f.hwnd, &|names| choose(names, &ask).ok().flatten()).map(|x| x.1.lines().next().unwrap_or_default().trim().to_string()).filter(|l| !l.is_empty())
}

/// Which of these controls is it for? None: none of them.
/// Asked as a question about a page whose lines are the buttons, which is what Deskbud Mind learned.
fn choose(names: &[(&str, &str)], ask: &str) -> Result<Option<usize>, String> {
    if super::mind::on() {
        let mut seen: Vec<&str> = vec![];
        let of: Vec<usize> = names.iter().enumerate().filter(|(_, (k, n))| !matches!(*k, "text" | "document" | "list item" | "tree item" | "item") && n.chars().count() > 1 && !seen.contains(n) && { seen.push(n); true }).map(|(i, _)| i).take(60).collect();
        let lines: Vec<String> = of.iter().map(|i| short(names[*i].1)).collect();
        let (n, sure) = super::mind::which_lines_sure("App | Buttons", &lines, ask.trim_end_matches('?')).ok_or("the model didn't answer")?;
        super::agent::log(&format!("point: {} picked, {:.0}% sure", n.len(), sure * 100.0));
        // (a wrong button pointed at is worse than "I can't see that")
        return Ok(n.first().filter(|_| sure >= 0.6).and_then(|n| of.get(n - 1)).copied());
    }
    choose_big(names, ask)
}
fn choose_big(names: &[(&str, &str)], ask: &str) -> Result<Option<usize>, String> {
    let mut seen: Vec<&str> = vec![];
    let of: Vec<usize> = names.iter().enumerate().filter(|(_, (k, n))| {
        !matches!(*k, "text" | "document" | "list item" | "tree item" | "item") && n.chars().count() > 1 && !seen.contains(n) && { seen.push(n); true }
    }).map(|(i, _)| i).take(60).collect();
    if of.is_empty() {
        return Ok(None);
    }
    let list: String = of.iter().enumerate().map(|(i, j)| format!("{} {}\n", i + 1, short(names[*j].1).chars().take(32).collect::<String>())).collect();
    let body = json!({
        "messages": [
            { "role": "system", "content": "You get the buttons of the app in front and a question. Answer with the number of the one button to click for it. Answer 0 when none of them is for that." },
            { "role": "user", "content": format!("{list}\n{ask}") },
        ],
        "temperature": 0, "max_tokens": 4, "chat_template_kwargs": { "enable_thinking": false },
        "grammar": "root ::= \"0\" | [1-9] [0-9]?",
    });
    let j = super::agent::brain::chat_slot(&body.to_string(), 2)?;
    let n: usize = j["choices"][0]["message"]["content"].as_str().unwrap_or("").chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
    Ok(n.checked_sub(1).and_then(|n| of.get(n).copied()))
}

/// "Save (Ctrl+S)\nSaves the file" → "Save (Ctrl+S)"
pub fn short(s: &str) -> String {
    let l = s.lines().next().unwrap_or("").trim();
    if l.chars().count() <= 42 { l.to_string() } else { format!("{}…", l.chars().take(40).collect::<String>().trim_end()) }
}

static TURN: AtomicU64 = AtomicU64::new(0);

/// He goes and points. He stops when what's under his finger moves away: scrolled, the window moved
/// or closed or another came in front of it.
pub fn go(h: isize, r: Rect, text: &str, show: fn(serde_json::Value)) {
    let me = TURN.fetch_add(1, SeqCst) + 1;
    show(json!({ "ev": "point", "x": r.0, "y": r.1, "w": r.2 - r.0, "h": r.3 - r.1, "text": text }));
    hands::POINTING.store(true, SeqCst);
    std::thread::spawn(move || {
        let (t, at) = (Instant::now(), eyes::rect(h).map(|r| (r.left, r.top, r.right, r.bottom)));
        let (rolled, stops) = (hands::scrolls(), super::voice::stops());
        let ours = || crate::win::foreground_hwnd() == h || own(crate::win::foreground_hwnd());
        while t.elapsed() < Duration::from_secs(14) && TURN.load(SeqCst) == me {
            std::thread::sleep(Duration::from_millis(150));
            if hands::scrolls() != rolled || super::voice::stops() != stops || eyes::rect(h).map(|r| (r.left, r.top, r.right, r.bottom)) != at || !ours() {
                break;
            }
        }
        if TURN.load(SeqCst) == me {
            hands::POINTING.store(false, SeqCst);
            show(json!({ "ev": "unpoint" }));
        }
    });
}

fn own(h: isize) -> bool {
    let mut pid = 0u32;
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(windows::Win32::Foundation::HWND(h as *mut _), Some(&mut pid)) };
    h == 0 || pid == std::process::id()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn th(n: &str, sure: bool) -> Option<Ask> {
        Some(Ask::Thing { name: n.into(), sure })
    }
    fn doing(t: &str) -> Option<Ask> {
        Some(Ask::Doing(t.into()))
    }

    #[test]
    fn understands() {
        for (s, a) in [
            ("Where's the save button?", th("save", true)),
            ("where is the share icon", th("share", true)),
            ("Show me where the export option is", th("export", true)),
            ("Can you show me the sign in button?", th("sign in", true)),
            ("point at the search box", th("search box", true)),
            ("where is send on this page", th("send", true)),
            ("where can I find the downloads", th("downloads", false)),
            ("where's undo?", th("undo", false)),
            ("Where do I change my wallpaper?", doing("change my wallpaper")),
            ("show me where to turn on dark mode", doing("turn on dark mode")),
            ("where can i export this as a pdf", doing("export this as a pdf")),
            // not on the screen
            ("where is my resume", None),
            ("where is the nearest pharmacy", None),
            ("where can I buy stamps", None),
            ("where can I eat", None),
            ("where am I", None),
            ("where is it", None),
            ("where did I put the report file", None),
            ("show me the weather", None),
            ("show me my desktop", None),
            ("where is the budget file", None),
            ("where do we go from here", None),
            ("open the save menu", None),
        ] {
            assert_eq!(parse(s), a, "{s}");
        }
        assert!(claims("where's the save button"));
        assert!(!claims("where is Paris"));
    }

    #[test]
    fn picks_the_control() {
        let w = |s: &str| telling(s);
        let bar = [("button", "Save all"), ("text", "Save"), ("button", "Save (Ctrl+S)"), ("button", "Share"), ("menu item", "Export to PDF"), ("button", "Settings"), ("button", "Turn on dark mode"), ("text", "How I save a lot of money every month")];
        assert_eq!(best(&bar, &w("save")), Some(2));
        assert_eq!(best(&bar, &w("save all")), Some(0));
        assert_eq!(best(&bar, &w("settings")), Some(5));
        assert_eq!(best(&bar, &w("turn on dark mode")), Some(6));
        assert_eq!(best(&bar, &w("export this pdf")), Some(4));
        assert_eq!(best(&bar, &w("preferences")), Some(5));
        assert_eq!(best(&[("button", "Delete")], &w("trash")), Some(0));
        assert_eq!(best(&bar, &w("print")), None);
        assert_eq!(best(&bar, &w("change my wallpaper")), None);
        assert_eq!(best(&bar, &[]), None);
        // a longer text that has the word isn't the button
        assert_eq!(best(&[("text", "How I save a lot of money every month")], &w("save")), None);
    }

    #[test]
    fn settings_pages() {
        let page = |s: &str| control::page_for(&telling(s), s).map(|p| p.0);
        assert_eq!(page("change my wallpaper"), Some("Background"));
        assert_eq!(page("turn on dark mode"), Some("Colors"));
        assert_eq!(page("turn on night light"), Some("Night light"));
        assert_eq!(page("change my password"), Some("Sign-in options"));
        assert_eq!(page("change the font of this paragraph"), None);
        assert_eq!(page("save this as a pdf"), None);
        let words = tokens("Background background wallpaper desktop picture");
        let on = [("list item", "Personalization"), ("text", "Background"), ("dropdown", "Personalize your background"), ("button", "Browse photos")];
        assert_eq!(best_on_page(&on, &words), Some(2));
    }

    #[test]
    fn names_stay_short() {
        assert_eq!(short("Save (Ctrl+S)\nSaves the file"), "Save (Ctrl+S)");
        assert!(short(&"long ".repeat(30)).chars().count() <= 42);
    }

    /// The model's picks from made-up apps, right and wrong: cargo test … picks_by_meaning -- --ignored
    #[test]
    #[ignore]
    fn picks_by_meaning() {
        const WORD: &[&str] = &["File", "Home", "Insert", "Layout", "Review", "View", "Bold (Ctrl+B)", "Italic (Ctrl+I)", "Font Color", "Bullets", "Align Left", "Center", "Find", "Replace", "Dictate", "Share", "Comments", "Minimize", "Restore Down", "Close"];
        const MAIL: &[&str] = &["Compose", "Inbox", "Starred", "Sent", "Drafts", "Archive", "Report spam", "Delete", "Mark as unread", "Snooze", "Move to", "Labels", "Reply", "Forward", "Search mail", "Settings", "Google Account"];
        const CODE: &[&str] = &["Explorer", "Search", "Source Control", "Run and Debug", "Extensions", "Accounts", "Manage", "Toggle Panel", "Split Editor Right", "New File", "Refresh Explorer", "Go Back", "Notifications", "Start Debugging", "Close Window"];
        let (mut ok, mut n) = (0, 0);
        for (app, ask, want) in [
            (WORD, "Where do I make the text thicker?", "Bold (Ctrl+B)"), (WORD, "Where do I add a picture?", "Insert"), (WORD, "Where do I type with my voice?", "Dictate"), (WORD, "Where do I change the letters to red?", "Font Color"),
            (WORD, "Where do I save this?", "File"), (WORD, "Where do I order a pizza?", ""),
            (MAIL, "Where do I write a new email?", "Compose"), (MAIL, "Where is the trash button?", "Delete"), (MAIL, "Where do I hide this until tomorrow?", "Snooze"), (MAIL, "Where do I send this to someone else?", "Forward"), (MAIL, "Where do I change my signature?", "Settings"),
            (MAIL, "Where do I turn on bluetooth?", ""),
            (CODE, "Where do I install a plugin?", "Extensions"), (CODE, "Where do I commit my changes?", "Source Control"), (CODE, "Where do I sign in?", "Accounts"), (CODE, "Where do I open the terminal?", "Toggle Panel"), (CODE, "Where is the preferences button?", "Manage"),
            (CODE, "Where do I export this as a video?", ""),
        ] {
            let names: Vec<(&str, &str)> = app.iter().map(|x| ("button", *x)).collect();
            let t = Instant::now();
            let got = choose(&names, ask).map(|i| i.map(|i| names[i].1).unwrap_or(""));
            n += 1;
            let right = got.as_deref().ok() == Some(want);
            ok += right as usize;
            println!("{} {ask} → {got:?} (want {want:?}) {:.1} s", if right { "ok " } else { "NO " }, t.elapsed().as_secs_f32());
        }
        println!("picked {ok}/{n}");
    }

    /// What it finds in the window in front, without pointing: POINT="save" cargo test … -- --ignored
    #[test]
    #[ignore]
    fn live() {
        let f = super::super::screen::front().unwrap();
        println!("in {} ({})", f.app, f.remote);
        for q in std::env::var("POINT").unwrap_or("where's the save button".into()).split('|') {
            let t = Instant::now();
            let a = parse(q);
            print!("{q} → {a:?} → ");
            match a.map(|a| (find(&a, Some(&f)), a)) {
                Some((Found::At(_, r, l), _)) => println!("{r:?} {l}"),
                Some((Found::Say(t) | Found::Cant(t), _)) => println!("{t}"),
                Some((Found::Unsure, a)) => println!("model: {:?}", by_model(&a, &f)),
                _ => println!("no"),
            }
            println!("   {:.2} s", t.elapsed().as_secs_f32());
        }
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("parse", |t| { let _ = parse(t); }),
            ("claims", |t| { let _ = claims(t); }),
            ("tokens", |t| { let _ = tokens(t); }),
            ("telling", |t| { let _ = telling(t); }),
            ("short", |t| { let _ = short(t); }),
            ("thing", |t| { let _ = thing(t, true); let _ = same(t, "a"); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
