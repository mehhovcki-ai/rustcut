//! Run the installed entry point with an old-style project, synthetic picture and tone.
//! Keep this outside the crate so a regression in argument handling or process exit fails the test.
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

// Match the editor even when the portable distribution and PATH contain different builds.
fn tool(name: &str) -> Command {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let sibling = Path::new(env!("CARGO_BIN_EXE_rustcut")).with_file_name(&file);
    Command::new(if sibling.is_file() { sibling } else { file.into() })
}

fn run(c: &mut Command) -> Vec<u8> {
    let output = c.output().unwrap();
    assert!(output.status.success(), "{c:?} failed {:?}\n{}", output.status, String::from_utf8_lossy(&output.stderr));
    output.stdout
}

fn streams(movie: &Path) -> Vec<Value> {
    let data = run(tool("ffprobe").args(["-v", "error", "-show_streams", "-of", "json"]).arg(movie));
    serde_json::from_slice::<Value>(&data).unwrap()["streams"].as_array().unwrap().clone()
}

#[test]
fn render_cli_round_trip() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("rustcut-cli-{}-{now}-żółć", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let source = dir.join("gradient and tone.mp4");
    let file = dir.join("captions.rustcut");
    let movie = dir.join("one.mp4");
    let exe = env!("CARGO_BIN_EXE_rustcut");
    run(tool("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=160x90:r=30:d=1",
            "-f",
            "lavfi",
            "-i",
            "sine=440:d=1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&source));
    let clip = |id: u32, kind: Value| {
        json!({"id":id,"kind":kind,"start":0,"len":30,"src_in":0.0,"speed":1.0,
        "reverse":false,"freeze":false,"flip_h":false,"flip_v":false,"muted":false,"fade_in":0,"fade_out":0,
        "trans":null,"group":null,"params":{}})
    };
    let track = |name: &str, c: Value| json!({"kind":"Video","name":name,"mute":false,"hide":false,"lock":false,"height":56.0,"clips":[c]});
    let text = json!({"Text":{"text":"A local test","font":"","size":96.0,"color":[255,255,255,255],"bold":true,"italic":false,
        "align":0,"outline":0.0,"outline_color":[0,0,0,255],"shadow":0.0,"back":null}});
    let project = json!({"version":1,"w":160,"h":90,"fps":{"num":30,"den":1},"magnetic":true,"next_id":4,"range":null,
        "markers":[],"media":[{"id":1,"name":"Gradient","path":source,"dur":1.0,"w":160,"h":90,"fps":30.0,"video":true,"audio":true,
        "still":false,"alpha":false,"hdr":false,"matrix":"bt709","vcodec":"h264"}],
        "tracks":[track("Main",clip(2,json!({"Media":1}))),track("Captions",clip(3,text))]});
    std::fs::write(&file, project.to_string()).unwrap();
    let render = || {
        let mut c = Command::new(exe);
        c.arg("render").arg(&file).arg(&movie).args(["--encoder", "libx264", "--software-decode"]);
        c
    };
    let neighbour = dir.join("one.part.mp4");
    std::fs::write(&neighbour, b"keep me").unwrap();
    run(render().args(["--subtitle-track", "2"]));
    let info = streams(&movie);
    let stream = |kind: &str| info.iter().find(|s| s["codec_type"] == kind).unwrap();
    assert_eq!(stream("video")["nb_frames"], "30");
    assert_eq!(stream("audio")["sample_rate"], "48000");
    assert_eq!(stream("subtitle")["codec_name"], "mov_text");
    // These are commands on the public executable, not direct calls into the editor.
    let cut = dir.join("timeline.otio");
    run(Command::new(exe).arg("otio").arg(&file).arg(&cut));
    let bytes = std::fs::read(&cut).unwrap();
    let otio: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(otio["OTIO_SCHEMA"], "Timeline.1");
    assert_eq!(otio["tracks"]["children"].as_array().unwrap().len(), 2);
    assert!(!Command::new(exe).arg("otio").arg(&file).arg(&cut).output().unwrap().status.success());
    assert_eq!(std::fs::read(&cut).unwrap(), bytes);
    let qc = run(Command::new(exe).arg("qc").arg(&movie).arg("--json"));
    let report: Value = serde_json::from_slice(&qc).unwrap();
    assert_eq!(report["video"], true);
    assert_eq!(report["audio"], true);
    let black = dir.join("black.mp4");
    run(tool("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "color=black:s=160x90:r=30:d=1", "-c:v", "libx264"]).arg(&black));
    let qc = Command::new(exe).arg("qc").arg(&black).arg("--json").output().unwrap();
    assert_eq!(qc.status.code(), Some(2));
    assert_eq!(serde_json::from_slice::<Value>(&qc.stdout).unwrap()["findings"][0]["end_ms"], 1000);
    let frames = dir.join("frame%d.png");
    let sequence = || {
        let mut c = Command::new(exe);
        c.arg("sequence").arg(&file).arg(&frames).args(["--fps", "3", "--software-decode"]);
        c
    };
    assert!(!sequence().args(["--codec", "h264"]).output().unwrap().status.success());
    assert!(!frames.exists());
    run(&mut sequence());
    assert_eq!(std::fs::read_dir(&frames).unwrap().count(), 3);
    let first = frames.join("frame-00000001.png");
    let pixels = std::fs::read(&first).unwrap();
    assert!(pixels.starts_with(b"\x89PNG"));
    assert!(!sequence().output().unwrap().status.success());
    assert_eq!(std::fs::read(&first).unwrap(), pixels);
    let before = std::fs::read(&movie).unwrap();
    assert!(!render().args(["--quality", "101"]).output().unwrap().status.success());
    assert_eq!(std::fs::read(&movie).unwrap(), before);
    run(&mut render());
    assert!(streams(&movie).iter().all(|s| s["codec_type"] != "subtitle"));
    assert_eq!(std::fs::read(neighbour).unwrap(), b"keep me");
    for (codec, expected, profile) in [("prores", "prores", "Standard"), ("prores4444", "prores", "4444"), ("dnxhr", "dnxhd", "DNXHR HQ")] {
        let path = dir.join(format!("{codec}.mov"));
        // The small Windows package predating the DNxHR recipe has no dnxhd encoder.
        // Such an installation must fail cleanly and keep an existing export.
        if codec == "dnxhr" {
            let listing = run(tool("ffmpeg").args(["-hide_banner", "-encoders"]));
            if !String::from_utf8_lossy(&listing).lines().any(|line| line.split_whitespace().nth(1) == Some("dnxhd")) {
                std::fs::write(&path, b"previous export").unwrap();
                let result = Command::new(exe)
                    .arg("render")
                    .arg(&file)
                    .arg(&path)
                    .args(["--codec", codec, "--size", "320x180", "--software-decode"])
                    .output()
                    .unwrap();
                assert!(!result.status.success());
                assert_eq!(std::fs::read(path).unwrap(), b"previous export");
                continue;
            }
        }
        run(Command::new(exe).arg("render").arg(&file).arg(&path).args(["--codec", codec, "--size", "320x180", "--software-decode"]));
        let info = streams(&path);
        let v = info.iter().find(|s| s["codec_type"] == "video").unwrap();
        assert_eq!(v["codec_name"], expected);
        assert_eq!(v["profile"], profile);
        assert_eq!(v["nb_frames"], "30");
        assert!(info.iter().any(|s| s["codec_name"] == "pcm_s24le"));
    }
    std::fs::remove_dir_all(dir).unwrap();
}
