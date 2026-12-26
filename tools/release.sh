#!/bin/bash
# Publish the version in Cargo.toml: build, sign, upload. Notes come from stdin, for example
#   tools/release.sh <<'X'
#   - What is new
#   Required: why nobody should stay on an older version     (only for security fixes, it makes rustcut ask everyone)
#   X
# The key signs here and never goes to the build machine. Without it no installed rustcut accepts an update,
# so keep a copy of it somewhere safe.
# minisign has to be 0.12, from 2.0 on it writes signatures that no rustcut out there can read.
set -e
cd "$(dirname "$0")/.."
key=${RUSTCUT_SIGN_KEY:-~/.config/rustcut-release/minisign.key}
repo=${RUSTCUT_RELEASE_REPO:-rustcut/rustcut}
host=${RUSTCUT_HOST:-vpnbox}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
public=$(tail -n 1 "${key%.key}.pub") # empty would be found everywhere
[ -n "$public" ] && grep -Fq "\"$public\"" src/update.rs || { echo "this key is not the one in src/update.rs"; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "commit your changes first"; exit 1; }
git fetch -q && [ "$(git rev-parse HEAD)" = "$(git rev-parse '@{u}')" ] || { echo "push first"; exit 1; }
tools/holes.py || { echo "a library has a known hole: take a newer one, or say in tools/holes.py why it does not matter"; exit 1; }
# Packing takes long, and what was packed and looked at before is what should go out: `tools/release.sh pack` does only that
dist="$host:rustcut/trees/$(basename "$PWD")/dist" commit=$(git rev-parse HEAD)
packed=$(ssh -n -o BatchMode=yes "$host" "cat ${dist#*:}/commit" 2> /dev/null || true)
[ "$packed" = "$commit" ] || tools/remote.sh "tools/package.sh && echo $commit > dist/commit" < /dev/null
[ "$1" != pack ] || exit 0
notes=$(cat)
# 0.2.0-alpha.1, -beta.1 and -staging.1 only go to people on those channels
early=; [[ $version == *-* ]] && early=--prerelease
rm -rf dist && mkdir dist
rsync -a -e "ssh -o ControlPath=/tmp/rustcut-ssh-$(basename "$PWD")" --include='*.zip' --include='*.tar.gz' --include=sha256.txt --exclude='*' "$dist/" dist/
cd dist
sha256sum -c sha256.txt
files=("rustcut-$version-windows.zip" "rustcut-$version-linux.tar.gz")
# GitHub built and tried the one for the Mac when this commit was pushed, see .github/workflows/mac.yml
export GH_TOKEN=$(gh auth token -u mehhovcki-ai)
id=$(gh run list -R "$repo" -w mac -c "$(git rev-parse HEAD)" -s success -L 1 --json databaseId --jq '.[0].databaseId // empty')
if [ -n "$id" ]; then
    gh run download "$id" -R "$repo" -n package -D mac
    (cd mac && sha256sum -c sha256-macos.txt) && mv "mac/rustcut-$version-macos.tar.gz" . && cat mac/sha256-macos.txt >> sha256.txt
    files+=("rustcut-$version-macos.tar.gz")
else
    echo "there is no Mac package of this commit, the release goes out without one"
fi
for f in "${files[@]}"; do minisign -S -W -s "$key" -m "$f" -t "rustcut $version" > /dev/null; done
gh release create "v$version" -R "$repo" --target "$(git rev-parse HEAD)" --title "rustcut $version" --notes "$notes" $early \
    "${files[@]}" "${files[@]/%/.minisig}" sha256.txt
cd .. && python3 -I tools/notify.py "$repo" "$version" "${files[@]}" <<< "$notes" || true # the release is out either way
