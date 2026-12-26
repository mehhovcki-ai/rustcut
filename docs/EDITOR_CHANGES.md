# Trying the editor changes

Use a copy of a project when trying this branch. Projects saved with the new controls can include data that an older build does not understand. Keep the originals and avoid saving a new project from an earlier build.

## Make a short cut

1. Drag a clip into an empty project or choose **File > Copy from camera card**. The card tool copies supported media to an existing, separate destination folder, rereads each file to compare its CRC32 checksum and imports the verified copies. Cancelling leaves completed files in place. Keep the originals. In the media library, give the file a bin, tags, rating or notes. The built-in filters can find missing and unused files. Duplicate detection compares file contents in the background. Two different encodes of the same shot count as different files.
2. Press **Ctrl+Shift+P**, enter **Add text** and press **Enter**. Press **Ctrl+Z** to undo. The command palette searches registered actions, including ones with no shortcut. Use **Ctrl+Alt+F** to jump to a clip, text or marker.
3. Select a clip near an edit and press **Alt+L**. Move the cut while the editor repeats the surrounding two seconds on each side. Pause to leave review. Your export range stays in place. Press **Alt+Down** to switch between recorded takes.
4. Use **Tools > Timeline report** to locate repeated source ranges and continuous cuts. Choose **Compare versions** and keep a snapshot before editing or choose another version of this project. The report compares clip IDs and track positions. Matching two unrelated projects can give misleading results.
5. Under **Tools > Macros**, record timeline commands, finish the recording, move the playhead and replay. A replay is one undo step. The macro stays in the current editor session. File operations, typing and pointer drags are omitted.
6. Use **File > Collect project and media** to make a portable directory with a project and a Media folder. Move them together. The used-only option includes alternate takes and transition guides across all timelines. Allow room for complete source files.

### Timelines and shots

- Select unlocked clips and choose **Timelines > Make compound clip**. Choose **Edit inside**, make a change, then use the same menu to return to **Main**. Copies normally share the edit. Choose **Make independent** before changing only one copy. **Take apart** discards effects and transforms on the outer clip.
- Choose **New timeline** for another edit. Open an existing timeline by name or use **Add clip** beside it to insert it in the current one. A timeline cannot contain itself. The export window uses the current timeline. The command-line renderer uses Main.
- Select an ungrouped video clip and choose **Tools > Find scene changes**. Review the two sides of each suggested cut before adding markers or splitting the clip. This tool looks for hard cuts in a constant-speed original, including reverse playback. Flashes, dissolves and very short shots may need manual edits.

## Preview and sound

- In **Settings > Playback**, try **Adaptive preview** or **Low memory mode**. At 1× speed, Adaptive preview can reduce resolution when the playhead skips frames and restores the requested size on pause. Low memory mode limits playback to 360p and the recent-frame cache to 96 MiB. Both preserve export resolution.
- At 29.97 or 59.94 fps, turn on **Drop-frame timecode** in Playback. This changes time labels. The actual frame count stays the same.
- Turn on **Sound while moving the playhead** for short samples as you drag. Choose **Tools > Teleprompter** to rehearse or follow a script during recording. The script is saved in the project.
- **Settings > Storage** lets you select the parent of a dedicated cache directory. Restart to switch. Existing files are left in the original location.
- Use the **View** menu below the preview for approximate vertical safe zones. Check the target app before posting, since device controls and the length of the description affect coverage.

### Repairing and lining up sound

Select **Repair distortion** in the sound cleanup controls to estimate clipped peaks. Adjust the repair while monitoring levels. Leave headroom for peaks to rise and keep the original recording. Long periods of distortion cannot be reconstructed this way.

Use **Tools > Line up by sound** with overlapping recordings. A continuous recorder can bridge two takes with no direct overlap. Repeating or very short material can be ambiguous. Check the alignment at the beginning and end before trimming.

To fill a gap in speech, right-click the gap or use **Tools > Fill with the quiet of the room**. The editor generates a sound file from the surrounding material and places it in the gap. A marked range can also be filled. Listen to the result before keeping it.

In the mixer ducking controls, use **Focus on speech** and select the voice tracks. Adjust the threshold and hold. Sustained sounds in the voice range can also trigger it.

## Captions

Ordinary titles have keyframeable line spacing from 50% to 300%. The legacy default is 120%.

From **View > Workspaces > Captions** or **Text > Captions**, import a UTF-8 SRT, WebVTT or ASS file. The editor keeps plain cue text and timing. Advanced styling, karaoke and positioning do not round-trip. Keep the source subtitle file.

Use the track selector to narrow the list. Edit the text or split, merge or shift cues. **Tools** includes literal replacement, reading warnings and track-wide styling. Check the preview after retiming and use Undo to restore the previous edit.

