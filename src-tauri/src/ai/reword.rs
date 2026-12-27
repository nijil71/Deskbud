//! Text actions by voice: "rephrase this", "make it more polite", "fix the grammar", "translate it
//! to Spanish", "what does this mean?". Only words in and what's asked for out, so all of it is easy
//! to test; screen.rs finds the text and puts the new one in, textfx.rs has the model write it.
use super::callname::plain;
use super::edit::{self, Edit, Unit};

#[derive(Debug, Clone, PartialEq)]
pub enum How {
    Rephrase,
    Polite,
    Shorter,
    Fix,
    Explain,
    Summary,
    /// a change in your own words: "make it funnier"
    Ask(String),
}

impl How {
    /// It tells you something, and leaves your text as it is.
    pub fn tells(&self) -> bool {
        matches!(self, How::Explain | How::Summary)
    }
    /// What it's called in Writing help's list of rewrites (as on the card).
    pub fn label(&self) -> String {
        match self {
            How::Rephrase => "Rephrase".into(),
            How::Polite => "Polite".into(),
            How::Shorter => "Shorter".into(),
            How::Fix => "Fix".into(),
            How::Explain => "Explain".into(),
            How::Summary => "Summarise".into(),
            How::Ask(t) => format!("“{t}”"),
        }
    }
    /// While he's at it, and when it's in.
    pub fn doing(&self) -> &'static str {
        match self {
            How::Rephrase => "Rephrasing it…",
            How::Polite => "Making it polite…",
            How::Shorter => "Making it shorter…",
            How::Fix => "Fixing it…",
            How::Explain | How::Summary => "Reading it…",
            How::Ask(_) => "Rewriting it…",
        }
    }
    pub fn done(&self) -> &'static str {
        match self {
            How::Rephrase => "Rephrased it.",
            How::Polite => "Made it polite.",
            How::Shorter => "Made it shorter.",
            How::Fix => "Fixed it.",
            _ => "Changed it.",
        }
    }
}

/// Which text. Whatever is selected comes first, except for `All`.
#[derive(Debug, Clone, PartialEq)]
pub enum On {
    /// "this", "it": what's selected, else what he typed for you, else all that's in the box
    This,
    /// "the last sentence"
    Last(Unit, usize),
    /// "all the text"
    All,
}

const NOUN: &[&str] = &[
    "text", "message", "email", "mail", "reply", "comment", "note", "post", "paragraph", "sentence", "line", "part", "one", "writing", "selection", "words", "english", "draft", "answer", "response", "description", "letter", "bit", "tax", "tex",
];
/// …that he can read to you, but wouldn't rewrite.
const READ: &[&str] = &["error", "code", "word", "article", "section", "log", "warning", "thing", "email", "term", "stuff"];

