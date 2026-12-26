//! Tries what this computer can do for real: every decoder and encoder on the graphics card, a short playback and a
//! short export. For the page in the settings and `rustcut check`. The report names no person, file or folder.
use crate::audio::Bank;
use crate::export::{self, Format, Progress, Settings, encoder_name};
use crate::lock::Mutex;
use crate::media::{card_reads, ffmpeg, lacks, open, probe, within};
use crate::model::*;
use crate::render::{Gpu, Renderer, loses_two_channels};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Good,
    /// for another kind of graphics card, nothing to worry about
    NotHere,
    Bad,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub what: String,
    pub state: State,
    /// in plain words
    pub result: String,
    /// what ffmpeg said, for a bug report
    pub said: String,
}

#[derive(Default)]
pub struct Report {
    /// version, system, graphics cards
    pub about: Vec<String>,
    pub groups: Vec<(&'static str, Vec<Line>)>,
    /// what is being tried, None at the end
    pub now: Option<String>,
    /// part of the pictures of a plain video that came in time, and how many with titles and effects can be drawn in a second
    plays: Option<f64>,
    draws: Option<f64>,
    /// there is no ffmpeg, so nothing else was tried
    lacks: Option<String>,
    /// what works on the graphics card
    reads: bool,
    writes: bool,
    /// kinds of video that come back from it with wrong pictures, asked for as while editing
    wrong: Vec<&'static str>,
}

pub type Shared = Arc<Mutex<Report>>;

const RATE: i64 = 60;
const FRAMES: i64 = 180;
/// a driver that hangs would keep people waiting, a slow computer without a card needs more than a minute for some
const LIMIT: Duration = Duration::from_secs(120);

/// Runs to the end on the calling thread, `shared` can be read all the time.
pub fn run(gpu: &Gpu, shared: &Shared, stop: &AtomicBool, news: &dyn Fn()) {
    let dir = std::env::temp_dir().join(format!("rustcut-check-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let begin = |what: &str| {
        shared.lock().unwrap().now = Some(what.into());
        news();
        !stop.load(Ordering::Relaxed)
    };
    let group = |name: &'static str| shared.lock().unwrap().groups.push((name, vec![]));
    let add = |l: Line| shared.lock().unwrap().groups.last_mut().unwrap().1.push(l);

    begin(t!("Looking at this computer"));
    let mut about = vec![tf!("rustcut {} on {}", env!("CARGO_PKG_VERSION"), system()), tf!("Draws with {}", gpu.name)];
    about.extend(cards());
    about.push(tf!("{} processor threads", std::thread::available_parallelism().map_or(0, |n| n.get())));
    about.push(tf!("{:.0} GB of memory", crate::media::memory() as f64 / (1u64 << 30) as f64));
    about.push(ffmpeg_version());
    shared.lock().unwrap().about = about;
    // without it everything below would fail one by one
    if let Some(l) = lacks() {
        let mut r = shared.lock().unwrap();
        (r.lacks, r.now) = (Some(l.text()), None);
        drop(r);
        return news();
    }

    group("Reading videos");
    let mut plain = None;
    let kinds: Vec<String> = accelerators();
    for (i, (name, codec, args)) in [
        ("H.264", "h264", "-c:v libx264 -preset ultrafast -pix_fmt yuv420p"),
        ("HEVC", "hevc", "-c:v libx265 -preset ultrafast -x265-params log-level=none -pix_fmt yuv420p"),
        ("AV1", "av1", "-c:v libsvtav1 -preset 12 -pix_fmt yuv420p"),
        (t!("AV1 with 10 bit"), "av1", "-c:v libsvtav1 -preset 12 -pix_fmt yuv420p10le"),
    ]
    .into_iter()
    .enumerate()
    {
        if !begin(&tf!("Reading {name}")) {
            break;
        }
        // `down` looks for the pixel format in the name
        let file = dir.join(format!("{i} {}.mkv", args.rsplit(' ').next().unwrap_or("")));
        let mut c = ffmpeg();
        c.args(["-f", "lavfi", "-i", &format!("testsrc2=s=1920x1080:r={RATE}")]).args(["-frames:v", &FRAMES.to_string()]);
        if let Err(said) = finish(c.args(args.split(' ')).arg(&file)) {
            add(Line { what: name.into(), state: State::Bad, result: t!("The test video could not be made").into(), said });
            continue;
        }
        let slow = decode(&file, codec, None);
        let want = look(&file, codec, None);
        add(match &slow {
            Ok(fps) => Line { what: tf!("{name}, processor"), state: State::Good, result: speed(*fps), said: String::new() },
            Err(e) => Line { what: tf!("{name}, processor"), state: State::Bad, result: t!("Does not work").into(), said: e.clone() },
        });
        let mut good = vec![];
        for kind in &kinds {
            if !begin(&tf!("Reading {name} with {}", accelerator_name(kind))) {
                break;
            }
            let r = decode(&file, codec, Some(kind)).and_then(|fps| Ok((fps, look(&file, codec, Some(kind))?)));
            let what = format!("{name}, {}", accelerator_name(kind));
            add(match (r, &want) {
                // a wrong picture is worse than none
                (Ok((_, got)), Ok(want)) if apart(&got, want) > 6.0 => {
                    let said = tf!("{:.1} away from what the processor makes of it", apart(&got, want));
                    Line { what, state: State::Bad, result: t!("Shows wrong colours or pictures").into(), said }
                }
                (Ok((fps, _)), _) => {
                    good.push(kind.as_str());
                    shared.lock().unwrap().reads = true;
                    Line { what, state: State::Good, result: speed(fps), said: String::new() }
                }
                (Err(e), _) => failed(what, e),
            });
        }
        // the ways above are asked for by name, rustcut lets ffmpeg choose, and that brings the pictures back in another way
        let wrong = probe(&file).ok().and_then(|m| card_reads(&m)) == Some(false);
        if wrong {
            shared.lock().unwrap().wrong.push(name);
            let result = t!("Wrong colours or pictures from the graphics card, so the processor reads them").into();
            add(Line { what: tf!("{name}, in rustcut"), state: State::Bad, result, said: String::new() });
        }
        if codec == "h264" {
            plain = Some(file.clone());
            add(chosen(&file, if wrong { &[] } else { &good }));
        }
    }

    group("Writing videos");
    let out = crate::media::tool("ffmpeg").args(["-hide_banner", "-encoders"]).stdout(std::process::Stdio::piped()).output();
    let list = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    for (format, name) in [(Format::H264, "H.264"), (Format::Hevc, "HEVC"), (Format::Av1, "AV1")] {
        for enc in format.encoders() {
            if !begin(&tf!("Writing {name} with the {}", by(enc))) {
                break;
            }
            let what = format!("{name}, {}", by(enc));
            if !list.contains(enc) {
                add(Line { what, state: State::NotHere, result: t!("Not in this ffmpeg").into(), said: String::new() });
                continue;
            }
            if export::does(format, enc) == export::Does::Wrong {
                let result = t!("Gets colours or pictures wrong, rustcut does not use it").into();
                add(Line { what, state: State::Bad, result, said: String::new() });
                continue;
            }
            let took = |frames: i64| {
                let mut c = ffmpeg();
                c.args(["-f", "lavfi", "-i", &format!("testsrc2=s=1920x1080:r={RATE}"), "-frames:v", &frames.to_string()]);
                c.args(export::feed(enc)).args(["-c:v", enc]).args(export::rate_args(enc, 70, None)).args(["-f", "null", "-"]);
                let start = Instant::now();
                finish(&mut c).map(|_| start.elapsed().as_secs_f64())
            };
            // a card can need seconds to get going, which says nothing about its speed. The second start is the one to
            // take away, drivers are quicker then.
            add(match took(1).and_then(|first| Ok((first, took(1)?, took(FRAMES)?))) {
                Ok((first, again, all)) => {
                    shared.lock().unwrap().writes |= encoder_name(enc) != "Processor";
                    let result = tf!("{}, starts in {first:.1} s", speed((FRAMES - 1) as f64 / (all - again).max(0.1)));
                    Line { what, state: State::Good, result, said: String::new() }
                }
                Err(e) => failed(what, e),
            });
        }
    }

    group("Working with it");
    if loses_two_channels() {
        let result = t!("This driver loses them, rustcut sends them to the graphics card in another way").into();
        add(Line { what: t!("Colours of videos").into(), state: State::Bad, result, said: String::new() });
    }
    if let Some(p) = plain.as_deref().and_then(project) {
        if begin(t!("Playing a video")) {
            let (part, line) = play(gpu, &p);
            add(line);
            shared.lock().unwrap().plays = Some(part);
        }
        if begin(t!("Drawing titles and effects")) {
            let many = draw(gpu);
            let result = tf!("{many:.0} pictures a second at 720 lines, as in the player");
            add(Line { what: t!("Title and three effects").into(), state: State::Good, result, said: String::new() });
            shared.lock().unwrap().draws = Some(many);
        }
        if begin(t!("Exporting a video")) {
            add(write(gpu, &p, &dir.join("export.mp4")));
        }
    }
    group("Recording the screen");
    if begin(t!("Recording a second of the screen, it is thrown away again")) {
        crate::capture::check(&dir).into_iter().for_each(&add);
    }
    let _ = std::fs::remove_dir_all(&dir);
    shared.lock().unwrap().now = None;
    news();
}

impl Report {
    /// the answer in one sentence, once it is there
    pub fn summary(&self) -> Option<String> {
        if self.lacks.is_some() {
            return self.lacks.clone();
        }
        let all = || self.groups.iter().flat_map(|g| &g.1);
        if self.now.is_some() || self.groups.len() < 3 {
            return None;
        }
        let does = match (self.reads && self.wrong.is_empty(), self.writes) {
            (true, true) => t!("Your graphics card reads and writes videos."),
            (true, false) => t!("Your graphics card reads videos, the processor writes them."),
            (false, true) => t!("Your graphics card writes videos, the processor reads them."),
            (false, false) => t!("The processor does all the work, the graphics card does not help with videos."),
        };
        let bad = all().filter(|l| l.state == State::Bad).count() - self.wrong.len();
        let bad = match bad {
            0 if !self.wrong.is_empty() => String::new(),
            0 => t!("Nothing is broken.").into(),
            1 => t!("One thing does not work as it should, rustcut goes around it.").into(),
            n => tf!("{n} things do not work as they should, rustcut goes around them."),
        };
        let wrong = self.wrong.join("; ");
        let wrong = if wrong.is_empty() {
            wrong
        } else {
            tf!(
                "Your graphics card gets the colours or pictures of some videos wrong: {wrong}. rustcut lets the processor read them, so what you see and export is right. A newer driver may help."
            )
        };
        let all = [wrong.as_str(), self.fit().map_or("", |s| t!(s)), does, &bad];
        Some(all.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" "))
    }

    /// what one can expect of this computer while editing
    fn fit(&self) -> Option<&'static str> {
        let (plays, draws) = (self.plays?, self.draws?);
        // the window has to be drawn as well
        let (all, half) = (RATE as f64 * 1.5, RATE as f64 * 0.75);
        Some(match () {
            _ if plays >= 0.95 && draws >= all => "1080p with titles and effects plays smoothly here, 60 pictures a second.",
            _ if plays >= 0.95 && draws >= half => {
                "1080p plays smoothly here. With effects at 30 pictures a second, at 60 the player gets less sharp while it plays."
            }
            _ if plays >= 0.95 => {
                "1080p plays smoothly here, with effects the player gets less sharp while it plays. Exports take longer, and are just as good."
            }
            _ => {
                "1080p at 60 pictures a second is a lot for this computer. rustcut plays small copies and gets less sharp while it plays. Exports take longer, and are just as good."
            }
        })
    }

