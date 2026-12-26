#!/usr/bin/env python3
"""Let go of files over the window, as if they came from a file manager. For the scripts of tools/shot.sh:
  python3 tools/drop.py 700 600 film.mp4 film.srt
Speaks XDND, there is nothing else on the build machine that can."""
import ctypes as c, os, subprocess, sys, time, urllib.parse

x, y = int(sys.argv[1]), int(sys.argv[2])
uris = "".join("file://" + urllib.parse.quote(os.path.abspath(f)) + "\r\n" for f in sys.argv[3:]).encode()
target = int(subprocess.check_output(["xdotool", "search", "--onlyvisible", "--name", "rustcut"]).split()[-1])

X = c.CDLL("libX11.so.6")
L, P = c.c_ulong, c.c_void_p


class Message(c.Structure):
    _fields_ = [("type", c.c_int), ("serial", L), ("send", c.c_int), ("display", P), ("window", L), ("kind", L), ("format", c.c_int), ("data", c.c_long * 5)]


class Request(c.Structure):
    _fields_ = [("type", c.c_int), ("serial", L), ("send", c.c_int), ("display", P), ("owner", L), ("requestor", L), ("selection", L), ("target", L), ("property", L), ("time", L)]


class Notify(c.Structure):
    _fields_ = [("type", c.c_int), ("serial", L), ("send", c.c_int), ("display", P), ("requestor", L), ("selection", L), ("target", L), ("property", L), ("time", L)]


class Event(c.Union):
    _fields_ = [("type", c.c_int), ("message", Message), ("request", Request), ("notify", Notify), ("pad", c.c_long * 24)]


X.XOpenDisplay.restype, X.XDefaultRootWindow.restype = P, L
X.XDefaultRootWindow.argtypes = [P]
X.XCreateSimpleWindow.restype, X.XInternAtom.restype = L, L
X.XCreateSimpleWindow.argtypes = [P, L] + [c.c_int] * 2 + [c.c_uint] * 3 + [L] * 2
X.XInternAtom.argtypes = [P, c.c_char_p, c.c_int]
X.XSetSelectionOwner.argtypes = [P, L, L, L]
X.XSendEvent.argtypes = [P, L, c.c_int, c.c_long, P]
X.XChangeProperty.argtypes = [P, L, L, L, c.c_int, c.c_int, P, c.c_int]
X.XPending.argtypes = X.XFlush.argtypes = [P]
X.XNextEvent.argtypes = [P, P]

d = X.XOpenDisplay(None)
me = X.XCreateSimpleWindow(d, X.XDefaultRootWindow(d), 0, 0, 1, 1, 0, 0, 0)
atom = lambda name: X.XInternAtom(d, name.encode(), 0)
files, selection = atom("text/uri-list"), atom("XdndSelection")
X.XSetSelectionOwner(d, selection, me, 0)


def tell(kind, *data):
    e = Event()
    e.message = Message(33, 0, 1, d, target, atom(kind), 32, (c.c_long * 5)(me, *data, *[0] * (4 - len(data))))
    X.XSendEvent(d, target, 0, 0, c.byref(e))
    X.XFlush(d)


def answer(seconds):
    end, e = time.time() + seconds, Event()
    while time.time() < end:
        while X.XPending(d):
            X.XNextEvent(d, c.byref(e))
            if e.type == 30:  # it wants to know which files
                r = e.request
                X.XChangeProperty(d, r.requestor, r.property, r.target, 8, 0, uris, len(uris))
                n = Event()
                n.notify = Notify(31, 0, 1, d, r.requestor, r.selection, r.target, r.property, r.time)
                X.XSendEvent(d, r.requestor, 0, 0, c.byref(n))
                X.XFlush(d)
        time.sleep(0.02)


subprocess.run(["xdotool", "mousemove", str(x), str(y)])
tell("XdndEnter", 5 << 24, files)
for _ in range(3):
    tell("XdndPosition", 0, x << 16 | y, 0, atom("XdndActionCopy"))
    answer(0.3)
if "HOVER" in os.environ:  # a moment to take a picture
    answer(float(os.environ["HOVER"]))
tell("XdndDrop", 0, 0)
answer(1.0)
