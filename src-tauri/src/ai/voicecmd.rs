//! What people ask Siri for, done at once with no AI model: "search YouTube for lofi", "play
//! Believer", "go to github dot com", "close this tab", "brightness 40", "lock my PC".
//! Windows itself (volume, dark mode, windows) is control.rs, and opening apps is agent.rs.
//!
//! parse() is plain text in and an Act out, so it's easy to measure; run() does it. High precision:
//! what it isn't sure about is None, for the rest of the app to try.
//!
//! Keys only ever go to a browser in front, looked at again right before they're sent, and never to
//! a remote desktop. What you searched for never goes in the log.

use std::time::Duration;

/// A browser by its exe's name ("chrome").
pub type Browser = &'static str;

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// `via`: the browser you named, if you did
    Search { site: &'static str, query: String, via: Option<Browser> },
    /// the site's results for it: you pick
    Play { site: &'static str, query: String, via: Option<Browser> },
    /// "search YouTube", and nothing to search for: opens it and asks
    NoQuery { site: &'static str, play: bool, via: Option<Browser> },
    /// `app`: the installed app comes first, when there is one
    Site { site: &'static str, app: bool, via: Option<Browser> },
    /// an address you spelled out, without the https://
    Address { url: String, via: Option<Browser> },
    /// "open the browser"
    Browser,
    /// directions to a place
    Route(String),
    /// a question for the web, when nothing better can answer it (is_fallback)
    Web(String),
    Key(Key),
    Media(Media),
    Bright(Bright),
    /// true: mute
    Mic(bool),
    Lock,
    Snip,
    Clock(Clock),
    Focus(Focus),
    /// "type hello": not yet
    Type,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    NewTab,
    CloseTab,
    ReopenTab,
    NextTab,
    PrevTab,
    /// 1 to 8, or 9 for the last one
    Tab(u8),
    NewWindow,
    Private,
    Back,
    Forward,
    Refresh,
    ScrollDown,
    ScrollUp,
    Top,
    Bottom,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    FullScreen,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Media {
    Play,
    Pause,
    Next,
    Previous,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bright {
    To(u32),
    By(i32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Clock {
    Timer,
    Alarm,
    Stopwatch,
    Reminder,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Focus {
    /// for this many minutes, or as long as Settings says
    Start(Option<u32>),
    Pause,
    Resume,
    Stop,
}

/// He asked what to search for: the next thing said is the answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub site: &'static str,
    pub play: bool,
    pub via: Option<Browser>,
}

pub enum Did {
    Done(String),
    Ask { say: String, then: Pending },
    Cant(String),
}

/// What was going on when you said it. ctx() fills it in.
#[derive(Debug, Clone, Default)]
pub struct Ctx {
    /// the last site or app opened by voice, and how long ago
    pub last: Option<(String, Duration)>,
    /// the exe in front ("chrome.exe") and, when it's a browser, its title
    pub front: String,
    pub title: String,
    pub pending: Option<Pending>,
}

/// How long "search for cats" still means the site you just opened.
const FRESH: Duration = Duration::from_secs(180);

/// The same list as doer.rs.
const BROWSERS: &[&str] = &["brave", "chrome", "msedge", "firefox", "opera", "vivaldi", "arc"];

fn browser_exe(exe: &str) -> Option<Browser> {
    let e = exe.to_lowercase();
    BROWSERS.iter().find(|b| **b == e.trim_end_matches(".exe")).copied()
}

// ------------------------------------------------------------------ sites

struct Site {
    label: &'static str,
    home: &'static str,
    /// what the query goes on the end of ("": Google looks through the site instead)
    search: &'static str,
    /// what it's called when you open it
    names: &'static [&'static str],
    /// what it's also called when you search it ("search the web", "on the map")
    also: &'static [&'static str],
    /// many have its app
    app: bool,
    /// "play X on …"
    plays: bool,
}

const fn s(label: &'static str, home: &'static str, search: &'static str, names: &'static [&'static str]) -> Site {
    Site { label, home, search, names, also: &[], app: false, plays: false }
}
const fn app(x: Site) -> Site {
    Site { app: true, ..x }
}
const fn plays(x: Site) -> Site {
    Site { plays: true, ..x }
}

/// The names are lowercase, with no apostrophes or hyphens, and as the speech models write them.
const SITES: &[Site] = &[
    plays(s("YouTube", "https://www.youtube.com/", "https://www.youtube.com/results?search_query=", &["youtube", "you tube", "u tube", "utube", "your tube", "youtubes", "yt"])),
    Site { also: &["web", "internet", "net", "world wide web", "google search"], ..s("Google", "https://www.google.com/", "https://www.google.com/search?q=", &["google", "googles", "gogle"]) },
    Site { also: &["map"], ..s("Google Maps", "https://www.google.com/maps", "https://www.google.com/maps/search/?api=1&query=", &["google maps", "google map", "maps", "gmaps", "g maps"]) },
    Site { also: &["images"], ..s("Google Images", "https://images.google.com/", "https://www.google.com/search?udm=2&q=", &["google images", "google image", "google image search", "google pictures"]) },
    s("Amazon", "https://www.amazon.com/", "https://www.amazon.com/s?k=", &["amazon", "amazon shopping"]),
    s("Wikipedia", "https://en.wikipedia.org/", "https://en.wikipedia.org/w/index.php?search=", &["wikipedia", "wiki pedia", "wiki", "wikipidia"]),
    s("GitHub", "https://github.com/", "https://github.com/search?q=", &["github", "git hub", "get hub"]),
    app(plays(s("Spotify", "https://open.spotify.com/", "https://open.spotify.com/search/", &["spotify", "spotify web"]))),
    plays(s("YouTube Music", "https://music.youtube.com/", "https://music.youtube.com/search?q=", &["youtube music", "you tube music", "yt music"])),
    s("YouTube Studio", "https://studio.youtube.com/", "", &["youtube studio", "you tube studio"]),
    s("Gmail", "https://mail.google.com/", "https://mail.google.com/mail/u/0/#search/", &["gmail", "g mail", "google mail", "gmails"]),
    s("Google Drive", "https://drive.google.com/", "https://drive.google.com/drive/search?q=", &["google drive", "gdrive", "g drive"]),
    s("Google Docs", "https://docs.google.com/document/", "", &["google docs", "google doc", "google documents"]),
    s("Google Sheets", "https://docs.google.com/spreadsheets/", "", &["google sheets", "google sheet"]),
    s("Google Slides", "https://docs.google.com/presentation/", "", &["google slides"]),
    s("Google Calendar", "https://calendar.google.com/", "", &["google calendar"]),
    s("Google Meet", "https://meet.google.com/", "", &["google meet", "google meets"]),
    s("Google Photos", "https://photos.google.com/", "https://photos.google.com/search/", &["google photos", "google photo"]),
    s("Google Translate", "https://translate.google.com/", "https://translate.google.com/?op=translate&text=", &["google translate", "google translator"]),
    s("Google News", "https://news.google.com/", "https://news.google.com/search?q=", &["google news"]),
    s("Google Keep", "https://keep.google.com/", "", &["google keep"]),
    s("Gemini", "https://gemini.google.com/", "", &["gemini", "google gemini"]),
    app(s("ChatGPT", "https://chatgpt.com/", "https://chatgpt.com/?q=", &["chatgpt", "chat gpt", "chat g p t", "chat gbt", "chad gpt", "chat jpt", "gpt"])),
    app(s("Claude", "https://claude.ai/", "https://claude.ai/new?q=", &["claude", "claude ai"])),
    app(s("Perplexity", "https://www.perplexity.ai/", "https://www.perplexity.ai/search?q=", &["perplexity", "perplexity ai"])),
    app(s("WhatsApp", "https://web.whatsapp.com/", "", &["whatsapp", "whats app", "whatsapp web", "whats app web", "watsapp"])),
    app(s("Telegram", "https://web.telegram.org/", "", &["telegram", "telegram web"])),
    app(s("Discord", "https://discord.com/app", "", &["discord"])),
    app(s("Notion", "https://www.notion.so/", "", &["notion"])),
    app(s("Figma", "https://www.figma.com/", "", &["figma"])),
    app(s("Canva", "https://www.canva.com/", "https://www.canva.com/search?q=", &["canva"])),
    app(s("Slack", "https://app.slack.com/", "", &["slack"])),
    app(s("LinkedIn", "https://www.linkedin.com/", "https://www.linkedin.com/search/results/all/?keywords=", &["linkedin", "linked in"])),
    app(s("Instagram", "https://www.instagram.com/", "", &["instagram", "insta", "insta gram"])),
    app(s("Facebook", "https://www.facebook.com/", "https://www.facebook.com/search/top?q=", &["facebook", "face book"])),
    // "x" alone is too short to look for among the apps
    s("X", "https://x.com/", "https://x.com/search?q=", &["twitter", "x dot com", "x.com"]),
    s("Threads", "https://www.threads.com/", "", &["threads"]),
    app(s("TikTok", "https://www.tiktok.com/", "https://www.tiktok.com/search?q=", &["tiktok", "tik tok"])),
    s("Reddit", "https://www.reddit.com/", "https://www.reddit.com/search/?q=", &["reddit", "read it dot com", "redit"]),
    s("Pinterest", "https://www.pinterest.com/", "https://www.pinterest.com/search/pins/?q=", &["pinterest", "pintrest"]),
    s("Quora", "https://www.quora.com/", "https://www.quora.com/search?q=", &["quora"]),
    s("Medium", "https://medium.com/", "https://medium.com/search?q=", &["medium dot com"]),
    s("Stack Overflow", "https://stackoverflow.com/", "https://stackoverflow.com/search?q=", &["stack overflow", "stackoverflow"]),
    s("Hacker News", "https://news.ycombinator.com/", "https://hn.algolia.com/?q=", &["hacker news"]),
    s("Product Hunt", "https://www.producthunt.com/", "https://www.producthunt.com/search?q=", &["product hunt", "producthunt"]),
    s("npm", "https://www.npmjs.com/", "https://www.npmjs.com/search?q=", &["npm", "n p m"]),
    s("Hugging Face", "https://huggingface.co/", "https://huggingface.co/models?search=", &["hugging face", "huggingface"]),
    s("Bing", "https://www.bing.com/", "https://www.bing.com/search?q=", &["bing"]),
    s("DuckDuckGo", "https://duckduckgo.com/", "https://duckduckgo.com/?q=", &["duckduckgo", "duck duck go"]),
    s("eBay", "https://www.ebay.com/", "https://www.ebay.com/sch/i.html?_nkw=", &["ebay", "e bay"]),
    s("Flipkart", "https://www.flipkart.com/", "https://www.flipkart.com/search?q=", &["flipkart", "flip kart", "flip cart", "flipcart"]),
    s("Myntra", "https://www.myntra.com/", "https://www.myntra.com/", &["myntra", "mintra"]),
    s("Swiggy", "https://www.swiggy.com/", "https://www.swiggy.com/search?query=", &["swiggy"]),
    s("Zomato", "https://www.zomato.com/", "", &["zomato"]),
    s("IRCTC", "https://www.irctc.co.in/", "", &["irctc", "i r c t c"]),
    app(plays(s("Netflix", "https://www.netflix.com/", "https://www.netflix.com/search?q=", &["netflix", "net flix"]))),
    app(plays(s("Prime Video", "https://www.primevideo.com/", "https://www.primevideo.com/search?phrase=", &["prime video", "amazon prime video", "amazon prime"]))),
    plays(s("Hotstar", "https://www.hotstar.com/", "https://www.hotstar.com/in/explore?search_query=", &["hotstar", "hot star", "jio hotstar", "jiohotstar"])),
    plays(s("JioSaavn", "https://www.jiosaavn.com/", "https://www.jiosaavn.com/search/", &["jiosaavn", "jio saavn", "saavn", "jio savan"])),
    plays(s("SoundCloud", "https://soundcloud.com/", "https://soundcloud.com/search?q=", &["soundcloud", "sound cloud"])),
    plays(s("Twitch", "https://www.twitch.tv/", "https://www.twitch.tv/search?term=", &["twitch"])),
    s("IMDb", "https://www.imdb.com/", "https://www.imdb.com/find/?q=", &["imdb", "i m d b"]),
    s("Cricbuzz", "https://www.cricbuzz.com/", "", &["cricbuzz", "cric buzz"]),
];

fn site(label: &str) -> &'static Site {
    SITES.iter().find(|x| x.label == label).unwrap_or(&SITES[1])
}

/// UTF-8, every byte that isn't plain escaped, so it can't end the query or the command line.
fn encode(q: &str) -> String {
    q.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Can it be searched from outside? Your Slack and WhatsApp can't.
fn searchable(x: &Site) -> bool {
    !x.search.is_empty() || ["Instagram", "Threads", "Zomato", "Cricbuzz"].contains(&x.label)
}

fn search_url(x: &Site, q: &str) -> String {
    if x.search.is_empty() {
        let host = x.home.trim_start_matches("https://").split('/').next().unwrap_or("");
        return format!("{}{}", site("Google").search, encode(&format!("{q} site:{}", host.trim_start_matches("www."))));
    }
    format!("{}{}", x.search, encode(q))
}

// ------------------------------------------------------------------ words

/// What was said, word by word: as it was written, and in plain lowercase to compare.
struct Said {
    o: Vec<String>,
    l: Vec<String>,
}

impl Said {
    fn new(text: &str) -> Said {
        let (mut o, mut l) = (Vec::new(), Vec::new());
        for w in text.split_whitespace() {
            let w = w.trim_start_matches(|c: char| ",!?;:\"“‘'()…-".contains(c)).trim_end_matches(|c: char| ".,!?;:\"”’'()…-".contains(c));
            let low: String = w.to_lowercase().chars().filter(|c| !"'’-".contains(*c)).collect();
            if !low.is_empty() && !["uh", "uhh", "um", "umm", "uhm", "erm", "hmm", "ah"].contains(&low.as_str()) {
                o.push(w.to_string());
                l.push(low);
            }
        }
        Said { o, l }
    }
    fn all(&self) -> Part<'_> {
        Part { o: &self.o, l: &self.l }
    }
}

/// Some of the words in a row.
#[derive(Clone, Copy)]
struct Part<'a> {
    o: &'a [String],
    l: &'a [String],
}

impl<'a> Part<'a> {
    fn len(&self) -> usize {
        self.l.len()
    }
    fn none(&self) -> bool {
        self.l.is_empty()
    }
    fn after(&self, n: usize) -> Part<'a> {
        Part { o: &self.o[n..], l: &self.l[n..] }
    }
    fn upto(&self, n: usize) -> Part<'a> {
        Part { o: &self.o[..n], l: &self.l[..n] }
    }
    fn text(&self) -> String {
        self.o.join(" ")
    }
    fn is(&self, any: &[&str]) -> bool {
        any.contains(&self.l.join(" ").as_str())
    }
    fn has(&self, any: &[&str]) -> bool {
        self.l.iter().any(|w| any.contains(&w.as_str()))
    }
    fn phrase(&self, p: &str, at: usize) -> Option<usize> {
        let mut n = 0;
        for w in p.split(' ') {
            if self.l.get(at + n).map(String::as_str) != Some(w) {
                return None;
            }
            n += 1;
        }
        Some(n)
    }
    /// How many words the longest of these phrases takes at the start.
    fn starts(&self, any: &[&str]) -> Option<usize> {
        any.iter().filter_map(|p| self.phrase(p, 0)).max()
    }
    fn eat(&self, any: &[&str]) -> Option<Part<'a>> {
        self.starts(any).map(|n| self.after(n))
    }
    fn eat_end(&self, any: &[&str]) -> Option<Part<'a>> {
        let n = any.iter().filter_map(|p| {
            let k = p.split(' ').count();
            (k <= self.len()).then(|| self.phrase(p, self.len() - k)).flatten()
        });
        n.max().map(|n| self.upto(self.len() - n))
    }
    /// The same without these in front, as often as they're there.
    fn skip(self, any: &[&str]) -> Part<'a> {
        let mut p = self;
        while let Some(q) = p.eat(any) {
            p = q;
        }
        p
    }
}

