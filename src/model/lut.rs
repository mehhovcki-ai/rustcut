//! Tables of colours from .cube files. An effect refers to one, all that use the same share it in memory, and a project
//! file has each of them once, see `Project::packed`.
use crate::model::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// `EffectKind::key` of the effect that has a table
pub const LUT: &str = "lut";

/// colours along each side, more are not made by any program we know
const MOST: usize = 65;
/// a table of that size with long numbers
const BYTES: u64 = 24 << 20;

/// The finished colours of a grid of colours.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "Packed", into = "Packed")]
pub struct Cube {
    /// made of all that is in it, so the same table always has the same one
    id: u64,
    pub name: String,
    pub side: usize,
    /// the colours that the first and the last entry stand for
    pub ends: [[f32; 3]; 2],
    /// Red, green and blue as half floats, red goes fastest. That is as exact as effects work, and what the card gets.
    pub data: Vec<[u16; 3]>,
}

/// a table as it is written
#[derive(Serialize, Deserialize)]
struct Packed {
    name: String,
    side: usize,
    ends: [[f32; 3]; 2],
    /// base64
    data: String,
}

/// What an effect says about its table. In a file that is only the number, or all of it in a set of effects that somebody saved.
#[derive(Clone, Debug)]
pub struct Lut {
    pub id: u64,
    /// None when the file it came from did not have it
    pub table: Option<Arc<Cube>>,
}

impl PartialEq for Lut {
    fn eq(&self, o: &Lut) -> bool {
        self.id == o.id && self.table.is_some() == o.table.is_some()
    }
}
impl Serialize for Lut {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.id.serialize(s)
    }
}
impl<'de> Deserialize<'de> for Lut {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Lut, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Said {
            Id(u64),
            All(Box<Cube>),
            Odd(serde::de::IgnoredAny),
        }
        Ok(match Said::deserialize(d)? {
            Said::Id(id) => Lut { id, table: None },
            Said::All(c) => Arc::new(*c).into(),
            Said::Odd(_) => Lut { id: 0, table: None },
        })
    }
}
impl From<Arc<Cube>> for Lut {
    fn from(c: Arc<Cube>) -> Lut {
        Lut { id: c.id, table: Some(c) }
    }
}

impl From<Cube> for Packed {
    fn from(c: Cube) -> Packed {
        let bytes: Vec<u8> = c.data.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        Packed { name: c.name, side: c.side, ends: c.ends, data: to_base64(&bytes) }
    }
}
impl TryFrom<Packed> for Cube {
    type Error = String;
    fn try_from(p: Packed) -> Result<Cube, String> {
        // looked at before anything is made of it, it comes from strangers
        if !(2..=MOST).contains(&p.side) || p.data.len() != (p.side.pow(3) * 6).div_ceil(3) * 4 {
            return Err(t!("this colour table is damaged").into());
        }
        let bytes = from_base64(&p.data).ok_or(t!("this colour table is damaged"))?;
        let two = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
        Cube::new(p.name, p.side, p.ends, bytes.chunks_exact(6).map(|b| [two(b), two(&b[2..]), two(&b[4..])]).collect())
    }
}

/// tables of a file, a damaged one is left out and does not take the project with it
pub(super) fn whole<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Arc<Cube>>, D::Error> {
    let all = Vec::<Packed>::deserialize(d)?;
    Ok(all.into_iter().filter_map(|p| Cube::try_from(p).ok()).map(Arc::new).collect())
}

