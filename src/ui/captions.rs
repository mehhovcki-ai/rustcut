//! The caption list edits ordinary text clips. Nothing to sync on a trim, undo, or project reload.
mod speech;
#[cfg(test)]
mod tests;

use crate::export::captions::{Cue, Format};
use crate::model::*;
use crate::ui::{Editor, Msg, library};
use crate::ui::{theme, transport::timecode, widgets};
use eframe::egui::{self, Button, DragValue, TextEdit, Ui};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub fn supported(path: &Path) -> bool {
    Format::from_path(path).is_some()
}

pub fn import(ed: &Editor, path: PathBuf, start: i64) {
    let (project, timeline, fps) = (ed.path.clone(), ed.p.open, ed.p.fps);
    ed.spawn(move || {
        let read = || {
            let format = Format::from_path(&path).ok_or("Choose SRT, VTT or ASS")?;
            let input = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            format.parse(&input, fps)
        };
        let cues = match read() {
            Err(e) => return Msg::Said(Err(format!("Could not read {}. {e}", path.display()))),
            Ok(cues) => cues,
        };
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Msg::Do(Box::new(move |ed| {
            if ed.path != project || ed.p.open != timeline || ed.p.fps != fps {
                ed.complain("The timeline or its frame rate changed. Import the captions again");
                return;
            }
            add(ed, cues, start, &name);
        }))
    });
}

fn add(ed: &mut Editor, cues: Vec<Cue>, start: i64, name: &str) {
    let n = cues.len();
    let base = ed.p.tracks.len();
    match place(ed.edit(), cues, start, name) {
        Ok(first) => {
            ed.sel = [first].into();
            let tracks = ed.p.tracks.len() - base;
            let anchor = (tracks == 1).then_some(first);
            ed.ctx.data_mut(|d| d.insert_temp(state_id(), Tools { anchor, ..Default::default() }));
            ed.say(format!("Added {n} plain captions. Edit them in Text > Captions"));
        }
        Err(e) => ed.complain(e),
    }
}

fn place(p: &mut Project, cues: Vec<Cue>, offset: i64, name: &str) -> Result<Id, &'static str> {
    // All times must survive a project save and reload, even after a drop far along the timeline.
    if cues.is_empty() || offset < 0 || cues.iter().any(|c| c.start < 0 || c.end <= c.start || c.end.saturating_add(offset) >= 1 << 40) {
        return Err("The captions would be outside the timeline");
    }
    let (_, style, _, y) = library::styles().into_iter().find(|s| s.0 == "Subtitle").unwrap();
    let first = p.next_id;
    let base = p.tracks.len();
    for cue in cues {
        let start = cue.start + offset;
        // A second speaker gets a track of their own for as long as the two overlap.
        let row = p.tracks[base..].iter().position(|t| t.clips.last().is_none_or(|c| c.end() <= start)).unwrap_or_else(|| {
            let row = p.tracks.len() - base;
            let number = if row == 0 { String::new() } else { format!(" ({})", row + 1) };
            p.tracks.push(Track::new(TrackKind::Video, format!("Captions · {name}{number}")));
            row
        });
        let look = TextStyle { text: cue.text, ..style.clone() };
        let mut c = Clip::new(p.id(), Kind::Text(look), start, cue.end - cue.start);
        c.anim(Param::Y).v = (y - row as f32 * 0.16).max(-0.38);
        p.tracks[base + row].clips.push(c);
    }
    Ok(first)
}

type Row = (usize, usize);

fn words(c: &Clip) -> Option<&str> {
    if let Kind::Text(s) = &c.kind { Some(&s.text) } else { None }
}

fn set(c: &mut Clip, text: String) {
    if let Kind::Text(s) = &mut c.kind {
        s.text = text;
    }
}

fn rows(p: &Project, track: Option<usize>) -> Vec<Row> {
    let tracks = p.tracks.iter().enumerate().filter(|(t, _)| track.is_none_or(|i| i == *t));
    let mut list: Vec<_> = tracks
        .flat_map(|(t, tr)| tr.clips.iter().enumerate().filter(|(_, c)| !c.off && words(c).is_some()).map(move |(i, _)| (t, i)))
        .collect();
    list.sort_by_key(|&(t, i)| p.tracks[t].clips[i].start);
    list
}

fn sidecar(p: &Project, list: &[Row]) -> Vec<Cue> {
    list.iter()
        .map(|&(t, i)| {
            let c = &p.tracks[t].clips[i];
            Cue { start: c.start, end: c.end(), text: words(c).unwrap().to_string() }
        })
        .collect()
}

