<div align="center">

<img src="assets/icon/rustcut.svg" width="120" alt="Ferris the crab with scissors for arms">

# rustcut

**A video editor that is free, all of it.**

No watermark, no "Pro" button on the export, no account, no upload. Your files stay on your PC.

[**Download**](https://github.com/rustcut/rustcut/releases) · [Roadmap](ROADMAP.md) · [Report a problem](https://github.com/rustcut/rustcut/issues)

![The rustcut window: effects on the left, the player in the middle, details on the right, the timeline below](docs/rustcut.webp)

</div>

> **These are early test versions.** You can cut, animate and export a video with them today. You will also run into bugs. Projects save themselves all the time and the last ten versions of each are kept, but do not bet a deadline on it yet.

## Why

Editors that are easy keep moving the export behind a subscription. Editors that can do everything take weeks to learn. rustcut wants to be easy to start with and deep when you need it, and never ask for money. It is written from scratch in Rust and uses your graphics card for the picture.

## What it does today

- **Cutting:** many tracks, a magnetic main track, trimming that closes gaps, groups, markers, a source viewer for long footage. Drag files in and go.
- **Moving through footage without waiting:** small copies are made in the background, exports always use the originals.
- **Animation:** keyframes with curves for nearly everything, and ready-made animations with one click.
- **Speed:** ramps you bend right on the clip, smooth slow motion, reverse, freeze. The pitch of the sound stays, or falls like on a tape.
- **Effects:** stack them, reorder them, try them on by pointing at them. Blend modes and transitions.
- **Masks and green screen:** shapes or your own drawing, as many on a clip as you like, animated and with soft edges.
- **3D:** turn clips in space and add a camera, lights and shadows, or start from a ready scene.
- **Sound:** a mixer with groups and effects, noise and hum removal, recording, cutting to the beat, loudness for YouTube and TV.
- **Text** with styles, outlines and letter by letter animation.
- **Captions:** drop an SRT, VTT or ASS file into the window, correct it in a list, change the look of all at once. In the picture, as a track to switch on, or as a file.
- **Export** to H.264, HEVC, AV1, GIF, MP3, WAV and FLAC, on the graphics card or the processor.
- **Make it yours:** move every panel, build your own pages, change every shortcut or take those of Premiere, Resolve, Final Cut, After Effects, Vegas or CapCut.

The newest things here can be a little ahead of the download. Automatic captions, colour wheels and curves, LUTs and much more are planned, the [roadmap](ROADMAP.md) says honestly what works and what does not.

## Install

**Windows 10 or 11:** get the `windows.zip` from the [releases](https://github.com/rustcut/rustcut/releases), unpack it into a folder of its own and start `rustcut.exe`. Keep the other files next to it. Windows may warn about an unknown publisher, because the program is not signed with a paid certificate.

**Linux:** install `ffmpeg` and a Vulkan driver, unpack the `linux.tar.gz` and start `rustcut`.

**Mac with an Apple chip (M1 or newer), macOS 11 or later:** get the `macos.tar.gz`, open it with a double click and drag `rustcut` into your Applications folder. Everything it needs is inside. rustcut is not signed with a paid Apple certificate, so macOS stops it the first time:

1. Start rustcut. macOS says that it could not check it. Click **Done**, not "Move to Trash".
2. Open the Apple menu, **System Settings**, **Privacy & Security**, and scroll down to **Security**. Click **Open Anyway** next to rustcut. The button is there for about an hour after step 1.
3. Confirm with **Open Anyway** and your password.

That is needed once, updates start without it. [Apple describes the same steps here.](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac)
The Mac version is new and was only tried on machines at GitHub so far, so please tell us how it goes on yours. There is none for Intel Macs yet.

rustcut looks for new versions on GitHub and asks before it installs one. That is the only thing it ever contacts.

## Help

Try it on your own footage and [tell us](https://github.com/rustcut/rustcut/issues) what broke, what felt odd, and what you miss. Say which graphics card you have: AMD and NVIDIA work, we have not heard from anybody with Intel graphics yet.

To work on the code, start with [docs/START.md](docs/START.md). `cargo build --release` with a current stable Rust is all it takes, on Linux with the ALSA headers (`libasound2-dev`).

## Without the window

```
rustcut render project.rustcut out.mp4 --codec hevc --size 1920x1080 --fps 60
rustcut encoders
rustcut help
```

## Licence

rustcut is free software under the [GNU General Public License, version 3](LICENSE). You may use, study, share and change it. When you hand out a changed version, its source code has to be open under the same licence. The videos you make with it are yours.

ffmpeg does the reading and writing of files, as a separate program. It and the libraries inside keep their own licences, which come with every download.

Ferris the crab is by [Karen Rustad Tölva](https://rustacean.net), who gave it to the public domain. The scissors are ours. The film in the picture is [Sintel](https://durian.blender.org), © Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).
