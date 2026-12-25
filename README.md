# rustcut

A free video editor for Windows, written in Rust. No watermark, no export limits, no account. It also builds for Linux.

**Early test versions.** See the [roadmap](ROADMAP.md) for what works and what is planned.

## Running it

Windows: unpack the zip and start `rustcut.exe`. Keep `ffmpeg.exe` and `ffprobe.exe` next to it.

Linux: install `ffmpeg` and a Vulkan driver, then start `rustcut`.

## Rendering without the window

```
rustcut render project.rustcut out.mp4 --codec hevc --size 1920x1080 --fps 60
rustcut encoders
rustcut help
```

## Building

`cargo build --release` with a current stable Rust. On Linux you also need the ALSA headers (`libasound2-dev`). How the code is laid out: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
