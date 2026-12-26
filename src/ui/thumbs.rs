use crate::media::{Frame, Thumbs, thumb};
use crate::model::*;
use crate::ui::{Editor, Msg};
use eframe::egui::{self, Color32, Rect, TextureHandle, TextureId, pos2};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// All small pictures of one file in one texture.
pub struct Strip {
    pub tex: TextureHandle,
    /// width / height of one picture
    pub aspect: f32,
    size: (u32, u32),
    every: f64,
    count: usize,
    pub exact: bool,
    same: Vec<usize>,
    /// seconds after which the file begins again
    pub round: Option<f64>,
    /// the average of each picture
    colors: Vec<Color32>,
}

const COLUMNS: usize = 10;

impl Strip {
    pub fn new(ctx: &egui::Context, t: &Thumbs) -> Strip {
        let (w, h) = (t.w as usize, t.h as usize);
        // a single picture must not have empty ones next to it, they would show at its edge
        let columns = t.frames.len().clamp(1, COLUMNS);
        let rows = t.frames.len().div_ceil(COLUMNS);
        let mut px = vec![0u8; w * columns * h * rows * 4];
        for (i, f) in t.frames.iter().enumerate() {
            let (cx, cy) = (i % COLUMNS * w, i / COLUMNS * h);
            for y in 0..h {
                let to = ((cy + y) * w * columns + cx) * 4;
                px[to..to + w * 4].copy_from_slice(&f[y * w * 4..][..w * 4]);
            }
        }
        let mut same: Vec<usize> = vec![];
        for i in 0..t.frames.len() {
            same.push(if i > 0 && t.frames[i] == t.frames[i - 1] { same[i - 1] } else { i });
        }
        let colors = t.frames.iter().map(|f| average(f)).collect();
        let image = egui::ColorImage::from_rgba_unmultiplied([w * columns, h * rows], &px);
        let tex = ctx.load_texture("thumbs", image, Default::default());
        Strip {
            tex,
            aspect: w as f32 / h as f32,
            size: (t.w, t.h),
            every: t.every,
            count: t.frames.len(),
            exact: false,
            same,
            round: None,
            colors,
        }
    }

    fn at(&self, secs: f64) -> usize {
        let secs = self.round.map_or(secs, |r| secs.rem_euclid(r));
        ((secs / self.every) as usize).min(self.count - 1)
    }

    pub fn color(&self, secs: f64) -> Color32 {
        self.colors[self.at(secs)]
    }

    /// part of the texture that shows the file at `secs`
    pub fn uv(&self, secs: f64) -> Rect {
        self.cell(self.at(secs))
    }
    /// The picture for `secs` in a clip that shows `from..=to` of the file, and how early in the file it can be from.
    fn pick(&self, secs: f64, from: f64, to: f64) -> (Rect, f64) {
        let i = self.at(secs);
        let time = |i: usize| i as f64 * self.every;
        let next = self.round.is_none() && time(i) < from && time(i + 1) <= to && i + 1 < self.count;
        let i = i + next as usize;
        // equal pictures stand for one key frame, which came after the picture before them
        (self.cell(i), if self.exact { time(i) } else { time(self.same[i].saturating_sub(1)) })
    }

    fn cell(&self, i: usize) -> Rect {
        let rows = self.count.div_ceil(COLUMNS) as f32;
        let (x, y) = ((i % COLUMNS) as f32, (i / COLUMNS) as f32);
        let c = self.count.min(COLUMNS) as f32;
        Rect::from_min_max(pos2(x / c, y / rows), pos2((x + 1.0) / c, (y + 1.0) / rows))
    }
}

const KEPT: usize = 600;
const AT_ONCE: usize = 2;
const REST: Duration = Duration::from_millis(200);

/// Pictures of exact moments for the tiles in view. A strip is there quickly, but shows key frames from long before.
#[derive(Default)]
pub struct Exact {
    have: HashMap<Id, (PathBuf, BTreeMap<i64, Small>)>,
    wishes: Vec<Wish>,
    before: Vec<(Id, i64)>,
    since: Option<Instant>,
    making: Vec<(Id, i64)>,
    held: Arc<()>,
    now: u64,
}

struct Small {
    tex: Option<TextureHandle>,
    seen: u64,
}

