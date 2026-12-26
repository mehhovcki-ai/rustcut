# Handing out and merging work

For whoever coordinates. The others can skip it.

## Before

- Sort by what depends on what. The foundation goes first, alone, small, and is merged before others build on it.
- Cut by files, not by ideas: two people in one file cost more than they bring. `tools/status.sh` shows who changes what.
- At most seven at once, the build machine runs six builds at a time. Look at `vmstat`, not at the load: that counts the neighbours too, and once half of the machine lay idle behind it.
- Give every branch a description, `tools/status.sh` shows it: `git config branch.NAME.description "speed ramps, slow motion"`.

## A good brief has

1. **The feature and why it matters,** in the owner's words where there are any.
2. **What is there already,** with file names, and what others are doing at the same moment.
3. **What it must do,** as a list one can tick, including the odd cases that come to your mind.
4. **How you will know it works:** tests with numbers, and what to look at in the window.
5. **Which files are theirs,** and what they may touch elsewhere.
6. **What to report:** branch, what was seen working, measurements, what was not tried, edits elsewhere.

General rules do not belong in it, they are in CLAUDE.md and docs/START.md. The definitions in `.claude/agents` point there.

## Merging

1. Read the diff outside their own files, and the riskiest part inside.
2. `tools/merge.sh BRANCH`: two branches can each be right and not fit together, so it compiles the result before there is a commit of it. Then `tools/check.sh`, then use the feature yourself in the window. Reports are written in good faith and still miss things: half of all merges needed a small fix.
3. Do what the report leaves for you, or hand it out. Nothing stays only in a report.
4. Tell the others what changed for them.
5. Update ROADMAP.md truthfully, remove the worktree and its folder on the build machine.

## When something fails

- **Open the line that panicked before you say what is wrong.** "Index out of bounds" in a test of picture and sound was passed on as "there is no sound". Line 66 read the picture, and only the test was wrong.
- A failure that goes away when it runs again is a bug nobody has understood yet. Write it down with everything that is known, and see to it that the next time leaves more behind.
- What a person found and the tests did not is worth two repairs: the bug, and a test that looks at that kind of thing in general.

## Releasing

Check every merge at once and not only before a release: `tools/try-windows.sh` builds the tests here and lets twelve Windows machines at GitHub run them, that takes about seven minutes. A release is a commit that is green already: version in Cargo.toml, push main to it, then `tools/release.sh` with the notes. It builds, signs, uploads and tells the Discord channel (`tools/notify.py`, the webhook is a secret and lives next to the signing key). A version like `0.2.0-beta.1` goes only to people on that channel or a wilder one. A line `Required: reason` makes every installed copy ask, only for real security fixes. Nobody waits for the Mac (`mac.yml`, `gh workflow run mac.yml --ref BRANCH`): its package goes into the same release when it is green. Which machines it runs on says the variable `MAC_RUNNER` of the repository, without it those of GitHub.
