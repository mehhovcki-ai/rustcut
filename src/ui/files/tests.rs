use super::drafts::*;
use super::saver::{CHANGED, Known, Saver};
use crate::media::tests::dir;
use crate::model::{Project, replace_file};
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
fn projects_save_themselves() {
    let d = dir("saver");
    let file = d.join("p.rustcut");
    let s = Saver::new(d.clone(), Known::default(), || ());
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

#[test]
fn what_somebody_else_wrote_is_not_lost() {
    let d = dir("clash");
    let file = d.join("p.rustcut");
    let (mine, theirs) = (Known::default(), Project { w: 640, ..Default::default() });
    let s = Saver::new(d.clone(), mine.clone(), || ());
    let write = |w| {
        s.keep(work(Some(&file), w), Duration::from_secs(20));
        s.flush();
        s.written.try_iter().last().unwrap().1
    };
    work(None, 100).project.save(&file).unwrap();
    mine.set(Some(&file));
    write(101).unwrap();
    write(102).unwrap();
    theirs.save(&file).unwrap();
    assert_eq!(write(103).unwrap_err(), CHANGED);
    assert_eq!((Project::load(&file).unwrap().w, files(&d.join("autosave"))), (640, 1), "theirs is in the file, ours is a draft");
    // written again without a change is still the same
    work(None, 102).project.save(&file).unwrap();
    write(104).unwrap();
    theirs.save(&file).unwrap();
    assert!(write(105).is_err());
    mine.set(None);
    write(106).unwrap();
    let kept = std::fs::read_dir(d.join("backups/p")).unwrap().map(|e| Project::load(&e.unwrap().path()).unwrap().w);
    assert!(kept.collect::<Vec<_>>().contains(&640), "theirs can be found again");
    assert_eq!((Project::load(&file).unwrap().w, files(&d.join("autosave"))), (106, 0));
    crate::media::tests::clear(&d);
}

#[test]
fn a_clock_that_was_wrong_costs_no_backups() {
    let d = dir("clock");
    let p = d.join("p.rustcut");
    let all = || {
        let mut all: Vec<_> = std::fs::read_dir(d.join("b/p")).unwrap().map(|e| e.unwrap().path()).collect();
        all.sort();
        all
    };
    for i in 0..10 {
        std::fs::write(&p, format!("future {i}")).unwrap();
        backup(&d.join("b"), &p);
        let new = all().pop().unwrap();
        let name = new.file_name().unwrap().to_str().unwrap().to_string();
        let number = name.rsplit([' ', '.']).nth(1).unwrap();
        if i == 0 {
            std::fs::rename(&new, new.with_file_name(name.replace(number, "4000000000000"))).unwrap();
        }
    }
    for i in 0..4 {
        std::fs::write(&p, format!("now {i}")).unwrap();
        backup(&d.join("b"), &p);
    }
    let last: Vec<_> = all().iter().rev().take(4).map(|p| std::fs::read_to_string(p).unwrap()).collect();
    assert_eq!((last, all().len()), (vec!["now 3".into(), "now 2".into(), "now 1".into(), "now 0".into()], 10));
    crate::media::tests::clear(&d);
}

#[test]
fn odd_names_are_saved_and_backed_up() {
    let d = dir("names");
    let long = "Ж".repeat(120);
    for name in [long.as_str(), "%s 'a' $(x) #1", "-n", " .hidden", "日本語 🎬", "a.b.c"] {
        let p = d.join(format!("{name}.rustcut"));
        for w in [100, 200] {
            work(None, w).project.save(&p).unwrap();
            backup(&d.join("b"), &p);
        }
        assert_eq!(Project::load(&p).unwrap().w, 200);
    }
    let kept = std::fs::read_dir(d.join("b")).unwrap().map(|f| files(&f.unwrap().path())).collect::<Vec<_>>();
    assert_eq!(kept, [2; 6]);
    assert_eq!(files(&d), 7, "nothing unfinished is left");
    crate::media::tests::clear(&d);
}

#[cfg(unix)]
#[test]
fn a_link_and_its_rights_stay() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let d = dir("link");
    let (real, link) = (d.join("real.rustcut"), d.join("link.rustcut"));
    replace_file(&real, b"a").unwrap();
    std::fs::set_permissions(&real, PermissionsExt::from_mode(0o600)).unwrap();
    symlink(&real, &link).unwrap();
    replace_file(&link, b"b").unwrap();
    assert_eq!((std::fs::read(&real).unwrap(), link.is_symlink()), (b"b".to_vec(), true));
    assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    let one = claim(&d, &link).unwrap();
    assert!(claim(&d, &real).is_none(), "the same project under another name");
    drop(one);
    std::fs::set_permissions(&d, PermissionsExt::from_mode(0o500)).unwrap();
    if std::fs::File::create(d.join("x")).is_err() {
        assert!(replace_file(&real, b"c").is_err());
        assert_eq!(std::fs::read(&real).unwrap(), b"b");
    }
    std::fs::set_permissions(&d, PermissionsExt::from_mode(0o700)).unwrap();
    crate::media::tests::clear(&d);
}

#[cfg(windows)]
#[test]
fn a_file_that_is_held_for_a_moment_is_saved() {
    let d = dir("moment");
    let p = d.join("p.rustcut");
    replace_file(&p, b"a").unwrap();
    let held = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::File::options().read(true), 1).open(&p).unwrap();
    let let_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(held);
    });
    replace_file(&p, b"b").unwrap();
    let_go.join().unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), b"b");
    let deep = (0..12).fold(d.clone(), |d, _| d.join("a folder with a long name"));
    std::fs::create_dir_all(&deep).unwrap();
    replace_file(&deep.join("p.rustcut"), b"c").unwrap();
    assert_eq!(std::fs::read(deep.join("p.rustcut")).unwrap(), b"c");
    crate::media::tests::clear(&d);
}

#[test]
fn a_yes_to_a_computer_counts_everywhere() {
    use crate::model::{Media, away::held};
    use crate::render::{Gpu, Renderer};
    use crate::ui::Editor;
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    // the settings of the tests stay on the disk
    let computer = format!("far-away-{}", std::process::id());
    let far = &format!(r"\\{computer}\films\a.mp4");
    let mut p =
        Project { media: vec![Media { id: 1, path: far.into(), dur: 1.0, ..Default::default() }], next_id: 5, ..Default::default() };
    p.check().unwrap();
    ed.replace_project(p, None);
    ed.edit().w = 640;
    ed.commit();
    ed.look_for_missing();
    assert!(held(&ed.p.media[0].path) && ed.files.show_missing);
    ed.connect(&computer);
    assert_eq!((ed.p.media[0].path.as_path(), ed.saved.media[0].path.as_path()), (Path::new(far), Path::new(far)));
    ed.undo();
    assert_eq!((ed.p.w, ed.p.media[0].path.as_path()), (1920, Path::new(far)));
    assert!(ed.settings.computers.contains(&computer));
}
