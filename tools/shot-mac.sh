#!/bin/bash
# Run a program on a Mac and take pictures of the whole screen, the counterpart of shot.sh:
#   tools/shot-mac.sh path/to/rustcut name [file to open] <<'X'
#   cliclick c:700,600
#   shot after-click
#   X
# Commands on stdin run once the window is up. Pictures land in shots/. Needs cliclick from Homebrew for the mouse.
exe=$1 name=$2 file=$3
steps=$(mktemp) out=$PWD/shots
mkdir -p "$out"
[ -t 0 ] || cat > "$steps"
shot() { screencapture -x "$out/$1.png" && sips -g pixelWidth -g pixelHeight "$out/$1.png" | tail -2 | xargs echo "$1:"; }
"$exe" ${file:+"$file"} 2> "$out/$name.log" &
pid=$!
sleep 8
. "$steps"
shot "$name"
if kill -0 $pid 2>/dev/null; then ps -o rss=,%cpu= -p $pid | xargs echo "memory in KB, cpu:"; kill $pid; else echo "the app is gone:"; fi
head -40 "$out/$name.log"
