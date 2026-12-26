use super::*;
use crate::cli;
use crate::media::tests::{clear, dir};
use crate::model::{Clip, Fps, Kind, Marker, Media};
use std::fs;

fn project() -> Project {
    let mut p = Project { fps: Fps { num: 30000, den: 1001 }, magnetic: false, ..Default::default() };
    p.media.push(Media {
        id: 1,
        name: "camera".into(),
        path: r"C:\Rushes\Łódź 4#1%.mov".into(),
        video: true,
        audio: true,
        w: 1920,
        h: 1080,
        dur: 8.0,
        fps: 24.0,
        ..Default::default()
    });
    p.tracks[0].clips.push(Clip { src_in: 1.25, name: "first \"take\"".into(), ..Clip::new(2, Kind::Media(1), 3, 10) });
    p
}

#[test]
fn cli_preserves_the_cut_list_and_will_not_overwrite() {
    let d = dir("otio");
    let file = d.join("a film.rustcut");
    let out = d.join("a film.otio");
    let mut p = project();
    p.range = Some((5, 6));
    p.markers.push(Marker { t: 4, len: 2, name: "Check".into(), note: "sync".into(), ..Default::default() });
    p.tracks[0].clips.push(Clip { muted: true, ..Clip::new(3, Kind::Media(1), 16, 9) });
    p.tracks[0].clips.push(Clip { off: true, ..Clip::new(4, Kind::Media(1), 25, 30) });
    p.tracks[1].clips.push(Clip::new(5, Kind::Media(1), 16, 9)); // detached sound
    p.save(&file).unwrap();

    let args = ["otio".into(), file.to_str().unwrap().into(), out.to_str().unwrap().into()];
    assert!(cli::wants(&args));
    assert_ne!(cli::run(&args[..2]), 0);
    assert_eq!(cli::run(&args), 0);
    let t: Value = serde_json::from_slice(&fs::read(&out).unwrap()).unwrap();
    assert_eq!(t["OTIO_SCHEMA"], "Timeline.1");
    assert_eq!(t["name"], "a film");
    assert_eq!(t["global_start_time"]["rate"], p.fps.f64());
    assert_eq!(t["tracks"]["OTIO_SCHEMA"], "Stack.1");
    assert_eq!(t["tracks"]["markers"][0]["marked_range"]["start_time"]["value"], 4.0);
    let tracks = t["tracks"]["children"].as_array().unwrap();
    assert_eq!(tracks.len(), 3);
    assert_eq!(tracks[0]["kind"], "Video");
    assert_eq!(tracks[1]["kind"], "Audio");
    assert_eq!(tracks[2]["name"], "Audio 1");
    let video = tracks[0]["children"].as_array().unwrap();
    assert_eq!(video.len(), 4);
    assert_eq!(video[0]["OTIO_SCHEMA"], "Gap.1");
    assert_eq!(video[0]["source_range"]["duration"]["value"], 3.0);
    assert_eq!(video[1]["OTIO_SCHEMA"], "Clip.2");
    assert_eq!(video[1]["name"], "first \"take\"");
    let start = &video[1]["source_range"]["start_time"];
    assert_eq!(start["value"].as_f64().unwrap() / start["rate"].as_f64().unwrap(), 1.25);
    assert_eq!(video[1]["source_range"]["duration"]["value"], 10.0);
    let key = video[1]["active_media_reference_key"].as_str().unwrap();
    let media = &video[1]["media_references"][key];
    assert_eq!(media["OTIO_SCHEMA"], "ExternalReference.1");
    assert_eq!(media["target_url"], "file:///C:/Rushes/%C5%81%C3%B3d%C5%BA%204%231%25.mov");
    assert_eq!(video[2], video[0]);
    assert_eq!(video[3]["name"], "camera");
    assert_eq!(video[3]["source_range"]["duration"]["value"], 9.0);
    assert_eq!(tracks[1]["children"][1], video[1]);
    assert_eq!(tracks[1]["children"][2]["OTIO_SCHEMA"], "Gap.1");
    assert_eq!(tracks[1]["children"][2]["source_range"]["duration"]["value"], 12.0);
    assert_eq!(tracks[2]["children"][0]["source_range"]["duration"]["value"], 16.0);
    assert_eq!(tracks[2]["children"][1], video[3]);

    fs::write(&out, b"keep me").unwrap();
    assert_ne!(cli::run(&args), 0);
    assert_eq!(fs::read(&out).unwrap(), b"keep me");
    clear(&d);
}

#[test]
fn picture_and_sound_are_independent_and_omissions_keep_their_time() {
    let mut p = project();
    p.tracks[0].hide = true;
    p.media.push(Media { id: 3, name: "still".into(), path: "/tmp/image 1.png".into(), video: true, still: true, ..Default::default() });
    let upper = p.add_track(TrackKind::Video);
    p.tracks[upper].clips.push(Clip { src_in: 3.0, ..Clip::new(4, Kind::Media(3), 0, 5) });
    p.tracks[upper].clips.push(Clip::new(5, Kind::Adjust, 5, 10));
    let t = timeline(&p, Path::new("shots.rustcut")).unwrap();
    let tracks = t["tracks"]["children"].as_array().unwrap();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0]["name"], "Video 2");
    let still = &tracks[0]["children"][0];
    assert_eq!(still["source_range"]["start_time"]["value"], 0.0);
    let reference = &still["media_references"]["DEFAULT_MEDIA"];
    assert_eq!(reference["target_url"], "file:///tmp/image%201.png");
    assert!(reference["available_range"].is_null());
    assert_eq!(tracks[0]["children"][1]["source_range"]["duration"]["value"], 10.0);
    assert_eq!(tracks[1]["name"], "Video 1 audio");
    assert_eq!(tracks[1]["children"][2]["source_range"]["duration"]["value"], 2.0);

    p.tracks[0].mute = true;
    assert_eq!(timeline(&p, Path::new("shots.rustcut")).unwrap()["tracks"]["children"].as_array().unwrap().len(), 1);
}

#[test]
fn unsupported_edits_never_leave_a_file() {
    let d = dir("otio-unsupported");
    let file = d.join("cut.rustcut");
    let out = d.join("cut.otio");
    for edit in ["empty", "speed", "reverse", "freeze", "other stream"] {
        let mut p = project();
        let c = &mut p.tracks[0].clips[0];
        match edit {
            "empty" => c.off = true,
            "speed" => c.speed = 2.0,
            "reverse" => c.reverse = true,
            "freeze" => c.freeze = true,
            _ => c.sound = 1,
        }
        p.save(&file).unwrap();
        assert!(write_otio(&file, &out).is_err(), "{edit}");
        assert!(!out.exists());
    }
    clear(&d);
}
