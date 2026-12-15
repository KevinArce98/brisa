use super::grid::{Cell, Grid, Row, Styles};

#[derive(Clone, Default)]
struct Slot {
    cell: Cell,
    zerowidth: Vec<char>,
}

type Line = Vec<Slot>;

fn spacer() -> Slot {
    let mut cell = Cell::default();
    cell.insert(Cell::LEADING_SPACER);
    Slot { cell, zerowidth: Vec::new() }
}

fn to_line(mut row: Row) -> Line {
    let zerowidth = row.take_zerowidth();
    let mut line: Line = row.cells.iter().map(|&cell| Slot { cell, zerowidth: Vec::new() }).collect();
    for (column, characters) in zerowidth {
        if let Some(slot) = line.get_mut(column) {
            slot.zerowidth = characters;
        }
    }
    line
}

fn to_row(line: Line) -> Row {
    let columns = line.len();
    let mut row = Row::new(columns, Cell::default());
    for (column, slot) in line.into_iter().enumerate() {
        row.cells[column] = slot.cell;
        if !slot.zerowidth.is_empty() {
            row.cells[column].remove(Cell::ZEROWIDTH);
            row.put_zerowidth(column, slot.zerowidth);
        }
    }
    row
}

struct Reflow<'a> {
    lines: Vec<Line>,
    screen_lines: usize,
    columns: usize,
    max_history: usize,
    display_offset: usize,
    grid: &'a mut Grid,
    styles: &'a Styles,
}

