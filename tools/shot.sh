#!/bin/bash
# Run the linux build in a virtual screen and take pictures of it. Runs on the build machine:
#   tools/remote.sh "tools/shot.sh name [project] <<'X'
#   xdotool mousemove 700 600 click 1
#   shot after-click
#   X"
# Commands on stdin run once the window is up. Pictures land in shots/.
# SIZE=1100x650 is the size of the window, SCALE=1.5 the size of the ui, SPEAK=ru its language.
# BUILT=1 skips the build, LONG=200 gives it more seconds than 90. FIRST=1 is the first start of all, without settings, in the language of the system.
set -e
name=$1 project=$2
[ -n "$BUILT" ] || { cargo build 2>&1 | grep -E '^error' -A9 && exit 1; }
# projects save themselves, so work on a copy
tmp=$(mktemp -d /tmp/rustcut-shot.XXXX); trap 'rm -rf "$tmp"' EXIT
if [ -n "$project" ]; then mkdir "$tmp/project"; cp "$project" "$tmp/project/"; project=$tmp/project/$(basename "$project"); fi
steps=$tmp/steps; : > "$steps"; [ -t 0 ] || cat > "$steps"
size=${SIZE:-1600x900}
[ -z "$FIRST" ] || export LANG=${SPEAK:-en}_XX.UTF-8
[ -n "$FIRST" ] || mkdir -p "$tmp/config/rustcut"; [ -n "$FIRST" ] || echo "{\"ui_scale\": ${SCALE:-1}, \"language\": \"${SPEAK:-en}\"}" > "$tmp/config/rustcut/settings.json"
export project name steps size XDG_CONFIG_HOME=$tmp/config ALSA_CONFIG_PATH=/dev/null
cat > "$steps.run" <<'R'
shot() { import -window root "shots/$1.png"; echo "shots/$1.png"; }
target/debug/rustcut $project 2> shots/log.txt &
pid=$!
for i in $(seq 100); do xdotool search --onlyvisible --name rustcut >/dev/null 2>&1 && break; sleep 0.1; done
win=$(xdotool search --onlyvisible --name rustcut | tail -1)
xdotool windowmove $win 0 0 windowsize $win ${size/x/ }
sleep 0.5; xdotool windowfocus $win
sleep 1.5
. "$steps"
shot "$name"
kill $pid 2>/dev/null || echo "the app is gone:"
grep -vE 'XIO|xkb|alsa|ALSA' shots/log.txt | head -20
R
timeout ${LONG:-90} xvfb-run -a -s "-screen 0 ${size}x24" bash "$steps.run" < /dev/null
