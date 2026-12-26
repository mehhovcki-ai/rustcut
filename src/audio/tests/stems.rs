//! The parts of a mix, and that they are the mix again.
use super::*;

impl Studio {
    fn split(&self, by: By) -> Vec<(String, Vec<Frame>)> {
        let all = stems(&self.p, by);
        let mut s = Splitter::new(&self.p, &all, by, 1.0);
        let mut out = vec![vec![]; all.len()];
        // pieces of an odd size, as the end of a range is
        for i in 0..13 {
            let mut now = vec![vec![0f32; 2 * 7001]; all.len()];
            s.mix(&self.p, &self.bank, i * 7001, &mut now, 2);
            out.iter_mut().zip(now).for_each(|(o, n)| o.extend(n));
        }
        all.into_iter().zip(out).map(|(s, o)| (s.name, bytemuck::cast_slice(&o).to_vec())).collect()
    }
    /// how far the sum of the parts is from the mix, as an amplitude
    fn off(&self, by: By) -> f32 {
        let whole = self.mix(0, 13 * 7001, 5000);
        assert!(peak(&whole) > 0.05, "there is nothing to compare");
        let parts = self.split(by);
        let sum = |i: usize| parts.iter().fold([0f32; 2], |s, p| [s[0] + p.1[i][0], s[1] + p.1[i][1]]);
        whole.iter().enumerate().map(|(i, w)| (w[0] - sum(i)[0]).abs().max((w[1] - sum(i)[1]).abs())).fold(0.0, f32::max)
    }
}
fn feed(to: Id, level: f32) -> Feed {
    Feed { to, level: Anim { v: level, ..Default::default() }, pre: false }
}
fn names(all: &[(String, Vec<Frame>)]) -> Vec<&str> {
    all.iter().map(|s| s.0.as_str()).collect()
}

/// A voice in two tracks and a group, music that is lowered under that group, a shared reverb, and effects that take their time.
fn film() -> Studio {
    let mut s = Studio::new("stems");
    s.tone(0, 300.0, 0.2);
    let words = s.media(4.0, |i| if (i / 24000.0) as i32 % 2 == 0 { 0.3 * (i * 0.05).sin() } else { 0.0 });
    s.clip(1, words, 0, 120, 0);
    s.clip(2, words, 30, 60, 0);
    s.clip(3, words, 0, 60, 0);
    for (t, name) in s.p.tracks.iter_mut().zip(["Music", "Anna", "Ben", "Muted"]) {
        t.name = name.into();
    }
    s.p.tracks[3].mute = true;
    let (voices, hall) = (s.p.add_bus("Voices"), s.p.add_bus("Hall"));
    (s.p.tracks[1].out, s.p.tracks[2].out) = (voices, voices);
    s.p.tracks[1].effects = vec![effect(Fx::Voice(Voice::default()))];
    s.p.tracks[2].sends = vec![feed(hall, 0.5)];
    s.p.tracks[0].duck.by = vec![voices];
    s.p.tracks[0].pan = 0.3;
    s.p.buses[0].volume = 0.8;
    s.p.buses[0].effects = vec![effect(Fx::Eq(Eq::default()))];
    s.p.buses[1].effects = vec![effect(Fx::Reverb(Reverb::default()))];
    s.p.master.volume = 0.7;
    s
}

#[test]
fn together_they_are_the_mix() {
    let mut s = film();
    for by in [By::Track, By::Group] {
        let off = s.off(by);
        println!("{by:?}: {off}");
        assert!(off < 1e-5, "{by:?}: {off}");
    }
    let (tracks, groups) = (s.split(By::Track), s.split(By::Group));
    assert_eq!((names(&tracks), names(&groups)), (vec!["Music", "Anna", "Ben"], vec!["Music", "Voices", "Hall"]));
    // the music alone is lowered as in the mix, though nobody speaks in its file: 12 dB, and pan and master are on it
    let by = std::mem::take(&mut s.p.tracks[0].duck.by);
    let up = s.split(By::Track);
    s.p.tracks[0].duck.by = by;
    let level = |all: &[(String, Vec<Frame>)]| rms(&all[0].1[15000..19800])[1];
    near(to_db(level(&tracks) / level(&up)), -12.0, 0.3);
    // the hall alone: only what was sent there
    assert!(peak(&groups[2].1[..40000]) < 1e-6 && peak(&groups[2].1[50000..]) > 0.01);

    // a compressor listens to all of its group: the group is still exact, and the tracks say that they are not
    assert!(bent(&s.p, &stems(&s.p, By::Track)).is_empty());
    s.p.buses[0].effects.push(effect(Fx::Compressor(Compressor { threshold: -30.0, ..Default::default() })));
    assert!(s.off(By::Group) < 1e-5);
    assert!(s.off(By::Track) > 1e-3);
    assert_eq!(bent(&s.p, &stems(&s.p, By::Track)), ["Voices"]);
    assert!(bent(&s.p, &stems(&s.p, By::Group)).is_empty());
    // solo leaves only what is heard
    s.p.tracks[2].solo = true;
    assert_eq!(stems(&s.p, By::Track).iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Ben"]);
    assert!(s.off(By::Track) < 1e-5);
}

#[test]
fn effects_on_a_group_add_up_when_they_say_so() {
    for fx in Fx::all().into_iter().filter(Fx::adds_up) {
        let mut s = Studio::new("stems_fx");
        s.tone(0, 300.0, 0.3);
        s.tone(1, 1700.0, 0.3);
        let g = s.p.add_bus("Group");
        (s.p.tracks[0].out, s.p.tracks[1].out) = (g, g);
        s.p.buses[0].effects = vec![effect(fx)];
        let off = s.off(By::Track);
        println!("{}: {off}", fx.name());
        assert!(off < 1e-4, "{}: {off}", fx.name());
    }
}

#[test]
fn stems_of_a_surround_project_and_the_limiter() {
    let mut s = Studio::new("stems_wide");
    s.p.speakers = Speakers::Five;
    s.tone(0, 300.0, 0.4);
    s.tone(1, 500.0, 0.4);
    s.p.tracks[1].place = Place { back: 0.6, middle: 0.2, low: 0.3 };
    assert!(s.off(By::Track) < 1e-5);
    let all = stems(&s.p, By::Track);
    let mut six = vec![vec![0f32; 6 * 9000]; 2];
    Splitter::new(&s.p, &all, By::Track, 1.0).mix(&s.p, &s.bank, 48000, &mut six, 6);
    let mut whole = vec![0f32; 6 * 9000];
    Mixer::new(None).mix_to(&s.p, &s.bank, 48000, 1, &mut whole, 6);
    assert!(whole.iter().zip(six[0].iter().zip(&six[1])).all(|(w, (a, b))| (w - a - b).abs() < 1e-5));
    // too loud together: the mix is held down, the parts are left as they are and all get the same boost
    s.p.speakers = Speakers::Stereo;
    s.p.master.limiter = true;
    let mut out = vec![vec![0f32; 2 * 48000]; 2];
    Splitter::new(&s.p, &all, By::Track, 2.0).mix(&s.p, &s.bank, 0, &mut out, 2);
    for o in &out {
        near(peak(bytemuck::cast_slice(o)), 0.8, 0.02);
    }
}
