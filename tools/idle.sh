#!/bin/bash
# How much processor the window takes while nobody touches it. Runs on the build machine:
#   tools/remote.sh "tools/idle.sh [project]"
# It should be close to nothing. More than 5 % of one core means something asks to be drawn again and again.
set -e
cargo build 2>&1 | grep -E '^error' -A9 && exit 1
tmp=$(mktemp -d /tmp/rustcut-idle.XXXX); trap 'rm -rf "$tmp"' EXIT
if [ -n "$1" ]; then cp "$1" "$tmp/"; project=$tmp/$(basename "$1"); fi
export project tmp XDG_CONFIG_HOME=$tmp ALSA_CONFIG_PATH=/dev/null
cat > "$tmp/run" <<'R'
target/debug/rustcut $project 2> /dev/null &
pid=$!
# thumbnails, sound and proxies are made first
for i in $(seq 60); do sleep 1; pgrep -P $pid ffmpeg > /dev/null || { [ $i -gt 8 ] && break; }; done
used() { awk '{print $14 + $15}' /proc/$pid/stat; }
a=$(used); sleep 10; b=$(used)
kill $pid
echo "$(( (b - a) * 10 / $(getconf CLK_TCK) )) % of one core while idle"
[ $(( (b - a) * 10 / $(getconf CLK_TCK) )) -le 5 ]
R
timeout 90 xvfb-run -a -s "-screen 0 1600x900x24" bash "$tmp/run" < /dev/null
