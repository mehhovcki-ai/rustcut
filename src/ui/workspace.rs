use crate::ui::preview::{self, Screen};
use crate::ui::settings::config_dir;
use crate::ui::widgets::tab;
use crate::ui::{Editor, inspector, keyframes, library, loudness, mixer, record, source, spectrum, theme, timeline, transport};
use eframe::egui::{self, Color32, Frame, Margin, Role, Sense, Stroke, Ui, WidgetInfo, WidgetText, vec2};
use egui_tiles::{Behavior, Container, Linear, LinearDir, SimplificationOptions, TabState, TileId, Tiles, Tree, UiResponse};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Everything that can be shown, hidden and moved around.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Panel {
    Library,
    Source,
    Player,
    Details,
    Timeline,
    Keyframes,
    Mixer,
    Record,
    Loudness,
    Tones,
}

impl Panel {
    pub const ALL: [(Panel, &'static str); 10] = [
        (Panel::Library, "Library"),
        (Panel::Source, "Source"),
        (Panel::Player, "Player"),
        (Panel::Details, "Details"),
        (Panel::Timeline, "Timeline"),
        (Panel::Keyframes, "Keyframes"),
        (Panel::Mixer, "Mixer"),
        (Panel::Record, "Record"),
        (Panel::Loudness, "Loudness"),
        (Panel::Tones, "Tones"),
    ];
    pub fn name(self) -> &'static str {
        Panel::ALL.iter().find(|p| p.0 == self).unwrap().1
    }
}

/// Ready-made layouts for one kind of work each. The user can change every one of them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Page {
    Cut,
    Assemble,
    Animate,
    Sound,
}

impl Page {
    pub const ALL: [(Page, &'static str, &'static str); 4] = [
        (Page::Cut, "Cut", "Library, player, details and timeline"),
        (Page::Assemble, "Assemble", "Source next to the player, to pick the good parts of long footage"),
        (Page::Animate, "Animate", "Keyframes and curves of the selected clip under the timeline"),
        (Page::Sound, "Sound", "Mixer with faders and meters, large timeline"),
    ];

    fn layout(self) -> Tree<Panel> {
        let mut t = Tiles::default();
        let row = |t: &mut Tiles<Panel>, dir: LinearDir, parts: &[(TileId, f32)]| {
            let mut l = Linear::new(dir, parts.iter().map(|p| p.0).collect());
            parts.iter().for_each(|&(id, share)| l.shares.set_share(id, share));
            t.insert_container(Container::Linear(l))
        };
        let [library, player, details, timeline] =
            [Panel::Library, Panel::Player, Panel::Details, Panel::Timeline].map(|p| t.insert_pane(p));
        let (h, v) = (LinearDir::Horizontal, LinearDir::Vertical);
        let root = match self {
            Page::Cut => {
                let top = row(&mut t, h, &[(library, 0.24), (player, 0.53), (details, 0.23)]);
                row(&mut t, v, &[(top, 0.6), (timeline, 0.4)])
            }
            Page::Assemble => {
                let source = t.insert_pane(Panel::Source);
                let side = t.insert_tab_tile(vec![library, details]);
                let top = row(&mut t, h, &[(source, 0.5), (player, 0.5)]);
                let low = row(&mut t, h, &[(side, 0.25), (timeline, 0.75)]);
                row(&mut t, v, &[(top, 0.52), (low, 0.48)])
            }
            Page::Animate => {
                let keys = t.insert_pane(Panel::Keyframes);
                let side = t.insert_tab_tile(vec![details, library]);
                let top = row(&mut t, h, &[(player, 0.74), (side, 0.26)]);
                row(&mut t, v, &[(top, 0.5), (timeline, 0.2), (keys, 0.3)])
            }
            Page::Sound => {
                let [mixer, tones, loud, record] = [Panel::Mixer, Panel::Tones, Panel::Loudness, Panel::Record].map(|p| t.insert_pane(p));
                let mixer = t.insert_tab_tile(vec![mixer, tones, loud]);
                let side = t.insert_tab_tile(vec![player, record, library, details]);
                let top = row(&mut t, h, &[(mixer, 0.68), (side, 0.32)]);
                row(&mut t, v, &[(top, 0.45), (timeline, 0.55)])
            }
        };
        Tree::new(egui::Id::unique(("workspace", self as u8)), root, t)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub page: Page,
    pages: BTreeMap<Page, Tree<Panel>>,
    /// headers on every panel, to drag them around
    pub arranging: bool,
}

impl Default for Workspace {
    fn default() -> Self {
        Workspace { page: Page::Cut, pages: BTreeMap::new(), arranging: false }
    }
}

struct Panes<'a> {
    ed: &'a mut Editor,
    screen: &'a mut Screen,
    arranging: bool,
}

