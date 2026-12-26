//! Search the actual action registry or the current timeline. Results are rebuilt when shown so
//! opening the palette during an import cannot leave a stale reference to a clip or marker.
use crate::model::*;
use crate::ui::{Action, Editor, keys, widgets};
use eframe::egui::{self, Key};
use std::collections::{BTreeMap, BTreeSet};

pub struct Search {
    commands: bool,
    query: String,
    cursor: usize,
    focus: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Run(Action),
    Go(i64, Option<Id>),
}

struct ResultRow {
    label: String,
    hint: String,
    target: Target,
}

fn matches(words: &str, label: &str) -> bool {
    let label = label.to_lowercase();
    words.split_whitespace().all(|word| label.contains(word))
}

fn commands(words: &str, bindings: &BTreeMap<Action, String>) -> Vec<ResultRow> {
    let mut rows = vec![];
    for &a in Action::ALL {
        let name = a.info().0;
        let key = keys::pretty(keys::bound(bindings, a));
        if matches(words, &format!("{name} {key}")) {
            rows.push(ResultRow { label: name.into(), hint: key, target: Target::Run(a) });
        }
    }
    rows.sort_by_key(|r| (!r.hint.eq_ignore_ascii_case(words) || words.is_empty(), !r.label.to_lowercase().starts_with(words)));
    rows
}

fn timeline(words: &str, p: &Project) -> Vec<ResultRow> {
    let mut rows = vec![];
    for track in &p.tracks {
        for c in &track.clips {
            let name = p.called(c);
            let extra = match &c.kind {
                Kind::Text(s) => s.text.as_str(),
                Kind::Media(_) => p.media_of(c).map_or("", |m| m.name.as_str()),
                _ => "",
            };
            if matches(words, &format!("{name} {extra} {}", track.name)) {
                let mut label = name.to_string();
                if !extra.is_empty() && extra != name {
                    label = format!("{name} · {}", extra.split_whitespace().collect::<Vec<_>>().join(" "));
                }
                let lock = if track.lock { " (locked)" } else { "" };
                rows.push(ResultRow {
                    label,
                    hint: format!("{}{lock} · {}", track.name, widgets::clock(p.fps.secs(c.start))),
                    target: Target::Go(c.start, (!track.lock).then_some(c.id)),
                });
            }
        }
    }
    for (frame, mark, m) in p.marks() {
        let name = if m.name.is_empty() { "Marker" } else { &m.name };
        let label = if m.note.is_empty() { name.to_string() } else { format!("{name} · {}", m.note) };
        if matches(words, &label) {
            let clip = match mark {
                Mark::Line(_) => None,
                Mark::Clip(id, _) => Some(id).filter(|_| p.find(id).is_some_and(|(t, _)| !p.tracks[t].lock)),
            };
            rows.push(ResultRow {
                label,
                hint: format!("Marker · {}", widgets::clock(p.fps.secs(frame))),
                target: Target::Go(frame, clip),
            });
        }
    }
    rows.sort_by_key(|r| match r.target {
        Target::Go(t, _) => t,
        _ => 0,
    });
    rows
}

/// Match any property from the explicit selection, never an incidental group member.
pub fn similar(p: &Project, selected: &BTreeSet<Id>, action: Action) -> BTreeSet<Id> {
    let clips = || p.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips);
    let mut files = BTreeSet::new();
    let mut colours = BTreeSet::new();
    let mut effects = BTreeSet::new();
    let mut sounds = BTreeSet::new();
    for c in clips().filter(|c| selected.contains(&c.id)) {
        if let Kind::Media(m) = c.kind {
            files.insert(m);
        }
        colours.extend(c.color);
        effects.extend(c.effects.iter().map(|e| &e.kind));
        sounds.extend(c.sound_effects.iter().map(|e| e.fx.name()));
    }
    clips()
        .filter(|c| match action {
            Action::SameFile => matches!(c.kind, Kind::Media(m) if files.contains(&m)),
            Action::SameColour => c.color.is_some_and(|colour| colours.contains(&colour)),
            Action::SameEffect => {
                c.effects.iter().any(|e| effects.contains(&e.kind)) || c.sound_effects.iter().any(|e| sounds.contains(e.fx.name()))
            }
            _ => false,
        })
        .map(|c| c.id)
        .collect()
}

impl Search {
    pub fn new(commands: bool) -> Self {
        Self { commands, query: String::new(), cursor: 0, focus: true }
    }

