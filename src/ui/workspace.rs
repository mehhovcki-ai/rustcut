use crate::ui::preview::{self, Screen};
use crate::ui::settings::config_dir;
use crate::ui::widgets::{icon_button, icons, tab};
use crate::ui::{
    Editor, history, inspector, keyframes, library, loudness, mixer, prompter, record, source, spectrum, theme, timeline, transport,
};
use eframe::egui::{self, Color32, Frame, Margin, Role, Sense, Stroke, Ui, WidgetInfo, WidgetText, vec2};
use egui_tiles::{
    Behavior, Container, ContainerKind, Linear, LinearDir, SimplificationOptions, TabState, Tabs, Tile, TileId, Tiles, Tree, UiResponse,
};
use serde::{Deserialize, Serialize};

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
}

impl Panel {
    pub const ALL: [(Panel, &'static str); 12] = [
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
    Captions,
}

impl Page {
    pub const ALL: [(Page, &'static str, &'static str); 6] = [
        (Page::Cut, "Cut", "Library, player, details and timeline"),
        (Page::Assemble, "Assemble", "Source next to the player, to pick the good parts of long footage"),
        (Page::Animate, "Animate", "Keyframes and curves of the selected clip under the timeline"),
        (Page::Sound, "Sound", "Mixer with faders and meters beside the player"),
        (Page::Colour, "Colour", "Looks, large player and grading controls beside a short timeline"),
        (Page::Captions, "Captions", "The caption list, the player and text styles over a short timeline"),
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
            Page::Cut | Page::Assemble | Page::Colour | Page::Captions => {}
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
            let (left, centre, right, height) = match self {
                Page::Colour => (0.18, 0.49, 0.33, 0.74),
                Page::Captions => (0.34, 0.41, 0.25, 0.70),
                _ => (0.24, 0.53, 0.23, 0.60),
            };
            let top = row(&mut t, h, &[(library, left), (player, centre), (details, right)]);
            row(&mut t, v, &[(top, height), (timeline, 1.0 - height)])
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
    // the place keeps its id and with it its size
    if let Some(place) = t.find_pane(&at) {
        let old = t.insert_pane(at);
        t.set_visible(place, true);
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

/// a page of the top bar
#[derive(Clone, Serialize, Deserialize)]
struct Tab {
    name: String,
    /// what it goes back to, None for a page of the user
    base: Option<Page>,
    /// None until it is opened for the first time
    tree: Option<Tree<Panel>>,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    tabs: Vec<Tab>,
    at: usize,
    /// headers on every panel, to drag them around
    #[serde(skip)]
    pub arranging: bool,
    #[serde(skip)]
    previous: Option<Page>,
    #[serde(skip)]
    restore: Option<(usize, bool, &'static str)>,
}

impl Default for Workspace {
    fn default() -> Self {
        // The extra layouts are available from + or View without crowding small laptop screens.
        let tabs = [Page::Cut, Page::Assemble, Page::Animate, Page::Sound].map(Page::tab).into();
        Workspace { tabs, at: 0, arranging: false, previous: None, restore: None }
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
        let mut w: Workspace = s.and_then(|s| serde_json::from_slice(&s).ok()).unwrap_or_default();
        w.tidy();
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

    fn activate(&mut self, page: Page) {
        self.at = self.tabs.iter().position(|tab| tab.base == Some(page)).unwrap_or_else(|| {
            self.tabs.push(page.tab());
            self.tabs.len() - 1
        });
    }

    fn enter_page(&mut self, ctx: &egui::Context) {
        let page = self.tabs[self.at].base;
        if page == self.previous {
            return;
        }
        self.previous = page;
        let library = egui::Id::unique("library tab");
        let text = egui::Id::unique("text library");
        let details = egui::Id::unique("inspector tab");
        ctx.data_mut(|d| {
            let previous = self.restore.take().unwrap_or_else(|| {
                (d.get_temp(library).unwrap_or_default(), d.get_temp(text).unwrap_or_default(), d.get_temp(details).unwrap_or(""))
            });
            let target = match page {
                Some(Page::Captions) => Some((library::tab_index("Text"), true, "Text")),
                Some(Page::Colour) => Some((library::tab_index("Looks"), false, inspector::effects::TAB)),
                _ => None,
            };
            self.restore = target.map(|_| previous);
            let (l, c, t) = target.unwrap_or(previous);
            d.insert_temp(library, l);
            d.insert_temp(text, c);
            d.insert_temp(details, t);
        });
    }

    pub fn show(&mut self, ed: &mut Editor, screen: &mut Screen, ui: &mut Ui) {
        if std::mem::take(&mut ed.show_keys) {
            self.show_keys();
        }
        self.enter_page(ui.ctx());
        let mut panes = Panes { ed, screen, arranging: self.arranging };
        self.tree().ui(&mut panes, ui);
        if ui.data_mut(|d| d.remove_temp::<bool>(move_mixer())).is_some() {
            self.move_mixer();
            self.save();
        }
    }

    /// A command wants to show a panel: the microphone and the steps beside the details, a file beside the player, what follows the time at the timeline.
    pub fn open(&mut self, panel: Panel) {
        let tree = self.tree();
        if tree.tiles.find_pane(&panel).is_none() {
            let at = match panel {
                Panel::Record | Panel::History => Panel::Details,
                // next to the player, so both pictures can be compared
                Panel::Source | Panel::Prompter => Panel::Library,
                _ => Panel::Timeline,
            };
            let host = tree.tiles.find_pane(&at).and_then(|id| tree.tiles.parent_of(id));
            let new = host
                .filter(|h| matches!(tree.tiles.get_container(*h), Some(Container::Tabs(_))))
                .map(|h| (h, tree.tiles.insert_pane(panel)));
            match new {
                Some((host, new)) => {
                    if let Some(Tile::Container(c)) = tree.tiles.get_mut(host) {
                        c.add_child(new);
                    }
                }
                None => add(tree, panel, at, None),
            }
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
            let (name, on) = (if t.name.trim().is_empty() { "Page" } else { &t.name }, self.at == i);
            let wide = ui.painter().layout_no_wrap(name.into(), theme::BODY, theme::TEXT).size().x + 24.0;
            let (rect, r) = ui.allocate_exact_size(vec2(wide, ui.max_rect().height()), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name));
            tab(ui.painter(), rect, &r, name, None, on);
            let hint = Page::ALL.iter().find(|p| Some(p.0) == t.base).map_or("Your own page", |p| p.2);
            let r = r.on_hover_text(format!("{hint}\nRight click to change this page"));
            if r.clicked() {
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
            if ui.button("New page like this one").clicked() {
                change = Some((self.at, Change::Copy));
            }
            for (page, name, hint) in Page::ALL {
                if !self.tabs.iter().any(|t| t.base == Some(page)) && ui.button(name).on_hover_text(hint).clicked() {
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
        let name = egui::TextEdit::singleline(&mut self.tabs[i].name).char_limit(24).desired_width(130.0);
        let name = ui.horizontal(|ui| [ui.weak("Name"), ui.add(name)]).inner[1].clone();
        // ready to type, or the letters would be shortcuts
        if ui.memory(|m| m.focused().is_none()) && !name.lost_focus() {
            name.request_focus();
        }
        if name.changed() {
            self.save();
        }
        if name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            ui.close();
        }
        let count = self.tabs.len();
        let mut out = None;
        for (text, can, what) in [
            ("Move left", i > 0, Change::Move(i.saturating_sub(1))),
            ("Move right", i + 1 < count, Change::Move(i + 1)),
            ("New page like this one", true, Change::Copy),
            ("Reset the layout", self.tabs[i].base.is_some(), Change::Reset),
            ("Remove", count > 1, Change::Remove),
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
        ui.menu_button("Workspaces", |ui| {
            for (page, name, hint) in Page::ALL {
                if ui.selectable_label(self.tabs[self.at].base == Some(page), name).on_hover_text(hint).clicked() {
                    self.activate(page);
                    self.save();
                    ui.close();
                }
            }
        });
        for (panel, name) in Panel::ALL {
            let tree = self.tree();
            let id = tree.tiles.find_pane(&panel);
            let mut on = id.is_some_and(|id| tree.tiles.is_visible(id));
            if ui.checkbox(&mut on, name).changed() {
                match id {
                    Some(id) => tree.tiles.set_visible(id, on),
                    // from there it can be dragged
                    None => match panel {
                        Panel::Keyframes => add(tree, panel, Panel::Timeline, Some(0.55)),
                        _ => add(tree, panel, Panel::Details, None),
                    },
                }
                self.save();
            }
        }
        ui.separator();
        if ui.checkbox(&mut self.arranging, "Arrange panels").on_hover_text("Shows a header on every panel to drag it by").changed() {
            self.save();
            ui.close();
        }
        if ui.add_enabled(self.tabs[self.at].base.is_some(), egui::Button::new("Reset this page")).clicked() {
            self.change(self.at, Change::Reset);
            self.save();
            ui.close();
        }
        if ui.button("Reset all pages").on_hover_text("Brings back the four pages rustcut comes with, your own ones go").clicked() {
            *self = Workspace { previous: self.previous, restore: self.restore.take(), ..Workspace::default() };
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
            Panel::History => inside(ui, &mut |ui| history::show(ed, ui)),
            Panel::Prompter => inside(ui, &mut |ui| prompter::show(ed, ui)),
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

#[test]
fn pages() {
    let has = |w: &mut Workspace, p: Panel| w.tree().tiles.find_pane(&p).is_some();
    let mut w = Workspace::default();
    let cut = [Panel::Library, Panel::Player, Panel::Details, Panel::Timeline];
    // what was changed on the first page is there on those that only add a panel
    assert!(cut.iter().all(|p| has(&mut w, *p)));
    let library = w.tree().tiles.find_pane(&Panel::Library).unwrap();
    w.tree().tiles.set_visible(library, false);
    for (i, new) in [(2, Panel::Keyframes), (3, Panel::Mixer)] {
        w.at = i;
        assert!(has(&mut w, new) && cut.iter().all(|p| has(&mut w, *p)), "{new:?}");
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
    assert_eq!((w.at, w.tabs.len()), (4, 5));
    assert!(w.tabs[3].tree.as_ref().unwrap().id() != w.tabs[4].tree.as_ref().unwrap().id());
    w.change(4, Change::Move(3));
    assert_eq!((w.at, w.tabs[3].base), (3, None));
    let mut w: Workspace = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
    assert!((w.at, w.tabs.len()) == (3, 5) && has(&mut w, Panel::Mixer));
    // the last page stays
    (0..9).for_each(|_| w.change(0, Change::Remove));
    assert!(w.tabs.len() == 1 && !w.tree().is_empty());
}

#[test]
fn colour_and_captions_remember_layouts_and_restore_cut_tabs() {
    let mut w = Workspace::default();
    let ctx = egui::Context::default();
    let tab = egui::Id::unique("library tab");
    let inspector = egui::Id::unique("inspector tab");
    ctx.data_mut(|d| d.insert_temp(tab, library::tab_index("Elements")));
    w.enter_page(&ctx);
    for (page, lib, details) in [(Page::Captions, "Text", "Text"), (Page::Colour, "Looks", "Effects"), (Page::Cut, "Elements", "")] {
        w.activate(page);
        w.enter_page(&ctx);
        assert_eq!(ctx.data(|d| d.get_temp::<usize>(tab)), Some(library::tab_index(lib)));
        assert_eq!(ctx.data(|d| d.get_temp::<&'static str>(inspector)), Some(details));
        let tree = w.tree();
        assert!(tree.tiles.find_pane(&Panel::Player).is_some());
        if page == Page::Colour {
            let id = tree.tiles.find_pane(&Panel::Timeline).unwrap();
            tree.tiles.set_visible(id, false);
        }
    }
    let mut w: Workspace = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
    w.activate(Page::Colour);
    assert_eq!(w.tabs.len(), 6);
    let id = w.tree().tiles.find_pane(&Panel::Timeline).unwrap();
    assert!(!w.tree().tiles.is_visible(id));
}