impl Reflow<'_> {
    fn is_empty(&self, slot: &Slot) -> bool {
        slot.zerowidth.is_empty() && self.grid.is_empty_cell(slot.cell, self.styles)
    }

    fn is_clear(&self, line: &Line) -> bool {
        line.iter().all(|slot| self.is_empty(slot))
    }

    fn shrink(&self, line: &mut Line, columns: usize) -> Option<Line> {
        if line.len() <= columns {
            return None;
        }
        let mut wrapped = line.split_off(columns);
        let keep = wrapped.iter().rposition(|slot| !self.is_empty(slot)).map_or(0, |index| index + 1);
        wrapped.truncate(keep);
        if wrapped.is_empty() { None } else { Some(wrapped) }
    }

    fn cursor_buffer_line(&self) -> usize {
        self.screen_lines - self.grid.cursor.line - 1
    }

    fn scroll_into_history(&mut self, count: usize) {
        if self.display_offset != 0 {
            self.display_offset = (self.display_offset + count).min(self.max_history);
        }
        let blank = vec![Slot::default(); self.columns];
        for _ in 0..count {
            self.lines.push(blank.clone());
        }
        let history = self.lines.len() - self.screen_lines;
        if history > self.max_history {
            self.lines.drain(..history - self.max_history);
        }
    }

    fn grow_lines(&mut self, target: usize) {
        let added = target - self.screen_lines;
        let history = self.lines.len() - self.screen_lines;
        let from_history = history.min(added);
        if from_history != added && self.display_offset != 0 {
            self.display_offset = (self.display_offset + added - from_history).min(self.max_history);
        }
        let blank = vec![Slot::default(); self.columns];
        for _ in from_history..added {
            self.lines.push(blank.clone());
        }
        self.display_offset = self.display_offset.saturating_sub(added);
        self.screen_lines = target;
        self.grid.saved_cursor.line += from_history;
        self.grid.cursor.line += from_history;
    }

    fn shrink_lines(&mut self, target: usize) {
        let required = (self.grid.cursor.line + 1).saturating_sub(target);
        if required > 0 {
            self.scroll_into_history(required);
            self.grid.cursor.line = self.grid.cursor.line.min(target - 1);
        }
        self.grid.saved_cursor.line = self.grid.saved_cursor.line.min(target - 1);
        let removed = self.screen_lines - target;
        let length = self.lines.len() - removed;
        self.lines.truncate(length);
        self.screen_lines = target;
    }

    fn cursor_sub(&self, line: i32, column: usize, count: usize) -> (i32, usize) {
        let columns = self.columns;
        let line_changes = ((count + columns - 1).saturating_sub(column) / columns) as i32;
        let line = line - line_changes;
        let column = ((columns + column - count % columns) % columns).min(columns - 1);
        if line < 0 {
            (0, 0)
        } else if line > self.screen_lines as i32 - 1 {
            (self.screen_lines as i32 - 1, columns - 1)
        } else {
            (line, column)
        }
    }

    fn grow_columns(&mut self, reflow: bool, columns: usize) {
        self.columns = columns;
        let should_reflow = |line: &Line| {
            reflow && !line.is_empty() && line.len() < columns && line[line.len() - 1].cell.has(Cell::WRAPLINE)
        };
        if self.grid.cursor.input_needs_wrap && reflow {
            self.grid.cursor.input_needs_wrap = false;
            self.grid.cursor.column += 1;
        }
        let lines = std::mem::take(&mut self.lines);
        let total = lines.len();
        let mut result: Vec<Line> = Vec::with_capacity(total);
        let mut cursor_line_delta = 0usize;
        for (position, mut line) in lines.into_iter().enumerate() {
            let index = total - 1 - position;
            let Some(previous) = result.last_mut().filter(|previous| should_reflow(previous)) else {
                result.push(line);
                continue;
            };
            if let Some(slot) = previous.last_mut() {
                slot.cell.remove(Cell::WRAPLINE);
            }
            let mut previous_length = previous.len();
            if previous_length >= 1 && previous[previous_length - 1].cell.has(Cell::LEADING_SPACER) {
                previous.truncate(previous_length - 1);
                previous_length -= 1;
            }
            let mut wrapped_count = columns - previous_length;
            let length = line.len().min(wrapped_count);
            let mut moved: Line = if line[length - 1].cell.has(Cell::WIDE) {
                wrapped_count -= 1;
                let rest = line.split_off(length - 1);
                let mut moved = std::mem::replace(&mut line, rest);
                moved.push(spacer());
                moved
            } else {
                let rest = line.split_off(length);
                std::mem::replace(&mut line, rest)
            };
            previous.append(&mut moved);
            let clear = self.is_clear(&line);
            let cursor_buffer_line = self.cursor_buffer_line();
            if index == cursor_buffer_line && reflow {
                let cursor = self.grid.cursor;
                let mut target = self.cursor_sub(cursor.line as i32, cursor.column, wrapped_count);
                if target.1 == 0 && clear {
                    self.grid.cursor.input_needs_wrap = true;
                    target = self.cursor_sub(target.0, target.1, 1);
                }
                self.grid.cursor.column = target.1;
                let line_delta = cursor.line as i32 - target.0;
                if line_delta != 0 && clear {
                    continue;
                }
                cursor_line_delta += line_delta as usize;
            } else if clear {
                if index < self.display_offset {
                    self.display_offset -= 1;
                }
                if index < cursor_buffer_line {
                    self.grid.cursor.line += 1;
                }
                continue;
            }
            if let Some(previous) = result.last_mut()
                && let Some(slot) = previous.last_mut()
            {
                slot.cell.insert(Cell::WRAPLINE);
            }
            result.push(line);
        }
        if result.len() < self.screen_lines {
            let delta = self.screen_lines - result.len();
            self.grid.cursor.line = self.grid.cursor.line.saturating_sub(delta);
            result.resize_with(self.screen_lines, || vec![Slot::default(); columns]);
        }
        if cursor_line_delta != 0 {
            let cursor_buffer_line = self.cursor_buffer_line();
            let available = cursor_buffer_line.min(result.len() - self.screen_lines);
            let overflow = cursor_line_delta.saturating_sub(available);
            let length = result.len() + overflow - cursor_line_delta;
            result.truncate(length);
            self.grid.cursor.line = self.grid.cursor.line.saturating_sub(overflow);
        }
        for line in &mut result {
            if line.len() < columns {
                line.resize_with(columns, Slot::default);
            }
        }
        self.lines = result;
    }

    fn shrink_columns(&mut self, reflow: bool, columns: usize) {
        self.columns = columns;
        if self.grid.cursor.input_needs_wrap && reflow {
            self.grid.cursor.input_needs_wrap = false;
            self.grid.cursor.column += 1;
        }
        let lines = std::mem::take(&mut self.lines);
        let total = lines.len();
        let mut result: Vec<Line> = Vec::with_capacity(total);
        let mut buffered: Option<Line> = None;
        for (position, mut line) in lines.into_iter().enumerate() {
            let index = total - 1 - position;
            if let Some(mut front) = buffered.take() {
                if index == self.cursor_buffer_line() {
                    self.grid.cursor.column += front.len();
                }
                front.append(&mut line);
                line = front;
            }
            loop {
                let mut wrapped = match self.shrink(&mut line, columns) {
                    Some(wrapped) if reflow => wrapped,
                    _ => {
                        if reflow && index == self.cursor_buffer_line() && self.grid.cursor.column > columns {
                            Vec::new()
                        } else {
                            result.push(line);
                            break;
                        }
                    }
                };
                if line.len() >= columns && line[columns - 1].cell.has(Cell::WIDE) {
                    let wide = std::mem::replace(&mut line[columns - 1], spacer());
                    wrapped.insert(0, wide);
                }
                let length = wrapped.len();
                if length > 0 && wrapped[length - 1].cell.has(Cell::LEADING_SPACER) {
                    if length == 1 {
                        line[columns - 1].cell.insert(Cell::WRAPLINE);
                        result.push(line);
                        break;
                    }
                    wrapped[length - 2].cell.insert(Cell::WRAPLINE);
                    wrapped.truncate(length - 1);
                }
                result.push(line);
                if let Some(slot) = result.last_mut().and_then(|line| line.last_mut()) {
                    slot.cell.insert(Cell::WRAPLINE);
                }
                let continues = wrapped.last().is_some_and(|slot| slot.cell.has(Cell::WRAPLINE) && index >= 1);
                if continues && wrapped.len() < columns {
                    if let Some(slot) = wrapped.last_mut() {
                        slot.cell.remove(Cell::WRAPLINE);
                    }
                    buffered = Some(wrapped);
                    break;
                }
                let cursor_buffer_line = self.cursor_buffer_line();
                if (index == cursor_buffer_line && self.grid.cursor.column < columns) || index < cursor_buffer_line {
                    self.grid.cursor.line = self.grid.cursor.line.saturating_sub(1);
                }
                if index == cursor_buffer_line && self.grid.cursor.column >= columns {
                    self.grid.cursor.column -= columns;
                }
                if wrapped.len() < columns {
                    wrapped.resize_with(columns, Slot::default);
                }
                if index < self.display_offset {
                    self.display_offset += 1;
                }
                line = wrapped;
            }
        }
        let keep = self.max_history + self.screen_lines;
        if result.len() > keep {
            result.drain(..result.len() - keep);
        }
        self.lines = result;
        let cursor = self.grid.cursor;
        if !reflow {
            self.grid.cursor.column = cursor.column.min(columns - 1);
        } else if cursor.column == columns && !self.wraps_at(cursor.line, columns) {
            self.grid.cursor.input_needs_wrap = true;
            self.grid.cursor.column -= 1;
        } else {
            let line = cursor.line.min(self.screen_lines - 1);
            if cursor.line > self.screen_lines - 1 {
                self.grid.cursor.line = line;
                self.grid.cursor.column = columns - 1;
            } else {
                self.grid.cursor.column = cursor.column.min(columns - 1);
            }
        }
        self.grid.saved_cursor.column = self.grid.saved_cursor.column.min(columns - 1);
    }

    fn repair_cut_wide_characters(&mut self, old_columns: usize) {
        let last = self.columns - 1;
        for line in &mut self.lines {
            if old_columns <= last {
                line[old_columns - 1].cell.remove(Cell::LEADING_SPACER);
            }
            let slot = &mut line[last];
            if slot.cell.has(Cell::WIDE) {
                slot.cell.remove(Cell::WIDE | Cell::ZEROWIDTH);
                slot.cell.set_character(' ');
                slot.zerowidth.clear();
            }
        }
    }

    fn wraps_at(&self, screen_line: usize, columns: usize) -> bool {
        let index = self.lines.len() - self.screen_lines + screen_line;
        self.lines[index][columns - 1].cell.has(Cell::WRAPLINE)
    }
}

