//! Recording, beats, syncing, repairing: everything that looks into a sound.
use super::*;

/// how strong `freq` is in a piece of sound, 1 for a full scale sine
fn tone(v: &[[i16; 2]], freq: f32) -> f32 {
    let (mut re, mut im) = (0f64, 0f64);
    let w = hann(v.len());
    for (i, (v, w)) in v.iter().zip(&w).enumerate() {
        let (s, c) = (std::f64::consts::TAU * freq as f64 * i as f64 / SR as f64).sin_cos();
        let x = v[0] as f64 / 32768.0 * *w as f64;
        (re, im) = (re + x * c, im + x * s);
    }
    (re.hypot(im) * 4.0 / v.len() as f64) as f32
}

#[test]
fn transform_and_back() {
    let f = Fft::new(64);
    let x: Vec<C> = (0..64).map(|i| [noise(i as f32), noise(i as f32 + 99.0)]).collect();
    let mut a = x.clone();
    f.run(&mut a);
    for k in [0, 1, 7, 33, 63] {
        let slow = x.iter().enumerate().fold([0f32; 2], |s, (i, v)| {
            let (sin, cos) = (-TAU * (i * k % 64) as f32 / 64.0).sin_cos();
            let t = mul(*v, [cos, sin]);
            [s[0] + t[0], s[1] + t[1]]
        });
        near(a[k][0], slow[0], 1e-4);
        near(a[k][1], slow[1], 1e-4);
    }
    f.back(&mut a);
    a.iter().zip(&x).for_each(|(a, b)| near(a[0], b[0], 1e-5));
}

#[test]
fn a_level_follows_the_sound() {
    let mut s = Studio::new("levels");
    // a deep tone for a second, silence, a high tone
    let wave = |i: f32| {
        let t = i / SR as f32;
        if t < 1.0 {
            0.25 * (TAU * 80.0 * t).sin()
        } else if t < 2.0 {
            0.0
        } else {
            0.25 * (TAU * 8000.0 * t).sin()
        }
    };
    let m = s.media(3.0, wave);
    let id = s.clip(0, m, 30, 90, 0).id;
    let track = s.p.track_id(0);
    let get = |s: &Studio, what, band, smooth, t: f64| s.bank.level(&s.p, what, band, smooth, t, true).ok().unwrap();
    let (low, high) = (Tones::Low, Tones::High);
    let full = get(&s, Hear::Mix, low, 0.0, 45.0);
    // -12 dB peak of the way from -54 to -10
    near(full, (-12.04 + 54.0) / 44.0, 0.03);
    near(get(&s, Hear::Mix, Tones::All, 0.0, 45.0), full, 0.02);
    near(get(&s, Hear::Mix, Tones::From(50.0, 130.0), 0.0, 45.0), full, 0.03);
    near(get(&s, Hear::Mix, high, 0.0, 45.0), 0.0, 0.01);
    near(get(&s, Hear::Mix, high, 0.0, 105.0), full, 0.03);
    near(get(&s, Hear::Mix, low, 0.0, 105.0), 0.0, 0.01);
    near(get(&s, Hear::Mix, low, 0.0, 20.0), 0.0, 0.0);
    // falls to a third in the time it is given
    near(get(&s, Hear::Mix, low, 0.3, 69.0), full * (-1.0f32).exp(), 0.05);
    // faders count for the mix and not for one track
    s.p.tracks[0].volume = from_db(-12.0);
    near(get(&s, Hear::Mix, low, 0.0, 45.0), full - 12.0 / 44.0, 0.02);
    s.p.tracks[0].mute = true;
    near(get(&s, Hear::Mix, low, 0.0, 45.0), 0.0, 0.0);
    near(get(&s, Hear::Track(track), low, 0.0, 45.0), full, 0.01);
    s.p.tracks[0].clips[0].params.insert(Param::Volume, Anim { v: 0.0, ..Default::default() });
    near(get(&s, Hear::Track(track), low, 0.0, 45.0), 0.0, 0.0);
    near(get(&s, Hear::Clip(id), low, 0.0, 45.0), full, 0.01);
    // backwards the high tone comes first
    s.p.tracks[0].clips[0].reverse = true;
    near(get(&s, Hear::Clip(id), high, 0.0, 45.0), full, 0.03);
    // without waiting there is nothing yet, later there is
    let fresh = Bank::default();
    assert!(fresh.level(&s.p, Hear::Clip(id), low, 0.0, 45.0, false).is_err());
    let wave = s.bank.wave(&s.p, Hear::Clip(id), 105.0, 0.02, 480, true).ok().unwrap();
    near(wave.iter().fold(0.0, |m, v| v.abs().max(m)), 0.25, 0.01);
}

