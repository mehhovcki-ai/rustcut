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
    player.play(p.clone(), 100);
    assert_eq!(player.frame(), 100);
    wait();
    let f = player.frame();
    assert!((110..=145).contains(&f), "{f} after half a second from 100");
    // a seek counts at once, and nothing mixed before it is played
    player.play(p.clone(), 1000);
    assert!((1000..1003).contains(&player.frame()));
    wait();
    let f = player.frame();
    assert!((1010..=1045).contains(&f), "{f} after half a second from 1000");
    player.pause();
    let f = player.frame();
    wait();
    assert_eq!(player.frame(), f);
}
