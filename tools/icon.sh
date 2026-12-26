#!/bin/bash
# Make the pictures of the mark from assets/icon/*.svg, needs chromium and python with pillow. Commit what it writes.
# rustcut.svg is for 48 pixels and up, small.svg for less, bar.svg is the small one without its ground. ferris.png is the large one
# without it, for the example that effects are shown on.
set -e
cd "$(dirname "$0")/../assets"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
draw() { # svg, pixels
    local svg=$PWD/icon/$1.svg name=${1##*/}
    [[ $1 != /* ]] || svg=$1.svg
    echo "<body style='margin:0'><img src='$svg' width=$2 style='display:block'>" >"$tmp/p.html"
    # chromium has a smallest window, so the picture is cut out below
    chromium --headless --no-sandbox --disable-gpu --hide-scrollbars --allow-file-access-from-files --window-size=1100,1200 \
        --default-background-color=00000000 --screenshot="$tmp/$name-$2.png" "$tmp/p.html" >/dev/null 2>&1
}
for s in 16 24 32; do draw small $s; done
for s in 48 64 256; do draw rustcut $s; done
draw bar 52
sed -E 's/<rect[^>]*rx="104"[^>]*>//' icon/rustcut.svg > "$tmp/ferris.svg"
draw "$tmp/ferris" 236
# A Mac wants room around the icon, its own rounding, and big pictures
sed 's/viewBox="0 0 512 512"/viewBox="-62 -62 636 636"/; s/rx="104"/rx="115"/' icon/rustcut.svg > "$tmp/mac.svg"
sed 's/viewBox="0 0 512 512"/viewBox="-62 -62 636 636"/; s/rx="104"/rx="115"/' icon/small.svg > "$tmp/mac-small.svg"
for s in 16 32; do draw "$tmp/mac-small" $s; done
for s in 64 128 256 512 1024; do draw "$tmp/mac" $s; done
"${PYTHON:-python3}" -I - "$tmp" <<'P'
import sys
from PIL import Image

def get(name, s):
    return Image.open(f"{sys.argv[1]}/{name}-{s}.png").convert("RGBA").crop((0, 0, s, s))

all = [get("small" if s < 48 else "rustcut", s) for s in (16, 24, 32, 48, 64, 256)]
all[-1].save("rustcut.ico", sizes=[i.size for i in all], append_images=all[:-1])
all[-1].save("icon/rustcut.png", optimize=True)
get("bar", 52).save("icon/bar.png", optimize=True)
get("ferris", 236).save("icon/ferris.png", optimize=True)
mac = [get("mac-small" if s < 48 else "mac", s) for s in (16, 32, 64, 128, 256, 512, 1024)]
mac[-1].save("rustcut.icns", append_images=mac[:-1])
P