/// Said before an order without changing it.
const LEAD: &[&str] = &[
    "please", "kindly", "can you", "could you", "would you", "will you", "can u", "okay", "ok", "so", "now", "then", "and", "and then", "also", "just", "hey", "hey buddy", "buddy", "go ahead and", "quickly", "help me",
    "try to", "actually", "maybe", "alright", "all right", "well", "yeah", "yes", "right", "i said", "you can", "do one thing", "er", "oh", "hi", "hello", "bro", "yaar", "arre", "first", "go and", "you should",
];
/// The same, when it's you who wants to: "I want to play football" isn't asking for football.
const WISH: &[&str] = &["i want to", "i wanna", "i want you to", "id like to", "i would like to", "id like you to", "i need to", "i need you to", "lets", "let us", "let me", "can we", "could we", "can i", "i want"];
const TAIL: &[&str] = &["please", "for me", "now", "right now", "na", "yaar", "thanks", "thank you", "okay", "ok", "quickly", "will you", "can you", "would you", "buddy", "if you can", "real quick", "bro"];

/// The order without its politeness, and whether it was a wish.
fn polite(p: Part) -> (Part, bool) {
    let (mut p, mut wish) = (p, false);
    loop {
        if let Some(q) = p.eat(WISH).filter(|q| !q.none()) {
            (p, wish) = (q, true);
        } else if let Some(q) = p.eat(LEAD).or_else(|| p.eat_end(TAIL)).filter(|q| !q.none()) {
            p = q;
        } else {
            return (p, wish);
        }
    }
}

/// "40", "40%", "forty five".
fn number(p: Part) -> Option<u32> {
    const ONES: &[&str] = &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: &[&str] = &["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let mut tens: Option<u32> = None;
    for w in p.l {
        if let Ok(d) = w.trim_end_matches('%').parse::<u32>() {
            return (d <= 180).then_some(d);
        }
        if w == "hundred" {
            return Some(100);
        }
        if let Some(i) = TENS.iter().position(|x| x == w) {
            tens = Some((i as u32 + 2) * 10);
        } else if let Some(i) = ONES.iter().position(|x| x == w).map(|i| i as u32) {
            // "one hundred" isn't one
            match tens {
                Some(t) => return Some(t + if i < 10 { i } else { 0 }),
                None if i == 1 && p.has(&["hundred"]) => {}
                None => return Some(i),
            }
        } else if tens.is_some() {
            return tens;
        }
    }
    tens
}

fn is_number(w: &str) -> bool {
    let v = [w.to_string()];
    number(Part { o: &v, l: &v }).is_some()
}

/// The site named at the start, and how many words that took ("you tube dot com": 4).
fn site_at(p: Part, searching: bool) -> Option<(&'static Site, usize)> {
    let mut best: Option<(&'static Site, usize)> = None;
    for x in SITES {
        for n in x.names.iter().chain(if searching { x.also } else { &[] }) {
            let k = match p.phrase(n, 0) {
                Some(k) => k + p.after(k).starts(&["dot com", "dot in", "dot org"]).unwrap_or(0),
                // "YouTube.com" in one word
                None if p.l.first().is_some_and(|w| [".com", ".in", ".org"].iter().any(|t| w.trim_start_matches("www.").strip_suffix(t) == Some(*n))) => 1,
                None => continue,
            };
            if best.is_none_or(|b| k > b.1) {
                best = Some((x, k));
            }
        }
    }
    best
}

/// The browser named at the start ("" for "the browser"), and how many words that took.
fn browser_at(p: Part) -> Option<(Browser, usize)> {
    const NAMES: &[(&str, &[&str])] = &[
        ("chrome", &["google chrome", "chrome", "crome", "chrome browser", "google chrome browser"]),
        ("msedge", &["microsoft edge", "edge", "ms edge", "edge browser", "microsoft edge browser"]),
        ("firefox", &["firefox", "fire fox", "mozilla firefox", "mozilla"]),
        ("brave", &["brave", "brave browser"]),
        ("opera", &["opera", "opera gx", "opera browser"]),
        ("vivaldi", &["vivaldi"]),
        ("arc", &["arc", "arc browser"]),
        ("", &["browser", "web browser", "internet browser", "default browser", "internet", "new tab"]),
    ];
    NAMES.iter().filter_map(|(b, ns)| p.starts(ns).map(|n| (*b, n))).max_by_key(|x| x.1)
}

const THE: &[&str] = &["the", "my", "a", "an", "our"];

/// "lofi in chrome" → "lofi", chrome.
fn tail_browser(p: Part) -> (Part, Option<Browser>) {
    for i in 0..p.len() {
        if !["in", "on", "using", "with", "via", "through"].contains(&p.l[i].as_str()) {
            continue;
        }
        let r = p.after(i + 1).skip(THE);
        // "the internet" is where to search, not a browser
        let Some((b, n)) = browser_at(r).filter(|x| x.1 == r.len() && !r.is(&["internet"])) else { continue };
        // "how to clear the cache in Chrome" is about Chrome
        let about = i > 0 && (["how", "why"].contains(&p.l[0].as_str()) || p.starts(&["for how", "for why"]).is_some() || p.upto(i).has(&["dark", "settings", "setting", "extension", "extensions", "cache", "cookies", "bookmarks", "tabs", "history", "password", "passwords", "shortcut", "shortcuts"]));
        if n > 0 && !about {
            return (p.upto(i), (!b.is_empty()).then_some(b));
        }
    }
    (p, None)
}

/// "lofi on YouTube" → "lofi", YouTube.
fn tail_site(p: Part) -> (Part, Option<&'static Site>) {
    if let Some(q) = p.eat_end(&["online"]).filter(|q| !q.eat_end(&["is", "are", "go", "buy"]).is_some()) {
        return (q, Some(site("Google")));
    }
    for i in 0..p.len() {
        if !["on", "in", "using", "via", "through", "from", "at", "inside"].contains(&p.l[i].as_str()) {
            continue;
        }
        let r = p.after(i + 1).skip(THE);
        let Some((x, n)) = site_at(r, true) else { continue };
        if !r.after(n).none() && !r.after(n).is(&["website", "site", "app", "instead", "search", "itself"]) {
            continue;
        }
        // "jobs at Google", "photos from Facebook" are about the site
        if ["from", "at"].contains(&p.l[i].as_str()) && !x.plays {
            continue;
        }
        // "how to earn money on YouTube" too
        if x.label != "Google" && p.has(&["how"]) && p.upto(i).has(&["post", "upload", "earn", "money", "stream", "live", "grow", "delete", "download", "cancel", "sell", "subscribers", "account", "password", "block", "register"]) {
            continue;
        }
        return (p.upto(i), Some(x));
    }
    (p, None)
}

/// About this PC's own files, not the web: "my downloads for the invoice", "the invoice pdf".
fn local(p: Part) -> bool {
    const PLACES: &[&str] = &[
        "downloads", "download", "folder", "folders", "file", "files", "desktop", "documents", "document", "screenshots", "screenshot", "inbox", "clipboard", "notes", "recordings", "pdf", "pdfs", "doc", "docx", "drive", "disk", "pictures", "photos", "email", "emails",
        "mail", "mails", "spreadsheet", "spreadsheets", "pc", "computer", "laptop", "machine", "system",
    ];
    if p.none() || ["how", "what", "why", "who", "when", "where", "best", "free"].contains(&p.l[0].as_str()) {
        return false;
    }
    let near = |i: usize| ["my", "the", "this", "a", "that", "in", "our", "all", "any"].contains(&p.l[i].as_str());
    p.starts(&["downloads for", "documents for", "desktop for", "files for", "folder for", "pc for", "computer for", "laptop for", "file called", "file named", "files named", "files called", "file explorer"]).is_some()
        || (1..p.len()).any(|i| PLACES.contains(&p.l[i].as_str()) && near(i - 1))
        || p.eat_end(&["file", "files", "folder", "folders", "pdf", "docx", "doc", "spreadsheet"]).is_some()
        || p.is(&["downloads", "documents", "desktop", "screenshots"])
        || p.starts(&["teams for", "outlook for", "excel for", "notepad for"]).is_some()
        || p.eat_end(&["in teams", "on teams", "in outlook", "in notepad", "in excel", "in word", "in slack", "on slack", "in notion", "on whatsapp", "in whatsapp"]).is_some()
        || p.starts(&["my", "that", "this", "it", "him", "her", "them", "you", "me"]).is_some() && p.starts(&["my chemical", "my hero", "my little", "my name", "you are", "this is", "me and"]).is_none()
}

// ------------------------------------------------------------------ what you asked for

/// What to do about it, or None: not one of these. Cheap, and looks at nothing but its arguments.
pub fn parse(text: &str, ctx: &Ctx) -> Option<Act> {
    let said = Said::new(text);
    let (p, wish) = polite(said.all());
    if p.none() {
        return None;
    }
    let Some(ask) = &ctx.pending else {
        return order(p, wish, ctx).or_else(|| question(p));
    };
    // he asked "what should I search for?": this is it, unless it's a whole new order
    if p.is(&["never mind", "nevermind", "cancel", "nothing", "leave it", "forget it", "stop", "no", "nope", "skip it", "nah"]) {
        return None;
    }
    let now = Ctx { last: Some((ask.site.into(), Duration::ZERO)), pending: None, ..ctx.clone() };
    match order(p, false, &now) {
        Some(Act::Search { site, query, via }) if !ask.play => return Some(Act::Search { site, query, via: via.or(ask.via) }),
        Some(Act::Search { site, query, via } | Act::Play { site, query, via }) => return Some(Act::Play { site, query, via: via.or(ask.via) }),
        Some(Act::NoQuery { .. }) | None => {}
        Some(a) => return Some(a),
    }
    if p.starts(&["open", "close", "launch", "start", "turn", "mute", "unmute", "minimize", "maximize", "volume", "shut down", "restart"]).is_some() {
        return None;
    }
    let q = p.skip(&["for", "about", "its", "it is", "search for", "some", "something like", "maybe"]);
    if blank(q) {
        return None;
    }
    let (site, query, via) = (ask.site, q.text(), ask.via);
    Some(if ask.play { Act::Play { site, query, via } } else { Act::Search { site, query, via } })
}

/// Would parse() know this without knowing what came before? For deciding whether a half-heard name
/// was him, so not for plain questions: people ask each other those all day.
pub fn claims(text: &str) -> bool {
    parse(text, &Ctx::default()).is_some_and(|a| !is_fallback(&a) && a != Act::Type)
}

/// "Open Chrome and search YouTube for cats", "go to YouTube and search cats": two orders as said,
/// one thing to do (and one tab).
pub fn as_one(text: &str) -> bool {
    let said = Said::new(text);
    two_steps(polite(said.all()).0, &Ctx::default()).is_some()
}

/// Only a web search for a question: an AI's answer is better, if there is one.
pub fn is_fallback(a: &Act) -> bool {
    matches!(a, Act::Web(_))
}

const OPEN: &[&str] = &[
    "open", "open up", "go to", "goto", "go on", "visit", "launch", "start", "load", "load up", "show me", "show", "take me to", "pull up", "navigate to", "head to", "head over to", "browse", "browse to", "switch on", "put on", "access", "check", "fire up", "get me to",
    "get on", "go onto",
];
const SEARCH: &[&str] = &[
    "search", "search up", "look up", "lookup", "serch", "do a search", "do a quick search", "do a web search", "do a google search", "run a search", "make a search", "perform a search", "web search", "do an online search", "google search", "quick search", "do search",
];
/// These can be about anything, so they need a site, or a kind of thing that's on the web.
const FIND: &[&str] = &["find", "find me", "find out", "look for", "look", "show me", "show", "get me", "check", "check out", "see", "browse", "browse for", "buy", "order", "shop for", "give me", "pull up", "get", "check for", "hunt for"];

fn order(p: Part, wish: bool, ctx: &Ctx) -> Option<Act> {
    if p.none() {
        return None;
    }
    two_steps(p, ctx)
        .or_else(|| key(p, ctx).map(Act::Key))
        .or_else(|| media(p).map(Act::Media))
        .or_else(|| this_pc(p))
        .or_else(|| clock(p))
        .or_else(|| open(p))
        .or_else(|| search(p, ctx))
        .or_else(|| place(p))
        .or_else(|| play(p, wish, ctx))
        .or_else(|| find(p, ctx))
        .or_else(|| by_site(p))
        .or_else(|| {
            let t = p.eat(&["type", "type in", "type out", "write", "write down", "dictate"])?;
            (!t.none() && t.l[0] != "of").then_some(Act::Type)
        })
}

/// The site you just opened, when that was a moment ago.
fn last(ctx: &Ctx) -> Option<&'static Site> {
    let (what, _) = ctx.last.as_ref().filter(|x| x.1 < FRESH)?;
    let w = Said::new(what);
    SITES.iter().find(|x| x.label == what).or_else(|| site_at(w.all(), false).filter(|x| x.1 == w.l.len()).map(|x| x.0))
}

/// Where a plain "search for cats" goes: the site you just opened, YouTube if it's in front, else Google.
fn here(ctx: &Ctx) -> &'static Site {
    let on_youtube = browser_exe(&ctx.front).is_some() && ctx.title.contains(" - YouTube");
    last(ctx).filter(|x| searchable(x)).unwrap_or_else(|| site(if on_youtube { "YouTube" } else { "Google" }))
}

