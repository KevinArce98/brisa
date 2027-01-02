use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::blocks::{self, ShellState};
use crate::emulator::{GridSize, Scroll, Side};
use crate::frame::CellMetrics;
use crate::i18n::Language;
use crate::input::MouseButton;
use crate::keymap;
use crate::layout::{PaneId, Rect};
use crate::menu::Menu;
use crate::program_status::State;
use crate::search::Search;
use crate::shell::{EditorRequest, LineEditor, ShellKind};
use crate::shell_stream::Progress;
use crate::terminal::Session;

#[derive(Default)]
pub struct Mouse {
    pub selecting: bool,
    pub next_scroll: Option<Instant>,
    pub last_click: Option<(Instant, usize, usize)>,
    pub clicks: u8,
    pub scroll_remainder: f64,
    pub reported_button: Option<MouseButton>,
    pub press: Option<(usize, usize)>,
    pub dragged: bool,
    pub focused_on_press: bool,
}

pub struct Pane {
    pub id: PaneId,
    pub session: Session,
    pub shell: ShellState,
    pub mouse: Mouse,
    pub pending_command: Option<(String, Instant)>,
    pub title: String,
    pub directory: Option<PathBuf>,
    pub cursor_blinks: bool,
    pub bell: bool,
    pub failed_unseen: bool,
    pub flash_until: Option<Instant>,
    pub progress: Option<(Progress, Instant)>,
    pub status: crate::program_status::Records,
    pub status_unseen: bool,
    pub menu: Option<Menu>,
    pub menu_token: Option<String>,
    pub region_active: bool,
    pub rect: Rect,
    pub search: Option<Search>,
    pub font_size: f32,
    pub font_override: Option<f32>,
    pub cell: CellMetrics,
    pub frame_cache: crate::frame::FrameCache,
    pub last_frame: Option<(Rect, crate::frame::Frame)>,
    pub synchronized: SynchronizedUpdate,
    pub scroll_view: crate::scrollbar::View,
    pub marks: crate::scrollbar::Marks,
    pub header: Option<blocks::Header>,
    pub hints: Option<crate::hints::Hints>,
    pub unsaved_text: bool,
}

const SYNCHRONIZED_UPDATE_LIMIT: Duration = Duration::from_millis(150);
const SELECTION_SCROLL_INTERVAL: Duration = Duration::from_millis(40);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SynchronizedUpdate {
    #[default]
    Finished,
    HoldingUntil(Instant),
    TookTooLong,
}

impl SynchronizedUpdate {
    pub fn holds_frame(&mut self, synchronized: bool, now: Instant) -> bool {
        if !synchronized {
            *self = Self::Finished;
        } else if *self == Self::Finished {
            *self = Self::HoldingUntil(now + SYNCHRONIZED_UPDATE_LIMIT);
        } else {
            self.gives_up(now);
        }
        self.deadline().is_some()
    }

    pub fn deadline(&self) -> Option<Instant> {
        match self {
            Self::HoldingUntil(deadline) => Some(*deadline),
            Self::Finished | Self::TookTooLong => None,
        }
    }

    pub fn gives_up(&mut self, now: Instant) -> bool {
        let late = self.deadline().is_some_and(|deadline| deadline <= now);
        if late {
            *self = Self::TookTooLong;
        }
        late
    }
}

pub fn elapsed(deadline: &mut Option<Instant>, now: Instant) -> bool {
    let elapsed = deadline.is_some_and(|deadline| deadline <= now);
    if elapsed {
        *deadline = None;
    }
    elapsed
}

pub fn takes_turn(next: &mut Option<Instant>, now: Instant, interval: Duration) -> bool {
    if next.is_some_and(|next| next > now) {
        return false;
    }
    *next = Some(now + interval);
    true
}

// Lines to scroll while a selection is dragged past the top (positive) or the bottom
// (negative) of the text: one per cell of distance, so moving further goes faster.
pub fn lines_past_edge(rect: Rect, cell: CellMetrics, padding: f32, y: f32) -> i32 {
    let (top, bottom) = (rect.y + padding, rect.bottom() - padding.max(1.0));
    let distance = if y < top {
        top - y
    } else if y >= bottom {
        bottom - y - 1.0
    } else {
        return 0;
    };
    let lines = (distance.abs() / cell.height).ceil().clamp(1.0, 10.0) as i32;
    if distance > 0.0 { lines } else { -lines }
}

