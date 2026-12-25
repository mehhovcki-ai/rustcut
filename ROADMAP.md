# rustcut roadmap

rustcut is a free video editor for Windows, written in Rust. Exports have no watermark, no limit and no account.

## Where we are

Nothing in the lists below is built yet. The repo holds an empty crate with its dependencies chosen, and these decisions are made:

- One GPU renderer for both the preview and the export, using DirectX 12 on Windows.
- FFmpeg does the decoding and encoding, as a separate program next to the editor.
- Everything runs on your PC.

## Where we are going

| Release | What you can do with it | State |
|---|---|---|
| 0.1 | Cut a real video and export it | next |
| 0.2 | Make it look good: effects, masks, speed ramps, basic colour | planned |
| 0.3 | Captions and proper sound | planned |
| **1.0** | **Rely on it for real work: ready for production** | planned |
| 1.1 | Full colour grading | after 1.0 |
| 1.2 | Large projects and multicam | after 1.0 |
| 1.3 | Smart tools such as background removal | after 1.0 |

**What is left until production:** all of 0.1, 0.2 and 0.3, then the 1.0 checklist. 1.0 adds few features. It is mostly testing, stability and packaging. Colour grading, multicam and smart tools do not hold it back.

A box gets ticked when the feature works in a release, not when its code is started.

† Reviews from 2026 report this as paid or limited in CapCut's free plan. They disagree on the exact limits.

## 0.1: cut and export

**Import and playback**
- [ ] Open MP4, MOV, MKV, WebM, GIF, common audio files and images, by button or drag and drop
- [ ] Decode and encode on the graphics card (NVIDIA, Intel, AMD), falling back to the processor
- [ ] Seek to the exact frame, including in variable frame rate screen recordings
- [ ] Keep picture and sound in sync by following the audio clock
- [ ] Show phone HDR footage with correct colours on a normal screen

**Timeline**
- [ ] Unlimited video and audio tracks, with mute, hide and lock
- [ ] Split, trim, move, duplicate, delete
- [ ] Ripple delete, ripple trim, roll, slip and slide
- [ ] Snap to the playhead, markers and clip edges
- [ ] Magnetic mode that closes gaps by itself
- [ ] Audio waveforms and video thumbnails on clips
- [ ] Smooth zoom and scroll, frame stepping, J/K/L playback

**Picture**
- [ ] Position, scale, rotation, crop and opacity
- [ ] Keyframes on every slider, with linear, hold and eased motion
- [ ] Constant speed change, reverse and freeze frame
- [ ] Text with any installed font, outline, shadow and background box
- [ ] Basic transitions: dissolve, fade through black, wipe, push, zoom

**Sound**
- [ ] Volume, pan, fades and crossfades
- [ ] Detach audio from video

**Export**
- [ ] H.264, HEVC and AV1 at any resolution and frame rate, 4K60 included †
- [ ] Unlimited exports †
- [ ] The preview and the export use the same renderer, so they match
- [ ] Cancel at any time without damaging an older file of the same name

**Projects**
- [ ] Undo and redo for everything
- [ ] Autosave and recovery after a crash
- [ ] Find media again after it was moved

## 0.2: effects and motion

- [ ] Basic colour: exposure, contrast, saturation, temperature and tint
- [ ] Blend modes, including overlay and soft light
- [ ] Blur, directional blur, glow, drop shadow, vignette, RGB split, pixelate, film grain, distortion
- [ ] Green screen removal with spill cleanup, and removal by brightness
- [ ] Masks: shapes and pen tool, with feather and invert
- [ ] Speed ramps with a curve editor
- [ ] Smooth slow motion that generates in-between frames
- [ ] Custom easing curves in a keyframe graph
- [ ] Adjustment layers that affect every track below them
- [ ] Compound clips: put a group of clips in one clip and still edit inside it
- [ ] Copy and paste effects between clips
- [ ] Blurred background fill for vertical and horizontal mixes, in one click
- [ ] More transitions, and transitions from your own shader files
- [ ] Shake reduction