/// The text meant at the start of `w`, and how many words said so.
fn target(w: &[&str], read: bool) -> Option<(On, usize)> {
    let at = |i: usize| w.get(i).copied().unwrap_or_default();
    for (p, l) in [("all of the text", 4), ("all the text", 3), ("all of this", 3), ("all of it", 3), ("all this text", 3), ("all this", 2), ("the whole text", 3), ("the whole thing", 3), ("the whole message", 3), ("the entire text", 3), ("the entire message", 3), ("the full text", 3), ("everything", 1)] {
        if w.len() >= l && w[..l].join(" ") == p {
            return Some((On::All, l));
        }
    }
    // "the last sentence", "my last two lines": as in "select the last sentence"
    for l in [4, 3, 2] {
        if w.len() >= l && w[..l].iter().any(|x| ["last", "previous"].contains(x)) {
            let t = w[..l].iter().filter(|x| !["my", "your"].contains(x)).copied().collect::<Vec<_>>().join(" ");
            if let Some(Edit::Select(u, n)) = edit::parse(&format!("select {t}")) {
                return Some((On::Last(u, n), l));
            }
        }
    }
    for p in ["what i just typed", "what you just typed", "what i just said", "what i just wrote", "what i typed", "what you typed", "what i wrote", "what you wrote", "what i said", "what i selected", "what i have selected", "what i have written"] {
        let l = p.split(' ').count();
        if w.len() >= l && w[..l].join(" ") == p {
            return Some((On::This, l));
        }
    }
    let alone = ["this", "it", "that", "these", "those", "them"].contains(&at(0));
    if !alone && !["the", "my", "selected", "highlighted"].contains(&at(0)) {
        return None;
    }
    let mut i = usize::from(alone || ["the", "my"].contains(&at(0)));
    let marked = ["selected", "highlighted"].contains(&at(i));
    i += usize::from(marked);
    // "this error message", "the chat message"
    let noun = |x: &str| NOUN.contains(&x) || read && READ.contains(&x);
    let two = ["error", "chat", "teams", "slack", "whatsapp", "outlook"].contains(&at(i)) && noun(at(i + 1));
    if two {
        return Some((On::This, i + 2));
    }
    if noun(at(i)) && at(0) != "it" {
        // ("this sentence", with nothing selected, is the one just written)
        let u = match at(i) {
            "sentence" if !marked => Some(Unit::Sentence),
            "line" if !marked => Some(Unit::Line),
            _ => None,
        };
        return Some((u.map_or(On::This, |u| On::Last(u, 1)), i + 1));
    }
    (alone && !marked).then_some((On::This, 1))
}

const POLITE: &[&str] = &["polite", "politer", "politely", "professional", "professionally", "nicer", "nicely", "kinder", "respectful", "respectfully", "courteous", "diplomatic"];
const SHORT: &[&str] = &["short", "shorter", "concise", "brief", "briefer", "tighter", "crisp", "crisper", "compact"];
const BETTER: &[&str] = &["better", "clearer", "clear", "clearly", "natural", "naturally", "smoother", "readable", "nice", "good", "well", "properly", "fluent", "understandable"];
const RIGHT: &[&str] = &["correct", "correctly", "grammatically"];
/// Other ways a text can be. (Not "louder", "brighter", "bigger": those are about the PC.)
const OTHER: &[&str] = &[
    "formal", "formally", "informal", "casual", "casually", "friendly", "friendlier", "funny", "funnier", "longer", "simple", "simpler", "simply", "confident", "confidently", "persuasive", "convincing", "direct", "stronger", "firm", "firmer", "serious", "human", "humorous", "happier", "detailed", "descriptive", "exciting",
    "catchy", "catchier", "engaging", "positive", "enthusiastic", "apologetic", "emotional", "poetic", "romantic", "technical", "specific", "elaborate", "rude", "harsh", "blunt", "wordy", "aggressive", "angry", "bossy", "robotic", "pushy", "complicated", "playful", "witty", "sarcastic", "grateful", "neutral",
];
const SOFTLY: &[&str] = &["a", "bit", "little", "slightly", "much", "way", "lot", "even", "also", "sound", "sounds", "look", "read", "seem", "feel", "be", "to", "very", "really", "more", "some", "what", "somewhat", "please", "again", "like", "in", "tone", "so", "it", "and", "but", "too", "just", "still"];

