use super::*;
use crate::media::{
    self,
    tests::{clear, dir},
};
use crate::render::{Gpu, Renderer};
use crate::ui::Drop;
use std::process::Stdio;
use std::time::{Duration, Instant};

const FPS: Fps = Fps { num: 30, den: 1 };
const SAMPLE: &str =
    "\u{feff}1\r\n00:00:01,000 --> 00:00:02,000\r\n<i>Zażółć</i> gęślą\r\n\r\n2\r\n00:00:01,500 --> 00:00:03,000\r\nA, B\nC\r\n";

fn cue(start: i64, end: i64, text: &str) -> Cue {
    Cue { start, end, text: text.into() }
}

#[test]
fn captions_read_timing_words_and_overlaps() {
    let vtt = "WEBVTT en\nKind: captions\n\nNOTE test\nignored\n\nSTYLE\n::cue{color: red}\n\nspeaker a\n00:01.000 --> 00:02.000 align:start\n<v Joe>Zażółć <c.blue>gęślą</c>\n\n00:01.500 --> 00:03.000\nA, B\nC";
    let ass = "[Events]\nFormat: End,Start,Text\nComment: no\nDialogue: 0:00:03.00,0:00:01.50,A, B\\NC\nDialogue: 0:00:02.00,0:00:01.00,{\\b1}Zażółć gęślą";
    let expected = vec![cue(30, 60, "Zażółć gęślą"), cue(45, 90, "A, B\nC")];
    for (format, input) in [(Format::Srt, SAMPLE), (Format::Vtt, vtt), (Format::Ass, ass)] {
        assert_eq!(format.parse(input, FPS).unwrap(), expected);
    }
    assert!(supported(Path::new("example.SrT")));
    assert!(!supported(Path::new("example.mp4")));
}

#[test]
fn captions_sidecars_survive_ffprobe_and_roundtrip() {
    let d = dir("caption-files");
    let fps = Fps { num: 30000, den: 1001 };
    let expected = [cue(1, 30, "First line\nsecond, with &"), cue(60, 92, "Zażółć"), cue(144000, 145000, "Later")];
    for (format, ext, codec) in [(Format::Srt, "srt", "subrip"), (Format::Vtt, "vtt", "webvtt"), (Format::Ass, "ass", "ass")] {
        let data = format.write(&expected, fps).unwrap();
        assert_eq!(format.parse(&data, fps).unwrap(), expected);
        let path = d.join(format!("test.{ext}"));
        replace_file(&path, data.as_bytes()).unwrap();
        let mut probe = media::tool("ffprobe");
        probe.args(["-v", "error", "-count_packets", "-show_entries", "stream=codec_name,nb_read_packets", "-of", "json"]);
        media::open(&mut probe, &path);
        let out = probe.stdout(Stdio::piped()).output().unwrap();
        let info: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(info["streams"][0]["codec_name"], codec, "{info}");
        assert_eq!(info["streams"][0]["nb_read_packets"], "3", "{info}");
    }
    for format in [Format::Srt, Format::Vtt] {
        let cues = [cue(0, 30, "A < B &amp; C > D --> <b>literal</b>")];
        assert_eq!(format.parse(&format.write(&cues, FPS).unwrap(), FPS).unwrap(), cues);
    }
    clear(&d);
}

#[test]
fn captions_reject_bad_inputs_before_editing() {
    for s in [
        "",
        "broken",
        "1\n00:61:01,000 --> 00:62:01,000\nText",
        "00:00:01,500 --> 00:00:01,499\nText",
        "00:00:01,500 --> 00:00:02,000\n\n",
        "999999999999999999:00:00,999 --> 01:00:01,000\nText",
        "00:00:00,100 --> 00:00:01,000\nText\n00:00:02,000 --> 00:00:03,000\nMore",
    ] {
        assert!(Format::Srt.parse(s, FPS).is_err(), "{s}");
    }
    assert!(Format::Ass.parse("[Events]\nDialogue: bad", FPS).is_err());
    assert!(Format::Vtt.parse(SAMPLE, FPS).is_err());
    assert!(Format::Ass.write(&[cue(0, 30, "{\\pos(1,1)}")], FPS).is_err());
    assert!(Format::Srt.write(&[cue(0, 30, "text\n\nmore")], FPS).is_err());
    let mut p = Project::default();
    assert!(place(&mut p, vec![cue(0, 1, "Late")], i64::MAX, "Test").is_err());
    assert_eq!(p, Project::default());
}

