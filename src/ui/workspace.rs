use crate::model::Id;
use crate::presence::Doing;
use crate::ui::preview::{self, Screen};
use crate::ui::settings::config_dir;
use crate::ui::widgets::{icon_button, icons, tab};
use crate::ui::{
    Editor, captions, history, inspector, keyframes, library, loudness, mixer, prompter, record, scopes, source, spectrum, theme, timeline,
    transport, tutorial,
};
use eframe::egui::{self, Color32, Frame, Margin, Role, Sense, Stroke, Ui, WidgetInfo, WidgetText, vec2};
use egui_tiles::{
    Behavior, Container, ContainerKind, Linear, LinearDir, SimplificationOptions, TabState, Tabs, Tile, TileId, Tiles, Tree, UiResponse,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeSet;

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
    History,
    Prompter,
    Captions,
    Scopes,
}

impl Panel {
    pub const ALL: [(Panel, &'static str); 14] = [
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
        (Panel::History, "History"),
        (Panel::Prompter, "Teleprompter"),
        (Panel::Captions, "Captions"),
        (Panel::Scopes, "Scopes"),
    ];
    pub fn name(self) -> &'static str {
        Panel::ALL.iter().find(|p| p.0 == self).unwrap().1
    }
}

/// Ready-made layouts for one kind of work each. The user can change every one of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Page {
    Cut,
    Assemble,
    Animate,
    Sound,
    Colour,
}

impl Page {
    pub const ALL: [(Page, &'static str, &'static str); 5] = [
        (Page::Cut, "Cut", "Library, player, details and timeline"),
        (Page::Assemble, "Assemble", "Source next to the player, to pick the good parts of long footage"),
        (Page::Animate, "Animate", "Keyframes and curves of the selected clip under the timeline"),
        (Page::Sound, "Sound", "Mixer with faders and meters beside the player"),
        (Page::Colour, "Colour", "Scopes that measure the picture, below the looks and effects"),
    ];

    /// `cut` is how the first page looks now. Pages that only add a panel start from it, so nothing jumps
    /// when one goes to them.
    fn layout(self, cut: Option<&Tree<Panel>>) -> Tree<Panel> {
        let with = |panel, at, share| {
            let mut t = cut.cloned().unwrap_or_else(|| Page::Cut.layout(None));
            add(&mut t, panel, at, share);
            t
        };
        match self {
            Page::Animate => return with(Panel::Keyframes, Panel::Timeline, Some(0.55)),
            Page::Sound => return with(Panel::Mixer, Panel::Details, None),
            Page::Colour => return with(Panel::Scopes, Panel::Library, Some(0.45)),
            Page::Cut | Page::Assemble => {}
        }
        let mut t = Tiles::default();
        let row = |t: &mut Tiles<Panel>, dir: LinearDir, parts: &[(TileId, f32)]| {
            let mut l = Linear::new(dir, parts.iter().map(|p| p.0).collect());
            parts.iter().for_each(|&(id, share)| l.shares.set_share(id, share));
            t.insert_container(Container::Linear(l))
        };
        let [library, player, details, timeline] =
            [Panel::Library, Panel::Player, Panel::Details, Panel::Timeline].map(|p| t.insert_pane(p));
        let (h, v) = (LinearDir::Horizontal, LinearDir::Vertical);
        let root = if self == Page::Assemble {
            let source = t.insert_pane(Panel::Source);
            let side = t.insert_tab_tile(vec![library, details]);
            let top = row(&mut t, h, &[(source, 0.5), (player, 0.5)]);
            let low = row(&mut t, h, &[(side, 0.25), (timeline, 0.75)]);
            row(&mut t, v, &[(top, 0.52), (low, 0.48)])
        } else {
            let top = row(&mut t, h, &[(library, 0.24), (player, 0.53), (details, 0.23)]);
            row(&mut t, v, &[(top, 0.6), (timeline, 0.4)])
        };
        Tree::new(egui::Id::unique("workspace"), root, t)
    }
}