    pub fn text(&self) -> String {
        let mut s = self.about.join("\n") + "\n";
        // stays English, like the signs below
        self.lacks.iter().for_each(|l| s.extend(["\nBAD ", l, "\n"]));
        for (name, lines) in &self.groups {
            s += &format!("\n{name}\n");
            for l in lines {
                let sign = match l.state {
                    State::Good => "ok ",
                    State::NotHere => "-  ",
                    State::Bad => "BAD",
                };
                s += &format!("{sign} {}: {}\n", l.what, l.result);
                l.said.lines().filter(|_| l.state == State::Bad).for_each(|x| s += &format!("      {x}\n"));
            }
        }
        s
    }
}

/// its name inside a sentence
fn by(encoder: &str) -> String {
    match encoder_name(encoder) {
        "Processor" => t!("processor").into(),
        name => t!(name).into(),
    }
}

/// run it to the end, or say what ffmpeg said
fn finish(c: &mut Command) -> Result<(), String> {
    let c = std::mem::replace(c, Command::new(""));
    let out = within(c, LIMIT).map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(tidy(&String::from_utf8_lossy(&out.stderr))) }
}

fn failed(what: String, said: String) -> Line {
    // what drivers of other makers look like, or cards that were made before this kind of video
    // stays English: it is what drivers say
    const NOT_HERE: [&str; 16] = [
        "Cannot load",
        "Could not dynamically load",
        "No device available",
        "Device creation failed",
        "Failed to create",
        "No capable devices",
        "DLL amfrt64.dll failed",
        "Error creating a MFX session",
        "Error initializing an internal MFX session",
        "Unknown encoder",
        "Unknown decoder",
        "not supported",
        "does not support",
        "doesn't support",
        "Could not create the surfaces",
        "hwaccel initialisation returned error",
    ];
    if said.is_empty() {
        return Line { what, state: State::Bad, result: t!("Took too long").into(), said };
    }
    let here = !NOT_HERE.iter().any(|n| said.contains(n));
    let (state, result) = if here { (State::Bad, t!("Does not work")) } else { (State::NotHere, t!("Not in this computer")) };
    Line { what, state, result: result.into(), said }
}

