#!/bin/bash
# Sync this checkout to the build machine and run a command there, e.g.
#   tools/remote.sh cargo test
#   tools/remote.sh tools/shot.sh out.png
# Every checkout gets its own folder there, so worktrees do not disturb each other.
set -e
host=${RUSTCUT_HOST:-vpnbox}
# without a build machine of your own: RUSTCUT_HOST=here tools/check.sh
[ "$host" != here ] || { cd "$(dirname "$0")/.." && mkdir -p shots && exec bash -c "$*"; }
root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
name=$(basename "$root")

# one shared connection per checkout, the server refuses too many new ones at a time
ssh() {
    command ssh -o BatchMode=yes -o ControlMaster=auto -o ControlPersist=120 -o ControlPath="/tmp/rustcut-ssh-$name" -o ConnectionAttempts=5 "$@"
}
export RSYNC_RSH="ssh -o BatchMode=yes -o ControlPath=/tmp/rustcut-ssh-$name"
for try in 1 2 3 4 5; do ssh "$host" true 2>/dev/null && break; sleep $((try * 2)); done
ssh "$host" "mkdir -p ~/rustcut/trees/$name"
# What changed gets the time it arrives, not the time it was edited. Cargo skips files older than its last build,
# and an edit made while an earlier build still waits in the queue would be one.
rsync -a --no-times --checksum --delete --exclude /target --exclude .git --exclude /dist --exclude /shots --exclude /.claude "$root/" "$host:rustcut/trees/$name/"
code=0
ssh "$host" "cd ~/rustcut/trees/$name && mkdir -p shots && . tools/env.sh && renice -n 15 \$\$ >/dev/null && $*" || code=$?
rsync -a "$host:rustcut/trees/$name/shots" "$root/" 2>/dev/null || true
exit $code