/// Show a panel in the place of the one called `at`, everything else stays where it is. With a share it gets that
/// much of the place, below the other. Without one the two are tabs and the new one is in front.
fn add(tree: &mut Tree<Panel>, panel: Panel, at: Panel, share: Option<f32>) {
    let t = &mut tree.tiles;
    if let Some(id) = t.find_pane(&panel) {
        t.set_visible(id, true);
        return;
    }
    let new = t.insert_pane(panel);
    if let Some(mut place) = t.find_pane(&at) {
        t.set_visible(place, true);
        // with others in front of it or behind it: below all of them, or one more tab
        if let Some(host) = t.parent_of(place)
            && let Some(Tile::Container(Container::Tabs(tabs))) = t.get_mut(host)
        {
            if share.is_none() {
                tabs.add_child(new);
                tabs.set_active(new);
                return;
            }
            tabs.set_active(place);
            place = host;
        }
        // the place keeps its id and with it its size
        let was = t.get(place).unwrap().clone();
        let old = t.insert_new(was);
        let both = match share {
            Some(x) => {
                let mut l = Linear::new(LinearDir::Vertical, vec![old, new]);
                l.shares.set_share(old, 1.0 - x);
                l.shares.set_share(new, x);
                Container::Linear(l)
            }
            None => {
                let mut tabs = Tabs::new(vec![new, old]);
                tabs.set_active(new);
                Container::Tabs(tabs)
            }
        };
        *t.get_mut(place).unwrap() = Tile::Container(both);
    } else {
        tree.root = Some(tree.root.map_or(new, |all| t.insert_horizontal_tile(vec![all, new])));
    }
}

fn title(tiles: &Tiles<Panel>, id: TileId) -> String {
    match tiles.get(id) {
        Some(Tile::Pane(p)) => t!(p.name()).into(),
        Some(Tile::Container(c)) => c.children().map(|c| title(tiles, *c)).collect::<Vec<_>>().join(", "),
        None => String::new(),
    }
}

/// a page of the top bar
#[derive(Clone, Serialize, Deserialize)]
struct Tab {
    name: String,
    /// what it goes back to, None for a page of the user
    base: Option<Page>,
    /// None until it is opened for the first time
    tree: Option<Tree<Panel>>,
}

impl Tab {
    /// its name in the language of the window, as long as nobody gave it another one
    fn shown(&self) -> Cow<'_, str> {
        match Page::ALL.iter().find(|p| Some(p.0) == self.base) {
            Some(p) if p.1 == self.name => crate::lang::text_in("page", &self.name).into(),
            _ if self.name.trim().is_empty() => t!("Page").into(),
            _ => crate::lang::given(&self.name),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    tabs: Vec<Tab>,
    /// how many pages rustcut came with when this was saved, a new one is shown once
    known: usize,
    at: usize,
    /// headers on every panel, to drag them around
    #[serde(skip)]
    pub arranging: bool,
    #[serde(skip)]
    selected: BTreeSet<Id>,
}

impl Default for Workspace {
    fn default() -> Self {
        Workspace { tabs: Page::ALL.map(|p| p.0.tab()).into(), known: Page::ALL.len(), at: 0, arranging: false, selected: BTreeSet::new() }
    }
}

impl Page {
    fn tab(self) -> Tab {
        let name = Page::ALL.iter().find(|p| p.0 == self).unwrap().1;
        Tab { name: name.into(), base: Some(self), tree: None }
    }
}

struct Panes<'a> {
    ed: &'a mut Editor,
    screen: &'a mut Screen,
    arranging: bool,
}

/// what the menu of a page wants
enum Change {
    Copy,
    Move(usize),
    Reset,
    Remove,
}

/// where the mixer leaves the wish to be moved
pub fn move_mixer() -> egui::Id {
    egui::Id::unique("move mixer")
}

