use super::*;

impl App {
    pub(super) fn show_dialog(&mut self, id: WindowId, dialog: Dialog, purpose: DialogPurpose) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        window.popup = None;
        window.palette = None;
        window.dialog = Some((dialog, purpose));
        window.access_dirty = true;
        window.window.request_redraw();
    }

    pub(super) fn notice(&mut self, id: WindowId, title: String, message: Vec<String>) {
        let dialog =
            Dialog { title, message, preview: Vec::new(), buttons: vec![self.language().tr("OK").to_string()], default: 0, cancel: 0 };
        self.show_dialog(id, dialog, DialogPurpose::Notice);
    }

    pub(super) fn request_close(&mut self, event_loop: &ActiveEventLoop, id: WindowId, closing: Closing) {
        let language = self.language();
        let mut panes: Vec<&Pane> = Vec::new();
        if let Some(window) = self.windows.get(&id) {
            let tab_panes = |index: usize| window.tabs.get(index).map(|tab| tab.root.panes()).unwrap_or_default();
            let ids: Vec<PaneId> = match closing {
                Closing::Pane(pane) => vec![pane],
                Closing::Tab(index) => tab_panes(index),
                Closing::OtherTabs(index) => (0..window.tabs.len()).filter(|other| *other != index).flat_map(tab_panes).collect(),
                Closing::Window => window.panes.keys().copied().collect(),
                Closing::Quit | Closing::Restart => Vec::new(),
            };
            panes.extend(ids.iter().filter_map(|pane| window.panes.get(pane)));
        }
        if matches!(closing, Closing::Quit | Closing::Restart) {
            panes.extend(self.windows.values().flat_map(|window| window.panes.values()));
        }
        let commands: Vec<String> = panes.iter().filter_map(|pane| pane.running_command(language)).collect();
        if !self.config.confirm_close || commands.is_empty() {
            self.close_now(event_loop, id, closing);
            return;
        }
        let title = match commands.len() {
            1 => language.tr("A command is running").to_string(),
            count => language.tr_with("{count} commands are running", &[("count", &count)]),
        };
        let mut message: Vec<String> = commands.into_iter().take(6).collect();
        message.push(language.tr("Closing stops them.").to_string());
        let buttons = vec![language.tr("Cancel").to_string(), language.tr("Close").to_string()];
        let dialog = Dialog { title, message, preview: Vec::new(), buttons, default: 1, cancel: 0 };
        self.show_dialog(id, dialog, DialogPurpose::Close(closing));
    }

    pub(super) fn close_now(&mut self, event_loop: &ActiveEventLoop, id: WindowId, closing: Closing) {
        let last_tab = self.windows.get(&id).is_some_and(|window| closing.closes_last_tab(&window.tabs));
        match closing {
            Closing::Pane(_) | Closing::Tab(_) if last_tab => self.close_window(event_loop, id),
            Closing::Pane(pane) => self.close_pane(event_loop, pane),
            Closing::Tab(index) => self.close_tab(event_loop, id, index),
            Closing::OtherTabs(index) => {
                let count = self.windows.get(&id).map_or(0, |window| window.tabs.len());
                for other in (0..count).rev().filter(|other| *other != index) {
                    self.close_tab(event_loop, id, other);
                }
            }
            Closing::Window => self.close_window(event_loop, id),
            Closing::Quit => event_loop.exit(),
            Closing::Restart => {
                self.relaunch = true;
                event_loop.exit();
            }
        }
    }

    pub(super) fn dialog_choice(&mut self, event_loop: &ActiveEventLoop, id: WindowId, choice: usize) {
        let Some((dialog, purpose)) = self.windows.get_mut(&id).and_then(|window| window.dialog.take()) else { return };
        if let Some(window) = self.windows.get_mut(&id) {
            window.access_dirty = true;
            window.window.request_redraw();
        }
        if choice == dialog.cancel {
            return;
        }
        match purpose {
            DialogPurpose::Paste(text, from_clipboard) => {
                let current = self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok());
                if from_clipboard && current.as_deref() != Some(text.as_str()) {
                    return;
                }
                self.paste_now(id, text);
            }
            DialogPurpose::OpenLink(url) => {
                if self.dialog_text_lines(id, &url, 0).as_deref() != Some(&dialog.message[..]) {
                    self.refuse_hidden_text(
                        id,
                        "Open link from terminal output?",
                        "This link is too long to show in full, so Brisa will not open it.",
                    );
                    return;
                }
                opener::open_link(&url);
            }
            DialogPurpose::Notice => {}
            DialogPurpose::Close(closing) => self.close_now(event_loop, id, closing),
            DialogPurpose::RunRequest(request, origin) => {
                let command = request.command.clone().unwrap_or_default();
                if self.dialog_text_lines(id, &command, 2).as_deref() != dialog.message.get(2..) {
                    self.refuse_hidden_text(id, "Run this command?", "This command is too long to show in full, so Brisa will not run it.");
                    return;
                }
                match origin.filter(|origin| self.windows.contains_key(origin)) {
                    Some(origin) => self.dispatch_request(event_loop, origin, &request.action, request.directory, request.command),
                    None => self.perform_request(event_loop, request),
                }
            }
        }
    }

    pub(super) fn open_popup(&mut self, id: WindowId, entries: Vec<Entry<PopupCommand>>) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        window.palette = None;
        window.link = None;
        window.popup = Some(Popup::new(entries, window.cursor.x as f32, window.cursor.y as f32));
        window.window.set_cursor(CursorIcon::Default);
        window.window.request_redraw();
    }

    pub(super) fn open_window_menu(&mut self, id: WindowId) {
        let entries = self.window_menu(id);
        let Some(window) = self.windows.get_mut(&id) else { return };
        let Some(button) = window.tab_bar().and_then(|bar| bar.menu) else { return };
        let gap = (4.0 * window.scale()).round();
        let top = if window.tabs_on_side { button.y - gap } else { button.bottom() + gap };
        window.palette = None;
        window.link = None;
        window.popup = Some(Popup::new(entries, button.x, top).for_button());
        window.window.set_cursor(CursorIcon::Default);
        window.window.request_redraw();
    }

    pub(super) fn window_menu(&self, id: WindowId) -> Vec<Entry<PopupCommand>> {
        let Some(window) = self.windows.get(&id) else { return Vec::new() };
        let broadcast = window.active_tab().is_some_and(|tab| tab.broadcast);
        menus::sections(self.language(), self.config.secure_keyboard_entry, broadcast)
            .into_iter()
            .map(|section| {
                let entries = section.items.into_iter().filter_map(|item| self.window_menu_entry(window, item)).collect();
                Entry::submenu(section.title, entries)
            })
            .collect()
    }

    pub(super) fn window_menu_entry(&self, window: &BrisaWindow, item: menus::Item) -> Option<Entry<PopupCommand>> {
        let shortcut = |action: &Action| self.keymap.label_for(action);
        Some(match item {
            menus::Item::Action { name, label, checked } => {
                let action = keymap::action_named(&name)?;
                let missing_tab = matches!(action, Action::SelectTab(number) if number != 9 && number > window.tabs.len());
                let label = if checked == Some(true) { format!("✓ {label}") } else { label };
                Entry::item(label, shortcut(&action), PopupCommand::Action(action)).disabled(missing_tab)
            }
            menus::Item::TabColors(label) => Entry::submenu(label, self.tab_color_entries(window, window.active)),
            menus::Item::Native(menus::Native::About, label) => {
                Entry::item(label, shortcut(&Action::About), PopupCommand::Action(Action::About))
            }
            menus::Item::Native(menus::Native::Minimize, label) => Entry::item(label, "", PopupCommand::Minimize),
            menus::Item::Native(menus::Native::Maximize, label) => Entry::item(label, "", PopupCommand::Maximize),
            menus::Item::Native(..) => return None,
            menus::Item::Separator => Entry::Separator,
        })
    }

    pub(super) fn tab_color_entries(&self, window: &BrisaWindow, index: usize) -> Vec<Entry<PopupCommand>> {
        let no_color = self.language().tr("No Color");
        let current = window.tabs.get(index).and_then(|tab| tab.color.clone());
        let colors = window::TAB_COLORS
            .iter()
            .filter_map(|(name, ..)| Some((window::tab_color(name, &window.theme)?, PopupCommand::TabColor(index, Some(name.to_string())))))
            .collect();
        let selected = window::TAB_COLORS.iter().position(|(name, ..)| current.as_deref() == Some(*name));
        vec![
            Entry::Swatches { colors, selected },
            Entry::item(no_color, "", PopupCommand::TabColor(index, None)).disabled(current.is_none()),
        ]
    }

    pub(super) fn tab_menu(&self, id: WindowId, index: usize) -> Vec<Entry<PopupCommand>> {
        let language = self.language();
        let tr = |english: &'static str| language.tr(english).to_string();
        let Some(window) = self.windows.get(&id) else { return Vec::new() };
        let count = window.tabs.len();
        let mut entries = vec![Entry::item(tr("Rename…"), "", PopupCommand::RenameTab(index))];
        entries.extend(self.tab_color_entries(window, index));
        entries.extend([
            Entry::Separator,
            Entry::item(tr("Move Left"), "", PopupCommand::MoveTab(index, -1)).disabled(index == 0),
            Entry::item(tr("Move Right"), "", PopupCommand::MoveTab(index, 1)).disabled(index + 1 >= count),
            Entry::Separator,
            Entry::item(tr("Close Tab"), "", PopupCommand::CloseTab(index)),
            Entry::item(tr("Close Other Tabs"), "", PopupCommand::CloseOtherTabs(index)).disabled(count < 2),
        ]);
        entries
    }

    pub(super) fn pane_menu(&self, id: WindowId, pane_id: PaneId) -> Vec<Entry<PopupCommand>> {
        let language = self.language();
        let tr = |english: &'static str| language.tr(english).to_string();
        let keys = |action: Action| self.keymap.label_for(&action);
        let Some(window) = self.windows.get(&id) else { return Vec::new() };
        let Some(pane) = window.panes.get(&pane_id) else { return Vec::new() };
        let (x, y) = (window.cursor.x as f32, window.cursor.y as f32);
        let has_selection = pane.session.term.lock().has_selection();
        let mut entries = vec![
            Entry::item(tr("Copy"), keys(Action::Copy), PopupCommand::Action(Action::Copy)).disabled(!has_selection),
            Entry::item(tr("Paste"), keys(Action::Paste), PopupCommand::Action(Action::Paste)),
            Entry::item(tr("Select All"), keys(Action::SelectAll), PopupCommand::Action(Action::SelectAll)),
        ];
        if let Some(link) = Self::link_at(window, x, y) {
            entries.push(Entry::Separator);
            match &link.target {
                Target::Url(url) => {
                    entries.push(Entry::item(tr("Open Link"), "", PopupCommand::Open(link.target.clone())));
                    entries.push(Entry::item(tr("Copy Link"), "", PopupCommand::CopyText(url.clone())));
                }
                Target::File { path, .. } | Target::Folder(path) => {
                    entries.push(Entry::item(tr("Open Path"), "", PopupCommand::Open(link.target.clone())));
                    entries.push(Entry::item(tr("Copy Path"), "", PopupCommand::CopyText(path.to_string_lossy().into_owned())));
                }
            }
        }
        let (line, _, _) = pane.cell_at(x as f64, y as f64, window.padding());
        let block = {
            let term = pane.session.term.lock();
            if term.mode().alt_screen {
                None
            } else {
                let grid_line = term.point_at(line, 0).line;
                blocks::block_at(&term, grid_line).map(|block| (block, blocks::output_text(&term, block)))
            }
        };
        if let Some((block, output)) = block {
            let command = pane.shell.blocks.get(&block).and_then(|block| block.command.clone());
            if command.is_some() || output.is_some() {
                entries.push(Entry::Separator);
                let header = command.clone().unwrap_or_else(|| tr("Command"));
                let header =
                    if header.chars().count() > 40 { format!("{}…", header.chars().take(40).collect::<String>()) } else { header };
                entries.push(Entry::item(header, "", PopupCommand::Settings).disabled(true));
                let known = command.clone().unwrap_or_default();
                entries.push(Entry::item(tr("Copy Command"), "", PopupCommand::CopyText(known.clone())).disabled(command.is_none()));
                entries.push(
                    Entry::item(tr("Run Again"), "", PopupCommand::RunAgain(pane_id, known))
                        .disabled(command.is_none() || !pane.shell.at_prompt),
                );
                entries.push(
                    Entry::item(tr("Copy Output"), "", PopupCommand::CopyText(output.clone().unwrap_or_default()))
                        .disabled(output.is_none()),
                );
                entries.push(Entry::item(tr("Select Output"), "", PopupCommand::SelectOutput(pane_id, block)).disabled(output.is_none()));
            }
        }
        let broadcast = window.active_tab().is_some_and(|tab| tab.broadcast);
        entries.extend([
            Entry::Separator,
            Entry::item(tr("Find…"), keys(Action::Find), PopupCommand::Action(Action::Find)),
            Entry::item(tr("Clear"), keys(Action::Clear), PopupCommand::Action(Action::Clear)),
            Entry::Separator,
            Entry::item(tr("Split Right"), keys(Action::SplitRight), PopupCommand::Action(Action::SplitRight)),
            Entry::item(tr("Split Down"), keys(Action::SplitDown), PopupCommand::Action(Action::SplitDown)),
            Entry::item(
                format!("{}{}", if broadcast { "✓ " } else { "" }, tr("Type in All Panes")),
                keys(Action::ToggleBroadcast),
                PopupCommand::Action(Action::ToggleBroadcast),
            ),
            Entry::Separator,
            Entry::item(tr("Close Pane"), keys(Action::ClosePane), PopupCommand::Action(Action::ClosePane)),
        ]);
        let has_menu_bar = cfg!(target_os = "macos");
        if !has_menu_bar {
            entries.extend([
                Entry::Separator,
                Entry::item(tr("New Tab"), keys(Action::NewTab), PopupCommand::Action(Action::NewTab)),
                Entry::item(tr("Command Palette…"), keys(Action::CommandPalette), PopupCommand::Action(Action::CommandPalette)),
                Entry::item(tr("Settings…"), keys(Action::Settings), PopupCommand::Action(Action::Settings)),
            ]);
        }
        entries
    }

    pub(super) fn run_popup_command(&mut self, event_loop: &ActiveEventLoop, id: WindowId, command: PopupCommand) {
        match command {
            PopupCommand::Action(action) => self.perform(event_loop, id, action),
            PopupCommand::Open(target) => self.open_target(id, target),
            PopupCommand::CopyText(text) => {
                self.copy_text(Some(text));
            }
            PopupCommand::RenameTab(index) => {
                self.select_tab(id, index);
                self.start_rename(id);
            }
            PopupCommand::TabColor(index, color) => {
                if let Some(tab) = self.windows.get_mut(&id).and_then(|window| window.tabs.get_mut(index)) {
                    tab.color = color;
                }
                self.session_changed();
            }
            PopupCommand::CloseTab(index) => self.request_close(event_loop, id, Closing::Tab(index)),
            PopupCommand::CloseOtherTabs(index) => self.request_close(event_loop, id, Closing::OtherTabs(index)),
            PopupCommand::MoveTab(index, delta) => self.move_tab(id, index, delta),
            PopupCommand::RunAgain(pane_id, command) => {
                if let Some(pane) = self.windows.get(&id).and_then(|window| window.panes.get(&pane_id))
                    && pane.shell.at_prompt
                    && !command.is_empty()
                {
                    pane.session.term.lock().scroll(Scroll::Bottom);
                    pane.session.write(format!("{}{command}\r", pane.session.kind.clear_line()).into_bytes());
                }
            }
            PopupCommand::SelectOutput(pane_id, block) => {
                if let Some(pane) = self.windows.get(&id).and_then(|window| window.panes.get(&pane_id)) {
                    let mut term = pane.session.term.lock();
                    if let Some((first, last)) = blocks::output_range(&term, block) {
                        term.select_lines(first, last);
                    }
                }
            }
            PopupCommand::Settings => self.open_settings(event_loop),
            PopupCommand::Minimize => {
                if let Some(window) = self.windows.get(&id) {
                    window.window.set_minimized(true);
                }
            }
            PopupCommand::Maximize => {
                if let Some(window) = self.windows.get(&id) {
                    window.window.set_maximized(!window.window.is_maximized());
                }
            }
        }
        if let Some(window) = self.windows.get(&id) {
            window.window.request_redraw();
        }
    }
}
