//! Pause music and videos for a call. When your microphone comes on, whatever is playing through
//! Windows' media controls (Spotify, a YouTube tab, Media Player…) is paused; when the call ends,
//! the ones we paused are played again. Only those: anything you paused yourself before the call,
//! or started during it, is left alone. A session you paused again mid-call is still "paused", so
//! it resumes too; that's the price of not watching every click, and it matches what you'd expect
//! from "pause for the call".
//!
//! Call apps themselves are never paused (some register a media session for their call audio).
use crate::sync::Mutex;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Mgr,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

/// AppUserModelIds (lower case) that belong to call apps.
const CALL_APPS: &[&str] = &["teams", "zoom", "slack", "discord", "webex", "skype", "whatsapp", "telegram", "signal"];

/// Sessions we paused, with the app id for the menu.
static PAUSED: Mutex<Vec<(Session, String)>> = Mutex::new(Vec::new());

fn app_of(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default()
}

fn is_call_app(app: &str) -> bool {
    let a = app.to_lowercase();
    CALL_APPS.iter().any(|c| a.contains(c))
}

/// Friendly name for an AppUserModelId: "Spotify.exe" -> "Spotify",
/// "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify" -> "Spotify", "Chrome" -> "Chrome".
pub fn friendly(app: &str) -> String {
    let tail = app.rsplit('!').next().unwrap_or(app);
    let tail = tail.rsplit(['\\', '/']).next().unwrap_or(tail);
    let tail = tail.strip_suffix(".exe").or_else(|| tail.strip_suffix(".EXE")).unwrap_or(tail);
    let name = if tail.contains('.') && !tail.contains(' ') { tail.rsplit('.').next().unwrap_or(tail) } else { tail };
    let mut c = name.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// The call started: pause everything that's playing. Returns the friendly names of what we paused
/// (empty if nothing was playing). Safe to call again: sessions already ours are skipped.
pub fn pause_for_call() -> Vec<String> {
    let Ok(mgr) = Mgr::RequestAsync().and_then(|op| op.join()) else { return names() };
    let Ok(list) = mgr.GetSessions() else { return names() };
    let mut paused = PAUSED.lock().unwrap();
    for s in list {
        let app = app_of(&s);
        if is_call_app(&app) {
            continue;
        }
        let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|st| st == Status::Playing).unwrap_or(false);
        if !playing {
            continue;
        }
        let ok = s.TryPauseAsync().and_then(|op| op.join()).unwrap_or(false);
        if ok {
            paused.push((s, app));
        }
    }
    paused.iter().map(|(_, a)| friendly(a)).collect()
}

fn names() -> Vec<String> {
    PAUSED.lock().unwrap().iter().map(|(_, a)| friendly(a)).collect()
}

/// The call is over (or you asked from the menu): play again what we paused, if it's still paused.
/// Returns how many resumed. Sessions whose app has closed just fail quietly.
pub fn resume_after_call() -> usize {
    let list: Vec<(Session, String)> = std::mem::take(&mut *PAUSED.lock().unwrap());
    let mut n = 0;
    for (s, _) in list {
        let paused = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|st| st == Status::Paused).unwrap_or(false);
        if paused && s.TryPlayAsync().and_then(|op| op.join()).unwrap_or(false) {
            n += 1;
        }
    }
    n
}

/// Forget what we paused without playing it (quitting mid-call: don't blast music into the call).
pub fn forget() {
    PAUSED.lock().unwrap().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friendly_names() {
        assert_eq!(friendly("Spotify.exe"), "Spotify");
        assert_eq!(friendly("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(friendly("Chrome"), "Chrome");
        assert_eq!(friendly("MSEdge"), "MSEdge");
        assert_eq!(friendly("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "ZuneMusic");
        assert_eq!(friendly("C:\\Program Files\\VideoLAN\\VLC\\vlc.exe"), "Vlc");
    }

    /// Read-only: lists the media sessions Windows has right now (pauses nothing).
    /// cargo test --lib media::tests::list_sessions -- --ignored --nocapture
    #[test]
    #[ignore]
    fn list_sessions() {
        let mgr = Mgr::RequestAsync().unwrap().join().unwrap();
        let list = mgr.GetSessions().unwrap();
        println!("{} session(s)", list.Size().unwrap());
        for s in list {
            let st = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|v| v.0).unwrap_or(-1);
            println!("  {} ({}) status {st}", app_of(&s), friendly(&app_of(&s)));
        }
    }

    #[test]
    fn call_apps_are_left_alone() {
        assert!(is_call_app("MSTeams_8wekyb3d8bbwe!MSTeams"));
        assert!(is_call_app("zoom.exe"));
        assert!(!is_call_app("Spotify.exe"));
        assert!(!is_call_app("Chrome"));
    }
}