/// "more polite", "a bit shorter", "sound funny": how the text should be. `said`: all of it, for
/// what only the model understands.
fn manner(w: &[&str], said: &str) -> Option<How> {
    let sounds = w.iter().take(3).any(|x| ["sound", "read"].contains(x));
    if ["easier to read", "easy to read", "easier to understand", "easy to understand"].iter().any(|p| w.join(" ").ends_with(p)) {
        return Some(How::Ask(said.into()));
    }
    let core: Vec<&str> = w.iter().copied().filter(|x| !SOFTLY.contains(x)).collect();
    let less = core.iter().any(|x| ["less", "not", "dont"].contains(x));
    let core: Vec<&str> = core.into_iter().filter(|x| !["less", "not", "dont"].contains(x)).collect();
    let all = |l: &[&str]| !core.is_empty() && core.iter().all(|x| l.contains(x));
    if !less {
        for (l, how) in [(POLITE, How::Polite), (SHORT, How::Shorter), (RIGHT, How::Fix), (BETTER, How::Rephrase)] {
            if all(l) {
                return Some(how);
            }
        }
    }
    let known = |x: &&str| [POLITE, SHORT, BETTER, RIGHT, OTHER].iter().any(|l| l.contains(x));
    // ("make it sound like a pirate": anything goes, but the sound of the PC)
    let free = sounds && (1..=6).contains(&core.len()) && !core.iter().any(|x| ["louder", "quieter", "loud", "quiet", "low", "volume", "sound"].contains(x));
    (free || !core.is_empty() && core.iter().all(|x| known(&x))).then(|| How::Ask(said.into()))
}

/// What comes after "rephrase this": nothing, "in a polite way", "for my boss", "as a question".
fn tail(w: &[&str], said: &str) -> Option<How> {
    if w.is_empty() || ["again", "differently", "another way", "in another way", "in a different way", "in other words", "once more", "in different words", "for me"].contains(&w.join(" ").as_str()) {
        return Some(How::Rephrase);
    }
    let core: Vec<&str> = w.iter().copied().filter(|x| !["in", "a", "an", "way", "manner", "tone", "style", "to", "so", "it", "that", "sounds", "with", "make", "and"].contains(x)).collect();
    if let Some(h) = manner(&core, said) {
        return Some(h);
    }
    (w.len() >= 2 && w.len() <= 12 && ["as", "like", "in", "for", "to", "so", "with", "without", "using", "into"].contains(&w[0])).then(|| How::Ask(said.into()))
}

