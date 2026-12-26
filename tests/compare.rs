//! Exercise the public command with temporary saved projects. No media or display required.
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn clip(id: u64, start: i64) -> Value {
    json!({
        "id": id, "kind": "Adjust", "name": format!("Shot {id}"), "start": start, "len": 10,
        "src_in": 0.0, "speed": 1.0, "reverse": false, "freeze": false, "flip_h": false, "flip_v": false,
        "muted": false, "fade_in": 0, "fade_out": 0, "params": {}
    })
}

fn track(name: &str, clips: Vec<Value>) -> Value {
    // Most tracks have no persistent ID.
    json!({"kind": "Video", "name": name, "mute": false, "hide": false, "lock": false, "height": 56, "clips": clips})
}

fn project() -> Value {
    json!({
        "version": 1, "w": 1920, "h": 1080, "fps": {"num": 30, "den": 1}, "magnetic": false, "next_id": 30,
        "markers": [], "media": [], "tracks": [track("Main", vec![clip(1, 0), clip(2, 20)]), track("Titles", vec![])]
    })
}

fn compare(a: &Value, b: &Value) -> Result<String, String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("rustcut-compare-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir(&dir).unwrap();
    let paths = [dir.join("old version.rustcut"), dir.join("new version.rustcut")];
    // A loader that relinks media would resolve both different paths in the source test to this file.
    let nearby = dir.join("shot.mp4");
    fs::write(&nearby, b"synthetic stand-in").unwrap();
    let files = [serde_json::to_vec(a).unwrap(), serde_json::to_vec_pretty(b).unwrap()];
    for (path, data) in paths.iter().zip(&files) {
        fs::write(path, data).unwrap();
    }
    let out = Command::new(env!("CARGO_BIN_EXE_rustcut")).arg("compare").args(&paths).output().unwrap();
    for (path, data) in paths.iter().zip(files) {
        assert_eq!(fs::read(path).unwrap(), data);
        fs::remove_file(path).unwrap();
    }
    assert_eq!(fs::read(&nearby).unwrap(), b"synthetic stand-in");
    fs::remove_file(nearby).unwrap();
    fs::remove_dir(dir).unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    if out.status.success() {
        assert!(stderr.is_empty(), "{stderr}");
        Ok(stdout)
    } else {
        assert_eq!(out.status.code(), Some(1), "{stderr}");
        assert!(stdout.is_empty(), "{stdout}");
        Err(stderr)
    }
}

#[test]
fn ignores_storage_order_and_editor_state() {
    let a = project();
    assert_eq!(compare(&a, &a).unwrap(), "No timeline changes.\n");
    let mut b = a.clone();
    b["tracks"][0]["clips"].as_array_mut().unwrap().reverse();
    b["tracks"][0]["height"] = json!(100);
    b["tracks"][0]["id"] = json!(31);
    b["next_id"] = json!(80);
    b["fps"] = json!({"num": 60, "den": 2});
    assert_eq!(compare(&a, &b).unwrap(), "No timeline changes.\n");
}

#[test]
fn swapped_times_are_edits_to_the_same_two_clips() {
    let a = project();
    let mut b = a.clone();
    b["tracks"][0]["clips"] = json!([clip(2, 0), clip(1, 20)]);
    let report = compare(&a, &b).unwrap();
    assert!(report.contains("Clips    0 added, 0 removed, 2 changed"), "{report}");
    assert!(report.contains("start 0 -> 20") && report.contains("start 20 -> 0"), "{report}");
}

#[test]
fn reports_each_edit_even_when_a_clip_moves_and_is_retimed() {
    let a = project();
    let mut b = a.clone();
    let mut moved = clip(1, 5);
    moved["len"] = json!(8);
    moved["src_in"] = json!(1.25);
    moved["speed"] = json!(2.0);
    moved["muted"] = json!(true);
    b["tracks"][0]["clips"] = json!([clip(3, 0)]);
    b["tracks"][1]["clips"] = json!([moved]);
    b["fps"] = json!({"num": 30000, "den": 1001});
    let report = compare(&a, &b).unwrap();
    for text in [
        "Frame rate 30/1 -> 30000/1001 fps",
        "Clips    1 added, 1 removed, 1 changed",
        "- clip #2",
        "+ clip #3",
        "~ clip #1",
        "moved to track 2",
        "start 0 -> 5",
        "length 10 -> 8",
        "source in (s) 0.0 -> 1.25",
        "speed 1.0 -> 2.0",
        "muted false -> true",
    ] {
        assert!(report.contains(text), "expected {text} in {report}");
    }
}

