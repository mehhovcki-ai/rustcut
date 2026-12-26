#!/bin/bash
# Build rustcut.app and pack it into dist/. Runs on a Mac with Rust, after tools/ffmpeg.sh:
#   tools/package-mac.sh
# It is signed without an Apple account ("ad hoc"), so a Mac asks before the first start, docs/INSTALL.md says what to click.
set -eo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=11.0 COPYFILE_DISABLE=1
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ffmpeg=~/rustcut/ffmpeg-small
system=macos; [ "$(uname -m)" = arm64 ] || system=macos-intel # the names src/update.rs looks for
cargo build --profile dist
name=rustcut-$version-$system
rm -rf dist
app=dist/$name/rustcut.app/Contents
mkdir -p $app/MacOS $app/Resources
speech=~/rustcut/speech-small/macos # made by tools/speech.sh
cp target/dist/rustcut "$ffmpeg"/bin/* "$speech/rustcut-speech" $app/MacOS/
cp "$speech/LICENSE.txt" $app/Resources/speech-license.txt
cp tools/speech.sh $app/Resources/speech-build.txt
cp tools/speech/speech.cpp $app/Resources/
cat > $app/Resources/speech-readme.txt <<'T'
rustcut-speech is the program that rustcut starts to write down what is said. Its source is speech.cpp, under the GPL
version 3 like rustcut. Inside are whisper.cpp 1.9.6 and the voice detection Silero, unchanged, under the MIT licence in
speech-license.txt. speech-build.txt is the script that made it.

The models are not in here. rustcut fetches one when you ask for it: Parakeet TDT 0.6B v3 by NVIDIA
(CC BY 4.0, https://creativecommons.org/licenses/by/4.0/, converted and made smaller by the ggml authors), or
Whisper large v3 turbo by OpenAI (MIT licence).
T
cp assets/rustcut.icns $app/Resources/
cp LICENSE $app/Resources/LICENSE.txt
cp "$ffmpeg/LICENSE.txt" $app/Resources/ffmpeg-license.txt
cp tools/ffmpeg.sh $app/Resources/ffmpeg-build.txt
cp tools/gfxcapture.patch $app/Resources/
cat > $app/Resources/ffmpeg-readme.txt <<'T'
ffmpeg, ffprobe and the .dylib files next to rustcut are separate programs that it starts. They are ffmpeg 9.1
with x264, x265, SVT-AV1, dav1d, libvpx, zimg and LAME, under the GPL version 3 in ffmpeg-license.txt.
The one change to them is gfxcapture.patch, for Windows only. ffmpeg-build.txt is the script that made them: it has the
address and version of every source and all options, and running it makes the same files again.
T
cat assets/*OFL.txt assets/*LICENSE.txt > $app/Resources/fonts-license.txt
cargo metadata --format-version 1 --filter-platform "$(uname -m | sed s/arm64/aarch64/)-apple-darwin" 2>/dev/null | python3 -I tools/licences.py > $app/Resources/licences.txt
cat > $app/Info.plist <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>io.github.rustcut</string>
    <key>CFBundleName</key><string>rustcut</string>
    <key>CFBundleDisplayName</key><string>rustcut</string>
    <key>CFBundleExecutable</key><string>rustcut</string>
    <key>CFBundleIconFile</key><string>rustcut</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>${version%%-*}</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.video</string>
    <key>NSHumanReadableCopyright</key><string>Free software under the GNU General Public License, version 3</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSMicrophoneUsageDescription</key><string>rustcut records your voice when you press Record. The recording stays on this Mac.</string>
    <key>UTExportedTypeDeclarations</key>
    <array><dict>
        <key>UTTypeIdentifier</key><string>io.github.rustcut.project</string>
        <key>UTTypeDescription</key><string>rustcut project</string>
        <key>UTTypeConformsTo</key><array><string>public.data</string><string>public.content</string></array>
        <key>UTTypeTagSpecification</key><dict><key>public.filename-extension</key><array><string>rustcut</string></array></dict>
    </dict></array>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>rustcut project</string>
            <key>CFBundleTypeRole</key><string>Editor</string>
            <key>LSHandlerRank</key><string>Owner</string>
            <key>LSItemContentTypes</key><array><string>io.github.rustcut.project</string></array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key><string>Video, sound or picture</string>
            <key>CFBundleTypeRole</key><string>Viewer</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>LSItemContentTypes</key><array><string>public.movie</string><string>public.audio</string><string>public.image</string></array>
        </dict>
    </array>
</dict>
</plist>
P
plutil -lint -s $app/Info.plist
# from the inside out, the last one seals everything
codesign --force --sign - $app/MacOS/*.dylib $app/MacOS/ffmpeg $app/MacOS/ffprobe $app/MacOS/rustcut-speech
codesign --force --sign - dist/$name/rustcut.app
codesign --verify --deep --strict dist/$name/rustcut.app
# nothing but what comes with macOS, or it only works where Homebrew is
if otool -L $app/MacOS/* | grep -E '^\s' | grep -vE '^\s+(/usr/lib/|/System/Library/|@loader_path/)'; then echo "these are not on other Macs"; exit 1; fi
cd dist
# a tar.gz keeps links and rights, and src/update.rs opens the same kind on Linux
tar --no-mac-metadata --uid 0 --gid 0 --uname root --gname wheel -czf $name.tar.gz $name
shasum -a 256 $name.tar.gz | tee sha256-$system.txt
ls -la $name.tar.gz $name/rustcut.app/Contents/MacOS
