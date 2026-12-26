# rustcut roadmap

rustcut is a free video editor for Windows, written in Rust. The goal is one editor that covers every kind of editing, from a ten second meme to a feature film. Exports have no watermark, no limit and no account.

## Where we are

Last updated on 26 December 2026. The first test versions run on Windows and Linux. You can import, cut, animate, mix and export a real video.

**Being built right now**
- Wave 1: an effects engine, speed ramps and slow motion, sound effects, sound tools, and the open ends of 0.1
- Instant scrubbing: small quick copies of the footage made in the background, never used for exports

**Known weak spots**
- Jumping to a far away frame takes 0.3 to 0.5 seconds, the quick copies above are meant to fix that
- Nobody has checked yet how the sound effects sound, only that their numbers are right

**Soon:** all texts of the program move into one place, so translations do not get harder with every new feature.

**After that:** the rest of 0.1 on real graphics cards, then speed ramps (0.2), effects and masks (0.3) and automatic captions (0.4).

See the [editor guide](docs/EDITOR_CHANGES.md) for new controls and verification steps.

**Decisions that stay**
- One GPU renderer for both the preview and the export, using DirectX 12 on Windows
- FFmpeg does the decoding and encoding, as a separate program next to the editor
- Everything runs on your PC, including speech to text and the smart tools

## Where we are going

Version 1.0 is the full editor: every list from 0.1 to 0.9, plus the production checklist.

| Release | What it adds | Done | Started | Items |
|---|---|---|---|---|
| 0.1 | Cut a real video and export it | 44 | 3 | 47 |
| 0.2 | Animate anything: keyframes, tweens, speed ramps | 26 | 2 | 28 |
| 0.3 | Effects, masks, green screen, transitions, 3D | 23 | 8 | 36 |
| 0.4 | Text, speech to text, captions, editing by transcript | 1 | 15 | 28 |
| 0.5 | Mix, clean up and record sound | 18 | 3 | 21 |
| 0.6 | Full colour grading and HDR | 9 | 4 | 17 |
| 0.7 | Huge projects, multicam, professional formats | 9 | 15 | 40 |
| 0.8 | Background removal, tracking and other smart tools | 0 | 1 | 18 |
| 0.9 | Settings, languages, keybinds, themes, plugins, templates | 3 | 9 | 43 |
| 1.0 | **Ready for production:** safe, tested, fast, packaged | 5 | 12 | 27 |

**Progress toward production** · 138 of 305 done, 72 started.

Each release works on its own. From 0.1 on you can cut and export real videos, and every release after that adds one area.

A box is ticked when all of it is built and was tested or seen working. When only a part is there, or nobody has tried it on real hardware or footage, the box stays open and says so.

† Reviews from 2026 report this as paid or limited in CapCut's free plan. They disagree on the exact limits.

## 0.1: cut and export

**Import**
- [ ] Open MP4, MOV, MKV, WebM, AVI, GIF, common audio files and images, by button or drag and drop. *So far: The existing format tests cover 49 video, 31 audio and 26 picture types. Effect reels now open literal names containing %d. Desktop drag and drop needs a Windows check.*
- [x] Media bin with thumbnails, sorting and hover preview
- [x] Variable frame rate footage, such as phone videos and screen recordings, stays in sync
- [x] Rotated, anamorphic, transparent and HDR footage shows correctly

**Playback**
- [ ] Decoding on the graphics card (NVIDIA, Intel, AMD), falling back to the processor. *So far: works on AMD (RX 6600) and NVIDIA (RTX 3060 Ti). Intel is not confirmed yet, Settings > Check this PC tries it.*
- [x] Seek to the exact frame
- [x] Picture and sound locked to the audio clock
- [x] Frame stepping, J/K/L playback, loop a range
- [x] Preview quality setting, fullscreen preview, zoom and pan in the preview

