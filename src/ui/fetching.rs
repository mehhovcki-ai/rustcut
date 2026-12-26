//! The button that fetches something for a tool, and the bar while it comes. Every tool that needs a file shows this one, so
//! nothing is ever fetched without a click on a button that says how large it is and who sends it.
use crate::fetch::{Item, State};
use crate::ui::export::size_name;
use crate::ui::widgets::{big, clock, main};
use crate::ui::{Editor, theme};
use eframe::egui::{self, RichText, Ui, vec2};
use std::time::Duration;

/// How far it is from 0 to 1, and in words. `since` is how many bytes were here some seconds ago.
fn progress(got: u64, all: u64, since: Option<(f64, u64)>) -> (f32, String) {
    let (here, whole) = (size_name(got), size_name(all));
    let text = match since.filter(|s| s.0 > 2.0 && got > s.1) {
        Some((secs, before)) => tf!("{here} of {whole}, {} left", clock((all - got) as f64 * secs / (got - before) as f64)),
        None => tf!("{here} of {whole}"),
    };
    (got as f32 / all.max(1) as f32, text)
}

/// Draws nothing once the file is here. True in the moment somebody clicks to fetch it.
pub fn show(ed: &mut Editor, ui: &mut Ui, item: &'static Item) -> bool {
    let id = ui.scope_id().with(item.file);
    let (now, all) = (ui.input(|i| i.time), size_name(item.size));
    let wide = vec2(ui.available_width().min(260.0), theme::BAR);
    let mut go = false;
    match item.state() {
        State::Here => return false,
        State::Loading(got) => {
            let began = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || (now, got)));
            let (part, text) = progress(got, item.size, Some((now - began.0, began.1)));
            bar(ui, part, wide.x);
            ui.label(text);
            if ui.add(big("Stop").min_size(wide)).on_hover_text(t!("What is here stays, you can go on later")).clicked() {
                item.stop();
            }
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            return false;
        }
        State::Checking => {
            bar(ui, 1.0, wide.x);
            ui.label(t!("Checking it"));
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            return false;
        }
        State::Absent => {
            go = ui.add(main(&tf!("Fetch {all}")).min_size(wide)).clicked();
        }
        State::Part(got) => {
            go |= ui.add(main(&tf!("Fetch the other {}", size_name(item.size - got))).min_size(wide)).clicked();
        }
        State::Failed(e) => {
            ui.label(RichText::new(e).color(theme::KEY));
            go |= ui.add(main("Try again").min_size(wide)).clicked();
        }
    }
    ui.weak(tf!("From {}, once. After that it works without the internet", item.host()));
    if go {
        ui.data_mut(|d| d.remove::<(f64, u64)>(id));
        let ctx = ed.ctx.clone();
        item.fetch(move |_| ctx.request_repaint());
    }
    go
}

pub fn bar(ui: &mut Ui, part: f32, width: f32) {
    ui.add(egui::ProgressBar::new(part).desired_width(width).desired_height(6.0).corner_radius(theme::ROUND).fill(theme::TEXT));
}

/// What there is in Settings > Storage: how much of it is here, and a way to be rid of it.
pub fn manage(ed: &mut Editor, ui: &mut Ui, item: &'static Item) {
    match item.state() {
        State::Loading(got) => {
            if ui.button(t!("Stop")).clicked() {
                item.stop();
            }
            let (part, text) = progress(got, item.size, None);
            bar(ui, part, 80.0);
            ui.label(text);
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        State::Checking => _ = ui.label(t!("Checking it")),
        state => {
            if ui.button(t!("Delete")).clicked()
                && let Err(e) = item.remove()
            {
                ed.complain(e);
            }
            ui.label(match state {
                State::Part(got) => tf!("{} of {}", size_name(got), size_name(item.size)),
                State::Failed(e) => e,
                _ => size_name(item.size),
            });
        }
    }
}

#[test]
fn progress_in_words() {
    let all = 600_000_000;
    assert_eq!(progress(150_000_000, all, None), (0.25, "150 MB of 600 MB".into()));
    // 100 MB in 10 seconds, 400 MB are missing
    assert_eq!(progress(200_000_000, all, Some((10.0, 100_000_000))).1, "200 MB of 600 MB, 0:40 left");
    assert_eq!(progress(200_000_000, all, Some((10.0, 200_000_000))).1, "200 MB of 600 MB", "standing still, nobody knows");
}
