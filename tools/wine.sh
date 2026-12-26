#!/bin/bash
# Tests of files and exports as a Windows program, with the small ffmpeg that ships: tools/remote.sh tools/wine.sh
# With words behind it other tests, by their names: tools/wine.sh captions model::tests::files
# A filter or an encoder that our ffmpeg lacks shows here in minutes, and not after a round at GitHub. Wine is not Windows, file
# locks, drivers and fonts differ, and pictures take too long. GitHub has the last word.
set -eo pipefail
cargo test --offline --no-run --target x86_64-pc-windows-gnullvm --target-dir target/win 2>&1 | grep -E '^(warning|error)|Executable' -A6 | tee target/win-build.log
exe=$(grep -oE '\([^)]+\.exe\)' target/win-build.log | tr -d '()' | head -1)
at=$(mktemp -d /tmp/rustcut-wine-XXXX)
trap 'rm -rf "$at"' EXIT
cp "$exe" "$at/tests.exe"
cp ~/rustcut/ffmpeg-small/bin/*.{exe,dll} "$at/"
export WINEDEBUG=-all WINEPREFIX=~/rustcut/wine WGPU_BACKEND=vulkan
[ $# -gt 0 ] || set -- export:: media::
code=0
timeout 900 xvfb-run -a wine "$at/tests.exe" "$@" > "$at/log" 2>&1 || code=$?
grep -aE '^thread|FAILED|test result' -A4 "$at/log" | grep -av '\.\.\. ok' || tail -3 "$at/log"
exit $code
