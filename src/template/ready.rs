//! The templates that come with rustcut. Each is a list of clips over a song of our own (music.rs), nothing in them belongs to
//! somebody else. Times are in beats, so a cut is where one counts it.
use super::music::Song;
use crate::lang::{sample, text_in};
use crate::model::*;

pub struct Ready {
    pub key: &'static str,
    pub name: &'static str,
    pub shows: f64,
    pub song: Song,
    make: fn(&mut Make),
    size: (u32, u32),
}

const WIDE: (u32, u32) = (1920, 1080);
const TALL: (u32, u32) = (1080, 1920);
const WHITE: [u8; 4] = [255; 4];
const INK: [u8; 4] = [18, 19, 20, 255];
const YELLOW: [u8; 4] = [255, 222, 60, 255];

pub static READY: [Ready; 5] = [
    Ready {
        key: "photo-dump",
        name: "Photo dump",
        shows: 11.5,
        song: Song {
            bpm: 124.0,
            chords: &[[50, 57, 62, 66], [47, 54, 59, 62], [43, 50, 59, 62], [45, 52, 57, 61]],
            bars: &["kpa", "kspar", "kshbpa", "kshbpa", "kshbpax"],
            kick: "x...x...x...x...",
            bass: "..x...x...x...x.",
            melody: "0..2..3..5..3.2.",
        },
        make: photo_dump,
        size: TALL,
    },
    Ready {
        key: "before-after",
        name: "Before and after",
        shows: 9.7,
        song: Song {
            bpm: 96.0,
            chords: &[[45, 52, 60, 64], [41, 53, 57, 60], [48, 55, 60, 64], [43, 55, 59, 62]],
            bars: &["pr", "kpax", "kshbpa", "kshbpa"],
            kick: "x.....x...x.....",
            bass: "x.....x...x...x.",
            melody: "0.4.3.2.5.3.2...",
        },
        make: before_after,
        size: TALL,
    },
    Ready {
        key: "intro",
        name: "Intro with a name",
        shows: 9.0,
        song: Song {
            bpm: 128.0,
            chords: &[[41, 53, 56, 60], [41, 53, 56, 60], [44, 51, 56, 60], [39, 51, 55, 58]],
            bars: &["ksr", "kshbpax", "kshbpa", "kshbpa"],
            kick: "x...x...x...x...",
            bass: "x.xx.xx.x.xx.xx.",
            melody: "4.2.5...4.2.6...",
        },
        make: intro,
        size: WIDE,
    },
    Ready {
        key: "trailer",
        name: "Trailer",
        shows: 26.0,
        song: Song {
            bpm: 100.0,
            chords: &[[38, 50, 53, 57], [38, 50, 53, 57], [34, 46, 53, 58], [36, 48, 52, 55]],
            bars: &["px", "p", "pxa", "pa", "kpbxa", "ksbpar", "px", "p"],
            kick: "x...x...x...x.x.",
            bass: "x.x.x.x.x.x.x.x.",
            melody: "0...2...3...2...",
        },
        make: trailer,
        size: WIDE,
    },
    Ready {
        key: "three-points",
        name: "Short with three points",
        shows: 8.0,
        song: Song {
            bpm: 112.0,
            chords: &[[48, 55, 64, 67], [45, 52, 60, 64], [41, 53, 57, 60], [43, 50, 59, 62]],
            bars: &["kpar", "kshbpa", "kshba", "kshbpa", "kshba", "kshbpa", "kshbpax"],
            kick: "x...x...x...x...",
            bass: "x..x..x.x..x..x.",
            melody: "4..2.4..5..2.3..",
        },
        make: three_points,
        size: TALL,
    },
];

/// a template on its way
struct Make {
    p: Project,
    gap: f64,
    slots: usize,
}

