"""Tell Discord about a release, called by release.sh: notify.py REPO VERSION < notes
The address of the webhook is a secret, everybody who has it can post. It stays in a file outside of the repository."""
import json, os, sys, urllib.request

repo, version = sys.argv[1:]
file = os.environ.get("RUSTCUT_WEBHOOK", os.path.expanduser("~/.config/rustcut-release/discord-webhook"))
if not os.path.exists(file):
    sys.exit(f"nobody told, there is no {file}")
page = f"https://github.com/{repo}/releases"
icon = f"https://raw.githubusercontent.com/{repo}/main/assets/icon/rustcut.png"
notes = sys.stdin.read().strip()
get = " · ".join(f"[{name}]({page}/download/v{version}/rustcut-{version}-{end})"
                 for name, end in [("Windows", "windows.zip"), ("Linux", "linux.tar.gz")])
early = version.partition("-")[2].partition(".")[0]
card = {
    "title": f"rustcut {version} is out",
    "url": f"{page}/tag/v{version}",
    "description": f"{notes[:3500]}\n\n{get}",
    "color": 0xF74C00,
    "thumbnail": {"url": icon},
}
if early:
    card["footer"] = {"text": f"An early version ({early}), there may be bugs"}
body = {"username": "rustcut", "avatar_url": icon, "embeds": [card], "allowed_mentions": {"parse": []}}
ask = urllib.request.Request(open(file).read().strip(), json.dumps(body).encode(), {"Content-Type": "application/json", "User-Agent": "rustcut-release"})
try:
    urllib.request.urlopen(ask, timeout=20).close()
except OSError as e:
    # never the address in the message
    sys.exit(f"the release is out, but Discord did not take the message: {getattr(e, 'code', type(e).__name__)}")
