use std::sync::Arc;

use crate::blocks::{self, RowKind, ShellState};
use crate::config::{Rgb, Theme};
use crate::emulator::{Color, CursorShape, Match, Palette, Point, Screen, Underline};
use crate::images::parse_image_uri;
use crate::kitty_graphics::{self, Placeholder};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: Rgb,
    pub alpha: f32,
    pub radius: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub color: Rgb,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub column: usize,
    pub cells: usize,
    pub ascii: bool,
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellGlyph {
    pub column: usize,
    pub character: char,
    pub color: Rgb,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub segments: Vec<Segment>,
    pub glyphs: Vec<CellGlyph>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageTile {
    pub source: TileSource,
    pub row: usize,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TileSource {
    Mark(u64),
    Placeholder { image: u32, placement: u32, column: usize },
}

#[derive(Debug, PartialEq)]
pub struct Frame {
    pub rects: Vec<Rect>,
    pub images: Vec<ImageTile>,
    pub rows: Vec<Arc<Row>>,
    pub cursor_blinks: bool,
    pub cursor: Option<(usize, usize)>,
    pub text_origin: (f32, f32),
}

pub fn columns(text: &str) -> f32 {
    text.chars()
        .map(|character| match unicode_width::UnicodeWidthChar::width(character) {
            Some(2) => 1.7,
            _ if (character as u32) < 0x250 => 1.0,
            _ => 1.6,
        })
        .sum()
}

pub fn text_width(text: &str, cell: CellMetrics) -> f32 {
    columns(text) * cell.width
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellMetrics {
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
}

pub struct FrameInput<'a> {
    pub theme: &'a Theme,
    pub cell: CellMetrics,
    pub origin: (f32, f32),
    pub padding: f32,
    pub scale: f32,
    pub focused: bool,
    pub blink_visible: bool,
    pub shell: &'a ShellState,
    pub matches: &'a [Match],
    pub current_match: Option<&'a Match>,
}

pub fn indexed_color(index: usize, palette: &Palette, theme: &Theme) -> Rgb {
    if let Some(rgb) = palette.get(index) {
        return Rgb::new(rgb.r, rgb.g, rgb.b);
    }
    const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match index {
        0..=15 => theme.ansi[index],
        16..=231 => {
            let cube = index - 16;
            Rgb::new(CUBE[cube / 36], CUBE[(cube / 6) % 6], CUBE[cube % 6])
        }
        232..=255 => {
            let level = 8 + (index - 232) as u8 * 10;
            Rgb::new(level, level, level)
        }
        256 | 267 => theme.foreground,
        257 => theme.background,
        258 => theme.cursor,
        259..=266 => indexed_color(index - 259, palette, theme).mix(theme.background, 0.34),
        268 => theme.foreground.mix(theme.background, 0.34),
        _ => theme.foreground,
    }
}

fn resolve(color: Color, palette: &Palette, theme: &Theme) -> Rgb {
    match color {
        Color::Rgb(rgb) => Rgb::new(rgb.r, rgb.g, rgb.b),
        Color::Indexed(index) => indexed_color(index, palette, theme),
    }
}

struct RowBuilder {
    row: Row,
    open: Option<usize>,
}

impl RowBuilder {
    fn new() -> Self {
        Self { row: Row::default(), open: None }
    }

    fn close(&mut self) {
        self.open = None;
    }

    fn push(&mut self, column: usize, width: usize, (character, zerowidth): (char, &[char]), color: Rgb, bold: bool, italic: bool) {
        if zerowidth.is_empty() && crate::boxdraw::is_drawn(character) {
            self.row.glyphs.push(CellGlyph { column, character, color });
            self.open = None;
            return;
        }
        let ascii = zerowidth.is_empty() && character.is_ascii();
        let blank = ascii && character == ' ';
        let text = || {
            let mut text = String::from(character);
            text.extend(zerowidth);
            text
        };
        if ascii {
            if let Some(index) = self.open {
                let segment = &mut self.row.segments[index];
                if segment.column + segment.cells == column {
                    segment.cells += 1;
                    match segment.spans.last_mut() {
                        Some(span) if blank || (span.color == color && span.bold == bold && span.italic == italic) => {
                            span.text.push(character)
                        }
                        _ => segment.spans.push(Span { text: text(), color, bold, italic }),
                    }
                    return;
                }
            }
            if blank {
                self.open = None;
                return;
            }
            self.row.segments.push(Segment { column, cells: 1, ascii: true, spans: vec![Span { text: text(), color, bold, italic }] });
            self.open = Some(self.row.segments.len() - 1);
        } else {
            self.row.segments.push(Segment { column, cells: width, ascii: false, spans: vec![Span { text: text(), color, bold, italic }] });
            self.open = None;
        }
    }

    fn finish(mut self) -> Row {
        for segment in &mut self.row.segments {
            while let Some(span) = segment.spans.last_mut() {
                let trimmed = span.text.trim_end_matches(' ').len();
                let removed = span.text.len() - trimmed;
                span.text.truncate(trimmed);
                segment.cells -= removed.min(segment.cells);
                if span.text.is_empty() {
                    segment.spans.pop();
                } else {
                    break;
                }
            }
        }
        self.row.segments.retain(|segment| !segment.spans.is_empty());
        self.row
    }
}

fn push_background(rects: &mut Vec<Rect>, x: f32, y: f32, width: f32, height: f32, color: Rgb) {
    if let Some(last) = rects.last_mut()
        && last.y == y
        && last.height == height
        && last.color == color
        && (last.x + last.width - x).abs() < 0.01
    {
        last.width += width;
        return;
    }
    rects.push(Rect { x, y, width, height, color, alpha: 1.0, radius: 0.0 });
}

struct UnderlineSpan {
    x: f32,
    width: f32,
    bottom: f32,
    origin: f32,
    period: f32,
    thickness: f32,
    color: Rgb,
}

impl UnderlineSpan {
    fn line(&self, x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect { x, y, width, height, color: self.color, alpha: 1.0, radius: 0.0 }
    }

    fn pattern(&self, rects: &mut Vec<Rect>, top: f32, mark: f32, gap: f32) {
        let repeat = mark + gap;
        let end = self.x + self.width;
        let mut start = self.origin + ((self.x - self.origin) / repeat).floor() * repeat;
        while start < end {
            let from = start.max(self.x);
            let to = (start + mark).min(end);
            if to > from {
                rects.push(self.line(from, top, to - from, self.thickness));
            }
            start += repeat;
        }
    }

    fn wave(&self, rects: &mut Vec<Rect>) {
        let amplitude = self.thickness * 1.5;
        let middle = self.bottom - self.thickness * 2.5;
        let height = |x: f32| middle - amplitude * ((x - self.origin) / self.period * std::f32::consts::TAU).sin();
        let end = self.x + self.width;
        let mut from = self.x;
        while from < end {
            let to = (from + self.thickness).min(end);
            let (start, finish) = (height(from), height(to));
            rects.push(self.line(from, start.min(finish) - self.thickness / 2.0, to - from, (start - finish).abs() + self.thickness));
            from = to;
        }
    }

    fn push(&self, rects: &mut Vec<Rect>, underline: Underline) {
        let thickness = self.thickness;
        let top = self.bottom - thickness * 2.0;
        match underline {
            Underline::None => {}
            Underline::Single => rects.push(self.line(self.x, top, self.width, thickness)),
            Underline::Double => {
                rects.push(self.line(self.x, top, self.width, thickness));
                rects.push(self.line(self.x, top - thickness * 2.0, self.width, thickness));
            }
            Underline::Dotted => self.pattern(rects, top, thickness, thickness),
            Underline::Dashed => self.pattern(rects, top, thickness * 3.0, thickness * 2.0),
            Underline::Curly => self.wave(rects),
        }
    }
}

#[derive(Default)]
pub struct FrameCache {
    signature: Option<Signature>,
    lines: Vec<CachedLine>,
    cursor_line: Option<usize>,
}

#[derive(Default)]
struct CachedLine {
    stamp: Option<u64>,
    backgrounds: Vec<Rect>,
    decorations: Vec<Rect>,
    images: Vec<ImageTile>,
    row: Arc<Row>,
}

#[derive(PartialEq)]
struct Signature {
    colors: [Rgb; 20],
    cell: CellMetrics,
    origin: (f32, f32),
    padding: f32,
    scale: f32,
    focused: bool,
    display_offset: usize,
    lines: usize,
    columns: usize,
    alt_screen: bool,
    palette: Palette,
    selection: Option<(Point, Point)>,
    matches: Vec<Match>,
    current_match: Option<Match>,
}

fn theme_colors(theme: &Theme) -> [Rgb; 20] {
    let mut colors = [theme.background; 20];
    colors[1] = theme.foreground;
    colors[2] = theme.cursor;
    colors[3] = theme.selection;
    colors[4..].copy_from_slice(&theme.ansi);
    colors
}

pub fn build(term: &Screen, input: &FrameInput, cache: &mut FrameCache) -> Frame {
    let theme = input.theme;
    let cell = input.cell;
    let left = input.origin.0 + input.padding;
    let top = input.origin.1 + input.padding;
    let content = term.renderable();
    let offset = content.display_offset;
    let palette = &content.palette;
    let lines = term.screen_lines();
    let thickness = (input.scale * 1.0).round().max(1.0);

    let cursor = content.cursor;
    let cursor_shape = cursor.shape;
    let cursor_point = cursor.viewport;
    let cursor_visible = cursor_shape != CursorShape::Hidden && (!cursor.blinking || !input.focused || input.blink_visible);
    let solid_block = cursor_visible && input.focused && cursor_shape == CursorShape::Block;

    let signature = Signature {
        colors: theme_colors(theme),
        cell,
        origin: input.origin,
        padding: input.padding,
        scale: input.scale,
        focused: input.focused,
        display_offset: offset,
        lines,
        columns: term.columns(),
        alt_screen: term.mode().alt_screen,
        palette: *palette,
        selection: term.selection_range(),
        matches: input.matches.to_vec(),
        current_match: input.current_match.cloned(),
    };
    if cache.signature.as_ref() != Some(&signature) {
        for cached in &mut cache.lines {
            cached.stamp = None;
        }
        cache.signature = Some(signature);
    }
    cache.lines.resize_with(lines, CachedLine::default);
    let previous_cursor_line = std::mem::replace(&mut cache.cursor_line, cursor_point.map(|(line, _)| line));
    let stamps: Vec<Option<u64>> = (0..lines).map(|line| term.line_stamp(line as i32 - offset as i32)).collect();
    let dirty: Vec<bool> = (0..lines)
        .map(|line| {
            stamps[line].is_none()
                || cache.lines[line].stamp != stamps[line]
                || Some(line) == previous_cursor_line
                || Some(line) == cache.cursor_line
        })
        .collect();
    let mut builders: Vec<Option<RowBuilder>> = dirty.iter().map(|&dirty| dirty.then(RowBuilder::new)).collect();
    for (line, cached) in cache.lines.iter_mut().enumerate() {
        if dirty[line] {
            cached.backgrounds.clear();
            cached.decorations.clear();
            cached.images.clear();
        }
    }

    let mut last_tile = None;
    let mut last_placeholder: Option<((usize, usize), Placeholder)> = None;
    let mut cells = content.cells;
    while let Some(visible) = cells.next() {
        let (line, column) = (visible.line, visible.column);
        let Some(builder) = builders[line].as_mut() else {
            cells.skip_rest_of_line();
            continue;
        };
        let cached = &mut cache.lines[line];
        let grid_cell = visible.cell;
        if grid_cell.is_spacer() {
            continue;
        }
        let width = if grid_cell.is_wide() { 2 } else { 1 };
        let mut foreground = resolve(grid_cell.foreground(), palette, theme);
        let mut background = resolve(grid_cell.background(), palette, theme);
        if grid_cell.dim() {
            foreground = foreground.mix(background, 0.34);
        }
        if grid_cell.inverse() {
            std::mem::swap(&mut foreground, &mut background);
        }
        if input.current_match.is_some_and(|found| found.contains(&visible.point)) {
            background = theme.ansi[3];
            foreground = theme.background;
        } else if input.matches.iter().any(|found| found.contains(&visible.point)) {
            background = theme.ansi[3].mix(theme.background, 0.6);
        }
        if visible.selected {
            background = theme.selection;
        }
        let at_cursor = cursor_point == Some((line, column));
        if solid_block && at_cursor {
            background = theme.cursor;
            foreground = theme.background;
        }

        let x = left + column as f32 * cell.width;
        let y = top + line as f32 * cell.height;
        let cell_width = cell.width * width as f32;
        if let Some((id, row)) = grid_cell.hyperlink().and_then(|link| parse_image_uri(link.uri()))
            && last_tile != Some((line, id, row))
        {
            last_tile = Some((line, id, row));
            cached.images.push(ImageTile { source: TileSource::Mark(id), row, x, y });
        }
        let placeholder = (grid_cell.character() == kitty_graphics::PLACEHOLDER)
            .then(|| kitty_graphics::placeholder(grid_cell.zerowidth(), grid_cell.foreground(), grid_cell.underline_color()))
            .flatten();
        if let Some(found) = placeholder {
            let left_neighbor = last_placeholder
                .filter(|(at, previous): &((usize, usize), Placeholder)| {
                    *at == (line, column.wrapping_sub(1)) && previous.image == found.image && previous.placement == found.placement
                })
                .map(|(_, previous)| previous);
            let row = found.row.or(left_neighbor.and_then(|previous| previous.row)).unwrap_or(0);
            let column_index = found
                .column
                .or_else(|| {
                    left_neighbor.filter(|previous| previous.row.unwrap_or(0) == row).and_then(|previous| previous.column).map(|c| c + 1)
                })
                .unwrap_or(0);
            last_placeholder = Some(((line, column), Placeholder { row: Some(row), column: Some(column_index), ..found }));
            cached.images.push(ImageTile {
                source: TileSource::Placeholder { image: found.image, placement: found.placement, column: column_index as usize },
                row: row as usize,
                x,
                y,
            });
        }
        if background != theme.background {
            push_background(&mut cached.backgrounds, x, y, cell_width, cell.height, background);
        }
        let underline = grid_cell.underline();
        if underline != Underline::None {
            let color = grid_cell.underline_color().map(|color| resolve(color, palette, theme)).unwrap_or(foreground);
            let span = UnderlineSpan { x, width: cell_width, bottom: y + cell.height, origin: left, period: cell.width, thickness, color };
            span.push(&mut cached.decorations, underline);
        }
        if grid_cell.strikeout() {
            let top = y + (cell.height * 0.55).round();
            cached.decorations.push(Rect { x, y: top, width: cell_width, height: thickness, color: foreground, alpha: 1.0, radius: 0.0 });
        }

        let character = grid_cell.character();
        let hidden = grid_cell.hidden() || character == '\0' || character == '\t' || placeholder.is_some();
        let (character, zerowidth) = if hidden { (' ', &[][..]) } else { (character, grid_cell.zerowidth()) };
        let alone = at_cursor && cursor_shape != CursorShape::Hidden;
        if alone {
            builder.close();
        }
        builder.push(column, width, (character, zerowidth), foreground, grid_cell.bold(), grid_cell.italic());
        if alone {
            builder.close();
        }
    }
    for (line, builder) in builders.into_iter().enumerate() {
        if let Some(builder) = builder {
            let cached = &mut cache.lines[line];
            cached.row = Arc::new(builder.finish());
            cached.stamp = stamps[line];
        }
    }

    let mut rects: Vec<Rect> = cache.lines.iter().flat_map(|cached| cached.backgrounds.iter().copied()).collect();
    if input.shell.has_failures() {
        let first_line = -(offset as i32);
        let last_line = lines as i32 - 1 - offset as i32;
        let gutter = (input.scale * 2.0).round().max(1.0);
        let x = input.origin.0 + (input.padding - (input.scale * 5.0).round()).max(1.0);
        for (line, kind) in blocks::classify_for(term, input.shell, first_line, last_line) {
            if let RowKind::Output(block) = kind
                && input.shell.failed(block)
            {
                let y = top + (line + offset as i32) as f32 * cell.height;
                rects.push(Rect { x, y, width: gutter, height: cell.height, color: theme.ansi[1], alpha: 1.0, radius: 0.0 });
            }
        }
    }
    if let Some((line, column)) = cursor_point.filter(|_| cursor_visible) {
        let x = left + column as f32 * cell.width;
        let y = top + line as f32 * cell.height;
        let bar = (input.scale * 2.0).round().max(1.0);
        let color = theme.cursor;
        let shape = if input.focused { cursor_shape } else { CursorShape::HollowBlock };
        match shape {
            CursorShape::Beam => rects.push(Rect { x, y, width: bar, height: cell.height, color, alpha: 1.0, radius: 0.0 }),
            CursorShape::Underline => {
                rects.push(Rect { x, y: y + cell.height - bar, width: cell.width, height: bar, color, alpha: 1.0, radius: 0.0 })
            }
            CursorShape::HollowBlock => {
                rects.push(Rect { x, y, width: cell.width, height: thickness, color, alpha: 1.0, radius: 0.0 });
                rects.push(Rect {
                    x,
                    y: y + cell.height - thickness,
                    width: cell.width,
                    height: thickness,
                    color,
                    alpha: 1.0,
                    radius: 0.0,
                });
                rects.push(Rect { x, y, width: thickness, height: cell.height, color, alpha: 1.0, radius: 0.0 });
                rects.push(Rect {
                    x: x + cell.width - thickness,
                    y,
                    width: thickness,
                    height: cell.height,
                    color,
                    alpha: 1.0,
                    radius: 0.0,
                });
            }
            CursorShape::Block | CursorShape::Hidden => {}
        }
    }
    rects.extend(cache.lines.iter().flat_map(|cached| cached.decorations.iter().copied()));

    Frame {
        rects,
        images: cache.lines.iter().flat_map(|cached| cached.images.iter().copied()).collect(),
        rows: cache.lines.iter().map(|cached| cached.row.clone()).collect(),
        cursor_blinks: cursor.blinking && cursor_shape != CursorShape::Hidden,
        cursor: cursor_point,
        text_origin: (left, top),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::builtin_themes;

    fn underline_rects(underline: Underline, columns: usize) -> Vec<Rect> {
        let mut rects = Vec::new();
        for column in 0..columns {
            let span = UnderlineSpan {
                x: 4.0 + column as f32 * 9.0,
                width: 9.0,
                bottom: 20.0,
                origin: 4.0,
                period: 9.0,
                thickness: 1.0,
                color: Rgb::new(1, 2, 3),
            };
            span.push(&mut rects, underline);
        }
        rects
    }

    #[test]
    fn every_underline_style_stays_inside_its_cells() {
        for underline in [Underline::Single, Underline::Double, Underline::Curly, Underline::Dotted, Underline::Dashed] {
            let rects = underline_rects(underline, 3);
            assert!(!rects.is_empty(), "{underline:?}");
            for rect in rects {
                assert!(rect.x >= 4.0 && rect.x + rect.width <= 31.0 + 0.001, "{underline:?} {rect:?}");
                assert!(rect.y >= 0.0 && rect.y + rect.height <= 20.0 + 0.001, "{underline:?} {rect:?}");
            }
        }
    }

    #[test]
    fn the_curly_underline_has_no_gaps() {
        let rects = underline_rects(Underline::Curly, 3);
        for pair in rects.windows(2) {
            assert!((pair[0].x + pair[0].width - pair[1].x).abs() < 0.001, "{pair:?}");
            let (first, second) = (&pair[0], &pair[1]);
            assert!(first.y <= second.y + second.height && second.y <= first.y + first.height, "{pair:?}");
        }
        let top = rects.iter().map(|rect| rect.y).fold(f32::MAX, f32::min);
        let bottom = rects.iter().map(|rect| rect.y + rect.height).fold(f32::MIN, f32::max);
        assert!(bottom - top >= 3.5, "the wave spans {top}..{bottom}");
    }

    #[test]
    fn dotted_and_dashed_patterns_continue_across_cells() {
        let one_span = {
            let mut rects = Vec::new();
            let span =
                UnderlineSpan { x: 4.0, width: 27.0, bottom: 20.0, origin: 4.0, period: 9.0, thickness: 1.0, color: Rgb::new(1, 2, 3) };
            span.push(&mut rects, Underline::Dashed);
            rects
        };
        let joined = |rects: Vec<Rect>| -> Vec<(f32, f32)> {
            let mut runs: Vec<(f32, f32)> = Vec::new();
            for rect in rects {
                match runs.last_mut() {
                    Some(last) if (last.1 - rect.x).abs() < 0.001 => last.1 = rect.x + rect.width,
                    _ => runs.push((rect.x, rect.x + rect.width)),
                }
            }
            runs
        };
        assert_eq!(joined(underline_rects(Underline::Dashed, 3)), joined(one_span));
        let dots = underline_rects(Underline::Dotted, 3);
        assert!(dots.iter().all(|dot| dot.width <= 1.0 && ((dot.x - 4.0) % 2.0).abs() < 0.001), "{dots:?}");
    }

    #[test]
    fn ascii_runs_merge_and_trailing_spaces_drop() {
        let color = Rgb::new(1, 2, 3);
        let mut builder = RowBuilder::new();
        for (column, character) in "ls  -la   ".chars().enumerate() {
            builder.push(column, 1, (character, &[]), color, false, false);
        }
        let row = builder.finish();
        assert_eq!(row.segments.len(), 1);
        assert_eq!(row.segments[0].spans[0].text, "ls  -la");
        assert_eq!(row.segments[0].cells, 7);
    }

    #[test]
    fn non_ascii_cells_get_their_own_segment() {
        let color = Rgb::new(1, 2, 3);
        let mut builder = RowBuilder::new();
        builder.push(0, 1, ('a', &[]), color, false, false);
        builder.push(1, 2, ('界', &[]), color, false, false);
        builder.push(3, 1, ('b', &[]), color, false, false);
        let row = builder.finish();
        let columns: Vec<_> = row.segments.iter().map(|segment| segment.column).collect();
        assert_eq!(columns, vec![0, 1, 3]);
        assert!(!row.segments[1].ascii);
    }

    #[test]
    fn box_drawing_cells_leave_the_text_and_keep_their_color() {
        let color = Rgb::new(1, 2, 3);
        let mut builder = RowBuilder::new();
        for (column, character) in "a─┼b".chars().enumerate() {
            builder.push(column, 1, (character, &[]), color, false, false);
        }
        builder.push(4, 1, ('\u{E0B0}', &[]), color, true, false);
        builder.push(5, 1, ('─', &['\u{301}']), color, false, false);
        let row = builder.finish();
        let columns: Vec<_> = row.segments.iter().map(|segment| (segment.column, segment.spans[0].text.clone())).collect();
        assert_eq!(columns, [(0, "a".to_string()), (3, "b".to_string()), (5, "─\u{301}".to_string())]);
        let glyphs: Vec<_> = row.glyphs.iter().map(|glyph| (glyph.column, glyph.character)).collect();
        assert_eq!(glyphs, [(1, '─'), (2, '┼'), (4, '\u{E0B0}')]);
        assert!(row.glyphs.iter().all(|glyph| glyph.color == color));
    }

    #[test]
    fn the_cursor_cell_is_shaped_on_its_own() {
        use crate::emulator::Emulator;
        let themes = builtin_themes();
        let shell = ShellState::default();
        let emulator = Emulator::headless(12, 2);
        emulator.feed(b"a->b\x1b[1;3H");
        let input = FrameInput {
            theme: &themes[0],
            cell: CellMetrics { width: 8.0, height: 16.0, font_size: 13.0 },
            origin: (0.0, 0.0),
            padding: 0.0,
            scale: 1.0,
            focused: true,
            blink_visible: true,
            shell: &shell,
            matches: &[],
            current_match: None,
        };
        let texts = |frame: &Frame| -> Vec<String> { frame.rows[0].segments.iter().map(|segment| segment.spans[0].text.clone()).collect() };
        let frame = build(&emulator.lock(), &input, &mut FrameCache::default());
        assert_eq!(texts(&frame), ["a-", ">", "b"]);
        emulator.feed(b"\x1b[?25l");
        let frame = build(&emulator.lock(), &input, &mut FrameCache::default());
        assert_eq!(texts(&frame), ["a->b"]);
    }

    #[test]
    fn image_marks_and_kitty_placeholders_become_tiles_without_text() {
        use crate::emulator::Emulator;
        let themes = builtin_themes();
        let shell = ShellState::default();
        let emulator = Emulator::headless(12, 3);
        emulator.feed("\x1b]7771;1;2;0;brisa:image/3/\x07x\r\n".as_bytes());
        emulator.feed("\x1b[38;5;7m\u{10EEEE}\u{305}\u{30D}\u{10EEEE}\u{10EEEE}\u{30D}\u{305}\x1b[0m!".as_bytes());
        let input = FrameInput {
            theme: &themes[0],
            cell: CellMetrics { width: 8.0, height: 16.0, font_size: 13.0 },
            origin: (0.0, 0.0),
            padding: 0.0,
            scale: 1.0,
            focused: true,
            blink_visible: true,
            shell: &shell,
            matches: &[],
            current_match: None,
        };
        let frame = build(&emulator.lock(), &input, &mut FrameCache::default());
        let tiles: Vec<(TileSource, usize, f32, f32)> = frame.images.iter().map(|tile| (tile.source, tile.row, tile.x, tile.y)).collect();
        assert_eq!(
            tiles,
            [
                (TileSource::Mark(3), 0, 0.0, 0.0),
                (TileSource::Placeholder { image: 7, placement: 0, column: 1 }, 0, 0.0, 16.0),
                (TileSource::Placeholder { image: 7, placement: 0, column: 2 }, 0, 8.0, 16.0),
                (TileSource::Placeholder { image: 7, placement: 0, column: 0 }, 1, 16.0, 16.0),
            ]
        );
        let text: String = frame.rows[1].segments.iter().flat_map(|segment| segment.spans.iter().map(|span| span.text.clone())).collect();
        assert_eq!(text.trim(), "!");
    }

    #[test]
    fn style_changes_split_spans_inside_a_run() {
        let mut builder = RowBuilder::new();
        builder.push(0, 1, ('a', &[]), Rgb::new(1, 1, 1), false, false);
        builder.push(1, 1, ('b', &[]), Rgb::new(2, 2, 2), true, false);
        let row = builder.finish();
        assert_eq!(row.segments.len(), 1);
        assert_eq!(row.segments[0].spans.len(), 2);
    }

    fn random_bytes(seed: &mut u64) -> Vec<u8> {
        const PIECES: [&str; 18] = [
            "word ",
            "\x1b[31mred\x1b[0m ",
            "\x1b[1;4mbold\x1b[0m",
            "日本",
            "e\u{301}",
            "\r\n",
            "\n",
            "\r",
            "\x1b[2;5H",
            "\x1b[K",
            "\x1b[2J",
            "\x1b[3;6r",
            "\x1b[r",
            "\x1bM",
            "\x1b[2L",
            "\x1b[?25l",
            "\x1b[?25h",
            "\x1b[44m  \x1b[0m",
        ];
        let mut output = Vec::new();
        for _ in 0..1 + *seed % 12 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            output.extend_from_slice(PIECES[(*seed % PIECES.len() as u64) as usize].as_bytes());
        }
        output
    }

    #[test]
    fn cached_frames_match_frames_built_from_scratch() {
        use crate::emulator::{Emulator, GridSize, Scroll, Settings};
        let themes = builtin_themes();
        let shell = ShellState::default();
        let settings = Settings { scrollback: 20, ..Settings::default() };
        let emulator = Emulator::new(&settings, GridSize { columns: 12, lines: 6, cell_width: 8.0, cell_height: 16.0 }, |_| {});
        let mut cache = FrameCache::default();
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        for step in 0..3_000 {
            let bytes = random_bytes(&mut seed);
            emulator.feed(&bytes);
            if seed.is_multiple_of(9) {
                emulator.lock().scroll(if seed.is_multiple_of(2) { Scroll::Delta(2) } else { Scroll::Bottom });
            }
            let input = FrameInput {
                theme: &themes[(seed % 2) as usize],
                cell: CellMetrics { width: 8.0, height: 16.0, font_size: 13.0 },
                origin: (0.0, 0.0),
                padding: 4.0,
                scale: 1.0,
                focused: !seed.is_multiple_of(5),
                blink_visible: !seed.is_multiple_of(3),
                shell: &shell,
                matches: &[],
                current_match: None,
            };
            let screen = emulator.lock();
            let cached = build(&screen, &input, &mut cache);
            let fresh = build(&screen, &input, &mut FrameCache::default());
            assert_eq!(cached, fresh, "step {step} after {:?}", String::from_utf8_lossy(&bytes));
        }
    }

    #[test]
    fn palette_covers_the_256_color_cube() {
        let theme = builtin_themes().remove(0);
        let palette = Palette::default();
        assert_eq!(indexed_color(1, &palette, &theme), theme.ansi[1]);
        assert_eq!(indexed_color(16, &palette, &theme), Rgb::new(0, 0, 0));
        assert_eq!(indexed_color(231, &palette, &theme), Rgb::new(255, 255, 255));
        assert_eq!(indexed_color(232, &palette, &theme), Rgb::new(8, 8, 8));
        assert_eq!(indexed_color(257, &palette, &theme), theme.background);
    }
}