impl Ready {
    /// its project, the pictures that stand in its slots, and the number of its song. None of these files are there yet
    pub fn project(&self) -> (Project, Vec<Id>, Id) {
        let mut p = Project { w: self.size.0, h: self.size.1, ..Default::default() };
        let beats = self.song.beats();
        let (id, dur) = (p.id(), self.song.secs() + 2.0);
        let sounds = vec![Sound { name: String::new(), channels: 2 }];
        // stays English
        let name = format!("{} (rustcut)", self.name);
        p.media.push(Media { id, name, dur, audio: true, sounds, beats, ..Default::default() });
        let mut m = Make { gap: p.fps.f64() * 60.0 / self.song.bpm, p, slots: 0 };
        let mut song = m.clip(0.0, self.song.bars.len() as f64 * 4.0, Kind::Media(id));
        song.opening = Some(Opening { pace: 1.0, ..Default::default() });
        m.p.place(TrackKind::Audio, song);
        (self.make)(&mut m);
        let stands = m.p.media.iter().filter(|m| m.video).map(|m| m.id).collect();
        (m.p, stands, id)
    }
    pub fn frame(&self, p: &Project) -> i64 {
        (self.shows * p.fps.f64() * 60.0 / self.song.bpm) as i64
    }
}

impl Make {
    fn at(&self, beat: f64) -> i64 {
        (beat * self.gap).round() as i64
    }
    fn clip(&mut self, from: f64, to: f64, kind: Kind) -> Clip {
        let start = self.at(from);
        Clip::new(self.p.id(), kind, start, self.at(to) - start)
    }
    /// a place for a picture of this shape
    fn shaped(&mut self, from: f64, to: f64, (w, h): (u32, u32)) -> Clip {
        self.slots += 1;
        let id = self.p.id();
        // stays English
        let stand = Media { id, name: format!("Slot {}", self.slots), w, h, video: true, still: true, ..Default::default() };
        self.p.media.push(Media { matrix: "bt601".into(), vcodec: "png".into(), ..stand });
        let c = self.clip(from, to, Kind::Media(id));
        Clip { muted: true, opening: Some(Opening { stand: id, pace: 1.0, again: false }), ..c }
    }
    /// one that fills the canvas
    fn slot(&mut self, from: f64, to: f64) -> Clip {
        let (w, h) = (self.p.w / 3, self.p.h / 3);
        self.shaped(from, to, (w, h))
    }
    /// puts it at the end of the main track
    fn main(&mut self, c: Clip) {
        self.p.tracks[0].clips.push(c);
    }
    fn over(&mut self, c: Clip) {
        self.p.place_on_top(c);
    }
    fn material(&mut self, name: &str, from: f64, to: f64) -> Clip {
        let made = MATERIAL_PRESETS.iter().find(|m| m.name == name).expect("it is in the table");
        let c = self.clip(from, to, Kind::Adjust);
        let look = made.clip(self.p.fps, c.len);
        Clip { id: c.id, start: c.start, len: c.len, ..look }
    }
    /// a text that others change
    fn text(&mut self, from: f64, to: f64, words: &str, [x, y]: [f32; 2], style: TextStyle) -> Clip {
        let c = self.clip(from, to, Kind::Text(TextStyle { text: words.into(), ..style }));
        let mut c = Clip { opening: Some(Opening { pace: 1.0, ..Default::default() }), ..c };
        (c.anim(Param::X).v, c.anim(Param::Y).v) = (x, y);
        c
    }
    fn motion(&self, kind: MotionKind, frames: i64, strength: f32) -> Motion {
        Motion { len: frames, strength, ..Motion::new(kind, self.p.fps) }
    }
    /// values of a clip at beats that count from its start
    fn keys(&self, c: &mut Clip, param: Param, keys: &[(f64, f32)], ease: Ease) {
        let from = c.start as f64 / self.gap;
        c.anim(param).keys = keys.iter().map(|(b, v)| Key { t: self.at(from + b) - c.start, v: *v, ease }).collect();
    }
}

