//! What clipboard history must never keep.
//!
//! Two layers:
//!   1. The copying app said so: password managers (1Password, Bitwarden, KeePass…) tag their
//!      clipboard data with the formats Windows defines for clipboard monitors to ignore.
//!      `win::clipboard_text` reads those flags; see `Flags`.
//!   2. It looks like a credential anyway: API keys, tokens, private keys. `looks_secret` is a
//!      deliberately conservative heuristic, since a miss leaks and a false hit only means
//!      one item isn't in the history.

// ---------------------------------------------------------------- pinned clips

/// Pins live in `pins.dat`, DPAPI-encrypted JSON: only your Windows account on this PC can read it.
pub const MAX_PINS: usize = 50;
pub const MAX_PIN_CHARS: usize = 20_000;

fn pins_file() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("com.deskbud.app").join("pins.dat")
}

pub fn load_pins() -> Vec<String> {
    std::fs::read(pins_file())
        .ok()
        .and_then(|b| crate::win::dpapi_unprotect(&b))
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_pins(pins: &[String]) -> Result<(), String> {
    let p = pins_file();
    if pins.is_empty() {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    }
    let json = serde_json::to_vec(pins).map_err(|e| e.to_string())?;
    let enc = crate::win::dpapi_protect(&json).ok_or("Couldn't encrypt your pinned clips")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, enc).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

/// Pin (newest first) or unpin. Returns false when a pin was refused (too many or too long).
pub fn toggle_pin(pins: &mut Vec<String>, text: &str, on: bool) -> bool {
    pins.retain(|p| p != text);
    if !on {
        return true;
    }
    if pins.len() >= MAX_PINS || text.chars().count() > MAX_PIN_CHARS || text.trim().is_empty() {
        return false;
    }
    pins.insert(0, text.to_string());
    true
}

/// Opt-out formats found on the clipboard alongside the text.
#[derive(Default, Clone, Copy, Debug)]
pub struct Flags {
    /// "ExcludeClipboardContentFromMonitorProcessing" or "Clipboard Viewer Ignore" is present.
    pub exclude: bool,
    /// "CanIncludeInClipboardHistory" is present and set to 0.
    pub no_history: bool,
}

impl Flags {
    pub fn private(self) -> bool {
        self.exclude || self.no_history
    }
}

/// Should this text stay out of clipboard history (and out of the buddy's reactions)?
pub fn is_private(text: &str, flags: Flags) -> bool {
    flags.private() || looks_secret(text)
}

/// Known credential shapes, plus a high-entropy single-token fallback.
pub fn looks_secret(text: &str) -> bool {
    let t = text.trim();
    if t.contains("-----BEGIN") && t.contains("PRIVATE KEY") {
        return true;
    }
    // Everything below is a single token: prose, paths and lists are never secrets here.
    if t.is_empty() || t.len() > 4096 || t.contains(char::is_whitespace) {
        return false;
    }
    if t.contains("://") {
        // A URL with a password in it (https://user:pass@host) is a secret; other URLs aren't.
        return t.split("://").nth(1).and_then(|r| r.split('/').next()).is_some_and(|auth| {
            auth.split_once('@').is_some_and(|(cred, _)| cred.contains(':'))
        });
    }
    const PREFIXES: &[&str] = &[
        "sk-", "sk_live_", "sk_test_", "rk_live_", "pk_live_", // OpenAI, Anthropic (sk-ant-), Stripe
        "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", // GitHub
        "glpat-", "xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-", // GitLab, Slack
        "AKIA", "ASIA", "AIza", "ya29.", "hf_", "npm_", "pypi-", "dop_v1_", "SG.", // AWS, Google, HF, npm, PyPI, DO, SendGrid
    ];
    if t.len() >= 20 && PREFIXES.iter().any(|p| t.starts_with(p)) {
        return true;
    }
    // JWT: three base64url parts, header starting {"…
    if t.starts_with("eyJ") && t.split('.').count() == 3 && t.len() >= 40 {
        return true;
    }
    high_entropy_token(t)
}

/// A 24–256 char token of key-ish characters mixing upper, lower and digits with high entropy.
/// GUIDs (lowercase hex), file names and identifiers like `myVariableName2` fail one of these.
fn high_entropy_token(t: &str) -> bool {
    let n = t.chars().count();
    if !(24..=256).contains(&n) {
        return false;
    }
    if !t.chars().all(|c| c.is_ascii_alphanumeric() || "-_+/=".contains(c)) {
        return false;
    }
    let (up, lo, dg) = t.chars().fold((0, 0, 0), |(u, l, d), c| {
        (u + c.is_ascii_uppercase() as u32, l + c.is_ascii_lowercase() as u32, d + c.is_ascii_digit() as u32)
    });
    if up < 2 || lo < 2 || dg < 2 {
        return false;
    }
    let mut counts = [0u32; 128];
    for b in t.bytes() {
        counts[b as usize] += 1;
    }
    let len = t.len() as f64;
    let bits: f64 = counts.iter().filter(|&&c| c > 0).map(|&c| {
        let p = c as f64 / len;
        -p * p.log2()
    }).sum();
    bits >= 4.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_keys_are_secret() {
        // Fake keys, assembled at runtime so secret scanners (GitHub push protection) don't flag the source.
        let k = |prefix: &str, body: &str| format!("{prefix}{body}");
        let body = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
        for s in [
            k("sk-ant-", body),
            k("ghp_", &body[..36]),
            k("github_", "pat_11ABCDEFG0123456789_abcdefghijklmnop"),
            k("AKIA", "IOSFODNN7EXAMPLE"),
            k("xox", "b-123456789012-1234567890123-AbCdEfGhIjKlMnOp"),
            k("eyJhbGciOiJIUzI1NiJ9.", "eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"),
            format!("  {}\r\n", k("ghp_", &body[..36])),
            k("-----BEGIN OPENSSH PRIV", "ATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAA\n-----END OPENSSH PRIVATE KEY-----"),
            "https://admin:hunter2@db.example.com/prod".to_string(),
            "Xk9mP2qR7vL4nW8sT3yB6hJ1".to_string(),
        ] {
            let s = s.as_str();
            assert!(looks_secret(s), "should be secret: {s}");
        }
    }

    #[test]
    fn ordinary_copies_are_kept() {
        for s in [
            "hello world",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://user@github.com/nijil71/Deskbuddy",
            "C:\\Users\\me\\Documents\\Quarterly Report 2026.xlsx",
            "550e8400-e29b-41d4-a716-446655440000",
            "a049912f3c2b1d0e9f8a7b6c5d4e3f2a1b0c9d8e",
            "getUserPreferencesForAccountSettings",
            "skeleton",
            "sk-short",
            "Meeting notes:\n- ship v1.0.6\n- token rotation next week",
            "",
        ] {
            assert!(!looks_secret(s), "should be kept: {s}");
        }
    }

    #[test]
    fn pins_toggle_and_limits() {
        let mut p = vec![];
        assert!(toggle_pin(&mut p, "a", true));
        assert!(toggle_pin(&mut p, "b", true));
        assert!(toggle_pin(&mut p, "a", true), "re-pinning moves it to the top, no duplicate");
        assert_eq!(p, ["a", "b"]);
        assert!(toggle_pin(&mut p, "b", false));
        assert_eq!(p, ["a"]);
        assert!(!toggle_pin(&mut p, "   ", true));
        assert!(!toggle_pin(&mut p, &"x".repeat(MAX_PIN_CHARS + 1), true));
        let mut full: Vec<String> = (0..MAX_PINS).map(|i| i.to_string()).collect();
        assert!(!toggle_pin(&mut full, "one more", true));
    }

    #[test]
    fn dpapi_round_trip() {
        let enc = crate::win::dpapi_protect(b"pinned secret").unwrap();
        assert!(!enc.windows(13).any(|w| w == b"pinned secret"), "not stored in the clear");
        assert_eq!(crate::win::dpapi_unprotect(&enc).unwrap(), b"pinned secret");
    }

    /// Manual: reads the live clipboard. `cargo test --lib clip::tests::live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live() {
        let (text, flags) = crate::win::clipboard_text().expect("no text on clipboard");
        println!("LIVE text={text:?} exclude={} no_history={}", flags.exclude, flags.no_history);
    }

    #[test]
    fn app_flags_win() {
        assert!(is_private("hello", Flags { exclude: true, no_history: false }));
        assert!(is_private("hello", Flags { exclude: false, no_history: true }));
        assert!(!is_private("hello", Flags::default()));
    }

    /// Strange text never stops him (odd.rs).
    #[test]
    fn odd_input() {
        let all: &[(&str, fn(&str))] = &[
            ("looks_secret", |t| { let _ = looks_secret(t); }),
            ("high_entropy_token", |t| { let _ = high_entropy_token(t); }),
        ];
        for (name, f) in all {
            crate::odd::each(name, f);
        }
    }
}
