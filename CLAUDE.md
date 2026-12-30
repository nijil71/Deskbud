# Deskbud
Windows desktop buddy: Tauri 2, Rust and TypeScript. Code map and setup: CONTRIBUTING.md. Features: docs/FEATURES.md. AI: docs/AI.md.

- Checks: `npm test`, `npm run build`, and `npm run test:rust` (the Rust tests with quick local settings). Run `cargo test --release` in src-tauri only before a public release.
- After app code changes, finish with one `npm run release -- test` in the background and report the installer path. Skip it for docs, site or model-training work.
- If listeners or startup code changed, launch the built exe once and confirm it stays open.
- Animations: key poses with holds, not sine waves. Check with `npm run film` at 30 and 10 fps. Physics must be stable at dt 0.1.
- Design for every user: any app, browser, Windows language or PC, not just the maintainer's.
- AI helpers: people state a goal, never the steps. Guard sending, deleting and paying in code, not in the prompt. Don't fix mishearings with word lists.
- Before proposing a feature, check docs/FEATURES.md and src/ for it.
- Scripted edits: UTF-8, and keep each file's existing line endings.