/// What's asked, and of which text. None: not about changing or explaining text.
pub fn parse(said: &str) -> Option<(How, On)> {
    let p = plain(said);
    let mut all: Vec<&str> = p.split(' ').collect();
    while all.first().is_some_and(|x| ["just", "also", "now", "please", "then", "and", "can", "could", "you", "so", "okay", "ok"].contains(x)) {
        all.remove(0);
    }
    while all.last().is_some_and(|x| ["please", "now", "buddy"].contains(x)) {
        all.pop();
    }
    if all.len() > 1 && all.ends_with(&["for", "me"]) {
        all.truncate(all.len() - 2);
    }
    if all.is_empty() || all.len() > 16 {
        return None;
    }
    let said = all.join(" ");
    // "re-phrase", "re phrase"
    let joined = match all[..] {
        ["re", v @ ("phrase" | "write" | "word"), ..] => Some(format!("re{v}")),
        _ => None,
    };
    let (verb, w): (&str, &[&str]) = match &joined {
        Some(v) => (v, &all[2..]),
        None => (all[0], &all[1..]),
    };
    match verb {
        "rephrase" | "rephrased" | "rephrases" | "rewrite" | "rewrites" | "reword" | "rewords" | "paraphrase" | "reformulate" | "improve" | "polish" => {
            if w.is_empty() {
                return Some((How::Rephrase, On::This));
            }
            let (on, n) = target(w, false).or_else(|| tail(w, &said).filter(|_| ["in", "as", "more", "better", "again", "politely", "professionally"].contains(&w[0])).map(|_| (On::This, 0)))?;
            Some((tail(&w[n..], &said)?, on))
        }
        "clean" | "tidy" if w.first() == Some(&"up") => {
            // ("clean up this folder", "clean up my desktop": not text)
            let (on, n) = target(&w[1..], false)?;
            (n > 1 && w.len() == n + 1).then_some((How::Rephrase, on))
        }
        "shorten" | "condense" | "trim" | "tighten" => {
            if w.is_empty() {
                return (verb == "shorten").then_some((How::Shorter, On::This));
            }
            let (on, n) = target(w, false)?;
            (w[n..].iter().all(|x| SOFTLY.contains(x) || ["down", "up"].contains(x))).then_some((How::Shorter, on))
        }
        "expand" | "elaborate" | "lengthen" => {
            let w = if w.first() == Some(&"on") { &w[1..] } else { w };
            let (on, n) = target(w, false)?;
            (w[n..].iter().all(|x| SOFTLY.contains(x))).then(|| (How::Ask("make it longer, with a little more detail".into()), on))
        }
        "fix" | "correct" | "check" | "proofread" | "spellcheck" => {
            if w.is_empty() {
                return (["proofread", "spellcheck"].contains(&verb)).then_some((How::Fix, On::This));
            }
            // "the grammar", "all the spelling mistakes in this message"
            const WRONG: &[&str] = &["grammar", "grammer", "grammatical", "spelling", "spellings", "typo", "typos", "typing", "mistakes", "mistake", "errors", "punctuation", "english"];
            let n = w.iter().take_while(|x| WRONG.contains(x) || ["the", "my", "all", "any", "and", "of", "its", "for"].contains(x)).count();
            if w[..n].iter().any(|x| WRONG.contains(x) && *x != "errors" && *x != "mistake") {
                let r = &w[n..];
                let r = if r.first().is_some_and(|x| ["in", "of", "on"].contains(x)) { &r[1..] } else { r };
                return if r.is_empty() || r == ["here"] { Some((How::Fix, On::This)) } else { target(r, false).filter(|t| t.1 == r.len()).map(|t| (How::Fix, t.0)) };
            }
            let (on, n) = target(w, false)?;
            // ("fix this" may be anything on the screen)
            (w.len() == n && (n > 1 || on != On::This || ["correct", "proofread"].contains(&verb)) && verb != "check").then_some((How::Fix, on))
        }
        "explain" => {
            let (on, n) = target(w, true)?;
            (w[n..].iter().all(|x| ["to", "me", "in", "simple", "simply", "plain", "easy", "words", "terms", "english", "briefly", "quickly", "a", "way"].contains(x))).then_some((How::Explain, on))
        }
        "what" | "whats" if w.first() == Some(&"does") || ["is the meaning of", "the meaning of"].iter().any(|m| w.join(" ").starts_with(m)) => {
            if w[0] == "does" {
                let (on, n) = target(&w[1..], true)?;
                return (w[n + 1..] == ["mean"] || w[n + 1..] == ["say"] && n > 1).then_some((How::Explain, on));
            }
            let i = w.iter().position(|x| *x == "of")? + 1;
            target(&w[i..], true).filter(|t| t.1 == w.len() - i).map(|t| (How::Explain, t.0))
        }
        "summarize" | "summarise" | "summary" | "sum" | "give" => {
            let w = match (verb, w) {
                ("sum", ["up", r @ ..] | [r @ .., "up"]) => r,
                ("sum", _) => return None,
                ("give", ["me", "a" | "the", "summary", "of", r @ ..] | ["me", "a", "short" | "quick", "summary", "of", r @ ..]) => r,
                ("give", _) => return None,
                ("summary", ["of", r @ ..]) => r,
                ("summary", _) => return None,
                (_, w) => w,
            };
            if w.is_empty() {
                return Some((How::Summary, On::This));
            }
            let (on, n) = target(w, true)?;
            (w[n..].iter().all(|x| ["to", "me", "in", "a", "few", "short", "briefly", "quickly", "words", "points", "bullet", "simple"].contains(x))).then_some((How::Summary, on))
        }
        "translate" => {
            let (on, n) = target(w, false).unwrap_or((On::This, 0));
            match w[n..] {
                ["to" | "into" | "in", ref l @ ..] if (1..=3).contains(&l.len()) && !l.iter().any(|x| ["my", "the", "this"].contains(x)) => {
                    let l: Vec<String> = l.iter().map(|x| x[..1].to_uppercase() + &x[1..]).collect();
                    Some((How::Ask(format!("translate it to {}", l.join(" "))), on))
                }
                [] if n > 0 => Some((How::Ask("translate it to English".into()), on)),
                _ => None,
            }
        }
        "say" | "write" | "put" | "phrase" | "word" => {
            let (on, n) = target(w, false)?;
            let r = &w[n..];
            // ("write this down" and "write this is better" are for typing)
            if r.is_empty() || n > 2 {
                return None;
            }
            if verb == "put" {
                return (r[0] == "in" || r[0] == "into").then(|| shape(&r[1..])).flatten().map(|_| (How::Ask(said.clone()), on));
            }
            if ["again", "differently", "another way", "in another way", "in a different way", "in other words"].contains(&r.join(" ").as_str()) && r != ["again"] {
                return Some((How::Rephrase, on));
            }
            (["more", "better", "in", "politely", "professionally", "nicely", "clearly", "properly", "formally", "correctly", "less"].contains(&r[0])).then(|| manner(&r.iter().copied().filter(|x| !["way", "manner"].contains(x)).collect::<Vec<_>>(), &said)).flatten().map(|h| (h, on))
        }
        "make" | "turn" | "convert" | "change" | "get" => {
            let (on, n) = target(w, false)?;
            let r = &w[n..];
            let into = r.first().is_some_and(|x| ["into", "to"].contains(x));
            if into || verb == "make" {
                if shape(if into { &r[1..] } else { r }).is_some() {
                    return Some((How::Ask(said.clone()), on));
                }
            }
            (verb == "make" || into && r.contains(&"more")).then(|| manner(r, &said)).flatten().map(|h| (h, on))
        }
        _ => None,
    }
}

