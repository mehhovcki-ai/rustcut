//! The file of a template: a tar with a project, its media and pictures for its card. It comes from strangers, so every name in it
//! has to be one that is written here, or all of it is refused.
mod music;
mod ready;

use crate::media::{cache_dir, ffmpeg};
use crate::model::*;
use crate::render::{Gpu, Renderer};
use eframe::egui::IconData;
use eframe::icon_data::{IconDataExt, from_png_bytes};
pub use ready::{READY, Ready};
use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

pub const ENDING: &str = "rustcut-template";
const PROJECT: &str = "project.rustcut";
const PICTURE: &str = "picture.png";
/// all of the video in small pictures, for a card that moves
const MOVING: &str = "moving.jpg";
const MEDIA: &str = "media/";
/// how many of those are in a row, how many there are at most and in a second, and the longer side of one
pub const COLUMNS: usize = 8;
const MOST_MOVES: usize = 96;
const RATE: f64 = 8.0;
const SMALL: u32 = 200;
/// longest side of the picture on its card
const SIDE: u32 = 480;
/// More than anybody makes. A project file is a megabyte when it is a long one, its LUTs add a few.
const MOST_FILES: usize = 1000;
const MOST_TEXT: u64 = 64 << 20;
const MOST_PICTURE: u64 = 4 << 20;
/// what fits into the field for the size
const MOST_SIZE: u64 = (1 << 33) - 1;
const BLOCK: u64 = 512;

/// Endings that a file in a template can have. It keeps its own because ffmpeg looks at it, and Windows starts programs by theirs.
const KNOWN: &str = " mp4 m4v mov mkv webm avi gif ts mts m2ts flv wmv asf 3gp 3g2 mpg mpeg vob mxf ogv dv \
    mp3 m4a aac flac ogg oga opus wma aif aiff wav mka ac3 caf wv \
    jpg jpeg png apng webp bmp tif tiff tga avif heic heif ";

/// a template as it is on the disk, nothing of it is unpacked
pub struct Template {
    pub path: PathBuf,
    pub name: String,
    pub project: Project,
    pub picture: Option<IconData>,
    media: Vec<Entry>,
}

#[derive(Clone, PartialEq, Debug)]
struct Entry {
    name: String,
    at: u64,
    size: u64,
}

pub fn is_template(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ENDING))
}

fn damaged() -> String {
    t!("this template is damaged").into()
}

/// one of the names that are written here, and no other
fn ours(name: &str) -> bool {
    let media = |n: &str| {
        n.split_once('.').is_some_and(|(n, end)| {
            (1..=6).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()) && !end.contains(' ') && KNOWN.contains(&format!(" {end} "))
        })
    };
    [PROJECT, PICTURE, MOVING].contains(&name) || name.strip_prefix(MEDIA).is_some_and(media)
}

fn sum(head: &[u8; 512]) -> u64 {
    // the field of the sum itself counts as spaces
    head.iter().enumerate().map(|(i, b)| if (148..156).contains(&i) { 32 } else { *b as u64 }).sum()
}

fn head(name: &str, size: u64) -> [u8; 512] {
    let mut h = [0u8; 512];
    let mut put = |at: usize, text: &str| h[at..at + text.len()].copy_from_slice(text.as_bytes());
    put(0, name);
    put(100, "0000644\0");
    put(108, "0000000\0");
    put(116, "0000000\0");
    put(124, &format!("{size:011o}\0"));
    put(136, "00000000000\0");
    put(156, "0");
    put(257, "ustar\x0000");
    let sum = sum(&h);
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h
}

/// All files in it. Anything that is not as `write` makes it is an error: a folder, a link, a longer name, a size beyond the end.
fn entries(f: &mut File) -> Option<Vec<Entry>> {
    let end = f.metadata().ok()?.len();
    let (mut at, mut all, mut names) = (0, vec![], BTreeSet::new());
    loop {
        let mut h = [0u8; 512];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut h).ok()?;
        if h == [0; 512] {
            return Some(all);
        }
        let field = |from: usize, to: usize| std::str::from_utf8(h[from..to].split(|b| *b == 0).next()?).ok();
        let number = |from, to| field(from, to).and_then(|t| u64::from_str_radix(t.trim(), 8).ok());
        let plain = &h[257..262] == b"ustar" && h[156] == b'0' && h[157] == 0 && h[345] == 0 && number(148, 156)? == sum(&h);
        let (name, size) = (field(0, 100)?.to_string(), number(124, 136)?);
        at += BLOCK;
        if !plain || !ours(&name) || size > end - at.min(end) || all.len() >= MOST_FILES || !names.insert(name.clone()) {
            return None;
        }
        all.push(Entry { name, at, size });
        at += size.next_multiple_of(BLOCK);
    }
}

