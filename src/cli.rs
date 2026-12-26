mod compare;

use crate::audio::Bank;
use crate::checkup;
use crate::export::{self, Format, Progress, Settings};
use crate::media::HWACCEL;
use crate::model::{Fps, Project};
use crate::render::Gpu;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

const HELP: &str = "rustcut                            open the editor
rustcut project.rustcut            open a project
rustcut render project.rustcut out.mp4 [options]
rustcut compare old.rustcut new.rustcut   list changes to the main timeline
rustcut otio project.rustcut out.otio  save cuts in a new OpenTimelineIO file
rustcut qc out.mp4 [--json]        flag black frames, silence and possible clipping
rustcut sequence project.rustcut NEW_FOLDER [--size WxH] [--fps RATE] [--software-decode]
                                   PNG files from frame-00000001.png, marked range or whole project
rustcut encoders                   list the encoders that work on this PC
rustcut check                      try all decoders and encoders, playback and export, takes a minute

render options:
  --codec h264|hevc|av1            default h264
  --codec prores|prores4444|dnxhr  fixed profiles for MOV, 4444 preserves alpha
  --encoder NAME                   default: the first one that works
  --size 1920x1080   --fps 60      default: as in the project
  --quality 0-100                  default 70
  --bitrate KBIT                   instead of --quality
  --subtitle-track N               selectable captions from project track N (1-based, repeatable)
  --software-decode                do not decode on the graphics card
gif, mp3, wav and png are picked by the file name";

pub fn wants(args: &[String]) -> bool {
    matches!(
        args.first().map(|s| s.as_str()),
        Some("render" | "sequence" | "compare" | "otio" | "qc" | "encoders" | "check" | "help" | "--help" | "-h")
    )
}

/// returns the exit code
pub fn run(args: &[String]) -> i32 {
    let words: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    #[cfg(windows)]
    unsafe {
        unsafe extern "system" {
            fn AttachConsole(process: u32) -> i32;
        }
        AttachConsole(u32::MAX); // a windowed exe has no console of its own
    }
    if matches!(words[0], "render" | "sequence" | "check")
        && let Some(parent) = crate::ui::Settings::load().cache_parent
        && let Err(e) = crate::media::use_cache(&parent)
    {
        eprintln!("{}. Using the default cache folder", e.trim_end_matches('.'));
    }
    let mut code = 0;
    let r = match words[0] {
        "render" => render(&words[1..], false),
        "sequence" => render(&words[1..], true),
        "compare" => compare::run(&words[1..]),
        "qc" => qc(&words[1..]).map(|status| code = status),
        "otio" => match &words[1..] {
            [project, out] => export::otio::write_otio(Path::new(project), Path::new(out)).map(|skipped| {
                println!("{out} written with full media paths. Effects, transitions and mixer settings stay in RustCut.");
                if skipped > 0 {
                    eprintln!("Generated clips omitted from the cut list: {skipped}");
                }
            }),
            _ => Err("usage: rustcut otio project.rustcut out.otio".into()),
        },
        "encoders" => {
            for (f, name, _) in Format::ALL.iter().filter(|f| f.0.video()) {
                println!("{name}: {}", export::working(*f).join(", "));
            }
            Ok(())
        }
        "check" => Gpu::headless().map(|gpu| {
            let shared = checkup::Shared::default();
            checkup::run(&gpu, &shared, &Default::default(), &|| ());
            let r = shared.lock().unwrap();
            println!("{}\n{}", r.text(), r.summary().unwrap_or_default());
        }),
        _ => {
            println!("{HELP}");
            Ok(())
        }
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        return 1;
    }
    code
}

fn qc(args: &[&str]) -> Result<i32, String> {
    const USAGE: &str = "rustcut qc FILE [--json]
Check the first video and audio tracks for black frames, silence and possible clipping.
Times are in seconds, or milliseconds with --json. Flashing is not checked.
Exit 0 for no findings, 2 for ranges to review, 1 for an error.";
    let (path, json) = match args {
        ["--help" | "-h"] => {
            println!("{USAGE}");
            return Ok(0);
        }
        [file] if *file != "--json" => (*file, false),
        [file, "--json"] | ["--json", file] => (*file, true),
        _ => return Err(USAGE.into()),
    };
    let report = crate::media::quality::check(Path::new(path))?;
    if json {
        println!("{}", serde_json::to_string(&report).map_err(|e| e.to_string())?);
    } else {
        let track = |present| if present { "checked first track" } else { "absent" };
        println!("Video: {}. Audio: {}.", track(report.video), track(report.audio));
        if report.findings.is_empty() {
            println!("No findings");
        }
        for r in &report.findings {
            println!("{:.3}–{:.3} s  {}", r.start_ms as f64 / 1000.0, r.end_ms as f64 / 1000.0, r.kind.replace('_', " "));
        }
    }
    Ok(if report.findings.is_empty() { 0 } else { 2 })
}

fn render(args: &[&str], sequence: bool) -> Result<(), String> {
    let [project, out, rest @ ..] = args else {
        let need = if sequence { "sequence needs a project and a new folder" } else { "render needs a project and an output file" };
        return Err(format!("{need}\n\n{HELP}"));
    };
    let mut p = Project::load(Path::new(project))?;
    p.open_line(p.main_line());
    let set = output_options(&p, out, rest, sequence)?;
    let gpu = Gpu::headless()?;
    println!("graphics: {}", gpu.name);
    let prog = Progress::default();
    let start = std::time::Instant::now();
    std::thread::scope(|s| {
        let worker = s.spawn(|| export::run(&p, &set, gpu, &Bank::default(), &prog));
        worker.join().map_err(|_| "the export stopped unexpectedly")
    })?;
    let (n, t) = (prog.done.load(Ordering::Relaxed), start.elapsed().as_secs_f64());
    let file = prog.end.lock().unwrap().take().ok_or("the export produced no result")??;
    println!("{} written: {n} frames in {t:.1} s, {:.0} fps, {}", file.display(), n as f64 / t, prog.encoder.lock().unwrap());
    Ok(())
}