pub fn resize(grid: &mut Grid, styles: &Styles, columns: usize, lines: usize, reflow: bool) {
    let template = std::mem::take(&mut grid.cursor.template);
    let old_columns = grid.columns();
    let old_lines = grid.lines();
    let max_history = grid.max_history();
    let rows = grid.take_rows();
    let mut reflow_state = Reflow {
        lines: rows.into_iter().map(to_line).collect(),
        screen_lines: old_lines,
        columns: old_columns,
        max_history,
        display_offset: grid.display_offset(),
        grid,
        styles,
    };
    match old_lines.cmp(&lines) {
        std::cmp::Ordering::Less => reflow_state.grow_lines(lines),
        std::cmp::Ordering::Greater => reflow_state.shrink_lines(lines),
        std::cmp::Ordering::Equal => {}
    }
    match old_columns.cmp(&columns) {
        std::cmp::Ordering::Less => reflow_state.grow_columns(reflow, columns),
        std::cmp::Ordering::Greater => reflow_state.shrink_columns(reflow, columns),
        std::cmp::Ordering::Equal => {}
    }
    if !reflow && old_columns != columns {
        reflow_state.repair_cut_wide_characters(old_columns);
    }
    let display_offset = reflow_state.display_offset;
    let result: Vec<Row> = std::mem::take(&mut reflow_state.lines).into_iter().map(to_row).collect();
    let history = result.len() - lines;
    grid.rebuild(result, columns, lines, history, display_offset);
    grid.cursor.template = template;
}
