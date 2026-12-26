//! Songs whose hits are known, and how many of them are found from one or two examples.
use super::*;

struct Dice(u32);
impl Dice {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }
    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

const NAMES: [&str; 3] = ["kick", "snare", "hat"];

/// Kick, snare and hat over a bass, a voice and some noise, each hit up to 8 dB quieter than the loudest, up to 6 ms off the
/// beat and never twice the same noise. Also the moments of the hits.
fn band(secs: f32, seed: u32) -> (Vec<f32>, [Vec<f64>; 3]) {
    let mut d = Dice(seed);
    let rate = SR as f32;
    let mut x = vec![0f32; (secs * rate) as usize];
    let mut hits = [vec![], vec![], vec![]];
    let mut put = |t: f32, len: f32, wave: &mut dyn FnMut(f32) -> f32| {
        let from = (t * rate) as usize;
        x.iter_mut().skip(from).take((len * rate) as usize).enumerate().for_each(|(i, v)| *v += wave(i as f32 / rate));
    };
    // two kinds of bars, with hits that fall together and some that do not
    const BARS: [[&[u8; 16]; 3]; 2] =
        [[b"x..x..x.x.....x.", b"....x.......x..x", b"x.x.x.x.x.x.x.x."], [b"x.......x.x.....", b"....x.......x...", b"xxxxx.xxxxx.xxxx"]];
    let step = 60.0 / 112.0 / 4.0;
    for i in 0..((secs - 0.6) / step) as usize {
        for kind in 0..3 {
            if BARS[i / 64 % 2][kind][i % 16] != b'x' {
                continue;
            }
            let t = 0.2 + i as f32 * step + d.between(-0.006, 0.006);
            let loud = 0.5 * 10f32.powf(-d.between(0.0, 8.0) / 20.0);
            hits[kind].push(t as f64);
            let mut old = [0f32; 3];
            let mut rough = |by: usize| {
                let mut v = d.next() + d.next() + d.next() - 1.5;
                for o in &mut old[..by] {
                    (v, *o) = (v - *o, v);
                }
                v * 2.0
            };
            match kind {
                0 => put(t, 0.3, &mut |s| {
                    let tone = (TAU * (50.0 * s + 3.3 * (1.0 - (-s / 0.03).exp()))).sin() * (-s / 0.09).exp();
                    loud * (tone + 0.15 * rough(0) * (-s / 0.003).exp())
                }),
                1 => {
                    put(t, 0.25, &mut |s| loud * (0.5 * (TAU * 185.0 * s).sin() * (-s / 0.05).exp() + 0.36 * rough(1) * (-s / 0.06).exp()))
                }
                _ => put(t, 0.09, &mut |s| loud * 0.12 * rough(3) * (-s / 0.018).exp()),
            }
        }
    }
    let mut t = 0.2;
    while t < secs - 0.6 {
        if d.next() < 0.8 {
            let hz = [41.2, 55.0, 61.7, 73.4, 82.4][(d.next() * 5.0) as usize];
            let long = step * 1.9;
            put(t + d.between(-0.006, 0.006), long, &mut |s| {
                let tone: f32 = (1..7).map(|h| (TAU * hz * h as f32 * s).sin() / (h as f32).powf(1.5)).sum();
                0.22 * tone * (s / 0.01).min((long - s) / 0.02).min(1.0) * (-s / 0.4).exp()
            });
        }
        t += step * 2.0;
    }
    // syllables, each with its own pitch and vowel
    let mut t = 0.5;
    while t < secs - 1.0 {
        let (long, hz, vowel) = (d.between(0.12, 0.5), d.between(120.0, 320.0), d.between(400.0, 2500.0));
        put(t, long, &mut |s| {
            let turn = hz * (s + 0.02 / 31.4 * (1.0 - (31.4 * s).cos()));
            let tone = |h: i32| (TAU * h as f32 * turn).sin() * (-((h as f32 * hz - vowel) / 500.0).powi(2)).exp();
            0.15 * (1..20).map(tone).sum::<f32>() * (s / 0.03).min((long - s) / 0.05).clamp(0.0, 1.0)
        });
        t += long + d.between(0.0, 0.4);
    }
    x.iter_mut().for_each(|v| *v += 0.005 * d.between(-1.0, 1.0));
    let top = x.iter().fold(0.95f32, |a, v| a.max(v.abs()));
    x.iter_mut().for_each(|v| *v *= 0.95 / top);
    (x, hits)
}

