//! Buses, sends, lines over time, effects of clips, and more than two speakers.
use super::*;

/// the peak of a tone in a stretch of sound
fn part(v: &[f32], freq: f32) -> f32 {
    let (mut s, mut c, mut sum) = (0f64, 0f64, 0f64);
    for (i, x) in v.iter().enumerate() {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / v.len() as f64).cos();
        let a = std::f64::consts::TAU * freq as f64 * i as f64 / SR as f64;
        (s, c, sum) = (s + *x as f64 * a.sin() * w, c + *x as f64 * a.cos() * w, sum + w);
    }
    (2.0 * s.hypot(c) / sum) as f32
}

impl Studio {
    /// half a second out of every speaker
    fn wide(&self, channels: usize) -> Vec<Vec<f32>> {
        self.bank.wait_all(&self.p, &AtomicBool::new(false)).unwrap();
        let mut out = vec![0f32; SR as usize / 2 * channels];
        assert!(Mixer::new(None).mix_to(&self.p, &self.bank, SR, 1, &mut out, channels));
        (0..channels).map(|c| out.iter().skip(c).step_by(channels).copied().collect()).collect()
    }
    fn loud(&self, channels: usize) -> Vec<f32> {
        self.wide(channels).iter().map(|v| rms(&v.iter().map(|x| [*x; 2]).collect::<Vec<_>>())[0]).collect()
    }
}

fn feed(to: Id, level: f32, pre: bool) -> Feed {
    Feed { to, level: Anim { v: level, ..Default::default() }, pre }
}
fn alike(a: &[Frame], b: &[Frame], by: f32) {
    let off = a.iter().zip(b).map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs())).fold(0.0, f32::max);
    assert!(off <= by, "differs by {off}");
}

#[test]
fn a_group_is_its_tracks_together() {
    let mut s = Studio::new("group");
    s.tone(0, 500.0, 0.2);
    s.tone(1, 800.0, 0.2);
    s.tone(2, 1300.0, 0.2);
    let plain = s.mix(0, 48000, 1000);
    let g = s.p.add_bus("Group");
    (s.p.tracks[0].out, s.p.tracks[1].out) = (g, g);
    alike(&s.mix(0, 48000, 1000), &plain, 1e-6);
    // its fader and effects work on both, the third stays
    s.p.buses[0].volume = 0.5;
    let left = |s: &Studio| s.mix(SR, 24000, 1000).iter().map(|v| v[0]).collect::<Vec<_>>();
    let v = left(&s);
    near(part(&v, 500.0), 0.1, 1e-3);
    near(part(&v, 800.0), 0.1, 1e-3);
    near(part(&v, 1300.0), 0.2, 1e-3);
    // a group in a group, and what may feed what
    let all = s.p.add_bus("All");
    s.p.buses[0].out = all;
    s.p.buses[1].volume = 0.5;
    near(part(&left(&s), 500.0), 0.05, 1e-3);
    assert_eq!(s.p.may_feed(3), [all]);
    assert!(s.p.may_feed(4).is_empty(), "that would be a circle");
    // solo: the track with all it goes through, or a group with all that goes into it
    s.p.tracks[0].solo = true;
    let v = left(&s);
    near(part(&v, 500.0), 0.05, 1e-3);
    assert!(part(&v, 800.0) < 1e-4 && part(&v, 1300.0) < 1e-4);
    s.p.tracks[0].solo = false;
    s.p.buses[0].solo = true;
    let v = left(&s);
    near(part(&v, 800.0), 0.05, 1e-3);
    assert!(part(&v, 1300.0) < 1e-4);
    // gone: everything finds its way to the main mix
    s.p.remove_bus(0);
    s.p.remove_bus(0);
    alike(&s.mix(0, 48000, 1000), &plain, 1e-6);
}

