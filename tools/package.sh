#!/bin/bash
# Build both releases into dist/. Runs on the build machine: tools/remote.sh tools/package.sh
# Windows gets ffmpeg next to the exe. Linux uses the ffmpeg of the system.
set -e
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ffmpeg=~/rustcut/ffmpeg-win/x
(cargo build --release --target x86_64-pc-windows-gnullvm --target-dir target/win 2>&1 | grep -E '^error|Finished' -A9) &
(cargo build --release 2>&1 | grep -E '^error|Finished' -A9) &
wait
rm -rf dist; mkdir -p dist/rustcut-$version-windows dist/rustcut-$version-linux
w=dist/rustcut-$version-windows l=dist/rustcut-$version-linux
cp target/win/x86_64-pc-windows-gnullvm/release/rustcut.exe "$ffmpeg/ffmpeg.exe" "$ffmpeg/ffprobe.exe" $w/
cp "$ffmpeg/LICENSE.txt" $w/ffmpeg-license.txt
cat > $w/ffmpeg-readme.txt <<'T'
ffmpeg.exe and ffprobe.exe are separate programs that rustcut starts. They are the unchanged
"ffmpeg-n9.1-latest-win64-gpl-9.1" build from https://github.com/BtbN/FFmpeg-Builds, under the
GPL version 3 in ffmpeg-license.txt. Source code: https://ffmpeg.org and the page above.
T
cp target/release/rustcut $l/
cd dist
python3 -I - <<'P'
import os, tarfile, zipfile
for d in sorted(os.listdir('.')):
    if d.endswith('windows'):
        with zipfile.ZipFile(d + '.zip', 'w', zipfile.ZIP_DEFLATED, compresslevel=6) as z:
            for f in sorted(os.listdir(d)): z.write(f'{d}/{f}')
    elif d.endswith('linux'):
        with tarfile.open(d + '.tar.gz', 'w:gz') as t: t.add(d)
P
sha256sum *.zip *.tar.gz | tee sha256.txt; ls -la