/// "bullet points", "a short email", "a question".
fn shape(w: &[&str]) -> Option<()> {
    const SHAPE: &[&str] = &["bullet", "bullets", "points", "list", "email", "mail", "question", "paragraph", "paragraphs", "message", "letter", "tweet", "sentence", "sentences", "steps", "table", "poem", "haiku", "summary", "headline", "title", "checklist", "words"];
    const LIKE: &[&str] = &["a", "an", "one", "two", "three", "single", "short", "shorter", "long", "formal", "polite", "friendly", "numbered", "bulleted", "to", "do", "nice", "proper", "simple", "some", "few", "professional", "my", "own", "better"];
    (!w.is_empty() && w.len() <= 5 && w.iter().any(|x| SHAPE.contains(x)) && w.iter().all(|x| SHAPE.contains(x) || LIKE.contains(x))).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_actions() {
        use On::*;
        for (t, how, on) in [
            ("rephrase this", How::Rephrase, This), ("Rephrase it.", How::Rephrase, This), ("rephrase", How::Rephrase, This), ("Re-phrase that", How::Rephrase, This), ("can you rephrase this text for me", How::Rephrase, This), ("rewrite what I just typed", How::Rephrase, This), ("reword my message", How::Rephrase, This),
            ("rephrase the last sentence", How::Rephrase, Last(Unit::Sentence, 1)), ("rephrase my last two sentences", How::Rephrase, Last(Unit::Sentence, 2)), ("rewrite all the text", How::Rephrase, All), ("rephrase the whole thing", How::Rephrase, All), ("rephrase the selected text", How::Rephrase, This), ("rephrase this sentence", How::Rephrase, Last(Unit::Sentence, 1)),
            ("make it better", How::Rephrase, This), ("make this sound better", How::Rephrase, This), ("say it better", How::Rephrase, This), ("say this in a better way", How::Rephrase, This), ("write this better", How::Rephrase, This), ("improve this text", How::Rephrase, This), ("clean up the text", How::Rephrase, This), ("make it clearer", How::Rephrase, This),
            ("make it polite", How::Polite, This), ("make it more polite", How::Polite, This), ("make this sound more professional", How::Polite, This), ("rephrase it politely", How::Polite, This), ("rephrase this in a more polite way", How::Polite, This), ("rewrite this to be more professional", How::Polite, This), ("say that more politely", How::Polite, This), ("make my message a bit nicer", How::Polite, This), ("make it sound polite", How::Polite, This),
            ("make it shorter", How::Shorter, This), ("shorten this", How::Shorter, This), ("make it a little shorter", How::Shorter, This), ("make it short", How::Shorter, This), ("shorten it a bit", How::Shorter, This), ("make the last paragraph shorter", How::Shorter, Last(Unit::Para, 1)), ("make this more concise", How::Shorter, This),
            ("fix the grammar", How::Fix, This), ("fix my spelling mistakes", How::Fix, This), ("fix the spelling and grammar", How::Fix, This), ("correct the grammar in this message", How::Fix, This), ("fix the typos", How::Fix, This), ("fix this sentence", How::Fix, Last(Unit::Sentence, 1)), ("correct this", How::Fix, This), ("check the spelling", How::Fix, This), ("proofread this", How::Fix, This), ("fix this text", How::Fix, This), ("correct all the mistakes", How::Fix, This),
            ("explain this", How::Explain, This), ("explain this to me", How::Explain, This), ("what does this mean", How::Explain, This), ("What does this error mean?", How::Explain, This), ("explain the error message in simple words", How::Explain, This), ("what does that word mean", How::Explain, This),
            ("summarize this", How::Summary, This), ("summarise the text", How::Summary, This), ("sum this up", How::Summary, This), ("give me a summary of this", How::Summary, This),
        ] {
            assert_eq!(parse(t), Some((how, on)), "{t}");
        }
    }

    #[test]
    fn in_your_own_words() {
        for (t, a) in [
            ("make it funnier", "make it funnier"), ("make it more formal", "make it more formal"), ("make it less formal", "make it less formal"), ("make this sound like a pirate", "make this sound like a pirate"), ("make it shorter and more polite", "make it shorter and more polite"), ("make it longer", "make it longer"),
            ("translate this to Spanish", "translate it to Spanish"), ("translate it into german", "translate it to German"), ("translate this", "translate it to English"), ("translate to French", "translate it to French"), ("turn it into bullet points", "turn it into bullet points"), ("turn this into an email", "turn this into an email"), ("make it a list", "make it a list"),
            ("rewrite this as an email to my boss", "rewrite this as an email to my boss"), ("rephrase this for my manager", "rephrase this for my manager"), ("make it less rude", "make it less rude"), ("make it easier to read", "make it easier to read"),
        ] {
            assert_eq!(parse(t), Some((How::Ask(a.into()), On::This)), "{t}");
        }
    }

    /// What's about the PC, a file or nothing of his at all, and what's to be typed.
    #[test]
    fn not_these() {
        for t in [
            "make it louder", "make it brighter", "make it bigger", "make it full screen", "make it sound louder", "make this window bigger", "make it bold", "make a note", "make it dark", "make it stop", "turn it up", "turn it off", "turn this off", "turn it into", "change it", "change Monday to Friday", "change this to that",
            "clean up my desktop", "clean up this folder", "clean up this", "fix it", "fix this", "fix the wifi", "fix this bug", "fix the error", "check this", "check my email", "check the weather", "correct Monday to Friday", "write this down", "write this", "write hello", "say hello", "say it", "say it again", "put it in the folder", "put this in Notepad",
            "explain how this works", "explain the stock market", "what does this button do", "what does he mean", "what is this", "translate hello to Spanish", "translate good morning", "summarize my day", "summarize this page", "summarize the downloads folder", "give me the summary", "improve my battery life", "rewrite this function in Rust and test it", "rewrite the code", "get it", "get this", "trim the video",
            "make sure it works", "make it work", "it is better", "that sentence is better", "polish the silver", "make it ten", "make it 40", "make it rain",
        ] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("parse", |t| { let _ = parse(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
