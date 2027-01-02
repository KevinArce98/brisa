use super::*;

impl App {
    pub(super) fn tab_bar_click(&mut self, event_loop: &ActiveEventLoop, id: WindowId, button: WinitButton, hit: TabHit) {
        match (button, hit) {
            (WinitButton::Left, TabHit::Tab(index)) => {
                if let Some(window) = self.windows.get_mut(&id) {
                    let start = (window.cursor.x as f32, window.cursor.y as f32);
                    window.tab_drag = Some(window::TabDrag { index, start, moving: false });
                }
                let now = Instant::now();
                let repeated = self
                    .windows
                    .get(&id)
                    .and_then(|window| window.tab_click)
                    .is_some_and(|(time, last)| last == index && now.duration_since(time) < MULTI_CLICK);
                if let Some(window) = self.windows.get_mut(&id) {
                    window.tab_click = (!repeated).then_some((now, index));
                }
                self.select_tab(id, index);
                if repeated {
                    self.start_rename(id);
                }
            }
            (WinitButton::Left, TabHit::Empty) => {
                if let Some(window) = self.windows.get(&id) {
                    let _ = window.window.drag_window();
                }
            }
            (WinitButton::Right, TabHit::Tab(index) | TabHit::Close(index)) => {
                let entries = self.tab_menu(id, index);
                self.open_popup(id, entries);
            }
            (WinitButton::Left, TabHit::Close(index)) => self.request_close(event_loop, id, Closing::Tab(index)),
            (WinitButton::Middle, TabHit::Tab(index) | TabHit::Close(index)) => self.request_close(event_loop, id, Closing::Tab(index)),
            (WinitButton::Left, TabHit::NewTab) => self.perform(event_loop, id, Action::NewTab),
            (WinitButton::Left, TabHit::Menu) => self.open_window_menu(id),
            _ => {}
        }
    }

    pub(super) fn menu_click(window: &mut BrisaWindow, x: f32, y: f32) -> bool {
        let Some(geometry) = window.menu_geometry.as_ref() else { return false };
        let inside = geometry.rect.contains(x, y);
        let row = ((y - geometry.first_row_y) / window.cell.height).floor();
        let row = (row >= 0.0 && (row as usize) < geometry.rows).then_some(row as usize);
        let pane_id = geometry.pane;
        let Some(pane) = window.panes.get_mut(&pane_id) else { return false };
        let outcome = match (inside, row) {
            (true, Some(row)) => pane.menu.as_mut().and_then(|menu| menu.select_visible_row(row)),
            (true, None) => None,
            (false, _) => Some(MenuOutcome::Cancel),
        };
        if let Some(answer) = outcome.as_ref().and_then(MenuOutcome::answer) {
            pane.answer_menu(&answer, false);
        }
        window.window.request_redraw();
        inside
    }

    fn scroll_to_pointer(window: &BrisaWindow, pane_id: PaneId, y: f32) {
        let Some(pane) = window.panes.get(&pane_id) else { return };
        let track = crate::scrollbar::track(pane.rect, window.scale());
        let mut term = pane.session.term.lock();
        let view = crate::scrollbar::View::of(&term);
        let target = view.offset_at(track, y);
        if target != view.offset {
            term.scroll(Scroll::Delta(target as i32 - view.offset as i32));
            window.window.request_redraw();
        }
    }

