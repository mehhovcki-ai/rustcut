//! Shapes and drawings to pixels, on the processor: they are redrawn only when they change, and look the same everywhere.
use crate::media::Frame;
use crate::model::*;
use std::sync::Arc;
use zeno::{Cap, Command, Join, Mask, PathBuilder, Stroke};

/// More pixels than this are only seen on a shape far larger than the canvas.
const MOST: f32 = 16e6;

/// The lines of a drawing that are finished and the picture of them. While it draws itself the next frame starts from here,
/// or thousands of lines would be painted anew each time.
pub struct Finished {
    lines: Vec<Arc<Ink>>,
    middle: [f32; 2],
    unit: f32,
    pub frame: Arc<Frame>,
}

/// The picture of a shape, already multiplied with its alpha, when a canvas height has `unit` pixels. Its middle is that of
/// the shape. Also how many pixels a canvas height really got. `kept` is what the last call left there for the next one.
pub fn draw(now: &ShapeNow, unit: f32, kept: &mut Option<Finished>) -> (Arc<Frame>, f32) {
    let [w, h] = now.size().map(|x| x * unit);
    let k = (MOST / (w * h)).sqrt().min(8000.0 / w.max(h)).min(1.0);
    let unit = unit * k;
    // an even number, so the middle of the canvas is between two pixels of it, and a border the edge can fade out in
    let [w, h] = now.size().map(|x| (x * unit / 2.0).ceil() as usize * 2 + 4);
    let framed = |data| Arc::new(Frame { w: w as u32, h: h as u32, rgba: true, data });
    let (all, middle) = match &now.what {
        Lines::Form(f) => {
            let mut sheet = Sheet { w, h, data: vec![0; w * h * 4] };
            form(&mut sheet, f, unit, now.from, now.to);
            return (framed(sheet.data), unit);
        }
        Lines::Ink(all, middle) => (all, *middle),
    };
    let seen = now.inked();
    // all but the one that is being drawn are the very lines of the drawing
    let done = seen.iter().zip(all).take_while(|(a, b)| Arc::ptr_eq(a, b)).count();
    let old = kept.take().filter(|k| {
        let same = (k.unit, k.middle, k.frame.w, k.frame.h) == (unit, middle, w as u32, h as u32) && k.lines.len() <= done;
        same && k.lines.iter().zip(&seen).all(|(a, b)| Arc::ptr_eq(a, b))
    });
    let have = old.as_ref().map_or(0, |k| k.lines.len());
    let frame = match old {
        Some(k) if have == done => k.frame,
        old => {
            let data = old.map_or_else(|| vec![0; w * h * 4], |k| Arc::try_unwrap(k.frame).map_or_else(|f| f.data.clone(), |f| f.data));
            let mut sheet = Sheet { w, h, data };
            seen[have..done].iter().for_each(|s| stroke(&mut sheet, s, unit, middle));
            framed(sheet.data)
        }
    };
    *kept = Some(Finished { lines: seen[..done].to_vec(), middle, unit, frame: frame.clone() });
    if done == seen.len() {
        return (frame, unit);
    }
    let mut sheet = Sheet { w, h, data: frame.data.clone() };
    seen[done..].iter().for_each(|s| stroke(&mut sheet, s, unit, middle));
    (framed(sheet.data), unit)
}

/// A small picture of a shape in the middle of nothing, for cards and the timeline, multiplied with its alpha too. On a
/// card there is room around it and thin things stay thin.
pub fn shape_picture(c: &Clip, t: f64, (w, h): (u32, u32), card: bool) -> Frame {
    let mut data = vec![0; (w * h * 4) as usize];
    if let Some(now) = c.shape_at(t, w as f32 / h as f32) {
        let [x, y] = now.size();
        let full = (w as f32 / x).min(h as f32 / y);
        let unit = if card { (full * 0.82).min(1.7 * h as f32) } else { full };
        let (f, _) = draw(&now, unit, &mut None);
        let (left, top) = ((w as i32 - f.w as i32) / 2, (h as i32 - f.h as i32) / 2);
        for y in 0..f.h as i32 {
            for x in 0..f.w as i32 {
                let (to_x, to_y) = (x + left, y + top);
                if (0..w as i32).contains(&to_x) && (0..h as i32).contains(&to_y) {
                    let (to, from) = (((to_y * w as i32 + to_x) * 4) as usize, ((y * f.w as i32 + x) * 4) as usize);
                    data[to..to + 4].copy_from_slice(&f.data[from..from + 4]);
                }
            }
        }
    }
    Frame { w, h, rgba: true, data }
}

