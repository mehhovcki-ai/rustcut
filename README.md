<img src="assets/icon/rustcut.svg" width="96" align="right" alt="Ferris the crab with scissors for arms">

# rustcut

A video editor for Windows, Linux and Mac. It is free and it stays free: no watermark, no account, no "Pro" on the export button.

**[Download it](https://github.com/rustcut/rustcut/releases)** or [come say hi on Discord](https://discord.gg/5M2BxscqTw).

![Recorded in rustcut: a desert turns black and white, then into an old photo, then warm. A title is put into it, typed, and becomes gold. It stands in the sand and throws a shadow](docs/rustcut-moving.webp)

That is one take. Three looks, then a 3D title that stands in the sand of a filmed desert.

## Why

Editors that are easy keep putting things behind a subscription, up to the export. The ones that can do everything take weeks to learn. We got tired of both and started writing our own, from zero, in Rust.

## What you get

Cutting, titles, transitions, effects, colour, sound. You know what an editor does. These are the parts we like most:

<img src="docs/speech.webp" width="36%" align="right" hspace="16" vspace="10" alt="A caption under a picture of the desert">

**It writes your captions.** rustcut listens on your own computer, so nothing is uploaded and there is no limit. You correct the words in a list, and one style changes all of them. The word that is being said can light up.

<br clear="both">

<img src="docs/follow.webp" width="36%" align="left" hspace="16" vspace="10" alt="A box follows a face, and the face is blurred">

**A blurred face stays blurred.** Draw a box around it once and it is followed through the clip. A name, an emoji or another video can go along the same way. The same box also turns a wide video into an upright one and keeps the person in view.

<br clear="both">

<img src="docs/beat.webp" width="36%" align="right" hspace="16" vspace="10" alt="An animation set to listen to the kick drum">

**It hears the music.** Click one kick drum and it finds the others. Cut on them, or let a title jump on every one. There is a small equaliser for picking what it listens to.

<br clear="both">

<img src="docs/crabs/cry.png" height="26" alt=""> What it can not do yet: take away a background without a green screen, edit several cameras at once, templates, plugins. The [roadmap](ROADMAP.md) has the long list, with what is done and what is only half done.

<a id="install"></a>

## Install

**Windows:** unpack the `windows.zip` and start `rustcut.exe`.\
**Linux:** `sudo apt install ffmpeg`, unpack the `linux.tar.gz` and start `rustcut`.\
**Mac** with an M1 or newer: open the `macos.tar.gz` and drag rustcut into Applications.

Windows and macOS will both grumble at the first start, because we do not pay them for a certificate. [What to click, and how to check that the file is really ours](docs/INSTALL.md).

<a id="is-it-safe"></a>

## It is early

This is a beta. We know some of its bugs and you will find others. Your project saves itself, but do not start with the video that is due tomorrow.

When something breaks, or you search for a button for five minutes, [tell us](https://discord.gg/5M2BxscqTw). If you have never edited a video in your life, even better, you see what we stopped seeing. <img src="docs/crabs/love.png" height="26" alt="">

Want to do more? [CONTRIBUTING.md](CONTRIBUTING.md) has ideas with and without code.

<sub>[GPL-3.0](LICENSE), and your videos are yours. Built on [ffmpeg](https://ffmpeg.org) and [whisper.cpp](https://github.com/ggml-org/whisper.cpp), with the speech models Parakeet TDT 0.6B v3 by NVIDIA ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)) and Whisper by OpenAI (MIT). Ferris the crab is by [Karen Rustad Tölva](https://rustacean.net), the scissors are ours. The film is [Sintel](https://durian.blender.org), © Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).</sub>
