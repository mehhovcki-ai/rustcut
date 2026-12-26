use super::*;
use crate::media::tests::{clear, dir, make};

fn finding(kind: &'static str, start_ms: u64, end_ms: u64) -> Finding {
    Finding { kind, start_ms, end_ms }
}

#[test]
fn healthy_export_and_opposite_channels() {
    let d = dir("qc-healthy");
    let path = d.join("a file with spaces.mkv");
    let stereo = "aevalsrc='0.25*sin(2*PI*440*t)|-0.25*sin(2*PI*440*t)':s=48000:d=2";
    make(
        &["-f", "lavfi", "-i", "color=white:s=160x90:r=25:d=2", "-f", "lavfi", "-i", stereo, "-c:v", "libx264", "-c:a", "pcm_s16le"],
        &path,
    );
    let args = ["qc".into(), path.to_str().unwrap().into(), "--json".into()];
    assert!(crate::cli::wants(&args));
    assert_eq!(crate::cli::run(&args), 0);
    clear(&d);
}

#[test]
fn one_black_frame_middle_and_end_and_clipping_in_one_channel() {
    let d = dir("qc-ranges");
    let path = d.join("gaps.mkv");
    let video = "color=white:s=160x90:r=10:d=4,geq=lum='if(eq(N,2)+between(N,10,14)+eq(N,39),16,210)':cb=128:cr=128";
    let sound = "aevalsrc='if(lt(t,1.5),0,if(lt(t,2),1,0.25))|if(lt(t,1.5),0,-0.25)':s=48000:d=4";
    make(&["-f", "lavfi", "-i", video, "-f", "lavfi", "-i", sound, "-c:v", "libx264", "-c:a", "pcm_s16le"], &path);
    assert_eq!(
        check(&path).unwrap().findings,
        [
            finding("silence", 0, 1500),
            finding("black", 200, 300),
            finding("black", 1000, 1500),
            finding("possible_clipping", 1500, 2000),
            finding("black", 3900, 4000),
        ]
    );
    clear(&d);
}

#[test]
fn short_pauses_and_isolated_peaks_are_ignored_and_audio_keeps_its_offset() {
    let d = dir("qc-late");
    let path = d.join("late.mkv");
    // Two full-scale samples, just under a second of silence, then three bursts, the first two close together.
    let sound =
        "aevalsrc='if(lt(n,2),1,if(lt(n,8001),0,if(between(n,8080,8119)+between(n,8160,8199)+between(n,10000,10039),1,0.25)))':s=8000:d=2";
    let picture = "color=white:s=128x72:r=10:d=2.5";
    make(&["-f", "lavfi", "-i", picture, "-itsoffset", "0.25", "-f", "lavfi", "-i", sound, "-c:v", "libx264", "-c:a", "pcm_s16le"], &path);
    let report = check(&path).unwrap();
    assert!(report.video && report.audio);
    assert_eq!(report.findings, [finding("possible_clipping", 1260, 1275), finding("possible_clipping", 1500, 1505)]);
    clear(&d);
}

#[test]
fn missing_track_is_skipped_and_trailing_silence_counts() {
    let d = dir("qc-single");
    let wav = d.join("one.wav");
    let audio = "aevalsrc='if(lt(t,0.5),-1,0)':s=44100:d=2";
    make(&["-f", "lavfi", "-i", audio, "-c:a", "pcm_s16le"], &wav);
    let a = check(&wav).unwrap();
    assert!(!a.video && a.audio);
    assert_eq!(a.findings, [finding("possible_clipping", 0, 500), finding("silence", 500, 2000)]);
    let mp4 = d.join("one.mp4");
    make(&["-f", "lavfi", "-i", "color=black:s=128x72:r=30000/1001:d=1", "-c:v", "libx264"], &mp4);
    let v = check(&mp4).unwrap();
    assert!(v.video && !v.audio);
    assert_eq!(v.findings, [finding("black", 0, 1001)]);
    clear(&d);
}

#[test]
fn unreadable_input_and_bad_arguments_are_errors() {
    let d = dir("qc-errors");
    let path = d.join("broken.mp4");
    std::fs::write(&path, b"incomplete").unwrap();
    assert_eq!(crate::cli::run(&["qc".into(), path.to_str().unwrap().into()]), 1);
    assert_eq!(crate::cli::run(&["qc".into()]), 1);
    clear(&d);
}
