use std::path::PathBuf;

use crate::input::Action;

pub const VISIBLE_ROWS: usize = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    FollowSystemAppearance,
    CopyOnSelect,
    ClipboardRead,
    ProgramNotifications,
    ClickMovesCursor,
    CompletionMenu,
    AlwaysShowTabBar,
    QuickTerminalAutohide,
    BetaUpdates,
}

impl Toggle {
    pub const ALL: [Toggle; 9] = [
        Toggle::FollowSystemAppearance,
        Toggle::CopyOnSelect,
        Toggle::ClipboardRead,
        Toggle::ProgramNotifications,
        Toggle::ClickMovesCursor,
        Toggle::CompletionMenu,
        Toggle::AlwaysShowTabBar,
        Toggle::QuickTerminalAutohide,
        Toggle::BetaUpdates,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Toggle::FollowSystemAppearance => "follow_system_appearance",
            Toggle::CopyOnSelect => "copy_on_select",
            Toggle::ClipboardRead => "clipboard_read",
            Toggle::ProgramNotifications => "program_notifications",
            Toggle::ClickMovesCursor => "click_moves_cursor",
            Toggle::CompletionMenu => "completion_menu",
            Toggle::AlwaysShowTabBar => "always_show_tab_bar",
            Toggle::QuickTerminalAutohide => "quick_terminal_autohide",
            Toggle::BetaUpdates => "beta_updates",
        }
    }

    pub fn label(self, spanish: bool) -> &'static str {
        match (self, spanish) {
            (Toggle::FollowSystemAppearance, true) => "Seguir tema claro/oscuro del sistema",
            (Toggle::FollowSystemAppearance, false) => "Follow system light/dark theme",
            (Toggle::CopyOnSelect, true) => "Copiar al seleccionar",
            (Toggle::CopyOnSelect, false) => "Copy on select",
            (Toggle::ClipboardRead, true) => "Permitir que los programas lean el portapapeles",
            (Toggle::ClipboardRead, false) => "Let programs read the clipboard",
            (Toggle::ProgramNotifications, true) => "Notificaciones de programas",
            (Toggle::ProgramNotifications, false) => "Notifications from programs",
            (Toggle::ClickMovesCursor, true) => "Clic mueve el cursor",
            (Toggle::ClickMovesCursor, false) => "Click moves the cursor",
            (Toggle::CompletionMenu, true) => "Menú de completado con Tab",
            (Toggle::CompletionMenu, false) => "Tab completion menu",
            (Toggle::AlwaysShowTabBar, true) => "Mostrar la barra con una sola pestaña",
            (Toggle::AlwaysShowTabBar, false) => "Show the tab bar with a single tab",
            (Toggle::QuickTerminalAutohide, true) => "Ocultar terminal rápida al perder el foco",
            (Toggle::QuickTerminalAutohide, false) => "Hide quick terminal when it loses focus",
            (Toggle::BetaUpdates, true) => "Recibir versiones beta",
            (Toggle::BetaUpdates, false) => "Receive beta versions",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Action(Action),
    Theme(String),
    Toggle(Toggle),
    Snippet { command: String, run: bool },
    Tab { window: u64, index: usize },
    Folder(PathBuf),
    Ssh(String),
    History(String),
    TabColor(Option<String>),
    NewTabWithProfile(String),
    TabProfile(Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub title: String,
    pub detail: String,
    pub command: Command,
}

pub fn actions(spanish: bool) -> Vec<(Action, &'static str)> {
    let pick = |es: &'static str, en: &'static str| if spanish { es } else { en };
    use crate::layout::Direction::{Down, Left, Right, Up};
    let mut list = vec![
        (Action::NewTab, pick("Nueva pestaña", "New Tab")),
        (Action::NewWindow, pick("Nueva ventana", "New Window")),
        (Action::ClosePane, pick("Cerrar panel", "Close Pane")),
        (Action::CloseTab, pick("Cerrar pestaña", "Close Tab")),
        (Action::SplitRight, pick("Dividir a la derecha", "Split Right")),
        (Action::SplitDown, pick("Dividir abajo", "Split Down")),
        (Action::NextPane, pick("Panel siguiente", "Next Pane")),
        (Action::PreviousPane, pick("Panel anterior", "Previous Pane")),
        (Action::NextTab, pick("Pestaña siguiente", "Next Tab")),
        (Action::PreviousTab, pick("Pestaña anterior", "Previous Tab")),
        (Action::Find, pick("Buscar", "Find")),
        (Action::FindNext, pick("Buscar siguiente", "Find Next")),
        (Action::FindPrevious, pick("Buscar anterior", "Find Previous")),
        (Action::Clear, pick("Limpiar pantalla", "Clear Screen")),
        (Action::Copy, pick("Copiar", "Copy")),
        (Action::Paste, pick("Pegar", "Paste")),
        (Action::SelectAll, pick("Seleccionar todo", "Select All")),
        (Action::FontBigger, pick("Aumentar texto", "Make Text Bigger")),
        (Action::FontSmaller, pick("Reducir texto", "Make Text Smaller")),
        (Action::FontReset, pick("Tamaño original", "Actual Size")),
        (Action::PreviousPrompt, pick("Ir al comando anterior", "Jump to Previous Command")),
        (Action::NextPrompt, pick("Ir al comando siguiente", "Jump to Next Command")),
        (Action::CopyLastOutput, pick("Copiar salida del último comando", "Copy Last Command Output")),
        (Action::RerunLastCommand, pick("Repetir último comando", "Run Last Command Again")),
        (Action::ZoomPane, pick("Maximizar panel", "Zoom Pane")),
        (Action::ResizePane(Left), pick("Mover división a la izquierda", "Move Divider Left")),
        (Action::ResizePane(Right), pick("Mover división a la derecha", "Move Divider Right")),
        (Action::ResizePane(Up), pick("Mover división arriba", "Move Divider Up")),
        (Action::ResizePane(Down), pick("Mover división abajo", "Move Divider Down")),
        (Action::FocusPane(Left), pick("Panel de la izquierda", "Pane on the Left")),
        (Action::FocusPane(Right), pick("Panel de la derecha", "Pane on the Right")),
        (Action::FocusPane(Up), pick("Panel de arriba", "Pane Above")),
        (Action::FocusPane(Down), pick("Panel de abajo", "Pane Below")),
        (Action::ToggleBroadcast, pick("Escribir en todos los paneles", "Type in All Panes")),
        (Action::RenameTab, pick("Renombrar pestaña", "Rename Tab")),
        (Action::Settings, pick("Abrir ajustes", "Open Settings")),
        (Action::ToggleQuickTerminal, pick("Terminal rápida", "Quick Terminal")),
        (Action::CopyLastCommand, pick("Copiar último comando", "Copy Last Command")),
        (Action::SelectLastOutput, pick("Seleccionar salida del último comando", "Select Last Command Output")),
        (Action::NewSshTab, pick("Nueva pestaña SSH", "New SSH Tab")),
        (Action::ToggleFullscreen, pick("Pantalla completa", "Toggle Full Screen")),
        (Action::ReloadConfig, pick("Recargar ajustes", "Reload Settings")),
        (Action::ImportTheme, pick("Importar tema", "Import Theme")),
        (Action::CheckForUpdates, pick("Buscar actualizaciones", "Check for Updates")),
        (Action::About, pick("Acerca de Brisa", "About Brisa")),
        (Action::Quit, pick("Salir de Brisa", "Quit Brisa")),
    ];
    if cfg!(target_os = "macos") {
        list.push((Action::ToggleSecureInput, pick("Entrada de teclado segura", "Secure Keyboard Entry")));
    }
    list
}

fn fold(text: &str) -> Vec<char> {
    text.chars()
        .map(|character| match character.to_lowercase().next().unwrap_or(character) {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

fn score(needle: &[char], haystack: &[char]) -> Option<i32> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    (0..haystack.len())
        .filter(|start| haystack[*start] == needle[0])
        .filter_map(|start| score_from(needle, haystack, start))
        .max()
}

fn score_from(needle: &[char], haystack: &[char], start: usize) -> Option<i32> {
    let mut total: i32 = 0;
    let mut position = start;
    let mut previous: isize = start as isize - 2;
    for wanted in needle {
        let found = (position..haystack.len()).find(|&index| haystack[index] == *wanted)?;
        if found as isize == previous + 1 {
            total += 12;
        } else {
            total += 4 - (found - position).min(6) as i32;
        }
        if found == 0 || !haystack[found - 1].is_alphanumeric() {
            total += 8;
        }
        previous = found as isize;
        position = found + 1;
    }
    Some(total - (haystack.len() / 12).min(6) as i32)
}

pub fn filter(items: &[Item], query: &str) -> Vec<usize> {
    let folded = fold(query);
    let words: Vec<&[char]> = folded.split(|character| *character == ' ').filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return (0..items.len()).collect();
    }
    let mut scored: Vec<(usize, i32)> = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let title = fold(&item.title);
            let detail = fold(&item.detail);
            let mut total = 0;
            for word in &words {
                let best = [score(word, &title), score(word, &detail).map(|value| value / 2)]
                    .into_iter()
                    .flatten()
                    .max()?;
                if best < word.len() as i32 * 5 {
                    return None;
                }
                total += best;
            }
            Some((index, total))
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.into_iter().map(|(index, _)| index).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    PageUp,
    PageDown,
    Enter,
    Escape,
    Backspace,
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Handled,
    Run(Command),
    Close,
}

pub struct Palette {
    items: Vec<Item>,
    pub query: String,
    selection: usize,
    matches: Vec<usize>,
}

impl Palette {
    pub fn new(items: Vec<Item>) -> Self {
        let matches = (0..items.len()).collect();
        Self { items, query: String::new(), selection: 0, matches }
    }

    fn refilter(&mut self) {
        self.matches = filter(&self.items, &self.query);
        self.selection = 0;
    }

    pub fn visible(&self) -> (Vec<&Item>, usize) {
        let count = self.matches.len();
        let start = (self.selection + 1).saturating_sub(VISIBLE_ROWS).min(count.saturating_sub(VISIBLE_ROWS));
        let end = (start + VISIBLE_ROWS).min(count);
        let rows = self.matches[start..end].iter().map(|index| &self.items[*index]).collect();
        (rows, self.selection - start)
    }

    pub fn run_visible_row(&self, row: usize) -> Option<Command> {
        let count = self.matches.len();
        let start = (self.selection + 1).saturating_sub(VISIBLE_ROWS).min(count.saturating_sub(VISIBLE_ROWS));
        self.matches.get(start + row).map(|index| self.items[*index].command.clone())
    }

    fn move_selection(&mut self, delta: isize) {
        let count = self.matches.len();
        if count > 0 {
            self.selection = (self.selection as isize + delta).rem_euclid(count as isize) as usize;
        }
    }

    pub fn handle(&mut self, key: Key) -> Outcome {
        match key {
            Key::Up => self.move_selection(-1),
            Key::Down => self.move_selection(1),
            Key::PageUp => self.move_selection(-(VISIBLE_ROWS as isize)),
            Key::PageDown => self.move_selection(VISIBLE_ROWS as isize),
            Key::Enter => {
                return match self.matches.get(self.selection) {
                    Some(index) => Outcome::Run(self.items[*index].command.clone()),
                    None => Outcome::Handled,
                };
            }
            Key::Escape => return Outcome::Close,
            Key::Backspace => {
                self.query.pop();
                self.refilter();
            }
            Key::Text(text) => {
                self.query.push_str(&text);
                self.refilter();
            }
        }
        Outcome::Handled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str, detail: &str) -> Item {
        Item { title: title.into(), detail: detail.into(), command: Command::History(title.into()) }
    }

    #[test]
    fn words_must_all_match_title_or_detail() {
        let items = vec![item("Nueva pestaña", "⌘T"), item("Tema: Bruma", ""), item("git status", "historial")];
        assert_eq!(filter(&items, "nueva pes"), vec![0]);
        assert_eq!(filter(&items, "tema"), vec![1]);
        assert_eq!(filter(&items, "historial git"), vec![2]);
        assert!(filter(&items, "zzz").is_empty());
        assert_eq!(filter(&items, ""), vec![0, 1, 2]);
    }

    #[test]
    fn accents_and_case_are_ignored() {
        let items = vec![item("Dividir a la derecha", ""), item("Pestaña siguiente", "")];
        assert_eq!(filter(&items, "PESTANA"), vec![1]);
    }

    #[test]
    fn later_word_starts_are_found() {
        let items = vec![
            Item { title: "Move tabs to the side".to_string(), detail: String::new(), command: Command::History(String::new()) },
            Item { title: "Servidor web".to_string(), detail: String::new(), command: Command::History(String::new()) },
        ];
        assert_eq!(filter(&items, "side").first(), Some(&0));
    }

    #[test]
    fn word_starts_rank_higher() {
        let items = vec![item("restart server", ""), item("start server", "")];
        assert_eq!(filter(&items, "start")[0], 1);
    }

    #[test]
    fn keys_move_filter_and_run() {
        let mut palette = Palette::new(vec![item("uno", ""), item("dos", ""), item("tres", "")]);
        palette.handle(Key::Up);
        assert_eq!(palette.handle(Key::Enter), Outcome::Run(Command::History("tres".into())));
        palette.handle(Key::Text("do".into()));
        assert_eq!(palette.handle(Key::Enter), Outcome::Run(Command::History("dos".into())));
        palette.handle(Key::Text("x".into()));
        assert_eq!(palette.handle(Key::Enter), Outcome::Handled);
        assert_eq!(palette.handle(Key::Escape), Outcome::Close);
    }

    #[test]
    fn visible_window_follows_the_selection() {
        let items: Vec<Item> = (0..20).map(|index| item(&format!("item {index}"), "")).collect();
        let mut palette = Palette::new(items);
        palette.handle(Key::PageDown);
        palette.handle(Key::Down);
        let (rows, selected) = palette.visible();
        assert_eq!(rows.len(), VISIBLE_ROWS);
        assert_eq!(rows[selected].title, "item 10");
        assert_eq!(palette.run_visible_row(selected), Some(Command::History("item 10".into())));
    }
}
