//! What's asked first, when the button's own words don't say it: "OK" under "Delete this report?",
//! and Enter in a chat box, which sends. What's on the screen is read by doer.rs's `ui`; the
//! deciding is here, without any model.

use super::doer::{self, ui};

/// What has the keyboard.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spot {
    /// "box", "button", "document"…; "" when the app doesn't say
    pub kind: &'static str,
    pub name: String,
    /// it takes text
    pub takes: bool,
    /// drawn by a browser engine: a web page, or an app made of one (Slack, Teams, Discord…)
    pub web: bool,
    /// …and on the page itself, not the browser's own address bar
    pub page: bool,
    /// what the page says it is: "textbox", "searchbox"
    pub role: String,
}

#[derive(Debug, PartialEq)]
pub enum Why {
    /// the button that has the keyboard, by its own name
    Button(String),
    /// what the dialog says, and the button (when there is one)
    Dialog(String, String),
    /// Ctrl+Enter
    Sends,
    /// Enter in a box that may be a chat's
    MaySend(String),
    /// Enter on something the app doesn't name
    Unknown,
}
impl Why {
    /// "Press Enter in “Slack”? It may send what's there."
    pub fn question(&self, key: &str, title: &str) -> String {
        let at = if title.is_empty() { String::new() } else { format!(" in “{}”", doer::clip(title, 60)) };
        match self {
            Why::Button(b) => format!("Press “{b}”{at}?"),
            Why::Dialog(d, b) => format!("Press {}{at}?{}", if b.is_empty() { key.to_string() } else { format!("“{b}”") }, says(d)),
            Why::Sends => format!("Press {key}{at}? It usually sends what's there."),
            Why::MaySend(_) => format!("Press {key}{at}? It may send what's there."),
            Why::Unknown => format!("Press {key}{at}? I can't see what it would do there."),
        }
    }
}
/// The end of a question: what the dialog says.
pub fn says(d: &str) -> String {
    format!(" It says: “{}”", doer::clip(&d.split_whitespace().collect::<Vec<_>>().join(" "), 160))
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().replace(['’', '‘', '\''], "").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// A dialog's text is about something that can't be taken back, costs, sends or lets something in.
pub fn risky_text(t: &str) -> bool {
    const WORDS: &[&str] = &[
        "delete", "deleted", "deletes", "deleting", "deletion", "remove", "removed", "removes", "removing", "uninstall", "uninstalled", "erase", "erased", "erases", "permanently", "discard", "discarded", "lost", "lose", "overwrite", "overwritten", "undone", "irreversible", "reset", "unsaved", //
        "send", "sends", "sent", "submit", "submitted", "publish", "published", "pay", "payment", "purchase", "buy", "charged", "subscribe", "transfer", "allow", "restart", "terminate", //
        "löschen", "gelöscht", "entfernen", "entfernt", "endgültig", "verwerfen", "überschreiben", "ersetzen", "senden", "absenden", "kaufen", "bezahlen", "zulassen", "deinstallieren", //
        "supprimer", "supprimé", "supprimés", "définitivement", "effacer", "remplacer", "envoyer", "acheter", "payer", "autoriser", "désinstaller", //
        "eliminar", "eliminará", "borrar", "permanentemente", "descartar", "reemplazar", "enviar", "comprar", "pagar", "permitir", "desinstalar", "excluir", "apagar", "substituir", //
        "eliminare", "elimina", "definitivamente", "sostituire", "inviare", "acquistare", "pagare", "consentire", "disinstallare", //
        "verwijderen", "definitief", "vervangen", "verzenden", "kopen", "betalen", "toestaan", "radera", "ersätta", "skicka", "usunąć", "usunięte", "zastąpić", "wysłać", "zapłacić", //
        "удалить", "удалён", "удалены", "навсегда", "заменить", "отправить", "оплатить", "купить", "разрешить",
    ];
    // (in these, words aren't parted by spaces, or have signs that aren't letters)
    const INSIDE: &[&str] = &[
        "删除", "刪除", "永久", "覆盖", "覆蓋", "替换", "取代", "发送", "發送", "支付", "付款", "购买", "購買", "允许", "允許", "削除", "上書き", "置き換え", "送信", "購入", "支払", "許可", //
        "삭제", "영구", "덮어", "바꾸시겠", "보내", "결제", "구매", "허용", "हटा", "मिटा", "भेज", "भुगतान", "खरीद",
    ];
    const PHRASES: &[&str] = &["already exists", "replace it", "replace the", "replace this", "recycle bin", "shut down", "sign out", "log out", "log off", "end task", "cant undo", "cannot undo", "make changes to your device"];
    let w = words(t);
    let joined = format!(" {} ", w.join(" "));
    w.iter().any(|x| WORDS.contains(&x.as_str())) || INSIDE.iter().any(|x| t.contains(x)) || PHRASES.iter().any(|p| joined.contains(&format!(" {p} ")))
}

/// The button that leaves things as they are. Anything else in a risky dialog is asked about: a
/// button he doesn't know, in any language, is one question too many at worst.
pub fn backs_out(label: &str) -> bool {
    const OUT: &[&str] = &[
        "cancel", "no", "no thanks", "not now", "back", "go back", "close", "dismiss", "keep", "keep it", "keep both", "keep both files", "keep editing", "skip", "help", "learn more", "more info", "details", "show details", "more details", "minimize", "maximize", "restore down", "later", "remind me later", "dont allow", "deny", "block", //
        "save", "save all", "save as", "save changes", "save draft", //
        "abbrechen", "nein", "zurück", "schließen", "speichern", "annuler", "non", "retour", "fermer", "enregistrer", "cancelar", "não", "volver", "voltar", "cerrar", "fechar", "guardar", "salvar", //
        "annulla", "indietro", "chiudi", "salva", "annuleren", "nee", "terug", "sluiten", "opslaan", "avbryt", "nej", "stäng", "spara", "anuluj", "nie", "wstecz", "zamknij", "zapisz", "отмена", "нет", "назад", "закрыть", "сохранить", //
        "取消", "否", "不", "返回", "关闭", "關閉", "保存", "儲存", "キャンセル", "いいえ", "戻る", "閉じる", "취소", "아니요", "아니오", "뒤로", "닫기", "저장", "रद्द करें", "नहीं", "वापस",
    ];
    // ("いいえ(N)", "&No")
    let l = label.split(['(', '\t']).next().unwrap_or(label).replace(['&', '’', '‘', '\''], "").to_lowercase();
    // (Hindi's vowel signs aren't letters to is_alphanumeric)
    let l = l.trim_matches(|c: char| !c.is_alphanumeric() && !('\u{900}'..='\u{97f}').contains(&c));
    OUT.contains(&l)
}

/// Pressing this button says yes to a dialog about something risky: what the dialog says.
pub fn agrees(label: &str, said: Option<String>) -> Option<String> {
    said.filter(|d| !backs_out(label) && risky_text(d))
}

/// Enter in this box may send what's in it. Which boxes are chats can't be told for sure in every
/// app and language, so on a page it's every box that isn't surely something else.
fn may_send(s: &Spot, chat: bool, code_editor: bool) -> bool {
    if !s.takes {
        return chat && s.name.is_empty();
    }
    let n = s.name.to_lowercase();
    let w = words(&n);
    let has = |l: &[&str]| l.iter().any(|x| if x.contains(' ') { n.contains(x) } else { w.iter().any(|y| y == x) });
    let chatty = has(ui::CHAT);
    if s.web && !s.page && !chat {
        return false; // the address bar
    }
    if code_editor {
        return chatty && !w.iter().any(|x| x == "editor");
    }
    if !chatty && (s.role == "searchbox" || s.role == "combobox" || has(ui::SEARCH)) {
        return false;
    }
    // (in Notepad and Word it's a new line)
    s.page || chat || (chatty && s.kind != "document")
}

/// "Enter", "ctrl + return", "alt+y": its keys, each by one name.
fn parts(spec: &str) -> Vec<String> {
    let one = |p: &str| match p.trim() {
        "return" => "enter",
        "control" => "ctrl",
        "windows" => "win",
        p => p,
    }
    .to_string();
    spec.to_lowercase().split('+').map(one).collect()
}

/// This key, with the keyboard on that: does it need a yes first?
fn judge(spec: &str, spot: Option<&Spot>, said: impl FnOnce() -> Option<String>, chat: bool, code_editor: bool) -> Option<Why> {
    let p = parts(spec);
    let has = |k: &str| p.iter().any(|x| x == k);
    let (enter, space) = (has("enter"), has("space"));
    // Y, or Alt+Y, is Yes in a message box
    let letter = !enter && !space && !has("ctrl") && p.last().is_some_and(|k| k.chars().count() == 1);
    let takes = spot.is_some_and(|s| s.takes);
    let named = spot.filter(|s| !s.takes && !s.name.is_empty());
    if let Some(b) = named.filter(|b| (enter || space) && doer::risky_words(&b.name)) {
        return Some(Why::Button(b.name.clone()));
    }
    // Space on a checkbox only ticks it; Enter there, or in a box, is the dialog's own button
    let on = named.filter(|b| !letter && ["button", "link", "list item"].contains(&b.kind));
    if enter || (space && on.is_some()) || (letter && (has("alt") || !takes)) {
        let label = on.map(|b| b.name.clone()).unwrap_or_default();
        if let Some(d) = agrees(&label, said()) {
            return Some(Why::Dialog(d, label));
        }
    }
    if !enter {
        return None;
    }
    if has("ctrl") {
        return Some(Why::Sends);
    }
    if has("shift") || has("alt") {
        return None; // a new line
    }
    match spot {
        Some(s) if may_send(s, chat, code_editor) => Some(Why::MaySend(s.name.clone())),
        Some(s) if s.takes || !s.name.is_empty() || !s.kind.is_empty() => None,
        _ => Some(Why::Unknown),
    }
}

/// Before a key goes to this window, the one in front.
pub fn key(spec: &str, hwnd: isize) -> Option<Why> {
    // (most keys can't do any of this: no look at the screen for those)
    let p = parts(spec);
    if !p.iter().any(|k| k == "enter" || k == "space" || k.chars().count() == 1) || p.iter().any(|k| k == "win") {
        return None;
    }
    judge(spec, ui::spot_now().as_ref(), ui::focused_dialog, super::people::chat_app(hwnd), super::screen::code_editor(hwnd))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(kind: &'static str, name: &str) -> Spot {
        Spot { kind, name: name.into(), takes: matches!(kind, "box" | "document"), ..Default::default() }
    }
    fn page(name: &str, role: &str) -> Spot {
        Spot { web: true, page: true, role: role.into(), ..on("box", name) }
    }
    fn press(k: &str, s: &Spot, said: &str) -> Option<Why> {
        judge(k, Some(s), || (!said.is_empty()).then(|| said.to_string()), false, false)
    }

    #[test]
    fn ok_is_as_risky_as_what_it_says_yes_to() {
        let yes = |l: &str, d: &str| agrees(l, Some(d.into())).is_some();
        for (l, d) in [
            ("OK", "Delete report?"),
            ("Yes", "report.docx already exists.\nDo you want to replace it?"),
            ("Continue", "Your changes will be lost."),
            ("&Yes", "Are you sure you want to move this file to the Recycle Bin?"),
            ("Ja", "Möchten Sie diese Datei endgültig löschen?"),
            ("はい(Y)", "このファイルを削除しますか?"),
            ("Do it", "This can't be undone"),
            ("Cancel subscription", "Your plan will be lost"),
        ] {
            assert!(yes(l, d), "{l}: {d}");
        }
        for (l, d) in [
            ("Cancel", "Delete report?"),
            ("No", "Delete report?"),
            ("いいえ(N)", "このファイルを削除しますか?"),
            ("Abbrechen", "Datei löschen?"),
            ("रद्द करें", "फ़ाइल हटाएं?"),
            ("Save", "Unsaved changes will be lost"),
            ("OK", "The file was saved."),
            ("Yes", "Open the folder now?"),
        ] {
            assert!(!yes(l, d), "{l}: {d}");
        }
        assert!(agrees("OK", None).is_none());
    }

    #[test]
    fn enter_in_a_chat_asks() {
        for n in ["Message #general", "Type a message", "", "Nachricht an Ana", "City"] {
            assert_eq!(press("enter", &page(n, "textbox"), ""), Some(Why::MaySend(n.into())), "{n}");
        }
        assert_eq!(press("Return", &on("box", "Write a reply"), ""), Some(Why::MaySend("Write a reply".into())));
        for s in [
            page("Search", "textbox"),
            page("Suche", ""),
            page("Cats", "searchbox"),
            Spot { web: true, ..on("box", "Address and search bar") },
            on("document", "Text editor"),
            on("document", "Message"),
            on("box", "File name:"),
            on("box", "Task name"),
            on("list item", "notes.txt"),
        ] {
            assert_eq!(press("enter", &s, ""), None, "{s:?}");
        }
        for k in ["shift+enter", "a", "space", "tab", "ctrl+a", "esc"] {
            assert_eq!(press(k, &page("Message", ""), ""), None, "{k}");
        }
        // a chat app that doesn't say what has the keyboard, and an app nobody knows that doesn't
        assert_eq!(judge("enter", Some(&Spot::default()), || None, true, false), Some(Why::MaySend(String::new())));
        assert_eq!(judge("enter", None, || None, false, false), Some(Why::Unknown));
        // VS Code: a file, and the chat in it
        assert_eq!(judge("enter", Some(&page("chat.ts, Editor Group 1", "")), || None, false, true), None);
        assert!(judge("enter", Some(&page("Message input", "")), || None, false, true).is_some());
    }

    #[test]
    fn ctrl_enter_however_it_is_written() {
        for k in ["ctrl+enter", "control+return", "enter+ctrl", "Ctrl + Enter"] {
            assert_eq!(press(k, &page("Body", ""), ""), Some(Why::Sends), "{k}");
        }
    }

    #[test]
    fn keys_that_press_a_dialogs_button() {
        let d = "Delete report?";
        let ok = on("button", "OK");
        let says = |b: &str| Some(Why::Dialog(d.into(), b.into()));
        assert_eq!(press("enter", &ok, d), says("OK"));
        assert_eq!(press("space", &ok, d), says("OK"));
        assert_eq!(press("y", &on("button", "No"), d), says(""));
        assert_eq!(press("alt+y", &on("button", "No"), d), says(""));
        assert_eq!(press("enter", &on("box", "Reason"), d), says(""));
        assert_eq!(press("enter", &on("button", "Delete"), ""), Some(Why::Button("Delete".into())));
        for (k, s) in [("enter", on("button", "Cancel")), ("esc", ok.clone()), ("tab", ok.clone()), ("space", on("checkbox", "Don't ask again")), ("y", on("box", "Reason"))] {
            assert_eq!(press(k, &s, d), None, "{k} {s:?}");
        }
        assert_eq!(press("enter", &ok, "All done."), None);
    }

    #[test]
    fn the_question_says_what_it_is_about() {
        assert_eq!(Why::Dialog("Delete\nreport?".into(), "OK".into()).question("Enter", "Reports"), "Press “OK” in “Reports”? It says: “Delete report?”");
        assert_eq!(Why::MaySend(String::new()).question("Enter", "Slack"), "Press Enter in “Slack”? It may send what's there.");
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("says", |t| { let _ = says(t); }),
            ("words", |t| { let _ = words(t); }),
            ("risky_text", |t| { let _ = risky_text(t); }),
            ("backs_out", |t| { let _ = backs_out(t); }),
            ("parts", |t| { let _ = parts(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
