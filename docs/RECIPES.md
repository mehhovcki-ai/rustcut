# Recipes

How the common jobs are done here. If a recipe is wrong, fix the recipe too.

## Look before you write

| You need | It exists |
|---|---|
| change the project | `ed.edit()`, a drag: `ed.redo_drag(\|p\| ...)` |
| the selection, with groups | `ed.selected()`, only what was clicked: `ed.sel` |
| the clip at a frame, the one before it, a free place | `Track::at`, `before`, `free` |
| put a clip somewhere | `Project::insert`, `overwrite`, `place` (first free track), `place_above` (text) |
| closest cut, marker or edge | `Project::snap` |
| frames, seconds, samples | `Fps::secs`, `sample`, `frame_of_sample`, `nearest` |
| how large a clip is across and down | `clip.scales(t)`, never `Param::Scale` alone. How much it is stretched: `clip.ratio(t)` |
| a value of a clip at a moment | `clip.get(Param::X, t)`, change it: `clip.anim(p).set(t, v)` which respects keyframes |
| which moment of its file a clip shows, and back | `clip.source_at(k, fps)`, `clip.moment(t, fps)`, `clip.frame_at(secs, fps)`, the part it uses: `clip.part(fps)` |
| the picture of its file a frame shows, and every use of one | `p.picture_at(clip, k)`, `p.uses_of(media, n)`, show it: `ed.source_open(media, Some(n))` |
| what a clip is called | `p.called(clip)`, its own name or that of its file |
| how long the video is, or the timeline | `p.duration()` is where playing and exporting end, with the last picture. `p.length()` has the rest of the music too, `p.end()` also what is switched off. What an export makes: `p.part(range)` |
| the project as one hears it | `p.ended()`: music that is longer than the video fades out |
| turn a clip around | `clip.turn_around()`, keyframes of the time are mirrored |
| write a project into any file | `p.packed()`, or its LUTs are lost |
| what the colour effects of a clip do, as a LUT | `render::grade_to_lut` |
| any value by its address, also one of an effect | `Slot`: `clip.get(slot, t)`, `clip.anim_at(slot)`, `clip.anim_mut(slot)`, all of an effect: `effect.slots()` |
| the text of a clip at a moment | `clip.style(t)`, never `Kind::Text` alone, its size and colours can have keyframes |
| the settings of a sound effect, of a strip or a clip | `Whose::effects`, a value of a strip that may have a line: `ed.strip_value`, `ed.set_strip` |
| background work | `ed.spawn(\|\| Msg::...)`, the answer arrives in `Editor::receive`. With numbers of clips or files in it: `ed.spawn_here`, it is dropped when another project is open by then |
| show a change in the player while the mouse is on it | `ed.try_on(&ids, \|clip\| ...)` in every frame, nothing is changed |
| what an effect does to a small picture | `renderer.effect_picture` |
| a new kind of card in the library | `Card::plus` for the click, a `put` that adds it without the panel, and a variant of `What` in ui/search.rs |
| effects as a clip of their own | `ed.add_layer(&effects, None)` at the playhead, one to drop somewhere: `Clip::layer` |
| tell the user | `ed.say("...")`, a problem: `ed.complain("...")` |
| a text on the screen, in every language | plain English and `tools/lang.py wrap`, see "A text on the screen" |
| a large file a tool needs, a model for example | an entry in `fetch::ALL`, `fetching::show(ed, ui, &item)` draws its button, bar and errors, `item.path()` is where it is once it is whole and right. Never fetch anything without that button |
| ask a web address for something small, with a secret in the header | `update::ask`, small files from it: `update::get`. Both use the proxy of the settings |
| who has to be named for a video | `p.credits(timeline)`, `credit_text` |
| a file dialog | `ed.ask(Ask::...)` |
| point at a button in the tutorial | `tutorial::spot(ui, name, rect)` where it is drawn, those of the toolbar and the player do so already. A step is a branch in `Tour::now`, `a_new_person_goes_through_the_tutorial` does it with the mouse |
| start ffmpeg | `media::ffmpeg()`, a file to read: `media::open(&mut c, path)`, one that may hang: `media::within(c, most)` |
| move the playhead by hand, with its sound | `ed.scrub(frame)`, by a command that only goes there: `ed.seek` |
| play a few seconds of a clip to try something | `ed.listen_to(id)`, the playhead comes back |
| the gain of a clip | `clip.set_gain(db)`, what its effects learned moves along |
| write a sound file | `audio::write_sound(samples, folder, name)` |
| record a sound that has to fit to pictures | `tape.record_into(path, Some(zero))` with `zero` from `audio::wall()`, the computer's own sound: `listen(COMPUTER, ..)` |
| free space on a disk | `capture::free_space(dir)`, a size for people: `size_name` |
| keep the computer awake | `export::Awake`, as long as it is held |
| end a program when rustcut crashes | `capture::together(&child)` on Windows, elsewhere let it write to a pipe |
| what would go to the speakers, on a machine without any | `RUSTCUT_HEAR=file` in a debug build: f32, two channels, silence included |
| captions from anywhere: a file, speech | `p.add_captions(name, cues, frame, like)`, all of them as they are seen: `p.captions(name)`, `ui/captions.rs` has the list |
| what a text clip says | `clip.words()`, `clip.write(text)` |
| when each of its words is said | `clip.spoken()`, also after somebody corrected the text |
| what is said on the timeline, with times | `speech::listen(project, bank, order, progress)` |
| markers, also those of clips | `Project::marks`, `mark_mut`, `remove_mark`, `chapters` |
| something in every timeline, not only the open one | `p.in_all_lines(\|p\| ...)`, only looking: `p.all_tracks()`, clips that use a file: `p.uses(media)` |
| can this lie in the open timeline | `p.refuses(media)`, `clip_from` and `replace` ask it themselves |
| does a `Media` have a file | not when `m.is_line()`: no path to open, to probe or to look for |
| small pictures of a file or a timeline | `ed.strip_of(media)` |
| the small picture of a clip at one moment | `ed.tiles(clip)`, then `at(from, to, ..)`: the exact one once it is made, never one from outside of the clip when there is another |
| another file in a clip | `Project::replace`, in a slot of a template `Project::fill`, which keeps the length |
| another song with everything on its beats | `Project::change_song` |
| how strong a sound is at a moment, 0 to 1 | `bank.level(project, Hear, Tones, smooth, frame, wait)`, all tones: `levels`, the wave: `wave` |
| when something is hit in a part of the sound | `bank.ask(project, Ask::Hit(Hear, Tones, dB), frame, wait)`: how long ago, how strong. All around a frame: `hits_around`. The part where hits stand out most: `stands_out` |
| the sound a clip plays | `bank.sound(project, media, clip, wait)`, with its speed and repairs. A whole file: `bank.get(project, media, Heard::plain())` |
| where a clip is in its sound | `clip.sample_at(frames, fps)` |
| a value with everything that moves it | `Project::value(clip, slot, t, ears)`, the whole clip: `leads.live(p, clip, t)`, never `clip.get` for what is drawn or heard |
| the last and the next beat at a moment | `Project::beat_around(hear, every, t)` |
| the pieces of a clip that was cut, and the one at a frame | `Project::family(clip.family())`, `Project::lead` |
| something users save under a name and share | `ui/saved.rs`: a `Saved` with a folder and a check, then `all`, `field`, `menu` |
| every sound like one | `Alike::new(pcm)`, then `near` and `exact` for what somebody points at, `find`, and `border` for where to stop |
| put many markers at once | `p.put_found(clip, name, colour, seconds of the file)`, those of a search are no chapters. Where they are: `mark_frames(name)` |
| beats on the timeline | `Project::beats(clip)`, `beat_frames(ids, every)`, both follow trims and speed |
| Fourier transform, spectrum, picture of it | `audio/spectrum.rs`: `Fft`, `Looker`, `each` for many at once, `spectrogram` |
| a background job that changes something at the end | `Msg::Do(Box::new(move \|ed\| ...))`, it waits until a drag is over |
| open a panel from a command | `ed.show_panel = Some(Panel::...)` |
| export something | `export::Settings::new(p, path, format)` and what differs, then `export::run`. The end is in `Progress::end` |
| write a file safely | `model::replace_file`, words for an error: `model::plain(&e)` |
| a name of a clip, file or project on screen | `widgets::elide`, or `widgets::seen(name)` for a label: words from right to left come out in their order |
| a letter in the window that our fonts do not have | nothing to do, `theme.rs` finds one (`Others`) |
| show what a click in the library did | a transition: `ed.show_turn(clip)`, something on clips: `ed.go_see(&ids)` |
| buttons, switches, choices, sliders, lists, windows, empty states, icons, tabs, cards | `ui/widgets`, the list is in UI.md under "Look" |
| where a clip in space is on the canvas | `placed` as for any clip, the camera is in it. The camera itself: `eye(p, frame, canvas, leads)`, a point: `eye.see(p)`, back from a pixel to a plane: `eye.meet` |
| where a followed thing is in the picture of a clip | `p.traced(clip, trace, t)`, four corners. Its middle, size and turn: `about_quad`. Let a clip go with it: `renderer.follow_thing` |
| another size of the canvas | `p.set_canvas(size)`, never `p.w` alone: masks and effects on videos stay as they are on their picture |
| start following something from code, like a detector of faces would | `ed.mark_thing(clip, corners, flat, Then::Nothing)`, without a window `media::follow_thing(media, &Chase { mark, .. }, &watch)` |
| where it stands in the world | `stands_in_space(p, clip, frame, leads)`, with leads from `leads_with(p, clip, Some(clip.family()))` |
| who is in the picture of a file | `media::people_at`, which part of it a clip shows: `track.part_shown`. The window asks for the whole project once per picture (`people_wanted`), an export finishes all of it before it draws (`people_finish`). In tests bright things are people, nothing has to be fetched |
| rows of the details panel | `ui/inspector`: `Sel` for several clips at once, `row::group` for a heading, `row::show` for a value of any kind with its keys, `Row` |
| an easing picker | `inspector_animation::ease_button` |
| colours, sizes, icons | `ui/theme.rs`, never write a colour in a panel |

