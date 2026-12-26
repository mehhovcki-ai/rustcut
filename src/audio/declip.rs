//! Recordings that were too loud: finds the level at which the wave was cut off, and draws the tops again.
use crate::audio::*;
use crate::model::*;

/// Samples that are solved together, 43 ms: several beats of a low voice.
const SPAN: usize = 2048;
/// What foretells a sample, one more than there are samples it looks at. Twice as many are a little better for music
/// and worse for voices.
const N: usize = 33;
/// tops are looked at this many times, each time with what was drawn before. More makes long ones worse again
const ROUNDS: usize = 3;
/// what is over the limit by more was not cut there
const OVER: f32 = 1.25;

/// one top of the wave
#[derive(Clone, Copy)]
struct Top {
    /// how high it is, and how high it is for most of its time
    peak: f32,
    level: f32,
    /// how far it moves up and down on the plateau, as a share of it
    rough: f32,
    flat: bool,
}

/// Looks at all tops of a sound and says where they were cut off. A sound that was cut gets no higher than one level
/// again and again, and stays there: the tops are flat, however quiet it was made afterwards.
#[derive(Default)]
pub struct Tops([Vec<Top>; 2]);

impl Tops {
    pub fn listen(&mut self, sound: &[Frame]) {
        let same = sound.iter().all(|v| v[0] == v[1]);
        for c in 0..if same { 1 } else { 2 } {
            let mut from = 0;
            for i in 1..=sound.len() {
                let turned = i == sound.len() || (sound[i][c] < 0.0) != (sound[from][c] < 0.0);
                if turned {
                    let below = sound[from][c] < 0.0;
                    let half: Vec<f32> = sound[from..i].iter().map(|v| v[c].abs()).collect();
                    self.0[below as usize].extend(top(&half));
                    from = i;
                }
            }
        }
    }
    pub fn limit(&self) -> Cut {
        // both sides together tell more, but some microphones cut one side earlier
        let both = cut(&self.0.concat());
        let [up, down] = [0, 1].map(|s| cut(&self.0[s])).map(|own| if own.0 > 0.0 { own } else { both });
        Cut { up: up.0, down: down.0, soft: up.1.max(down.1) }
    }
}

/// the highest point between two moments of silence, if it is worth looking at
fn top(half: &[f32]) -> Option<Top> {
    let m = (0..half.len()).max_by(|a, b| half[*a].total_cmp(&half[*b]))?;
    let peak = half[m];
    if peak < 0.003 {
        return None;
    }
    // how wide it is at a part of its height, between the samples too
    let edges = |share: f32| {
        let y = peak * share;
        let cross = |inner: usize, outer: Option<f32>| outer.map_or(0.5, |o| (half[inner] - y) / (half[inner] - o).max(1e-9));
        let a = (0..m).rev().find(|i| half[*i] < y).map_or(0, |i| i + 1);
        let b = (m..half.len()).find(|i| half[*i] < y).unwrap_or(half.len()) - 1;
        let wide = (b - a) as f32 + cross(a, a.checked_sub(1).map(|i| half[i])) + cross(b, half.get(b + 1).copied());
        (wide, a, b)
    };
    let (narrow, (middle, a, b), wide) = (edges(0.97).0, edges(0.9), edges(0.75).0);
    // a round top gets narrower with the root of the way down, to 0.55 and 0.62, whatever its tone
    let flat = middle >= 2.5 && (narrow > 0.78 * middle || middle > 0.84 * wide);
    let (mut level, mut rough) = (peak, 0.0);
    if flat {
        let mut all = half[a..=b].to_vec();
        let k = all.len() / 2;
        level = *all.select_nth_unstable_by(k, f32::total_cmp).1;
        // the middle one again, the slopes at both ends are not the plateau
        all.iter_mut().for_each(|v| *v = (*v / level - 1.0).abs());
        rough = *all.select_nth_unstable_by(k, f32::total_cmp).1;
    }
    Some(Top { peak, level, rough, flat })
}

/// the level tops of one side were cut at and how rough they are, 0 when they were not
fn cut(tops: &[Top]) -> (f32, f32) {
    if tops.is_empty() {
        return (0.0, 0.0);
    }
    let mut high: Vec<f32> = tops.iter().map(|t| t.peak).collect();
    high.sort_unstable_by(f32::total_cmp);
    // Hardly any top is flat by nature, not one in a hundred. All of them are when a synthesiser makes them so.
    // a few clicks may be higher than everything else, more would be the one shout in an hour
    let highest = high[high.len() - 1 - (high.len() / 2000).min(3)];
    let mut flat: Vec<Top> = tops.iter().copied().filter(|t| t.flat && t.level > highest * 0.6).collect();
    flat.sort_unstable_by(|a, b| a.level.total_cmp(&b.level));
    // where most of them are alike
    let near = |i: usize| flat[i..].partition_point(|t| t.level < flat[i].level * 1.05);
    let Some(i) = (0..flat.len()).max_by_key(|i| near(*i)) else { return (0.0, 0.0) };
    let count = near(i);
    let some = &mut flat[i..i + count];
    let level = some[some.len() / 2].level;
    let reach = tops.iter().filter(|t| t.peak > level * 0.97).count();
    let over = tops.iter().filter(|t| t.peak > level * OVER).count();
    if count < 4 || count * 5 < reach || over * 5 > count || count * 10 > tops.len() * 9 {
        return (0.0, 0.0);
    }
    some.sort_unstable_by(|a, b| a.rough.total_cmp(&b.rough));
    (level, some[count / 2].rough)
}