/// Nothing to search for yet: "something", "a video".
fn blank(q: Part) -> bool {
    q.skip(&["for", "a", "an", "the", "some", "any", "up", "about", "of"]).is(&["", "something", "anything", "stuff", "things", "thing", "video", "videos", "song", "songs", "music", "it", "something else", "something nice", "something good"])
}

/// The query as you'd type it, and the site its kind belongs to ("videos of cats" → "cats", YouTube).
fn trim(q: Part) -> (Part, Option<&'static str>) {
    let q = q.skip(&["for", "about"]);
    const PICS: &[&str] = &["images of", "image of", "pictures of", "picture of", "photos of", "pics of", "a picture of", "some pictures of", "some images of", "an image of", "a photo of", "some photos of"];
    const VIDS: &[&str] = &[
        "videos of", "videos about", "videos on", "a video of", "a video about", "a video on", "video of", "video about", "some videos of", "some videos about", "some videos on", "youtube videos of", "youtube videos about", "youtube videos on", "the video of",
    ];
    if let Some(r) = q.eat(PICS).filter(|r| !r.none()) {
        (r, Some("Google Images"))
    } else if let Some(r) = q.eat(VIDS).filter(|r| !r.none()) {
        (r, Some("YouTube"))
    } else {
        (q, None)
    }
}

/// Search `x` (or wherever it makes sense) for q.
fn look_up(x: Option<&'static Site>, q: Part, via: Option<Browser>, ctx: &Ctx) -> Option<Act> {
    if x.is_some_and(|x| !searchable(x)) {
        return None;
    }
    let (r, kind) = trim(q);
    if blank(r) {
        // "search for a video": on YouTube
        let video = r.has(&["video", "videos", "song", "songs", "music"]).then(|| site("YouTube"));
        return Some(Act::NoQuery { site: x.or(video).unwrap_or_else(|| here(ctx)).label, play: false, via });
    }
    let (label, r) = match (x.map(|x| x.label), kind) {
        (None | Some("Google"), Some("Google Images")) => ("Google Images", r),
        (None, Some(k)) => (k, r),
        (Some(l), Some(k)) if l == k => (l, r),
        (Some(l), _) => (l, q.skip(&["for", "about"])),
        (None, None) if near_me(r) => ("Google Maps", r),
        (None, None) => (here(ctx).label, r),
    };
    Some(Act::Search { site: label, query: r.text(), via })
}

/// "search YouTube for lofi", "search lofi on YouTube", "look up the Eiffel Tower".
fn search(p: Part, ctx: &Ctx) -> Option<Act> {
    if let Some(q) = p.eat(&["image search", "google image search", "do an image search", "do a google image search"]) {
        return look_up(Some(site("Google Images")), q, None, ctx);
    }
    let something = ["look something up", "look it up", "search something up"];
    let r = if p.is(&something) { p.after(p.len()) } else { p.eat(SEARCH)? };
    let (r, via) = tail_browser(r);
    // the site first: "search on YouTube for lofi"
    let on = r.eat(&["on", "in", "inside", "through", "using", "from"]);
    let named = on.unwrap_or(r).skip(THE);
    if let Some((x, n)) = site_at(named, true) {
        let q = named.after(n);
        let said_for = q.starts(&["for", "about", "to find", "and find", "and play", "and look for", "and search for", "search for"]);
        // "search GitHub Copilot pricing" is about GitHub; people only drop the "for" after these
        if q.none() || said_for.is_some() || on.is_some() || (bare(x) && !thing(x, q)) {
            let (q, other) = tail_site(q.after(said_for.unwrap_or(0)));
            return look_up(Some(other.filter(|_| x.label == "Google").unwrap_or(x)), q.skip(&["of"]), via, ctx);
        }
    }
    let (q, x) = tail_site(r.skip(&["for", "up", "about"]));
    if x.is_none() && local(q) {
        return None;
    }
    look_up(x, q, via, ctx)
}

/// Sites whose name alone starts a search: "YouTube lofi beats", "Google pasta recipes".
fn bare(x: &Site) -> bool {
    ["YouTube", "Google", "Google Maps", "Google Images", "Wikipedia"].contains(&x.label)
}

/// "Google Pixel price": a thing called that, not a search on it.
fn thing(x: &Site, rest: Part) -> bool {
    let w: &[&str] = match x.label {
        "Google" => &["pixel", "stock", "play", "home", "nest", "pay", "ceo", "careers", "cloud", "earth", "lens", "chrome", "account", "ads", "analytics", "classroom", "workspace", "assistant", "forms"],
        "YouTube" => &["premium", "kids", "shorts", "tv", "ceo", "channel", "ads", "account"],
        _ => &[],
    };
    rest.l.first().is_some_and(|f| w.contains(&f.as_str()))
}

/// "YouTube lofi beats", "google how to tie a tie", "ask ChatGPT for a recipe", or a site's name on its own.
fn by_site(p: Part) -> Option<Act> {
    let ask = p.eat(&["ask"]);
    let (r, via) = tail_browser(ask.unwrap_or(p));
    let (x, n) = site_at(r, false)?;
    let (q, site) = (r.after(n), x.label);
    if ask.is_some() {
        let q = q.skip(&["for", "to", "about"]);
        return (!x.search.is_empty() && !q.none()).then(|| Act::Search { site, query: q.text(), via });
    }
    if q.none() {
        return ["YouTube", "Google", "Gmail", "Google Images", "Wikipedia"].contains(&site).then_some(Act::Site { site, app: false, via });
    }
    // "YouTube is down": talking about it
    const TALK: &[&str] = &[
        "is", "was", "are", "were", "has", "had", "have", "said", "says", "will", "would", "isnt", "wasnt", "keeps", "and", "or", "doesnt", "did", "didnt", "does", "can", "cant", "should", "just", "stopped", "went", "that", "this", "but", "because", "on", "in", "as",
        "if", "to", "made", "got", "wont", "also", "them", "him", "her", "me", "you", "chrome",
    ];
    let asked = q.starts(&["search", "for", "how", "what", "who", "why", "when", "where"]).is_some();
    if !bare(x) || q.len() > 14 || (q.upto(q.len().min(2)).has(TALK) && !asked) {
        return None;
    }
    if thing(x, q) {
        return Some(Act::Search { site: "Google", query: r.text(), via });
    }
    let q = q.skip(&["search for", "search", "for", "of"]);
    Some(if blank(q) { Act::NoQuery { site, play: false, via } } else { Act::Search { site, query: q.text(), via } })
}

/// "find videos of cats", "look for shoes on Amazon", "show me pizza places near me".
fn find(p: Part, ctx: &Ctx) -> Option<Act> {
    let r = p.eat(FIND)?;
    let (r, via) = tail_browser(r);
    let (q, x) = tail_site(r);
    let q = q.skip(&["me", "for"]);
    if q.none() {
        return None;
    }
    if x.is_some() {
        return look_up(x, q, via, ctx);
    }
    if near_me(q) {
        return Some(Act::Search { site: "Google Maps", query: q.skip(THE).text(), via });
    }
    if local(q) || q.has(&["my", "our"]) {
        return None;
    }
    if let (r, Some(k)) = trim(q) {
        return (!blank(r)).then(|| Act::Search { site: k, query: r.text(), via });
    }
    // "look for cats", with YouTube just opened
    let x = last(ctx).filter(|x| !x.search.is_empty())?;
    (p.starts(&["look for", "find"]).is_some() && !blank(q)).then(|| Act::Search { site: x.label, query: q.text(), via })
}

fn near_me(q: Part) -> bool {
    q.eat_end(&["near me", "nearby", "near here", "around me", "around here", "close by", "in my area"]).is_some_and(|x| !x.none()) || q.skip(THE).starts(&["nearest", "closest"]).is_some() && q.len() > 1 && q.len() < 8
}

/// Maps: "directions to the airport", "nearest petrol pump", "coffee near me".
fn place(p: Part) -> Option<Act> {
    const WAY: &[&str] = &[
        "directions to", "get directions to", "give me directions to", "show me directions to", "show directions to", "navigate to", "navigate me to", "route to", "show me the route to", "show me the way to", "how do i get to", "how do i reach", "how to reach", "how to get to",
        "get me directions to", "find directions to", "start navigation to",
    ];
    if let Some(q) = p.eat(WAY) {
        let (q, _) = tail_site(q.skip(&["the"]));
        let odd = q.none() || q.len() > 8 || q.has(&["settings", "setting", "folder", "file", "tab", "page", "downloads", "desktop", "level"]) || q.is(&["sleep", "work"]) || q.starts(&["know", "be", "use", "see"]).is_some();
        return (!odd).then(|| Act::Route(q.text()));
    }
    let q = p.eat(&["where is", "wheres", "where can i find", "where are"]).unwrap_or(p);
    let talk = q.has(&["i", "we", "he", "she", "they", "is", "was", "live", "lives", "theres", "there", "my", "file"]) || q.len() > 6 || q.starts(FIND).is_some();
    (near_me(q) && !talk).then(|| Act::Search { site: "Google Maps", query: q.skip(THE).text(), via: None })
}

const MUSIC: &[&str] = &["song", "songs", "music", "video", "videos", "playlist", "album", "trailer", "movie", "soundtrack", "podcast", "beats", "tunes", "bhajan", "bhajans", "lofi", "remix", "lyrics"];

