//! Holes in speech filled with the quiet of the same room.
use super::effects::speech;
use super::*;

/// a voice in a room that hisses and rumbles, both sides differently
fn recording(secs: f32) -> Vec<Frame> {
    let n = (secs * SR as f32) as usize;
    let hiss: Vec<Frame> = (0..n).map(|i| [noise(i as f32) * 0.01, noise(i as f32 + 4e6) * 0.01]).collect();
    let hiss = apply(&Fx::Eq(Eq::with(&[(1, 200.0, 9.0), (4, 5000.0, -12.0)])), &hiss);
    speech(secs, 130.0, 0.1).iter().zip(hiss).map(|(a, b)| [a[0] + b[0], a[1] + b[1]]).collect()
}
fn studio(name: &str, sound: &[Frame]) -> (Studio, Id) {
    let mut s = Studio::new(name);
    let path = write_sound(sound, &s.dir, "voice").unwrap();
    let id = s.p.id();
    s.p.media.push(Media { id, ..crate::media::probe(&path).unwrap() });
    (s, id)
}
/// what the command does
fn fill(s: &mut Studio, h: &Hole) -> Id {
    let made = room(&s.p, &s.bank, h).unwrap();
    let path = write_sound(&made, &s.dir, "Room").unwrap();
    let id = s.p.id();
    s.p.media.push(Media { id, ..crate::media::probe(&path).unwrap() });
    s.p.fill_hole(h, id).unwrap()
}
fn db(v: &[Frame]) -> f32 {
    to_db(rms(v)[0])
}
/// how loud a sound is in bands of an octave, from 60 Hz up
fn bands(v: &[Frame], c: usize) -> Vec<f32> {
    let mut look = Looker::new(4096);
    let (mut bins, mut all) = (vec![0f32; 2048], vec![0f64; 2048]);
    for at in (0..v.len().saturating_sub(4096)).step_by(1024) {
        look.look(|i| v[at + i][c], &mut bins);
        all.iter_mut().zip(&bins).for_each(|(a, b)| *a += (*b as f64).powi(2));
    }
    let n = v.len().saturating_sub(4096).div_ceil(1024) as f64;
    (0..8).map(|k| 5 << k).map(|b| (10.0 * (all[b..2 * b].iter().sum::<f64>() / n).log10()) as f32).collect()
}
/// the most a sound is like itself a while later, 1 for a loop
fn loops(v: &[Frame]) -> f32 {
    let n = (v.len() * 2).next_power_of_two();
    let fft = Fft::new(n);
    let mut z: Vec<C> = v.iter().map(|v| [v[0], 0.0]).chain(std::iter::repeat([0.0; 2])).take(n).collect();
    fft.run(&mut z);
    // every tone against those around it, or a rumble would look like a loop
    let power: Vec<f32> = z.iter().map(|z| z[0] * z[0] + z[1] * z[1]).collect();
    let mut sums = vec![0f64];
    power.iter().for_each(|p| sums.push(sums[sums.len() - 1] + *p as f64));
    for (i, z) in z.iter_mut().enumerate() {
        let (a, b) = (i.saturating_sub(500), (i + 500).min(n));
        *z = [(power[i] as f64 * (b - a) as f64 / (sums[b] - sums[a]).max(1e-12)) as f32, 0.0];
    }
    fft.back(&mut z);
    z[2400..v.len() / 2].iter().map(|z| z[0].abs()).fold(0.0, f32::max) / z[0][0]
}

