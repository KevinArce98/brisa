use super::*;

impl App {
    pub(super) fn redraw_all(&self) {
        for window in self.windows.values() {
            window.window.request_redraw();
        }
    }

    pub(super) fn apply_fonts(&mut self, window_id: WindowId) {
        let Some(window) = self.windows.get(&window_id) else { return };
        let scale = window.scale();
        let family = window.font_family.clone();
        let sizes: Vec<(PaneId, f32)> = window
            .tabs
            .iter()
            .flat_map(|tab| {
                tab.root
                    .panes()
                    .into_iter()
                    .filter_map(|id| Some((id, window.panes.get(&id)?.font_override.or(tab.font_size).unwrap_or(self.config.font_size))))
                    .collect::<Vec<_>>()
            })
            .collect();
        self.fonts.family = family;
        let chrome = self.fonts.measure(self.config.font_size * scale);
        let cells: Vec<(PaneId, f32, CellMetrics)> =
            sizes.into_iter().map(|(id, size)| (id, size, self.fonts.measure(size * scale))).collect();
        let Some(window) = self.windows.get_mut(&window_id) else { return };
        window.refresh_titlebar();
        window.font_size = self.config.font_size;
        window.cell = chrome;
        for (id, size, cell) in cells {
            if let Some(pane) = window.panes.get_mut(&id) {
                pane.font_size = size;
                pane.cell = cell;
            }
        }
        window.relayout();
        self.rewrap_dialog(window_id);
    }

