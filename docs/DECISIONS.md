# Decisions, and why

New ones go on top of their section. If you want to change one, bring a reason that was not known then.

## Product

- **Easy first, deep behind it.** The owner loves CapCut for being easy, and wants the strengths of all big editors united. Never leave power out, fold it away. (UI.md)
- **CapCut's keys are the defaults,** presets exist for the others.
- **Show the thing, numbers second.** The first details panel was a list of sliders and switches, and was rejected as "bunch of slides and toggles". Prefer a picture one can grab: a canvas, a waveform, a curve.
- **Ask before anything is lost.** Replacing a file on export needs its own click, the big button is the harmless one. Wish of an early tester.
- **Updates ask,** at every start, and can be switched off. Security fixes ask anyway. "Not now" always works, nobody is locked out of their project.
- **The first video sets** size and frame rate, the first clip fits itself into the timeline, tracks make themselves, projects save themselves.
- **GPL version 3 only.** Chosen so nobody can close it again.

## Technology

- **The Mac package is one folder that needs nothing else:** rustcut.app with our own ffmpeg inside, for Apple's chips only, because nobody here can try an Intel Mac. It is signed "ad hoc", a certificate costs 99 dollars a year. The price is that everyone has to allow it once by hand. Updates come without that question, because only browsers mark what they load.
- **Shortcuts are saved with "Ctrl" on every system** and shown as Cmd on a Mac, so settings and presets are the same everywhere.
- **egui, not another ui library.** Compared in December 2026: GPUI can not show an outside GPU texture on Windows, Slint marks that as unstable and has no docking, iced calls itself experimental, web views would need the picture to go through a browser. egui shows our texture directly. Generic looks come from styling, not from the library.
- **ffmpeg as a separate program,** not linked. Every format and all hardware encoders work, a crash in a decoder does not take the editor down, licences stay simple. The price is about 0.3 s to start one, which is why proxies exist.
- **Our own small ffmpeg for Windows** (tools/ffmpeg.sh): 15 MB instead of 130 MB zipped. It opens everything ffmpeg can open by itself, and has only the encoders and filters we use.
- **One renderer for preview and export.** What you see is what you get, by construction.
- **Composite in Rec.709 as people see it,** not in linear light. That is what the consumer editors do, and what users expect from opacity and blends. Colour management (0.6) may add a linear mode.
- **HDR becomes SDR with SDR white at 203 nits** (ITU-R BT.2408), and only what is brighter gets bent. The curve that comes with every ffmpeg recipe (hable at 100 nits) made normal scenes a fifth darker. It is one table for picture and thumbnail, computed in `media/hdr.rs`, because ffmpeg's own HLG makes colours too strong.
- **The words in the history come from comparing two projects,** like undo itself. Nobody has to name a step, and an edit that `model/words.rs` does not know is told in general words that are still true. Selected clips are counted first, those that only made room are not.
- **The start page lies over an empty project,** which is why nothing about it can stand in the way: a dropped file, a key or a menu goes to that project, and with the first change the page is gone. Somebody without projects never sees it.
- **A clip that is switched off is gone for everyone but the timeline.** No picture, sound, transition into it, chapter or export, and the video ends before one at the end. Hidden and muted tracks do count for the length.
- **"Close all gaps" takes out time, not space.** Only moments in which no unlocked track has a clip go. Packing each track for itself would tear picture, titles and music apart. For one track there is a command of its own.
- **With the magnet on, lifting a range closes it on all tracks.** The main track can not have a gap then, and if only it moved the others would no longer fit.
- **Flipping a clip also swaps its crop,** so what was cropped away stays away.
- **A replaced file keeps the clip's length,** or shortens the clip when the new file is shorter. "Everywhere" keeps the moment each clip starts at, a single clip shows the new file from its beginning.
- **Effects work on the picture before it is placed.** Scaling a clip scales its blur with it, a zoom does not change the look, and a shadow turns with the clip. Crop and mask come before, blend mode last. That is the order of After Effects.
- **A transition gets two finished pictures of the canvas,** not two clips. Then it needs to know nothing about texts, effects, blur or places, and every new one is a shader. It costs two textures and a pass, which a graphics card does not notice.
- **New transitions lie in the middle of the cut,** like in Premiere and Final Cut, so both clips give half of the extra footage. Where a file has no more its picture stands still, the timeline shows those frames striped and the details panel says how long. No clip is moved or cut for a transition, and it is never refused. Older projects keep theirs after the cut.
- **Shake reduction looks at the whole file once,** in the background, and keeps the way of the camera in the cache. It takes away what differs from a straight line through the frames around, so a pan stays a pan. One size for the whole clip: a crop that changes would be a new movement. With the limit reached it repairs less instead of cutting more. Flicker removal uses the same look at the file.
- **The blurred background is an effect** that the renderer draws as a layer below its clip, so it has values, keys and a switch like all others and needs no second clip.
- **A compound clip is a `Media` with a timeline inside.** Trimming, speed, fades, replacing and the library then work without knowing about it. About 200 places say `p.tracks` for "the open timeline" and are right.
- **A compound clip that shows its timeline to the end stays that long** when the timeline changes, and what comes after it makes room. In editors that leave the old length people forget to pull the clip longer and wonder where the end is.
- **On the magnetic main track a compound clip is exactly as long as the main clips in it.** What reaches past them is cut there and the rest stays outside. Then nothing else moves and the video looks the same as before.
- **What belongs together goes in together:** clips that follow a clip in it, and those that cut it. When all clips in it follow the same one outside, the compound clip follows in their place.
- **Export means the whole video,** also for somebody who is inside of a compound clip. The window says so and offers the inner timeline.
- **Projects with several timelines are version 2,** all others stay 1. An older rustcut refuses them instead of saving them without half of their clips.
- **The outline of a shape is a mask.** Points, curves, keys on points, the pen and the handles are the same code for both. A path is as large as it is: moving a point moves the middle of the clip, and `settle_outline` moves the clip against it, so nothing else goes anywhere.
- **Shapes are drawn on the processor** with zeno, which cosmic-text brings along. They are small and rarely change, sharp corners and dashes are right, and every computer makes the same pixels. The corners below 90 degrees are ours, zeno cuts them off.
- **Arrows and boxes draw themselves from the start,** as that is what people pay for elsewhere. Right after one was put on the video the player shows all of it until the playhead moves, or it would be gone when the mouse lets go.
- **An emoji is a text with one letter.** So it is sharp at any size and has animations, outline and shadow at once. The font is Twemoji as layers of plain colours (2 MB, 0.9 MB zipped, CC-BY 4.0): Noto needs a renderer for gradients or 10 MB of small pictures. Emoji in every other text come from it too, so a project looks the same everywhere.
- **No Lottie yet.** (December 2026) velato needs all of vello, rlottie and ThorVG are C++. rasterlottie is small, in Rust and fits our licence, but is eight months old, by one author, has no effects and expressions and no limits for hostile files. Look at it again when it has grown. Until then a Lottie saved as APNG or WebP works.
- **A GIF goes round for as long as its clip is,** all others end where their file ends. Projects from before keep it as it was.
- **A layout leaves nothing behind but ordinary clips.** It has no box that holds them together, so any clip can be changed afterwards. Letting go of a clip over another one swaps them only when they were beside each other: a small picture over a large one is just moved, the command "Swap the places of two clips" does it there.
- **Shapes, drawing, emoji, materials and layouts share the tab Elements.** Six tabs is what fits, and all of them are things one adds without having a file.
- **A mask lies on the picture and not on the canvas,** so it goes along when the clip moves, and a crop does not shift it. Lengths are parts of the canvas height, a circle stays round on any picture.
- **Every number of a path has keyframes of its own,** not one key with a whole shape. Cutting, speed, copying and the keyframes panel then know nothing about masks. A point that is added is added in every key, so all keys always have the same points.
- **A path that crosses itself has a hole.** Then every line is a real edge, which makes the sharp edge exact and cheap.
- **A matte names a track, not a clip.** Cuts give the right half a new id. A clip that cuts another one at any moment is not shown itself for all of its length, or its letters would flash up before and after the video in them. Other clips of its track are shown. Where nothing lies on that track nothing is seen, as in After Effects.
- **The green screen looks twice.** Skin half in front of green is olive, no colour of the screen. The second look starts from the colours that surely stay close by, and only where the pixel can be a mixture of those and the screen, or white beside yellow would go.
- **A full video keeps its edges under a blur,** only transparent things spread. Dark blurred borders are the first complaint about every editor that does it the other way.
- **Constant project frame rate, exact frames.** Decoders start at the key frame before a moment and hold the last picture shown at that time. That is exact for variable frame rates, plain seeking is not. (media/spec.rs)
- **Sound is decoded once, completely,** into a cache file that is mapped into memory. Random access, waveforms and mixing become trivial, length costs disk and no memory.
- **Between two points of a speed curve the speed changes evenly in time, not over the source.** It looks natural and has a closed formula, so length and frames are exact and nothing is added up in steps.
- **Our own time stretch instead of ffmpeg's atempo.** atempo makes a seam in every grain, testers heard the sound "tear", and it can not follow a curve. Ours goes on undisturbed as long as it can and never plays the start of a drum twice: 0.04 % stray sound on a voice instead of 10 to 36 %, 27 of 27 hits at half speed where atempo makes 46. On chords both are about equal. (audio/stretch.rs)
- **Made-up frames on the graphics card, not by minterpolate.** Every second frame of real footage left out and made again is off by 4.1 to 5.6 with ours, 4.5 to 7.7 with minterpolate, 8.5 to 10.8 by blending. While it plays the preview blends, an export and a paused picture have the real ones.
- **A clip that follows keeps its own numbers.** It is carried by as much as the one in front has moved since. After Effects rewrites position, scale and rotation of the child instead, and then nobody recognises their numbers and keys. Without the leader everybody stays where they were seen.
- **Formulas are a language of our own,** a dozen functions that are worked out while they are read. An embedded script language would be a library, and projects come from strangers: here nothing can repeat, wait or reach a file.
- **What moves a value is worked out anew for every moment.** Nothing is kept from the frame before, so scrubbing, playing and exporting can not differ.
- **Undo by comparing whole projects.** Projects are small and shared by reference, so there is no command pattern and nothing to forget.
- **The teleprompter counts letters, not lines.** Its place is a letter and its speed is in words a minute, so a change of size or window keeps both, and short lines do not run faster than long ones. The text belongs to the project. PageUp and PageDown go back and on by a sentence while it runs, because remote controls for presentations send those.
- **A ready-made voice is a stack of normal effects with its name on them** (`Effect::voice`), so another one replaces only those, a noise removal before them stays, and each can be opened and changed. All are about as loud as the voice they are made of (test `voices_differ_and_are_equally_loud`). A click puts one on and plays the clip for a few seconds, then the playhead is where it was: nobody can choose a voice by its name.
- **The quiet of a room is a file,** made once and put next to the project like a recording. So it is a clip like any other, with trims, volume and undo. It is not a piece of the recording in a loop: only the spectrum of the quiet moments is taken and the phases are rolled, which can not repeat (audio/room.rs). On a track for sound it goes between the clips, below a video onto a track of its own. A recording whose pauses a gate has emptied gets a message, not the noise of its words.
- **A recording that was too loud is known by the shape of its tops,** not by samples at full scale. A cut top is flat at any volume and stays nearly flat through MP3 and AAC, a natural one gets narrower with the root of its height: of thousands of natural tops none counted as flat, of cut ones 25 to 95 in 100. The effect hears the loudest three minutes of the recording once and keeps the level, and touches nothing below it. The new tops are foretold from the wave around them (audio/declip.rs), at 32 weights and three rounds: more was better for music and worse for voices.
- **What an effect learned about levels moves with the gain of the clip** (`Clip::set_gain`), or noise removal and repairs would miss after "Same level".
- **Moving the playhead is heard, from the start.** Finding a word or a beat by ear is what it is for, Premiere and Resolve do it, and who does not want it finds the ear in the toolbar, Shift+S. It was silent because a held playhead said the same bit over and over. Now every place is played once, for the length of its frame and at least 40 ms, a resting mouse is silent, and pieces of a longer drag are joined where their waves fit, so it sounds like slow or fast playing. Only moving the mouse over clips stays silent.
- **A group or shared effect is a track without clips** (`Project::buses`). Fader, effects, lines and the mixer strip are the same code for both.
- **Sound effects run while playing,** also noise removal and pitch. Only what they learn (noise, hum, loudness of a voice) is worked out once in the background and kept in the project, so the export needs no waiting and sounds the same.
- **On a clip the volume comes before the first echo and after everything else.** A fade then ends the voice and not its reverb, and a quieter clip is not compressed less. Echoes make the project longer.
- **Automation of a track stays where it is when clips move.** It belongs to the time, the volume line of a clip belongs to the clip.
- **DirectX 12, then Vulkan, then OpenGL,** the first that really makes a device.
- **curl and tar of the system for updates.** No network library in the program, Windows has both since 2018.
- **Pages keep the player and the library where they are.** A tester was lost for a second when every panel jumped. A page that only adds a panel starts from how Cut looks, only Assemble has a layout of its own. The mixer sits beside the player and moves under the timeline with one click, for many tracks.
- **No simple mode and full mode.** One interface that unfolds: pages, folded groups, search. Everybody can make it their own.
- **Few and good transitions first,** the large library comes with 0.9.

## Working

- **Tests on a real Windows** run at GitHub for every change of the code, and on a Mac too. Wine let a broken file lock through that stopped all saving on Windows.
- **Features are split over people by area,** the foundation is built first and merged before others build on it.
- **Mathematical exactness is checked, taste is checked by eye.** Both, not one of them.
