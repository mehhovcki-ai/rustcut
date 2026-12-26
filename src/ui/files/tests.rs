use super::drafts::*;
use super::saver::Saver;
use crate::media::tests::dir;
use crate::model::Project;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

fn work(path: Option<&Path>, w: u32) -> Work {
    Work { path: path.map(Into::into), project: Arc::new(Project { w, ..Default::default() }) }
}
/// a process that another test is just starting holds copies of our locks for a moment
fn soon<T>(mut f: impl FnMut() -> Option<T>) -> T {
    (0..100).find_map(|_| f().or_else(|| (std::thread::sleep(Duration::from_millis(20)), None).1)).unwrap()
}
fn files(d: &Path) -> usize {
    std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.path().extension().is_none_or(|x| x != "lock")).count()
}

#[test]
fn drafts_belong_to_one_window() {
    let d = dir("drafts");
    let (a, b) = (Slot::new(&d).unwrap(), Slot::new(&d).unwrap());
    a.write(&work(None, 100)).unwrap();
    b.write(&work(None, 200)).unwrap();
    assert_eq!(lost(&d).len(), 0, "both windows are still there");
    drop(a); // what the system does with the lock of a killed process
    let l = soon(|| Some(lost(&d)).filter(|l| !l.is_empty()));
    assert_eq!((l.len(), l[0].work.project.w), (1, 100));
    assert_eq!(lost(&d).len(), 0, "another window offers it already");
    l.into_iter().for_each(|l| l.slot.remove());
    drop(b);
    assert_eq!(soon(|| lost(&d).pop()).work.project.w, 200);
    let p = d.join("p.rustcut");
    let one = claim(&d, &p).unwrap();
    assert!(claim(&d, &p).is_none());
    drop(one);
    soon(|| claim(&d, &p));
    crate::media::tests::clear(&d);
}

#[test]
fn a_draft_that_can_not_be_opened_is_shown_all_the_same() {
    let d = dir("baddraft");
    let film = Path::new("/films/holiday.rustcut");
    let put = |n: u32, text: &str| std::fs::write(d.join(format!("9-{n}.json")), text).unwrap();
    let good = serde_json::to_string(&work(Some(film), 640)).unwrap();
    put(1, &good);
    put(2, &good.replace("\"fps\":{\"num\":30", "\"fps\":{\"num\":0"));
    put(3, &good.replace("\"version\":1,", "\"version\":999,\"unheard\":[],"));
    put(4, "{\"path\":");
    let mut all = lost(&d);
    all.sort_by_key(|l| l.slot_name());
    let name = |l: &Lost| l.work.path.as_deref() == Some(film);
    assert_eq!(all.iter().map(name).collect::<Vec<_>>(), [true, true, true, false]);
    let words: Vec<_> = all.iter().map(|l| l.trouble.clone().unwrap_or_default()).collect();
    assert_eq!(words, ["", "it is damaged", "this project was made with a newer rustcut", "it is damaged"]);
    drop(all);
    crate::media::tests::clear(&d);
}