impl Cube {
    pub fn new(name: String, side: usize, ends: [[f32; 3]; 2], data: Vec<[u16; 3]>) -> Result<Cube, String> {
        let name: String = name.chars().filter(|c| !c.is_control()).take(120).collect();
        let grows = (0..3).all(|i| ends[1][i] - ends[0][i] > 1e-4);
        if !(2..=MOST).contains(&side) || data.len() != side.pow(3) || !grows || !ends.iter().flatten().all(|v| v.abs() <= 1000.0) {
            return Err(t!("this colour table is damaged").into());
        }
        // all bits of the exponent: endless, or no number
        if data.iter().flatten().any(|v| v & 0x7c00 == 0x7c00) {
            return Err(t!("there are colours in this LUT that are no numbers").into());
        }
        let mut c = Cube { id: 0, name, side, ends, data };
        // FNV-1a. It is written into projects, so it never changes
        let ends = c.ends.iter().flatten().flat_map(|v| v.to_le_bytes());
        let all = c.name.bytes().chain(ends).chain(c.data.iter().flatten().flat_map(|v| v.to_le_bytes()));
        c.id = all.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        Ok(c)
    }

    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn named(self, name: &str) -> Cube {
        Cube::new(name.into(), self.side, self.ends, self.data).expect("it was right before")
    }

    /// leaves every colour as it is
    pub fn plain(side: usize) -> Cube {
        let at = |i: usize| half((i % side) as f32 / (side - 1) as f32);
        let data = (0..side.pow(3)).map(|i| [at(i), at(i / side), at(i / side / side)]).collect();
        Cube::new(String::new(), side, [[0.0; 3], [1.0; 3]], data).unwrap()
    }

    pub fn load(path: &Path) -> Result<Cube, String> {
        use std::io::Read;
        let mut text = vec![];
        let file = std::fs::File::open(path).map_err(|e| plain(&e))?;
        file.take(BYTES + 1).read_to_end(&mut text).map_err(|e| plain(&e))?;
        if text.len() as u64 > BYTES {
            return Err(t!("the file is too large for a LUT").into());
        }
        // old programs write names in letters of their own country
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        Cube::parse(&name, &String::from_utf8_lossy(&text))
    }

    pub fn parse(name: &str, text: &str) -> Result<Cube, String> {
        let (mut side, mut ends, mut data) = (0, [[0.0; 3], [1.0; 3]], vec![]);
        let mut video = [false; 2];
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let words: Vec<&str> = line.split('#').next().unwrap_or("").split_whitespace().take(5).collect();
            let Some(first) = words.first() else { continue };
            let odd = || tf!("line {} of this LUT makes no sense", i + 1);
            let number = |i: usize| words.get(i).and_then(|w| w.parse::<f32>().ok()).filter(|v| v.is_finite()).ok_or_else(odd);
            match *first {
                "LUT_3D_SIZE" => {
                    side = words.get(1).and_then(|w| w.parse().ok()).ok_or_else(odd)?;
                    if !(2..=MOST).contains(&side) {
                        return Err(tf!("a LUT can have 2 to {MOST} colours on each side, this one says {side}"));
                    }
                }
                "LUT_1D_SIZE" => return Err(t!("this LUT only has curves (1D), rustcut needs one with a 3D table").into()),
                "DOMAIN_MIN" => ends[0] = [number(1)?, number(2)?, number(3)?],
                "DOMAIN_MAX" => ends[1] = [number(1)?, number(2)?, number(3)?],
                "LUT_3D_INPUT_RANGE" => ends = [[number(1)?; 3], [number(2)?; 3]],
                "LUT_IN_VIDEO_RANGE" => video[0] = true,
                "LUT_OUT_VIDEO_RANGE" => video[1] = true,
                // titles, and what programs note for themselves
                w if w.starts_with(|c: char| c.is_ascii_alphabetic())
                    && number(0).is_err()
                    && !["nan", "inf"].contains(&&*w.to_lowercase()) => {}
                _ => {
                    if side == 0 {
                        return Err(t!("this is no LUT, it does not say how large its table is (LUT_3D_SIZE)").into());
                    }
                    if data.len() == side.pow(3) || words.len() != 3 {
                        return Err(odd());
                    }
                    data.push([number(0)?, number(1)?, number(2)?]);
                }
            }
        }
        if side == 0 {
            return Err(t!("this is no LUT, it does not say how large its table is (LUT_3D_SIZE)").into());
        }
        if data.len() != side.pow(3) {
            return Err(tf!("this LUT is cut off: {} of {} colours are there", data.len(), side.pow(3)));
        }
        // made for numbers from 16 to 235, ours go from 0 to 255
        let full = |v: f32| (v * 255.0 - 16.0) / 219.0;
        if video[0] {
            ends = ends.map(|e| e.map(full));
        }
        if (0..3).any(|i| ends[1][i] - ends[0][i] <= 1e-4) {
            return Err(t!("this LUT ends before it begins (DOMAIN_MIN, DOMAIN_MAX)").into());
        }
        let data = data.iter().map(|c| c.map(|v| half(if video[1] { full(v) } else { v }))).collect();
        Cube::new(name.into(), side, ends, data)
    }

    /// as a .cube file
    pub fn text(&self) -> String {
        let row = |[r, g, b]: [f32; 3]| format!("{r} {g} {b}\n");
        let title = self.name.replace('"', "'");
        let mut out = format!("TITLE \"{title}\"\nLUT_3D_SIZE {}\n", self.side);
        if self.ends != [[0.0; 3], [1.0; 3]] {
            out += &format!("DOMAIN_MIN {}DOMAIN_MAX {}", row(self.ends[0]), row(self.ends[1]));
        }
        self.data.iter().for_each(|c| out += &row(c.map(unhalf)));
        out
    }
}