struct Sheet {
    w: usize,
    h: usize,
    data: Vec<u8>,
}

impl Sheet {
    /// Lay a colour on it as far as `cover` says, which is a part of it that begins at `x`, `y` and is `w` wide.
    fn lay(&mut self, cover: &[u8], (x, y, w): (usize, usize, usize), erase: bool, colour: impl Fn(f32, f32) -> [f32; 4]) {
        for (j, line) in cover.chunks_exact(w).enumerate() {
            let at = ((y + j) * self.w + x) * 4;
            for (i, (&c, p)) in line.iter().zip(self.data[at..].chunks_exact_mut(4)).enumerate().filter(|p| *p.1.0 > 0) {
                let [r, g, b, a] = colour((x + i) as f32 + 0.5, (y + j) as f32 + 0.5);
                let a = a * c as f32 / 255.0;
                let top = if erase { [0.0; 4] } else { [r * a, g * a, b * a, a] };
                for (p, top) in p.iter_mut().zip(top) {
                    *p = (top * 255.0 + *p as f32 * (1.0 - a) + 0.5) as u8;
                }
            }
        }
    }
}

fn path(points: &[[f32; 2]], closed: bool, by: [f32; 2], out: &mut Vec<Command>) {
    let mut all = points.iter().map(|p| [p[0] + by[0], p[1] + by[1]]);
    let Some(first) = all.next() else { return };
    out.move_to(first);
    // a closed line has its first point at the end too
    all.take(points.len() - 1 - closed as usize).for_each(|p| _ = out.line_to(p));
    if closed {
        out.close();
    }
}

fn form(sheet: &mut Sheet, f: &FormNow, unit: f32, from: f32, to: f32) {
    let (w, h) = (sheet.w, sheet.h);
    let middle = [w as f32 / 2.0, h as f32 / 2.0];
    let mut cover = vec![0u8; w * h];
    let all = (0, 0, w);
    if f.fill > 0 {
        let mut line = vec![];
        path(&f.line(unit), false, middle, &mut line);
        // a path that crosses itself has a hole, as in a mask
        Mask::new(&line).style(zeno::Fill::EvenOdd).size(w as u32, h as u32).render_into(&mut cover, None);
        // the surface comes while its edge is drawn
        let there = (to - from).clamp(0.0, 1.0);
        let [one, two] = f.colours.map(|[r, g, b, a]| [r, g, b, a * there]);
        let (sin, cos) = f.angle.to_radians().sin_cos();
        let [x, y] = f.size.map(|s| (s * unit).max(1.0));
        let long = (x * cos).abs() + (y * sin).abs();
        let mix = |k: f32| std::array::from_fn(|i| one[i] + (two[i] - one[i]) * k.clamp(0.0, 1.0));
        match f.fill {
            1 => sheet.lay(&cover, all, false, |_, _| one),
            2 => sheet.lay(&cover, all, false, |a, b| mix(((a - middle[0]) * cos + (b - middle[1]) * sin) / long + 0.5)),
            _ => sheet.lay(&cover, all, false, |a, b| mix(((a - middle[0]) / x * 2.0).hypot((b - middle[1]) / y * 2.0))),
        }
    }
    let (runs, tips) = f.seen(unit, from, to);
    if runs.is_empty() && tips.is_empty() {
        return;
    }
    cover.fill(0);
    let width = f.width * unit;
    let (join, cap) = if f.round { (Join::Round, Cap::Round) } else { (Join::Bevel, Cap::Butt) };
    let dash = f.dash.map(|d| d * unit);
    // a carpet of dashes smaller than a pixel is a line
    let dashed = dash[0] > 0.0 && dash[1] > 0.0 && dash[0] + dash[1] > 0.5;
    let mut one = vec![0u8; w * h];
    let mut fresh = true;
    // where two of them meet the colour must not count twice
    let mut add = |line: &[Command], style: zeno::Style| {
        let onto = if fresh { &mut cover } else { &mut one };
        Mask::new(line).style(style).size(w as u32, h as u32).render_into(onto, None);
        if !std::mem::take(&mut fresh) {
            cover.iter_mut().zip(&mut one).for_each(|(a, b)| *a = (*a).max(std::mem::take(b)));
        }
    };
    let mut line = vec![];
    for run in &runs {
        line.clear();
        path(&run.points, run.closed, middle, &mut line);
        let mut pen = Stroke::new(width);
        pen.join(join).cap(cap);
        if dashed {
            pen.dash(&dash, run.at);
        }
        add(&line, pen.into());
        if !dashed {
            line.clear();
            f.corners(&run.points, run.closed, unit).iter().for_each(|c| path(c, false, middle, &mut line));
            if !line.is_empty() {
                add(&line, zeno::Fill::NonZero.into());
            }
        }
    }
    for tip in &tips {
        line.clear();
        if f.filled {
            let around = [tip[0], tip[1], tip[2], tip[0]];
            path(&around, true, middle, &mut line);
            add(&line, zeno::Fill::NonZero.into());
            if f.round {
                add(&line, Stroke::new(width * 0.5).join(Join::Round).into());
            }
        } else {
            path(tip, false, middle, &mut line);
            add(&line, Stroke::new(width).join(join).cap(cap).into());
            line.clear();
            f.corners(tip, false, unit).iter().for_each(|c| path(c, false, middle, &mut line));
            add(&line, zeno::Fill::NonZero.into());
        }
    }
    sheet.lay(&cover, all, false, |_, _| f.ink);
}