fn speed(fps: f64) -> String {
    tf!("Works, {:.1} times as fast as needed for 1080p60", fps / RATE as f64)
}

fn accelerators() -> Vec<String> {
    let out = crate::media::tool("ffmpeg").args(["-hide_banner", "-hwaccels"]).stdout(std::process::Stdio::piped()).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let known = ["d3d11va", "d3d12va", "dxva2", "cuda", "qsv", "vaapi", "vulkan", "videotoolbox"];
    text.lines().map(str::trim).filter(|l| known.contains(l)).map(String::from).collect()
}

fn accelerator_name(kind: &str) -> &str {
    match kind {
        "d3d11va" => "DirectX 11",
        "d3d12va" => "DirectX 12",
        "dxva2" => "DirectX 9",
        "cuda" => "NVIDIA",
        "qsv" => "Intel",
        "vaapi" => "VA-API",
        "vulkan" => "Vulkan",
        "videotoolbox" => "VideoToolbox",
        other => other,
    }
}

/// Decode with one way only. ffmpeg would quietly take the processor, but then there is nothing to bring back from the card.
fn reader(file: &Path, codec: &str, kind: Option<&str>) -> Command {
    let mut c = ffmpeg();
    if let Some(k) = kind {
        let on_card = match k {
            "d3d11va" => "d3d11",
            "d3d12va" => "d3d12",
            "dxva2" => "dxva2_vld",
            "videotoolbox" => "videotoolbox_vld",
            same => same,
        };
        c.args(["-hwaccel", k, "-hwaccel_output_format", on_card]);
        if k == "qsv" {
            c.args(["-c:v", &format!("{codec}_qsv")]);
        }
    }
    open(&mut c, file);
    c
}

