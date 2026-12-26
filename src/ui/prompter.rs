//! The words somebody reads while recording. They run at the speed of speech, in a panel or in a window of their own
//! that can stand right under the camera.
use crate::ui::widgets::{choice, clock, from_right, icon_button, icons, leftwards, ordered, slider, tip};
use crate::ui::workspace::Panel;
use crate::ui::{Action, Editor, keys, theme};
use eframe::egui::{
    self, Color32, Context, Galley, Key, Modifiers, Pos2, Rect, Sense, Shape, Slider, Stroke, TextEdit, Ui, ViewportBuilder, ViewportId,
    pos2, vec2,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Instant;

/// how somebody likes to read, kept for the next time
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// words per minute
    pub speed: f32,
    /// Points. At 72 a small letter is about 9 mm high, which one reads with ease from two metres.
    pub size: f32,
    /// for a glass in front of the camera that shows a screen below it
    pub mirror: bool,
    /// runs as soon as the recording does
    pub with_recording: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { speed: 140.0, size: 72.0, mirror: false, with_recording: true }
    }
}

#[derive(Default)]
pub struct State {
    running: bool,
    writing: bool,
    /// a window of its own
    out: bool,
    /// how far one has read, in letters as `Script` counts them
    pos: f64,
    /// what is shown, a jump glides there
    shown: f64,
    last: Option<Instant>,
    /// when it was on screen last
    seen: Option<Instant>,
    /// it was recording a moment ago, and where that take began
    spoke: bool,
    take: Option<f64>,
}

/// Letters of a word with the space after it, as people speak. It makes a speed in letters one in words.
const WORD: f64 = 5.5;

/// What a text takes to say, letter by letter. Position 0 is before the first one.
struct Script {
    /// up to every letter, one more than there are
    until: Vec<f64>,
    /// numbers of the letters where a sentence begins
    starts: Vec<usize>,
}

impl Script {
    fn new(text: &str) -> Script {
        let mut until = vec![0.0];
        let (mut starts, mut ended, mut gap) = (vec![], true, true);
        let mut sum = 0.0;
        for (i, c) in text.chars().enumerate() {
            // Chinese, Japanese and Korean say a syllable or two with every sign, and a paragraph is a breath
            sum += match c {
                '\n' => WORD,
                '\u{1100}'.. if !('\u{2000}'..'\u{2e80}').contains(&c) => 3.0,
                _ => 1.0,
            };
            until.push(sum);
            if !c.is_whitespace() && ended && gap {
                starts.push(i);
                ended = false;
            }
            gap = c.is_whitespace() || "。！？".contains(c);
            ended |= ".!?…。！？\n".contains(c);
            // "3.5" and "example.com" go on
            if !gap && !".!?…\"'”’»)".contains(c) {
                ended = false;
            }
        }
        Script { until, starts }
    }
    fn all(&self) -> f64 {
        self.until[self.until.len() - 1]
    }
    /// The beginning of this sentence. Right after it began: of the one before, so that pressing again goes on back.
    fn back(&self, pos: f64) -> f64 {
        let at = |i: &usize| self.until[*i];
        self.starts.iter().map(at).rfind(|s| *s + 2.0 * WORD < pos).unwrap_or(0.0)
    }
    fn next(&self, pos: f64) -> f64 {
        self.starts.iter().map(|i| self.until[*i]).find(|s| *s > pos + 0.5).unwrap_or(self.all())
    }
}

/// Where the lines of a text are: upper edge, height, and the positions they begin and end at.
struct Lines(Vec<[f64; 4]>);

