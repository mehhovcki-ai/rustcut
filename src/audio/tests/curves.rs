//! Speed curves and keyframes of the time through everything a clip can have: effects, cuts, directions, many
//! speakers, repairs and beats.
use super::*;

fn curve(name: &str) -> Bend {
    Ramp::ready().into_iter().find(|r| r.0 == name).unwrap().1
}

impl Studio {
    /// one clip on the first track that plays this curve over `from..to` seconds of a file
    fn curved(&mut self, media: Id, bend: &Bend, (from, to): (i64, i64), tape: bool) -> Id {
        self.p.tracks.clear();
        let id = self.clip(0, media, 0, (to - from) * 30, from * 30).id;
        let part = self.p.clip(id).unwrap().part(self.p.fps);
        self.p.set_ramp(id, Some(Ramp::new(bend, part, false)));
        self.p.clip_mut(id).unwrap().tape = tape;
        id
    }
    fn samples(&self, id: Id) -> usize {
        self.p.fps.sample(self.p.clip(id).unwrap().end()) as usize
    }
}

fn same(a: &[Frame], b: &[Frame], by: f32, what: &str) {
    let off = a.iter().zip(b).map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs())).fold(0.0, f32::max);
    assert!(off <= by, "{what}: differs by {off}");
}

#[test]
fn curves_go_through_effects_and_cuts() {
    let mut s = Studio::new("curvefx");
    let voice = effects::speech(8.0, 130.0, 0.1);
    let m = s.media(8.0, |i| voice[i as usize][0]);
    for tape in [false, true] {
        for way in ["forwards", "backwards", "keys"] {
            let what = format!("{way}, tape {tape}");
            let id = s.curved(m, &curve("Hero"), (1, 7), tape);
            match way {
                "backwards" => s.p.clip_mut(id).unwrap().turn_around(),
                "keys" => s.p.remap(id),
                _ => {}
            }
            let n = s.samples(id);
            let bare = s.mix(0, n, 1024);
            assert!(rms(&bare)[0] > 0.02, "{what}");
            // an effect that does nothing changes nothing: it hears the same moments
            s.p.clip_mut(id).unwrap().sound_effects = vec![effect(Fx::Eq(Eq::default()))];
            same(&s.mix(0, n, 1024), &bare, 1e-4, &format!("{what}, through an equaliser"));
            // one that looks ahead and one that echoes, whole and cut in three in the middle of the curve
            let c = s.p.clip_mut(id).unwrap();
            c.sound_effects = vec![
                effect(Fx::Voice(Voice { pitch: -3.0, ..Default::default() })),
                effect(Fx::Reverb(Reverb { decay: 1.0, mix: 0.4, ..Default::default() })),
            ];
            let len = c.len;
            let whole = s.mix(0, n + SR as usize, 1024);
            let second = s.p.split(id, len / 3).unwrap();
            s.p.split(second, len / 2).unwrap();
            same(&s.mix(0, n + SR as usize, 1024), &whole, 2e-3, &format!("{what}, cut"));
            assert!(rms(&whole[n + 2000..n + 9600])[0] > 1e-4, "{what}: the echo rings on");
            // and without effects
            s.p.tracks[0].clips.iter_mut().for_each(|c| c.sound_effects.clear());
            same(&s.mix(0, n, 1024), &bare, 2e-3, &format!("{what}, cut and bare"));
            // started in the middle and played backwards it is still a sound
            let mut out = vec![[0f32; 2]; SR as usize / 2];
            let mut mixer = Mixer::new(None);
            out.chunks_mut(500).enumerate().for_each(|(i, b)| _ = mixer.mix(&s.p, &s.bank, n as i64 / 2 - i as i64 * 500, -1, b));
            assert!(rms(&out)[0] > 0.01 && jump(&out) < 0.3, "{what}, played backwards: {:?} {}", rms(&out), jump(&out));
        }
    }
}