**Timeline**
- [x] Unlimited video and audio tracks, with mute, hide, lock, rename and resize
- [x] Split, trim, move, duplicate, copy, paste, delete
- [x] Select many clips at once, group them, link and unlink picture and sound
- [x] Ripple delete, ripple trim, roll, slip and slide
- [x] Insert, overwrite and replace a clip while keeping its effects
- [x] Snap to the playhead, markers and clip edges
- [x] Magnetic mode that closes gaps by itself
- [x] Markers with names, colours and notes
- [x] Audio waveforms and video thumbnails on clips
- [x] Smooth zoom and scroll
- [x] Name, colour and switch off single clips
- [x] Select everything before or after the playhead, and close all gaps at once
- [x] Take a marked range out of all tracks, with or without a gap
- [x] Match frame: from a clip to the same picture of its file, and back to where it is used

**Picture and sound basics**
- [x] Position, scale, rotation, anchor point, flip, crop and opacity
- [x] Drag, resize and rotate directly in the preview, with alignment guides
- [x] Constant speed change, reverse and freeze frame
- [x] The pitch stays when the speed changes, or follows it like a tape, with Slowed and Nightcore in one click
- [x] Simple text with any installed font
- [x] Dissolve, fade through black, wipe, push and zoom transitions
- [x] Volume, pan, fades and crossfades
- [x] Detach audio from video
- [x] Copy the settings of a clip and paste them onto others, all or only the chosen ones
- [x] Separate the sound tracks of a recording, and its left and right channel

**Export**
- [x] H.264, HEVC and AV1 at any resolution and frame rate, 4K60 included †
- [x] Unlimited exports †
- [ ] Hardware encoding with NVENC, Quick Sync and AMF. *So far: whole exports work with AMF (RX 6600) and NVENC (RTX 3060 Ti). Quick Sync is not confirmed yet, Settings > Check this PC tries it. When one gives up, the processor finishes the video.*
- [x] Export a range, a single frame, a GIF or only the sound
- [x] Quality, bitrate and estimated file size
- [x] Cancel at any time without damaging an older file of the same name, and a question before one is replaced

**Projects**
- [x] Undo and redo for everything
- [x] Autosave and recovery after a crash
- [x] Find media again after it was moved
- [x] Any canvas size, with presets for 16:9, 9:16, 1:1, 4:5 and 21:9
- [x] Keyboard shortcuts you can change
- [x] Shortcuts work on every keyboard layout, Cyrillic ones too
- [x] Start page with recent projects and their pictures
- [x] Undo history as a list to jump back in

## 0.2: animation

**Keyframes**
- [ ] Keyframes (keypoints) on every number, colour, point and switch in the editor, effects included. *So far: Clips, text, effects, masks, materials, sound effects and numeric visualiser controls support keyframes. Coverage of every switch is open.*
- [x] Linear, hold, eased and free Bezier interpolation, set per keyframe
- [x] Graph editor for value and for speed
- [x] Dope sheet to move, stretch, copy, reverse and align keyframes across clips
- [x] Record keyframes by moving things while the video plays
- [x] Motion paths drawn and edited in the preview, with rotation that follows the path

**Tweens**
- [x] Full easing set: sine, quad, cubic, quart, quint, expo, circ, back, elastic and bounce, each as in, out and in-out
- [x] Spring motion with stiffness, damping and mass
- [x] Stepped motion for a low frame rate look
- [x] Save your own curves and reuse them
- [x] Stagger: offset one animation across many clips, letters or layers

**Keyframe behaviour**
- [x] Loop, ping-pong, repeat a set number of times, play in reverse
- [x] Hold, reset or continue after the last keyframe
- [x] Add to the current value or replace it
- [x] Stretch with the clip or keep the original timing
- [x] Pin the intro and outro so trimming the middle leaves them alone

**Ready-made animation**
- [x] In, out, in and out, and looping animations for any clip, text or sticker: fade, slide, pop, spin, bounce, shake, swing, glitch
- [x] Combine several animations on one clip
- [x] Save an animation as a preset and share it as a file
- [x] Camera shake, handheld, pan and zoom, and beat pulse