/// "play Believer", "put on some jazz", "listen to Arijit Singh on Spotify", "watch cat videos".
fn play(p: Part, wish: bool, ctx: &Ctx) -> Option<Act> {
    let verb = p.l[0].as_str();
    let some_on = p.eat(&["put some"]).and_then(|r| r.eat_end(&["on"])); // "put some jazz on"
    let r = some_on.or_else(|| p.eat(&["play", "play me", "put on", "listen to", "watch", "stream", "start playing", "play us", "switch on", "turn on"])).filter(|r| !r.none())?;
    let (r, via) = tail_browser(r);
    let (r, x) = tail_site(r);
    let q = r.skip(&["me", "some", "the song", "song called", "a song called", "the video", "a video of", "a video about", "videos of", "video of", "the track", "a song named", "something like", "any"]);
    // "play YouTube"
    if let (None, Some((y, n))) = (x, site_at(r, false)) {
        if y.plays && n == r.len() {
            return Some(Act::Site { site: y.label, app: y.app, via });
        }
    }
    if blank(q) {
        return match x {
            Some(x) => Some(Act::NoQuery { site: x.label, play: true, via }),
            None if verb == "watch" => Some(Act::NoQuery { site: "YouTube", play: true, via }),
            None if ["turn", "switch", "stream"].contains(&verb) || q.is(&["it"]) => None,
            None => Some(Act::Media(Media::Play)),
        };
    }
    let music = r.has(MUSIC);
    let sure = match verb {
        "put" => x.is_some() || music || some_on.is_some() || r.l[0] == "some",
        "turn" | "switch" | "stream" => x.is_some(),
        "listen" => true,
        "watch" => true,
        _ => x.is_some() || music || !wish,
    };
    if !sure {
        return None;
    }
    if x.is_none() {
        // "play with me", "watch out"
        let not = ["with", "dead", "fetch", "around", "catch", "hide", "it", "that", "this", "along", "nice", "safe", "fair", "out", "over", "you", "him", "her", "them", "me", "for", "your", "what", "its", "tag", "us"];
        let games = ["game", "games", "chess", "cards", "football", "cricket", "tennis", "solitaire", "minecraft", "valorant", "fortnite", "roblox", "trick", "bgmi", "badminton", "ludo", "outside", "role", "part"];
        // "play my playlist" is in your music app
        let yours = q.l[0] == "my" && (music || verb == "watch") || q.l[0] != "my" && local(q);
        // "play the first video" is one on the page
        let nth = q.skip(THE).starts(&["first", "second", "third", "fourth", "top"]).is_some() && q.has(&["video", "one", "result", "song"]);
        if yours || nth || not.contains(&q.l[0].as_str()) || (q.has(&games) && !music) {
            return None;
        }
    }
    let x = x.or_else(|| last(ctx).filter(|x| x.plays)).unwrap_or(site("YouTube"));
    Some(Act::Play { site: x.label, query: q.text(), via })
}

/// "open YouTube", "go to github dot com", "open the browser".
fn open(p: Part) -> Option<Act> {
    let verb = p.eat(OPEN);
    let (r, via) = tail_browser(verb.unwrap_or(p).skip(THE));
    let r = r.eat_end(&["in a new tab", "in new tab", "on a new tab", "in another tab"]).unwrap_or(r);
    if let Some(url) = address(r, verb.is_some()) {
        // an address that's a site we know
        let known = site_at(r, false).filter(|(x, n)| *n == r.len() && (url == "gmail.com" || x.home.contains(&format!("{}/", url.trim_start_matches("www.")))));
        return Some(match known {
            Some((x, _)) => Act::Site { site: x.label, app: false, via },
            None => Act::Address { url, via },
        });
    }
    verb?;
    // "open WhatsApp web" is a name of its own, "open the Reddit website" isn't
    let web = r.eat_end(&["website", "site", "web site", "webpage", "page", "home page", "homepage", "web page", "web"]);
    let short = web.or_else(|| r.eat_end(&["app", "application"])).unwrap_or(r);
    let named = |r: Part| site_at(r, false).filter(|x| x.1 == r.len()).map(|x| x.0);
    if let Some(x) = named(r).or_else(|| named(short)) {
        return Some(Act::Site { site: x.label, app: x.app && web.is_none() && via.is_none(), via });
    }
    match browser_at(r) {
        Some(("", n)) if n == r.len() && p.starts(&["check", "show", "switch on"]).is_none() => Some(Act::Browser),
        _ => None, // "open Chrome" is an app, like any other
    }
}

/// "github dot com slash nijil", "docs.python.org" → the address. None: not one. `opens`: you said to
/// open it, so its name can be a few words ("times of india dot com").
fn address(p: Part, opens: bool) -> Option<String> {
    const ENDS: &[&str] = &["com", "org", "net", "in", "io", "dev", "ai", "co", "uk", "gov", "edu", "app", "me", "tv", "xyz", "info", "us", "ca", "au", "de", "fr", "eu", "so", "gg", "site", "online", "tech", "page"];
    let name = p.l.iter().position(|w| w == "dot").unwrap_or(0);
    if p.none() || p.len() > 9 || name > if opens { 4 } else { 1 } || p.upto(name).has(&["on", "for", "in", "and", "from"]) {
        return None;
    }
    let (mut t, mut dot, mut gap) = (String::new(), false, false);
    for w in p.o {
        match w.to_lowercase().as_str() {
            "dot" => {
                t.push('.');
                (dot, gap) = (true, false);
            }
            "slash" => t.push('/'),
            w => {
                gap |= !t.is_empty() && !t.ends_with(['.', '/']);
                if gap && dot {
                    return None; // words after the address: a sentence
                }
                t.push_str(w);
            }
        }
    }
    if gap {
        return None;
    }
    let (host, path) = t.split_once('/').unwrap_or((&t, ""));
    let parts: Vec<&str> = host.split('.').collect();
    let ok = |s: &&str| !s.is_empty() && s.len() < 64 && !s.starts_with('-') && !s.ends_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if parts.len() < 2 || !parts.iter().all(ok) || !ENDS.contains(parts.last()?) || path.contains("..") || !path.chars().all(|c| c.is_ascii_alphanumeric() || "-_/.".contains(c)) {
        return None;
    }
    Some(if path.is_empty() { host.to_string() } else { format!("{host}/{path}") })
}

/// "open Chrome and search YouTube for lofi", "go to Amazon and look for headphones", "on YouTube, play Believer".
fn two_steps(p: Part, ctx: &Ctx) -> Option<Act> {
    let n = p.starts(OPEN).or_else(|| p.starts(&["in", "on", "inside", "using"]))?;
    let r = p.after(n).skip(THE);
    // "google chrome" is the browser, not Google
    let (via, x, n) = match (browser_at(r), site_at(r, false)) {
        (Some((b, n)), x) if x.is_none_or(|x| n >= x.1) => (Some(b).filter(|b| !b.is_empty()), None, n),
        (_, Some((x, n))) => (None, Some(x), n),
        _ => return None,
    };
    let rest = r.after(n).skip(&["app", "website", "browser"]);
    let joined = rest.starts(&["and", "then", "for me", "please", "to", "also"]).is_some();
    let rest = polite(rest.skip(&["and", "then", "for me", "please", "to", "also", "there"])).0;
    if rest.none() || (!joined && rest.starts(SEARCH).is_none() && rest.starts(&["play", "find", "look for", "go to", "open"]).is_none()) {
        return None;
    }
    let ctx = match x {
        Some(x) => Ctx { last: Some((x.label.into(), Duration::ZERO)), ..ctx.clone() },
        // what was open before doesn't count in a browser you've just asked for
        None => Ctx { last: None, title: String::new(), ..ctx.clone() },
    };
    // "open Google and type cats" is a search
    if let Some(q) = rest.eat(&["type", "type in", "write", "enter", "put in"]) {
        return look_up(None, q, via, &ctx);
    }
    Some(match order(rest, false, &ctx)? {
        Act::Search { site, query, via: v } => Act::Search { site, query, via: v.or(via) },
        Act::Play { site, query, via: v } => Act::Play { site, query, via: v.or(via) },
        Act::NoQuery { site, play, via: v } => Act::NoQuery { site, play, via: v.or(via) },
        Act::Site { site, via: v, .. } if x.is_none() => Act::Site { site, app: false, via: v.or(via) },
        Act::Address { url, via: v } if x.is_none() => Act::Address { url, via: v.or(via) },
        _ => return None, // two things to do: one at a time
    })
}

/// Browser keys. Only whole phrases: "go back to sleep" isn't one.
fn key(p: Part, ctx: &Ctx) -> Option<Key> {
    use Key::*;
    if p.len() > 10 {
        return None;
    }
    let w: Vec<&str> = p.l.iter().map(String::as_str).filter(|w| !["the", "a", "an", "this", "that", "my", "current", "bit", "little", "more", "some", "further", "just", "browser", "chrome"].contains(w)).collect();
    let t = w.join(" ").replace("web page", "page").replace("webpage", "page").replace("website", "page").replace("re open", "reopen").replace("re load", "reload");
    const ALL: &[(Key, &[&str])] = &[
        (NewTab, &["new tab", "open new tab", "open another tab", "another tab", "create new tab", "add new tab", "make new tab", "open up new tab", "open tab", "launch new tab", "start new tab", "give me new tab", "open one tab", "open fresh tab", "open new tab in", "add tab", "go to new tab"]),
        (CloseTab, &["close tab", "shut tab", "close out tab", "close out of tab", "exit tab", "close tab im on", "get rid of tab", "shut down tab", "remove tab", "close one tab"]),
        (ReopenTab, &[
            "reopen tab", "reopen closed tab", "reopen last tab", "reopen last closed tab", "open last closed tab", "open closed tab", "bring back tab", "bring back last tab", "bring tab back", "bring back closed tab", "restore tab", "restore last tab", "restore closed tab",
            "undo close tab", "undo closed tab", "undo tab close", "open tab i closed", "reopen tab i closed", "bring back tab i closed", "open previously closed tab", "open tab again",
        ]),
        (NextTab, &["next tab", "go to next tab", "switch to next tab", "switch tab", "switch tabs", "change tab", "change tabs", "move to next tab", "tab right", "go to other tab", "switch to other tab", "other tab", "go next tab", "switch to another tab", "show next tab", "open next tab"]),
        (PrevTab, &["previous tab", "go to previous tab", "switch to previous tab", "prev tab", "move to previous tab", "go back to previous tab", "go back tab", "tab left", "go back to last tab", "switch back to previous tab", "go previous tab", "show previous tab", "open previous tab", "go back one tab"]),
        (NewWindow, &["new window", "open new window", "open another window", "open up new window"]),
        (Private, &[
            "incognito", "open incognito", "open incognito window", "new incognito window", "open new incognito window", "open incognito tab", "new incognito tab", "open new incognito tab", "incognito window", "incognito mode", "open incognito mode", "go incognito", "private window",
            "open private window", "open new private window", "new private window", "open private tab", "new private tab", "go to incognito mode", "open inprivate window", "private browsing",
        ]),
        (Back, &["go back", "back", "previous page", "go to previous page", "back page", "go back page", "go back one page", "go to last page", "take me back", "navigate back", "go one page back", "page back", "go back to previous page", "go back to last page", "go back once", "back one page"]),
        (Forward, &["go forward", "forward", "go forward page", "go forward one page", "forward one page", "move forward", "navigate forward", "page forward", "go one page forward"]),
        (Refresh, &["refresh", "reload", "refresh page", "reload page", "refresh tab", "reload tab", "refresh it", "reload it", "hit refresh", "do refresh", "refresh once", "refresh site", "reload site"]),
        (ScrollDown, &["scroll down", "scroll", "page down", "scroll down page", "scroll page down", "keep scrolling", "keep scrolling down", "scroll it down", "scroll again", "scroll down again", "scroll page", "scroll downwards", "go down", "scroll below"]),
        (ScrollUp, &["scroll up", "page up", "scroll up page", "scroll page up", "keep scrolling up", "scroll back up", "scroll it up", "scroll up again", "scroll upwards", "go up"]),
        (Top, &["scroll to top", "go to top", "scroll all way up", "back to top", "go back to top", "scroll to top of page", "go to top of page", "top of page", "scroll up to top", "take me to top", "scroll back to top", "scroll all way to top"]),
        (Bottom, &["scroll to bottom", "go to bottom", "scroll all way down", "scroll to bottom of page", "go to bottom of page", "bottom of page", "scroll to end", "scroll down to bottom", "take me to bottom", "go to end of page", "scroll to end of page", "scroll all way to bottom"]),
        (ZoomIn, &["zoom in", "zoom in page", "zoom page in", "zoom it in", "zoom in once", "zoom in again", "increase zoom", "zoom into page", "zoom in on page", "make text bigger", "make page bigger"]),
        (ZoomOut, &["zoom out", "zoom out page", "zoom page out", "zoom it out", "zoom out once", "zoom out again", "decrease zoom", "reduce zoom", "zoom out of page", "make text smaller", "make page smaller"]),
        (ZoomReset, &["reset zoom", "zoom reset", "normal zoom", "zoom back to normal", "zoom to normal", "reset zoom level", "default zoom", "zoom to 100%", "zoom 100%", "set zoom to 100%", "set zoom to 100", "zoom to 100"]),
    ];
    if let Some((k, _)) = ALL.iter().find(|(_, ps)| ps.contains(&t.as_str())) {
        return Some(*k);
    }
    // any other window's full screen is control.rs's (it maximizes it)
    let full = ["full", "screen", "fullscreen", "go", "make", "it", "enter", "exit", "leave", "video", "come", "out", "of", "put", "in", "on", "to", "turn", "off", "mode", "get"];
    if browser_exe(&ctx.front).is_some() && (t.contains("full screen") || t.contains("fullscreen")) && w.iter().all(|x| full.contains(x)) {
        return Some(FullScreen);
    }
    // on YouTube a bigger video is a full-screen one, not a bigger window
    if browser_exe(&ctx.front).is_some() && ctx.title.contains("YouTube") && ["maximize video", "maximise video", "enlarge video", "expand video", "make video bigger", "make video larger", "make video big", "make video full", "make video fill screen"].contains(&t.as_str()) {
        return Some(FullScreen);
    }
    // "go to the third tab", "tab 3"
    let r: Vec<&str> = w.iter().copied().filter(|x| !["go", "to", "switch", "open", "number", "move", "show", "me"].contains(x)).collect();
    let n = match r[..] {
        ["tab", n] | [n, "tab"] => n,
        _ => return None,
    };
    const NTH: &[&[&str]] = &[
        &["first", "one", "1", "1st"], &["second", "two", "2", "2nd"], &["third", "three", "3", "3rd"], &["fourth", "four", "4", "4th"], &["fifth", "five", "5", "5th"], &["sixth", "six", "6", "6th"], &["seventh", "seven", "7", "7th"], &["eighth", "eight", "8", "8th"], &["last", "final"],
    ];
    NTH.iter().position(|x| x.contains(&n)).map(|i| Tab(i as u8 + 1))
}

