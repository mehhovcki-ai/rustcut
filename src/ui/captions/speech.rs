//! Optional local speech recognition. The model and language choices live only in this session.
//! A project can never specify an executable or make the editor start transcribing.
use super::{Cue, Format, add};
use crate::audio::{Bank, Mixer};
use crate::export::WorkDir;
use crate::media;
use crate::model::{Fps, Project, SR, plain};
use crate::ui::{Editor, Msg, theme};
use eframe::egui::{self, TextEdit, Ui};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[derive(Default, Clone)]
struct Options {
    model: PathBuf,
    language: String,
    prompt: String,
    translate: bool,
    cpu: bool,
    marked: bool,
}

#[derive(Default)]
struct Job {
    stop: AtomicBool,
    mixed: AtomicUsize,
    finished: AtomicBool,
}

#[derive(Clone)]
struct Pending {
    start: i64,
    fps: Fps,
    cues: Arc<Vec<Cue>>,
    name: &'static str,
}

fn id() -> egui::Id {
    egui::Id::unique("local speech")
}

impl Editor {
    /// Wait briefly on exit for the worker to stop its child and remove temporary speech.
    pub fn stop_transcription(&self) {
        if let Some(job) = self.ctx.data(|d| d.get_temp::<Arc<Job>>(id())) {
            job.stop.store(true, Relaxed);
            let start = Instant::now();
            while !job.finished.load(Relaxed) && start.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

fn installed() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let name = format!("whisper-cli{}", std::env::consts::EXE_SUFFIX);
    // Windows otherwise searches the working folder before PATH.
    std::env::split_paths(&path).filter(|p| p.is_absolute()).map(|p| p.join(&name)).find(|p| p.is_file())
}

fn command(cli: &Path, opts: &Options, wav: &Path, out: &Path) -> Result<Command, String> {
    let lang = opts.language.trim();
    let lang = if lang.is_empty() { "auto" } else { lang };
    if lang != "auto" && (!(2..=3).contains(&lang.len()) || !lang.bytes().all(|c| c.is_ascii_lowercase())) {
        return Err("Use a language code such as en or pl, or leave it empty to detect".into());
    }
    let mut cmd = Command::new(cli);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    cmd.arg("-m").arg(&opts.model).args(["-l", lang, "-osrt", "-of"]).arg(out).arg("-f").arg(wav);
    if opts.cpu {
        cmd.arg("-ng");
    }
    if opts.translate {
        cmd.arg("-tr");
    }
    if !opts.prompt.trim().is_empty() {
        cmd.arg("--prompt").arg(opts.prompt.trim());
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    Ok(cmd)
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

impl Running {
    fn finish(mut self, job: &Job, problem: &str) -> Result<(), String> {
        while !job.stop.load(Relaxed) {
            if let Some(status) = self.0.try_wait().map_err(|e| e.to_string())? {
                return if status.success() { Ok(()) } else { Err(problem.into()) };
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        Err("Cancelled".into())
    }
}

/// Render the audible timeline first. Trims, edits, speed, mute and track effects are already in it.
fn mix(p: &Project, bank: &Bank, job: &Job, (from, to): (i64, i64), wav: &Path) -> Result<(), String> {
    if to <= from || !p.tracks.iter().any(|t| p.hears(t) && t.clips.iter().any(|c| p.sounds(c) && c.start < to && c.end() > from)) {
        return Err("There is no sound to transcribe here".into());
    }
    let _all = bank.wait_all(p, &job.stop)?;
    let mut cmd = media::ffmpeg();
    cmd.args(["-f", "f32le", "-ar", &SR.to_string(), "-ac", "2", "-i", "pipe:0", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"])
        .arg(media::input(wav))
        .stdin(Stdio::piped());
    let mut child = Running(cmd.spawn().map_err(|e| format!("Could not start ffmpeg. {e}"))?);
    let mut pipe = child.0.stdin.take().unwrap();
    let mut mixer = Mixer::new(None);
    let (a, b) = (p.fps.sample(from), p.fps.sample(to));
    let mut block = vec![[0.0f32; 2]; SR as usize];
    let mut at = a;
    while at < b && !job.stop.load(Relaxed) {
        let n = (b - at).min(SR) as usize;
        if !mixer.mix(p, bank, at, 1, &mut block[..n]) {
            return Err("The sound is not ready yet".into());
        }
        pipe.write_all(bytemuck::cast_slice(&block[..n])).map_err(|e| plain(&e))?;
        at += n as i64;
        job.mixed.store(((at - a) * 100 / (b - a)) as usize, Relaxed);
    }
    drop(pipe);
    child.finish(job, "Could not prepare the sound for recognition")
}

fn transcribe(
    p: &Project,
    bank: &Bank,
    job: &Job,
    range: (i64, i64),
    recognize: impl FnOnce(&Path, &Path) -> Result<(), String>,
) -> Result<Vec<Cue>, String> {
    let dir = WorkDir::new(&std::env::temp_dir()).map_err(|e| plain(&e))?;
    let wav = dir.path().join("speech.wav");
    let out = dir.path().join("words");
    mix(p, bank, job, range, &wav)?;
    if job.stop.load(Relaxed) {
        return Err("Cancelled".into());
    }
    recognize(&wav, &out)?;
    let input = std::fs::read_to_string(out.with_extension("srt")).map_err(|e| format!("Could not read the transcript. {e}"))?;
    let mut cues = Format::Srt.parse(&input, p.fps)?;
    cues.retain_mut(|c| {
        c.end = c.end.min(range.1 - range.0);
        c.text = c.text.trim().to_owned();
        c.start < c.end
    });
    if cues.is_empty() {
        return Err("No speech was found in the chosen range".into());
    }
    Ok(cues)
}

fn begin(ed: &Editor, opts: Options, range: (i64, i64)) {
    let job = Arc::new(Job::default());
    ed.ctx.data_mut(|d| d.insert_temp(id(), job.clone()));
    let (p, bank) = (ed.p.clone(), ed.bank.clone());
    ed.spawn(move || {
        let run = || {
            let cli = installed().ok_or("Install whisper-cli on PATH and restart RustCut to transcribe locally")?;
            if !opts.model.is_absolute() || !opts.model.is_file() {
                return Err("Choose a local whisper.cpp model file".into());
            }
            transcribe(&p, &bank, &job, range, |wav, out| {
                let mut cmd = command(&cli, &opts, wav, out)?;
                let child = cmd.spawn().map_err(|e| format!("Could not start whisper-cli. {e}"))?;
                Running(child).finish(&job, "whisper-cli failed. Check the model, language and available memory")
            })
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
            .unwrap_or_else(|_| Err("RustCut could not finish transcription".into()));
        job.finished.store(true, Relaxed);
        Msg::Do(Box::new(move |ed| {
            ed.ctx.data_mut(|d| d.remove::<Arc<Job>>(id()));
            if job.stop.load(Relaxed) {
                ed.say("Transcription cancelled");
                return;
            }
            let name = if opts.translate { "English translation" } else { "Speech" };
            match result {
                Err(e) => ed.complain(e),
                Ok(cues) => deliver(ed, &p, range.0, name, cues),
            }
        }))
    });
}

fn deliver(ed: &mut Editor, source: &Project, start: i64, name: &'static str, cues: Vec<Cue>) {
    if *ed.p == *source {
        add(ed, cues, start, name);
    } else {
        let pending = Pending { start, fps: source.fps, cues: Arc::new(cues), name };
        ed.ctx.data_mut(|d| d.insert_temp(id(), pending));
        ed.say("The timeline changed. Review the transcript in Text > Captions > Speech before adding it");
    }
}

pub(super) fn button(ed: &mut Editor, ui: &mut Ui) {
    if let Some(job) = ui.data(|d| d.get_temp::<Arc<Job>>(id())) {
        let n = job.mixed.load(Relaxed);
        let stage = if n < 100 { format!("Preparing sound · {n}%") } else { "Listening to speech".into() };
        if ui.button("Stop").on_hover_text(stage + " · Cancel transcription").clicked() {
            job.stop.store(true, Relaxed);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(300));
        return;
    }
    let button = ui.button("Speech").on_hover_text("Create captions from speech on this PC");
    egui::Popup::menu(&button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(310.0);
        if let Some(pending) = ui.data(|d| d.get_temp::<Pending>(id())) {
            ui.label("The timeline changed while transcribing");
            ui.weak(format!("{} captions starting at {}", pending.cues.len(), crate::ui::transport::timecode(pending.fps, pending.start)));
            egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                for c in pending.cues.iter().take(6) {
                    ui.label(&c.text);
                }
            });
            ui.horizontal(|ui| {
                let use_now = ui
                    .add_enabled(pending.fps == ed.p.fps, egui::Button::new("Add to this edit"))
                    .on_disabled_hover_text("Go back to the original frame rate first")
                    .clicked();
                if use_now || ui.button("Discard").clicked() {
                    ui.data_mut(|d| d.remove::<Pending>(id()));
                    if use_now {
                        add(ed, (*pending.cues).clone(), pending.start, pending.name);
                    }
                    ui.close();
                }
            });
            return;
        }
        let mut opts = ui.data(|d| d.get_temp::<Options>(id())).unwrap_or_default();
        ui.heading("Automatic captions");
        ui.weak("Requires whisper-cli on PATH and a local whisper.cpp model. RustCut sends no audio online.");
        if ui.button("Choose model").clicked() {
            ed.spawn(|| {
                let model = rfd::FileDialog::new().add_filter("Whisper model", &["bin"]).pick_file();
                Msg::Do(Box::new(move |ed| {
                    if let Some(path) = model {
                        ed.ctx.data_mut(|d| d.get_temp_mut_or_default::<Options>(id()).model = path);
                    }
                }))
            });
        }
        if let Some(name) = opts.model.file_name() {
            ui.add(egui::Label::new(name.to_string_lossy()).truncate()).on_hover_text(opts.model.display().to_string());
        }
        ui.add(TextEdit::singleline(&mut opts.language).hint_text("Language · blank to detect, or en, pl…").desired_width(f32::INFINITY));
        ui.add(TextEdit::singleline(&mut opts.prompt).hint_text("Names and terms, optional").desired_width(f32::INFINITY));
        ui.checkbox(&mut opts.cpu, "Use CPU only");
        ui.checkbox(&mut opts.translate, "Translate speech into English");
        if ed.p.range.is_some() {
            ui.checkbox(&mut opts.marked, "Only the marked range");
        }
        let range = ed.p.range.filter(|_| opts.marked).unwrap_or((0, ed.p.duration()));
        let range = (range.0, range.1.min(ed.p.duration()));
        if range.1 <= range.0 {
            ui.colored_label(theme::KEY, "Add sound to the timeline first");
        }
        let on = range.0 < range.1 && !opts.model.as_os_str().is_empty();
        if ui.add_enabled(on, egui::Button::new("Transcribe")).clicked() {
            begin(ed, opts.clone(), range);
            ui.close();
        }
        ui.data_mut(|d| d.insert_temp(id(), opts));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::{clear, dir, make};
    use crate::render::{Gpu, Renderer};

    #[test]
    fn speech_cli_uses_separate_arguments_and_optional_language_hints() {
        let options = Options {
            model: PathBuf::from("a model.bin"),
            prompt: "Two names & one term".into(),
            language: "pl".into(),
            cpu: true,
            translate: true,
            marked: true,
        };
        let build = |o: &Options| command(Path::new("whisper-cli"), o, Path::new("sound.wav"), Path::new("my words"));
        let cmd = build(&options).unwrap();
        let args = cmd.get_args().map(|s| s.to_str().unwrap()).collect::<Vec<_>>();
        assert_eq!(
            args,
            [
                "-m",
                "a model.bin",
                "-l",
                "pl",
                "-osrt",
                "-of",
                "my words",
                "-f",
                "sound.wav",
                "-ng",
                "-tr",
                "--prompt",
                "Two names & one term"
            ]
        );
        assert!(build(&Options { language: "-f".into(), ..Default::default() }).is_err());
        let defaults = build(&Options::default()).unwrap();
        let args = defaults.get_args().map(|s| s.to_str().unwrap()).collect::<Vec<_>>();
        assert!(args.contains(&"auto") && !args.contains(&"-ng") && !args.contains(&"-tr"));
    }

    #[test]
    fn speech_mixes_the_range_and_inserts_a_fixture_transcript_at_its_time() {
        let d = dir("speech-fixture");
        let tone = d.join("tone.wav");
        make(&["-f", "lavfi", "-i", "sine=550:r=48000:d=2"], &tone);
        let mut p = Project::default();
        crate::export::tests::put(&mut p, 1, &tone, 0, 60, 0);
        let bank = Bank::default();
        let job = Job::default();
        let mut working = PathBuf::new();
        // This tests the real mix, resampling, cue timing and hand-off. No speech engine or weights are installed.
        let cues = transcribe(&p, &bank, &job, (9, 27), |wav, out| {
            working = wav.parent().unwrap().to_path_buf();
            let mut probe = media::tool("ffprobe");
            probe.args(["-v", "error", "-show_streams", "-of", "json"]);
            media::open(&mut probe, wav);
            let output = probe.stdout(Stdio::piped()).output().unwrap();
            let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            let s = &info["streams"][0];
            assert_eq!(s["codec_name"], "pcm_s16le");
            assert_eq!(s["channels"], 1);
            assert_eq!(s["sample_rate"], "16000");
            assert_eq!(s["duration_ts"], 9600);
            let audio = std::fs::read(wav).unwrap();
            assert!(audio.chunks_exact(2).filter(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 300).count() > 2000);
            let fixture = "1\n00:00:00,100 --> 00:00:00,800\n  Test · pierwszy\n\n2\n00:00:01,000 --> 00:00:02,000\nPast end\n";
            std::fs::write(out.with_extension("srt"), fixture).map_err(|e| plain(&e))
        })
        .unwrap();
        assert!(!working.exists());
        assert_eq!(cues, [Cue { start: 3, end: 18, text: "Test · pierwszy".into() }]);
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        ed.replace_project(p.clone(), None);
        deliver(&mut ed, &p, 9, "Speech", cues.clone());
        ed.settle();
        let c = &ed.p.tracks[2].clips[0];
        assert_eq!((c.start, c.end()), (12, 27));
        assert_eq!(super::super::words(c), Some("Test · pierwszy"));
        // A later result must not alter an edit made while the worker was running.
        let before = ed.p.clone();
        deliver(&mut ed, &p, 9, "Speech", cues);
        assert_eq!(*ed.p, *before);
        assert!(ed.ctx.data(|d| d.get_temp::<Pending>(id())).is_some());
        ed.undo();
        assert_eq!(*ed.p, p);
        job.stop.store(true, Relaxed);
        assert!(transcribe(&p, &bank, &job, (9, 27), |_, _| panic!("cancelled job reached inference")).is_err());
        p.tracks[1].mute = true;
        assert!(transcribe(&p, &bank, &Job::default(), (9, 27), |_, _| panic!("no sound should reach inference")).is_err());
        clear(&d);
    }
}
