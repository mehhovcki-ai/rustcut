//! What happened between two states of a project, in words for the list of steps. They come from comparing, so every
//! edit has them, whoever writes it. What is not known here is told in general words, which are true as well.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// something that was done to a clip, "{}" stands for the clip. The first of these in a step gives it its name.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Did {
    /// another file, and another name: with one clip they say which
    Replaced,
    Renamed,
    /// complete words
    Said(String),
    /// one of its settings
    Set(&'static str),
    Trimmed,
    Moved,
}

/// The words for a step from `a` to `b`. `mine` are the selected clips: when others only made room for them, they
/// are not worth a word.
pub fn step_words(a: &Project, b: &Project, mine: &BTreeSet<Id>) -> String {
    let (old, new) = (clips(a), clips(b));
    if a.fps != b.fps && !old.is_empty() {
        let n = |f: Fps| crate::lang::point((f.f64() * 100.0).round() / 100.0);
        return tf!("Frame rate from {} to {}", n(a.fps), n(b.fps));
    }
    if a.script != b.script {
        return t!("Changed the text of the teleprompter").into();
    }
    if a.magnetic != b.magnetic {
        return t!(if b.magnetic { "Magnet on" } else { "Magnet off" }).into(); // the gaps it closes are its doing
    }
    if let Some(words) = timelines(a, b, &old, &new) {
        return words;
    }
    let gone: Vec<&Media> = a.media.iter().filter(|m| b.media(m.id).is_none()).collect();
    if !gone.is_empty() {
        return tf!("Removed {} from the project", files(&gone));
    }
    things(a, b)
        .or_else(|| whole(a, b))
        .or_else(|| come_and_go(a, b, &old, &new))
        .or_else(|| changed(a, b, &old, &new, mine))
        .or_else(|| tracks(a, b))
        .or_else(|| rest(a, b))
        .unwrap_or(t!("Changed the project").into())
}

/// what happened to whole timelines and compound clips
fn timelines(a: &Project, b: &Project, old: &BTreeMap<Id, (usize, &Clip)>, new: &BTreeMap<Id, (usize, &Clip)>) -> Option<String> {
    let lines = |p: &Project, not: &Project| {
        // the item a project gets for its only timeline is not worth a word
        let one = if not.open == 0 { p.open } else { 0 };
        p.media.iter().filter(|m| m.is_line() && m.id != one && not.media(m.id).is_none()).cloned().collect::<Vec<_>>()
    };
    let (come, gone) = (lines(b, a), lines(a, b));
    let shows = |c: &Clip, all: &[Media]| matches!(c.kind, Kind::Media(id) if all.iter().any(|m| m.id == id));
    let removed: Vec<&Clip> = old.iter().filter(|c| !new.contains_key(c.0)).map(|c| c.1.1).collect();
    if let Some((_, c)) = new.iter().filter(|c| !old.contains_key(c.0)).map(|c| c.1).find(|c| shows(c.1, &come)) {
        return Some(tf!("Made {} of {}", called(b, c), if removed.len() == 1 { t!("a clip").into() } else { some(a, &removed) }));
    }
    let apart: Vec<&Clip> = removed.into_iter().filter(|c| a.media_of(c).is_some_and(|m| m.is_line())).collect();
    if !apart.is_empty() && new.keys().any(|id| !old.contains_key(id)) {
        return Some(tf!("Took {} apart", some(a, &apart)));
    }
    if let Some(m) = come.first() {
        let own = new.values().find(|c| shows(c.1, &come)).map(|c| old.get(&c.1.id).map_or(t!("a clip").into(), |o| called(a, o.1)));
        return Some(own.map_or_else(|| tf!("Added {}", short(&m.shown())), |c| tf!("Gave {c} a timeline of its own")));
    }
    if !gone.is_empty() {
        return Some(tf!("Removed {} from the project", files(&gone.iter().collect::<Vec<_>>())));
    }
    let named = a.media.iter().filter(|m| m.is_line()).find_map(|m| Some((m, b.media(m.id).filter(|n| n.name != m.name)?)));
    named.map(|(x, y)| tf!("Renamed {} to {}", short(&x.shown()), short(&y.shown())))
}

fn clips(p: &Project) -> BTreeMap<Id, (usize, &Clip)> {
    p.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().map(move |c| (c.id, (t, c)))).collect()
}

fn short(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() > 32 { s.chars().take(31).collect::<String>().trim_end().to_string() + "…" } else { s.into() }
}