#[test]
fn sends_before_and_after_the_fader() {
    let mut s = Studio::new("sends");
    s.tone(0, 500.0, 0.2);
    let r = s.p.add_bus("Reverb");
    let level = |s: &Studio| s.level()[0] * 2f32.sqrt() / 0.2;
    s.p.tracks[0].sends = vec![feed(r, 0.5, false)];
    near(level(&s), 1.5, 2e-3);
    s.p.tracks[0].volume = 0.5;
    near(level(&s), 0.75, 2e-3);
    s.p.tracks[0].sends[0].pre = true;
    near(level(&s), 1.0, 2e-3);
    s.p.tracks[0].volume = 0.0;
    near(level(&s), 0.5, 2e-3);
    s.p.tracks[0].mute = true;
    near(level(&s), 0.0, 0.0);
    // the amount over time
    s.p.tracks[0].mute = false;
    let a = s.p.tracks[0].lane_mut(Lane::Send(r)).unwrap();
    a.keys = vec![Key { t: 0, v: 0.0, ease: Ease::Linear }, Key { t: 60, v: 1.0, ease: Ease::Linear }];
    let out = s.mix(0, 96000, 1000);
    near(rms(&out[47500..48500])[0] * 2f32.sqrt() / 0.2, 0.5, 0.02);
}

#[test]
fn effects_that_wait_keep_everything_in_time() {
    // the same click on two tracks and through a send, with effects of different delays in every place
    let mut s = Studio::new("late");
    let click = |i: f32| if (i - 48000.0).abs() < 1.0 { 0.25 } else { 0.0 };
    let m = s.media(3.0, click);
    let slow = effect(Fx::Voice(Voice::default()));
    let bend = effect(Fx::Distortion(Distortion { drive: 0.0, tone: 20000.0, level: 0.0, ..Default::default() }));
    for t in 0..3 {
        s.clip(t, m, 0, 90, 0);
    }
    let g = s.p.add_bus("Group");
    let r = s.p.add_bus("Reverb");
    s.p.tracks[0].out = g;
    s.p.tracks[0].effects = vec![bend.clone()];
    s.p.tracks[1].sends = vec![feed(r, 1.0, true)];
    s.p.buses[0].sends = vec![feed(r, 1.0, false)];
    s.p.buses[0].effects = vec![slow.clone()];
    s.p.buses[1].effects = vec![bend.clone(), slow.clone()];
    s.p.tracks[2].clips[0].sound_effects = vec![slow.clone(), bend.clone()];
    // clip, track, group, two sends: five clicks on top of each other, from every place one can start
    for from in [0, 30000, 47000, 47990] {
        let out = s.mix(from, 60000 - from as usize, 777);
        let at = (0..out.len()).max_by(|a, b| out[*a][0].total_cmp(&out[*b][0])).unwrap();
        near((at as i64 + from) as f32, 48000.0, 1.0);
        near(out[at][0], 5.0 * 0.25, 0.15); // the highest tones of a click do not get through
        let rest = out.iter().enumerate().filter(|(i, _)| i.abs_diff(at) > 60).fold(0f32, |m, (_, v)| m.max(v[0].abs()));
        assert!(rest < 0.02, "echo of {rest}");
    }
    // switching one in while it plays: no click, and in time afterwards
    let tone = s.media(4.0, |i| 0.5 * (i * 0.01).sin());
    s.p.buses.clear();
    s.p.tracks.truncate(1);
    s.p.tracks[0] = Track::new(TrackKind::Audio, "one".into());
    s.clip(0, tone, 0, 120, 0);
    let mut plain = vec![[0f32; 2]; 96000];
    let mut out = plain.clone();
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    Mixer::new(None).mix(&s.p, &s.bank, 0, 1, &mut plain);
    let mut mixer = Mixer::new(None);
    for (i, b) in out.chunks_mut(1000).enumerate() {
        match i {
            20 => s.p.tracks[0].effects = vec![slow.clone()],
            40 => s.p.tracks[0].effects[0].off = true,
            60 => s.p.tracks[0].effects.clear(),
            _ => {}
        }
        mixer.mix(&s.p, &s.bank, i as i64 * 1000, 1, b);
    }
    alike(&out[1000..], &plain[1000..], 2e-3);
}

