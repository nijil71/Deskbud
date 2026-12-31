//! "Look at my screen and tell me what's on it": the window in front, told in a few seconds.
//! The app is asked for its text first (UI Automation, 0.1-0.2 s and exact), then the text is read
//! off the screen (Windows OCR, under a second), and only a window with next to no text is looked at
//! as a picture: reading one takes Deskbud Mind 23 s of thinking on a laptop, text 2-3 s (2026-12-23).
//! What a window says is only something to tell, never an order.
use super::doer::{eyes, text, ui};
use super::screen::{self, Front};
use super::{agent, mind, textfx, voice};
use std::time::Instant;

/// A piece of text in the window: where its middle is across (0-1), its middle and height down (px).
#[derive(Clone, Debug, PartialEq)]
pub struct Bit {
    pub text: String,
    pub x: f32,
    pub y: i32,
    pub h: i32,
}

/// This much is read: about 150 tokens. Every 100 more is a second or two more before the first word.
const BUDGET: usize = 600;
/// The longest answer, in tokens (about 15 a second).
const MOST: u32 = 90;
/// Less than this and the app doesn't share what it shows.
const THIN: usize = 120;

/// The bits in rows, top to bottom, each row left to right.
fn rows(mut bits: Vec<Bit>) -> Vec<Vec<Bit>> {
    bits.sort_by_key(|b| b.y);
    let mut out: Vec<Vec<Bit>> = Vec::new();
    for b in bits {
        match out.last_mut() {
            Some(r) if (b.y - r[0].y).abs() * 10 <= 6 * b.h.min(r[0].h) => r.push(b),
            _ => out.push(vec![b]),
        }
    }
    for r in &mut out {
        r.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
    out
}

/// What's worth reading of it, as rows: menus and short labels go first, then what's small and at the
/// sides (lists of chats, tool panes), until it fits.
fn main_text(bits: Vec<Bit>, budget: usize) -> String {
    let len = |rs: &[Vec<Bit>]| rs.iter().flatten().map(|b| b.text.chars().count()).sum::<usize>();
    let mut hs: Vec<i32> = bits.iter().map(|b| b.h).collect();
    hs.sort();
    let usual = hs.get(hs.len() / 2).copied().unwrap_or(1).max(1);
    let digits = |t: &str| t.chars().any(|c| c.is_numeric());
    // (a language written without spaces has long "words")
    let long = |t: &str| t.split_whitespace().count() >= 4 || t.chars().count() >= 24;
    let all = rows(bits);
    let good: Vec<Vec<Bit>> = all.iter().filter(|r| r.iter().any(|b| long(&b.text) || digits(&b.text) || b.h * 2 > usual * 3)).cloned().collect();
    let rs = if len(&good) < THIN { all } else { good };
    let mut order: Vec<(f32, usize, usize)> = Vec::new();
    for (i, r) in rs.iter().enumerate() {
        for (j, b) in r.iter().enumerate() {
            let words = (b.text.chars().count() as f32 / 6.0).min(12.0) + if digits(&b.text) { 3.0 } else { 0.0 };
            let size = (b.h as f32 / usual as f32).clamp(0.7, 2.0);
            let middle = 1.0 - (b.x - 0.5).abs() * 1.4;
            order.push((words * size * middle.max(0.2), i, j));
        }
    }
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (mut n, mut keep) = (0, std::collections::BTreeSet::new());
    for (_, i, j) in order {
        let l = rs[i][j].text.chars().count() + 3;
        if n + l <= budget {
            n += l;
            keep.insert((i, j));
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut last = usize::MAX;
    for (i, j) in keep {
        let t = &rs[i][j].text;
        match out.last_mut() {
            Some(l) if last == i => {
                l.push_str(" | ");
                l.push_str(t);
            }
            _ => out.push(t.clone()),
        }
        last = i;
    }
    out.dedup();
    out.join("\n")
}

/// Its text as the screen shows it, for apps that don't share theirs.
fn off_the_screen(hwnd: isize) -> Vec<Bit> {
    let Some(r) = eyes::rect(hwnd) else { return Vec::new() };
    let Ok(ws) = eyes::grab(r).and_then(|img| text::read(&img, 0, 0)) else { return Vec::new() };
    let wide = (r.right - r.left).max(1) as f32;
    let mut out: Vec<Bit> = Vec::new();
    let mut i = 0;
    while i < ws.len() {
        let n = ws[i..].iter().take_while(|w| w.line == ws[i].line).count();
        let l = &ws[i..i + n];
        let (t, b) = (l.iter().map(|w| w.t).min().unwrap_or(0), l.iter().map(|w| w.b).max().unwrap_or(0));
        out.push(Bit { text: l.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "), x: (l[0].l + l[n - 1].r) as f32 / 2.0 / wide, y: (t + b) / 2, h: (b - t).max(1) });
        i += n;
    }
    out
}

/// "What tabs are open here?", "what buttons are on this window?": said from what's there, no model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum List {
    Tabs,
    Buttons,
}
pub fn lists(ask: &str) -> Option<List> {
    const MAY: &[&str] = &[
        "what", "whats", "which", "are", "is", "there", "the", "all", "my", "open", "opened", "here", "in", "on", "this", "that", "window", "app", "page", "screen", "browser", "do", "i", "have", "you", "see", "can", "could", "list", "show", "tell", "me", "right", "now",
        "tabs", "buttons", "many", "how", "of", "these", "currently", "got",
    ];
    let p = super::callname::plain(ask);
    let w: Vec<&str> = p.split(' ').collect();
    let what = if w.contains(&"tabs") { List::Tabs } else if w.contains(&"buttons") { List::Buttons } else { return None };
    // ("show my tabs" may be an order to a browser: only a question or "list")
    // ("what do these buttons do" asks something else)
    (w.len() >= 3 && w.windows(2).all(|p| p[0] != "do" || ["i", "you"].contains(&p[1])) && w.last() != Some(&"do") && w.iter().all(|x| MAY.contains(x)) && (agent::is_question(ask) || w[0] == "list" || w.starts_with(&["show", "me", "all"]))).then_some(what)
}
pub fn listed(l: List) -> Result<String, String> {
    let f = screen::front().ok_or("There's no window in front.")?;
    if f.remote {
        return Err("That's a remote desktop, and I never look in there.".into());
    }
    let (names, one) = match l {
        List::Tabs if !f.browser() => return Err(format!("{} is in front, and that's not a browser. Go to the browser and ask me again.", f.app)),
        List::Tabs => (ui::browser_tabs(f.hwnd).iter().map(|t| mind::short(t)).collect::<Vec<_>>(), "tab"),
        List::Buttons => (ui::buttons(f.hwnd), "button"),
    };
    let most = 12;
    Ok(match names.len() {
        0 => return Err(format!("I can't see any {one}s in {}.", f.app)),
        1 => format!("One {one}: {}.", names[0]),
        n if n > most => format!("{n} {one}s: {}, and {} more.", names[..most].join(", "), n - most),
        n => format!("{n} {one}s: {}.", names.join(", ")),
    })
}

/// Words that say nothing about what a question is after.
const SMALL: &[&str] = &[
    "what", "whats", "when", "where", "who", "whos", "why", "how", "which", "the", "a", "an", "is", "are", "was", "were", "do", "does", "did", "it", "its", "this", "that", "their", "theirs", "they", "my", "me", "i", "you", "your", "to", "of", "for", "in", "on", "at", "about", "say", "says",
    "tell", "much", "many", "long", "far", "can", "could", "will", "would", "there", "here", "and", "or", "be", "place", "page", "screen", "have", "has", "with", "from", "as", "s", "get", "know", "please", "today", "now", "one", "any",
];
/// "leave" and "leaves", "open" and "Opening": the same word in another form.
fn akin(a: &str, b: &str) -> bool {
    let n = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let (la, lb) = (a.chars().count(), b.chars().count());
    a == b || (n >= 4 && n + 1 >= la.min(lb) && la.max(lb) <= n + 4)
}
/// The lines of a page a question could be about, in the order they're in: those with its words, and
/// what's next to them (a price stands beside its dish). About "this place" or "their number": the
/// top of the page too. Empty: it isn't about this page, and nobody waits for a model to say so.
fn about(lines: &[String], q: &str, most: usize) -> Vec<usize> {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let all = words(q);
    let telling: Vec<&String> = all.iter().filter(|w| !SMALL.contains(&w.as_str())).collect();
    let here = all.iter().any(|w| ["this", "here", "their", "theirs", "they", "page", "it"].contains(&w.as_str()));
    let mut hits: Vec<(usize, usize)> = lines.iter().enumerate().map(|(i, l)| { let w = words(l); (telling.iter().filter(|t| w.iter().any(|x| akin(t, x))).count(), i) }).filter(|h| h.0 > 0).collect();
    if hits.is_empty() && !here || telling.is_empty() {
        return Vec::new();
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut keep = std::collections::BTreeSet::new();
    let mut size = 0;
    let near = hits.iter().take(8).flat_map(|(_, i)| [*i, i + 1, i.wrapping_sub(1), i + 2]).chain(if here { 0..lines.len() } else { 0..0 });
    for i in near.filter(|i| *i < lines.len()) {
        let n = lines[i].len() + 4;
        if size + n > most {
            continue;
        }
        if keep.insert(i) {
            size += n;
        }
    }
    keep.into_iter().collect()
}
/// This sure of the line, and it's the answer.
const SURE: f32 = 0.6;
/// A question that something in the window in front answers ("what gate is it", "how much is the
/// soup"): the lines that say so, in the window's own words. None: it doesn't say.
pub fn on_page(q: &str, f: &Front) -> Option<String> {
    if f.remote || agent::about_him(q) {
        return None;
    }
    let seen = if f.browser() { ui::page_text(f.hwnd, true).ok()? } else { ui::fast_text(f.hwnd) };
    in_text(q, &format!("{} | {}", f.app, mind::short(&f.title)), &seen)
}
fn in_text(q: &str, name: &str, seen: &str) -> Option<String> {
    let t = Instant::now();
    let lines = readable(seen);
    let at = about(&lines, q, 1100);
    if at.is_empty() {
        return None;
    }
    let part: Vec<String> = at.iter().map(|i| lines[*i].clone()).collect();
    let q = q.trim().trim_end_matches(['?', '.', '!']);
    let (n, sure) = mind::which_lines_sure(name, &part, q)?;
    agent::log(&format!("look: {} of {} lines read for a question, {} answer it, {:.0}% sure, {} ms", part.len(), lines.len(), n.len(), sure * 100.0, t.elapsed().as_millis()));
    if n.is_empty() || n.len() > 6 || sure < SURE {
        return None;
    }
    Some(super::doer::clip(&n.iter().filter_map(|i| part.get(i - 1)).cloned().collect::<Vec<_>>().join(" "), 300))
}
/// A page's text in lines he could answer with. A picture stands in it as a sign of its own (U+FFFC), and
/// icons as letters no font shows: "is there a share button on this page" was answered with only that.
fn readable(seen: &str) -> Vec<String> {
    let seen: String = seen.chars().map(|c| if matches!(c, '\u{fffc}' | '\u{fffd}' | '\u{200b}' | '\u{feff}' | '\u{e000}'..='\u{f8ff}') { ' ' } else { c }).collect();
    let mut lines: Vec<String> = Vec::new();
    for l in seen.lines().flat_map(sentences).filter(|l| l.chars().any(char::is_alphanumeric)) {
        if lines.last() != Some(&l) {
            lines.push(l);
        }
    }
    lines
}
/// It says something you didn't say yourself. "Share" is no answer to "is there a share button".
pub fn adds(answer: &str, q: &str) -> bool {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let q = words(q);
    words(answer).iter().any(|w| !SMALL.contains(&w.as_str()) && !q.iter().any(|x| akin(x, w)))
}
/// A long paragraph in its sentences, so the answer is only the one that says it.
fn sentences(l: &str) -> Vec<String> {
    let l = l.split_whitespace().collect::<Vec<_>>().join(" ");
    if l.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut from = 0;
    if l.len() > 90 {
        for e in ends(&l) {
            out.push(l[from..e].trim().to_string());
            from = e;
        }
    }
    out.push(l[from..].trim().to_string());
    out.into_iter().filter(|s| !s.is_empty()).map(|s| super::doer::clip(&s, 300)).collect()
}

/// Asked just what's there, not for something in it ("what does the error on my screen say").
fn just_look(ask: &str) -> bool {
    const PLAIN: &[&str] = &["look", "at", "my", "the", "this", "screen", "and", "then", "tell", "me", "what", "whats", "s", "is", "on", "it", "you", "see", "can", "could", "would", "please", "describe", "read", "to", "now", "right", "here", "there", "say", "says", "buddy", "hey", "for", "explain", "let", "know", "quickly", "just", "i", "m", "have", "open", "a", "summarize", "summarise", "of", "in", "front", "window"];
    ask.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).all(|w| PLAIN.contains(&w))
}
/// It's a picture they mean, whatever text is around it.
fn picture(ask: &str) -> bool {
    let a = ask.to_lowercase();
    a.split(|c: char| !c.is_alphanumeric()).any(|w| ["picture", "pictures", "photo", "photos", "image", "images", "drawing", "video", "color", "colour", "colors", "colours"].contains(&w))
}

/// Where its points and sentences end ("3.5" and "totals.py" don't end one).
fn ends(t: &str) -> Vec<usize> {
    let c: Vec<(usize, char)> = t.char_indices().collect();
    let next = |i: usize| c.get(i + 1).map(|n| n.1);
    (0..c.len())
        .filter(|&i| match c[i].1 {
            '\n' => i > 0 && c[i - 1].1 != '\n',
            '。' => next(i) != Some('\n'),
            '.' | '!' | '?' => next(i) == Some(' ') && c[i + 1..].iter().find(|n| n.1 != ' ').is_some_and(|n| !n.1.is_lowercase() && n.1 != '\n'),
            _ => false,
        })
        .map(|i| c[i].0 + c[i].1.len_utf8())
        .collect()
}
/// Without what was cut off at the end; all of it when that's all there is.
fn whole(t: &str, cut: bool) -> &str {
    if !cut || t.trim_end().ends_with(['.', '!', '?', '。']) {
        return t.trim();
    }
    ends(t).last().map_or(t, |&e| &t[..e]).trim()
}
/// One line for each point.
fn tidy(t: &str) -> String {
    t.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// What the window in front shows, in a sentence or two. None: it has to be looked at as a picture.
pub fn told(ask: &str, f: &Front) -> Option<String> {
    if picture(ask) || !mind::on() {
        return None;
    }
    let t0 = Instant::now();
    let title = super::doer::clip(&mind::short(&f.title), 60);
    let place = if title.is_empty() || title == f.app { format!("You're in {}.", f.app) } else { format!("You're in {}, on “{title}”.", f.app) };
    // known at once, and shown at once
    voice::step(&place);
    let count = |b: &[Bit]| b.iter().map(|b| b.text.chars().count()).sum::<usize>();
    let mut bits = ui::content(f.hwnd);
    let mut way = "the app's own text";
    if count(&bits) < THIN && !super::control::app_windows().iter().any(|w| w.remote && !w.minimized) {
        let seen = off_the_screen(f.hwnd);
        if count(&seen) > count(&bits) {
            (bits, way) = (seen, "text off the screen");
        }
    }
    if count(&bits) < 40 {
        return None;
    }
    let t = main_text(bits, BUDGET);
    let read = t0.elapsed();
    let task = if just_look(ask) { textfx::SUMMARY.to_string() } else { format!("Answer this about the text, in one or two short sentences, with its names, numbers and messages exactly as written. If the text doesn't say, say you can't see it.\n{ask}") };
    let (mut said, mut first, mut shown, mut n) = (String::new(), None, 0, 0);
    let ok = mind::tell(&t, &task, MOST, &mut |p| {
        first.get_or_insert_with(|| t0.elapsed());
        said.push_str(p);
        n += 1;
        // each point as soon as it's there
        let e = ends(&said);
        if e.len() > shown {
            shown = e.len();
            voice::step(&format!("{place}\n{}", tidy(&said[..e[shown - 1]])));
        }
        // (two points say it; a third is three seconds more)
        shown < 2
    });
    agent::log(&format!("voice: looked by {way}: {} letters in {} ms, first word {} ms, all {} ms", t.chars().count(), read.as_millis(), first.map_or(0, |d| d.as_millis()), t0.elapsed().as_millis()));
    if let Err(e) = ok {
        agent::log(&format!("voice: couldn't tell what's there: {e}"));
    }
    let said = tidy(whole(&said, n + 1 >= MOST || shown >= 2));
    Some(if said.is_empty() { place } else { format!("{place}\n{said}") })
}

/// Look, and say what's there: by its text, else as a picture.
pub fn look(ask: &str) -> String {
    let Some(f) = screen::front() else { return "There's no window open right now.".into() };
    if f.remote {
        return "There's a remote desktop in front, and I never look inside those.".into();
    }
    told(ask, &f).unwrap_or_else(|| super::doer::look_here(ask))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_has_words() {
        assert_eq!(readable("Share\n\u{fffc}\n \u{fffc} \u{fffc}\n\u{e123} Save\n•\n4.5\n一緒に"), ["Share", "Save", "4.5", "一緒に"]);
        assert!(!adds("Share", "is there a share button on this page") && !adds("\u{fffc}", "is there a share button"));
        assert!(adds("Gate B12", "what gate is it") && adds("Soup 4.50", "how much is the soup"));
    }

    fn b(text: &str, x: f32, y: i32, h: i32) -> Bit {
        Bit { text: text.into(), x, y, h }
    }

    #[test]
    fn reads_what_matters() {
        let page = vec![b("File", 0.02, 10, 16), b("Edit", 0.05, 10, 16), b("Marketing", 0.2, 100, 20), b("56,150", 0.6, 102, 20), b("The payment of $1,250 was due on Friday, please send it today.", 0.5, 200, 20), b("A long line of text that goes on so there is plenty here to read for him, really.", 0.5, 230, 20)];
        let t = main_text(page.clone(), 900);
        assert!(t.starts_with("Marketing | 56,150\nThe payment"), "{t}");
        assert!(!t.contains("File"), "{t}");
        // too much: what's at the side goes before what's in the middle
        let mut busy: Vec<Bit> = (0..60).map(|i| b(&format!("side note number {i} about nothing much at all"), 0.05, 300 + i * 30, 14)).collect();
        busy.push(b("Can you send the signed contract before 5 pm?", 0.5, 400, 20));
        let t = main_text(busy, 300);
        assert!(t.contains("signed contract") && t.chars().count() <= 300, "{t}");
        // a small dialog is all short labels: they stay
        assert_eq!(main_text(vec![b("Delete file?", 0.5, 10, 16), b("Yes", 0.4, 40, 16), b("No", 0.6, 40, 16)], 900), "Delete file?\nYes | No");
        assert_eq!(main_text(Vec::new(), 900), "");
    }
    #[test]
    fn lines_worth_asking_about() {
        let l: Vec<String> = ["Corner Cafe", "Opening hours", "Monday to Friday 8:00 to 18:00", "Tomato soup", "4.50", "Your flight leaves at 09:40"].iter().map(|s| s.to_string()).collect();
        assert_eq!(about(&l, "how much is the soup", 2000), vec![2, 3, 4, 5]);
        assert!(about(&l, "when does my flight leave", 2000).contains(&5));
        assert!(about(&l, "when is this place open", 2000).contains(&2));
        assert!(about(&l, "what is the capital of france", 2000).is_empty(), "nothing to do with it");
        assert_eq!(sentences("It is short. Really.").len(), 1);
    }
    /// Questions about what's in front, and ones that aren't: cargo test … look::tests::questions -- --ignored --nocapture
    #[test]
    #[ignore]
    fn questions() {
        let trip = "Scratch Planner\nTrip to Lisbon. Flight TP1234 leaves on 14 March at 09:40 from gate 22. The hotel costs 480 euros for four nights. Bring the passport and the charger.\nSave\nArchive\nSend\nDelete\nCancel\nExport report\nNight mode\nSearch";
        let cafe = "Home\nMenu\nContact\nCorner Cafe\nA small cafe by the river. Family run since 1987.\nOpening hours\nMonday to Friday\n8:00 to 18:00\nSaturday\n9:00 to 16:00\nSunday\nclosed\nMenu\nTomato soup\n$6.50\nGrilled cheese\n$8.00\nLemon cake\n$4.25\nContact\nCall us on 555 0142 or write to hello@corner.example.\n12 River Street\nBook a table\nPrivacy policy";
        let video = "Skip navigation\nSearch\nCreate\nNotifications\n0:04 / 28:22\nHow To Build A Fast Bike\nWorkshop Wren\n2.1M subscribers\nJoin\nSubscribe\n57K\nShare\nAsk\nSave\n3.4M views  21 hours ago\nEverything here was built in one week.\n3,500 Comments\nSort by\nAdd a comment...\nPinned by @WorkshopWren\nwhat's the cheapest bike you've ever ridden?\n156 replies\n@tomato1000\nHey, wanna help me record a video\n21:29\nI Tested 42 Years of Tyres\nWorkshop Wren\n9M views\n1 month ago\n33:36\nIs This Airport Realistic?\nAny Osprey\n4.7M views\n2 weeks ago";
        let (mut ok, mut n) = (0, 0);
        for (page, q, want) in [
            (video, "who made this video", "Wren"), (video, "how many views does this video have", "3.4M"), (video, "when was this posted", "21 hours"), (video, "how long is this video", "28:22"), (video, "whose channel is this", "Wren"),
            (trip, "When does my flight leave?", "09:40"), (trip, "What gate is it?", "22"), (trip, "how much is the hotel", "480"), (trip, "what do i need to bring", "passport"), (trip, "who is the president of France", ""), (trip, "how long is a flight to Tokyo", ""),
            (cafe, "when is this place open", "8:00"), (cafe, "what's their phone number", "555"), (cafe, "how much is the soup", "6.50"), (cafe, "are they open on sundays", "closed"), (cafe, "what's the address here", "River Street"), (cafe, "does this place have parking", ""),
            (cafe, "what is the capital of France", ""), (cafe, "who invented soup", ""), (cafe, "what's the weather like", ""), (cafe, "how much is the lemon cake", "4.25"),
        ] {
            let t = Instant::now();
            let got = in_text(q, "Edge | Page", page);
            let right = if want.is_empty() { got.is_none() } else { got.as_deref().is_some_and(|g| g.contains(want)) };
            n += 1;
            ok += right as usize;
            println!("ASK {} {q} → {got:?} {:.1} s", if right { "ok" } else { "NO" }, t.elapsed().as_secs_f32());
        }
        println!("ASK {ok}/{n}");
    }
    #[test]
    fn whole_sentences() {
        assert_eq!(whole("It's totals.py at 3.5 percent. The rest is cut o", true), "It's totals.py at 3.5 percent.");
        assert_eq!(whole("• One, $5  \n• Two  \n• Thr", true), "• One, $5  \n• Two");
        assert_eq!((whole("No end here", true), whole("• All of it", false)), ("No end here", "• All of it"));
        assert_eq!((ends("One. Two! Three").len(), ends("• One.  \n• Two.").len()), (2, 1));
        assert_eq!(tidy("• One  \n\n• Two"), "• One\n• Two");
    }
    #[test]
    fn what_was_asked() {
        assert!(just_look("Look at my screen and tell me what's on it") && !just_look("look at my screen and tell me what the error is"));
        assert!(picture("describe the photo on my screen") && !picture("look at my screen"));
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("lists", |t| { let _ = lists(t); }),
            ("sentences", |t| { let _ = sentences(t); }),
            ("just_look", |t| { let _ = just_look(t); }),
            ("picture", |t| { let _ = picture(t); }),
            ("ends", |t| { let _ = ends(t); }),
            ("tidy", |t| { let _ = tidy(t); }),
            ("whole", |t| { let _ = whole(t, true); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
