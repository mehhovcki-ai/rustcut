# rustcut

Free video editor for Windows and Linux, in Rust, GPL-3.0-only.

**New here? Read `docs/START.md` first,** it explains the whole program and lists what to read next. Before you write a helper, look at the table in `docs/RECIPES.md`. Before you question how something is, look at `docs/DECISIONS.md`. `tools/status.sh` shows who works on what. Whoever hands out work reads `docs/LEAD.md`.

- Never compile on this machine, it is a live server with little memory. Use `tools/remote.sh`, it builds on another one.
- Look at the ui after changing it: `tools/remote.sh "tools/shot.sh name project <<'X' ... X"`, then read `shots/name.png`. The script feeds mouse and keys with xdotool.
- Logic in `model/`, `media/`, `render/`, `audio/`, `export/` gets a test in that folder's `tests.rs` that fails when it breaks.
- `docs/UI.md` says how the interface should feel. Follow it for anything on screen.
- Smallest code that does the job. No new crate for what a few lines do. No trait with one implementation.
- Take ideas from other editors, not their code. rustcut is GPL-3.0-only, a new library has to fit that: tools/licences.py checks it when packaging.
- Few comments, see below.
- `tools/fmt.sh` before a commit, no new warnings. Test your own part on the build machine (`tools/remote.sh cargo test NAME`). All tests run at GitHub: commit, then `tools/try-linux.sh`, about seven minutes and no load for us. Nothing goes into join, next or main past a failing test. What is pushed is public, so repairs of holes use `tools/check.sh` instead.

## Comments

First try to do without: a better name or a function of its own says it and can not go stale. What is left goes in one of these places, one line, two at most:

1. **Top of a file** (`//!`): what it is for. Where a method or code comes from, with its licence, stays here too.
2. **Over a function or type** (`///`): what it does, takes and gives, when name and types do not say so. Worth a word: units (seconds or frames), what `None` or an error means, that it is slow or must not run on the ui thread. Not how it works inside.
3. **In the code, only at a trap:** somebody would change this line and break something without the comment. An order that matters, a number from outside, a way around a bug of a system, a driver or a library. Say what breaks.
4. **Over every `unsafe`** (`// SAFETY:`): what keeps it true, also when something panics half way.

Never: what the line already says, how it came to be, what was measured or tried (commit message, or docs/DECISIONS.md), comments over fields and steps of a test that can be read, separators, code that is switched off. Whoever changes code changes or deletes its comment in the same commit: a wrong one is worse than none. `// stays English` is for tools/lang.py and stays.

```rust
// no:  Go through all clips and add up their lengths, this was 3 % faster than a fold
// yes: Windows keeps the file locked until the map is gone, so it goes first
```

## Several people at once

- Everyone works in a git worktree with files of their own. Edits elsewhere stay tiny and are named in the report.
- `git merge main` before you start, now and then, and before you finish. Build what others depend on first and commit it early.
- On the build machine only through `tools/remote.sh`, at most two commands at a time, each under about a minute. Clean up temporary files, name them `/tmp/rustcut-<yours>-*`. `~/rustcut/media` is read only for everyone.
- Local temporary files go into a folder of your own, others use the same scratch space. Scripts too: one that lay there for everybody was run in the wrong checkout four times and copied old sources over new ones. To format use `tools/fmt.sh`, never copy src/ back from the build machine yourself. Delete only that folder at the end, never everything in the shared place: that once took the scripts of a running release with it.
- Look at every picture at full size before you call something done. Say what was not tried.
- The repository is public: no names, addresses, hosts, keys or private paths in code, commits or pictures.

## Learned the hard way

- Windows only locks files opened for reading or writing, not for appending. Open or mapped files can not be replaced or deleted there, but renamed. At the end of a test use `clear(&d)` from media::tests, `remove_dir_all(d).unwrap()` fails there while a renderer or an ffmpeg lives.
- The Windows package has its own small ffmpeg. A filter, encoder or muxer that the code or a test uses has to be in `tools/ffmpeg.sh`, look there before you use one. `make` in the tests refuses others.
- ffmpeg makes mono 3 dB quieter when it spreads it to stereo.
- `pow`, `exp2` and rasterising differ between graphics cards, by up to two of 255. An effect that does nothing has to skip its math, and a test on pictures needs that much room.
- New fields in saved structs need `#[serde(default)]` and limits in `Project::check`.
- Tests that compare the time or order of background work need a flush, the build machine is busy.