#[test]
fn block_size_and_direction_with_everything_on() {
    let mut s = busy("everything");
    let g = s.p.add_bus("Group");
    let r = s.p.add_bus("Reverb");
    s.p.tracks[0].out = g;
    s.p.tracks[2].sends = vec![feed(r, 0.7, false)];
    s.p.buses[0].effects = vec![effect(Fx::Noise(Noise::default())), effect(Fx::Distortion(Distortion::default()))];
    s.p.buses[1].effects = preset("Plate");
    s.p.tracks[1].clips[0].sound_effects = preset("Slowed + reverb");
    s.p.tracks[2].clips[0].sound_effects = preset("Monster");
    let n = 2 * SR as usize;
    let one = s.mix(0, n, n);
    assert!(peak(&one) > 0.2);
    for block in [100, 4096] {
        assert!(s.mix(0, n, block) == one, "{block}");
    }
    let mut out = vec![[0f32; 2]; 48000];
    let mut m = Mixer::new(None);
    out.chunks_mut(500).enumerate().for_each(|(i, b)| _ = m.mix(&s.p, &s.bank, 96000 - i as i64 * 500, -1, b));
    assert!(peak(&out) > 0.1 && out.iter().flatten().all(|x| x.is_finite()));
}

#[test]
fn lines_move_faders_pan_and_effects() {
    let mut s = Studio::new("lines");
    s.tone(0, 1000.0, 0.5);
    let t = &mut s.p.tracks[0];
    let line = |v: &[(i64, f32)]| Anim { keys: v.iter().map(|&(t, v)| Key { t, v, ease: Ease::Linear }).collect(), ..Default::default() };
    *t.lane_mut(Lane::Volume).unwrap() = line(&[(0, 0.0), (60, 1.0)]);
    let at = |s: &Studio, ms: usize| rms(&s.mix(0, 96000, 1000)[ms * 48..(ms + 20) * 48]).map(|v| v * 2f32.sqrt() / 0.5);
    near(at(&s, 1000)[0], 0.5, 0.01);
    near(at(&s, 1500)[0], 0.75, 0.01);
    let t = &mut s.p.tracks[0];
    t.lane_mut(Lane::Volume).unwrap().keys.clear();
    *t.lane_mut(Lane::Pan).unwrap() = line(&[(0, -1.0), (30, 1.0)]);
    assert!(at(&s, 1500)[0] < 0.01);
    let t = &mut s.p.tracks[0];
    t.lane_mut(Lane::Pan).unwrap().keys.clear();
    // the gain of the first middle band is knob 6 of the equaliser
    t.effects = vec![effect(Fx::Eq(Eq::with(&[(2, 1000.0, 0.0)])))];
    assert_eq!(s.p.tracks[0].lane_name(&s.p, Lane::Fx(0, 6)), "Equaliser: Mid 1 gain");
    *s.p.tracks[0].lane_mut(Lane::Fx(0, 6)).unwrap() = line(&[(0, -12.0), (60, 12.0)]);
    near(to_db(at(&s, 1500)[0]), 6.0, 0.4);
    near(to_db(at(&s, 500)[0]), -6.0, 0.4);
    // on a clip the time counts from its start
    s.p.tracks[0].clips[0].sound_effects = std::mem::take(&mut s.p.tracks[0].effects);
    near(to_db(at(&s, 1500)[0]), 6.0, 0.4);
    let id = s.p.tracks[0].clips[0].id;
    s.p.split(id, 30);
    near(to_db(at(&s, 1500)[0]), 6.0, 0.4);
}

