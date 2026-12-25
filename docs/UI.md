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

## Pages and panels

The top bar has pages, like Resolve: **Cut** (the CapCut-like start), **Assemble** (source viewer, long footage), **Animate** (keyframes and curves), **Sound** (mixer). Colour and Effects follow with their features. A page is only a layout of panels, the project and the playhead stay the same.

Every panel can be shown, hidden, resized, stacked as tabs and dragged elsewhere (View, Arrange panels), on every page, and the layout is remembered. `src/ui/workspace.rs` holds this. A panel must therefore work in any size from about 240 x 160 up, wide or tall, and never assume where it is.

## The Cut page

```
+--------------------------------------------------------------+
| File Edit View | Cut Assemble Animate Sound   name    Export |
+-----------------+----------------------------+---------------+
| Media Text      |                            | Video Audio   |
| Transitions ... |          player            | Speed         |
|                 |                            | Animation     |
|  things to add  |  0:03 / 0:24   >   ratio   | (this clip)   |
+-----------------+----------------------------+---------------+
| split  <|  |>  delete ...            magnet snap link  -o-+  |
| overview of the whole video                                   |
| timeline, full width                                          |
+--------------------------------------------------------------+
```

- **Left: things you can add.** Tabs with an icon and a word. Every item is added the same two ways: drag it to the timeline, or press the + that appears when the mouse is on it. Moving the mouse over an item previews it.
- **Right: the selected clip.** Tabs, not one long list. The first tab shows the few values used daily, the rest sits folded under "More". With nothing selected: project size, frame rate, length.
- **Player:** time on the left, play in the middle, shape of the video and fullscreen on the right. Nothing else unless asked for.
- **Timeline:** the main track is taller and in the middle, picture and text above it, sound below it.

## Rules

1. **No dead ends.** An empty panel says what to do in one sentence, and is itself the place to do it: click or drop.
2. **The common way is the default.** Magnet, snapping and link are on. The first video sets the size and frame rate. New tracks appear when something is dropped where none is.
3. **Show the common, fold the rest.** What few people touch in a normal edit goes under "More", the right click menu, another page or the settings. Never leave it out: a professional must be able to reach it, bind it to a key and pin it open.
4. **Both direct and exact.** Move, scale, rotate, crop, trim, fade and change volume by dragging the thing itself. Every number can also be typed, or dragged sideways (Shift = finer, Ctrl = coarser).
5. **Every change shows at once** in the player, and one undo takes it back. No "Apply" buttons, no questions, except before losing work.
6. **Plain words.** "Smaller file" and "Better quality" before "CRF". The technical term may follow in the tooltip.
7. **Targets are big enough:** toolbar buttons at least 28 px high, trim edges react 8 px wide, icons come with a tooltip that names the action and its key.
8. **Quiet look.** Flat dark greys, one accent colour for playhead, selection and Export. The video is the most colourful thing on screen. No gradients, no shadows, no decoration.
9. **The mouse says what will happen.** Different cursors for move, trim, roll, fade and cut.
10. **Same thing, same place.** A tab, button or menu entry never moves because something else is selected.
