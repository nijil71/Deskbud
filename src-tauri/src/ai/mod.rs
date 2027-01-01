//! The optional AI helpers: writing help, typo fixes, tidy folders, find anything and the phone
//! assistant. All of it is off until you turn it on (Settings → AI, or the welcome); aicfg.rs keeps
//! which parts are on, and nothing here starts a model, registers a hotkey or downloads anything
//! for a part that's off. docs/AI.md says what each part reads and where it runs.

mod addr;
pub mod ads;
pub mod agent;
pub mod aicfg;
pub mod auto;
pub mod autofix;
pub mod buddycmd;
pub mod callname;
mod careful;
pub mod claude;
pub mod doer;
pub mod control;
pub mod deskai;
pub mod ears;
pub mod edit;
pub mod engine;
mod filejobs;
pub mod forms;
mod board;
mod goals;
pub mod due;
mod happens;
pub mod hands;
pub mod index;
pub mod keepwords;
pub mod keys;
mod long;
mod look;
mod matcher;
pub mod mind;
pub mod models;
mod modelcheck;
mod modelstate;
mod orders;
mod pagesum;
pub mod organize;
pub mod organize_ai;
pub mod prewarm;
mod people;
pub mod plugs;
pub mod point;
pub mod provider;
pub mod reword;
pub mod screen;
pub mod sessions;
mod sherpa;
mod tiny;
mod tasks;
pub mod textfx;
pub mod toolbox;
pub mod voicecmd;
pub mod voice;
pub mod watch;
mod when;

/// Every app on the Start menu as (name, what opens it), for the Launcher. No AI: Windows' own list,
/// without the uninstallers, manuals and web links that come along with it.
pub fn launcher_apps() -> Vec<(String, String)> {
    agent::start_apps().into_iter().filter(|(n, id)| is_app(n, id)).map(|(n, id)| (n, format!(r"shell:AppsFolder\{id}"))).collect()
}
fn is_app(name: &str, id: &str) -> bool {
    let (n, id) = (name.to_lowercase(), id.to_lowercase());
    !id.starts_with("http") && ![".txt", ".chm", ".html", ".htm", ".pdf", ".url"].iter().any(|e| id.ends_with(e))
        && !["uninstall", "readme", "release notes"].iter().any(|w| n.contains(w))
}

/// A sum, worked out without a model ("12*7": 84).
pub fn work_out(q: &str) -> Option<String> {
    goals::number(q)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_launcher_lists_apps_only() {
        assert!(super::is_app("Excel", "Microsoft.Office.EXCEL.EXE.15"));
        assert!(super::is_app("Notepad++", r"C:\Program Files\Notepad++\notepad++.exe"));
        assert!(!super::is_app("Uninstall Git", r"C:\Git\unins000.exe"));
        assert!(!super::is_app("FFmpeg docs", "https://ffmpeg.org"));
        for (q, a) in [("12*7", "84"), ("12 x 7", "84"), ("12x7", "84"), ("15% of 80", "12"), ("2.5+2.5", "5"), ("10/4", "2.5"), ("7-10", "-3"), ("(3+4)*2", "14"), ("2^10", "1024"), ("0.1+0.2", "0.3"), ("1,200 * 2", "2400"), ("-5+3", "-2"), ("2+3*4", "14"), ("9.99*3", "29.97"), ("1/30000", "0.00003333")] {
            assert_eq!(super::work_out(q).as_deref(), Some(a), "{q}");
        }
        for q in ["5/0", "excel 2024", "report 3", "((", "3+", "*", "1e999*9"] {
            assert_eq!(super::work_out(q), None, "{q}");
        }
        assert!(!super::is_app("VLC manual", r"C:\VLC\doc.html"));
    }
}

pub fn setup(app: &tauri::AppHandle) {
    aicfg::setup(app);
    models::setup(app);
    organize::setup(app);
    textfx::setup(app);
    pagesum::setup(app);
    autofix::setup(app);
    prewarm::setup(app);
    agent::setup(app);
    index::setup();
    watch::setup();
    deskai::setup(app);
    voice::setup(app);
    auto::setup(app);
}