impl Lines {
    /// `count` letters are in each row
    fn new(g: &Galley, count: &[usize], s: &Script) -> Lines {
        let mut at = 0;
        let mut all = vec![];
        for (r, n) in g.rows.iter().zip(count) {
            let from = at;
            at = (at + n).min(s.until.len() - 1);
            all.push([r.pos.y as f64, r.size.y as f64, s.until[from], s.until[at]]);
        }
        Lines(all)
    }
    /// The height of a position. It moves evenly within a line, so it never jumps.
    fn y(&self, pos: f64) -> f64 {
        let i = self.0.partition_point(|l| l[3] <= pos).min(self.0.len().saturating_sub(1));
        let Some([y, h, from, to]) = self.0.get(i) else { return 0.0 };
        y + h * ((pos - from) / (to - from).max(1e-9)).clamp(0.0, 1.0)
    }
    /// the upper edge of the line a position is in
    fn top(&self, pos: f64) -> f64 {
        let i = self.0.partition_point(|l| l[3] <= pos).min(self.0.len().saturating_sub(1));
        self.0.get(i).map_or(0.0, |l| l[0])
    }
    /// where the line at a height begins
    fn from(&self, y: f64) -> f64 {
        self.0.iter().take_while(|l| l[0] <= y).last().map_or(0.0, |l| l[2])
    }
    fn pos(&self, y: f64) -> f64 {
        let i = self.0.partition_point(|l| l[0] + l[1] <= y).min(self.0.len().saturating_sub(1));
        let Some([top, h, from, to]) = self.0.get(i) else { return 0.0 };
        from + (to - from) * ((y - top) / h.max(1e-9)).clamp(0.0, 1.0)
    }
}

impl State {
    /// another project is opened
    pub fn forget(&mut self) {
        *self = State { out: self.out, ..Default::default() };
    }
}

impl Editor {
    /// true when the command was meant for the words
    pub fn prompter_act(&mut self, a: Action) {
        let script = Script::new(&self.p.script);
        let s = &mut self.prompter;
        match a {
            Action::PrompterRun => {
                if s.pos >= script.all() {
                    (s.pos, s.shown) = (0.0, 0.0);
                }
                s.running = !s.running;
                s.writing = false;
            }
            Action::PrompterBack => s.pos = script.back(s.pos),
            Action::PrompterNext => s.pos = script.next(s.pos),
            _ => {}
        }
        s.last = None;
        // the key also works while it is not on screen, then nobody would see what runs
        if !s.out && s.seen.is_none_or(|t| t.elapsed().as_millis() > 500) {
            self.show_panel = Some(Panel::Prompter);
        }
        if self.p.script.trim().is_empty() {
            self.prompter.running = false;
            self.show_panel = Some(Panel::Prompter);
            self.say("Write or paste into the teleprompter what you want to say");
        }
        self.ctx.request_repaint();
    }

    /// once per frame, before anybody else takes the keys
    pub fn prompter_tick(&mut self) {
        let shown = self.prompter.seen.is_some_and(|s| s.elapsed().as_millis() < 500);
        let speaks = self.speaking();
        let (begins, ends) = (speaks && !self.prompter.spoke, !speaks && self.prompter.spoke);
        self.prompter.spoke = speaks;
        let some = shown && !self.p.script.trim().is_empty();
        if begins && some && self.settings.prompter.with_recording {
            let s = &mut self.prompter;
            // the next take of the same moment has the same words
            match s.take.filter(|_| self.looping) {
                Some(pos) => s.pos = pos,
                None => s.take = Some(s.pos),
            }
            (s.running, s.writing, s.last) = (true, false, None);
        }
        if ends {
            self.prompter.running &= !self.settings.prompter.with_recording;
            if !self.looping {
                self.prompter.take = None;
            }
        }
        // remote controls for presentations have these two keys
        if shown && !self.prompter.writing && (self.prompter.running || self.recording()) {
            page_keys(self, &self.ctx.clone());
        }
        if !self.prompter.running {
            self.prompter.last = None;
        } else if let Some(last) = self.prompter.last.replace(Instant::now()) {
            // a stopped window does not make up for the time
            let secs = last.elapsed().as_secs_f64().min(0.25);
            let s = &mut self.prompter;
            s.pos += secs * self.settings.prompter.speed as f64 * WORD / 60.0;
            let all = Script::new(&self.p.script).all();
            if s.pos >= all {
                (s.pos, s.running) = (all, false);
            }
        }
        if self.prompter.running {
            self.ctx.request_repaint();
        }
    }
}

fn page_keys(ed: &mut Editor, ctx: &Context) {
    for (key, a) in [(Key::PageUp, Action::PrompterBack), (Key::PageDown, Action::PrompterNext)] {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
            ed.prompter_act(a);
        }
    }
}