**Linked animation**
- [x] Parent layers to other layers or to an invisible controller
- [x] Link one property to another
- [x] Expressions: small formulas that drive a property
- [ ] Drive any property from the sound, by volume or by frequency band. *So far: Sound and band drives include numeric visualiser controls. Colour and sound-effect controls remain incomplete.*

**Speed**
- [x] Speed ramps with a curve editor and ready-made curves
- [x] Time remapping with keyframes
- [x] Slow motion that generates in-between frames
- [x] Motion blur for animated layers

## 0.3: effects and compositing

**Layers**
- [x] All common blend modes
- [x] Adjustment layers
- [ ] Compound clips you can still edit inside, and several timelines in one project. *So far: Use Timelines to create, open and take apart compound clips, switch edits, and make changes inside them. Native interaction needs review.*
- [x] Track mattes: use one layer's shape or brightness to cut another
- [x] Shape layers: rectangle, ellipse, polygon, star, line, arrow and free path, with stroke, fill, gradients and trim path
- [x] Freehand drawing on the video. *Pressure of a pen is read where the system tells it, that was not tried with a real one.*
- [x] Solid colour, gradient, noise and pattern generators. *So far: 38 ready ones under Materials, also paper, film, lights, stars and colour bars.*
- [ ] Stickers, emoji, GIFs and Lottie animations. *So far: all emoji, and GIF, APNG and WebP that go round. No Lottie, docs/DECISIONS.md says why.*
- [x] Split screens, picture in picture and gameplay with webcam from ready-made layouts
- [ ] Progress bar, timer and countdown. *So far: Progress bars, digital clocks, rings and countdowns are available. Timer fonts are fixed.*
- [ ] Node view for complex compositing

**Masks and keying**
- [x] Shape and pen masks with feather, expand, invert and combine
- [x] Animated masks and frame-by-frame rotoscoping
- [ ] Green and blue screen removal with spill cleanup, edge control and garbage mask. *So far: works on drawn test pictures, thin fair hair before blue loses some of its colour. Not tried with real footage.*
- [x] Removal by brightness or by any colour

**Effects**
- [x] Blur: gaussian, directional, radial, zoom, lens and tilt-shift
- [x] Light: glow, bloom, light rays, lens flare and light leaks
- [x] Stylise: grain, vignette, halftone, posterise, edge lines, cartoon and pixelate
- [ ] Glitch: RGB split, scan lines, VHS, datamosh and digital noise. *So far: all but datamosh, which is too slow yet.*
- [ ] Distort: warp, ripple, twirl, fisheye, mirror, displacement and corner pin. *So far: all but displacement by another picture.*
- [x] Shadow, stroke, rounded corners, reflection and long shadow
- [ ] Lens correction, sharpen, noise reduction and flicker removal. *So far: all built, noise reduction was not judged on really noisy footage and flicker removal only with a computed lamp.*
- [ ] Shake reduction. *So far: 1 to 3 % of a computed shake is left, a real hand-held shot was not tried.*
- [x] Particles: snow, rain, sparks, smoke and confetti
- [x] Echo, trails and time displacement
- [x] Blurred background fill in one click
- [x] Hide an area by blur, pixels or a colour, moved by hand
- [x] Effect order, on/off switch, mix amount and mask for every effect
- [x] Save effect stacks, and copy them between clips.

**Transitions**
- [x] A small collection of really good transitions: slides, spins, zooms, blurs, glitches, light leaks, shapes and luma wipes. The large library comes with 0.9
- [x] Adjustable length, direction, easing and alignment for each one
- [x] Apply one transition to every cut at once
- [ ] Morph cut that hides a jump in an interview

**3D**
- [ ] Layers in 3D space, with camera, lights, shadows and depth of field
- [ ] 3D text and imported 3D models
- [ ] 360° video: view, reframe and export

## 0.4: text and captions

