# Helping rustcut

Thank you for wanting to. You do not have to write code for it.

## Without code

- **Use it and say where it hurts.** On [Discord](https://discord.gg/5M2BxscqTw) or as an [issue](https://github.com/rustcut/rustcut/issues/new/choose). Settings > Check this computer makes a report that tells us most of what we would ask.
- **Try what nobody has tried.** A real Mac, graphics from Intel, a weak laptop, footage from your camera or phone, a film of two hours.
- **Translate, or correct a translation.** `lang/ru.po` is a list of English and Russian sentences that any text editor or [Poedit](https://poedit.net) opens. How to add a language is in [docs/RECIPES.md](docs/RECIPES.md), under "A text on the screen".

## With code

1. Read [docs/START.md](docs/START.md). It explains the whole program and says what to read next.
2. For anything larger than a repair, open an issue first or ask on Discord. Somebody may be at it already, and [docs/DECISIONS.md](docs/DECISIONS.md) says why some things are the way they are.
3. `cargo build --release` with a current stable Rust is enough, on Linux with the ALSA headers (`libasound2-dev`). The tests need ffmpeg: `cargo test`.
4. Before you send it: `RUSTCUT_HOST=here tools/check.sh` checks the texts, the formatting and all tests on your own computer. No new warnings, and a test for new logic that fails when it breaks. If it can be seen, add a picture.

Small pull requests about one thing get looked at quickest.

## What we have to be strict about

- rustcut is GPL-3.0-only, and what you send in is under that licence too. New libraries have to fit it.
- Ideas from other editors are welcome, their code is not. If you took code from somewhere, say where.
- Nothing that sends anything anywhere without the person having asked for it, and no "Pro" anything.
