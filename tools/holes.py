#!/usr/bin/env python3
"""Asks osv.dev for known security holes in everything that rustcut ships: the crates in Cargo.lock, and what ffmpeg.sh and
speech.sh fetch. It sends only names, versions and commits of public libraries. Fails when there is one.
.github/workflows/holes.yml runs it every day, release.sh before it packs."""
import json, os, re, subprocess, sys, urllib.request
from concurrent.futures import ThreadPoolExecutor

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
    """`get NAME ADDRESS TAG`: C libraries are known by their commit"""
    return sorted(set(re.findall(r"\bget (\w+) (https://\S+\.git) (\S+)", script)))


def commit(of):
    name, url, tag = of
    out = subprocess.run(["git", "ls-remote", url, tag, tag + "^{}"], capture_output=True, text=True, timeout=60).stdout.split("\n")
    # the last line is the commit behind a tag that has a text of its own
    found = [l.split()[0] for l in out if l]
    return (f"{name} {tag}", {"commit": found[-1]}) if found else sys.exit(f"{name}: {url} has no {tag}")


def main():
    scripts = "".join(open(f"tools/{f}.sh").read() for f in ("ffmpeg", "speech"))
    with ThreadPoolExecutor(8) as pool:
        all = crates(open("Cargo.lock").read()) + list(pool.map(commit, sources(scripts)))
    assert len(all) > 300, "the lists are read wrongly"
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