/// the panel
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    if ed.prompter.out {
        ui.weak(t!("The teleprompter is in its own window."));
        if ui.button(t!("Bring it back")).clicked() {
            ed.prompter.out = false;
        }
        return;
    }
    inside(ed, ui);
}

/// the window of its own, called in every frame
pub fn window(ed: &mut Editor, ctx: &Context) {
    if !ed.prompter.out {
        return;
    }
    let look =
        ViewportBuilder::default().with_title("rustcut teleprompter").with_inner_size([960.0, 620.0]).with_min_inner_size([320.0, 240.0]);
    ctx.show_viewport_immediate(ViewportId::from_hash_of("prompter"), look, |ui, _| {
        let own = ui.ctx().clone();
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::PANEL);
        page_keys(ed, &own);
        for a in keys::pressed(&own, &ed.settings.keys) {
            ed.act(a);
        }
        egui::Frame::new().inner_margin(8).show(ui, |ui| inside(ed, ui));
        if own.input(|i| i.viewport().close_requested()) {
            ed.prompter.out = false;
        }
    });
}

fn inside(ed: &mut Editor, ui: &mut Ui) {
    ed.prompter.seen = Some(Instant::now());
    let old = ed.settings.prompter.clone();
    let writing = ed.prompter.writing || ed.p.script.is_empty();
    let all = ui.available_rect_before_wrap();
    let wide = all.width() >= 620.0;
    // a low panel keeps the words, the sliders have to wait
    let sliders = !writing && !wide && all.height() > 200.0;
    let bar = theme::BAR + 6.0 + if sliders { theme::BAR + 4.0 } else { 0.0 };
    let text = all.with_max_y(all.bottom() - bar);
    ui.allocate_rect(all, Sense::hover());
    if writing {
        write(ed, ui, text)
    } else {
        read(ed, ui, text)
    }
    let below = all.with_min_y(text.bottom() + 6.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(below), |ui| {
        ui.horizontal(|ui| {
            ui.set_height(theme::BAR);
            tools(ed, ui, writing, wide);
        });
        if sliders {
            ui.horizontal(|ui| numbers(ed, ui, ((below.width() - 190.0) / 2.0).clamp(30.0, 160.0)));
        }
    });
    if ed.settings.prompter != old && !ui.input(|i| i.pointer.any_down()) || ui.input(|i| i.pointer.any_released()) {
        let _ = ed.settings.save();
    }
}

fn tools(ed: &mut Editor, ui: &mut Ui, writing: bool, wide: bool) {
    let rect = ui.allocate_exact_size(vec2(116.0, theme::BAR), Sense::hover()).0;
    let items = [
        (crate::lang::text_in("teleprompter", "Write"), t!("Change the text"), writing),
        (t!("Read"), t!("Large letters that run"), !writing),
    ];
    if let Some(i) = choice(ui, rect, &items) {
        ed.prompter.writing = i == 0;
        ed.prompter.running = false;
    }
    if !writing {
        let sign = if ed.prompter.running { icons::PAUSE } else { icons::PLAY };
        for (a, icon) in
            [(Action::PrompterBack, icons::CARET_LINE_LEFT), (Action::PrompterRun, sign), (Action::PrompterNext, icons::CARET_LINE_RIGHT)]
        {
            if icon_button(ui, icon, None, a.name()).on_hover_text(tip(ed, a)).clicked() {
                ed.act(a);
            }
        }
    }
    let script = Script::new(&ed.p.script);
    let left = (script.all() - if writing { 0.0 } else { ed.prompter.pos }).max(0.0);
    let secs = left * 60.0 / WORD / ed.settings.prompter.speed as f64;
    if ui.available_width() > 110.0 {
        ui.weak(clock(secs.ceil())).on_hover_text(t!("How long what is left takes at this speed"));
    }
    if wide && !writing {
        numbers(ed, ui, 90.0);
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let out = ed.prompter.out;
        let (icon, name) =
            if out { (icons::CORNERS_IN, t!("Back into the panel")) } else { (icons::CORNERS_OUT, t!("In a window of its own")) };
        let hint = if out { name } else { t!("In a window of its own, to put it right under the camera") };
        if icon_button(ui, icon, None, name).on_hover_text(hint).clicked() {
            ed.prompter.out = !out;
        }
        let s = &mut ed.settings.prompter;
        let hint = t!("Mirrored, for a glass in front of the camera");
        if icon_button(ui, icons::FLIP_HORIZONTAL, Some(s.mirror), "Mirrored").on_hover_text(hint).clicked() {
            s.mirror = !s.mirror;
        }
        let hint = t!("Starts and stops with the recording, after the countdown");
        if icon_button(ui, icons::RECORD, Some(s.with_recording), "Runs with the recording").on_hover_text(hint).clicked() {
            s.with_recording = !s.with_recording;
        }
    });
}

