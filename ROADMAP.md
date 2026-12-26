# rustcut roadmap

rustcut is a free video editor for Windows, written in Rust. The goal is one editor that covers every kind of editing, from a ten second meme to a feature film. Exports have no watermark, no limit and no account.

## Where we are

Last updated on 25 December 2026. The first test versions run on Windows and Linux. You can import, cut, animate, mix and export a real video.

**Being built right now**
- Wave 1: an effects engine, speed ramps and slow motion, sound effects, sound tools, and the open ends of 0.1
- Instant scrubbing: small quick copies of the footage made in the background, never used for exports

**Known weak spots**
- Jumping to a far away frame takes 0.3 to 0.5 seconds, the quick copies above are meant to fix that
- Nobody has checked yet how the sound effects sound, only that their numbers are right

**After that:** the rest of 0.1 on real graphics cards, then speed ramps (0.2), effects and masks (0.3) and automatic captions (0.4).

**Decisions that stay**
- One GPU renderer for both the preview and the export, using DirectX 12 on Windows
- FFmpeg does the decoding and encoding, as a separate program next to the editor
- Everything runs on your PC, including speech to text and the smart tools

## Where we are going

Version 1.0 is the full editor: every list from 0.1 to 0.9, plus the production checklist.

| Release | What it adds | Done | Started | Items |
|---|---|---|---|---|
| 0.1 | Cut a real video and export it | 44 | 3 | 47 |
| 0.2 | Animate anything: keyframes, tweens, speed ramps | 27 | 2 | 29 |
| 0.3 | Effects, masks, green screen, transitions, 3D | 22 | 12 | 36 |
| 0.4 | Text, speech to text, captions, editing by transcript | 6 | 10 | 28 |
| 0.5 | Mix, clean up and record sound | 21 | 4 | 25 |
| 0.6 | Full colour grading and HDR | 4 | 7 | 17 |
| 0.7 | Huge projects, multicam, professional formats | 3 | 9 | 40 |
| 0.8 | Background removal, tracking and other smart tools | 2 | 4 | 18 |
| 0.9 | Settings, languages, keybinds, themes, plugins, templates | 7 | 13 | 44 |
| 1.0 | **Ready for production:** safe, tested, fast, packaged | 5 | 11 | 27 |

**Until production:** 141 of 311 done, 75 started.

Each release works on its own. From 0.1 on you can cut and export real videos, and every release after that adds one area.

A box is ticked when all of it is built and was tested or seen working. When only a part is there, or nobody has tried it on real hardware or footage, the box stays open and says so.

† Reviews from 2026 report this as paid or limited in CapCut's free plan. They disagree on the exact limits.

## 0.1: cut and export

**Import**
- [ ] Open MP4, MOV, MKV, WebM, AVI, GIF, common audio files and images, by button or drag and drop. *So far: 49 kinds of video, 31 of sound and 26 of pictures are tested, also with the Windows ffmpeg. Dropping files and folders from the desktop was not tried on Windows since they line up in order.*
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
- [ ] Keyframes (keypoints) on every number, colour, point and switch in the editor, effects included. *So far: clips, texts, effects, masks, materials and sound effects, not visualisers.*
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
- [x] Loops that go by the sound: with every hit in a part of it, or as strong as it is loud, drawn in a small equaliser. *In and out animations do not.*

**Linked animation**
- [x] Parent layers to other layers or to an invisible controller
- [x] Link one property to another
- [x] Expressions: small formulas that drive a property
- [ ] Drive any property from the sound, by volume or by frequency band. *So far: every number of the picture, of effects, masks and materials. Not colours, visualisers and sliders of sound effects, and volume and pan follow the beat but not how loud something is.*

**Speed**
- [x] Speed ramps with a curve editor and ready-made curves
- [x] Time remapping with keyframes
- [x] Slow motion that generates in-between frames
- [x] Motion blur for animated layers

## 0.3: effects and compositing

**Layers**
- [x] All common blend modes
- [x] Adjustment layers
- [ ] Compound clips you can still edit inside, and several timelines in one project. *So far: all of it is built and was tried in the window with a software renderer, nobody has used it on a real graphics card or on Windows. Slow motion of a compound clip repeats frames.*
- [x] Track mattes: use one layer's shape or brightness to cut another
- [x] Shape layers: rectangle, ellipse, polygon, star, line, arrow and free path, with stroke, fill, gradients and trim path
- [x] Freehand drawing on the video. *Pressure of a pen is read where the system tells it, that was not tried with a real one.*
- [x] Solid colour, gradient, noise and pattern generators. *So far: 38 ready ones under Materials, also paper, film, lights, stars and colour bars.*
- [ ] Stickers, emoji, GIFs and Lottie animations. *So far: all emoji, and GIF, APNG and WebP that go round. No Lottie, docs/DECISIONS.md says why.*
- [x] Split screens, picture in picture and gameplay with webcam from ready-made layouts
- [ ] Progress bar, timer and countdown. *So far: all three are there, with one look each for the timer and the countdown. Their figures are our own, another font is not possible yet.*
- [ ] Node view for complex compositing

