#!/bin/bash
# Translations, formatting and all tests on the build machine. Fails when anything does: tools/check.sh && git commit ...
set -o pipefail
cd "$(dirname "$0")/.."
python3 tools/lang.py check || exit 1
tools/remote.sh "set -o pipefail; cargo fmt --check > /dev/null || { echo 'run cargo fmt'; exit 1; }; cargo metadata --locked --format-version 1 > /dev/null || { echo 'commit Cargo.lock, a release needs it'; exit 1; }; timeout 900 bash -c 'cargo test' 2>&1 | { grep -E '^error|panicked|left:|right:|result:|FAILED' -A9 || true; }"