fn effect(c: &mut Clip, key: &str, values: &[(&str, &[f32])]) {
    let id = c.add_effect(EffectKind::find(key).expect("it is in the table"));
    for (key, v) in values {
        for (i, v) in v.iter().enumerate() {
            let slot = c.effect(id).and_then(|e| e.slot(key, i as u8)).expect("it has this value");
            c.anim_mut(slot).expect("it has this value").v = *v;
        }
    }
}

const SOFT: Ease = Ease::Curve(Curve::Cubic, Dir::InOut);

fn photo_dump(m: &mut Make) {
    let zoom = |m: &Make, c: &mut Clip, n: usize| {
        let kind = if n % 2 == 0 { MotionKind::SlowIn } else { MotionKind::SlowOut };
        c.anim_loop.push(m.motion(kind, c.len, 0.8));
    };
    for (n, (from, to, turn)) in
        [(0.0, 2.0, ""), (2.0, 4.0, "to_whip"), (4.0, 6.0, "to_whip"), (6.0, 8.0, "to_whip")].into_iter().enumerate()
    {
        let mut c = m.slot(from, to);
        zoom(m, &mut c, n);
        c.trans = (!turn.is_empty()).then(|| Trans::new(turn, 8));
        m.main(c);
    }
    let mut table = m.material("Kraft paper", 8.0, 12.0);
    table.trans = Some(Trans::new("to_flash", 6));
    m.main(table);
    for (n, (x, y, turn)) in [(-0.09, -0.13, -8.0), (0.1, -0.05, 6.0), (-0.07, 0.09, -4.0), (0.05, 0.02, 9.0)].into_iter().enumerate() {
        let mut c = m.shaped(8.0 + n as f64, 12.0, (512, 640));
        (c.anim(Param::X).v, c.anim(Param::Y).v) = (x, y);
        (c.anim(Param::Scale).v, c.anim(Param::Rotation).v) = (0.68, turn);
        effect(&mut c, "outline", &[("width", &[0.014]), ("colour", &[1.0, 1.0, 1.0, 1.0])]);
        effect(&mut c, "shadow", &[("distance", &[0.008]), ("soft", &[0.02])]);
        c.anim_in.push(m.motion(MotionKind::Slam, 6, 0.7));
        m.over(c);
    }
    for (n, (from, to)) in [(12.0, 14.0), (14.0, 15.0), (15.0, 16.0), (16.0, 20.0)].into_iter().enumerate() {
        let mut c = m.slot(from, to);
        zoom(m, &mut c, n);
        c.trans = [0, 3].contains(&n).then(|| Trans::new("to_flash", 6));
        m.main(c);
    }
    let style = |size, bold| TextStyle { size, bold, shadow: 10.0, ..Default::default() };
    let mut title = m.text(0.0, 4.0, text_in("in the video", "July"), [0.0, -0.03], style(150.0, true));
    title.anim_in.push(m.motion(MotionKind::LettersPop, 12, 1.0));
    title.anim_out.push(m.motion(MotionKind::Fade, 6, 1.0));
    let mut below = m.text(1.0, 4.0, &sample("photo dump"), [0.0, 0.055], TextStyle { italic: true, ..style(52.0, false) });
    below.anim_in.push(m.motion(MotionKind::Rise, 8, 1.0));
    below.anim_out.push(m.motion(MotionKind::Fade, 6, 1.0));
    let mut bye = m.text(17.0, 20.0, &sample("more soon"), [0.0, 0.0], TextStyle { italic: true, ..style(84.0, true) });
    bye.anim_in.push(m.motion(MotionKind::Typewriter, 14, 1.0));
    [title, below, bye].into_iter().for_each(|c| m.over(c));
}