/// the closest half float, too large ones become endless
pub fn half(v: f32) -> u16 {
    let sign = if v.is_sign_negative() { 0x8000 } else { 0 };
    let v = v.abs();
    sign | match v {
        _ if v.is_nan() => 0x7e00,
        // steps of 2^-24 near zero, and rounding up into the next range comes out right by itself
        _ if v < 6.103_515_6e-5 => (v * 16_777_216.0).round_ties_even() as u16,
        _ if v >= 65520.0 => 0x7c00,
        _ => {
            let bits = v.to_bits() - (112 << 23);
            let (kept, rest) = (bits >> 13, bits & 0x1fff);
            (kept + (rest > 0x1000 || (rest == 0x1000 && kept & 1 == 1)) as u32) as u16
        }
    }
}
pub fn unhalf(h: u16) -> f32 {
    let (rest, sign) = ((h & 0x7fff) as u32, if h & 0x8000 != 0 { -1.0 } else { 1.0 });
    sign * match rest {
        0..0x400 => rest as f32 / 16_777_216.0,
        0x400..0x7c00 => f32::from_bits((rest << 13) + (112 << 23)),
        0x7c00 => f32::INFINITY,
        _ => f32::NAN,
    }
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// without filling up at the end: tables have six bytes for each colour, and trails 36 for each picture
pub(super) fn to_base64(bytes: &[u8]) -> String {
    let four = |b: &[u8]| {
        let n = u32::from_be_bytes([0, b[0], b[1], b[2]]);
        [18, 12, 6, 0].map(|by| LETTERS[(n >> by) as usize & 63] as char)
    };
    bytes.chunks_exact(3).flat_map(four).collect()
}
pub(super) fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut back = [255u8; 256];
    LETTERS.iter().zip(0..).for_each(|(c, i)| back[*c as usize] = i);
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    for c in text.as_bytes().chunks_exact(4) {
        let n = c.iter().map(|c| back[*c as usize]).try_fold(0, |n, v| (v < 64).then_some(n << 6 | v as u32))?;
        out.extend_from_slice(&n.to_be_bytes()[1..]);
    }
    Some(out)
}

