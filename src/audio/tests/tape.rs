//! Old recordings: each value does what it says, and the same moment always sounds the same.
use super::effects::*;
use super::*;

/// nothing but what is set here
const NEW: Aged = Aged { age: 1.0, slow: 0.0, fast: 0.0, dull: 0.0, drive: 0.0, hiss: 0.0, crackle: 0.0, drops: 0.0, room: 0.0 };

fn silent(secs: f32) -> Vec<Frame> {
    made(secs, |_| 0.0)
}
fn db(v: &[Frame]) -> f32 {
    to_db(rms(v)[0])
}

/// how far the pitch of a tone goes up and down, as shares, from the time ten beats of it take
fn wobble(t: Aged) -> (f32, f32) {
    let out = apply(&Fx::Aged(t), &made(8.0, sine(1000.0, 0.2)));
    let up: Vec<f32> = out
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0][0] < 0.0 && w[1][0] >= 0.0)
        .map(|(i, w)| i as f32 - w[0][0] / (w[1][0] - w[0][0]))
        .collect();
    let all = up[100..].windows(11).map(|w| 480.0 / (w[10] - w[0]) - 1.0);
    all.fold((0.0, 0.0), |(low, high), x| (x.min(low), x.max(high)))
}

#[test]
fn a_tape_wobbles() {
    let still = wobble(NEW);
    let slow = wobble(Aged { slow: 1.0, ..NEW });
    let fast = wobble(Aged { fast: 1.0, ..NEW });
    let half = wobble(Aged { age: 0.5, slow: 1.0, ..NEW });
    println!("pitch: still {still:.5?}, slow {slow:.4?}, half as old {half:.4?}, fast {fast:.4?}");
    assert!(still.1 - still.0 < 1e-4);
    assert!((0.015..0.036).contains(&slow.1) && (-0.036..-0.015).contains(&slow.0));
    assert!((0.004..0.013).contains(&fast.1) && (-0.013..-0.004).contains(&fast.0));
    near((half.1 - half.0) / (slow.1 - slow.0), 0.5, 0.05);
}

#[test]
fn a_tape_loses_highs_and_bends() {
    let high = |t: Aged, freq: f32| to_db(part(&apply(&Fx::Aged(t), &made(0.6, sine(freq, 0.1)))[4800..24000], 0, freq) / 0.1);
    let new = [100.0, 1000.0, 8000.0].map(|f| high(NEW, f));
    let dull = [100.0, 1000.0, 8000.0].map(|f| high(Aged { dull: 1.0, ..NEW }, f));
    println!("100, 1000, 8000 Hz: new {new:.1?} dB, dull {dull:.1?} dB");
    new.into_iter().for_each(|v| near(v, 0.0, 0.5));
    assert!(dull[0].abs() < 0.5 && dull[1] > -2.0 && dull[2] < -20.0);
    // overtones, but no louder: what is quiet stays as it is
    let out = |t: Aged, level: f32| apply(&Fx::Aged(t), &made(0.6, sine(500.0, level)))[4800..24000].to_vec();
    let bent = Aged { drive: 1.0, ..NEW };
    let over = |v: &[Frame]| to_db((part(v, 0, 1000.0) + part(v, 0, 1500.0)) / part(v, 0, 500.0));
    let (clean, dirty) = (over(&out(NEW, 0.3)), over(&out(bent, 0.3)));
    println!("overtones {clean:.0} dB, driven {dirty:.0} dB, loudness of a loud tone {:+.1} dB", db(&out(bent, 0.3)) - db(&out(NEW, 0.3)));
    assert!(clean < -35.0 && dirty > -15.0);
}

