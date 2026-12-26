#!/bin/bash
# Try the finished package on a Mac the way a person gets it: unpacked somewhere else, without Homebrew's ffmpeg,
# started by the Finder. Pictures land in shots/. Needs cliclick for the mouse and minisign 0.12 for the update.
#   tools/try-mac.sh dist/rustcut-VERSION-macos.tar.gz [target/debug/rustcut]
# With a debug build it also lets that one update itself to the package.
set -eo pipefail
package=$(cd "$(dirname "$1")" && pwd)/$(basename "$1") old=${2:+$PWD/$2}
out=$PWD/shots; mkdir -p "$out"
# Places are counted in the window, below its title bar. Keys come from the system, those of cliclick do not all arrive.
place_of() { osascript -e 'tell application "System Events" to get position of window 1 of process "rustcut"' | tr -d ' '; }
mouse() { # what, x, y, for example: mouse c 95 21
    local at=$(place_of)
    /opt/homebrew/bin/cliclick -w 60 "$1:$((${at%,*} + $2)),$((${at#*,} + 32 + $3))"
}
press() { osascript -e "tell application \"System Events\" to key code $1"; sleep 0.7; }
esc=53 enter=36
sign=$(command -v minisign || true)
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
if command -v ffmpeg; then echo "there is still an ffmpeg here"; exit 1; fi
shot() { screencapture -x "$out/$1.png"; echo "picture: $1"; }
cmd() { osascript -e "tell application \"System Events\" to keystroke \"$1\" using command down"; }
# macOS asks about the microphone when sound is played on a device that has an input too. The question lies over our window
no_microphone() {
    osascript -e 'tell application "System Events" to tell process "UserNotificationCenter" to click (first button of window 1 whose name starts with "Don")' > /dev/null 2>&1 \
        && echo "ASKED FOR THE MICROPHONE, nobody has pressed Record" || true
}
runs() { pgrep -f "$app/Contents/MacOS/rustcut" > /dev/null; }
gone() { for i in $(seq 20); do runs || { echo "it closed"; return; }; sleep 0.5; done; shot still-there; echo "it did not close: $1"; exit 1; }
trap 'shot at-the-end' EXIT

place="$HOME/try it"; mkdir -p "$place" "$HOME/Movies"
tar -xzf "$package" -C "$place"
app=$(echo "$place"/rustcut-*/rustcut.app)
echo "== signature"
codesign --verify --deep --strict --verbose=2 "$app"
spctl --assess --verbose "$app" || echo "(as expected, there is no Apple certificate)"
in=$app/Contents/MacOS
"$in/ffmpeg" -v error -y -f lavfi -i testsrc2=s=1920x1080:r=30:d=8 -f lavfi -i sine=440:d=8 -c:v libx264 -pix_fmt yuv420p -c:a aac "$HOME/Movies/first film.mp4"
"$in/ffmpeg" -v error -y -f lavfi -i mandelbrot=s=1280x720:r=25 -t 4 -c:v libx264 -pix_fmt yuv420p "$HOME/Movies/second.mp4"

echo "== a video opened with it"
open -a "$app" "$HOME/Movies/first film.mp4"; sleep 9; runs; no_microphone; shot 1-video
mouse c 95 21; sleep 1; shot 2-menu; press $esc
/opt/homebrew/bin/cliclick kd:ctrl; mouse c 400 740; /opt/homebrew/bin/cliclick ku:ctrl; sleep 1; shot 3-ctrl-click; press $esc
cmd i; sleep 3; shot 4-import; press $esc; sleep 1
open -a "$app" "$HOME/Movies/second.mp4"; sleep 3; shot 5-second-video

echo "== a file dragged from the Finder onto the timeline"
osascript > /dev/null <<'X'
tell application "Finder"
    activate
    open folder "Movies" of home
    set current view of front window to list view
    set toolbar visible of front window to false
    set bounds of front window to {20, 60, 460, 300}