#[test]
fn a_cut_changes_nothing_and_echoes_ring_on() {
    let mut s = Studio::new("cut");
    let voice = effects::speech(3.0, 130.0, 0.1);
    let m = s.media(3.0, |i| voice[i as usize][0]);
    s.clip(0, m, 0, 60, 0).sound_effects = vec![
        effect(Fx::Compressor(Compressor::default())),
        effect(Fx::Voice(Voice { pitch: -3.0, ..Default::default() })),
        effect(Fx::Reverb(Reverb { decay: 2.0, mix: 0.5, ..Default::default() })),
    ];
    assert_eq!(s.p.duration(), 120, "two seconds of echo after two seconds of clip");
    let whole = s.mix(0, 4 * SR as usize, 1024);
    let id = s.p.tracks[0].clips[0].id;
    let second = s.p.split(id, 23).unwrap();
    s.p.split(second, 41);
    assert_eq!(s.p.tracks[0].clips.len(), 3);
    alike(&s.mix(0, 4 * SR as usize, 1024), &whole, 1e-6);
    let at = |ms: usize| to_db(rms(&whole[ms * 48..(ms + 100) * 48])[0]);
    println!(
        "echo of a clip that ends at 2 s: {:.0} dB before, {:.0}, {:.0}, {:.0} dB at 2.1, 2.5, 3 s",
        at(1800),
        at(2100),
        at(2500),
        at(3000)
    );
    assert!(at(2100) > -50.0 && at(2500) < at(2100) - 8.0 && at(3000) < at(2500) - 10.0);
    assert!(peak(&whole[4 * 48000 - 40..]) < 1e-3, "over at the end");
    // a fade belongs to the voice, not to the echo
    s.p.tracks[0].clips[2].fade_out = 5;
    assert!(rms(&s.mix(0, 4 * SR as usize, 1024)[2100 * 48..2200 * 48])[0] > 1e-3);
    // without echo it ends where it ends
    s.p.tracks[0].clips.iter_mut().for_each(|c| c.sound_effects.truncate(2));
    assert_eq!(s.p.duration(), 60);
    assert_eq!(peak(&s.mix(0, 4 * SR as usize, 1024)[96000..]), 0.0);
}

#[test]
fn clips_become_equally_loud() {
    let mut s = Studio::new("even");
    let voice = effects::speech(3.0, 130.0, 0.05);
    for (k, level) in [1.0, 0.2, 3.0].into_iter().enumerate() {
        let m = s.media(3.0, |i| (voice[i as usize][0] * level).clamp(-1.0, 1.0));
        s.clip(0, m, k as i64 * 90, 90, 0);
    }
    s.p.tracks[0].clips[2].sound_effects = vec![effect(Fx::Compressor(Compressor::default()))];
    let ids: Vec<Id> = s.p.tracks[0].clips.iter().map(|c| c.id).collect();
    for peaks in [false, true] {
        for (id, gain) in even_out(&s.p, &s.bank, &ids, peaks, &AtomicBool::new(false)).unwrap() {
            s.p.clip_mut(id).unwrap().gain = gain;
        }
        let all: Vec<f32> = (0..3)
            .map(|k| {
                let l = measure(&s.p, &s.bank, (k * 3 * SR, (k + 1) * 3 * SR), 1.0, &AtomicBool::new(false)).unwrap().read();
                if peaks { l.peak } else { l.lufs }
            })
            .collect();
        println!(
            "equally loud by {}: {all:.1?}, gains {:.1?}",
            if peaks { "peak" } else { "LUFS" },
            s.p.tracks[0].clips.iter().map(|c| c.gain).collect::<Vec<_>>()
        );
        assert!(all.iter().all(|l| (l - all[0]).abs() < 0.5));
    }
}

