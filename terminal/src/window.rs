use std::collections::HashMap;
use std::sync::Arc;

use winit::dpi::PhysicalPosition;
use winit::event::Modifiers;
use winit::window::Window;

use crate::config::{Rgb, Theme};
use crate::frame::{self, CellMetrics, Frame};
use crate::i18n::Language;
use crate::layout::{self, Divider, Node, PaneId, Rect};
use crate::menu::{Kind, Menu};
use crate::palette::Palette;
use crate::pane::{self, Pane};
use crate::popup::{Entry, Popup};
use crate::program_status::{Record, State};
use crate::render::{Label, Layer, WindowRenderer};
use crate::search::Toggle;
use crate::tabbar::{self, TabBar};

pub struct Tab {
    pub root: Node,
    pub focused: PaneId,
    pub zoomed: bool,
    pub broadcast: bool,
    pub name: Option<String>,
    pub color: Option<String>,
    pub profile: Option<String>,
    pub profile_manual: bool,
    pub font_size: Option<f32>,
}

impl Tab {
    pub fn new(pane: PaneId) -> Self {
        Self::with_root(Node::Leaf(pane), pane)
    }

    pub fn with_root(root: Node, focused: PaneId) -> Self {
        Self {
            root,
            focused,
            zoomed: false,
            broadcast: false,
            name: None,
            color: None,
            profile: None,
            profile_manual: false,
            font_size: None,
        }
    }
}