## A text on the screen

Write plain English, as before: `ui.label("Split")`, `format!("{n} clips")`. Then

```
tools/lang.py wrap     # puts t!( ) and tf!( ) around it: ui.label(t!("Split")), tf!("{n} clips")
tools/lang.py add      # puts it into lang/*.po, without a translation
```

and write the translation into `lang/ru.po`. A text without one is shown in English and breaks nothing, but `tools/check.sh` says so. `tools/lang.py check` alone says it at once and needs no build.

- The English text is the key. Change it and its translation is gone, `add` prints the old one.
- `t!( )` takes any text of rustcut, also one out of a table: `t!(kind.name)`. Names in tables (effects, looks, commands) and everything a function returns as `&'static str` stay English until they are drawn, because we compare and save them. Our widgets (`row`, `group`, `choice`, `tabs`, `ed.say` and the others in `INSIDE` of tools/lang.py) translate what they get.
- **What somebody typed is never translated:** names of clips, files and markers go without `t!`. What rustcut named by itself ("Video 2") is saved in English, `lang::given(name)` shows it, `p.shown(clip)` and `media.shown()` do so for clips and files.
- **Nothing that is saved, compared or given to ffmpeg** may go through `t!` or `tf!`: numbers get a comma there. A comment `// stays English` above an item keeps `wrap` away from it.
- One sentence is one text. Do not put it together from words, and never add an "s": `if n == 1 { t!("1 clip") } else { tf!("{n} clips") }`. Between two values of a pattern has to stand something.
- The same word for two things: `lang::text_in("page", "Cut")`, in the file `msgctxt "page"`. Values of a list have the name of their setting as context.
- Searching: `lang::fits(typed, &[name, words])` finds it in both languages.
- `cargo test everything_is_translated` goes through the window in Russian and lists what is still English. `cargo test everything_in_russian -- --ignored --nocapture` also lists what does not fit, `STEP=40` with all hints, `WIDE=1100 HIGH=650` in another size.
- `SPEAK=ru tools/shot.sh ...` takes pictures in Russian.