**Masks and keying**
- [x] Shape and pen masks with feather, expand, invert and combine
- [x] Animated masks and frame-by-frame rotoscoping
- [ ] Green and blue screen removal with spill cleanup, edge control and garbage mask. *So far: works, also on real footage of a tester, but hair loses some of its edge.*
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
- [ ] Save effect stacks, and copy them between clips. *So far: saving and applying works, copying was not tried.*

**Transitions**
- [x] A small collection of really good transitions: slides, spins, zooms, blurs, glitches, light leaks, shapes and luma wipes. The large library comes with 0.9
- [x] Adjustable length, direction, easing and alignment for each one
- [x] Apply one transition to every cut at once
- [ ] Morph cut that hides a jump in an interview

**3D**
- [ ] Layers in 3D space, with camera, lights, shadows and depth of field. *So far: all of it is built and was tried in the window with a software renderer: ready scenes, camera moves, handles, focus on a layer, three kinds of light, a floor. On Windows with a real graphics card two people tried the ready title in a room, the rest not yet.*
- [ ] 3D text and imported 3D models. *So far: text, shapes, emoji, logos, photos and videos in 3D can be thick, with edges, six materials, 14 ready looks and keys on every value. A gold title plays smoothly on a tester's graphics card. Models can not be imported.*
- [ ] 360° video: view, reframe and export. *So far: files are recognised or get a hint, a flat view, small planet and tunnel with keys on everything, looking around with the mouse, 360° timelines with flat titles in them, and exports that say what they are. Tried with made-up footage and a software renderer, no camera file and no upload yet.*

## 0.4: text and captions

**Text**
- [ ] Several styles in one text, with kerning, line spacing, paragraph boxes and alignment. *So far: alignment, one style per text.*
- [ ] Multiple outlines and shadows, gradients, textures, glow and background shapes. *So far: one outline, one shadow and a background box.*
- [ ] Text on a path, curved text, vertical text and variable fonts
- [ ] Right-to-left and complex scripts, colour emoji, fallback for missing letters. *So far: built in, not tried yet.*
- [ ] Animation per letter, word or line: typewriter, wave, scramble, bounce, counter. *So far: typewriter, rise, pop, fly, wave and jitter.*
- [ ] Title, lower third, credit roll and chat bubble templates. *So far: 12 ready text styles.*
- [ ] Favourite fonts, fonts straight from a file, and projects that carry their fonts along
- [ ] Spelling check for texts and captions

**Speech to text**
- [ ] Transcribe on your PC with no upload and no limit, using the graphics card when possible †. *So far: works on the processor in Russian and English. The graphics card was only tried with a software driver, Windows only as far as starting it, the Mac not at all.*
- [ ] Choice of model size, from fast to most accurate. *So far: a fast one for 25 languages of Europe and one for 99.*
- [ ] Automatic language detection and mixed languages. *So far: built in, mixed languages were not tried.*
- [x] Timing for every word
- [ ] Custom word list for names and terms
- [ ] Label who is speaking
- [ ] Search everything that was said across all media

**Captions**
- [x] Automatic captions in one click †
- [x] Highlight, pop or colour each word as it is spoken
- [ ] Caption styles you can save, and one change that restyles them all. *So far: one change for the whole list, with the ready text styles.*
- [x] Caption list for fast correcting, splitting, merging and shifting
- [ ] Limits for line length, line count and reading speed
- [ ] Translate captions, with several languages in one project. *So far: every language has a list of its own and can be a track of its own in the video.*
- [x] Import and export SRT, VTT and ASS, burned in or as a separate track
- [x] Find and replace in all captions, and a mark on words the computer was not sure about.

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
- [x] Isolate a voice: keys and traffic get far quieter too. *Barking, other people and short dry clicks mostly stay.*
- [x] Old recordings: a worn cassette or record with wobble, hiss, crackle, dropouts and one knob for the age
- [x] Repair recordings that were too loud
- [x] One-click voice enhancement