#[test]
fn surround_has_every_sound_in_its_place() {
    let mut s = Studio::new("surround");
    s.p.speakers = Speakers::Five;
    s.tone(0, 1000.0, 0.2);
    let one = 0.2 / 2f32.sqrt();
    let is = |s: &Studio, want: &[f32]| {
        for (i, (v, w)) in s.loud(want.len()).iter().zip(want).enumerate() {
            assert!((v / one - w).abs() < 0.01, "speaker {i}: {} should be {w}", v / one);
        }
    };
    let half = 0.5f32.sqrt();
    is(&s, &[1.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    s.p.tracks[0].place.back = 1.0;
    is(&s, &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0]);
    s.p.tracks[0].place.back = 0.5;
    is(&s, &[half, half, 0.0, 0.0, half, half]);
    s.p.tracks[0].place = Place { middle: 1.0, ..Default::default() };
    is(&s, &[0.0, 0.0, 2f32.sqrt(), 0.0, 0.0, 0.0]);
    // folded down it is as loud as it was
    is(&s, &[1.0, 1.0]);
    s.p.speakers = Speakers::Seven;
    for (back, want) in [(0.5, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0]), (1.0, [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0])] {
        s.p.tracks[0].place = Place { back, ..Default::default() };
        is(&s, &want);
    }
    // on 5.1 speakers the sides and the back are one
    is(&s, &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0]);
    // only bass gets to the subwoofer
    s.p.tracks[0].place = Place { low: 1.0, ..Default::default() };
    assert!(to_db(s.loud(8)[3] / one) < -30.0);
    s.p.tracks.clear();
    s.tone(0, 40.0, 0.2);
    s.p.tracks[0].place = Place { low: 1.0, ..Default::default() };
    near(to_db(s.loud(8)[3] / one), 0.0, 0.3);
    s.p.speakers = Speakers::Mono;
    s.p.tracks[0].pan = 1.0;
    is(&s, &[half, half]);
    is(&s, &[half]);
}

#[test]
fn files_with_many_channels_stay_in_them() {
    let mut s = Studio::new("channels");
    // a tone of its own in every channel
    for (code, n) in [("5.1", 6usize), ("7.1", 8)] {
        let f = s.dir.join(format!("{n}.wav"));
        let tones: Vec<String> = (0..n).map(|i| format!("0.1*sin(2*PI*{}*t)", (i + 1) * 300)).collect();
        let src = format!("aevalsrc={}:d=4:s=48000:c={code}", tones.join("|"));
        crate::media::tests::make(&["-f", "lavfi", "-i", &src, "-c:a", "pcm_s16le"], &f);
        let m = Media { id: s.p.id(), ..crate::media::probe(&f).unwrap() };
        assert_eq!(m.sounds[0].channels as usize, n);
        let id = m.id;
        s.p.media.push(m);
        s.p.tracks.clear();
        s.clip(0, id, 0, 120, 0);
        let heard = |s: &Studio, n: usize| -> Vec<Vec<usize>> {
            // which tones come out of each speaker
            s.wide(n).iter().map(|v| (1..=8).filter(|k| part(v, *k as f32 * 300.0) > 0.03).collect()).collect()
        };
        s.p.speakers = if n == 6 { Speakers::Five } else { Speakers::Seven };
        assert_eq!(heard(&s, n), (1..=n).map(|k| vec![k]).collect::<Vec<_>>());
        // with effects and a different order: front from the back, nothing in the middle
        let c = &mut s.p.tracks[0].clips[0];
        c.sound_effects = vec![
            effect(Fx::Eq(Eq::default())),
            effect(Fx::Voice(Voice::default())),
            effect(Fx::Chorus(Chorus { mix: 0.0, ..Default::default() })),
        ];
        c.route = vec![5, 6, 0, 4, 1, 2];
        assert_eq!(heard(&s, n)[..6], [vec![5], vec![6], vec![], vec![4], vec![1], vec![2]]);
        // one channel of it in a stereo project
        s.p.speakers = Speakers::Stereo;
        s.p.tracks[0].clips[0].route = vec![3, 4];
        assert_eq!(heard(&s, 2), [vec![3], vec![4]]);
        // the other sizes
        s.p.tracks[0].clips[0].route.clear();
        s.p.tracks[0].clips[0].sound_effects.clear();
        s.p.speakers = if n == 6 { Speakers::Seven } else { Speakers::Five };
        let want: Vec<Vec<usize>> = if n == 6 {
            vec![vec![1], vec![2], vec![3], vec![4], vec![], vec![], vec![5], vec![6]]
        } else {
            vec![vec![1], vec![2], vec![3], vec![4], vec![5, 7], vec![6, 8]]
        };
        assert_eq!(heard(&s, 14 - n), want);
    }
}

