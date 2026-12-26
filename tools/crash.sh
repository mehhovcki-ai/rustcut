#!/bin/bash
# Kill the editor in the middle of work and look at what is left. Runs on the build machine:
#   tools/remote.sh "tools/crash.sh ~/rustcut/media/demo.rustcut"
set -e
project=$1
cargo build 2>&1 | grep -E '^error' -A9 && exit 1
export work=$(mktemp -d) ALSA_CONFIG_PATH=/dev/null
export XDG_CONFIG_HOME=$work/config
trap 'rm -rf "$work"' EXIT
cp "$project" "$work/p.rustcut"
cat > "$work/run" <<'R'
open() {
    target/debug/rustcut "$@" 2>/dev/null &
    pid=$!
    for i in $(seq 100); do win=$(xdotool search --all --onlyvisible --pid $pid --name rustcut 2>/dev/null | tail -1); [ -n "$win" ] && break; sleep 0.1; done
    xdotool windowmove $win 0 0 windowsize $win 1600 900
    sleep 0.5; xdotool windowfocus $win; sleep 1.5
}
texts() { grep -o '"Text":' "$1" 2>/dev/null | wc -l; }
check() { if [ "$2" = "$3" ]; then echo "ok: $1"; else echo "WRONG: $1: $2 instead of $3"; fi; }
shot() { import -window root "shots/$1.png"; }
drafts=$XDG_CONFIG_HOME/rustcut/autosave

# a project with a file: what was added two seconds before the kill is in it
before=$(texts "$work/p.rustcut")
open "$work/p.rustcut"
xdotool key ctrl+t; sleep 2
kill -9 $pid; wait $pid 2>/dev/null || true
check "saved itself before the kill" $(texts "$work/p.rustcut") $((before + 1))
check "the version from before is a backup" "$(cat "$XDG_CONFIG_HOME"/rustcut/backups/p/*.rustcut | grep -o '"Text":' | wc -l)" $before

# a project without a name: a draft, offered at the next start
open; xdotool key ctrl+t; sleep 2
kill -9 $pid; wait $pid 2>/dev/null || true
check "a draft is left" $(ls $drafts/*.json | wc -l) 1
open; first=$pid
shot crash-offer
open; shot crash-second-window
check "a second window does not offer the same draft" $(ls $drafts/*.json | wc -l) 1
kill -9 $pid; wait $pid 2>/dev/null || true
xdotool windowfocus $(xdotool search --all --onlyvisible --pid $first --name rustcut | tail -1)
sleep 0.5; xdotool mousemove 290 232 click 1; sleep 2
shot crash-restored
check "the draft lives on in the new window" "$(cat $drafts/*.json | grep -o '"Text":' | wc -l)" 1
kill -9 $first; wait $first 2>/dev/null || true
check "killed again, still there" "$(cat $drafts/*.json | grep -o '"Text":' | wc -l)" 1

# changes that never pause, killed at a random moment: at most the last five seconds are gone, the file is whole
for round in 1 2 3; do
    open "$work/p.rustcut"
    xdotool key Escape; sleep 0.3 # the draft can wait
    was=$(texts "$work/p.rustcut")
    for n in $(seq $((22 + RANDOM % 8))); do xdotool key ctrl+t; sleep 0.27; done
    kill -9 $pid; wait $pid 2>/dev/null || true
    python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$work/p.rustcut" || echo "WRONG: broken file"
    now=$(texts "$work/p.rustcut")
    check "round $round: $((now - was)) of $n changes were saved" $((now - was > 0 && n - (now - was) <= 19)) 1
done
R
timeout 100 xvfb-run -a -s '-screen 0 1600x900x24' bash "$work/run" < /dev/null