#[test]
fn curves_keep_many_channels_together() {
    let mut s = Studio::new("curvewide");
    let f = s.dir.join("six.wav");
    // a tone and a click at each full second in every channel, a different tone for each
    let tones: Vec<String> = (1..=6).map(|k| format!("0.1*sin(2*PI*{}*t)+0.5*lt(mod(t\\,1)\\,0.002)", k * 300)).collect();
    let src = format!("aevalsrc={}:d=8:s=48000:c=5.1", tones.join("|"));
    crate::media::tests::make(&["-f", "lavfi", "-i", &src, "-c:a", "pcm_s16le"], &f);
    let m = Media { id: s.p.id(), ..crate::media::probe(&f).unwrap() };
    let media = m.id;
    s.p.media.push(m);
    s.p.speakers = Speakers::Five;
    for (tape, effects) in [(false, false), (true, false), (false, true)] {
        let id = s.curved(media, &curve("Ramp down"), (1, 7), tape);
        if effects {
            s.p.clip_mut(id).unwrap().sound_effects = vec![effect(Fx::Eq(Eq::default()))];
        }
        let n = s.samples(id);
        s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
        let mut out = vec![0f32; n * 6];
        assert!(Mixer::new(None).mix_to(&s.p, &s.bank, 0, 1, &mut out, 6));
        let channel = |c: usize| -> Vec<Frame> { out.iter().skip(c).step_by(6).map(|v| [*v; 2]).collect() };
        let first: Vec<usize> = (0..6)
            .map(|c| {
                let v = channel(c);
                // the last second is at half speed
                let end = &v[n - SR as usize * 9 / 10..n - SR as usize / 2];
                if !tape {
                    let (freq, _) = tone(end);
                    near(freq, (c + 1) as f32 * 300.0, 8.0);
                }
                // clicks after the first second of the clip
                (SR as usize / 2..n).find(|i| v[*i][0].abs() > 0.35).unwrap()
            })
            .collect();
        let (a, b) = (*first.iter().min().unwrap(), *first.iter().max().unwrap());
        assert!(b - a < 24, "tape {tape}: the channels drift apart: {first:?}");
    }
}

#[test]
fn beats_are_heard_where_they_are_drawn() {
    let mut s = Studio::new("curvebeat");
    let click = |i: f32| {
        let t = i % 24000.0;
        if t < 480.0 { 0.8 * (1.0 - t / 480.0) * (TAU * 2000.0 * t / SR as f32).sin() } else { 0.0 }
    };
    let m = s.media(12.0, click);
    s.p.media[0].beats = Beats { at: (0..24).map(|i| i as f64 / 2.0).collect(), bar: 4, first: 0 };
    for name in ["Montage", "Ramp up", "Jump in", "keys"] {
        for (tape, back) in [(false, false), (true, false), (false, true)] {
            let id = s.curved(m, &curve(if name == "keys" { "Hero" } else { name }), (1, 11), tape);
            if name == "keys" {
                s.p.remap(id);
            }
            if back {
                s.p.clip_mut(id).unwrap().turn_around();
            }
            let c = s.p.clip(id).unwrap().clone();
            let mut drawn: Vec<i64> = s.p.beats(&c).map(|b| b.0).collect();
            drawn.sort();
            assert!((18..=21).contains(&drawn.len()), "{name}: {drawn:?}");
            let v = s.mix(0, s.samples(id), 1024);
            for f in drawn.iter().filter(|f| (3..c.len - 3).contains(*f)) {
                let at = s.p.fps.sample(*f) as usize;
                assert!(peak(&v[at - 1600..at + 1600]) > 0.2, "{name} tape {tape} backwards {back}: nothing at the beat on frame {f}");
            }
            // nothing is heard far from a beat
            for (i, _) in v.iter().enumerate().filter(|(_, v)| v[0].abs() > 0.3) {
                let f = s.p.fps.frame_of_sample(i as i64);
                assert!(
                    // the beat on the edge belongs to the next clip
                    f > c.len - 4 || drawn.iter().any(|d| (d - f).abs() <= 2),
                    "{name} tape {tape} backwards {back}: a click on frame {f}, beats on {drawn:?}"
                );
            }
        }
    }
}

#[test]
fn a_tiny_speed_change_is_exact() {
    // a click every second, for 20 s
    let mut s = Studio::new("drift");
    let m = s.media(20.0, |i| if i as i64 % 48000 == 24000 { 0.9 } else { 0.0 });
    s.clip(0, m, 0, 599, 0).speed = 1.0001;
    let v = s.mix(0, 959_000, 1024);
    for k in [0, 10, 19] {
        let at = ((k * 48000 + 24000) as f64 / 1.0001).round() as usize;
        let top = (at - 200..at + 200).max_by(|a, b| v[*a][0].total_cmp(&v[*b][0])).unwrap();
        assert!(top.abs_diff(at) <= 1, "click {k} at {top} instead of {at}");
    }
    // the same clock on a steady tone: no seams
    let m = s.media(20.0, |i| 0.5 * (std::f64::consts::TAU * 1000.0 * i as f64 / SR as f64).sin() as f32);
    s.p.tracks.clear();
    s.clip(0, m, 0, 599, 0).speed = 1.0001;
    let (freq, dirt) = tone(&s.mix(5 * SR, SR as usize * 4, 1024));
    near(freq, 1000.1, 0.05);
    assert!(dirt < 0.005, "{dirt}");
}
