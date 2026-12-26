# Installing rustcut

**Windows 10 or 11:** get the `windows.zip` from the [releases](https://github.com/rustcut/rustcut/releases), unpack it into a folder of its own and start `rustcut.exe`. Keep the other files next to it. Windows may warn about an unknown publisher, because the program is not signed with a paid certificate.

**Linux** (glibc 2.28 or newer: Ubuntu 20.04, Debian 10, Fedora 29 and later): unpack the `linux.tar.gz` and start `rustcut`. Nothing has to be installed but the driver of your graphics card.

**Mac with an Apple chip (M1 or newer), macOS 11 or later:** get the `macos.tar.gz`, open it with a double click and drag `rustcut` into your Applications folder. Everything it needs is inside. rustcut is not signed with a paid Apple certificate, so macOS stops it the first time:

1. Start rustcut. macOS says that it could not check it. Click **Done**, not "Move to Trash".
2. Open the Apple menu, **System Settings**, **Privacy & Security**, and scroll down to **Security**. Click **Open Anyway** next to rustcut. The button is there for about an hour after step 1.
3. Confirm with **Open Anyway** and your password.

That is needed once, updates start without it. [Apple describes the same steps here.](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac)
The Mac version is new and was only tried on machines at GitHub so far, so please tell us how it goes on yours. There is none for Intel Macs yet.

## What it contacts

rustcut looks for new versions on GitHub and asks before it installs one. Captions from speech need a model of 416 or 574 MB, which comes from huggingface.co once, after a click on a button that says so. Taking away the background of a person needs one of 7.5 MB, which comes the same way from its authors at github.com. If you search for sounds, your words go to freesound.org when you press Enter, and the sounds you listen to or add come from there. It contacts nothing else, and nothing you make ever leaves your computer. If you switch it on in the settings, your Discord profile says that you edit with rustcut and how long the video is, but no name and no picture of it.

## Is it safe?

You are right to ask that about a program from the internet that nobody has signed.

- **All of the code is here.** Read it, or build it yourself with one command, see [CONTRIBUTING.md](../CONTRIBUTING.md).
- **Windows says "unknown publisher"** because a certificate for signing costs money every year, and rustcut makes none. It says that about every new program without one. Some virus scanners guess in the same way. If yours names something, please [tell us](https://discord.gg/5M2BxscqTw) which scanner and which name.
- **Check that you have the file we made.** Every release has a `sha256.txt`. The long number in it has to be the same as the one your computer works out:

  Windows: `certutil -hashfile rustcut-VERSION-windows.zip SHA256`
  Linux: `sha256sum rustcut-VERSION-linux.tar.gz`
  Mac: `shasum -a 256 rustcut-VERSION-macos.tar.gz`

- **Updates are signed.** rustcut installs one only when it was signed with our key, which is on no website and no build machine.

Only take it from [the releases here](https://github.com/rustcut/rustcut/releases). We have no other download page.

## Without the window

```
rustcut render project.rustcut out.mp4 --codec hevc --size 1920x1080 --fps 60
rustcut encoders
rustcut help
```
