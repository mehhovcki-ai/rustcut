# rustcut

Free video editor for Windows (and Linux), in Rust. Read `docs/ARCHITECTURE.md` before changing code. `ROADMAP.md` says what is planned.

- Never compile on this machine, it is a live server with little memory. Use `tools/remote.sh`, it builds on another one.
- Look at the ui after changing it: `tools/remote.sh "tools/shot.sh name project <<'X' ... X"`, then read `shots/name.png`. The script feeds mouse and keys with xdotool.
- Logic in `model/`, `media/`, `render/`, `audio/`, `export/` gets a test in that folder's `tests.rs` that fails when it breaks.
- `docs/UI.md` says how the interface should feel. Follow it for anything on screen.
- Smallest code that does the job. No new crate for what a few lines do. No trait with one implementation. Comments say why, not what.
- Take ideas from other editors, never their code: most are GPL.
- `cargo fmt` before a commit, no new warnings. Commit with `tools/check.sh && git commit ...`, never past a failing test.