impl Workspace {
    pub fn load() -> Workspace {
        let s = std::fs::read(config_dir().join("workspace.json")).ok();
        let mut w: Workspace = s.and_then(|s| serde_json::from_slice(&s).ok()).unwrap_or_default();
        w.arranging = false;
        w
    }
    pub fn save(&self) {
        let _ = std::fs::write(config_dir().join("workspace.json"), serde_json::to_vec(self).unwrap_or_default());
    }

    fn tree(&mut self) -> &mut Tree<Panel> {
        let page = self.page;
        self.pages.entry(page).or_insert_with(|| page.layout())
    }

    pub fn show(&mut self, ed: &mut Editor, screen: &mut Screen, ui: &mut Ui) {
        let mut panes = Panes { ed, screen, arranging: self.arranging };
        self.tree().ui(&mut panes, ui);
    }

    /// page buttons in the top bar
    pub fn pages(&mut self, ui: &mut Ui) {
        for (page, name, hint) in Page::ALL {
            let wide = ui.painter().layout_no_wrap(name.into(), theme::BODY, theme::TEXT).size().x + 24.0;
            let (rect, r) = ui.allocate_exact_size(vec2(wide, ui.max_rect().height()), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Tab, true, self.page == page, name));
            tab(ui.painter(), rect, &r, name, None, self.page == page);
            if r.on_hover_text(hint).clicked() {
                self.page = page;
                self.save();
            }
        }
    }

    /// put a panel on screen, next to the details when this page does not have it
    pub fn open(&mut self, panel: Panel) {
        let tree = self.tree();
        let id = tree.tiles.find_pane(&panel).unwrap_or_else(|| {
            let new = tree.tiles.insert_pane(panel);
            // music and tones are wide, the microphone is narrow
            let wide = matches!(panel, Panel::Tones | Panel::Loudness);
            let host = tree.tiles.find_pane(if wide { &Panel::Timeline } else { &Panel::Details });
            match (host, tree.root) {
                (Some(host), _) => {
                    let place = tree.tiles.parent_of(host);
                    let tabs = tree.tiles.insert_tab_tile(vec![host, new]);
                    match place.and_then(|p| tree.tiles.get_mut(p)) {
                        Some(egui_tiles::Tile::Container(Container::Linear(l))) => {
                            let share = l.shares[host];
                            l.children.iter_mut().filter(|c| **c == host).for_each(|c| *c = tabs);
                            l.shares.set_share(tabs, share);
                        }
                        Some(egui_tiles::Tile::Container(Container::Tabs(t))) => {
                            // they are in tabs already, one more
                            t.children.iter_mut().filter(|c| **c == host).for_each(|c| *c = tabs);
                        }
                        Some(egui_tiles::Tile::Container(Container::Grid(_)) | egui_tiles::Tile::Pane(_)) | None => tree.root = Some(tabs),
                    }
                }
                (None, Some(old)) => tree.root = Some(tree.tiles.insert_horizontal_tile(vec![old, new])),
                (None, None) => tree.root = Some(new),
            }
            new
        });
        tree.tiles.set_visible(id, true);
        tree.make_active(|t, _| t == id);
        self.save();
    }

    /// the View menu: panels on and off, moving them, back to the original layout
    pub fn menu(&mut self, ui: &mut Ui) {
        for (panel, name) in Panel::ALL {
            let tree = self.tree();
            let id = tree.tiles.find_pane(&panel);
            let mut on = id.is_some_and(|id| tree.tiles.is_visible(id));
            if ui.checkbox(&mut on, name).changed() {
                match id {
                    Some(id) => tree.tiles.set_visible(id, on),
                    None => {
                        // next to everything else, from there it can be dragged
                        let new = tree.tiles.insert_pane(panel);
                        match tree.root {
                            Some(old) => tree.root = Some(tree.tiles.insert_horizontal_tile(vec![old, new])),
                            None => tree.root = Some(new),
                        }
                    }
                }
                self.save();
            }
        }
        ui.separator();
        if ui.checkbox(&mut self.arranging, "Arrange panels").on_hover_text("Shows a header on every panel to drag it by").changed() {
            self.save();
            ui.close();
        }
        if ui.button("Reset this page").clicked() {
            self.pages.remove(&self.page);
            self.save();
            ui.close();
        }
    }
}

