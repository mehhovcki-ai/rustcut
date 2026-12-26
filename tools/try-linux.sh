#!/bin/bash
# All tests of this commit on seven Linux machines at GitHub, free for a public repository, so that the build machine keeps its
# room for building. Waits and says what failed. Whatever is pushed is public: repairs of holes do not go this way.
set -e
cd "$(dirname "$0")/.."
[ -z "$(git status --porcelain)" ] || { echo "commit first, unfinished work is fine"; exit 1; }
export GH_TOKEN=$(gh auth token -u mehhovcki-ai)
repo=rustcut/rustcut commit=$(git rev-parse HEAD)
git push -q -f origin "HEAD:refs/heads/ci-linux-$(basename "$PWD")" 2>&1 | grep -v '^remote' || true
run=
for i in $(seq 20); do
    run=$(gh run list -R $repo -w pull.yml -c "$commit" -L 1 --json databaseId -q '.[0].databaseId // empty')
    [ -z "$run" ] || break
    sleep 3
done
[ -n "$run" ] || { echo "no run began, is .github/workflows/pull.yml in this branch?"; exit 1; }
echo "https://github.com/$repo/actions/runs/$run"
until [ "$(gh run view -R $repo "$run" --json status -q .status)" = completed ]; do sleep 15; done
gh run view -R $repo "$run" --json jobs -q '.jobs[]|"\(.name): \(.conclusion)"'
[ "$(gh run view -R $repo "$run" --json conclusion -q .conclusion)" != success ] || exit 0
gh run view -R $repo "$run" --log-failed | cut -f3- | sed 's/^[0-9TZ:.-]* //' | grep -E "^error|^warning|panicked|FAILED|left:|right:|Diff in" -A6 | head -80
exit 1