struct Wish {
    of: (Id, i64),
    size: (u32, u32),
    first: Option<i32>,
}

impl Exact {
    pub fn forget(&mut self, id: Id) {
        self.have.remove(&id);
        self.making.retain(|m| m.0 != id);
    }
    pub fn forget_all(&mut self) {
        *self = Exact { held: self.held.clone(), now: self.now, ..Default::default() };
    }
    fn count(&self) -> usize {
        self.have.values().map(|h| h.1.len()).sum()
    }
    /// Drop what was not seen for the longest time. False when all that is there is in view.
    fn make_room(&mut self) -> bool {
        while self.count() >= KEPT {
            let all = self.have.iter().flat_map(|(id, h)| h.1.iter().map(move |(at, s)| (s.seen, *id, *at)));
            match all.min() {
                Some((seen, id, at)) if seen + 1 < self.now => self.have.get_mut(&id).unwrap().1.remove(&at),
                _ => return false,
            };
        }
        true
    }
}

/// The roundest number from `a` to `b`, so that zooming and scrolling ask for the same moments again and again.
fn roundest(a: f64, b: f64) -> f64 {
    let steps = (-10..=16).rev().map(|n| 2f64.powi(n));
    steps.map(|s| (b / s).floor() * s).find(|t| *t >= a).unwrap_or(a)
}

/// The small pictures of one clip.
pub struct Tiles<'a> {
    ed: &'a Editor,
    c: &'a Clip,
    pub strip: &'a Strip,
    m: Option<&'a Media>,
    from: f64,
    to: f64,
}

impl Editor {
    pub fn tiles<'a>(&'a self, c: &'a Clip) -> Option<Tiles<'a>> {
        let strip = self.strip(c)?;
        let [a, b] = [0, (c.len - 1).max(0)].map(|k| c.source_at(k as f64, self.p.fps));
        let m = self.p.media_of(c).filter(|m| !m.still);
        Some(Tiles { ed: self, c, strip, m, from: a.min(b), to: a.max(b) })
    }

    /// Texture and place in it of a file at `secs`, or at most `span` seconds later. `wide` as in `Tiles::at`.
    pub fn picture_of(&self, m: &Media, secs: f64, span: f64, wide: f32) -> Option<(TextureId, Rect)> {
        let fps = self.p.fps.f64();
        let c = Clip::new(0, Kind::Media(m.id), 0, ((m.dur * fps) as i64).max(1));
        Some(self.tiles(&c)?.at(secs * fps, (secs + span * 4.0) * fps, wide))
    }

    fn may_make_thumbs(&self) -> bool {
        self.rate == 0.0 && self.viewer.rate == 0.0 && !self.export.running() && !self.recording()
    }

    /// Called once per frame: starts making what the tiles of the last frame asked for.
    pub(super) fn thumbs_tick(&mut self) {
        let free = self.may_make_thumbs() && !self.ctx.input(|i| i.pointer.any_down());
        let e = self.exact.get_mut();
        e.now += 1;
        let mut wishes = std::mem::take(&mut e.wishes);
        let there = |e: &Exact, (id, at): &(Id, i64)| e.have.get(id).is_some_and(|h| h.1.contains_key(at));
        wishes.retain(|w| !there(e, &w.of));
        if wishes.iter().any(|w| !e.before.contains(&w.of)) {
            e.since = Some(Instant::now());
        }
        e.before = wishes.iter().map(|w| w.of).collect();
        if !free || e.since.is_none_or(|t| t.elapsed() < REST) {
            return;
        }
        wishes.sort_by_key(|w| std::cmp::Reverse(w.first));
        for w in wishes {
            let e = self.exact.get_mut();
            if Arc::strong_count(&e.held) > AT_ONCE || !e.make_room() {
                return;
            }
            let (id, at) = w.of;
            if e.making.contains(&w.of) {
                continue;
            }
            let Some(m) = self.p.media(id) else { continue };
            e.making.push(w.of);
            let (held, m, secs) = (e.held.clone(), m.clone(), at as f64 / 1e6);
            let (proxies, line) = (self.proxies.clone(), m.is_line().then(|| self.line_picture(id, secs, w.size)));
            self.spawn_here(move || {
                let _held = held;
                let f = match line {
                    Some(draw) => draw(),
                    None => proxies.thumb(&m.path, secs, w.size).or_else(|| thumb(&m, secs, w.size)),
                };
                Msg::Do(Box::new(move |ed| ed.thumb_made((id, at), m.path, f)))
            });
        }
    }

