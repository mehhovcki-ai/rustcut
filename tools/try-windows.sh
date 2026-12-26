#!/bin/bash
# All tests of this commit on Windows: built on the build machine, run by twelve machines at GitHub. Says where to look.
set -eo pipefail
cd "$(dirname "$0")/.."
repo=${RUSTCUT_RELEASE_REPO:-rustcut/rustcut} name=$(basename "$PWD")
export GH_TOKEN=$(gh auth token -u mehhovcki-ai)
[ -z "$(git status --porcelain)" ] || { echo "commit your changes first"; exit 1; }
commit=$(git rev-parse HEAD) file=tests-${commit:0:12}.zip
tools/remote.sh 'export RUSTFLAGS="--remap-path-prefix=$HOME="
    exe=$(cargo test --locked --no-run --target x86_64-pc-windows-gnullvm --target-dir target/wintest 2>&1 | tee /dev/stderr | sed -n "s/.*Executable.*(\(.*\))/\1/p")
    d=target/wintest/tests; rm -rf $d && mkdir $d && llvm-strip -o $d/tests.exe "$exe" && cd $d && python3 -I -m zipfile -c tests.zip tests.exe
    ! strings -n 8 tests.exe | grep -m 3 "$HOME" && ls -la' 2>&1 | grep -vE '^ +(Compiling|Fresh)'
dir=$(mktemp -d); trap 'rm -rf "$dir"' EXIT
scp -q "${RUSTCUT_HOST:-vpnbox}:rustcut/trees/$name/target/wintest/tests/tests.zip" "$dir/$file"
gh release view tests -R "$repo" > /dev/null 2>&1 || gh release create tests -R "$repo" --prerelease --title "Files for the checks" \
    --notes "Test programs for the checks at GitHub, not for people. The editor is in the other releases."
for old in $(gh release view tests -R "$repo" --json assets -q '.assets[].name' | head -n -3); do gh release delete-asset tests "$old" -R "$repo" -y; done
gh release upload tests "$dir/$file" -R "$repo" --clobber
git push -q -f origin "$commit:refs/heads/ci"
gh workflow run tests.yml -R "$repo" --ref ci -f program="$file"
echo "started for ${commit:0:7}: https://github.com/$repo/actions/workflows/tests.yml"
