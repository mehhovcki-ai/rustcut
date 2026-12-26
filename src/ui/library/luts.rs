//! LUTs people brought along: .cube files in a folder next to the settings, so they are there in every project. One on a
//! clip is a look like any other.
use super::looks;
use crate::model::*;
use crate::ui::Editor;
use crate::ui::editor::Msg;
use crate::ui::settings::config_dir;
use crate::ui::widgets::{icon_at, icons};
use eframe::egui::{self, Rect, Response, Ui};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// the group in the list of looks
pub const GROUP: &str = "LUTs";
/// Read tables that stay in memory. A page of cards has fewer.
const KEPT: usize = 64;

#[derive(Default)]
pub struct State {
    /// name and file of all there are, and when that was looked up
    files: Vec<(String, PathBuf)>,
    looked: Option<Instant>,
    /// those that were asked for last: None while it is being read, or can not be
    read: Vec<(PathBuf, Option<Arc<Cube>>)>,
}

fn folder() -> PathBuf {
    config_dir().join("presets").join("luts")
}

pub fn is_lut(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cube"))
}

fn name_of(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn list(dir: &Path) -> Vec<(String, PathBuf)> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path());
    let mut all: Vec<_> = all.filter(|p| is_lut(p)).map(|p| (name_of(&p), p)).collect();
    all.sort_by_key(|f| f.0.to_lowercase());
    all
}

/// every LUT by its name
pub fn all(ed: &mut Editor) -> Vec<(String, PathBuf)> {
    let s = &mut ed.luts;
    if s.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
        (s.files, s.looked) = (list(&folder()), Some(Instant::now()));
    }
    s.files.clone()
}

/// The table in a file. None as long as it is not read, the window is drawn again when it is.
pub fn table(ed: &mut Editor, path: &Path) -> Option<Arc<Cube>> {
    let read = &mut ed.luts.read;
    if let Some(i) = read.iter().position(|r| r.0 == path) {
        let r = read.remove(i);
        read.push(r);
        return read.last().unwrap().1.clone();
    }
    if read.len() >= KEPT {
        read.remove(0);
    }
    read.push((path.into(), None));
    let path = path.to_path_buf();
    ed.spawn(move || {
        let made = Cube::load(&path).ok().map(Arc::new);
        Msg::Do(Box::new(move |ed| ed.luts.read.iter_mut().filter(|r| r.0 == path).for_each(|r| r.1 = made.clone())))
    });
    None
}

/// the effect that shows this table, as a look with this name
pub fn effect(name: &str, table: Arc<Cube>) -> VisualEffect {
    let kind = EffectKind::find(LUT).unwrap();
    VisualEffect { look: format!("lut {name}"), lut: Some(table.into()), ..VisualEffect::new(1, kind) }
}

/// Copies a file into the folder, unless it is in there already. Gives its name there.
fn keep(from: &Path, dir: &Path) -> Result<(String, Cube), String> {
    let name = name_of(from);
    let cube = Cube::load(from).map_err(|e| format!("{name}: {e}"))?;
    let write = || -> std::io::Result<String> {
        let bytes = std::fs::read(from)?;
        std::fs::create_dir_all(dir)?;
        for i in 1.. {
            let name = if i == 1 { name.clone() } else { format!("{name} {i}") };
            let to = dir.join(format!("{name}.cube"));
            if !to.exists() {
                replace_file(&to, &bytes)?;
                return Ok(name);
            }
            if std::fs::read(&to)? == bytes {
                return Ok(name);
            }
        }
        unreachable!()
    };
    let kept = write().map_err(|e| format!("{name}: {}", plain(&e)))?;
    let cube = cube.named(&kept);
    Ok((kept, cube))
}

/// what happens with a new one when it came alone
pub type Put = Box<dyn FnOnce(&mut Editor, &str, Arc<Cube>) + Send>;

/// Put it on these clips. None when there are none, then it only goes into the folder.
pub fn on(clips: BTreeSet<Id>) -> Option<Put> {
    if clips.is_empty() {
        return None;
    }
    Some(Box::new(|ed, name, t| {
        looks::wear(ed, clips, &[effect(name, t)]);
        ed.say(tf!("{name} is on the clip. It is in Looks too, under LUTs"));
    }))
}