fn media(p: Part) -> Option<Media> {
    let t: Vec<&str> = p.l.iter().map(String::as_str).filter(|w| !["the", "a", "this", "that", "some", "current", "to"].contains(w)).collect();
    match t.join(" ").as_str() {
        "play" | "resume" | "unpause" | "resume music" | "resume song" | "resume video" | "play music" | "play song" | "play songs" | "play video" | "continue playing" | "keep playing" | "start music" | "start playing" | "play it" | "press play" | "hit play" | "play something"
        | "put on music" | "put music on" | "put on song" | "put on songs" | "play again" | "resume playing" | "resume playback" | "continue music" | "continue song" | "start playing music" | "turn on music" | "switch on music" | "play any song" | "play me something" | "play me song"
        | "play nice song" | "play good song" | "play good music" | "play my music" => Some(Media::Play),
        "pause" | "pause music" | "pause song" | "pause video" | "pause it" | "stop music" | "stop song" | "stop playing" | "stop video" | "stop playing music" | "pause playback" | "hit pause" | "press pause" | "stop songs" | "pause youtube" | "pause spotify" | "turn off music"
        | "switch off music" | "turn music off" | "stop playback" | "pause movie" | "pause my music" | "stop my music" => Some(Media::Pause),
        "next" | "next song" | "skip" | "skip song" | "next track" | "skip track" | "next one" | "play next" | "play next song" | "go next song" | "change song" | "skip it" | "next video" | "play next track" | "play next one" | "skip next song" | "play next video" | "play another song"
        | "another song" | "go next track" | "different song" | "play different song" => Some(Media::Next),
        "previous" | "previous song" | "prev" | "last song" | "previous track" | "play previous" | "play previous song" | "go back song" | "go back one song" | "play last song" | "go previous song" | "previous video" | "play previous track" | "last track" | "go back previous song"
        | "play previous one" => Some(Media::Previous),
        _ => None,
    }
}

/// Brightness, the mic, lock, a screenshot.
fn this_pc(p: Part) -> Option<Act> {
    let only = |ok: &[&str]| p.l.iter().all(|w| ok.contains(&w.as_str()) || is_number(w));
    const BRIGHT: &[&str] = &[
        "brightness", "screen", "display", "monitor", "laptop", "the", "my", "a", "of", "to", "at", "by", "set", "make", "turn", "change", "put", "percent", "percentage", "%", "up", "down", "increase", "decrease", "raise", "lower", "reduce", "bit", "little", "more", "less",
        "brighter", "dimmer", "dim", "darker", "brighten", "full", "max", "maximum", "min", "minimum", "half", "lowest", "highest", "it", "level", "on", "keep", "bring", "hundred", "pc", "some", "low", "high",
    ];
    let about = p.has(&["brightness"]) || p.has(&["brighter", "dimmer", "brighten", "dim", "darker"]) && (p.has(&["screen", "display", "monitor"]) || p.len() <= 3);
    if about && p.len() <= 10 && only(BRIGHT) {
        let up = p.has(&["up", "increase", "raise", "brighter", "brighten", "more", "high"]);
        let down = p.has(&["down", "decrease", "lower", "reduce", "dimmer", "dim", "darker", "less", "low"]);
        return Some(Act::Bright(match number(p).map(|n| n.min(100)) {
            // "up by 20" is a step; "up to 20" is where it ends
            Some(n) if p.has(&["by"]) && up != down => Bright::By(if up { n as i32 } else { -(n as i32) }),
            Some(n) => Bright::To(n),
            None if p.has(&["full", "max", "maximum", "highest"]) => Bright::To(100),
            None if p.has(&["half"]) => Bright::To(50),
            None if p.has(&["min", "minimum", "lowest"]) => Bright::To(5),
            None if up != down => Bright::By(if up { 15 } else { -15 }),
            None => return None,
        }));
    }
    let mic = p.has(&["mic", "mike", "microphone"]) || p.is(&["mute me", "mute myself", "unmute me", "unmute myself"]);
    if mic && only(&["mic", "mike", "microphone", "mute", "unmute", "my", "the", "turn", "switch", "on", "off", "me", "myself", "disable", "enable", "put", "back"]) {
        if p.has(&["unmute", "on", "enable"]) && !p.has(&["mute", "off"]) {
            return Some(Act::Mic(false));
        }
        return p.has(&["mute", "off", "disable"]).then_some(Act::Mic(true));
    }
    let t = p.l.iter().map(String::as_str).filter(|w| !["the", "my", "a", "this", "up", "another", "quick"].contains(w)).collect::<Vec<_>>().join(" ");
    match t.as_str() {
        "lock" | "lock pc" | "lock computer" | "lock laptop" | "lock screen" | "lock system" | "lock machine" | "lock windows" | "lock it" | "lock desktop" | "lock pc screen" | "lock computer screen" | "lock laptop screen" | "lock device" => Some(Act::Lock),
        "screenshot" | "screen shot" | "take screenshot" | "take screen shot" | "take screenshot of screen" | "take screenshot of page" | "take screenshot of window" | "grab screenshot" | "capture screen" | "capture screenshot" | "screen capture" | "take snip" | "take snapshot"
        | "take screen grab" | "screen grab" | "take screen capture" | "snip" | "snip screen" | "take ss" | "get screenshot" | "click screenshot" | "click screen shot" | "take screenshot of it" | "take picture of screen" | "take photo of screen" | "make screenshot" => Some(Act::Snip),
        _ => None,
    }
}

/// Timers, alarms, reminders, and the focus timer.
fn clock(p: Part) -> Option<Act> {
    const AMOUNT: &[&str] = &["minute", "minutes", "min", "mins", "hour", "hours", "second", "seconds", "for", "a", "an", "the", "my", "of", "half", "and", "to"];
    let only = |ok: &[&str]| p.l.iter().all(|w| ok.contains(&w.as_str()) || AMOUNT.contains(&w.as_str()) || is_number(w));
    // "focus Chrome" brings a window up, and plain "focus" could be that too
    const FOCUS: &[&str] = &["focus", "focusing", "focussing", "pomodoro"];
    let about = ["timer", "session", "round", "mode", "start", "begin", "set", "me", "stop", "end", "pause", "resume", "cancel", "finish", "new", "time", "continue", "on", "off", "turn"];
    if p.len() > 1 && p.len() <= 10 && p.has(FOCUS) && only(&[FOCUS, &about].concat()) {
        let hour = p.has(&["hour", "hours"]);
        let mins = number(p).map(|n| if hour { n * 60 } else { n }).or_else(|| hour.then_some(if p.has(&["half"]) { 30 } else { 60 }));
        return Some(Act::Focus(if p.has(&["stop", "end", "cancel", "finish", "off"]) {
            Focus::Stop
        } else if p.has(&["pause"]) {
            Focus::Pause
        } else if p.has(&["resume", "continue"]) {
            Focus::Resume
        } else {
            Focus::Start(mins.map(|n| n.clamp(5, 180)))
        }));
    }
    if p.starts(&["remind me", "set a reminder", "set reminder", "create a reminder", "add a reminder", "make a reminder", "give me a reminder", "put a reminder", "set me a reminder"]).is_some() {
        return Some(Act::Clock(Clock::Reminder));
    }
    let starts = p.starts(&["set", "start", "create", "add", "make", "put", "begin", "run", "give me", "open", "keep"]).is_some();
    if p.starts(&["wake me", "alarm for", "alarm at"]).is_some() || (starts && p.len() <= 14 && p.has(&["alarm", "alarms"])) {
        return Some(Act::Clock(Clock::Alarm));
    }
    if p.has(&["stopwatch"]) && (starts || p.len() == 1) || p.is(&["start a stop watch", "start the stop watch", "start stop watch"]) {
        return Some(Act::Clock(Clock::Stopwatch));
    }
    let timer = p.has(&["timer"]) && only(&["timer", "set", "start", "create", "add", "make", "put", "begin", "run", "give", "me", "open", "keep", "new", "countdown"]) || p.starts(&["timer for", "set a timer", "set timer", "start a timer", "start timer"]).is_some();
    timer.then_some(Act::Clock(Clock::Timer))
}

/// A question the web knows. The last resort, so only clear ones, and never about you or this PC.
fn question(p: Part) -> Option<Act> {
    let p = if p.starts(&["tell me about"]).is_some() { p } else { p.skip(&["show me", "tell me", "do you know"]) };
    if p.none() {
        return None;
    }
    let web = || Some(Act::Web(p.text()));
    const MINE: &[&str] = &[
        "my", "mine", "me", "i", "im", "ive", "you", "your", "youre", "yours", "we", "us", "our", "he", "she", "they", "him", "her", "them", "hes", "shes", "this", "that", "these", "those", "here", "pc", "laptop", "computer", "screen", "file", "files", "folder", "battery", "volume",
        "wifi", "ram", "cpu", "gpu", "disk", "window", "windows", "tab", "tabs", "app", "apps", "clipboard", "meeting", "meetings", "standup", "calendar", "downloads", "download", "buddy", "deskbud", "brightness", "bluetooth", "ip", "uptime", "processes", "storage", "lunch", "dinner", "timer", "alarm",
    ];
    if p.len() > 20 {
        return None;
    }
    if let Some(q) = p.eat(&["tell me about", "define", "meaning of", "whats the meaning of", "what is the meaning of", "translate", "how do you say", "how do you spell", "population of", "capital of"]) {
        let words = p.starts(&["translate", "how do you"]).is_some();
        return (!q.none() && (words || !q.has(MINE)) && !["it", "this", "that"].contains(&q.l[0].as_str())).then(web).flatten();
    }
    if p.has(MINE) {
        return None;
    }
    let weather = p.has(&["weather", "forecast", "raining", "snowing", "humidity"]) || p.has(&["rain", "snow", "temperature"]) && p.has(&["will", "going", "outside", "today", "tomorrow", "in"]);
    if weather && p.len() <= 10 && (p.starts(&["what", "whats", "how", "hows", "will", "is", "weather", "show", "tell", "check", "temperature", "todays", "tomorrows", "does"]).is_some() || p.len() <= 2) {
        return web();
    }
    if p.is(&["whats the news", "what is the news", "latest news", "todays news", "show the news", "whats in the news", "news today"]) || p.starts(&["latest news about", "latest news on", "news about"]).is_some() {
        return web();
    }
    const ASKS: &[&str] = &[
        "who is", "whos", "who was", "who are", "who were", "who invented", "who won", "who wrote", "who made", "who discovered", "who founded", "who directed", "who sang", "who sings", "who plays", "who played", "who owns", "who built", "who painted", "who created", "who killed",
        "what is", "whats", "what are", "what was", "what were", "what does", "what causes", "what year", "what time is it in", "what day is", "what language", "what country", "when is", "whens", "when was", "when did", "when does", "when do", "when were", "when are", "where is", "wheres", "where was",
        "where are", "where did", "where do", "how tall", "how far", "how old", "how big", "how long is", "how long was", "how long does", "how long do", "how long did", "how deep", "how high", "how heavy", "how fast", "how hot", "how cold", "how many", "how much is", "how much does",
        "how much do", "how much did", "how much are", "how do", "how does", "how did", "how to", "why is", "why are", "why do", "why does", "why did", "why was", "why were", "which is the", "which country", "which city", "which planet", "which state",
    ];
    let n = p.starts(ASKS)?;
    // "who's calling", "what's going on", "what's the plan": talk
    let there = p.starts(&["what time is it in", "what is the time in", "whats the time in"]).is_some() || p.starts(&["what day is"]).is_some() && !p.has(&["it", "today", "tomorrow"]);
    let talk = ["going", "happening", "wrong", "matter", "plan", "point", "problem", "next", "it", "theres", "there", "calling", "coming", "other", "thing", "guy", "someone", "everyone", "everything", "something", "anyone", "dude", "up", "new", "deal", "status"];
    // the time and the date here are told elsewhere
    let today = p.has(&["time", "date", "day"]) && !p.has(&["in", "of", "did", "was", "does", "do", "for"]);
    (p.len() > n && p.len() > 2 && (there || !today) && (there || !p.has(&talk) || p.len() > 6)).then(web).flatten()
}

/// Not too long to say.
fn short(q: &str) -> String {
    let t: String = q.chars().take(60).collect();
    if t.len() < q.len() { format!("{}…", t.trim_end()) } else { t }
}

/// Amazon where you live (a Windows region like "IN").
fn amazon(region: &str) -> &'static str {
    match region {
        "IN" => "in",
        "GB" => "co.uk",
        "DE" | "AT" => "de",
        "FR" => "fr",
        "IT" => "it",
        "ES" => "es",
        "CA" => "ca",
        "AU" => "com.au",
        "JP" => "co.jp",
        "BR" => "com.br",
        "MX" => "com.mx",
        "NL" => "nl",
        "AE" => "ae",
        "SG" => "sg",
        _ => "com",
    }
}

