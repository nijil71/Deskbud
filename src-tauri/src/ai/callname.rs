//! Is he being called? "Hey buddy", or just "Buddy". Plain text in, so it's easy to measure.
//!
//! Both are things people say to each other too, so "Buddy" alone only counts at the start of
//! what's said, with an order after it or silence ("Buddy Holly" isn't him).

/// Lowercase letters and single spaces.
pub fn plain(s: &str) -> String {
    let t: String = s.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || *c == '-').map(|c| if c == '-' { ' ' } else { c }).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

const HEY: &[&str] = &["hey", "hay", "hei", "heh", "hi", "eh", "ey", "hello", "okay", "ok"];
/// "Hey" misheard as a word that's everywhere: only as the very first one.
const MAYBE_HEY: &[&str] = &["he", "a", "they", "day", "tay", "take", "pay", "fee", "kay", "k", "p", "t", "hang", "and", "head"];
/// …and what they write that nobody says in front of "buddy": that can only be him.
const ODD_HEY: &[&str] = &["fee", "free", "p", "pee", "k", "kay", "tay", "hea", "hee"];
/// How the speech models write "buddy".
const BUDDY: &[&str] = &["buddy", "buddie", "buddi", "budy", "budd", "bud", "buddys", "buddies"];
/// …and what they make of it less often: only before an order or silence.
const NEARLY: &[&str] = &["body", "birdie", "bodie", "bodhi", "badi", "bade", "party", "putty", "birdy", "buddha", "muddy", "bunny", "bottie", "but", "button", "badit", "biddy"];
/// What an order or a question to him starts with.
const ORDER: &[&str] = &[
    "open", "turn", "mute", "unmute", "close", "start", "launch", "set", "show", "play", "pause", "resume", "minimize", "maximize", "minimise", "maximise", "lock", "stop", "cancel", "undo", "find", "search",
    "put", "switch", "take", "go", "google", "youtube", "look", "next", "previous", "skip", "volume", "louder", "quieter", "increase", "decrease", "raise", "lower", "reduce", "scroll", "refresh", "remind",
    "tell", "give", "make", "dance", "type", "write", "click", "press", "select", "paste", "copy", "whats", "what", "wheres", "where", "whos", "who", "when", "how", "can", "could", "please", "never", "thanks", "thank", "i", "is", "do", "restart", "shut", "sleep", "wake",
];
/// …and to his writing help. (On their own: "but he fixed it" mustn't pass for "buddy, fix it".)
const REWORD: &[&str] = &["rephrase", "rewrite", "reword", "paraphrase", "shorten", "summarize", "summarise", "translate", "explain", "proofread", "correct", "fix", "improve"];
/// Too common in ordinary talk to count when the name itself was only nearly heard.
const LOOSE: &[&str] = &["i", "is", "do", "what", "when", "who", "how", "can", "could", "go", "make", "take", "put", "never", "where"];

pub struct Called {
    /// "hey" came first
    pub hey: bool,
    /// words up to and including the name
    pub words: usize,
}

/// Was he called? `start`: the text begins where the talking did; `ended`: that's all that was said.
pub fn find(text: &str, start: bool, ended: bool) -> Option<Called> {
    let t = plain(text);
    let w: Vec<&str> = t.split(' ').collect();
    let order = |i: usize, all: bool| w.get(i).map_or(ended, |x| REWORD.contains(x) || ORDER.contains(x) && (all || !LOOSE.contains(x)));
    for i in 0..w.len() {
        let hey = HEY.contains(&w[i]) && (i == 0 || !["hi", "okay", "ok", "eh", "hello"].contains(&w[i])) || (i == 0 && start && (MAYBE_HEY.contains(&w[i]) || ODD_HEY.contains(&w[i])));
        // "a buddy of mine" isn't him, "a buddy open chrome" is
        if hey && w.get(i + 1).is_some_and(|x| BUDDY.contains(x)) && (HEY.contains(&w[i]) || ODD_HEY.contains(&w[i]) || order(i + 2, false)) {
            return Some(Called { hey: true, words: i + 2 });
        }
        if hey && HEY.contains(&w[i]) && w.get(i + 1).is_some_and(|x| NEARLY.contains(x)) && order(i + 2, false) {
            return Some(Called { hey: true, words: i + 2 });
        }
        if w[i] == "heybuddy" {
            return Some(Called { hey: true, words: i + 1 });
        }
    }
    // "Buddy", "buddy, buddy!", "buddy, open Chrome"
    let n = w.iter().take_while(|x| BUDDY.contains(x)).count();
    (start && n > 0 && order(n, true)).then_some(Called { hey: false, words: n })
}