fn stroke(sheet: &mut Sheet, s: &Ink, unit: f32, middle: [f32; 2]) {
    let size = [sheet.w, sheet.h];
    let points: Vec<[f32; 3]> = {
        let at = |v: f32, i: usize| (v - middle[i]) * unit + size[i] as f32 / 2.0;
        s.points.iter().map(|p| [at(p[0], 0), at(p[1], 1), s.width * unit * p[2] / 2.0]).collect()
    };
    let most = points.iter().fold(0f32, |m, p| m.max(p[2]));
    // the part of the sheet it touches
    let ends = |i: usize| {
        let of = |f: fn(f32, f32) -> f32, from: f32| points.iter().map(|p| p[i]).fold(from, f);
        let low = (of(f32::min, f32::MAX) - most - 2.0).clamp(0.0, size[i] as f32) as usize;
        (low, ((of(f32::max, f32::MIN) + most + 2.0).clamp(0.0, size[i] as f32) as usize).saturating_sub(low))
    };
    let ((x, w), (y, h)) = (ends(0), ends(1));
    if w == 0 || h == 0 {
        return;
    }
    let by = [-(x as f32), -(y as f32)];
    let mut cover = vec![0u8; w * h];
    let mut line = vec![];
    let even = points.iter().all(|p| (p[2] - most).abs() < 0.05);
    let mut pen = Stroke::new(2.0 * most);
    pen.join(Join::Round).cap(if s.flat { Cap::Butt } else { Cap::Round });
    let style: zeno::Style = if even && points.len() > 1 {
        path(&points.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>(), false, by, &mut line);
        (&pen).into()
    } else {
        for (i, &[px, py, r]) in points.iter().enumerate() {
            let n = (r.sqrt() * 8.0).ceil().clamp(8.0, 200.0);
            let around = |k: f32| (-k / n * std::f32::consts::TAU).sin_cos();
            let circle: Vec<_> = (0..n as usize).map(|k| around(k as f32)).map(|(b, a)| [px + a * r, py + b * r]).collect();
            path(&circle, false, by, &mut line);
            if let Some(&[qx, qy, q]) = points.get(i + 1) {
                let long = (qx - px).hypot(qy - py).max(1e-6);
                let (a, b) = (-(qy - py) / long, (qx - px) / long);
                path(
                    &[[px + a * r, py + b * r], [qx + a * q, qy + b * q], [qx - a * q, qy - b * q], [px - a * r, py - b * r]],
                    false,
                    by,
                    &mut line,
                );
            }
        }
        zeno::Fill::NonZero.into()
    };
    Mask::new(&line).style(style).size(w as u32, h as u32).render_into(&mut cover, None);
    let colour = s.colour.map(|v| v as f32 / 255.0);
    let colour = if s.erase { [0.0, 0.0, 0.0, 1.0] } else { colour };
    sheet.lay(&cover, (x, y, w), s.erase, |_, _| colour);
}
