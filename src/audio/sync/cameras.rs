//! A recorder can keep running while cameras stop and start.
use super::{Match, SR, SURE, WORST, compare, sync};

/// One answer per recording, in the same order. Only direct matches to the first camera
/// can be used to reach another, so errors cannot accumulate along a chain of cameras.
pub fn sync_cameras(first: &[[i16; 2]], others: &[&[[i16; 2]]]) -> Vec<Option<Match>> {
    let direct: Vec<_> = others.iter().map(|sound| compare(first, sound)).collect();
    let seconds = |i: usize| others[i].len() as f64 / SR as f64;
    let end = first.len() as f64 / SR as f64;
    let mut links = vec![];
    for (i, result) in direct.iter().enumerate() {
        if let Ok(Some(m)) = *result {
            let extra = (-m.offset).max(m.at(seconds(i)) - end);
            if m.sure >= 0.7 && extra >= 1.0 {
                links.push((extra, i, m));
            }
        }
    }
    // Keep the number of comparisons linear, even with many unrelated takes selected.
    links.sort_by(|a, b| b.0.total_cmp(&a.0));
    links.truncate(4);
    direct
        .into_iter()
        .enumerate()
        .map(|(i, result)| {
            match result {
                Err(_) => return None,
                Ok(Some(m)) => return Some(m),
                Ok(None) => {}
            }
            let mut best: Option<Match> = None;
            for &(_, j, a) in &links {
                let Some(b) = sync(others[j], others[i]) else { continue };
                let m = through(a, b, j);
                if m.sure < SURE || m.drift.abs() > WORST {
                    continue;
                }
                if let Some(old) = best {
                    // Allow for small differences between microphone positions.
                    if !old.agrees(m, seconds(i), 0.010) {
                        return None;
                    }
                    if old.sure >= m.sure {
                        continue;
                    }
                }
                best = Some(m);
            }
            best
        })
        .collect()
}

fn through(a: Match, b: Match, via: usize) -> Match {
    // The second offset is in the recorder's seconds. Playback rates multiply.
    Match { offset: a.at(b.offset), drift: a.drift + b.drift + a.drift * b.drift * 1e-6, sure: a.sure * b.sure, via: Some(via) }
}

#[test]
fn the_recorder_has_its_own_clock() {
    let a = Match { offset: -3.2, drift: 100.0, sure: 0.95, via: None };
    let b = Match { offset: 812.3, drift: -60.0, sure: 0.8, via: None };
    let m = through(a, b, 0);
    for second in [0.0, 3600.0] {
        assert!((m.at(second) - a.at(b.at(second))).abs() < 1e-9);
    }
    assert!(m.sure <= a.sure.min(b.sure));
}
