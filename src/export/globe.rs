//! Tells players that a finished mp4 is a 360° video. Our ffmpeg can only copy such notes from another file, so these are ours:
//! https://github.com/google/spatial-media/blob/master/docs/spherical-video-v2-rfc.md, `st3d` and `sv3d` in the description of the
//! picture, and for older players the note of version 1 next to it, which is a piece of XML.
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// for the note of version 1
const NOTE: [u8; 16] = [0xff, 0xcc, 0x82, 0x63, 0xf8, 0x55, 0x4a, 0x93, 0x88, 0x14, 0x58, 0x7a, 0x02, 0x52, 0x1f, 0xdd];
const XML: &str = "<?xml version=\"1.0\"?><rdf:SphericalVideo xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" \
xmlns:GSpherical=\"http://ns.google.com/videos/1.0/spherical/\"><GSpherical:Spherical>true</GSpherical:Spherical>\
<GSpherical:Stitched>true</GSpherical:Stitched><GSpherical:StitchingSoftware>rustcut</GSpherical:StitchingSoftware>\
<GSpherical:ProjectionType>equirectangular</GSpherical:ProjectionType></rdf:SphericalVideo>";

fn boxed(kind: &[u8; 4], of: &[&[u8]]) -> Vec<u8> {
    let of = of.concat();
    [&(of.len() as u32 + 8).to_be_bytes()[..], kind, &of].concat()
}

/// the picture has one eye, and everything around is on it with the poles above and below
fn around() -> Vec<u8> {
    // version and flags
    const FULL: &[u8] = &[0; 4];
    let head = boxed(b"svhd", &[FULL, b"rustcut\0"]);
    let pose = boxed(b"prhd", &[FULL, &[0; 12]]);
    let whole = boxed(b"equi", &[FULL, &[0; 16]]);
    [boxed(b"st3d", &[FULL, &[0]]), boxed(b"sv3d", &[&head, &boxed(b"proj", &[&pose, &whole])])].concat()
}

/// Place, length and name of the boxes between two places. None when they do not fit into each other.
fn boxes(b: &[u8], mut at: usize, end: usize) -> Option<Vec<(usize, usize, [u8; 4])>> {
    let mut out = vec![];
    while at < end {
        let head = b.get(at..at + 8)?;
        let long = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        if long < 8 || at + long > end {
            return None;
        }
        out.push((at, long, head[4..].try_into().ok()?));
        at += long;
    }
    Some(out)
}

/// `moov` with the notes in it. None when there is no picture in it as we know them.
fn marked(moov: &[u8]) -> Option<Vec<u8>> {
    let inside = |of: (usize, usize), skip: usize, name: &[u8; 4]| {
        let all = boxes(moov, of.0 + skip, of.0 + of.1)?;
        all.into_iter().find(|b| &b.2 == name).map(|b| (b.0, b.1))
    };
    for (at, long, _) in boxes(moov, 8, moov.len())?.into_iter().filter(|b| &b.2 == b"trak") {
        let trak = (at, long);
        let mdia = inside(trak, 8, b"mdia")?;
        let hdlr = inside(mdia, 8, b"hdlr")?;
        if moov.get(hdlr.0 + 16..hdlr.0 + 20)? != b"vide" {
            continue;
        }
        let minf = inside(mdia, 8, b"minf")?;
        let stbl = inside(minf, 8, b"stbl")?;
        let stsd = inside(stbl, 8, b"stsd")?;
        // version, flags and how many there are
        let entry = *boxes(moov, stsd.0 + 16, stsd.0 + stsd.1)?.first()?;
        // what every picture has before its own boxes begin
        let parts = boxes(moov, entry.0 + 86, entry.0 + entry.1)?;
        let place = parts.iter().find(|b| [b"pasp", b"clap", b"colr", b"btrt"].contains(&&b.2)).map_or(entry.0 + entry.1, |b| b.0);
        let (note, xml) = (around(), boxed(b"uuid", &[&NOTE, XML.as_bytes()]));
        let mut out = [&moov[..place], &note, &moov[place..at + long], &xml, &moov[at + long..]].concat();
        let mut grow = |at: usize, by: usize| {
            let long = u32::from_be_bytes(out[at..at + 4].try_into().unwrap()) + by as u32;
            out[at..at + 4].copy_from_slice(&long.to_be_bytes());
        };
        [entry.0, stsd.0, stbl.0, minf.0, mdia.0].into_iter().for_each(|at| grow(at, note.len()));
        [at, 0].into_iter().for_each(|at| grow(at, note.len() + xml.len()));
        return Some(out);
    }
    None
}

