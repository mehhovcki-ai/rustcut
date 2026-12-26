#!/usr/bin/env python3
"""Asks osv.dev for known security holes in everything that rustcut ships: the crates in Cargo.lock, and what ffmpeg.sh and
speech.sh fetch. It sends only names, versions and commits of public libraries. Fails when there is one.
.github/workflows/holes.yml runs it every day, release.sh before it packs."""
import json, os, re, sys, urllib.request

os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
# Looked at, and why it does not matter to us: "ID": "reason"
FINE = {
    "CVE-2026-150756": "whisper-server with a bad offset, we ship no server and speech.cpp never sets one",
}


def ask(path, body=None):
    data = body and json.dumps(body).encode()
    r = urllib.request.Request("https://api.osv.dev/v1/" + path, data, {"Content-Type": "application/json"})
    return json.load(urllib.request.urlopen(r, timeout=40))


def crates(lock):
    found = re.findall(r'name = "([^"]+)"\nversion = "([^"]+)"\nsource = "registry', lock)
    return [(f"{n} {v}", {"package": {"name": n, "ecosystem": "crates.io"}, "version": v}) for n, v in found]


def sources(script):
    """`get NAME ADDRESS TAG COMMIT`: C libraries are known by their commit"""
    found = set(re.findall(r"\bget (\w+) https://\S+\.git (\S+) ([0-9a-f]{40})\b", script))
    return [(f"{name} {tag}", {"commit": commit}) for name, tag, commit in sorted(found)]


def main():
    scripts = "".join(open(f"tools/{f}.sh").read() for f in ("ffmpeg", "speech"))
    c = sources(scripts)
    all = crates(open("Cargo.lock").read()) + c
    assert len(all) > 300 and len(c) > 15, "the lists are read wrongly"
    answers = ask("querybatch", {"queries": [q for _, q in all]})["results"]
    bad = 0
    for (name, _), a in zip(all, answers, strict=True):
        for v in a.get("vulns", []):
            d = ask("vulns/" + v["id"])
            # "unmaintained" and the like are no holes
            only_said = any(x.get("database_specific", {}).get("informational") for x in d.get("affected", []))
            why = FINE.get(v["id"]) or (only_said and "a notice, no hole")
            bad += not why
            print(f"{'     ' if why else 'HOLE '}{name}: {v['id']} {d.get('summary') or d.get('details', '')[:150]!r}{f' ({why})' if why else ''}")
    print(f"{len(all)} libraries, {bad} known holes")
    sys.exit(bad > 0)


if __name__ == "__main__":
    main()