fn numbers(ed: &mut Editor, ui: &mut Ui, w: f32) {
    ui.spacing_mut().slider_width = w;
    let s = &mut ed.settings.prompter;
    let speed = Slider::new(&mut s.speed, 40.0..=320.0).max_decimals(0).suffix(t!(" words/min"));
    slider(ui, speed).on_hover_text(t!("People speak 120 to 160 words a minute"));
    slider(ui, Slider::new(&mut s.size, 20.0..=200.0).max_decimals(0).suffix(t!(" pt"))).on_hover_text(t!("Size of the letters"));
}

fn write(ed: &mut Editor, ui: &mut Ui, area: Rect) {
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let mut text = ed.p.script.clone();
            let field = TextEdit::multiline(&mut text)
                .hint_text(t!("Write or paste here what you want to say. Then press Read, and it runs in large letters while you record."))
                .desired_width(f32::INFINITY)
                .desired_rows(((area.height() - 12.0) / 16.0) as usize);
            if ui.add(field).changed() {
                ed.prompter.writing = true; // the first letter must not take the field away
                ed.edit().script = text;
            }
        });
    });
}

fn read(ed: &mut Editor, ui: &mut Ui, area: Rect) {
    let choice = ed.settings.prompter.clone();
    let paint = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    paint.rect_filled(area, theme::ROUND, theme::BACK);
    // Short lines keep the eyes on the camera, but one long word has to fit.
    let size = choice.size.min((area.width() - 56.0) / 6.0).max(12.0);
    let column = (area.width() - 56.0).min(size * 14.0);
    let script = Script::new(&ed.p.script);
    let font = theme::strong(size);
    let from_right = from_right(&ed.p.script);
    let own = ed.p.script.chars().any(leftwards);
    let (g, count): (_, Vec<usize>) = match own.then(|| broken(&paint, &ed.p.script, &font, column)) {
        None => {
            let g = paint.layout(ed.p.script.clone(), font, Color32::PLACEHOLDER, column);
            let count = g.rows.iter().map(|r| r.glyphs.len() + r.ends_with_newline as usize).collect();
            (g, count)
        }
        Some(rows) => {
            let (text, count): (Vec<_>, _) = rows.into_iter().unzip();
            let mut job = egui::text::LayoutJob::simple(text.join("\n"), font, Color32::PLACEHOLDER, f32::INFINITY);
            job.halign = if from_right { egui::Align::RIGHT } else { egui::Align::LEFT };
            (paint.layout_job(job), count)
        }
    };
    let lines = Lines::new(&g, &count, &script);
    let all = script.all();

    let r = ui.interact(area, ui.scope_id().with("words"), Sense::click_and_drag());
    let wheel = if r.contains_pointer() { ui.input(|i| i.smooth_scroll_delta().y) } else { 0.0 };
    let by = r.drag_delta().y + wheel;
    let s = &mut ed.prompter;
    s.pos = s.pos.clamp(0.0, all);
    if by != 0.0 {
        s.pos = lines.pos(lines.y(s.pos) - by as f64);
        s.shown = s.pos;
    }
    // close to the upper edge, where the camera is
    let eye = area.top() + (area.height() * 0.3).max(size * 0.7).min(area.height() * 0.5);
    let left = area.center().x - column / 2.0;
    let dt = ui.input(|i| i.stable_dt).min(0.1) as f64;
    s.shown += (s.pos - s.shown) * (1.0 - (-dt * 14.0).exp());
    if (s.pos - s.shown).abs() < 0.02 {
        s.shown = s.pos;
    } else {
        ui.ctx().request_repaint();
    }
    let top = eye - lines.y(s.shown) as f32;
    if r.clicked()
        && let Some(at) = r.interact_pointer_pos()
    {
        let x = if choice.mirror { 2.0 * area.center().x - at.x } else { at.x };
        // among words from right to left egui does not know which letter it is, the line has to do
        s.pos = if own {
            lines.from((at.y - top) as f64)
        } else {
            script.until[g.cursor_from_pos(vec2(x - left, at.y - top)).index.0.min(script.until.len() - 1)]
        };
    }

    let origin = pos2(if own && from_right { left + column } else { left }, top);
    // what was said is dark, so one finds the place again after looking away
    let edge = top + lines.top(s.shown) as f32;
    for (part, color) in [(area.with_max_y(edge), theme::ON), (area.with_min_y(edge), theme::TEXT)] {
        let paint = paint.with_clip_rect(part.intersect(paint.clip_rect()));
        if choice.mirror {
            mirrored(ui, &paint, origin, &g, color, area.center().x);
        } else {
            paint.galley_with_override_text_color(origin, g.clone(), color);
        }
    }
    for (x, way) in [(area.left() + 6.0, 1.0), (area.right() - 6.0, -1.0)] {
        let p = |dx: f32, dy: f32| pos2(x + dx * way, eye + dy);
        paint.add(Shape::convex_polygon(vec![p(0.0, -8.0), p(12.0, 0.0), p(0.0, 8.0)], theme::accent(), Stroke::NONE));
    }
    if s.pos >= all && !s.running {
        paint.text(
            pos2(area.center().x, area.bottom() - 12.0),
            egui::Align2::CENTER_BOTTOM,
            t!("The end. Play begins again"),
            theme::BODY,
            theme::DIM,
        );
    }
}