fn export(ed: &Editor, list: Vec<Row>, ext: &'static str) {
    let p = ed.p.clone();
    ed.spawn(move || {
        let name = format!("captions.{ext}");
        let cancel = || Msg::Do(Box::new(|_| {}));
        let format = Format::from_path(Path::new(&name)).unwrap();
        let data = match format.write(&sidecar(&p, &list), p.fps) {
            Ok(data) => data,
            Err(e) => return Msg::Said(Err(e)),
        };
        let Some(mut path) = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(name).save_file() else { return cancel() };
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        if Format::from_path(&path) != Some(format) {
            return Msg::Said(Err(format!("Use a .{ext} file name for these captions")));
        }
        if path.exists() {
            let yes = rfd::MessageDialog::new()
                .set_title("Replace captions?")
                .set_description(format!("Replace {} with these captions?", path.display()))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show();
            if yes != rfd::MessageDialogResult::Yes {
                return cancel();
            }
        }
        Msg::Said(replace_file(&path, data.as_bytes()).map(|()| format!("Saved {}", path.display())).map_err(|e| plain(&e)))
    });
}

fn split(p: &mut Project, (t, i): Row, head: i64) -> Result<Id, &'static str> {
    let c = &p.tracks[t].clips[i];
    if c.len < 2 || c.group.is_some() || p.tracks[t].lock || c.off {
        return Err("Split an unlocked, ungrouped caption of two frames or more");
    }
    let text = words(c).ok_or("Choose a text clip")?.trim();
    let at = if c.start < head && head < c.end() { head } else { c.start + c.len / 2 };
    let target = (at - c.start) as f64 / c.len as f64 * text.chars().count() as f64;
    let (_, (byte, _)) = text
        .char_indices()
        .enumerate()
        .filter(|(_, (_, ch))| ch.is_whitespace())
        .min_by_key(|(k, _)| k.abs_diff(target.round() as usize))
        .ok_or("Split needs two or more words")?;
    let (a, b) = (text[..byte].trim_end().to_owned(), text[byte..].trim_start().to_owned());
    let id = p.split(c.id, at).ok_or("Could not split this caption")?;
    set(&mut p.tracks[t].clips[i], a);
    set(&mut p.tracks[t].clips[i + 1], b);
    Ok(id)
}

fn merge(p: &mut Project, (t, i): Row) -> Result<Id, &'static str> {
    let track = &p.tracks[t];
    let a = &track.clips[i];
    let err = "Merge needs two neighbouring, unlocked, ungrouped captions on the same track";
    let b = track.clips.get(i + 1).ok_or(err)?;
    if track.lock || [a, b].iter().any(|c| c.group.is_some() || c.off) {
        return Err(err);
    }
    let text = format!("{} {}", words(a).ok_or(err)?.trim_end(), words(b).ok_or(err)?.trim_start());
    let (id, end) = (a.id, b.end());
    p.tracks[t].clips.remove(i + 1);
    p.trim_end(id, end, false);
    set(&mut p.tracks[t].clips[i], text);
    Ok(id)
}

fn shift(p: &mut Project, list: &[Row], by: i64) -> Result<(), &'static str> {
    let moving: BTreeSet<Row> = list.iter().copied().collect();
    // Check both walls before moving anything. Never move a video or overwrite another caption.
    let main = p.of_kind(TrackKind::Video).first().copied();
    for &(t, i) in list {
        let tr = &p.tracks[t];
        let c = &tr.clips[i];
        if tr.lock || c.group.is_some() || p.magnetic && Some(t) == main {
            return Err("Unlock and ungroup the captions and move them off the magnetic track first");
        }
        let blocked = |k| tr.clips.get(k).filter(|_| !moving.contains(&(t, k)));
        let start = c.start.saturating_add(by);
        let end = c.end().saturating_add(by);
        if start < 0
            || end >= 1 << 40
            || i.checked_sub(1).and_then(blocked).is_some_and(|a| start < a.end())
            || blocked(i + 1).is_some_and(|b| end > b.start)
        {
            return Err("There is not enough room to shift all the captions");
        }
    }
    for &(t, i) in list {
        p.tracks[t].clips[i].start += by;
    }
    Ok(())
}

fn replace(p: &mut Project, list: &[Row], find: &str, with: &str) -> usize {
    if find.is_empty() || find == with {
        return 0;
    }
    let mut count = 0;
    for &(t, i) in list {
        if p.tracks[t].lock {
            continue;
        }
        let c = &mut p.tracks[t].clips[i];
        if let Kind::Text(s) = &mut c.kind
            && s.text.contains(find)
        {
            s.text = s.text.replace(find, with);
            count += 1;
        }
    }
    count
}