impl Workspace {
    pub fn load() -> Workspace {
        let s = std::fs::read(config_dir().join("workspace.json")).ok();
        let mut w = s.map_or_else(Workspace::default, |s| Workspace::read(&s));
        w.tidy();
        w
    }
    fn read(text: &[u8]) -> Workspace {
        // the first versions had four pages and did not say so
        let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(text) else { return Workspace::default() };
        if v.get("known").is_none() {
            v["known"] = 4.into();
        }
        let mut w: Workspace = serde_json::from_value(v).unwrap_or_default();
        for (page, ..) in Page::ALL.into_iter().skip(w.known) {
            // where it stands when nobody moved anything
            let at = w.tabs.iter().rposition(|t| t.base.is_some()).map_or(0, |i| i + 1);
            w.at += (w.at >= at && !w.tabs.is_empty()) as usize;
            w.tabs.insert(at, page.tab());
        }
        w.known = Page::ALL.len();
        w
    }
    pub fn save(&self) {
        let _ = std::fs::write(config_dir().join("workspace.json"), serde_json::to_vec(self).unwrap_or_default());
    }

    /// there is always a page to show
    fn tidy(&mut self) {
        if self.tabs.is_empty() {
            self.tabs.push(Page::Cut.tab());
        }
        self.at = self.at.min(self.tabs.len() - 1);
    }

    fn tree(&mut self) -> &mut Tree<Panel> {
        if self.tabs[self.at].tree.is_none() {
            let cut = self.tabs.iter().find(|t| t.base == Some(Page::Cut)).and_then(|t| t.tree.as_ref());
            self.tabs[self.at].tree = Some(self.tabs[self.at].base.unwrap_or(Page::Cut).layout(cut));
        }
        self.tabs[self.at].tree.as_mut().unwrap()
    }

    /// the keyframes panel, on this page or on the one that has it
    fn show_keys(&mut self) {
        let keys = |t: &Tile<Panel>| matches!(t, Tile::Pane(Panel::Keyframes));
        if self.tree().tiles.find_pane(&Panel::Keyframes).is_none()
            && let Some(i) = self.tabs.iter().position(|t| t.base == Some(Page::Animate))
        {
            self.at = i;
        }
        self.tree().make_active(|_, t| keys(t));
        self.save();
    }

    pub fn show(&mut self, ed: &mut Editor, screen: &mut Screen, ui: &mut Ui) {
        if std::mem::take(&mut ed.show_keys) {
            self.show_keys();
        }
        self.follow_selection(ed);
        let mut panes = Panes { ed, screen, arranging: self.arranging };
        self.tree().ui(&mut panes, ui);
        if ui.data_mut(|d| d.remove_temp::<bool>(move_mixer())).is_some() {
            self.move_mixer();
            self.save();
        }
    }

    #[cfg(test)]
    pub fn is_in_front(&self, panel: Panel) -> bool {
        self.tabs[self.at].tree.as_ref().is_some_and(|t| t.tiles.find_pane(&panel).is_some_and(|id| t.active_tiles().contains(&id)))
    }
    #[cfg(test)]
    pub fn close(&mut self, panel: Panel) {
        let tree = self.tree();
        let id = tree.tiles.find_pane(&panel).unwrap();
        tree.tiles.set_visible(id, false);
    }
    /// `below` in one place with `front`, which is seen.
    #[cfg(test)]
    pub fn stacked(below: Panel, front: Panel) -> Workspace {
        let mut w = Workspace::default();
        let tree = w.tree();
        let id = tree.tiles.find_pane(&below).unwrap();
        tree.remove_recursively(id);
        add(tree, below, front, None);
        let id = tree.tiles.find_pane(&front).unwrap();
        tree.make_active(|t, _| t == id);
        w
    }

