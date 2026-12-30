//! Everything in a window that can be used: each button, box, tab and menu, with its name, what it's
//! for, its key, and whether it's on, open or greyed out. Read in one go (asking control by control
//! takes seconds), so it can be looked at before a step and again after it.
//!
//! What's typed in a box is never read here, only that the box is there. Never a remote desktop.
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::*;

use super::doer;

pub type Rect = (i32, i32, i32, i32);

#[derive(Clone)]
pub struct Item {
    /// "button", "box", "tab"…
    pub kind: &'static str,
    /// its name; when the app gives none, what its tooltip says
    pub name: String,
    /// what else the app says about it
    pub help: String,
    /// "Ctrl+S"
    pub key: String,
    /// the app's own name for it, the same on every PC: "SendButton"
    pub id: String,
    /// the named parts of the window it's in, from the outside in: "Navigation", "Chat list"
    pub area: Vec<String>,
    pub rect: Rect,
    /// a switch, a checkbox, what's chosen: on or off
    pub on: Option<bool>,
    /// a menu or a dropdown: open or not
    pub open: Option<bool>,
    pub greyed: bool,
    pub hidden: bool,
    pub password: bool,
    /// on a page in a browser, not the browser's own
    pub page: bool,
    /// in a row of a list: a chat, a file, a search result
    pub row: bool,
    /// (none only in tests)
    pub el: Option<IUIAutomationElement>,
}
impl Item {
    /// It does something when it's pressed, or can be typed in.
    pub fn usable(&self) -> bool {
        !matches!(self.kind, "text" | "document" | "picture")
    }
    /// One line about it, for matching words with: "button | Send | Send now | in Compose".
    pub fn line(&self) -> String {
        let mut l = format!("{} | {}", self.kind, self.name);
        if !self.help.is_empty() && !self.name.contains(&self.help) {
            l += &format!(" | {}", self.help);
        }
        if let Some(a) = self.area.last() {
            l += &format!(" | in {a}");
        }
        l
    }
}
impl std::fmt::Debug for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}{}{}{}", self.line(), if self.greyed { " (greyed out)" } else { "" }, match self.on { Some(true) => " (on)", Some(false) => " (off)", None => "" }, if self.key.is_empty() { String::new() } else { format!(" [{}]", self.key) })
    }
}

fn kind(ct: i32) -> Option<&'static str> {
    Some(match UIA_CONTROLTYPE_ID(ct) {
        x if x == UIA_ButtonControlTypeId || x == UIA_SplitButtonControlTypeId => "button",
        x if x == UIA_MenuItemControlTypeId => "menu item",
        x if x == UIA_TabItemControlTypeId => "tab",
        x if x == UIA_ListItemControlTypeId => "list item",
        x if x == UIA_TreeItemControlTypeId => "tree item",
        x if x == UIA_DataItemControlTypeId => "item",
        x if x == UIA_EditControlTypeId => "box",
        x if x == UIA_CheckBoxControlTypeId => "checkbox",
        x if x == UIA_RadioButtonControlTypeId => "option",
        x if x == UIA_ComboBoxControlTypeId => "dropdown",
        x if x == UIA_HyperlinkControlTypeId => "link",
        x if x == UIA_SliderControlTypeId => "slider",
        x if x == UIA_SpinnerControlTypeId => "number box",
        x if x == UIA_TextControlTypeId => "text",
        x if x == UIA_DocumentControlTypeId => "document",
        x if x == UIA_ImageControlTypeId => "picture",
        _ => return None,
    })
}

const WANTED: &[UIA_PROPERTY_ID] = &[
    UIA_NamePropertyId,
    UIA_ControlTypePropertyId,
    UIA_HelpTextPropertyId,
    UIA_FullDescriptionPropertyId,
    UIA_AcceleratorKeyPropertyId,
    UIA_AutomationIdPropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
];
/// A page can go on for ever; nobody means the 4,000th thing on it.
const MOST: usize = 4000;