**Tools**
- [ ] Record voice into the timeline, with countdown, takes and input monitoring. *So far: all built and tested with a computed microphone, nobody has tried a real one.*
- [x] Teleprompter next to the recording
- [x] Hear the sound while scrubbing
- [x] Fill holes in speech with the quiet of the same room
- [x] Lower the music automatically when someone speaks
- [ ] Find beats, mark them and snap cuts to them. *So far: works on computed songs from 60 to 180 beats per minute, not tried with real music.*
- [x] Find all sounds like one you point at, a kick or a snare, and put markers on them to cut at
- [x] Sync separate recordings by sound, also when their clocks run apart
- [x] Loudness meter, and targets for YouTube, TikTok, Spotify and broadcast
- [x] Spectrogram view, with repair by painting
- [ ] Fit music to a chosen length. *So far: works on computed songs, not tried with real music.*
- [x] Audio visualisers: bars, waves and circles
- [ ] Search sounds at freesound.org, listen, add them, and copy the credits. *So far: all built and tried with a stand-in for Freesound, nobody has tried the real one. Everybody needs a key of their own.*

## 0.6: colour

**Correct**
- [x] Exposure, contrast, highlights, shadows, whites, blacks, saturation, vibrance, temperature and tint
- [ ] White balance picker, automatic balance and matching one clip to another. *So far: all but matching clips.*
- [ ] Wheels for lift, gamma, gain and offset, plus log wheels. *So far: all but the log wheels.*
- [ ] RGB curves, and hue, saturation and brightness curves against each other. *So far: curves for all colours, for red, green and blue, and for the brightness.*

**Grade**
- [x] Adjust only a chosen colour, brightness range or masked area
- [ ] Skin tone tools. *So far: skin can be chosen like a colour.*
- [x] Grading steps you can stack, switch off, mix and reorder
- [x] LUTs: import, preview, strength and export
- [ ] Film looks with grain, halation and bloom. *So far: 28 ready-made looks on your own footage, with grain and glow, no halation.*
- [ ] Saved looks, still gallery and split screen comparison. *So far: saved looks.*
- [ ] Grade a clip, a group, a track or the whole timeline

**Measure and manage**
- [ ] Waveform, RGB parade, vectorscope, histogram and false colour, live on the graphics card. *So far: all but false colour. Not tried on a real graphics card yet.*
- [ ] Clipping and legal range warnings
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
- [ ] Cache with a size limit, chosen location and one-click cleanup. *So far: limit and cleanup, not the location.*
- [ ] Use of several graphics cards
- [ ] Rendering spread over other PCs on your network

**Multicam**
- [ ] Sync any number of cameras by sound, timecode or markers
- [ ] Switch angles live with keys or clicks, then correct the cuts
- [ ] Separate choice of camera and sound source
- [ ] Automatic switching to whoever is speaking

**Media**
- [ ] Bins, smart bins, tags, ratings, notes and search. *So far: a filter by name.*
- [ ] Camera RAW, ProRes, DNxHR, CineForm, EXR and image sequences
- [ ] Copy from camera cards with checksums
- [ ] Collect, trim and archive a project with its media
- [ ] Find unused, missing and duplicate media. *So far: missing files.*
- [ ] Say how a file is to be read when it says it wrongly: frame rate, shape of its pixels, rotation, sound channels
- [ ] Old camera, DVD and television footage without comb lines

**Precision**
- [x] Source and program monitors with three-point editing
- [ ] Timecode, drop frame, reel names and burned-in information
- [ ] Trim view and typing exact values anywhere. *So far: exact values can be typed everywhere, with sums.*
- [ ] Sound and picture of one clip cut at different places, and still one clip
- [ ] Play a few seconds around a cut, again and again while it is trimmed
- [ ] Choose which tracks insert, overwrite and paste go to
- [ ] Find any clip, marker or text on the timeline by its name
- [ ] Select clips by what they share: the file, the colour, an effect
- [ ] Several takes in one place, changed with a key
- [ ] Marks where the same shot is used twice, and where a cut cuts nothing
- [ ] Compare two versions of a timeline
- [ ] Project templates, version history and notes for reviewers. *So far: the last ten versions of every project are kept.*
- [ ] Shared projects on a network drive, with locks so nobody overwrites work

**Exchange and delivery**
- [ ] EDL, FCPXML, AAF and OpenTimelineIO
- [ ] Import of Premiere, Resolve and CapCut projects, as far as their formats allow
- [ ] Export queue, presets, and several formats from one export. *So far: presets, and a queue: what is exported while an export runs waits its turn, in the state the project had then. Each format is its own entry. Closing rustcut forgets those that wait, it says so first.*
- [ ] Export without re-encoding where a clip was only cut
- [x] ProRes, DNxHR, transparent video, image sequences and separate audio stems
- [ ] Chapters, metadata, cover image and several audio tracks. *So far: chapters from markers.*
- [ ] Quality check after export: black frames, silence, clipping and flashing
- [ ] Watch folders and command line rendering. *So far: command line rendering.*
- [ ] Drag clips and finished videos out into other programs

