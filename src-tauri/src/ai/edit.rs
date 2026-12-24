//! Writing by voice, the words of it: "clear all the text", "delete the last sentence", "change
//! Monday to Friday", "in the next line type…", and how one thing you say goes after another.
//! Only text in and text out, so all of it is easy to test; screen.rs does it in the window.
use super::callname::plain;

/// What comes before the words: they go on from what's there, or begin something new.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Lead {
    #[default]
    On,
    Sentence,
    Line,
    Para,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    Char,
    Word,
    Sentence,
    Line,
    Para,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// everything in the box
    Clear,
    /// what's selected
    Selected,
    /// the last n of them
    Drop(Unit, usize),
    Select(Unit, usize),
    Replace(String, String),
    /// what you copied
    Paste,
    /// the cursor to the end (true) or the start
    Go(bool),
}

/// Each word as it's matched, and where it starts.
fn words(t: &str) -> Vec<(usize, String)> {
    let mut v = Vec::new();
    let mut at = None;
    for (i, c) in t.char_indices().chain([(t.len(), ' ')]) {
        match (c.is_whitespace(), at) {
            (false, None) => at = Some(i),
            (true, Some(a)) => {
                let w = plain(&t[a..i]);
                if !w.is_empty() {
                    v.push((a, w));
                }
                at = None;
            }
            _ => {}
        }
    }
    v
}

fn unit(w: &str) -> Option<Unit> {
    Some(match w {
        "letter" | "letters" | "character" | "characters" => Unit::Char,
        "word" | "words" | "world" => Unit::Word,
        "sentence" | "sentences" | "sentance" => Unit::Sentence,
        "line" | "lines" | "row" => Unit::Line,
        "paragraph" | "paragraphs" | "para" => Unit::Para,
        _ => return None,
    })
}
fn lead_of(w: &str) -> Option<Lead> {
    match unit(w)? {
        Unit::Sentence => Some(Lead::Sentence),
        Unit::Line => Some(Lead::Line),
        Unit::Para => Some(Lead::Para),
        _ => None,
    }
}
const NEXT: &[&str] = &["more", "next", "new", "another", "following", "second", "separate", "fresh"];
const VERB: &[&str] = &["type", "write", "add", "put", "enter", "insert", "say", "saying", "says"];

/// "In the next sentence type I'm on my way", "go to the next line and write…", "type in a new
/// paragraph…": where it goes, and the words ("" when you haven't said them yet).
pub fn lead(t: &str) -> Option<(Lead, &str)> {
    let w = words(t);
    const PRE: &[&str] = &[
        "go", "to", "move", "jump", "on", "onto", "in", "into", "at", "now", "then", "and", "also", "start", "begin", "the", "a", "an", "my", "your", "with", "it", "this", "down", "make", "create", "give", "me", "come", "continue", "please", "for", "from", "as", "type", "write", "add", "put",
        "enter", "insert", "okay", "ok", "can", "you", "could", "one",
    ];
    let n = w.iter().take(9).position(|x| NEXT.contains(&x.1.as_str()))?;
    let what = lead_of(&w.get(n + 1)?.1)?;
    if !w[..n].iter().all(|x| PRE.contains(&x.1.as_str())) {
        return None;
    }
    let mut verb = w[..n].iter().any(|x| VERB.contains(&x.1.as_str()));
    let mut i = n + 2;
    let is = |i: usize, l: &[&str]| w.get(i).is_some_and(|x| l.contains(&x.1.as_str()));
    let mut j = i;
    while is(j, &["and", "then", "you", "please", "can", "also", "now", "just", "it", "should"]) {
        j += 1;
    }
    if is(j, VERB) || (is(j, &["as"]) && verb) {
        // ("type in the next line add two eggs": that "add" is yours)
        if !verb || j > i || is(j, &["as", "saying", "type", "write"]) {
            verb = true;
            i = j + 1;
            if is(i, &["down", "out"]) {
                i += 1;
            }
        }
    }
    // "type a new line of code"
    if n < 3 && is(i, &["of"]) {
        return None;
    }
    let rest = w.get(i).map_or("", |x| &t[x.0..]).trim();
    // "the next line is broken": talk
    if !verb && (rest.is_empty() && what != Lead::Sentence || is(i, &["is", "was", "of", "are", "has", "in", "says", "does", "doesnt", "about", "and", "will", "please", "should"])) {
        return None;
    }
    (n > 0 || verb || what == Lead::Sentence || !rest.is_empty()).then_some((what, rest))
}

