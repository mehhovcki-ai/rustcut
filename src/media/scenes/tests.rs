use super::*;
use crate::media::probe;
use crate::media::tests::{clear, dir, make, spec};
use crate::model::Fps;

fn positions(s: Spec, len: i64) -> Vec<i64> {
    scene_changes(s, len, 30.0, |_| true).unwrap().into_iter().map(|x| x.at).collect()
}

#[test]
fn cuts_follow_the_trim_speed_and_direction_at_fractional_rates() {
    let d = dir("scene-cuts");
    let file = d.join("shots.mp4");
    let input = "color=black:s=128x72:r=30000/1001:d=4,format=yuv420p,geq=lum='if(lt(N,30),20,if(lt(N,70),205,112))':cb=128:cr=128";
    make(&["-f", "lavfi", "-i", input, "-c:v", "libx264", "-qp", "4"], &file);
    let fps = Fps { num: 30000, den: 1001 };
    let s = spec(&probe(&file).unwrap(), fps);
    assert_eq!(positions(s.clone(), 120), [30, 70]);
    assert_eq!(positions(Spec { speed: 0.5, ..s.clone() }, 240), [60, 140]);
    assert!(positions(s.clone(), 30).is_empty());
    let fast = Spec { src_in: fps.secs(10), speed: 2.0, ..s };
    assert_eq!(positions(fast.clone(), 45), [10, 30]);
    assert_eq!(positions(Spec { reverse: Some(45), ..fast }, 45), [15, 35]);
    clear(&d);
}

#[test]
fn colour_alone_can_change_shots_but_a_fade_or_flash_does_not() {
    let d = dir("scene-control");
    for (name, filters, want) in [
        ("colour", "geq=lum=110:cb='if(lt(N,25),45,210)':cr=128", vec![25]),
        ("flash", "geq=lum='if(eq(N,35),235,16+2*N)':cb=128:cr=128", vec![]),
        ("still", "null", vec![]),
    ] {
        let file = d.join(format!("{name}.mp4"));
        let input = format!("color=black:s=128x72:r=30:d=3,format=yuv420p,{filters}");
        make(&["-f", "lavfi", "-i", &input, "-c:v", "libx264", "-qp", "4"], &file);
        let s = spec(&probe(&file).unwrap(), Fps::nearest(30.0));
        assert_eq!(positions(s.clone(), 90), want, "{name}");
        let twice: Vec<_> = want.iter().map(|n| 2 * n).collect();
        assert_eq!(positions(Spec { fps: Fps::nearest(60.0), ..s }, 180), twice, "{name} at 60 fps");
    }
    clear(&d);
}

#[test]
fn stopping_or_running_out_of_frames_discards_partial_results() {
    let d = dir("scene-stop");
    let file = d.join("short.mp4");
    let input = "color=black:s=128x72:r=30:d=2,format=yuv420p,geq=lum='16+190*gte(N,10)':cb=128:cr=128";
    make(&["-f", "lavfi", "-i", input, "-c:v", "libx264"], &file);
    let s = spec(&probe(&file).unwrap(), Fps::nearest(30.0));
    assert!(matches!(scene_changes(s.clone(), 60, 30.0, |k| k < 25), Err("Stopped")));
    assert!(scene_changes(s, 120, 30.0, |_| true).is_err());
    clear(&d);
}

#[test]
fn invisible_colour_is_not_a_cut() {
    let pixel = |v, alpha| Frame { w: 1, h: 1, rgba: true, data: vec![v, v, v, alpha] };
    assert_eq!(difference(&pixel(0, 0), &pixel(255, 0)), 0.0);
    assert!(difference(&pixel(0, 0), &pixel(0, 255)) > 28.0);
}