fn before_after(m: &mut Make) {
    let mut before = m.slot(0.0, 16.0);
    before.anim_in.push(m.motion(MotionKind::Fade, 12, 1.0));
    m.main(before);
    let way = [(0.0, 0.985), (1.0, 0.5), (3.0, 0.5), (4.5, 0.25), (6.0, 0.75), (7.0, 0.5), (8.0, 0.5), (9.0, 0.0)];
    let mut after = m.slot(4.0, 16.0);
    m.keys(&mut after, Param::CropL, &way, SOFT);
    m.over(after);
    let mut line = m.material("White", 4.0, 13.0);
    line.anim(Param::Width).v = 0.01;
    m.keys(&mut line, Param::X, &way.map(|(b, v)| (b, v - 0.5)), SOFT);
    effect(&mut line, "shadow", &[("distance", &[0.0]), ("soft", &[0.02])]);
    m.over(line);
    let tag = |back, color| TextStyle { size: 40.0, color, back: Some(back), ..Default::default() };
    let mut a = m.text(0.5, 12.0, &sample("DAY 1"), [-0.25, -0.36], tag(INK, WHITE));
    a.anim_in.push(m.motion(MotionKind::Pop, 9, 0.7));
    a.anim_out.push(m.motion(MotionKind::Fade, 8, 1.0));
    let mut b = m.text(5.0, 16.0, &sample("DAY 30"), [0.25, -0.36], tag(WHITE, INK));
    b.anim_in.push(m.motion(MotionKind::Pop, 9, 0.7));
    m.over(a);
    m.over(b);
}

fn intro(m: &mut Make) {
    for (n, (from, to)) in [(0.0, 2.0), (2.0, 4.0), (4.0, 16.0)].into_iter().enumerate() {
        let mut c = m.slot(from, to);
        c.anim_loop.push(m.motion(MotionKind::SlowIn, c.len, 1.0));
        c.trans = (n > 0).then(|| Trans::new(if n == 1 { "to_whip" } else { "to_flash" }, 8));
        m.main(c);
    }
    let mut dark = m.clip(4.0, 16.0, Kind::Adjust);
    effect(&mut dark, "blur", &[("radius", &[0.02])]);
    effect(&mut dark, "colour", &[("exposure", &[-1.1])]);
    dark.fade_in = m.at(1.0);
    m.over(dark);
    let mut name = m.text(4.0, 16.0, &sample("YOUR NAME"), [0.0, -0.05], TextStyle { size: 190.0, ..Default::default() });
    name.anim_in.push(m.motion(MotionKind::LettersRise, 18, 1.0));
    name.anim_loop.push(m.motion(MotionKind::SlowIn, name.len, 0.5));
    name.anim_out.push(m.motion(MotionKind::Blur, 14, 1.0));
    m.over(name);
    let mut line = m.material("White", 5.0, 16.0);
    (line.anim(Param::Y).v, line.anim(Param::Height).v) = (0.085, 0.006);
    m.keys(&mut line, Param::Width, &[(0.0, 0.01), (1.5, 0.3)], Ease::Curve(Curve::Expo, Dir::Out));
    line.anim_out.push(m.motion(MotionKind::Fade, 10, 1.0));
    m.over(line);
    let style = TextStyle { size: 58.0, bold: false, ..Default::default() };
    let mut about = m.text(6.0, 16.0, &sample("what this is about"), [0.0, 0.155], style);
    about.anim_in.push(m.motion(MotionKind::Rise, 12, 0.6));
    about.anim_out.push(m.motion(MotionKind::Fade, 10, 1.0));
    m.over(about);
}