impl Behavior<Panel> for Panes<'_> {
    fn pane_ui(&mut self, ui: &mut Ui, _: TileId, panel: &mut Panel) -> UiResponse {
        let ed = &mut *self.ed;
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::PANEL);
        // keys act on the source or on the timeline, whichever was clicked last
        if ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(ui.max_rect()) {
            match panel {
                Panel::Source => ed.source_focus = true,
                Panel::Timeline | Panel::Player => ed.source_focus = false,
                _ => {}
            }
        }
        let inside = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| add(ui));
        };
        match panel {
            Panel::Library => inside(ui, &mut |ui| library::show(ed, ui)),
            Panel::Details => inside(ui, &mut |ui| inspector::show(ed, ui)),
            Panel::Mixer => inside(ui, &mut |ui| mixer::show(ed, ui)),
            Panel::Record => inside(ui, &mut |ui| record::show(ed, ui)),
            Panel::Loudness => inside(ui, &mut |ui| loudness::show(ed, ui)),
            Panel::Tones => inside(ui, &mut |ui| spectrum::show(ed, ui)),
            Panel::Source => source::show(ed, &self.screen.state, ui),
            Panel::Keyframes => keyframes::show(ed, ui),
            Panel::Timeline => timeline::show(ed, ui),
            Panel::Player => {
                egui::Panel::bottom("transport").show_separator_line(false).show(ui, |ui| transport::show(ed, ui));
                preview::show(ed, self.screen, ui);
            }
        }
        UiResponse::None
    }
    fn tab_title_for_pane(&mut self, panel: &Panel) -> WidgetText {
        panel.name().into()
    }
    fn is_tab_closable(&self, _: &Tiles<Panel>, _: TileId) -> bool {
        self.arranging
    }
    fn simplification_options(&self) -> SimplificationOptions {
        SimplificationOptions { all_panes_must_have_tabs: self.arranging, ..Default::default() }
    }
    fn gap_width(&self, _: &egui::Style) -> f32 {
        3.0
    }
    fn tab_bar_height(&self, _: &egui::Style) -> f32 {
        theme::BAR
    }
    fn min_size(&self) -> f32 {
        120.0
    }
    fn tab_bar_color(&self, _: &egui::Visuals) -> Color32 {
        theme::BACK
    }
    fn tab_bg_color(&self, _: &egui::Visuals, _: &Tiles<Panel>, _: TileId, s: &TabState) -> Color32 {
        if s.active { theme::PANEL } else { theme::BACK }
    }
    fn tab_text_color(&self, _: &egui::Visuals, _: &Tiles<Panel>, _: TileId, s: &TabState) -> Color32 {
        if s.active { theme::TEXT } else { theme::DIM }
    }
    fn tab_outline_stroke(&self, _: &egui::Visuals, _: &Tiles<Panel>, _: TileId, _: &TabState) -> Stroke {
        Stroke::NONE
    }
}