enum What {
    Bytes(Vec<u8>),
    File(PathBuf),
}

fn write(to: &Path, all: &[(String, What)]) -> Result<(), String> {
    let part = to.with_extension("part");
    let bad = |e: std::io::Error| tf!("could not save {}: {}", to.display(), plain(&e));
    let make = || {
        let mut out = File::create(&part).map_err(bad)?;
        for (name, what) in all {
            let size = match what {
                What::Bytes(b) => {
                    out.write_all(&head(name, b.len() as u64)).and_then(|_| out.write_all(b)).map_err(bad)?;
                    b.len() as u64
                }
                What::File(path) => {
                    let gone = |e: std::io::Error| tf!("could not open {}: {}", path.display(), plain(&e));
                    let from = File::open(path).map_err(gone)?;
                    let size = from.metadata().map_err(gone)?.len();
                    if size > MOST_SIZE {
                        return Err(tf!("{} is larger than 8 GB, that is too much for a template", path.display()));
                    }
                    out.write_all(&head(name, size)).map_err(bad)?;
                    if std::io::copy(&mut from.take(size), &mut out).map_err(bad)? != size {
                        return Err(tf!("{} has changed meanwhile, try it again", path.display()));
                    }
                    size
                }
            };
            out.write_all(&vec![0; (size.next_multiple_of(BLOCK) - size) as usize]).map_err(bad)?;
        }
        out.write_all(&[0; 2 * BLOCK as usize]).and_then(|_| out.sync_all()).map_err(bad)?;
        std::fs::rename(&part, to).map_err(bad)
    };
    let r = make();
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    r
}

/// as large as a project is when its longer side is this
fn small(p: &Project, side: u32) -> [u32; 2] {
    let k = (side as f32 / p.w.max(p.h) as f32).min(1.0);
    [p.w, p.h].map(|x| ((x as f32 * k) as u32 / 2 * 2).max(2))
}

/// a picture of a project at a frame, at most this long
fn picture(r: &mut Renderer, p: &Project, frame: i64, side: u32) -> Result<IconData, String> {
    let [width, height] = small(p, side);
    r.draw(p, frame, (width, height), true);
    let rgba = r.grab(false).read(&r.gpu)?;
    Ok(IconData { rgba, width, height })
}

/// What is seen where a picture is still missing: a colour, and which one it is.
fn stand_in(r: &mut Renderer, n: usize, w: u32, h: u32) -> Result<IconData, String> {
    // stays English, these are looked up
    const COLOURS: [&str; 5] = ["Ocean", "Sunset", "Mint", "Candy", "Lava"];
    let mut p = Project { w: w.max(16), h: h.max(16), ..Default::default() };
    let ground = MATERIAL_PRESETS.iter().find(|m| m.name == COLOURS[n % COLOURS.len()]).expect("it is in the table");
    p.tracks[0].clips.push(Clip { id: 1, ..ground.clip(p.fps, 1) });
    let size = 460.0 * (w as f32 / h as f32).min(1.0);
    let number = TextStyle { text: (n + 1).to_string(), size, color: [255, 255, 255, 230], ..Default::default() };
    p.next_id = 3;
    p.place_above(Clip::new(2, Kind::Text(number), 0, 1));
    picture(r, &p, 0, 640)
}

/// how many small pictures there are of a project
pub fn moves(p: &Project) -> usize {
    ((p.fps.secs(p.duration()) * RATE).round() as usize).clamp(1, MOST_MOVES)
}

/// all of a project in small pictures, in one large one
fn moving(r: &mut Renderer, p: &Project) -> Result<Vec<u8>, String> {
    let (n, [w, h]) = (moves(p), small(p, SMALL).map(|x| x as usize));
    let (wide, high) = (w * COLUMNS.min(n), h * n.div_ceil(COLUMNS));
    let mut all = vec![0u8; wide * high * 4];
    for i in 0..n {
        let one = picture(r, p, p.duration() * i as i64 / n as i64, SMALL)?;
        let (x, y) = (i % COLUMNS * w, i / COLUMNS * h);
        for (row, line) in one.rgba.chunks_exact(w * 4).enumerate() {
            let at = ((y + row) * wide + x) * 4;
            all[at..at + w * 4].copy_from_slice(line);
        }
    }
    let mut c = ffmpeg();
    c.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{wide}x{high}"), "-i", "pipe:0", "-frames:v", "1"]);
    c.args(["-q:v", "4", "-f", "mjpeg", "pipe:1"]).stdin(Stdio::piped()).stdout(Stdio::piped());
    let bad = |e: std::io::Error| e.to_string();
    let mut child = c.spawn().map_err(bad)?;
    child.stdin.take().expect("it is piped").write_all(&all).map_err(bad)?;
    Ok(child.wait_with_output().map_err(bad)?.stdout)
}