fn text(e: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> String {
    let t = unsafe { e.GetCachedPropertyValue(id) }.ok().and_then(|v| windows::core::BSTR::try_from(&v).ok()).map(|b| b.to_string()).unwrap_or_default();
    // (some apps put a symbol-font picture in the name)
    t.chars().filter(|c| !('\u{e000}'..='\u{f8ff}').contains(c) && !('\u{200b}'..='\u{200f}').contains(c)).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}
fn flag(e: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> bool {
    unsafe { e.GetCachedPropertyValue(id) }.ok().and_then(|v| bool::try_from(&v).ok()).unwrap_or(false)
}
fn number(e: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> Option<i32> {
    unsafe { e.GetCachedPropertyValue(id) }.ok().and_then(|v| i32::try_from(&v).ok())
}

fn walk(e: &IUIAutomationElement, area: &mut Vec<String>, page: bool, row: bool, browser: bool, deep: usize, out: &mut Vec<Item>) {
    if deep > 60 || out.len() >= MOST {
        return;
    }
    let Ok(kids) = (unsafe { e.GetCachedChildren() }) else { return };
    for i in 0..unsafe { kids.Length() }.unwrap_or(0) {
        let Ok(c) = (unsafe { kids.GetElement(i) }) else { continue };
        let ct = number(&c, UIA_ControlTypePropertyId).unwrap_or(0);
        let mut name = text(&c, UIA_NamePropertyId);
        // a part that can be pressed though it's no button by name ("custom", "group", a picture)
        let presses = flag(&c, UIA_IsInvokePatternAvailablePropertyId) || flag(&c, UIA_IsTogglePatternAvailablePropertyId);
        let k = match kind(ct) {
            Some("picture" | "text") if presses => Some("button"),
            Some(k) => Some(k),
            None if presses && ct != UIA_WindowControlTypeId.0 => Some("button"),
            None => None,
        };
        let mut named_part = false;
        if let Some(k) = k {
            let mut help = [UIA_HelpTextPropertyId, UIA_FullDescriptionPropertyId].iter().map(|p| text(&c, *p)).find(|t| !t.is_empty()).unwrap_or_default();
            if name.is_empty() {
                name = std::mem::take(&mut help);
            }
            let r = unsafe { c.CachedBoundingRectangle() }.map(|r| (r.left, r.top, r.right, r.bottom)).unwrap_or_default();
            let on = if flag(&c, UIA_IsTogglePatternAvailablePropertyId) {
                number(&c, UIA_ToggleToggleStatePropertyId).map(|s| s == ToggleState_On.0)
            } else if flag(&c, UIA_IsSelectionItemPatternAvailablePropertyId) {
                Some(flag(&c, UIA_SelectionItemIsSelectedPropertyId))
            } else {
                None
            };
            // (a leaf has the pattern too, and nothing to open)
            let open = number(&c, UIA_ExpandCollapseExpandCollapseStatePropertyId).filter(|s| flag(&c, UIA_IsExpandCollapsePatternAvailablePropertyId) && *s != ExpandCollapseState_LeafNode.0).map(|s| s != ExpandCollapseState_Collapsed.0);
            out.push(Item {
                kind: k,
                name: name.chars().take(160).collect(),
                help: help.chars().take(160).collect(),
                key: text(&c, UIA_AcceleratorKeyPropertyId),
                id: text(&c, UIA_AutomationIdPropertyId),
                area: area.clone(),
                rect: r,
                on,
                open,
                greyed: !flag(&c, UIA_IsEnabledPropertyId),
                hidden: flag(&c, UIA_IsOffscreenPropertyId) || r.2 <= r.0 || r.3 <= r.1,
                password: flag(&c, UIA_IsPasswordPropertyId),
                page,
                row,
                el: Some(c.clone()),
            });
        } else if !name.is_empty() && name.chars().count() < 60 && area.last() != Some(&name) {
            area.push(name);
            named_part = true;
        }
        let me = out.len();
        walk(&c, area, page || browser && ct == UIA_DocumentControlTypeId.0, row || [UIA_ListItemControlTypeId.0, UIA_TreeItemControlTypeId.0, UIA_DataItemControlTypeId.0].contains(&ct), browser, deep + 1, out);
        if named_part {
            area.pop();
        }
        // no name of its own: what's written in it. A wrapper round other buttons isn't one.
        if k.is_some() && me > 0 && out[me - 1].name.is_empty() && out[me - 1].usable() {
            let inside: Vec<&str> = out[me..].iter().filter(|i| !i.usable() && !i.name.is_empty()).map(|i| i.name.as_str()).take(6).collect();
            let wraps = out[me..].iter().any(Item::usable);
            let real = kind(ct).is_some_and(|k| !matches!(k, "text" | "picture"));
            if wraps && !real || inside.is_empty() && !real {
                out.remove(me - 1);
            } else if !wraps {
                out[me - 1].name = inside.join(" ").chars().take(160).collect();
            }
        }
    }
}

/// What's in view. (`all`: what's scrolled out of it too, marked `hidden`; slower.)
pub fn read(hwnd: isize, all: bool) -> Result<Vec<Item>, String> {
    if doer::is_remote_win(hwnd) {
        return Err("that's a remote desktop, and I don't touch those".into());
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|_| "UI Automation isn't available")?;
        let cr = a.CreateCacheRequest().map_err(|e| e.to_string())?;
        for p in WANTED {
            let _ = cr.AddProperty(*p);
        }
        if !all {
            // left out by the app itself, so it isn't sent across at all
            let shown = a.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &windows::Win32::System::Variant::VARIANT::from(false)).and_then(|c| a.CreateAndCondition(&a.ControlViewCondition()?, &c));
            if let Ok(c) = shown {
                let _ = cr.SetTreeFilter(&c);
            }
        }
        cr.SetTreeScope(TreeScope_Subtree).map_err(|e| e.to_string())?;
        let w = a.ElementFromHandleBuildCache(HWND(hwnd as *mut _), &cr).map_err(|_| "that window has closed")?;
        let mut out = Vec::new();
        walk(&w, &mut Vec::new(), false, false, super::screen::is_browser(hwnd), 0, &mut out);
        Ok(out)
    }
}

// ------------------------------------------------------------------ the window and the menus it has open

/// The window and what's open over it: a menu, a dropdown, a question of its own.
fn over(hwnd: isize) -> Vec<isize> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::UI::WindowsAndMessaging::*;
    struct Look {
        me: isize,
        pid: u32,
        at: RECT,
        found: Vec<isize>,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let k = &mut *(l.0 as *mut Look);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if h.0 as isize == k.me || !IsWindowVisible(h).as_bool() || pid != k.pid {
            return BOOL(1);
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(h, &mut class) as usize;
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| o.0 as isize == k.me);
        let menu = String::from_utf16_lossy(&class[..n]) == "#32768";
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let meets = r.left < k.at.right && r.right > k.at.left && r.top < k.at.bottom && r.bottom > k.at.top && r.right - r.left > 20 && r.bottom - r.top > 20;
        if (owned || menu) && meets {
            k.found.push(h.0 as isize);
        }
        BOOL(1)
    }
    let h = HWND(hwnd as *mut _);
    let mut k = Look { me: hwnd, pid: 0, at: RECT::default(), found: Vec::new() };
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut k.pid));
        let _ = GetWindowRect(h, &mut k.at);
        let _ = EnumWindows(Some(cb), LPARAM(&mut k as *mut _ as isize));
    }
    k.found
}
/// Everything in view in the window, its open menus first: they're what you'd mean.
pub fn view(hwnd: isize) -> Result<Vec<Item>, String> {
    let mut main = read(hwnd, false)?;
    // (an app made of web pages, Teams say, only says what's in it a moment after it's first asked)
    for _ in 0..3 {
        if main.iter().filter(|i| i.usable()).count() > 4 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(350));
        main = read(hwnd, false)?;
    }
    let mut v: Vec<Item> = over(hwnd).into_iter().filter_map(|h| read(h, false).ok()).flatten().collect();
    v.extend(main);
    v.retain(|i| !i.hidden);
    Ok(v)
}