pub fn grid_size(rect: Rect, cell: CellMetrics, padding: f32) -> GridSize {
    let width = (rect.width - padding * 2.0).max(0.0);
    let height = (rect.height - padding * 2.0).max(0.0);
    GridSize {
        columns: ((width / cell.width).floor() as usize).max(2),
        lines: ((height / cell.height).floor() as usize).max(1),
        cell_width: cell.width,
        cell_height: cell.height,
    }
}

impl Pane {
    pub fn new(
        id: PaneId,
        session: Session,
        directory: Option<PathBuf>,
        pending: Option<(String, Instant)>,
        cell: CellMetrics,
        font_size: f32,
        font_override: Option<f32>,
    ) -> Self {
        Self {
            id,
            session,
            shell: ShellState::default(),
            mouse: Mouse::default(),
            pending_command: pending,
            title: String::new(),
            directory,
            cursor_blinks: false,
            bell: false,
            failed_unseen: false,
            flash_until: None,
            progress: None,
            status: crate::program_status::Records::default(),
            status_unseen: false,
            menu: None,
            menu_token: None,
            region_active: false,
            rect: Rect::default(),
            search: None,
            font_size,
            font_override,
            cell,
            frame_cache: crate::frame::FrameCache::default(),
            last_frame: None,
            synchronized: SynchronizedUpdate::default(),
            scroll_view: crate::scrollbar::View::default(),
            marks: crate::scrollbar::Marks::default(),
            header: None,
            hints: None,
            unsaved_text: false,
        }
    }

    pub fn cell_at(&self, x: f64, y: f64, padding: f32) -> (usize, usize, Side) {
        let cell = self.cell;
        let left = (x - (self.rect.x + padding) as f64).max(0.0) / cell.width as f64;
        let top = (y - (self.rect.y + padding) as f64).max(0.0) / cell.height as f64;
        let size = self.session.size;
        let column = (left.floor() as usize).min(size.columns.saturating_sub(1));
        let line = (top.floor() as usize).min(size.lines.saturating_sub(1));
        let side = if left.fract() > 0.5 { Side::Right } else { Side::Left };
        (line, column, side)
    }

    // Returns when to go on, while the pointer stays past the edge.
    pub fn scroll_selection(&mut self, x: f64, y: f64, padding: f32, now: Instant) -> Option<Instant> {
        let lines = lines_past_edge(self.rect, self.cell, padding, y as f32);
        let dragging = self.mouse.selecting && (self.mouse.dragged || !(self.rect.y..self.rect.bottom()).contains(&(y as f32)));
        if !dragging || lines == 0 {
            self.mouse.next_scroll = None;
            return None;
        }
        if let Some(next) = self.mouse.next_scroll.filter(|next| *next > now) {
            return Some(next);
        }
        let (line, column, side) = self.cell_at(x, y, padding);
        let mut term = self.session.term.lock();
        term.scroll(Scroll::Delta(lines));
        let point = term.point_at(line, column);
        term.extend_selection(point, side);
        drop(term);
        // The place of the press is a screen row, which no longer shows the same line.
        self.mouse.press = None;
        self.mouse.next_scroll = Some(now + SELECTION_SCROLL_INTERVAL);
        self.mouse.next_scroll
    }

    pub fn send_pending_command(&mut self) {
        if let Some((command, _)) = self.pending_command.take() {
            self.session.write(format!("{command}\r").into_bytes());
        }
    }

    pub fn answer_menu(&mut self, answer: &str, keep_token: bool) {
        self.menu = None;
        if !keep_token {
            self.menu_token = None;
        }
        let prefix = self.line_editor().and_then(|editor| editor.sequence(EditorRequest::MenuAnswer)).unwrap_or("\x1b[7775~");
        self.session.write(format!("{prefix}{answer};").into_bytes());
    }