**Text**
- [ ] Several styles in one text, with kerning, line spacing, paragraph boxes and alignment. *So far: Alignment and keyframeable line spacing from 50% to 300% are available. Mixed styles, paragraph boxes and kerning are open.*
- [ ] Multiple outlines and shadows, gradients, textures, glow and background shapes. *So far: one outline, one shadow and a background box.*
- [ ] Text on a path, curved text, vertical text and variable fonts
- [ ] Right-to-left and complex scripts, colour emoji, fallback for missing letters. *So far: built in, not tried yet.*
- [ ] Animation per letter, word or line: typewriter, wave, scramble, bounce, counter. *So far: typewriter, rise, pop, fly, wave and jitter.*
- [ ] Title, lower third, credit roll and chat bubble templates. *So far: The existing title styles now have lower third and chat bubble templates with linked text. A dedicated credit roll is still open.*
- [ ] Favourite fonts, fonts straight from a file, and projects that carry their fonts along
- [ ] Spelling check for texts and captions

**Speech to text**
- [ ] Transcribe on your PC with no upload and no limit, using the graphics card when possible †. *So far: The speech dialog runs a separately installed whisper-cli with a user-selected model. No real recognizer or model was available.*
- [ ] Choice of model size, from fast to most accurate. *So far: Choose a local model file. Model compatibility and speed were not measured.*
- [ ] Automatic language detection and mixed languages. *So far: The language option can request detection or a selected language. Mixed speech was not tested.*
- [ ] Timing for every word
- [ ] Custom word list for names and terms. *So far: Names and terms are passed as a prompt. Their effect on recognition is unverified.*
- [ ] Label who is speaking
- [ ] Search everything that was said across all media

**Captions**
- [ ] Automatic captions in one click †. *So far: Transcription can add editable captions to a timeline range. Tests supply a transcript fixture.*
- [ ] Highlight, pop or colour each word as it is spoken
- [ ] Caption styles you can save, and one change that restyles them all. *So far: Select a caption track and apply a saved text style together. Linked future edits are still open.*
- [x] Caption list for fast correcting, splitting, merging and shifting
- [ ] Limits for line length, line count and reading speed. *So far: List warnings check line length, line count and reading speed. They do not enforce reflow.*
- [ ] Translate captions, with several languages in one project. *So far: Whisper can be asked for English. Multiple text tracks are supported. General translation is open.*
- [ ] Import and export SRT, VTT and ASS, burned in or as a separate track. *So far: Plain timed text round-trips through SRT, WebVTT and ASS. Titles can burn in or become a selectable stream. ASS styling and karaoke markup are outside this importer.*
- [ ] Find and replace in all captions, and a mark on words the computer was not sure about. *So far: Literal search and replacement are available. No confidence markers yet.*

**Edit by text**
- [ ] Delete words in the transcript to cut the video
- [ ] Rearrange the video by moving sentences
- [ ] Remove filler words, silence and repeated takes, with a review step
- [ ] Hide words: a beep in the sound, stars in the captions

**Text to speech**
- [ ] Local voices in several languages, with speed and pitch

## 0.5: sound

**Mixing**
- [x] Mixer with faders, pan, solo, mute, meters, groups and sends
- [x] Volume drawing on clips, and automation recorded live
- [x] Clip gain, and matching the loudness of selected clips
- [x] Mono, stereo, 5.1 and 7.1, with channel routing

**Effects**
- [x] Equaliser, compressor, limiter, gate, expander and de-esser
- [x] Reverb, delay, chorus, flanger, phaser, distortion and telephone
- [x] Pitch, time stretch and voice changer presets
- [x] Remove noise, hum, clicks, echo and wind
- [x] Repair recordings that were too loud
- [x] One-click voice enhancement

**Tools**
- [ ] Record voice into the timeline, with countdown, takes and input monitoring. *So far: all built and tested with a computed microphone, nobody has tried a real one.*
- [x] Teleprompter next to the recording
- [x] Hear the sound while scrubbing
- [x] Fill holes in speech with the quiet of the same room
- [x] Lower the music automatically when someone speaks
- [ ] Find beats, mark them and snap cuts to them. *So far: works on computed songs from 60 to 180 beats per minute, not tried with real music.*
- [x] Sync separate recordings by sound, also when their clocks run apart
- [x] Loudness meter, and targets for YouTube, TikTok, Spotify and broadcast
- [x] Spectrogram view, with repair by painting
- [ ] Fit music to a chosen length. *So far: works on computed songs, not tried with real music.*
- [x] Audio visualisers: bars, waves and circles