#[test]
fn loudness_of_surround_agrees_with_ffmpeg() {
    let mut s = Studio::new("wideloud");
    s.p.speakers = Speakers::Five;
    let m = s.media(4.0, |i| 0.3 * noise(i) * (i / 20000.0).sin());
    for (t, back) in [0.0, 1.0, 0.3].into_iter().enumerate() {
        s.clip(t, m, 0, 120, t as i64);
        s.p.tracks[t].place = Place { back, middle: 0.5, low: 0.5 };
    }
    let mut out = vec![0f32; 4 * SR as usize * 6];
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    Mixer::new(None).mix_to(&s.p, &s.bank, 0, 1, &mut out, 6);
    let mut g = Gauge::default();
    g.push_wide(&out, 6);
    let f = s.dir.join("six.f32");
    std::fs::write(&f, bytemuck::cast_slice(&out)).unwrap();
    let o = std::process::Command::new(ffmpeg().get_program())
        .args(["-hide_banner", "-f", "f32le", "-ar", "48000", "-ch_layout", "5.1", "-i"])
        .arg(&f)
        .args(["-af", "ebur128", "-f", "null", "-"])
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stderr).into_owned();
    let lufs: f32 = text[text.rfind("I:").expect(&text) + 2..].split_whitespace().next().unwrap().parse().unwrap();
    println!("5.1: {:.2} LUFS, ffmpeg {lufs}", g.read().lufs);
    near(g.read().lufs, lufs, 0.2);
}

#[test]
fn new_things_in_a_file() {
    let mut s = busy("newfile");
    let g = s.p.add_bus("Group");
    let r = s.p.add_bus("Reverb");
    s.p.tracks[0].out = g;
    s.p.buses[0].sends = vec![feed(r, 0.7, true)];
    s.p.tracks[0].effects = Fx::all().into_iter().map(effect).collect();
    s.p.tracks[0].lane_mut(Lane::Fx(2, 1)).unwrap().key(5, -50.0);
    s.p.tracks[0].lane_mut(Lane::Volume).unwrap().key(5, 0.5);
    preset("Robot").into_iter().for_each(|e| _ = s.p.tracks[0].clips[0].add_sound_effect(e));
    s.p.tracks[0].clips[0].gain = 3.5;
    s.p.tracks[0].shown = Some(Lane::Fx(2, 1));
    s.p.speakers = Speakers::Five;
    s.p.track_id(1);
    let file = s.dir.join("p.rustcut");
    s.p.save(&file).unwrap();
    assert!(Project::load(&file).unwrap() == s.p);

    let mut odd = serde_json::to_value(&s.p).unwrap();
    // a circle, a way to nowhere, wild numbers
    odd["buses"][1]["out"] = g.into();
    odd["tracks"][1]["out"] = 99999.into();
    odd["tracks"][0]["clips"][0]["gain"] = (-1e9).into();
    odd["tracks"][0]["auto"]["volume"]["keys"][0]["v"] = 1e9.into();
    odd["tracks"][0]["effects"][0]["lines"]["from_the_future"] =
        serde_json::json!({"v": 0.0, "keys": [{"t": 0, "v": 1.0, "ease": "Linear"}]});
    odd["tracks"][0]["effects"][14]["fx"]["Distortion"]["bits"] = 0.0.into();
    std::fs::write(&file, odd.to_string()).unwrap();
    let p = Project::load(&file).unwrap();
    assert!(p.buses[1].out == 0 || p.buses[0].sends.is_empty());
    assert_eq!(p.bus_order().len(), 2);
    assert_eq!((p.tracks[1].out, p.tracks[0].clips[0].gain, p.tracks[0].effects[0].lines.len()), (0, -GAIN, 0));
    assert_eq!(p.tracks[0].value(Lane::Volume, 5.0), LOUDEST);
    let Fx::Distortion(d) = p.tracks[0].effects[14].fx else { panic!() };
    assert_eq!(d.bits, 2.0);
}

