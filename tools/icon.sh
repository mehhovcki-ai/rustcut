#!/bin/bash
# Make the pictures of the mark from assets/icon/*.svg, needs chromium and python with pillow. Commit what it writes.
# rustcut.svg is for 48 pixels and up, small.svg for less, bar.svg is the small one without its ground.
set -e
cd "$(dirname "$0")/../assets"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
draw() { # svg, pixels
    echo "<body style='margin:0'><img src='$PWD/icon/$1.svg' width=$2 style='display:block'>" >"$tmp/p.html"
    # chromium has a smallest window, so the picture is cut out below
    chromium --headless --no-sandbox --disable-gpu --hide-scrollbars --allow-file-access-from-files --window-size=600,600 \
        --default-background-color=00000000 --screenshot="$tmp/$1-$2.png" "$tmp/p.html" >/dev/null 2>&1
}
for s in 16 24 32; do draw small $s; done
for s in 48 64 256; do draw rustcut $s; done
draw bar 52
"${PYTHON:-python3}" -I - "$tmp" <<'P'
import sys
from PIL import Image

def get(name, s):
    return Image.open(f"{sys.argv[1]}/{name}-{s}.png").convert("RGBA").crop((0, 0, s, s))

all = [get("small" if s < 48 else "rustcut", s) for s in (16, 24, 32, 48, 64, 256)]
all[-1].save("rustcut.ico", sizes=[i.size for i in all], append_images=all[:-1])
all[-1].save("icon/rustcut.png", optimize=True)
get("bar", 52).save("icon/bar.png", optimize=True)
P