// ------------------------------------------------------------------ doing it

use crate::{bright, expand, win};
use crate::sync::Mutex;
use std::sync::mpsc;
use std::time::Instant;

static LAST: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// Call it after opening an app by voice, so "open Chrome", then "search for lofi", go together.
pub fn note_opened(what: &str) {
    *LAST.lock().unwrap() = Some((what.to_string(), Instant::now()));
}

/// What's going on right now, for parse(). `pending`: what he just asked, if he did.
pub fn ctx(pending: Option<Pending>) -> Ctx {
    let last = LAST.lock().unwrap().as_ref().map(|(w, t)| (w.clone(), t.elapsed())).filter(|x| x.1 < FRESH);
    let (h, _, front) = front();
    // only a browser's title is read
    let title = if browser_exe(&front).is_some() { title_of(h) } else { String::new() };
    Ctx { last, front, title, pending }
}

fn hwnd(h: isize) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(h as *mut std::ffi::c_void)
}

/// The window in front: its handle, process and exe.
fn front() -> (isize, u32, String) {
    let h = win::foreground_hwnd();
    let mut pid = 0u32;
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd(h), Some(&mut pid)) };
    (h, pid, if pid == 0 { String::new() } else { win::process_name(pid) })
}

fn title_of(h: isize) -> String {
    let mut b = [0u16; 400];
    let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(hwnd(h), &mut b) } as usize;
    String::from_utf16_lossy(&b[..n.min(400)])
}

/// Where a running program's exe is.
pub(super) fn exe_path(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&b[..n as usize]))
    }
}

/// Where an installed browser's exe is.
fn installed(b: Browser) -> Option<String> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
        let k = winreg::RegKey::predef(root).open_subkey(format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{b}.exe")).ok()?;
        let p: String = k.get_value("").ok()?;
        let p = p.trim_matches('"').to_string();
        std::path::Path::new(&p).is_file().then_some(p)
    })
}

/// Open a web page: in the browser you named, the one in front, the one you just opened, or the default.
fn go(url: &str, via: Option<Browser>) -> bool {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return false;
    }
    let (_, pid, exe) = front();
    let there = browser_exe(&exe);
    let just = LAST.lock().unwrap().as_ref().filter(|x| x.1.elapsed() < FRESH).and_then(|(w, _)| {
        let w = Said::new(w);
        browser_at(w.all()).filter(|(b, n)| !b.is_empty() && *n == w.l.len()).map(|x| x.0)
    });
    let path = if there.is_some() && (via.is_none() || via == there) { exe_path(pid) } else { via.or(just).and_then(installed) };
    // the address is the only argument, and it starts with https: nothing in it can be a switch
    path.is_some_and(|p| std::process::Command::new(p).arg(url).spawn().is_ok()) || win::shell_open(url)
}

/// Run it on the side and wait at most this long; it finishes by itself if it's slower.
fn within<T: Send + 'static>(ms: u64, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_millis(ms)).ok()
}

/// Your country's Amazon.
fn at_home(url: String) -> String {
    if !url.starts_with("https://www.amazon.com/") {
        return url;
    }
    let mut b = [0u16; 16];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultGeoName(&mut b) };
    let region = String::from_utf16_lossy(&b[..(n.clamp(1, 16) - 1) as usize]);
    url.replacen("amazon.com", &format!("amazon.{}", amazon(&region)), 1)
}

/// Do it, and what to say about it. Never waits more than about 2 seconds.
pub fn run(act: &Act) -> Did {
    // what, never which words
    let log = |what: &str| super::agent::log(&format!("voice: {what}"));
    let opened = |ok: bool, say: String| if ok { Did::Done(say) } else { Did::Cant("The browser didn't open.".into()) };
    match act {
        Act::Search { site: l, query, via } | Act::Play { site: l, query, via } => {
            log(&format!("search on {l}"));
            let ok = go(&at_home(search_url(site(l), query)), *via);
            note_opened(l);
            let q = short(query);
            opened(
                ok,
                match act {
                    Act::Play { .. } => format!("Here's {q} on {l}. Pick the one you want."),
                    _ if *l == "Google" => format!("Searching for {q}."),
                    _ => format!("Searching {l} for {q}."),
                },
            )
        }
        Act::NoQuery { site: l, play, via } => {
            log(&format!("open {l}, and ask what for"));
            if !go(&at_home(site(l).home.into()), *via) {
                return Did::Cant("The browser didn't open.".into());
            }
            note_opened(l);
            let say = match *l {
                _ if *play => "What should I play?".into(),
                "Google" => "What should I search for?".into(),
                l => format!("What should I search {l} for?"),
            };
            Did::Ask { say, then: Pending { site: l, play: *play, via: *via } }
        }
        Act::Site { site: l, app, via } => {
            log(&format!("open {l}"));
            // the Start menu's list can take a moment the first time: the website then
            let name = l.to_lowercase();
            let target = if *app { within(1500, move || super::agent::resolve_open(&name)).flatten() } else { None };
            let ok = target.is_some_and(|(_, t)| win::shell_open(&t)) || go(&at_home(site(l).home.into()), *via);
            note_opened(l);
            opened(ok, format!("Opening {l}."))
        }
        Act::Address { url, via } => {
            log("open an address");
            let ok = go(&format!("https://{url}"), *via);
            // not a site of ours: a plain search goes to Google again
            note_opened(url);
            opened(ok, format!("Opening {}.", url.split('/').next().unwrap_or(url)))
        }
        Act::Browser => {
            log("open the browser");
            opened(go(site("Google").home, None), "Here's your browser.".into())
        }
        Act::Route(to) => {
            log("directions");
            let ok = go(&format!("https://www.google.com/maps/dir/?api=1&destination={}", encode(to)), None);
            note_opened("Google Maps");
            opened(ok, format!("Here's the way to {}.", short(to)))
        }
        Act::Web(q) => {
            log("a question for the web");
            opened(go(&search_url(site("Google"), q), None), "Here's what the web says.".into())
        }
        Act::Key(k) => {
            log(&format!("{k:?}"));
            press(*k)
        }
        Act::Media(m) => {
            log(&format!("media {m:?}"));
            media_now(*m)
        }
        Act::Bright(b) => {
            let b = *b;
            log("brightness");
            // an external monitor can take seconds to answer
            match within(1500, move || set_bright(b)) {
                Some(Some(n)) => Did::Done(format!("Brightness {n}%.")),
                Some(None) => Did::Cant("I can't change the brightness of this screen.".into()),
                None => Did::Done("Changing the brightness.".into()),
            }
        }
        Act::Mic(mute) => {
            let mute = *mute;
            log("mic");
            match within(1500, move || win::mic_mute(Some(mute))) {
                Some(Ok(_)) => Did::Done(if mute { "Your mic is muted." } else { "Your mic is on." }.into()),
                Some(Err(_)) => Did::Cant("I can't find a microphone.".into()),
                None => Did::Cant("The microphone didn't answer.".into()),
            }
        }
        Act::Lock => {
            use std::os::windows::process::CommandExt;
            log("lock");
            match std::process::Command::new("rundll32.exe").args(["user32.dll,LockWorkStation"]).creation_flags(0x0800_0000).spawn() {
                Ok(_) => Did::Done("Locking it.".into()),
                Err(_) => Did::Cant("I couldn't lock it.".into()),
            }
        }
        Act::Snip => {
            log("snip");
            if win::shell_open("ms-screenclip:") { Did::Done("Drag over what you want.".into()) } else { Did::Cant("The snipping tool didn't open.".into()) }
        }
        Act::Clock(c) => {
            log("clock");
            let what = match c {
                Clock::Timer => "set timers",
                Clock::Alarm => "set alarms",
                Clock::Stopwatch => "run a stopwatch",
                Clock::Reminder => "set reminders",
            };
            if win::shell_open("ms-clock:") { Did::Done(format!("I can't {what} myself yet, so here's Clock.")) } else { Did::Cant(format!("I can't {what} yet.")) }
        }
        Act::Focus(f) => focus(*f),
        Act::Type => Did::Cant("I can't type for you by voice yet.".into()),
    }
}

/// The focus timer lives in his window (services/focus.ts): the same message its panel sends.
fn focus(f: Focus) -> Did {
    use tauri::Emitter;
    super::agent::log("voice: focus timer");
    let cmd = match f {
        Focus::Start(Some(n)) => serde_json::json!({ "action": "start", "minutes": n }),
        Focus::Start(None) => serde_json::json!({ "action": "start" }),
        Focus::Pause => serde_json::json!({ "action": "pause" }),
        Focus::Resume => serde_json::json!({ "action": "resume" }),
        Focus::Stop => serde_json::json!({ "action": "stop" }),
    };
    if !super::agent::APP.get().is_some_and(|a| a.emit("focus-cmd", cmd).is_ok()) {
        return Did::Cant("The focus timer didn't answer.".into());
    }
    Did::Done(match f {
        Focus::Start(Some(n)) => format!("Focus for {n} minutes. I'll keep quiet."),
        Focus::Start(None) => "Focus time. I'll keep quiet.".into(),
        Focus::Pause => "Focus paused.".into(),
        Focus::Resume => "Back to it.".into(),
        Focus::Stop => "Focus stopped.".into(),
    })
}

/// The first screen's new level; None: none of them can be changed.
fn set_bright(b: Bright) -> Option<u32> {
    let mut now = None;
    for (id, level) in bright::list().into_iter().filter_map(|s| s.level.map(|l| (s.id, l))) {
        let to = match b {
            Bright::To(n) => n.min(100),
            Bright::By(d) => (level as i32 + d).clamp(0, 100) as u32,
        };
        if bright::set(&id, to).is_ok() && now.is_none() {
            now = Some(to);
        }
    }
    now
}

fn media_now(m: Media) -> Did {
    if matches!(m, Media::Next | Media::Previous) {
        super::agent::media_key(if m == Media::Next { "next" } else { "previous" });
        return Did::Done(if m == Media::Next { "Next one." } else { "Going back one." }.into());
    }
    let now = within(1000, win::now_playing).flatten();
    match (now, m) {
        (Some(n), Media::Play) if n.playing => Did::Done("It's already playing.".into()),
        (Some(n), Media::Pause) if n.playing => {
            super::agent::media_key("play_pause");
            Did::Done("Paused.".into())
        }
        (Some(n), Media::Play) => {
            super::agent::media_key("play_pause");
            Did::Done(if n.title.is_empty() { "Playing.".into() } else { format!("Playing {}.", short(&n.title)) })
        }
        (None, Media::Play) => {
            // opens your music app and presses play once it's up, which takes a while
            std::thread::spawn(|| super::agent::play_or_pause("play"));
            Did::Done("Starting your music.".into())
        }
        _ => Did::Done("Nothing's playing.".into()),
    }
}

/// Apps where Ctrl with +, - and 0 makes things bigger, smaller and normal again, as in a browser. (Not
/// everywhere: in Word it writes subscript.)
pub fn zooms_by_keys(exe: &str) -> bool {
    ["code", "cursor", "windsurf", "notepad", "windowsterminal", "ms-teams", "slack", "discord", "acrobat", "acrord32", "obsidian", "notion", "figma"].contains(&exe.to_lowercase().trim_end_matches(".exe"))
}
pub fn zoom(k: Key) -> bool {
    matches!(k, Key::ZoomIn | Key::ZoomOut | Key::ZoomReset)
}

/// The browser in front, if keys may go to it. Err: why not.
fn may_press(k: Key) -> Result<(isize, Browser), &'static str> {
    let (h, _, exe) = front();
    if win::is_remote_desktop(&exe) {
        return Err("That's a remote desktop, and I don't touch those.");
    }
    let b = browser_exe(&exe).or((zoom(k) && zooms_by_keys(&exe)).then_some("app")).ok_or("There's no browser in front.")?;
    // a remote desktop can run in a tab too
    if win::names_remote_desktop(&title_of(h)) {
        return Err("That looks like a remote desktop, and I don't touch those.");
    }
    Ok((h, b))
}