    pub fn line_editor(&self) -> Option<LineEditor> {
        if self.session.zsh {
            return Some(LineEditor::Zsh);
        }
        match (self.shell.editor, self.session.kind) {
            (Some(LineEditor::PowerShell), ShellKind::PowerShell) => Some(LineEditor::PowerShell),
            (Some(LineEditor::Bash), ShellKind::Bash) => Some(LineEditor::Bash),
            _ => None,
        }
    }

    pub fn request_menu(&mut self, request: EditorRequest, token: String) -> bool {
        let Some(prefix) = self.line_editor().and_then(|editor| editor.sequence(request)) else { return false };
        if token.is_empty() || !self.shell_input_ready() {
            return false;
        }
        self.session.write(format!("{prefix}{token};").into_bytes());
        self.menu_token = Some(token);
        true
    }

    pub fn draws_suggestions(&self) -> bool {
        self.shell.draw_suggestions
            && matches!(self.line_editor(), Some(LineEditor::PowerShell | LineEditor::Bash))
            && self.menu.is_none()
            && self.shell_input_ready()
    }

    pub fn suggestion(&self, history: &[String]) -> Option<(usize, usize, String)> {
        if !self.draws_suggestions() {
            return None;
        }
        let term = self.session.term.lock();
        let typed = blocks::input_ending_at_cursor(&term)?;
        let session = self.shell.commands().filter(|_| self.line_editor() == Some(LineEditor::Bash));
        let rest = blocks::suggestion_for(&typed, session.chain(history.iter().map(String::as_str)))?;
        let point = term.cursor_point();
        Some((point.line.max(0) as usize, point.column, rest))
    }

    pub fn copy_editor_selection(&self) -> bool {
        let Some(sequence) = self.line_editor().and_then(|editor| editor.sequence(EditorRequest::CopySelection)) else { return false };
        if !self.region_active || !self.shell.at_prompt {
            return false;
        }
        self.session.write(sequence.as_bytes().to_vec());
        true
    }

    pub fn shell_input_ready(&self) -> bool {
        if self.line_editor().is_none() || !self.shell.at_prompt {
            return false;
        }
        let term = self.session.term.lock();
        let mode = term.mode();
        term.display_offset() == 0 && !mode.mouse_reporting() && !mode.alt_screen
    }

    pub fn shell_edit(&self, mode: char, anchor: (usize, usize), target: (usize, usize)) -> bool {
        if !self.shell_input_ready() {
            return false;
        }
        let Some(prefix) = self.line_editor().and_then(|editor| editor.sequence(EditorRequest::MouseEdit)) else { return false };
        let Some(sequence) = blocks::edit_sequence(&self.session.term.lock(), prefix, mode, anchor, target) else { return false };
        self.session.write(sequence.into_bytes());
        true
    }