#[test]
fn captions_split_merge_replace_and_guard_tracks() {
    let mut p = Project::default();
    let first = place(&mut p, Format::Srt.parse(SAMPLE, FPS).unwrap(), 10, "Sample").unwrap();
    assert_eq!(rows(&p, None), [(2, 0), (3, 0)]);
    assert_ne!(p.tracks[2].clips[0].get(Param::Y, 0.0), p.tracks[3].clips[0].get(Param::Y, 0.0));
    let right = split(&mut p, (2, 0), 50).unwrap();
    assert_eq!(words(p.clip(first).unwrap()), Some("Zażółć"));
    assert_eq!(words(p.clip(right).unwrap()), Some("gęślą"));
    assert_eq!(sidecar(&p, &rows(&p, Some(2))), [cue(40, 50, "Zażółć"), cue(50, 70, "gęślą")]);
    assert_eq!(merge(&mut p, (2, 0)), Ok(first));
    assert_eq!(words(p.clip(first).unwrap()), Some("Zażółć gęślą"));
    let list = rows(&p, None);
    shift(&mut p, &list, -40).unwrap();
    assert_eq!(p.clip(first).unwrap().start, 0);
    assert_eq!(p.tracks[3].clips[0].start, 15);
    p.tracks[3].lock = true;
    let before = p.clone();
    assert!(shift(&mut p, &list, 1).is_err());
    assert!(split(&mut p, (3, 0), 25).is_err());
    assert_eq!(replace(&mut p, &list, "A", "B"), 0);
    assert_eq!(p, before);
    p.tracks[3].lock = false;
    assert_eq!(replace(&mut p, &list, "Zażółć", "Czytaj"), 1);
    assert_eq!(words(p.clip(first).unwrap()), Some("Czytaj gęślą"));
    let id = p.id();
    p.tracks[2].clips.push(Clip::new(id, Kind::Adjust, 35, 20));
    assert!(shift(&mut p, &list, 6).is_err());
    assert!(merge(&mut p, (2, 0)).is_err());
    assert_eq!(p.clip(first).unwrap().start, 0);
    p.tracks[2].hide = true;
    p.tracks[3].clips[0].off = true;
    assert_eq!(rows(&p, None), [(2, 0)]);
    p.check().unwrap();
}

#[test]
fn captions_reading_limits_count_unicode_characters() {
    let mut tools = Tools { lines: 2, width: 4, rate: 8, ..Default::default() };
    let c = Clip::new(1, Kind::Text(TextStyle { text: "Żółć\n日本語字".into(), ..Default::default() }), 0, 30);
    assert_eq!(tools.issue(&c, FPS), None);
    tools.rate = 7;
    assert_eq!(tools.issue(&c, FPS), Some("Too fast"));
    tools.width = 3;
    assert_eq!(tools.issue(&c, FPS), Some("Long line"));
    tools.lines = 1;
    assert_eq!(tools.issue(&c, FPS), Some("Too many lines"));
}

#[test]
fn captions_drop_render_edit_save_and_undo() {
    let d = dir("caption-drop");
    let src = d.join("Sample.SRT");
    std::fs::write(&src, SAMPLE).unwrap();
    let gpu = Gpu::headless().unwrap();
    let mut ed = Editor::new(Default::default(), Renderer::new(gpu.clone()));
    ed.import(vec![src], Some(Drop { frame: 12, row: None }));
    let start = Instant::now();
    while ed.toasts.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(5));
        ed.tick();
        ed.settle();
    }
    let p = ed.p.clone();
    assert_eq!(p.tracks.len(), 4, "{:?}", ed.toasts);
    let mut visible = |frame| {
        assert!(ed.renderer.draw(&p, frame, (640, 360), true));
        ed.renderer.grab(false).read(&gpu).unwrap().chunks_exact(4).filter(|px| px[0] > 170).count()
    };
    assert_eq!(visible(41), 0);
    assert!(visible(42) > 20);
    assert_eq!(visible(102), 0);
    let path = d.join("edit.rustcut");
    p.save(&path).unwrap();
    assert_eq!(*p, Project::load(&path).unwrap());

    // Exercise the real caption list and its text field without a native window.
    let ctx = ed.ctx.clone();
    theme::apply(&ctx);
    let id = p.tracks[2].clips[0].id;
    let frame = |ed: &mut Editor, events| {
        let input = egui::RawInput { events, ..Default::default() };
        ctx.run_ui(input, |ui| {
            ui.set_width(240.0);
            show(ed, ui);
        })
        .drop_without_applying_deltas();
    };
    frame(&mut ed, vec![]);
    let pos = ctx.read_response(field_id(id)).unwrap().rect.center();
    for pressed in [true, false] {
        frame(
            &mut ed,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() },
            ],
        );
    }
    frame(&mut ed, vec![egui::Event::Text("!".into())]);
    assert_eq!(ed.head(), 42);
    assert!(words(ed.p.clip(id).unwrap()).unwrap().contains('!'));
    ed.settle();
    ed.undo();
    assert_eq!(*ed.p, *p);
    ed.undo();
    assert_eq!(*ed.p, Project::default());
    ed.redo();
    assert_eq!(*ed.p, *p);
    clear(&d);
}