#[derive(Clone)]
struct Tools {
    find: String,
    with: String,
    shift: i64,
    width: usize,
    lines: usize,
    rate: usize,
    issues: bool,
    /// The id of a clip on the chosen track, so the list follows when tracks are rearranged.
    anchor: Option<Id>,
}

impl Default for Tools {
    fn default() -> Self {
        Self { find: String::new(), with: String::new(), shift: 0, width: 42, lines: 2, rate: 17, issues: false, anchor: None }
    }
}

impl Tools {
    fn issue(&self, c: &Clip, fps: Fps) -> Option<&'static str> {
        let text = words(c)?;
        if text.trim().is_empty() {
            Some("Missing text")
        } else if text.lines().count() > self.lines {
            Some("Too many lines")
        } else if text.lines().any(|s| s.chars().count() > self.width) {
            Some("Long line")
        } else if text.chars().filter(|&ch| ch != '\n').count() as f64 > fps.secs(c.len) * self.rate as f64 {
            Some("Too fast")
        } else {
            None
        }
    }
}

fn options(ed: &mut Editor, ui: &mut Ui, tools: &mut Tools, list: &[Row]) {
    ui.set_width(256.0);
    ui.label("Find and replace · case sensitive");
    ui.add(TextEdit::singleline(&mut tools.find).hint_text("Find").desired_width(f32::INFINITY));
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut tools.with).hint_text("Replace with").desired_width(140.0));
        if ui
            .add_enabled(!tools.find.is_empty(), Button::new("Replace all"))
            .on_hover_text("In the chosen tracks, except locked ones")
            .clicked()
        {
            let count = replace(ed.edit(), list, &tools.find, &tools.with);
            ed.say(format!("Changed {count} captions"));
            tools.find.clear();
            ui.close();
        }
    });
    ui.separator();
    ui.label("Move every caption on the chosen tracks");
    ui.horizontal(|ui| {
        ui.add(DragValue::new(&mut tools.shift).suffix(" frames"));
        if ui.add_enabled(tools.shift != 0, Button::new("Shift all")).clicked() {
            if let Err(e) = shift(ed.edit(), list, tools.shift) {
                ed.complain(e);
            } else {
                tools.shift = 0;
                ui.close();
            }
        }
    });
    ui.separator();
    ui.label("Warn when a caption exceeds");
    ui.horizontal(|ui| {
        ui.add(DragValue::new(&mut tools.width).range(1..=999).suffix(" characters per line"));
        ui.add(DragValue::new(&mut tools.lines).range(1..=99).suffix(" lines"));
    });
    ui.add(DragValue::new(&mut tools.rate).range(1..=999).suffix(" characters per second"));
    ui.checkbox(&mut tools.issues, "Show only captions with warnings");
    ui.separator();
    if ui.button("Select all for styling").on_hover_text("Change them together in the Text inspector").clicked() {
        ed.sel = list.iter().filter(|&&(t, _)| !ed.p.tracks[t].lock).map(|&(t, i)| ed.p.tracks[t].clips[i].id).collect();
        ed.open_tab = Some("Text");
        ui.close();
    }
}

fn select(ed: &mut Editor, id: Id, start: i64) {
    ed.sel = [id].into();
    ed.seek(start);
    ed.open_tab = Some("Text");
}

fn row(ed: &mut Editor, ui: &mut Ui, tools: &Tools, (t, i): Row) {
    let p = ed.p.clone();
    let track = &p.tracks[t];
    let c = &track.clips[i];
    let name = timecode(p.fps, c.start);
    let issue = tools.issue(c, p.fps);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let mut label = egui::RichText::new(name);
        if issue.is_some() {
            label = label.color(theme::KEY);
        }
        let hint = format!("{} · until {} · {}", track.name, timecode(p.fps, c.end()), issue.unwrap_or("Jump to this caption"));
        if ui.selectable_label(ed.sel.contains(&c.id), label).on_hover_text(hint).clicked() {
            select(ed, c.id, c.start);
        }
        let on = !track.lock && c.group.is_none();
        if ui
            .add_enabled(on && c.len > 1, Button::new("Split"))
            .on_hover_text("Split between words at the playhead, or halfway if it is outside")
            .clicked()
        {
            let head = ed.head();
            match split(ed.edit(), (t, i), head) {
                Ok(id) => select(ed, id, ed.p.clip(id).unwrap().start),
                Err(e) => ed.complain(e),
            }
        }
        let next = track.clips.get(i + 1).is_some_and(|b| !b.off && words(b).is_some() && b.group.is_none());
        if ui
            .add_enabled(on && next, Button::new("Merge"))
            .on_hover_text("Join the next caption on this track, filling the gap and keeping the first style")
            .clicked()
        {
            match merge(ed.edit(), (t, i)) {
                Ok(id) => select(ed, id, c.start),
                Err(e) => ed.complain(e),
            }
        }
    });
    let mut text = words(c).unwrap().to_string();
    egui::ScrollArea::vertical().id_salt("words").max_height(theme::ROW * 2.0).auto_shrink(false).show(ui, |ui| {
        let field = TextEdit::multiline(&mut text).desired_width(f32::INFINITY).desired_rows(2).id(field_id(c.id));
        let r = ui.add_enabled(!track.lock, field);
        if r.gained_focus() {
            select(ed, c.id, c.start);
        }
        if r.changed() {
            set(&mut ed.edit().tracks[t].clips[i], text);
        }
    });
}