## 0.8: smart tools

These run on your PC. Models are downloaded only when you first use a tool.

**Picture**
- [ ] Background removal without a green screen † *So far: finds people in videos and photos, in the background and without a graphics card. Not things or animals, and one can not paint what was missed.*
- [ ] Select any object with a click and follow it through the shot. *So far: a box drawn around it, or one of a usual size with a click, is followed both ways.*
- [ ] Remove an object and fill in what was behind it
- [ ] Point, planar, face and 3D camera tracking. *So far: things and flat surfaces with four corners, not the camera.*
- [x] Attach text, stickers, masks and effects to anything tracked
- [ ] Blur faces and number plates automatically. *So far: one that somebody marked is blurred through the whole clip.*
- [x] Turn horizontal video into vertical while following the subject
- [ ] Upscale, restore, denoise, deblur and colourise old footage
- [ ] Depth maps for relighting, fog and background blur
- [ ] Portrait retouching: skin, light and eye contact

**Sound**
- [ ] Separate voice, music, drums and bass
- [ ] Studio voice from a poor microphone

**Editing**
- [ ] Split a finished video at its scene changes
- [ ] Find highlights in long recordings and suggest short clips
- [ ] First rough cut from raw footage, fully editable afterwards
- [ ] Montage from chosen clips that fits the music by itself
- [ ] Search footage by describing what is in it
- [ ] Suggest matching sound effects and cutaway shots from your own library

## 0.9: customisation and plugins

**Settings**
- [ ] One searchable settings window that covers everything the editor does. *So far: searchable, does not cover everything yet.*
- [ ] General: language, start screen, autosave, undo depth, units, default lengths. *So far: language, autosave, undo depth, size of the interface.*
- [ ] Performance: graphics card, decoder, memory, threads, cache, preview quality. *So far: decoder, cache and preview quality.*
- [ ] Timeline: snapping, ripple rules, track heights, clip labels, scroll and zoom behaviour
- [ ] Preview, audio device, colour, export, privacy and file location settings
- [ ] Settings per project that override the global ones
- [ ] Profiles, reset per setting, and export and import of everything
- [x] Your Discord profile can say what you are doing in rustcut, never a name or a picture. Off until you switch it on

**Controls**
- [ ] Every action can be bound to keys, mouse buttons and gestures. *So far: keys.*
- [x] Presets for Premiere, Resolve, Final Cut, After Effects, Vegas and CapCut
- [ ] Key sequences, different keys per panel, conflict warnings and a printable key map. *So far: conflict warnings.*
- [x] Command palette to search and run any action. It also finds effects, emoji, clips, markers, files and settings
- [ ] Macros: record steps and replay them
- [ ] MIDI controllers, Stream Deck, jog wheels, grading panels, pen tablets and gamepads

**Interface**
- [ ] Panels you can dock, float, stack, hide and move to other screens. *So far: all but floating and other screens.*
- [ ] Saved workspaces for cutting, colour, sound, captions and animation. *So far: cutting, long footage, animation and sound, and pages of your own.*
- [ ] One interface that unfolds as you need more, instead of a simple and a full mode
- [ ] Themes, accent colours, font size, density and custom toolbars. *So far: accent colour and size.*
- [ ] Custom default values for every clip, effect and transition

**Languages**
- [x] Every text of the program in one place, with a test that finds forgotten ones
- [x] Language of the system by default, changed in the settings without a restart
- [ ] English and Russian first, then German, Spanish, Portuguese, French, Polish, Ukrainian, Turkish, Chinese, Japanese and Korean. *So far: English and Russian.*
- [x] Plural forms, numbers, dates and units as each language has them
- [ ] Room for longer words, fonts for every script, and a mirrored layout for right-to-left languages *So far: letters of every script are drawn with fonts of the system, names from right to left are in order. Not yet: text fields, where egui puts words from left to right and the caret a few letters beside its place.*
- [x] Search finds commands and settings in the own language and in English
- [ ] Translations anyone can correct on a website, checked before they come into a release. *So far: a .po file that needs no programming, not on a website.*
- [ ] Guide, templates and release notes in those languages too