pub struct MenuGeometry {
    pub pane: PaneId,
    pub rect: Rect,
    pub first_row_y: f32,
    pub rows: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerButton {
    Install,
    Download,
    Skip,
    Restart,
    Close,
}

pub struct Banner {
    pub text: String,
    pub buttons: Vec<(BannerButton, String)>,
}

pub struct BannerGeometry {
    pub rect: Rect,
    pub buttons: Vec<(Rect, BannerButton)>,
}

pub struct PaletteGeometry {
    pub rect: Rect,
    pub first_row_y: f32,
    pub row_height: f32,
    pub rows: usize,
}

pub struct BrisaWindow {
    pub renderer: WindowRenderer,
    pub panes: HashMap<PaneId, Pane>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub window: Arc<Window>,
    pub modifiers: Modifiers,
    pub font_size: f32,
    pub font_family: String,
    pub cell: CellMetrics,
    pub theme: Theme,
    pub focused: bool,
    pub blink_visible: bool,
    pub blink_since: std::time::Instant,
    pub ime_composing: bool,
    pub cursor: PhysicalPosition<f64>,
    pub dragging: Option<Divider>,
    pub captured: Option<PaneId>,
    pub scrolling: Option<PaneId>,
    pub menu_geometry: Option<MenuGeometry>,
    pub logical_padding: f32,
    pub always_show_tab_bar: bool,
    pub titlebar: f32,
    pub palette: Option<Palette>,
    pub palette_geometry: Option<PaletteGeometry>,
    pub language: Language,
    pub banner_geometry: Option<BannerGeometry>,
    pub popup: Option<Popup<PopupCommand>>,
    pub popup_geometry: Option<PopupGeometry>,
    pub dialog: Option<(Dialog, DialogPurpose)>,
    pub dialog_buttons: Vec<(Rect, usize)>,
    pub renaming: Option<Rename>,
    pub link: Option<LinkHover>,
    pub quick: bool,
    pub tabs_on_side: bool,
    pub sidebar_points: f32,
    pub resizing_sidebar: bool,
    pub tab_click: Option<(std::time::Instant, usize)>,
    pub link_press: Option<(f32, f32, LinkHover)>,
    pub tab_drag: Option<TabDrag>,
    pub badge_due: Option<std::time::Instant>,
    pub badges: Vec<String>,
    pub animation_phase: f32,
    pub next_animation_frame: Option<std::time::Instant>,
    pub applied_appearance: Option<Option<winit::window::Theme>>,
    pub tab_first: usize,
    pub access: Option<accesskit_winit::Adapter>,
    pub access_dirty: bool,
    pub announcement: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabDrag {
    pub index: usize,
    pub start: (f32, f32),
    pub moving: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PopupCommand {
    Action(crate::input::Action),
    Open(crate::links::Target),
    CopyText(String),
    RenameTab(usize),
    TabColor(usize, Option<String>),
    CloseTab(usize),
    CloseOtherTabs(usize),
    MoveTab(usize, isize),
    RunAgain(PaneId, String),
    SelectOutput(PaneId, u64),
    Settings,
    Minimize,
    Maximize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rename {
    pub index: usize,
    pub text: String,
    pub selected: bool,
}

impl Rename {
    pub fn type_text(&mut self, typed: &str) {
        if self.selected {
            self.text.clear();
            self.selected = false;
        }
        let room = 120usize.saturating_sub(self.text.chars().count());
        self.text.extend(typed.chars().filter(|character| !character.is_control()).take(room));
    }

    pub fn backspace(&mut self) {
        if self.selected {
            self.text.clear();
            self.selected = false;
        } else {
            self.text.pop();
        }
    }
}

#[derive(Clone, Debug)]
pub enum DialogPurpose {
    Paste(String, bool),
    OpenLink(String),
    Notice,
    Close(Closing),
    RunRequest(crate::requests::OpenRequest, Option<winit::window::WindowId>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    Pane(PaneId),
    Tab(usize),
    OtherTabs(usize),
    Window,
    Quit,
    Restart,
}

impl Closing {
    pub fn closes_last_tab(self, tabs: &[Tab]) -> bool {
        match self {
            Closing::Tab(index) => tabs.len() == 1 && index == 0,
            Closing::Pane(pane) => tabs.len() == 1 && tabs[0].root.panes() == [pane],
            Closing::OtherTabs(_) | Closing::Window | Closing::Quit | Closing::Restart => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkHover {
    pub pane: PaneId,
    pub cells: Vec<(i32, usize)>,
    pub target: crate::links::Target,
}

impl BrisaWindow {
    pub fn scale(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    pub fn padding(&self) -> f32 {
        (self.logical_padding * self.scale()).round()
    }

    pub fn gap(&self) -> f32 {
        self.scale().round().max(1.0)
    }

    fn shows_tabs(&self) -> bool {
        !self.quick && (self.tabs.len() > 1 || self.always_show_tab_bar || crate::menus::IN_WINDOW)
    }

    pub fn tab_bar_height(&self) -> f32 {
        if self.shows_tabs() && !self.tabs_on_side { (34.0 * self.scale()).round() } else { 0.0 }
    }

    pub fn sidebar_width(&self) -> f32 {
        if !self.shows_tabs() || !self.tabs_on_side {
            return 0.0;
        }
        let width = self.window.inner_size().width as f32;
        (self.sidebar_points * self.scale()).min(width * 0.6).round()
    }

    pub fn tab_bar(&self) -> Option<TabBar> {
        let size = self.window.inner_size();
        if self.tabs_on_side {
            let width = self.sidebar_width();
            return (width > 0.0).then(|| {
                let height = (size.height as f32 - self.titlebar).max(0.0);
                tabbar::sidebar(self.titlebar, width, height, self.tabs.len(), self.scale(), self.tab_first, crate::menus::IN_WINDOW)
            });
        }
        let height = self.tab_bar_height();
        (height > 0.0).then(|| {
            tabbar::layout(self.titlebar, size.width as f32, height, self.tabs.len(), self.scale(), self.tab_first, crate::menus::IN_WINDOW)
        })
    }

    pub fn reveal_tab(&mut self, index: usize) {
        let Some(bar) = self.tab_bar() else { return };
        if index < bar.first {
            self.tab_first = index;
        } else if index >= bar.first + bar.visible {
            self.tab_first = index + 1 - bar.visible;
        } else {
            self.tab_first = bar.first;
        }
    }

    pub fn content(&self) -> Rect {
        let size = self.window.inner_size();
        let top = self.titlebar + self.tab_bar_height();
        let left = self.sidebar_width();
        Rect::new(left, top, (size.width as f32 - left).max(0.0), (size.height as f32 - top).max(0.0))
    }

    pub fn refresh_titlebar(&mut self) {
        self.titlebar = crate::titlebar::height(&self.window);
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    pub fn focused_id(&self) -> Option<PaneId> {
        self.active_tab().map(|tab| tab.focused)
    }

    pub fn focused_pane(&self) -> Option<&Pane> {
        self.panes.get(&self.focused_id()?)
    }

    pub fn focused_pane_mut(&mut self) -> Option<&mut Pane> {
        let id = self.focused_id()?;
        self.panes.get_mut(&id)
    }

    pub fn placements(&self) -> Vec<(PaneId, Rect)> {
        let Some(tab) = self.active_tab() else { return Vec::new() };
        let area = self.content();
        if tab.zoomed {
            return vec![(tab.focused, area)];
        }
        tab.root.layout(area, self.gap())
    }

    pub fn dividers(&self) -> Vec<Divider> {
        match self.active_tab() {
            Some(tab) if !tab.zoomed => tab.root.dividers(self.content(), self.gap()),
            _ => Vec::new(),
        }
    }

    pub fn has_no_area(&self) -> bool {
        let size = self.window.inner_size();
        size.width == 0 || size.height == 0
    }

    pub fn relayout(&mut self) {
        if self.has_no_area() {
            return;
        }
        let padding = self.padding();
        let scale = self.scale();
        for (id, rect) in self.placements() {
            if let Some(pane) = self.panes.get_mut(&id) {
                pane.rect = rect;
                pane.session.resize(pane::grid_size(rect, pane.cell, padding), scale);
            }
        }
        self.window.request_redraw();
    }

    pub fn pane_at(&self, x: f32, y: f32) -> Option<PaneId> {
        self.placements().into_iter().find(|(_, rect)| rect.contains(x, y)).map(|(id, _)| id)
    }

    pub fn scrollbar_at(&self, x: f32, y: f32) -> Option<PaneId> {
        let scale = self.scale();
        self.placements().into_iter().map(|(id, _)| id).find(|id| {
            self.panes
                .get(id)
                .is_some_and(|pane| pane.scroll_view.has_history() && crate::scrollbar::track(pane.rect, scale).contains(x, y))
        })
    }

    pub fn divider_at(&self, x: f32, y: f32) -> Option<Divider> {
        let reach = 4.0 * self.scale();
        self.dividers().into_iter().find(|divider| {
            let rect = divider.rect;
            Rect::new(rect.x - reach, rect.y - reach, rect.width + reach * 2.0, rect.height + reach * 2.0).contains(x, y)
        })
    }

    pub fn wake_cursor(&mut self) {
        self.blink_visible = true;
        self.blink_since = std::time::Instant::now();
    }

    pub fn update_title(&self) {
        if self.active_tab().is_some() {
            self.window.set_title(&self.title());
        }
    }

    pub fn tab_label(&self, index: usize) -> String {
        let Some(tab) = self.tabs.get(index) else { return String::new() };
        let label = tab
            .name
            .clone()
            .or_else(|| self.panes.get(&tab.focused).map(Pane::label))
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| "Brisa".to_string());
        if tab.broadcast { format!("⦿ {label}") } else { label }
    }

    pub fn title(&self) -> String {
        self.tab_label(self.active)
    }

    // What a program in the tab wants the user to know: that it waits for them, or a
    // result they have not seen.
    pub fn tab_status(&self, index: usize) -> Option<&Record> {
        let panes = self.tabs.get(index)?.root.panes();
        let records = panes.iter().filter_map(|id| {
            let pane = self.panes.get(id)?;
            pane.status.summary().filter(|record| match record.state {
                State::Blocked => true,
                State::Done | State::Error => pane.status_unseen,
                State::Idle | State::Working => false,
            })
        });
        records.max_by_key(|record| record.state)
    }

    pub fn tab_activity(&self, index: usize) -> Activity {
        let Some(tab) = self.tabs.get(index) else { return Activity::Idle };
        let panes: Vec<&Pane> = tab.root.panes().iter().filter_map(|id| self.panes.get(id)).collect();
        match self.tab_status(index).map(|record| record.state) {
            Some(State::Blocked) => return Activity::Symbol("?", self.theme.ansi[3]),
            Some(State::Error) => return Activity::Symbol("!", self.theme.ansi[1]),
            Some(State::Done) => return Activity::Symbol("✓", self.theme.ansi[2]),
            _ => {}
        }
        if let Some(progress) = panes.iter().find_map(|pane| pane.shown_progress()) {
            return Activity::Progress(progress);
        }
        if panes.iter().any(|pane| pane.works()) {
            return Activity::Running;
        }
        if panes.iter().any(|pane| pane.failed_unseen) {
            return Activity::Mark(self.theme.ansi[1]);
        }
        if panes.iter().any(|pane| pane.bell) {
            return Activity::Mark(self.theme.ansi[3]);
        }
        match tab.color.as_deref().and_then(|name| tab_color(name, &self.theme)) {
            Some(color) => Activity::Mark(color),
            None => Activity::Idle,
        }
    }

    pub fn animating(&self) -> bool {
        self.tab_bar().is_some()
            && (0..self.tabs.len()).any(|index| {
                matches!(
                    self.tab_activity(index),
                    Activity::Running | Activity::Progress(crate::shell_stream::Progress { percent: None, .. })
                )
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Activity {
    Progress(crate::shell_stream::Progress),
    Running,
    Mark(Rgb),
    Symbol(&'static str, Rgb),
    Idle,
}

fn shade(theme: &Theme, amount: f32) -> Rgb {
    theme.background.mix(theme.foreground, amount)
}

fn rect(area: Rect, color: Rgb, alpha: f32) -> frame::Rect {
    rounded(area, color, alpha, 0.0)
}

fn rounded(area: Rect, color: Rgb, alpha: f32, radius: f32) -> frame::Rect {
    frame::Rect { x: area.x, y: area.y, width: area.width, height: area.height, color, alpha, radius }
}

pub fn chrome(window: &BrisaWindow) -> Layer {
    let theme = &window.theme;
    let cell = window.cell;
    let scale = window.scale();
    let mut layer = Layer::default();
    for divider in window.dividers() {
        layer.rects.push(rect(divider.rect, shade(theme, 0.18), 1.0));
    }
    if window.titlebar > 0.0 && window.tab_bar_height() == 0.0 && window.active_tab().is_some() {
        let title = window.title();
        let width = (frame::text_width(&title, cell)).min(window.window.inner_size().width as f32 * 0.6);
        let traffic_lights = (80.0 * scale).round();
        let x = ((window.window.inner_size().width as f32 - width) / 2.0).max(traffic_lights);
        layer.labels.push(Label {
            x,
            y: ((window.titlebar - cell.height) / 2.0).round(),
            width,
            text: title,
            color: theme.foreground.mix(theme.background, 0.55),
            bold: false,
        });
    }
    let Some(bar) = window.tab_bar() else { return layer };
    if window.tabs_on_side {
        layer.rects.push(rect(bar.rect, theme.foreground, 0.035));
        let edge = scale.round().max(1.0);
        layer.rects.push(rect(Rect::new(bar.rect.right() - edge, bar.rect.y, edge, bar.rect.height), theme.foreground, 0.12));
    }
    let hovered = tabbar::hit(&bar, window.cursor.x as f32, window.cursor.y as f32);
    for (index, slot) in bar.tabs.iter().enumerate() {
        let active = index == window.active;
        let is_hovered = matches!(hovered, Some(tabbar::TabHit::Tab(hit) | tabbar::TabHit::Close(hit)) if hit == index);
        let fill = if active {
            0.15
        } else if is_hovered {
            0.07
        } else {
            0.0
        };
        if fill > 0.0 {
            layer.rects.push(rounded(slot.rect, theme.foreground, fill, (6.0 * scale).round()));
        }
        let text_top = slot.rect.y + ((slot.rect.height - cell.height) / 2.0).round();
        let mut left = slot.rect.x + (10.0 * scale).round();
        let dot = (7.0 * scale).round();
        let dot_area = Rect::new(left, slot.rect.y + ((slot.rect.height - dot) / 2.0).round(), dot, dot);
        let phase = window.animation_phase;
        match window.tab_activity(index) {
            Activity::Mark(color) => {
                layer.rects.push(rounded(dot_area, color, 1.0, dot / 2.0));
                left += dot + (6.0 * scale).round();
            }
            Activity::Symbol(symbol, color) => {
                let width = cell.width.max(dot);
                layer.labels.push(Label { x: left, y: text_top, width, text: symbol.to_string(), color, bold: true });
                left += width + (6.0 * scale).round();
            }
            Activity::Running => {
                let pulse = 0.35 + 0.65 * (0.5 + 0.5 * (phase * std::f32::consts::TAU).sin());
                layer.rects.push(rounded(dot_area, theme.cursor, pulse, dot / 2.0));
                left += dot + (6.0 * scale).round();
            }
            Activity::Progress(progress) => {
                let color = if progress.error {
                    theme.ansi[1]
                } else if progress.paused {
                    theme.ansi[3]
                } else {
                    theme.cursor
                };
                let thickness = (2.0 * scale).round().max(1.0);
                let inset = (6.0 * scale).round();
                let track = Rect::new(
                    slot.rect.x + inset,
                    slot.rect.bottom() - thickness - (2.0 * scale).round(),
                    slot.rect.width - inset * 2.0,
                    thickness,
                );
                layer.rects.push(rounded(track, theme.foreground, 0.12, thickness / 2.0));
                let filled = match progress.percent {
                    Some(percent) => Rect::new(track.x, track.y, track.width * percent as f32 / 100.0, thickness),
                    None => {
                        let segment = track.width * 0.3;
                        let travel = (phase * 0.8).fract();
                        Rect::new(track.x + (track.width - segment) * travel, track.y, segment, thickness)
                    }
                };
                layer.rects.push(rounded(filled, color, 1.0, thickness / 2.0));
                layer.rects.push(rounded(dot_area, color, 1.0, dot / 2.0));
                left += dot + (6.0 * scale).round();
            }
            Activity::Idle => {}
        }
        let color = if active { theme.foreground.mix(theme.background, 0.05) } else { theme.foreground.mix(theme.background, 0.38) };
        let label_width = (slot.close.x - left - 4.0 * scale).max(0.0);
        if let Some(rename) = window.renaming.as_ref().filter(|rename| rename.index == index) {
            let field = Rect::new(
                left - (4.0 * scale).round(),
                slot.rect.y + (3.0 * scale).round(),
                label_width + (4.0 * scale).round(),
                slot.rect.height - (6.0 * scale).round(),
            );
            layer.rects.push(rounded(field, theme.background, 0.9, (4.0 * scale).round()));
            let typed = (frame::text_width(&rename.text, cell)).min(label_width);
            if rename.selected && typed > 0.0 {
                layer.rects.push(rounded(Rect::new(left, text_top, typed, cell.height), theme.selection, 1.0, (2.0 * scale).round()));
            }
            let (text, color) = if rename.text.is_empty() {
                let automatic = window.tabs.get(index).and_then(|tab| window.panes.get(&tab.focused)).map(Pane::label).unwrap_or_default();
                (automatic, theme.foreground.mix(theme.background, 0.55))
            } else {
                (rename.text.clone(), theme.foreground)
            };
            layer.labels.push(Label { x: left, y: text_top, width: label_width, text, color, bold: false });
            if !rename.selected {
                layer.rects.push(rect(Rect::new(left + typed, text_top, (2.0 * scale).round().max(1.0), cell.height), theme.cursor, 1.0));
            }
            continue;
        }
        layer.labels.push(Label { x: left, y: text_top, width: label_width, text: window.tab_label(index), color, bold: active });
        if let Some(badge) = window.badges.get(index).filter(|badge| !badge.is_empty()) {
            let width = (frame::text_width(badge, cell) + 8.0 * scale).max(22.0 * scale).round();
            let height = (cell.height + 2.0 * scale).round();
            let area = Rect::new(
                slot.close.x - width - (4.0 * scale).round(),
                slot.rect.y + ((slot.rect.height - height) / 2.0).round(),
                width,
                height,
            );
            layer.rects.push(rounded(area, theme.foreground, 0.2, (4.0 * scale).round()));
            layer.labels.push(Label {
                x: area.x + (4.0 * scale).round(),
                y: area.y + ((height - cell.height) / 2.0).round(),
                width: width + cell.width,
                text: badge.clone(),
                color: theme.foreground,
                bold: true,
            });
        }
        if active || is_hovered {
            layer.labels.push(Label {
                x: slot.close.x + (slot.close.width - cell.width) / 2.0,
                y: text_top,
                width: cell.width * 1.5,
                text: "×".to_string(),
                color: theme.foreground.mix(theme.background, 0.45),
                bold: false,
            });
        }
    }
    if matches!(hovered, Some(tabbar::TabHit::NewTab)) {
        layer.rects.push(rounded(bar.new_tab, theme.foreground, 0.07, (6.0 * scale).round()));
    }
    layer.labels.push(Label {
        x: bar.new_tab.x + (bar.new_tab.width - cell.width) / 2.0,
        y: bar.new_tab.y + ((bar.new_tab.height - cell.height) / 2.0).round(),
        width: cell.width * 1.5,
        text: "+".to_string(),
        color: theme.foreground.mix(theme.background, 0.45),
        bold: false,
    });
    if let Some(menu) = bar.menu {
        if matches!(hovered, Some(tabbar::TabHit::Menu)) || window.popup.as_ref().is_some_and(|popup| popup.for_button) {
            layer.rects.push(rounded(menu, theme.foreground, 0.07, (6.0 * scale).round()));
        }
        let line = (1.5 * scale).round().max(1.0);
        let length = (12.0 * scale).round();
        let spacing = (4.0 * scale).round();
        let left = menu.x + ((menu.width - length) / 2.0).round();
        let top = menu.y + ((menu.height - line * 3.0 - spacing * 2.0) / 2.0).round();
        for row in 0..3 {
            let bar_line = Rect::new(left, top + row as f32 * (line + spacing), length, line);
            layer.rects.push(rounded(bar_line, theme.foreground.mix(theme.background, 0.45), 1.0, line / 2.0));
        }
    }
    layer
}

pub const TAB_COLORS: [(&str, &str, &str, &str, &str); 5] = [
    ("rojo", "red", "Red", "#ff383c", "#ff4245"),
    ("ámbar", "amber", "Amber", "#ff8d28", "#ff9230"),
    ("verde", "green", "Green", "#34c759", "#30d158"),
    ("azul", "blue", "Blue", "#0088ff", "#0091ff"),
    ("morado", "purple", "Purple", "#cb30e0", "#db34f2"),
];

pub fn tab_color_name(id: &str, language: Language, capitalized: bool) -> String {
    let Some((_, english, title, _, _)) = TAB_COLORS.iter().find(|(known, ..)| *known == id) else { return id.to_string() };
    language.tr(if capitalized { title } else { english }).to_string()
}

pub fn tab_color(id: &str, theme: &Theme) -> Option<Rgb> {
    let (_, _, _, light, dark) = TAB_COLORS.iter().find(|(known, ..)| *known == id)?;
    Rgb::parse(if theme.is_dark() { dark } else { light })
}

pub fn link_underline(window: &BrisaWindow, link: &LinkHover, frame: &Frame, offset: i32, layer: &mut Layer) {
    let Some(cell) = window.panes.get(&link.pane).map(|pane| pane.cell) else { return };
    let thickness = window.scale().round().max(1.0);
    let lines = frame.rows.len() as i32;
    let (left, top) = frame.text_origin;
    for (line, column) in &link.cells {
        let row = line + offset;
        if row < 0 || row >= lines {
            continue;
        }
        layer.rects.push(rect(
            Rect::new(left + *column as f32 * cell.width, top + (row + 1) as f32 * cell.height - thickness * 2.0, cell.width, thickness),
            window.theme.ansi[4],
            1.0,
        ));
    }
}

pub fn broadcast_border(window: &BrisaWindow, layer: &mut Layer) {
    if !window.active_tab().is_some_and(|tab| tab.broadcast) {
        return;
    }
    let width = (2.0 * window.scale()).round().max(1.0);
    let color = window.theme.ansi[3];
    for (_, area) in window.placements() {
        layer.rects.push(rect(Rect::new(area.x, area.y, area.width, width), color, 1.0));
        layer.rects.push(rect(Rect::new(area.x, area.bottom() - width, area.width, width), color, 1.0));
        layer.rects.push(rect(Rect::new(area.x, area.y, width, area.height), color, 1.0));
        layer.rects.push(rect(Rect::new(area.right() - width, area.y, width, area.height), color, 1.0));
    }
}

pub fn dim_unfocused(window: &BrisaWindow, layer: &mut Layer) {
    let Some(tab) = window.active_tab() else { return };
    if tab.zoomed || tab.root.panes().len() < 2 {
        return;
    }
    for (id, area) in window.placements() {
        if id != tab.focused {
            layer.rects.push(rect(area, window.theme.background, 0.28));
        }
    }
}

pub fn menu_overlay(window: &BrisaWindow, pane: &Pane, menu: &Menu, frame: &Frame, layer: &mut Layer) -> Option<MenuGeometry> {
    let theme = &window.theme;
    let cell = window.cell;
    let (line, column) = frame.cursor?;
    let (rows, selected) = menu.visible();
    if rows.is_empty() && menu.query.is_empty() {
        return None;
    }
    let header = usize::from(!menu.query.is_empty());
    let longest = rows
        .iter()
        .map(|candidate| {
            let detail = if candidate.detail.is_empty() { 0.0 } else { frame::columns(&candidate.detail) + 2.0 };
            frame::columns(&candidate.text) + detail + 3.0
        })
        .chain(std::iter::once(frame::columns(&menu.query) + 4.0))
        .fold(12.0, f32::max)
        .clamp(14.0, 72.0);
    let inset = (4.0 * window.scale()).round();
    let width = (longest * cell.width + inset * 2.0).min(pane.rect.width - inset * 2.0);
    let height = (rows.len().max(1) + header) as f32 * cell.height + inset * 2.0;
    let (origin_x, origin_y) = frame.text_origin;
    let caret_x = origin_x + column as f32 * pane.cell.width;
    let below = origin_y + (line + 1) as f32 * pane.cell.height;
    let y = if below + height <= pane.rect.bottom() { below } else { (below - pane.cell.height - height).max(pane.rect.y) };
    let x = caret_x.min(pane.rect.right() - width - inset).max(pane.rect.x + inset);
    let area = Rect::new(x, y, width, height);
    let border = window.scale().round().max(1.0);
    layer.rects.push(rounded(
        Rect::new(x - border, y - border, width + border * 2.0, height + border * 2.0),
        shade(theme, 0.3),
        1.0,
        (6.0 * window.scale()).round() + border,
    ));
    layer.rects.push(rounded(area, shade(theme, 0.07), 1.0, (6.0 * window.scale()).round()));
    let text_x = x + inset;
    let mut row_y = y + inset;
    if header == 1 {
        layer.labels.push(Label {
            x: text_x,
            y: row_y,
            width: width - inset * 2.0,
            text: format!("› {}", menu.query),
            color: theme.cursor,
            bold: true,
        });
        row_y += cell.height;
    }
    let first_row_y = row_y;
    for (index, candidate) in rows.iter().enumerate() {
        if index == selected {
            layer.rects.push(rounded(Rect::new(x, row_y, width, cell.height), theme.selection, 1.0, (4.0 * window.scale()).round()));
        }
        let marker = match candidate.kind {
            Kind::Directory => "▸ ",
            Kind::Option => "- ",
            Kind::File | Kind::Other => "  ",
        };
        let text = format!("{marker}{}", candidate.text);
        let text_width = frame::text_width(&text, cell);
        layer.labels.push(Label {
            x: text_x,
            y: row_y,
            width: width - inset * 2.0,
            text,
            color: if candidate.kind == Kind::Directory { theme.ansi[4] } else { theme.foreground },
            bold: index == selected,
        });
        if !candidate.detail.is_empty() {
            let detail_x = text_x + text_width + cell.width * 2.0;
            let detail_width = x + width - inset - detail_x;
            if detail_width > cell.width * 4.0 {
                layer.labels.push(Label {
                    x: detail_x,
                    y: row_y,
                    width: detail_width,
                    text: candidate.detail.clone(),
                    color: theme.foreground.mix(theme.background, 0.45),
                    bold: false,
                });
            }
        }
        row_y += cell.height;
    }
    Some(MenuGeometry { pane: pane.id, rect: area, first_row_y, rows: rows.len() })
}

pub fn scrollbar(window: &BrisaWindow, pane: &Pane, layer: &mut Layer) {
    let view = pane.scroll_view;
    if !view.has_history() {
        return;
    }
    let theme = &window.theme;
    let scale = window.scale();
    let track = crate::scrollbar::track(pane.rect, scale);
    layer.rects.push(rect(track, theme.foreground, 0.05));
    let thumb = view.thumb(track, scale);
    let inset = (2.0 * scale).round();
    let thumb = Rect::new(thumb.x + inset, thumb.y, (thumb.width - inset * 2.0).max(1.0), thumb.height);
    layer.rects.push(rounded(thumb, theme.foreground, 0.35, thumb.width / 2.0));
    let height = (2.0 * scale).round().max(1.0);
    for failed in [false, true] {
        for (line, _) in pane.marks.lines.iter().filter(|(_, mark_failed)| *mark_failed == failed) {
            let y = view.line_y(track, *line).min(track.bottom() - height);
            let (color, alpha) = if failed { (theme.ansi[1], 1.0) } else { (theme.foreground, 0.4) };
            layer.rects.push(rect(Rect::new(track.x, y, track.width, height), color, alpha));
        }
    }
}

pub fn header_rect(window: &BrisaWindow, pane: &Pane) -> Option<Rect> {
    pane.header.as_ref()?;
    let height = (window.padding() + pane.cell.height).min(pane.rect.height);
    Some(Rect::new(pane.rect.x, pane.rect.y, pane.rect.width, height))
}

pub fn sticky_header(window: &BrisaWindow, pane: &Pane, layer: &mut Layer) {
    let (Some(header), Some(area)) = (pane.header.as_ref(), header_rect(window, pane)) else { return };
    let theme = &window.theme;
    let scale = window.scale();
    let padding = window.padding();
    let border = scale.round().max(1.0);
    layer.rects.push(rect(area, shade(theme, 0.07), 1.0));
    layer.rects.push(rect(Rect::new(area.x, area.bottom() - border, area.width, border), shade(theme, 0.22), 1.0));
    let row_top = area.bottom() - pane.cell.height;
    if header.failed {
        let gutter = (scale * 2.0).round().max(1.0);
        let x = area.x + (padding - (scale * 5.0).round()).max(1.0);
        layer.rects.push(rect(Rect::new(x, row_top, gutter, pane.cell.height - border), theme.ansi[1], 1.0));
    }
    layer.labels.push(Label {
        x: area.x + padding,
        y: row_top + ((pane.cell.height - window.cell.height) / 2.0).round(),
        width: (area.width - padding * 2.0).max(window.cell.width),
        text: header.text.clone(),
        color: theme.foreground.mix(theme.background, 0.2),
        bold: false,
    });
}

pub fn hints_overlay(window: &BrisaWindow, pane: &Pane, frame: &Frame, layer: &mut Layer) {
    let Some(hints) = pane.hints.as_ref() else { return };
    let theme = &window.theme;
    let scale = window.scale();
    let cell = pane.cell;
    let (left, top) = frame.text_origin;
    let offset = pane.scroll_view.offset as i32;
    let rows = frame.rows.len() as i32;
    let columns = pane.session.size.columns;
    let accent = theme.ansi[3];
    let inset = (2.0 * scale).round();
    layer.rects.push(rect(pane.rect, theme.background, 0.35));
    let on_screen = |line: i32| (0..rows).contains(&(line + offset)).then(|| top + (line + offset) as f32 * cell.height);
    for hint in hints.visible() {
        for line in hint.start.line..=hint.end.line {
            let Some(y) = on_screen(line) else { continue };
            let from = if line == hint.start.line { hint.start.column } else { 0 };
            let to = if line == hint.end.line { hint.end.column + 1 } else { columns };
            let area = Rect::new(left + from as f32 * cell.width, y, to.saturating_sub(from) as f32 * cell.width, cell.height);
            layer.rects.push(rect(area, accent, 0.25));
        }
        let Some(y) = on_screen(hint.start.line) else { continue };
        let rest = hint.label.get(hints.typed.len()..).unwrap_or_default();
        let x = left + hint.start.column as f32 * cell.width;
        let width = frame::text_width(rest, window.cell) + inset * 2.0;
        layer.rects.push(rounded(Rect::new(x, y, width, cell.height), accent, 1.0, (3.0 * scale).round()));
        layer.labels.push(Label {
            x: x + inset,
            y: y + ((cell.height - window.cell.height) / 2.0).round(),
            width: width + window.cell.width,
            text: rest.to_string(),
            color: theme.background,
            bold: true,
        });
    }
}

pub fn search_bar_rect(window: &BrisaWindow, pane: &Pane) -> Rect {
    let inset = (6.0 * window.scale()).round();
    let width = (360.0 * window.scale()).min(pane.rect.width - inset * 4.0).max(window.cell.width * 18.0);
    let height = window.cell.height + inset * 2.0;
    Rect::new(pane.rect.right() - width - inset * 2.0, pane.rect.y + inset, width, height)
}

pub fn search_toggles(window: &BrisaWindow, pane: &Pane) -> [(Rect, Toggle); 2] {
    let bar = search_bar_rect(window, pane);
    let inset = (6.0 * window.scale()).round();
    let width = window.cell.width * 2.0 + inset;
    let height = window.cell.height + inset;
    let y = bar.y + (bar.height - height) / 2.0;
    let regex = Rect::new(bar.x + bar.width - inset / 2.0 - width, y, width, height);
    let match_case = Rect::new(regex.x - width - inset / 2.0, y, width, height);
    [(match_case, Toggle::MatchCase), (regex, Toggle::Regex)]
}

pub fn search_bar(window: &BrisaWindow, pane: &Pane, focused: bool, layer: &mut Layer) {
    let Some(search) = pane.search.as_ref() else { return };
    let theme = &window.theme;
    let cell = window.cell;
    let scale = window.scale();
    let inset = (6.0 * scale).round();
    let Rect { x, y, width, height } = search_bar_rect(window, pane);
    let border = scale.round().max(1.0);
    let edge = if search.editing && focused { theme.cursor } else { shade(theme, 0.3) };
    layer.rects.push(rounded(
        Rect::new(x - border, y - border, width + border * 2.0, height + border * 2.0),
        edge,
        1.0,
        (8.0 * scale).round() + border,
    ));
    layer.rects.push(rounded(Rect::new(x, y, width, height), shade(theme, 0.08), 1.0, (8.0 * scale).round()));
    let toggles = search_toggles(window, pane);
    for (area, toggle) in toggles {
        let (text, on) = match toggle {
            Toggle::MatchCase => ("Aa", search.options.match_case),
            Toggle::Regex => (".*", search.options.regex),
        };
        if on {
            layer.rects.push(rounded(area, shade(theme, 0.28), 1.0, (5.0 * scale).round()));
        }
        let text_width = frame::text_width(text, cell);
        layer.labels.push(Label {
            x: area.x + (area.width - text_width) / 2.0,
            y: area.y + (area.height - cell.height) / 2.0,
            width: text_width + cell.width,
            text: text.to_string(),
            color: if on { theme.foreground } else { theme.foreground.mix(theme.background, 0.5) },
            bold: on,
        });
    }
    let toggles_left = toggles[0].0.x;
    let count = if search.invalid() {
        window.language.tr("Search|invalid").to_string()
    } else if search.query.is_empty() {
        String::new()
    } else {
        search.count_label()
    };
    let count_width = frame::text_width(&count, cell);
    let text_x = x + inset * 1.5;
    let text_width = (toggles_left - text_x - inset * 2.0 - count_width - cell.width).max(cell.width);
    let (text, color) = if search.query.is_empty() {
        (window.language.tr("Find").to_string(), theme.foreground.mix(theme.background, 0.55))
    } else {
        (search.query.clone(), theme.foreground)
    };
    layer.labels.push(Label { x: text_x, y: y + inset, width: text_width, text, color, bold: false });
    if search.editing && focused {
        let typed = if search.query.is_empty() { 0.0 } else { frame::text_width(&search.query, cell) };
        let caret = (text_x + typed).min(text_x + text_width);
        layer.rects.push(rect(Rect::new(caret, y + inset, (scale * 2.0).round().max(1.0), cell.height), theme.cursor, 1.0));
    }
    if !count.is_empty() {
        let missing = search.total == 0;
        layer.labels.push(Label {
            x: toggles_left - inset - count_width,
            y: y + inset,
            width: count_width + cell.width,
            text: count,
            color: if missing { theme.ansi[1] } else { theme.foreground.mix(theme.background, 0.45) },
            bold: false,
        });
    }
}

pub fn palette_overlay(window: &BrisaWindow, palette: &Palette, layer: &mut Layer) -> PaletteGeometry {
    let theme = &window.theme;
    let cell = window.cell;
    let scale = window.scale();
    let size = window.window.inner_size();
    let inset = (12.0 * scale).round();
    let row_height = (cell.height + 10.0 * scale).round();
    let width = (640.0 * scale).min(size.width as f32 - 48.0 * scale).max(cell.width * 20.0);
    let x = ((size.width as f32 - width) / 2.0).round();
    let y = window.titlebar + window.tab_bar_height() + (14.0 * scale).round();
    let (rows, selected) = palette.visible();
    let body_rows = rows.len().max(1);
    let height = row_height + (6.0 * scale).round() * 2.0 + body_rows as f32 * row_height;
    let border = scale.round().max(1.0);
    layer.rects.push(rounded(
        Rect::new(x - border, y - border, width + border * 2.0, height + border * 2.0),
        shade(theme, 0.28),
        1.0,
        (10.0 * scale).round() + border,
    ));
    layer.rects.push(rounded(Rect::new(x, y, width, height), shade(theme, 0.07), 1.0, (10.0 * scale).round()));
    let text_top = |row_y: f32| row_y + ((row_height - cell.height) / 2.0).round();
    let query_width = width - inset * 2.0;
    if palette.query.is_empty() {
        layer.labels.push(Label {
            x: x + inset,
            y: text_top(y),
            width: query_width,
            text: window.language.tr("Search actions, themes, folders, hosts or history").to_string(),
            color: theme.foreground.mix(theme.background, 0.55),
            bold: false,
        });
    } else {
        layer.labels.push(Label {
            x: x + inset,
            y: text_top(y),
            width: query_width,
            text: palette.query.clone(),
            color: theme.foreground,
            bold: false,
        });
    }
    let typed = frame::text_width(&palette.query, cell);
    layer.rects.push(rect(
        Rect::new((x + inset + typed).min(x + width - inset), text_top(y), (scale * 2.0).round().max(1.0), cell.height),
        theme.cursor,
        1.0,
    ));
    layer.rects.push(rect(Rect::new(x, y + row_height, width, border), shade(theme, 0.2), 1.0));
    let first_row_y = y + row_height + (6.0 * scale).round();
    if rows.is_empty() {
        layer.labels.push(Label {
            x: x + inset,
            y: text_top(first_row_y),
            width: query_width,
            text: window.language.tr("No matches").to_string(),
            color: theme.foreground.mix(theme.background, 0.55),
            bold: false,
        });
    }
    for (index, item) in rows.iter().enumerate() {
        let row_y = first_row_y + index as f32 * row_height;
        if index == selected {
            layer.rects.push(rounded(
                Rect::new(x + border * 4.0, row_y, width - border * 8.0, row_height),
                theme.selection,
                1.0,
                (6.0 * scale).round(),
            ));
        }
        let detail_chars = item.detail.chars().count().min(40);
        let detail_width = frame::text_width(&item.detail.chars().take(40).collect::<String>(), cell);
        let detail_x = x + width - inset - detail_width;
        layer.labels.push(Label {
            x: x + inset,
            y: text_top(row_y),
            width: (detail_x - x - inset - cell.width * 2.0).max(cell.width * 4.0),
            text: item.title.clone(),
            color: theme.foreground,
            bold: index == selected,
        });
        if detail_chars > 0 && detail_x > x + width * 0.45 {
            layer.labels.push(Label {
                x: detail_x,
                y: text_top(row_y),
                width: detail_width + cell.width,
                text: item.detail.clone(),
                color: theme.foreground.mix(theme.background, 0.45),
                bold: false,
            });
        }
    }
    PaletteGeometry { rect: Rect::new(x, y, width, height), first_row_y, row_height, rows: rows.len() }
}

pub fn banner(window: &BrisaWindow, banner: &Banner, layer: &mut Layer) -> BannerGeometry {
    let theme = &window.theme;
    let cell = window.cell;
    let scale = window.scale();
    let size = window.window.inner_size();
    let inset = (10.0 * scale).round();
    let gap = (8.0 * scale).round();
    let height = cell.height + inset * 2.0;
    let text_width = frame::text_width(&banner.text, cell);
    let button_widths: Vec<f32> = banner.buttons.iter().map(|(_, label)| frame::text_width(label, cell) + inset * 1.6).collect();
    let buttons_width: f32 = button_widths.iter().sum::<f32>() + gap * banner.buttons.len() as f32;
    let width = (text_width + buttons_width + inset * 2.0).min(size.width as f32 - inset * 2.0);
    let x = size.width as f32 - width - inset * 1.5;
    let y = size.height as f32 - height - inset * 1.5;
    let border = scale.round().max(1.0);
    layer.rects.push(rounded(
        Rect::new(x - border, y - border, width + border * 2.0, height + border * 2.0),
        shade(theme, 0.3),
        1.0,
        (10.0 * scale).round() + border,
    ));
    layer.rects.push(rounded(Rect::new(x, y, width, height), shade(theme, 0.08), 1.0, (10.0 * scale).round()));
    let text_x = x + inset;
    let text_room = (width - inset * 2.0 - buttons_width).max(cell.width * 4.0);
    layer.labels.push(Label { x: text_x, y: y + inset, width: text_room, text: banner.text.clone(), color: theme.foreground, bold: false });
    let mut hits = Vec::new();
    let mut button_x = text_x + text_room + gap;
    for ((button, label), button_width) in banner.buttons.iter().zip(button_widths) {
        let area = Rect::new(button_x, y + inset * 0.5, button_width, height - inset);
        let primary = matches!(button, BannerButton::Install | BannerButton::Restart | BannerButton::Download);
        let fill = if primary { 0.2 } else { 0.08 };
        layer.rects.push(rounded(area, theme.foreground, fill, (6.0 * scale).round()));
        layer.labels.push(Label {
            x: button_x + inset * 0.8,
            y: y + inset,
            width: button_width,
            text: label.clone(),
            color: if primary { theme.foreground } else { theme.foreground.mix(theme.background, 0.35) },
            bold: primary,
        });
        hits.push((area, *button));
        button_x += button_width + gap;
    }
    BannerGeometry { rect: Rect::new(x - border, y - border, width + border * 2.0, height + border * 2.0), buttons: hits }
}

pub struct PopupGeometry {
    pub rect: Rect,
    pub rows: Vec<(Rect, usize)>,
    pub swatches: Vec<(Rect, usize, usize)>,
    pub submenu: Option<Box<PopupGeometry>>,
}

enum PopupAnchor {
    Point(f32, f32),
    Beside { row: Rect, parent: Rect },
}

pub fn popup_overlay<C>(
    theme: &Theme,
    cell: CellMetrics,
    scale: f32,
    bounds: Rect,
    popup: &Popup<C>,
    pointer: (f32, f32),
    layer: &mut Layer,
) -> PopupGeometry {
    popup_level(theme, cell, scale, bounds, popup, PopupAnchor::Point(popup.x, popup.y), pointer, layer)
}

#[allow(clippy::too_many_arguments)]
fn popup_level<C>(
    theme: &Theme,
    cell: CellMetrics,
    scale: f32,
    bounds: Rect,
    popup: &Popup<C>,
    anchor: PopupAnchor,
    pointer: (f32, f32),
    layer: &mut Layer,
) -> PopupGeometry {
    const SUBMENU_ARROW: &str = "›";
    let inset = (6.0 * scale).round();
    let row_height = (cell.height + 8.0 * scale).round();
    let separator_height = (9.0 * scale).round();
    let swatch = (cell.height + 2.0 * scale).round();
    let swatch_gap = (6.0 * scale).round();
    let mut label_columns: f32 = 0.0;
    let mut detail_room: f32 = 0.0;
    let mut swatch_width = 0.0f32;
    let mut height = inset * 2.0;
    for entry in &popup.entries {
        match entry {
            Entry::Item { label, detail, .. } => {
                label_columns = label_columns.max(frame::columns(label));
                if !detail.is_empty() {
                    detail_room = detail_room.max(frame::text_width(detail, cell) + cell.width * 3.0);
                }
                height += row_height;
            }
            Entry::Submenu { label, .. } => {
                label_columns = label_columns.max(frame::columns(label));
                detail_room = detail_room.max(frame::text_width(SUBMENU_ARROW, cell) + cell.width * 3.0);
                height += row_height;
            }
            Entry::Swatches { colors, .. } => {
                swatch_width = swatch_width.max(colors.len() as f32 * (swatch + swatch_gap) - swatch_gap);
                height += row_height;
            }
            Entry::Separator => height += separator_height,
        }
    }
    let text_inset = (12.0 * scale).round();
    let width = (label_columns * cell.width + detail_room).max(swatch_width).max(cell.width * 14.0) + text_inset * 2.0;
    let width = width.min(bounds.width - inset * 2.0);
    let height = height.min(bounds.height - inset * 2.0);
    let (x, y) = match anchor {
        PopupAnchor::Point(left, top) => (
            left.min(bounds.right() - width - inset).max(bounds.x + inset),
            if top + height <= bounds.bottom() - inset { top } else { (top - height).max(bounds.y + inset) },
        ),
        PopupAnchor::Beside { row, parent } => {
            let overlap = (2.0 * scale).round();
            let right = parent.right() - overlap;
            let x = if right + width <= bounds.right() - inset { right } else { (parent.x + overlap - width).max(bounds.x + inset) };
            (x, (row.y - inset).min(bounds.bottom() - inset - height).max(bounds.y + inset))
        }
    };
    let border = scale.round().max(1.0);
    layer.rects.push(rounded(
        Rect::new(x - border, y - border, width + border * 2.0, height + border * 2.0),
        shade(theme, 0.3),
        1.0,
        (8.0 * scale).round() + border,
    ));
    layer.rects.push(rounded(Rect::new(x, y, width, height), shade(theme, 0.07), 1.0, (8.0 * scale).round()));
    let mut geometry = PopupGeometry { rect: Rect::new(x, y, width, height), rows: Vec::new(), swatches: Vec::new(), submenu: None };
    let open = popup.submenu.as_ref().map(|(index, _)| *index);
    let mut row_y = y + inset;
    for (index, entry) in popup.entries.iter().enumerate() {
        match entry {
            Entry::Separator => {
                layer.rects.push(rect(
                    Rect::new(x + inset, row_y + (separator_height / 2.0).floor(), width - inset * 2.0, border),
                    shade(theme, 0.2),
                    1.0,
                ));
                row_y += separator_height;
            }
            Entry::Item { .. } | Entry::Submenu { .. } => {
                let (label, detail) = match entry {
                    Entry::Item { label, detail, .. } => (label.as_str(), detail.as_str()),
                    Entry::Submenu { label, .. } => (label.as_str(), SUBMENU_ARROW),
                    _ => ("", ""),
                };
                let enabled = entry.selectable();
                let area = Rect::new(x + border * 3.0, row_y, width - border * 6.0, row_height);
                let hovered = enabled && (popup.hovered == Some(index) || open == Some(index) || area.contains(pointer.0, pointer.1));
                if hovered {
                    layer.rects.push(rounded(area, theme.selection, 1.0, (5.0 * scale).round()));
                }
                let color = if enabled { theme.foreground } else { theme.foreground.mix(theme.background, 0.55) };
                let text_y = row_y + ((row_height - cell.height) / 2.0).round();
                layer.labels.push(Label {
                    x: x + text_inset,
                    y: text_y,
                    width: width - text_inset * 2.0 - detail_room,
                    text: label.to_string(),
                    color,
                    bold: false,
                });
                if !detail.is_empty() {
                    let detail_width = frame::text_width(detail, cell);
                    layer.labels.push(Label {
                        x: x + width - text_inset - detail_width,
                        y: text_y,
                        width: detail_width + cell.width * 2.0,
                        text: detail.to_string(),
                        color: theme.foreground.mix(theme.background, 0.5),
                        bold: false,
                    });
                }
                geometry.rows.push((area, index));
                row_y += row_height;
            }
            Entry::Swatches { colors, selected } => {
                let top = row_y + ((row_height - swatch) / 2.0).round();
                for (position, (color, _)) in colors.iter().enumerate() {
                    let area = Rect::new(x + text_inset + position as f32 * (swatch + swatch_gap), top, swatch, swatch);
                    let focused = popup.hovered == Some(index) && popup.swatch == position;
                    if *selected == Some(position) || focused || area.contains(pointer.0, pointer.1) {
                        let ring = (2.0 * scale).round();
                        layer.rects.push(rounded(
                            Rect::new(area.x - ring, area.y - ring, area.width + ring * 2.0, area.height + ring * 2.0),
                            theme.foreground,
                            if *selected == Some(position) { 0.9 } else { 0.45 },
                            swatch / 2.0 + ring,
                        ));
                    }
                    layer.rects.push(rounded(area, *color, 1.0, swatch / 2.0));
                    geometry.swatches.push((area, index, position));
                }
                row_y += row_height;
            }
        }
    }
    let open_row = popup.submenu.as_ref().and_then(|(index, child)| Some((geometry.rows.iter().find(|(_, row)| row == index)?.0, child)));
    if let Some((row, child)) = open_row {
        let anchor = PopupAnchor::Beside { row, parent: geometry.rect };
        geometry.submenu = Some(Box::new(popup_level(theme, cell, scale, bounds, child, anchor, pointer, layer)));
    }
    geometry
}

#[derive(Clone, Debug)]
pub struct Dialog {
    pub title: String,
    pub message: Vec<String>,
    pub preview: Vec<String>,
    pub buttons: Vec<String>,
    pub default: usize,
    pub cancel: usize,
}

impl Dialog {
    pub fn highlight(&mut self, step: isize) {
        let buttons = self.buttons.len().max(1) as isize;
        self.default = (self.default as isize + step).rem_euclid(buttons) as usize;
    }
}

pub fn dialog_overlay(window: &BrisaWindow, dialog: &Dialog, layer: &mut Layer) -> Vec<(Rect, usize)> {
    let theme = &window.theme;
    let cell = window.cell;
    let scale = window.scale();
    let size = window.window.inner_size();
    let inset = (16.0 * scale).round();
    let gap = (8.0 * scale).round();
    let width = (520.0 * scale).min(size.width as f32 - inset * 2.0).max(cell.width * 24.0);
    let preview_lines = dialog.preview.len().min(9);
    let button_height = (cell.height + 12.0 * scale).round();
    let preview_height = if preview_lines > 0 { preview_lines as f32 * cell.height + gap * 2.0 } else { 0.0 };
    let message_height = dialog.message.len() as f32 * cell.height;
    let height = inset * 2.0 + cell.height + message_height + gap * 2.0 + preview_height + button_height;
    let x = ((size.width as f32 - width) / 2.0).round();
    let y = (window.titlebar + (size.height as f32 - window.titlebar - height) / 3.0).max(window.titlebar).round();
    layer.rects.push(rect(Rect::new(0.0, 0.0, size.width as f32, size.height as f32), theme.background, 0.45));
    let border = scale.round().max(1.0);
    layer.rects.push(rounded(
        Rect::new(x - border, y - border, width + border * 2.0, height + border * 2.0),
        shade(theme, 0.3),
        1.0,
        (12.0 * scale).round() + border,
    ));
    layer.rects.push(rounded(Rect::new(x, y, width, height), shade(theme, 0.08), 1.0, (12.0 * scale).round()));
    let text_width = width - inset * 2.0;
    let mut row = y + inset;
    layer.labels.push(Label { x: x + inset, y: row, width: text_width, text: dialog.title.clone(), color: theme.foreground, bold: true });
    row += cell.height + gap;
    for line in &dialog.message {
        layer.labels.push(Label {
            x: x + inset,
            y: row,
            width: text_width,
            text: line.clone(),
            color: theme.foreground.mix(theme.background, 0.3),
            bold: false,
        });
        row += cell.height;
    }
    row += gap;
    if preview_lines > 0 {
        layer.rects.push(rounded(
            Rect::new(x + inset, row, text_width, preview_height - gap),
            theme.background,
            0.9,
            (6.0 * scale).round(),
        ));
        let mut line_y = row + gap / 2.0;
        for (index, line) in dialog.preview.iter().take(preview_lines).enumerate() {
            let text = if index + 1 == preview_lines && dialog.preview.len() > preview_lines { "…".to_string() } else { line.clone() };
            layer.labels.push(Label {
                x: x + inset + gap,
                y: line_y,
                width: text_width - gap * 2.0,
                text,
                color: theme.ansi[3],
                bold: false,
            });
            line_y += cell.height;
        }
        row += preview_height;
    }
    let mut hits = Vec::new();
    let mut button_x = x + width - inset;
    for (index, label) in dialog.buttons.iter().enumerate().rev() {
        let button_width = frame::text_width(label, cell) + inset * 1.5;
        button_x -= button_width;
        let area = Rect::new(button_x, row, button_width, button_height);
        let primary = index == dialog.default;
        layer.rects.push(rounded(
            area,
            if primary { theme.cursor } else { theme.foreground },
            if primary { 0.85 } else { 0.1 },
            (6.0 * scale).round(),
        ));
        layer.labels.push(Label {
            x: button_x + inset * 0.75,
            y: row + ((button_height - cell.height) / 2.0).round(),
            width: button_width,
            text: label.clone(),
            color: if primary { theme.background } else { theme.foreground },
            bold: primary,
        });
        hits.push((area, index));
        button_x -= gap;
    }
    hits
}

pub fn popup_contains(geometry: &PopupGeometry, x: f32, y: f32) -> bool {
    geometry.rect.contains(x, y) || geometry.submenu.as_deref().is_some_and(|submenu| popup_contains(submenu, x, y))
}

pub fn popup_hit(geometry: &PopupGeometry, x: f32, y: f32) -> Option<(usize, usize, usize)> {
    if let Some(submenu) = geometry.submenu.as_deref() {
        if let Some((depth, index, position)) = popup_hit(submenu, x, y) {
            return Some((depth + 1, index, position));
        }
        if popup_contains(submenu, x, y) {
            return None;
        }
    }
    if let Some((_, index, position)) = geometry.swatches.iter().find(|(area, _, _)| area.contains(x, y)) {
        return Some((0, *index, *position));
    }
    geometry.rows.iter().find(|(area, _)| area.contains(x, y)).map(|(_, index)| (0, *index, 0))
}

pub fn neighbor(window: &BrisaWindow, direction: layout::Direction) -> Option<PaneId> {
    let focused = window.focused_id()?;
    layout::neighbor(&window.placements(), focused, direction)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Axis;

    fn split(first: PaneId, second: PaneId) -> Tab {
        let root =
            Node::Split { axis: Axis::Horizontal, ratio: 0.5, first: Box::new(Node::Leaf(first)), second: Box::new(Node::Leaf(second)) };
        Tab::with_root(root, first)
    }

    #[test]
    fn the_highlighted_dialog_button_moves_and_wraps_around() {
        let mut dialog = Dialog {
            title: String::new(),
            message: Vec::new(),
            preview: Vec::new(),
            buttons: vec!["Cancel".into(), "Paste".into()],
            default: 0,
            cancel: 0,
        };
        dialog.highlight(1);
        assert_eq!((dialog.default, dialog.cancel), (1, 0));
        dialog.highlight(1);
        assert_eq!(dialog.default, 0);
        dialog.highlight(-1);
        assert_eq!(dialog.default, 1);
        dialog.buttons.truncate(1);
        dialog.highlight(1);
        assert_eq!(dialog.default, 0);
    }

    #[test]
    fn closing_the_only_tab_or_its_only_pane_closes_the_window() {
        let single = [Tab::with_root(Node::Leaf(1), 1)];
        assert!(Closing::Tab(0).closes_last_tab(&single));
        assert!(Closing::Pane(1).closes_last_tab(&single));
        assert!(!Closing::Pane(2).closes_last_tab(&single));
        assert!(!Closing::OtherTabs(0).closes_last_tab(&single));
        let two_panes = [split(1, 2)];
        assert!(Closing::Tab(0).closes_last_tab(&two_panes));
        assert!(!Closing::Pane(1).closes_last_tab(&two_panes));
        let two_tabs = [Tab::with_root(Node::Leaf(1), 1), Tab::with_root(Node::Leaf(2), 2)];
        assert!(!Closing::Tab(0).closes_last_tab(&two_tabs));
        assert!(!Closing::Pane(1).closes_last_tab(&two_tabs));
    }
}
