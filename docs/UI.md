# How rustcut should feel

rustcut unites the best of every big editor. It opens as easy as CapCut, and everything the professional programs are loved for is one click away, not missing. Two people have to feel at home: someone who has only used CapCut finds everything in the first minute, and someone from Premiere, Resolve, Vegas, After Effects or Final Cut finds the way of working they are used to.

So: simple is the start, never the limit. If a rule below seems to ask for less power, fold the power away, do not leave it out.

## What we take from whom

| From | What |
|---|---|
| CapCut | Tabs with things to add on the left, details on the right that fit the clip, the magnetic main track, one short toolbar, its keys, everything saved by itself |
| Premiere | Panels that dock anywhere, saved layouts, source viewer next to the player with in and out points, insert and overwrite, Q/W trims, J/K/L, every action on a key, exact numbers everywhere |
| After Effects | Every value has keyframes, rows of keyframes under each other, the graph editor, motion paths in the player, dragging a number sideways to change it, expressions later |
| DaVinci Resolve | Pages for kinds of work, a small overview of the whole timeline above the detailed one, colour wheels and scopes, the audio mixer, node view later |
| Vegas | Working right on the clip: overlap two clips for a crossfade, drag the corners to fade, drag the volume or opacity line, Ctrl+drag an edge to stretch time, the wheel zooms |
| Final Cut | Clips make room for each other, attached clips move along, moving the mouse over a clip previews it |
| Audition, Fairlight | Meters you can trust, faders with dB scales, solo and mute, track effects |

What we avoid, from complaints about Kdenlive and Shotcut: rows of tiny icons, an export window full of codec terms, effects that are hard to find, having to create tracks by hand, zoom that jumps away from the playhead, a first-start wizard.

A new person gets a tutorial all the same (`ui/tutorial.rs`), but no windows of text with "Next": it happens in the real program, on the real buttons and on an example. The rest is dimmed, a bubble says in a sentence or two what to do, and the step is over when it was **done**, however. Nothing is locked, every step can be skipped, Escape leaves. It is there once, and in the menu Help. A step more is a reason to take another one out: eight are the limit.

## Pages and panels

The top bar has pages, like Resolve: **Cut** (the CapCut-like start), **Assemble** (source viewer, long footage), **Animate** (keyframes and curves), **Sound** (mixer), **Colour** (scopes). Effects follows with its features. A page is only a layout of panels, the project and the playhead stay the same. A page that only adds a panel starts from how Cut looks, so player and library stay where they are. People can rename, copy, move and remove pages (right click) and add their own (+).

Every panel can be shown, hidden, resized, stacked as tabs and dragged elsewhere (View, Arrange panels), on every page, and the layout is remembered. `src/ui/workspace.rs` holds this. A panel must therefore work in any size from about 240 x 160 up, wide or tall, and never assume where it is.

## The Cut page

```
+--------------------------------------------------------------+
| File Edit View | Cut Assemble Animate Sound   name    Export |
+-----------------+----------------------------+---------------+
| Media Text      |                            | Video Sound   |
| Sound ...       |          player            | Speed         |
|                 |                            | Animation     |
|  things to add  |  0:03 / 0:24   >   ratio   | (this clip)   |
+-----------------+----------------------------+---------------+
| split  <|  |>  delete ...            magnet snap link  -o-+  |
| overview of the whole video                                   |
| timeline, full width                                          |
+--------------------------------------------------------------+
```

