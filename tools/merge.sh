#!/bin/bash
# tools/merge.sh BRANCH: merge it, and take it back when the two do not fit together. Git only sees lines that touch, not a name
# that both have added or a function that one of them has changed. The tests come after that: tools/check.sh
set -e
cd "$(dirname "$0")/.."
[ -z "$(git status --porcelain)" ] || { echo "commit your changes first"; exit 1; }
git merge --no-ff --no-commit "$1" || { git diff --name-only --diff-filter=U; echo "solve these, then: git commit, or git merge --abort"; exit 1; }
[ -f "$(git rev-parse --git-path MERGE_HEAD)" ] || exit 0 # nothing new in it
trap 'git merge --abort; exit 1' INT TERM HUP
if python3 tools/lang.py check && tools/remote.sh "cargo fmt --check > /dev/null || { echo 'run cargo fmt'; exit 1; }; ! RUSTCUT_FIRST=1 cargo check --tests --locked 2>&1 | grep -E '^(error|warning)' -A9"; then
    git commit -q --no-edit && git log --oneline -1
else
    git merge --abort && echo "taken back, $1 does not fit"
    exit 1
fi
