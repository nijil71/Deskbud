//! When something in him breaks: a line in %LOCALAPPDATA%\Deskbud\crash.log with where it happened, to
//! send along with a bug report. Only the place in the code: what Rust says about a panic can quote
//! the text he was working on, and that stays out.

use std::io::Write;
use std::path::{Path, PathBuf};

const MOST: u64 = 64 * 1024;

fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Deskbud").join("crash.log"))
}

/// From here on, every panic leaves its line.
pub fn watch() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let at = p.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("a worker").to_string();
        if let Some(f) = file() {
            let _ = note(&f, &format!("{} v{} {thread} {at}", crate::cc::now_ms() / 1000, env!("CARGO_PKG_VERSION")));
        }
        before(p);
    }));
}

fn note(f: &Path, line: &str) -> std::io::Result<()> {
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d)?;
    }
    if f.metadata().is_ok_and(|m| m.len() > MOST) {
        std::fs::rename(f, f.with_extension("old.log"))?;
    }
    std::fs::OpenOptions::new().create(true).append(true).open(f)?.write_all(format!("{line}\r\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_short_log() {
        let d = std::env::temp_dir().join(format!("deskbud-crash-{}", std::process::id()));
        let f = d.join("crash.log");
        note(&f, "one").unwrap();
        note(&f, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "one\r\ntwo\r\n");
        std::fs::write(&f, "x".repeat(MOST as usize + 1)).unwrap();
        note(&f, "three").unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "three\r\n");
        let _ = std::fs::remove_dir_all(&d);
    }
}