## 0.6: colour

**Correct**
- [x] Exposure, contrast, highlights, shadows, whites, blacks, saturation, vibrance, temperature and tint.
- [ ] White balance picker, automatic balance and matching one clip to another. *So far: Neutral balance and a picker are available. Reference matching uses mean RGB from a selected decoded source frame. Open compounds first.*
- [x] Wheels for lift, gamma, gain and offset, plus log wheels
- [ ] RGB curves, and hue, saturation and brightness curves against each other. *So far: Nine-point RGB and all nine hue, saturation and brightness pairings are available. Hue inputs share endpoint handles. Exhaustive checks remain open.*

**Grade**
- [x] Adjust only a chosen colour, brightness range or masked area
- [ ] Skin tone tools. *So far: Skin-range correction runs on a selected hue range. Natural skin tones need footage review.*
- [x] Grading steps you can stack, switch off, mix and reorder
- [x] LUTs: import, preview, strength and export
- [x] Film looks with grain, halation and bloom.
- [x] Saved looks, still gallery and split screen comparison.
- [ ] Grade a clip, a group, a track or the whole timeline. *So far: Copy independent grades to ungraded group or track clips, or add an adjustment covering the current timeline. Later edits are not linked to the copies.*

**Measure and manage**
- [x] Waveform, RGB parade, vectorscope, histogram and false colour, live on the graphics card
- [x] Clipping and legal range warnings
- [ ] Colour management for Rec.709, Rec.2020, P3, sRGB, camera log formats and ACES
- [ ] 32-bit float processing
- [ ] HDR grading and export in HDR10 and HLG
- [ ] Monitor calibration profiles and a clean output on a second screen

## 0.7: large projects and professional work

**Speed**
- [ ] Proxies made in the background, swapped for the originals on export. *So far: works on Linux, scrubbing shows a picture in about 10 ms. Not tried on real Windows and with camera footage.*
- [ ] Background rendering of sections too heavy to play live
- [ ] Bake a clip or a section into a file, and unpack it again
- [x] Editing starts while media is still importing
- [ ] Cache with a size limit, chosen location and one-click cleanup. *So far: Cache size and cleanup controls now include a choice of parent directory on restart. The CLI uses the chosen directory. The native picker remains untried.*
- [ ] Use of several graphics cards
- [ ] Rendering spread over other PCs on your network

**Multicam**
- [ ] Sync any number of cameras by sound, timecode or markers. *So far: Use sound shared through a recorder to align non-overlapping camera takes. Ambiguous repeats are rejected. Timecode and marker sync remain open.*
- [ ] Switch angles live with keys or clicks, then correct the cuts
- [ ] Separate choice of camera and sound source
- [ ] Automatic switching to whoever is speaking

**Media**
- [ ] Bins, smart bins, tags, ratings, notes and search. *So far: The library supports bins, tags, ratings, notes, search and built-in filters. User-defined smart rules remain open.*
- [ ] Camera RAW, ProRes, DNxHR, CineForm, EXR and image sequences
- [x] Copy from camera cards with checksums
- [ ] Collect, trim and archive a project with its media. *So far: Collect complete originals and alternate takes across timelines into a portable folder. Source trimming and compression remain open.*
- [x] Find unused, missing and duplicate media.
- [ ] Say how a file is to be read when it says it wrongly: frame rate, shape of its pixels, rotation, sound channels
- [ ] Old camera, DVD and television footage without comb lines

