#!/bin/bash
# Make assets/FiraSans-*.ttf from the original fonts, needs python with fonttools:
#   pip install fonttools; tools/fonts.sh
# Latin, Cyrillic, Greek and punctuation stay, and the figures of one width take the place of the normal ones:
# egui can not switch font features on, and numbers in a video editor stand under each other or move.
set -e
cd "$(dirname "$0")/.."
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
from=https://raw.githubusercontent.com/google/fonts/main/ofl/firasans
for f in FiraSans-Regular.ttf FiraSans-Medium.ttf OFL.txt; do curl -sfL -o "$tmp/$f" "$from/$f"; done
cp "$tmp/OFL.txt" assets/FiraSans-OFL.txt
"${PYTHON:-python3}" -I - "$tmp" <<'P'
import sys
from fontTools import subset
from fontTools.ttLib import TTFont

for name in ["FiraSans-Regular.ttf", "FiraSans-Medium.ttf"]:
    f = TTFont(f"{sys.argv[1]}/{name}")
    gsub = f["GSUB"].table
    wide = {}
    for r in gsub.FeatureList.FeatureRecord:
        if r.FeatureTag == "tnum":
            for i in r.Feature.LookupListIndex:
                for t in gsub.LookupList.Lookup[i].SubTable:
                    wide.update(getattr(getattr(t, "ExtSubTable", t), "mapping", {}))
    for t in f["cmap"].tables:
        for c in list(t.cmap):
            if chr(c) in "0123456789:.,+-\u2212":
                t.cmap[c] = wide.get(t.cmap[c], t.cmap[c])
    o = subset.Options(layout_features=["kern", "mark", "mkmk", "ccmp", "locl"], hinting=False, name_IDs=[0, 1, 2, 13, 14])
    s = subset.Subsetter(o)
    s.populate(unicodes=subset.parse_unicodes(
        "20-7E,A0-17F,192,218-21B,2C6-2DD,384-3CE,400-45F,490-4FF,2009-2026,2030,2032-2033,2039-203A,2044,20A0-20BF,2116,2122,"
        "2190-2193,2212,221E,2248,2260,2264-2265"))
    s.subset(f)
    f.save(f"assets/{name}")
    cmap = f.getBestCmap()
    assert len({f["hmtx"][cmap[ord(d)]][0] for d in "0123456789"}) == 1
P
ls -l assets
