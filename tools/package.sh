#!/bin/bash
# Build both releases into dist/. Runs on the build machine: tools/remote.sh tools/package.sh
# Both get our own small ffmpeg next to the program.
set -eo pipefail
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ffmpeg=~/rustcut/ffmpeg-small # made by tools/ffmpeg.sh, the one for Linux by tools/ffmpeg.sh linux
speech=~/rustcut/speech-small # made by tools/speech.sh
[ -x "$speech/linux/rustcut-speech" ] && [ -f "$speech/windows/rustcut-speech.exe" ] || { echo "run tools/speech.sh first"; exit 1; }
[ -x "$ffmpeg-linux/bin/ffmpeg" ] && [ -f "$ffmpeg/bin/ffmpeg.exe" ] || { echo "run tools/ffmpeg.sh and tools/ffmpeg.sh linux first"; exit 1; }
export RUSTFLAGS="--remap-path-prefix=$HOME=" # or every program tells the folders of the build machine
(cargo build --locked --profile dist --target x86_64-pc-windows-gnullvm --target-dir target/win 2>&1 | grep -E '^error|Finished' -A9) &
windows=$!
# Linked for older systems than this one. zig does not look into the folders of this system, so libasound is handed to it, and
# may ask for the newer glibc it was made for: the one that runs is that of the other system
. tools/zig.sh
mkdir -p target/alsa && ln -sf "$(gcc -print-file-name=libasound.so)" target/alsa/
(CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=$zig/cc RUSTFLAGS="$RUSTFLAGS -L native=$PWD/target/alsa -C link-arg=-Wl,--allow-shlib-undefined" \
    cargo build --locked --profile dist --target x86_64-unknown-linux-gnu --target-dir target/linux 2>&1 | grep -E '^error|Finished' -A9) &
linux=$!
# a bare wait is content when a build failed, and then the program of the last version would be packed
failed=0
wait $windows || failed=1
wait $linux || failed=1
[ $failed = 0 ] || { echo "a build failed, nothing was packed"; exit 1; }
rm -rf dist; mkdir -p dist/rustcut-$version-windows dist/rustcut-$version-linux
w=dist/rustcut-$version-windows l=dist/rustcut-$version-linux
cp target/win/x86_64-pc-windows-gnullvm/dist/rustcut.exe "$ffmpeg"/bin/*.exe "$ffmpeg"/bin/*.dll $w/
cp target/linux/x86_64-unknown-linux-gnu/dist/rustcut "$ffmpeg-linux"/bin/{ffmpeg,ffprobe,*.so.*} $l/
fits_old 'lib(asound\.so\.2|(av|sw)[a-z]*\.so\.[0-9]+)' $l/*
cp "$ffmpeg/LICENSE.txt" $w/ffmpeg-license.txt
cp "$ffmpeg-linux/LICENSE.txt" $l/ffmpeg-license.txt
for d in $w $l; do cp tools/ffmpeg.sh $d/ffmpeg-build.txt; cp tools/gfxcapture.patch $d/; done
cat > $w/ffmpeg-readme.txt <<'T'
ffmpeg.exe, ffprobe.exe and the .dll files are separate programs that rustcut starts. They are ffmpeg 9.1
with x264, x265, SVT-AV1, dav1d, libvpx, zimg, LAME, libvpl and zlib, under the GPL version 3 in
ffmpeg-license.txt. The one change to them is gfxcapture.patch. ffmpeg-build.txt is the script that made them: it
has the address and version of every source and all options, and running it makes the same files again.
T
cat > $l/ffmpeg-readme.txt <<'T'
ffmpeg, ffprobe and the files that begin with libav and libsw are separate programs that rustcut starts. They are
ffmpeg 9.1 with x264, x265, SVT-AV1, dav1d, libvpx, zimg, LAME, libvpl, zlib, libxcb and libXau, under the GPL version 3
in ffmpeg-license.txt. All of it is unchanged but one line in x265, which its next version has as well. ffmpeg-build.txt
is the script that made them: it has the address and version of every source and all options, and running it with
ffmpeg-build-zig.txt beside it as zig.sh makes the same files again.

rustcut takes these before the ones of your system. If yours can do more with your graphics card, delete ffmpeg and
ffprobe from this folder, then rustcut uses yours.
T
cp tools/zig.sh $l/ffmpeg-build-zig.txt
for d in "$w windows" "$l linux"; do
    set -- $d
    cp -r "$speech/$2" "$1/speech"
    cp tools/speech.sh "$1/speech/build.txt"
    cp tools/speech/speech.cpp "$1/speech/"
    cat > "$1/speech/readme.txt" <<'T'
rustcut-speech is the program that rustcut starts to write down what is said. Its source is speech.cpp, under the GPL
version 3 like rustcut. The libraries beside it are whisper.cpp 1.9.6, unchanged, under the MIT licence in LICENSE.txt,
which is also the licence of the voice detection (Silero) that is built in. build.txt is the script that made all of it.

The models are not in this folder. rustcut fetches one when you ask for it: Parakeet TDT 0.6B v3 by NVIDIA
(CC BY 4.0, https://creativecommons.org/licenses/by/4.0/, converted and made smaller by the ggml authors), or
Whisper large v3 turbo by OpenAI (MIT licence).
T
done
for d in $w $l; do cat assets/*OFL.txt assets/*LICENSE.txt > $d/fonts-license.txt; done
for p in "x86_64-pc-windows-gnullvm $w" "x86_64-unknown-linux-gnu $l"; do
    set -- $p
    cp LICENSE "$2/LICENSE.txt"
    cargo metadata --format-version 1 --filter-platform "$1" 2>/dev/null | python3 -I tools/licences.py > "$2/licences.txt"
done
cd dist
python3 -I - <<'P'
import os, tarfile, zipfile
for d in sorted(os.listdir('.')):
    if d.endswith('windows'):
        with zipfile.ZipFile(d + '.zip', 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            for at, _, files in sorted(os.walk(d)):
                for f in sorted(files): z.write(f'{at}/{f}')
    elif d.endswith('linux'):
        with tarfile.open(d + '.tar.gz', 'w:gz') as t: t.add(d)
P
sha256sum *.zip *.tar.gz | tee sha256.txt; ls -la
