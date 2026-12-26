//! What people save under a name to use it again: stacks of effects, curves, animations. Each one is a small file in
//! the folder of the settings, and the same file can be given to somebody else.
use crate::model::*;
use crate::ui::settings::config_dir;
use crate::ui::theme;
use crate::ui::widgets::{icon_at, icons};
use eframe::egui::{self, Button, Context, Id as UiId, Rect, Response, TextEdit, Ui, vec2};
use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub trait Saved: Serialize + DeserializeOwned + Clone + Send + Sync + 'static {
    const FOLDER: &'static str;
    /// what is said about a file that is something else
    const NOT: &'static str;
    /// these files get handed around, so they are checked like a project
    fn check(&mut self) -> Result<(), String>;
    fn text(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(self)
    }
}

impl Saved for Vec<VisualEffect> {
    const FOLDER: &'static str = "effects";
    const NOT: &'static str = "this is not a saved set of effects";
    fn check(&mut self) -> Result<(), String> {
        tidy_effects(self);
        Ok(())
    }
    /// here the table of a LUT is part of its effect, there is no project that has it
    fn text(&self) -> serde_json::Result<Vec<u8>> {
        let mut all = serde_json::to_value(self)?;
        for (i, e) in self.iter().enumerate() {
            if let Some(table) = e.lut.as_ref().and_then(|l| l.table.as_ref()) {
                all[i]["lut"] = serde_json::to_value(table)?;
            }
        }
        serde_json::to_vec(&all)
    }
}

impl Saved for Ease {
    const FOLDER: &'static str = "curves";
    const NOT: &'static str = "this is not a saved curve";
    fn check(&mut self) -> Result<(), String> {
        self.tidy();
        Ok(())
    }
}

/// an animation, see `Project::moves_of`
impl Saved for Project {
    const FOLDER: &'static str = "animations";
    const NOT: &'static str = "this is not a saved animation";
    fn check(&mut self) -> Result<(), String> {
        Project::check(self)?;
        self.moving_clip().map(|_| ()).ok_or(t!("nothing moves in it").into())
    }
    fn text(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(&self.packed())
    }
}

pub struct Item<T> {
    pub name: String,
    pub path: PathBuf,
    pub what: T,
}

fn folder<T: Saved>() -> PathBuf {
    config_dir().join("presets").join(T::FOLDER)
}

/// a name that is a file name on every system
fn file(dir: &Path, name: &str) -> PathBuf {
    let ok = |c: char| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' };
    dir.join(format!("{}.json", name.trim().chars().take(80).map(ok).collect::<String>()))
}

fn write<T: Saved>(path: &Path, what: &T) -> Result<(), String> {
    let text = what.text().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(path.parent().unwrap_or(path)).and_then(|_| replace_file(path, &text)).map_err(|e| plain(&e))
}

fn read<T: Saved>(path: &Path) -> Result<T, String> {
    // nothing anybody saves here gets near that, and a huge file would stop the window
    if std::fs::metadata(path).map_err(|e| plain(&e))?.len() > 16 << 20 {
        return Err(t!("the file is too large").into());
    }
    let text = std::fs::read(path).map_err(|e| plain(&e))?;
    let mut what: T = serde_json::from_slice(&text).map_err(|_| t!(T::NOT))?;
    what.check()?;
    Ok(what)
}

/// bring a file from somewhere else in here, under a name that is still free
fn adopt<T: Saved>(from: &Path, dir: &Path) -> Result<(), String> {
    let what: T = read(from)?;
    let name = from.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let free = (1..).map(|i| file(dir, &if i == 1 { name.clone() } else { format!("{name} {i}") })).find(|p| !p.exists());
    write(&free.unwrap(), &what)
}

fn id<T: Saved>(what: &str) -> UiId {
    UiId::unique(("saved", T::FOLDER, what))
}

type Shelf<T> = (Instant, Arc<Vec<Item<T>>>);

/// All that is there, by name. Files that can not be read are left out.
pub fn all<T: Saved>(ctx: &Context) -> Arc<Vec<Item<T>>> {
    let id = id::<T>("all");
    if let Some((_, all)) = ctx.data(|d| d.get_temp::<Shelf<T>>(id)).filter(|s| s.0.elapsed() < Duration::from_secs(2)) {
        return all;
    }
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder::<T>()).into_iter().flatten().flatten().map(|f| f.path()).collect();
    paths.retain(|f| f.extension().is_some_and(|e| e == "json"));
    paths.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    let item = |path: PathBuf| Some(Item { name: path.file_stem()?.to_string_lossy().into_owned(), what: read(&path).ok()?, path });
    let all = Arc::new(paths.into_iter().filter_map(item).collect::<Vec<Item<T>>>());
    ctx.data_mut(|d| d.insert_temp::<Shelf<T>>(id, (Instant::now(), all.clone())));
    all
}

/// look again, and say what went wrong until the next time something works
fn done<T: Saved>(ctx: &Context, r: Result<(), String>) {
    ctx.data_mut(|d| {
        d.remove::<Shelf<T>>(id::<T>("all"));
        d.insert_temp(id::<T>("problem"), r.err().unwrap_or_default());
    });
    ctx.request_repaint();
}