/// Write `p` as a template. `chosen` are the clips others can change, `frame` is shown on its card. Waits for all of it.
pub fn save(p: &Project, chosen: &BTreeSet<Id>, frame: i64, to: &Path, gpu: Gpu) -> Result<(), String> {
    let mut r = Renderer::new(gpu);
    let (made, stands) = p.as_template(chosen);
    let mut shown = p.clone();
    shown.open_line(shown.main_line());
    let pictures = [picture(&mut r, &shown, frame, SIDE)?.to_png_bytes()?, moving(&mut r, &shown)?];
    let mut bytes = HashMap::new();
    for (n, id) in stands.into_iter().enumerate() {
        bytes.insert(id, ("png", stand_in_for(&mut r, &made, n, id)?));
    }
    pack(made, bytes, pictures, to)
}

fn stand_in_for(r: &mut Renderer, p: &Project, n: usize, id: Id) -> Result<Vec<u8>, String> {
    let (w, h) = p.media(id).map_or((640, 360), |m| (m.w, m.h));
    stand_in(r, n, w, h)?.to_png_bytes()
}

/// `bytes` has the files that are on no disk, each with its ending
fn pack(mut p: Project, mut bytes: HashMap<Id, (&str, Vec<u8>)>, pictures: [Vec<u8>; 2], to: &Path) -> Result<(), String> {
    let [picture, moving] = pictures;
    let mut files = vec![(String::new(), What::Bytes(vec![])), (PICTURE.into(), What::Bytes(picture))];
    if !moving.is_empty() {
        files.push((MOVING.into(), What::Bytes(moving)));
    }
    for (i, m) in p.media.iter_mut().filter(|m| !m.is_line()).enumerate() {
        let (ending, what) = match bytes.remove(&m.id) {
            Some((ending, b)) => (ending.into(), What::Bytes(b)),
            None => (m.path.extension().unwrap_or_default().to_string_lossy().to_lowercase(), What::File(m.path.clone())),
        };
        let name = format!("{MEDIA}{}.{ending}", i + 1);
        if !ours(&name) {
            return Err(tf!("{} can not go into a template, rustcut does not know this kind of file", m.name));
        }
        m.path = name.clone().into();
        files.push((name, what));
    }
    files[0] = (PROJECT.into(), What::Bytes(p.text()?.into_bytes()));
    if files.len() > MOST_FILES {
        return Err(tf!("a template can have {} files, not more", MOST_FILES));
    }
    write(to, &files)
}

impl Ready {
    /// Its file, like that of any other template. It is made when somebody wants it for the first time, and kept in the cache.
    pub fn file(&self, gpu: Gpu) -> Result<PathBuf, String> {
        static ONE: Mutex<()> = Mutex::new(());
        // change this when the music or the pictures in the slots change, the rest is seen in the project
        const EDITION: u32 = 1;
        let (p, stands, song) = self.project();
        let mut h = DefaultHasher::new();
        (EDITION, serde_json::to_string(&p).map_err(|e| e.to_string())?).hash(&mut h);
        let dir = cache_dir().join("templates");
        let to = dir.join(format!("{}-{:016x}.{ENDING}", self.key, h.finish()));
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if to.exists() {
            return Ok(to);
        }
        std::fs::create_dir_all(&dir).map_err(|e| tf!("could not write to {}: {}", dir.display(), plain(&e)))?;
        for old in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| is_template(p)) {
            if old.file_name().is_some_and(|n| n.to_string_lossy().starts_with(self.key)) {
                let _ = std::fs::remove_file(old);
            }
        }
        let mut r = Renderer::new(gpu);
        let mut bytes = HashMap::from([(song, ("wav", self.song.wav()))]);
        for (n, id) in stands.into_iter().enumerate() {
            bytes.insert(id, ("png", stand_in_for(&mut r, &p, n, id)?));
        }
        // it has to be on the disk before it can be looked at
        pack(p.clone(), bytes, [vec![], vec![]], &to)?;
        let whole = Template::look(&to)?;
        let hall = dir.join(format!("{}-{}", self.key, std::process::id()));
        let mut made = || {
            let q = whole.unpack(&hall)?;
            let pictures = [picture(&mut r, &q, self.frame(&q), SIDE)?.to_png_bytes()?, moving(&mut r, &q)?];
            pack(q, HashMap::new(), pictures, &to)
        };
        let made = made();
        drop(r);
        let _ = std::fs::remove_dir_all(&hall);
        if made.is_err() {
            let _ = std::fs::remove_file(&to);
        }
        made.map(|_| to)
    }
}