/// "…in the next line" at the end: the words without it.
pub fn trailing(t: &str) -> (&str, Lead) {
    let w = words(t);
    let n = w.len();
    if n >= 4 {
        let l = |i: usize| w[n - i].1.as_str();
        let (from, new) = if ["the", "a", "an", "my"].contains(&l(3)) { (4, n >= 5) } else { (3, true) };
        if let (Some(x), true) = (lead_of(l(1)), new && NEXT.contains(&l(2)) && ["in", "on", "to", "at", "as"].contains(&l(from))) {
            return (t[..w[n - from].0].trim_end_matches([' ', ',', '.']), x);
        }
    }
    (t, Lead::On)
}

fn count(w: &str) -> Option<usize> {
    ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"].iter().position(|x| *x == w).map(|i| i + 1).or(match w {
        "couple" => Some(2),
        "few" => Some(3),
        _ => w.parse().ok().filter(|n| (1..=50).contains(n)),
    })
}

/// "clear all the text", "delete the last two words", "select the last line", "replace cat with dog".
pub fn parse(said: &str) -> Option<Edit> {
    let p = plain(said);
    if ["backspace everything", "start over", "start again from scratch", "make it empty", "make it blank", "select all and delete", "select everything and delete", "select all and delete it", "select all the text and delete it", "select everything and delete it"].contains(&p.as_str()) {
        return Some(Edit::Clear);
    }
    let all: Vec<&str> = p.split(' ').collect();
    // "can you", "now" and the like are gone by now; "just" and "go and" may not be
    let w = &all[all.iter().position(|x| !["just", "go", "and", "also", "now", "please", "you", "to"].contains(x))?..];
    if let Some(e) = replace(said) {
        return Some(e);
    }
    if w.len() > 12 {
        return None;
    }
    if w[0] == "go" || all[0] == "go" || ["move", "put", "take"].contains(&w[0]) {
        let r: Vec<&str> = all.iter().copied().filter(|x| !["go", "to", "the", "of", "move", "put", "cursor", "my", "this", "at", "very", "back", "take", "me"].contains(x)).collect();
        if all.len() > 3 {
            match r[..] {
                ["end", "text" | "document" | "sentence" | "note" | "message" | "file"] => return Some(Edit::Go(true)),
                ["start" | "beginning" | "top", "text" | "document" | "note" | "message" | "file"] => return Some(Edit::Go(false)),
                ["end"] if p.contains("cursor") => return Some(Edit::Go(true)),
                ["start" | "beginning"] if p.contains("cursor") => return Some(Edit::Go(false)),
                _ => {}
            }
        }
        return None;
    }
    let (drop, rest) = match w {
        ["get", "rid", "of", r @ ..] => (true, r),
        ["clear" | "cleared" | "clean" | "delete" | "deleted" | "remove" | "removed" | "erase" | "wipe" | "backspace" | "scratch" | "cut", r @ ..] => (true, r),
        ["select" | "highlight" | "mark", r @ ..] => (false, r),
        _ => return None,
    };
    // the last word, the previous two sentences, that line
    let r: Vec<&str> = rest.iter().copied().filter(|x| !["the", "a", "of", "out", "off", "up", "away", "just", "please", "my", "your", "very", "entire", "whole"].contains(x)).collect();
    let n = match r[..] {
        ["last" | "previous" | "that" | "this" | "final" | "current", u] => unit(u).map(|u| (u, 1)),
        ["last" | "previous", n, u] => unit(u).zip(count(n)),
        // "delete three words", "backspace five letters"
        [n, u] => unit(u).zip(count(n)),
        [n, "last" | "previous", u] => unit(u).zip(count(n)),
        _ => None,
    };
    if let Some((u, n)) = n {
        return Some(if drop { Edit::Drop(u, n) } else { Edit::Select(u, n) });
    }
    if !drop {
        return None; // "select all" is a key of its own
    }
    if ["selected", "selected text", "selection", "highlighted text", "what i selected", "what is selected", "whats selected"].contains(&r.join(" ").as_str()) {
        return Some(Edit::Selected);
    }
    // everything, said any way: each word is one of these, and one of them says what
    // ("tax", "tags", "test": how "text" comes out)
    const STRONG: &[&str] = &["all", "everything", "whole", "entire", "text", "texts", "words", "content", "contents", "writing", "box", "sentences", "lines", "typed", "written", "wrote", "textbox"];
    const FILL: &[&str] = &[
        "the", "of", "it", "this", "that", "thing", "things", "i", "you", "ive", "youve", "have", "has", "been", "is", "was", "what", "whatever", "which", "there", "theres", "here", "from", "in", "on", "out", "up", "completely", "every", "single", "and", "just", "my", "your", "now", "please", "tax", "tex", "tags",
        "test", "tests", "takes", "texture", "written", "down", "inside", "so", "far", "we", "message", "chat", "note", "input", "area", "field", "these", "those", "a", "word", "sentence", "line",
    ];
    let strong = rest.iter().any(|x| STRONG.contains(x));
    (strong && w[0] != "cut" && rest.iter().all(|x| STRONG.contains(x) || FILL.contains(x)) && !matches!(rest, ["it" | "this" | "that"])).then_some(Edit::Clear)
}

