use super::*;

impl App {
    pub(super) fn input_targets(window: &BrisaWindow) -> Vec<PaneId> {
        match window.active_tab() {
            Some(tab) if tab.broadcast => tab.root.panes(),
            Some(tab) => vec![tab.focused],
            None => Vec::new(),
        }
    }

    pub(super) fn write_input(&mut self, window_id: WindowId, bytes: Vec<u8>) {
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        for id in Self::input_targets(window) {
            if let Some(pane) = window.panes.get_mut(&id) {
                {
                    let mut term = pane.session.term.lock();
                    term.scroll(Scroll::Bottom);
                    term.clear_selection();
                }
                pane.session.write(bytes.clone());
            }
        }
        window.window.request_redraw();
    }

    pub(super) fn copy_text(&mut self, text: Option<String>) -> bool {
        match (text, self.clipboard.as_mut()) {
            (Some(text), Some(clipboard)) if !text.is_empty() => clipboard.set_text(text).is_ok(),
            _ => false,
        }
    }

    pub(super) fn selection_text(&self, window_id: WindowId) -> Option<String> {
        let pane = self.windows.get(&window_id)?.focused_pane()?;
        pane.session.term.lock().selection_text()
    }

    pub(super) fn paste(&mut self, window_id: WindowId, text: Option<String>) {
        let from_clipboard = text.is_none();
        let text = text.or_else(|| self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()));
        let Some(text) = text.filter(|text| !text.is_empty()) else { return };
        let alternate =
            self.windows.get(&window_id).and_then(BrisaWindow::focused_pane).is_some_and(|pane| pane.session.term.lock().mode().alt_screen);
        if self.config.confirm_risky_paste && !alternate {
            let language = self.language();
            let bracketed = self.windows.get(&window_id).is_some_and(|window| {
                let panes = Self::input_targets(window).into_iter().filter_map(|pane| window.panes.get(&pane));
                panes.into_iter().all(|pane| pane.session.term.lock().mode().bracketed_paste)
            });
            if let Some(risk) = crate::paste::assess(&text, bracketed, language) {
                let tr = |english: &'static str| language.tr(english).to_string();
                let dialog = Dialog {
                    title: tr("Paste this text?"),
                    message: risk.reasons,
                    preview: risk.preview,
                    buttons: vec![tr("Cancel"), tr("Paste")],
                    default: 0,
                    cancel: 0,
                };
                self.show_dialog(window_id, dialog, DialogPurpose::Paste(text, from_clipboard));
                return;
            }
        }
        self.paste_now(window_id, text);
    }

    // The command palette and the search bar take the first line of the clipboard.
    pub(super) fn paste_into_field(&mut self, id: WindowId) -> bool {
        let Some(window) = self.windows.get(&id) else { return false };
        let searching = window.focused_pane().and_then(|pane| pane.search.as_ref()).is_some_and(|search| search.editing);
        if window.palette.is_none() && !searching {
            return false;
        }
        let pasted = self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()).unwrap_or_default();
        self.type_text(id, pasted.lines().next().unwrap_or_default().to_string());
        true
    }

    pub(super) fn paste_now(&mut self, window_id: WindowId, text: String) {
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        for id in Self::input_targets(window) {
            if let Some(pane) = window.panes.get_mut(&id) {
                let bracketed = {
                    let mut term = pane.session.term.lock();
                    term.clear_selection();
                    term.scroll(Scroll::Bottom);
                    term.mode().bracketed_paste
                };
                pane.session.write(input::paste_bytes(&text, bracketed));
            }
        }
    }

    pub(super) fn perform(&mut self, event_loop: &ActiveEventLoop, id: WindowId, action: Action) {
        let directory = self.windows.get(&id).and_then(|window| window.focused_pane()?.directory.clone());
        match action {
            Action::Copy => {
                let text = self.selection_text(id);
                if !self.copy_text(text)
                    && let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane)
                {
                    pane.copy_editor_selection();
                }
            }
            Action::CopyOrInterrupt => {
                let text = self.selection_text(id);
                if self.copy_text(text) {
                    if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                        pane.session.term.lock().clear_selection();
                    }
                } else {
                    self.write_input(id, b"\x03".to_vec());
                }
            }
            Action::Paste => self.paste(id, None),
            Action::SelectAll => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    pane.session.term.lock().select_all();
                }
            }
            Action::Clear => {
                if let Some(pane) = self.windows.get_mut(&id).and_then(BrisaWindow::focused_pane_mut) {
                    pane.shell.blocks.clear();
                    pane.shell.last_finished = None;
                    pane.failed_unseen = false;
                    let alternate = {
                        let mut term = pane.session.term.lock();
                        term.clear_scrollback();
                        term.clear_selection();
                        term.mode().alt_screen
                    };
                    if !alternate {
                        pane.session.write(&b"\x0c"[..]);
                    }
                }
            }
            Action::NewWindow => self.open_window(event_loop, directory, None),
            Action::NewTab => {
                let quick = self.windows.get(&id).is_some_and(|window| window.quick);
                let inherited = self
                    .windows
                    .get(&id)
                    .and_then(BrisaWindow::active_tab)
                    .filter(|tab| tab.profile_manual)
                    .and_then(|tab| tab.profile.clone());
                if quick {
                    self.open_window(event_loop, directory, None);
                } else if self.new_tab(id, directory, None).is_some()
                    && let Some(index) = self.windows.get(&id).map(|window| window.active)
                {
                    if inherited.is_some() {
                        self.set_tab_profile(id, index, inherited, true);
                    } else {
                        self.auto_profile_tab(id, index);
                    }
                }
            }
            Action::SplitRight => self.split(id, Axis::Horizontal, None, None),
            Action::SplitDown => self.split(id, Axis::Vertical, None, None),
            Action::ClosePane => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_id) {
                    self.request_close(event_loop, id, Closing::Pane(pane));
                }
            }
            Action::CloseTab => {
                if let Some(active) = self.windows.get(&id).map(|window| window.active) {
                    self.request_close(event_loop, id, Closing::Tab(active));
                }
            }
            Action::NextPane | Action::PreviousPane => {
                let target = self.windows.get(&id).and_then(|window| {
                    let tab = window.active_tab()?;
                    let panes = tab.root.panes();
                    let index = panes.iter().position(|pane| *pane == tab.focused)?;
                    let step = if action == Action::NextPane { 1 } else { panes.len() - 1 };
                    Some(panes[(index + step) % panes.len()])
                });
                if let Some(target) = target {
                    self.focus_pane(id, target);
                }
            }
            Action::NextTab | Action::PreviousTab => {
                if let Some(count) = self.windows.get(&id).map(|window| window.tabs.len()).filter(|count| *count > 0) {
                    let active = self.windows.get(&id).map_or(0, |window| window.active);
                    let step = if action == Action::NextTab { 1 } else { count - 1 };
                    self.select_tab(id, (active + step) % count);
                }
            }
            Action::SelectTab(number) => {
                if let Some(count) = self.windows.get(&id).map(|window| window.tabs.len()).filter(|count| *count > 0) {
                    let index = if number == 9 { count - 1 } else { number - 1 };
                    self.select_tab(id, index);
                }
            }
            Action::FocusPane(direction) => {
                if let Some(target) = self.windows.get(&id).and_then(|window| window::neighbor(window, direction)) {
                    self.focus_pane(id, target);
                }
            }
            Action::ResizePane(direction) => {
                if let Some(window) = self.windows.get_mut(&id)
                    && let Some(focused) = window.focused_id()
                {
                    if let Some(tab) = window.active_tab_mut() {
                        tab.root.resize(focused, direction, RESIZE_STEP);
                    }
                    window.relayout();
                }
            }
            Action::SwapPane(direction) => {
                if let Some(window) = self.windows.get_mut(&id)
                    && let Some(focused) = window.focused_id()
                    && let Some(target) = window::neighbor(window, direction)
                {
                    if let Some(tab) = window.active_tab_mut() {
                        tab.root.swap(focused, target);
                    }
                    window.relayout();
                }
            }
            Action::EqualizePanes => {
                if let Some(window) = self.windows.get_mut(&id) {
                    if let Some(tab) = window.active_tab_mut() {
                        tab.root.equalize();
                    }
                    window.relayout();
                }
            }
            Action::ZoomPane => {
                if let Some(window) = self.windows.get_mut(&id) {
                    if let Some(tab) = window.active_tab_mut() {
                        tab.zoomed = !tab.zoomed && tab.root.panes().len() > 1;
                    }
                    window.relayout();
                }
            }
            Action::ToggleBroadcast => {
                if let Some(window) = self.windows.get_mut(&id) {
                    if let Some(tab) = window.active_tab_mut() {
                        tab.broadcast = !tab.broadcast;
                    }
                    window.update_title();
                }
                self.refresh_menu_checks();
            }
            Action::CommandPalette => {
                let open = self.windows.get(&id).is_some_and(|window| window.palette.is_some());
                let items = if open { Vec::new() } else { self.palette_items(id) };
                if let Some(window) = self.windows.get_mut(&id) {
                    window.palette = if open { None } else { Some(Palette::new(items)) };
                }
            }
            Action::Find => {
                let options = self.search_options;
                if let Some(pane) = self.windows.get_mut(&id).and_then(BrisaWindow::focused_pane_mut) {
                    match pane.search.as_mut() {
                        Some(search) => search.editing = true,
                        None => pane.search = Some(Search::new(options)),
                    }
                }
            }
            Action::FindNext | Action::FindPrevious => {
                let options = self.search_options;
                if let Some(pane) = self.windows.get_mut(&id).and_then(BrisaWindow::focused_pane_mut) {
                    match pane.search.as_mut() {
                        Some(search) if search.has_regex() => {
                            let mut term = pane.session.term.lock();
                            search.step(&term, action == Action::FindPrevious);
                            if let Some(found) = search.current.clone() {
                                term.scroll_to(*found.start());
                            }
                        }
                        Some(search) => search.editing = true,
                        None => pane.search = Some(Search::new(options)),
                    }
                }
            }
            Action::QuickSelect => {
                if let Some(pane) = self.windows.get_mut(&id).and_then(BrisaWindow::focused_pane_mut)
                    && pane.hints.take().is_none()
                {
                    let hints = crate::hints::Hints::new(&pane.session.term.lock());
                    if hints.hints.is_empty() {
                        crate::secure::beep();
                    } else {
                        pane.hints = Some(hints);
                    }
                }
            }
            Action::CheckForUpdates => self.start_update_check(true),
            Action::Quit => {
                self.request_close(event_loop, id, Closing::Quit);
                return;
            }
            Action::FontBigger | Action::FontSmaller | Action::FontReset => {
                if let Some(pane) = self.windows.get_mut(&id).and_then(BrisaWindow::focused_pane_mut) {
                    let current = pane.font_size;
                    pane.font_override = match action {
                        Action::FontBigger => Some((current + 1.0).min(72.0)),
                        Action::FontSmaller => Some((current - 1.0).max(6.0)),
                        _ => None,
                    };
                }
                self.apply_fonts(id);
                self.session_changed();
            }
            Action::Settings => self.open_settings(event_loop),
            Action::ReloadConfig => self.reload_config(event_loop, true),
            Action::ToggleFullscreen => {
                if let Some(window) = self.windows.get(&id) {
                    let full = window.window.fullscreen().is_some();
                    window.window.set_fullscreen((!full).then_some(winit::window::Fullscreen::Borderless(None)));
                }
            }
            Action::ToggleSecureInput => {
                self.config.secure_keyboard_entry = !self.config.secure_keyboard_entry;
                let value = self.config.secure_keyboard_entry;
                if let Err(error) = self.store_config(|root| {
                    root.insert("secure_keyboard_entry".to_string(), value.into());
                }) {
                    eprintln!("brisa: cannot save secure_keyboard_entry: {error}");
                }
                self.update_secure_input();
                self.refresh_menu_checks();
            }
            Action::CopyLastCommand => {
                let text = self
                    .windows
                    .get(&id)
                    .and_then(BrisaWindow::focused_pane)
                    .and_then(|pane| pane.shell.last_command().map(str::to_string));
                self.copy_text(text);
            }
            Action::SelectLastOutput => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane)
                    && let Some(block) = pane.shell.last_finished
                {
                    let pane_id = pane.id;
                    self.run_popup_command(event_loop, id, PopupCommand::SelectOutput(pane_id, block));
                }
            }
            Action::ImportTheme => self.import_theme(id),
            Action::About => {
                let language = self.language();
                let mut message: Vec<String> = vec![format!("{} {}", language.tr("Version"), update::current_version()), String::new()];
                message.extend(update::about_credits(language).lines().map(str::to_string));
                self.notice(id, language.tr("About Brisa").to_string(), message);
            }
            Action::NewSshTab => {
                let hosts = sources::ssh_hosts();
                let language = self.language();
                if hosts.is_empty() {
                    let (title, detail) =
                        (language.tr("No hosts in ~/.ssh/config"), language.tr("Add Host entries to ~/.ssh/config to see them here."));
                    self.notice(id, title.to_string(), vec![detail.to_string()]);
                } else if let Some(window) = self.windows.get_mut(&id) {
                    let items = hosts
                        .into_iter()
                        .map(|host| Item {
                            title: format!("SSH: {host}"),
                            detail: "~/.ssh/config".to_string(),
                            command: Command::Ssh(host),
                        })
                        .collect();
                    window.popup = None;
                    window.palette = Some(Palette::new(items));
                }
            }
            Action::RenameTab => self.start_rename(id),
            Action::ReopenTab => self.reopen_closed_tab(id),
            Action::ToggleQuickTerminal => self.toggle_quick_terminal(event_loop),
            Action::ToggleTabPosition => {
                let side = !self.config.tabs_on_side();
                self.config.tab_position = if side { "side" } else { "top" }.to_string();
                let value = self.config.tab_position.clone();
                if let Err(error) = self.store_config(|root| {
                    root.insert("tab_position".to_string(), value.into());
                }) {
                    eprintln!("brisa: cannot save tab_position: {error}");
                }
                self.refresh_themes();
            }
            Action::ScrollPageUp | Action::ScrollPageDown | Action::ScrollTop | Action::ScrollBottom => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    let scroll = match action {
                        Action::ScrollPageUp => Scroll::PageUp,
                        Action::ScrollPageDown => Scroll::PageDown,
                        Action::ScrollTop => Scroll::Top,
                        _ => Scroll::Bottom,
                    };
                    pane.session.term.lock().scroll(scroll);
                }
            }
            Action::PreviousPrompt | Action::NextPrompt => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    let mut term = pane.session.term.lock();
                    match blocks::prompt_target(&term, action == Action::PreviousPrompt) {
                        Some(line) => {
                            let target = (-line).max(0);
                            let current = term.display_offset() as i32;
                            term.scroll(Scroll::Delta(target - current));
                        }
                        None if action == Action::NextPrompt => term.scroll(Scroll::Bottom),
                        None => {}
                    }
                }
            }
            Action::CopyLastOutput => {
                let text = self.last_output(id);
                if !self.copy_text(text) {
                    crate::secure::beep();
                }
            }
            Action::OpenLastOutput => match self.last_output(id).map(|text| crate::output_file::write(&text, &hex_id())) {
                Some(Ok(path)) => opener::open_path(path, Some(1), None, self.config.editor.clone()),
                Some(Err(error)) => {
                    eprintln!("brisa: cannot write the output: {error}");
                    crate::secure::beep();
                }
                None => crate::secure::beep(),
            },
            Action::RerunLastCommand => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane) {
                    let clear = pane.session.kind.clear_line();
                    match (pane.shell.at_prompt, pane.shell.command_to_run_again(pane.session.kind)) {
                        (true, Some(command)) => {
                            pane.session.term.lock().scroll(Scroll::Bottom);
                            pane.session.write(format!("{clear}{command}\r").into_bytes());
                        }
                        _ => crate::secure::beep(),
                    }
                }
            }
        }
        if let Some(window) = self.windows.get(&id) {
            window.window.request_redraw();
        }
    }

    fn last_output(&self, id: WindowId) -> Option<String> {
        let pane = self.windows.get(&id).and_then(BrisaWindow::focused_pane)?;
        blocks::output_text(&pane.session.term.lock(), pane.shell.last_finished?)
    }

    pub(super) fn release_key(&mut self, id: WindowId, event: &KeyEvent) {
        let Some(targets) = self.held_keys.remove(&(id, event.physical_key)) else { return };
        let option_as_meta = self.config.option_as_meta;
        let Some(window) = self.windows.get_mut(&id) else { return };
        let chord = Chord::from_modifiers(&window.modifiers);
        let meta = input::alt_is_meta(&window.modifiers, option_as_meta);
        for pane_id in targets {
            let Some(pane) = window.panes.get_mut(&pane_id) else { continue };
            let mode = pane.session.term.lock().mode();
            if let Some(bytes) = input::encode_key(event, chord, meta, mode) {
                pane.session.write(bytes);
            }
        }
    }

    pub(super) fn keyboard(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: KeyEvent) {
        if event.state != ElementState::Pressed {
            self.release_key(id, &event);
            return;
        }
        let Some(chord) = self.windows.get(&id).map(|window| Chord::from_modifiers(&window.modifiers)) else { return };
        let keys_of_the_program = self.windows.get(&id).and_then(BrisaWindow::focused_pane).map_or(&[][..], Pane::keys_of_its_program);
        let bound = input::key_name(&event)
            .and_then(|key| keymap::chord_of(&key, chord))
            .and_then(|name| self.keymap.lookup(&name, keys_of_the_program).cloned());
        let Some(window) = self.windows.get_mut(&id) else { return };
        window.wake_cursor();
        if window.ime_composing {
            return;
        }
        let redraw = window.window.clone();

        if let Some((dialog, _)) = window.dialog.as_mut() {
            let step = match &event.logical_key {
                Key::Named(NamedKey::Enter) => {
                    let choice = dialog.default;
                    self.dialog_choice(event_loop, id, choice);
                    return;
                }
                Key::Named(NamedKey::Escape) => {
                    let choice = dialog.cancel;
                    self.dialog_choice(event_loop, id, choice);
                    return;
                }
                Key::Named(NamedKey::ArrowLeft) => -1,
                Key::Named(NamedKey::ArrowRight) => 1,
                Key::Named(NamedKey::Tab) if chord.shift => -1,
                Key::Named(NamedKey::Tab) => 1,
                _ => return,
            };
            dialog.highlight(step);
            window.access_dirty = true;
            redraw.request_redraw();
            return;
        }
        if window.popup.is_some() {
            let key = match &event.logical_key {
                Key::Named(NamedKey::ArrowUp) => Some(PopupKey::Up),
                Key::Named(NamedKey::ArrowDown) => Some(PopupKey::Down),
                Key::Named(NamedKey::ArrowLeft) => Some(PopupKey::Left),
                Key::Named(NamedKey::ArrowRight) => Some(PopupKey::Right),
                Key::Named(NamedKey::Enter | NamedKey::Space) => Some(PopupKey::Enter),
                Key::Named(NamedKey::Escape) => Some(PopupKey::Escape),
                _ => None,
            };
            let outcome = match (key, window.popup.as_mut()) {
                (Some(key), Some(popup)) => popup.handle(key),
                _ => PopupOutcome::Handled,
            };
            redraw.request_redraw();
            match outcome {
                PopupOutcome::Handled => {}
                PopupOutcome::Close => window.popup = None,
                PopupOutcome::Run(command) => {
                    window.popup = None;
                    self.run_popup_command(event_loop, id, command);
                }
            }
            return;
        }
        if let Some(rename) = window.renaming.as_mut() {
            redraw.request_redraw();
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => self.finish_rename(id, true),
                Key::Named(NamedKey::Escape) => self.finish_rename(id, false),
                Key::Named(NamedKey::Backspace) => rename.backspace(),
                Key::Named(NamedKey::Space) => rename.type_text(" "),
                Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight | NamedKey::End | NamedKey::Home) => rename.selected = false,
                Key::Named(_) => {}
                _ if chord.primary || chord.ctrl => {
                    let action = match &bound {
                        Some(KeyAction::App(action)) => Some(action.clone()),
                        _ => None,
                    };
                    if action == Some(Action::Paste) {
                        let pasted = self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()).unwrap_or_default();
                        if let Some(rename) = self.windows.get_mut(&id).and_then(|window| window.renaming.as_mut()) {
                            rename.type_text(&pasted);
                        }
                    } else if action == Some(Action::SelectAll) {
                        rename.selected = true;
                    }
                }
                _ => {
                    if let Some(typed) = input::text_of(&event) {
                        rename.type_text(&typed);
                    }
                }
            }
            return;
        }

        if bound == Some(KeyAction::App(Action::Paste)) && self.paste_into_field(id) {
            return;
        }
        let Some(window) = self.windows.get_mut(&id) else { return };
        if window.palette.is_some() {
            redraw.request_redraw();
            if let Some(key) = input::palette_key(&event, chord) {
                let outcome = window.palette.as_mut().map_or(PaletteOutcome::Close, |palette| palette.handle(key));
                match outcome {
                    PaletteOutcome::Handled => {}
                    PaletteOutcome::Close => window.palette = None,
                    PaletteOutcome::Run(command) => {
                        window.palette = None;
                        self.run_palette_command(event_loop, id, command);
                    }
                }
                return;
            }
            if bound.is_none() {
                return;
            }
            window.palette = None;
            if bound == Some(KeyAction::App(Action::CommandPalette)) {
                return;
            }
        }

        if let Some(pane) = window.focused_pane_mut() {
            if let Some(hints) = pane.hints.as_mut()
                && bound != Some(KeyAction::App(Action::QuickSelect))
            {
                redraw.request_redraw();
                if chord.primary || chord.ctrl || chord.alt {
                    pane.hints = None;
                } else {
                    let mut picked = None;
                    match &event.logical_key {
                        Key::Named(NamedKey::Escape) => pane.hints = None,
                        Key::Named(NamedKey::Backspace) => hints.backspace(),
                        Key::Named(_) => {}
                        _ => {
                            if let Some(typed) = input::text_of(&event).and_then(|text| text.chars().next()) {
                                match hints.type_char(typed) {
                                    crate::hints::Outcome::Picked(text) => {
                                        pane.hints = None;
                                        picked = Some((text, typed.is_uppercase()));
                                    }
                                    crate::hints::Outcome::Missed => crate::secure::beep(),
                                    crate::hints::Outcome::Pending => {}
                                }
                            }
                        }
                    }
                    if let Some((text, paste)) = picked {
                        self.copy_text(Some(text.clone()));
                        if paste {
                            self.paste(id, Some(text));
                        }
                    }
                    return;
                }
            }
            let Some(window) = self.windows.get_mut(&id) else { return };
            let Some(pane) = window.focused_pane_mut() else { return };
            if let Some(search) = pane.search.as_mut().filter(|search| search.editing)
                && !chord.primary
                && !(chord.ctrl && chord.shift)
            {
                redraw.request_redraw();
                let mut term = pane.session.term.lock();
                let toggle = match input::key_name(&event) {
                    Some(input::KeyName::Char(name)) if chord.alt && !chord.ctrl => match name.as_str() {
                        "c" => Some(search::Toggle::MatchCase),
                        "r" => Some(search::Toggle::Regex),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(toggle) = toggle {
                    search.toggle(&term, toggle);
                    self.search_options = search.options;
                    if let Some(found) = search.current.clone() {
                        term.scroll_to(*found.start());
                    }
                    return;
                }
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        drop(term);
                        pane.search = None;
                        return;
                    }
                    Key::Named(NamedKey::Enter) => search.step(&term, !chord.shift),
                    Key::Named(NamedKey::Backspace) => {
                        let mut query = search.query.clone();
                        query.pop();
                        search.set_query(&term, query);
                    }
                    Key::Named(NamedKey::Space) => {
                        let query = format!("{} ", search.query);
                        search.set_query(&term, query);
                    }
                    Key::Named(_) => return,
                    _ => match input::text_of(&event).filter(|_| !chord.ctrl) {
                        Some(text) => {
                            let query = format!("{}{text}", search.query);
                            search.set_query(&term, query);
                        }
                        None => return,
                    },
                }
                if let Some(found) = search.current.clone() {
                    term.scroll_to(*found.start());
                }
                return;
            }
            if pane.menu.is_some() {
                let Some(key) = input::menu_key(&event, chord) else { return };
                let outcome = pane.menu.as_mut().map_or(MenuOutcome::Cancel, |menu| menu.handle(key));
                redraw.request_redraw();
                match &outcome {
                    MenuOutcome::Handled => return,
                    MenuOutcome::Accept { drill, .. } => {
                        if let Some(answer) = outcome.answer() {
                            pane.answer_menu(&answer, *drill);
                        }
                        return;
                    }
                    MenuOutcome::Cancel => {
                        pane.answer_menu("x", false);
                        return;
                    }
                    MenuOutcome::CancelAndForward => pane.answer_menu("x", false),
                }
            }
        }

        if let Some(bound) = bound {
            self.run_key_action(event_loop, id, bound);
            return;
        }
        let completion_menu = self.config.completion_menu;
        let option_as_meta = self.config.option_as_meta;
        let Some(window) = self.windows.get_mut(&id) else { return };
        let broadcast = window.active_tab().is_some_and(|tab| tab.broadcast);
        let meta = input::alt_is_meta(&window.modifiers, option_as_meta);
        let Some(pane) = window.focused_pane_mut() else { return };
        let tab_key = matches!(event.logical_key, Key::Named(NamedKey::Tab)) && chord == Chord::default();
        if tab_key
            && completion_menu
            && !broadcast
            && pane.menu.is_none()
            && pane.request_menu(EditorRequest::CompletionMenu, random_text(8))
        {
            return;
        }
        let history_key =
            input::key_name(&event) == Some(input::KeyName::Char("r".to_string())) && chord == Chord { ctrl: true, ..Chord::default() };
        if history_key && !broadcast && pane.menu.is_none() && pane.request_menu(EditorRequest::HistoryMenu, random_text(8)) {
            return;
        }
        let accept_key = matches!(event.logical_key, Key::Named(NamedKey::ArrowRight | NamedKey::End)) && chord == Chord::default();
        if accept_key && !broadcast {
            let history = self.suggestion_history.as_ref().filter(|(file, _)| *file == pane.shell.history_file);
            if let Some((_, _, rest)) = history.and_then(|(_, history)| pane.suggestion(history)) {
                pane.session.write(rest.into_bytes());
                return;
            }
        }
        let mode = pane.session.term.lock().mode();
        let Some(bytes) = input::encode_key(&event, chord, meta, mode) else { return };
        if mode.kitty_flags & Mode::KITTY_EVENT_TYPES != 0 {
            let targets = Self::input_targets(window);
            self.held_keys.insert((id, event.physical_key), targets);
        }
        self.write_input(id, bytes);
    }

    pub(super) fn type_text(&mut self, id: WindowId, text: String) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        window.window.request_redraw();
        if window.dialog.is_some() || window.popup.is_some() {
            return;
        }
        if let Some(rename) = window.renaming.as_mut() {
            rename.type_text(&text);
            return;
        }
        if let Some(palette) = window.palette.as_mut() {
            palette.handle(palette::Key::Text(text));
            return;
        }
        if let Some(pane) = window.focused_pane_mut()
            && let Some(search) = pane.search.as_mut().filter(|search| search.editing)
        {
            let mut term = pane.session.term.lock();
            let query = format!("{}{text}", search.query);
            search.set_query(&term, query);
            if let Some(found) = search.current.clone() {
                term.scroll_to(*found.start());
            }
            return;
        }
        self.write_input(id, text.into_bytes());
    }

    pub(super) fn run_key_action(&mut self, event_loop: &ActiveEventLoop, id: WindowId, bound: KeyAction) {
        match bound {
            KeyAction::App(action) => self.perform(event_loop, id, action),
            KeyAction::Send(bytes) => self.write_input(id, bytes),
            KeyAction::Shell(bytes) => {
                if let Some(pane) = self.windows.get(&id).and_then(BrisaWindow::focused_pane)
                    && pane.session.zsh
                    && pane.shell.at_prompt
                {
                    pane.session.write(bytes);
                }
            }
            KeyAction::Snippet(name) => {
                let snippet = self.config.snippets.iter().find(|snippet| snippet.name == name).cloned();
                if let Some(snippet) = snippet {
                    self.run_palette_command(event_loop, id, Command::Snippet { command: snippet.command, run: snippet.run });
                }
            }
        }
    }

    pub(super) fn link_chord(chord: Chord) -> bool {
        let wanted =
            if cfg!(target_os = "macos") { Chord { primary: true, ..Chord::default() } } else { Chord { ctrl: true, ..Chord::default() } };
        chord == wanted
    }
}