fn down(file: &Path, kind: Option<&str>) -> String {
    let deep = file.file_stem().is_some_and(|n| n.to_string_lossy().contains("10le"));
    let nv = if deep { "p010le" } else { "nv12" };
    if kind.is_some() { format!("hwdownload,format={nv}") } else { format!("format={nv}") }
}

/// frames a second
fn decode(file: &Path, codec: &str, kind: Option<&str>) -> Result<f64, String> {
    let start = Instant::now();
    finish(reader(file, codec, kind).args(["-vf", &down(file, kind), "-f", "null", "-"]))?;
    Ok(FRAMES as f64 / start.elapsed().as_secs_f64())
}

/// a small picture from the middle
fn look(file: &Path, codec: &str, kind: Option<&str>) -> Result<Vec<u8>, String> {
    let mut c = reader(file, codec, kind);
    let filter = format!("{},select=eq(n\\,{}),scale=64:36:flags=area,format=rgb24", down(file, kind), FRAMES / 2);
    c.args(["-vf", &filter, "-frames:v", "1", "-f", "rawvideo", "pipe:1"]);
    let out = within(c, LIMIT).map_err(|e| e.to_string())?;
    if out.stdout.len() == 64 * 36 * 3 { Ok(out.stdout) } else { Err(tidy(&String::from_utf8_lossy(&out.stderr))) }
}

