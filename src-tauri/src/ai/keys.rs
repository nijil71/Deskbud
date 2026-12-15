//! API keys for cloud models: never in ai.json or the settings store. Each is encrypted with
//! Windows' DPAPI for your Windows account (CryptProtectData), so only you, signed in on this PC,
//! can read it back. %LOCALAPPDATA%\Deskbud\keys\<role>.bin
use std::path::PathBuf;

fn file(role: &str) -> PathBuf {
    let safe: String = role.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    super::engine::base_dir().join("keys").join(format!("{safe}.bin"))
}

/// Keep `key` for this role (an empty key forgets it).
pub fn set(role: &str, key: &str) -> Result<(), String> {
    let f = file(role);
    let key = key.trim();
    if key.is_empty() {
        let _ = std::fs::remove_file(&f);
        return Ok(());
    }
    let sealed = protect(key.as_bytes(), true)?;
    std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&f, sealed).map_err(|e| e.to_string())
}

/// The key kept for this role, if any.
pub fn get(role: &str) -> Option<String> {
    let sealed = std::fs::read(file(role)).ok()?;
    String::from_utf8(protect(&sealed, false).ok()?).ok()
}

pub fn has(role: &str) -> bool {
    file(role).exists()
}

/// Encrypt (`seal`) or decrypt with DPAPI, for the current Windows user.
fn protect(data: &[u8], seal: bool) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let r = if seal {
            CryptProtectData(&input, windows::core::w!("Deskbud API key"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        r.map_err(|e| e.message().to_string())?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::protect;

    #[test]
    fn a_key_comes_back_only_through_dpapi() {
        let sealed = protect(b"sk-test-123", true).unwrap();
        assert!(!sealed.windows(11).any(|w| w == b"sk-test-123"));
        assert_eq!(protect(&sealed, false).unwrap(), b"sk-test-123");
    }
}