end tell
X
sleep 2; at=$(place_of) x=${at%,*} y=${at#*,}
c=/opt/homebrew/bin/cliclick
$c dd:90,135; for i in 1 2 3 4 5 6 7 8 9 10; do $c "dm:$((90 + (x + 800) * i / 10)),$((135 + (y + 580) * i / 10))"; sleep 0.15; done
sleep 1; shot 6-dragged; $c "du:$((90 + x + 800)),$((135 + y + 580))"; sleep 3; shot 6-dropped
osascript -e 'tell application "Finder" to close every window' -e 'tell application "rustcut" to activate'; sleep 1

echo "== Cmd+Q asks, the project has no name yet"
cmd q; sleep 2; runs; shot 7-quit
press $enter; gone "Cmd+Q, after a name was given"
project=$(ls "$HOME"/Movies/*.rustcut)
echo "saved: $(basename "$project")"

echo "== a double click on the project"
open "$project"; sleep 7; runs; shot 8-project
cmd w; gone "Cmd+W"
ls "$HOME/Library/Application Support/rustcut" "$HOME/Library/Caches/rustcut"
[ ! -e "$HOME/.config/rustcut" ] && [ ! -e "$HOME/.cache/rustcut" ]

echo "== exports"
"$in/rustcut" encoders
for c in h264 hevc; do
    "$in/rustcut" render "$project" "$place/$c.mp4" --codec $c
    "$in/ffprobe" -v error -show_entries stream=codec_name,codec_tag_string,width,height,pix_fmt,color_space,color_range,nb_frames,bit_rate,has_b_frames:format=duration -of compact "$place/$c.mp4"
done
"$in/rustcut" check

[ "$old" ] || exit 0
echo "== it updates itself"
cd "$place"; mkdir new shelf apps
name=$(basename "$(dirname "$app")") system=${name##*-}
mv "$(dirname "$app")" "new/rustcut-9.9.9-$system"
tar -czf "shelf/rustcut-9.9.9-$system.tar.gz" -C new "rustcut-9.9.9-$system"
cp -R "new/rustcut-9.9.9-$system/rustcut.app" "apps/my rustcut.app"
app="$place/apps/my rustcut.app"
cp "$old" "$app/Contents/MacOS/rustcut"; codesign --force --sign - "$app"
"$sign" -G -W -p key.pub -s key.sec > /dev/null
"$sign" -S -W -s key.sec -m "shelf/rustcut-9.9.9-$system.tar.gz" > /dev/null
[ -s "shelf/rustcut-9.9.9-$system.tar.gz.minisig" ]
url="file://${place// /%20}/shelf/rustcut-9.9.9-$system.tar.gz"
cat > list.json <<J
[{"tag_name": "v9.9.9", "draft": false, "body": "- Made for this test", "assets": [
  {"name": "rustcut-9.9.9-$system.tar.gz", "size": $(stat -f %z shelf/*.gz), "browser_download_url": "$url"},
  {"name": "rustcut-9.9.9-$system.tar.gz.minisig", "size": 1, "browser_download_url": "$url.minisig"}]}]
J
open -a "$app" --env "RUSTCUT_RELEASES=file://${place// /%20}/list.json" --env "RUSTCUT_KEY=$(tail -1 key.pub)" "$project"
sleep 10; first=$(pgrep -f "$app/Contents/MacOS/rustcut"); no_microphone; shot 9-update
# "Update and restart" stands in the middle, and the window is as large as the screen lets it be
size=$(osascript -e 'tell application "System Events" to get size of window 1 of process "rustcut"' | tr -d ' ')
mouse c $((${size%,*} / 2 - 153)) $(((${size#*,} - 28) / 2 + 15)); sleep 6; shot 9-restart
for i in $(seq 30); do second=$(pgrep -f "$app/Contents/MacOS/rustcut" || true); [ "$second" ] && [ "$second" != "$first" ] && break; sleep 1; done
sleep 6; shot 10-updated
cmp "$app/Contents/MacOS/rustcut" "new/rustcut-9.9.9-$system/rustcut.app/Contents/MacOS/rustcut"
codesign --verify --deep --strict "$app"
[ "$second" != "$first" ] && runs && echo "the new one runs, and is called what the old one was"
ls -A apps
no_microphone # to macOS the updated one is another program, and it asks again
cmd q; gone "Cmd+Q with everything saved"