fn trailer(m: &mut Make) {
    let beats = |m: &mut Make, from: f64, to: f64, slow: bool| {
        let mut c = m.slot(from, to);
        if slow {
            c.anim_loop.push(m.motion(MotionKind::SlowIn, c.len, 0.7));
            (c.fade_in, c.fade_out) = (12, 12);
        }
        m.main(c);
    };
    beats(m, 0.0, 4.0, true);
    let c = m.material("Black", 4.0, 8.0);
    m.main(c);
    beats(m, 8.0, 12.0, true);
    let c = m.material("Black", 12.0, 16.0);
    m.main(c);
    for (from, to) in [(16.0, 18.0), (18.0, 20.0), (20.0, 21.0), (21.0, 22.0), (22.0, 23.0), (23.0, 24.0)] {
        beats(m, from, to, false);
    }
    let c = m.material("Black", 24.0, 32.0);
    m.main(c);
    let mut look = m.clip(0.0, 24.0, Kind::Adjust);
    effect(&mut look, "colour", &[("contrast", &[0.18]), ("saturation", &[-0.15])]);
    effect(&mut look, "vignette", &[]);
    m.over(look);
    for y in [-0.44, 0.44] {
        let mut bar = m.material("Black", 0.0, 32.0);
        (bar.anim(Param::Y).v, bar.anim(Param::Height).v) = (y, 0.12);
        m.over(bar);
    }
    let style = |size| TextStyle { size, bold: false, ..Default::default() };
    for (from, to, words) in [(4.0, 8.0, sample("ONE SUMMER")), (12.0, 16.0, sample("FOUR FRIENDS"))] {
        let mut c = m.text(from, to, &words, [0.0, 0.0], style(104.0));
        c.anim_in.push(m.motion(MotionKind::Blur, 24, 0.8));
        c.anim_out.push(m.motion(MotionKind::Fade, 14, 1.0));
        c.anim_loop.push(m.motion(MotionKind::SlowIn, c.len, 0.5));
        m.over(c);
    }
    let mut title = m.text(24.0, 32.0, &sample("ONE WAY HOME"), [0.0, -0.03], TextStyle { bold: true, ..style(170.0) });
    title.anim_in.push(m.motion(MotionKind::Slam, 8, 0.8));
    title.anim_loop.push(m.motion(MotionKind::SlowIn, title.len, 0.5));
    title.anim_out.push(m.motion(MotionKind::Fade, 24, 1.0));
    m.over(title);
    let mut soon = m.text(27.0, 32.0, &sample("coming soon"), [0.0, 0.13], style(50.0));
    soon.anim_in.push(m.motion(MotionKind::Fade, 20, 1.0));
    soon.anim_out.push(m.motion(MotionKind::Fade, 24, 1.0));
    m.over(soon);
}

fn three_points(m: &mut Make) {
    for (n, (from, to)) in [(0.0, 4.0), (4.0, 12.0), (12.0, 20.0), (20.0, 28.0)].into_iter().enumerate() {
        let mut c = m.slot(from, to);
        c.anim_loop.push(m.motion(if n % 2 == 0 { MotionKind::SlowIn } else { MotionKind::SlowOut }, c.len, 0.8));
        c.trans = (n > 0).then(|| Trans::new("to_push", 10));
        m.main(c);
    }
    let loud = |size, color| TextStyle { size, color, outline: 9.0, outline_color: [0, 0, 0, 255], wide: Some(0.86), ..Default::default() };
    let mut hook = m.text(0.0, 4.0, &sample("3 things I wish I knew sooner"), [0.0, 0.0], loud(76.0, WHITE));
    hook.anim_in.push(m.motion(MotionKind::Pop, 9, 0.8));
    hook.anim_out.push(m.motion(MotionKind::Fade, 5, 1.0));
    m.over(hook);
    for (n, words) in
        [sample("Start before you feel ready"), sample("Done is better than perfect"), sample("Ask, most people like to help")]
            .into_iter()
            .enumerate()
    {
        let from = 4.0 + 8.0 * n as f64;
        let mut number = m.text(from, from + 8.0, &(n + 1).to_string(), [0.0, -0.31], loud(190.0, YELLOW));
        number.opening = None;
        number.anim_in.push(m.motion(MotionKind::Slam, 7, 0.8));
        m.over(number);
        let mut line = m.text(from + 1.0, from + 8.0, &words, [0.0, 0.2], loud(62.0, WHITE));
        line.anim_in.push(m.motion(MotionKind::Rise, 9, 1.0));
        m.over(line);
    }
    let bar = m.material("Progress bar", 0.0, 28.0);
    m.over(bar);
}
