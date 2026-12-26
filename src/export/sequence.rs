use super::{CANCELLED, Progress};
use crate::model::plain;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// Let image2 see only our pattern. Even a parent called "take %03d" is a literal path.
pub(super) fn output(c: &mut Command, folder: &Path) -> &'static Path {
    c.current_dir(folder).args(["-c:v", "png", "-pix_fmt", "rgb24", "-fps_mode", "passthrough", "-f", "image2", "-start_number", "1"]);
    Path::new("frame-%08d.png")
}

fn available(path: &Path) -> Result<(), String> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("could not check {}: {}", path.display(), plain(&e))),
        Ok(_) => Err(format!("{} is already there. Choose a new folder name for the PNG sequence.", path.display())),
    }
}

/// A sequence is one delivery. Publish it only when every frame has arrived, and never merge it into an existing folder.
pub(super) fn write(path: &Path, prog: &Progress, render: impl FnOnce(&Path) -> Result<(), String>) -> Result<PathBuf, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if path.file_name().is_none() {
        return Err("give the PNG sequence a new folder name".into());
    }
    available(path)?;
    let failed = |e: std::io::Error| format!("could not write {}: {}", path.display(), plain(&e));
    let builder = &mut fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(builder, 0o700);
    let folder = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = path.with_file_name(format!(".rustcut-frames-{}-{n}", std::process::id()));
        match builder.create(&folder) {
            Ok(()) => break folder,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(failed(e)),
        }
    };
    let finish = || {
        *prog.encoder.lock().unwrap() = "PNG".into();
        render(&folder)?;
        *prog.stage.lock().unwrap() = "Checking the pictures";
        let count = prog.total.load(Ordering::Relaxed);
        for n in 1..=count {
            if prog.stop.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            let frame = folder.join(format!("frame-{n:08}.png"));
            if !frame.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
                return Err(format!("picture {n} of {count} was not written"));
            }
        }
        if fs::read_dir(&folder).map_err(failed)?.count() as i64 != count {
            return Err("the number of pictures does not match the export range".into());
        }
        available(path)?;
        if prog.stop.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        // A Unix rename may silently replace an empty directory that appeared
        // since the last check. Reserve the name first. Windows already refuses it.
        #[cfg(unix)]
        fs::create_dir(path).map_err(failed)?;
        if let Err(e) = fs::rename(&folder, path) {
            #[cfg(unix)]
            let _ = fs::remove_dir(path);
            return Err(failed(e));
        }
        Ok(path.to_owned())
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(finish))
        .unwrap_or_else(|_| Err("rustcut hit a bug while exporting the PNG sequence".into()));
    if let Err(e) = &result
        && let Err(why) = fs::remove_dir_all(&folder)
    {
        return Err(format!("{e}. Could not remove {}: {}", folder.display(), plain(&why)));
    }
    result
}

#[test]
fn no_partial_sequence_on_cancel_failure_or_a_late_conflict() {
    let d = crate::media::tests::dir("png-sequence-stop");
    let out = d.join("take");
    let prog = Progress::default();
    prog.total.store(2, Ordering::Relaxed);
    let frame = |folder: &Path| fs::write(folder.join("frame-00000001.png"), "one").unwrap();
    let cancelled = write(&out, &prog, |folder| {
        frame(folder);
        prog.stop.store(true, Ordering::Relaxed);
        Ok(())
    });
    assert_eq!(cancelled.unwrap_err(), CANCELLED);
    prog.stop.store(false, Ordering::Relaxed);
    assert!(
        write(&out, &prog, |folder| {
            frame(folder);
            Ok(())
        })
        .unwrap_err()
        .contains("picture 2")
    );
    assert_eq!(fs::read_dir(&d).unwrap().count(), 0);
    prog.total.store(1, Ordering::Relaxed);
    assert!(
        write(&out, &prog, |folder| {
            frame(folder);
            fs::write(&out, "mine").unwrap();
            Ok(())
        })
        .is_err()
    );
    assert_eq!(fs::read(&out).unwrap(), b"mine");
    assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
    fs::remove_dir_all(d).unwrap();
}
