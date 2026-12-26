# Found a hole?

Please do not open a public issue for it. Use [Report a vulnerability](https://github.com/rustcut/rustcut/security/advisories/new) instead, only we can read that. What helps most: the version, the system, and a file or the steps that show it.

We repair the newest version of each channel. Where people are in danger the update is marked as required, and every rustcut that is open asks for it. Once it is out we say what it was, with your name if you like.

## What we count as one

rustcut opens files that other people made. A project, a video, a font, a LUT, a caption file or an update must never be able to

- run a program or write a file anywhere you did not choose,
- send anything to anybody, or make your computer log in somewhere,
- damage or lose your own work.

A file that only closes rustcut is a bug and belongs into the [issues](https://github.com/rustcut/rustcut/issues/new/choose).

ffmpeg reads the videos and has holes of its own now and then. We build it ourselves without network, and [tools/holes.py](tools/holes.py) asks every day whether something is known about it or any other library we ship.