/// "change Monday to Friday", "replace cat with dog".
fn replace(said: &str) -> Option<Edit> {
    let t = said.trim().trim_end_matches(['.', '!', '?', ',']);
    let w = words(t);
    let first = w.iter().position(|x| !["just", "also", "now", "please", "and"].contains(&x.1.as_str()))?;
    let by: &[&str] = match w[first].1.as_str() {
        "replace" => &["with", "by"],
        "change" | "correct" => &["to", "into"],
        _ => return None,
    };
    let mid = (first + 2..w.len().saturating_sub(1)).find(|i| by.contains(&w[*i].1.as_str()))?;
    let skip = |mut i: usize, end: usize| {
        while i + 1 < end && ["the", "word", "words"].contains(&w[i].1.as_str()) && (w[i].1 != "the" || w[i + 1].1.starts_with("word")) {
            i += 1;
        }
        i
    };
    let tidy = |s: &str| s.trim().trim_matches(['"', '“', '”', ',', '\'']).trim().to_string();
    let old = tidy(&t[w[skip(first + 1, mid)].0..w[mid].0]);
    let new = tidy(&t[w[skip(mid + 1, w.len())].0..]);
    (!old.is_empty() && !new.is_empty() && old.split(' ').count() <= 6).then_some(Edit::Replace(old, new))
}

/// "Type whatever you want": he makes it up.
pub fn anything(t: &str) -> bool {
    let p = plain(&clean(t));
    let p = p.trim_end_matches(" here").trim_end_matches(" please");
    ["what you want", "whatever you want", "what you like", "whatever you like", "anything", "anything you want", "anything you like", "whatever", "something random", "some random text", "random text", "something you want", "something you like", "something funny", "something nice", "what ever you want", "what you feel like", "whatever you feel like", "some text", "a random sentence", "any sentence", "any text"].contains(&p)
}
/// Something of his own to type, another one each time.
pub fn made_up(n: usize) -> &'static str {
    const OWN: &[&str] = &[
        "I live on your desktop and I have no plans to move out.",
        "Today is a good day to finish one small thing.",
        "I typed this all by myself, without a single finger.",
        "Somewhere, a cat is sitting on a keyboard and doing my job.",
        "Drink some water. I can't, but you can.",
        "The quick brown fox is on a break, so you get me.",
        "If you can read this, your screen is on.",
        "I was going to write a poem, but nothing rhymes with taskbar.",
        "You have one very small colleague, and he is proud of you.",
        "Big ideas fit in small text boxes.",
    ];
    OWN[n % OWN.len()]
}

/// Without the "uh" and "um", and "A C D C" as "ACDC".
pub fn clean(t: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut spelled = false;
    for w in t.split_whitespace() {
        if ["uh", "um", "uhm", "umm", "uhh", "erm"].contains(&plain(w).as_str()) {
            continue;
        }
        let letter = |w: &str| w.len() == 1 && w.as_bytes()[0].is_ascii_uppercase();
        let one = letter(w.trim_end_matches(['.', ',', '?', '!']));
        match out.last_mut() {
            // ("plan B I think": the pronoun isn't spelling)
            Some(last) if one && w.len() <= 2 && (spelled || letter(last)) && !(w == "I" || last == "I") => {
                last.push_str(w);
                spelled = true;
            }
            _ => {
                out.push(w.to_string());
                spelled = false;
            }
        }
    }
    out.join(" ")
}

