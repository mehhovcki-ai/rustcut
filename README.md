<div align="center">

<img src="assets/icon/rustcut.svg" width="120" alt="Ferris the crab with scissors for arms">

# rustcut

**A free video editor for Windows, Linux and Mac that will never charge you a single dollar.**

No watermark, no "Pro" button on the export, no account, no upload. Your files stay on your PC. Oh, and it's written in Rust 🦀

[**Download**](https://github.com/rustcut/rustcut/releases) · [Discord](https://discord.gg/5M2BxscqTw) · [Roadmap](ROADMAP.md) · [Report a problem](https://github.com/rustcut/rustcut/issues)

![The rustcut window: a golden 3D title over a desert, ready 3D looks on the left, the timeline below](docs/rustcut.webp)

</div>

> **These are early test versions.** You can cut, animate and export a video with them today. You will also run into bugs. Projects save themselves all the time and the last ten versions of each are kept, but do not bet a deadline on it yet.

## What you can do with it

**Cut.** Drop files in and go. Clips close gaps by themselves, snap where you want them, and can be split, grouped, replaced or put together into one. Long footage plays smoothly, because small copies are made in the background. Exports always use the originals. It opens nearly everything, photos and videos from an iPhone too.

**Make titles people look at.** Twelve ready styles and letter by letter animation, or real 3D: gold, chrome, glass, neon, chocolate. Put them in a room with a camera, lights and shadows in one click. Photos, emoji and videos can stand in there as well.

**Add captions.** Let rustcut listen and write them, on your computer and without a limit, or drop an SRT, VTT or ASS file into the window, correct it in a list, and change the look of all captions at once. They go into the picture, into a file, or into a track that players switch on and off.

![Captions: the list on the left, the caption in the picture, one style for all on the right](docs/captions.webp)

**Give it a look.** 28 looks in one click, or your own LUT dropped on a clip. For more control there are colour wheels, curves, white balance, changing just one colour, and scopes to see what you are doing.

![Colour: wheels on the right, a waveform on the left](docs/colour.webp)

**Use effects.** 56 of them, from blur, glow and VHS to green screen, shake reduction and hiding a face. Point at one and see it on your clip before you take it. Stack them, limit them to a shape you draw, blend layers. Transitions have a length, a direction and a speed of their own.

**Follow things.** Draw a box around a face, a car or a number plate, and rustcut keeps it blurred, or lets a name, an emoji or a picture go along with it. Put a video on a wall, or turn a wide video into an upright one that keeps the person in view.

**Animate anything.** Keyframes with curves on nearly every value, ready-made animations, or press record and drag a clip around while the video plays. Bend the speed right on the clip, with smooth slow motion. Let things move with the music.

**Fix and mix the sound.** Take out noise, hum, clicks and wind, make a voice clearer or turn it into a robot. Record yourself with a teleprompter next to it. Find the beats and cut on them. There is a full mixer, up to 7.1, and loudness for YouTube and TV. Need a whoosh? Search Freesound right there, with a free key of your own, and copy the credits when you are done.

**Not only film.** 38 backgrounds and patterns, shapes, drawing by hand, 1,913 emoji, music visualisers, split screens, and 360° video.

**Export** to H.264, HEVC, AV1, GIF, MP3, WAV and FLAC, on the graphics card or the processor, at any size.

**Make it yours.** Use it in English or Russian, move every panel, build your own pages, change every shortcut, or take those of Premiere, Resolve, Final Cut, After Effects, Vegas or CapCut.

## What it can not do yet

Removing a background without a green screen, several cameras at once, templates and plugins. All of that is planned. The [roadmap](ROADMAP.md) says honestly what works, what works only half, and what does not. The newest things here can be a little ahead of the download.

Following things, captions from speech, 3D, the Mac version and some of the sound tools were hardly tried on real computers and real recordings so far. That is where your help counts most.

## Why

Editors that are easy keep moving the export behind a subscription. Editors that can do everything take weeks to learn. rustcut wants to be easy to start with and deep when you need it, and never ask for money. It is written from scratch and uses your graphics card for the picture.

## Install

**Windows 10 or 11:** get the `windows.zip` from the [releases](https://github.com/rustcut/rustcut/releases), unpack it into a folder of its own and start `rustcut.exe`. Keep the other files next to it. Windows may warn about an unknown publisher, because the program is not signed with a paid certificate.

**Linux** (glibc 2.28 or newer: Ubuntu 20.04, Debian 10, Fedora 29 and later): unpack the `linux.tar.gz` and start `rustcut`. Nothing has to be installed but the driver of your graphics card.

**Mac with an Apple chip (M1 or newer), macOS 11 or later:** get the `macos.tar.gz`, open it with a double click and drag `rustcut` into your Applications folder. Everything it needs is inside. rustcut is not signed with a paid Apple certificate, so macOS stops it the first time:

1. Start rustcut. macOS says that it could not check it. Click **Done**, not "Move to Trash".
2. Open the Apple menu, **System Settings**, **Privacy & Security**, and scroll down to **Security**. Click **Open Anyway** next to rustcut. The button is there for about an hour after step 1.
3. Confirm with **Open Anyway** and your password.

That is needed once, updates start without it. [Apple describes the same steps here.](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac)
The Mac version is new and was only tried on machines at GitHub so far, so please tell us how it goes on yours. There is none for Intel Macs yet.

rustcut looks for new versions on GitHub and asks before it installs one. Captions from speech need a model of 416 or 574 MB, which comes from huggingface.co once, after a click on a button that says so. If you search for sounds, your words go to freesound.org when you press Enter, and the sounds you listen to or add come from there. It contacts nothing else, and nothing you make ever leaves your computer. If you switch it on in the settings, your Discord profile says that you edit with rustcut and how long the video is, but no name and no picture of it.

## Is it safe?

You are right to ask that about a program from the internet that nobody has signed.

- **All of the code is here.** Read it, or build it yourself with one command, see below.
- **Windows says "unknown publisher"** because a certificate for signing costs money every year, and rustcut makes none. It says that about every new program without one. Some virus scanners guess in the same way. If yours names something, please [tell us](https://discord.gg/5M2BxscqTw) which scanner and which name.
- **Check that you have the file we made.** Every release has a `sha256.txt`. The long number in it has to be the same as the one your computer works out:

  Windows: `certutil -hashfile rustcut-VERSION-windows.zip SHA256`
  Linux: `sha256sum rustcut-VERSION-linux.tar.gz`
  Mac: `shasum -a 256 rustcut-VERSION-macos.tar.gz`

- **Updates are signed.** rustcut installs one only when it was signed with our key, which is on no website and no build machine.

Only take it from [the releases here](https://github.com/rustcut/rustcut/releases). We have no other download page.

## Help

Try it on your own footage and tell us [on Discord](https://discord.gg/5M2BxscqTw) or [here](https://github.com/rustcut/rustcut/issues) what broke, what felt odd, and what you miss. Never edited a video before? Then you see what we no longer see, so please do. Say which graphics card you have: AMD and NVIDIA work, we have not heard from anybody with Intel graphics yet.

To work on the code, start with [CONTRIBUTING.md](CONTRIBUTING.md). `cargo build --release` with a current stable Rust is all it takes, on Linux with the ALSA headers (`libasound2-dev`).

## Without the window

```
rustcut render project.rustcut out.mp4 --codec hevc --size 1920x1080 --fps 60
rustcut encoders
rustcut help
```

## Licence

rustcut is free software under the [GNU General Public License, version 3](LICENSE). You may use, study, share and change it. When you hand out a changed version, its source code has to be open under the same licence. The videos you make with it are yours.

ffmpeg does the reading and writing of files, as a separate program. It and the libraries inside keep their own licences, which come with every download. Speech is written down by [whisper.cpp](https://github.com/ggml-org/whisper.cpp) with the models Parakeet TDT 0.6B v3 by NVIDIA ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)) and Whisper by OpenAI (MIT).

Ferris the crab is by [Karen Rustad Tölva](https://rustacean.net), who gave it to the public domain. The scissors are ours. The film in the pictures is [Sintel](https://durian.blender.org), © Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).
