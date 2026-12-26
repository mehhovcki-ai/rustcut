# How rustcut is put together

One crate. Folders follow the objects a video editor is made of, one file per object.

```
src/
  model/     what a project is. No graphics, no files being decoded, no ui
    project  track  clip  media  marker  transition  text_style
    keyframe (Key, Anim)   ease (curves)   param (every number that can be keyframed)
    mask     shapes that say what is seen, on a clip or an effect, and `Matte`: one track cuts another
    effect   what an effect is, effects/ the table of all of them    blend   blend modes
    curve    curves for tones, a value of an effect with up to eight points
    lut      tables of colours from .cube files, an effect refers to one and a project file has each once
    looks    ready-made looks: effects with values, a table like the one of the effects
    slot     the address of any value that can have keyframes
    animation  ready-made in, out and loop animations: a Pose for every frame     stagger  the same on several clips in turn
    timing   what keys do when their clip gets shorter     gesture  keys out of a movement made by hand
    moves    everything that animates a clip, taken off it to be saved and put on others
    live     a clip as it is at one moment: `follow` who goes with whom, `drives` values that something moves, `formula`
    listen   loops that go by what is heard: what a hit or the loudness does to each of them
    pace     which moment of the source is seen when: speed, speed curves, keyframes of the time
    edit     trim, split, roll, slip, slide, speed, freeze
    arrange  move, insert, overwrite, delete, snap, magnetic track
    timeline  several timelines in one project, compound clips: which one is open, what lies in what
    inner    what in a compound clip still counts outside: beats, named markers, voices that others are lowered under
    spoken   when each word of a caption is said, which one is said now, and how speech is cut into captions
    captions  tracks for captions: put them there, split, join, shift, and what of them is seen through compound clips
    words    what happened between two states of a project, for the history
    gaps     select one side of the playhead, close gaps, take a range out of all tracks
    match_frame  from a clip to the picture of its file, and back
    trace    things in a video that were followed, what goes along with them, and how calm     plane  flat things in perspective
    material  colours, patterns, clocks: pictures without a file, entries like those of effects, and the list of ready ones
    room     holes in speech, and laying noise into them
    shape    arrows, boxes, drawings: what is seen of a line at a moment, and the list of ready ones. The outline is a mask
    emoji    the list of all emoji, from assets/emoji.txt
    space    what a clip has in 3D, cameras and lights as tables of values, and the ready scenes and camera moves
    put      a marked part of a file onto the timeline, three-point editing
    file     save, load, relink     limits  how many of everything there can be, for the window and for files alike
    away     files on other computers, out of reach until somebody says yes
  media/     talking to ffmpeg: probe, decode, thumbnails, cache
    spec     which frames to decode, as an ffmpeg command
    inside   what a decoder has to know about a file: its clock, its key frames, HLG, tiles
    hdr      the table that turns HDR into Rec.709     hardware  giving up on a graphics card
    stream   one running decoder        pool  all of them, plus recent frames
    proxy    a small copy of a video where every frame can be read by itself, made in the background
    steady   how the camera of a file moves and how bright its frames are, found once and kept in the cache
    people   finds people for "No background", from the playhead on, kept in the cache picture by picture     people/net  the network that does it, only sums
    trace    follows a marked thing through a file in the background     tracker  how it is found from picture to picture, only math
    reader   the thread that decodes proxy pictures
  render/    wgpu. Turns a project and a frame number into a picture
    layout   where a clip sits on the canvas     text  letters to pixels
    bake     a ready-made animation written as keyframes     follow  where a clip is that goes with another
    renderer draws layers, transitions (transitions/, one shader each)    grab  reads the picture back
    between  pictures between two frames (flow.wgsl finds how things move)    blur  motion blur of layers
    shape    shapes and drawings to pixels, on the processor
    space    where layers stand and how a camera sees them, their order and where they cut each other. Only math
    renderer/deep  light, shadows, focus and cuts: what a layer in space needs besides a place
    people   tells "No background" where people are, and which pictures the project needs
    chain    runs a picture through effects      effects/  one shader per effect, header.wgsl is in front of all      chain/lut  tables on the card, and a grade as a table
    scopes   waveform, parade, vectorscope and histogram of a finished picture, counted on the card
  audio/     pcm (decoded sound), bank (all of them), player, scrub (heard while the playhead is moved), meter (levels for the ui), loudness (LUFS)
    mix      Mixer: tracks, groups and sends into the sound of player and export
    clips    the clips of a track: speed, fades, gain, effects of their own
    stretch  another speed at the same pitch
    stems    the mix in parts, for each track or group, all at once and in sum the mix
    stage    one effect with its memory, and chains of them, late ones included
    effects  equaliser and levels    space  reverb, delay    shape  distortion    sweep  chorus and the like    tape  worn cassettes and old records
    spectral noise, echo, voice      isolate  only the voice, a small trained network      clean  hum, clicks, wind    declip  recordings that were too loud    room  more of the quiet of a recording    learn  effects that listen first
    speakers surround and folding down    limiter    spectrum  the Fourier transform
    record   microphone to file      drive  levels that pictures and values follow    listen  hits in a part of the spectrum, and where they stand out
    beats    alike  every sound like one that was pointed at    sync  recordings by their sound    remix  music to a length    repair  painted spectrogram
  capture/   recording the screen: the whole recording and its clock (mod), an ffmpeg for each picture (film), which screens and
             windows there are and a key that is heard everywhere (screens), webcams. The panel is ui/record/screen.rs
  export/    format (with the profiles of ProRes and DNxHR), encoders, settings, run, captions (caption files, read and written),
             frames (a folder of pictures), stems (the sound in several files), globe
  speech/    writes down what is said: mixes the timeline for the engine, reads what it answers, goes on without the graphics card
             when that fails. The engine is a program of its own, tools/speech/speech.cpp
  ui/        editor (shared state), mac (files from the Finder, Cmd+Q), actions (every command), one file per panel
    captions  the list of captions, all of it works from the keyboard
    speech    the window "Captions from speech"
    export/  the export window, queue: the exports that wait, each with the project as it was
    scopes   the panel for them
    alike    "Find sounds like this": the bar above the timeline and the lines on the wave
    listen   the rows of a loop that listens, with the equaliser
    tracing  things that are followed: jobs, corrections, blur and names. The player marks them in preview/trace, the list is in inspector/trace
    layouts  several pictures on one canvas, clips that change places
    shared   files that all windows write, the settings and the layout: each puts in only what it has changed
    files/   saving, drafts, watch: which files are there and which came back, start: the page with the last projects, their pictures are made in the background
    tutorial what a new person sees first: the steps, the bubble, the dimming, and the example, which `film_tests` makes
  lang.rs    the language of the window: `t!`, `tf!`, plural forms, the language of the system. Every folder may use it. The files are in lang/
  cli.rs     rustcut render ...
  checkup.rs tries every decoder and encoder, for Settings > Check this computer and `rustcut check`
  update.rs  finds, checks and installs new releases, made by tools/release.sh
  fetch.rs   the large files some tools need: a table with address, size and sum, fetched after a click (ui/fetching), kept until somebody deletes them
  freesound.rs  sounds of freesound.org: asking with the key of the user, reading the answer, one file for each sound. The window is ui/library/freesound.rs, whose sound it is stays in `Media::credit`
```