    /// Brings Details to the front when a clip was clicked or added. Not while something is recorded, and not over the player or
    /// the timeline when that is where the mouse is. Details that somebody has closed stay closed, but for typing a text.
    fn follow_selection(&mut self, ed: &mut Editor) {
        let new = ed.sel.iter().any(|id| !self.selected.contains(id));
        self.selected = ed.sel.clone();
        let clicked = std::mem::take(&mut ed.clicked) || new && ed.ctx.input(|i| i.pointer.any_pressed() || i.pointer.any_released());
        if ed.recording() || ed.filming() {
            ed.focus_text &= self.tree().tiles.find_pane(&Panel::Details).is_some_and(|id| self.tree().active_tiles().contains(&id));
            return;
        }
        if !(clicked || ed.focus_text) || ed.sel.is_empty() {
            return;
        }
        let mouse = ed.ctx.input(|i| i.pointer.latest_pos());
        let tree = self.tree();
        let details = tree.tiles.find_pane(&Panel::Details);
        let Some(id) = details.filter(|id| tree.tiles.is_visible(*id)) else {
            if ed.focus_text {
                self.open(Panel::Details);
            }
            return;
        };
        let active = tree.active_tiles();
        if active.contains(&id) {
            return;
        }
        let works = |t: &TileId| matches!(tree.tiles.get_pane(t), Some(Panel::Player | Panel::Timeline));
        let here = |t: &TileId| mouse.is_some_and(|m| tree.tiles.rect(*t).is_some_and(|r| r.contains(m)));
        let under = active.iter().copied().find(|t| works(t) && here(t));
        let mut after = tree.clone();
        after.make_active(|t, _| t == id);
        if ed.focus_text || under.is_none_or(|u| after.active_tiles().contains(&u)) {
            *tree = after;
            self.save();
        }
    }

    /// for the profile in Discord. A page of one's own has a name that is nobody's business
    pub fn doing(&self) -> Doing {
        match self.tabs.get(self.at).and_then(|t| t.base) {
            Some(Page::Animate) => Doing::Animating,
            Some(Page::Sound) => Doing::Sound,
            Some(Page::Colour) => Doing::Colour,
            _ => Doing::Cutting,
        }
    }

    /// A command wants to show a panel: the microphone and the steps beside the details, a file beside the player, what follows the time at the timeline.
    pub fn open(&mut self, panel: Panel) {
        let tree = self.tree();
        if tree.tiles.find_pane(&panel).is_none() {
            let at = match panel {
                Panel::Record | Panel::History | Panel::Scopes => Panel::Details,
                // next to the player, so both pictures can be compared
                Panel::Source | Panel::Prompter | Panel::Captions => Panel::Library,
                _ => Panel::Timeline,
            };
            add(tree, panel, at, None);
        }
        if let Some(id) = tree.tiles.find_pane(&panel) {
            tree.tiles.set_visible(id, true);
            tree.make_active(|t, _| t == id);
        }
        self.save();
    }

    /// between a place beside the player, where faders are long, and one under the timeline with room for many tracks
    fn move_mixer(&mut self) {
        let tree = self.tree();
        let Some(id) = tree.tiles.find_pane(&Panel::Mixer) else { return };
        let below = tree.tiles.parent_of(id).is_some_and(|p| {
            let around = tree.tiles.get_container(p);
            around.is_some_and(|c| {
                c.kind() == ContainerKind::Vertical && c.children().any(|c| tree.tiles.get_pane(c) == Some(&Panel::Timeline))
            })
        });
        tree.remove_recursively(id);
        tree.simplify(&SimplificationOptions::default());
        if below { add(tree, Panel::Mixer, Panel::Details, None) } else { add(tree, Panel::Mixer, Panel::Timeline, Some(0.6)) }
    }

