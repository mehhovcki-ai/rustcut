#!/bin/bash
# The tests as a Windows program, with the small ffmpeg that ships. Runs on the build machine: tools/remote.sh tools/wine.sh
# With words behind it only the tests that have them in their name: tools/wine.sh captions export::
# Wine is not Windows: file locks, drivers and fonts differ, so GitHub has the last word. But a filter or an encoder that our
# ffmpeg lacks shows in minutes here, and not after a round there.
set -eo pipefail
cargo test --offline --no-run --target x86_64-pc-windows-gnullvm --target-dir target/win 2>&1 | grep -E '^(warning|error)|Executable' -A6 | tee target/win-build.log
exe=$(grep -oE '\([^)]+\.exe\)' target/win-build.log | tr -d '()' | head -1)
at=$(mktemp -d /tmp/rustcut-wine-XXXX)
trap 'rm -rf "$at"' EXIT
cp "$exe" "$at/tests.exe"
cp ~/rustcut/ffmpeg-small/bin/*.{exe,dll} "$at/"
export WINEDEBUG=-all WINEPREFIX=~/rustcut/wine WGPU_BACKEND=vulkan
here=$PWD
run() { # name, what goes to the test program
    local name=$1 code=0; shift
    (cd "$here" && timeout 570 xvfb-run -a wine "$at/tests.exe" "$@") > "$at/$name.log" 2>&1 || code=$?
    grep -aE 'panicked|FAILED|test result' -A3 "$at/$name.log" | grep -av '\.\.\. ok' || true
    [ $code = 0 ] || echo "$name FAILED, code $code"
    return $code
}
if [ $# -gt 0 ]; then run chosen "$@"; exit; fi
run files export:: media:: audio:: & a=$!
run pictures render::tests:: & b=$!
run rest --skip export:: --skip media:: --skip audio:: --skip render::tests:: & c=$!
bad=0
for job in $a $b $c; do wait $job || bad=1; done
exit $bad