Lower folders never use higher ones: `model` knows nothing else, `ui` may use everything.

## Rules that keep it working

- **One renderer.** `Renderer::draw` makes both the preview and the export. A look that exists only in the preview is a bug.
- **Time is in project frames** (`i64`) on the timeline and in seconds only inside a source file. Keyframes count from the start of their clip.
- **Frame `k` of a clip** shows the source at `clip.source_at(k, fps)`, sound and drawings ask `clip.moment(t, fps)` for places between frames, `frame_at` is the way back. Nobody else computes `src_in + k * speed`: a clip can have a speed curve (`Ramp`, it sits on the source, so cuts do not change it) or be played by keyframes (`Param::Time`, seconds from `src_in`).
- **`layout::pick` says which decoder and which of its pictures** that is. At a steady speed `Spec` makes ffmpeg put out exactly the frames of the clip. With a curve, or when pictures between the frames are wanted, the decoder puts out every frame of the source and the right one is picked.
- **Any speed is played from the one decoded sound.** `Clip::pitch` says how: `clips.rs` bends it like a tape or puts it together anew with `Stretch`, for all channels at once and over cuts, so a new speed is heard at once and nothing is decoded twice.
- **A layer that moves under an open shutter** is drawn up to 64 times next to the picture, added up and laid on it like any other layer. One that stands still is drawn once, exactly as without blur.
- **Sound is mixed in chunks of 256 samples** counted from where playing began, so the size of a block changes nothing. An effect that has to look ahead says so in `stage::late`, and `Plan` lets everything before it run earlier.
- **Whoever draws a clip starts from the live one.** `Project::live(clip, t, ears)` writes into a copy what does not come from its own keys: music, beats, links, formulas, turning along the path. In render and ui ask `leads.live`, `renderer.leads(p, clip)` also knows the sizes of the clips it follows. A plain `clip.get` is its own number, for the fields that change it. Nothing may depend on what was drawn before.
- **A thing that was followed belongs to the file** (`Media::traces`) and counts in its pictures, so nobody who cuts, trims or speeds up a clip has to think of it. `Project::traced(clip, trace, t)` says where it is in the picture of a clip, mirrored when the clip is. Masks and effects go along through a `Stick`, `live` writes their place into them. Other clips go along through `Follow::trace`.
- **Changing the project** in the ui happens through `ed.edit()`. Undo is automatic: `ed.settle()` makes one step of everything that changed once the mouse is up and no text field is active. Never push undo steps by hand.
- **One timeline is open** and its tracks are `Project::tracks`. All others lie in a `Media` with a `line`, and opening one changes places with it. So code that works on "the project" works on the open timeline. What concerns all of it, like removing a file, goes through `in_all_lines` or `all_tracks`. Going to another timeline is no step for undo, every step knows where it was made.
- **A compound clip is a clip whose file is a timeline.** The renderer draws that on a clear canvas (`Renderer::nested`), and its sound is a mix in the `Bank`, under a path that changes with everything one can hear in it. While a timeline is open its item holds an empty stand-in, so look at the ones around it through `open_line` on a copy.
- **Decoders and textures are kept by `Renderer::key`,** not by the id of a clip: a clip inside of a compound clip can be on screen twice, at different moments.
- **Dragging** uses `ed.redo_drag(|p| ...)`: start again from the project before the drag and apply the whole distance. No small steps that add up.
- **The playhead is where the sound is.** `Player` counts samples at any speed, with or without a sound card, and `ed.head()` asks it. Pictures that come too late are left out, sound never waits. `pool.step` tells the decoders the direction and speed.
- **Proxies are only for looking.** The pool shows them while the mouse scrubs, backwards, faster than normal, and where a file is too slow to play. The real picture follows 80 ms after the playhead rests. Exports make their own `Renderer`, whose pool has no proxies, and `get(wait: true)` never returns one.
- **Files keep their own clock.** ffmpeg gets `-copyts`, and `inside(path)` says which of its times is our 0, for picture and sound. Without that, transport streams and files whose sound starts before the picture come out wrong.
- **Going around in a loop** happens inside `Player`, sample by sample. `Renderer::round` has a second decoder ready at the other end.
- **A recording of the screen has one clock,** that of the system. Every file of it begins at the same second (`zero`): pictures get the time they arrive, a sound begins with the silence before it and says at the end how many samples a second its card really had (`Clock` in audio/record.rs). It runs on a thread of its own and never waits for the window, which may be put away.
- **Graphics cards may fail, or lie.** `hardware::usable` lets nobody read on the card before one picture of this kind of video was read both ways and was the same: the processor reads until then, exports and proxies wait for the answer. `Stream` goes on with the processor and `hardware::give_up` remembers the codec, `export::run` starts over with the software encoder. Both say so once.
- **Commands** are an `Action`, so they can get a key, a menu entry and a button. Buttons call `ed.act(...)`.
- **Nothing slow on the ui thread.** Use `ed.spawn(...)` and a `Msg`. `egui` draws every frame from the state, panels keep only view state such as a scroll position.
- **Only the window speaks another language.** Projects, settings, the command line, keys of effects and what goes to ffmpeg are English everywhere, a test compares them byte by byte. So names are translated where they are drawn, not where they are defined.
- **Project files are input from strangers.** `Project::load` checks ranges. Files reach ffmpeg only through `media::open()`, which takes kinds of files that stand for themselves. A path on another computer waits for a yes to that computer (`model/away.rs`), until then no system can open it.
- **Saving is automatic.** `ui/files/saver.rs` is the only thread that writes projects: into their file once they have one, into `autosave/` before that. A lock file per draft and per open project tells windows apart, the system frees it after a crash. `tools/crash.sh` proves it with kill -9.
- **Whoever writes a project into a file writes `p.packed()`.** Effects only know the number of their LUT, `packed` puts the tables beside them.
- **What can be made can be saved.** `Editor::commit` sends every step through `Project::as_saved`, the same `check` that opens a file. A list that gets too long is refused there with the sentence in `limits.rs`, so opening never drops what the window took.
- **A project is left in one place:** `Editor::leave_project` names every field of the editor, also those that stay.
- **New fields in saved structs** need `#[serde(default)]`, so older projects still open.
- **Finished files replace old ones by rename.** A failed save or export leaves the old file alone.