**Precision**
- [x] Source and program monitors with three-point editing
- [ ] Timecode, drop frame, reel names and burned-in information. *So far: Drop-frame display and entry work at 29.97 and 59.94 fps. Reel metadata and burn-in remain open.*
- [ ] Trim view and typing exact values anywhere. *So far: exact values can be typed everywhere, with sums.*
- [ ] Sound and picture of one clip cut at different places, and still one clip
- [x] Play a few seconds around a cut, again and again while it is trimmed
- [ ] Choose which tracks insert, overwrite and paste go to
- [x] Find any clip, marker or text on the timeline by its name
- [x] Select clips by what they share: the file, the colour, an effect
- [x] Several takes in one place, changed with a key
- [ ] Marks where the same shot is used twice, and where a cut cuts nothing. *So far: The timeline report links to reused video ranges and simple continuous cuts. It skips stills, freeze frames and time-keyed sources.*
- [ ] Compare two versions of a timeline. *So far: Compare snapshots and saved versions in the editor, or use the compare command on saved main timelines. There is no visual difference overlay.*
- [ ] Project templates, version history and notes for reviewers. *So far: the last ten versions of every project are kept.*
- [ ] Shared projects on a network drive, with locks so nobody overwrites work

**Exchange and delivery**
- [ ] EDL, FCPXML, AAF and OpenTimelineIO. *So far: The otio command writes basic cuts, markers, picture and synchronized sound. Retimed clips and alternate audio streams are rejected. Generated titles are omitted. Import, EDL, FCPXML, AAF and nested edits are open.*
- [ ] Import of Premiere, Resolve and CapCut projects, as far as their formats allow
- [x] Export queue, presets, and several formats from one export.
- [ ] Export without re-encoding where a clip was only cut
- [ ] ProRes, DNxHR, transparent video, image sequences and separate audio stems. *So far: Export ProRes 422 or 4444 alpha, DNxHR HQ, 8-bit RGB PNG sequences and aligned solo WAV stems. The canvas is SDR. Stems omit loudness matching and may mix differently. DNxHR requires FFmpeg with dnxhd.*
- [ ] Chapters, metadata, cover image and several audio tracks. *So far: chapters from markers.*
- [ ] Quality check after export: black frames, silence, clipping and flashing. *So far: The qc command detects black frames, silence and possible clipping on the first video and audio tracks. Flashing detection is open.*
- [ ] Watch folders and command line rendering. *So far: command line rendering.*
- [ ] Drag clips and finished videos out into other programs

## 0.8: smart tools

These run on your PC. Models are downloaded only when you first use a tool.

**Picture**
- [ ] Background removal without a green screen †
- [ ] Select any object with a click and follow it through the shot
- [ ] Remove an object and fill in what was behind it
- [ ] Point, planar, face and 3D camera tracking
- [ ] Attach text, stickers, masks and effects to anything tracked
- [ ] Blur faces and number plates automatically
- [ ] Turn horizontal video into vertical while following the subject
- [ ] Upscale, restore, denoise, deblur and colourise old footage
- [ ] Depth maps for relighting, fog and background blur
- [ ] Portrait retouching: skin, light and eye contact

**Sound**
- [ ] Separate voice, music, drums and bass
- [ ] Studio voice from a poor microphone

**Editing**
- [ ] Split a finished video at its scene changes. *So far: Review detected hard cuts, then add markers or split one ordinary video clip in one undo step. Dissolves and variable speed remain open.*
- [ ] Find highlights in long recordings and suggest short clips
- [ ] First rough cut from raw footage, fully editable afterwards
- [ ] Montage from chosen clips that fits the music by itself
- [ ] Search footage by describing what is in it
- [ ] Suggest matching sound effects and cutaway shots from your own library

## 0.9: customisation and plugins

**Settings**
- [ ] One searchable settings window that covers everything the editor does. *So far: searchable, does not cover everything yet.*
- [ ] General: language, start screen, autosave, undo depth, units, default lengths. *So far: autosave, undo depth, size of the interface.*
- [ ] Performance: graphics card, decoder, memory, threads, cache, preview quality. *So far: The existing decoder, cache and preview controls now include a low-memory option, adaptive preview and cache directory choice. GPU and thread controls remain open.*
- [ ] Timeline: snapping, ripple rules, track heights, clip labels, scroll and zoom behaviour
- [ ] Preview, audio device, colour, export, privacy and file location settings
- [ ] Settings per project that override the global ones
- [ ] Profiles, reset per setting, and export and import of everything