#[test]
fn a_tape_hisses_crackles_and_drops_out() {
    let run = |t: Aged, v: &[Frame]| apply(&Fx::Aged(t), v);
    let hiss = [0.25, 0.5, 1.0].map(|hiss| db(&run(Aged { hiss, ..NEW }, &silent(2.0))));
    println!("hiss at a quarter, half and all: {hiss:.0?} dB");
    assert!(hiss[2] < -30.0 && hiss[2] > -42.0 && hiss[1] - hiss[0] > 9.0 && hiss[2] - hiss[1] > 9.0);
    assert!(peak(&run(NEW, &silent(1.0))) < 1e-6);

    // scratches come back when the record has gone around
    let record = run(Aged { crackle: 1.0, ..NEW }, &silent(18.0));
    let low = |v: &[Frame]| v.chunks(480).map(|c| rms(c)[0]).collect::<Vec<_>>();
    let round = |k: usize| low(&record[k * 86400..][..86400]);
    let all: Vec<f32> = (0..180).map(|i| (0..10).map(|k| round(k)[i]).sum::<f32>()).collect();
    let mut loud: Vec<usize> = (0..180).collect();
    loud.sort_by(|a, b| all[*b].total_cmp(&all[*a]));
    println!("crackle {:.0} dB, peak {:.2}, the loudest places of a turn: {:?}", db(&record), peak(&record), &loud[..6]);
    assert!(peak(&record) < 0.5 && peak(&record) > 0.05);
    // each of the three in one of the loudest places, `apply` takes off what the effect holds the sound back
    let place = |p: f32| ((p * 86400.0) as usize - TapeDsp::LATE * CHUNK) / 480;
    [0.13, 0.171, 0.62].into_iter().for_each(|p| assert!(loud[..8].iter().any(|l| l.abs_diff(place(p)) <= 1), "{p}"));

    let tone = run(Aged { drops: 1.0, ..NEW }, &made(60.0, sine(1000.0, 0.2)));
    let level: Vec<f32> = tone[4800..].chunks(960).map(|c| to_db(rms(c)[0] / 0.1414)).collect();
    let count = level.windows(2).filter(|w| w[0] >= -3.0 && w[1] < -3.0).count();
    let whole = level.iter().filter(|l| l.abs() < 0.5).count() as f32 / level.len() as f32;
    println!("dropouts of more than 3 dB in a minute: {count}, {:.0} % of the time nothing is missing", whole * 100.0);
    assert!((25..60).contains(&count) && whole > 0.6);
}

/// The player starts anywhere, the export at the beginning, and both have to make the same sound: on a clip, on a track and in
/// the gaps between clips, whatever was heard before.
#[test]
fn a_tape_is_the_same_wherever_one_begins() {
    let song = super::examples::music(5.0);
    let old = Fx::Aged(Aged { age: 1.0, slow: 0.8, fast: 0.6, dull: 0.5, drive: 0.6, hiss: 0.7, crackle: 0.8, drops: 0.8, room: 0.5 });
    let quiet = Fx::Aged(Aged { hiss: 0.0, crackle: 0.0, ..if let Fx::Aged(t) = old { t } else { NEW } });
    for (how, fx, clip) in [("clip", old, true), ("track", old, false), ("track without hiss", quiet, false)] {
        let mut s = Studio::new("tape");
        let m = s.media(5.0, |i| song[i as usize][0]);
        // four seconds with nothing between them
        s.clip(0, m, 7, 100, 11);
        s.clip(0, m, 227, 100, 0);
        // another effect on the way must not move the time
        let own = [Fx::Distortion(Distortion { drive: 0.0, ..Default::default() }), fx].map(effect).to_vec();
        if clip {
            s.p.tracks[0].clips.iter_mut().for_each(|c| c.sound_effects = own.clone());
        } else {
            s.p.tracks[0].effects = own;
        }
        let all = s.mix(0, 11 * SR as usize, 1000);
        for at in [30_001, 100_000, 171_717, 260_123, 362_000, 450_449] {
            let here = s.mix(at as i64, 48000, 777);
            let wrong: Vec<Frame> = all[at..].iter().zip(&here).map(|(a, b)| [a[0] - b[0], a[1] - b[1]]).collect();
            println!("{how}, begun at {at}: {:.0} dB differ, the sound has {:.0}", to_db(peak(&wrong)), db(&here));
            assert!(peak(&wrong) < 2e-4, "{how} {at}: {}", peak(&wrong));
        }
        assert!(all == s.mix(0, 11 * SR as usize, 4096));
    }
}

/// at age 0 nothing is left of it, and a set is as loud as what it is made of
#[test]
fn a_new_tape_is_no_tape() {
    let song = super::examples::music(6.0);
    let lufs = |v: &[Frame]| {
        let mut g = Gauge::default();
        g.push(v);
        g.read().lufs
    };
    for age in [0.0, 0.6, 1.0] {
        for (name, fx) in Fx::Aged(Aged { age, ..Default::default() }).presets() {
            let out = apply(&fx, &song);
            let louder = lufs(&out) - lufs(&song);
            println!("{name} at {age}: {louder:+.1} dB, peak {:.2}", peak(&out));
            if age == 0.0 {
                assert!(out == song, "{name}");
            }
            assert!(louder.abs() < 3.0 && peak(&out) < 1.0, "{name}");
        }
    }
}