fn called(p: &Project, c: &Clip) -> String {
    match (&c.kind, short(&p.shown(c))) {
        (_, name) if name.is_empty() => t!("a text").into(),
        (Kind::Text(_), name) if c.name.is_empty() => tf!("“{name}”"),
        (_, name) => name,
    }
}

fn some(p: &Project, all: &[&Clip]) -> String {
    if let [c] = all { called(p, c) } else { tf!("{} clips", all.len()) }
}
fn files(all: &[&Media]) -> String {
    if let [m] = all { short(&m.shown()) } else { tf!("{} files", all.len()) }
}

/// Commands for many clips at once: do them again and look whether the same comes out.
fn things(a: &Project, b: &Project) -> Option<String> {
    let all = |p: &Project| p.media.iter().flat_map(|m| m.traces.clone()).collect::<Vec<_>>();
    let (old, new) = (all(a), all(b));
    let name = |t: &Trace| short(&crate::lang::given(&t.name));
    if let Some(t) = new.iter().find(|t| old.iter().all(|o| o.id != t.id)) {
        // files that came with everything about them
        return b.media.iter().all(|m| a.media(m.id).is_some()).then(|| tf!("Followed {}", name(t)));
    }
    if let Some(t) = old.iter().find(|t| new.iter().all(|n| n.id != t.id)) {
        return Some(tf!("Stopped following {}", name(t)));
    }
    let (was, now) = old.iter().zip(&new).find(|(a, b)| a != b)?;
    let words = match () {
        _ if was.name != now.name => tf!("Renamed {} to {}", name(was), name(now)),
        _ if was.hand != now.hand || was.trail != now.trail => tf!("Put {} right", name(now)),
        _ => tf!("Changed how smooth {} goes", name(now)),
    };
    Some(words)
}

fn whole(a: &Project, b: &Project) -> Option<String> {
    let try_it = |words: String, change: &dyn Fn(&mut Project)| {
        let mut p = a.clone();
        change(&mut p);
        p.pack_main();
        p.follow_main(a);
        let same = |p: &Project| p.tracks.iter().filter(|t| !t.clips.is_empty()).map(|t| t.clips.clone()).collect::<Vec<_>>();
        (p != *a && same(&p) == same(b)).then_some(words)
    };
    if a.tracks.len() == b.tracks.len() && a.tracks != b.tracks && a.tracks.iter().all(|t| b.tracks.contains(t)) {
        return Some(t!("Moved a track").into());
    }
    if let Some(r) = a.range.filter(|_| b.range.is_none()) {
        let (len, out) = (crate::lang::point((a.fps.secs(r.1 - r.0) * 10.0).round() / 10.0), a.clips_in(r));
        return try_it(tf!("Took out a range of {len} s"), &|p| _ = p.take_out(r, true))
            .or_else(|| try_it(tf!("Took out a range of {len} s, left a gap"), &|p| _ = p.take_out(r, false)))
            .filter(|_| out);
    }
    // only when nothing but places has changed
    let count = |p: &Project| p.tracks.iter().map(|t| t.clips.len()).collect::<Vec<_>>();
    if count(a) != count(b) || a.tracks.iter().zip(&b.tracks).all(|(a, b)| a.clips == b.clips) {
        return None;
    }
    try_it(t!("Closed the gaps in all tracks").into(), &|p| _ = p.close_all_gaps()).or_else(|| {
        let on = (0..a.tracks.len())
            .find_map(|t| try_it(tf!("Closed the gaps on {}", short(&crate::lang::given(&a.tracks[t].name))), &|p| _ = p.close_gaps(t)));
        on
    })
}