    fn thumb_made(&mut self, of: (Id, i64), path: PathBuf, f: Option<Frame>) {
        let e = self.exact.get_mut();
        let Some(i) = e.making.iter().position(|m| *m == of) else { return };
        e.making.swap_remove(i);
        let tex = f.map(|f| {
            let image = egui::ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.data);
            self.ctx.load_texture("thumb", image, Default::default())
        });
        let have = e.have.entry(of.0).or_default();
        if have.0 != path {
            *have = (path, Default::default());
        }
        have.1.insert(of.1, Small { tex, seen: e.now });
    }
}

impl Tiles<'_> {
    /// Texture and place in it for a tile over the frames `from..to` of the clip, `wide` points of it in view.
    /// Asks for the exact picture and gives the closest one until that is made.
    pub fn at(&self, from: f64, to: f64, wide: f32) -> (TextureId, Rect) {
        let source = |k: f64| self.c.source_at(k.floor().clamp(0.0, (self.c.len - 1).max(0) as f64), self.ed.p.fps);
        let (a, b) = (source(from), source(from + (to - from) / 4.0));
        let (low, high) = (a.min(b), a.max(b));
        let secs = if from <= 0.0 { a } else { roundest(low, high) };
        let (uv, early) = self.strip.pick(secs, self.from, self.to);
        let quick = (self.strip.tex.id(), uv);
        let Some(m) = self.m else { return quick };
        if self.strip.exact && (high / self.strip.every).floor() * self.strip.every >= low {
            return (self.strip.tex.id(), self.strip.uv(high));
        }

        let e = &mut *self.ed.exact.borrow_mut();
        let key = |secs: f64| (secs * 1e6).round() as i64;
        let at = key(self.strip.round.map_or(secs, |r| secs.rem_euclid(r)).max(0.0));
        let have = e.have.get_mut(&m.id).filter(|h| h.0 == m.path).map(|h| &mut h.1);
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let mut near = None;
        if let Some(have) = have {
            if let Some(s) = have.get_mut(&at) {
                s.seen = e.now;
                return s.tex.as_ref().map_or(quick, |t| (t.id(), whole));
            }
            if self.strip.round.is_none() {
                let far = |t: &i64| (t - at).abs();
                let most = if early < self.from { i64::MAX } else { key(secs - early) };
                let some = have.range_mut(key(self.from)..=key(self.to)).filter(|(t, s)| s.tex.is_some() && far(t) <= most);
                near = some.min_by_key(|(t, _)| far(t)).map(|(_, s)| {
                    s.seen = e.now;
                    (s.tex.as_ref().unwrap().id(), whole)
                });
            }
        }
        e.wishes.push(Wish { of: (m.id, at), size: self.strip.size, first: (from <= 0.0).then_some(wide as i32) });
        if self.ed.may_make_thumbs() {
            self.ed.ctx.request_repaint_after(REST);
        }
        near.unwrap_or(quick)
    }
}

