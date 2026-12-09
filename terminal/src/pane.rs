use std::path::PathBuf;
use std::time::Instant;

use alacritty_terminal::index::Side;
use alacritty_terminal::term::TermMode;

use crate::blocks::{self, ShellState};
use crate::frame::CellMetrics;
use crate::input::MouseButton;
use crate::layout::{PaneId, Rect};
use crate::menu::Menu;
use crate::search::Search;
use crate::shell::{EditorRequest, LineEditor, ShellKind};
use crate::terminal::{GridSize, Session};

#[derive(Default)]
pub struct Mouse {
    pub selecting: bool,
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
    pub progress: Option<(crate::shell_stream::Progress, Instant)>,
    pub menu: Option<Menu>,
    pub menu_token: Option<String>,
    pub region_active: bool,
    pub rect: Rect,
    pub search: Option<Search>,
    pub font_size: f32,
    pub font_override: Option<f32>,
    pub cell: CellMetrics,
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
            menu: None,
            menu_token: None,
            region_active: false,
            rect: Rect::default(),
            search: None,
            font_size,
            font_override,
            cell,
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
        let prefix = self.line_editor().and_then(|editor| editor.sequence(EditorRequest::Answer)).unwrap_or("\x1b[7775~");
        self.session.write(format!("{prefix}{answer};").into_bytes());
    }

    pub fn line_editor(&self) -> Option<LineEditor> {
        if self.session.zsh {
            Some(LineEditor::Zsh)
        } else if self.shell.powershell_editor && self.session.kind == ShellKind::PowerShell {
            Some(LineEditor::PowerShell)
        } else {
            None
        }
    }

    /// Asks the line editor for a menu (completions or history) and waits
    /// for it to come back with the same token.
    pub fn request_menu(&mut self, request: EditorRequest, token: String) -> bool {
        let Some(prefix) = self.line_editor().and_then(|editor| editor.sequence(request)) else { return false };
        if token.is_empty() || !self.shell_input_ready() {
            return false;
        }
        self.session.write(format!("{prefix}{token};").into_bytes());
        self.menu_token = Some(token);
        true
    }

    /// Whether Brisa draws history suggestions here: PowerShell whose
    /// PSReadLine predicts nothing itself (zsh has zsh-autosuggestions).
    pub fn suggests(&self) -> bool {
        self.shell.suggest && self.line_editor() == Some(LineEditor::PowerShell) && self.menu.is_none() && self.shell_input_ready()
    }

    /// The suggestion to draw after the cursor: its row, column and text.
    pub fn suggestion(&self, history: &[String]) -> Option<(usize, usize, String)> {
        if !self.suggests() {
            return None;
        }
        let term = self.session.term.lock();
        let typed = blocks::typed_input(&term)?;
        let rest = blocks::suggestion_for(&typed, history)?;
        let point = term.grid().cursor.point;
        Some((point.line.0.max(0) as usize, point.column.0, rest))
    }

    pub fn copy_editor_selection(&self) -> bool {
        let Some(sequence) = self.line_editor().and_then(|editor| editor.sequence(EditorRequest::Copy)) else { return false };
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
        let mode = *term.mode();
        term.grid().display_offset() == 0 && !mode.intersects(TermMode::MOUSE_MODE | TermMode::ALT_SCREEN)
    }

    pub fn shell_edit(&self, mode: char, anchor: (usize, usize), target: (usize, usize)) -> bool {
        if !self.shell_input_ready() {
            return false;
        }
        let Some(prefix) = self.line_editor().and_then(|editor| editor.sequence(EditorRequest::Edit)) else { return false };
        let Some(sequence) = blocks::edit_sequence(&self.session.term.lock(), prefix, mode, anchor, target) else { return false };
        self.session.write(sequence.into_bytes());
        true
    }

    pub fn run_command(&self, command: &str) -> bool {
        let integrated = matches!(self.session.kind, ShellKind::Zsh | ShellKind::Bash | ShellKind::Fish | ShellKind::PowerShell);
        if command.chars().any(char::is_control) || (integrated && !self.shell.at_prompt) {
            return false;
        }
        let clear = self.session.kind.clear_line();
        self.session.term.lock().scroll_display(alacritty_terminal::grid::Scroll::Bottom);
        self.session.write(format!("{clear}{command}\r").into_bytes());
        true
    }

    pub fn insert_text(&self, text: &str) -> bool {
        if text.chars().any(char::is_control) {
            return false;
        }
        self.session.term.lock().scroll_display(alacritty_terminal::grid::Scroll::Bottom);
        self.session.write(text.as_bytes().to_vec());
        true
    }

    pub fn running_command(&self, spanish: bool) -> Option<String> {
        if !self.shell.running {
            return None;
        }
        let command = self.shell.blocks.values().next_back().and_then(|block| block.command.clone()).filter(|command| !command.is_empty());
        Some(command.unwrap_or_else(|| if spanish { "un comando" } else { "a command" }.to_string()))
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
    fn grid_fits_inside_padding() {
        let cell = CellMetrics { width: 10.0, height: 20.0, font_size: 13.0 };
        let size = grid_size(Rect::new(0.0, 0.0, 820.0, 416.0), cell, 10.0);
        assert_eq!((size.columns, size.lines), (80, 19));
    }
}
