#!/bin/bash
# Build both releases into dist/. Runs on the build machine: tools/remote.sh tools/package.sh
# Windows gets ffmpeg next to the exe. Linux uses the ffmpeg of the system.
set -eo pipefail
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ffmpeg=~/rustcut/ffmpeg-small # made by tools/ffmpeg.sh
cargo build --locked --quiet --profile dist --target x86_64-pc-windows-gnullvm --target-dir target/win &
windows=$!
cargo build --locked --quiet --profile dist &
linux=$!
# A bare wait succeeds even when a build failed, leaving the last version in target/.
failed=0
wait "$windows" || failed=1
wait "$linux" || failed=1
[ "$failed" = 0 ] || exit 1
rm -rf dist; mkdir -p dist/rustcut-$version-windows dist/rustcut-$version-linux
w=dist/rustcut-$version-windows l=dist/rustcut-$version-linux
for exe in target/win/x86_64-pc-windows-gnullvm/dist/rustcut.exe "$ffmpeg/bin/ffmpeg.exe" "$ffmpeg/bin/ffprobe.exe"; do
    [ -s "$exe" ] || { echo "Missing or empty $exe" >&2; exit 1; }
    cp "$exe" "$w/"
done
# Check the ABI names that these two programs actually import, including after an ffmpeg upgrade.
dump=$(command -v llvm-objdump || command -v x86_64-w64-mingw32-objdump || command -v objdump) || {
    echo "Install llvm-objdump or MinGW objdump to check the Windows package" >&2
    exit 1
}
imports=$(LC_ALL=C "$dump" -p "$w"/ff*.exe | awk '/DLL Name:/ {print tolower($3)}' | sort -u)
for lib in avcodec avdevice avfilter avformat avutil swresample swscale; do
    set -- "$ffmpeg/bin/$lib"-*.dll
    expected=$(grep -E "^$lib-[0-9]+\\.dll$" <<< "$imports" || true)
    if [ "$#" != 1 ] || [ ! -s "$1" ] || [ "${1##*/}" != "$expected" ]; then
        echo "Expected one matching $lib DLL in $ffmpeg/bin, imports: $expected" >&2
        exit 1
    fi
done
cp "$ffmpeg"/bin/*.dll "$w/"
for file in "$w"/*.exe "$w"/*.dll; do
    LC_ALL=C "$dump" -f "$file" | grep -Eq 'file format (pei|coff)-x86-64$' || { echo "Expected a 64-bit Windows binary: $file" >&2; exit 1; }
done
cp "$ffmpeg/LICENSE.txt" $w/ffmpeg-license.txt
cp tools/ffmpeg.sh $w/ffmpeg-build.txt
cat > $w/ffmpeg-readme.txt <<'T'
rustcut starts ffmpeg.exe and ffprobe.exe as separate programs. They need the DLLs in this folder.
The Windows build uses FFmpeg 9.1 with x264, x265, SVT-AV1, dav1d, libvpx, zimg, LAME, libvpl and zlib.
See ffmpeg-license.txt for the GNU General Public License version 3 and ffmpeg-build.txt for the
source locations and build options.
T
cp target/dist/rustcut $l/
for d in $w $l; do cat assets/*OFL.txt assets/*LICENSE.txt > $d/fonts-license.txt; done
for p in "x86_64-pc-windows-gnullvm $w" "x86_64-unknown-linux-gnu $l"; do
    set -- $p
    cp LICENSE "$2/LICENSE.txt"
    cargo metadata --locked --format-version 1 --filter-platform "$1" | python3 -I tools/licences.py > "$2/licences.txt"
done
cd dist
python3 -I - <<'P'
import os, tarfile, zipfile
for d in sorted(os.listdir('.')):
    if d.endswith('windows'):
        with zipfile.ZipFile(d + '.zip', 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            for f in sorted(os.listdir(d)): z.write(f'{d}/{f}')
    elif d.endswith('linux'):
        with tarfile.open(d + '.tar.gz', 'w:gz') as t: t.add(d)
P
sha256sum *.zip *.tar.gz | tee sha256.txt; ls -la