/// The average colour, strong ones count more: the mean of a whole picture is nearly always a muddy grey.
fn average(rgba: &[u8]) -> Color32 {
    let mut sum = [0u32; 4];
    for p in rgba.chunks(4).step_by(3) {
        let c = [p[0], p[1], p[2]];
        let strong = 16 + (c.iter().max().unwrap() - c.iter().min().unwrap()) as u32;
        (0..3).for_each(|i| sum[i] += c[i] as u32 * strong);
        sum[3] += strong;
    }
    let n = sum[3].max(1);
    Color32::from_rgb((sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8)
}

#[test]
fn average_keeps_the_colour_that_stands_out() {
    let (grey, red) = ([90, 90, 90, 255], [200, 20, 20, 255]);
    let c = average(&[grey, grey, grey, red, grey, grey].concat());
    assert!(c.r() > 100 && c.g() < 70, "{c:?}");
    assert_eq!(average(&grey), Color32::from_rgb(90, 90, 90));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, dir, make};
    use crate::media::{probe, thumbs};
    use crate::render::{Gpu, Renderer};
    use crate::ui::settings::UseProxies;

    fn cut(file: &std::path::Path, from: f64, secs: f64) -> Editor {
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        ed.settings.proxies = UseProxies::Never;
        let mut p = Project::default();
        p.media.push(Media { id: 1, ..probe(file).unwrap() });
        p.tracks[0].clips.push(Clip { src_in: from, ..Clip::new(2, Kind::Media(1), 0, (secs * p.fps.f64()) as i64) });
        p.next_id = 3;
        ed.replace_project(p, None);
        let m = &ed.p.media[0];
        let strip = Strip::new(&ed.ctx, &thumbs(m).unwrap());
        ed.strips.insert(m.path.clone(), Some(strip));
        ed
    }
    type Shown = HashMap<TextureId, egui::ColorImage>;
    fn row(ed: &Editor, shown: &mut Shown, frames: f64) -> Vec<Color32> {
        let c = &ed.p.tracks[0].clips[0];
        let tiles = ed.tiles(c).unwrap();
        let all = (0..(c.len as f64 / frames).ceil() as i32).map(|i| tiles.at(i as f64 * frames, (i + 1) as f64 * frames, 90.0));
        let all: Vec<_> = all.collect();
        for (id, new) in std::mem::take(&mut ed.ctx.tex_manager().write().take_delta().set) {
            let egui::ImageData::Color(image) = &new.last().unwrap().image;
            shown.insert(id, (**image).clone());
        }
        let middle = |(id, uv): &(TextureId, Rect)| {
            let image = &shown[id];
            let [w, h] = image.resolution().map(|n| n as f32);
            image[((uv.center().x * w) as usize, (uv.center().y * h) as usize)]
        };
        all.iter().map(middle).collect()
    }
    fn rest(ed: &mut Editor, shown: &mut Shown, frames: f64) -> Vec<Color32> {
        let start = Instant::now();
        loop {
            assert!(start.elapsed().as_secs() < 60);
            ed.tick();
            let row = row(ed, shown, frames);
            if ed.exact.borrow().wishes.is_empty() {
                return row;
            }
            assert!(Arc::strong_count(&ed.exact.borrow().held) <= 1 + AT_ONCE);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn red_and_blue(file: &std::path::Path, fps: u32, red: u32, blue: u32, keys: u32) {
        let g = (keys * fps).to_string();
        let v = |a: u32, b: u32| format!("'if(lt(T,{red}),{a},{b})'");
        let picture = format!(
            "color=black:s=64x36:r={fps}:d={},format=yuv420p,geq=lum={}:cb={}:cr={}",
            red + blue,
            v(81, 41),
            v(90, 240),
            v(240, 110)
        );
        make(&["-f", "lavfi", "-i", &picture, "-c:v", "libx264", "-g", &g, "-keyint_min", &g, "-sc_threshold", "0"], file);
    }
    fn blue(c: &Color32) -> bool {
        c.b() > 200 && c.r() < 50
    }

    #[test]
    fn a_beginning_that_was_cut_off_is_not_in_the_tiles() {
        let d = dir("cut-off");
        let f = d.join("a.mp4");
        red_and_blue(&f, 10, 12, 28, 10);
        let mut ed = cut(&f, 14.0, 26.0);
        let mut shown = Shown::new();
        assert!(!blue(&row(&ed, &mut shown, 90.0)[0]), "the strip was right, this tests nothing");
        for frames in [780.0, 90.0, 7.0] {
            let all = rest(&mut ed, &mut shown, frames);
            assert!(all.iter().all(blue), "{frames}: {all:?}");
        }
        for frames in [300.0, 41.0, 3.0] {
            ed.tick();
            assert!(row(&ed, &mut shown, frames).iter().all(blue), "{frames}");
        }
        let changes: [fn(&mut Clip); 3] = [|c| c.reverse = true, |c| (c.speed, c.len) = (2.0, 390), |c| c.freeze = true];
        for change in changes {
            change(&mut ed.edit().tracks[0].clips[0]);
            let all = rest(&mut ed, &mut shown, 90.0);
            assert!(all.iter().all(blue), "{all:?}");
        }
        let c = &mut ed.edit().tracks[0].clips[0];
        (c.freeze, c.reverse, c.speed, c.src_in, c.len) = (false, false, 1.0, 10.0, 600);
        let all = rest(&mut ed, &mut shown, 30.0);
        assert_eq!(all.iter().map(blue).collect::<Vec<_>>(), (0..20).map(|i| i >= 2).collect::<Vec<_>>());
        drop(ed);
        clear(&d);
    }

    #[test]
    fn a_piece_of_a_long_file_shows_itself() {
        let d = dir("long-piece");
        let f = d.join("a.mp4");
        red_and_blue(&f, 1, 1010, 990, 5);
        let mut ed = cut(&f, 1010.0, 3.0);
        let mut shown = Shown::new();
        assert!(!blue(&row(&ed, &mut shown, 30.0)[0]));
        assert!(rest(&mut ed, &mut shown, 30.0).iter().all(blue));
        ed.edit().tracks[0].clips[0].src_in = 1010.5;
        assert!(row(&ed, &mut shown, 30.0).iter().all(blue));
        drop(ed);
        clear(&d);
    }

    #[test]
    fn a_proxy_has_the_tiles_already() {
        let d = dir("tile-proxy");
        let f = d.join("a.mp4");
        red_and_blue(&f, 10, 12, 8, 10);
        let ed = cut(&f, 14.0, 6.0);
        let m = ed.p.media[0].clone();
        ed.proxies.keep(&ed.p.media, 1 << 30);
        let start = Instant::now();
        let picture = |at| loop {
            assert!(start.elapsed().as_secs() < 60);
            if let Some(f) = ed.proxies.thumb(&m.path, at, (96, 54)) {
                break f;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        for at in [14.0, 11.9] {
            let (a, b) = (picture(at), thumb(&m, at, (96, 54)).unwrap());
            assert_eq!((a.w, a.h, a.data.len()), (b.w, b.h, b.data.len()));
            let far = a.data.iter().zip(&b.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(far < 8, "{far}");
        }
        drop(ed);
        let _ = std::fs::remove_file(crate::media::tests::proxy_file(&m));
        clear(&d);
    }

    #[test]
    fn few_are_made_at_a_time() {
        let d = dir("tiles-limit");
        let f = d.join("a.mp4");
        red_and_blue(&f, 10, 12, 28, 10);
        let mut ed = cut(&f, 0.0, 40.0);
        let mut shown = Shown::new();
        let start = Instant::now();
        let mut i = 0;
        while start.elapsed() < REST * 3 {
            i += 1;
            ed.tick();
            row(&ed, &mut shown, 20.0 + i as f64 % 70.0);
            assert_eq!(Arc::strong_count(&ed.exact.borrow().held), 1);
        }
        rest(&mut ed, &mut shown, 50.0);
        ed.rate = 1.0;
        let had = ed.exact.borrow().count();
        let start = Instant::now();
        while start.elapsed() < REST * 2 {
            ed.tick();
            row(&ed, &mut shown, 33.0);
        }
        assert_eq!((ed.exact.borrow().count(), Arc::strong_count(&ed.exact.borrow().held)), (had, 1));
        ed.rate = 0.0;
        rest(&mut ed, &mut shown, 33.0);
        let small = |seen| Small { tex: None, seen };
        let e = ed.exact.get_mut();
        let now = e.now;
        let have = &mut e.have.get_mut(&1).unwrap().1;
        have.clear();
        have.extend((0..KEPT as i64 + 50).map(|i| (i, small(if i < 100 { now } else { now - 5 - i as u64 % 3 }))));
        assert!(e.make_room() && e.count() == KEPT - 1);
        assert!((0..100).all(|i| e.have[&1].1.contains_key(&i)));
        drop(ed);
        clear(&d);
    }

    #[test]
    fn round_numbers() {
        for (a, b, want) in [(13.2, 17.0, 16.0), (0.0, 3.0, 0.0), (14.0, 14.0, 14.0), (14.3, 14.4, 14.375), (1010.4, 1010.41, 1010.40625)] {
            assert_eq!(roundest(a, b), want);
        }
        let odd = 14.300001;
        assert_eq!(roundest(odd, odd), odd);
    }
}