## 0.3: captions and sound

- [ ] Automatic captions that run on your PC, with no upload †
- [ ] Captions that highlight word by word
- [ ] Import and export SRT subtitles
- [ ] Text animations: typewriter, pop, bounce, per letter
- [ ] Find and remove silent parts
- [ ] Edit by deleting words from the transcript
- [ ] Voice recording directly into the timeline
- [ ] Track mixer with level meters and solo
- [ ] Noise reduction, equaliser, compressor, limiter, reverb and pitch
- [ ] Lower the music automatically when someone speaks
- [ ] Match loudness across clips, and to the level a platform expects
- [ ] Beat markers for cutting to music

## 1.0: ready for production

rustcut counts as production ready when every box here and in 0.1 to 0.3 is ticked.

**Your work is safe**
- [ ] Killing the editor at any moment loses at most 30 seconds of work
- [ ] A full disk, a missing file or a broken video gives a clear message, not a crash
- [ ] Projects from any earlier release still open

**Exports are right**
- [ ] Automatic tests compare exported frames, colours and sound with known results
- [ ] Sound and picture stay within one frame of each other over a two hour export
- [ ] Exports play correctly in Windows, in browsers and on phones, and upload to YouTube and TikTok

**It is fast enough**
- [ ] 1080p60 with three video layers plays without dropped frames on a mid-range PC
- [ ] Proxy copies made in the background, so 4K edits smoothly on the same PC
- [ ] A two hour project with 1,000 clips stays responsive, and memory use stays level

**It works on other PCs**
- [ ] Tested on real NVIDIA, AMD and Intel graphics, on Windows 10 and 11
- [ ] Keeps working when hardware encoding is missing or the graphics driver restarts
- [ ] Correct on high-DPI screens and with file names in any language

**People can use it**
- [ ] Installer and portable zip, signed so Windows does not warn about them
- [ ] Update notice inside the app
- [ ] Shortcut editor with Premiere, Resolve and CapCut layouts
- [ ] Short user guide
- [ ] Licence chosen, with FFmpeg's licence terms met
- [ ] Public beta finished, with no known bug that loses work or breaks an export

## 1.1: colour grading

- [ ] Colour wheels for shadows, midtones and highlights
- [ ] Curves: RGB, and hue against hue, saturation and brightness
- [ ] LUT files (`.cube`)
- [ ] Scopes: waveform, RGB parade, vectorscope, histogram
- [ ] Adjust one colour only, such as skin
- [ ] Match the colours of one clip to another
- [ ] 10-bit processing and HDR export

## 1.2: large projects

- [ ] Background rendering of sections too heavy to play live
- [ ] Export queue
- [ ] Export without re-encoding where a clip was only cut
- [ ] Multicam: sync cameras by sound, switch between them live
- [ ] Bins, tags and search for media
- [ ] Collect a project and all its media into one folder

## 1.3: smart tools

These run on your PC. Models are downloaded only when you first use the tool.

- [ ] Background removal without a green screen †
- [ ] Separate voice from music and noise
- [ ] Track an object and attach text, stickers or masks to it
- [ ] Turn horizontal video into vertical while following the subject
- [ ] Text to speech
- [ ] Upscaling for low resolution footage

## Later

- [ ] Templates, plus a local library for stickers, sounds and presets
- [ ] Layers in 3D space with a camera and depth of field
- [ ] Plugin support (OpenFX for video, VST3 for audio)
- [ ] Import and export timelines for other editors
- [ ] Linux and macOS builds
- [ ] Interface translations

## Not planned

- Paid tiers, watermarks, export limits or required accounts
- Uploading your footage to a server
- Own video codecs. FFmpeg does this well, and rustcut runs it as a separate program

## Suggesting a feature

Open an issue and describe what you were trying to make, and how the editor you use now does it. That helps more than the feature's name.