    /// page buttons in the top bar
    pub fn pages(&mut self, ui: &mut Ui) {
        let mut change = None;
        for i in 0..self.tabs.len() {
            let t = &self.tabs[i];
            let (name, on) = (t.shown(), self.at == i);
            let wide = ui.painter().layout_no_wrap(name.to_string(), theme::BODY, theme::TEXT).size().x + 24.0;
            let (rect, r) = ui.allocate_exact_size(vec2(wide, ui.max_rect().height()), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, &*name));
            tab(ui.painter(), rect, &r, &name, None, on);
            let hint = Page::ALL.iter().find(|p| Some(p.0) == t.base).map_or(t!("Your own page"), |p| t!(p.2));
            let r = r.on_hover_text(tf!("{hint}\nRight click to change this page"));
            if r.clicked() {
                if t.base == Some(Page::Colour) && !on {
                    library::for_colour(ui);
                }
                self.at = i;
                self.save();
            }
            // typing a name must not close it
            let stay = egui::PopupCloseBehavior::CloseOnClickOutside;
            egui::Popup::context_menu(&r).close_behavior(stay).show(|ui| {
                if let Some(c) = self.page_menu(ui, i) {
                    change = Some((i, c));
                    ui.close();
                }
            });
        }
        let plus = icon_button(ui, icons::PLUS, None, "Add a page");
        egui::Popup::menu(&plus).show(|ui| {
            if ui.button(t!("New page like this one")).clicked() {
                change = Some((self.at, Change::Copy));
            }
            for (page, name, hint) in Page::ALL {
                if !self.tabs.iter().any(|t| t.base == Some(page))
                    && ui.button(crate::lang::text_in("page", name)).on_hover_text(t!(hint)).clicked()
                {
                    self.tabs.push(page.tab());
                    self.at = self.tabs.len() - 1;
                    self.save();
                }
            }
        });
        if let Some((i, c)) = change {
            self.change(i, c);
            self.save();
        }
    }

    fn page_menu(&mut self, ui: &mut Ui, i: usize) -> Option<Change> {
        ui.set_min_width(180.0);
        let mut typed = self.tabs[i].shown().to_string();
        let name = egui::TextEdit::singleline(&mut typed).char_limit(24).desired_width(130.0);
        let name = ui.horizontal(|ui| [ui.weak(t!("Name")), ui.add(name)]).inner[1].clone();
        // ready to type, or the letters would be shortcuts
        if ui.memory(|m| m.focused().is_none()) && !name.lost_focus() {
            name.request_focus();
        }
        if name.changed() {
            self.tabs[i].name = typed;
            self.save();
        }
        if name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            ui.close();
        }
        let count = self.tabs.len();
        let mut out = None;
        for (text, can, what) in [
            (t!("Move left"), i > 0, Change::Move(i.saturating_sub(1))),
            (t!("Move right"), i + 1 < count, Change::Move(i + 1)),
            (t!("New page like this one"), true, Change::Copy),
            (t!("Reset the layout"), self.tabs[i].base.is_some(), Change::Reset),
            (t!("Remove"), count > 1, Change::Remove),
        ] {
            if ui.add_enabled(can, egui::Button::new(text)).clicked() {
                out = Some(what);
            }
        }
        out
    }

    fn change(&mut self, i: usize, c: Change) {
        match c {
            Change::Copy => {
                self.at = i;
                let old = self.tree();
                // panels remember things by the id of their tree
                let id = egui::Id::unique(("workspace", std::time::SystemTime::now()));
                let tree = old.root.map_or_else(|| Tree::empty(id), |root| Tree::new(id, root, old.tiles.clone()));
                let taken = |n: &String| self.tabs.iter().any(|t| t.name == *n);
                let name = (1..).map(|n| format!("My page {n}")).find(|n| !taken(n)).unwrap();
                self.tabs.insert(i + 1, Tab { name, base: None, tree: Some(tree) });
                self.at = i + 1;
            }
            Change::Move(to) => {
                self.tabs.swap(i, to);
                if self.at == i {
                    self.at = to;
                } else if self.at == to {
                    self.at = i;
                }
            }
            Change::Reset => self.tabs[i].tree = None,
            Change::Remove => {
                self.tabs.remove(i);
                self.at -= (self.at > i) as usize;
            }
        }
        self.tidy();
    }

    /// the View menu: panels on and off, moving them, back to the original layout
    pub fn menu(&mut self, ui: &mut Ui) {
        for (panel, name) in Panel::ALL {
            let name = t!(name);
            let tree = self.tree();
            let id = tree.tiles.find_pane(&panel);
            let mut on = id.is_some_and(|id| tree.tiles.is_visible(id));
            if ui.checkbox(&mut on, name).changed() {
                match id {
                    Some(id) => tree.tiles.set_visible(id, on),
                    // from there it can be dragged
                    None => match panel {
                        Panel::Captions => add(tree, panel, Panel::Library, None),
                        Panel::Scopes => add(tree, panel, Panel::Library, Some(0.45)),
                        Panel::Keyframes => add(tree, panel, Panel::Timeline, Some(0.55)),
                        _ => add(tree, panel, Panel::Details, None),
                    },
                }
                self.save();
            }
        }
        ui.separator();
        if ui.checkbox(&mut self.arranging, t!("Arrange panels")).on_hover_text(t!("Shows a header on every panel to drag it by")).changed()
        {
            self.save();
            ui.close();
        }
        if ui.add_enabled(self.tabs[self.at].base.is_some(), egui::Button::new(t!("Reset this page"))).clicked() {
            self.change(self.at, Change::Reset);
            self.save();
            ui.close();
        }
        if ui.button(t!("Reset all pages")).on_hover_text(t!("Brings back the pages rustcut comes with, your own ones go")).clicked() {
            *self = Workspace::default();
            self.save();
            ui.close();
        }
    }
}

