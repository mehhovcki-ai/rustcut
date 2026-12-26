"""Collect the licences of all libraries inside rustcut into one file. Runs in tools/package.sh:
cargo metadata --format-version 1 --filter-platform TARGET | python3 -I tools/licences.py > licences.txt
Stops when a library has a licence that is not known to fit the GPL version 3."""
import json, os, re, sys

FITS = {"MIT", "MIT-0", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD", "Unlicense",
        "CC0-1.0", "BSL-1.0", "MPL-2.0", "Unicode-3.0", "Unicode-DFS-2016", "OFL-1.1", "Ubuntu-font-1.0", "LGPL-2.1-or-later", "NCSA", "bzip2-1.0.6"}
data = json.load(sys.stdin)
root = data["resolve"]["root"]
nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
# only what ends up in the program, not what builds or tests it
inside, todo = set(), [root]
while todo:
    i = todo.pop()
    if i in inside:
        continue
    inside.add(i)
    todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]


def fits(expression):
    e = expression.replace("/", " OR ")
    # "A AND (B OR C)": every part has to offer one that fits
    parts = re.split(r"\s+AND\s+(?![^()]*\))", e)
    return all(any(x.strip("() ") in FITS for x in re.split(r"\s+OR\s+", p.strip())) for p in parts)


texts, bad, none = {}, [], []
for p in sorted((p for p in data["packages"] if p["id"] in inside and p["id"] != root), key=lambda p: p["name"]):
    name, licence = f'{p["name"]} {p["version"]}', p["license"] or ""
    if licence and not fits(licence):
        bad.append(f"{name}: {licence}")
    folder = os.path.dirname(p["manifest_path"])
    files = sorted(f for f in os.listdir(folder) if re.match(r"(?i)(licen[sc]e|copying|notice|unlicense)", f) and os.path.isfile(os.path.join(folder, f)))
    # egui embeds these fonts, but their notices live next to the fonts, below the crate root.
    if p["name"] == "epaint_default_fonts":
        files.extend("fonts/" + f for f in ("Hack-Regular.txt", "UFL.txt", "OFL.txt", "emoji-icon-font-mit-license.txt"))
    found = [open(os.path.join(folder, f), encoding="utf-8", errors="replace").read().strip() for f in files]
    if not found:
        none.append(f"{name}: {licence or 'see its page'}, {p['repository'] or ''}")
    for t in found:
        texts.setdefault(re.sub(r"\s+", " ", t), (t, []))[1].append(name)
if bad:
    sys.exit("these licences have to be looked at first:\n" + "\n".join(bad))
print("rustcut is free software under the GNU General Public License version 3, see LICENSE.txt.")
print("Source code: https://github.com/rustcut/rustcut\n\nIt contains the libraries below, each under its own licence.")
print("\nWithout a licence file of their own:\n" + "\n".join(none))
for text, names in sorted(texts.values(), key=lambda t: t[1][0]):
    print("\n" + "=" * 100 + "\n" + ", ".join(names) + "\n" + "=" * 100 + "\n\n" + text)