    fn draw(&mut self, ctx: &egui::Context, p: &Project, bindings: &BTreeMap<Action, String>) -> (bool, Option<Target>) {
        let mut picked = None;
        let take = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let (up, down, enter, esc) = (take(Key::ArrowUp), take(Key::ArrowDown), take(Key::Enter), take(Key::Escape));
        let width = (ctx.content_rect().width() - 52.0).clamp(200.0, 530.0);
        let popup = widgets::modal(ctx, "search editor", width, |ui| {
            ui.horizontal(|ui| {
                if ui.selectable_value(&mut self.commands, true, "Commands").changed()
                    || ui.selectable_value(&mut self.commands, false, "Timeline").changed()
                {
                    self.focus = true;
                    self.cursor = 0;
                }
            });
            let hint = if self.commands { "Search commands or shortcuts" } else { "Find clips, text, markers or notes" };
            let field = ui.add(egui::TextEdit::singleline(&mut self.query).desired_width(f32::INFINITY).hint_text(hint));
            let focus = std::mem::take(&mut self.focus);
            if focus {
                field.request_focus();
            }
            let query = self.query.trim().to_lowercase();
            let rows = if self.commands { commands(&query, bindings) } else { timeline(&query, p) };
            if field.changed() {
                self.cursor = 0;
            }
            self.cursor = self.cursor.min(rows.len().saturating_sub(1));
            if up {
                self.cursor = self.cursor.saturating_sub(1);
            }
            if down && self.cursor + 1 < rows.len() {
                self.cursor += 1;
            }
            if rows.is_empty() {
                ui.weak("No matches");
            }
            let height = (ctx.content_rect().height() - 180.0).clamp(80.0, 330.0);
            egui::ScrollArea::vertical().max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                for (i, row) in rows.iter().enumerate() {
                    let chosen = self.cursor == i;
                    let response = ui
                        .horizontal(|ui| {
                            let hint_width = (ui.available_width() * 0.37).min(180.0);
                            let size = egui::vec2(ui.available_width() - hint_width - 8.0, 25.0);
                            let r = ui.add_sized(size, egui::Button::selectable(chosen, &row.label).truncate());
                            ui.add(egui::Label::new(egui::RichText::new(&row.hint).weak()).truncate());
                            r.on_hover_text(&row.label)
                        })
                        .inner;
                    if chosen && (up || down || focus || field.changed()) {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() || chosen && enter {
                        picked = Some(row.target);
                    }
                }
            });
            if picked.is_some() || esc {
                // A vanished text field can still consume the next shortcut, e.g. Ctrl+Z.
                field.surrender_focus();
            }
            ui.weak("↑ ↓  Choose     Enter  Open     Esc  Close");
        });
        (esc || popup.should_close(), picked)
    }
}

pub fn show(ed: &mut Editor, ctx: &egui::Context) {
    let Some(mut search) = ed.search.take() else { return };
    let (closed, picked) = search.draw(ctx, &ed.p, &ed.settings.keys);
    match picked {
        Some(Target::Run(a)) => ed.act(a),
        Some(Target::Go(t, clip)) => {
            ed.play(0.0);
            ed.sel = clip.into_iter().collect();
            ed.seek(t);
        }
        None if !closed => ed.search = Some(search),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_include_unbound_actions_and_custom_keys() {
        let bindings = [(Action::Split, "Alt+S".into())].into();
        let all = commands("", &bindings);
        assert_eq!(all.len(), Action::ALL.len());
        assert_eq!(commands("alt+s", &bindings)[0].target, Target::Run(Action::Split));
        assert!(commands("select effect", &bindings).iter().any(|r| r.target == Target::Run(Action::SameEffect)));
    }

    #[test]
    fn results_include_renamed_clips_later_lines_and_moved_markers() {
        let mut p = Project::default();
        p.media.push(Media { id: 8, name: "Evening.mp4".into(), ..Default::default() });
        let mut text = Clip::new(9, Kind::Text(TextStyle { text: "Second\nZażółć".into(), ..Default::default() }), 40, 30);
        text.name = "Card".into();
        text.marks.push(Marker { t: 4, name: "Recheck".into(), note: "evening".into(), ..Default::default() });
        p.tracks[0].clips.push(text);
        p.markers.push(Marker { t: 21, name: "Evening".into(), ..Default::default() });
        p.tracks[1].lock = true;
        let mut clip = Clip::new(10, Kind::Media(8), 3, 10);
        clip.name = "Foley".into();
        p.tracks[1].clips.push(clip);
        let results = |word| timeline(word, &p).into_iter().map(|r| r.target).collect::<Vec<_>>();
        assert_eq!(results("evening"), [Target::Go(3, None), Target::Go(21, None), Target::Go(44, Some(9))]);
        assert_eq!(results("card zażółć"), [Target::Go(40, Some(9))]);
    }

    #[test]
    fn related_clips_ignore_locks_and_empty_colours() {
        let mut p = Project::default();
        for (i, file) in [5, 5, 6, 7, 5].into_iter().enumerate() {
            let mut c = Clip::new(i as Id, Kind::Media(file), 20 * i as i64, 10);
            if i == 0 || i == 2 {
                c.color = Some([2, 4, 6]);
            }
            if i == 0 || i == 3 {
                c.add_effect(EffectKind::find("blur").unwrap());
            }
            p.tracks[usize::from(i == 4)].clips.push(c);
        }
        p.tracks[1].lock = true;
        let select = |a| similar(&p, &[0].into(), a);
        assert_eq!(select(Action::SameFile), [0, 1].into());
        assert_eq!(select(Action::SameColour), [0, 2].into());
        assert_eq!(select(Action::SameEffect), [0, 3].into());
        assert!(similar(&p, &[1].into(), Action::SameColour).is_empty());
    }

    #[test]
    fn keyboard_drives_the_actual_palette() {
        let ctx = egui::Context::default();
        let mut search = Search::new(true);
        let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let mut frame = |events| {
            let mut result = None;
            let mut output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |_| {
                result = search.draw(&ctx, &Project::default(), &Default::default()).1.or(result);
            });
            output.textures_delta.clear();
            result
        };
        frame(vec![]);
        frame(vec![egui::Event::Text("split".into())]);
        assert_eq!(frame(vec![key(Key::Enter)]), Some(Target::Run(Action::Split)));
    }
}
