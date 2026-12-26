// Prevents an extra console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Claude Code hook: `deskbud.exe --cc stop` records the event and exits without starting the app.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--cc") {
        deskbud_lib::cc_hook(args.get(2).map(String::as_str).unwrap_or(""));
        return;
    }
    // Codex / Cursor (and Claude, as `--agent claude`): `deskbud.exe --agent codex stop`
    if args.get(1).is_some_and(|a| a == "--agent") {
        deskbud_lib::agent_hook(
            args.get(2).map(String::as_str).unwrap_or(""),
            args.get(3).map(String::as_str).unwrap_or(""),
            args.get(4).map(String::as_str),
        );
        return;
    }
    // his ears: a helper process with the microphone and the speech models (see ai/ears.rs)
    if args.get(1).is_some_and(|a| a == "--ears") {
        return deskbud_lib::ears_helper();
    }
    // `deskbud --page "…"` / `deskbud --ask "…"`: talk to the running buddy, then exit (see inbox.rs).
    if args.get(1).is_some_and(|a| a == "--page" || a == "--ask") {
        std::process::exit(deskbud_lib::inbox_cli(&args[1..]));
    }
    deskbud_lib::run()
}