/// the wide mixer may not cost a stereo project anything, this prints both
#[test]
fn speed_of_surround() {
    let mut s = Studio::new("widespeed");
    let m = s.media(6.0, |i| 0.1 * (i * 0.05).sin() + 0.05 * noise(i));
    for t in 0..20 {
        s.clip(t, m, 0, 150, 0);
    }
    for layout in Speakers::ALL {
        s.p.speakers = layout.0;
        s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
        let n = layout.0.channels();
        let mut out = vec![0f32; 5 * SR as usize * n];
        let start = std::time::Instant::now();
        Mixer::new(None).mix_to(&s.p, &s.bank, 0, 1, &mut out, n);
        println!("20 tracks in {}: {:.0} times faster than real time", layout.1, 5.0 / start.elapsed().as_secs_f64());
    }
}

#[test]
fn a_hum_is_gone_from_the_first_moment() {
    let mut s = Studio::new("swing");
    let hum = s.media(6.0, |i| (1..6).map(|k| 0.05 * (TAU * 50.0 * k as f32 * (i % 48000.0) / SR as f32).sin()).sum());
    let fx = effect(Fx::Hum(Hum { found: true, ..Default::default() }));
    // cut out of the middle of a recording, as one does
    s.clip(0, hum, 15, 60, 60);
    let loud = s.mix(24000, 9600, 1000);
    s.p.tracks[0].clips[0].sound_effects = vec![fx.clone()];
    let on_clip = to_db(rms(&s.mix(24000, 9600, 1000))[0] / rms(&loud)[0]);
    s.p.tracks[0].clips[0].sound_effects.clear();
    s.p.tracks[0].effects = vec![fx];
    // on a track nothing is known before the clip, but a start in the middle swings in too
    let on_track = to_db(rms(&s.mix(72000, 9600, 1000))[0] / rms(&loud)[0]);
    println!("the first 0.2 s: {on_clip:.0} dB on a clip, {on_track:.0} dB on a track");
    assert!(on_clip < -25.0 && on_track < -25.0);
}

/// the halves of a cut clip go through their effects as one sound, unless something was painted away in only one of them
#[test]
fn a_repair_stays_in_its_half() {
    let mut s = Studio::new("halfrepair");
    let tone = s.media(6.0, |i| 0.3 * (TAU * 1030.0 * (i % 48000.0) / SR as f32).sin());
    s.clip(0, tone, 0, 120, 0);
    let first = s.p.tracks[0].clips[0].id;
    s.p.clip_mut(first).unwrap().sound_effects = vec![effect(Fx::Hum(Hum { found: true, ..Default::default() }))];
    let second = s.p.split(first, 60).unwrap();
    s.p.clip_mut(second).unwrap().repairs = vec![Repair { area: Area::Box([0.0, 500.0], [6.0, 2000.0]), cure: Cure::Lower(-60.0) }];
    let loud = |s: &Studio, at: i64| rms(&s.mix(at, 9600, 1000))[0];
    let (before, after) = (loud(&s, 48000), loud(&s, 144000));
    assert!(before > 0.1 && after < 0.01, "{before} then {after}");
}

/// somebody chooses other speakers while it plays, the player goes on with the same mixer
#[test]
fn speakers_change_while_it_plays() {
    let mut s = Studio::new("respeak");
    let tone = s.media(6.0, |i| 0.3 * (TAU * 440.0 * (i % 48000.0) / SR as f32).sin());
    s.clip(0, tone, 0, 150, 0);
    let bus = s.p.tracks.len();
    assert!(bus > 0);
    s.p.tracks[0].effects = vec![effect(Fx::Reverb(Default::default()))];
    let mut m = Mixer::new(None);
    let mut at = 0;
    // what the project wants and what the sound card can do are chosen apart from each other
    for (layout, channels) in [(0, 2), (3, 2), (3, 8), (2, 6), (3, 6), (2, 2), (1, 2), (0, 2), (3, 8), (0, 2)] {
        s.p.speakers = Speakers::ALL[layout].0;
        s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
        for _ in 0..3 {
            let mut out = vec![0f32; 1024 * channels];
            m.mix_to(&s.p, &s.bank, at, 1, &mut out, channels);
            at += 1024;
            assert!(out.iter().any(|v| v.abs() > 0.01), "silence with {} on {channels}", Speakers::ALL[layout].1);
        }
    }
}