/// how many of `real` are among `found`, how many are wrong, and how far off the right ones are
fn count(found: &[f64], real: &[f64], by: f64) -> (usize, usize, Vec<f64>) {
    let mut left: Vec<f64> = found.to_vec();
    let mut off = vec![];
    for r in real {
        let near = (0..left.len()).min_by(|a, b| (left[*a] - r).abs().total_cmp(&(left[*b] - r).abs()));
        if let Some(i) = near.filter(|i| (left[*i] - r).abs() <= by) {
            off.push(left.remove(i) - r);
        }
    }
    (off.len(), left.len(), off)
}

fn above(hits: &[Hit], least: f32) -> Vec<f64> {
    hits.iter().filter(|h| h.like >= least).map(|h| h.at).collect()
}

/// both kinds of mistakes in one number, 1 is without any
fn score(found: &[f64], real: &[f64], by: f64) -> f64 {
    let (good, wrong, _) = count(found, real, by);
    2.0 * good as f64 / (good + wrong + real.len()).max(1) as f64
}

/// the best place for the slider
fn best(hits: &[Hit], real: &[f64], by: f64) -> (f64, f32) {
    let all = (30..100).map(|i| i as f32 / 100.0).map(|least| (score(&above(hits, least), real, by), least));
    all.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
}

fn listen(s: &mut Studio, secs: f32, wave: impl Fn(f32) -> f32) -> Alike {
    let id = s.media(secs, wave);
    let c = Clip::new(1, Kind::Media(id), 0, 10);
    Alike::new(s.bank.sound(&s.p, s.p.media(id).unwrap(), &c, true).unwrap())
}

#[test]
fn hits_like_an_example_are_found() {
    let mut sum = [[0.0; 4]; 3];
    let mut off = [vec![], vec![], vec![]];
    for seed in 1..4 {
        let (x, real) = band(60.0, seed);
        let mut s = Studio::new(&format!("alike{seed}"));
        let a = listen(&mut s, 60.0, |i| x[i as usize]);
        for (kind, own) in real.iter().enumerate() {
            // somebody clicks beside a hit that one hears alone, as people do
            let alone = |t: &&f64| real.iter().flatten().filter(|o| (**o - **t).abs() < 0.06).count() == 1;
            let clear: Vec<f64> = own.iter().filter(alone).copied().collect();
            let clear = if clear.len() < 6 { own.clone() } else { clear };
            for pick in 0..4 {
                let mut yes = vec![];
                for n in 0..2 {
                    let t = clear[(pick * 2 + n + 1) * (clear.len() - 1) / 9];
                    yes.push(a.exact(a.near(t + 0.01, 0.05).unwrap()));
                    let hits = a.find(&yes, &[], (0.0, 60.0));
                    let here = above(&hits, border(&hits));
                    let top = best(&hits, own, 0.025);
                    sum[kind][n * 2] += score(&here, own, 0.025) / 12.0;
                    sum[kind][n * 2 + 1] += top.0 / 12.0;
                    off[kind].extend(count(&above(&hits, top.1), own, 0.025).2);
                }
            }
            let hits = a.find(&[a.exact(clear[2])], &[], (0.0, 60.0));
            for (name, least) in [("by itself", border(&hits)), ("best", best(&hits, own, 0.025).1)] {
                let (good, wrong, _) = count(&above(&hits, least), own, 0.025);
                println!("song {seed}, {} {name}: {good} of {}, {wrong} wrong, slider at {least:.2}", NAMES[kind], own.len());
            }
        }
    }
    for (name, s) in NAMES.iter().zip(sum) {
        println!("{name}: one example {:.3}, at best {:.3}. Two {:.3}, at best {:.3}", s[0], s[1], s[2], s[3]);
    }
    for (name, off) in NAMES.iter().zip(&mut off) {
        off.iter_mut().for_each(|o| *o = o.abs() * 1000.0);
        off.sort_by(f64::total_cmp);
        let at = |share: usize| off[off.len() * share / 100];
        println!("{name}: half within {:.1} ms, 9 of 10 within {:.1}, 19 of 20 within {:.1}", at(50), at(90), at(95));
        assert!(at(90) < 10.0, "{name}: {} ms off", at(90));
    }
    assert!(sum[0][0] > 0.9 && sum[0][1] > 0.95 && sum[0][3] > 0.97, "kick {:?}", sum[0]);
    assert!(sum[1][0] > 0.95 && sum[1][1] > 0.98, "snare {:?}", sum[1]);
    assert!(sum[2][1] > 0.84 && sum[2][3] > 0.9, "hat {:?}", sum[2]);
}

