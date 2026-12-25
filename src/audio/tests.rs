use super::*;
use crate::model::*;
use std::sync::Arc;
use std::time::Duration;

/// runs with and without a sound card
#[test]
fn the_position_follows_the_sound() {
    let player = Player::new(Bank::default());
    let p = Arc::new(Project { fps: Fps { num: 60, den: 1 }, ..Default::default() });
    let wait = || std::thread::sleep(Duration::from_millis(500));
    player.play(p.clone(), 100, 1);
    assert_eq!(player.frame(), 100);
    wait();
    let f = player.frame();
    assert!((110..=145).contains(&f), "{f} after half a second from 100");
    // a seek counts at once, and nothing mixed before it is played
    player.play(p.clone(), 1000, 1);
    assert!((1000..1003).contains(&player.frame()));
    wait();
    let f = player.frame();
    assert!((1010..=1045).contains(&f), "{f} after half a second from 1000");
    player.play(p.clone(), 1000, -2);
    assert_eq!(player.frame(), 1000);
    wait();
    let f = player.frame();
    assert!((910..=980).contains(&f), "{f} after half a second back from 1000 at double speed");
    player.pause();
    let f = player.frame();
    wait();
    assert_eq!(player.frame(), f);
}

#[test]
fn double_speed_and_backwards() {
    use crate::media::tests::{dir, make};
    let d = dir("speed");
    let f = d.join("t.wav");
    make(&["-f", "lavfi", "-i", "aevalsrc='t*0.5|-t*0.5':s=48000:d=1", "-c:a", "pcm_s16le"], &f);
    let mut p = Project::default();
    crate::export::tests::put(&mut p, 1, &f, 0, 30, 0);
    let bank = Bank::default();
    bank.wait_all(&p, &Default::default()).unwrap();
    // the sound is a straight line, so a sample tells its own place
    let (mut wide, mut out) = (vec![], [[0f32; 2]; 100]);
    for (speed, last) in [(1, 24099.0), (2, 24198.5), (-1, 23901.0), (-2, 23801.5)] {
        mix_at(&p, &bank, 24000, speed, &mut wide, &mut out);
        let place = |v: [f32; 2]| v[0] / 0.5 * 48000.0;
        assert!((place(out[0]) - 24000.0).abs() < 4.0, "{speed}: starts at {}", place(out[0]));
        assert!((place(out[99]) - last).abs() < 4.0, "{speed}: ends at {}", place(out[99]));
        assert!((out[99][0] + out[99][1]).abs() < 1e-3);
    }
    std::fs::remove_dir_all(d).unwrap();
}
