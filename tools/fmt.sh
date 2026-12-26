#!/bin/bash
# cargo fmt for this checkout: runs on the build machine and brings back what it changed. It works where it lies, so it can not
# reach another checkout, and a file that was edited meanwhile is left alone.
set -e
cd "$(dirname "$0")/.."
mine=$(find src build.rs -name '*.rs' -print0 | xargs -0 md5sum)
tools/remote.sh "cp -r --parents \$(find src build.rs -name '*.rs') \$(rm -rf target/fmt; mkdir -p target/fmt; echo target/fmt); cargo fmt; for f in \$(cd target/fmt; find . -name '*.rs'); do cmp -s \$f target/fmt/\$f || { echo \"=== \${f#./}\"; base64 -w0 \$f; echo; }; done; rm -rf target/fmt" |
    while read -r mark file && read -r text; do
        if grep -qF "$(md5sum "$file")" <<< "$mine"; then base64 -d <<< "$text" > "$file" && echo "$file"; else echo "$file was edited meanwhile, run this again"; fi
    done
