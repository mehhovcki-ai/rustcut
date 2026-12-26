#!/usr/bin/env python3
"""Stands in for freesound.org while trying the window: made up sounds, no key needed but "wrong", "limit" and "down" say so.
    python3 tools/freesound.py 8033 &     then RUSTCUT_FREESOUND=http://127.0.0.1:8033 tools/shot.sh ...
Only builds for development listen to that variable. Every question is printed."""
import json, subprocess, sys, time, urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

port = int(sys.argv[1])
home = f"http://127.0.0.1:{port}"
CC = "https://creativecommons.org/"
LICENCES = [CC + "publicdomain/zero/1.0/", CC + "licenses/by/4.0/", CC + "licenses/by/3.0/", CC + "licenses/by-nc/4.0/", CC + "licenses/sampling+/1.0/"]
NAMES = ["{} fast 01.wav", "{}", "Very long name of a {} that somebody recorded in the garden behind the house at night.aiff", "{} שלום עולם", "big-{}-cinematic",
         "soft {}", "{} reverse", "{}_Zażółć.flac", "metal {} 3", "{}es, many"]
PEOPLE = ["alice", "a_very_long_name_of_a_person_1987", "bob", "Zoë"]

def sound(i, word):
    secs = [0.4, 1.7, 3.2, 12.5, 65, 754][i % 6]
    return {"id": 1000 + i, "name": NAMES[i % len(NAMES)].format(word), "username": PEOPLE[i % 4], "license": LICENCES[i % 5], "duration": secs,
            "previews": {f"preview-{q}-{t}": f"{home}/data/previews/{1000 + i}_{q}.{t}" for q in ("hq", "lq") for t in ("ogg", "mp3")},
            "images": {"waveform_m": f"{home}/data/displays/{1000 + i}_wave_M.png"}}

def make(args, kind):
    return subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", *args, "-f", kind, "-"], capture_output=True).stdout

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        q = {k: v[0] for k, v in urllib.parse.parse_qs(url.query).items()}
        key = self.headers.get("Authorization", "")
        print(url.path, q, "with a key" if key else "", flush=True)
        if url.path.startswith("/apiv2/search"):
            if "wrong" in key: return self.say(401, b"{}")
            if "limit" in key: return self.say(429, b"{}")
            if "down" in key: return self.say(503, b"{}")
            time.sleep(0.4)
            page, word = int(q.get("page", 1)), q.get("query", "like it")
            nothing = word == "nothing"
            all = [] if nothing else [sound(i, word) for i in range(70)]
            if "license:" in q.get("filter", ""): all = [s for s in all if "/zero/" in s["license"] or "/by/" in s["license"]]
            if "[0 TO 2]" in q.get("filter", ""): all = [s for s in all if s["duration"] <= 2]
            part = all[(page - 1) * 30:page * 30]
            return self.say(200, json.dumps({"count": len(all) * 417, "next": home if page * 30 < len(all) else None, "results": part}).encode())
        i = int(url.path.rsplit("/", 1)[1].split("_")[0]) - 1000
        if url.path.endswith(".png"):
            wedge = [f"70*exp(-X/{20 + i})", f"30*abs(sin(X/{5 + i}))", "34*exp(-pow((X-60)/30,2))"][i % 3]
            return self.say(200, make([f"color=black:s=120x71:d=1,format=rgb24,geq=r='if(lt(abs(Y-35),{wedge}),200,0)':g='if(lt(abs(Y-35),{wedge}),X,0)':b=0", "-frames:v", "1", "-c:v", "png"], "image2pipe"))
        time.sleep(0.6)
        secs = min(sound(i, "")["duration"], 65)
        self.say(200, make([f"sine={300 + 40 * i}:d={secs}", "-af", f"volume=4,afade=out:st={secs - 0.3}:d=0.3"], "wav"))
    def say(self, number, body):
        self.send_response(number)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