#[test]
fn an_example_snaps_to_where_its_sound_starts() {
    let mut s = Studio::new("snap");
    // clicks at 1, 2 and 2.2 s, the last one quiet
    let a = listen(&mut s, 4.0, |i| {
        let t = i / SR as f32;
        let hit = |at: f32, loud: f32| if t < at { 0.0 } else { loud * noise(i) * (-(t - at) / 0.03).exp() };
        hit(1.0, 0.8) + hit(2.0, 0.8) + hit(2.2, 0.2)
    });
    let snap = |t: f64, reach: f64| a.near(t, reach).map(|t| a.exact(t));
    for (t, reach, to) in [(1.04, 0.06, 1.0), (0.97, 0.06, 1.0), (1.3, 0.4, 1.0), (2.19, 0.05, 2.2)] {
        let got = snap(t, reach).unwrap();
        assert!((got - to).abs() < 0.004, "{t} became {got}");
    }
    assert_eq!(snap(3.5, 0.1), None, "there is nothing");
    assert_eq!(a.find(&[], &[], (0.0, 4.0)), vec![], "no example, no hits");
    assert_eq!(a.find(&[1.0], &[], (5.0, 9.0)), vec![], "behind the end");
    let all = a.find(&[snap(1.0, 0.05).unwrap()], &[], (0.0, 4.0));
    // also when it is 12 dB quieter
    assert_eq!(all.iter().filter(|h| h.like > 0.8).count(), 3, "{all:?}");
    // outside of the part nothing is found, the example may lie there
    let part = a.find(&[1.0], &[], (1.5, 2.1));
    assert!(part.len() == 1 && (part[0].at - 2.0).abs() < 0.01, "{part:?}");
}

#[test]
fn what_was_taken_away_teaches() {
    let (x, real) = band(60.0, 2);
    let mut s = Studio::new("taught");
    let a = listen(&mut s, 60.0, |i| x[i as usize]);
    let kick = a.exact(real[0][5]);
    let snare = a.exact(real[1][3]);
    let like = |no: &[f64]| {
        let hits = a.find(&[kick], no, (0.0, 60.0));
        let near = |t: f64| hits.iter().filter(|h| (h.at - t).abs() < 0.03).map(|h| h.like).fold(0.0, f32::max);
        let mean = |k: usize| real[k].iter().map(|t| near(*t)).sum::<f32>() / real[k].len() as f32;
        (mean(0), mean(1))
    };
    let (before, after) = (like(&[]), like(&[snare]));
    assert!(after.0 > before.0 - 0.05 && after.1 < before.1 - 0.1, "{before:?} {after:?}");
}

/// Five minutes: `cargo test --release how_fast_alike -- --ignored --nocapture`
#[test]
#[ignore]
fn how_fast_alike() {
    let (x, real) = band(300.0, 1);
    let mut s = Studio::new("alikefast");
    let begin = std::time::Instant::now();
    let a = listen(&mut s, 300.0, |i| x[i as usize]);
    println!("decoded and looked through in {:?}", begin.elapsed());
    let begin = std::time::Instant::now();
    let b = Alike::new(a.pcm());
    println!("again, with its spectrum known, in {:?}", begin.elapsed());
    let begin = std::time::Instant::now();
    let n = b.find(&[real[0][5], real[0][9]], &[real[1][4]], (0.0, 300.0)).len();
    println!("{n} places compared with three examples in {:?}", begin.elapsed());
}