    pub(super) fn mouse_button(&mut self, event_loop: &ActiveEventLoop, id: WindowId, state: ElementState, button: WinitButton) {
        let pressed = state == ElementState::Pressed;
        let Some(window) = self.windows.get_mut(&id) else { return };
        let (x, y) = (window.cursor.x as f32, window.cursor.y as f32);
        if window.dialog.is_some() {
            if pressed {
                let choice = window.dialog_buttons.iter().find(|(area, _)| area.contains(x, y)).map(|(_, index)| *index);
                if let Some(choice) = choice {
                    self.dialog_choice(event_loop, id, choice);
                }
            }
            return;
        }
        if window.popup.is_some() {
            if !pressed {
                return;
            }
            let hit =
                window.popup_geometry.as_ref().map(|geometry| (window::popup_contains(geometry, x, y), window::popup_hit(geometry, x, y)));
            window.window.request_redraw();
            match hit {
                Some((_, Some((depth, index, swatch)))) => {
                    let outcome = window.popup.as_mut().map(|popup| popup.press(depth, index, swatch));
                    if let Some(PopupOutcome::Run(command)) = outcome {
                        window.popup = None;
                        self.run_popup_command(event_loop, id, command);
                    }
                }
                Some((true, None)) => {}
                _ => window.popup = None,
            }
            return;
        }
        if pressed && window.renaming.is_some() {
            let editing_slot = window.renaming.as_ref().and_then(|rename| window.tab_bar()?.tabs.get(rename.index).map(|slot| slot.rect));
            if editing_slot.is_some_and(|slot| slot.contains(x, y)) {
                return;
            }
            self.finish_rename(id, true);
        }
        let Some(window) = self.windows.get_mut(&id) else { return };
        if !pressed && window.tab_drag.take().is_some_and(|drag| drag.moving) {
            self.session_changed();
            return;
        }
        if !pressed && window.resizing_sidebar {
            window.resizing_sidebar = false;
            let width = window.sidebar_points;
            self.config.tab_sidebar_width = width;
            if let Err(error) = self.store_config(|root| {
                root.insert("tab_sidebar_width".to_string(), serde_json::json!(width));
            }) {
                eprintln!("brisa: cannot save tab_sidebar_width: {error}");
            }
            self.refresh_themes();
            return;
        }
        if !pressed && let Some((start_x, start_y, link)) = window.link_press.take() {
            let moved = (x - start_x).hypot(y - start_y);
            if moved < 3.0 * window.scale() {
                self.open_target(id, link.target);
            }
            return;
        }
        if pressed && let Some(banner) = window.banner_geometry.as_ref().filter(|banner| banner.rect.contains(x, y)) {
            let hit = banner.buttons.iter().find(|(area, _)| area.contains(x, y)).map(|(_, hit)| *hit);
            if let Some(hit) = hit.filter(|_| button == WinitButton::Left) {
                self.banner_click(event_loop, id, hit);
            }
            return;
        }
        let chord = Chord::from_modifiers(&window.modifiers);

        if pressed && window.palette.is_some() {
            let command = window.palette_geometry.as_ref().and_then(|geometry| {
                if !geometry.rect.contains(x, y) {
                    return None;
                }
                let row = ((y - geometry.first_row_y) / geometry.row_height).floor();
                (row >= 0.0 && (row as usize) < geometry.rows).then_some(row as usize)
            });
            let inside = window.palette_geometry.as_ref().is_some_and(|geometry| geometry.rect.contains(x, y));
            let command = command.and_then(|row| window.palette.as_ref()?.run_visible_row(row));
            if !inside || command.is_some() {
                window.palette = None;
            }
            window.window.request_redraw();
            if let Some(command) = command {
                self.run_palette_command(event_loop, id, command);
            }
            return;
        }
        if pressed {
            if let Some(bar) = window.tab_bar()
                && window.tabs_on_side
                && button == WinitButton::Left
                && tabbar::sidebar_handle(&bar, window.scale()).contains(x, y)
            {
                window.resizing_sidebar = true;
                return;
            }
            if let Some(hit) = window.tab_bar().and_then(|bar| tabbar::hit(&bar, x, y)) {
                self.tab_bar_click(event_loop, id, button, hit);
                return;
            }
            if button == WinitButton::Left
                && let Some(divider) = window.divider_at(x, y)
            {
                window.dragging = Some(divider);
                return;
            }
            if button == WinitButton::Left
                && let Some(pane_id) = window.scrollbar_at(x, y)
            {
                window.scrolling = Some(pane_id);
                Self::scroll_to_pointer(window, pane_id, y);
                return;
            }
            if Self::menu_click(window, x, y) {
                return;
            }
            let Some(pane_id) = window.pane_at(x, y) else { return };
            if let Some(pane) = window.panes.get_mut(&pane_id)
                && pane.hints.take().is_some()
            {
                window.window.request_redraw();
                return;
            }
            if button == WinitButton::Left
                && let Some((pane_id, prompt)) = Self::header_at(window, x, y)
            {
                if let Some(pane) = window.panes.get(&pane_id) {
                    let mut term = pane.session.term.lock();
                    let current = term.display_offset() as i32;
                    term.scroll(Scroll::Delta((-prompt).max(0) - current));
                }
                window.window.request_redraw();
                return;
            }
            if button == WinitButton::Left
                && Self::link_chord(chord)
                && let Some(link) = Self::link_at(window, x, y)
            {
                window.link_press = Some((x, y, link));
                return;
            }
            if button == WinitButton::Right {
                let reporting = window.panes.get(&pane_id).is_some_and(|pane| pane.session.term.lock().mode().mouse_reporting());
                if !reporting || chord.shift {
                    self.focus_pane(id, pane_id);
                    let entries = self.pane_menu(id, pane_id);
                    self.open_popup(id, entries);
                    return;
                }
            }
            let was_focused = window.focused && window.focused_id() == Some(pane_id);
            let on_search_bar = window
                .panes
                .get(&pane_id)
                .filter(|pane| pane.search.is_some())
                .is_some_and(|pane| window::search_bar_rect(window, pane).contains(x, y));
            let toggle = window
                .panes
                .get(&pane_id)
                .filter(|_| on_search_bar)
                .and_then(|pane| window::search_toggles(window, pane).into_iter().find(|(area, _)| area.contains(x, y)))
                .map(|(_, toggle)| toggle);
            if let Some(pane) = window.panes.get_mut(&pane_id)
                && let Some(search) = pane.search.as_mut()
            {
                search.editing = on_search_bar;
                if let Some(toggle) = toggle {
                    let mut term = pane.session.term.lock();
                    search.toggle(&term, toggle);
                    self.search_options = search.options;
                    if let Some(found) = search.current.clone() {
                        term.scroll_to(*found.start());
                    }
                }
            }
            if on_search_bar {
                self.focus_pane(id, pane_id);
                if let Some(window) = self.windows.get(&id) {
                    window.window.request_redraw();
                }
                return;
            }
            window.captured = Some(pane_id);
            self.focus_pane(id, pane_id);
            if let Some(pane) = self.windows.get_mut(&id).and_then(|window| window.panes.get_mut(&pane_id)) {
                pane.mouse.focused_on_press = was_focused;
            }
        } else if window.dragging.take().is_some() || window.scrolling.take().is_some() {
            return;
        }

        let copy_on_select = self.config.copy_on_select;
        let click_moves_cursor = self.config.click_moves_cursor;
        let Some(window) = self.windows.get_mut(&id) else { return };
        let Some(pane_id) = window.captured else { return };
        if !pressed {
            window.captured = None;
        }
        let padding = window.padding();
        let redraw = window.window.clone();
        let Some(pane) = window.panes.get_mut(&pane_id) else { return };
        let (line, column, side) = pane.cell_at(x as f64, y as f64, padding);
        let caret = column + usize::from(side == Side::Right);
        let mode = pane.session.term.lock().mode();
        let reporting = mode.mouse_reporting() && !chord.shift;
        let mapped = match button {
            WinitButton::Left => Some(MouseButton::Left),
            WinitButton::Middle => Some(MouseButton::Middle),
            WinitButton::Right => Some(MouseButton::Right),
            _ => None,
        };
        if reporting {
            if let Some(mapped) = mapped {
                pane.mouse.reported_button = pressed.then_some(mapped);
                if let Some(bytes) = input::mouse_report(mapped, pressed, false, column, line, chord, mode) {
                    pane.session.write(bytes);
                }
            }
            return;
        }
        if mapped != Some(MouseButton::Left) {
            return;
        }
        redraw.request_redraw();

        if pressed {
            let has_selection = pane.session.term.lock().has_selection();
            if chord.shift {
                if (pane.region_active || !has_selection) && pane.shell_edit('e', (line, caret), (line, caret)) {
                    return;
                }
                let mut term = pane.session.term.lock();
                let point = term.point_at(line, column);
                term.extend_selection(point, side);
                return;
            }
            let now = Instant::now();
            let repeated = pane.mouse.last_click.is_some_and(|(time, last_line, last_column)| {
                now.duration_since(time) < MULTI_CLICK && last_line == line && last_column == column
            });
            pane.mouse.clicks = if repeated { pane.mouse.clicks % 3 + 1 } else { 1 };
            pane.mouse.last_click = Some((now, line, column));
            pane.mouse.press = Some((line, column));
            pane.mouse.dragged = false;
            let kind = match pane.mouse.clicks {
                2 => SelectionKind::Word,
                3 => SelectionKind::Lines,
                _ => SelectionKind::Simple,
            };
            let word = {
                let mut term = pane.session.term.lock();
                let point = term.point_at(line, column);
                term.select(kind, point, side);
                blocks::word_range(&term, line, column)
            };
            pane.mouse.selecting = true;
            match pane.mouse.clicks {
                2 => {
                    if let Some((row, first, end)) = word {
                        pane.shell_edit('r', (row, first), (row, end));
                    }
                }
                3 => {
                    pane.shell_edit('l', (line, column), (line, column));
                }
                _ => {}
            }
            return;
        }

        pane.mouse.selecting = false;
        let has_selection = {
            let mut term = pane.session.term.lock();
            let has_selection = term.has_selection();
            if !has_selection {
                term.clear_selection();
            }
            has_selection
        };
        if let Some(start) = pane.mouse.press.take() {
            let plain = chord == Chord::default();
            if pane.mouse.dragged && plain && has_selection {
                let end = column + usize::from(side == Side::Right);
                pane.shell_edit('r', start, (line, end));
            } else if !pane.mouse.dragged
                && plain
                && pane.mouse.clicks == 1
                && click_moves_cursor
                && pane.mouse.focused_on_press
                && (!has_selection || pane.region_active)
            {
                pane.shell_edit('p', (line, caret), (line, caret));
            }
        }
        if copy_on_select && has_selection {
            let text = pane.session.term.lock().selection_text();
            self.copy_text(text);
        }
    }