The optional **Speech** control needs a compatible local `whisper-cli` and a model file you are entitled to use. The application does not fetch models. Choose a model, set the language or leave detection on and supply optional terms. You can limit the mix to the marked range. Review the resulting captions before exporting. Recognition accuracy depends on your installed engine and model.

Visible titles normally burn into the picture. Use **More > Subtitles** in Export for selectable captions in MP4 or MOV. The command-line renderer can also add selectable captions to MKV. Choose **Export** in the caption list to write a separate text file. On the command line, `--subtitle-track` uses the project's one-based track number and can be repeated.

## Animation, graphics and grading

- Animate numeric visualiser controls in the inspector. Use additive key paste to combine movement with a curve. Check that the selected beat source is the intended sound before adding a pulse.
- Choose **Elements > Layouts** in the library for a split screen or a webcam inset. Select a shape and drag in the preview to draw it. Press Escape to finish. Clock materials also have adjustable controls.
- Choose **View > Workspaces > Colour**, select the clip and open **Effects**. Adjust neutral balance, white and black levels, primary or log wheels, curves or a selected colour range. Test the mix and bypass the effect to compare.
- **Copy grade to** duplicates the enabled colour steps on other ungraded clips in the same track or group. Previously graded or locked clips are skipped. The copies are independent. **New timeline grade** creates a neutral adjustment layer. Extend it if the timeline grows.
- Open **Colour scopes** for a live preview analysis. Scope readings refer to the current SDR preview. Preview resolution and processing affect those readings. Confirm the final file separately.
- Load a 3D `.cube` file and adjust strength. The project embeds the table. Export samples active, unmasked Colour effects at the playhead into a 33³ cube. Masks, moving objects, blur and other spatial operations cannot be reproduced by one table.
- In the still gallery, capture a reference and drag the comparison split across the current image. Session references and on-screen guides stay out of exports.

## Delivery

Use **Add to queue** in Export, select another format or preset and add another job. Each job keeps a snapshot of the timeline and settings when added. Stop leaves waiting jobs available for the session. Queued jobs choose unused names when a file already exists.

```text
rustcut render edit.rustcut output.mp4 --encoder libx264 --subtitle-track 2
rustcut render edit.rustcut edit.mov --codec prores
rustcut render edit.rustcut overlay.mov --codec prores4444
rustcut render edit.rustcut master.mov --codec dnxhr
```

These MOV profiles use fixed encoder settings and 24-bit PCM sound. The canvas remains 8-bit SDR. The alpha profile preserves transparent areas if you leave them uncovered. DNxHR HQ requires at least 256 × 120 pixels and an FFmpeg build with the `dnxhd` encoder. The Windows build recipe enables it. Older portable FFmpeg distributions may lack it.

For a run of stills, choose **PNG sequence** in the format list and a new folder. The sequence contains opaque RGB frames. See [PNG sequences](PNG-SEQUENCES.md). **Queue WAV stems** exports each audible track separately with the same timing and marked range. Stems omit loudness matching. Shared effects and ducking may differ when a track plays alone.

### File tools

```text
rustcut sequence edit.rustcut frames --fps 30
rustcut compare earlier.rustcut edit.rustcut
rustcut otio edit.rustcut cuts.otio
rustcut qc output.mp4 --json
```

- **compare** reports changes to the main timelines of two saves. Clip IDs pair up related clips. Tracks without IDs use type, name and order. A changed marker appears as a removal and an addition.
- **otio** creates a new OpenTimelineIO cut list. Review the full source paths before sharing it. It keeps trims, gaps, synchronized audio and markers. Generated clips, effects and mixing are omitted. Transitions become cuts. Take compound clips apart and remove retiming before export.
- **qc** checks the first video and audio tracks for black frames, silence and possible clipping. Times in JSON are milliseconds. Exit code 0 means no findings, 2 means review the flagged ranges and 1 means an error. Intentional fades and pauses can be flagged. Flashing is not checked.

## Reproducing checks

Use a recent stable Rust toolchain, FFmpeg and ffprobe. The rendering tests need a working graphics backend. The test binary uses software Vulkan on Linux when configured with a software adapter.

```sh
cargo fmt --all -- --check
cargo test --locked --no-fail-fast
cargo test --locked --test render_cli
cargo test --locked --bin rustcut -- ui::app::tests
bash tests/package.sh
```

The CLI integration test creates a one-second test picture and tone, invokes the executable and checks the resulting streams with ffprobe. The editor test drives the normal frame loop with egui events and reads a GPU render target without opening a native window. Packaging tests use offline fixtures. These checks do not establish device performance, native window behavior, speech quality or release signing.