## Adding an effect

One entry in `model/effects/<group>.rs` and one shader in `render/effects/<key>.wgsl`, [RECIPES.md](RECIPES.md) has the steps. How a clip is drawn, in this order:

1. The source picture or text, flipped and cropped. The masks of the clip cut it here.
2. Its effects, top to bottom. A clip with effects gets a texture of its own for this (`layout::sheet`), as sharp as it will be on the canvas, with room around it for the ones that spread.
3. Position, scale, rotation, opacity and fades, then the ready-made animations.
4. Another track that cuts it (`Clip::matte`), on a canvas of its own.
5. In a transition both clips are drawn like that, each cut by its own track, and a shader makes one picture of the two (`Chain::turn`).
6. The blend mode, against everything that was drawn below. An adjustment layer (`Kind::Adjust`) does its work here: its effects get the canvas as it is so far. It never is a side of a transition, it only fades in or out.

A 360° clip (`Clip::globe`) becomes the picture of what is seen of it before step 1, the whole one is kept under `RAW`. In a 360° timeline (`Project::globe`) a flat clip is drawn in the middle of a canvas of its own and laid around as a `Panel` before the blend mode.

Layers that stand in space (`Clip::space`) are sorted between 5 and 6, each group for itself (`Renderer::in_space`). One that is cut, lit or out of focus becomes a `Deep`, which gets a picture of its own when its turn has come. Everything that is done to it there only depends on the pixel and the plane the layer lies on. One that is thick (`Clip::body`) is a `Deep` from the start, `renderer/solid.rs` draws it, and `Renderer::skins` keeps its distances as long as its picture stays the same.