/// clips that are new or gone
fn come_and_go(a: &Project, b: &Project, old: &BTreeMap<Id, (usize, &Clip)>, new: &BTreeMap<Id, (usize, &Clip)>) -> Option<String> {
    let come: Vec<&Clip> = new.iter().filter(|c| !old.contains_key(c.0)).map(|c| c.1.1).collect();
    let gone: Vec<&Clip> = old.iter().filter(|c| !new.contains_key(c.0)).map(|c| c.1.1).collect();
    if come.is_empty() {
        return (!gone.is_empty()).then(|| tf!("Deleted {}", some(a, &gone)));
    }
    // the noise for a hole is a file of its own that was not there before
    let room = |c: &Clip| c.name == "Room" && matches!(c.kind, Kind::Media(m) if a.media(m).is_none());
    match come.iter().filter(|c| room(c)).count() {
        0 => {}
        1 => return Some(t!("Filled a hole with the quiet of the room").into()),
        n => return Some(tf!("Filled {n} holes with the quiet of the room")),
    }
    if gone.is_empty() {
        // the clip each new one was cut from, when that got as much shorter
        let from = |c: &Clip| old.values().map(|o| o.1).find(|o| c.kind == o.kind && c.seed != 0 && (c.seed == o.id || c.seed == o.seed));
        let hosts: BTreeSet<Id> = come.iter().filter_map(|c| from(c)).map(|c| c.id).collect();
        let hosts: Vec<&Clip> = hosts.iter().map(|id| old[id].1).collect();
        if come.iter().all(|c| from(c).is_some()) {
            let len = |all: &mut dyn Iterator<Item = &&Clip>| all.map(|c| c.len).sum::<i64>();
            let left: Vec<&Clip> = hosts.iter().filter_map(|c| Some(new.get(&c.id)?.1)).collect();
            if len(&mut hosts.iter()) == len(&mut left.iter().chain(&come)) {
                return Some(tf!("Split {}", some(a, &hosts)));
            }
            if come.iter().any(|c| c.freeze) && !hosts.iter().any(|c| c.freeze) {
                return Some(tf!("Froze a frame of {}", some(a, &hosts)));
            }
        }
        let muted: Vec<&Clip> = old.values().filter(|c| !c.1.muted && new[&c.1.id].1.muted).map(|c| c.1).collect();
        if !muted.is_empty() && come.iter().all(|c| muted.iter().any(|m| m.kind == c.kind && m.start == c.start)) {
            return Some(tf!("Separated the sound of {}", some(a, &muted)));
        }
        return Some(tf!("Added {}", some(b, &come)));
    }
    Some(tf!("Added {}, removed {}", some(b, &come), some(a, &gone)))
}

/// clips that were there and still are
fn changed(
    a: &Project,
    b: &Project,
    old: &BTreeMap<Id, (usize, &Clip)>,
    new: &BTreeMap<Id, (usize, &Clip)>,
    mine: &BTreeSet<Id>,
) -> Option<String> {
    let mut did: BTreeMap<Did, Vec<&Clip>> = BTreeMap::new();
    for (id, (t, c)) in new {
        let (was_t, was) = old.get(id)?;
        let on = a.tracks[*was_t].kind == b.tracks[*t].kind
            && a.of_kind(b.tracks[*t].kind).iter().position(|x| x == was_t) == b.of_kind(b.tracks[*t].kind).iter().position(|x| x == t);
        for d in what(was, c, b.fps, on) {
            did.entry(d).or_default().push(c);
        }
    }
    let set: Vec<&'static str> = did.keys().filter_map(|d| if let Did::Set(s) = d { Some(*s) } else { None }).collect();
    let (first, of) = did.iter().next()?;
    // several settings of the same clips in one sentence
    if !set.is_empty() && matches!(first, Did::Set(_)) {
        let ids: BTreeSet<Id> = did.iter().filter(|d| matches!(d.0, Did::Set(_))).flat_map(|d| d.1).map(|c| c.id).collect();
        let of: Vec<&Clip> = ids.iter().map(|id| new[id].1).collect();
        let of = some(b, &of);
        return Some(match set[..] {
            [what] => tf!("Changed {what} of {of}", what = t!(what)),
            [one, two] => tf!("Changed {one} and {two} of {of}", one = t!(one), two = t!(two)),
            _ => tf!("Changed {n} settings of {of}", n = set.len()),
        });
    }
    let chosen: Vec<&Clip> = of.iter().copied().filter(|c| mine.contains(&c.id)).collect();
    let of = if chosen.is_empty() { of } else { &chosen };
    let (one, of) = (of.len() == 1, some(b, of));
    Some(match first {
        Did::Said(words) => words.replacen("{}", &of, 1),
        Did::Replaced if one => tf!("Replaced a file with {of}"),
        Did::Replaced => tf!("Replaced the file of {of}"),
        Did::Renamed if one => tf!("Renamed a clip to {of}"),
        Did::Renamed => tf!("Renamed {of}"),
        Did::Trimmed => tf!("Trimmed {of}"),
        _ => tf!("Moved {of}"),
    })
}

