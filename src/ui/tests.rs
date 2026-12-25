//! The editor as a whole, without a window: random edits and commands, and whether undo, picture and sound hold.
use crate::audio::Mixer;
use crate::media::tests::{clear, dir, make};
use crate::model::fuzz::{Dice, sound, start, step};
use crate::model::*;
use crate::render::{Gpu, Renderer};
use crate::ui::{Action, Editor};
use std::sync::Arc;

#[test]
fn random_commands_can_be_undone() {
    let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let d = dir("commands");
    let video = |secs: &str| format!("testsrc=s=64x36:r=30:d={secs}");
    let tone = |secs: &str| format!("sine=440:d={secs}");
    let make = |name: &str, args: &[&str]| {
        let f = d.join(name);
        make(args, &f);
        f
    };
    let files = [
        make("a.mp4", &["-f", "lavfi", "-i", &video("10"), "-f", "lavfi", "-i", &tone("10"), "-pix_fmt", "yuv420p"]),
        make("b.mp4", &["-f", "lavfi", "-i", &video("0.21"), "-pix_fmt", "yuv420p"]),
        make(
            "c.mkv",
            &[
                "-f",
                "lavfi",
                "-i",
                &video("3.337"),
                "-f",
                "lavfi",
                "-i",
                &tone("3.3"),
                "-map",
                "0",
                "-map",
                "1",
                "-map",
                "1",
                "-map",
                "1",
                "-pix_fmt",
                "yuv420p",
            ],
        ),
        make("d.png", &["-f", "lavfi", "-i", &video("1"), "-frames:v", "1"]),
        make("e.wav", &["-f", "lavfi", "-i", &tone("61.7")]),
    ];
    let mut first = start();
    first.media.iter_mut().zip(&files).for_each(|(m, f)| m.path = f.clone());

    // no dialogs, no files, no windows
    use Action::*;
    let no = [New, Open, Save, SaveAs, Import, Export, Settings, Undo, Redo, SourceInsert, SourceOverwrite, SourceEnd, Fullscreen];
    let acts: Vec<Action> = Action::ALL.iter().copied().filter(|a| !no.contains(a)).collect();

    let ctx = eframe::egui::Context::default();
    let mut ed = Editor::new(ctx, Renderer::new(Gpu::headless().unwrap()));
    ed.settings.undo_steps = 10_000;
    let (mut mixer, mut block) = (Mixer::new(None), vec![[0f32; 2]; 700]);
    let begin = std::time::Instant::now();
    let more = |seed| number("FUZZ_SECS").map_or(seed <= 12, |s| begin.elapsed().as_secs() < s);
    let mut seed = number("FUZZ_SEED").unwrap_or(1);
    while more(seed) {
        let mut dice = Dice::new(seed);
        ed.replace_project(first.clone(), None);
        let mut states = vec![ed.p.clone()];
        for n in 0..80 {
            let clips: Vec<Id> = ed.p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
            if dice.below(3) == 0 {
                ed.sel = (0..dice.below(4)).filter_map(|_| dice.pick(&clips)).collect();
                let f = dice.frame(ed.p.duration());
                ed.seek(f);
            }
            let what = match dice.below(4) {
                0 | 1 => step(ed.edit(), &mut dice),
                2 => {
                    // several steps of one drag count once
                    let (sel, by) = (ed.selected(), dice.below(200) as i64 - 100);
                    for part in [3, 2, 1] {
                        ed.redo_drag(|p| p.move_clips(&sel, by / part, TrackKind::Video, 0));
                    }
                    format!("drag {sel:?} by {by}")
                }
                _ => {
                    let a = dice.pick(&acts).unwrap();
                    ed.act(a);
                    format!("{a:?} at {}", ed.head())
                }
            };
            ed.play(0.0);
            ed.settle();
            if **states.last().unwrap() != *ed.p {
                states.push(ed.p.clone());
            }
            if let Err(e) = sound(&ed.p) {
                panic!("seed {seed}, edit {n}, {what}\n{e}");
            }
            // decoders of all the clips that ever were would be too many
            if n % 8 == 0 {
                let f = dice.frame(ed.p.duration());
                ed.renderer.pool.step = dice.below(5) as i64 - 2;
                let p = ed.p.clone();
                ed.renderer.draw(&p, f, (160, 90), false);
                ed.renderer.pool.close_unused(std::time::Duration::ZERO);
                mixer.mix(&p, &ed.bank, p.fps.sample(f), if dice.yes() { 1 } else { -1 }, &mut block);
                assert!(block.iter().flatten().all(|v| v.is_finite()), "seed {seed}, edit {n}: {what}");
            }
            if ed.p.duration() > 5_000_000 {
                break;
            }
        }
        let last = ed.p.clone();
        for want in states.iter().rev().skip(1) {
            ed.undo();
            assert!(*ed.p == **want, "seed {seed}: undo gives another project");
        }
        assert!(!ed.can_undo());
        while ed.can_redo() {
            ed.redo();
        }
        assert!(*ed.p == *last && !Arc::ptr_eq(&ed.p, &states[0]), "seed {seed}: redo gives another project");
        seed += 1;
    }
    println!("{} projects", seed - 1);
    drop(ed);
    clear(&d);
}
