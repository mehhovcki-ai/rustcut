#!/bin/bash
# Sync this checkout to the build machine and run a command there, e.g.
#   tools/remote.sh cargo test
#   tools/remote.sh tools/shot.sh out.png
# Every checkout gets its own folder there, so worktrees do not disturb each other.
set -e
host=${RUSTCUT_HOST:-vpnbox}
root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
name=$(basename "$root")
ssh -o BatchMode=yes "$host" "mkdir -p ~/rustcut/trees/$name"
rsync -a --delete --exclude /target --exclude .git --exclude /dist --exclude /shots --exclude /.claude "$root/" "$host:rustcut/trees/$name/"
code=0
ssh -o BatchMode=yes "$host" "cd ~/rustcut/trees/$name && mkdir -p shots && . tools/env.sh && nice $*" || code=$?
rsync -a "$host:rustcut/trees/$name/shots" "$root/" 2>/dev/null || true
exit $code
