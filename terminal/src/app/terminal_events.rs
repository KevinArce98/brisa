use super::*;

use crate::program_status::{Change, State};

const CLIPBOARD_WRITE_LIMIT: usize = 1024 * 1024;
const NOTIFICATION_INTERVAL: Duration = Duration::from_secs(3);

impl App {
    pub(super) fn terminal_event(&mut self, event_loop: &ActiveEventLoop, pane_id: PaneId, event: TermEvent) {
        let clipboard_read = self.config.clipboard_read;
        let bell_style = self.config.bell.clone();
        match event {
            TermEvent::ClipboardStore(text) => {
                let window_focused = self.owners.get(&pane_id).and_then(|id| self.windows.get(id)).is_some_and(|window| window.focused);
                if self.config.clipboard_write && window_focused && text.len() <= CLIPBOARD_WRITE_LIMIT {
                    self.copy_text(Some(text));
                }
                return;
            }
            TermEvent::ClipboardLoad(reply) => {
                let text = if clipboard_read {
                    self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()).unwrap_or_default()
                } else {
                    String::new()
                };
                if let Some(pane) = self.pane(pane_id) {
                    pane.session.write(reply.answer(text).into_bytes());
                }
                return;
            }
            TermEvent::Exit => {
                self.close_pane(event_loop, pane_id);
                return;
            }
            _ => {}
        }
        let Some(window_id) = self.owners.get(&pane_id).copied() else { return };
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        let visible = Self::pane_visible(window, pane_id);
        let focused_here = window.focused && window.focused_id() == Some(pane_id);
        let is_focused_pane = window.focused_id() == Some(pane_id);
        let window_focused = window.focused;
        let theme = window.theme.clone();
        let handle = window.window.clone();
        let Some(pane) = window.panes.get_mut(&pane_id) else { return };
        match event {
            TermEvent::Wakeup | TermEvent::CursorBlinkingChange => {
                pane.unsaved_text = true;
                if visible {
                    handle.request_redraw();
                    window.access_dirty = true;
                }
                self.text_changed();
            }
            TermEvent::Title(title) => {
                pane.title = title;
                if is_focused_pane {
                    window.update_title();
                }
                handle.request_redraw();
            }
            TermEvent::ResetTitle => {
                pane.title.clear();
                if is_focused_pane {
                    window.update_title();
                }
            }
            TermEvent::PtyWrite(text) => pane.session.write(text.into_bytes()),
            TermEvent::ColorRequest(index, reply) => {
                let colors = pane.session.term.lock().palette();
                let color = frame::indexed_color(index, &colors, &theme);
                let answer = reply.answer(emulator::Rgb { r: color.r, g: color.g, b: color.b });
                pane.session.write(answer.into_bytes());
            }
            TermEvent::TextAreaSizeRequest(reply) => {
                let answer = reply.answer(pane.session.size);
                pane.session.write(answer.into_bytes());
            }
            TermEvent::Bell => {
                if matches!(bell_style.as_str(), "sound" | "both") {
                    crate::secure::beep();
                }
                if matches!(bell_style.as_str(), "visual" | "both") && visible {
                    pane.flash_until = Some(Instant::now() + BELL_FLASH);
                    handle.request_redraw();
                }
                if !focused_here {
                    pane.bell = true;
                    handle.request_redraw();
                }
                if !window_focused {
                    handle.request_user_attention(Some(UserAttentionType::Informational));
                }
            }
            _ => {}
        }
    }

    pub(super) fn notify(&mut self, title: &str, body: &str, pane: Option<PaneId>) {
        if !self.notifications_ready {
            let proxy = std::sync::Mutex::new(self.proxy.clone());
            notify::prepare(Box::new(move |pane| {
                if let Ok(proxy) = proxy.lock() {
                    let _ = proxy.send_event(UserEvent::FocusPane(pane));
                }
            }));
            self.notifications_ready = true;
        }
        let now = Instant::now();
        // Each pane has its own limit, so one that notifies all the time cannot hide the rest.
        self.last_notifications.retain(|_, last| now.duration_since(*last) < NOTIFICATION_INTERVAL);
        if self.last_notifications.contains_key(&pane) {
            return;
        }
        self.last_notifications.insert(pane, now);
        let title = if title.trim().is_empty() { "Brisa" } else { title };
        notify::show(&notify::clean(title, 80), &notify::clean(body, 240), pane);
    }

    pub(super) fn shell_events(&mut self, event_loop: &ActiveEventLoop, pane_id: PaneId, events: Vec<ShellEvent>) {
        let Some(window_id) = self.owners.get(&pane_id).copied() else { return };
        let notify_after = self.config.notify_after_seconds;
        let program_notifications = self.config.program_notifications;
        let language = self.language();
        let mut requests = Vec::new();
        let mut notifications = Vec::new();
        let mut directory_changed = false;
        let mut history_changed = false;
        let mut announcement = None;
        {
            let Some(window) = self.windows.get_mut(&window_id) else { return };
            let visible = Self::pane_visible(window, pane_id);
            let watched = window.focused && visible;
            let window_focused = window.focused;
            let handle = window.window.clone();
            let Some(pane) = window.panes.get_mut(&pane_id) else { return };
            for event in events {
                match event {
                    ShellEvent::Request(request) => requests.push(request),
                    ShellEvent::Menu { token, items } => {
                        match menu::arrival(pane.menu_token.as_deref(), pane.menu.is_some(), &token, &items) {
                            menu::Arrival::Ignore => {}
                            menu::Arrival::Cancel => pane.answer_menu("x", false),
                            menu::Arrival::Open(candidates) => pane.menu = Some(Menu::new(candidates)),
                        }
                    }
                    ShellEvent::Region(active) => pane.region_active = active,
                    ShellEvent::Reply(bytes) => pane.session.write(bytes),
                    ShellEvent::ImagesChanged => {}
                    ShellEvent::Directory(directory) => {
                        if !directory.is_dir() {
                            continue;
                        }
                        pane.directory = Some(directory);
                        directory_changed = true;
                        if self.session_due.is_none() {
                            self.session_due = Some(Instant::now() + SESSION_DELAY);
                        }
                    }
                    ShellEvent::Notify { title, body } => {
                        if program_notifications && !watched {
                            notifications.push((title.unwrap_or_else(|| pane.label()), body));
                        }
                    }
                    ShellEvent::Progress(progress) => {
                        pane.progress = progress.map(|progress| (progress, Instant::now() + PROGRESS_TIMEOUT));
                    }
                    ShellEvent::Status(change) => {
                        if let Change::Report { record, .. } = &change
                            && matches!(record.state, State::Done | State::Error)
                        {
                            pane.status_unseen = !watched;
                        }
                        let Some(waiting) = pane.status.apply(change) else { continue };
                        let what = waiting.describe(language).unwrap_or_default();
                        let who = waiting.title.or(waiting.app).map(|who| format!("{who} · ")).unwrap_or_default();
                        let why = waiting.message.map(|message| format!(": {message}")).unwrap_or_default();
                        let text = format!("{who}{what}{why}");
                        if program_notifications && !watched {
                            notifications.push((pane.label(), text.clone()));
                            if !window_focused {
                                handle.request_user_attention(Some(UserAttentionType::Informational));
                            }
                        }
                        announcement = Some(text);
                    }
                    event => {
                        let at_prompt = event == ShellEvent::AtPrompt;
                        let finished = match &event {
                            ShellEvent::CommandFinished { block, status, .. } => Some((*block, *status)),
                            _ => None,
                        };
                        if let ShellEvent::CommandStarted { .. } = event {
                            pane.menu = None;
                            pane.menu_token = None;
                            pane.region_active = false;
                        }
                        if at_prompt {
                            pane.session.term.lock().reset_cursor_style();
                        }
                        let seconds = pane.shell.apply(event);
                        if at_prompt {
                            pane.send_pending_command();
                        }
                        if let Some((block, status)) = finished {
                            history_changed = true;
                            pane.progress = None;
                            if is_failure(status) && !visible {
                                pane.failed_unseen = true;
                            }
                            let output = blocks::output_text(&pane.session.term.lock(), block);
                            let last = output.as_deref().and_then(|text| text.lines().rev().find(|line| !line.trim().is_empty()));
                            announcement = Some(crate::access::announcement(language, status, is_failure(status), last));
                        }
                        if let (Some(seconds), Some((block, status))) = (seconds, finished)
                            && !watched
                            && notify_after > 0
                            && seconds >= notify_after
                        {
                            let command =
                                pane.shell.blocks.get(&block).and_then(|block| block.command.clone()).unwrap_or_else(|| pane.label());
                            let title = if is_failure(status) {
                                language.tr_with("Command failed (code {status})", &[("status", &status)])
                            } else {
                                language.tr("Command finished").to_string()
                            };
                            notifications.push((title, format!("{command} · {}", notify::duration(seconds))));
                            if !window_focused {
                                handle.request_user_attention(Some(UserAttentionType::Informational));
                            }
                        }
                    }
                }
            }
            handle.request_redraw();
        }
        if let Some(window) = self.windows.get_mut(&window_id) {
            window.update_title();
            if let Some(text) = announcement {
                window.announcement = text;
                window.access_dirty = true;
            }
        }
        if directory_changed {
            self.auto_profile(window_id, pane_id);
        }
        if history_changed {
            self.suggestion_history = None;
        }
        self.update_dock_progress();
        for (title, body) in notifications {
            self.notify(&title, &body, Some(pane_id));
        }
        for request in requests {
            self.handle_request(event_loop, window_id, request);
        }
    }

    pub(super) fn handle_request(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, request: Request) {
        let directory = Some(PathBuf::from(&request.directory)).filter(|directory| directory.is_dir());
        let command = Some(request.command).filter(|command| !command.is_empty());
        if command.is_some() {
            if !crate::requests::ACTIONS.contains(&request.action.as_str()) {
                return;
            }
            let request = crate::requests::OpenRequest { action: request.action, directory, command, trusted: false };
            self.confirm_run(event_loop, Some(window_id), request, "A program in this terminal wants to run:");
            return;
        }
        self.dispatch_request(event_loop, window_id, &request.action, directory, command);
    }

    pub(super) fn dispatch_request(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        action: &str,
        directory: Option<PathBuf>,
        command: Option<String>,
    ) {
        let quick = self.windows.get(&window_id).is_some_and(|window| window.quick);
        match action {
            "new-window" => self.open_window(event_loop, directory, command),
            "new-tab" | "run" if quick => self.open_window(event_loop, directory, command),
            "new-tab" | "run" => {
                self.new_tab(window_id, directory, command);
            }
            "split-right" => self.split(window_id, Axis::Horizontal, directory, command),
            "split-down" => self.split(window_id, Axis::Vertical, directory, command),
            _ => {}
        }
    }
}