#[test]
fn inserting_or_reordering_tracks_does_not_move_their_clips() {
    let mut a = project();
    a["tracks"][0]["id"] = json!(19);
    let mut b = a.clone();
    b["tracks"].as_array_mut().unwrap().insert(0, track("Background", vec![]));
    let report = compare(&a, &b).unwrap();
    assert!(report.contains("Tracks    1 added, 0 removed\n") && !report.contains("~ clip"), "{report}");
    b["tracks"].as_array_mut().unwrap().swap(1, 2);
    b["tracks"][2]["name"] = json!("Camera");
    b["tracks"][2]["mute"] = json!(true);
    let report = compare(&a, &b).unwrap();
    assert!(
        report.contains("reordered") && report.contains("name \"Main\" -> \"Camera\"") && report.contains("mute false -> true"),
        "{report}"
    );
    assert!(!report.contains("~ clip"), "{report}");
}

#[test]
fn markers_keep_their_owner_duplicates_and_notes() {
    let mark = json!({"t": 5, "len": 1, "name": "Cut", "note": "Try this", "color": [16, 32, 255]});
    let mut a = project();
    a["markers"] = json!([mark, mark]);
    a["tracks"][0]["clips"][0]["marks"] = json!([mark]);
    let mut b = a.clone();
    b["markers"] = json!([mark]);
    b["tracks"][0]["clips"][0]["marks"][0]["note"] = json!("Done\nnow");
    let report = compare(&a, &b).unwrap();
    assert!(report.contains("Markers    1 added, 2 removed"), "{report}");
    assert!(report.contains("- timeline frame 5") && report.contains("+ clip #1 offset 5"), "{report}");
    assert!(report.contains(r##""Done\nnow" #1020ff"##) && !report.contains("~ clip"), "{report}");
}

#[test]
fn rejects_missing_or_ambiguous_clip_ids_with_the_bad_file_named() {
    let a = project();
    for id in [None, Some(0), Some(2), Some(u64::MAX)] {
        let mut b = a.clone();
        let c = b["tracks"][0]["clips"][0].as_object_mut().unwrap();
        c.remove("id");
        if let Some(id) = id {
            c.insert("id".into(), json!(id));
        }
        let err = compare(&a, &b).unwrap_err();
        assert!(err.contains("new version.rustcut") && err.to_lowercase().contains("id"), "{err}");
    }
}

#[test]
fn detects_replaced_sources_without_relinking_missing_media() {
    let mut a = project();
    a["media"] = json!([{
        "id": 5, "path": "missing/shot.mp4", "name": "Shot", "dur": 4.0, "w": 640, "h": 360,
        "fps": 30.0, "video": true, "audio": false, "still": false, "alpha": false,
        "hdr": false, "matrix": "", "vcodec": ""
    }]);
    a["tracks"][0]["clips"][0]["kind"] = json!({"Media": 5});
    a["tracks"][0]["clips"][0]["name"] = json!("");
    let mut b = a.clone();
    b["media"][0]["path"] = json!("elsewhere/shot.mp4");
    let report = compare(&a, &b).unwrap();
    assert!(report.contains("clip #1 \"Shot\"") && report.contains("source file changed"), "{report}");
    b["media"][0]["id"] = json!(6);
    b["tracks"][0]["clips"][0]["kind"] = json!({"Media": 6});
    assert!(compare(&a, &b).unwrap().contains("source #5 \"Shot\" -> #6 \"Shot\""));
}

#[test]
fn rejects_duplicate_track_ids_and_overlapping_clips() {
    let a = project();
    let mut b = a.clone();
    b["tracks"][0]["id"] = json!(31);
    b["tracks"][1]["id"] = json!(31);
    assert!(compare(&a, &b).unwrap_err().contains("duplicate track ID"));
    b = a.clone();
    b["tracks"][0]["clips"][1]["start"] = json!(8);
    assert!(compare(&a, &b).unwrap_err().contains("damaged"));
}