fn apart(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / b.len().max(1) as f64
}

/// what ffmpeg takes when it may choose, as it may while editing
fn chosen(file: &Path, good: &[&str]) -> Line {
    let mut c = crate::media::tool("ffmpeg");
    c.args(["-hide_banner", "-loglevel", "verbose", "-nostdin", "-hwaccel", "auto"]);
    open(&mut c, file);
    c.args(["-frames:v", "5", "-f", "null", "-"]);
    let said = within(c, LIMIT).map(|o| String::from_utf8_lossy(&o.stderr).into_owned()).unwrap_or_default();
    let kind = said.split("Using auto hwaccel type ").nth(1).and_then(|s| s.split_whitespace().next()).map(String::from);
    // it asks the first one that answers, and goes on with the processor when that can not do it
    let kind = kind.filter(|k| good.contains(&k.as_str()));
    let result = kind.map_or(t!("The processor").into(), |k| tf!("The graphics card, with {}", accelerator_name(&k)));
    Line { what: t!("What rustcut uses").into(), state: State::Good, result, said: String::new() }
}

fn project(file: &Path) -> Option<Project> {
    let mut p = Project { w: 1920, h: 1080, fps: Fps { num: RATE as u32, den: 1 }, ..Default::default() };
    let id = p.id();
    p.media.push(Media { id, ..probe(file).ok()? });
    let (_, c) = p.clip_from(id, 0)?;
    p.tracks[0].clips.push(c);
    // something to draw over it
    let id = p.id();
    p.place_above(Clip::new(id, Kind::Text(TextStyle { text: "rustcut".into(), ..Default::default() }), 0, FRAMES));
    Some(p)
}

/// How many pictures with a title and three effects can be drawn in a second. No file is in it, or it would say how quick that
/// is read
fn draw(gpu: &Gpu) -> f64 {
    let mut p = Project { w: 1920, h: 1080, magnetic: false, ..Default::default() };
    let mut c = MATERIAL_PRESETS[0].clip(p.fps, 0);
    c.id = p.id();
    ["colour", "glow", "vignette"].iter().filter_map(|k| EffectKind::find(k)).for_each(|k| _ = c.add_effect(k));
    // colours that are left as they are cost nothing
    let slot = c.effects[0].kind().and_then(|k| c.effects[0].slot(k.values[0].key, 0));
    slot.and_then(|s| c.anim_mut(s)).into_iter().for_each(|a| a.v += 0.1);
    p.place(TrackKind::Video, c);
    let id = p.id();
    p.place_above(Clip::new(id, Kind::Text(TextStyle { text: "rustcut".into(), ..Default::default() }), 0, FRAMES));
    let mut r = Renderer::new(gpu.clone());
    r.quick = true;
    // the first ones build shaders
    let (mut start, mut many) = (Instant::now(), 0);
    for f in 0..FRAMES {
        r.draw(&p, f % 100, (1280, 720), true);
        // it is only sure to be done when one waits for it
        let _ = gpu.device.poll(eframe::wgpu::PollType::wait_indefinitely());
        if f == 3 {
            (start, many) = (Instant::now(), 0);
            continue;
        }
        many += 1;
        if f > 3 && start.elapsed().as_secs_f64() > 2.0 {
            break;
        }
    }
    many as f64 / start.elapsed().as_secs_f64().max(1e-6)
}

