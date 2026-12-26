#!/bin/bash
# Make assets/rnnoise.bin from the source of RNNoise 0.1: all weights of its network one after the other, a byte each.
set -e
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
get() { curl -sfL "https://raw.githubusercontent.com/xiph/rnnoise/v0.1/$1" -o "$tmp/$2"; }
get src/rnn_data.c data.c
get COPYING copying
python3 -I - "$tmp/data.c" assets/rnnoise.bin <<'P'
import re, struct, sys
arrays = re.findall(r"rnn_weight (\w+)\[(\d+)\] = \{(.*?)\};", open(sys.argv[1]).read(), re.S)
with open(sys.argv[2], "wb") as f:
    for name, count, text in arrays:
        numbers = [int(n) for n in text.replace("\n", " ").split(",") if n.strip()]
        assert len(numbers) == int(count), name
        f.write(struct.pack(f"{count}b", *numbers))
P
{ echo "Weights and method of RNNoise 0.1, https://github.com/xiph/rnnoise (assets/rnnoise.bin, src/audio/isolate.rs)"; echo; cat "$tmp/copying"; } > assets/RNNoise-LICENSE.txt
ls -l assets/rnnoise.bin