/// The small pictures of a template, `COLUMNS` in a row. None when it has none, or when they are not as we make them.
pub fn moving_pictures(path: &Path) -> Option<IconData> {
    let mut f = File::open(path).ok()?;
    let e = entries(&mut f)?.into_iter().find(|e| e.name == MOVING && e.size <= MOST_PICTURE)?;
    let mut jpeg = vec![0; e.size as usize];
    f.seek(SeekFrom::Start(e.at)).ok()?;
    f.read_exact(&mut jpeg).ok()?;
    let p = Template::look(path).ok()?.project;
    let (n, [w, h]) = (moves(&p), small(&p, SMALL).map(|x| x as usize));
    let (width, height) = (w * COLUMNS.min(n), h * n.div_ceil(COLUMNS));
    let set = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA).set_max_width(width).set_max_height(height);
    let rgba = JpegDecoder::new_with_options(ZCursor::new(&jpeg), set).decode().ok()?;
    (rgba.len() == width * height * 4).then_some(IconData { rgba, width: width as u32, height: height as u32 })
}

impl Template {
    /// what a file has in it, for its card. Nothing is unpacked
    pub fn look(path: &Path) -> Result<Template, String> {
        let mut f = File::open(path).map_err(|e| tf!("could not open {}: {}", path.display(), plain(&e)))?;
        let mut all = entries(&mut f).ok_or_else(damaged)?;
        let mut take = |name: &str, most: u64| -> Option<Vec<u8>> {
            let e = all.remove(all.iter().position(|e| e.name == name)?);
            let mut out = vec![0; (e.size <= most).then_some(e.size)? as usize];
            f.seek(SeekFrom::Start(e.at)).ok()?;
            f.read_exact(&mut out).ok()?;
            Some(out)
        };
        let text = take(PROJECT, MOST_TEXT).and_then(|t| String::from_utf8(t).ok()).ok_or_else(damaged)?;
        let picture = take(PICTURE, MOST_PICTURE).and_then(|p| {
            // its size stands at the start, look at that before anybody makes room for it
            let side = |at: usize| Some(u32::from_be_bytes(p.get(at..at + 4)?.try_into().ok()?));
            let small = p.starts_with(b"\x89PNG") && (1..=2 * SIDE).contains(&side(16)?) && (1..=2 * SIDE).contains(&side(20)?);
            small.then(|| from_png_bytes(&p).ok())?
        });
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let project = Project::read(&text, &name)?;
        let here = |m: &Media| m.is_line() || m.path.to_str().is_some_and(|p| all.iter().any(|e| e.name == p));
        if !project.media.iter().all(here) {
            return Err(damaged());
        }
        Ok(Template { path: path.into(), name: name.into_owned(), project, picture, media: all })
    }

    /// Its project, with its files in a new folder in `into`. When something goes wrong nothing of it is left.
    pub fn unpack(&self, into: &Path) -> Result<Project, String> {
        let bad = |e: std::io::Error| tf!("could not write to {}: {}", into.display(), plain(&e));
        let mut p = self.project.clone();
        let used: BTreeSet<PathBuf> = p.media.iter().filter(|m| !m.is_line()).map(|m| m.path.clone()).collect();
        if used.is_empty() {
            return Ok(p);
        }
        std::fs::create_dir_all(into).map_err(bad)?;
        let name = &self.name;
        let mut names = (1..10_000).map(|i| into.join(if i == 1 { name.clone() } else { format!("{name} {i}") }));
        let dir = names.find_map(|d| match std::fs::create_dir(&d) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
            r => Some(r.map(|_| d)),
        });
        let dir = dir.ok_or_else(damaged)?.map_err(bad)?;
        let bring = || -> Result<(), String> {
            let mut f = File::open(&self.path).map_err(|e| tf!("could not open {}: {}", self.path.display(), plain(&e)))?;
            for e in self.media.iter().filter(|e| used.contains(Path::new(&e.name))) {
                f.seek(SeekFrom::Start(e.at)).map_err(bad)?;
                let to = e.name.strip_prefix(MEDIA).ok_or_else(damaged)?;
                let mut out = File::create_new(dir.join(to)).map_err(bad)?;
                if std::io::copy(&mut (&f).take(e.size), &mut out).map_err(bad)? != e.size {
                    return Err(damaged());
                }
            }
            Ok(())
        };
        if let Err(e) = bring() {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        for m in p.media.iter_mut().filter(|m| !m.is_line()) {
            m.path = dir.join(m.path.file_name().ok_or_else(damaged)?);
        }
        Ok(p)
    }
}

#[cfg(test)]
mod tests;
