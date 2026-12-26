//! A folder with a picture for every frame, and pictures one can see through.
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The name for ffmpeg with the place of the number in it: "My video_000001.png" comes first. `target` is what the folder will be called.
pub(super) fn pattern(folder: &Path, target: &Path) -> PathBuf {
    // a % in a name would be taken for the number
    let plain = |p: &Path| p.to_string_lossy().replace('%', "%%");
    let name = plain(Path::new(target.file_name().unwrap_or_default()));
    PathBuf::from(plain(folder)).join(format!("{}_%06d.png", name.strip_suffix(" pictures").unwrap_or(&name)))
}

/// Are all of them there, to their last byte? ffmpeg does not say so when the disk was full at the end of one.
pub(super) fn check(folder: &Path, count: i64) -> Result<(), String> {
    let whole = |p: PathBuf| {
        let mut end = [0; 8];
        let mut f = std::fs::File::open(p)?;
        f.seek(SeekFrom::End(-8))?;
        f.read_exact(&mut end)?;
        Ok::<_, std::io::Error>(&end[..4] == b"IEND")
    };
    let all = std::fs::read_dir(folder).map_err(|e| crate::model::plain(&e))?;
    let good = all.flatten().filter(|e| whole(e.path()).unwrap_or(false)).count() as i64;
    if good == count { Ok(()) } else { Err(format!("only {good} of {count} pictures could be written. Is the disk full?")) }
}

/// The renderer has colours multiplied with their alpha, files have them as they are.
pub(super) fn straight(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a != 0 && a != 255 {
            px[..3].iter_mut().for_each(|c| *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8);
        }
    }
}
