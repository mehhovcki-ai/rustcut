#!/bin/bash
# Get assets/Twemoji.ttf and make assets/emoji.txt, the list of all emoji with their names and what people search for:
#   tools/emoji.sh
# The font has the pictures of Twemoji as layers of plain colours (COLR version 0), which cosmic-text draws at any size.
# Later versions of COLR have gradients and are not drawn by it, fonts with small pictures get blurry and are five times as large.
# The pictures are CC-BY 4.0 and the lists are under the Unicode licence, both go with the GPL version 3.
set -e
cd "$(dirname "$0")/.."
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
get() { curl -sfL -A "Mozilla/5.0" -o "$tmp/$1" "$2"; }
get font.ttf "https://github.com/reupen/colour-fonts/releases/download/twemoji%402.2.0/twemoji-colrv0.ttf"
echo "27206253cc9bc3bb597eb4815a216a9ad31ec45acbdbce7388dee8176890decd  $tmp/font.ttf" | sha256sum -c --quiet
get test.txt https://www.unicode.org/Public/17.0.0/emoji/emoji-test.txt
get en.xml https://raw.githubusercontent.com/unicode-org/cldr/release-48/common/annotations/en.xml
get cc.txt https://creativecommons.org/licenses/by/4.0/legalcode.txt
get unicode.txt https://www.unicode.org/license.txt
cp "$tmp/font.ttf" assets/Twemoji.ttf
{ echo "Emoji: Twemoji by Twitter, Inc and other contributors, https://github.com/jdecked/twemoji, CC-BY 4.0."
  echo "Built as a font by https://github.com/reupen/colour-fonts, unchanged here."; echo; cat "$tmp/cc.txt"; } > assets/Twemoji-LICENSE.txt
{ echo "Names of emoji:"; echo; cat "$tmp/unicode.txt"; } > assets/Unicode-LICENSE.txt
python3 -I - "$tmp" <<'P'
import re, sys
import xml.etree.ElementTree as X
words = {a.get("cp"): a.text for a in X.parse(f"{sys.argv[1]}/en.xml").iter("annotation") if a.get("type") != "tts"}
skin = [chr(c) for c in range(0x1F3FB, 0x1F400)]
all, group = [], ""
for line in open(f"{sys.argv[1]}/test.txt", encoding="utf-8"):
    if line.startswith("# group: "):
        group = line[9:].strip()
    m = re.match(r"([0-9A-F ]+?)\s*; fully-qualified\s*# \S+ E[\d.]+ (.*)", line)
    if m:
        all.append(("".join(chr(int(c, 16)) for c in m[1].split()), m[2], group))
there = {a[0] for a in all}
# in this order the groups are what people look for first
out, last = [], None
for e, name, group in all:
    if any(s in e for s in skin):
        continue
    if group != last:
        out.append("# " + group)
        last = group
    # those that come in skin colours: the colour stands behind the first sign
    tone = e[0] + skin[0] + e[1:].removeprefix("\ufe0f") in there
    also = words.get(e, words.get(e.replace("\ufe0f", ""), "")).replace(" | ", " ")
    also = " ".join(dict.fromkeys(w for w in also.lower().split() if w not in name.lower().split()))
    out.append("\t".join([e, name + ("*" if tone else ""), also]))
open("assets/emoji.txt", "w", encoding="utf-8").write("\n".join(out) + "\n")
print(len([o for o in out if o[0] != "#"]), "emoji")
P
ls -l assets