/// New files for the folder.
pub fn add(ed: &mut Editor, files: Vec<PathBuf>, put: Option<Put>) {
    ed.spawn_here(move || {
        let (good, bad): (Vec<_>, Vec<_>) = files.iter().map(|f| keep(f, &folder())).partition(|r| r.is_ok());
        let mut good: Vec<_> = good.into_iter().flatten().collect();
        Msg::Do(Box::new(move |ed| {
            ed.luts.looked = None;
            // a folder full of something else would fill the window
            bad.into_iter().filter_map(|b| b.err()).take(3).for_each(|e| ed.complain(e));
            match good.len() {
                0 => {}
                1 => {
                    let (name, cube) = good.remove(0);
                    match put {
                        Some(put) => put(ed, &name, Arc::new(cube)),
                        None => ed.say(tf!("{name} is in Looks now, under LUTs")),
                    }
                }
                n => ed.say(tf!("{n} LUTs are in Looks now, under LUTs")),
            }
        }))
    });
}

/// one of those in the folder, on these clips
pub fn wear(ed: &mut Editor, clips: BTreeSet<Id>, name: String, path: PathBuf) {
    ed.spawn_here(move || {
        let made = Cube::load(&path);
        Msg::Do(Box::new(move |ed| match made {
            Ok(t) => looks::wear(ed, clips, &[effect(&name, Arc::new(t))]),
            Err(e) => ed.complain(format!("{name}: {e}")),
        }))
    });
}

/// ask for files
pub fn choose(ed: &Editor, put: Option<Put>) {
    ed.spawn_here(move || {
        let files = rfd::FileDialog::new().add_filter("LUT", &["cube", "CUBE"]).pick_files().unwrap_or_default();
        Msg::Do(Box::new(move |ed| {
            if !files.is_empty() {
                add(ed, files, put)
            }
        }))
    });
}

/// a button that asks for files
pub fn button(ed: &mut Editor, ui: &Ui, rect: Rect, put: Option<Put>) {
    let hint = t!("Add LUTs, .cube files. Dropping them on the window works too");
    if icon_at(ui, rect, ui.scope_id().with("add luts"), icons::FOLDER_OPEN, None, hint).on_hover_text(hint).clicked() {
        choose(ed, put);
    }
}

/// what can be done with the file of a card
pub fn menu(ed: &mut Editor, ui: &mut Ui, dots: Rect, r: &Response, (name, path): (&str, &Path), more: impl Fn(&mut Ui)) {
    let what = tf!("Delete {name}");
    let dots = icon_at(ui, dots, r.id.with("dots"), icons::DOTS_THREE, None, &what).on_hover_text(&what);
    // Clips have the table itself, they do not need the file
    let mut choices = |ui: &mut Ui| {
        more(ui);
        ui.menu_button(t!("Delete"), |ui| {
            if ui.button(tf!("Delete {name} for good")).clicked() {
                if let Err(e) = std::fs::remove_file(path) {
                    ed.complain(tf!("Could not delete {name}: {}", plain(&e)));
                }
                ed.luts.looked = None;
                ui.close();
            }
        });
    };
    r.context_menu(&mut choices);
    egui::Popup::menu(&dots).show(&mut choices);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_kept_once_and_replaces_no_other() {
        let d = crate::media::tests::dir("luts");
        let (from, to) = (d.join("from"), d.join("to"));
        std::fs::create_dir_all(&from).unwrap();
        let file = from.join("Żółty film.CUBE");
        std::fs::write(&file, Cube::plain(2).text()).unwrap();
        assert_eq!(keep(&file, &to).unwrap().0, "Żółty film");
        assert_eq!(keep(&file, &to).unwrap().0, "Żółty film");
        std::fs::write(&file, Cube::plain(3).text()).unwrap();
        let (name, cube) = keep(&file, &to).unwrap();
        assert_eq!((name.as_str(), cube.side), ("Żółty film 2", 3));
        assert_eq!(cube, Cube::load(&to.join("Żółty film 2.cube")).unwrap());
        assert_eq!(list(&to).into_iter().map(|f| f.0).collect::<Vec<_>>(), ["Żółty film", "Żółty film 2"]);
        std::fs::write(&file, "hello").unwrap();
        assert!(keep(&file, &to).unwrap_err().starts_with("Żółty film: this is no LUT"));
        assert_eq!(list(&to).len(), 2);
        crate::media::tests::clear(&d);
    }
}