#[test]
fn a_hole_sounds_like_the_room() {
    let voice = recording(12.0);
    // the pauses: the fifth of five syllables of a quarter second
    let pause: Vec<Frame> = (0..9).flat_map(|k| voice[k * 60000 + 49500..k * 60000 + 59000].to_vec()).collect();
    let (mut s, m) = studio("room", &voice);
    // cut in the middle of loud syllables, two seconds apart
    s.clip(0, m, 0, 65, 0);
    s.clip(0, m, 125, 100, 130);
    let holes = s.p.holes(&Default::default(), 90);
    assert_eq!(holes.iter().map(|h| (h.from, h.to, h.joined)).collect::<Vec<_>>(), [(65, 125, true)]);
    let before = s.mix(0, 7 * SR as usize, 1000);
    assert_eq!(peak(&before[110000..190000]), 0.0);
    fill(&mut s, &holes[0]);
    assert!(s.p.tracks[0].clips.iter().map(|c| (c.start, c.end())).eq([(0, 65), (65, 125), (125, 225)]));
    let out = s.mix(0, 7 * SR as usize, 1000);
    let hole = &out[104000 + 1000..200000 - 1000];
    println!("level {:.1} dB, the pauses {:.1} dB", db(hole), db(&pause));
    near(db(hole), db(&pause), 1.0);
    let parts: Vec<f32> = hole.chunks_exact(4800).map(db).collect();
    let (low, high) = parts.iter().fold((0f32, -200f32), |(a, b), v| (a.min(*v), b.max(*v)));
    println!("every tenth of a second between {low:.1} and {high:.1} dB");
    assert!(high - low < 5.0);
    for c in 0..2 {
        let far: Vec<f32> = bands(hole, c).iter().zip(bands(&pause, c)).map(|(a, b)| a - b).collect();
        println!("octaves differ by {far:.1?} dB");
        assert!(far.iter().all(|d| d.abs() < 2.5));
    }
    // left and right do not become one
    let side = |v: &[Frame]| db(&v.iter().map(|v| [v[0] - v[1]; 2]).collect::<Vec<_>>());
    near(side(hole), side(&pause), 1.0);
    // the voice around it is untouched, and there is no click at the joints
    assert!(out[..103870] == before[..103870] && out[200130..] == before[200130..]);
    let steps = [jump(&out[103000..105000]), jump(&out[199000..201000])];
    println!("steps at the joints {steps:.4?}, in the voice {:.4}", jump(&voice));
    assert!(steps.iter().all(|x| *x < jump(&voice) * 1.05));
}

#[test]
fn a_long_hole_does_not_repeat() {
    let voice = recording(6.0);
    let (mut s, m) = studio("room-long", &voice);
    s.clip(0, m, 0, 60, 0);
    s.clip(0, m, 60 + 30 * 40, 60, 60);
    let h = s.p.holes(&Default::default(), 100)[0];
    let made = room(&s.p, &s.bank, &h).unwrap();
    assert_eq!(made.len(), 40 * SR as usize);
    // the same pause again and again is what a loop is like
    let looped: Vec<Frame> = voice[49500..59000].iter().cycle().take(made.len()).copied().collect();
    let truly: Vec<Frame> = (0..made.len()).map(|i| [noise(i as f32); 2]).collect();
    let [a, b, c] = [&made, &looped, &truly].map(|v| loops(v));
    println!("like itself later: {a:.3}, a loop {b:.3}, real noise {c:.3}");
    assert!(a < 0.05 && b > 0.3);
}