fn press(k: Key) -> Did {
    const CTRL: u16 = 0x11;
    const SHIFT: u16 = 0x10;
    const ALT: u16 = 0x12;
    let (h, b) = match may_press(k) {
        Ok(x) => x,
        // no browser in front: a new tab can still be had
        Err(_) if matches!(k, Key::NewTab | Key::NewWindow) => {
            return if go(site("Google").home, None) { Did::Done("Here's a new tab.".into()) } else { Did::Cant("The browser didn't open.".into()) };
        }
        Err(e) => return Did::Cant(e.into()),
    };
    let letter = |c: char| c as u16;
    let (keys, say): (Vec<u16>, &str) = match k {
        Key::NewTab => (vec![CTRL, letter('T')], "New tab."),
        Key::CloseTab => (vec![CTRL, letter('W')], "Closed it."),
        Key::ReopenTab => (vec![CTRL, SHIFT, letter('T')], "Brought it back."),
        Key::NextTab => (vec![CTRL, 0x09], "Next tab."),
        Key::PrevTab => (vec![CTRL, SHIFT, 0x09], "Previous tab."),
        Key::Tab(n) => (vec![CTRL, letter('0') + n.clamp(1, 9) as u16], "There you go."),
        Key::NewWindow => (vec![CTRL, letter('N')], "New window."),
        Key::Private => (vec![CTRL, SHIFT, letter(if b == "firefox" { 'P' } else { 'N' })], "Private window."),
        Key::Back => (vec![ALT, 0x25], "Going back."),
        Key::Forward => (vec![ALT, 0x27], "Going forward."),
        Key::Refresh => (vec![0x74], "Refreshing."),
        Key::ScrollDown => (vec![0x22], "Scrolling down."),
        Key::ScrollUp => (vec![0x21], "Scrolling up."),
        Key::Top => (vec![CTRL, 0x24], "Top of the page."),
        Key::Bottom => (vec![CTRL, 0x23], "Bottom of the page."),
        Key::ZoomIn => (vec![CTRL, 0xBB], "Zooming in."),
        Key::ZoomOut => (vec![CTRL, 0xBD], "Zooming out."),
        Key::ZoomReset => (vec![CTRL, letter('0')], "Back to normal size."),
        Key::FullScreen => (vec![0x7A], "Full screen."),
    };
    // the talk keys may still be down: they'd change what these mean
    const HELD: &[u16] = &[CTRL, SHIFT, ALT, 0x5B, 0x5C];
    win::wait_keys_released(HELD, Duration::from_millis(800));
    if HELD.iter().any(|k| expand::down(*k)) {
        return Did::Cant("Let go of the keys, then ask me again.".into());
    }
    // a video on YouTube has a full screen of its own; F11 only makes the browser bigger around it
    let keys = match k {
        Key::FullScreen if super::screen::on_a_video(h) => {
            if super::doer::ui::typing_spot() {
                return Did::Cant("You're in a text box there. Click the video, then ask me again.".into());
            }
            vec![letter('F')]
        }
        _ => keys,
    };
    let mut seq: Vec<_> = keys.iter().map(|v| expand::vk(*v, false)).collect();
    seq.extend(keys.iter().rev().map(|v| expand::vk(*v, true)));
    // looked at again, right before: you may have switched windows
    if !may_press(k).is_ok_and(|x| x.0 == h) {
        return Did::Cant("The window in front changed, so I left it alone.".into());
    }
    expand::send(&seq);
    Did::Done(say.into())
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    fn se(site: &'static str, q: &str) -> Act {
        Act::Search { site, query: q.into(), via: None }
    }
    fn pl(site: &'static str, q: &str) -> Act {
        Act::Play { site, query: q.into(), via: None }
    }
    fn no(site: &'static str) -> Act {
        Act::NoQuery { site, play: false, via: None }
    }
    fn st(site: &'static str) -> Act {
        Act::Site { site, app: false, via: None }
    }
    fn ap(site: &'static str) -> Act {
        Act::Site { site, app: true, via: None }
    }
    fn ad(url: &str) -> Act {
        Act::Address { url: url.into(), via: None }
    }
    fn k(k: Key) -> Act {
        Act::Key(k)
    }
    fn after(what: &str, secs: u64) -> Ctx {
        Ctx { last: Some((what.into(), Duration::from_secs(secs))), ..Ctx::default() }
    }
    /// Every row that's wrong, not only the first.
    fn table(ctx: &Ctx, rows: &[(&str, Act)]) {
        let bad: Vec<String> = rows.iter().filter_map(|(t, a)| Some(parse(t, ctx)).filter(|g| g.as_ref() != Some(a)).map(|g| format!("{t:?}\n    got  {g:?}\n    want {a:?}"))).collect();
        assert!(bad.is_empty(), "{} of {}:\n{}", bad.len(), rows.len(), bad.join("\n"));
    }

    #[test]
    fn searches() {
        table(&Ctx::default(), &[
            ("search YouTube for lofi", se("YouTube", "lofi")),
            ("Search YouTube for lofi beats.", se("YouTube", "lofi beats")),
            ("search you tube for cats", se("YouTube", "cats")),
            ("Search U Tube for cats please", se("YouTube", "cats")),
            ("can you search on YouTube for how to tie a tie", se("YouTube", "how to tie a tie")),
            ("search in youtube for arijit singh songs", se("YouTube", "arijit singh songs")),
            ("search lofi on YouTube", se("YouTube", "lofi")),
            ("search for lofi on you tube for me", se("YouTube", "lofi")),
            ("uh search uh YouTube for um cats", se("YouTube", "cats")),
            ("I want to search YouTube for Minecraft videos", se("YouTube", "Minecraft videos")),
            ("YouTube lofi hip hop", se("YouTube", "lofi hip hop")),
            ("youtube search cute puppies", se("YouTube", "cute puppies")),
            ("search youtube cute puppies", se("YouTube", "cute puppies")),
            ("look up pasta recipes on YouTube", se("YouTube", "pasta recipes")),
            ("find videos of cats", se("YouTube", "cats")),
            ("find me a video about black holes", se("YouTube", "black holes")),
            ("show me videos of dogs", se("YouTube", "dogs")),
            ("search for videos about space", se("YouTube", "space")),
            ("look up the Eiffel Tower", se("Google", "the Eiffel Tower")),
            ("look up best laptops under 50000", se("Google", "best laptops under 50000")),
            ("google pasta recipes", se("Google", "pasta recipes")),
            ("Google how to boil an egg", se("Google", "how to boil an egg")),
            ("just google it support salary na", se("Google", "it support salary")),
            ("search Google for cheap flights to Goa", se("Google", "cheap flights to Goa")),
            ("search for salt and pepper", se("Google", "salt and pepper")),
            ("Search the web for Rust tutorials", se("Google", "Rust tutorials")),
            ("search the internet for jobs in Kochi", se("Google", "jobs in Kochi")),
            ("search online for cheap monitors", se("Google", "online for cheap monitors")),
            ("search cheap monitors online", se("Google", "cheap monitors")),
            ("find a pasta recipe on google", se("Google", "a pasta recipe")),
            ("do a google search for C++ books", se("Google", "C++ books")),
            ("could you please look up node.js release dates", se("Google", "node.js release dates")),
            ("google pixel price", se("Google", "google pixel price")),
            ("search google pixel 9 price", se("Google", "google pixel 9 price")),
            ("search GitHub copilot pricing", se("Google", "GitHub copilot pricing")),
            ("search for how to clear my downloads folder", se("Google", "how to clear my downloads folder")),
            ("search for how to clear the cache in Chrome", se("Google", "how to clear the cache in Chrome")),
            ("search how to earn money on YouTube", se("Google", "how to earn money on YouTube")),
            ("search Amazon for wireless headphones", se("Amazon", "wireless headphones")),
            ("find running shoes on Amazon", se("Amazon", "running shoes")),
            ("look for a phone stand on amazon dot com", se("Amazon", "a phone stand")),
            ("buy batteries on Amazon", se("Amazon", "batteries")),
            ("check the price of iPhone on Flipkart", se("Flipkart", "the price of iPhone")),
            ("search Wikipedia for Alan Turing", se("Wikipedia", "Alan Turing")),
            ("look up Alan Turing on wiki pedia", se("Wikipedia", "Alan Turing")),
            ("search git hub for tauri plugins", se("GitHub", "tauri plugins")),
            ("search tauri on GitHub", se("GitHub", "tauri")),
            ("search Spotify for Coldplay", se("Spotify", "Coldplay")),
            ("search maps for coffee shops", se("Google Maps", "coffee shops")),
            ("find the Taj Mahal on the map", se("Google Maps", "the Taj Mahal")),
            ("find petrol pumps near me", se("Google Maps", "petrol pumps near me")),
            ("show me restaurants nearby", se("Google Maps", "restaurants nearby")),
            ("where is the nearest ATM", se("Google Maps", "nearest ATM")),
            ("coffee shops near me", se("Google Maps", "coffee shops near me")),
            ("search images of golden retrievers", se("Google Images", "golden retrievers")),
            ("show me pictures of the Alps", se("Google Images", "the Alps")),
            ("search Google Images for logos", se("Google Images", "logos")),
            ("search google for images of cats", se("Google Images", "cats")),
            ("search reddit for mechanical keyboards", se("Reddit", "mechanical keyboards")),
            ("ask chat GPT how to make tea", se("ChatGPT", "how to make tea")),
            ("directions to the airport", Act::Route("airport".into())),
            ("navigate to Lulu Mall", Act::Route("Lulu Mall".into())),
            ("search YouTube", no("YouTube")),
            ("Search on YouTube.", no("YouTube")),
            ("search something", no("Google")),
            ("I want to search something on you tube", no("YouTube")),
            ("search", no("Google")),
            ("look something up", no("Google")),
            ("search for a video", no("YouTube")),
            ("search YouTube and play Believer", se("YouTube", "Believer")),
            ("search restaurants near me", se("Google Maps", "restaurants near me")),
            ("do a Google image search for cats", se("Google Images", "cats")),
            ("search google", no("Google")),
            ("search amazon", no("Amazon")),
        ]);
    }

    #[test]
    fn in_the_browser_you_named() {
        let c = Some("chrome");
        table(&Ctx::default(), &[
            ("search YouTube for lofi in Chrome", Act::Search { site: "YouTube", query: "lofi".into(), via: c }),
            ("open Chrome and search YouTube for lofi", Act::Search { site: "YouTube", query: "lofi".into(), via: c }),
            ("Open Google Chrome and then search for lofi.", Act::Search { site: "Google", query: "lofi".into(), via: c }),
            ("open chrome search youtube for cats", Act::Search { site: "YouTube", query: "cats".into(), via: c }),
            ("in Edge, search for weather radar", Act::Search { site: "Google", query: "weather radar".into(), via: Some("msedge") }),
            ("open Chrome and go to YouTube", Act::Site { site: "YouTube", app: false, via: c }),
            ("open YouTube in Firefox", Act::Site { site: "YouTube", app: false, via: Some("firefox") }),
            ("open github dot com on chrome", Act::Site { site: "GitHub", app: false, via: c }),
            ("open chrome and play despacito", Act::Play { site: "YouTube", query: "despacito".into(), via: c }),
            ("open the browser and search for flights", se("Google", "flights")),
            ("open YouTube and search for cats", se("YouTube", "cats")),
            ("open you tube and play Believer", pl("YouTube", "Believer")),
            ("go to Amazon and look for headphones", se("Amazon", "headphones")),
            ("open Google and type best pizza", se("Google", "best pizza")),
            ("on YouTube play Shape of You", pl("YouTube", "Shape of You")),
            ("open YouTube and search", no("YouTube")),
        ]);
    }

    #[test]
    fn playing() {
        use Media::*;
        table(&Ctx::default(), &[
            ("play Believer", pl("YouTube", "Believer")),
            ("Play Believer by Imagine Dragons on YouTube.", pl("YouTube", "Believer by Imagine Dragons")),
            ("can you play some lofi music", pl("YouTube", "lofi music")),
            ("put on some jazz", pl("YouTube", "jazz")),
            ("put some jazz on", pl("YouTube", "jazz")),
            ("play the song Tum Hi Ho", pl("YouTube", "Tum Hi Ho")),
            ("play Blinding Lights on Spotify", pl("Spotify", "Blinding Lights")),
            ("listen to Arijit Singh", pl("YouTube", "Arijit Singh")),
            ("I want to listen to Taylor Swift on spotify", pl("Spotify", "Taylor Swift")),
            ("watch cat videos", pl("YouTube", "cat videos")),
            ("I want to watch Stranger Things on Netflix", pl("Netflix", "Stranger Things")),
            ("play Stranger Things on Netflix", pl("Netflix", "Stranger Things")),
            ("play something on YouTube", Act::NoQuery { site: "YouTube", play: true, via: None }),
            ("play a song on spotify", Act::NoQuery { site: "Spotify", play: true, via: None }),
            ("play", Act::Media(Play)),
            ("play some music", Act::Media(Play)),
            ("put on some music please", Act::Media(Play)),
            ("play a song for me", Act::Media(Play)),
            ("resume", Act::Media(Play)),
            ("Pause.", Act::Media(Pause)),
            ("pause the video", Act::Media(Pause)),
            ("stop the music", Act::Media(Pause)),
            ("next song", Act::Media(Next)),
            ("skip this song", Act::Media(Next)),
            ("play the next song", Act::Media(Next)),
            ("previous track", Act::Media(Previous)),
            ("go back to the previous song", Act::Media(Previous)),
        ]);
    }

    #[test]
    fn sites() {
        table(&Ctx::default(), &[
            ("open YouTube", st("YouTube")),
            ("Open you tube.", st("YouTube")),
            ("just open YouTube na", st("YouTube")),
            ("switch on YouTube", st("YouTube")),
            ("go to YouTube", st("YouTube")),
            ("take me to YouTube please", st("YouTube")),
            ("I want to open YouTube", st("YouTube")),
            ("YouTube", st("YouTube")),
            ("open Gmail", st("Gmail")),
            ("open gmail dot com", st("Gmail")),
            ("check my gmail", st("Gmail")),
            ("open chat GPT", ap("ChatGPT")),
            ("open the Reddit website", st("Reddit")),
            ("open google", st("Google")),
            ("open Google dot com", st("Google")),
            ("open google maps", st("Google Maps")),
            ("open Google Docs", st("Google Docs")),
            ("open WhatsApp", ap("WhatsApp")),
            ("open whats app web", st("WhatsApp")),
            ("open Spotify", ap("Spotify")),
            ("open linked in", ap("LinkedIn")),
            ("go to github dot com", st("GitHub")),
            ("go to GitHub.com", st("GitHub")),
            ("open docs dot python dot org", ad("docs.python.org")),
            ("open github dot com slash nijil71", ad("github.com/nijil71")),
            ("visit times of india dot com", ad("timesofindia.com")),
            ("go to bbc dot co dot uk", ad("bbc.co.uk")),
            ("open amazon dot in", ad("amazon.in")),
            ("deskbud.app", ad("deskbud.app")),
            ("open YouTube in a new tab", st("YouTube")),
            ("open the browser", Act::Browser),
            ("open my web browser", Act::Browser),
        ]);
    }

    #[test]
    fn browser_keys() {
        use Key::*;
        table(&Ctx { front: "chrome.exe".into(), ..Ctx::default() }, &[
            ("open a new tab", k(NewTab)),
            ("New tab.", k(NewTab)),
            ("close this tab", k(CloseTab)),
            ("close the tab please", k(CloseTab)),
            ("reopen the last tab", k(ReopenTab)),
            ("open the tab I just closed", k(ReopenTab)),
            ("next tab", k(NextTab)),
            ("switch to the next tab", k(NextTab)),
            ("go to the previous tab", k(PrevTab)),
            ("go to the third tab", k(Tab(3))),
            ("go to tab 2", k(Tab(2))),
            ("go to the last tab", k(Tab(9))),
            ("open an incognito window", k(Private)),
            ("go back", k(Back)),
            ("can you go back please", k(Back)),
            ("go forward", k(Forward)),
            ("refresh the page", k(Refresh)),
            ("reload", k(Refresh)),
            ("scroll down", k(ScrollDown)),
            ("scroll down a little bit more", k(ScrollDown)),
            ("scroll up a bit", k(ScrollUp)),
            ("scroll to the top", k(Top)),
            ("go to the bottom of the page", k(Bottom)),
            ("zoom in", k(ZoomIn)),
            ("zoom out a little", k(ZoomOut)),
            ("reset the zoom", k(ZoomReset)),
            ("make it full screen", k(FullScreen)),
            ("go full screen", k(FullScreen)),
        ]);
        // "maximize the video" is about the video, but only where there is one
        let yt = Ctx { front: "chrome.exe".into(), title: "A song - YouTube - Google Chrome".into(), ..Ctx::default() };
        for t in ["full screen in the video", "maximize the video", "make the video bigger", "make this video full screen"] {
            assert_eq!(parse(t, &yt), Some(Act::Key(FullScreen)), "{t}");
        }
        assert_eq!(parse("maximize the window", &yt), None);
        assert_eq!(parse("maximize the video", &Ctx { front: "chrome.exe".into(), title: "News - Google Chrome".into(), ..Ctx::default() }), None);
        // another app's full screen is control.rs's
        assert_eq!(parse("make it full screen", &Ctx { front: "notepad.exe".into(), ..Ctx::default() }), None);
    }

    #[test]
    fn this_pc_and_clock() {
        use Bright::*;
        table(&Ctx::default(), &[
            ("brightness 40", Act::Bright(To(40))),
            ("set the brightness to forty five percent", Act::Bright(To(45))),
            ("set brightness to 70%", Act::Bright(To(70))),
            ("full brightness", Act::Bright(To(100))),
            ("set the brightness to one hundred percent", Act::Bright(To(100))),
            ("turn the brightness up", Act::Bright(By(15))),
            ("increase the brightness by 20", Act::Bright(By(20))),
            ("make the screen dimmer", Act::Bright(By(-15))),
            ("dim the screen", Act::Bright(By(-15))),
            ("reduce the brightness a bit", Act::Bright(By(-15))),
            ("mute my mic", Act::Mic(true)),
            ("mute the microphone", Act::Mic(true)),
            ("turn off my mic", Act::Mic(true)),
            ("unmute my mike", Act::Mic(false)),
            ("switch on the mic", Act::Mic(false)),
            ("mute myself", Act::Mic(true)),
            ("lock my PC", Act::Lock),
            ("lock the computer please", Act::Lock),
            ("lock the screen", Act::Lock),
            ("take a screenshot", Act::Snip),
            ("take a screen shot", Act::Snip),
            ("set a timer for 10 minutes", Act::Clock(Clock::Timer)),
            ("start a five minute timer", Act::Clock(Clock::Timer)),
            ("set an alarm for 7 am", Act::Clock(Clock::Alarm)),
            ("wake me up at six thirty", Act::Clock(Clock::Alarm)),
            ("start the stopwatch", Act::Clock(Clock::Stopwatch)),
            ("remind me to call mom at 5", Act::Clock(Clock::Reminder)),
            ("start a focus timer", Act::Focus(Focus::Start(None))),
            ("focus for 25 minutes", Act::Focus(Focus::Start(Some(25)))),
            ("start a forty five minute focus session", Act::Focus(Focus::Start(Some(45)))),
            ("focus for an hour", Act::Focus(Focus::Start(Some(60)))),
            ("stop the focus timer", Act::Focus(Focus::Stop)),
            ("type hello world", Act::Type),
            ("write an email to John", Act::Type),
        ]);
    }

    #[test]
    fn what_came_before() {
        table(&after("Chrome", 20), &[
            ("search YouTube for lofi", se("YouTube", "lofi")),
            ("search for lofi", se("Google", "lofi")),
            ("go to youtube", st("YouTube")),
        ]);
        table(&after("YouTube", 60), &[
            ("search for cats", se("YouTube", "cats")),
            ("now look for dogs", se("YouTube", "dogs")),
            ("play Believer", pl("YouTube", "Believer")),
            ("search the web for cats", se("Google", "cats")),
            ("google cats", se("Google", "cats")),
            ("search", no("YouTube")),
        ]);
        table(&after("Spotify", 60), &[("play Believer", pl("Spotify", "Believer")), ("play Believer on YouTube", pl("YouTube", "Believer"))]);
        table(&after("YouTube", 200), &[("search for cats", se("Google", "cats"))]);
        assert_eq!(parse("search my downloads for the invoice", &after("YouTube", 5)), None);
        assert_eq!(parse("look for dogs", &Ctx::default()), None);
        let front = Ctx { front: "chrome.exe".into(), title: "Cats - YouTube - Google Chrome".into(), ..Ctx::default() };
        table(&front, &[("search for dogs", se("YouTube", "dogs")), ("open Chrome and search for dogs", Act::Search { site: "Google", query: "dogs".into(), via: Some("chrome") })]);
    }

    #[test]
    fn the_answer_to_his_question() {
        let ask = |site, play| Ctx { pending: Some(Pending { site, play, via: None }), ..Ctx::default() };
        table(&ask("YouTube", false), &[
            ("Lofi beats.", se("YouTube", "Lofi beats")),
            ("um, for cats", se("YouTube", "cats")),
            ("search for cats", se("YouTube", "cats")),
            ("who is the president of France", se("YouTube", "who is the president of France")),
            ("actually open Gmail", st("Gmail")),
            ("search Amazon for shoes", se("Amazon", "shoes")),
        ]);
        table(&ask("Spotify", true), &[("Coldplay", pl("Spotify", "Coldplay")), ("play Coldplay", pl("Spotify", "Coldplay"))]);
        for t in ["never mind", "Nothing.", "open Notepad", "", "um"] {
            assert_eq!(parse(t, &ask("YouTube", false)), None, "{t}");
        }
    }

    #[test]
    fn questions_are_the_last_resort() {
        for t in [
            "who is the president of France", "what's the weather", "how tall is Everest", "what's the capital of Japan", "when did India win the world cup", "will it rain tomorrow", "what does ephemeral mean", "how many ounces in a pound", "why is the sky blue", "who wrote Hamlet?",
            "what time is it in London", "define serendipity", "weather in Mumbai", "how do you say thank you in Spanish", "show me the weather", "what day is Christmas",
        ] {
            let a = parse(t, &Ctx::default());
            assert!(a.as_ref().is_some_and(is_fallback), "{t}: {a:?}");
            assert!(!claims(t), "{t}");
        }
    }

    /// Left for the rest of the app, or just talk.
    #[test]
    fn not_these() {
        let bad: Vec<String> = [
            // this PC's own files and apps
            "search my downloads for the invoice", "search downloads for the invoice", "search for the invoice pdf", "find my resume", "find the invoice from Rahul", "look for my keys", "search Teams for Rahul", "search for Rahul in Outlook", "search WhatsApp for Rahul", "play my playlist", "play the first video", "search my computer for photos", "search for a file called budget", "find pictures of my dog", "open Notepad",
            "open Chrome", "open Google Chrome", "open downloads", "open settings", "open my documents folder", "open the calculator", "open Visual Studio Code", "start Teams", "open power point",
            // control.rs's
            "turn the volume down", "volume 40", "mute", "unmute", "louder", "dark mode on", "put on dark mode", "turn on bluetooth", "minimize Chrome", "close Chrome", "close this window", "close YouTube", "switch to Chrome", "go to the desktop", "snap Chrome left", "what's using my RAM",
            "shut down", "restart my PC", "go to sleep", "turn off the screen", "undo", "put it back", "empty the recycle bin", "open display settings", "brightness settings", "focus Chrome", "how long has the PC been on", "turn it up", "mute the sound", "open sound settings",
            // told elsewhere
            "what time is it", "what's the date today", "what day is it", "what's my battery", "when is my next meeting", "never mind", "stop", "cancel",
            // talk
            "I was playing football", "I want to play football", "let's play football", "play with me", "play a game", "play chess", "play dead", "watch out", "watch this", "he was searching for his phone", "she said play it cool", "YouTube is down again", "Google is a big company",
            "I saw it on YouTube", "we should go back to the office", "go back to sleep", "I'm going forward with it", "the next song is great", "lock the door", "he opened the door", "what's going on", "what's up", "who's there", "what's the plan", "how are you", "are you there", "what do you think",
            "that's a good question", "there's a cafe near me", "I'll type it later", "set the table", "the timer went off", "thanks buddy", "it's getting brighter outside now", "my mic is broken", "turn on the lights", "put on your jacket", "let me look at that", "look at this", "show me",
            "open the door", "open it", "check this out", "find out", "see you later", "type of coffee", "how do I get to know him", "see you on Monday", "go on", "and then", "okay", "", "...",
        ]
        .iter()
        .filter_map(|t| parse(t, &Ctx::default()).map(|a| format!("{t:?}: {a:?}")))
        .collect();
        assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn half_heard() {
        for t in ["search youtube for lofi", "open youtube", "play believer", "lock my pc", "close this tab"] {
            assert!(claims(t), "{t}");
        }
        for t in ["what's the weather", "type hello", "opened the door", "turned around"] {
            assert!(!claims(t), "{t}");
        }
    }

    #[test]
    fn addresses_are_safe() {
        let y = site("YouTube");
        assert_eq!(search_url(y, "salt & pepper"), "https://www.youtube.com/results?search_query=salt%20%26%20pepper");
        assert_eq!(search_url(y, "C++ #1 100%"), "https://www.youtube.com/results?search_query=C%2B%2B%20%231%20100%25");
        assert_eq!(encode("café तुम"), "caf%C3%A9%20%E0%A4%A4%E0%A5%81%E0%A4%AE");
        assert_eq!(encode("\" --flag & calc"), "%22%20--flag%20%26%20calc");
        // no search of its own: Google looks through it
        assert_eq!(search_url(site("Zomato"), "pizza"), "https://www.google.com/search?q=pizza%20site%3Azomato.com");
        for x in SITES {
            assert!(x.home.starts_with("https://") && (x.search.is_empty() || x.search.starts_with("https://")), "{}", x.label);
            assert!(x.names.iter().chain(x.also).all(|n| *n == n.to_lowercase() && !n.contains(['-', '\''])), "{}", x.label);
            assert_eq!(SITES.iter().filter(|y| y.label == x.label).count(), 1, "{}", x.label);
            // note_opened(label) has to find it again
            assert!(last(&after(x.label, 1)).is_some_and(|y| y.label == x.label), "{}", x.label);
        }
        assert_eq!(browser_exe("Chrome.exe"), Some("chrome"));
        for e in ["horizon-client.exe", "vmware-view.exe", "mstsc.exe", "wfica32.exe", "notepad.exe", "chromedriver.exe", ""] {
            assert_eq!(browser_exe(e), None, "{e}");
        }
        assert_eq!((amazon("IN"), amazon("GB"), amazon("")), ("in", "co.uk", "com"));
    }

    /// Any text at all, whole or cut off anywhere, without a panic.
    #[test]
    fn odd_text() {
        for t in ["search", "play", "put some", "put some on", "on", "in chrome", "open chrome and", "open youtube and then", "ask google", "go to dot com", "dot", "open dot dot com", "tab", "é", "तुम ही हो चलाओ", "play तुम ही हो", "for me please", "search for for for", "open the", "find on youtube", "type", "by 20 brightness"] {
            for c in [Ctx::default(), after("YouTube", 1), after("", 1), Ctx { pending: Some(Pending { site: "Google", play: true, via: None }), ..Ctx::default() }] {
                let _ = parse(t, &c);
            }
        }
    }
}