/// Lines of a text with words from right to left, as egui has to be given them, and how many letters of the text each has.
/// egui can not break such lines: it counts the letters of these words twice.
/// ponytail: measures every word in every frame, from the cache of egui. Keep the lines if a script of an hour gets slow
fn broken(paint: &egui::Painter, text: &str, font: &egui::FontId, column: f32) -> Vec<(String, usize)> {
    let wide = |t: &str| paint.layout_no_wrap(t.into(), font.clone(), Color32::PLACEHOLDER).size().x;
    let mut out = vec![];
    for part in text.split_inclusive('\n') {
        let right = from_right(part);
        let mut line = |l: &str| out.push((ordered(l.trim_end(), right).into_owned(), l.chars().count()));
        let (mut from, mut at, mut x) = (0, 0, 0.0);
        for word in part.split_inclusive(char::is_whitespace) {
            let w = wide(word.trim_end());
            if at > from && x + w > column {
                line(&part[from..at]);
                (from, x) = (at, 0.0);
            }
            at += word.len();
            x += wide(word.trim_end_matches('\n'));
        }
        line(&part[from..]);
    }
    out
}

/// The letters as a mirror shows them: the same triangles, on the other side of `middle`.
fn mirrored(ui: &Ui, paint: &egui::Painter, at: Pos2, g: &Arc<Galley>, color: Color32, middle: f32) {
    let size = ui.ctx().fonts(|f| f.font_image_resolution());
    for row in &g.rows {
        let place = at + row.pos.to_vec2();
        if !row.visuals.mesh_bounds.translate(place.to_vec2()).y_range().intersects(paint.clip_rect().y_range()) {
            continue;
        }
        let mut mesh = row.visuals.mesh.clone();
        for v in &mut mesh.vertices {
            v.pos = pos2(2.0 * middle - (place.x + v.pos.x), place.y + v.pos.y);
            v.uv = pos2(v.uv.x / size[0] as f32, v.uv.y / size[1] as f32);
            v.color = color;
        }
        paint.add(Shape::mesh(mesh));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "Hello there. This is 3.5 times as fast! \"Really?\" she said.\nA new paragraph without an end\n\nThe last one.";

    #[test]
    fn a_sentence_back_and_on() {
        let s = Script::new(TEXT);
        let all: Vec<&str> = s.starts.iter().map(|i| &TEXT[*i..(*i + 7).min(TEXT.len())]).collect();
        assert_eq!(all, ["Hello t", "This is", "\"Really", "she sai", "A new p", "The las"]);
        let at = |i: usize| s.until[s.starts[i]];
        // in the middle of a sentence: to its start, right after it: one further
        assert_eq!(s.back(at(1) + 20.0), at(1));
        assert_eq!(s.back(at(1) + 3.0), at(0));
        assert_eq!((s.back(0.0), s.next(0.0), s.next(at(5) + 1.0)), (0.0, at(1), s.all()));
        // again and again gets to the beginning, and to the end
        let (mut p, mut n) = (s.all(), 0);
        while p > 0.0 {
            (p, n) = (s.back(p), n + 1);
        }
        assert!(n <= 7, "{n}");
        assert_eq!(Script::new("").back(5.0), 0.0);
        assert_eq!(Script::new("你好。再见！").starts, [0, 3]);
    }

    #[test]
    fn what_runs_is_on_screen() {
        use crate::render::{Gpu, Renderer};
        let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
        ed.edit().script = TEXT.into();
        ed.prompter_act(Action::PrompterRun);
        assert!(ed.prompter.running && ed.show_panel.take() == Some(Panel::Prompter));
        ed.prompter.seen = Some(Instant::now());
        ed.prompter_act(Action::PrompterNext);
        assert!(ed.show_panel.is_none());
    }

    #[test]
    fn it_runs_as_fast_as_it_says() {
        // a normal English text of 100 words
        let text =
            "When you record a video the words have to come at a pace that people can follow and that feels natural to say. ".repeat(5);
        let words = text.split_whitespace().count() as f64;
        let minutes = Script::new(&text).all() / WORD / 140.0;
        println!("{words} words take {:.1} s at 140 words per minute", minutes * 60.0);
        assert!((words / minutes / 140.0 - 1.0).abs() < 0.15);
    }

    #[test]
    fn lines_from_right_to_left_break_between_words() {
        let ctx = Context::default();
        theme::apply(&ctx);
        let text = "שלום לכולם וברוכים הבאים לסרטון (חלק ב) של 2026.\n\nمرحبا بكم جميعا في هذا الفيديو.\nabc def";
        let mut found = (0, 0);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let font = theme::strong(40.0);
            let lines = broken(ui.painter(), text, &font, 300.0);
            // all of the text is in them, and none is wider than there is room
            assert_eq!(lines.iter().map(|l| l.1).sum::<usize>(), text.chars().count());
            for (l, _) in &lines {
                let wide = ui.painter().layout_no_wrap(l.clone(), font.clone(), Color32::WHITE).size().x;
                assert!(wide <= 300.0, "{l}: {wide}");
            }
            assert!(lines.iter().any(|l| l.0 == "abc def") && lines.iter().any(|l| l.0.contains(".2026")), "{lines:?}");
            found = (lines.len(), lines.iter().filter(|l| l.0.is_empty()).count());
        });
        out.textures_delta.clear();
        assert!(found.0 > 5 && found.1 == 1, "{found:?}");
    }

    #[test]
    fn lines_go_up_evenly() {
        // three lines, the second one short, one empty between paragraphs
        let l = Lines(vec![[0.0, 50.0, 0.0, 30.0], [50.0, 50.0, 30.0, 40.0], [100.0, 50.0, 40.0, 46.0], [150.0, 50.0, 46.0, 80.0]]);
        let mut last = 0.0;
        for i in 0..=800 {
            let y = l.y(i as f64 / 10.0);
            assert!((0.0..1.0).contains(&(y - last)), "a step from {last} to {y}");
            last = y;
            assert!((l.pos(y) - i as f64 / 10.0).abs() < 1e-6);
        }
        assert_eq!(last, 200.0);
        assert_eq!((Lines(vec![]).y(3.0), Lines(vec![]).pos(3.0)), (0.0, 0.0));
    }
}