#[cfg(test)]
fn options(p: &Project, out: &str, rest: &[&str]) -> Result<Settings, String> {
    output_options(p, out, rest, false)
}

fn output_options(p: &Project, out: &str, rest: &[&str], sequence: bool) -> Result<Settings, String> {
    let path = PathBuf::from(out);
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let format = match ext.as_str() {
        _ if sequence => Format::PngSequence,
        "mp4" | "mov" | "mkv" => Format::H264,
        _ => Format::ALL.iter().find(|f| f.2 == ext).ok_or(format!("can not write .{ext} files"))?.0,
    };
    let mut set = Settings {
        replace: !sequence,
        path,
        format,
        w: p.w,
        h: p.h,
        fps: p.fps,
        encoder: String::new(),
        quality: 70,
        bitrate: None,
        sound_bitrate: 256,
        chapters: false,
        captions: vec![],
        stereo: false,
        range: p.range,
    };
    let mut quality = false;
    let mut it = rest.iter();
    while let Some(&k) = it.next() {
        if k == "--software-decode" {
            HWACCEL.store(false, Ordering::Relaxed);
            continue;
        }
        let v = *it.next().ok_or(format!("{k} needs a value"))?;
        let bad = || format!("{k} does not take {v}");
        match k {
            "--encoder" | "--codec" | "--quality" | "--bitrate" | "--subtitle-track" if sequence => {
                return Err(format!("{k} does not apply to a PNG sequence"));
            }
            "--codec" if set.format.video() => {
                set.format = match v {
                    "h264" => Format::H264,
                    "hevc" => Format::Hevc,
                    "av1" => Format::Av1,
                    "prores" => Format::ProRes,
                    "prores4444" => Format::ProResAlpha,
                    "dnxhr" => Format::DnxHr,
                    _ => return Err(bad()),
                }
            }
            "--encoder" => set.encoder = v.into(),
            "--size" => {
                let (w, h) = v.split_once('x').ok_or_else(bad)?;
                (set.w, set.h) = (w.parse().map_err(|_| bad())?, h.parse().map_err(|_| bad())?);
                if !(16..=16384).contains(&set.w) || !(16..=16384).contains(&set.h) {
                    return Err(bad());
                }
            }
            "--fps" => {
                let (n, d) = v.split_once('/').unwrap_or((v, "1"));
                set.fps = Fps { num: n.parse().map_err(|_| bad())?, den: d.parse().map_err(|_| bad())? };
                if set.fps.den == 0 || !(1.0..=480.0).contains(&set.fps.f64()) {
                    return Err(bad());
                }
            }
            "--subtitle-track" if set.format.video() => {
                let t = v.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).filter(|&t| t < p.tracks.len()).ok_or_else(bad)?;
                if !set.captions.contains(&t) {
                    set.captions.push(t);
                }
            }
            "--quality" => {
                quality = true;
                set.quality = v.parse().ok().filter(|&n| n <= 100).ok_or_else(bad)?;
            }
            "--bitrate" => set.bitrate = Some(v.parse().ok().filter(|&n| n > 0).ok_or_else(bad)?),
            _ => return Err(format!("unknown option {k}\n\n{HELP}")),
        }
    }
    if set.format.professional() {
        if ext != "mov" {
            return Err("ProRes and DNxHR need a .mov output file".into());
        }
        if quality || set.bitrate.is_some() {
            return Err("ProRes and DNxHR use fixed profiles. Remove --quality and --bitrate".into());
        }
        if !set.encoder.is_empty() && !set.format.encoders().contains(&set.encoder.as_str()) {
            return Err(format!("This profile requires --encoder {}", set.format.encoders()[0]));
        }
    }
    Ok(set)
}

#[test]
fn export_options_reject_bad_bounds_and_count_tracks_from_one() {
    let p = Project::default();
    let options = |args: &[&str]| options(&p, "out.mp4", args);
    assert!(options(&["--quality", "101"]).is_err());
    assert!(options(&["--bitrate", "0"]).is_err());
    assert!(options(&["--fps", "30/0"]).is_err());
    assert!(options(&["--subtitle-track", "0"]).is_err());
    assert!(options(&["--subtitle-track", "3"]).is_err());
    let set = options(&["--quality", "100", "--subtitle-track", "2", "--subtitle-track", "2", "--fps", "30000/1001"]).unwrap();
    assert_eq!(set.captions, [1]);
    assert_eq!(set.fps, Fps { num: 30000, den: 1001 });
    assert_eq!(set.quality, 100);
}

#[test]
fn mov_profiles_validate_options_in_any_order() {
    let p = Project::default();
    for (name, f) in [("prores", Format::ProRes), ("prores4444", Format::ProResAlpha), ("dnxhr", Format::DnxHr)] {
        assert_eq!(options(&p, "film.MOV", &["--encoder", f.encoders()[0], "--codec", name]).unwrap().format, f);
        for bad in ["film.mp4", "film.mkv"] {
            assert!(options(&p, bad, &["--codec", name]).is_err());
        }
        assert!(options(&p, "film.mov", &["--quality", "30", "--codec", name]).is_err());
        assert!(options(&p, "film.mov", &["--codec", name, "--bitrate", "100"]).is_err());
        assert!(options(&p, "film.mov", &["--encoder", "libx264", "--codec", name]).is_err());
    }
    assert_eq!(options(&p, "film.mov", &[]).unwrap().format, Format::H264);
}