impl Project {
    /// As it goes into a file: with every table that some effect uses, once. Whoever writes a project writes this one, the
    /// effects themselves only know a number.
    pub fn packed(&self) -> Project {
        let effects = self.all_tracks().flat_map(|t| &t.clips).flat_map(|c| &c.effects);
        let luts: Vec<&Lut> = effects.filter_map(|e| e.lut.as_ref()).collect();
        let tables: BTreeMap<u64, Arc<Cube>> = luts.iter().filter_map(|l| Some((l.id, l.table.clone()?))).collect();
        let version = if luts.is_empty() { self.version } else { TABLES };
        let mut p = Project { version, luts: tables.into_values().collect(), ..self.clone() };
        p.media.iter_mut().for_each(|m| m.path = away::shown(&m.path));
        p
    }
    /// the other way
    pub(super) fn unpack(&mut self) {
        let all: BTreeMap<u64, Arc<Cube>> = std::mem::take(&mut self.luts).into_iter().map(|c| (c.id, c)).collect();
        self.in_all_lines(|p| {
            let effects = p.tracks.iter_mut().flat_map(|t| &mut t.clips).flat_map(|c| &mut c.effects);
            for l in effects.filter_map(|e| e.lut.as_mut()).filter(|l| l.table.is_none()) {
                l.table = all.get(&l.id).cloned();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\u{feff}# by hand\r\nTITLE \"0 1 2\"\r\nCREATOR somebody\r\nLUT_3D_SIZE 2\r\nDOMAIN_MIN -1 -1 -1\r\n\r\n\
        0 0 0 # black\r\n1 0 0\r\n0 1 0\r\n1 1 0\r\n0 0 1\r\n.5 0 1e0\r\n0 1 1\r\n-0.25 1 2\r\n";

    #[test]
    fn half_floats_are_the_closest_ones() {
        assert!((0..=u16::MAX).filter(|h| h & 0x7c00 != 0x7c00).all(|h| half(unhalf(h)) == h));
        for v in [0.1f32, 0.33333, 0.9999, 1.0, 3.7, 1e-5, 65000.0, -0.2] {
            let h = half(v);
            let off = |h: u16| (unhalf(h) - v).abs();
            assert!(off(h) <= off(h + 1) && off(h) <= off(h - 1), "{v} became {}", unhalf(h));
        }
        assert_eq!((half(f32::MAX), half(65519.0), half(0.99999)), (0x7c00, 0x7bff, half(1.0)));
    }

    #[test]
    fn a_cube_file_is_read_and_written() {
        let c = Cube::parse("a", FILE).unwrap();
        assert_eq!((c.side, c.ends), (2, [[-1.0; 3], [1.0; 3]]));
        assert_eq!([c.data[2], c.data[5], c.data[7]].map(|c| c.map(unhalf)), [[0.0, 1.0, 0.0], [0.5, 0.0, 1.0], [-0.25, 1.0, 2.0]]);
        assert_eq!(Cube::parse("a", &c.text()).unwrap(), c);
        // the same colours under another name are another LUT, or one of the names would be lost
        assert_ne!(Cube::parse("b", FILE).unwrap().id, c.id);
        // it is in projects, so it can not become another one
        assert_eq!(Cube::plain(2).id, 10_107_801_709_560_509_336);
        // for video levels: 16 is black and 235 is white, going in and coming out
        let video = Cube::plain(2).text().replace("LUT_3D", "LUT_IN_VIDEO_RANGE\nLUT_OUT_VIDEO_RANGE\nLUT_3D");
        let c = Cube::parse("", &video).unwrap();
        let at = |v: f32| (v - c.ends[0][0]) / (c.ends[1][0] - c.ends[0][0]);
        assert!((at(0.0) - 16.0 / 255.0).abs() < 1e-5 && (at(1.0) - 235.0 / 255.0).abs() < 1e-5);
        assert!((unhalf(c.data[7][0]) - 239.0 / 219.0).abs() < 1e-3);
    }

    #[test]
    fn what_is_no_lut_is_refused_in_words() {
        let with = |a: &str, b: &str| Cube::parse("", &FILE.replace(a, b)).unwrap_err();
        for (said, want) in [
            (with("SIZE 2", "SIZE 4000000000"), "2 to 65"),
            (with("SIZE 2", "SIZE 1"), "2 to 65"),
            (with("SIZE 2", "SIZE"), "line 4"),
            (with("SIZE 2", "SIZE 3"), "8 of 27"),
            (with("-0.25 1 2\r\n", ""), "7 of 8"),
            (with("-0.25 1 2", "-0.25 1 2\n0 0 0"), "line 15"),
            (with("1 1 0", "nan 1 0"), "line 10"),
            (with("1 1 0", "1 inf 0"), "line 10"),
            (with("1 1 0", "1 1"), "line 10"),
            (with("1 1 0", "0,5 1 0"), "line 10"),
            (with("1 1 0", "1e9 1 0"), "no numbers"),
            (with("MIN -1", "MIN 1"), "ends before it begins"),
            (with("MIN -1", "MIN -1e30"), "damaged"),
            (with("3D_SIZE", "1D_SIZE"), "1D"),
            (with("LUT_3D_SIZE 2", ""), "how large"),
            (Cube::parse("", "").unwrap_err(), "how large"),
            (Cube::parse("", "\u{0}\u{1}PNG").unwrap_err(), "how large"),
            (Cube::load(Path::new("/nowhere/x.cube")).unwrap_err(), "does not exist"),
        ] {
            assert!(said.contains(want), "\"{said}\" and not \"{want}\"");
        }
        // a file without an end is not read to its end
        #[cfg(target_os = "linux")]
        assert!(Cube::load(Path::new("/dev/zero")).unwrap_err().contains("too large"));
    }

    fn film(name: &str) -> (Project, Lut) {
        let table: Lut = Arc::new(Cube { ..Cube::parse(name, &Cube::plain(33).text()).unwrap() }).into();
        let mut p = Project { magnetic: false, ..Default::default() };
        for i in 0..6 {
            let mut c = Clip::new(p.id(), Kind::Adjust, i * 100, 100);
            c.add_effect(EffectKind::find(LUT).unwrap());
            c.effects[0].lut = Some(table.clone());
            p.tracks[0].clips.push(c);
        }
        (p, table)
    }

    #[test]
    fn a_project_has_every_table_once_and_loses_none() {
        let d = crate::media::tests::dir("lut");
        let f = d.join("film.rustcut");
        let (mut p, table) = film("Kodak");
        // one in a timeline that is not open counts too
        p.make_compound(&[p.tracks[0].clips[5].id].into()).unwrap();
        p.save(&f).unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert_eq!(text.matches("Kodak").count(), 1);
        assert!(text.len() < 310_000, "{}", text.len());
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["version"], 4);

        let q = Project::load(&f).unwrap();
        assert!(q.luts.is_empty());
        let all: Vec<&Lut> = q.all_tracks().flat_map(|t| &t.clips).flat_map(|c| &c.effects).filter_map(|e| e.lut.as_ref()).collect();
        assert_eq!(all.len(), 6);
        let first = all[0].table.as_ref().unwrap();
        assert!(all.iter().all(|l| Arc::ptr_eq(l.table.as_ref().unwrap(), first)) && **first == **table.table.as_ref().unwrap());

        // nobody uses it any more
        p.in_all_lines(|p| p.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| c.effects.clear()));
        p.save(&f).unwrap();
        assert!(std::fs::metadata(&f).unwrap().len() < 9_000);
        assert_eq!(Project::load(&f).unwrap().tracks, p.tracks);

        // spoiled tables and numbers that lead nowhere cost the LUT and not the project
        for (a, b) in [("\"side\":33", "\"side\":99"), ("\"side\":33", "\"side\":4000000000"), ("\"data\":\"AAAA", "\"data\":\"A*AA")] {
            assert!(text.contains(a));
            std::fs::write(&f, text.replace(a, b)).unwrap();
            let q = Project::load(&f).unwrap();
            assert!(q.tracks[0].clips[0].effects[0].lut.as_ref().unwrap().table.is_none());
            assert!(q.tracks[0].clips[0].effects_at(0.0).is_empty());
        }
        crate::media::tests::clear(&d);
    }
}