/// Does it start like something you'd ask of him? "I thought everyone knew that" doesn't.
pub fn asks(text: &str) -> bool {
    let t = plain(text);
    // "the second one", after he's found a few
    if t.split(' ').count() <= 4 && ["the first", "the second", "the third", "the last", "the next", "first one", "second one", "third one", "that one", "this one", "another one", "one more"].iter().any(|p| t.starts_with(p)) {
        return true;
    }
    if ["i want ", "i need ", "i would like ", "id like ", "lets "].iter().any(|p| t.starts_with(p)) {
        return true;
    }
    let mut w = t.split(' ').skip_while(|w| ["and", "then", "now", "okay", "ok", "so", "also", "please", "um", "uh", "yeah", "can", "could", "would", "will", "you", "hey", "buddy"].contains(w)).peekable();
    if w.peek().is_none() {
        return false;
    }
    w.next().is_some_and(|x| (ORDER.contains(&x) || ["read", "send", "submit", "new", "full", "enter", "create", "move", "delete", "rename", "check", "watch", "explain", "summarize", "translate", "save", "download", "why", "which"].contains(&x) || REWORD.contains(&x)) && !["i", "is", "do", "never", "thank", "thanks"].contains(&x))
}

const LIKE: &[&str] = &["bud", "bod", "bun", "bad", "bid", "bed", "bird", "bur", "but", "bot", "bit", "bat", "bar", "bha", "bony", "bonnie", "boun", "party", "pard", "perd", "pad", "pod", "ped", "par", "mud", "pead", "bet"];
/// A short word that starts like his name ("birthday" and "nobody" don't).
fn like(w: &str) -> bool {
    w.len() <= 7 && LIKE.iter().any(|l| w.starts_with(l))
}
/// Might that have been his name? Then it's worth asking the better, slower recogniser.
pub fn nearly(text: &str) -> bool {
    let t = plain(text);
    t.is_empty() || !text.is_ascii() || t.split(' ').any(|w| like(w) || w.contains("bud"))
}
/// The same in the middle of other talk, where it takes a "hey" too.
pub fn nearly_hey(text: &str) -> bool {
    let t = plain(text);
    let w: Vec<&str> = t.split(' ').collect();
    t.is_empty() || w.iter().any(|x| x.contains("heyb")) || w.windows(2).any(|p| (HEY.contains(&p[0]) || MAYBE_HEY.contains(&p[0]) || ODD_HEY.contains(&p[0])) && like(p[1]))
}

/// "Buddy, open Chrome" and "But he opened Chrome" are the same sounds, and the models prefer the
/// second. → "open chrome", for the caller to check that it's something he can do: "but he opened
/// the door" isn't.
pub fn misheard(text: &str) -> Option<String> {
    let t = plain(text);
    let rest = ["but he ", "but hey ", "let he ", "letty ", "but it ", "but the ", "but i ", "body ", "bloody ", "buddy ", "birdie ", "party "].iter().find_map(|p| t.strip_prefix(p))?;
    let (verb, what) = rest.split_once(' ').unwrap_or((rest, ""));
    let verb = ORDER.iter().find(|o| !LOOSE.contains(o) && (verb == **o || verb.strip_prefix(**o).is_some_and(|e| ["ed", "d", "s"].contains(&e)) || (**o == "play" && verb == "played")))?;
    Some(format!("{verb} {what}").trim().to_string())
}

/// What he's asked to do: the words after his name ("Hey buddy, open Chrome." → "open Chrome"), all
/// of them when his name isn't there. `named`: it is, for certain (he woke to it), however this
/// recogniser chose to write it.
pub fn request(text: &str, named: bool) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let from = |n: usize| words.get(n..).unwrap_or(&[]).join(" ").trim_matches(|c: char| ".,!?…-".contains(c) || c.is_whitespace()).to_string();
    // (counting words is the same in `plain` unless one has a dash or is only marks: then look again)
    let same = plain(text).split(' ').count() == words.len();
    if let (Some(c), true) = (find(text, true, true), same) {
        // "hey buddy, hey buddy, open…"
        let rest = from(c.words);
        return if c.hey && find(&rest, true, true).is_some() && rest.len() < from(0).len() { request(&rest, false) } else { rest };
    }
    if !named {
        return from(0);
    }
    // "He, Buddy, turned the volume down"
    if let Some(n) = words.iter().take(3).position(|w| { let w = plain(w); BUDDY.contains(&w.as_str()) || NEARLY.contains(&w.as_str()) && w != "but" }) {
        return present(&from(n + 1));
    }
    if let Some(m) = misheard(text) {
        return m;
    }
    // it wrote the name some other way: the order starts within a few words, or there isn't one
    match words.iter().take(4).position(|w| { let w = plain(w); REWORD.contains(&w.as_str()) || ORDER.contains(&w.as_str()) && !["i", "is", "do"].contains(&w.as_str()) }) {
        Some(n) => from(n),
        None if words.len() <= 3 => String::new(),
        None => from(0),
    }
}