So a blur softens what was cropped, a shadow follows the mask, and scaling a clip scales its effects with it. Lengths are parts of the canvas height at 100 % scale. A clip without effects skips step 2 and is drawn straight onto the canvas.

A mask is an outline that `model/mask.rs` works out for a moment, and `render/mask.rs` makes a picture of it, exactly as large as the texture it is for. Every number of every point of a path is an `Anim`, `Slot::Path` stands for all of them.

`Chain::run` knows nothing of clips: any texture goes in, also the finished picture below an adjustment layer. Its textures come from a shelf and go back there. An effect this version does not know stays in the project and is skipped.

## Building and testing

Development builds run on a bigger machine over ssh, the host is `RUSTCUT_HOST`:

```
tools/remote.sh cargo test
tools/remote.sh "tools/shot.sh name ~/rustcut/media/demo.rustcut"   # opens the window and takes a picture
tools/remote.sh "cargo build --release --target x86_64-pc-windows-gnullvm"
```

`RUSTCUT_SAMPLES=folder cargo test of_every_kind` keeps the files it makes. With the same folder the Windows tests try them with the small ffmpeg, which can not make them itself. `FUZZ_SECS=60 cargo test random_ -- --nocapture` makes random edits for a minute, `FUZZ_SEED=7` repeats a failure. `tools/idle.sh` measures the idle window.

Tests need `ffmpeg` on the PATH and any Vulkan driver, a software one is enough.