**Plugins**
- [ ] Plugins for effects, transitions, generators, text styles, importers, exporters, panels and tools
- [ ] Large transition library, ours and from others
- [ ] Shader effects and transitions as a single file, reloaded while you edit it
- [ ] Scripting for automation and batch work
- [ ] Plugins run isolated, ask before touching files or the network, and cannot take the editor down
- [ ] Stable plugin interface with version checks, documentation, examples and a starter template
- [ ] Plugin manager: install, update, switch off, and safe mode without plugins
- [ ] OpenFX video plugins, and VST3 and CLAP audio plugins in the mixer

**Library**
- [ ] Local library for templates, stickers, sounds, music, LUTs, fonts and presets
- [ ] Templates with slots, where you only drop in your own media
- [ ] Free community packs, with the licence of each item shown
- [ ] Brand kits: logo, colours, fonts and intro in one place

**Capture and sharing**
- [ ] Record the screen, a window, a game, the webcam and each sound source separately. *So far: all of it on Windows and on Linux with X11, seen working on a virtual X11 screen only. Nobody has tried a real webcam, the sound of the computer or Windows. No Wayland and no Mac.*
- [ ] Show key presses, highlight the cursor and zoom on clicks
- [ ] Safe zones for TikTok, Reels and Shorts. *So far: general safe areas and a 9:16 guide.*
- [ ] Optional upload to YouTube, TikTok and other sites, using your own account
- [ ] Thumbnail maker

## 1.0: ready for production

rustcut counts as production ready when every box above and below is ticked.

**Your work is safe**
- [x] Killing the editor at any moment loses at most 30 seconds of work
- [x] A full disk, a missing file or a broken video gives a clear message, not a crash
- [ ] Projects from any earlier release still open. *So far: tested for the versions so far.*
- [x] Rolling backups of every project
- [ ] A project file from a stranger cannot run code or reach the network. *So far: files on other computers are only opened after a yes to that computer, and all values are checked.*

**Exports are right**
- [x] Automatic tests compare exported frames, colours and sound with known results
- [ ] Sound and picture stay within one frame of each other over a two hour export. *So far: within 2 ms after 13 minutes, longer was not measured.*
- [ ] Exports play correctly in Windows, in browsers and on phones, and upload to YouTube and TikTok

**It is fast enough**
- [ ] 1080p60 with three video layers plays without dropped frames on a mid-range PC
- [ ] 4K edits smoothly on the same PC with proxies
- [ ] A two hour project with 1,000 clips stays responsive, and memory use stays level. *So far: 1,000 clips take about 1 ms per picture on the timeline, memory over hours was not measured.*
- [ ] A low-end mode for laptops with 8 GB of memory and no graphics card
- [ ] Lowers the preview by itself when a computer can not keep up, and says so
- [x] Next to no power used while nothing happens

**It works on other PCs**
- [ ] Tested on real NVIDIA, AMD and Intel graphics, on Windows 10 and 11. *So far: runs on one real Windows PC, and all tests pass on Windows at GitHub.*
- [ ] Keeps working when hardware encoding is missing or the graphics driver restarts. *So far: falls back to the processor, also in the middle of an export, a driver restart was not tried.*
- [ ] Correct on high-DPI screens, on mixed screens and with file names in any language. *So far: file names in any language.*

**Everyone can use it**
- [ ] Full keyboard control, screen reader support, high contrast, reduced motion and colour-blind safe scopes
- [ ] First-start tour, help inside the app, user guide and video tutorials. *So far: the tour, in the real window on an example film.*
- [ ] Double click on a project opens it, and videos offer "Open with rustcut". *So far: on a Mac.*

**It is ready to hand out**
- [ ] Installer and portable zip, signed so Windows does not warn about them. *So far: portable zip, 49 MB with ffmpeg and speech inside, not signed.*
- [ ] Updates inside the app, with stable and beta channels and a way back. *So far: asks, checks a signature and installs, with release, staging, beta and alpha channels. There is no way back yet.*
- [ ] Crash reports you can read first and choose to send, and no tracking
- [ ] A page that shows everything rustcut ever sends or fetches, with a switch for each
- [ ] Clean uninstall that asks what to keep
- [ ] Licence chosen, with the terms of FFmpeg and every model met. *So far: GPL version 3, and the licences of ffmpeg and all libraries come with every download. The models for speech are named in every download.*
- [ ] Public beta finished, with no known bug that loses work or breaks an export

## After 1.0

- [ ] Linux and macOS versions. *So far: Linux builds come with every test version. rustcut.app for Macs with an Apple chip is built and tested at GitHub, nobody has used it on a Mac of their own yet. No version for Intel Macs, no Apple certificate.*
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