// ------------------------------------------------------------------ pressing, and seeing what it did

/// What a press changed, as far as can be seen.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Nothing,
    /// another window is in front, or this one is called something else now
    Moved,
    /// things that weren't there before (how many), and things that went or look different
    Shows(usize, usize),
}
fn mark(i: &Item) -> String {
    format!("{}|{}|{:?}|{:?}|{}", i.kind, i.name, i.on, i.open, i.greyed)
}
pub fn compare(before: &[String], after: &[String]) -> Change {
    let (b, a): (std::collections::HashSet<_>, std::collections::HashSet<_>) = (before.iter().collect(), after.iter().collect());
    match (a.difference(&b).count(), b.difference(&a).count()) {
        (0, 0) => Change::Nothing,
        (n, g) => Change::Shows(n, g),
    }
}
fn title(h: isize) -> String {
    let mut b = [0u16; 300];
    let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(HWND(h as *mut _), &mut b) } as usize;
    String::from_utf16_lossy(&b[..n])
}

/// How a window looked before a press.
struct Before {
    hwnd: isize,
    front: isize,
    title: String,
    marks: Vec<String>,
}
/// What's in view now, asked once.
fn glance(hwnd: isize) -> Result<Vec<Item>, String> {
    let main = read(hwnd, false)?;
    let mut v: Vec<Item> = over(hwnd).into_iter().filter_map(|h| read(h, false).ok()).flatten().collect();
    v.extend(main);
    v.retain(|i| !i.hidden);
    Ok(v)
}
impl Before {
    fn new(hwnd: isize, v: &[Item]) -> Before {
        Before { hwnd, front: crate::win::foreground_hwnd(), title: title(hwnd), marks: v.iter().map(mark).collect() }
    }
    /// Look again until something has changed (up to 2.5 s): what did, and what's in view then.
    fn since(&self) -> (Change, Vec<Item>) {
        let t = std::time::Instant::now();
        loop {
            let front = crate::win::foreground_hwnd();
            // (it comes to the front to be pressed: that's not what the press did)
            let elsewhere = front != self.hwnd && front != self.front && front != 0 && !over(self.hwnd).contains(&front);
            if elsewhere || title(self.hwnd) != self.title {
                return (Change::Moved, Vec::new());
            }
            let Ok(now) = glance(self.hwnd) else { return (Change::Moved, Vec::new()) }; // it closed
            let c = compare(&self.marks, &now.iter().map(mark).collect::<Vec<_>>());
            if c != Change::Nothing || t.elapsed() > std::time::Duration::from_millis(2500) {
                return (c, now);
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
}

/// Press something in this window (`f` says how it went: "Clicked…"), and see what it did. None: it
/// wasn't pressed, or the window doesn't say what's in it, so nothing can be told. It's pressed once
/// and never again: nothing to be seen doesn't mean nothing happened, and a message must not go twice.
pub fn watch(hwnd: isize, f: impl FnOnce() -> String) -> (String, Option<Change>) {
    let before = glance(hwnd).ok().filter(|v| !v.is_empty()).map(|v| Before::new(hwnd, &v));
    let r = f();
    let c = before.filter(|_| r.starts_with("Clicked")).map(|b| b.since().0);
    (r, c)
}

/// Press it, and see what it did.
pub fn press(hwnd: isize, exe: &str, before: &[Item], i: &Item) -> Result<Change, String> {
    if i.greyed {
        return Err(format!("“{}” is greyed out just now.", i.name));
    }
    let was = Before::new(hwnd, before);
    if !i.el.as_ref().is_some_and(|e| doer::ui::press_el(hwnd, i.kind, &i.name, e)) {
        return Err(format!("I found “{}”, but it can't be pressed.", i.name));
    }
    let (seen, now) = was.since();
    if matches!(seen, Change::Shows(..)) {
        maps::learn(exe, before, i, &now);
    }
    Ok(seen)
}

/// This sure, and it's pressed; less, and he asks "Click Checkout?" first. (ml/match/README.md)
const SURE: f32 = 0.85;
const NEARLY: f32 = 0.4;

/// The only one whose name sounds just like these words.
fn heard(v: &[Item], words: &str) -> Option<usize> {
    let s = super::voice::sound(&super::point::telling(words).join(" "));
    if s.len() < 3 {
        return None;
    }
    let l: Vec<usize> = (0..v.len()).filter(|i| v[*i].usable() && !v[*i].password && v[*i].name.len() < 40 && super::voice::sound(&v[*i].name) == s).collect();
    (!l.is_empty() && l.iter().all(|i| v[*i].name.eq_ignore_ascii_case(&v[l[0]].name))).then(|| l[0])
}
/// The one that's for this, whatever it's called (matcher.rs), and whether that's sure.
fn meant(v: &[Item], words: &str) -> Option<(usize, bool)> {
    let usable: Vec<usize> = (0..v.len()).filter(|i| v[*i].usable() && !v[*i].password && !v[*i].name.is_empty()).take(300).collect();
    super::matcher::pick(words, &usable.iter().map(|i| v[*i].line()).collect::<Vec<_>>()).filter(|p| p.1 >= NEARLY).map(|(k, p)| (usable[k], p >= SURE))
}
/// "Where do I pay?": where that one is, and its name. Nothing is pressed.
pub fn whereabouts(hwnd: isize, words: &str) -> Option<(Rect, String)> {
    let _px = super::control::RealPixels::new();
    let v = view(hwnd).ok()?;
    meant(&v, words).map(|(i, _)| (v[i].rect, v[i].name.clone()))
}

/// The name of the one in view that has these words in it. Nothing is opened to look for it.
pub fn in_view(hwnd: isize, words: &str) -> Option<String> {
    let v = view(hwnd).ok()?;
    let usable: Vec<&Item> = v.iter().filter(|i| i.usable() && !i.password).collect();
    super::point::best(&usable.iter().map(|i| (i.kind, i.name.as_str())).collect::<Vec<_>>(), &super::point::telling(words)).map(|k| usable[k].name.clone())
}

/// The one these words mean: in view, or behind a menu he has seen open before (then it's opened first).
/// true: that's surely the one.
pub fn find(hwnd: isize, exe: &str, words: &str) -> Option<(Vec<Item>, usize, bool)> {
    // by the words in its name
    let called = |v: &[Item]| {
        let usable: Vec<(usize, (&str, &str))> = v.iter().enumerate().filter(|(_, i)| i.usable() && !i.password).map(|(n, i)| (n, (i.kind, i.name.as_str()))).collect();
        super::point::best(&usable.iter().map(|u| u.1).collect::<Vec<_>>(), &super::point::telling(words)).map(|k| usable[k].0)
    };
    let v = view(hwnd).ok()?;
    maps::see(exe, &v);
    if let Some(i) = called(&v) {
        return Some((v, i, true));
    }
    // by what it does; else by how its name sounds ("sand" is Send), which he always asks about
    match (meant(&v, words), heard(&v, words)) {
        (Some((i, true)), _) => return Some((v, i, true)),
        (_, Some(i)) | (Some((i, _)), _) => return Some((v, i, false)),
        _ => {}
    }
    // not in view: is it behind one of the menus?
    let mut v = v;
    for door in maps::way(exe, words) {
        let i = v.iter().position(|i| maps::key(i) == door && !i.greyed)?;
        if doer::risky_words(&v[i].name) || !matches!(press(hwnd, exe, &v, &v[i]), Ok(Change::Shows(..))) {
            return None;
        }
        v = view(hwnd).ok()?;
    }
    called(&v).map(|i| (v, i, true))
}

// ------------------------------------------------------------------ what's behind what

/// What he has seen of each app: its buttons, and which one brings up which. It grows as he's used,
/// on this PC only (agent\maps), and it's only an app's own buttons: never a page in a browser,
/// a list's rows (people, files, chats) or anything typed.
pub mod maps {
    use super::Item;
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use crate::sync::Mutex;

    #[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
    pub struct Known {
        pub kind: String,
        pub name: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub help: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub shortcut: String,
        /// what has to be pressed for it to show
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub via: Option<String>,
    }
    pub type Map = BTreeMap<String, Known>;
    static MAPS: Mutex<BTreeMap<String, Map>> = Mutex::new(BTreeMap::new());
    const MOST: usize = 3000;

    fn file(exe: &str) -> Option<PathBuf> {
        let ok = !exe.is_empty() && exe.chars().all(|c| c.is_alphanumeric() || "-_. ".contains(c));
        ok.then(|| super::super::agent::agent_dir().join("maps").join(format!("{exe}.json")))
    }
    fn with<T>(exe: &str, f: impl FnOnce(&mut Map) -> T) -> T {
        let mut all = MAPS.lock().unwrap();
        f(all.entry(exe.to_string()).or_insert_with(|| file(exe).and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()))
    }
    fn save(exe: &str) {
        let Some(p) = file(exe).filter(|_| !cfg!(test)) else { return };
        let t = with(exe, |m| serde_json::to_vec(m).unwrap_or_default());
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, t);
    }
    /// The same button the next time: the app's own name for it, else what it says.
    pub fn key(i: &Item) -> String {
        // (some apps make up a new id every time)
        let made_up = i.id.is_empty() || i.id.chars().filter(char::is_ascii_digit).count() > 2;
        format!("{}|{}", i.kind, if made_up { i.name.to_lowercase() } else { format!("#{}", i.id) })
    }
    pub fn keeps(i: &Item) -> bool {
        let own = matches!(i.kind, "button" | "menu item" | "tab" | "checkbox" | "option" | "dropdown");
        let told = !i.id.is_empty() || i.kind == "menu item" || !i.key.is_empty() || i.open.is_some();
        own && told && !i.page && !i.row && !i.password && !i.name.is_empty() && i.name.split(' ').count() <= 6 && !i.name.contains('@') && i.name.chars().filter(char::is_ascii_digit).count() <= 2
    }
    fn known(i: &Item) -> Known {
        Known { kind: i.kind.into(), name: i.name.clone(), help: i.help.clone(), shortcut: i.key.clone(), via: None }
    }
    pub fn see(exe: &str, v: &[Item]) {
        let new = with(exe, |m| {
            let n = m.len();
            for i in v.iter().filter(|i| keeps(i)) {
                if m.len() < MOST {
                    m.entry(key(i)).or_insert_with(|| known(i));
                }
            }
            m.len() > n
        });
        if new {
            save(exe);
        }
    }
    /// `door` was pressed: what shows now and didn't before is behind it.
    pub fn learn(exe: &str, before: &[Item], door: &Item, after: &[Item]) {
        // (a button that isn't a menu brings up something else each time)
        if !keeps(door) || door.open.is_none() && !matches!(door.kind, "tab" | "menu item") && !after.iter().any(|i| i.kind == "menu item") {
            return see(exe, after);
        }
        let (was, d) = (before.iter().map(key).collect::<std::collections::HashSet<_>>(), key(door));
        with(exe, |m| {
            m.entry(d.clone()).or_insert_with(|| known(door));
            for i in after.iter().filter(|i| keeps(i) && !was.contains(&key(i)) && key(i) != d) {
                if m.len() < MOST {
                    m.entry(key(i)).or_insert_with(|| known(i)).via = Some(d.clone());
                }
            }
        });
        save(exe);
    }
    /// What to press, first to last, to bring up what these words mean.
    pub fn way(exe: &str, words: &str) -> Vec<String> {
        with(exe, |m| {
            let l: Vec<(&String, &Known)> = m.iter().filter(|k| k.1.via.is_some()).collect();
            let Some(i) = super::super::point::best(&l.iter().map(|k| (k.1.kind.as_str(), k.1.name.as_str())).collect::<Vec<_>>(), &super::super::point::telling(words)) else { return vec![] };
            let (mut way, mut at) = (Vec::new(), l[i].1.via.clone());
            while let Some(k) = at {
                // (two that open each other)
                if way.contains(&k) || way.len() > 5 {
                    return vec![];
                }
                at = m.get(&k).and_then(|x| x.via.clone());
                way.push(k);
            }
            way.reverse();
            way
        })
    }
    #[cfg(test)]
    pub fn forget(exe: &str) {
        MAPS.lock().unwrap().insert(exe.into(), Map::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn it(kind: &'static str, name: &str, id: &str, open: Option<bool>) -> Item {
        Item { kind, name: name.into(), help: String::new(), key: String::new(), id: id.into(), area: vec![], rect: (0, 0, 9, 9), on: None, open, greyed: false, hidden: false, page: false, row: false, password: false, el: None }
    }

    #[test]
    fn remembers_whats_behind_a_menu() {
        maps::forget("x-app");
        let (file, export, pdf) = (it("menu item", "File", "", Some(false)), it("menu item", "Export", "", Some(false)), it("menu item", "As PDF", "", None));
        let bar = vec![file.clone(), it("button", "Bold", "BoldButton", None)];
        maps::see("x-app", &bar);
        assert!(maps::way("x-app", "export").is_empty());
        let one = [bar.clone(), vec![export.clone()]].concat();
        maps::learn("x-app", &bar, &file, &one);
        maps::learn("x-app", &one, &export, &[one.clone(), vec![pdf]].concat());
        assert_eq!(maps::way("x-app", "pdf"), ["menu item|file", "menu item|export"]);
        assert_eq!(maps::way("x-app", "export"), ["menu item|file"]);
        assert!(maps::way("x-app", "bold").is_empty(), "it's in view");
    }

    #[test]
    fn only_an_apps_own_buttons_are_kept() {
        assert!(maps::keeps(&it("button", "Send", "SendButton", None)));
        let mut page = it("button", "Send", "SendButton", None);
        page.page = true;
        for i in [page, it("list item", "Anna Berg", "row1", None), it("button", "Anna Berg", "", None), it("button", "anna@example.com", "x", None), it("tab", "call 555 1234", "x", None)] {
            assert!(!maps::keeps(&i), "{i:?}");
        }
    }

    #[test]
    fn a_name_heard_wrong() {
        let v = [it("button", "Send", "", None), it("button", "Share", "", None), it("button", "Reply", "", None), it("link", "Reply", "", None)];
        assert_eq!(heard(&v, "sand"), Some(0));
        assert_eq!(heard(&v, "the sand button"), Some(0));
        assert_eq!(heard(&v, "replay"), Some(2), "there twice, but it says the same");
        assert_eq!(heard(&v, "stand"), None);
        // two different ones sound like that
        let v = [it("button", "Send", "", None), it("tab", "Sent", "", None)];
        assert_eq!(heard(&v, "sand"), None);
    }
    #[test]
    fn sees_what_a_press_did() {
        let s = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(compare(&s(&["a", "b"]), &s(&["b", "a"])), Change::Nothing);
        assert_eq!(compare(&s(&["a", "mute off"]), &s(&["a", "mute on"])), Change::Shows(1, 1));
        assert_eq!(compare(&s(&["a"]), &s(&["a", "b", "c"])), Change::Shows(2, 0));
    }

    /// How much of the apps that are open he can read. Only reads, presses nothing, and prints counts:
    /// the names aren't shown, they can be people and chats. cargo test --lib board_count -- --ignored --nocapture
    #[test]
    #[ignore]
    fn board_count() {
        let mut min = Vec::new();
        for w in super::super::control::app_windows() {
            if w.remote {
                continue;
            }
            if w.minimized {
                min.push(w.app);
                continue;
            }
            // (an app made of web pages only says what's in it once it has been asked)
            let first = read(w.hwnd, false).map(|v| v.len()).unwrap_or(0);
            std::thread::sleep(std::time::Duration::from_millis(900));
            let t = std::time::Instant::now();
            let quick = read(w.hwnd, false);
            let fast = t.elapsed().as_millis();
            println!("{}: in view {fast} ms, {} usable", w.app, quick.map(|v| v.iter().filter(|i| i.usable() && !i.hidden).count()).unwrap_or(0));
            let t = std::time::Instant::now();
            let v = match read(w.hwnd, true) {
                Ok(v) => v,
                Err(e) => {
                    println!("{}: {e}", w.app);
                    continue;
                }
            };
            let ms = t.elapsed().as_millis();
            let see: Vec<&Item> = v.iter().filter(|i| i.usable() && !i.hidden).collect();
            let nameless: Vec<&&Item> = see.iter().filter(|i| i.name.is_empty()).collect();
            println!("{} | {ms} ms | {first} then {} things | usable in view {} | named {} | nameless {} | with a key {} | greyed {} | out of view {}", w.app, v.len(), see.len(), see.len() - nameless.len(), nameless.len(), see.iter().filter(|i| !i.key.is_empty()).count(), see.iter().filter(|i| i.greyed).count(), v.iter().filter(|i| i.usable() && i.hidden).count());
            let mut kinds = std::collections::BTreeMap::new();
            for i in &nameless {
                *kinds.entry(format!("{} id={}", i.kind, if i.id.is_empty() { "-" } else { &i.id })).or_insert(0) += 1;
            }
            for (k, n) in kinds.iter().take(12) {
                println!("      nameless: {k} ×{n}");
            }
        }
        println!("minimized, so not read: {min:?}");
    }
}