/// A field for the name and a button to save `what`, None when there is nothing to save. And a way to bring in a file.
pub fn field<T: Saved>(ui: &mut Ui, what: Option<&T>) {
    let ctx = ui.ctx().clone();
    let typed = id::<T>("name");
    let mut name: String = ui.data(|d| d.get_temp(typed)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let wide = (ui.available_width() - 64.0 - 34.0).clamp(80.0, 200.0);
        ui.add_enabled_ui(what.is_some(), |ui| {
            let field = ui
                .add_sized(vec2(wide, theme::ROW), TextEdit::singleline(&mut name).hint_text(t!("Name")).align(egui::Align2::LEFT_CENTER));
            let path = file(&folder::<T>(), &name);
            let word = if path.exists() { t!("Replace") } else { t!("Save") };
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let on = !name.trim().is_empty();
            let click = ui.add_enabled(on, Button::new(word).min_size(vec2(60.0, theme::ROW))).clicked();
            if let (true, Some(what)) = (on && (click || enter), what) {
                done::<T>(&ctx, write(&path, what).map_err(|e| tf!("could not save: {e}")));
                name.clear();
            }
        });
        let (rid, rect) = ui.allocate_space(vec2(28.0, theme::ROW));
        let hint = t!("Add one from a file somebody gave you");
        if icon_at(ui, rect, rid, icons::FOLDER_OPEN, None, hint).on_hover_text(hint).clicked() {
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                if let Some(from) = rfd::FileDialog::new().add_filter("rustcut", &["json"]).pick_file() {
                    done::<T>(&ctx, adopt::<T>(&from, &folder::<T>()));
                }
            });
        }
    });
    ui.data_mut(|d| d.insert_temp(typed, name));
    let problem: String = ui.data(|d| d.get_temp(id::<T>("problem"))).unwrap_or_default();
    if !problem.is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(problem).color(theme::BAD)).wrap());
    }
}

/// Share and delete: three dots at `dots`, and the same with a right click on the thing itself. `more` stands above.
pub fn menu<T: Saved>(ui: &mut Ui, dots: Rect, r: &Response, item: &Item<T>, more: impl Fn(&mut Ui)) {
    let choices = |ui: &mut Ui| {
        more(ui);
        choices(ui, item);
    };
    r.context_menu(choices);
    let what = tf!("Share or delete {}", item.name);
    let dots = icon_at(ui, dots, r.id.with("dots"), icons::DOTS_THREE, None, &what).on_hover_text(what);
    egui::Popup::menu(&dots).show(choices);
}

fn choices<T: Saved>(ui: &mut Ui, item: &Item<T>) {
    if ui.button(t!("Save as a file to share")).clicked() {
        let (from, name) = (item.path.clone(), format!("{}.json", item.name));
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            if let Some(to) = rfd::FileDialog::new().add_filter("rustcut", &["json"]).set_file_name(name).save_file() {
                done::<T>(&ctx, std::fs::copy(from, to).map(|_| ()).map_err(|e| tf!("could not save: {}", plain(&e))));
            }
        });
        ui.close();
    }
    // there is no undo for a file, so it takes one more click
    ui.menu_button(t!("Delete"), |ui| {
        if ui.button(tf!("Delete {} for good", item.name)).clicked() {
            done::<T>(ui.ctx(), std::fs::remove_file(&item.path).map_err(|e| plain(&e)));
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_things_come_back_checked() {
        let d = crate::media::tests::dir("presets");
        let path = file(&d.join("new"), " ../My: look ");
        assert_eq!(path, d.join("new").join("___My_ look.json"));
        let mut c = Clip::new(1, Kind::Text(TextStyle::default()), 0, 10);
        let id = c.add_effect(EffectKind::find("blur").unwrap());
        let s = c.effect(id).unwrap().slot("radius", 0).unwrap();
        c.anim_mut(s).unwrap().keys = [9, 2].map(|t| Key { t, v: 0.1, ease: Ease::Linear }).into();
        write(&path, &c.effects).unwrap();
        let back: Vec<VisualEffect> = read(&path).unwrap();
        assert_eq!(back[0].values["radius"][0].keys.iter().map(|k| k.t).collect::<Vec<_>>(), [2, 9]);

        // one thing is not taken for another
        assert_eq!(read::<Ease>(&path).unwrap_err(), "this is not a saved curve");
        assert_eq!(read::<Project>(&path).unwrap_err(), "this is not a saved animation");
        std::fs::write(&path, "{").unwrap();
        assert!(read::<Vec<VisualEffect>>(&path).is_err());

        // numbers from strangers are pulled back
        std::fs::write(&path, r#"{"Bezier":[9.0,0.0,0.5,99.0]}"#).unwrap();
        assert_eq!(read::<Ease>(&path).unwrap(), Ease::Bezier(1.0, 0.0, 0.5, 4.0));
        // a second file of the same name does not replace the first
        adopt::<Ease>(&path, &d).unwrap();
        adopt::<Ease>(&path, &d).unwrap();
        assert!(d.join("___My_ look.json").exists() && d.join("___My_ look 2.json").exists());

        let mut p = Project::default();
        write(&path, &p).unwrap();
        assert_eq!(read::<Project>(&path).unwrap_err(), "nothing moves in it");
        c.add_motion(When::In, Motion::new(MotionKind::Pop, p.fps));
        p.tracks[0].clips.push(c);
        write(&path, &p.moves_of(1).unwrap()).unwrap();
        assert_eq!(read::<Project>(&path).unwrap().moving_clip().unwrap().anim_in.len(), 1);
        crate::media::tests::clear(&d);
    }
}
