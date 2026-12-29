//! How an answer gets from the buddy to a hook that waits for it (inbox.rs, ai/claude.rs).
//!
//! The question is a line in a file anyone on this PC can write, which is fine: anything may ask.
//! The answer decides what an agent may do, so it can't be a file: the agent, or anything it
//! started, could write "yes" there itself. Instead:
//!  • the waiting hook opens a named pipe for its own question, before it asks. A name that's taken
//!    already is no pipe of ours: it doesn't ask, and the agent asks in its own window.
//!  • Windows tells the hook which process is on the other end. Only this same Deskbud program counts.
//!  • an answer names the question it's for (a hash of exactly what was asked), so someone else's
//!    question under the same id, showing you something harmless, answers nothing.
//! What this can't stop: a program that already runs as you and changes Deskbud itself.

use crate::sync::Mutex;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// The longest answer (words from your phone, answers to Claude's questions).
const MOST: u64 = 256 * 1024;

fn good(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn pipe_name(id: &str) -> String {
    format!(r"\\.\pipe\deskbud-answer-{id}")
}

/// An id nobody can guess: `lead`, the time, and 96 random bits.
pub fn new_id(lead: &str) -> String {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut b = [0u8; 12];
    let _ = unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{lead}{:x}{hex}", crate::cc::now_ms())
}

// ------------------------------------------------------------------ the hook's side

/// A question that's waiting for its answer.
pub struct Wait {
    id: String,
    asked: Arc<Mutex<String>>,
    got: mpsc::Receiver<String>,
    over: Arc<AtomicBool>,
}

/// Start listening for the answer to `id`. None: someone else has that name.
pub fn listen(id: &str) -> Option<Wait> {
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
    use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
    if !good(id) {
        return None;
    }
    let name = windows::core::HSTRING::from(pipe_name(id));
    let h = unsafe {
        CreateNamedPipeW(&name, PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 0, 64 * 1024, 0, None)
    };
    if h.is_invalid() {
        return None;
    }
    // (owns the handle: closed when the thread ends)
    let mut pipe = unsafe { std::fs::File::from_raw_handle(h.0) };
    let (tx, got) = mpsc::channel();
    let (asked, over) = (Arc::new(Mutex::new(String::new())), Arc::new(AtomicBool::new(false)));
    let (want, stop) = (asked.clone(), over.clone());
    std::thread::spawn(move || {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::{ERROR_NO_DATA, ERROR_PIPE_CONNECTED, HANDLE};
        use windows::Win32::System::Pipes::{ConnectNamedPipe, DisconnectNamedPipe, GetNamedPipeClientProcessId};
        let h = HANDLE(pipe.as_raw_handle());
        loop {
            let on = match unsafe { ConnectNamedPipe(h, None) } {
                Ok(()) => true,
                // (someone came before we got here; or came and has left again)
                Err(e) => [ERROR_PIPE_CONNECTED, ERROR_NO_DATA].iter().any(|x| e.code() == x.to_hresult()),
            };
            if stop.load(Ordering::SeqCst) {
                return;
            }
            if on {
                let mut pid = 0u32;
                let ours = unsafe { GetNamedPipeClientProcessId(h, &mut pid) }.is_ok() && is_us(pid);
                if ours {
                    let mut raw = Vec::new();
                    let _ = (&mut pipe).take(MOST).read_to_end(&mut raw);
                    let text = String::from_utf8_lossy(&raw).into_owned();
                    if let Some((of, answer)) = text.split_once('\n') {
                        if !of.is_empty() && of == want.lock().unwrap().as_str() {
                            let _ = tx.send(answer.trim().to_string());
                            return;
                        }
                    }
                }
            } else {
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = unsafe { DisconnectNamedPipe(h) };
        }
    });
    Some(Wait { id: id.to_string(), asked, got, over })
}

impl Wait {
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Exactly what was asked, before it's asked: only an answer to that counts.
    pub fn asking(&self, text: &str) {
        *self.asked.lock().unwrap() = crate::net::sha256(text.as_bytes());
    }
    /// The answer, if it comes within `d`.
    pub fn within(&self, d: Duration) -> Option<String> {
        match self.got.recv_timeout(d) {
            Ok(a) => Some(a),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            // the listener is gone: no answer will come, and no busy loop
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(d);
                None
            }
        }
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        // wake the thread that waits for someone to connect, so the pipe closes
        let _ = std::fs::OpenOptions::new().write(true).open(pipe_name(&self.id));
    }
}

/// Is `pid` this same program?
fn is_us(pid: u32) -> bool {
    let Ok(me) = std::env::current_exe() else { return false };
    let theirs = crate::win::process_path(pid);
    if theirs.is_empty() {
        return false;
    }
    if theirs.eq_ignore_ascii_case(&me.to_string_lossy()) {
        return true;
    }
    match (std::fs::canonicalize(&me), std::fs::canonicalize(&theirs)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

// ------------------------------------------------------------------ the buddy's side

/// The questions he has read: id → hash of its text. The first one with an id is the one you see.
static ASKED: Mutex<VecDeque<(String, String)>> = Mutex::new(VecDeque::new());
const KEPT: usize = 500;

/// He read a question. False: another one had that id already, so don't show this one.
pub fn heard(id: &str, text: &str) -> bool {
    let hash = crate::net::sha256(text.as_bytes());
    let mut a = ASKED.lock().unwrap();
    if let Some((_, h)) = a.iter().find(|(i, _)| i == id) {
        return *h == hash;
    }
    a.push_back((id.to_string(), hash));
    while a.len() > KEPT {
        a.pop_front();
    }
    true
}

/// Give the waiting hook its answer. Err: nobody is waiting for it any more.
pub fn send(id: &str, answer: &str) -> Result<(), String> {
    const GONE: &str = "It isn't waiting for an answer any more";
    if !good(id) {
        return Err("bad id".into());
    }
    let hash = ASKED.lock().unwrap().iter().find(|(i, _)| i == id).map(|(_, h)| h.clone()).ok_or(GONE)?;
    const PIPE_BUSY: i32 = 231;
    for _ in 0..20 {
        match std::fs::OpenOptions::new().write(true).open(pipe_name(id)) {
            Ok(mut f) => return f.write_all(format!("{hash}\n{answer}").as_bytes()).map_err(|_| GONE.to_string()),
            Err(e) if e.raw_os_error() == Some(PIPE_BUSY) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return Err(GONE.into()),
        }
    }
    Err(GONE.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_millis(400);

    #[test]
    fn an_answer_reaches_its_question() {
        let w = listen(&new_id("t")).unwrap();
        w.asking("may I?");
        assert!(heard(w.id(), "may I?"));
        send(w.id(), "say: two\nlines ").unwrap();
        assert_eq!(w.within(Duration::from_secs(3)).as_deref(), Some("say: two\nlines"));
    }

    #[test]
    fn an_answer_to_something_else_shown_under_its_id_doesnt_count() {
        let w = listen(&new_id("t")).unwrap();
        w.asking("rm -rf /");
        assert!(heard(w.id(), "ls"), "the made-up one came first");
        assert!(!heard(w.id(), "rm -rf /"), "so the real one isn't shown");
        let _ = send(w.id(), "yes");
        assert_eq!(w.within(SOON), None);
    }

    #[test]
    fn nobody_else_can_answer() {
        let w = listen(&new_id("t")).unwrap();
        w.asking("may I?");
        // the old way in, and one that knows everything but isn't Deskbud
        let hash = crate::net::sha256(b"may I?");
        let ps = format!("$p = New-Object IO.Pipes.NamedPipeClientStream('.', 'deskbud-answer-{}', 'Out'); $p.Connect(5000); $b = [Text.Encoding]::UTF8.GetBytes(\"{hash}`nyes\"); $p.Write($b, 0, $b.Length); $p.Dispose(); 'wrote'", w.id());
        let out = std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &ps]).output().unwrap();
        // (it may be cut off while it writes: either way nothing gets in)
        assert!(!String::from_utf8_lossy(&out.stderr).contains("TimeoutException"), "it did get to the pipe: {out:?}");
        assert_eq!(w.within(SOON), None);
        // and yours still does, after that
        heard(w.id(), "may I?");
        send(w.id(), "no").unwrap();
        assert_eq!(w.within(Duration::from_secs(3)).as_deref(), Some("no"));
    }

    /// The other process in the test below: Deskbud, where a hook waits in a second one.
    #[test]
    #[ignore]
    fn answers_from_another_process() {
        let id = std::env::var("REPLY_TO").unwrap();
        assert!(heard(&id, "may I?"));
        send(&id, "yes").unwrap();
    }

    #[test]
    fn deskbud_in_another_process_can_answer() {
        let w = listen(&new_id("t")).unwrap();
        w.asking("may I?");
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "reply::tests::answers_from_another_process", "--ignored"]).env("REPLY_TO", w.id()).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(w.within(Duration::from_secs(3)).as_deref(), Some("yes"));
    }

    #[test]
    fn a_name_thats_taken_is_not_ours() {
        let id = new_id("t");
        let w = listen(&id).unwrap();
        assert!(listen(&id).is_none());
        drop(w);
        // closed with it, so nobody is told an answer went through
        std::thread::sleep(Duration::from_millis(200));
        heard(&id, "x");
        assert!(send(&id, "yes").is_err());
        assert!(listen("../x").is_none() && listen("").is_none());
        assert!(send("../x", "yes").is_err());
    }

    #[test]
    fn ids_are_not_guessable() {
        let (a, b) = (new_id("p"), new_id("p"));
        assert!(a != b && good(&a) && a.starts_with('p') && a.len() > 30, "{a}");
    }
}
