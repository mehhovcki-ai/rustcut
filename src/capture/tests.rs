use super::*;
use crate::audio::{Bank, Frame};
use crate::media::tests::{clear, dir};
use std::process::Command;

fn slow(lens: Lens) -> Shoot {
    let encode = ["-c:v:0", "libx264", "-preset", "ultrafast", "-crf", "12"].map(String::from).to_vec();
    Shoot { lens, fps: 30, cursor: true, encode, pixels: "yuv420p" }
}

fn plan(dir: PathBuf, mic: Option<Tape>) -> Plan {
    Plan { dir, screen: None, webcam: None, mic, computer: false, fps: 30, cursor: true, countdown: Duration::from_millis(500), key: None }
}

#[test]
fn picture_and_sound_have_the_same_clock() {
    let d = dir("together");
    let tape = Tape::fake(44100, true);
    let (on, stop, state) = (Arc::new(AtomicBool::new(true)), AtomicBool::new(false), Mutex::<State>::default());
    // a microphone that hears how late it is within the second, in blocks of 23 ms
    let (go, me) = (on.clone(), tape.clone());
    let speak = std::thread::spawn(move || {
        let (start, mut n) = (wall(), 0i64);
        while go.load(Relaxed) {
            let block: Vec<Frame> = (0..1024).map(|i| [((start + (n + i) as f64 / 44100.0) % 1.0) as f32; 2]).collect();
            n += 1024;
            let ready = start + n as f64 / 44100.0;
            std::thread::sleep(Duration::from_secs_f64((ready - wall()).max(0.0)));
            // when it was really heard, as a sound card says it. This thread wakes up late when the machine is busy
            me.heard(&block, ready - 1024.0 / 44100.0);
        }
    });
    let taken = std::thread::scope(|s| {
        s.spawn(|| {
            let begin = Instant::now();
            while state.lock().unwrap().since.is_none() && begin.elapsed().as_secs() < 30 {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_secs(4));
            stop.store(true, Relaxed);
        });
        let shoots = vec![(Role::Screen, slow(Lens::Clock)), (Role::Webcam, slow(Lens::Clock))];
        record(plan(d.clone(), Some(tape)), shoots, &Player::new(Bank::default()), &state, &stop, &|| ())
    });
    on.store(false, Relaxed);
    speak.join().unwrap();
    let t = taken.unwrap().unwrap();
    println!("{:?}", t.parts.iter().map(|p| (p.media.dur, p.src)).collect::<Vec<_>>());
    assert_eq!((t.parts.len(), &t.trouble), (3, &vec![]));
    assert!(t.secs > 3.6 && t.secs < 6.0);
    let voice = &t.parts[2];
    assert!(t.parts[..2].iter().all(|f| (f.media.fps, f.media.matrix.as_str()) == (30.0, "bt709")));
    for p in &t.parts {
        assert!(p.src >= 0.49 && p.media.dur >= p.src + t.secs, "{p:?} is too short");
    }
    let bank = Bank::default();
    let m = Media { id: 1, ..voice.media.clone() };
    let pcm = bank.sound(&Project::default(), &m, &Clip::new(1, Kind::Media(1), 0, 10), true).unwrap();
    // the brightness of a picture and the sound of the same moment say the same time
    for film in &t.parts[..2] {
        let mut off = vec![];
        for k in 0..12 {
            // where a picture begins
            let at = ((film.src + k as f64 * 0.31) * 30.0).ceil() / 30.0 - film.src;
            let mut c = Command::new("ffmpeg");
            c.args(["-v", "error", "-ss", &format!("{:.6}", film.src + at - 0.005), "-i"]).arg(&film.media.path);
            // the brightness comes first in it. No filter for that, our small ffmpeg has few
            c.args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-"]);
            let y = *c.output().unwrap().stdout.get(500).expect("ffmpeg read no picture") as f64;
            // 16 to 216 of 255 are 0 to 1 s
            let seen = ((y - 16.0) / 219.0 * 255.0 - 16.0) / 200.0;
            let heard = pcm.samples()[((voice.src + at) * 48000.0) as usize][0] as f64 / i16::MAX as f64;
            let d = (seen - heard + 1.5).rem_euclid(1.0) - 0.5;
            if !(0.03..0.97).contains(&heard) || !(0.03..0.97).contains(&seen) {
                continue;
            }
            off.push(d * 1000.0);
        }
        println!("pictures against sound in ms: {off:.0?}");
        // A picture goes to the nearest of 30 places in a second, so all are up to 17 ms off, all by the same. Some come late when
        // the machine is busy, but not most of them, and not those at the start.
        let middle = |v: &[f64]| {
            let mut v = v.to_vec();
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        assert!(off.len() > 6);
        let (all, start) = (middle(&off), middle(&off[..3]));
        assert!(all.abs() < 21.0 && (start - all).abs() < 15.0, "{off:?}");
    }
    clear(&d);
}

#[test]
fn what_does_not_work_leaves_nothing_behind() {
    let d = dir("nothing");
    let go = |shoot, stop: bool| {
        record(
            plan(d.clone(), None),
            vec![(Role::Screen, shoot)],
            &Player::new(Bank::default()),
            &Default::default(),
            &AtomicBool::new(stop),
            &|| (),
        )
    };
    let e = go(slow(Lens::Broken), false).unwrap_err();
    assert!(e.starts_with("The screen could not be recorded: ") && e.len() > 45, "{e}");
    // stopped in the countdown
    assert!(go(slow(Lens::Clock), true).unwrap().is_none());
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    clear(&d);
}

#[test]
fn keys_that_can_be_heard_everywhere() {
    let c = Combo::read("Ctrl+Shift+R").unwrap();
    assert_eq!((c.ctrl, c.shift, c.alt), (true, true, false));
    assert!(Combo::read("F9").is_some() && Combo::read("Alt+7").is_some());
    for no in ["", "R", "Shift+R", "F13", "Ctrl+Space", "Ctrl+"] {
        assert_eq!(Combo::read(no), None, "{no}");
    }
}

#[test]
fn the_disk_has_room() {
    let free = free_space(&std::env::temp_dir().join("not/there")).unwrap();
    println!("{} MB free", free >> 20);
    assert!(free > 1 << 20 && free < 1 << 55);
}

#[test]
fn a_crash_loses_only_the_last_second() {
    let d = dir("crash");
    let [film, voice] = free_names(&d, [("Screen", "mkv"), ("Voice", "wav")]).unwrap();
    let zero = wall();
    let f = slow(Lens::Clock).film(&film, zero, &|| true).unwrap();
    let rec = Tape::fake(48000, true);
    let rec = (rec.record_into(voice.clone(), Some(zero)).unwrap(), rec);
    for k in 0..400 {
        rec.1.heard(&[[0.25; 2]; 480], zero + k as f64 / 100.0);
        std::thread::sleep(Duration::from_secs_f64((zero + k as f64 / 100.0 - wall()).max(0.0)));
    }
    f.crash();
    std::thread::sleep(Duration::from_millis(300));
    let t = rescue(&[film, voice]).unwrap();
    println!("{:?}", t.parts.iter().map(|p| (p.role, p.media.dur, &p.media.name)).collect::<Vec<_>>());
    assert_eq!((t.parts.len(), t.parts[0].media.name.as_str(), t.parts[1].media.name.as_str()), (2, "Screen 1.mkv", "Voice 1.wav"));
    assert!(t.trouble.is_empty() && t.parts[0].role == Role::Screen && t.parts[1].role == Role::Voice);
    // the encoder of the test holds some pictures back too
    assert!((2.0..4.3).contains(&t.parts[0].media.dur) && (3.9..4.1).contains(&t.parts[1].media.dur));
    clear(&d);
}

/// Nobody has a Windows to look at, so this says what really comes out of it. Straight to stderr, where it is seen although the
/// test is content.
#[cfg(windows)]
#[test]
fn the_screen_of_windows() {
    use std::io::Write;
    let say = |s: String| _ = std::io::stderr().write_all(format!("SCREEN {s}\n").as_bytes());
    let d = dir("windows");
    // something with a window
    let mut pad = Command::new("notepad").spawn().ok();
    std::thread::sleep(Duration::from_secs(4));
    let mut all = screens().unwrap();
    all.truncate(1);
    all.push(all[0].clone().part([0.25, 0.25, 0.75, 0.5]));
    let open = windows();
    say(format!("{all:?}, windows {:?}", open.iter().map(|w| (&w.name, w.size)).collect::<Vec<_>>()));
    all.extend(open.into_iter().find(|w| w.name.contains("Notepad")));
    let mut good = 0;
    for (n, screen) in all.into_iter().enumerate() {
        let (window, size) = (screen.window, screen.seen());
        let shoot = Shoot { lens: Lens::Screen(screen), ..slow(Lens::Clock) };
        for (i, (name, way)) in shoot.ways().iter().enumerate() {
            let path = d.join(format!("{n} {i}.mkv"));
            let begin = Instant::now();
            match shoot.start(way, &path, wall(), &|| true) {
                Err(e) => say(format!("{n} {name} failed: {e}")),
                Ok(mut f) => {
                    let first = begin.elapsed();
                    std::thread::sleep(Duration::from_secs(2));
                    let (count, seen) = (f.pictures(), f.picture());
                    f.end();
                    let m = probe(&path).unwrap();
                    let bright = seen.iter().map(|v| *v as u64).sum::<u64>() / seen.len() as u64;
                    let what = format!("{}x{} of {size:?}, {} fps, {:.2} s, mean {bright}", m.w, m.h, m.fps, m.dur);
                    say(format!("{n} {name} works: first after {first:.1?}, {count} small ones, {what}"));
                    // a window has edges that are not in the picture
                    assert!(window || [m.w, m.h] == size);
                    // also when nothing moves on it
                    assert!(m.dur > 1.5 && count >= 8, "{name}: {} s and {count} pictures", m.dur);
                    good += 1;
                }
            }
        }
    }
    let _ = pad.as_mut().map(|p| p.kill());
    let mut key = Listener::new(Combo::read("Ctrl+Shift+F11").unwrap());
    say(format!("a key everywhere: {}", key.works() && !key.pressed()));
    assert!(good > 0);
    clear(&d);
}

#[test]
fn a_part_of_a_screen() {
    let s = Screen { at: [1920, 0], size: [2560, 1440], ..Default::default() };
    assert_eq!((s.clone().seen(), s.clone().part([0.0, 0.0, 1.0, 1.0]).crop), ([2560, 1440], [0; 4]));
    let p = s.clone().part([0.25, 0.5, 0.75, 1.0]);
    assert_eq!((p.crop, p.seen()), ([640, 720, 640, 0], [1280, 720]));
    // too small, turned around, outside
    assert_eq!(s.clone().part([0.5, 0.5, 0.5, 0.5]).seen(), [64, 64]);
    assert_eq!(s.clone().part([0.999, 0.999, 3.0, 3.0]).crop, [2496, 1376, 0, 0]);
    let odd = Screen { size: [1367, 769], ..Default::default() };
    assert_eq!(odd.seen(), [1366, 768]);
}

#[test]
fn what_falls_out_is_said_at_once() {
    let d = dir("fallsout");
    let tape = Tape::fake(48000, true);
    let (stop, state) = (AtomicBool::new(false), Mutex::<State>::default());
    let said = |state: &Mutex<State>| state.lock().unwrap().trouble.clone();
    let taken = std::thread::scope(|s| {
        s.spawn(|| {
            let begin = Instant::now();
            while state.lock().unwrap().since.is_none() && begin.elapsed().as_secs() < 30 {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(said(&state).is_empty());
            tape.unplug();
            while said(&state).is_empty() && begin.elapsed().as_secs() < 40 {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(said(&state), [(Role::Voice, "gone".to_string())]);
            stop.store(true, Relaxed);
        });
        let shoots = vec![(Role::Screen, slow(Lens::Clock))];
        record(plan(d.clone(), Some(tape.clone())), shoots, &Player::new(Bank::default()), &state, &stop, &|| ())
    });
    assert!(taken.unwrap().unwrap().trouble.contains(&"gone".to_string()));
    clear(&d);
}

#[test]
fn a_shorter_copy_does_not_replace_a_recording() {
    let d = dir("aslong");
    let film = |name: &str, secs: &str| {
        let f = d.join(name);
        crate::media::tests::make(&["-f", "lavfi", "-i", &format!("color=red:s=64x36:r=30:d={secs}"), "-pix_fmt", "yuv420p"], &f);
        f
    };
    let (long, same, short) = (film("a.mkv", "3"), film("b.mkv", "3"), film("c.mkv", "2"));
    assert!(as_long(&same, &long) && !as_long(&short, &long) && !as_long(&d.join("none.mkv"), &long));
    clear(&d);
}