    pub(super) fn mouse_moved(&mut self, id: WindowId, position: PhysicalPosition<f64>) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        let was_in_bar = window.tab_bar().is_some_and(|bar| bar.rect.contains(window.cursor.x as f32, window.cursor.y as f32));
        window.cursor = position;
        let (x, y) = (position.x as f32, position.y as f32);
        if let Some(divider) = window.dragging.clone() {
            let ratio = match divider.axis {
                Axis::Horizontal => (x - divider.area.x) / divider.area.width.max(1.0),
                Axis::Vertical => (y - divider.area.y) / divider.area.height.max(1.0),
            };
            if let Some(tab) = window.active_tab_mut() {
                tab.root.set_ratio(&divider.path, ratio);
            }
            window.relayout();
            return;
        }
        if let Some(pane_id) = window.scrolling {
            Self::scroll_to_pointer(window, pane_id, y);
            return;
        }
        if window.resizing_sidebar {
            window.sidebar_points = (x / window.scale()).clamp(140.0, 420.0).round();
            window.relayout();
            return;
        }
        if let Some(mut drag) = window.tab_drag {
            let threshold = 5.0 * window.scale();
            if !drag.moving && (x - drag.start.0).hypot(y - drag.start.1) > threshold {
                drag.moving = true;
                window.renaming = None;
            }
            if drag.moving {
                let along = |rect: &crate::layout::Rect| {
                    if window.tabs_on_side { (y, rect.y + rect.height / 2.0) } else { (x, rect.x + rect.width / 2.0) }
                };
                let target = window.tab_bar().and_then(|bar| {
                    let slots = bar.tabs;
                    let index = drag.index;
                    let shown = |slot: usize| (bar.first..bar.first + bar.visible).contains(&slot);
                    if index + 1 < slots.len() && shown(index + 1) {
                        let (pointer, middle) = along(&slots[index + 1].rect);
                        if pointer > middle {
                            return Some(index + 1);
                        }
                    }
                    if index > 0 && shown(index - 1) {
                        let (pointer, middle) = along(&slots[index - 1].rect);
                        if pointer < middle {
                            return Some(index - 1);
                        }
                    }
                    None
                });
                window.tab_drag = Some(drag);
                if let Some(target) = target {
                    if let Some(window) = self.windows.get_mut(&id) {
                        window.tab_drag = Some(window::TabDrag { index: target, ..drag });
                    }
                    self.move_tab(id, drag.index, target as isize - drag.index as isize);
                }
                return;
            }
            window.tab_drag = Some(drag);
        }
        if window.popup.is_some() || window.dialog.is_some() {
            let hit = window.popup_geometry.as_ref().and_then(|geometry| window::popup_hit(geometry, x, y));
            if let (Some(popup), Some((depth, index, swatch))) = (window.popup.as_mut(), hit) {
                popup.point(depth, index, swatch);
            }
            window.window.set_cursor(CursorIcon::Default);
            window.window.request_redraw();
            return;
        }
        let in_bar = window.tab_bar().is_some_and(|bar| bar.rect.contains(x, y));
        window.window.set_cursor(Self::pointer_icon(window, x, y));
        if in_bar || was_in_bar {
            window.window.request_redraw();
        }
        if window.link.is_some() || Self::link_chord(Chord::from_modifiers(&window.modifiers)) {
            self.update_link_hover(id);
        }
        let Some(window) = self.windows.get_mut(&id) else { return };
        let Some(pane_id) = window.captured.or_else(|| window.pane_at(x, y).filter(|_| !Self::over_banner(window, x, y))) else {
            return;
        };
        let padding = window.padding();
        let chord = Chord::from_modifiers(&window.modifiers);
        let redraw = window.window.clone();
        let Some(pane) = window.panes.get_mut(&pane_id) else { return };
        let (line, column, side) = pane.cell_at(position.x, position.y, padding);
        if pane.mouse.selecting {
            if pane.mouse.press != Some((line, column)) {
                pane.mouse.dragged = true;
            }
            let mut term = pane.session.term.lock();
            let point = term.point_at(line, column);
            term.extend_selection(point, side);
            redraw.request_redraw();
            return;
        }
        let mode = pane.session.term.lock().mode();
        let motion_wanted = match pane.mouse.reported_button {
            Some(_) => mode.mouse_drag || mode.mouse_motion,
            None => mode.mouse_motion,
        };
        if motion_wanted && !chord.shift {
            let button = pane.mouse.reported_button.unwrap_or(MouseButton::Left);
            if let Some(mut bytes) = input::mouse_report(button, true, true, column, line, chord, mode) {
                if pane.mouse.reported_button.is_none() {
                    bytes = report_without_button(&bytes, mode);
                }
                pane.session.write(bytes);
            }
        }
    }

    pub(super) fn mouse_wheel(&mut self, id: WindowId, delta: MouseScrollDelta) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        let (x, y) = (window.cursor.x as f32, window.cursor.y as f32);
        if let Some(bar) = window.tab_bar().filter(|bar| bar.rect.contains(x, y)) {
            let amount = match delta {
                MouseScrollDelta::LineDelta(horizontal, vertical) => {
                    if vertical.abs() >= horizontal.abs() {
                        vertical
                    } else {
                        horizontal
                    }
                }
                MouseScrollDelta::PixelDelta(position) => {
                    (if position.y.abs() >= position.x.abs() { position.y } else { position.x } / 20.0) as f32
                }
            };
            let step = if amount > 0.0 {
                -1
            } else if amount < 0.0 {
                1
            } else {
                0
            };
            let limit = window.tabs.len().saturating_sub(bar.visible);
            window.tab_first = (bar.first as isize + step).clamp(0, limit as isize) as usize;
            window.window.request_redraw();
            return;
        }
        if Self::over_banner(window, x, y) {
            return;
        }
        let Some(pane_id) = window.pane_at(x, y) else { return };
        let padding = window.padding();
        let chord = Chord::from_modifiers(&window.modifiers);
        let redraw = window.window.clone();
        let Some(pane) = window.panes.get_mut(&pane_id) else { return };
        let cell = pane.cell;
        let mode = pane.session.term.lock().mode();
        let reporting = mode.mouse_reporting() && !chord.shift;
        // Programs that read the mouse scroll several lines for each report.
        let lines_per_notch = if reporting { 1.0 } else { 3.0 };
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => y as f64 * lines_per_notch,
            MouseScrollDelta::PixelDelta(position) => position.y / cell.height as f64,
        } + pane.mouse.scroll_remainder;
        let whole = lines.trunc() as i32;
        pane.mouse.scroll_remainder = lines.fract();
        if whole == 0 {
            return;
        }
        let (line, column, _) = pane.cell_at(x as f64, y as f64, padding);
        if reporting {
            let button = if whole > 0 { MouseButton::WheelUp } else { MouseButton::WheelDown };
            for _ in 0..whole.unsigned_abs() {
                if let Some(bytes) = input::mouse_report(button, true, false, column, line, chord, mode) {
                    pane.session.write(bytes);
                }
            }
        } else if mode.alt_screen && mode.alternate_scroll && !chord.shift {
            let key: &[u8] = match (whole > 0, mode.app_cursor) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            pane.session.write(key.repeat(whole.unsigned_abs() as usize));
        } else {
            pane.session.term.lock().scroll(Scroll::Delta(whole));
            redraw.request_redraw();
        }
    }

    pub(super) fn link_at(window: &BrisaWindow, x: f32, y: f32) -> Option<LinkHover> {
        let pane_id = window.pane_at(x, y)?;
        let pane = window.panes.get(&pane_id)?;
        let (line, column, _) = pane.cell_at(x as f64, y as f64, window.padding());
        let term = pane.session.term.lock();
        let grid_line = term.point_at(line, column).line;
        if let Some(link) = term.cell(Point::new(grid_line, column)).hyperlink().filter(|link| !link.uri().starts_with("brisa:")) {
            let same = |index: usize| term.cell(Point::new(grid_line, index)).hyperlink().as_ref() == Some(&link);
            let mut start = column;
            while start > 0 && same(start - 1) {
                start -= 1;
            }
            let mut end = column;
            while end + 1 < term.columns() && same(end + 1) {
                end += 1;
            }
            let cells = (start..=end).map(|column| (grid_line, column)).collect();
            return Some(LinkHover { pane: pane_id, cells, target: Target::Url(link.uri().to_string()) });
        }
        let text = links::grid_text(&term, grid_line);
        let index = text.index_of(grid_line, column)?;
        let home = dirs::home_dir();
        let directory = pane.directory.as_deref().or(home.as_deref());
        let found = links::find(&text.text, index, directory, home.as_deref())?;
        let mut cells = text.cells[found.start..found.end].to_vec();
        cells.dedup();
        Some(LinkHover { pane: pane_id, cells, target: found.target })
    }

    pub(super) fn pointer_icon(window: &BrisaWindow, x: f32, y: f32) -> CursorIcon {
        if window.popup.is_some() || window.dialog.is_some() {
            return CursorIcon::Default;
        }
        if let Some(palette) = window.palette_geometry.as_ref().filter(|_| window.palette.is_some()) {
            let on_query = palette.rect.contains(x, y) && y < palette.first_row_y;
            return if on_query { CursorIcon::Text } else { CursorIcon::Default };
        }
        if Self::over_overlay(window, x, y) {
            return CursorIcon::Default;
        }
        let bar = window.tab_bar();
        if window.tabs_on_side && bar.as_ref().is_some_and(|bar| tabbar::sidebar_handle(bar, window.scale()).contains(x, y)) {
            return CursorIcon::ColResize;
        }
        if let Some(divider) = window.divider_at(x, y) {
            return if divider.axis == Axis::Horizontal { CursorIcon::ColResize } else { CursorIcon::RowResize };
        }
        if window.link.is_some() || Self::header_at(window, x, y).is_some() {
            return CursorIcon::Pointer;
        }
        if let Some(bar) = bar.filter(|bar| bar.rect.contains(x, y)) {
            let on_rename_field =
                window.renaming.as_ref().and_then(|rename| bar.tabs.get(rename.index)).is_some_and(|slot| slot.rect.contains(x, y));
            return if on_rename_field { CursorIcon::Text } else { CursorIcon::Default };
        }
        if y < window.titlebar { CursorIcon::Default } else { CursorIcon::Text }
    }

    fn header_at(window: &BrisaWindow, x: f32, y: f32) -> Option<(PaneId, i32)> {
        let pane = window.panes.get(&window.pane_at(x, y)?)?;
        let on_search_bar = pane.search.is_some() && window::search_bar_rect(window, pane).contains(x, y);
        let on_header = window::header_rect(window, pane).is_some_and(|area| area.contains(x, y));
        (on_header && !on_search_bar).then(|| Some((pane.id, pane.header.as_ref()?.prompt))).flatten()
    }

    pub(super) fn over_banner(window: &BrisaWindow, x: f32, y: f32) -> bool {
        window.banner_geometry.as_ref().is_some_and(|banner| banner.rect.contains(x, y))
    }

    fn over_overlay(window: &BrisaWindow, x: f32, y: f32) -> bool {
        let on_menu = window.menu_geometry.as_ref().is_some_and(|menu| menu.rect.contains(x, y));
        Self::over_banner(window, x, y) || on_menu
    }

    pub(super) fn update_link_hover(&mut self, id: WindowId) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        let chord = Chord::from_modifiers(&window.modifiers);
        let (x, y) = (window.cursor.x as f32, window.cursor.y as f32);
        let blocked = window.popup.is_some() || window.dialog.is_some() || window.palette.is_some() || Self::over_overlay(window, x, y);
        let link = if Self::link_chord(chord) && !blocked { Self::link_at(window, x, y) } else { None };
        if link != window.link {
            window.link = link;
            window.window.set_cursor(Self::pointer_icon(window, x, y));
            window.window.request_redraw();
        }
    }

    pub(super) fn open_target(&mut self, id: WindowId, target: Target) {
        let editor = self.config.editor.clone();
        match target {
            Target::Url(url) if opener::opens_directly(&url) => opener::open_url(&url),
            Target::Url(url) => match opener::file_url_path(&url) {
                Some(path) => opener::open_path(path, None, None, editor),
                None if !opener::openable_link(&url) => crate::secure::beep(),
                None => {
                    let language = self.language();
                    let tr = |english: &'static str| language.tr(english).to_string();
                    let Some(message) = self.dialog_text_lines(id, &url, 0) else {
                        self.refuse_hidden_text(
                            id,
                            "Open link from terminal output?",
                            "This link is too long to show in full, so Brisa will not open it.",
                        );
                        return;
                    };
                    let dialog = Dialog {
                        title: tr("Open link from terminal output?"),
                        message,
                        preview: Vec::new(),
                        buttons: vec![tr("Cancel"), tr("Open Link")],
                        default: 0,
                        cancel: 0,
                    };
                    self.show_dialog(id, dialog, DialogPurpose::OpenLink(url));
                }
            },
            Target::File { path, line, column } => opener::open_path(path, line, column, editor),
            Target::Folder(path) => opener::open_path(path, None, None, editor),
        }
    }
}
