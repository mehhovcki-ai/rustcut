use super::*;
use crate::media::tests::{clear, dir};

fn folders(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = dir(name);
    let from = root.join("card");
    let to = root.join("copies");
    fs::create_dir(&from).unwrap();
    fs::create_dir(&to).unwrap();
    (root, from, to)
}

#[test]
fn card_preserves_media_tree_and_checks_both_passes() {
    let (root, from, to) = folders("card-copy");
    fs::create_dir_all(from.join("DCIM/101 旅行")).unwrap();
    let a = "DCIM/100.MOV";
    let b = "DCIM/101 旅行/100.MOV";
    let big = vec![47; (2 << 20) + 77];
    fs::write(from.join(a), b"123456789").unwrap();
    fs::write(from.join(b), &big).unwrap();
    fs::write(from.join("notes.txt"), "stay here").unwrap();
    fs::write(from.join("notes.mp4 m4v"), "not a media extension").unwrap();
    let mut parts = [0; 2];
    let report = copy(&from, &to, &AtomicBool::new(false), |p| {
        assert_eq!(p.count, 2);
        if p.index == 2 && p.bytes > 0 && p.bytes < p.size {
            parts[p.checking as usize] += 1;
        }
    })
    .unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(parts, [2, 2]);
    assert_eq!(
        report.verified,
        [(to.canonicalize().unwrap().join(a), 0xcbf43926), (to.canonicalize().unwrap().join(b), crc32fast::hash(&big))]
    );
    for d in [&from, &to] {
        assert_eq!(fs::read(d.join(a)).unwrap(), b"123456789");
        assert_eq!(fs::read(d.join(b)).unwrap(), big);
    }
    assert!(!to.join("notes.txt").exists());
    assert!(!to.join("notes.mp4 m4v").exists());
    clear(&root);
}

#[test]
fn card_rejects_bad_roots_and_empty_media() {
    let (root, from, to) = folders("card-roots");
    let run = |a: &Path, b: &Path| copy(a, b, &AtomicBool::new(false), |_| {});
    let nested = from.join("nested");
    fs::create_dir(&nested).unwrap();
    for (a, b) in [(&to, &to), (&from, &nested), (&nested, &from), (&from, &to)] {
        assert!(run(a, b).is_err());
    }
    fs::write(from.join("empty.mp4"), b"").unwrap();
    let report = run(&from, &to).unwrap();
    assert_eq!(report.errors.len(), 1);
    assert!(report.verified.is_empty());
    assert_eq!(fs::read_dir(to).unwrap().count(), 0);
    clear(&root);
}

#[test]
fn card_never_replaces_files_even_when_they_appear_during_copy() {
    let (root, from, to) = folders("card-conflicts");
    for name in ["a.mp4", "b.mp4", "c.mp4"] {
        fs::write(from.join(name), name).unwrap();
    }
    fs::write(to.join("a.mp4"), "already here").unwrap();
    let report = copy(&from, &to, &AtomicBool::new(false), |p| {
        if p.file == Path::new("b.mp4") && p.checking && p.bytes == 0 {
            fs::write(to.join("b.mp4"), "arrived later").unwrap();
        }
    })
    .unwrap();
    assert_eq!(report.errors.len(), 2);
    assert_eq!(report.verified.len(), 1);
    assert_eq!(fs::read_to_string(to.join("a.mp4")).unwrap(), "already here");
    assert_eq!(fs::read_to_string(to.join("b.mp4")).unwrap(), "arrived later");
    assert_eq!(fs::read_to_string(to.join("c.mp4")).unwrap(), "c.mp4");
    assert_eq!(fs::read_dir(to).unwrap().count(), 3);
    clear(&root);
}

#[test]
fn card_detects_equal_length_corruption_and_source_changes() {
    let (root, from, to) = folders("card-crc");
    fs::write(from.join("a.mp4"), b"source").unwrap();
    fs::write(from.join("b.mp4"), b"short").unwrap();
    let report = copy(&from, &to, &AtomicBool::new(false), |p| {
        if p.checking && p.bytes == 0 {
            if p.index == 1 {
                let part = fs::read_dir(&to).unwrap().next().unwrap().unwrap().path();
                assert_eq!(part.extension().unwrap(), "part");
                fs::write(part, b"broken").unwrap();
            } else {
                fs::write(from.join("b.mp4"), b"longer").unwrap();
            }
        }
    })
    .unwrap();
    assert!(report.verified.is_empty());
    assert!(report.errors[0].contains("CRC32 mismatch"), "{:?}", report.errors);
    assert!(report.errors[1].contains("Original changed"));
    assert_eq!(fs::read_dir(to).unwrap().count(), 0);
    assert_eq!(fs::read(from.join("a.mp4")).unwrap(), b"source");
    clear(&root);
}

#[test]
fn card_stopping_keeps_verified_files_and_originals() {
    let (root, from, to) = folders("card-stop");
    fs::write(from.join("a.jpg"), b"first").unwrap();
    fs::write(from.join("b.jpg"), b"second").unwrap();
    let stop = AtomicBool::new(false);
    let report = copy(&from, &to, &stop, |p| {
        if p.index == 2 && p.checking {
            stop.store(true, Ordering::Relaxed);
        }
    })
    .unwrap();
    assert!(report.stopped && report.errors.is_empty());
    assert_eq!(report.verified.len(), 1);
    assert_eq!(fs::read(to.join("a.jpg")).unwrap(), b"first");
    assert_eq!(fs::read_dir(to).unwrap().count(), 1);
    assert_eq!(fs::read(from.join("b.jpg")).unwrap(), b"second");
    clear(&root);
}

#[cfg(unix)]
#[test]
fn card_skips_links_and_rejects_redirected_destinations() {
    use std::os::unix::fs::symlink;
    let (root, from, to) = folders("card-links");
    fs::create_dir(from.join("DCIM")).unwrap();
    fs::write(from.join("DCIM/a.jpg"), b"image").unwrap();
    symlink(from.join("DCIM/a.jpg"), from.join("link.jpg")).unwrap();
    symlink(&from, from.join("loop")).unwrap();
    symlink(&from, to.join("DCIM")).unwrap();
    let report = copy(&from, &to, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(report.errors.len(), 1);
    assert!(report.verified.is_empty());
    assert!(!from.join("a.jpg").exists());
    assert!(!to.join("link.jpg").exists());
    assert!(copy(&from, &to.join("DCIM"), &AtomicBool::new(false), |_| {}).is_err());
    clear(&root);
}