fn what(a: &Clip, b: &Clip, fps: Fps, same_track: bool) -> Vec<Did> {
    if a == b && same_track {
        return vec![];
    }
    let say = |words: &str| vec![Did::Said(t!(words).into())];
    let time = |c: &Clip| c.params.get(&Param::Time).cloned();
    // the keys of a progress bar stretch with it, that is no other look
    let trimmed = a.len != b.len && a.material().zip(b.material()).is_some_and(|(x, y)| x.kind == y.kind);
    if let (Kind::Shape(x), Kind::Shape(y)) = (&a.kind, &b.kind)
        && a.len == b.len
        && x != y
    {
        // something was drawn, or a point of an outline moved and its clip with it
        return match y.strokes.len().cmp(&x.strokes.len()) {
            std::cmp::Ordering::Greater => say("Drew on {}"),
            std::cmp::Ordering::Less => say("Took a line off {}"),
            _ if x.look.masks != y.look.masks => vec![Did::Set("shape")],
            _ => vec![Did::Set("look")],
        };
    }
    if a.kind != b.kind && !trimmed && a.shape().is_none() {
        return match (&a.kind, &b.kind) {
            (Kind::Text(x), Kind::Text(y)) if x.text != y.text => say("Wrote {}"),
            (Kind::Text(_), Kind::Text(_)) => vec![Did::Set("text style")],
            (Kind::Media(_), Kind::Media(_)) if !b.takes.is_empty() => say("Chose another take for {}"),
            (Kind::Media(_), Kind::Media(_)) => vec![Did::Replaced],
            (Kind::Camera(_), Kind::Camera(_)) => vec![Did::Set("camera")],
            (Kind::Light(_), Kind::Light(_)) => vec![Did::Set("light")],
            (Kind::Material(x), Kind::Material(y)) if x.kind != y.kind => say("Changed the material to {}"),
            _ => vec![Did::Set("look")],
        };
    }
    // these change its length and everything that counts from its start
    if (a.speed, &a.ramp, a.freeze, a.tape, a.between) != (b.speed, &b.ramp, b.freeze, b.tape, b.between)
        || (time(a) != time(b) && a.len == b.len)
    {
        return say("Changed the speed of {}");
    }
    if a.reverse != b.reverse {
        return say("Turned {} around");
    }
    if a.len != b.len {
        return vec![Did::Trimmed];
    }
    if (a.src_in - b.src_in).abs() * fps.f64() > 1e-3 {
        return say("Slipped {}");
    }
    let mut out = vec![];
    let mut tell = |on: bool, words: String| {
        if on {
            out.push(Did::Said(t!(&words).into()))
        }
    };
    tell(a.off != b.off, if b.off { "Switched off {}" } else { "Switched on {}" }.into());
    tell(a.color != b.color, "Coloured {}".into());
    tell(a.group != b.group, if b.group.is_some() { "Grouped {}" } else { "Ungrouped {}" }.into());
    tell(a.muted != b.muted, if b.muted { "Muted {}" } else { "Unmuted {}" }.into());
    tell(
        a.marks != b.marks,
        match a.marks.len().cmp(&b.marks.len()) {
            std::cmp::Ordering::Less => "Added a marker to {}",
            std::cmp::Ordering::Greater => "Removed a marker from {}",
            _ => "Changed a marker of {}",
        }
        .into(),
    );
    tell(a.said != b.said && a.words() == b.words(), "Checked the words of {}".into());
    tell(
        a.trans != b.trans,
        match (&a.trans, &b.trans) {
            (Some(_), None) => "Removed the transition of {}".into(),
            (x, Some(y)) if x.as_ref().is_none_or(|x| x.look.kind != y.look.kind) => {
                tf!("Added {} to {{}}", y.look.kind().map_or(t!("a transition"), |k| t!(k.name)))
            }
            _ => "Changed the transition of {}".into(),
        },
    );
    tell(a.repairs != b.repairs, "Repaired the sound of {}".into());
    tell(
        a.follow != b.follow,
        match (a.follow, b.follow) {
            (_, None) => "Let {} follow nothing any more",
            (x, Some(y)) if x.is_none_or(|x| x.to != y.to) => "Let {} follow another clip",
            _ => "Changed what {} follows",
        }
        .into(),
    );
    tell(
        a.aim != b.aim,
        match (a.aim, b.aim) {
            (None, _) => "Kept a thing in the middle of {}",
            (_, None) => "Let {} stand still again",
            _ => "Changed how calmly {} follows a thing",
        }
        .into(),
    );
    tell(
        a.drives != b.drives,
        match a.drives.len().cmp(&b.drives.len()) {
            std::cmp::Ordering::Less => "Let something move a value of {}",
            std::cmp::Ordering::Greater => "Let nothing else move a value of {}",
            _ => "Changed what moves a value of {}",
        }
        .into(),
    );
    tell(a.space.is_some() != b.space.is_some(), if b.space.is_some() { "Let {} stand in 3D" } else { "Laid {} flat" }.into());
    tell(a.orient != b.orient, if b.orient { "Let {} turn along its path" } else { "Let {} keep its angle" }.into());
    let picture = |c: &Clip| c.effects.iter().map(|e| (e.id, e.kind().map_or(t!("an effect"), |k| t!(k.name)))).collect();
    let sound = |c: &Clip| c.sound_effects.iter().map(|e| (e.id, t!(e.fx.name()))).collect();
    let voice = a.worn_voice() != b.worn_voice();
    tell(voice, b.worn_voice().map_or("Took the voice changer off {}".into(), |v| tf!("Changed the voice of {{}}: {}", t!(v))));
    let heard = a.sound_effects != b.sound_effects && !voice;
    for (differ, x, y) in [(a.effects != b.effects, picture(a), picture(b)), (heard, sound(a), sound(b))] {
        tell(differ, effects(x, y));
    }
    let known: &[(&'static str, bool)] = &[
        ("fades", (a.fade_in, a.fade_out) != (b.fade_in, b.fade_out)),
        ("animation", (&a.anim_in, &a.anim_out, &a.anim_loop, a.timing) != (&b.anim_in, &b.anim_out, &b.anim_loop, b.timing)),
        ("3D look", a.space.is_some() && b.space.is_some() && a.space != b.space),
        ("thickness", a.body != b.body),
        ("360° view", a.globe != b.globe),
        ("direction", (a.flip_h, a.flip_v) != (b.flip_h, b.flip_v)),
        ("blending", a.blend != b.blend),
        ("masks", a.masks != b.masks),
        ("track matte", a.matte != b.matte),
        ("motion blur", a.shutter != b.shutter),
        ("loudness", a.gain != b.gain),
        ("sound track", (a.sound, a.side, &a.route) != (b.sound, b.side, &b.route)),
        ("take", a.takes != b.takes),
    ];
    out.extend(known.iter().filter(|k| k.1).map(|k| Did::Set(k.0)));
    if a.name != b.name {
        out.push(Did::Renamed);
    }
    // a flip takes the crop to the other side
    let flipped = (a.flip_h, a.flip_v) != (b.flip_h, b.flip_v);
    let params = a.params.keys().chain(b.params.keys()).filter(|p| a.params.get(p) != b.params.get(p));
    out.extend(params.map(|p| Did::Set(value(*p))).filter(|d| !(flipped && *d == Did::Set("crop"))));
    out.sort();
    out.dedup();
    // where it went is only worth a word when nothing else was done
    if out.is_empty() && (a.start != b.start || !same_track) {
        return vec![Did::Moved];
    }
    if out.is_empty() { vec![Did::Set("settings")] } else { out }
}

fn value(p: Param) -> &'static str {
    use Param::*;
    match p {
        X | Y | Z => "position",
        Scale | Width | Height => "size",
        Rotation | TurnX | TurnY => "rotation",
        AnchorX | AnchorY => "anchor",
        Opacity => "opacity",
        CropL | CropT | CropR | CropB => "crop",
        Volume => "volume",
        Pan => "pan",
        Time => "speed",
        _ => "text style",
    }
}