#[test]
fn projects_save_themselves() {
    let d = dir("saver");
    let file = d.join("p.rustcut");
    let s = Saver::new(d.clone(), || ());
    let most = Duration::from_secs(20);
    // no name yet: a draft, gone once the project has a file
    s.keep(work(None, 100), most);
    s.flush();
    assert_eq!(files(&d.join("autosave")), 1);
    s.keep(work(Some(&file), 101), most);
    s.flush();
    assert_eq!((files(&d.join("autosave")), Project::load(&file).unwrap().w), (0, 101));
    // changes that keep coming do not put the write off for ever
    for w in 0..15 {
        s.keep(work(Some(&file), 200 + w), Duration::from_millis(700));
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(Project::load(&file).unwrap().w >= 200);
    // the file can not be written: say so, and keep a draft
    let gone = d.join("gone/p.rustcut");
    s.flush(); // the last change from above may still be waiting
    s.written.try_iter().count();
    s.keep(work(Some(&gone), 300), most);
    s.flush();
    assert!(s.written.try_recv().unwrap().1.is_err());
    assert_eq!(files(&d.join("autosave")), 1);
    s.forget();
    s.flush();
    assert_eq!(files(&d.join("autosave")), 0);
    crate::media::tests::clear(&d);
}

#[test]
fn ten_backups_per_project() {
    let d = dir("backups");
    std::fs::create_dir_all(d.join("other")).unwrap();
    let (a, b) = (d.join("p.rustcut"), d.join("other/p.rustcut"));
    std::fs::write(&b, "b").unwrap();
    backup(&d.join("b"), &b);
    for i in 0..14 {
        std::fs::write(&a, format!("{i}")).unwrap();
        backup(&d.join("b"), &a);
        backup(&d.join("b"), &a); // nothing new, no second copy
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut all: Vec<String> =
        std::fs::read_dir(d.join("b/p")).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect();
    all.sort();
    assert_eq!(all, ["10", "11", "12", "13", "4", "5", "6", "7", "8", "9", "b"]);
    crate::media::tests::clear(&d);
}

#[test]
fn whatever_one_does_leaves_the_start_page() {
    use crate::render::{Gpu, Renderer};
    use crate::ui::{Action, Drop, Editor};
    let d = dir("leavestart");
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.files.looked = true; // no drafts of a real window
    ed.settings.recent.clear();
    ed.start_page();
    assert!(!ed.starting(), "nothing to show to somebody new");
    ed.settings.recent = vec![d.join("a.rustcut")];
    ed.start_page();
    assert!(ed.starting() && ed.starting());
    // a dropped file, before it is even looked at
    ed.import(vec![d.join("film.mp4")], Some(Drop { row: None, frame: 0 }));
    assert!(!ed.starting());
    ed.importing = 0;
    for a in [Action::AddText, Action::Record, Action::Deselect] {
        ed.replace_project(Project::default(), None);
        ed.show_panel = None;
        ed.start_page();
        assert!(ed.starting());
        if a == Action::Record {
            ed.show_panel = Some(crate::ui::workspace::Panel::Record)
        } else {
            ed.act(a)
        }
        assert!(!ed.starting(), "{a:?}");
    }
    crate::media::tests::clear(&d);
}

/// What is kept of files belongs to the open project and the one before it, however many were open.
#[test]
fn many_projects_do_not_pile_up() {
    use crate::audio::Heard;
    use crate::media::{probe, tests::make};
    use crate::render::{Gpu, Renderer};
    use crate::ui::Editor;
    let d = dir("pileup");
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.settings.proxies = crate::ui::settings::UseProxies::Never;
    ed.renderer.pool.keep = 1 << 30;
    let mut before = vec![];
    for i in 0..5 {
        let f = d.join(format!("{i}.mp4"));
        let sound = format!("sine={}:d=1", 200 + i * 100);
        make(&["-f", "lavfi", "-i", "testsrc=s=320x180:r=30:d=1", "-f", "lavfi", "-i", &sound, "-pix_fmt", "yuv420p"], &f);
        let mut p = Project::default();
        let id = p.id();
        p.media.push(crate::model::Media { id, ..probe(&f).unwrap() });
        let (kind, clip) = p.clip_from(id, 0).unwrap();
        p.place(kind, clip);
        ed.replace_project(p, None);
        assert_eq!(ed.renderer.pool.bytes, 0, "pictures of the project before");
        soon(|| {
            ed.tick();
            Some(()).filter(|_| ed.strips.get(&f).is_some_and(|s| s.is_some()))
        });
        assert!(ed.renderer.draw(&ed.p.clone(), 5, (320, 180), true) && ed.renderer.pool.bytes > 0);
        let m = ed.p.media[0].clone();
        soon(|| ed.bank.get(&ed.p, &m, Heard::plain()));
        before.push(m);
        assert!(ed.strips.len() <= 2, "{} files", ed.strips.len());
    }
    let heard: Vec<bool> = before.iter().map(|m| ed.bank.peek(m, Heard::plain()).is_some()).collect();
    assert_eq!(heard, [false, false, false, true, true]);
    crate::media::tests::clear(&d);
}
