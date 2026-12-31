# tinyasr, cut down for Deskbud

Speech recognition by Dmytro Karaush: <https://github.com/dkaraush/tinyasr>, Apache-2.0 (see LICENSE).
Deskbud uses it to listen for "Hey buddy" and to read what you say while you say it (`src/ai/tiny.rs`).

Taken from commit `c2e03f26442ab2e4b9e14c3919a85eede2f86d84` (29 Dec 2026). Don't take it from
crates.io: version 0.1.0 there is older and GPL-3.0, which Deskbud (MIT) can't include. A git
dependency would make everyone who builds Deskbud download all of its models.

What we changed:

- `src/lib.rs` and `Cargo.toml` are ours: one type, `Reader`, that reads one short clip.
- Left out: live sessions, whole recordings, voice detection, language detection, paragraphs, the C API.
- The other files in `src` are as published. Keep them so, and an update is a copy.

The model isn't in here. It's downloaded when "Hey buddy" is switched on (`src/ai/models.json`).
