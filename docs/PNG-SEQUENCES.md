# Export a PNG sequence

In **Export → More → Format**, choose **PNG sequence, one file per frame**. Choose the parent folder and give the sequence a new folder name. Select **Everything** or **Marked range**, check the size and frame rate, then click **Export**. **Open folder** shows the finished pictures.

For several exports, use **Add to queue**. Give each sequence a distinct folder name. If the name is taken by the time the job starts, RustCut skips that sequence and reports the conflict.

From a terminal, give the path of a new folder under an existing one.

```sh
rustcut sequence project.rustcut "Take 1"
rustcut sequence project.rustcut "Take 2" --size 1920x1080 --fps 24000/1001 --software-decode
```

The command uses the project's marked range if present, otherwise the whole timeline. The end frame is excluded. Frame numbering starts at `frame-00000001.png` even for a marked range. Use the export frame rate when reading the sequence into another program. With no overrides, the command uses the project frame rate and canvas dimensions. As with other exports, odd dimensions round down to even pixels.

Each picture is an opaque 8-bit RGB PNG from the normal renderer. There is no sound, alpha channel, HDR, EXR, JPEG or image sequence import in this workflow. Use a separate audio export if needed. The ordinary `rustcut render project.rustcut still.png` command still writes just one picture.

RustCut refuses existing destinations, including empty folders. It writes the pictures in a separate folder beside the destination, checks the numbering and count, then renames that folder. **Cancel** in the export window removes the unfinished sequence. A forced shutdown can leave a `.rustcut-frames-…` folder. Allow space for every frame.

The Windows package needs its bundled FFmpeg with the PNG encoder and image2 muxer. Both are enabled in `tools/ffmpeg.sh`. On Windows, close programs holding the working folder open if the rename fails. In PowerShell, use `Start-Process -Wait` when a script must wait for the windowed executable to finish.