- **Words** are translated ([RECIPES.md](RECIPES.md#a-text-on-the-screen)), and other languages need more room: a third more letters is normal. Give a word the room it needs instead of a fixed width, and look at new things in Russian too. A name under a card has to fit without dots, a test looks at that.
- **Drawn in the player:** the pencil on a shape takes it into the hand, the next drag in the player draws it. What to do stands at the lower edge of the player, Escape stops. Arrows are pulled at their ends and bent in the middle, a double click on a path shows its points.
- **Left: things you can add.** Tabs with an icon and a word, in a narrow panel only the words, in two rows. Every card is added the same way: drag it to the timeline, or click it (`Card::plus`, `adds` for one without a +). Who switches off "One click adds from the library" in the settings selects with a click and adds with a double click or the +. Files in Media are always selected by a click. Moving the mouse over an item previews it.
- **Right: the selected clip.** Tabs, not one long list. The first tab shows the few values used daily, the rest sits folded under "More". With nothing selected: project size, frame rate, length.
- **Search everything** (Ctrl+P, `ui/search.rs`) finds commands, all cards, files, clips, markers and settings. Enter does what the key, the card or a click would do. What can be added or set has to be found there too.
- **Player:** time on the left, play in the middle, shape of the video and fullscreen on the right. Nothing else unless asked for.
- **Timeline:** the main track is taller and in the middle, picture and text above it, sound below it.

## The Details panel

Show the thing and let people grab it, numbers come second. No long list of sliders.

- On top: small picture, name, kind and length, then copy, paste and reset of everything.
- **Groups** (`row::group`): a heading, space above it, "Reset" at its right once something in it was changed. A double click on a heading or on the name of a value resets it too.
- **Video:** the canvas in small. The clip on it is moved and scaled with the same code as in the player (`preview::handles`, a `View` with `pick: false`). Tiles draw what they do. Crop is made in the player (`ed.cropping`), the panel only has the switch and the shapes. The frame in the player has a dot at each corner for the size and one at each side that stretches in that direction, twice on it is the way back. At the sides of a text the lines get longer, letters are stretched in the panel. The lock beside the size opens when a side is pulled and shows width and height.
- **Sound, fades:** `strip.rs` draws the clip, its corners are the fades, its line is the volume.
- **Speed:** chips, slider, and a length that can be typed: the speed follows.
- **A right click on a value** says what else can move it: music, beat, another value, a formula. Its settings open right below the value (`inspector/drive.rs`).
- **3D:** a switch, and below it a sheet one turns by dragging it. In the player there are arrows for the three ways and rings to turn. While a camera is selected the whole player moves it: drag to go around, right button to the side, wheel to go closer.
- **A text:** its styles stand below its words, for flat letters or for those in 3D, whichever it is. The switch between the two is the one of "3D" under Position. Below are only values one can see on it: gold has no outline.
- **Tracking** is a tab of a video: mark a thing in the player, and it is there as a line with a bar that shows how sure it was. The box in the player can be pulled where it is wrong, and it goes on from there. What can go along says so in a row "Goes with", which masks, effects and clips have.
- **Remove the background** is a command, in the menu of a clip too, and puts the effect "No background" on it. Its first line fetches what finds people, or says how far that is, with Stop. What is ready shows in the player at once, from the playhead on. A right click on a title puts it behind the people of the video below: that video lies over the title once more, without its background.
- **A caption:** below its words stands "Same look for all captions", and it is on.
- One switch for on and off (`widgets::toggle`), never a pair of buttons.
- The diamond of a value shows under the mouse, or always once the value has keys. In a narrow panel the way to the next key is in its right click menu.
- Everything works from 240 wide and for several clips, "mixed" stands where they differ.

## Look

All of it is in `src/ui/theme.rs` and `src/ui/widgets/`. Panels put the shared parts together and choose no colour, corner or text size themselves, a test in `theme.rs` looks for that.

- **Greys** have R = G = B, because a tint around a picture changes how its colours are seen. From dark to light: `BACK` (around pictures, under clips, in fields), `PANEL`, `RAISED` (can be clicked), `LINE`, `HOVER`, `ON` (pressed or switched on). `TEXT` has at least 7:1 on all of them, `DIM` 4.5:1 up to `HOVER`. A test counts it.
- **Colour** is for the video, clips, keyframes, meters and warnings.
- **Accent:** orange, for the playhead, what is selected, and Export, the only filled button. Tabs, pages and switches are neutral. Over pictures it gets a dark edge (`theme::edge`), or it would be lost on skin.
- **Type:** Fira Sans in two weights and four sizes: `SMALL` 11, `BODY` 13, `TITLE` 15, `BIG` 24. All figures are equally wide, so numbers need no other font. `tools/fonts.sh` makes the files in `assets/`.
- **Icons:** Phosphor, normal for off and filled for on. Name a new one in `widgets/icons.rs`, only those get into the program.
- **Shape:** one corner, `ROUND` 3. Panels are square, with a gap of 3 between them and no lines. Heights: `ROW` 24 in panels, `BAR` 28 in toolbars and windows. Groups are set apart by space.
- **Shared parts:** `icon_button`, `icon_at`, `toggle`, `choice`, `tabs`, `slider`, `dropdown`, `fold`, `item` (menu line with its key), `tip`, `big` and `main` (buttons of windows), `export`, `window`, `modal`, `empty`, `drop_frame`, `readout`, `chip`, `Card`, `ring`. Plain egui buttons, number and text fields get their look from the theme.
- **Escape** closes the window on top. A menu, a list or a text field that is open takes the first one. `window` and `modal` do that by themselves.
- **Clips:** the name stands on a strip of its own with a sign for the kind, orange with dark letters when selected. Nothing is drawn over the name.
- **Only here:** the playhead carries its time, and the overview shows the film in its own colours, so a scene is found by how it looks.

## Rules

1. **No dead ends.** An empty panel says what to do in one sentence, and is itself the place to do it: click or drop.
2. **The common way is the default.** Magnet, snapping and link are on. The first video sets the size and frame rate. New tracks appear when something is dropped where none is.
3. **Show the common, fold the rest.** What few people touch in a normal edit goes under "More", the right click menu, another page or the settings. Never leave it out: a professional must be able to reach it, bind it to a key and pin it open.
4. **Both direct and exact.** Move, scale, rotate, crop, trim, fade and change volume by dragging the thing itself. Every number can also be typed, or dragged sideways (Shift = finer, Ctrl = coarser).
5. **Every change shows at once** in the player, and one undo takes it back. No "Apply" buttons, no questions, except before losing work.
6. **Plain words.** "Smaller file" and "Better quality" before "CRF". The technical term may follow in the tooltip.
7. **Targets are big enough:** toolbar buttons at least 28 px high, trim edges react 8 px wide, icons come with a tooltip that names the action and its key.
8. **Quiet look.** Flat dark greys without a tint, one accent colour for playhead, selection and Export. The video is the most colourful thing on screen. No gradients, no shadows, no decoration.
9. **The mouse says what will happen.** Different cursors for move, trim, roll, fade and cut.
10. **Same thing, same place.** A tab, button or menu entry never moves because something else is selected.