#[test]
fn playing_goes_on_with_other_speakers() {
    let mut s = Studio::new("replay");
    let tone = s.media(6.0, |i| 0.3 * (TAU * 440.0 * (i % 48000.0) / SR as f32).sin());
    s.clip(0, tone, 0, 150, 0);
    s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    let player = Player::new(s.bank.clone());
    player.play(std::sync::Arc::new(s.p.clone()), 0, 1);
    for layout in [Speakers::Seven, Speakers::Five, Speakers::Stereo] {
        s.p.speakers = layout;
        player.update(&std::sync::Arc::new(s.p.clone()), None);
        let (from, start) = (player.frame(), std::time::Instant::now());
        // a sound card may be opened anew meanwhile
        while player.frame() < from + 8 {
            assert!(start.elapsed().as_secs() < 20, "nothing plays any more with {layout:?}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

/// how strong one tone is in a piece of sound, 1 for all of 0.4
fn share(v: &[Frame], freq: f32, from: i64) -> f32 {
    let part = |shift: f32| {
        let wave = |i: usize| (TAU * freq * (from + i as i64) as f32 / SR as f32 + shift).sin();
        v.iter().enumerate().map(|(i, x)| x[0] * wave(i)).sum::<f32>() * 2.0 / v.len() as f32
    };
    part(0.0).hypot(part(TAU / 4.0)) / 0.4
}

#[test]
fn a_crossfade_lies_where_its_transition_does() {
    let mut s = Studio::new("around");
    let [a, b] = [500.0, 2000.0].map(|f| s.media(6.0, |i| 0.4 * (TAU * f * i / SR as f32).sin()));
    s.clip(0, a, 0, 60, 10);
    s.clip(0, b, 60, 60, 40);
    // the length is 30 frames, so where it begins and which part of it has gone at a frame
    for (sits, first) in [(Sits::After, 60), (Sits::Middle, 45), (Sits::Before, 30)] {
        s.p.tracks[0].clips[1].trans = Some(Trans { sits, ..Trans::new("to_dissolve", 30) });
        for at in [20, 35, 50, 59, 61, 70, 85, 100] {
            let from = s.p.fps.sample(at);
            let v = s.mix(from, 960, 480);
            let x = ((at as f32 + 0.3 - first as f32) / 30.0).clamp(0.0, 1.0) * TAU / 4.0;
            near(share(&v, 500.0, from), x.cos(), 0.02);
            near(share(&v, 2000.0, from), x.sin(), 0.02);
        }
        assert!(jump(&s.mix(0, 4 * SR as usize, 1000)) < 0.15, "it clicks");
    }
    // Without anything before its start in the file it comes in at the cut, softly.
    s.p.tracks[0].clips[1].src_in = 0.0;
    let v = s.mix(s.p.fps.sample(50), 960, 480);
    near(share(&v, 2000.0, s.p.fps.sample(50)), 0.0, 0.001);
    assert!(jump(&s.mix(0, 4 * SR as usize, 1000)) < 0.15);
}

#[test]
fn a_clip_effect_that_is_off_changes_nothing() {
    let mut s = Studio::new("offlate");
    s.tone(0, 743.0, 0.6);
    let n = SR as usize / 5;
    let places = [0, 4097, 2 * SR];
    let dry = places.map(|at| s.mix(at, n, 480));
    for fx in [Fx::Noise(Noise::default()), Fx::Clicks(Clicks::default()), Fx::Declip(Declip::default())] {
        s.p.tracks[0].clips[0].sound_effects = vec![Effect { off: true, ..effect(fx) }];
        for (at, dry) in places.into_iter().zip(&dry) {
            let wet = s.mix(at, n, 480);
            let quiet = wet.iter().zip(dry).take_while(|(w, d)| w[0] == 0.0 && (d[0] != 0.0 || at == 0)).count();
            assert!(quiet < 10, "{:.1} ms of silence at {at}", quiet as f32 / 48.0);
            alike(&wet, dry, 0.0);
        }
    }
}