/// The description of the file has to come last in it, then nothing else moves.
pub(super) fn mark(file: &Path) -> Result<(), String> {
    let wrong = || "this is no mp4 with a picture".to_string();
    let io = |e: std::io::Error| crate::model::plain(&e);
    let mut f = OpenOptions::new().read(true).write(true).open(file).map_err(io)?;
    let end = f.metadata().map_err(io)?.len();
    let mut at = 0;
    loop {
        if at + 8 > end {
            return Err(wrong());
        }
        let mut head = [0; 16];
        f.seek(SeekFrom::Start(at)).map_err(io)?;
        f.read_exact(&mut head[..8]).map_err(io)?;
        let mut long = u32::from_be_bytes(head[..4].try_into().unwrap()) as u64;
        if long == 1 {
            f.read_exact(&mut head[8..]).map_err(io)?;
            long = u64::from_be_bytes(head[8..].try_into().unwrap());
        }
        if &head[4..8] == b"moov" {
            // an hour has a few MB of it
            if at + long != end || long > 1 << 30 {
                return Err(wrong());
            }
            break;
        }
        at = at.checked_add(long).filter(|_| long >= 8).ok_or_else(wrong)?;
    }
    let mut moov = vec![0; (end - at) as usize];
    f.seek(SeekFrom::Start(at)).map_err(io)?;
    f.read_exact(&mut moov).map_err(io)?;
    let new = marked(&moov).ok_or_else(wrong)?;
    f.seek(SeekFrom::Start(at)).map_err(io)?;
    f.write_all(&new).map_err(|e| {
        // The disk is full. Without its description nobody can open the video, so the old one goes back, it had room
        _ = f.seek(SeekFrom::Start(at)).and_then(|_| f.write_all(&moov)).and_then(|_| f.set_len(end));
        io(e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_are_as_the_specification_says() {
        let b = around();
        // st3d: 8 + 4 + 1, sv3d: 8 + svhd 8 + 4 + 8 + proj 8 + prhd 8 + 4 + 12 + equi 8 + 4 + 16
        let all = boxes(&b, 0, b.len()).unwrap();
        assert_eq!(all, [(0, 13, *b"st3d"), (13, 88, *b"sv3d")]);
        assert_eq!(boxes(&b, 21, b.len()).unwrap(), [(21, 20, *b"svhd"), (41, 60, *b"proj")]);
        assert_eq!(boxes(&b, 49, b.len()).unwrap(), [(49, 24, *b"prhd"), (73, 28, *b"equi")]);
        assert_eq!(NOTE.map(|b| format!("{b:02x}")).concat(), "ffcc8263f8554a938814587a02521fdd");
    }

    #[test]
    fn a_damaged_file_is_left_alone() {
        let d = crate::media::tests::dir("globe_damaged");
        let f = d.join("a.mp4");
        let moov = boxed(b"moov", &[&boxed(b"trak", &[&boxed(b"mdia", &[&[0, 0, 0, 200], b"hdlr"])])]);
        for bytes in [vec![], b"hello, this is text".to_vec(), moov, boxed(b"mdat", &[&[7; 90]]), vec![0; 64], vec![255; 64]] {
            std::fs::write(&f, &bytes).unwrap();
            assert!(mark(&f).is_err());
            assert_eq!(std::fs::read(&f).unwrap(), bytes);
        }
        crate::media::tests::clear(&d);
    }
}