#[test]
fn painting_repairs_the_sound() {
    let mut s = Studio::new("repair");
    // a steady tone, and over it a loud whistle for 200 ms at 1 s
    let whistle = |i: f32| {
        let t = i / SR as f32;
        0.2 * (TAU * 440.0 * t).sin() + if (1.0..1.2).contains(&t) { 0.4 * (TAU * 3000.0 * t).sin() } else { 0.0 }
    };
    let m = s.media(3.0, whistle);
    let id = s.clip(0, m, 0, 90, 0).id;
    let sound = |s: &Studio| {
        let c = s.p.clip(id).unwrap();
        s.bank.sound(s.p.media_of(c).unwrap(), c, true).unwrap()
    };
    let part = |p: &Pcm| p.samples()[SR as usize..SR as usize * 6 / 5].to_vec();
    let before = sound(&s);
    near(tone(&part(&before), 3000.0), 0.4, 0.02);
    let areas = [
        Area::Box([0.97, 2000.0], [1.23, 4500.0]),
        Area::Lasso(vec![[0.95, 3000.0], [1.0, 2000.0], [1.2, 2000.0], [1.25, 3000.0], [1.2, 4500.0], [1.0, 4500.0]]),
        Area::Brush(vec![[0.99, 3000.0], [1.21, 3000.0]], [0.1, 0.4]),
    ];
    for area in areas {
        for cure in [Cure::Remove, Cure::Fill, Cure::Lower(-20.0)] {
            s.p.clip_mut(id).unwrap().repairs = vec![Repair { area: area.clone(), cure }];
            let after = sound(&s);
            let want = if cure == Cure::Lower(-20.0) { 0.04 } else { 0.0 };
            near(tone(&part(&after), 3000.0), want, 0.006);
            near(tone(&part(&after), 440.0), 0.2, 0.005);
            // away from it not one sample changes
            let n = SR as usize * 9 / 10;
            assert!(after.samples()[..n] == before.samples()[..n]);
            let n = SR as usize * 13 / 10;
            assert!(after.samples()[n..] == before.samples()[n..]);
        }
    }
    // a hole through all frequencies: the tone goes on inside
    let m = s.media(3.0, |i| if (48000.0..49440.0).contains(&i) { 0.9 * noise(i) } else { 0.2 * (TAU * 440.0 * i / SR as f32).sin() });
    let c = s.p.clip_mut(id).unwrap();
    c.kind = Kind::Media(m);
    c.repairs = vec![Repair { area: Area::Box([0.998, 0.0], [1.032, 24000.0]), cure: Cure::Fill }];
    let after = sound(&s);
    for (i, v) in after.samples()[46000..52000].iter().enumerate() {
        near(v[0] as f32 / 32768.0, 0.2 * (TAU * 440.0 * (i as f32 + 46000.0) / SR as f32).sin(), 0.03);
    }
    // a hum through the whole file goes down to what is next to it
    let m = s.media(20.0, |i| 0.3 * (TAU * 50.0 * i / SR as f32).sin() + 0.01 * noise(i));
    let c = s.p.clip_mut(id).unwrap();
    c.kind = Kind::Media(m);
    c.repairs = vec![Repair { area: Area::Box([0.0, 35.0], [20.0, 65.0]), cure: Cure::Fill }];
    let after = sound(&s);
    assert!(tone(&after.samples()[480_000..528_000], 50.0) < 0.003);
    near(rms(&after.samples()[480_000..528_000].iter().map(|v| v.map(|v| v as f32 / 32768.0)).collect::<Vec<_>>())[0], 0.0058, 0.001);
    // and at another speed the repair is still there
    s.p.clip_mut(id).unwrap().speed = 2.0;
    let fast = sound(&s);
    assert_eq!(fast.samples().len() / 4800, 100);
    assert!(tone(&fast.samples()[240_000..264_000], 50.0) < 0.01);
}

#[test]
fn a_tiny_speed_change_is_exact() {
    let mut s = Studio::new("drift");
    let m = s.media(20.0, |i| if i as i64 % 48000 == 24000 { 0.9 } else { 0.0 });
    let id = s.clip(0, m, 0, 90, 0).id;
    s.p.clip_mut(id).unwrap().speed = 1.0001;
    let c = s.p.clip(id).unwrap();
    let pcm = s.bank.sound(s.p.media_of(c).unwrap(), c, true).unwrap();
    let v = pcm.samples();
    for k in [0, 10, 19] {
        let at = ((k * 48000 + 24000) as f64 / 1.0001).round() as usize;
        let top = (at - 200..at + 200).max_by_key(|i| v[*i][0].unsigned_abs()).unwrap();
        assert!(top.abs_diff(at) <= 1, "click {k} at {top} instead of {at}");
    }
}