fn field_id(id: Id) -> egui::Id {
    egui::Id::unique(("caption text", id))
}

fn state_id() -> egui::Id {
    egui::Id::unique("caption tools")
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let mut tools: Tools = ui.data(|d| d.get_temp(state_id())).unwrap_or_default();
    let p = ed.p.clone();
    let tracks: Vec<_> = p
        .tracks
        .iter()
        .enumerate()
        .filter_map(|(i, tr)| {
            let first = tr.clips.iter().find(|c| !c.off && words(c).is_some())?;
            Some((i, first.id))
        })
        .collect();
    let chosen = tools.anchor.and_then(|id| p.find(id).map(|(t, _)| t)).filter(|&t| tracks.iter().any(|&(i, _)| i == t));
    let all = "All text tracks";
    let name = chosen.map_or(all, |t| p.tracks[t].name.as_str());
    if !tracks.is_empty() {
        widgets::dropdown("caption track", ui.available_width(), name).show_ui(ui, |ui| {
            if ui.selectable_label(chosen.is_none(), all).clicked() {
                tools.anchor = None;
            }
            for &(t, id) in &tracks {
                let tr = &p.tracks[t];
                if ui.selectable_label(chosen == Some(t), format!("{} · {}", t + 1, tr.name)).clicked() {
                    tools.anchor = Some(id);
                }
            }
        });
    }
    let list = rows(&p, chosen);
    ui.horizontal_wrapped(|ui| {
        if ui.button("Import").on_hover_text("SRT, VTT or ASS · plain text and timing from the start of the project").clicked() {
            ed.spawn(|| {
                let path = rfd::FileDialog::new().add_filter("Captions", &["srt", "vtt", "ass"]).pick_file();
                Msg::Do(Box::new(move |ed| {
                    if let Some(path) = path {
                        import(ed, path, 0);
                    }
                }))
            });
        }
        speech::button(ed, ui);
        if list.is_empty() {
            return;
        }
        ui.menu_button("Export", |ui| {
            ui.label("Save all on the chosen tracks");
            ui.weak("Plain text and timing, including hidden tracks");
            for ext in ["srt", "vtt", "ass"] {
                if ui.button(ext.to_uppercase()).clicked() {
                    export(ed, list.clone(), ext);
                    ui.close();
                }
            }
        });
        let r = ui.button("Tools").on_hover_text("Find and replace, shift, reading limits and styling");
        egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| options(ed, ui, &mut tools, &list));
    });
    if list.is_empty() {
        ui.weak("Import an SRT, VTT or ASS file, or add text to the timeline.");
        ui.weak("Visible text is included in video exports. Hide its track to save only a separate caption file.");
    } else {
        if (!tools.find.is_empty() || tools.issues) && ui.button("Clear search and warnings filter").clicked() {
            tools.find.clear();
            tools.issues = false;
        }
        let focus = ui.memory(|m| m.focused());
        let shown: Vec<_> = list
            .into_iter()
            .filter(|&(t, i)| {
                let c = &p.tracks[t].clips[i];
                focus == Some(field_id(c.id))
                    || (words(c).unwrap().contains(&tools.find) && (!tools.issues || tools.issue(c, p.fps).is_some()))
            })
            .collect();
        if shown.is_empty() {
            ui.weak("No captions match");
        }
        let height = theme::ROW * 3.0 + ui.spacing().item_spacing.y;
        egui::ScrollArea::vertical().auto_shrink(false).min_scrolled_height(0.0).show_rows(ui, height, shown.len(), |ui, visible| {
            for &(t, i) in &shown[visible] {
                let (id, rect) = ui.allocate_space(egui::vec2(ui.available_width(), height));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(id.with(p.tracks[t].clips[i].id)));
                child.shrink_clip_rect(rect);
                row(ed, &mut child, &tools, (t, i));
                if p.tracks[t].clips.len() != ed.p.tracks[t].clips.len() {
                    break;
                }
            }
        });
    }
    ui.data_mut(|d| d.insert_temp(state_id(), tools));
}