    pub(super) fn redraw(&mut self, id: WindowId) {
        let banner = self.banner();
        let Some(gpu) = self.gpu.as_ref() else { return };
        let Some(window) = self.windows.get_mut(&id).filter(|window| !window.has_no_area()) else { return };
        let placements = window.placements();
        let focused_id = window.focused_id();
        let padding = window.padding();
        let scale = window.scale();
        let cell = window.cell;
        let theme = window.theme.clone();
        let window_focused = window.focused;
        let blink_visible = window.blink_visible;
        let cursor_blinks = self.config.cursor_blinks;
        let sticky_header = self.config.sticky_command_header;
        let mut frames = Vec::with_capacity(placements.len());
        let now = Instant::now();
        for (pane_id, rect) in &placements {
            let Some(pane) = window.panes.get_mut(pane_id) else { continue };
            pane.rect = *rect;
            let held = pane.last_frame.take().filter(|(drawn_at, _)| drawn_at == rect).map(|(_, frame)| frame);
            let frame = {
                let term = pane.session.term.lock();
                pane.scroll_view = crate::scrollbar::View::of(&term);
                pane.marks.refresh(&term, &pane.shell, now);
                if pane.synchronized.holds_frame(term.mode().synchronized, now)
                    && let Some(frame) = held
                {
                    frames.push((*pane_id, *rect, frame));
                    continue;
                }
                pane.header = if sticky_header { blocks::sticky_header(&term, &pane.shell) } else { None };
                if let Some(hints) = pane.hints.as_mut() {
                    hints.prune(&term);
                    if hints.hints.is_empty() {
                        pane.hints = None;
                    }
                }
                let matches = pane.search.as_mut().map(|search| search.visible(&term)).unwrap_or_default();
                let current = pane.search.as_ref().and_then(|search| search.current.clone());
                frame::build(
                    &term,
                    &FrameInput {
                        theme: &theme,
                        cell: pane.cell,
                        origin: (rect.x, rect.y),
                        padding,
                        scale,
                        focused: window_focused && Some(*pane_id) == focused_id,
                        blink_visible,
                        shell: &pane.shell,
                        matches: &matches,
                        current_match: current.as_ref(),
                    },
                    &mut pane.frame_cache,
                )
            };
            pane.cursor_blinks = frame.cursor_blinks && cursor_blinks;
            frames.push((*pane_id, *rect, frame));
        }
        let chrome = window::chrome(window);
        let mut overlay = Layer::default();
        for (pane_id, _) in &placements {
            if let Some(pane) = window.panes.get(pane_id) {
                window::sticky_header(window, pane, &mut overlay);
            }
        }
        window::dim_unfocused(window, &mut overlay);
        window::broadcast_border(window, &mut overlay);
        for (pane_id, rect) in &placements {
            if let Some(pane) = window.panes.get_mut(pane_id) {
                match pane.flash_until {
                    Some(until) if until > now => {
                        overlay.rects.push(frame::Rect {
                            x: rect.x,
                            y: rect.y,
                            width: rect.width,
                            height: rect.height,
                            color: theme.foreground,
                            alpha: 0.14,
                            radius: 0.0,
                        });
                    }
                    Some(_) => pane.flash_until = None,
                    None => {}
                }
            }
        }
        let menu_geometry = focused_id.and_then(|focused| {
            let (_, _, frame) = frames.iter().find(|(pane_id, _, _)| *pane_id == focused)?;
            let pane = window.panes.get(&focused)?;
            window::menu_overlay(window, pane, pane.menu.as_ref()?, frame, &mut overlay)
        });
        window.menu_geometry = menu_geometry;
        let preedit = self.ime_preedit.as_ref().filter(|(window_id, _)| *window_id == id).map(|(_, text)| text.clone());
        let cursor_cell = focused_id.and_then(|focused| {
            let (_, _, frame) = frames.iter().find(|(pane_id, _, _)| *pane_id == focused)?;
            let (line, column) = frame.cursor?;
            let metrics = window.panes.get(&focused)?.cell;
            let (left, top) = frame.text_origin;
            Some((left + column as f32 * metrics.width, top + line as f32 * metrics.height, metrics))
        });
        let suggestion = focused_id.filter(|_| preedit.is_none()).and_then(|focused| {
            let pane = window.panes.get(&focused).filter(|pane| pane.draws_suggestions())?;
            let file = pane.shell.history_file.clone();
            if self.suggestion_history.as_ref().is_none_or(|(loaded, _)| *loaded != file) {
                let history = file.as_deref().map(sources::history_from).unwrap_or_else(sources::history);
                self.suggestion_history = Some((file, history));
            }
            let (line, column, text) = pane.suggestion(&self.suggestion_history.as_ref()?.1)?;
            let (_, _, frame) = frames.iter().find(|(pane_id, _, _)| *pane_id == focused)?;
            let room = pane.session.size.columns.saturating_sub(column);
            Some((frame.text_origin, pane.cell, line, column, text.chars().take(room).collect::<String>(), room))
        });
        if let Some(((left, top), metrics, line, column, text, room)) = suggestion {
            overlay.labels.push(crate::render::Label {
                x: left + column as f32 * metrics.width,
                y: top + line as f32 * metrics.height,
                width: room as f32 * metrics.width,
                text,
                color: theme.foreground.mix(theme.background, 0.55),
                bold: false,
            });
        }
        if let (Some((x, y, metrics)), Some(text)) = (cursor_cell, preedit) {
            let width = unicode_width::UnicodeWidthStr::width(text.as_str()).max(1) as f32 * metrics.width;
            let thickness = scale.max(1.0).round();
            overlay.rects.push(frame::Rect { x, y, width, height: metrics.height, color: theme.background, alpha: 1.0, radius: 0.0 });
            overlay.rects.push(frame::Rect {
                x,
                y: y + metrics.height - thickness,
                width,
                height: thickness,
                color: theme.foreground,
                alpha: 1.0,
                radius: 0.0,
            });
            overlay.labels.push(crate::render::Label { x, y, width: width + metrics.width, text, color: theme.foreground, bold: false });
        }
        if window_focused && let Some((x, y, metrics)) = cursor_cell {
            let area = [x.round() as i32, y.round() as i32, metrics.width.ceil() as i32, metrics.height.ceil() as i32];
            if self.ime_area != Some((id, area)) {
                self.ime_area = Some((id, area));
                window.window.set_ime_cursor_area(
                    PhysicalPosition::new(area[0], area[1]),
                    winit::dpi::PhysicalSize::new(area[2] as u32, area[3] as u32),
                );
            }
        }
        for (pane_id, _) in &placements {
            if let Some(pane) = window.panes.get(pane_id) {
                window::scrollbar(window, pane, &mut overlay);
                window::search_bar(window, pane, Some(*pane_id) == focused_id, &mut overlay);
            }
        }
        for (pane_id, _, frame) in &frames {
            if let Some(pane) = window.panes.get(pane_id) {
                window::hints_overlay(window, pane, frame, &mut overlay);
            }
        }
        if let Some(link) = window.link.clone()
            && let Some((_, _, frame)) = frames.iter().find(|(pane_id, _, _)| *pane_id == link.pane)
        {
            let offset = window.panes.get(&link.pane).map_or(0, |pane| pane.session.term.lock().display_offset() as i32);
            window::link_underline(window, &link, frame, offset, &mut overlay);
        }
        let (pointer_x, pointer_y) = (window.cursor.x as f32, window.cursor.y as f32);
        let was_over_banner = Self::over_banner(window, pointer_x, pointer_y);
        window.banner_geometry = banner.as_ref().map(|banner| window::banner(window, banner, &mut overlay));
        if Self::over_banner(window, pointer_x, pointer_y) != was_over_banner {
            window.window.set_cursor(Self::pointer_icon(window, pointer_x, pointer_y));
        }
        window.palette_geometry = window.palette.as_ref().map(|palette| window::palette_overlay(window, palette, &mut overlay));
        let size = window.window.inner_size();
        let pointer = (window.cursor.x as f32, window.cursor.y as f32);
        window.popup_geometry = window.popup.as_ref().map(|popup| {
            let bounds = crate::layout::Rect::new(0.0, 0.0, size.width as f32, size.height as f32);
            window::popup_overlay(&window.theme, cell, scale, bounds, popup, pointer, &mut overlay)
        });
        window.dialog_buttons =
            window.dialog.as_ref().map(|(dialog, _)| window::dialog_overlay(window, dialog, &mut overlay)).unwrap_or_default();
        let window_family = window.font_family.clone();
        let BrisaWindow { renderer, panes, .. } = window;
        let scene = Scene {
            background: theme.background,
            panes: frames
                .iter()
                .filter_map(|(pane_id, rect, frame)| {
                    let pane = panes.get(pane_id)?;
                    Some(PaneDraw { id: *pane_id, cell: pane.cell, frame, clip: *rect, images: &pane.session.images })
                })
                .collect(),
            chrome,
            body: Layer::default(),
            overlay,
        };
        self.fonts.family = window_family;
        renderer.render(gpu, &mut self.fonts, &scene, cell);
        drop(scene);
        for (pane_id, rect, frame) in frames {
            if let Some(pane) = panes.get_mut(&pane_id) {
                pane.last_frame = Some((rect, frame));
            }
        }
    }
}