/// A panel too narrow for its rows can be moved sideways, nothing is cut off for good.
fn at_least(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)) {
    if ui.available_width() >= inspector::NARROW {
        return add(ui);
    }
    egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
        ui.set_width(inspector::NARROW);
        add(ui)
    });
}

impl Behavior<Panel> for Panes<'_> {
    fn pane_ui(&mut self, ui: &mut Ui, _: TileId, panel: &mut Panel) -> UiResponse {
        let ed = &mut *self.ed;
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::PANEL);
        tutorial::spot(ui, panel.name(), ui.max_rect());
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
            Panel::Details => inside(ui, &mut |ui| at_least(ui, &mut |ui| inspector::show(ed, ui))),
            Panel::Mixer => inside(ui, &mut |ui| mixer::show(ed, ui)),
            Panel::Record => inside(ui, &mut |ui| at_least(ui, &mut |ui| record::show(ed, ui))),
            Panel::Loudness => inside(ui, &mut |ui| loudness::show(ed, ui)),
            Panel::Tones => inside(ui, &mut |ui| spectrum::show(ed, ui)),
            Panel::History => inside(ui, &mut |ui| history::show(ed, ui)),
            Panel::Prompter => inside(ui, &mut |ui| prompter::show(ed, ui)),
            Panel::Captions => inside(ui, &mut |ui| captions::show(ed, ui)),
            Panel::Scopes => {
                let screen = &*self.screen;
                inside(ui, &mut |ui| scopes::show(ed, screen, ui))
            }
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
        t!(panel.name()).into()
    }
    /// Several in one place are called what they are, and not "Vertical".
    fn tab_title_for_tile(&mut self, tiles: &Tiles<Panel>, id: TileId) -> WidgetText {
        title(tiles, id).into()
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

#[test]
fn pages() {
    let has = |w: &mut Workspace, p: Panel| w.tree().tiles.find_pane(&p).is_some();
    let mut w = Workspace::default();
    let cut = [Panel::Library, Panel::Player, Panel::Details, Panel::Timeline];
    // what was changed on the first page is there on those that only add a panel
    assert!(cut.iter().all(|p| has(&mut w, *p)));
    let library = w.tree().tiles.find_pane(&Panel::Library).unwrap();
    w.tree().tiles.set_visible(library, false);
    for (i, new) in [(4, Panel::Scopes), (2, Panel::Keyframes), (3, Panel::Mixer)] {
        w.at = i;
        assert!(has(&mut w, new) && cut.iter().all(|p| has(&mut w, *p)), "{new:?}");
        if i == 4 {
            continue; // the scopes go below the library, so that one is needed
        }
        assert!(!w.tree().is_visible(library));
        let mixer = w.tree().tiles.find_pane(&new).unwrap();
        assert!(w.tree().active_tiles().contains(&mixer) || i == 2);
    }
    // the mixer goes down and back, nothing gets lost on the way
    let place = |w: &mut Workspace| {
        let t = &w.tree().tiles;
        let around = t.parent_of(t.find_pane(&Panel::Mixer).unwrap()).unwrap();
        t.get_container(around).unwrap().kind()
    };
    for kind in [ContainerKind::Tabs, ContainerKind::Vertical, ContainerKind::Tabs, ContainerKind::Vertical] {
        assert_eq!(place(&mut w), kind);
        w.move_mixer();
        assert!(cut.iter().all(|p| has(&mut w, *p)));
    }
    // a copy is a page of its own
    w.change(3, Change::Copy);
    assert_eq!((w.at, w.tabs.len()), (4, 6));
    assert!(w.tabs[3].tree.as_ref().unwrap().id() != w.tabs[4].tree.as_ref().unwrap().id());
    w.change(4, Change::Move(3));
    assert_eq!((w.at, w.tabs[3].base), (3, None));
    let mut w: Workspace = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
    assert!((w.at, w.tabs.len()) == (3, 6) && has(&mut w, Panel::Mixer));
    // somebody who never had the page Colour gets it once, behind the others and in front of nothing they work with
    let mut old = serde_json::to_value(&w).unwrap();
    old.as_object_mut().unwrap().remove("known");
    old["tabs"].as_array_mut().unwrap().retain(|t| t["base"] != "Colour");
    let mut new = Workspace::read(old.to_string().as_bytes());
    assert_eq!((new.at, new.tabs.len(), new.tabs[5].base), (3, 6, Some(Page::Colour)));
    new.change(5, Change::Remove);
    let again = Workspace::read(&serde_json::to_vec(&new).unwrap());
    assert_eq!((again.at, again.tabs.len()), (3, 5));
    // the last page stays
    (0..9).for_each(|_| w.change(0, Change::Remove));
    assert!(w.tabs.len() == 1 && !w.tree().is_empty());
}

#[test]
fn a_page_with_one_more_panel_shows_it_also_behind_captions() {
    let mut w = Workspace::default();
    w.open(Panel::Captions);
    let seen = |w: &mut Workspace| {
        let t = w.tree();
        let all = t.active_tiles();
        [Panel::Library, Panel::Captions, Panel::Scopes].map(|p| t.tiles.find_pane(&p).is_some_and(|id| all.contains(&id)))
    };
    assert_eq!(seen(&mut w), [false, true, false]);
    w.at = 4;
    assert_eq!(seen(&mut w), [true, false, true], "the scopes are below, with the looks and effects in front");
    let t = &w.tree().tiles;
    let host = t.parent_of(t.find_pane(&Panel::Library).unwrap()).unwrap();
    let names: Vec<String> = t.get_container(host).unwrap().children().map(|c| title(t, *c)).collect();
    assert_eq!(names.iter().map(|n| &n[..]).collect::<BTreeSet<_>>(), ["Captions", "Library"].into());
    // one more goes beside them, not into a row of tabs inside of one
    w.open(Panel::Source);
    let t = &w.tree().tiles;
    assert_eq!(t.parent_of(t.find_pane(&Panel::Source).unwrap()), Some(host));
}