**Controls**
- [ ] Every action can be bound to keys, mouse buttons and gestures. *So far: keys.*
- [x] Presets for Premiere, Resolve, Final Cut, After Effects, Vegas and CapCut
- [ ] Key sequences, different keys per panel, conflict warnings and a printable key map. *So far: Conflict warnings and a printable shortcut map include custom bindings. Key sequences and per-panel bindings remain open.*
- [x] Command palette to search and run any action
- [ ] Macros: record steps and replay them. *So far: Record and replay timeline commands in one undo step. Recordings are session-only and omit typed values, drags and file operations.*
- [ ] MIDI controllers, Stream Deck, jog wheels, grading panels, pen tablets and gamepads

**Interface**
- [ ] Panels you can dock, float, stack, hide and move to other screens. *So far: all but floating and other screens.*
- [x] Saved workspaces for cutting, colour, sound, captions and animation.
- [ ] One interface that unfolds as you need more, instead of a simple and a full mode
- [ ] Themes, accent colours, font size, density and custom toolbars. *So far: accent colour and size.*
- [ ] Custom default values for every clip, effect and transition

**Languages**
- [ ] Every text of the program in one place, with a test that finds forgotten ones
- [ ] Language of the system by default, changed in the settings without a restart
- [ ] English and Russian first, then German, Spanish, Portuguese, French, Polish, Ukrainian, Turkish, Chinese, Japanese and Korean
- [ ] Plural forms, numbers, dates and units as each language has them
- [ ] Room for longer words, fonts for every script, and a mirrored layout for right-to-left languages
- [ ] Search finds commands and settings in the own language and in English
- [ ] Translations anyone can correct on a website, checked before they come into a release
- [ ] Guide, templates and release notes in those languages too

**Plugins**
- [ ] Plugins for effects, transitions, generators, text styles, importers, exporters, panels and tools
- [ ] Large transition library, ours and from others
- [ ] Shader effects and transitions as a single file, reloaded while you edit it
- [ ] Scripting for automation and batch work
- [ ] Plugins run isolated, ask before touching files or the network, and cannot take the editor down
- [ ] Stable plugin interface with version checks, documentation, examples and a starter template
- [ ] Plugin manager: install, update, switch off, and safe mode without plugins
- [ ] OpenFX video plugins and VST3 audio plugins

**Library**
- [ ] Local library for templates, stickers, sounds, music, LUTs, fonts and presets
- [ ] Templates with slots, where you only drop in your own media
- [ ] Free community packs, with the licence of each item shown
- [ ] Brand kits: logo, colours, fonts and intro in one place

**Capture and sharing**
- [ ] Record the screen, a window, a game, the webcam and each sound source separately
- [ ] Show key presses, highlight the cursor and zoom on clicks
- [ ] Safe zones for TikTok, Reels and Shorts. *So far: Adjustable TikTok, Reels and Shorts guides use estimated margins alongside the general safe areas and 9:16 guide. Device layouts vary.*
- [ ] Optional upload to YouTube, TikTok and other sites, using your own account
- [ ] Thumbnail maker

## 1.0: ready for production

rustcut counts as production ready when every box above and below is ticked.

**Your work is safe**
- [x] Killing the editor at any moment loses at most 30 seconds of work
- [x] A full disk, a missing file or a broken video gives a clear message, not a crash
- [ ] Projects from any earlier release still open. *So far: Upstream reports compatibility with earlier releases. The new render test opens a legacy version-one project with absent optional fields. Testing every released version is still open.*
- [x] Rolling backups of every project
- [ ] A project file from a stranger cannot run code or reach the network. *So far: only local files are opened and all values are checked, nobody has attacked it yet.*

