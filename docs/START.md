# Start here

For everyone who works on rustcut for the first time, people and agents. Ten minutes of reading that save hours.

## What this is

A free video editor for Windows, Linux and the Mac. It exists because the big free editor put exports behind a subscription. It should be as easy as CapCut when you open it, and as deep as Premiere, After Effects, Resolve, Vegas and Final Cut when you dig. No paid tier, no watermark, no account, no upload, ever.

The person who decides (the "owner" in these notes) edits gameplay and music videos, uses the program daily on a real Windows PC and sends what feels wrong. Real use beats every plan: a bug they hit goes before a feature.

## Read in this order

1. This file
2. [ARCHITECTURE.md](ARCHITECTURE.md): folders, and the rules that keep things working
3. [UI.md](UI.md): how it should feel. For anything on screen this is the law
4. [DECISIONS.md](DECISIONS.md): what was decided and why, so nobody decides it again
5. [RECIPES.md](RECIPES.md): how to add a value, an action, a panel, a test, and which helpers exist
6. [ROADMAP.md](../ROADMAP.md): what is done, half done and missing
7. `tools/status.sh`: who works on what right now, and in which files

Then the code of your area, and the tests of that folder: they show how it is meant to be used.

## The program in one minute

You drop a video into the window. `media::probe` asks ffprobe what it is and makes a `Media`. A `Clip` on a `Track` of the `Project` refers to it. That is all a project is: a tree of plain data (`src/model`), saved as JSON.

Sixty times a second the window (`src/ui/app.rs`) draws itself from that data. The player asks `ed.head()` which frame it is, and gives project and frame number to `Renderer::draw`:

```
Project + frame
  for each video track, bottom to top: which clip is here?
    Pool -> Stream -> ffmpeg   the picture of that moment, or a recent one
    layout::place              where it sits: transform, crop, ready-made animation, transition
  GPU draws the layers into one texture  ->  the window shows it
                                         ->  or Grab reads it back and the export encodes it
```

The sound goes its own way: `Bank` decodes whole files once into a cache, `Mixer` adds up what plays at a moment, `Player` feeds the sound card and thereby decides what time it is. Pictures follow the sound, never the other way.

When you change something, the panel calls `ed.edit()` and changes the `Project`. Once the mouse is up, `ed.settle()` compares it with the state before and makes one undo step, and the saver thread writes the file. Nobody writes undo code, nobody writes save code.

## Words

| Word | Meaning |
|---|---|
| frame | a moment on the timeline, counted in the project's frame rate (`i64`) |
| main track | the lowest video track. With the magnet on it never has gaps |
| linked | clips on other tracks move along with the main clip they sit on |
| head | the playhead |
| base | the project as it was before the change that is going on, drags start from it |
| key, keyframe, keypoint | the same thing |
| motion | a ready-made in, out or loop animation, not keyframes |
| controller | a clip nobody sees, others follow it |
| family | the pieces of one clip that was cut, whoever follows it follows all of them |
| drive | what moves a value besides its keys: a sound, the beat, another value, a formula |
| strip | the thumbnails of one file in one texture |
| spec | the exact order for a decoder |
| proxy | a small quick copy of a file, only for looking, never for exports |

## What good looks like

- **It works when a person uses it.** Open the window, do it with the mouse, look at the picture at full size. Compiling is not working.
- **It is right in numbers.** Colours, frames, samples and loudness are compared with known values. That is how a 3 dB error in every microphone recording was found.
- **It is small.** The best change removes code. Look for the helper before you write one ([RECIPES.md](RECIPES.md)).
- **It is honest.** Say what you did not try. "Built, not tried" is useful, "done" that is not done costs a day.
- **It surprises nobody.** One undo takes any change back, no work is ever lost, nothing is replaced without a question.

## When you are stuck

Look for the same problem solved elsewhere in the code. Read the git log of the file: messages say why. If the plan you were given turns out wrong, say so and propose a better one instead of building something bad. If you need something from another person's area, ask for it or add the smallest hook, and name it in your report.