- Words of rustcut in a sentence, `tf!("Changed {what} of {of}", what = t!(name))`: give each a name, the translation bends them, see below. The code knows nothing about that.
- Tests begin in English. `RUSTCUT_TEST_RU=1` lets them begin in Russian: what fails then compares an English word, or is a real fault.

**A sentence belongs to its language.** It does not have to follow the English one: say it in another order, in two sentences, with other words. What a translation can do without touching the code:

| in `msgstr` | |
|---|---|
| `{n}`, `{1}`, `{2}` | the values, in any order and more than once. `{1}` is the first of those that have no name in English |
| `{n\|клип\|клипа\|клипов}` | the word that goes with the number, in the forms that `ALL` in src/lang.rs says for the language |
| `громкость{=ж\|чего:громкости}` | behind a word that others put into sentences: of which kind it is, and how it is after a question. Nobody sees that part. The signs are yours, they only have to be the same in the file |
| `{what:чего}` | the word as it is after that question |
| `{what\|ж:Изменена\|м:Изменён\|Изменено:}` | what goes with the kind of the word, the last one is for all others. What somebody typed has no kind and is never bent, so quotes or a colon have to do there |
| `...{=}` at the end | on purpose without one of the values. `{=}` alone: say nothing here |

**Correcting a translation** needs no programming: `lang/ru.po` is a list of `msgid "English"` and `msgstr "Russian"`, any text editor or [Poedit](https://poedit.net) opens it. The top of the file explains `{n}`. A line that starts with `#.` above a text says where it is seen, add one when it was not clear. Which words we use is in [lang/ru.md](lang/ru.md).

**Another language** is one file and one line: copy `lang/ru.po` to `lang/de.po`, empty or translate what is behind `msgstr`, and add a line to `ALL` in src/lang.rs with its code, its name, how it counts (`two` like English, `slavic` like Russian) and what stands before the decimals. The settings and the language of the system know it then. `tools/emoji.sh` makes the names of the emoji.

**Somebody worked on a branch without this and it was merged here:** run `git show next:tools/lang.py > /tmp/lang.py`, put it into the branch as tools/lang.py, `tools/lang.py wrap`, `cargo fmt`, commit, and merge then. Both sides have the same `t!( )` in the same places and git sees no conflict there.

## A new value on a clip

1. Can it have keyframes? Then it is a `Param` (model/param.rs) or an effect value, not a field. Splitting, trimming, speed, copying and the keyframes panel then work by themselves.
2. Otherwise a field on `Clip` with `#[serde(default)]`, and its default in `Clip::new`.
3. Something else can move a `Param` or an effect value too, a right click offers it by itself. Read it with `leads.live` or `Project::value`.
4. Limits in `Project::check` (model/file.rs), project files come from strangers.
5. What happens to it when the clip is split, trimmed, frozen, detached, sped up, or the frame rate changes? Look at model/edit.rs and `Project::set_fps`.
6. Use it in the renderer or mixer, never only in the preview.
   Should it go along when settings are pasted? A `Part` in ui/inspector/attributes.rs has it, or gets a tick of its own.
7. A control in the details panel, a mark on the clip in the timeline if it changes what one sees.
8. A word for it in `what` (model/words.rs), or the history only says "Changed settings of ...".
9. A test in the folder where the logic is. Is there a new edit? Add it to `model/fuzz.rs`, which finds what nobody thinks of.

## A new effect

Two things, nothing else: an entry in a table and a shader. Tests read the shaders from the source folder, so trying a change needs no build. Panels, keyframes, saving, previews and the tests find it by themselves.

1. The entry, in the file of its group in `src/model/effects/`. A new group is a new file there and a line in `mod.rs`.

```rust
EffectKind {
    key: "posterise",                     // in projects and the name of the shader file, never changes
    name: "Posterise",
    group: GROUP,
    search: "poster colours steps cartoon",
    values: &[Value::number("steps", "Steps", 2.0, 32.0, 6.0)],
    passes: &[full("steps_of")],          // functions in the shader, one after the other
    room: Room::No,
    shader: include_str!("../../render/effects/posterise.wgsl"),
},
```

2. `src/render/effects/posterise.wgsl`:

```wgsl
fn steps_of(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let n = round(v.steps) - 1.0;
    return vec4f(round(pure(c) * n) / n * c.a, c.a);
}
```

- `v.<key>` is the value now, keyframes included: `f32`, `vec2f` for a point (`point(v.centre)` makes uv of it), `vec4f` for a colour, `u32` for a switch or choice. Keys are WGSL names, so not `from` or `loop`.
- `src_at(uv)` is the picture from the pass before, `orig_at(uv)` what the effect was given. All helpers are at the top of `effects/header.wgsl`.
- Colours are multiplied with their alpha. Use `pure(c)` for anything that bends brightness, and multiply again.
- **Lengths** are made with `Value::length`, a part of the canvas height, and become pixels with `px(v.radius)`. Never use a number of pixels: the preview is smaller than the export.
- **Something that looks around further than 16 pixels** wants `by("name", "radius")`: the pass draws on a smaller picture, so 33 samples are always enough. blur.wgsl shows it. The last pass is always at full size.
- **Something that draws outside the picture** needs `Room`. `Soft`: a full video keeps its edges and only transparent things spread (blur). `Open`: everything spreads (shadow).
- **Something random** uses `random(cell, salt)` or `noise(p, salt)`, with `e.frame` in the salt when it moves. `e.time` is in seconds. Never `fract(sin(...))`, every graphics card has its own idea of it.
- For DirectX: `textureSampleLevel` only (the helpers do), and loops with a fixed end of 64 at most.
- `lit(c, light)` adds light to a colour, `burnt(rgb)` lets too much of it turn white instead of another colour. `seen_from(uv, v.centre)` is the distance to a point in canvas heights.
- `Value::tint` is a push towards a colour on a wheel, `tint(v.<key>)` makes red, green and blue of it. `Value::curve` is a curve one draws, the shader gets a function `curve_<key>(x)`. The panel needs something to draw them with, `ui/inspector/grading.rs` has a wheel and a graph.
- An effect of the group Colour looks at one pixel at a time and does nothing while all its values are untouched. Then it is not drawn, its card in the library needs an `example` (ui/library/effects.rs) and the tests a value in `touch` (render/grade_tests.rs).
- `Value::...more()` folds a value away that few people need.
- Mixing with the original, masks and the edge of a video are done for you after the last pass.

3. `tools/remote.sh "SHEET=~/some-photo.jpg cargo test sheet_of -- --ignored"` draws it on a full picture, a small turned one and a text, `ONLY="posterise steps=3"` with other values. Look at `shots/effects-posterise.png` at full size: the default has to look good at once.

The test `effects` checks every entry: does something, the same twice, alike at 360 and 1080 lines, halves at half the mix, gone at 0.

## A new transition

The same two things: an entry in `src/model/effects/transition.rs` and `src/render/transitions/<key without to_>.wgsl`. Its key begins with `to_`, no effect may have the same.

```wgsl
fn wipe(uv: vec2f) -> vec4f {
    return cross(old_at(uv), new_at(uv), step(uv.x, now()));
}
```

- `old_at(uv)` and `new_at(uv)` are the finished pictures of both sides, as large as the canvas and clear where nothing is. `now()` is how far it is with its easing, `clock()` without, `middle()` is 0 at both ends and 1 in the middle. The rest is in `transitions/header.wgsl` and in the header of the effects.
- It has to begin as the old picture and end as the new one. Mix with `cross`, not `over`: under a text the old one would stay until the last frame and then jump away.
- `by("name", "radius")` makes the picture smaller for `radius * middle()`, so use that length in the shader too.
- `picture: true` lets the user choose a file that `src_at` shows in the first pass, `e.solid` is 1 when there is one.
- Length, place on the cut, easing, the details panel, the card in the library, preview and export come by themselves.

`SHEET=one.mp4 NEXT=other.mp4 cargo test sheet_of_transitions -- --ignored` draws six moments of each into `shots/turn-*.png`. Test programs read the shaders from the source folder, so after a change in a shader run the same program again, nothing has to be built.

`Track::showing(frame)` says what is seen at a frame and how far a transition is, `around(i)` how many frames it takes on both sides of the cut. Never compute that from `Trans::len`: a short clip has room for less.

## A new look

One entry in `model/looks.rs`: effects that exist, with the values that differ from their defaults. Mix is not among them, it is the strength of the look. `tools/remote.sh "SHEET='dark.mp4 bright.mp4' ONLY=noir cargo test sheet_of_looks -- --ignored"` draws it. Look at faces, skies, a dark shot and a bright one, and leave it out when it is hard to tell from another.

## A new material

A material is an effect that is given no picture: a line in `MATERIALS` (model/material.rs, its key starts with "mat_"), a shader in `render/materials/` with `fn made(uv) -> vec4f`, and at least one entry in `MATERIAL_PRESETS`, which is what people see. `top` says whether a click puts it over the video or behind it.

- The shader has everything of `effects/header.wgsl` except a picture, and `materials/common.wgsl`: `spot(uv)` is the place in canvas heights, `cover(distance)` a smooth edge, `ink(colour, how much)`, figures, noise, Oklab.
- It moves by `e.time` only, so the same frame is always the same picture. Random things have a value `variation`, not the id of the clip: the card shows what one gets.
- `cargo test material_sheet -- --ignored --nocapture` draws all of them in 16:9 and 9:16 into `shots/` and says how long each takes, `ONLY=stars` only one.
- Backgrounds under the main track lie on tracks with `under`. `of_kind` leaves those out, so its first one is still the main track, `Project::under` has them.

## A new shape

One entry in `SHAPE_PRESETS` (model/shape.rs): a form, its size, what differs from the defaults, and for a path its points in a box from -0.5 to 0.5. `line: true` when it goes from one place to another, then the mouse draws it from its first point to its last. `cargo test shape_sheet -- --ignored` draws all of them into `shots/shapes.png`, `ONLY=Star` one.

- A new form is a variant of `Form` with its nodes (model/mask.rs). Values only it has go into `VALUES` and `known`, then sliders, keys and saving come by themselves. Masks can use it too, once it is in `Form::ALL`.
- The look (`SHAPES`) and the outline are found under the id `SHAPE`: `Slot::Effect(SHAPE, ..)`, `Slot::Mask((SHAPE, 1), ..)`. After changing the points call `clip.settle_outline`, it keeps everything else where it is.
- Emoji: `tools/emoji.sh` gets a new font and makes the list. A layout is one entry in `LAYOUTS` (ui/layouts.rs).

## A new template

One entry in `READY` (template/ready.rs): a song as a list of bars, and a function that puts clips on it, in beats. `m.main` for the main track, `m.over` for everything above it, `m.slot` is a place for a picture, `m.text(.., &sample("Words"), ..)` a text to change. `cargo test sheet_of_ready -- --ignored`, `ONLY=trailer` one, writes its pictures and its song into `shots/`. A name in the table needs a translation, so do the words.

## A new camera move, light or scene in space

One entry in `SPACE_PRESETS` (model/space.rs). A camera move is a list of values with where they begin and end. `cargo test space_cards -- --ignored` draws every card large into `shots/`, at three moments, `ONLY=floor` some of them. A new value of a camera or a light goes into `STAGES`, sliders, keys and saving come by themselves, render/space.rs (`eye`) or renderer/deep.rs (`lamps`) reads it.

## A new look for something thick

One entry in `SOLID_PRESETS` (model/solid.rs), only what differs from the defaults in `SOLID`. `cargo test sheet_of_solids -- --ignored` draws each from three sides into `shots/`, `ONLY=gold` one, `ROOM=1` on a light background. A new material is a word at the end of `STUFFS` and a branch in `seen` (render/solid.wgsl).

## A new sound effect

1. Its settings as a table with `settings!` in model/sound_effect.rs, a variant in `Fx`, a line in `every!` with name and hint, a place in `GROUPS`, a few `presets`. New settings of an effect that exists go to the end of its table.
2. A struct with `new(&settings, at)` and `run(&settings, levels, chunk)` in the file of `audio/` it belongs to, and a line in `dsps!` (audio/stage.rs). It gets one pair of speakers at a time. If it holds the sound back, by whole chunks only, say so in `late`.
   Chance comes from the sample number it is given (`chance(at, kind)` in audio/tape.rs), never from a counter: the player begins anywhere. One that sounds by itself says so in `Fx::speaks`.
3. A test in audio/tests/effects.rs with a number it has to reach. `every_effect_survives_every_setting` tries the ends of all sliders by itself.
4. A picture in ui/mixer/pictures.rs if one helps. Sliders, keys, saving, limits, presets, clips and tracks come for free.

`cargo test examples -- --ignored` writes sounds to listen to into `shots/`.

## A new command

Add it to `Action` (ui/actions.rs): the enum, `ALL`, `info()` with name and key, `act()`. It then has a key (empty for rare commands that have a menu entry), can be rebound, is found by the search, and `keys` tests that no two share one. What people from other editors call it goes into `words()`. Buttons and menus call `ed.act(...)`, tooltips use `keys::bound`. If a panel needs keys for itself, look how `source_focus` and the keyframes panel take them first.

## A new panel

Add it to `Panel` in ui/workspace.rs, and to the pages where it belongs. `pub fn show(ed: &mut Editor, ui: &mut Ui)`, view state in a struct on `Editor` with `Default`. It has to work from 240 x 160 up. When empty it says in one sentence what to do.

## A new setting

A field in ui/settings/mod.rs with a default, a `row` in window.rs with words people would search for. It is saved when the window closes. The search finds it by its row, other words for it go into `SETTINGS` in ui/search.rs.

## Saved things

`#[serde(default)]` on every new field. Never rename or remove a variant that older files may hold. Unknown things from newer versions are kept, not dropped. Limits in `check`. A test loads an old file.

## Tests

- `media::tests::dir("name")` gives a folder, `make(args, out)` runs ffmpeg, `counter(fps, n)` is a video whose grey tells its frame number: `16 + 2 * n`.
- `export::tests::put` places a file on a track, `go` exports a project.
- `render/tests.rs` draws a frame and compares pixels, `audio/tests.rs` has a `Studio` with computed tones and `level()`.
- Prefer a number that must come out over "it does not crash". Make the test fail once on purpose.
- On the build machine `cargo` waits in line with everybody else (tools/queue/cargo), also behind `timeout`. The time it waits counts for the `timeout`.
- Things in the background: flush or wait for them. The build machine is busy, never test for speed without a wide margin.

## Looking at it

```
tools/remote.sh "tools/shot.sh after ~/rustcut/media/demo.rustcut <<'X'
xdotool mousemove 700 600 click 1; sleep 0.5; shot clicked
xdotool mousemove 700 600 mousedown 1
for x in 720 760 800; do xdotool mousemove \$x 600; sleep 0.15; done
xdotool mouseup 1; sleep 0.5
X"
```

The window is 1600 x 900, pictures land in `shots/` here. Drags need several small moves with pauses, a jump is not a drag. Read the picture at full size. Put two states below each other with `convert a.png b.png -crop 1600x350+0+550 +repage -append both.png`. There is no window manager and no sound card there, file dialogs do not work. Files are dropped with `python3 tools/drop.py x y file...`.

## Recording the screen

The virtual screen of `shot.sh` can be recorded like any other, `RUSTCUT_TEST_MIC=1` and `RUSTCUT_TEST_CAM=1` with a microphone and a webcam called "Test signal", `RUSTCUT_TEST_CAM=none` and `broken` for what the panel says then. There is no sound server, so switch "Computer" off. How far pictures and sound are apart says `cargo test picture_and_sound -- --nocapture`.

Nobody here has a Windows. `the_screen_of_windows` records two seconds on the machines at GitHub and writes lines with SCREEN into the log, and "Check this computer" tries every way for a second. Somebody with a Windows looks at: the picture in the panel while it records, the small red window (it must not be in the video), the key from inside a game, and whether a click in the video is heard when it is seen.

## Speech

`tools/remote.sh tools/speech.sh` builds the engine for Windows and Linux into `~/rustcut/speech-small`, `package.sh` takes it from there. A development build finds it with `RUSTCUT_SPEECH=~/rustcut/speech-small/linux/rustcut-speech`. No test needs it but `really_listens` in src/speech/tests.rs, which says what it wants to know. The others go by what the engine wrote down once.

## The download for Linux

`tools/remote.sh tools/ffmpeg.sh linux` builds our ffmpeg into `~/rustcut/ffmpeg-small-linux`, and `package.sh` puts it beside rustcut. That, rustcut and the engine for speech are linked with `tools/zig.sh`, so they start from glibc 2.28 on. `fits_old` in there stops all three when a file asks for a newer one, for a library that not everybody has, or names a folder of the build machine. A development build has no ffmpeg beside it and takes the one of the system.

## The Mac

There is none here, so a machine at GitHub stands in (`.github/workflows/mac.yml`, `gh workflow run mac.yml`). It builds our ffmpeg once and keeps it, makes the package with `tools/package-mac.sh`, runs all tests with that ffmpeg, and then `tools/try-mac.sh` uses the package with the mouse. Its pictures are the artifact `shots`, the package is the artifact `package`.

Mistakes in the types show up without it: `tools/remote.sh "cargo check --tests --target aarch64-apple-darwin --target-dir target/mac"`. What only a Mac needs is in `ui/mac.rs`. In texts for people use `keys::CTRL` and `keys::ALT`, there they are called Cmd and Option.

## Freesound without a key

`tools/freesound.py` stands in for it, with sounds and answers that are made up. Only a debug build asks another address:

```
tools/remote.sh "python3 tools/freesound.py 8033 & RUSTCUT_FREESOUND=http://127.0.0.1:8033 XDG_CACHE_HOME=/tmp/rustcut-<yours>-cache tools/shot.sh name project <<'X' ... X
kill %1"
```

Any word is a key there, `wrong`, `limit` and `down` are the ones that fail, and nobody has a sound for `nothing`. The cache of your own keeps the made up sounds out of everybody else's.

## Measuring speed curves and made-up frames

```
tools/remote.sh "RUSTCUT_FOOTAGE=~/some-video.mp4 cargo test play_ramps -- --ignored --nocapture"       # what comes too late
tools/remote.sh "RUSTCUT_FOOTAGE=~/people.mp4 AT=0.4,2 cargo test flow_on_footage -- --ignored --nocapture"  # how far off, pictures in shots/
```

## Finding people

Tests take bright things for people and need no download. With the real network (`path` of `fetch::PEOPLE`, or the file anywhere):

```
tools/remote.sh "RUSTCUT_PEOPLE=~/rvm_mobilenetv3_fp16.onnx RUSTCUT_FOOTAGE=~/people.mp4 FROM=1 TO=3 cargo test --release look_for_people -- --ignored --nocapture"  # how quick, how large. SLOW=1 as without AVX2
```

A build for development looks ten times slower than a release. The window takes the file from another address with `RUSTCUT_MODELS=file:///folder/`.

## Measuring speed

- `tools/remote.sh "FOOTAGE=~/rustcut/media cargo test work_per_picture -- --ignored --nocapture"` counts passes, pixels, bytes to the card and processor time for a picture with every effect and transition, `ONLY=Cartoon` for some. The counts are the same on every computer, the times are those of a software renderer.
- `RUSTCUT_PACE=file` in a debug build writes a line each time the window is drawn: when, how many ms, with a new picture or not, and who asked for it. A window that rests but is drawn again and again shows up there with its reason.

## Before you commit

```
tools/check.sh && git commit ...
```

Formatting and every test, and it stops when one fails. A failing test that "has nothing to do with it" still has a reason: find it.