/// as in the player: a picture that comes late is left out
fn play(gpu: &Gpu, p: &Project) -> (f64, Line) {
    let mut r = Renderer::new(gpu.clone());
    r.pool.keep = 256 << 20;
    let wait = Instant::now();
    while !r.draw(p, 0, (1280, 720), false) && wait.elapsed().as_secs() < 10 {
        std::thread::sleep(Duration::from_millis(2));
    }
    let first = wait.elapsed();
    r.pool.step = 1;
    let (start, mut good, mut last) = (Instant::now(), 0, -1);
    loop {
        let f = (start.elapsed().as_secs_f64() * RATE as f64) as i64;
        if f >= p.duration() {
            break;
        }
        if f != last {
            last = f;
            good += r.draw(p, f, (1280, 720), false) as i64;
            // drawing really happens only when somebody asks for the picture
            let _ = r.grab(false).read(gpu);
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let part = good as f64 / p.duration() as f64;
    let result = tf!("{:.0}% of the pictures in time, the first one after {:.2} s", part * 100.0, first.as_secs_f64());
    // slow is not broken
    let state = if part > 0.0 { State::Good } else { State::Bad };
    (part, Line { what: t!("Playing 1080p60").into(), state, result, said: String::new() })
}

fn write(gpu: &Gpu, p: &Project, path: &PathBuf) -> Line {
    let set = Settings { replace: true, ..Settings::new(p, path.clone(), Format::H264) };
    let (prog, start, what) = (Progress::default(), Instant::now(), t!("Exporting 1080p60").to_string());
    export::run(p, &set, gpu.clone(), &Bank::default(), &prog);
    let took = start.elapsed().as_secs_f64();
    let end = prog.end.lock().unwrap().take().unwrap_or(Err(t!("it did not end").into()));
    match end.and_then(|f| probe(&f)) {
        Ok(m) if (m.dur - p.fps.secs(p.duration())).abs() < 0.1 => {
            let enc = by(&prog.encoder.lock().unwrap());
            let gave_up = prog.note.lock().unwrap().is_some();
            let result = tf!("Works, {} s in {took:.1} s with the {enc}", p.fps.secs(p.duration()));
            let state = if gave_up { State::Bad } else { State::Good };
            Line { what, state, result, said: if gave_up { t!("the first encoder gave up").into() } else { String::new() } }
        }
        Ok(m) => Line { what, state: State::Bad, result: t!("The video has the wrong length").into(), said: format!("{:.2} s", m.dur) },
        Err(e) => Line { what, state: State::Bad, result: t!("Does not work").into(), said: tidy(&e) },
    }
}

/// name and driver of every graphics card
fn cards() -> Vec<String> {
    let mut all = vec![];
    for b in Gpu::backends() {
        let mut desc = eframe::wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        desc.backends = b;
        for a in pollster::block_on(eframe::wgpu::Instance::new(desc).enumerate_adapters(b)) {
            let i = a.get_info();
            let line = format!("{} ({:?}), driver {} {}", i.name, i.backend, i.driver, i.driver_info);
            if !all.contains(&line) {
                all.push(line);
            }
        }
    }
    all
}

fn system() -> String {
    let said = |c: &mut Command| {
        c.stdin(std::process::Stdio::null())
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let mut c = Command::new(if cfg!(windows) { "cmd" } else { "uname" });
    c.args(if cfg!(windows) { ["/c", "ver"] } else { ["-s", "-r"] });
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    said(&mut c).unwrap_or(std::env::consts::OS.into())
}

fn ffmpeg_version() -> String {
    let out = crate::media::tool("ffmpeg").arg("-version").stdout(std::process::Stdio::piped()).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    text.lines().next().map_or(t!("no ffmpeg").into(), |l| l.split(" Copyright").next().unwrap_or(l).to_string())
}

/// What a program said, without names of people, files and folders, and without addresses in memory.
pub fn tidy(said: &str) -> String {
    let user = ["USERNAME", "USER", "COMPUTERNAME", "HOSTNAME"].map(|k| std::env::var(k).unwrap_or_default().to_lowercase()).join(" ");
    fn word<'a>(w: &'a str, user: &str) -> Option<&'a str> {
        let path = w.contains('/') || w.contains('\\');
        let name = user.split_whitespace().any(|u| u.len() > 2 && w.to_lowercase().contains(u));
        if w.starts_with("0x") || w.starts_with("0000") {
            None
        } else if path || name {
            Some("...")
        } else {
            Some(w.trim_start_matches('['))
        }
    }
    let mut lines: Vec<String> = vec![];
    for l in said.lines().map(|l| l.split_whitespace().filter_map(|w| word(w, &user)).filter(|w| *w != "@").collect::<Vec<_>>().join(" ")) {
        if !l.is_empty() && !lines.contains(&l) {
            lines.push(l);
        }
    }
    // the first lines have the reason, the rest is what came of it
    lines.truncate(4);
    lines.join("\n")
}

#[test]
fn reports_name_nobody() {
    let said = "[h264 @ 0x55d0c1] Cannot load nvcuda.dll\n[h264 @ 0x55d0c2] Cannot load nvcuda.dll\n\
        file:C:\\Users\\Анна Смит\\AppData\\Local\\Temp\\a.mkv: Invalid data\n/home/anna/x.mp4: no\n";
    let t = tidy(said);
    assert_eq!(t.lines().next(), Some("h264 Cannot load nvcuda.dll"));
    assert!(!t.contains("Users") && !t.contains("Temp") && !t.contains("anna") && !t.contains("0x"), "{t}");
    assert_eq!(failed("x".into(), t).state, State::NotHere);
    assert_eq!(failed("x".into(), "Internal error 7".into()).state, State::Bad);
}

#[test]
fn the_check_runs_to_the_end() {
    let (gpu, shared) = (Gpu::headless().unwrap(), Shared::default());
    run(&gpu, &shared, &AtomicBool::new(false), &|| ());
    let r = shared.lock().unwrap();
    println!("{}\n{}", r.summary().unwrap(), r.text());
    // a card that is busy with the other tests can give up, then the processor makes the video and it works all the same
    let good = |what: &str| r.groups.iter().flat_map(|g| &g.1).any(|l| l.what == what && l.result.starts_with("Works"));
    // the processor can always do it
    for what in ["H.264, processor", "HEVC, processor", "AV1, processor", t!("Exporting 1080p60")] {
        assert!(good(what), "{what}");
    }
    let me = std::env::temp_dir().to_string_lossy().into_owned();
    assert!(!r.text().contains(&me));
}

#[test]
fn it_says_what_one_can_expect() {
    let says = |plays, draws| Report { plays: Some(plays), draws: Some(draws), ..Default::default() }.fit().unwrap();
    assert!(says(1.0, 400.0).contains("60 pictures a second.") && !says(1.0, 400.0).contains("less sharp"));
    assert!(says(1.0, 50.0).contains("at 30") && says(1.0, 8.0).contains("less sharp"));
    assert!(says(0.4, 400.0).contains("small copies"));
    assert_eq!(Report::default().fit(), None);
    let line = || Line { what: "x".into(), state: State::Bad, result: "x".into(), said: String::new() };
    let green =
        Report { groups: vec![("a", vec![line()]), ("b", vec![]), ("c", vec![])], reads: true, wrong: vec!["H.264"], ..Default::default() };
    let says = green.summary().unwrap();
    assert!(says.contains("wrong: H.264. rustcut lets") && !says.contains("card reads videos") && !says.contains("One thing"), "{says}");
    let without = Report { lacks: Some("ffmpeg is missing.".into()), ..Default::default() };
    assert_eq!(without.summary().as_deref(), Some("ffmpeg is missing."));
    assert!(without.text().contains("BAD ffmpeg is missing."));
}
