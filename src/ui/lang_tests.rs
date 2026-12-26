//! What is saved is the same in every language.
use crate::lang;
use crate::model::fuzz::{Dice, start, step};
use crate::model::*;
use crate::render::{Gpu, Renderer};
use crate::ui::{Action, Editor};

/// As in its file, without the moments the clips were made. The words in the video are for people and have a test of their own.
fn saved(p: &Project) -> String {
    let all = serde_json::to_string_pretty(p).unwrap();
    all.lines().filter(|l| !["\"born\":", "\"text\":"].iter().any(|k| l.trim_start().starts_with(k))).collect::<Vec<_>>().join("\n")
}

/// a project, the settings and the list of steps after the same work in this language
fn work(code: &str) -> (String, String, Vec<String>) {
    lang::speak(code);
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.settings = Default::default();
    ed.replace_project(Project::default(), None);
    use Action::*;
    for a in [
        AddText,
        AddAdjustment,
        AddCamera,
        SelectAll,
        Copy,
        Paste,
        Split,
        Marker,
        ClipMarker,
        Group,
        Ungroup,
        NewTimeline,
        AddText,
        SelectAll,
        MakeCompound,
        OpenCompound,
        LeaveTimeline,
        MakeIndependent,
        Rename,
        Duplicate,
        OnOff,
        Stand3D,
    ] {
        ed.act(a);
        ed.settle();
        ed.seek(ed.head() + 7);
    }
    for kind in [TrackKind::Video, TrackKind::Audio] {
        ed.edit().add_track(kind);
        ed.settle();
    }
    for name in ["Group", "Reverb", "Shared"] {
        ed.edit().add_bus(name);
        ed.settle();
    }
    for s in [&SHAPE_PRESETS[0], &SHAPE_PRESETS[3]] {
        let c = s.clip(ed.p.fps);
        ed.edit().place_on_top(c);
        ed.settle();
    }
    let steps = ed.steps().0.iter().map(|s| s.to_string()).collect();
    (saved(&ed.p.packed()), serde_json::to_string_pretty(&ed.settings).unwrap(), steps)
}

#[test]
fn saved_files_are_the_same_in_every_language() {
    let (project, settings, steps) = work("en");
    for l in &lang::ALL[1..] {
        let (p, s, words) = work(l.code);
        let other: Vec<_> = project.lines().zip(p.lines()).filter(|(a, b)| a != b).collect();
        assert!(project == p, "{}: {other:?}", l.code);
        assert_eq!(settings, s, "{}", l.code);
        // the history is not saved and speaks the language
        assert_eq!(steps.len(), words.len());
        assert!(steps.iter().zip(&words).all(|(a, b)| a != b), "{steps:?} {words:?}");
    }
    // any other edit
    let edits = |code| {
        lang::speak(code);
        let (mut p, mut dice) = (start(), Dice::new(5));
        (0..200).for_each(|_| _ = step(&mut p, &mut dice));
        saved(&p)
    };
    assert_eq!(edits("en"), edits("ru"));
    // things that are followed have names, and one can put a text on them
    let followed = |code| {
        lang::speak(code);
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        let mut p = start();
        let id = p.id();
        p.tracks[0].clips = vec![Clip::new(id, Kind::Media(p.media[0].id), 0, 60)];
        ed.replace_project(p, None);
        for flat in [false, true] {
            let at = [[-0.1, -0.1], [0.1, -0.1], [0.1, 0.1], [-0.1, 0.1]];
            let trace = ed.mark_thing(id, at, flat, crate::ui::tracing::Then::Hide).unwrap();
            ed.name_thing(id, trace);
        }
        assert!(ed.p.media[0].traces.iter().any(|t| t.name == "Surface 1"));
        saved(&ed.p.packed())
    };
    assert_eq!(followed("en"), followed("ru"));
    lang::speak("en");
}

#[test]
fn russian_history_bends_its_words() {
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.settings = Default::default();
    ed.replace_project(Project::default(), None);
    lang::speak("ru");
    ed.act(Action::AddText);
    ed.settle();
    let id = ed.p.tracks.iter().flat_map(|t| &t.clips).next().unwrap().id;
    let mut say = |f: &dyn Fn(&mut Clip)| {
        f(ed.edit().clip_mut(id).unwrap());
        ed.settle();
        ed.steps().0.last().unwrap().to_string()
    };
    let one = [
        say(&|c| c.anim(Param::Opacity).v = 0.5),
        say(&|c| c.anim(Param::Scale).v = 0.5),
        say(&|c| c.anim(Param::X).v = 0.1),
        say(&|c| (c.fade_in, c.fade_out) = (5, 5)),
    ];
    let more = [
        say(&|c| (c.anim(Param::Opacity).v, c.anim(Param::Scale).v) = (0.6, 0.6)),
        say(&|c| (c.anim(Param::Opacity).v, c.anim(Param::Scale).v, c.fade_in) = (0.7, 0.7, 6)),
    ];
    lang::speak("en");
    let of = |words: &str| format!("{words}: «Ваш текст»");
    assert_eq!(one, ["Изменена непрозрачность", "Изменён размер", "Изменено положение", "Изменены затухания"].map(of));
    assert_eq!(more, ["Изменены непрозрачность и размер", "Изменены 3 настройки"].map(of));
}

#[test]
fn a_new_text_is_in_the_language_and_then_stays_as_it_is() {
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.settings = Default::default();
    ed.replace_project(Project::default(), None);
    let words = |ed: &Editor| ed.p.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.words().map(String::from)).collect::<Vec<_>>();
    lang::speak("ru");
    ed.act(Action::AddText);
    assert_eq!(words(&ed), ["Ваш текст"]);
    let file = serde_json::to_string(&*ed.p).unwrap();
    lang::speak("en");
    // for a window in English it is a text like any other, also after it was saved
    let p: Project = serde_json::from_str(&file).unwrap();
    assert_eq!(p.shown(p.tracks.iter().flat_map(|t| &t.clips).next().unwrap()), "Ваш текст");
    ed.act(Action::AddText);
    assert_eq!(words(&ed).iter().filter(|w| *w == "Text").count(), 1);
    assert!(words(&ed).contains(&"Ваш текст".into()));
    // and the other way round
    lang::speak("ru");
    assert!(words(&ed).contains(&"Text".into()));
    lang::speak("en");
}

#[test]
fn the_list_of_steps_changes_its_language() {
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.settings = Default::default();
    ed.replace_project(Project::default(), None);
    for _ in 0..3 {
        ed.act(Action::AddText);
        ed.settle();
    }
    ed.undo();
    let words = |ed: &Editor| ed.steps().0.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let english = words(&ed);
    ed.settings.language = "ru".into();
    ed.speak();
    let russian = words(&ed);
    assert!(english.iter().zip(&russian).all(|(a, b)| a != b), "{english:?} {russian:?}");
    ed.settings.language = "en".into();
    ed.speak();
    assert_eq!(words(&ed), english);
}