fn effects(a: Vec<(Id, &'static str)>, b: Vec<(Id, &'static str)>) -> String {
    let more: Vec<_> = b.iter().filter(|x| !a.contains(x)).collect();
    let less: Vec<_> = a.iter().filter(|x| !b.contains(x)).collect();
    match (&more[..], &less[..]) {
        ([x], []) => tf!("Added {} to {{}}", x.1),
        ([], [x]) => tf!("Removed {} from {{}}", x.1),
        _ if a.len() == 1 && a == b => tf!("Changed {} of {{}}", a[0].1),
        _ => t!("Changed the effects of {}").into(),
    }
}

fn tracks(a: &Project, b: &Project) -> Option<String> {
    let name = |t: &Track| short(&crate::lang::given(&t.name));
    if a.tracks == b.tracks {
        return None;
    }
    let names = |p: &Project| p.tracks.iter().map(name).collect::<Vec<_>>();
    let (x, y) = (names(a), names(b));
    if x.len() != y.len() {
        let (more, less) = if y.len() > x.len() { (&y, &x) } else { (&x, &y) };
        let one: Vec<_> = more.iter().filter(|n| !less.contains(n)).collect();
        return Some(match (&one[..], y.len() > x.len()) {
            ([name], true) => tf!("Added {name}"),
            ([name], false) => tf!("Deleted {name}"),
            (_, true) => t!("Added a track").into(),
            (_, false) => t!("Deleted a track").into(),
        });
    }
    let differ: Vec<(&Track, &Track)> = a.tracks.iter().zip(&b.tracks).filter(|(a, b)| a != b).collect();
    let [(a, b)] = differ[..] else { return Some(tf!("Changed {} tracks", differ.len())) };
    let n = name(b);
    Some(match () {
        _ if a.name != b.name => tf!("Renamed {} to {n}", name(a)),
        _ if a.lock != b.lock => {
            if b.lock {
                tf!("Locked {n}")
            } else {
                tf!("Unlocked {n}")
            }
        }
        _ if a.hide != b.hide => {
            if b.hide {
                tf!("Hid {n}")
            } else {
                tf!("Showed {n}")
            }
        }
        _ if a.mute != b.mute => {
            if b.mute {
                tf!("Muted {n}")
            } else {
                tf!("Unmuted {n}")
            }
        }
        _ if a.solo != b.solo => {
            if b.solo {
                tf!("Solo of {n} on")
            } else {
                tf!("Solo of {n} off")
            }
        }
        _ if a.height != b.height => tf!("Changed the height of {n}"),
        _ if a.volume != b.volume => tf!("Changed the volume of {n}"),
        _ if a.pan != b.pan => tf!("Changed pan of {n}"),
        _ if a.effects != b.effects => {
            let all = |t: &Track| t.effects.iter().map(|e| (e.id, t!(e.fx.name()))).collect();
            effects(all(a), all(b)).replacen("{}", &n, 1)
        }
        _ => tf!("Changed {n}"),
    })
}