/// "turned the volume down" → "turn the volume down": an order right after his name.
fn present(t: &str) -> String {
    let (verb, rest) = t.split_once(' ').unwrap_or((t, ""));
    let v = plain(verb);
    match ORDER.iter().find(|o| !LOOSE.contains(o) && v.strip_prefix(**o).is_some_and(|e| ["ed", "d", "s"].contains(&e)) && v != "whats") {
        Some(o) => format!("{o} {rest}").trim().to_string(),
        None => t.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn name(t: &str, ended: bool) -> Option<bool> {
        find(t, true, ended).map(|c| c.hey)
    }

    #[test]
    fn called() {
        for t in ["Hey buddy", "Hey, buddy!", "hey buddy open chrome", "Hi buddy, what's my battery?", "Okay so, hey buddy, open Chrome", "um hey buddy", "and then she left. Hey buddy", "Fee buddy.", "P. Buddy"] {
            assert_eq!(name(t, false), Some(true), "{t}");
        }
        for t in ["Buddy, open Chrome.", "buddy what's my battery", "Buddy, buddy, mute", "Buddy, rephrase this"] {
            assert_eq!(name(t, false), Some(false), "{t}");
        }
        assert_eq!(name("Buddy.", true), Some(false));
        assert_eq!(name("Buddy.", false), None); // wait: "Buddy… Holly"?
        assert_eq!(name("hey body open chrome", false), Some(true));
    }

    #[test]
    fn asks_or_talk() {
        for t in ["open the report from last week", "and then find my invoice", "Can you rename that file?"] {
            assert!(asks(t), "{t}");
        }
        for t in ["I thought everyone knew that", "the other jacket", "Terrible for the first ten minutes", "Actually"] {
            assert!(!asks(t), "{t}");
        }
    }

    #[test]
    fn not_called() {
        for t in [
            "Thanks buddy", "what's up buddy", "a buddy of mine called", "Buddy Holly was great", "buddy system", "nobody knows", "hey everybody", "hey Bobby", "hey baby", "hey, but he said no",
            "he's my best buddy", "body language", "hey", "", "hey body first", "he's a free body", "he told my buddy", "okay, my buddy said",
        ] {
            assert_eq!(name(t, true), None, "{t}");
        }
        // in the middle of other talk, only with "hey"
        assert!(find("so buddy open the door", false, true).is_none());
    }

    #[test]
    fn worth_a_second_look() {
        for t in ["a body", "", "Hey bunny open", "hey betty", "Bad."] {
            assert!(nearly(t), "{t}");
        }
        assert!(!nearly("nobody told everybody about the birthday"));
        for t in ["and then she left hey body open", "okay hay bonnie", ""] {
            assert!(nearly_hey(t), "{t}");
        }
        for t in ["but he paid for it", "the party is on friday"] {
            assert!(!nearly_hey(t), "{t}");
        }
        // people have these names
        assert_eq!(name("Hey Betty, close the door please", true), None);
    }

    #[test]
    fn but_he_opened() {
        assert_eq!(misheard("But he opened Chrome.").as_deref(), Some("open chrome"));
        assert_eq!(misheard("but he turned the volume down").as_deref(), Some("turn the volume down"));
        assert_eq!(misheard("But he muted").as_deref(), Some("mute"));
        assert_eq!(misheard("but he said no"), None);
    }

    #[test]
    fn the_request_without_the_name() {
        for (t, r) in [
            ("Hey buddy, open Chrome.", "open Chrome"), ("Buddy what's my battery?", "what's my battery"), ("Buddy.", ""), ("Hey Buddy!", ""), ("Open Chrome.", "Open Chrome"), ("", ""),
            ("But he opened Chrome.", "open chrome"), ("Hey body, open Chrome.", "open Chrome"), ("Um, hey buddy, open YouTube", "open YouTube"), ("Hey buddy. Hey buddy, mute.", "mute"),
            ("Hey Bari, open Chrome", "open Chrome"), ("Hey Barry", ""), ("Hey buddy, search for spider-man", "search for spider-man"),
        ] {
            assert_eq!(request(t, true), r, "{t}");
        }
        assert_eq!(request("my buddy is here", false), "my buddy is here");
        assert_eq!(request("but he opened chrome", false), "but he opened chrome");
        assert_eq!(request("hey buddy mute", false), "mute");
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("plain", |t| { let _ = plain(t); }),
            ("asks", |t| { let _ = asks(t); }),
            ("like", |t| { let _ = like(t); }),
            ("nearly", |t| { let _ = nearly(t); }),
            ("nearly_hey", |t| { let _ = nearly_hey(t); }),
            ("misheard", |t| { let _ = misheard(t); }),
            ("present", |t| { let _ = present(t); }),
            ("find", |t| { let _ = find(t, true, true); let _ = find(&format!("{t} hey buddy {t}"), false, false); let _ = request(&format!("hey buddy {t}"), true); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