/// Real music with the moments of its drums, `name.wav` and `name.txt` with lines like `1.27 KD`:
/// `DRUMS=folder cargo test --release real_drums -- --ignored --nocapture`
#[test]
#[ignore]
fn real_drums() {
    let folder = std::env::var("DRUMS").expect("a folder");
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "wav"));
    files.sort();
    let mut all: std::collections::BTreeMap<&str, Vec<[f64; 5]>> = Default::default();
    for f in &files {
        let text = std::fs::read_to_string(f.with_extension("txt")).unwrap();
        let of = |kind: &str| -> Vec<f64> {
            let mine = text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).filter(|l| l.len() == 2 && l[1] == kind);
            mine.map(|l| l[0].parse().unwrap()).collect()
        };
        let m = crate::media::probe(f).unwrap();
        let p = Project::default();
        let a = Alike::new(Bank::default().sound(&p, &m, &Clip::new(1, Kind::Media(1), 0, 1), true).unwrap());
        let real = ["KD", "SD", "HH"].map(of);
        let mut line = f.file_stem().unwrap().to_string_lossy().to_string();
        for (kind, own) in NAMES.into_iter().zip(&real).filter(|r| r.1.len() >= 8) {
            let alone = |t: &&f64| real.iter().flatten().filter(|o| (**o - **t).abs() < 0.06).count() == 1;
            let clear: Vec<f64> = own.iter().filter(alone).copied().collect();
            let clear = if clear.len() < 4 { own.clone() } else { clear };
            let mut sum = [0.0; 5];
            for pick in 0..4 {
                let snap = |t: f64| a.near(t, 0.03).map_or(t, |t| a.exact(t));
                let mut yes = vec![snap(clear[(pick * 2 + 1) * (clear.len() - 1) / 9])];
                let find = |yes: &[f64], no: &[f64]| a.find(yes, no, (0.0, m.dur));
                let one = find(&yes, &[]);
                sum[0] += score(&above(&one, border(&one)), own, 0.04) / 4.0;
                sum[1] += best(&one, own, 0.04).0 / 4.0;
                let two = find(&[yes[0], snap(clear[(pick * 2 + 2) * (clear.len() - 1) / 9])], &[]);
                sum[2] += score(&above(&two, border(&two)), own, 0.04) / 4.0;
                sum[3] += best(&two, own, 0.04).0 / 4.0;
                // three times the first wrong one is taken away, and the first missing one added
                let (mut no, mut hits) = (vec![], one);
                for _ in 0..3 {
                    let here = above(&hits, border(&hits));
                    let far = |t: f64, all: &[f64]| all.iter().all(|o| (o - t).abs() > 0.04);
                    no.extend(here.iter().find(|t| far(**t, own) && far(**t, &no)).copied());
                    yes.extend(own.iter().find(|t| far(**t, &here)).map(|t| snap(*t)));
                    hits = find(&yes, &no);
                }
                sum[4] += score(&above(&hits, border(&hits)), own, 0.04) / 4.0;
            }
            line += &format!(", {kind} {:.2} best {:.2}, two {:.2} best {:.2}, corrected {:.2}", sum[0], sum[1], sum[2], sum[3], sum[4]);
            all.entry(kind).or_default().push(sum);
        }
        println!("{line}");
    }
    for (kind, v) in all {
        let mean = [0, 1, 2, 3, 4].map(|i| v.iter().map(|s| s[i]).sum::<f64>() / v.len() as f64);
        println!(
            "{kind} in {} songs: one example {:.2}, best {:.2}. Two {:.2}, best {:.2}. Corrected {:.2}",
            v.len(),
            mean[0],
            mean[1],
            mean[2],
            mean[3],
            mean[4]
        );
    }
}
#[test]
#[ignore]
fn demo_music() {
    let f = PathBuf::from("/tmp/rustcut-readme/sintel.mp4");
    let m = crate::media::probe(&f).unwrap();
    let a = Alike::new(Bank::default().sound(&Project::default(), &m, &Clip::new(1, Kind::Media(1), 0, 1), true).unwrap());
    let mut t = 1.0;
    while t < 52.0 {
        if let Some(s) = a.near(t, 1.0) {
            let s = a.exact(s);
            let h = a.find(&[s], &[], (0.0, m.dur));
            let all = above(&h, border(&h));
            println!(
                "DEMO at {s:.3}: {} like it above {:.2}, first {:?}",
                all.len(),
                border(&h),
                all.iter().take(8).map(|t| (t * 100.0).round() / 100.0).collect::<Vec<_>>()
            );
        }
        t += 4.0;
    }
}