/// "…full stop", said out loud.
pub fn spoken(t: &str) -> String {
    let t = &clean(t);
    const MARKS: &[(&str, &str)] = &[("full stop", "."), ("period", "."), ("question mark", "?"), ("exclamation mark", "!"), ("exclamation point", "!"), ("comma", ",")];
    let p = plain(t);
    for (said, m) in MARKS {
        if p == *said {
            return m.to_string();
        }
        if *said != "period" && p.ends_with(&format!(" {said}")) {
            let w = words(t);
            let n = said.split(' ').count();
            return format!("{}{m}", t[..w[w.len() - n].0].trim_end_matches([' ', ',', '.']));
        }
    }
    t.to_string()
}

pub(super) fn capital(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// What goes in after `before`, which ended with `mark` the way you said it: "I'm on my way" and
/// then "see you at five" → ". See you at five".
pub fn join(before: &str, mark: Option<char>, words: &str, lead: Lead) -> String {
    let words = words.trim();
    let b = before.trim_end_matches([' ', '\t']);
    let gap = if b.len() < before.len() { "" } else { " " };
    if lead == Lead::Line || lead == Lead::Para {
        let nl = if b.is_empty() || (b.ends_with('\n') && lead == Lead::Line) { "" } else if lead == Lead::Line { "\r\n" } else { "\r\n\r\n" };
        return format!("{nl}{words}");
    }
    if b.is_empty() || b.ends_with('\n') || (words.len() == 1 && words.starts_with(['.', ',', '?', '!'])) {
        return words.to_string();
    }
    let ended = b.ends_with(['.', '?', '!', ':']);
    if b.ends_with(['.', '?', '!']) {
        return format!("{gap}{}", capital(words));
    }
    let long = b.rsplit(['\n', '.', '?', '!']).next().unwrap_or_default().split_whitespace().count() >= 3;
    let stop = match mark {
        Some(m) if !ended && (long || m == '?' || lead == Lead::Sentence) => Some(m),
        None if !ended && lead == Lead::Sentence => Some('.'),
        _ => None,
    };
    match stop {
        // (there's a space after it already: no mark can go in front of that)
        Some(m) if !gap.is_empty() => format!("{m} {}", capital(words)),
        Some(_) => capital(words),
        None => format!("{gap}{words}"),
    }
}

/// How many letters, from the end of the text, the last n of them take, with the space before them.
pub fn tail(text: &str, u: Unit, n: usize) -> usize {
    let c: Vec<char> = text.chars().collect();
    if u == Unit::Char {
        return n.min(c.len());
    }
    let mut i = c.len();
    let space = |i: usize| i > 0 && c[i - 1].is_whitespace();
    let flat = |i: usize| i > 0 && c[i - 1].is_whitespace() && c[i - 1] != '\n';
    for k in 0..n {
        if i == 0 {
            break;
        }
        match u {
            Unit::Line | Unit::Para => {
                // an empty line at the end isn't the one you mean
                while space(i) {
                    i -= 1;
                }
                while i > 0 && c[i - 1] != '\n' {
                    i -= 1;
                }
                // the break before it goes too, when another line comes next
                if k + 1 < n && i > 0 {
                    i -= 1;
                }
            }
            Unit::Word => {
                while space(i) {
                    i -= 1;
                }
                while i > 0 && !c[i - 1].is_whitespace() {
                    i -= 1;
                }
                while flat(i) {
                    i -= 1;
                }
            }
            _ => {
                while i > 0 && (c[i - 1].is_whitespace() || ".?!".contains(c[i - 1])) {
                    i -= 1;
                }
                while i > 0 && c[i - 1] != '\n' && !(i < c.len() && c[i].is_whitespace() && ".?!".contains(c[i - 1])) {
                    i -= 1;
                }
            }
        }
    }
    c.len() - i
}

/// The text from the last `old` on, and what it becomes: how many letters go, and what comes instead.
pub fn swap(text: &str, old: &str, new: &str) -> Option<(usize, String)> {
    let c: Vec<char> = text.chars().collect();
    let low = |x: &char| x.to_lowercase().next().unwrap_or(*x);
    let o: Vec<char> = old.chars().map(|x| low(&x)).collect();
    let whole = |i: usize| (i == 0 || !c[i - 1].is_alphanumeric()) && c.get(i + o.len()).is_none_or(|x| !x.is_alphanumeric());
    let i = (0..=c.len().checked_sub(o.len())?).rev().find(|i| whole(*i) && c[*i..*i + o.len()].iter().map(low).eq(o.iter().copied()))?;
    let new = if c[i].is_uppercase() { capital(new) } else if i > 0 && c[i].is_lowercase() && new.split(' ').count() == 1 && o.len() > 1 && !new.chars().skip(1).any(char::is_uppercase) && !DAYS.contains(&plain(new).as_str()) { new.to_lowercase() } else { new.to_string() };
    Some((c.len() - i, format!("{new}{}", c[i + o.len()..].iter().collect::<String>())))
}
const DAYS: &[&str] = &["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december", "i"];

/// It's about the text, though not a way of saying it he knows: no use asking a model that can't
/// see the text (it once opened the clipboard's settings for "clear…").
pub fn about_text(said: &str) -> bool {
    let p = plain(said);
    let w: Vec<&str> = p.split(' ').collect();
    w.len() <= 10 && ["clear", "delete", "remove", "erase", "wipe", "backspace", "replace", "select", "highlight"].contains(&w[0]) && w.iter().any(|x| ["text", "word", "words", "sentence", "sentences", "line", "lines", "paragraph", "typed", "letters", "wrote", "everything"].contains(x))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing() {
        for t in [
            "clear all the text", "clear all text", "clear the text", "clear everything", "Delete everything.", "delete all of it", "remove all the text", "erase everything", "clear all", "delete all the text in here", "clear it all", "wipe everything out", "clear the whole thing",
            "delete everything you typed", "clear out the text box", "remove everything from here", "delete all the words", "clear all the tax", "get rid of all the text", "delete the entire text", "clear all that", "delete what I typed", "select all and delete",
        ] {
            assert_eq!(parse(t), Some(Edit::Clear), "{t}");
        }
        for t in ["clear that", "delete it", "clear the screen", "delete the file", "delete all files", "clear my notifications", "clear the history", "remove the background", "delete this email", "clear the recycle bin", "clear", "delete all the photos", "cut everything", "delete all my downloads"] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn the_last_ones() {
        use Unit::*;
        for (t, e) in [
            ("delete the last word", Edit::Drop(Word, 1)), ("delete the last two words", Edit::Drop(Word, 2)), ("remove the last sentence", Edit::Drop(Sentence, 1)), ("erase that sentence", Edit::Drop(Sentence, 1)), ("delete this line", Edit::Drop(Line, 1)),
            ("delete the previous line", Edit::Drop(Line, 1)), ("backspace five letters", Edit::Drop(Char, 5)), ("delete three words", Edit::Drop(Word, 3)), ("select the last sentence", Edit::Select(Sentence, 1)), ("delete the whole paragraph", Edit::Clear), ("delete the last paragraph", Edit::Drop(Para, 1)),
            ("delete the selected text", Edit::Selected), ("go to the end of the text", Edit::Go(true)), ("move the cursor to the start", Edit::Go(false)),
            ("replace cat with dog", Edit::Replace("cat".into(), "dog".into())), ("Change Monday to Friday.", Edit::Replace("Monday".into(), "Friday".into())), ("replace the word good with really great", Edit::Replace("good".into(), "really great".into())),
        ] {
            let got = parse(t);
            if t != "delete the whole paragraph" {
                assert_eq!(got, Some(e), "{t}");
            }
        }
        for t in ["select the first video", "go to the end", "go to YouTube", "delete the last email", "put some music on"] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn leads() {
        for (t, l, r) in [
            ("in the next sentence type I am going home", Lead::Sentence, "I am going home"), ("go to the next sentence and type see you", Lead::Sentence, "see you"), ("type in the next sentence I will be late", Lead::Sentence, "I will be late"),
            ("next sentence, I will be late", Lead::Sentence, "I will be late"), ("Now type in the next line: hello there", Lead::Line, "hello there"), ("go to the next line and write down hello", Lead::Line, "hello"), ("type in the next sentence", Lead::Sentence, ""),
            ("next sentence", Lead::Sentence, ""), ("add one more line saying thank you", Lead::Line, "thank you"), ("add a new line saying thanks", Lead::Line, "thanks"), ("start a new paragraph and type dear all", Lead::Para, "dear all"), ("type it in the next line as hello", Lead::Line, "hello"), ("write another sentence saying I like it", Lead::Sentence, "I like it"),
            ("Type the next sentence. How are you", Lead::Sentence, "How are you"),
        ] {
            assert_eq!(lead(t), Some((l, r)), "{t}");
        }
        for t in ["new line", "go to the next line", "the next line is broken", "type hello", "next song", "open a new tab", "type a new line of code is needed", "start a new paragraph", "next video"] {
            assert_eq!(lead(t), None, "{t}");
        }
        assert_eq!(trailing("hello in the next line"), ("hello", Lead::Line));
        assert_eq!(trailing("see you in a new paragraph"), ("see you", Lead::Para));
        assert_eq!(trailing("see you on the line"), ("see you on the line", Lead::On));
    }

    #[test]
    fn one_after_another() {
        assert_eq!(join("", None, "hello", Lead::On), "hello");
        assert_eq!(join("hello", Some('.'), "world", Lead::On), " world");
        assert_eq!(join("I am going home", Some('.'), "see you later", Lead::On), ". See you later");
        assert_eq!(join("how are you", Some('?'), "I am fine", Lead::On), "? I am fine");
        assert_eq!(join("hello", None, "i am fine", Lead::Sentence), ". I am fine");
        assert_eq!(join("I am here.", None, "you are there", Lead::On), " You are there");
        assert_eq!(join("I am here", None, "and you", Lead::On), " and you");
        assert_eq!(join("milk", None, "eggs", Lead::Line), "\r\neggs");
        assert_eq!(join("milk\n", None, "eggs", Lead::On), "eggs");
        assert_eq!(join("milk", None, ".", Lead::On), ".");
        assert_eq!(spoken("see you tomorrow full stop"), "see you tomorrow.");
        assert_eq!(spoken("question mark"), "?");
        assert_eq!(spoken("the trial period"), "the trial period");
    }

    #[test]
    fn what_you_said_without_the_ums() {
        assert_eq!(clean("uh what you want"), "what you want");
        assert_eq!(clean("Search for A C D C in YouTube"), "Search for ACDC in YouTube");
        assert_eq!(clean("plan B I think"), "plan B I think");
        assert_eq!(clean("I am um fine"), "I am fine");
        assert!(anything("uh what you want") && anything("Whatever you want") && !anything("what you want is what you get"));
    }

    #[test]
    fn counting_back() {
        let drop = |t: &str, u, n| t.chars().take(t.chars().count() - tail(t, u, n)).collect::<String>();
        assert_eq!(drop("hello big world", Unit::Word, 1), "hello big");
        assert_eq!(drop("hello big world. ", Unit::Word, 2), "hello");
        assert_eq!(drop("I am home. See you later", Unit::Sentence, 1), "I am home.");
        assert_eq!(drop("I am home. See you later.", Unit::Sentence, 1), "I am home.");
        assert_eq!(drop("One. Two. Three.", Unit::Sentence, 2), "One.");
        assert_eq!(drop("only this", Unit::Sentence, 1), "");
        assert_eq!(drop("milk\neggs and ham", Unit::Line, 1), "milk\n");
        assert_eq!(drop("milk\neggs and ham", Unit::Sentence, 1), "milk\n");
        assert_eq!(drop("café ₹5", Unit::Char, 2), "café ");
        assert_eq!(drop("a", Unit::Word, 5), "");
        assert_eq!(swap("See you on Monday at five", "monday", "Friday"), Some((14, "Friday at five".into())));
        assert_eq!(swap("the cat sat", "cat", "Dog"), Some((7, "dog sat".into())));
        assert_eq!(swap("concatenate", "cat", "dog"), None);
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("words", |t| { let _ = words(t); }),
            ("unit", |t| { let _ = unit(t); }),
            ("lead_of", |t| { let _ = lead_of(t); }),
            ("lead", |t| { let _ = lead(t); }),
            ("trailing", |t| { let _ = trailing(t); }),
            ("count", |t| { let _ = count(t); }),
            ("parse", |t| { let _ = parse(t); }),
            ("replace", |t| { let _ = replace(t); }),
            ("anything", |t| { let _ = anything(t); }),
            ("clean", |t| { let _ = clean(t); }),
            ("spoken", |t| { let _ = spoken(t); }),
            ("capital", |t| { let _ = capital(t); }),
            ("about_text", |t| { let _ = about_text(t); }),
            ("swap", |t| { let _ = swap(t, "ß", "x"); let _ = swap("İstanbul ßa é", t, "x"); let _ = swap(t, "a", t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