pub struct DeclipDsp {
    heard: Vec<Frame>,
    /// what is added to the sound, from pieces that overlap
    more: Vec<Frame>,
    window: Vec<f32>,
    second: bool,
}

impl DeclipDsp {
    pub const LATE: usize = SPAN / CHUNK - 1;

    pub fn new(_: &Declip, _: i64) -> DeclipDsp {
        DeclipDsp { heard: vec![[0.0; 2]; SPAN], more: vec![[0.0; 2]; SPAN + CHUNK], window: hann(SPAN), second: false }
    }
    pub fn run(&mut self, d: &Declip, _: &Levels, buf: &mut Chunk) -> Work {
        self.heard.copy_within(CHUNK.., 0);
        self.heard[SPAN - CHUNK..].copy_from_slice(buf);
        self.more.copy_within(CHUNK.., 0);
        self.more[SPAN..].fill([0.0; 2]);
        self.second = !self.second;
        if !self.second {
            let side = |c: usize| self.heard.iter().map(|v| v[c]).collect::<Vec<f32>>();
            let left = side(0);
            let right = side(1);
            let a = draw(&left, &d.cut);
            let b = if left == right { None } else { Some(draw(&right, &d.cut)) };
            for (c, new) in [&a, b.as_ref().unwrap_or(&a)].into_iter().enumerate() {
                for (i, y) in new.iter().flatten() {
                    // two windows on top of each other make 1, four 2
                    self.more[*i][c] += (y - self.heard[*i][c]) * self.window[*i] * 0.5;
                }
            }
        }
        let (mut was, mut is) = (0f32, 0f32);
        let gain = from_db(d.level);
        for (i, v) in buf.iter_mut().enumerate() {
            let old = self.heard[i];
            *v = [0, 1].map(|c| old[c] + self.more[i][c] * d.amount);
            (was, is) = (was.max(peak(&[old])), is.max(peak(&[*v])));
            *v = v.map(|x| x * gain);
        }
        // how much higher the tops are now
        (to_db(was), (to_db(is) - to_db(was)).max(0.0))
    }
}

/// The samples that were cut off, by their place, as they may have been. None when there are none.
fn draw(x: &[f32], cut: &Cut) -> Option<Vec<(usize, f32)>> {
    let near = |share: f32| [cut.up, cut.down].map(|l| if l > 0.0 { l * (1.0 - (cut.soft * share).clamp(0.003, 0.15)) } else { f32::MAX });
    // Encoders leave ripples on the plateau and round its edges. These two were best over MP3, AAC and Opus at 64 to
    // 128 kbit/s (test `many_codecs`), a sample too many is drawn better than one that is wrong is kept.
    let (limits, lowest) = (near(12.0), near(20.0));
    let limit = |v: f32| limits[(v < 0.0) as usize];
    let mut cut_off: Vec<bool> = x.iter().map(|v| v.abs() >= limit(*v)).collect();
    // a top goes on to both sides for as long as it does not leave the plateau
    let along = |v: f32, on: bool| on && v.abs() >= lowest[(v < 0.0) as usize];
    for i in 1..x.len() {
        cut_off[i] |= along(x[i], cut_off[i - 1]);
    }
    for i in (0..x.len() - 1).rev() {
        cut_off[i] |= along(x[i], cut_off[i + 1]);
    }
    let mut places: Vec<usize> = (N..x.len() - N).filter(|i| cut_off[*i]).collect();
    // something louder was not cut here
    places.retain(|i| x[*i].abs() < limit(x[*i]) * OVER * 1.1);
    if places.is_empty() {
        return None;
    }
    let mut y: Vec<f64> = x.iter().map(|v| *v as f64).collect();
    for _ in 0..ROUNDS {
        let a: [f64; N] = foretell(&y)?;
        let mut open = places.clone();
        // the wave was at least as high as it is now, so what comes out lower stays there
        for _ in 0..3 {
            fill(&mut y, &a, &open);
            let before = open.len();
            let low = |i: usize| y[i] * (x[i] as f64).signum() < limit(x[i]) as f64;
            let (stay, rest): (Vec<usize>, Vec<usize>) = places.iter().partition(|i| low(**i));
            stay.into_iter().for_each(|i| y[i] = x[i] as f64);
            open = rest;
            if open.len() == before || open.is_empty() {
                break;
            }
        }
        // nobody turns a microphone up by more than that
        places.iter().for_each(|i| y[*i] = y[*i].clamp(-8.0 * limits[1].min(1e6) as f64, 8.0 * limits[0].min(1e6) as f64));
    }
    Some(places.into_iter().map(|i| (i, y[i] as f32)).collect())
}