#[test]
fn a_word_goes_and_the_room_stays() {
    let voice = recording(8.0);
    let (mut s, m) = studio("room-word", &voice);
    s.clip(0, m, 0, 240, 0);
    let h = s.p.hole(0, (60, 90)).unwrap();
    assert!(h.joined);
    fill(&mut s, &h);
    assert_eq!(s.p.tracks[0].clips.iter().map(|c| (c.start, c.end())).collect::<Vec<_>>(), [(0, 60), (60, 90), (90, 240)]);
    let out = s.mix(0, 7 * SR as usize, 1000);
    let was: Vec<Frame> = voice.iter().map(|v| v.map(|x| (x * 8388607.0).trunc() / 8388607.0)).collect();
    let hole = db(&out[97000..143000]);
    println!("where the word was: {hole:.1} dB, before {:.1} dB, steps {:.4}", db(&was[97000..143000]), jump(&out[95000..97000]));
    assert!(hole < db(&was[97000..143000]) - 10.0 && peak(&out[97000..143000]) > 0.0);
    assert!(jump(&out[95000..97000]).max(jump(&out[143000..145000])) < jump(&voice) * 1.05);
    // the sound of a video stays with its picture, the noise lies below it
    let mut q = Studio::new("room-video");
    let path = q.dir.join("v.mkv");
    let wav = write_sound(&voice, &q.dir, "voice").unwrap();
    let args = ["-f", "lavfi", "-i", "color=s=64x36:r=30:d=8", "-i", wav.to_str().unwrap(), "-c:a", "pcm_s16le"];
    crate::media::tests::make(&args, &path);
    let id = q.p.id();
    q.p.media.push(Media { id, ..crate::media::probe(&path).unwrap() });
    let track = q.p.add_track(TrackKind::Video);
    let c = q.p.id();
    q.p.tracks[track].clips.push(Clip::new(c, Kind::Media(id), 0, 240));
    let h = q.p.hole(track, (60, 90)).unwrap();
    assert!(!h.joined);
    let new = fill(&mut q, &h);
    let t = q.p.find(new).unwrap().0;
    assert_eq!((q.p.tracks[t].kind, q.p.clip(new).unwrap().start, q.p.clip(new).unwrap().end()), (TrackKind::Audio, 59, 91));
    let sees: Vec<_> = q.p.tracks[track].clips.iter().map(|c| (c.start, c.end(), c.muted)).collect();
    assert_eq!(sees, [(0, 60, false), (60, 90, true), (90, 240, false)]);
    let out = q.mix(0, 7 * SR as usize, 1000);
    println!("under a video: {:.1} dB, steps {:.4}", db(&out[97000..143000]), jump(&out[95000..97000]));
    near(db(&out[97000..143000]), hole, 1.0);
    assert!(jump(&out[95000..97000]).max(jump(&out[143000..145000])) < jump(&voice) * 1.05);
}

#[test]
fn fades_to_silence_are_a_hole_too() {
    let quiet: Vec<Frame> = recording(8.0)
        .into_iter()
        .map(|_| [0.0; 2])
        .zip((0..).map(|i| [noise(i as f32) * 0.01, noise(i as f32 + 4e6) * 0.01]))
        .map(|(_, n)| n)
        .collect();
    let (mut s, m) = studio("room-fade", &quiet);
    s.clip(0, m, 0, 90, 0).fade_out = 15;
    s.clip(0, m, 90, 90, 100).fade_in = 15;
    let level = |v: &[Frame]| v.chunks_exact(2400).map(db).fold((0f32, -200f32), |(a, b), v| (a.min(v), b.max(v)));
    let before = level(&s.mix(2 * SR, 2 * SR as usize, 1000));
    let h = s.p.holes(&Default::default(), 90);
    assert_eq!(h.iter().map(|h| (h.from, h.to, h.joined)).collect::<Vec<_>>(), [(75, 105, false)]);
    fill(&mut s, &h[0]);
    let after = level(&s.mix(2 * SR, 2 * SR as usize, 1000));
    println!("every 50 ms: {before:.1?} dB, filled {after:.1?} dB");
    assert!(before.1 - before.0 > 12.0 && after.1 - after.0 < 2.5);
}

#[test]
fn without_a_quiet_moment_it_says_so() {
    let tone: Vec<Frame> = (0..SR as usize * 4).map(|i| [if i % 9600 < 4800 { 0.3 * (i as f32 * 0.05).sin() } else { 0.0 }; 2]).collect();
    let (mut s, m) = studio("room-none", &tone);
    s.clip(0, m, 0, 30, 0);
    s.clip(0, m, 60, 30, 60);
    let h = s.p.holes(&Default::default(), 40)[0];
    assert!(room(&s.p, &s.bank, &h).unwrap_err().contains("no moment"));
    // and holes only are where somebody would mean them
    assert!(s.p.holes(&Default::default(), 10).is_empty());
    let first = s.p.tracks[0].clips[0].id;
    assert_eq!(s.p.holes(&[first].into(), 500).len(), 1);
    s.p.tracks[0].lock = true;
    assert!(s.p.holes(&[first].into(), 40).is_empty());
}
