#!/bin/bash
# Who works on what: every worktree with its task, how far it is, and the files it changes that others change too.
cd "$(dirname "$0")/.."
declare -A who
while read -r dir; do
    branch=$(git -C "$dir" symbolic-ref --short HEAD 2>/dev/null) || continue
    [ "$branch" = main ] && continue
    base=$(git merge-base main "$branch")
    files=$( (git diff --name-only "$base" "$branch"; git -C "$dir" status --porcelain | cut -c4- | sed 's/.* -> //') | sort -u)
    echo "$branch: $(git config "branch.$branch.description" || echo 'no description')"
    echo "    $(git rev-list --count "main..$branch") commits ahead, $(git rev-list --count "$branch..main") behind main, last: $(git log -1 --format='%s, %cr' "$branch")"
    echo "    $(echo "$files" | grep -c .) files: $(echo "$files" | grep -E '^(src|tools)/' | sed -E 's,^src/,,' | cut -d/ -f1,2 | sort | uniq -c | sort -rn | head -8 | awk '{printf "%s (%s)  ", $2, $1}')"
    for f in $files; do who[$f]+="${branch##*-} "; done
done < <(git worktree list --porcelain | sed -n 's/^worktree //p')
echo "changed by more than one:"
for f in "${!who[@]}"; do [ "$(wc -w <<< "${who[$f]}")" -gt 1 ] && echo "    $f: ${who[$f]}"; done | sort
