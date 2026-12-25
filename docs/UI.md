# How rustcut should feel

The owner edits in CapCut because it is easy to work in. That is the bar: someone who has only used CapCut finds everything in the first minute, and someone from Premiere or Resolve is not slowed down later.

## What we take from whom

| From | What |
|---|---|
| CapCut | The four zones, the tabs on the left, details on the right that only show what fits the clip, the magnetic main track, one short toolbar over the timeline, its keyboard shortcuts, everything saved by itself |
| Final Cut | Clips make room for each other instead of overwriting, and what is attached to a clip moves with it |
| Resolve, Cut page | Fit the whole edit on screen in one click, trimming without choosing a tool first |
| Premiere | Every action can get a key, J/K/L, Q and W trims, exact values can be typed |
| After Effects | Keyframes on every value, a graph for those who want it |

What we avoid, from complaints about Kdenlive and Shotcut: rows of tiny icons, an export window full of codec terms, effects that are hard to find, having to create tracks by hand, zoom that jumps away from the playhead, a first-start wizard.

## Zones

```
+--------------------------------------------------------------+
| File Edit      project name (click renames)          Export  |
+-----------------+----------------------------+---------------+
| Media Text      |                            | Video Audio   |
| Transitions ... |          player            | Speed         |
|                 |                            | Animation     |
|  things to add  |  0:03 / 0:24   >   ratio   | (this clip)   |
+-----------------+----------------------------+---------------+
| split  <|  |>  delete ...            magnet snap link  -o-+  |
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
3. **Show the common, fold the rest.** If less than one in ten users touches it in a normal edit, it goes under "More", the right click menu or the settings. Never remove it.
4. **Direct before numeric.** Move, scale, rotate, crop, trim and fade by dragging the thing itself. Numbers are there for precision.
5. **Every change shows at once** in the player, and one undo takes it back. No "Apply" buttons, no questions, except before losing work.
6. **Plain words.** "Smaller file" and "Better quality" before "CRF". The technical term may follow in the tooltip.
7. **Targets are big enough:** toolbar buttons at least 28 px high, trim edges react 8 px wide, icons come with a tooltip that names the action and its key.
8. **Quiet look.** Flat dark greys, one accent colour for playhead, selection and Export. The video is the most colourful thing on screen. No gradients, no shadows, no decoration.
9. **The mouse says what will happen.** Different cursors for move, trim, roll, fade and cut.
10. **Same thing, same place.** A tab, button or menu entry never moves because something else is selected.