fn rest(a: &Project, b: &Project) -> Option<String> {
    let new: Vec<&Media> = b.media.iter().filter(|m| a.media(m.id).is_none()).collect();
    if !new.is_empty() {
        return Some(tf!("Imported {}", files(&new)));
    }
    if let Some((x, y)) = a.media.iter().zip(&b.media).filter(|m| !m.0.is_line()).find(|(x, y)| x != y) {
        return Some(match () {
            _ if x.path != y.path => tf!("Found {}", short(&y.name)),
            _ if x.beats != y.beats => tf!("Changed the beats of {}", short(&y.name)),
            _ => tf!("Changed the kept parts of {}", short(&y.name)),
        });
    }
    Some(match () {
        _ if a.markers != b.markers => t!(match a.markers.len().cmp(&b.markers.len()) {
            std::cmp::Ordering::Less => "Added a marker",
            std::cmp::Ordering::Greater => "Removed a marker",
            _ => "Changed a marker",
        })
        .into(),
        _ if a.globe != b.globe => t!(if b.globe { "Made it a 360° video" } else { "Made it an ordinary video" }).into(),
        _ if (a.w, a.h) != (b.w, b.h) => tf!("Size of the video {} x {}", b.w, b.h),
        _ if a.fps != b.fps => tf!("Frame rate {}", crate::lang::point((b.fps.f64() * 100.0).round() / 100.0)),
        _ if a.range != b.range => t!(if b.range.is_some() { "Marked a range" } else { "Cleared the range" }).into(),
        _ if a.linked != b.linked => {
            t!(if b.linked { "Clips follow the main track: on" } else { "Clips follow the main track: off" }).into()
        }
        _ if a.sound_end != b.sound_end => {
            t!(if b.sound_end { "The video ends with the last sound" } else { "The video ends with the last picture" }).into()
        }
        _ if a.shutter != b.shutter => t!("Changed the motion blur").into(),
        _ if (&a.master, &a.buses, a.speakers) != (&b.master, &b.buses, b.speakers) => t!("Changed the mix").into(),
        _ => return None,
    })
}

impl Project {
    fn clips_in(&self, (a, b): (i64, i64)) -> bool {
        self.tracks.iter().any(|t| !t.lock && !t.free(a, b))
    }
}