    pub fn keys_of_its_program(&self) -> &'static [&'static str] {
        let edits_with_windows_keys = cfg!(windows) && matches!(self.session.kind, ShellKind::PowerShell | ShellKind::Cmd);
        if self.search.is_none() && self.session.term.lock().mode().alt_screen {
            keymap::FULL_SCREEN_PROGRAM_KEYS
        } else if edits_with_windows_keys {
            keymap::WORD_EDITING_KEYS
        } else {
            &[]
        }
    }

    pub fn run_command(&self, command: &str) -> bool {
        let integrated = matches!(self.session.kind, ShellKind::Zsh | ShellKind::Bash | ShellKind::Fish | ShellKind::PowerShell);
        if command.chars().any(char::is_control) || (integrated && !self.shell.at_prompt) {
            return false;
        }
        let clear = self.session.kind.clear_line();
        self.session.term.lock().scroll(Scroll::Bottom);
        self.session.write(format!("{clear}{command}\r").into_bytes());
        true
    }

    pub fn insert_text(&self, text: &str) -> bool {
        if text.chars().any(char::is_control) {
            return false;
        }
        self.session.term.lock().scroll(Scroll::Bottom);
        self.session.write(text.as_bytes().to_vec());
        true
    }

    pub fn running_command(&self, language: Language) -> Option<String> {
        if !self.shell.running {
            return None;
        }
        let command = self.shell.blocks.values().next_back().and_then(|block| block.command.clone()).filter(|command| !command.is_empty());
        Some(command.unwrap_or_else(|| language.tr("a command").to_string()))
    }

    // A program that reports its status knows better than the shell whether it is busy:
    // an agent waiting at its own prompt is a running command, but not a working one.
    pub fn works(&self) -> bool {
        self.status.summary().map_or(self.shell.running, |record| record.state == State::Working)
    }

    pub fn shown_progress(&self) -> Option<Progress> {
        match self.status.summary() {
            Some(record) => record.progress.map(|percent| Progress { error: false, paused: false, percent: Some(percent) }),
            None => self.progress.map(|(progress, _)| progress),
        }
    }

    pub fn label(&self) -> String {
        let title: String = self.title.chars().filter(|character| !character.is_control()).take(80).collect();
        if !title.trim().is_empty() && !self.shell.at_prompt {
            return title;
        }
        let home = dirs::home_dir();
        match self.directory.as_deref() {
            None => "~".to_string(),
            Some(directory) if Some(directory) == home.as_deref() => "~".to_string(),
            Some(directory) => directory
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| directory.to_string_lossy().into_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_past_the_edges_scrolls_faster_the_further_it_goes() {
        let (rect, cell) = (Rect::new(0.0, 40.0, 800.0, 400.0), CellMetrics { width: 10.0, height: 20.0, font_size: 13.0 });
        let lines = |y: f32| lines_past_edge(rect, cell, 8.0, y);
        assert_eq!([lines(48.0), lines(240.0), lines(431.0)], [0, 0, 0]);
        assert_eq!([lines(47.0), lines(20.0), lines(-500.0)], [1, 2, 10]);
        assert_eq!([lines(432.0), lines(470.0), lines(2000.0)], [-1, -2, -10]);
        assert_eq!(lines_past_edge(rect, cell, 0.0, 439.0), -1);
    }

    #[test]
    fn a_synchronized_update_holds_the_frame_until_it_ends_or_runs_too_long() {
        let start = Instant::now();
        let after = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut update = SynchronizedUpdate::default();
        assert!(!update.holds_frame(false, start));
        assert!(update.holds_frame(true, start));
        assert!(update.holds_frame(true, after(100)));
        assert!(!update.holds_frame(true, start + SYNCHRONIZED_UPDATE_LIMIT));
        assert!(!update.holds_frame(true, after(160)));
        assert!(!update.holds_frame(false, after(200)));
        assert_eq!(update, SynchronizedUpdate::Finished);
        assert!(update.holds_frame(true, after(300)));
    }

    #[test]
    fn a_synchronized_update_that_never_ends_asks_for_one_redraw() {
        let start = Instant::now();
        let mut update = SynchronizedUpdate::default();
        assert_eq!(update.deadline(), None);
        assert!(update.holds_frame(true, start));
        let deadline = start + SYNCHRONIZED_UPDATE_LIMIT;
        assert_eq!(update.deadline(), Some(deadline));
        assert!(!update.gives_up(start));
        assert!(update.gives_up(deadline));
        assert!(!update.gives_up(deadline + Duration::from_secs(1)));
        assert_eq!(update.deadline(), None);
        assert!(!update.holds_frame(true, deadline));
    }

    #[test]
    fn an_animation_draws_once_per_interval_however_often_it_is_asked() {
        let interval = Duration::from_millis(120);
        let start = Instant::now();
        let mut next = None;
        let drawn = (0..1000).filter(|step| takes_turn(&mut next, start + Duration::from_millis(*step), interval)).count();
        assert_eq!(drawn, 9);
        assert_eq!(next, Some(start + interval * 9));
    }

    #[test]
    fn grid_fits_inside_padding() {
        let cell = CellMetrics { width: 10.0, height: 20.0, font_size: 13.0 };
        let size = grid_size(Rect::new(0.0, 0.0, 820.0, 416.0), cell, 10.0);
        assert_eq!((size.columns, size.lines), (80, 19));
    }
}