**Exports are right**
- [x] Automatic tests compare exported frames, colours and sound with known results
- [ ] Sound and picture stay within one frame of each other over a two hour export. *So far: within 2 ms after 13 minutes, longer was not measured.*
- [ ] Exports play correctly in Windows, in browsers and on phones, and upload to YouTube and TikTok

**It is fast enough**
- [ ] 1080p60 with three video layers plays without dropped frames on a mid-range PC
- [ ] 4K edits smoothly on the same PC with proxies
- [ ] A two hour project with 1,000 clips stays responsive, and memory use stays level. *So far: 1,000 clips take about 1 ms per picture on the timeline, memory over hours was not measured.*
- [ ] A low-end mode for laptops with 8 GB of memory and no graphics card. *So far: Low-memory playback limits the preview to 360p and the recent-frame cache to 96 MiB. No 8 GB laptop run.*
- [ ] Lowers the preview by itself when a computer can not keep up, and says so. *So far: At 1× speed, skipped playhead frames can trigger a lower preview resolution and a brief notice. Pausing restores the requested size. No native real-time benchmark.*
- [x] Next to no power used while nothing happens

**It works on other PCs**
- [ ] Tested on real NVIDIA, AMD and Intel graphics, on Windows 10 and 11. *So far: runs on one real Windows PC, and all tests pass on Windows at GitHub.*
- [ ] Keeps working when hardware encoding is missing or the graphics driver restarts. *So far: falls back to the processor, also in the middle of an export, a driver restart was not tried.*
- [ ] Correct on high-DPI screens, on mixed screens and with file names in any language. *So far: file names in any language.*

**Everyone can use it**
- [ ] Full keyboard control, screen reader support, high contrast, reduced motion and colour-blind safe scopes
- [ ] First-start tour, help inside the app, user guide and video tutorials
- [ ] Double click on a project opens it, and videos offer "Open with rustcut"

**It is ready to hand out**
- [ ] Installer and portable zip, signed so Windows does not warn about them. *So far: The portable package rejects failed builds and incomplete DLL sets. An installer and production signing are still open.*
- [ ] Updates inside the app, with stable and beta channels and a way back. *So far: asks, checks a signature and installs, with release, staging, beta and alpha channels. There is no way back yet.*
- [ ] Crash reports you can read first and choose to send, and no tracking
- [ ] A page that shows everything rustcut ever sends or fetches, with a switch for each
- [ ] Clean uninstall that asks what to keep
- [ ] Licence chosen, with the terms of FFmpeg and every model met. *So far: The GPLv3 package includes FFmpeg and dependency notices. Packaging now collects more font notices. Legal review and release compliance are outside these tests.*
- [ ] Public beta finished, with no known bug that loses work or breaks an export

## After 1.0

- [ ] Linux and macOS versions. *So far: Linux builds come with every test version.*
- [ ] Editing one project together, live
- [ ] Remote for phones, and sending clips from a phone to the editor
- [ ] Live production: switching, overlays and streaming
- [ ] Generated video, images and music from local models

## Who it has to work for

If one of these people cannot finish their job in rustcut 1.0, something is missing from the lists above.

| Who | What they lean on most |
|---|---|
| Short video creators | Captions, templates, vertical reframing, beat cuts |
| YouTubers and streamers | Edit by text, silence removal, highlights, screen recording |
| Edit and montage makers | Speed ramps, tweens, shake, glitch, beat sync |
| Motion designers | Graph editor, expressions, shapes, 3D, node view |
| Film and documentary editors | Multicam, bins, three-point editing, exchange formats |
| Colourists | Scopes, wheels, colour management, HDR |
| Podcasters and musicians | Mixer, voice cleanup, automatic camera switching, visualisers |
| Teachers and companies | Screen recording, brand kits, translated captions, simple mode |
| Developers | Plugins, shaders, scripting, command line |

## Not planned

- Paid tiers, watermarks, export limits or required accounts
- Uploading your footage anywhere unless you ask for it
- Own video codecs. FFmpeg does this well

## Suggesting a feature

Open an issue and describe what you were trying to make, and how the editor you use now does it. That helps more than the feature's name.
