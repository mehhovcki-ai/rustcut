use crate::audio::{Bank, By};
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
rustcut encoders                   list the encoders that work on this computer
rustcut check                      try all decoders and encoders, playback and export, takes a minute

render options:
  --codec h264|hevc|av1            default h264
  --encoder NAME                   default: the first one that works
  --size 1920x1080   --fps 60      default: as in the project
  --quality 0-100                  default 70
  --bitrate KBIT                   instead of --quality
  --end picture|sound              music longer than the video: end with the last picture, or go on in black until it is over,
                                   default: as in the project
  --captions NAME                  these captions can be switched on and off, and are not in the picture
  --software-decode                do not decode on the graphics card
gif, mp3, wav, flac and png are picked by the file name

sound in several files, together they are the mix:
rustcut render project.rustcut NEW_FOLDER --stems tracks|groups [--codec wav|flac]";

pub fn wants(args: &[String]) -> bool {
    matches!(args.first().map(|s| s.as_str()), Some("render" | "encoders" | "check" | "help" | "--help" | "-h"))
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
    let r = match words[0] {
        "render" => render(&words[1..]),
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
    0
}

fn render(args: &[&str]) -> Result<(), String> {
    let [project, out, rest @ ..] = args else { return Err(format!("render needs a project and an output file\n\n{HELP}")) };
    let mut p = Project::load(Path::new(project))?;
    // it may have been saved with another timeline open
    p.open_line(p.main_line());
    let set = settings(&p, out, rest)?;
    if let Some(w) = rest.windows(2).rfind(|w| w[0] == "--end") {
        p.sound_end = w[1] == "sound";
    }
    let gpu = Gpu::headless()?;
    println!("graphics: {}", gpu.name);
    let prog = Progress::default();
    let start = std::time::Instant::now();
    std::thread::scope(|s| {
        s.spawn(|| export::run(&p, &set, gpu, &Bank::default(), &prog));
        while prog.end.lock().unwrap().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
    let (n, t) = (prog.done.load(Ordering::Relaxed), start.elapsed().as_secs_f64());
    let file = prog.end.lock().unwrap().take().unwrap()?;
    prog.note.lock().unwrap().iter().for_each(|n| println!("{n}"));
    println!("{} written: {n} frames in {t:.1} s, {:.0} fps, {}", file.display(), n as f64 / t, prog.encoder.lock().unwrap());
    Ok(())
}

/// what the options say
fn settings(p: &Project, out: &str, rest: &[&str]) -> Result<Settings, String> {
    let path = PathBuf::from(out);
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let format = match ext.as_str() {
        "mp4" | "mov" | "mkv" => Format::H264,
        "" if rest.contains(&"--stems") => Format::Wav,
        _ => Format::ALL.iter().find(|f| f.2 == ext).ok_or(format!("can not write .{ext} files"))?.0,
    };
    let mut set = Settings { replace: true, range: p.range, ..Settings::new(p, path, format) };
    let mut it = rest.iter();
    while let Some(&k) = it.next() {
        if k == "--software-decode" {
            HWACCEL.store(false, Ordering::Relaxed);
            continue;
        }
        let v = *it.next().ok_or(format!("{k} needs a value"))?;
        let bad = || format!("{k} does not take {v}");
        match k {
            "--stems" if ext.is_empty() => {
                set.stems = match v {
                    "tracks" => Some(By::Track),
                    "groups" => Some(By::Group),
                    _ => return Err(bad()),
                }
            }
            "--stems" => return Err(format!("--stems makes a folder of files, so {out} can not have an ending")),
            "--codec" if ext.is_empty() => {
                set.format = match v {
                    "wav" => Format::Wav,
                    "flac" => Format::Flac,
                    _ => return Err(bad()),
                }
            }
            "--codec" if set.format.video() => {
                set.format = match v {
                    "h264" => Format::H264,
                    "hevc" => Format::Hevc,
                    "av1" => Format::Av1,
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
            "--captions" => {
                let names: Vec<String> = p.caption_names().into_iter().map(|n| n.0).collect();
                if !names.iter().any(|n| n == v) {
                    return Err(format!("there are no captions called {v}, but these: {}", names.join(", ")));
                }
                set.captions.push(v.into());
            }
            "--end" if !["picture", "sound"].contains(&v) => return Err(bad()),
            "--end" => {} // `render` tells the project
            "--quality" => set.quality = v.parse().map_err(|_| bad())?,
            "--bitrate" => set.bitrate = Some(v.parse().map_err(|_| bad())?),
            _ => return Err(format!("unknown option {k}\n\n{HELP}")),
        }
    }
    Ok(set)
}
